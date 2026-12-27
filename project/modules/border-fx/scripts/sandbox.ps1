# Test border-fx on a separate, throwaway Windows desktop (Windows Sandbox), so the host desktop is left alone.
#   project\modules\border-fx\scripts\sandbox.ps1                 # build release, run the test inside the Sandbox, collect results
#   project\modules\border-fx\scripts\sandbox.ps1 -NoBuild        # reuse target\release\border-fx.exe
#   project\modules\border-fx\scripts\sandbox.ps1 -Extra x.ps1    # also run x.ps1 inside (gets the out folder as its argument)
#   project\modules\border-fx\scripts\sandbox.ps1 -Keep           # leave the Sandbox open afterwards
# Results land in project\sandbox\out (0-before.png, 1-after.png, zorder.txt, inside.log, ...).
# Needs the Windows Sandbox feature, once, as administrator, then a restart:
#   Enable-WindowsOptionalFeature -Online -FeatureName Containers-DisposableClientVM -All
[CmdletBinding()]
param([switch]$NoBuild, [string]$Extra, [switch]$Keep, [int]$TimeoutSec = 240, [int]$ColorPrevalence = 1)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot "_env.ps1")
$root = Get-RepoRoot
$sbExe = "$env:windir\System32\WindowsSandbox.exe"
if (-not (Test-Path $sbExe)) {
    throw "Windows Sandbox is not installed. As administrator: Enable-WindowsOptionalFeature -Online -FeatureName Containers-DisposableClientVM -All (then restart)"
}
if (Get-Process WindowsSandboxClient, WindowsSandbox -ErrorAction SilentlyContinue) { throw "a Windows Sandbox is already open (only one can run): close it first" }

if (-not $NoBuild) {
    $prev = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
    & (Get-CargoExe) build -p border-fx --release
    $code = $LASTEXITCODE; $ErrorActionPreference = $prev
    if ($code -ne 0) { throw "build failed (exit $code)" }
}

$share = Join-Path $root "project\sandbox"
$in = Join-Path $share "in"; $out = Join-Path $share "out"
Remove-Item $in, $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $in, $out, "$in\winrust" | Out-Null
Copy-Item "$root\target\release\border-fx.exe" $in
$sbTools = Join-Path $PSScriptRoot "..\tools\sandbox"
Copy-Item "$sbTools\inside.ps1", "$sbTools\shoot.ps1" $in
Copy-Item "$PSScriptRoot\testwin.ps1", "$PSScriptRoot\zorder.ps1" $in
Copy-Item "$env:ProgramData\WinRust\style.txt", "$env:ProgramData\WinRust\colors.txt" "$in\winrust" -ErrorAction SilentlyContinue
Set-Content "$in\colorprevalence.txt" $ColorPrevalence
if ($Extra) { Copy-Item $Extra "$in\extra.ps1" }

$wsb = Join-Path $share "borderfx.wsb"
@"
<Configuration>
  <VGpu>Enable</VGpu>
  <Networking>Disable</Networking>
  <MappedFolders>
    <MappedFolder><HostFolder>$share</HostFolder><SandboxFolder>C:\bfx</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>
  </MappedFolders>
  <LogonCommand><Command>powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\bfx\in\inside.ps1</Command></LogonCommand>
</Configuration>
"@ | Set-Content -Encoding UTF8 $wsb

Write-Host "==> starting Windows Sandbox (a separate desktop in its own window)" -ForegroundColor Cyan
Start-Process $sbExe -ArgumentList "`"$wsb`""
$t0 = Get-Date
while (-not (Test-Path "$out\done.txt")) {
    if (((Get-Date) - $t0).TotalSeconds -gt $TimeoutSec) { Write-Warning "timed out after $TimeoutSec s"; break }
    Start-Sleep -Seconds 2
}
if (-not $Keep) { Get-Process WindowsSandboxClient, WindowsSandbox -ErrorAction SilentlyContinue | Stop-Process -Force }
Write-Host "==> results in $out" -ForegroundColor Green
Get-ChildItem $out | ForEach-Object { "    $($_.Name)" }
