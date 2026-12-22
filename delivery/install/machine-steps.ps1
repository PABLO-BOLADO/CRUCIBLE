# CRUCIBLE machine steps of a production installation (H-261).
#
# By default this script is a DRY RUN: it only prints the steps it would take
# and changes nothing on the machine. Passing --apply is refused in this
# delivery: the changes belong to a production installation signed off by the
# owner and must be applied in a disposable environment (Windows Sandbox or a
# VM) or by a change-managed process.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File machine-steps.ps1
#   powershell -ExecutionPolicy Bypass -File machine-steps.ps1 --dry-run

$ErrorActionPreference = "Stop"

$apply = $false
foreach ($arg in $args) {
    switch ($arg) {
        "--apply" { $apply = $true }
        "--dry-run" { $apply = $false }
        default {
            Write-Error "unknown argument: $arg (valid: --dry-run, --apply)"
            exit 2
        }
    }
}

$bundle = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $bundle "bin"

if ($apply) {
    Write-Error "Refused: --apply is not implemented in this delivery. Nothing was changed. Use the printed steps in a disposable environment with the owner's approval."
    exit 2
}

Write-Output "CRUCIBLE machine steps (DRY RUN — nothing is changed)"
Write-Output "Bundle: $bundle"
Write-Output ""

Write-Output "1. Code signing (NOT done by this script)"
Write-Output "   signtool sign /fd SHA256 /sha1 <publisher-thumbprint> `"$bin\crucible-engine.exe`""
Write-Output "   signtool sign /fd SHA256 /sha1 <publisher-thumbprint> `"$bin\crucible-cli.exe`""
Write-Output "   signtool sign /fd SHA256 /sha1 <publisher-thumbprint> `"$bin\crucible-ui.exe`""
Write-Output "   Then set allow_dev_unsigned = false in config\crucible.toml."
Write-Output ""

Write-Output "2. TPM-backed key protection (NOT implemented in this build; keys use DPAPI)"
Write-Output "   Provision a TPM key provisioner and seal the KEK under the host account."
Write-Output ""

Write-Output "3. Firewall rules (per-executable block; both directions)"
Write-Output "   New-NetFirewallRule -DisplayName 'CRUCIBLE engine out' -Direction Outbound -Program `"$bin\crucible-engine.exe`" -Action Block"
Write-Output "   New-NetFirewallRule -DisplayName 'CRUCIBLE engine in'  -Direction Inbound  -Program `"$bin\crucible-engine.exe`" -Action Block"
Write-Output "   New-NetFirewallRule -DisplayName 'CRUCIBLE cli out'    -Direction Outbound -Program `"$bin\crucible-cli.exe`" -Action Block"
Write-Output "   New-NetFirewallRule -DisplayName 'CRUCIBLE cli in'     -Direction Inbound  -Program `"$bin\crucible-cli.exe`" -Action Block"
if (Test-Path (Join-Path $bin "crucible-ui.exe")) {
    Write-Output "   New-NetFirewallRule -DisplayName 'CRUCIBLE ui out'     -Direction Outbound -Program `"$bin\crucible-ui.exe`" -Action Block"
    Write-Output "   New-NetFirewallRule -DisplayName 'CRUCIBLE ui in'      -Direction Inbound  -Program `"$bin\crucible-ui.exe`" -Action Block"
}
Write-Output ""

Write-Output "4. Windows Error Reporting exclusions (current user, HKCU)"
Write-Output "   HKCU\Software\Microsoft\Windows\Windows Error Reporting\ExcludedApplications"
Write-Output "   value names: crucible-engine.exe = 1, crucible-cli.exe = 1, crucible-ui.exe = 1"
Write-Output ""

Write-Output "5. Service / scheduled start (NOT implemented; the host is started per user)"
Write-Output "   No service is installed by this delivery."
Write-Output ""

Write-Output "6. Data root permissions (administration)"
Write-Output "   The data root is readable and writable only by the host account and the operators."
Write-Output ""

Write-Output "Dry run finished. Nothing was changed."
