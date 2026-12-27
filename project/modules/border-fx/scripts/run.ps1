# Fast dev loop for border-fx: stop any running copy, build it, then run it live.
#
#   project\scripts\run.ps1            # release build (optimized), then run
#   project\scripts\run.ps1 -Dbg       # debug build (faster compile), then run
#   project\scripts\run.ps1 -NoRun     # build only, do not launch
#   project\scripts\run.ps1 -Check     # run scripts\check.ps1 (clippy -D warnings + tests) first
#
# border-fx is a standalone exe that changes nothing in Windows: it only adds click-through
# overlays. So this needs no installer, no payload bundling and no UAC -- build, run, and the
# single-instance mutex means launching again just replaces the old copy. Stop it with stop.ps1.

[CmdletBinding()]
param(
    [switch]$Dbg,
    [switch]$NoRun,
    [switch]$Check
)

$ErrorActionPreference = "Stop"
# Cargo writes normal progress to stderr; under some hosts that would surface as an error record.
# We judge native-tool success by $LASTEXITCODE only, so stop stderr from becoming a terminating error.
$PSNativeCommandUseErrorActionPreference = $false
. (Join-Path $PSScriptRoot "_env.ps1")

$cargo = Get-CargoExe
$root = Get-RepoRoot
Push-Location $root
try {
    if ($Check) {
        Write-Host "==> check.ps1 -p border-fx (clippy -D warnings + tests)" -ForegroundColor Cyan
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = "Continue"
        & powershell -ExecutionPolicy Bypass -File (Join-Path $root "scripts\check.ps1") -p border-fx
        $checkExit = $LASTEXITCODE
        $ErrorActionPreference = $prevEap
        if ($checkExit -ne 0) { throw "check.ps1 failed (exit $checkExit)" }
    }

    # 1. Stop any running copy so the exe is not locked and the new build takes over.
    & (Join-Path $PSScriptRoot "stop.ps1") -Quiet

    # 2. Build. Assemble the full argv as one list to avoid PowerShell mis-parsing a splat.
    $profileName = if ($Dbg) { "debug" } else { "release" }
    $cargoArgs = @("build", "-p", "border-fx")
    if (-not $Dbg) { $cargoArgs += "--release" }
    Write-Host "==> cargo $($cargoArgs -join ' ')" -ForegroundColor Cyan
    # Cargo writes normal progress to stderr. Let it go straight to the inherited console (NO 2>&1,
    # NO pipe): under Windows PowerShell 5.1 with ErrorActionPreference=Stop, a merged stderr record
    # would throw mid-build even on success. Relax EAP for just this native call and judge by exit code.
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    & $cargo @cargoArgs
    $buildExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($buildExit -ne 0) { throw "build failed (exit $buildExit)" }

    $exe = Join-Path $root "target\$profileName\border-fx.exe"
    if (-not (Test-Path $exe)) { throw "built exe missing: $exe" }
    Write-Host "==> built $exe" -ForegroundColor Green

    # 3. Run detached via explorer.exe so closing a parent Job Object doesn't kill border-fx.
    if (-not $NoRun) {
        Start-Process -FilePath "explorer.exe" -ArgumentList "`"$exe`""
        Start-Sleep -Milliseconds 800
        $p = Get-Process border-fx -ErrorAction SilentlyContinue
        if ($p) {
            Write-Host "==> running: border-fx (PID $($p.Id -join ', ')). Overlays are live." -ForegroundColor Green
            Write-Host "    Stop with: project\scripts\stop.ps1" -ForegroundColor DarkGray
        } else {
            Write-Warning "border-fx exited immediately (another copy may already hold the single-instance mutex)."
        }
    }
}
finally {
    Pop-Location
}
