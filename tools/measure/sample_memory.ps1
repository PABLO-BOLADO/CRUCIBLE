# Samples every -Seconds the private memory of the test process (the processes
# whose name starts with -Name) and of the Python helpers the engine starts
# (the blind Auditor 2, `crucible_verifier`, and the simulated vault,
# `vaultsim`), and appends "unix_ms,total_mb,engine_mb,helpers_mb" lines to -Out.
# The total is what the machine holds for the run at that moment. It waits for a
# first test process, then stops when none is left or when the file -Stop
# exists. tools/measure/gate_times.py reads the CSV.
param(
    [Parameter(Mandatory = $true)][string]$Name,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Stop = "",
    [double]$Seconds = 2
)
$ErrorActionPreference = "Stop"
Set-Content -Path $Out -Value "unix_ms,total_mb,engine_mb,helpers_mb" -Encoding ascii
$seen = $false
while ($true) {
    if ($Stop -ne "" -and (Test-Path $Stop)) { break }
    $engine = @(Get-Process -Name "$Name*" -ErrorAction SilentlyContinue)
    if ($engine.Count -eq 0) {
        if ($seen) { break }
        Start-Sleep -Milliseconds 500
        continue
    }
    $seen = $true
    $engineBytes = ($engine | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
    $helperIds = @(Get-CimInstance Win32_Process -Filter "Name = 'python.exe'" -ErrorAction SilentlyContinue |
        Where-Object { $_.CommandLine -match 'crucible_verifier|vaultsim' } |
        ForEach-Object { $_.ProcessId })
    $helperBytes = 0
    if ($helperIds.Count -gt 0) {
        $helperBytes = (Get-Process -Id $helperIds -ErrorAction SilentlyContinue |
            Measure-Object -Property PrivateMemorySize64 -Sum).Sum
        if ($null -eq $helperBytes) { $helperBytes = 0 }
    }
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    Add-Content -Path $Out -Encoding ascii -Value ("{0},{1:F0},{2:F0},{3:F0}" -f $now,
        (($engineBytes + $helperBytes) / 1MB), ($engineBytes / 1MB), ($helperBytes / 1MB))
    Start-Sleep -Milliseconds ([int]($Seconds * 1000))
}
