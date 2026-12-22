#requires -Version 5.1
<#
.SYNOPSIS
Release orchestrator for CRUCIBLE: build, package, verify, optional MSI and signing, hashes.

.DESCRIPTION
Runs the release pipeline for the CRUCIBLE portable package (and the optional per-user MSI). The
release operator runs it at the end of a build; every step is checked and the script stops at the
first failure. No step opens a window (child processes are started with CreateNoWindow and no
shell), nothing is installed and no administrative rights are needed.

Steps (each one is checked; the script stops and exits 1 at the first failure):
  (a) cargo build --release --locked -j <Jobs> of crucible-engine, crucible-cli and crucible-ui,
      one after another (crates in series), with CARGO_TARGET_DIR set from the parameters. The
      workspace (engine, CLI) uses -CargoTargetDir; the UI workspace (ui\) uses -UiCargoTargetDir
      (default: <CargoTargetDir>\ui). RUSTFLAGS defaults to the static C runtime of
      delivery/install/BUILD_BUNDLE.md section 1 (-C target-feature=+crt-static) and
      RUSTUP_TOOLCHAIN to stable-x86_64-pc-windows-msvc. Pass -Offline to add --offline.
  (e1) Optional signing of the three built executables, ONLY when -Pfx and -Password are both
      passed: sign-test.ps1 signs them before packaging so that the ZIP and the MSI contain the
      signed binaries. Skipped (no -Pfx/-Password) otherwise.
  (b) delivery/release/build-portable.ps1 assembles <OutDir>\CRUCIBLE-portable and
      <OutDir>\CRUCIBLE-portable-<Version>.zip + outer SHA256SUMS.txt from the built executables,
      the embedded Python runtime and the demo generated from testdata.
  (c) delivery/release/verify-release.ps1 checks the release folder (outer SHA256SUMS.txt, the
      ZIP, its inner SHA256SUMS.txt, the portable layout, the data_root marker and the leak scan).
  (d) Per-user MSI, only when the wix tool is on PATH: harvest-bundle.ps1 writes BundleFiles.wxs
      for the portable folder, wix build produces <OutDir>\CRUCIBLE-<Version>-x64.msi, its line is
      added to the outer SHA256SUMS.txt and verify-release.ps1 is run again. When wix is not
      found the script prints a warning and continues without the MSI (it stays optional).
  (e2) Optional signing of the MSI, ONLY when -Pfx and -Password are passed and the MSI was built:
      sign-test.ps1 signs the MSI, its SHA-256 line in SHA256SUMS.txt is refreshed and
      verify-release.ps1 is run again. Skipped otherwise.
  (f) A COPY of delivery/release/RELEASE_NOTES.md is written to <OutDir>\RELEASE_NOTES.md with the
      hashes table filled (size and SHA-256 of the ZIP, the MSI when built and the outer
      SHA256SUMS.txt; git commit; engine version). The versioned template is never modified: the
      script refuses an output folder equal to delivery\release and checks that the template hash
      is unchanged after writing the copy.
  (g) Final report: artefact list with sizes and SHA-256, signing status, step results; written to
      <OutDir>\make-release-report.txt and printed.

-DryRun prints the complete plan (commands, parameters, paths, what would be signed or skipped)
without executing anything: no cargo, no wix, no script, no file or folder created or changed.
Parameters are still validated (version, paired -Pfx/-Password, safe output folder).

.PARAMETER CargoTargetDir
CARGO_TARGET_DIR for the workspace build (engine + CLI). Default: a temporary folder
<%TEMP%>\crucible-release-target.

.PARAMETER UiCargoTargetDir
CARGO_TARGET_DIR for the separate UI workspace (ui\). Default: <CargoTargetDir>\ui.

.PARAMETER OutDir
Release output folder that receives the portable folder, the ZIP, SHA256SUMS.txt, the optional MSI,
the wix harvest file, the RELEASE_NOTES.md copy and the report. Default: delivery\release\out.

.PARAMETER PythonRuntime
Folder of the prepared embedded Python runtime (delivery\install\prepare-python-runtime.ps1), with
python.exe inside. Default: <%TEMP%>\crucible-release-python.

.PARAMETER Version
Release version; default: the version in the workspace Cargo.toml, else 0.1.0. Must match
[A-Za-z0-9._-]+.

.PARAMETER Jobs
Value passed to cargo -j (default 4).

.PARAMETER RustFlags
RUSTFLAGS for the cargo builds. Default: "-C target-feature=+crt-static" (no VCRUNTIME140.dll
dependency). Pass "" to leave RUSTFLAGS unset.

.PARAMETER RustupToolchain
RUSTUP_TOOLCHAIN for the cargo builds. Default: stable-x86_64-pc-windows-msvc. Pass "" to leave it unset.

.PARAMETER Offline
Add --offline to the cargo commands.

.PARAMETER Pfx
Path of the code-signing .pfx. Must be given together with -Password; enables step (e1)/(e2).

.PARAMETER Password
Password of the .pfx. Never written to files, logs or the report (only "<redacted>" is printed).
Must be given together with -Pfx.

.PARAMETER TimestampUrl
Optional RFC 3161 timestamp URL passed to sign-test.ps1.

.PARAMETER AllowUntrustedTestCertificate
Passed to sign-test.ps1 for a self-signed test certificate.

.PARAMETER Force
Replace an existing non-empty output folder (it is removed first). Without it the script stops
with exit code 2 when the output folder is not empty.

.PARAMETER DryRun
Print the plan and exit 0 without executing anything.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\make-release.ps1 -DryRun

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\make-release.ps1 `
  -CargoTargetDir C:\build\target -PythonRuntime C:\build\runtime-python `
  -OutDir C:\build\out -Force -Version 0.1.0
#>
param(
    [string]$CargoTargetDir = "",
    [string]$UiCargoTargetDir = "",
    [string]$OutDir = "",
    [string]$PythonRuntime = "",
    [string]$Version = "",
    [int]$Jobs = 4,
    [string]$RustFlags = "-C target-feature=+crt-static",
    [string]$RustupToolchain = "stable-x86_64-pc-windows-msvc",
    [switch]$Offline,
    [string]$Pfx = "",
    [string]$Password = "",
    [string]$TimestampUrl = "",
    [switch]$AllowUntrustedTestCertificate,
    [switch]$Force,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$script:steps = New-Object System.Collections.Generic.List[object]
$script:reportLines = New-Object System.Collections.Generic.List[string]
$script:reportPath = ""

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
$tempRoot = [System.IO.Path]::GetTempPath()

if ($CargoTargetDir -eq "") { $CargoTargetDir = Join-Path $tempRoot "crucible-release-target" }
if ($UiCargoTargetDir -eq "") { $UiCargoTargetDir = Join-Path $CargoTargetDir "ui" }
if ($OutDir -eq "") { $OutDir = Join-Path $PSScriptRoot "out" }
if ($PythonRuntime -eq "") { $PythonRuntime = Join-Path $tempRoot "crucible-release-python" }
$CargoTargetDir = [System.IO.Path]::GetFullPath($CargoTargetDir)
$UiCargoTargetDir = [System.IO.Path]::GetFullPath($UiCargoTargetDir)
$PythonRuntime = [System.IO.Path]::GetFullPath($PythonRuntime)

if ($Version -eq "") {
    $cargoToml = Join-Path $repoRoot "Cargo.toml"
    if (Test-Path -LiteralPath $cargoToml -PathType Leaf) {
        $cargoText = Get-Content -LiteralPath $cargoToml -Raw -Encoding UTF8
        $m = [regex]::Match($cargoText, '(?m)^\s*version\s*=\s*"([^"]+)"')
        if ($m.Success) { $Version = $m.Groups[1].Value }
    }
    if ($Version -eq "") { $Version = "0.1.0" }
}

function Write-Log([string]$line) {
    [Console]::Out.WriteLine($line)
    $script:reportLines.Add($line)
}

function Write-ReportFile {
    if ($DryRun) { return }
    if (-not $script:reportPath) { return }
    try {
        $dir = Split-Path -Parent $script:reportPath
        if ($dir -and -not (Test-Path -LiteralPath $dir -PathType Container)) {
            New-Item -ItemType Directory -Path $dir -Force | Out-Null
        }
        [System.IO.File]::WriteAllText($script:reportPath, (($script:reportLines.ToArray() -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    }
    catch { }
}

function Add-StepResult([string]$id, [string]$status, [string]$detail) {
    $script:steps.Add([pscustomobject]@{ step = $id; status = $status; detail = $detail })
    Write-Log ("[{0}] ({1}) {2}" -f $status, $id, $detail)
}

function Fail-Step([string]$id, [string]$detail) {
    $script:steps.Add([pscustomobject]@{ step = $id; status = "FAIL"; detail = $detail })
    Write-Log ("[FAIL] ({0}) {1}" -f $id, $detail)
    Write-Log ("make-release: FAILED at step {0}; stopping." -f $id)
    Write-Log ("make-release: output folder: {0}" -f $OutDir)
    Write-ReportFile
    exit 1
}

function Stop-Usage([string]$message) {
    [Console]::Error.WriteLine("make-release: " + $message)
    exit 2
}

function Quote-Arg([string]$a) {
    if ($null -eq $a -or $a -eq "") { return '""' }
    if ($a -match '[\s"]') { return '"' + ($a -replace '"', '\"') + '"' }
    return $a
}

# SHA-256 of a file computed with .NET: Get-FileHash lives in
# Microsoft.PowerShell.Utility, which Windows PowerShell 5.1 started without a
# profile from a PowerShell 7 host can fail to autoload (it resolves the
# PowerShell 7 copy of the module first).
function Get-FileSha256([string]$path) {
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

function Write-ProcessText([string]$text) {
    if (-not $text) { return }
    foreach ($l in ($text -split "\r?\n")) {
        if ($l.Trim() -ne "") { Write-Log ("    " + $l.TrimEnd()) }
    }
}

# Runs an executable without a window, captures its output and returns { code, output }.
# Display is the (already redacted) command line written to the log.
function Invoke-Tool {
    param(
        [string]$Display,
        [string]$FilePath,
        [string[]]$Arguments,
        [string]$WorkingDirectory = "",
        [hashtable]$EnvVars = @{}
    )
    Write-Log ("[run] " + $Display)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = (($Arguments | ForEach-Object { Quote-Arg ([string]$_) }) -join " ")
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    if ($WorkingDirectory) { $psi.WorkingDirectory = $WorkingDirectory }
    foreach ($k in $EnvVars.Keys) {
        $psi.EnvironmentVariables[$k] = [string]$EnvVars[$k]
    }
    $p = New-Object System.Diagnostics.Process
    $p.StartInfo = $psi
    try {
        [void]$p.Start()
        $outTask = $p.StandardOutput.ReadToEndAsync()
        $errTask = $p.StandardError.ReadToEndAsync()
        $p.WaitForExit()
        $outText = $outTask.Result
        $errText = $errTask.Result
        $code = $p.ExitCode
    }
    catch {
        Write-Log ("    could not start {0}: {1}" -f $Display, $_.Exception.Message)
        return [pscustomobject]@{ code = -1; output = $_.Exception.Message }
    }
    finally {
        try { $p.Dispose() } catch { }
    }
    Write-ProcessText $outText
    Write-ProcessText $errText
    return [pscustomobject]@{ code = $code; output = (($outText + "`n" + $errText).Trim()) }
}

function Invoke-PsScript {
    param(
        [string]$Display,
        [string]$ScriptPath,
        [string[]]$ScriptArgs,
        [string]$WorkingDirectory = ""
    )
    $psExe = Join-Path $env:SystemRoot "System32\WindowsPowerShell\v1.0\powershell.exe"
    $argsAll = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $ScriptPath) + $ScriptArgs
    return Invoke-Tool -Display $Display -FilePath $psExe -Arguments $argsAll -WorkingDirectory $WorkingDirectory
}

# Rewrites the line of the MSI in the outer SHA256SUMS.txt (replaces an existing line, else appends).
function Set-MsiSumsLine([string]$SumsPath, [string]$MsiPath) {
    $msiName = Split-Path -Leaf $MsiPath
    $msiHash = Get-FileSha256 $MsiPath
    $lines = @(Get-Content -LiteralPath $SumsPath -Encoding UTF8 | Where-Object { $_.Trim() -ne "" })
    $kept = @()
    $replaced = $false
    foreach ($l in $lines) {
        $m = [regex]::Match($l.Trim(), "^([0-9a-fA-F]{64})[ \t]+\*?(.+)$")
        if ($m.Success -and ($m.Groups[2].Value.Trim() -eq $msiName)) {
            if (-not $replaced) { $kept += ("{0}  {1}" -f $msiHash, $msiName); $replaced = $true }
            continue
        }
        $kept += $l.Trim()
    }
    if (-not $replaced) { $kept += ("{0}  {1}" -f $msiHash, $msiName) }
    [System.IO.File]::WriteAllText($SumsPath, (($kept -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    return $msiHash
}

function Get-GitCommit {
    try {
        $sha = (& git -C $repoRoot rev-parse --short=12 HEAD 2>$null | Out-String).Trim()
        if ($LASTEXITCODE -ne 0 -or -not $sha) { return "" }
        $dirty = ((& git -C $repoRoot status --porcelain --untracked-files=no 2>$null | Out-String).Trim() -ne "")
        if ($dirty) { return ($sha + " (dirty)") }
        return $sha
    }
    catch { return "" }
}

function Find-Wix {
    $cmd = Get-Command "wix.exe" -ErrorAction SilentlyContinue
    if (-not $cmd) { $cmd = Get-Command "wix" -ErrorAction SilentlyContinue }
    return $cmd
}

function Find-Cargo {
    $cmd = Get-Command "cargo.exe" -ErrorAction SilentlyContinue
    if (-not $cmd) { $cmd = Get-Command "cargo" -ErrorAction SilentlyContinue }
    return $cmd
}

# ---------------------------------------------------------------- validation
if ($Version -notmatch '^[0-9A-Za-z._-]+$') {
    Stop-Usage ("invalid -Version '{0}' (letters, digits, dot, dash, underscore only)" -f $Version)
}

$outFull = [System.IO.Path]::GetFullPath($OutDir)
$psFull = [System.IO.Path]::GetFullPath($PSScriptRoot)
if ($outFull.TrimEnd('\').ToLowerInvariant() -eq $psFull.TrimEnd('\').ToLowerInvariant()) {
    Stop-Usage "the output folder must not be delivery\release itself (the versioned RELEASE_NOTES.md template and the release scripts live there). Use a subfolder such as delivery\release\out."
}
if (Test-Path -LiteralPath $outFull -PathType Leaf) {
    Stop-Usage ("the output path is a file: {0}" -f $outFull)
}
if (Test-Path -LiteralPath $outFull -PathType Container) {
    $existing = @(Get-ChildItem -LiteralPath $outFull -Force -ErrorAction SilentlyContinue)
    if ($existing.Count -gt 0 -and -not $Force) {
        Stop-Usage ("the output folder exists and is not empty: {0} (pass -Force to replace it)" -f $outFull)
    }
}

$signEnabled = ((! [string]::IsNullOrEmpty($Pfx)) -or (! [string]::IsNullOrEmpty($Password)))
if (([string]::IsNullOrEmpty($Pfx)) -ne ([string]::IsNullOrEmpty($Password))) {
    Stop-Usage "-Pfx and -Password must be given together (signing is enabled only when both are passed)."
}

$portableDir = Join-Path $outFull "CRUCIBLE-portable"
$zipPath = Join-Path $outFull ("CRUCIBLE-portable-{0}.zip" -f $Version)
$sumsPath = Join-Path $outFull "SHA256SUMS.txt"
$msiPath = Join-Path $outFull ("CRUCIBLE-{0}-x64.msi" -f $Version)
$notesTemplate = Join-Path $PSScriptRoot "RELEASE_NOTES.md"
$notesCopy = Join-Path $outFull "RELEASE_NOTES.md"
$engineExe = Join-Path $CargoTargetDir "release\crucible-engine.exe"
$cliExe = Join-Path $CargoTargetDir "release\crucible-cli.exe"
$uiExe = Join-Path $UiCargoTargetDir "release\crucible-ui.exe"
$buildPortable = Join-Path $PSScriptRoot "build-portable.ps1"
$verifyScript = Join-Path $PSScriptRoot "verify-release.ps1"
$harvestScript = Join-Path $repoRoot "delivery\install\wix\harvest-bundle.ps1"
$wixPackage = Join-Path $repoRoot "delivery\install\wix\Package.wxs"
$signScript = Join-Path $PSScriptRoot "sign-test.ps1"
$wixCmd = Find-Wix
$cargoCmd = Find-Cargo

$cargoBaseArgs = @("build", "--release", "--locked", "-j", "$Jobs")
if ($Offline) { $cargoBaseArgs += "--offline" }
$envText = @()
if ($RustFlags -ne "") { $envText += ("RUSTFLAGS=" + $RustFlags) }
if ($RustupToolchain -ne "") { $envText += ("RUSTUP_TOOLCHAIN=" + $RustupToolchain) }
$envText = ($envText -join " ")

# ---------------------------------------------------------------- dry run
if ($DryRun) {
    Write-Log "make-release: DRY RUN - nothing will be built, signed, downloaded or changed."
    Write-Log ("  repo root:          {0}" -f $repoRoot)
    Write-Log ("  version:            {0}" -f $Version)
    Write-Log ("  git commit:         {0}" -f $(if (Get-GitCommit) { Get-GitCommit } else { "<not read>" }))
    Write-Log ("  output folder:      {0}{1}" -f $outFull, $(if ($Force) { " (would be cleaned first: -Force)" } else { "" }))
    Write-Log ("  cargo target dir:   {0}  (engine, cli)" -f $CargoTargetDir)
    Write-Log ("  ui target dir:      {0}  (crucible-ui)" -f $UiCargoTargetDir)
    Write-Log ("  python runtime:     {0}{1}" -f $PythonRuntime, $(if (Test-Path -LiteralPath (Join-Path $PythonRuntime "python.exe") -PathType Leaf) { "" } else { "  [WARN: python.exe not found yet]" }))
    Write-Log ("  cargo:              {0}" -f $(if ($cargoCmd) { $cargoCmd.Source } else { "<not found on PATH>" }))
    Write-Log ("  wix:                {0}" -f $(if ($wixCmd) { $wixCmd.Source } else { "<not found on PATH: step (d) would warn and continue without MSI>" }))
    Write-Log ("  signing:            {0}" -f $(if ($signEnabled) { "requested (-Pfx provided, -Password <redacted>)" } else { "skipped (no -Pfx and -Password)" }))
    Write-Log ""
    Write-Log "PLAN (each step is checked; the script stops at the first failure):"
    Write-Log ("  (a)  cargo build --release --locked -j {0}{1} in series, with CARGO_TARGET_DIR:" -f $Jobs, $(if ($Offline) { " --offline" } else { "" }))
    Write-Log ("       engine: cd {0} ; CARGO_TARGET_DIR={1} {2} cargo {3} -p crucible-engine" -f $repoRoot, $CargoTargetDir, $envText, ($cargoBaseArgs -join " "))
    Write-Log ("       cli:    cd {0} ; CARGO_TARGET_DIR={1} {2} cargo {3} -p crucible-cli" -f $repoRoot, $CargoTargetDir, $envText, ($cargoBaseArgs -join " "))
    Write-Log ("       ui:     cd {0} ; CARGO_TARGET_DIR={1} {2} cargo {3} -p crucible-ui" -f (Join-Path $repoRoot "ui"), $UiCargoTargetDir, $envText, ($cargoBaseArgs -join " "))
    Write-Log ("       check: exit 0 and {0}, {1}, {2} exist" -f $engineExe, $cliExe, $uiExe)
    if ($signEnabled) {
        Write-Log ("  (e1) optional signing of the built executables BEFORE packaging (so the ZIP and the MSI contain signed binaries):")
        Write-Log ("       powershell -File {0} -Pfx <pfx> -Password <redacted> -Files <exe>{1}{2}  (once per executable: {3}, {4}, {5})" -f $signScript, $(if ($TimestampUrl) { " -TimestampUrl " + $TimestampUrl } else { "" }), $(if ($AllowUntrustedTestCertificate) { " -AllowUntrustedTestCertificate" } else { "" }), $engineExe, $cliExe, $uiExe)
        Write-Log "       check: exit 0 from sign-test.ps1 for each executable"
    }
    else {
        Write-Log "  (e1) optional signing of the executables: SKIPPED (no -Pfx and -Password)"
    }
    Write-Log ("  (b)  powershell -File {0} -EngineExe {1} -CliExe {2} -UiExe {3} -PythonRuntime {4} -Version {5} -OutDir {6} -Force" -f $buildPortable, $engineExe, $cliExe, $uiExe, $PythonRuntime, $Version, $portableDir)
    Write-Log ("       check: exit 0 and {0} + {1} exist" -f $zipPath, $sumsPath)
    Write-Log ("  (c)  powershell -File {0} -ReleaseDir {1}" -f $verifyScript, $outFull)
    Write-Log "       check: exit 0 (outer/inner SHA256SUMS.txt, portable layout, data_root marker, leak scan)"
    if ($wixCmd) {
        Write-Log ("  (d)  per-user MSI (wix found):")
        Write-Log ("       powershell -File {0} -BundleDir {1} -OutFile {2}" -f $harvestScript, $portableDir, (Join-Path (Join-Path $outFull "wix") "BundleFiles.wxs"))
        Write-Log ("       {0} build {1} {2} -arch x64 -d BundleDir={3} -d EngineVersion={4} -o {5}" -f $wixCmd.Source, $wixPackage, (Join-Path (Join-Path $outFull "wix") "BundleFiles.wxs"), $portableDir, $Version, $msiPath)
        Write-Log ("       append the MSI SHA-256 line to {0}; re-run verify-release.ps1 -ReleaseDir {1}" -f $sumsPath, $outFull)
        Write-Log "       check: exit 0 from harvest, wix and verify-release; the MSI exists and is listed in SHA256SUMS.txt"
    }
    else {
        Write-Log "  (d)  per-user MSI: wix is not on PATH - WARN and continue without MSI (optional step)"
    }
    if ($signEnabled) {
        if ($wixCmd) {
            Write-Log ("  (e2) optional signing of the MSI after (d) (when the MSI was built):")
            Write-Log ("       powershell -File {0} -Pfx <pfx> -Password <redacted> -Msi {1}{2}{3}" -f $signScript, $msiPath, $(if ($TimestampUrl) { " -TimestampUrl " + $TimestampUrl } else { "" }), $(if ($AllowUntrustedTestCertificate) { " -AllowUntrustedTestCertificate" } else { "" }))
            Write-Log "       refresh the MSI line in SHA256SUMS.txt, then re-run verify-release.ps1; check: exit 0"
        }
        else {
            Write-Log "  (e2) optional signing of the MSI: SKIPPED (no MSI built without wix)"
        }
    }
    else {
        Write-Log "  (e2) optional signing of the MSI: SKIPPED (no -Pfx and -Password)"
    }
    Write-Log ("  (f)  fill the hashes table (size, SHA-256, commit, version) in a COPY: {0} -> {1}" -f $notesTemplate, $notesCopy)
    Write-Log "       the versioned RELEASE_NOTES.md is never modified (template hash checked before and after)"
    Write-Log "       check: the copy exists, has no TODO in the table, and the template hash is unchanged"
    Write-Log ("  (g)  final report: artefacts, sizes, SHA-256, signing status and step results -> {0}" -f (Join-Path $outFull "make-release-report.txt"))
    Write-Log ""
    Write-Log "make-release: dry run complete; nothing was executed or created."
    exit 0
}

# ---------------------------------------------------------------- preflight (real run)
$script:reportPath = Join-Path $outFull "make-release-report.txt"

if (-not (Test-Path -LiteralPath (Join-Path $repoRoot "Cargo.toml") -PathType Leaf)) {
    Stop-Usage ("Cargo.toml not found in the repo root: {0}" -f $repoRoot)
}
if (-not (Test-Path -LiteralPath (Join-Path $repoRoot "ui\Cargo.toml") -PathType Leaf)) {
    Stop-Usage ("ui\Cargo.toml not found: {0}" -f (Join-Path $repoRoot "ui"))
}
if (-not (Test-Path -LiteralPath $buildPortable -PathType Leaf)) {
    Stop-Usage ("build-portable.ps1 not found: {0}" -f $buildPortable)
}
if (-not (Test-Path -LiteralPath $verifyScript -PathType Leaf)) {
    Stop-Usage ("verify-release.ps1 not found: {0}" -f $verifyScript)
}
if (-not (Test-Path -LiteralPath $notesTemplate -PathType Leaf)) {
    Stop-Usage ("RELEASE_NOTES.md template not found: {0}" -f $notesTemplate)
}
if (-not (Test-Path -LiteralPath (Join-Path $PythonRuntime "python.exe") -PathType Leaf)) {
    Stop-Usage ("the embedded Python runtime was not found: {0}\python.exe (build it with delivery\install\prepare-python-runtime.ps1 or pass -PythonRuntime)" -f $PythonRuntime)
}
if ($signEnabled) {
    if (-not (Test-Path -LiteralPath $Pfx -PathType Leaf)) {
        Stop-Usage ("the PFX file was not found: {0}" -f $Pfx)
    }
    if (-not (Test-Path -LiteralPath $signScript -PathType Leaf)) {
        Stop-Usage ("sign-test.ps1 was not found: {0}" -f $signScript)
    }
}

if (Test-Path -LiteralPath $outFull -PathType Container) {
    $existing = @(Get-ChildItem -LiteralPath $outFull -Force -ErrorAction SilentlyContinue)
    if ($existing.Count -gt 0) {
        if (-not $Force) { Stop-Usage ("the output folder exists and is not empty: {0} (pass -Force to replace it)" -f $outFull) }
        Write-Log ("make-release: cleaning the output folder (-Force): {0}" -f $outFull)
        Remove-Item -LiteralPath $outFull -Recurse -Force
    }
}
if (-not (Test-Path -LiteralPath $outFull -PathType Container)) {
    New-Item -ItemType Directory -Path $outFull -Force | Out-Null
}

Write-Log "make-release: CRUCIBLE release pipeline"
Write-Log ("  repo:       {0}" -f $repoRoot)
Write-Log ("  version:    {0}" -f $Version)
Write-Log ("  output:     {0}" -f $outFull)
Write-Log ("  target:     {0}  ui: {1}" -f $CargoTargetDir, $UiCargoTargetDir)
Write-Log ("  python:     {0}" -f $PythonRuntime)
Write-Log ("  signing:    {0}" -f $(if ($signEnabled) { "requested" } else { "skipped (no -Pfx and -Password)" }))
Write-Log ""

# ---------------------------------------------------------------- (a) cargo build
if (-not $cargoCmd) {
    Fail-Step "a" "cargo was not found on PATH; install the Rust toolchain or run from a shell where cargo is available"
}
$cargoExe = $cargoCmd.Source
$wsEnv = @{ "CARGO_TARGET_DIR" = $CargoTargetDir }
$uiEnv = @{ "CARGO_TARGET_DIR" = $UiCargoTargetDir }
if ($RustFlags -ne "") { $wsEnv["RUSTFLAGS"] = $RustFlags; $uiEnv["RUSTFLAGS"] = $RustFlags }
if ($RustupToolchain -ne "") { $wsEnv["RUSTUP_TOOLCHAIN"] = $RustupToolchain; $uiEnv["RUSTUP_TOOLCHAIN"] = $RustupToolchain }
$uiDir = Join-Path $repoRoot "ui"

foreach ($crate in @("crucible-engine", "crucible-cli")) {
    $cargoArgs = $cargoBaseArgs + @("-p", $crate)
    $display = ("CARGO_TARGET_DIR={0} {1} cargo {2}" -f $CargoTargetDir, $envText, ($cargoArgs -join " ")).Trim()
    $r = Invoke-Tool -Display $display -FilePath $cargoExe -Arguments $cargoArgs -WorkingDirectory $repoRoot -EnvVars $wsEnv
    if ($r.code -ne 0) { Fail-Step "a" ("cargo build -p {0} failed with exit code {1}" -f $crate, $r.code) }
}
$uiArgs = $cargoBaseArgs + @("-p", "crucible-ui")
$uiDisplay = ("cd ui ; CARGO_TARGET_DIR={0} {1} cargo {2}" -f $UiCargoTargetDir, $envText, ($uiArgs -join " ")).Trim()
$r = Invoke-Tool -Display $uiDisplay -FilePath $cargoExe -Arguments $uiArgs -WorkingDirectory $uiDir -EnvVars $uiEnv
if ($r.code -ne 0) { Fail-Step "a" ("cargo build -p crucible-ui failed with exit code {0}" -f $r.code) }

foreach ($pair in @(@("engine", $engineExe), @("cli", $cliExe), @("ui", $uiExe))) {
    $label = $pair[0]; $path = $pair[1]
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        Fail-Step "a" ("cargo build finished but the {0} executable was not found: {1}" -f $label, $path)
    }
}
Add-StepResult "a" "PASS" ("release executables built in series: engine, cli in {0}; ui in {1}" -f $CargoTargetDir, $UiCargoTargetDir)

# ---------------------------------------------------------------- (e1) optional signing of executables
if ($signEnabled) {
    # One invocation per executable: powershell -File gives every argument as a
    # plain string, so a repeated -Files would be refused ("parameter specified
    # more than once") and a comma list would arrive as one literal path.
    foreach ($exeToSign in @($engineExe, $cliExe, $uiExe)) {
        $signArgs = @("-Pfx", $Pfx, "-Password", $Password, "-Files", $exeToSign)
        if ($TimestampUrl -ne "") { $signArgs += @("-TimestampUrl", $TimestampUrl) }
        if ($AllowUntrustedTestCertificate) { $signArgs += "-AllowUntrustedTestCertificate" }
        $display = ("powershell -File {0} -Pfx {1} -Password <redacted> -Files {2}{3}{4}" -f $signScript, $Pfx, $exeToSign, $(if ($TimestampUrl) { " -TimestampUrl " + $TimestampUrl } else { "" }), $(if ($AllowUntrustedTestCertificate) { " -AllowUntrustedTestCertificate" } else { "" }))
        $r = Invoke-PsScript -Display $display -ScriptPath $signScript -ScriptArgs $signArgs -WorkingDirectory $repoRoot
        if ($r.code -ne 0) { Fail-Step "e1" ("sign-test.ps1 failed on {0} (exit {1})" -f $exeToSign, $r.code) }
    }
    Add-StepResult "e1" "PASS" "built executables signed with sign-test.ps1 before packaging (ZIP and MSI embed signed binaries)"
}
else {
    Add-StepResult "e1" "SKIP" "no -Pfx/-Password: executables not signed (unsigned build)"
}

# ---------------------------------------------------------------- (b) build-portable.ps1
$bpArgs = @("-EngineExe", $engineExe, "-CliExe", $cliExe, "-UiExe", $uiExe, "-PythonRuntime", $PythonRuntime, "-Version", $Version, "-OutDir", $portableDir, "-Force")
$bpDisplay = ("powershell -File {0} -EngineExe {1} -CliExe {2} -UiExe {3} -PythonRuntime {4} -Version {5} -OutDir {6} -Force" -f $buildPortable, $engineExe, $cliExe, $uiExe, $PythonRuntime, $Version, $portableDir)
$r = Invoke-PsScript -Display $bpDisplay -ScriptPath $buildPortable -ScriptArgs $bpArgs -WorkingDirectory $repoRoot
if ($r.code -ne 0) { Fail-Step "b" ("build-portable.ps1 failed with exit code {0}" -f $r.code) }
if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) {
    Fail-Step "b" ("build-portable.ps1 finished but the ZIP was not found: {0}" -f $zipPath)
}
if (-not (Test-Path -LiteralPath $sumsPath -PathType Leaf)) {
    Fail-Step "b" ("build-portable.ps1 finished but SHA256SUMS.txt was not found: {0}" -f $sumsPath)
}
Add-StepResult "b" "PASS" ("portable folder and ZIP ready: {0} ({1} bytes)" -f (Split-Path -Leaf $zipPath), (Get-Item -LiteralPath $zipPath).Length)

# ---------------------------------------------------------------- (c) verify-release.ps1
$vcArgs = @("-ReleaseDir", $outFull)
$vcDisplay = ("powershell -File {0} -ReleaseDir {1}" -f $verifyScript, $outFull)
$r = Invoke-PsScript -Display $vcDisplay -ScriptPath $verifyScript -ScriptArgs $vcArgs -WorkingDirectory $repoRoot
if ($r.code -ne 0) { Fail-Step "c" ("verify-release.ps1 reported FAIL (exit {0}); see the FAIL lines above" -f $r.code) }
Add-StepResult "c" "PASS" "verify-release.ps1 passed on the portable release folder (outer/inner SHA256SUMS.txt, portable layout, data_root marker, leak scan)"

# ---------------------------------------------------------------- (d) per-user MSI (optional: needs wix)
$msiBuilt = $false
if (-not $wixCmd) {
    Add-StepResult "d" "WARN" "wix was not found on PATH: the per-user MSI was not built; continuing without it (install WiX with 'dotnet tool install --global wix --version 5.0.2' to include the MSI)"
}
else {
    if (-not (Test-Path -LiteralPath $harvestScript -PathType Leaf)) { Fail-Step "d" ("harvest-bundle.ps1 not found: {0}" -f $harvestScript) }
    if (-not (Test-Path -LiteralPath $wixPackage -PathType Leaf)) { Fail-Step "d" ("Package.wxs not found: {0}" -f $wixPackage) }
    $wixOutDir = Join-Path $outFull "wix"
    if (-not (Test-Path -LiteralPath $wixOutDir -PathType Container)) { New-Item -ItemType Directory -Path $wixOutDir -Force | Out-Null }
    $bundleWxs = Join-Path $wixOutDir "BundleFiles.wxs"
    $hvArgs = @("-BundleDir", $portableDir, "-OutFile", $bundleWxs)
    $hvDisplay = ("powershell -File {0} -BundleDir {1} -OutFile {2}" -f $harvestScript, $portableDir, $bundleWxs)
    $r = Invoke-PsScript -Display $hvDisplay -ScriptPath $harvestScript -ScriptArgs $hvArgs -WorkingDirectory $repoRoot
    if ($r.code -ne 0) { Fail-Step "d" ("harvest-bundle.ps1 failed with exit code {0}" -f $r.code) }
    if (-not (Test-Path -LiteralPath $bundleWxs -PathType Leaf)) { Fail-Step "d" ("harvest-bundle.ps1 finished but BundleFiles.wxs was not found: {0}" -f $bundleWxs) }

    $wixArgs = @("build", $wixPackage, $bundleWxs, "-arch", "x64", "-d", ("BundleDir=" + $portableDir), "-d", ("EngineVersion=" + $Version), "-o", $msiPath)
    $wixDisplay = ("{0} {1}" -f $wixCmd.Source, ($wixArgs -join " "))
    $r = Invoke-Tool -Display $wixDisplay -FilePath $wixCmd.Source -Arguments $wixArgs -WorkingDirectory $repoRoot
    if ($r.code -ne 0) { Fail-Step "d" ("wix build failed with exit code {0}" -f $r.code) }
    if (-not (Test-Path -LiteralPath $msiPath -PathType Leaf)) { Fail-Step "d" ("wix build finished but the MSI was not found: {0}" -f $msiPath) }

    [void](Set-MsiSumsLine $sumsPath $msiPath)
    $msiName = Split-Path -Leaf $msiPath
    $listed = $false
    foreach ($l in @(Get-Content -LiteralPath $sumsPath -Encoding UTF8)) {
        $m = [regex]::Match($l.Trim(), "^([0-9a-fA-F]{64})[ \t]+\*?(.+)$")
        if ($m.Success -and ($m.Groups[2].Value.Trim() -eq $msiName)) {
            $listed = ((Get-FileSha256 $msiPath) -eq $m.Groups[1].Value.ToLowerInvariant())
        }
    }
    if (-not $listed) { Fail-Step "d" ("the MSI line in SHA256SUMS.txt is missing or does not match the MSI: {0}" -f $msiName) }

    $r = Invoke-PsScript -Display $vcDisplay -ScriptPath $verifyScript -ScriptArgs $vcArgs -WorkingDirectory $repoRoot
    if ($r.code -ne 0) { Fail-Step "d" ("verify-release.ps1 reported FAIL after adding the MSI (exit {0})" -f $r.code) }
    $msiBuilt = $true
    Add-StepResult "d" "PASS" ("per-user MSI built and listed in SHA256SUMS.txt: {0} ({1} bytes); verify-release.ps1 passed again" -f $msiName, (Get-Item -LiteralPath $msiPath).Length)
}

# ---------------------------------------------------------------- (e2) optional signing of the MSI
if (-not $signEnabled) {
    Add-StepResult "e2" "SKIP" "no -Pfx/-Password: MSI not signed"
}
elseif (-not $msiBuilt) {
    Add-StepResult "e2" "SKIP" "no MSI built (wix not available): nothing to sign"
}
else {
    $signArgs = @("-Pfx", $Pfx, "-Password", $Password, "-Msi", $msiPath)
    if ($TimestampUrl -ne "") { $signArgs += @("-TimestampUrl", $TimestampUrl) }
    if ($AllowUntrustedTestCertificate) { $signArgs += "-AllowUntrustedTestCertificate" }
    $display = ("powershell -File {0} -Pfx {1} -Password <redacted> -Msi {2}{3}{4}" -f $signScript, $Pfx, $msiPath, $(if ($TimestampUrl) { " -TimestampUrl " + $TimestampUrl } else { "" }), $(if ($AllowUntrustedTestCertificate) { " -AllowUntrustedTestCertificate" } else { "" }))
    $r = Invoke-PsScript -Display $display -ScriptPath $signScript -ScriptArgs $signArgs -WorkingDirectory $repoRoot
    if ($r.code -ne 0) { Fail-Step "e2" ("sign-test.ps1 failed on the MSI (exit {0})" -f $r.code) }
    [void](Set-MsiSumsLine $sumsPath $msiPath)
    $r = Invoke-PsScript -Display $vcDisplay -ScriptPath $verifyScript -ScriptArgs $vcArgs -WorkingDirectory $repoRoot
    if ($r.code -ne 0) { Fail-Step "e2" ("verify-release.ps1 reported FAIL after signing the MSI (exit {0})" -f $r.code) }
    Add-StepResult "e2" "PASS" "MSI signed with sign-test.ps1; its SHA-256 line in SHA256SUMS.txt refreshed; verify-release.ps1 passed again"
}

# ---------------------------------------------------------------- (f) RELEASE_NOTES.md copy with hashes
$notesCopyFull = [System.IO.Path]::GetFullPath($notesCopy)
if ($notesCopyFull.ToLowerInvariant() -eq [System.IO.Path]::GetFullPath($notesTemplate).ToLowerInvariant()) {
    Fail-Step "f" "refusing to write the release notes copy over the versioned template"
}
$templateHashBefore = Get-FileSha256 $notesTemplate
try {
    $templateText = Get-Content -LiteralPath $notesTemplate -Raw -Encoding UTF8
}
catch {
    Fail-Step "f" ("could not read the RELEASE_NOTES.md template: {0}" -f $_.Exception.Message)
}

$zipItem = Get-Item -LiteralPath $zipPath
$zipHash = Get-FileSha256 $zipPath
$sumsItem = Get-Item -LiteralPath $sumsPath
$sumsHash = Get-FileSha256 $sumsPath
$msiItem = $null
$msiHash = ""
if ($msiBuilt) {
    $msiItem = Get-Item -LiteralPath $msiPath
    $msiHash = Get-FileSha256 $msiPath
}
$zipName = Split-Path -Leaf $zipPath
$msiName = Split-Path -Leaf $msiPath
$commit = Get-GitCommit
if (-not $commit) { $commit = "unknown (git not available)" }
$today = (Get-Date).ToString("yyyy-MM-dd")
$notesApi = "``"

$filledLines = New-Object System.Collections.Generic.List[string]
foreach ($line in ($templateText -split "`r?`n")) {
    $trim = $line.Trim()
    if ($trim -match '^\*\*Version:\*\*') {
        $filledLines.Add("**Version:** $Version")
        continue
    }
    if ($trim -match '^\*\*Date / commit:\*\*') {
        $filledLines.Add("**Date / commit:** $today / $notesApi$commit$notesApi")
        continue
    }
    if ($trim -match '^\| `CRUCIBLE-portable-[^`]*\.zip` \|') {
        $filledLines.Add("| $notesApi$zipName$notesApi | $($zipItem.Length) | $notesApi$zipHash$notesApi |")
        continue
    }
    if ($trim -match '^\| `CRUCIBLE-[^`]*\.msi`') {
        if ($msiBuilt) {
            $filledLines.Add("| $notesApi$msiName$notesApi | $($msiItem.Length) | $notesApi$msiHash$notesApi |")
        }
        else {
            $filledLines.Add("| $notesApi$msiName$notesApi (optional) | - | not built in this run (``wix`` not found on PATH) |")
        }
        continue
    }
    if ($trim -match '^\| `SHA256SUMS\.txt` \(outer\) \|') {
        $filledLines.Add("| ${notesApi}SHA256SUMS.txt${notesApi} (outer) | $($sumsItem.Length) | $notesApi$sumsHash$notesApi |")
        continue
    }
    if ($trim -match '^\| Git commit \|') {
        $filledLines.Add("| Git commit | - | $notesApi$commit$notesApi |")
        continue
    }
    if ($trim -match '^\| Engine version') {
        $filledLines.Add("| Engine version (${notesApi}Cargo.toml${notesApi}) | - | $notesApi$Version$notesApi |")
        continue
    }
    $filledLines.Add($line)
}
[System.IO.File]::WriteAllText($notesCopy, (($filledLines.ToArray() -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))

if (-not (Test-Path -LiteralPath $notesCopy -PathType Leaf)) { Fail-Step "f" ("the RELEASE_NOTES.md copy was not written: {0}" -f $notesCopy) }
$templateHashAfter = Get-FileSha256 $notesTemplate
if ($templateHashAfter -ne $templateHashBefore) {
    Fail-Step "f" "the versioned RELEASE_NOTES.md changed while filling the copy (it must never be modified)"
}
$copyText = Get-Content -LiteralPath $notesCopy -Raw -Encoding UTF8
$todoLines = @()
foreach ($l in ($copyText -split "`r?`n")) {
    if ($l -match '^\|' -and $l -match 'TODO') { $todoLines += $l.Trim() }
}
if ($todoLines.Count -gt 0) {
    Fail-Step "f" ("the RELEASE_NOTES.md copy still has TODO cells: " + (($todoLines | Select-Object -First 5) -join " | "))
}
if (($copyText -notmatch [regex]::Escape($zipHash)) -or ($copyText -notmatch [regex]::Escape($sumsHash))) {
    Fail-Step "f" "the RELEASE_NOTES.md copy does not contain the computed ZIP or SHA256SUMS.txt hash"
}
Add-StepResult "f" "PASS" ("hashes table filled in the copy {0} (ZIP, MSI, SHA256SUMS.txt, commit, version); versioned template unchanged" -f $notesCopy)

# ---------------------------------------------------------------- (g) final report
Write-Log ""
Write-Log "make-release: final report"
Write-Log ("  version:        {0}" -f $Version)
Write-Log ("  git commit:     {0}" -f $commit)
Write-Log ("  output folder:  {0}" -f $outFull)
Write-Log "  artefacts:"
Write-Log ("    {0}  {1} bytes  SHA-256 {2}" -f $zipName, $zipItem.Length, $zipHash)
if ($msiBuilt) {
    Write-Log ("    {0}  {1} bytes  SHA-256 {2}" -f $msiName, $msiItem.Length, $msiHash)
}
else {
    Write-Log ("    {0}  not built (wix not found on PATH; optional)" -f $msiName)
}
Write-Log ("    SHA256SUMS.txt  {0} bytes  SHA-256 {1}" -f $sumsItem.Length, $sumsHash)
if (Test-Path -LiteralPath $notesCopy -PathType Leaf) {
    Write-Log ("    RELEASE_NOTES.md (copy)  {0} bytes" -f (Get-Item -LiteralPath $notesCopy).Length)
}
Write-Log ("  signing:        {0}" -f $(if ($signEnabled) { "executables and MSI signed with sign-test.ps1" } else { "unsigned (dev_unsigned); pass -Pfx and -Password to sign" }))
Write-Log "  steps:"
foreach ($s in $script:steps) {
    Write-Log ("    [{0}] ({1}) {2}" -f $s.status, $s.step, $s.detail)
}
$warnSteps = @($script:steps | Where-Object { $_.status -eq "WARN" })
if ($warnSteps.Count -gt 0) {
    Write-Log ("  warnings:       {0}" -f (($warnSteps | ForEach-Object { "(" + $_.step + ")" }) -join ", "))
}
Write-Log ("  report file:    {0}" -f $script:reportPath)
Write-Log "make-release: PASS"
Add-StepResult "g" "PASS" ("final report written to {0}" -f $script:reportPath)
Write-ReportFile
exit 0
