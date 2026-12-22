#requires -Version 5.1
<#
.SYNOPSIS
Create a self-signed code-signing test certificate directly into a .pfx file (no certificate store).

.DESCRIPTION
Writes a new self-signed code-signing certificate and its private key to a password-protected
PFX file only. It does not import anything into the CurrentUser or LocalMachine certificate
stores and does not change the machine: the certificate is created in memory with the .NET
CertificateRequest API and exported with X509Certificate2.Export.

The PFX password is given as a parameter and never written to disk or printed. The output is
a test certificate only: do not use it for a real release.

If the .NET API is unavailable on the machine (for example Windows PowerShell 5.1 without
CertificateRequest), the script stops and prints the equivalent manual commands with
New-SelfSignedCertificate. Those commands write to the CurrentUser certificate store, so the
user runs them only in a disposable Windows Sandbox, then removes the certificate from the store.

.PARAMETER OutFile
Path of the .pfx file to create. It must not exist unless -Force is given.

.PARAMETER Password
Password for the PFX. Required; never stored in a file or printed.

.PARAMETER Subject
Certificate subject. Default: CN=CRUCIBLE Test Code Signing.

.PARAMETER Years
Validity in years from now (default 1, maximum 5).

.PARAMETER Force
Overwrite an existing OutFile.

.EXAMPLE
powershell -ExecutionPolicy Bypass -File delivery\release\new-test-cert.ps1 `
  -OutFile C:\sandbox\CRUCIBLE-test.pfx -Password "<the test password>"
#>
param(
    [Parameter(Mandatory = $true)][string]$OutFile,
    [Parameter(Mandatory = $true)][string]$Password,
    [string]$Subject = "CN=CRUCIBLE Test Code Signing",
    [ValidateRange(1, 5)][int]$Years = 1,
    [switch]$Force
)

$ErrorActionPreference = "Stop"

function Fail([string]$message, [int]$code = 2) {
    [Console]::Error.WriteLine("new-test-cert: " + $message)
    exit $code
}

if ([string]::IsNullOrWhiteSpace($OutFile)) { Fail "OutFile is required." 2 }
if ($OutFile -notmatch '\.pfx$') {
    Fail ("OutFile must end in .pfx: {0}" -f $OutFile) 2
    }
if ([string]::IsNullOrWhiteSpace($Password)) { Fail "the PFX password is empty; pass a password with -Password." 2 }
if ((Test-Path -LiteralPath $OutFile) -and -not $Force) {
    Fail ("the output file already exists (pass -Force to replace it): {0}" -f $OutFile) 2
}

$outFull = [System.IO.Path]::GetFullPath($OutFile)
$parent = Split-Path -Parent $outFull
if ($parent -and -not (Test-Path -LiteralPath $parent -PathType Container)) {
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
}

$hasRequestApi = $true
try { [void][System.Security.Cryptography.X509Certificates.CertificateRequest] } catch { $hasRequestApi = $false }
if (-not $hasRequestApi) {
    [Console]::Error.WriteLine("new-test-cert: this PowerShell/.NET has no CertificateRequest API; the script will not touch the certificate store.")
    [Console]::Error.WriteLine("Run these commands inside a disposable Windows Sandbox instead (they write to CurrentUser\My and then remove it):")
    [Console]::Error.WriteLine('  $cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=CRUCIBLE Test Code Signing" -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy Exportable')
    [Console]::Error.WriteLine('  $pwd = Read-Host -AsSecureString "PFX password"')
    [Console]::Error.WriteLine('  Export-PfxCertificate -Cert $cert -FilePath <OutFile> -Password $pwd')
    [Console]::Error.WriteLine('  Remove-Item ("Cert:\CurrentUser\My\" + $cert.Thumbprint)')
    exit 3
}

$rsa = [System.Security.Cryptography.RSA]::Create(3072)
try {
    $request = New-Object System.Security.Cryptography.X509Certificates.CertificateRequest(
        $Subject,
        $rsa,
        [System.Security.Cryptography.HashAlgorithmName]::SHA256,
        [System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $request.CertificateExtensions.Add((New-Object System.Security.Cryptography.X509Certificates.X509KeyUsageExtension(
        [System.Security.Cryptography.X509Certificates.X509KeyUsageFlags]::DigitalSignature, $true)))
    $oids = New-Object System.Security.Cryptography.OidCollection
    [void]$oids.Add((New-Object System.Security.Cryptography.Oid("1.3.6.1.5.5.7.3.3", "Code Signing")))
    $request.CertificateExtensions.Add((New-Object System.Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension($oids, $false)))
    $request.CertificateExtensions.Add((New-Object System.Security.Cryptography.X509Certificates.X509BasicConstraintsExtension($false, $false, 0, $true)))
    $notBefore = [DateTimeOffset]::UtcNow.AddDays(-1)
    $notAfter = [DateTimeOffset]::UtcNow.AddYears($Years)
    $cert = $request.CreateSelfSigned($notBefore, $notAfter)
    try {
        $bytes = $cert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Pfx, $Password)
        [System.IO.File]::WriteAllBytes($outFull, $bytes)
        Write-Output ("new-test-cert: test certificate written to {0}" -f $outFull)
        Write-Output ("  subject: {0}" -f $Subject)
        Write-Output ("  thumbprint: {0}" -f $cert.Thumbprint)
        Write-Output ("  valid until: {0:yyyy-MM-dd}" -f $cert.NotAfter)
        Write-Output "  no certificate store was changed; this is a test certificate, not for release"
    }
    finally {
        $cert.Dispose()
    }
}
finally {
    $rsa.Dispose()
}
exit 0
