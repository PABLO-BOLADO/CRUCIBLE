#requires -Version 5.1
<#
.SYNOPSIS
Assemble the CRUCIBLE portable folder and ZIP from already-built parts (W8).

.DESCRIPTION
No compilation, no installer, no administrator rights, no registry, service,
firewall rule or network access. The script copies the compiled executables,
the prepared embedded Python runtime, verifier-py, vaultsim and a demo study
into a fixed layout, writes a portable config\crucible.toml with relative
paths, a SHA256SUMS.txt inside the folder and a ZIP with its own SHA256SUMS.txt
next to it.

Fixed layout of the folder:
  bin\                  crucible-ui.exe, crucible-engine.exe, crucible-cli.exe
  runtime\python\       prepared embedded Python (prepare-python-runtime.ps1)
  share\verifier-py\    Auditor 2 (verifier-py)
  share\vaultsim\       the simulated target test double
  demo\                 demo study (A_control by default), its design and vault.db
  config\               crucible.toml (portable, relative paths), roles.example.toml
  README-FIRST.txt      the quick start (copy of delivery\release\QUICKSTART.md)
  SHA256SUMS.txt        SHA-256 of every file in the folder

Default data root: "%LOCALAPPDATA%\CRUCIBLE\data", written as the marker
'%LOCALAPPDATA%\CRUCIBLE\data' in config\crucible.toml. The portable config
never uses a path relative to the working directory for the data root. The
engine host expands %VAR% markers and resolves every relative path against
the config file's directory (data_root, [source].path and the File identity
dsn/cde_file/sds_dir), writes config\roles.toml for the starting account and,
with [runtime].first_start_project = true, registers the declared project on
an empty data root; a missing or empty variable is an error. On a local
profile that folder is outside OneDrive and the other synchronised folders;
GATE 0 still refuses a data root inside a synced folder.

The demo study (A_control) and target design/vault (V_vault) are generated
with `python -m crucible_testdata` into a temporary folder when the generated
files are missing, and copied to demo\; the package never depends on a
machine that already has them. Pass -GeneratorPython to choose the
interpreter (default: testdata\.venv if present, else the embedded runtime,
else python on PATH).

Use -WhatIf or -DryRun to list every action (copy, mkdir, write, generate,
zip) without creating or changing anything. Inputs are still validated, so a
missing executable or runtime fails with a clear message.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\build-portable.ps1 `
  -UiExe C:\build\release\crucible-ui.exe `
  -EngineExe C:\build\release\crucible-engine.exe `
  -CliExe C:\build\release\crucible-cli.exe `
  -PythonRuntime C:\build\runtime-python
#>
[CmdletBinding(SupportsShouldProcess = $true, ConfirmImpact = 'Low')]
param(
    [Parameter(Mandatory = $true)][string]$EngineExe,
    [Parameter(Mandatory = $true)][string]$CliExe,
    [Parameter(Mandatory = $true)][string]$UiExe,
    [Parameter(Mandatory = $true)][string]$PythonRuntime,
    [string]$VerifierPy = "",
    [string]$Vaultsim = "",
    [string]$DemoStudy = "",
    [string]$DemoDesign = "",
    [string]$DemoVaultDb = "",
    [string]$GeneratorPython = "",
    [string]$Version = "",
    [string]$OutDir = "",
    [switch]$Force,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$script:dry = ($WhatIfPreference -or $DryRun)
$script:missing = New-Object System.Collections.Generic.List[string]

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))
if ($VerifierPy -eq "") { $VerifierPy = Join-Path $repoRoot "verifier-py" }
if ($Vaultsim -eq "") { $Vaultsim = Join-Path $repoRoot "testdata\vaultsim" }
if ($DemoStudy -eq "") { $DemoStudy = Join-Path $repoRoot "testdata\A_control" }
if ($DemoDesign -eq "") { $DemoDesign = Join-Path $repoRoot "testdata\V_vault" }

if ($OutDir -eq "") {
    $OutDir = Join-Path $repoRoot "delivery\release\CRUCIBLE-portable"
}
$OutDir = [System.IO.Path]::GetFullPath($OutDir)
$releaseDir = Split-Path -Parent $OutDir

if ($Version -eq "") {
    $cargoPath = Join-Path $repoRoot "Cargo.toml"
    if (Test-Path -LiteralPath $cargoPath -PathType Leaf) {
        $cargo = Get-Content -LiteralPath $cargoPath -Raw -Encoding UTF8
        $m = [regex]::Match($cargo, '(?m)^\s*version\s*=\s*"([^"]+)"')
        if ($m.Success) { $Version = $m.Groups[1].Value }
    }
    if ($Version -eq "") { $Version = "0.1.0" }
}
if ($Version -notmatch '^[0-9A-Za-z._-]+$') {
    [Console]::Error.WriteLine("build-portable: invalid -Version '$Version' (letters, digits, dot, dash, underscore only)")
    exit 2
}
if ($releaseDir -eq "" -or $releaseDir -eq $OutDir) {
    [Console]::Error.WriteLine("build-portable: -OutDir must be a folder inside a parent folder")
    exit 2
}
if ((Split-Path -Leaf $OutDir) -ne "CRUCIBLE-portable") {
    [Console]::Error.WriteLine(("build-portable: -OutDir must end in 'CRUCIBLE-portable' so the ZIP root folder has the fixed layout name (got {0})" -f $OutDir))
    exit 2
}
$zipPath = Join-Path $releaseDir ("CRUCIBLE-portable-{0}.zip" -f $Version)
$shaFile = Join-Path $releaseDir "SHA256SUMS.txt"
$quickStart = Join-Path $PSScriptRoot "QUICKSTART.md"

function Require-File([string]$label, [string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        $script:missing.Add(("{0} not found: {1}" -f $label, $path))
    }
}

function Require-Dir([string]$label, [string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Container)) {
        $script:missing.Add(("{0} not found: {1}" -f $label, $path))
    }
}

# ---------------------------------------------------------------- validation
Require-File "UI executable (-UiExe)" $UiExe
Require-File "engine executable (-EngineExe)" $EngineExe
Require-File "CLI executable (-CliExe)" $CliExe
Require-Dir "Python runtime (-PythonRuntime)" $PythonRuntime
if (Test-Path -LiteralPath $PythonRuntime -PathType Container) {
    Require-File "embedded Python (python.exe in -PythonRuntime)" (Join-Path $PythonRuntime "python.exe")
}
Require-Dir "verifier-py (-VerifierPy)" $VerifierPy
Require-Dir "vaultsim (-Vaultsim)" $Vaultsim
if (Test-Path -LiteralPath $Vaultsim -PathType Container) {
    Require-File "vaultsim package (vaultsim\__init__.py in -Vaultsim)" (Join-Path $Vaultsim "vaultsim\__init__.py")
}
Require-File "quick start document" $quickStart

# Demo study: generated files are not committed (source/ and vault.db are
# regenerated). When any of them is missing, build-portable generates both
# V_vault and A_control into a temporary folder and copies them to demo\.
$needDemoStudy = -not (Test-Path -LiteralPath (Join-Path $DemoStudy "source\package.json") -PathType Leaf)
$needDemoDesign = -not (Test-Path -LiteralPath (Join-Path $DemoDesign "cde.json") -PathType Leaf) -or -not (Test-Path -LiteralPath (Join-Path $DemoDesign "sites.csv") -PathType Leaf)
$needDemoVault = ($DemoVaultDb -eq "") -and -not (Test-Path -LiteralPath (Join-Path $DemoDesign "vault.db") -PathType Leaf)
$generateDemo = $needDemoStudy -or $needDemoDesign -or $needDemoVault

if ($generateDemo) {
    if ($GeneratorPython -eq "") {
        $venvPython = Join-Path $repoRoot "testdata\.venv\Scripts\python.exe"
        if (Test-Path -LiteralPath $venvPython -PathType Leaf) {
            $GeneratorPython = $venvPython
        }
        else {
            $found = Get-Command "python.exe" -ErrorAction SilentlyContinue
            if ($found) {
                $GeneratorPython = $found.Source
            }
            elseif (Test-Path -LiteralPath (Join-Path $PythonRuntime "python.exe") -PathType Leaf) {
                $GeneratorPython = Join-Path $PythonRuntime "python.exe"
            }
        }
    }
    if ($GeneratorPython -ne "" -and -not (Test-Path -LiteralPath $GeneratorPython -PathType Leaf)) {
        $found = Get-Command $GeneratorPython -ErrorAction SilentlyContinue
        if ($found) { $GeneratorPython = $found.Source }
    }
    if ($GeneratorPython -eq "") {
        $script:missing.Add("generator Python not found (pass -GeneratorPython; testdata\.venv\Scripts\python.exe is the usual interpreter)")
    }
    elseif (-not (Test-Path -LiteralPath $GeneratorPython -PathType Leaf)) {
        $script:missing.Add(("generator Python (-GeneratorPython) not found: {0}" -f $GeneratorPython))
    }
    foreach ($genFile in @("testdata\gen\crucible_testdata\__main__.py", "testdata\gen\crucible_testdata\sets\v_vault.py", "testdata\gen\crucible_testdata\sets\a_control\__init__.py")) {
        Require-File "test-data generator ($genFile)" (Join-Path $repoRoot $genFile)
    }
}
else {
    Require-Dir "demo study (-DemoStudy)" $DemoStudy
    if (Test-Path -LiteralPath $DemoStudy -PathType Container) {
        Require-File "demo mapping template" (Join-Path $DemoStudy "template\mapping_template.json")
        Require-File "demo rulepack seed" (Join-Path $DemoStudy "template\rulepack_seed.json")
        Require-File "demo study bindings" (Join-Path $DemoStudy "template\study_bindings.json")
        Require-File "demo sites.csv" (Join-Path $DemoStudy "sites.csv")
        Require-Dir "demo design_changes" (Join-Path $DemoStudy "design_changes")
    }
    Require-Dir "demo target design (-DemoDesign)" $DemoDesign
    if (Test-Path -LiteralPath $DemoDesign -PathType Container) {
        Require-File "demo target cde.json" (Join-Path $DemoDesign "cde.json")
        Require-File "demo target sites.csv" (Join-Path $DemoDesign "sites.csv")
    }
    if ($DemoVaultDb -ne "") {
        Require-File "demo vault database (-DemoVaultDb)" $DemoVaultDb
    }
}

if ($script:missing.Count -gt 0) {
    [Console]::Error.WriteLine("build-portable: cannot assemble the portable package:")
    foreach ($item in $script:missing) { [Console]::Error.WriteLine("  - " + $item) }
    [Console]::Error.WriteLine("Build the executables and runtime first (see delivery\install\BUILD_BUNDLE.md) or pass the right -EngineExe/-CliExe/-UiExe/-PythonRuntime paths.")
    exit 2
}

if (Test-Path -LiteralPath $OutDir -PathType Container) {
    $existing = @(Get-ChildItem -LiteralPath $OutDir -Force)
    if ($existing.Count -gt 0 -and -not $Force) {
        [Console]::Error.WriteLine(("build-portable: output folder already exists and is not empty: {0} (pass -Force to replace it)" -f $OutDir))
        exit 2
    }
}
if (Test-Path -LiteralPath $OutDir -PathType Leaf) {
    [Console]::Error.WriteLine(("build-portable: output path exists and is a file: {0}" -f $OutDir))
    exit 2
}
if ((Test-Path -LiteralPath $zipPath) -and -not $Force) {
    [Console]::Error.WriteLine(("build-portable: ZIP already exists: {0} (pass -Force to replace it)" -f $zipPath))
    exit 2
}

$projectId = "prj_demo"
$demoTemp = Join-Path ([System.IO.Path]::GetTempPath()) ("crucible-portable-demo-" + [guid]::NewGuid().ToString("N"))
$EffectiveDemoStudy = $DemoStudy
$EffectiveDemoDesign = $DemoDesign
$EffectiveDemoVault = if ($DemoVaultDb -ne "") { $DemoVaultDb } else { Join-Path $DemoDesign "vault.db" }

# ---------------------------------------------------------------- planning helpers
function Get-FileSha256([string]$path) {
    # .NET hasher: Get-FileHash lives in Microsoft.PowerShell.Utility, which Windows
    # PowerShell 5.1 started without a profile from a PowerShell 7 host can fail to
    # autoload (it resolves the PowerShell 7 copy of the module first).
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

function Plan([string]$action) {
    if ($script:dry) { Write-Output ("PLAN: " + $action) }
    else { Write-Output ("  " + $action) }
}

function Ensure-Dir([string]$path) {
    if ($script:dry) { Plan ("create directory " + $path); return }
    if (-not (Test-Path -LiteralPath $path -PathType Container)) {
        New-Item -ItemType Directory -Path $path -Force | Out-Null
    }
}

function Copy-One([string]$src, [string]$dst) {
    if ($script:dry) { Plan ("copy file " + $src + " -> " + $dst); return }
    $parent = Split-Path -Parent $dst
    if ($parent -and -not (Test-Path -LiteralPath $parent -PathType Container)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    Copy-Item -LiteralPath $src -Destination $dst -Force
}

function Get-TreeFiles([string]$rootDir, [string[]]$excludeDirNames) {
    $result = @()
    $rootFull = [System.IO.Path]::GetFullPath($rootDir)
    foreach ($f in Get-ChildItem -LiteralPath $rootFull -Recurse -File) {
        $rel = $f.FullName.Substring($rootFull.Length).TrimStart('\', '/')
        if ($f.Extension -eq ".pyc") { continue }
        $parts = $rel -split '[\\/]'
        $skip = $false
        for ($i = 0; $i -lt $parts.Length - 1; $i++) {
            if ($excludeDirNames -contains $parts[$i]) { $skip = $true; break }
        }
        if ($skip) { continue }
        $result += [pscustomobject]@{ FullName = $f.FullName; Relative = ($rel -replace '\\', '/') }
    }
    return $result
}

function Copy-Tree([string]$srcDir, [string]$dstDir, [string[]]$excludeDirNames = @("__pycache__", ".venv", "variants")) {
    if ($script:dry -and -not (Test-Path -LiteralPath $srcDir -PathType Container)) {
        Plan ("copy directory " + $srcDir + " -> " + $dstDir + " (generated by this script)")
        return
    }
    $files = @(Get-TreeFiles $srcDir $excludeDirNames)
    foreach ($f in $files) {
        $dst = Join-Path $dstDir ($f.Relative -replace '/', '\')
        Copy-One $f.FullName $dst
    }
    if ($files.Count -eq 0) { Plan ("copy directory " + $srcDir + " -> " + $dstDir + " (no files)") }
}

function Write-Text([string]$path, [string]$text) {
    if ($script:dry) { Plan ("write file " + $path); return }
    $parent = Split-Path -Parent $path
    if ($parent -and -not (Test-Path -LiteralPath $parent -PathType Container)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    $clean = $text -replace "`r`n", "`n"
    [System.IO.File]::WriteAllText($path, $clean, (New-Object System.Text.UTF8Encoding($false)))
}

# ---------------------------------------------------------------- actions
if ($script:dry) {
    Write-Output ("build-portable: DRY RUN (no file will be created or changed) version {0}" -f $Version)
    Write-Output ("source root: {0}" -f $repoRoot)
    Write-Output ("output folder: {0}" -f $OutDir)
    Write-Output ("output ZIP: {0}" -f $zipPath)
    Write-Output ("ZIP checksum list: {0}" -f $shaFile)
    Write-Output "default data root: %LOCALAPPDATA%\CRUCIBLE\data (marker in config\crucible.toml; expanded by the engine)"
}
else {
    Write-Output ("build-portable: version {0}" -f $Version)
    if (Test-Path -LiteralPath $OutDir) {
        Remove-Item -LiteralPath $OutDir -Recurse -Force
    }
}

Ensure-Dir $OutDir
Ensure-Dir (Join-Path $OutDir "bin")
Ensure-Dir (Join-Path $OutDir "runtime")
Ensure-Dir (Join-Path $OutDir "share")
Ensure-Dir (Join-Path $OutDir "demo")
Ensure-Dir (Join-Path $OutDir "config")

Copy-One $UiExe (Join-Path $OutDir "bin\crucible-ui.exe")
Copy-One $EngineExe (Join-Path $OutDir "bin\crucible-engine.exe")
Copy-One $CliExe (Join-Path $OutDir "bin\crucible-cli.exe")
Copy-Tree $PythonRuntime (Join-Path $OutDir "runtime\python") @("__pycache__")
Copy-Tree $VerifierPy (Join-Path $OutDir "share\verifier-py") @("__pycache__", ".venv")
Copy-Tree $Vaultsim (Join-Path $OutDir "share\vaultsim") @("__pycache__", ".venv")

# Demo study: generate A_control and V_vault into a temporary folder when the
# generated files are missing (a clean checkout has neither source/ nor
# vault.db). The generator writes <CRUCIBLE_TESTDATA_OUT>/<set>.
$generatedTemp = $false
if ($generateDemo) {
    $genPyPath = Join-Path $repoRoot "testdata\gen"
    $genVaultsim = Join-Path $repoRoot "testdata\vaultsim"
    $genPythonPath = $genPyPath + ";" + $genVaultsim
    if ($script:dry) {
        Plan ("create temporary directory " + $demoTemp)
        Plan ("run: `"{0}`" -m crucible_testdata V_vault (CRUCIBLE_TESTDATA_OUT={1}, PYTHONPATH={2})" -f $GeneratorPython, $demoTemp, $genPythonPath)
        Plan ("run: `"{0}`" -m crucible_testdata A_control (CRUCIBLE_TESTDATA_OUT={1}, PYTHONPATH={2})" -f $GeneratorPython, $demoTemp, $genPythonPath)
    }
    else {
        New-Item -ItemType Directory -Path $demoTemp -Force | Out-Null
        $generatedTemp = $true
        $oldOut = $env:CRUCIBLE_TESTDATA_OUT
        $oldPy = $env:PYTHONPATH
        try {
            $env:CRUCIBLE_TESTDATA_OUT = $demoTemp
            $env:PYTHONPATH = $genPythonPath
            foreach ($setName in @("V_vault", "A_control")) {
                & $GeneratorPython -m crucible_testdata $setName
                if ($LASTEXITCODE -ne 0) {
                    throw ("crucible_testdata {0} failed with exit code {1}" -f $setName, $LASTEXITCODE)
                }
            }
        }
        finally {
            $env:CRUCIBLE_TESTDATA_OUT = $oldOut
            $env:PYTHONPATH = $oldPy
        }
        foreach ($genMust in @("A_control\source\package.json", "A_control\template\mapping_template.json", "A_control\sites.csv", "V_vault\cde.json", "V_vault\sites.csv", "V_vault\vault.db")) {
            if (-not (Test-Path -LiteralPath (Join-Path $demoTemp $genMust) -PathType Leaf)) {
                [Console]::Error.WriteLine(("build-portable: the test-data generator did not produce {0} in the temporary folder" -f $genMust))
                exit 2
            }
        }
    }
    $EffectiveDemoStudy = Join-Path $demoTemp "A_control"
    $EffectiveDemoDesign = Join-Path $demoTemp "V_vault"
    if ($DemoVaultDb -eq "") {
        $EffectiveDemoVault = Join-Path $demoTemp "V_vault\vault.db"
    }
}

# Copy the demo study (A_control), its target design and its vault.
Copy-Tree $EffectiveDemoStudy (Join-Path $OutDir "demo\study") @("__pycache__", ".venv", "variants", "upstream", "work")
Copy-One (Join-Path $EffectiveDemoDesign "cde.json") (Join-Path $OutDir "demo\design\cde.json")
Copy-One (Join-Path $EffectiveDemoDesign "sites.csv") (Join-Path $OutDir "demo\design\sites.csv")
$demoVaultOut = Join-Path $OutDir "demo\vault.db"
if ($script:dry) {
    Copy-One $EffectiveDemoVault $demoVaultOut
}
else {
    if (-not (Test-Path -LiteralPath $EffectiveDemoVault -PathType Leaf)) {
        [Console]::Error.WriteLine(("build-portable: demo vault database not found: {0}" -f $EffectiveDemoVault))
        exit 2
    }
    Copy-One $EffectiveDemoVault $demoVaultOut
}

# Derive project.mapping_template (<profile>/<name>@<version>) from the demo template.
$tplPath = Join-Path $EffectiveDemoStudy "template\mapping_template.json"
if (Test-Path -LiteralPath $tplPath -PathType Leaf) {
    try {
        $tplText = Get-Content -LiteralPath $tplPath -Raw -Encoding UTF8
    }
    catch {
        [Console]::Error.WriteLine(("build-portable: cannot read the demo mapping template {0}: {1}" -f $tplPath, $_.Exception.Message))
        exit 2
    }
    # Read only the top-level scalar identity fields with anchored regular expressions:
    # the template carries nested objects with keys that differ only in case ("IN"/"in"),
    # which Windows PowerShell's ConvertFrom-Json refuses.
    $templateId = [regex]::Match($tplText, '(?m)^  "template"\s*:\s*"([^"]+)"').Groups[1].Value
    $templateVersion = [regex]::Match($tplText, '(?m)^  "version"\s*:\s*(\d+)').Groups[1].Value
    $sourceProfile = [regex]::Match($tplText, '(?m)^  "source_profile"\s*:\s*"([^"]+)"').Groups[1].Value
    if ($templateId -eq "" -or $templateVersion -eq "" -or $sourceProfile -eq "") {
        [Console]::Error.WriteLine(("build-portable: {0} lacks top-level template identity fields (template, version, source_profile)" -f $tplPath))
        exit 2
    }
    $mappingTemplate = "{0}@{1}" -f $templateId, $templateVersion
}
elseif ($script:dry -and $generateDemo) {
    Plan ("derive project.mapping_template and source_profile from " + (Join-Path $EffectiveDemoStudy "template\mapping_template.json") + " once generated")
    $mappingTemplate = "<generated>"
    $sourceProfile = "<generated>"
}
else {
    [Console]::Error.WriteLine(("build-portable: demo mapping template not found: {0}" -f $tplPath))
    exit 2
}

if ($generatedTemp) {
    Remove-Item -LiteralPath $demoTemp -Recurse -Force -ErrorAction SilentlyContinue
}

# Portable crucible.toml: the data root is the %LOCALAPPDATA% marker, the
# study and target paths are relative to this file.
$configText = @"
# CRUCIBLE portable configuration (generated by delivery/release/build-portable.ps1).
#
# Portable plug-and-play configuration. The engine host expands %VAR% markers
# and resolves every relative path against the directory of this file (never
# the working directory): data_root, [source].path and, in File identities,
# dsn, cde_file and sds_dir; the [study] paths resolve against this file too.
# A variable that is not set or is empty is an error, never a literal folder
# name. first_start_project registers the declared project on an empty data
# root; see README-FIRST.txt.
#
# data_root uses the %LOCALAPPDATA% marker: on a local user profile it is
# outside OneDrive and other synchronised folders. Never point it at a
# synchronised folder (OneDrive, Dropbox, Google Drive, iCloud): GATE 0 refuses
# it and real data must not sync.
#
# This is a portable/demo configuration: binaries are unsigned (allow_dev_unsigned)
# and the three GATE 0 security keys keep their required value (the engine
# refuses a configuration that turns any of them off, and GATE 0 checks the
# volume BitLocker state whatever the file says). The demo project is registered
# and opens on any local folder; a run needs GATE 0 green, which includes a
# BitLocker-encrypted data-root volume.
schema = "crucible.config.v1"

[semantics]
rows_per_block = 1000000
max_manual_review_records = 50
max_decisions_per_run = 120
tau_auto_bp = 3500
s_min_assign_bp = 4000
max_null_rate_required_bp = 500
v_sample_rows = 100000
rule_coverage_min_bp = 9500
max_new_items_per_study = 10
unicode_version = "18.0.0"
tzdb_version = "2025b"

[source]
encoding = "utf-8"
timezone = "Europe/Madrid"
path = '..\demo\study\source'

[runtime]
project = "$projectId"
data_root = '%LOCALAPPDATA%\CRUCIBLE\data'
n_workers = 0
batch_rows = 65536
worker_mem_bytes = 2147483648
coordinator_mem_bytes = 1073741824
profile_mem_bytes = 1073741824
oom_max_halvings = 4
max_bytes_per_block = 268435456
min_free_disk_bytes = 21474836480
availability_mode = "hold"
inactivity_lock_minutes = 10
first_start_project = true

[runtime.security]
require_bitlocker = true
require_firewall_block = true
disallow_synced_data_root = true
allow_dev_unsigned = true

[project]
idempotency_domain = "$projectId x vaultsim-demo"
target_application = "vault-edc"
sink = "sink_edc_migrator_package"
source_profile = "$sourceProfile"
source_profile_version = 1
mapping_template = "$mappingTemplate"

[project.identity_prod]
kind = "File"
dsn = '..\demo\vault.db'
api_version = "26.1"
hosts = []

[project.identity_prod.extra]
study = "$projectId"
cde_file = '..\demo\design\cde.json'

[project.identity_test]
kind = "File"
dsn = '..\demo\vault.db'
api_version = "26.1"
hosts = []

[project.identity_test.extra]
study = "$projectId"
environment = "test"
cde_file = '..\demo\design\cde.json'

[study]
template = '..\demo\study\template\mapping_template.json'
rulepack_seed = '..\demo\study\template\rulepack_seed.json'
bindings = '..\demo\study\template\study_bindings.json'
design = '..\demo\design\cde.json'
sites = '..\demo\study\sites.csv'
design_changes = '..\demo\study\design_changes'
source_system = "CRUCIBLE"
target_kind = "simulated"
target_python = '..\runtime\python\python.exe'
target_module = "vaultsim"
target_pythonpath = '..\share\vaultsim'
target_db = '..\demo\vault.db'
"@
Write-Text (Join-Path $OutDir "config\crucible.toml") $configText

$rolesExample = Join-Path $repoRoot "delivery\install\roles.example.toml"
if (Test-Path -LiteralPath $rolesExample -PathType Leaf) {
    Copy-One $rolesExample (Join-Path $OutDir "config\roles.example.toml")
}

# README-FIRST.txt is the quick start document.
if ($script:dry) {
    Plan ("write file " + (Join-Path $OutDir "README-FIRST.txt") + " (copy of " + $quickStart + ")")
}
else {
    $quickText = Get-Content -LiteralPath $quickStart -Raw -Encoding UTF8
    Write-Text (Join-Path $OutDir "README-FIRST.txt") $quickText
}

# Inner SHA256SUMS.txt (every file in the folder, except itself), then the ZIP.
$sumsInner = Join-Path $OutDir "SHA256SUMS.txt"
if ($script:dry) {
    Plan ("write file " + $sumsInner + " (SHA-256 of every file in the folder)")
    Plan ("compress " + $OutDir + " -> " + $zipPath)
    Plan ("write file " + $shaFile + " (SHA-256 of " + (Split-Path -Leaf $zipPath) + ")")
    Write-Output "build-portable: dry run complete; nothing was created or modified."
    exit 0
}

$lines = New-Object System.Collections.Generic.List[string]
$allFiles = Get-ChildItem -LiteralPath $OutDir -Recurse -File | Sort-Object FullName
foreach ($f in $allFiles) {
    if ($f.FullName -eq $sumsInner) { continue }
    $rel = $f.FullName.Substring($OutDir.Length).TrimStart('\', '/') -replace '\\', '/'
    $hash = Get-FileSha256 $f.FullName
    $lines.Add(("{0}  {1}" -f $hash, $rel))
}
[System.IO.File]::WriteAllText($sumsInner, (($lines.ToArray() -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))

if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
Compress-Archive -Path $OutDir -DestinationPath $zipPath -CompressionLevel Optimal
if (-not (Test-Path -LiteralPath $zipPath -PathType Leaf)) {
    [Console]::Error.WriteLine(("build-portable: the ZIP was not written: {0}" -f $zipPath))
    exit 2
}
$zipHash = Get-FileSha256 $zipPath
[System.IO.File]::WriteAllText($shaFile, ("{0}  {1}`n" -f $zipHash, (Split-Path -Leaf $zipPath)), (New-Object System.Text.UTF8Encoding($false)))

Write-Output ("build-portable: folder ready: {0}" -f $OutDir)
Write-Output ("build-portable: ZIP ready: {0} ({1} bytes, SHA-256 {2})" -f $zipPath, (Get-Item -LiteralPath $zipPath).Length, $zipHash)
Write-Output ("build-portable: checksum list: {0}" -f $shaFile)
Write-Output "build-portable: default data root: %LOCALAPPDATA%\CRUCIBLE\data (marker in config\crucible.toml; expanded by the engine)"
