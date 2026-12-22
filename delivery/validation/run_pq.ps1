#requires -Version 5.1
<#
CRUCIBLE - executable PQ runner (W11, PQ_PROTOCOL.md).

Runs the Performance Qualification suites one by one, without a window:
  * test-data generator verification: python -m crucible_testdata verify
    (run from testdata\; regenerates each set in a temporary folder and
    compares with its committed MANIFEST.json);
  * cargo test per crate/package: crucible-core, crucible-ledger, crucible-load,
    crucible-pipeline, crucible-engine, crucible-cli, xtask, crucible-ui-core
    and crucible-ui (the last two from the ui\ workspace); the end-to-end sets
    (A_control, B_poor, C_massive, N_nhanes, resident) are the long ignored
    tests of these crates and run only with -IncludeLong (--include-ignored);
  * pytest over testdata\tests (verbose output for per-test results);
  * verifier-py vectors (python -m crucible_verifier vectors --dir tests/vectors
    --rulepack testdata\B_poor\rulepack).
Every suite output is captured and redacted (no user profile path, account name
or computer name) and mapped per test to delivery\validation\TEST_INVENTORY.csv
and per requirement to delivery\validation\TRACEABILITY_MATRIX.csv.

Outputs (default -OutDir delivery\validation\executed):
  PQ_<yyyy-MM-dd>.json   machine-readable executed record
  PQ_<yyyy-MM-dd>.md     readable executed record
  PQ_<yyyy-MM-dd>_logs\  per-suite logs and capture.txt (replayable with -ParseOnly)
The executed record holds version, commit, anonymised machine, suite summary,
result per test, result per requirement and the deviations found.

-ParseOnly <file> runs no suite: it parses a capture file in the format
documented in validation_common.ps1 (synthetic or reproduced from a real run)
and writes the same reports. Used to test the parsing/reporting part without
the build slot.

Exit codes: 0 = reports written and no deviations; 1 = reports written with
deviations (failed/unmapped/not-run/skipped tests or a failed suite); 2 =
usage, missing input or capture error.
#>
param(
    [string]$ParseOnly = "",
    [switch]$IncludeLong,
    [string]$OutDir = "",
    [string]$Date = "",
    [string]$Python = "",
    [string]$OpensslDir = ""
)

$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "validation_common.ps1")
$repo = Get-RepoRoot

if ($OutDir -eq "") { $OutDir = Join-Path $repo "delivery\validation\executed" }
$OutDir = [System.IO.Path]::GetFullPath($OutDir)

try { $dateValue = Parse-DateOption $Date }
catch { [Console]::Error.WriteLine("run_pq: " + $_.Exception.Message); exit 2 }

$kind = "PQ"
$title = "PQ - performance qualification executed record"

if ($ParseOnly -ne "") {
    $capturePath = [System.IO.Path]::GetFullPath($ParseOnly)
    try { $sections = @(Read-CaptureFile $capturePath) }
    catch { [Console]::Error.WriteLine("run_pq: " + $_.Exception.Message); exit 2 }
    if ($sections.Count -eq 0) { [Console]::Error.WriteLine("run_pq: the capture file holds no suite block"); exit 2 }
    $report = Build-ValidationReport -RepoRoot $repo -Kind $kind -Date $dateValue -Sections $sections -IncludeLong ([bool]$IncludeLong) -ParseOnly $true -SourceCaptureName ([System.IO.Path]::GetFileName($capturePath))
    $paths = Write-ValidationReports -OutDir $OutDir -Kind $kind -Date $dateValue -Report $report -Title $title
    Write-Output ("run_pq: parsed capture " + (Split-Path -Leaf $capturePath) + " (" + $sections.Count + " suites)")
    Write-Output ("run_pq: record written: " + $paths.json)
    Write-Output ("run_pq: record written: " + $paths.md)
    Write-Output ("run_pq: tests " + $report.summary.passed + " passed, " + $report.summary.failed + " failed, " + $report.summary.ignored + " ignored, " + $report.summary.not_run + " not run; requirements " + $report.summary.requirements_passed + " passed, " + $report.summary.requirements_failed + " failed; deviations " + $report.summary.deviations)
    if ($report.summary.deviations -gt 0) { exit 1 }
    exit 0
}

# ---------------------------------------------------------------- real run
$cargoExe = ""
$cargoCmd = Get-Command "cargo.exe" -ErrorAction SilentlyContinue
if (-not $cargoCmd) { $cargoCmd = Get-Command "cargo" -ErrorAction SilentlyContinue }
if ($cargoCmd) { $cargoExe = $cargoCmd.Source }
if ($cargoExe -eq "") { [Console]::Error.WriteLine("run_pq: cargo was not found on PATH"); exit 2 }

if ($Python -eq "") {
    $venv = Join-Path $repo "testdata\.venv\Scripts\python.exe"
    if (Test-Path -LiteralPath $venv -PathType Leaf) { $Python = $venv }
    else {
        $pyCmd = Get-Command "python.exe" -ErrorAction SilentlyContinue
        if ($pyCmd) { $Python = $pyCmd.Source }
    }
}
if ($Python -eq "" -or -not (Test-Path -LiteralPath $Python -PathType Leaf)) {
    [Console]::Error.WriteLine(("run_pq: Python interpreter not found (pass -Python): " + $Python))
    exit 2
}

$logsDir = Join-Path $OutDir ($kind + "_" + $dateValue + "_logs")
if (-not (Test-Path -LiteralPath $logsDir -PathType Container)) {
    New-Item -ItemType Directory -Path $logsDir -Force | Out-Null
}
$sectionsList = New-Object System.Collections.Generic.List[object]
$includeLongFlag = [bool]$IncludeLong
$testdataDir = Join-Path $repo "testdata"

function Invoke-PqSuite {
    param(
        [string]$suiteKind,
        [string]$suiteName,
        [string]$filePath,
        [string[]]$arguments,
        [string]$workingDirectory,
        [string]$displayCommand,
        [hashtable]$environment = @{}
    )
    Write-Output ("run_pq: running " + $displayCommand)
    $tmpDir = [System.IO.Path]::GetTempPath()
    $tag = $suiteKind + "-" + $suiteName
    $stdout = Join-Path $tmpDir ("crucible-pq-" + $tag + ".stdout.tmp")
    $stderr = Join-Path $tmpDir ("crucible-pq-" + $tag + ".stderr.tmp")
    $exitCode = 0
    try {
        $exitCode = Invoke-CapturedProcess -FilePath $filePath -ArgumentList $arguments -WorkingDirectory $workingDirectory -EnvVars $environment -StdoutPath $stdout -StderrPath $stderr -MergeStreams
    }
    catch {
        [Console]::Error.WriteLine("run_pq: could not start " + $displayCommand + ": " + $_.Exception.Message)
        $exitCode = 127
    }
    $outText = Read-TextFileUtf8 $stdout
    $errText = Read-TextFileUtf8 $stderr
    Remove-Item -LiteralPath $stdout -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $stderr -Force -ErrorAction SilentlyContinue
    $combined = $outText
    if ($errText -ne "") {
        if ($combined -ne "" -and -not $combined.EndsWith("`n")) { $combined += "`n" }
        $combined += $errText
    }
    $combined = Redact-Text $combined
    $logPath = Join-Path $logsDir ($suiteKind + "-" + $suiteName + ".log")
    [System.IO.File]::WriteAllText($logPath, $combined, (New-Object System.Text.UTF8Encoding($false)))
    $sectionsList.Add([pscustomobject]@{ kind = $suiteKind; name = $suiteName; exit = $exitCode; command = (Redact-Text $displayCommand); output = $combined })
    Write-Output ("run_pq: " + $suiteName + " exit " + $exitCode)
}

$genEnv = @{ PYTHONPATH = ((Join-Path $testdataDir "gen") + ";" + (Join-Path $testdataDir "vaultsim")); PYTHONDONTWRITEBYTECODE = "1" }
Invoke-PqSuite -suiteKind "verify" -suiteName "testdata" -filePath $Python -arguments @("-m", "crucible_testdata", "verify") -workingDirectory $testdataDir -displayCommand "python -m crucible_testdata verify" -environment $genEnv

$cargoTargets = @(
    @{ name = "crucible-core"; pkg = "crucible-core"; dir = $repo },
    @{ name = "crucible-ledger"; pkg = "crucible-ledger"; dir = $repo },
    @{ name = "crucible-load"; pkg = "crucible-load"; dir = $repo },
    @{ name = "crucible-pipeline"; pkg = "crucible-pipeline"; dir = $repo },
    @{ name = "crucible-engine"; pkg = "crucible-engine"; dir = $repo },
    @{ name = "crucible-cli"; pkg = "crucible-cli"; dir = $repo },
    @{ name = "crucible-broker"; pkg = "crucible-broker"; dir = $repo },
    @{ name = "xtask"; pkg = "xtask"; dir = $repo },
    @{ name = "crucible-ui-core"; pkg = "crucible-ui-core"; dir = (Join-Path $repo "ui") },
    @{ name = "crucible-ui"; pkg = "crucible-ui"; dir = (Join-Path $repo "ui") }
)

foreach ($target in $cargoTargets) {
    $argsList = @("test", "-p", $target.pkg, "--offline", "--locked")
    $display = "cargo test -p " + $target.pkg + " --offline --locked"
    if ($includeLongFlag) {
        $argsList += @("--", "--include-ignored")
        $display += " -- --include-ignored"
    }
    Invoke-PqSuite -suiteKind "cargo" -suiteName $target.name -filePath $cargoExe -arguments $argsList -workingDirectory $target.dir -displayCommand $display -environment @{ CARGO_TERM_COLOR = "never" }
}

# The SQLCipher test is compiled only with the crate's `sqlcipher` feature (D-156); it is a
# test of TEST_INVENTORY.csv, so PQ runs it with the feature on and the same suite name.
# The vendored OpenSSL needs a full Perl; when -OpensslDir (or CRUCIBLE_OPENSSL_DIR) names an
# OpenSSL install already built, openssl-sys links it instead (OPENSSL_NO_VENDOR=1).
$sqlcipherEnv = @{ CARGO_TERM_COLOR = "never" }
$openssl = $OpensslDir
if ($openssl -eq "" -and $env:CRUCIBLE_OPENSSL_DIR) { $openssl = $env:CRUCIBLE_OPENSSL_DIR }
if ($openssl -ne "") {
    $sqlcipherEnv["OPENSSL_NO_VENDOR"] = "1"
    $sqlcipherEnv["OPENSSL_DIR"] = $openssl
}
$sqlcipherArgs = @("test", "-p", "crucible-pipeline", "--offline", "--locked", "--features", "sqlcipher", "--lib", "--", "the_sqlcipher_database_is_encrypted_and_reads_back_with_its_key")
$sqlcipherDisplay = "cargo test -p crucible-pipeline --offline --locked --features sqlcipher --lib -- the_sqlcipher_database_is_encrypted_and_reads_back_with_its_key"
if ($openssl -ne "") { $sqlcipherDisplay += " (OPENSSL_NO_VENDOR=1, OPENSSL_DIR=" + $openssl + ")" }
Invoke-PqSuite -suiteKind "cargo" -suiteName "crucible-pipeline" -filePath $cargoExe -arguments $sqlcipherArgs -workingDirectory $repo -displayCommand $sqlcipherDisplay -environment $sqlcipherEnv

$pytestArgs = @("-m", "pytest", "-o", "addopts=", "-v", "-p", "no:cacheprovider", "--tb=short")
Invoke-PqSuite -suiteKind "pytest" -suiteName "testdata" -filePath $Python -arguments $pytestArgs -workingDirectory $testdataDir -displayCommand "python -m pytest -o addopts= -v -p no:cacheprovider --tb=short" -environment @{ PYTHONDONTWRITEBYTECODE = "1" }

$vectorsArgs = @("-m", "crucible_verifier", "vectors", "--dir", "tests/vectors", "--rulepack", "testdata/B_poor/rulepack")
Invoke-PqSuite -suiteKind "vectors" -suiteName "verifier-py" -filePath $Python -arguments $vectorsArgs -workingDirectory $repo -displayCommand "python -m crucible_verifier vectors --dir tests/vectors --rulepack testdata/B_poor/rulepack" -environment @{ PYTHONPATH = (Join-Path $repo "verifier-py"); PYTHONDONTWRITEBYTECODE = "1" }

$capturePath = Join-Path $logsDir "capture.txt"
Write-CaptureFile -Path $capturePath -Sections $sectionsList.ToArray()
$sections = @(Read-CaptureFile $capturePath)
$report = Build-ValidationReport -RepoRoot $repo -Kind $kind -Date $dateValue -Sections $sections -IncludeLong $includeLongFlag -ParseOnly $false -SourceCaptureName ((Split-Path -Leaf $logsDir) + "/capture.txt")
$paths = Write-ValidationReports -OutDir $OutDir -Kind $kind -Date $dateValue -Report $report -Title $title
Write-Output ("run_pq: capture written: " + $capturePath)
Write-Output ("run_pq: record written: " + $paths.json)
Write-Output ("run_pq: record written: " + $paths.md)
Write-Output ("run_pq: tests " + $report.summary.passed + " passed, " + $report.summary.failed + " failed, " + $report.summary.ignored + " ignored, " + $report.summary.not_run + " not run; requirements " + $report.summary.requirements_passed + " passed, " + $report.summary.requirements_failed + " failed; deviations " + $report.summary.deviations)
if ($report.summary.deviations -gt 0) { exit 1 }
exit 0
