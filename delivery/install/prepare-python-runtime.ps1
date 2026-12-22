# CRUCIBLE build-time helper: prepare an embedded CPython 3.12 runtime.
#
# Runs ONLY when the release operator executes it explicitly. It does not
# touch the machine (no registry, PATH, service or system-wide install); it
# only writes the directory given by -OutputDir. It performs NO download:
# download the official "Windows embeddable package (64-bit)" of CPython 3.12
# yourself and pass the zip and its SHA-256:
#
#   https://www.python.org/ftp/python/3.12.x/python-3.12.x-embed-amd64.zip
#
#   powershell -ExecutionPolicy Bypass -File prepare-python-runtime.ps1 `
#     -EmbeddableZip C:\downloads\python-3.12.x-embed-amd64.zip `
#     -Sha256 <sha256-of-the-zip-from-python.org> `
#     -OutputDir C:\build\runtime-python
#
# Then pass -OutputDir to `cargo xtask bundle --python-runtime <dir>`.
#
# What runs at runtime and what it imports:
#   verifier-py/crucible_verifier : Python standard library only (it carries
#       its own BLAKE3 in blake3.py); needs Python >= 3.11 for `tomllib`.
#   vaultsim/vaultsim             : Python standard library only (sqlite3,
#       csv, json, zoneinfo, ...).
# zoneinfo needs the IANA time-zone database, which Windows lacks: pass
#   -Requirements delivery\install\runtime-requirements.txt
# (one hashed package, tzdata). The script then runs
# `uv pip install --require-hashes --target <out>\Lib\site-packages`.
# testdata/requirements.lock holds hashes for the TEST-DATA GENERATORS
# (pytest, pandas, pyreadstat, numpy, faker, ...), not for the product.

param(
    [Parameter(Mandatory = $true)][string]$EmbeddableZip,
    [Parameter(Mandatory = $true)][string]$Sha256,
    [Parameter(Mandatory = $true)][string]$OutputDir,
    [string]$Requirements = ""
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $EmbeddableZip -PathType Leaf)) {
    Write-Error "EmbeddableZip not found: $EmbeddableZip"
    exit 2
}

$actual = (Get-FileHash -LiteralPath $EmbeddableZip -Algorithm SHA256).Hash.ToLower()
$expected = $Sha256.Replace(" ", "").Replace("-", "").ToLower()
if ($actual -ne $expected) {
    Write-Error "SHA-256 mismatch: expected $expected, got $actual. Refusing to use $EmbeddableZip."
    exit 2
}

if (Test-Path -LiteralPath $OutputDir) {
    # Only a directory this script wrote before (it holds python.exe), or an
    # empty one, is replaced. Anything else is refused: a mistyped -OutputDir
    # must not delete a folder that is not a runtime.
    $existing = @(Get-ChildItem -LiteralPath $OutputDir -Force)
    $isRuntime = Test-Path -LiteralPath (Join-Path $OutputDir "python.exe") -PathType Leaf
    if ($existing.Count -gt 0 -and -not $isRuntime) {
        Write-Error "OutputDir exists, is not empty and is not a Python runtime: $OutputDir. Refusing to delete it."
        exit 2
    }
    Remove-Item -LiteralPath $OutputDir -Recurse -Force
}
New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null

# Expand-Archive needs a .zip extension; copy to a temporary name if needed.
$tempZip = Join-Path ([System.IO.Path]::GetTempPath()) ("crucible-python-" + [guid]::NewGuid() + ".zip")
Copy-Item -LiteralPath $EmbeddableZip -Destination $tempZip
try {
    Expand-Archive -LiteralPath $tempZip -DestinationPath $OutputDir -Force
} finally {
    Remove-Item -LiteralPath $tempZip -Force -ErrorAction SilentlyContinue
}

if (-not (Test-Path -LiteralPath (Join-Path $OutputDir "python.exe"))) {
    Write-Error "The zip did not unpack python.exe into $OutputDir."
    exit 2
}

# The embeddable package ignores PYTHONPATH when a ._pth file is present; the
# engine passes the package directory through PYTHONPATH, so add the bundle's
# share paths relative to runtime\python (..\..\share\...) and enable site.
$pth = Get-ChildItem -LiteralPath $OutputDir -Filter "python*._pth" | Select-Object -First 1
if (-not $pth) {
    Write-Error "No python*._pth found in $OutputDir; is this the Windows embeddable package?"
    exit 2
}
$text = Get-Content -LiteralPath $pth.FullName -Raw
if ($text -notmatch "share\\verifier-py") {
    $text = $text.TrimEnd() + "`r`n..\..\share\verifier-py`r`n..\..\share\vaultsim`r`n"
}
if ($text -match "(?m)^#\s*import site\s*$") {
    $text = $text -replace "(?m)^#\s*import site\s*$", "import site"
}
Set-Content -LiteralPath $pth.FullName -Value $text -NoNewline -Encoding ASCII

if ($Requirements -ne "") {
    if (-not (Test-Path -LiteralPath $Requirements -PathType Leaf)) {
        Write-Error "Requirements file not found: $Requirements"
        exit 2
    }
    $site = Join-Path $OutputDir "Lib\site-packages"
    New-Item -ItemType Directory -Path $site -Force | Out-Null
    & uv pip install --require-hashes --target "$site" -r $Requirements
    if ($LASTEXITCODE -ne 0) {
        Write-Error "uv pip install failed"
        exit 2
    }
} else {
    Write-Output "No third-party wheels requested: verifier-py and vaultsim use only the standard library."
}

Write-Output "Prepared embedded Python runtime in $OutputDir (from $EmbeddableZip, SHA-256 verified)."
