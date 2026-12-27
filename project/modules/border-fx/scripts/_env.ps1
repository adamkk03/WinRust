# Shared helper: make `cargo` callable no matter how the shell was started.
#
# rustup writes %USERPROFILE%\.cargo\bin to the *persistent* User PATH, but a shell (or an agent
# session) launched BEFORE the install keeps a stale in-memory PATH. These scripts therefore locate
# cargo directly instead of trusting $env:Path.

$script:CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$script:CargoExe = Join-Path $script:CargoBin "cargo.exe"

function Get-CargoExe {
    if (Test-Path $script:CargoExe) { return $script:CargoExe }
    # Fallback 1: already on this shell's PATH.
    $onPath = Get-Command cargo -ErrorAction SilentlyContinue
    if ($onPath) { return $onPath.Source }
    # Fallback 2: CARGO_HOME.
    if ($env:CARGO_HOME -and (Test-Path (Join-Path $env:CARGO_HOME "bin\cargo.exe"))) {
        return (Join-Path $env:CARGO_HOME "bin\cargo.exe")
    }
    throw "cargo not found. Install Rust: winget install Rustlang.Rustup"
}

# Prepend the cargo bin to THIS process's PATH so cargo's own subprocesses (rustc, linker shims) resolve.
if (Test-Path $script:CargoBin) {
    if (($env:Path -split ';') -notcontains $script:CargoBin) {
        $env:Path = "$script:CargoBin;$env:Path"
    }
}

# Repo root: resolve dynamically via git (falls back to 4 levels up from project\modules\border-fx\scripts\_env.ps1).
$gitTop = (& git -C $PSScriptRoot rev-parse --show-toplevel 2>$null)
if ($LASTEXITCODE -eq 0 -and $gitTop) {
    $script:RepoRoot = ($gitTop.Trim() -replace '/', '\')
} else {
    $script:RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..\..")).Path
}
function Get-RepoRoot { return $script:RepoRoot }
