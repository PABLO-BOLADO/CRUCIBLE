# CRUCIBLE — harvest a CRUCIBLE-portable folder into BundleFiles.wxs (WiX v5).
#
# Reads every file of the folder produced by delivery/release/build-portable.ps1 and writes a
# deterministic WiX fragment: one Component per file, one Directory per folder, a ComponentGroup
# Id="BundleFiles" referenced by Package.wxs. File and Component Ids are derived from the
# folder-relative path:
#   bin\crucible-engine.exe  ->  File Id F_bin_crucible_engine_exe, Component Id C_bin_crucible_engine_exe
# Package.wxs references the UI File Id for the Start Menu shortcut, so the folder must contain
# bin\crucible-ui.exe.
#
# The expected layout is the portable one (same relative paths the MSI installs):
#   bin\, runtime\python\, share\verifier-py\, share\vaultsim\, demo\, config\,
#   README-FIRST.txt, SHA256SUMS.txt
# The portable config\crucible.toml must carry the marker data_root = '%LOCALAPPDATA%\CRUCIBLE\data'.
# A previous production bundle (BUNDLE.json from `cargo xtask bundle`) is still accepted; it must
# contain BUNDLE.json and the three executables.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File harvest-bundle.ps1 -BundleDir C:\build\CRUCIBLE-portable -OutFile BundleFiles.wxs
#
# Read-only with respect to the folder; writes only OutFile (default: BundleFiles.wxs next to this script).

param(
    [Parameter(Mandatory = $true)][string]$BundleDir,
    [string]$OutFile = ""
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $BundleDir -PathType Container)) {
    Write-Error "BundleDir not found: $BundleDir"
    exit 2
}
if (-not $OutFile) { $OutFile = Join-Path $PSScriptRoot "BundleFiles.wxs" }

$portableConfig = Join-Path $BundleDir "config\crucible.toml"
$isPortable = Test-Path -LiteralPath $portableConfig -PathType Leaf
if ($isPortable) {
    $required = @(
        "bin\crucible-engine.exe",
        "bin\crucible-cli.exe",
        "bin\crucible-ui.exe",
        "config\crucible.toml",
        "config\roles.example.toml",
        "README-FIRST.txt",
        "SHA256SUMS.txt",
        "runtime\python\python.exe",
        "share\verifier-py\crucible_verifier\__init__.py",
        "share\vaultsim\vaultsim\__init__.py",
        "demo\vault.db",
        "demo\design\cde.json",
        "demo\design\sites.csv",
        "demo\study\source\package.json",
        "demo\study\template\mapping_template.json"
    )
    foreach ($rel in $required) {
        if (-not (Test-Path -LiteralPath (Join-Path $BundleDir $rel) -PathType Leaf)) {
            [Console]::Error.WriteLine(("harvest-bundle: CRUCIBLE-portable layout is missing {0} (build the folder with delivery\release\build-portable.ps1): {1}" -f $rel, $BundleDir))
            exit 2
        }
    }
    $configText = Get-Content -LiteralPath $portableConfig -Raw -Encoding UTF8
    $m = [regex]::Match($configText, '(?m)^\s*data_root\s*=\s*[''"]?([^''"\r\n]*)')
    if (-not $m.Success -or ($m.Groups[1].Value.Trim() -notmatch '^%LOCALAPPDATA%\\CRUCIBLE\\data$')) {
        [Console]::Error.WriteLine(("harvest-bundle: CRUCIBLE-portable config\crucible.toml must set data_root = '%LOCALAPPDATA%\CRUCIBLE\data' (got '{0}'): {1}" -f $m.Groups[1].Value, $portableConfig))
        exit 2
    }
}
else {
    $required = @("BUNDLE.json", "bin\crucible-engine.exe", "bin\crucible-cli.exe", "bin\crucible-ui.exe")
    foreach ($rel in $required) {
        if (-not (Test-Path -LiteralPath (Join-Path $BundleDir $rel) -PathType Leaf)) {
            [Console]::Error.WriteLine(("harvest-bundle: the folder is neither a CRUCIBLE-portable layout (config\crucible.toml) nor a production bundle (BUNDLE.json); missing {0}: {1}" -f $rel, $BundleDir))
            exit 2
        }
    }
}

function Escape-Xml([string]$Text) {
    return $Text.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;").Replace('"', "&quot;")
}

function Get-StableGuid([string]$Key) {
    $md5 = [System.Security.Cryptography.MD5]::Create()
    try {
        $bytes = $md5.ComputeHash([System.Text.Encoding]::UTF8.GetBytes("crucible-msi:" + $Key))
    }
    finally {
        $md5.Dispose()
    }
    $hex = ($bytes | ForEach-Object { $_.ToString("x2") }) -join ""
    return "{" + $hex.Substring(0, 8) + "-" + $hex.Substring(8, 4) + "-" + $hex.Substring(12, 4) + "-" +
    $hex.Substring(16, 4) + "-" + $hex.Substring(20, 12) + "}"
}

function Get-SafeId([string]$Rel) {
    $safe = ($Rel -replace "[^A-Za-z0-9]", "_")
    # Windows Installer identifiers are at most 72 characters (F_/C_/D_ prefix included). A long
    # relative path (tzdata zoneinfo files, for instance) keeps a readable prefix and a stable
    # 8-hex fingerprint of the path, so the Id is still deterministic and unique.
    if ($safe.Length -gt 70) {
        $md5 = [System.Security.Cryptography.MD5]::Create()
        try {
            $bytes = $md5.ComputeHash([System.Text.Encoding]::UTF8.GetBytes("crucible-msi-id:" + $Rel))
        }
        finally {
            $md5.Dispose()
        }
        $hex = ($bytes | ForEach-Object { $_.ToString("x2") }) -join ""
        return ($safe.Substring(0, 60) + "_" + $hex.Substring(0, 8))
    }
    return $safe
}

$root = (Resolve-Path -LiteralPath $BundleDir).Path.TrimEnd('\')
$files = @(Get-ChildItem -LiteralPath $root -Recurse -File -Force | Sort-Object FullName)
# Backslash and hyphen collapse to the same underscore: tzdata ships both "GMT+0" and "GMT-0", so the
# sanitized name can repeat. The second path that would take an Id already in use gets a stable
# 8-hex fingerprint of its path appended instead of colliding.
$script:usedBases = New-Object 'System.Collections.Generic.HashSet[string]' ([System.StringComparer]::OrdinalIgnoreCase)
function Get-UniqueBase([string]$Rel) {
    $base = Get-SafeId $Rel
    if (-not $script:usedBases.Add($base)) {
        $md5 = [System.Security.Cryptography.MD5]::Create()
        try {
            $bytes = $md5.ComputeHash([System.Text.Encoding]::UTF8.GetBytes("crucible-msi-id:" + $Rel))
        }
        finally {
            $md5.Dispose()
        }
        $hex = ($bytes | ForEach-Object { $_.ToString("x2") }) -join ""
        $base = $base.Substring(0, [Math]::Min($base.Length, 60)) + "_" + $hex.Substring(0, 8)
        [void]$script:usedBases.Add($base)
    }
    return $base
}

$entries = @()
foreach ($f in $files) {
    $rel = $f.FullName.Substring($root.Length).TrimStart('\')
    $relPosix = $rel -replace '\\', '/'
    $base = Get-UniqueBase $rel
    $entries += [pscustomobject]@{
        rel         = $rel
        relPosix    = $relPosix
        safe        = $base
        folder      = (Split-Path -Parent $rel)
        fileId      = "F_" + $base
        componentId = "C_" + $base
        guid        = (Get-StableGuid $relPosix)
        size        = $f.Length
    }
}

$sb = New-Object System.Text.StringBuilder
[void]$sb.AppendLine('<?xml version="1.0" encoding="utf-8"?>')
[void]$sb.AppendLine("<!-- GENERATED by harvest-bundle.ps1 from the bundle folder; do not edit by hand. -->")
[void]$sb.AppendLine('<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs">')
[void]$sb.AppendLine('  <Fragment>')
[void]$sb.AppendLine('    <DirectoryRef Id="INSTALLFOLDER">')

# Emit one Directory element per folder, nested by path.
$dirIds = @{}
$allFolders = New-Object System.Collections.Generic.List[string]
foreach ($e in $entries) {
    if ($e.folder) {
        $parts = $e.folder.Split('\')
        $acc = ""
        foreach ($part in $parts) {
            $acc = if ($acc) { $acc + "\" + $part } else { $part }
            if (-not $allFolders.Contains($acc)) { $allFolders.Add($acc) }
        }
    }
}

function Get-DirectoryId([string]$Folder) {
    if (-not $Folder) { return "INSTALLFOLDER" }
    if (-not $script:dirIds.ContainsKey($Folder)) {
        $script:dirIds[$Folder] = "D_" + (Get-UniqueBase $Folder)
    }
    return $script:dirIds[$Folder]
}

function Emit-Folder([string]$Folder, [int]$Depth) {
    $indent = "  " * ($Depth + 1)
    $own = @($entries | Where-Object { $_.folder -eq $Folder })
    foreach ($e in $own) {
        [void]$sb.AppendLine(($indent + '<Component Id="' + $e.componentId + '" Guid="' + $e.guid + '" Bitness="always64">'))
        [void]$sb.AppendLine(($indent + '  <File Id="' + $e.fileId + '" Source="$(var.BundleDir)\' +
                (Escape-Xml $e.rel) + '" KeyPath="yes" />'))
        [void]$sb.AppendLine(($indent + '</Component>'))
    }
    $children = @($allFolders | Where-Object {
            $parent = Split-Path -Parent $_
            if (-not $parent) { $Folder -eq "" } else { $parent -eq $Folder }
        } | Sort-Object)
    foreach ($child in $children) {
        $name = Split-Path -Leaf $child
        $dirId = Get-DirectoryId $child
        [void]$sb.AppendLine(($indent + '<Directory Id="' + $dirId + '" Name="' + (Escape-Xml $name) + '">'))
        Emit-Folder $child ($Depth + 1)
        [void]$sb.AppendLine(($indent + '</Directory>'))
    }
}

Emit-Folder "" 3
[void]$sb.AppendLine('    </DirectoryRef>')
[void]$sb.AppendLine('  </Fragment>')
[void]$sb.AppendLine('  <Fragment>')
[void]$sb.AppendLine('    <ComponentGroup Id="BundleFiles">')
foreach ($e in $entries) {
    [void]$sb.AppendLine('      <ComponentRef Id="' + $e.componentId + '" />')
}
[void]$sb.AppendLine('    </ComponentGroup>')
[void]$sb.AppendLine('  </Fragment>')
[void]$sb.AppendLine('</Wix>')

$outDir = Split-Path -Parent $OutFile
if ($outDir -and -not (Test-Path -LiteralPath $outDir)) { New-Item -ItemType Directory -Path $outDir -Force | Out-Null }
$utf8 = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($OutFile, $sb.ToString(), $utf8)
Write-Host ("Harvested {0} files ({1} folders) into {2}" -f $entries.Count, $allFolders.Count, $OutFile)
foreach ($must in @("F_bin_crucible_engine_exe", "F_bin_crucible_cli_exe", "F_bin_crucible_ui_exe")) {
    if (-not ($entries | Where-Object { $_.fileId -eq $must })) {
        Write-Error "Expected harvested File Id $must was not generated: check the folder bin\ names."
        exit 2
    }
}
if ($isPortable) { Write-Host "Layout: CRUCIBLE-portable (per-user MSI; data_root marker verified)" }
else { Write-Host "Layout: legacy production bundle (BUNDLE.json)" }
