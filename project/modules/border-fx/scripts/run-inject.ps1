# Quick build-and-run script for border-fx WITH optional DLL injection enabled (`--features inject`).
#
#   project\scripts\run-inject.ps1                       # release build + hook DLL, then run
#   project\scripts\run-inject.ps1 -Settings             # launch with the settings window open
#   project\scripts\run-inject.ps1 -TestExe wintools.exe # force single-exe injection test mode
#   project\scripts\run-inject.ps1 -Admin                # launch elevated (RunAs) for admin windows
#   project\scripts\run-inject.ps1 -Dbg                  # debug build (faster compile)
#   project\scripts\run-inject.ps1 -NoRun                # build + copy hook DLL only, do not launch
#   project\scripts\run-inject.ps1 -Check                # run inject clippy + tests + hook clippy first
#
# Stops any running copy, builds `border-fx --features inject` and `plugins\border-fx-hook`, copies
# `border_fx_hook.dll` beside `border-fx.exe`, and launches it. Stop anytime with `project\scripts\stop.ps1`.

[CmdletBinding()]
param(
    [switch]$Dbg,
    [switch]$NoRun,
    [switch]$Check,
    [switch]$Settings,
    [switch]$Admin,
    [string]$TestExe
)

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $false
. (Join-Path $PSScriptRoot "_env.ps1")

$cargo = Get-CargoExe
$root = Get-RepoRoot
$profileName = if ($Dbg) { "debug" } else { "release" }

function Invoke-Native {
    param([string]$Exe, [string[]]$ArgList, [string]$Label)
    Write-Host "==> $Label" -ForegroundColor Cyan
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    & $Exe @ArgList
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($code -ne 0) { throw "$Label failed (exit $code)" }
}

Push-Location $root
try {
    $hookManifest = Join-Path $root "plugins\border-fx-hook\Cargo.toml"

    if ($Check) {
        Invoke-Native $cargo @("clippy", "-p", "border-fx", "--features", "inject", "--all-targets", "--", "-D", "warnings") "clippy border-fx (--features inject)"
        Invoke-Native $cargo @("test", "-p", "border-fx", "--features", "inject") "test border-fx (--features inject)"
        Invoke-Native $cargo @("clippy", "--manifest-path", $hookManifest, "--", "-D", "warnings") "clippy border-fx-hook"
    }

    # 1. Stop any running copy so the exe and DLL are not locked.
    & (Join-Path $PSScriptRoot "stop.ps1") -Quiet

    # 2. Build border-fx with the inject feature.
    $bfxArgs = @("build", "-p", "border-fx", "--features", "inject")
    if (-not $Dbg) { $bfxArgs += "--release" }
    Invoke-Native $cargo $bfxArgs "cargo $($bfxArgs -join ' ')"

    # 3. Build the hook DLL (excluded crate, panic = unwind).
    $hookArgs = @("build", "--manifest-path", $hookManifest)
    if (-not $Dbg) { $hookArgs += "--release" }
    Invoke-Native $cargo $hookArgs "cargo $($hookArgs -join ' ')"

    $exe = Join-Path $root "target\$profileName\border-fx.exe"
    $dllSrc = Join-Path $root "plugins\border-fx-hook\target\$profileName\border_fx_hook.dll"
    $dllDst = Join-Path $root "target\$profileName\border_fx_hook.dll"
    if (-not (Test-Path $exe)) { throw "built exe missing: $exe" }
    if (-not (Test-Path $dllSrc)) { throw "built hook DLL missing: $dllSrc" }

    Copy-Item -Force $dllSrc $dllDst
    Write-Host "==> ready: $exe (+ border_fx_hook.dll)" -ForegroundColor Green

    # 4. Launch detached OUTSIDE any caller Job Object (so agent/CI shells exiting don't kill border-fx).
    if (-not $NoRun) {
        $runArgs = @()
        if ($Settings) { $runArgs += "--settings" }
        if ($TestExe) { $runArgs += @("--inject-test", $TestExe) }

        if ($Admin) {
            $sp = @{ FilePath = $exe; Verb = "RunAs" }
            if ($runArgs.Count -gt 0) { $sp.ArgumentList = $runArgs }
            Start-Process @sp
        } elseif ($runArgs.Count -eq 0) {
            # explorer.exe delegates to the user's live Shell process, completely outside any Job Object.
            Start-Process -FilePath "explorer.exe" -ArgumentList "`"$exe`""
        } else {
            $cmdLine = "`"$exe`" " + ($runArgs -join " ")
            $null = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cmdLine }
        }

        Start-Sleep -Milliseconds 800
        $p = Get-Process border-fx -ErrorAction SilentlyContinue
        if ($p) {
            $argInfo = if ($runArgs.Count -gt 0) { " [$($runArgs -join ' ')]" } else { "" }
            Write-Host "==> running: border-fx (PID $($p.Id -join ', '))$argInfo" -ForegroundColor Green
            Write-Host "    Stop with: project\scripts\stop.ps1" -ForegroundColor DarkGray
        } else {
            Write-Warning "border-fx exited immediately (another copy may hold the single-instance mutex, or UAC was cancelled)."
        }
    }
}
finally {
    Pop-Location
}
