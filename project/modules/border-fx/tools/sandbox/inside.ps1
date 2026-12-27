# Runs INSIDE Windows Sandbox (a separate, throwaway Windows desktop). Started by the .wsb logon command.
# C:\bfx is mapped to project\sandbox on the host: in\ = what to test, out\ = results (screenshots, logs, done flag).
$ErrorActionPreference = 'Continue'
$in = 'C:\bfx\in'; $out = 'C:\bfx\out'
New-Item -ItemType Directory -Force $out | Out-Null
Start-Transcript "$out\inside.log" | Out-Null
try {
    # Look like the host: dark mode, accent colour ON on title bars (the purple-ish case we replace), 125 % is not
    # settable here (Sandbox follows the host DPI). Then tell running apps.
    $p = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize'
    Set-ItemProperty $p AppsUseLightTheme 0 -Type DWord
    Set-ItemProperty $p SystemUsesLightTheme 0 -Type DWord
    $dwm = 'HKCU:\Software\Microsoft\Windows\DWM'
    if (Test-Path "$in\colorprevalence.txt") { Set-ItemProperty $dwm ColorPrevalence ([int](Get-Content "$in\colorprevalence.txt")) -Type DWord }
    # WinRust style: copy the host's style files so border-fx reads the same palette.
    New-Item -ItemType Directory -Force "$env:ProgramData\WinRust" | Out-Null
    Copy-Item "$in\winrust\*" "$env:ProgramData\WinRust\" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 2

    # Test windows: a standard WinForms title bar, Notepad (title bar + menu bar), and one on top of the other.
    Start-Process powershell -ArgumentList '-NoProfile', '-WindowStyle', 'Hidden', '-ExecutionPolicy', 'Bypass', '-File', "$in\testwin.ps1", '-Seconds', '600', '-X', '80', '-Y', '80'
    Start-Process notepad.exe
    Start-Sleep -Seconds 6
    & "$in\shoot.ps1" "$out\0-before.png"

    Start-Process "$in\border-fx.exe"
    Start-Sleep -Seconds 3
    & "$in\shoot.ps1" "$out\1-after.png"
    powershell -NoProfile -ExecutionPolicy Bypass -File "$in\zorder.ps1" > "$out\zorder.txt"

    if (Test-Path "$in\extra.ps1") { & "$in\extra.ps1" $out }
    Get-Process border-fx -ErrorAction SilentlyContinue | Select-Object Id, WorkingSet64, CPU | Format-List | Out-File "$out\process.txt"
}
catch { $_ | Out-File "$out\error.txt" }
finally {
    Stop-Transcript | Out-Null
    Set-Content "$out\done.txt" (Get-Date -Format o)
}
