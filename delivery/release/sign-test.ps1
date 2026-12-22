#requires -Version 5.1
<#
.SYNOPSIS
Sign CRUCIBLE executables and the MSI with a test certificate (.pfx) and verify the signatures.

.DESCRIPTION
Test signing only. Takes a password-protected PFX file and its password as a parameter; the
password is never read from a file, written to disk, echoed or logged. Every file is signed with
signtool.exe (/fd SHA256, no timestamp unless -TimestampUrl is given) and then verified with
`signtool verify /pa /v`.

If signtool.exe is not found the script stops with a clear message and instructions (Windows SDK
or a PATH that contains signtool). It never installs anything and never changes the certificate
store: the PFX is read into memory only to read its thumbprint for reporting.

For a self-signed test certificate the chain is not trusted on the machine unless the certificate
was added to the trusted roots/publishers. `signtool verify /pa` then fails even though the
signature is present. Pass -AllowUntrustedTestCertificate to accept a signature made by the PFX
certificate itself in that case (reported explicitly as untrusted); without that switch the
verification must pass the default policy.

Create a test certificate without touching the store with new-test-cert.ps1 in this folder.
Do not use a test certificate for the real release.

.PARAMETER Pfx
Path of the password-protected .pfx file (for example C:\sandbox\CRUCIBLE-test.pfx).

.PARAMETER Password
Password of the .pfx. Give it as a parameter; it is never stored or printed.

.PARAMETER Files
Files (.exe or .msi) or folders to sign. A folder contributes its *.exe and *.msi files and the
*.exe files of its bin\ subfolder. When omitted: delivery\release\CRUCIBLE-portable\bin\crucible-*.exe
and any CRUCIBLE-*.msi in delivery\release and delivery\release\out (when present).

.PARAMETER TimestampUrl
Optional RFC 3161 timestamp server (for example http://timestamp.digicert.com). Omit for an
offline test signature.

.PARAMETER AllowUntrustedTestCertificate
Accept a signature whose certificate chain is not trusted when the signer is the PFX certificate.

.PARAMETER DryRun
List the files and the signtool commands that would be run, without signing or verifying.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\sign-test.ps1 `
  -Pfx C:\sandbox\CRUCIBLE-test.pfx -Password "<the test password>" `
  -PortableDir C:\sandbox\CRUCIBLE-portable -Msi C:\sandbox\CRUCIBLE-0.1.0-x64.msi `
  -AllowUntrustedTestCertificate
#>
param(
    [Parameter(Mandatory = $true)][string]$Pfx,
    [Parameter(Mandatory = $true)][string]$Password,
    [string[]]$Files = @(),
    [string]$PortableDir = "",
    [string]$Msi = "",
    [string]$TimestampUrl = "",
    [switch]$AllowUntrustedTestCertificate,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"

function Fail([string]$message, [int]$code = 2) {
    [Console]::Error.WriteLine("sign-test: " + $message)
    exit $code
}

function Find-SignTool {
    $cmd = Get-Command "signtool.exe" -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $roots = @()
    if (${env:ProgramFiles(x86)}) { $roots += (Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin") }
    if ($env:ProgramFiles) { $roots += (Join-Path $env:ProgramFiles "Windows Kits\10\bin") }
    foreach ($root in $roots) {
        if (-not (Test-Path -LiteralPath $root -PathType Container)) { continue }
        $versions = @(Get-ChildItem -LiteralPath $root -Directory -ErrorAction SilentlyContinue | Sort-Object Name -Descending)
        foreach ($v in $versions) {
            $candidate = Join-Path $v.FullName "x64\signtool.exe"
            if (Test-Path -LiteralPath $candidate -PathType Leaf) { return $candidate }
        }
    }
    return $null
}

$signtool = Find-SignTool
if (-not $signtool) {
    Fail "signtool.exe not found. Install the Windows SDK (Signing Tools) or run from a Developer Command Prompt, then try again. Nothing was signed." 2
}

if (-not (Test-Path -LiteralPath $Pfx -PathType Leaf)) {
    Fail ("the PFX file was not found: {0}" -f $Pfx) 2
}
if ([string]::IsNullOrWhiteSpace($Password)) {
    Fail "the PFX password is empty; pass the password with -Password (never in a file)." 2
}

$repoRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot "..\.."))

function Expand-Input([string]$item) {
    $out = @()
    if (Test-Path -LiteralPath $item -PathType Container) {
        $folder = (Resolve-Path -LiteralPath $item).Path
        $out += @(Get-ChildItem -LiteralPath $folder -File -ErrorAction SilentlyContinue | Where-Object { $_.Extension -in @(".exe", ".msi") } | Sort-Object FullName | ForEach-Object { $_.FullName })
        $bin = Join-Path $folder "bin"
        if (Test-Path -LiteralPath $bin -PathType Container) {
            $out += @(Get-ChildItem -LiteralPath $bin -File -ErrorAction SilentlyContinue | Where-Object { $_.Extension -eq ".exe" } | Sort-Object FullName | ForEach-Object { $_.FullName })
        }
    }
    elseif (Test-Path -LiteralPath $item -PathType Leaf) {
        $full = (Resolve-Path -LiteralPath $item).Path
        if ($full -notmatch '\.(exe|msi)$') {
            Fail ("not an .exe or .msi file: {0}" -f $full) 2
        }
        $out += $full
    }
    else {
        Fail ("input not found: {0}" -f $item) 2
    }
    return $out
}

$targets = New-Object System.Collections.Generic.List[string]
$inputs = @($Files)
if ($PortableDir -ne "") { $inputs += $PortableDir }
if ($Msi -ne "") { $inputs += $Msi }
if ($inputs.Count -eq 0) {
    $portableBin = Join-Path $repoRoot "delivery\release\CRUCIBLE-portable\bin"
    if (Test-Path -LiteralPath $portableBin -PathType Container) {
        foreach ($exe in @("crucible-ui.exe", "crucible-engine.exe", "crucible-cli.exe")) {
            $p = Join-Path $portableBin $exe
            if (Test-Path -LiteralPath $p -PathType Leaf) { $inputs += $p }
        }
    }
    foreach ($dir in @((Join-Path $repoRoot "delivery\release"), (Join-Path $repoRoot "delivery\release\out"))) {
        if (Test-Path -LiteralPath $dir -PathType Container) {
            foreach ($m in Get-ChildItem -LiteralPath $dir -Filter "CRUCIBLE-*.msi" -File -ErrorAction SilentlyContinue) { $inputs += $m.FullName }
        }
    }
}
if ($inputs.Count -eq 0) {
    Fail "nothing to sign. Pass -Files <exe|msi|folder> [-Files ...], or -PortableDir <CRUCIBLE-portable>, or -Msi <file>. Nothing was signed." 2
}

foreach ($item in $inputs) {
    foreach ($f in @(Expand-Input $item)) {
        if (-not $targets.Contains($f)) { $targets.Add($f) }
    }
}
if ($targets.Count -eq 0) {
    Fail "no .exe or .msi file was found in the inputs. Nothing was signed." 2
}

$cert = $null
try {
    $cert = New-Object System.Security.Cryptography.X509Certificates.X509Certificate2($Pfx, $Password)
    $thumb = $cert.Thumbprint
}
catch {
    Fail ("cannot open the PFX (wrong password or not a PFX file): {0}" -f $Pfx) 2
}
finally {
    if ($cert) { $cert.Dispose() }
}

if ($DryRun) {
    Write-Output ("sign-test: DRY RUN (nothing will be signed) using {0}" -f $signtool)
    Write-Output ("sign-test: PFX {0} (certificate thumbprint {1})" -f $Pfx, $thumb)
    foreach ($file in $targets) {
        Write-Output ("PLAN: {0} sign /fd SHA256 /f <pfx> /p <password> /d CRUCIBLE{1} `"{2}`"" -f $signtool, $(if ($TimestampUrl) { " /tr " + $TimestampUrl + " /td SHA256" } else { "" }), $file)
        Write-Output ("PLAN: {0} verify /pa /v `"{1}`"" -f $signtool, $file)
    }
    exit 0
}

$failures = 0
Write-Output ("sign-test: signing {0} file(s) with {1}" -f $targets.Count, $signtool)
foreach ($file in $targets) {
    $signArgs = @("sign", "/fd", "SHA256", "/f", $Pfx, "/p", $Password, "/d", "CRUCIBLE")
    if ($TimestampUrl -ne "") { $signArgs += @("/tr", $TimestampUrl, "/td", "SHA256") }
    $signArgs += $file
    # signtool writes its progress and errors to stderr; with
    # ErrorActionPreference Stop, Windows PowerShell 5.1 turns a redirected
    # native stderr line into a terminating NativeCommandError before the exit
    # code is read, so both calls run with it set to Continue.
    $savedPreference = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $signOutput = & $signtool @signArgs 2>&1 | Out-String
    $signCode = $LASTEXITCODE
    $ErrorActionPreference = $savedPreference
    if ($signCode -ne 0) {
        Write-Output ("  FAILED sign: {0} (exit {1})" -f $file, $signCode)
        if ($signOutput.Trim()) { Write-Output ("    " + ($signOutput.Trim() -replace "`r?`n", "`n    ")) }
        $failures += 1
        continue
    }
    $ErrorActionPreference = "Continue"
    $verifyOutput = & $signtool verify /pa /v $file 2>&1 | Out-String
    $verifyCode = $LASTEXITCODE
    $ErrorActionPreference = $savedPreference
    if ($verifyCode -eq 0) {
        Write-Output ("  signed and verified: {0}" -f $file)
        continue
    }
    if ($AllowUntrustedTestCertificate) {
        # The signer is read from signtool's own verify output ("Signing
        # Certificate Chain ... SHA1 hash: <thumb>"), not from
        # Get-AuthenticodeSignature: that cmdlet lives in the
        # Microsoft.PowerShell.Security module, which Windows PowerShell 5.1
        # started without a profile from a PowerShell 7 host cannot autoload
        # (it resolves the PowerShell 7 copy of the module first).
        $signerHash = [regex]::Match($verifyOutput, "(?im)^\s*Signing Certificate Chain:\s*$[\s\S]*?^\s*SHA1 hash:\s*([0-9A-F]{40})\s*$")
        if ($signerHash.Success -and ($signerHash.Groups[1].Value.ToUpperInvariant() -eq $thumb.ToUpperInvariant())) {
            Write-Output ("  signed; signature present and made by the test certificate ({0}); chain not trusted on this machine (-AllowUntrustedTestCertificate): {1}" -f $thumb, $file)
            continue
        }
    }
    Write-Output ("  FAILED verify: {0} (exit {1})" -f $file, $verifyCode)
    if ($verifyOutput.Trim()) { Write-Output ("    " + ($verifyOutput.Trim() -replace "`r?`n", "`n    ")) }
    Write-Output "    (a self-signed test certificate is not trusted unless it is in the trusted roots/publishers; pass -AllowUntrustedTestCertificate to accept the test certificate itself)"
    $failures += 1
}

if ($failures -gt 0) {
    Write-Output ("sign-test: {0} file(s) failed" -f $failures)
    exit 1
}
Write-Output ("sign-test: all {0} file(s) signed and verified" -f $targets.Count)
exit 0
