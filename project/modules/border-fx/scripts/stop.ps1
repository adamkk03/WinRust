# Stop every running border-fx. Overlays vanish instantly; nothing is left behind.
#   project\scripts\stop.ps1          # stop and report
#   project\scripts\stop.ps1 -Quiet   # stop silently (used by run.ps1)
[CmdletBinding()]
param([switch]$Quiet)

$procs = Get-Process border-fx -ErrorAction SilentlyContinue
if (-not $procs) {
    if (-not $Quiet) { Write-Host "border-fx is not running" -ForegroundColor DarkGray }
    return
}
try {
    $procs | Stop-Process -Force -ErrorAction Stop
    if (-not $Quiet) { Write-Host "stopped border-fx (PID $($procs.Id -join ', '))" -ForegroundColor Yellow }
} catch {
    # An elevated border-fx cannot be stopped by a normal shell; stop it through an elevated taskkill (UAC).
    Write-Host "border-fx is elevated; stopping it needs admin (a UAC prompt will appear)" -ForegroundColor Yellow
    Start-Process powershell -Verb RunAs -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', 'Stop-Process -Name border-fx -Force'
    Start-Sleep -Seconds 2
}
