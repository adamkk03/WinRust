# Multi-module local sync & packaging workflow for WinRust.
# Keeps every feature/PR branch completely separate while maintaining a deterministic
# local integration branch (`synced-main`) rebuilt atomically via in-memory git merge-tree
# (preserving unchanged file mtimes so Cargo incremental builds stay warm).
#
# Usage:
#   project\sync\sync.ps1 status [-Json]
#   project\sync\sync.ps1 doctor [-Json]
#   project\sync\sync.ps1 sync [-Fetch] [-Check] [-Build] [-Fast] [-Install] [-Quiet] [-Json]
#   project\sync\sync.ps1 worktrees
#   project\sync\sync.ps1 worktree <module>
#   project\sync\sync.ps1 remove-worktree <module>
#   project\sync\sync.ps1 update-module <module> [-Fetch] [-Rebase] [-NoSync]
#   project\sync\sync.ps1 update-all [-Fetch] [-Rebase] [-NoSync]
#   project\sync\sync.ps1 add-module <name> [-Branch <branch>] [-Plugins p1,p2] [-Description <text>] [-Disabled] [-CreateBranch]
#   project\sync\sync.ps1 delete-module <name> [-Force] [-KeepBranch] [-NoSync]
#   project\sync\sync.ps1 enable <module>
#   project\sync\sync.ps1 disable <module>
#   project\sync\sync.ps1 check
#   project\sync\sync.ps1 build [-Fast]
#   project\sync\sync.ps1 build-devtools
#   project\sync\sync.ps1 install
#   project\sync\sync.ps1 install-hooks
#   project\sync\sync.ps1 uninstall-hooks

[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet(
        'status', 'doctor', 'sync', 'worktrees', 'worktree', 'remove-worktree',
        'update-module', 'update-all', 'add-module', 'delete-module', 'enable', 'disable',
        'check', 'build', 'build-devtools', 'install', 'install-hooks', 'uninstall-hooks'
    )]
    [string]$Command = 'status',

    [Parameter(Position = 1)]
    [string]$Target = '',

    [string]$Branch = '',
    [string[]]$Plugins = @(),
    [string]$Description = '',
    [switch]$Disabled,
    [switch]$CreateBranch,
    [switch]$Force,
    [switch]$KeepBranch,
    [switch]$InteractiveConflict,
    [switch]$Fetch,
    [switch]$Check,
    [switch]$Build,
    [switch]$Fast,
    [switch]$Install,
    [switch]$Rebase,
    [switch]$NoSync,
    [switch]$Quiet,
    [switch]$Json,
    [switch]$FromHook,
    [string]$TriggerBranch = ''
)

$ErrorActionPreference = 'Stop'

# Clear Git hook environment variables so `git -C <path>` never gets hijacked by a caller's worktree.
foreach ($v in @('GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_COMMON_DIR', 'GIT_PREFIX', 'GIT_OBJECT_DIRECTORY', 'GIT_ALTERNATE_OBJECT_DIRECTORIES')) {
    Remove-Item "Env:$v" -ErrorAction SilentlyContinue
}

$ScriptRepo = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$GitCommonDir = (& git -C $ScriptRepo rev-parse --git-common-dir).Trim()
if (-not [IO.Path]::IsPathRooted($GitCommonDir)) {
    $GitCommonDir = [IO.Path]::GetFullPath((Join-Path $ScriptRepo $GitCommonDir))
}
$MainRoot = Split-Path $GitCommonDir -Parent
$ConfigPath = Join-Path $MainRoot 'project\sync\modules.json'
$LockPath = Join-Path $GitCommonDir 'winrust-sync.lock'
$StatePath = Join-Path $GitCommonDir 'winrust-sync-state.json'
$HooksDir = Join-Path $GitCommonDir 'hooks'
$HookMarker = '# winrust-multi-module-sync-hook'
$PostHookNames = @('post-commit', 'post-merge', 'post-rewrite')
$HookNames = @('pre-commit', 'post-commit', 'post-merge', 'post-rewrite')

function Say([string]$msg) {
    if (-not $Quiet -and -not $Json) { Write-Host $msg }
}

function Invoke-Git([string]$Dir, [string[]]$GitArgs, [switch]$AllowFail) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = & git -C $Dir @GitArgs 2>&1
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prev
    }
    if (-not $AllowFail -and $code -ne 0) {
        $text = ($out | ForEach-Object { "$_" }) -join "`n"
        throw "git -C `"$Dir`" $($GitArgs -join ' ') failed (exit $code):`n$text"
    }
    return [PSCustomObject]@{
        ExitCode = $code
        Lines    = @($out | ForEach-Object { "$_" })
        Text     = (($out | ForEach-Object { "$_" }) -join "`n").Trim()
    }
}

function Load-Config {
    if (-not (Test-Path -LiteralPath $ConfigPath)) {
        $defaultCfg = Join-Path $PSScriptRoot 'modules.default.json'
        if (Test-Path -LiteralPath $defaultCfg) {
            Copy-Item -LiteralPath $defaultCfg -Destination $ConfigPath -Force
            Say "[sync] Seeded $ConfigPath from modules.default.json."
        } else {
            throw "Missing manifest: $ConfigPath"
        }
    }
    return Get-Content -LiteralPath $ConfigPath -Raw -Encoding UTF8 | ConvertFrom-Json
}

function Save-Config($cfg) {
    $jsonOut = $cfg | ConvertTo-Json -Depth 6
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($ConfigPath, ($jsonOut -replace "`r`n", "`n") + "`n", $utf8NoBom)
}

function Get-WorktreeMap {
    $res = Invoke-Git $MainRoot @('worktree', 'list', '--porcelain')
    $map = @{}
    $curPath = $null
    foreach ($line in $res.Lines) {
        if ($line -match '^worktree (.+)$') {
            $curPath = $matches[1].Trim()
        } elseif ($line -match '^branch refs/heads/(.+)$') {
            if ($curPath) { $map[$matches[1].Trim()] = $curPath }
        } elseif ($line -eq '') {
            $curPath = $null
        }
    }
    return $map
}

function Test-RepoClean([string]$Dir) {
    $st = Invoke-Git $Dir @('status', '--porcelain', '--untracked-files=no')
    if ($st.Text -ne '') { return $false }
    $gitDir = (Invoke-Git $Dir @('rev-parse', '--git-dir')).Text
    if (-not [IO.Path]::IsPathRooted($gitDir)) {
        $gitDir = [IO.Path]::GetFullPath((Join-Path $Dir $gitDir))
    }
    foreach ($marker in @('MERGE_HEAD', 'CHERRY_PICK_HEAD', 'REVERT_HEAD', 'rebase-merge', 'rebase-apply')) {
        if (Test-Path -LiteralPath (Join-Path $gitDir $marker)) { return $false }
    }
    return $true
}

function Get-DirtyCount([string]$Dir) {
    $st = Invoke-Git $Dir @('status', '--porcelain', '--untracked-files=normal') -AllowFail
    if ($st.ExitCode -ne 0 -or $st.Text -eq '') { return 0 }
    return @($st.Lines | Where-Object { $_ -ne '' }).Count
}

function Get-RefSha([string]$Ref) {
    $r = Invoke-Git $MainRoot @('rev-parse', '--verify', $Ref) -AllowFail
    if ($r.ExitCode -ne 0) { return $null }
    return $r.Text
}

function Short-Sha([string]$Sha) {
    if (-not $Sha) { return '' }
    if ($Sha.Length -le 8) { return $Sha }
    return $Sha.Substring(0, 8)
}

function Ensure-LocalBranch([string]$BranchName) {
    $localSha = Get-RefSha "refs/heads/$BranchName"
    if ($localSha) { return $localSha }
    $originSha = Get-RefSha "refs/remotes/origin/$BranchName"
    if ($originSha) {
        Invoke-Git $MainRoot @('branch', '--track', $BranchName, "origin/$BranchName") | Out-Null
        return $originSha
    }
    throw "Branch '$BranchName' not found locally or on origin."
}

function Get-EnabledModules($cfg) {
    # Always order the `project` workspace module first so sync tooling stays present
    # even if a later feature module hits a conflict.
    $enabled = @($cfg.modules | Where-Object { $_.enabled })
    $proj = @($enabled | Where-Object { $_.name -eq 'project' -or $_.branch -eq 'project' })
    $rest = @($enabled | Where-Object { $_.name -ne 'project' -and $_.branch -ne 'project' })
    return @($proj + $rest)
}

function Get-AffectedPlugins($cfg) {
    $set = New-Object System.Collections.Generic.List[string]
    foreach ($m in (Get-EnabledModules $cfg)) {
        foreach ($p in @($m.plugins)) {
            if ($p -and -not $set.Contains($p)) { $set.Add($p) }
        }
    }
    return @($set)
}

function Ensure-LocalGitSettings($cfg) {
    Invoke-Git $MainRoot @('config', 'rerere.enabled', 'true') | Out-Null
    Invoke-Git $MainRoot @('config', 'rerere.autoupdate', 'true') | Out-Null
    Invoke-Git $MainRoot @('config', "branch.$($cfg.syncedBranch).pushRemote", 'no-push') | Out-Null
}

function Get-HooksInstalledCount {
    return @($HookNames | Where-Object {
        $p = Join-Path $HooksDir $_
        (Test-Path -LiteralPath $p) -and ((Get-Content -LiteralPath $p -Raw -ErrorAction SilentlyContinue) -match [regex]::Escape($HookMarker))
    }).Count
}

function Parse-MergeTreeConflicts([string[]]$Lines) {
    $files = New-Object System.Collections.Generic.List[string]
    foreach ($line in $Lines) {
        if ($line -match '^CONFLICT .+? in (.+)$') {
            $f = $matches[1].Trim()
            if ($f -and -not $files.Contains($f)) { $files.Add($f) }
        }
    }
    return @($files)
}

function Predict-Conflicts([string]$TargetRef, [string]$SourceRef) {
    $res = Invoke-Git $MainRoot @('merge-tree', '--write-tree', $TargetRef, $SourceRef) -AllowFail
    if ($res.ExitCode -eq 0) { return @() }
    return Parse-MergeTreeConflicts $res.Lines
}

function Do-Fetch($cfg) {
    Say "[sync] Fetching upstream and origin (with --prune)..."
    Invoke-Git $MainRoot @('fetch', '--prune', 'upstream') | Out-Null
    Invoke-Git $MainRoot @('fetch', '--prune', 'origin') | Out-Null
    $baseSha = Get-RefSha $cfg.baseRef
    if ($baseSha) {
        $wtMap = Get-WorktreeMap
        if (-not $wtMap.ContainsKey($cfg.mainBranch)) {
            Invoke-Git $MainRoot @('branch', '-f', $cfg.mainBranch, $cfg.baseRef) | Out-Null
        } elseif ((Test-RepoClean $wtMap[$cfg.mainBranch])) {
            Invoke-Git $wtMap[$cfg.mainBranch] @('merge', '--ff-only', $cfg.baseRef) -AllowFail | Out-Null
        }
    }
}

function Is-SyncedUpToDate($cfg) {
    $syncedSha = Get-RefSha "refs/heads/$($cfg.syncedBranch)"
    if (-not $syncedSha -or -not (Test-Path -LiteralPath $StatePath)) { return $false }
    try {
        $st = Get-Content -LiteralPath $StatePath -Raw -Encoding UTF8 | ConvertFrom-Json
    } catch { return $false }
    if ($st.syncedSha -ne $syncedSha) { return $false }
    if ($st.baseSha -ne (Get-RefSha $cfg.baseRef)) { return $false }
    $enabled = Get-EnabledModules $cfg
    $recorded = @($st.modules)
    if ($enabled.Count -ne $recorded.Count) { return $false }
    for ($i = 0; $i -lt $enabled.Count; $i++) {
        $m = $enabled[$i]
        $r = $recorded[$i]
        if ($r.branch -ne $m.branch) { return $false }
        if ($r.sha -ne (Get-RefSha "refs/heads/$($m.branch)")) { return $false }
    }
    return $true
}

function Collect-StatusSnapshot($cfg, [switch]$IncludeConflicts) {
    $wtMap = Get-WorktreeMap
    $baseSha = Get-RefSha $cfg.baseRef
    $mainSha = Get-RefSha "refs/heads/$($cfg.mainBranch)"
    $syncedSha = Get-RefSha "refs/heads/$($cfg.syncedBranch)"
    $curBranch = (Invoke-Git $MainRoot @('symbolic-ref', '--short', 'HEAD') -AllowFail).Text
    $mainClean = Test-RepoClean $MainRoot
    $upToDate = Is-SyncedUpToDate $cfg
    $hooksInstalled = Get-HooksInstalledCount
    $rerere = ((Invoke-Git $MainRoot @('config', '--get', 'rerere.enabled') -AllowFail).Text -eq 'true')
    $pushGuard = ((Invoke-Git $MainRoot @('config', '--get', "branch.$($cfg.syncedBranch).pushRemote") -AllowFail).Text -eq 'no-push')
    $lockExists = Test-Path -LiteralPath $LockPath

    $dtExe = Join-Path $MainRoot 'tools\dev-tools\target\release\winrust-devtools.exe'
    $dtStale = $false
    $dtCommitTs = (Invoke-Git $MainRoot @('log', '-1', '--format=%ct', 'dev-tools') -AllowFail).Text
    if ((Test-Path -LiteralPath $dtExe) -and $dtCommitTs -match '^\d+$') {
        $exeEpoch = [int64]((Get-Item -LiteralPath $dtExe).LastWriteTimeUtc - [datetime]'1970-01-01').TotalSeconds
        if ($exeEpoch -lt ([int64]$dtCommitTs - 2)) { $dtStale = $true }
    } elseif (Get-RefSha 'refs/heads/dev-tools') {
        $dtStale = $true
    }

    $modList = @()
    $warnings = New-Object System.Collections.Generic.List[string]
    if (-not $mainClean) { $warnings.Add("Main checkout ($MainRoot) has uncommitted tracked changes.") }
    if ($curBranch -ne $cfg.syncedBranch) { $warnings.Add("Main checkout is on '$curBranch', expected '$($cfg.syncedBranch)'.") }
    if (-not $upToDate) { $warnings.Add("'$($cfg.syncedBranch)' is out of date; run sync.") }
    if ($hooksInstalled -lt $HookNames.Count) { $warnings.Add("Hooks incomplete ($hooksInstalled/$($HookNames.Count)); run install-hooks.") }
    if (-not $pushGuard) { $warnings.Add("branch.$($cfg.syncedBranch).pushRemote is not set to 'no-push'.") }
    if ($lockExists) { $warnings.Add("Sync lockfile exists at $LockPath.") }
    if ($dtStale) { $warnings.Add("winrust-devtools.exe is older than dev-tools branch; run build-devtools.") }

    foreach ($m in $cfg.modules) {
        $sha = Get-RefSha "refs/heads/$($m.branch)"
        $behindBase = 0; $aheadBase = 0
        if ($sha -and $baseSha) {
            $c = (Invoke-Git $MainRoot @('rev-list', '--left-right', '--count', "$($cfg.baseRef)...$($m.branch)") -AllowFail).Text
            if ($c -match '^(\d+)\s+(\d+)$') { $behindBase = [int]$matches[1]; $aheadBase = [int]$matches[2] }
        }
        $hasOrigin = $null -ne (Get-RefSha "refs/remotes/origin/$($m.branch)")
        $trackedRemote = (Invoke-Git $MainRoot @('config', '--get', "branch.$($m.branch).remote") -AllowFail).Text
        $remoteGone = (-not $hasOrigin) -and ($trackedRemote -eq 'origin')
        $behindOrig = 0; $aheadOrig = 0
        if ($sha -and $hasOrigin) {
            $co = (Invoke-Git $MainRoot @('rev-list', '--left-right', '--count', "origin/$($m.branch)...$($m.branch)") -AllowFail).Text
            if ($co -match '^(\d+)\s+(\d+)$') { $behindOrig = [int]$matches[1]; $aheadOrig = [int]$matches[2] }
        }
        $inSynced = $false
        if ($sha -and $syncedSha) {
            $inSynced = ((Invoke-Git $MainRoot @('merge-base', '--is-ancestor', $sha, $syncedSha) -AllowFail).ExitCode -eq 0)
        }
        $wtPath = if ($wtMap.ContainsKey($m.branch)) { $wtMap[$m.branch] } else { $null }
        $dirtyCount = if ($wtPath) { Get-DirtyCount $wtPath } else { 0 }
        $wtClean = if ($wtPath) { $dirtyCount -eq 0 } else { $true }
        $conflictsBase = @()
        if ($IncludeConflicts -and $sha -and $behindBase -gt 0 -and $aheadBase -gt 0) {
            $conflictsBase = @(Predict-Conflicts $cfg.baseRef $m.branch)
        }
        if ($remoteGone) {
            $warnings.Add("Module '$($m.name)' remote branch origin/$($m.branch) was deleted (PR merged?). Run delete-module $($m.name) -Force to clean up locally.")
        }
        if ($m.enabled) {
            if ($behindBase -gt 0) { $warnings.Add("Module '$($m.name)' is $behindBase commit(s) behind $($cfg.baseRef).") }
            if ($aheadOrig -gt 0) { $warnings.Add("Module '$($m.name)' has $aheadOrig unpushed commit(s).") }
            if (-not $wtPath) { $warnings.Add("Enabled module '$($m.name)' has no separate worktree.") }
            if ($dirtyCount -gt 0) { $warnings.Add("Worktree for '$($m.name)' has $dirtyCount uncommitted change(s).") }
            if ($conflictsBase.Count -gt 0) { $warnings.Add("Module '$($m.name)' has predicted conflict(s) with $($cfg.baseRef): $($conflictsBase -join ', ').") }
        }
        $modList += [PSCustomObject]@{
            name          = $m.name
            branch        = $m.branch
            enabled       = [bool]$m.enabled
            tip           = Short-Sha $sha
            tipFull       = $sha
            behindBase    = $behindBase
            aheadBase     = $aheadBase
            hasOrigin     = $hasOrigin
            remoteGone    = $remoteGone
            behindOrigin  = $behindOrig
            aheadOrigin   = $aheadOrig
            inSynced      = $inSynced
            plugins       = @($m.plugins)
            description   = $m.description
            worktree      = $wtPath
            clean         = $wtClean
            dirtyCount    = $dirtyCount
            conflictsBase = @($conflictsBase)
        }
    }

    return [PSCustomObject]@{
        mainRoot        = $MainRoot
        currentBranch   = $curBranch
        mainClean       = $mainClean
        baseRef         = $cfg.baseRef
        baseSha         = Short-Sha $baseSha
        mainBranch      = $cfg.mainBranch
        mainSha         = Short-Sha $mainSha
        syncedBranch    = $cfg.syncedBranch
        syncedSha       = Short-Sha $syncedSha
        syncedUpToDate  = $upToDate
        autoSync        = [bool]$cfg.autoSync
        hooksInstalled  = $hooksInstalled
        hooksTotal      = $HookNames.Count
        rerereEnabled   = $rerere
        pushGuard       = $pushGuard
        lockExists      = $lockExists
        devToolsStale   = $dtStale
        worktreesRoot   = $cfg.worktreesRoot
        affectedPlugins = @(Get-AffectedPlugins $cfg)
        modules         = $modList
        warnings        = @($warnings)
    }
}

function Do-Status {
    $cfg = Load-Config
    $snap = Collect-StatusSnapshot $cfg -IncludeConflicts:$Json
    if ($Json) {
        $snap | ConvertTo-Json -Depth 6
        return
    }
    Write-Host ""
    Write-Host "WinRust Multi-Module Sync Status" -ForegroundColor Cyan
    Write-Host "  Main checkout : $($snap.mainRoot) (branch: $($snap.currentBranch), clean: $($snap.mainClean))"
    Write-Host "  Base ref      : $($snap.baseRef) @ $($snap.baseSha)"
    Write-Host "  Local main    : $($snap.mainBranch) @ $(if ($snap.mainSha) { $snap.mainSha } else { '(missing)' })"
    $syncState = if (-not $snap.syncedSha) { 'NOT CREATED' } elseif ($snap.syncedUpToDate) { 'UP TO DATE' } else { 'NEEDS SYNC' }
    $syncColor = if ($snap.syncedUpToDate) { 'Green' } else { 'Yellow' }
    Write-Host -NoNewline "  Synced branch : $($snap.syncedBranch) @ $(if ($snap.syncedSha) { $snap.syncedSha } else { '(missing)' }) ["
    Write-Host -NoNewline $syncState -ForegroundColor $syncColor
    Write-Host "]"
    Write-Host "  Auto-sync     : enabled=$($snap.autoSync), hooks=$($snap.hooksInstalled)/$($snap.hooksTotal), pushGuard=$($snap.pushGuard)"
    Write-Host "  Worktrees dir : $($snap.worktreesRoot)"
    Write-Host ""

    $rows = foreach ($m in $snap.modules) {
        [PSCustomObject]@{
            Module   = $m.name
            Enabled  = if ($m.enabled) { 'yes' } else { 'no' }
            Tip      = if ($m.tip) { $m.tip } else { 'missing' }
            Behind   = $m.behindBase
            Ahead    = $m.aheadBase
            Origin   = if ($m.hasOrigin) { "^$($m.aheadOrigin) v$($m.behindOrigin)" } else { 'local' }
            InSynced = if ($m.inSynced) { 'yes' } else { 'no' }
            Plugins  = (@($m.plugins) -join ',')
            State    = if (-not $m.worktree) { 'no-wt' } elseif ($m.clean) { 'clean' } else { "$($m.dirtyCount) dirty" }
        }
    }
    $rows | Format-Table -AutoSize
}

function Do-Doctor {
    $cfg = Load-Config
    $snap = Collect-StatusSnapshot $cfg -IncludeConflicts
    # Dry-run full in-memory merge chain across all enabled modules
    $chainConflicts = @()
    $curCommit = Get-RefSha $cfg.baseRef
    foreach ($m in (Get-EnabledModules $cfg)) {
        $mSha = Get-RefSha "refs/heads/$($m.branch)"
        if (-not $mSha) {
            $chainConflicts += [PSCustomObject]@{ module = $m.name; files = @('(branch missing)') }
            continue
        }
        $mt = Invoke-Git $MainRoot @('merge-tree', '--write-tree', $curCommit, $mSha) -AllowFail
        if ($mt.ExitCode -ne 0) {
            $chainConflicts += [PSCustomObject]@{ module = $m.name; files = @(Parse-MergeTreeConflicts $mt.Lines) }
        } else {
            $tree = $mt.Lines[0].Trim()
            $curCommit = (Invoke-Git $MainRoot @('commit-tree', $tree, '-p', $curCommit, '-p', $mSha, '-m', "doctor dry-run: $($m.branch)")).Text
        }
    }

    $report = [PSCustomObject]@{
        ok             = ($snap.warnings.Count -eq 0 -and $chainConflicts.Count -eq 0)
        status         = $snap
        chainConflicts = $chainConflicts
    }
    if ($Json) {
        $report | ConvertTo-Json -Depth 7
        return
    }
    Write-Host ""
    Write-Host "WinRust Multi-Module Doctor" -ForegroundColor Cyan
    Write-Host "  Health        : $(if ($report.ok) { 'ALL CHECKS PASS' } else { "$($snap.warnings.Count) warning(s), $($chainConflicts.Count) merge-chain conflict(s)" })" -ForegroundColor $(if ($report.ok) { 'Green' } else { 'Yellow' })
    Write-Host "  Hooks         : $($snap.hooksInstalled)/$($snap.hooksTotal) (pre-commit guard + auto-sync)"
    Write-Host "  Push guard    : $($snap.pushGuard) (branch.$($snap.syncedBranch).pushRemote=no-push)"
    Write-Host "  git rerere    : $($snap.rerereEnabled)"
    Write-Host "  DevTools exe  : $(if ($snap.devToolsStale) { 'STALE (run build-devtools)' } else { 'up to date' })"
    if ($snap.warnings.Count -gt 0) {
        Write-Host ""
        Write-Host "Warnings:" -ForegroundColor Yellow
        foreach ($w in $snap.warnings) { Write-Host "  - $w" -ForegroundColor Yellow }
    }
    if ($chainConflicts.Count -gt 0) {
        Write-Host ""
        Write-Host "Predicted Sync Chain Conflicts:" -ForegroundColor Red
        foreach ($c in $chainConflicts) { Write-Host "  - $($c.module): $($c.files -join ', ')" -ForegroundColor Red }
    }
    Write-Host ""
}

function Do-Sync {
    $cfg = Load-Config

    if ($FromHook) {
        if ($env:WINRUST_NO_AUTOSYNC -eq '1' -or -not $cfg.autoSync) { return }
        if (Test-Path -LiteralPath $LockPath) { return }
        $enabledBranches = @((Get-EnabledModules $cfg) | ForEach-Object { $_.branch }) + @($cfg.mainBranch)
        if ($TriggerBranch -and ($enabledBranches -notcontains $TriggerBranch)) { return }
        $cur = (Invoke-Git $MainRoot @('symbolic-ref', '--short', 'HEAD') -AllowFail).Text
        if ($cur -ne $cfg.syncedBranch) {
            Write-Host "[winrust-sync] Skipped auto-sync (main checkout is on '$cur', not '$($cfg.syncedBranch)'). Run 'project\sync\sync.ps1 sync' when ready."
            return
        }
        if (-not (Test-RepoClean $MainRoot)) {
            Write-Host "[winrust-sync] Skipped auto-sync (main checkout has uncommitted changes). Run 'project\sync\sync.ps1 sync' once clean."
            return
        }
    }

    if (Test-Path -LiteralPath $LockPath) {
        if ($FromHook) { return }
        throw "Sync lock exists at $LockPath (another sync may be running; delete it if stale)."
    }

    $env:WINRUST_NO_AUTOSYNC = '1'
    New-Item -ItemType File -Path $LockPath -Force | Out-Null
    $syncResult = $null
    try {
        Ensure-LocalGitSettings $cfg
        if ($Fetch) { Do-Fetch $cfg }

        if (-not (Test-RepoClean $MainRoot)) {
            throw "Main checkout ($MainRoot) has uncommitted changes or an in-progress merge/rebase. Commit or stash before syncing."
        }

        $baseSha = Get-RefSha $cfg.baseRef
        if (-not $baseSha) { throw "Base ref '$($cfg.baseRef)' not found." }

        $enabled = Get-EnabledModules $cfg
        $resolved = @()
        foreach ($m in $enabled) {
            $sha = Ensure-LocalBranch $m.branch
            $resolved += [PSCustomObject]@{ name = $m.name; branch = $m.branch; sha = $sha }
        }

        $prevSynced = Get-RefSha "refs/heads/$($cfg.syncedBranch)"
        $curBranch = (Invoke-Git $MainRoot @('symbolic-ref', '--short', 'HEAD') -AllowFail).Text

        if ($curBranch -eq $cfg.syncedBranch -and (Is-SyncedUpToDate $cfg)) {
            Say "[sync] $($cfg.syncedBranch) is already up to date ($(Short-Sha $prevSynced))."
            $syncResult = [PSCustomObject]@{ changed = $false; syncedBranch = $cfg.syncedBranch; syncedSha = Short-Sha $prevSynced; modules = $resolved.Count; mode = 'noop' }
        } else {
            # Fast, zero-mtime-churn in-memory merge chain via git merge-tree + commit-tree.
            Say "[sync] Building $($cfg.syncedBranch) in-memory from $($cfg.baseRef) ($(Short-Sha $baseSha))..."
            $curCommit = $baseSha
            $conflictModule = $null
            $conflictFiles = @()
            foreach ($m in $resolved) {
                $mt = Invoke-Git $MainRoot @('merge-tree', '--write-tree', $curCommit, $m.sha) -AllowFail
                if ($mt.ExitCode -ne 0) {
                    $conflictModule = $m
                    $conflictFiles = @(Parse-MergeTreeConflicts $mt.Lines)
                    break
                }
                $treeSha = $mt.Lines[0].Trim()
                $curCommit = (Invoke-Git $MainRoot @('commit-tree', $treeSha, '-p', $curCommit, '-p', $m.sha, '-m', "sync: merge $($m.branch) into $($cfg.syncedBranch)")).Text
                Say "[sync]   merged $($m.branch) ($(Short-Sha $m.sha))"
            }

            if ($conflictModule) {
                if ($FromHook) {
                    Write-Host "[winrust-sync] Conflict merging '$($conflictModule.branch)' into '$($cfg.syncedBranch)' ($($conflictFiles -join ', ')); left working tree untouched. Resolve in the module worktree and re-sync."
                    return
                }
                if ($InteractiveConflict) {
                    Invoke-Git $MainRoot @('checkout', '-B', $cfg.syncedBranch, $curCommit) | Out-Null
                    Invoke-Git $MainRoot @('merge', '--no-ff', '--no-edit', '-m', "sync: merge $($conflictModule.branch) into $($cfg.syncedBranch)", $conflictModule.branch) -AllowFail | Out-Null
                }
                Write-Host ""
                Write-Host "[sync] MERGE CONFLICT while merging '$($conflictModule.branch)' into '$($cfg.syncedBranch)':" -ForegroundColor Red
                foreach ($f in $conflictFiles) { Write-Host "  - $f" -ForegroundColor Red }
                if ($InteractiveConflict) {
                    Write-Host "Conflict checked out in $MainRoot. Resolve, run 'git commit', and re-run sync." -ForegroundColor Yellow
                } else {
                    Write-Host "Left '$($cfg.syncedBranch)' untouched (non-destructive). Update/resolve '$($conflictModule.branch)' in its worktree or disable it, then re-sync." -ForegroundColor Yellow
                }
                exit 1
            }

            # Atomically update synced-main & working tree: git only touches files whose blob actually changed!
            Invoke-Git $MainRoot @('checkout', '-B', $cfg.syncedBranch, $curCommit) | Out-Null

            $stateObj = [PSCustomObject]@{
                syncedBranch = $cfg.syncedBranch
                syncedSha    = $curCommit
                baseRef      = $cfg.baseRef
                baseSha      = $baseSha
                updatedAt    = (Get-Date).ToString('o')
                modules      = $resolved
            }
            $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
            [IO.File]::WriteAllText($StatePath, ($stateObj | ConvertTo-Json -Depth 5), $utf8NoBom)
            if ($FromHook) {
                Write-Host "[winrust-sync] $($cfg.syncedBranch) updated -> $(Short-Sha $curCommit) (triggered by $TriggerBranch)"
            } else {
                Say "[sync] $($cfg.syncedBranch) ready @ $(Short-Sha $curCommit) with $($resolved.Count) module(s) (unchanged file mtimes preserved)."
            }
            $syncResult = [PSCustomObject]@{ changed = $true; syncedBranch = $cfg.syncedBranch; syncedSha = Short-Sha $curCommit; modules = $resolved.Count; mode = 'merge-tree' }
        }
    } finally {
        Remove-Item -LiteralPath $LockPath -ErrorAction SilentlyContinue
        Remove-Item Env:WINRUST_NO_AUTOSYNC -ErrorAction SilentlyContinue
    }

    if ($Check) { Do-Check }
    if ($Build) { Do-Build }
    if ($Install) { Do-Install }
    if ($Json -and $syncResult) { $syncResult | ConvertTo-Json -Depth 4 }
}

function Assert-OnSyncedBranch($cfg) {
    $cur = (Invoke-Git $MainRoot @('symbolic-ref', '--short', 'HEAD') -AllowFail).Text
    if ($cur -ne $cfg.syncedBranch) {
        throw "Main checkout is on '$cur', expected '$($cfg.syncedBranch)'. Run 'project\sync\sync.ps1 sync' first."
    }
}

function Do-Check {
    $cfg = Load-Config
    Assert-OnSyncedBranch $cfg
    $pkgs = Get-AffectedPlugins $cfg
    if ($pkgs.Count -eq 0) {
        Say "[check] Running full scripts\check.ps1..."
        & powershell -ExecutionPolicy Bypass -File (Join-Path $MainRoot 'scripts\check.ps1')
        if ($LASTEXITCODE -ne 0) { throw "check.ps1 failed" }
        return
    }
    foreach ($p in $pkgs) {
        Say "[check] Running scripts\check.ps1 -p $p..."
        & powershell -ExecutionPolicy Bypass -File (Join-Path $MainRoot 'scripts\check.ps1') -p $p
        if ($LASTEXITCODE -ne 0) { throw "check.ps1 -p $p failed" }
    }
}

function Do-Build {
    $cfg = Load-Config
    Assert-OnSyncedBranch $cfg
    if ($Fast) {
        $pkgs = Get-AffectedPlugins $cfg
        if ($pkgs.Count -eq 0) {
            Say "[build -Fast] No plugin packages listed in enabled modules; running full build-plugins.ps1..."
            & powershell -ExecutionPolicy Bypass -File (Join-Path $MainRoot 'scripts\build-plugins.ps1')
            if ($LASTEXITCODE -ne 0) { throw "build-plugins.ps1 failed" }
            return
        }
        $wsPkgs = @($pkgs | Where-Object { $_ -ne 'rust-search' })
        if ($wsPkgs.Count -gt 0) {
            $cArgs = @('build', '--release', '--locked')
            foreach ($p in $wsPkgs) { $cArgs += @('-p', $p) }
            Say "[build -Fast] cargo $($cArgs -join ' ')"
            Push-Location $MainRoot
            try {
                & cargo @cArgs
                if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
            } finally { Pop-Location }
        }
        if ($pkgs -contains 'rust-search') {
            Say "[build -Fast] cargo build --release --locked (plugins\rust-search)"
            Push-Location (Join-Path $MainRoot 'plugins\rust-search')
            try {
                & cargo build --release --locked
                if ($LASTEXITCODE -ne 0) { throw "rust-search build failed" }
            } finally { Pop-Location }
        }
        # Refresh matching payload\ entries from payload.txt
        $payloadDir = Join-Path $MainRoot 'payload'
        New-Item -ItemType Directory -Force $payloadDir | Out-Null
        foreach ($l in Get-Content (Join-Path $MainRoot 'payload.txt')) {
            if ($l -match '^\s*(#|$)') { continue }
            $name, $src = $l -split '=', 2
            $srcPath = Join-Path $MainRoot $src.Trim()
            if (Test-Path -LiteralPath $srcPath -PathType Leaf) {
                Copy-Item -LiteralPath $srcPath -Destination (Join-Path $payloadDir $name.Trim()) -Force
            }
        }
        Say "[build -Fast] payload\ refreshed for: $($pkgs -join ', ')"
        return
    }
    Say "[build] Running scripts\build-plugins.ps1 on $($cfg.syncedBranch)..."
    & powershell -ExecutionPolicy Bypass -File (Join-Path $MainRoot 'scripts\build-plugins.ps1')
    if ($LASTEXITCODE -ne 0) { throw "build-plugins.ps1 failed" }
}

function Do-BuildDevTools {
    $dtDir = Join-Path $MainRoot 'tools\dev-tools'
    if (-not (Test-Path -LiteralPath (Join-Path $dtDir 'Cargo.toml'))) {
        throw "tools\dev-tools not found in $MainRoot (is dev-tools enabled and synced?)"
    }
    $running = Get-Process -Name 'winrust-devtools' -ErrorAction SilentlyContinue
    if ($running) {
        Say "[build-devtools] Stopping running winrust-devtools.exe before rebuild..."
        $running | Stop-Process -Force
        Start-Sleep -Milliseconds 300
    }
    Push-Location $dtDir
    try {
        & cargo build --release
        if ($LASTEXITCODE -ne 0) { throw "dev-tools build failed" }
    } finally { Pop-Location }
    if ($running) {
        Start-Process -FilePath (Join-Path $dtDir 'target\release\winrust-devtools.exe') -WorkingDirectory $MainRoot
        Say "[build-devtools] Relaunched winrust-devtools.exe."
    } else {
        Say "[build-devtools] Built $dtDir\target\release\winrust-devtools.exe."
    }
}

function Do-Install {
    $cfg = Load-Config
    Assert-OnSyncedBranch $cfg
    $pkgs = Get-AffectedPlugins $cfg
    if ($pkgs.Count -eq 0) {
        Write-Warning "No plugins configured in enabled modules."
        return
    }
    foreach ($p in $pkgs) {
        Say "[install] Running scripts\update-plugin.ps1 $p (UAC prompt expected)..."
        & powershell -ExecutionPolicy Bypass -File (Join-Path $MainRoot 'scripts\update-plugin.ps1') $p
        if ($LASTEXITCODE -ne 0) { throw "update-plugin.ps1 $p failed" }
    }
}

function Ensure-WorktreeForModule($cfg, $m) {
    Ensure-LocalBranch $m.branch | Out-Null
    $wtMap = Get-WorktreeMap
    if ($wtMap.ContainsKey($m.branch)) {
        Say "[worktree] $($m.name) already checked out at $($wtMap[$m.branch])"
        return $wtMap[$m.branch]
    }
    if (-not (Test-Path -LiteralPath $cfg.worktreesRoot)) {
        New-Item -ItemType Directory -Path $cfg.worktreesRoot -Force | Out-Null
    }
    $dest = Join-Path $cfg.worktreesRoot $m.name
    if (Test-Path -LiteralPath $dest) {
        throw "Path already exists and is not registered as worktree for '$($m.branch)': $dest"
    }
    Say "[worktree] Creating $dest -> branch '$($m.branch)'..."
    Invoke-Git $MainRoot @('worktree', 'add', $dest, $m.branch) | Out-Null
    return $dest
}

function Do-Worktrees {
    $cfg = Load-Config
    $targets = if ($Target) {
        $found = $cfg.modules | Where-Object { $_.name -eq $Target -or $_.branch -eq $Target }
        if (-not $found) { throw "Unknown module '$Target'." }
        @($found)
    } else {
        Get-EnabledModules $cfg
    }
    foreach ($m in $targets) { Ensure-WorktreeForModule $cfg $m | Out-Null }
}

function Remove-WorktreeSafe([string]$WtPath, [switch]$ForceRemove) {
    $rmArgs = if ($ForceRemove) { @('worktree', 'remove', '--force', $WtPath) } else { @('worktree', 'remove', $WtPath) }
    $res = Invoke-Git $MainRoot $rmArgs -AllowFail
    Invoke-Git $MainRoot @('worktree', 'prune') -AllowFail | Out-Null
    if (Test-Path -LiteralPath $WtPath) {
        for ($i = 0; $i -lt 3; $i++) {
            Start-Sleep -Milliseconds 250
            Remove-Item -LiteralPath $WtPath -Recurse -Force -ErrorAction SilentlyContinue
            if (-not (Test-Path -LiteralPath $WtPath)) { break }
        }
    }
    if (Test-Path -LiteralPath $WtPath) {
        $wtMap = Get-WorktreeMap
        if ($wtMap.Values -contains ($WtPath -replace '\\', '/') -or $wtMap.Values -contains $WtPath) {
            throw "Failed to remove worktree $WtPath (exit $($res.ExitCode)): $($res.Text)"
        }
        Write-Warning "[worktree] Worktree unregistered, but folder '$WtPath' is still locked by another app (e.g. Explorer/IDE). Close it and delete the empty folder."
    }
}

function Do-RemoveWorktree {
    if (-not $Target) { throw "Specify a module name: sync.ps1 remove-worktree <module>" }
    $cfg = Load-Config
    $m = $cfg.modules | Where-Object { $_.name -eq $Target -or $_.branch -eq $Target } | Select-Object -First 1
    if (-not $m) { throw "Unknown module '$Target'." }
    $wtMap = Get-WorktreeMap
    if (-not $wtMap.ContainsKey($m.branch)) {
        Say "[worktree] No worktree exists for '$($m.branch)'."
        return
    }
    $p = $wtMap[$m.branch]
    if ($p -eq $MainRoot) { throw "Refusing to remove the main checkout." }
    Remove-WorktreeSafe $p -ForceRemove:$Force
    Say "[worktree] Removed $p (branch '$($m.branch)' kept)."
}

function Update-SingleModule($cfg, $m) {
    $wtPath = Ensure-WorktreeForModule $cfg $m
    if (-not (Test-RepoClean $wtPath)) {
        throw "Worktree for '$($m.name)' ($wtPath) has uncommitted changes. Commit or stash first."
    }
    $env:WINRUST_NO_AUTOSYNC = '1'
    try {
        $originRef = "refs/remotes/origin/$($m.branch)"
        if (Get-RefSha $originRef) {
            $anc = Invoke-Git $wtPath @('merge-base', '--is-ancestor', 'HEAD', "origin/$($m.branch)") -AllowFail
            if ($anc.ExitCode -eq 0) {
                $behind = (Invoke-Git $wtPath @('rev-list', '--count', "HEAD..origin/$($m.branch)") -AllowFail).Text
                if ($behind -and [int]$behind -gt 0) {
                    Say "[update-module] Fast-forwarding $($m.branch) to origin/$($m.branch) (+$behind commit(s))..."
                    Invoke-Git $wtPath @('merge', '--ff-only', "origin/$($m.branch)") | Out-Null
                }
            }
        }
        if ($Rebase) {
            Say "[update-module] Rebasing $($m.branch) onto $($cfg.baseRef) in $wtPath..."
            Invoke-Git $wtPath @('rebase', $cfg.baseRef) | Out-Null
        } else {
            Say "[update-module] Merging $($cfg.baseRef) into $($m.branch) in $wtPath..."
            Invoke-Git $wtPath @('merge', '--no-edit', $cfg.baseRef) | Out-Null
        }
    } finally {
        Remove-Item Env:WINRUST_NO_AUTOSYNC -ErrorAction SilentlyContinue
    }
    Say "[update-module] $($m.branch) updated cleanly against $($cfg.baseRef)."
}

function Do-UpdateModule {
    if (-not $Target) { throw "Specify a module name: sync.ps1 update-module <module>" }
    $cfg = Load-Config
    $m = $cfg.modules | Where-Object { $_.name -eq $Target -or $_.branch -eq $Target } | Select-Object -First 1
    if (-not $m) { throw "Unknown module '$Target'." }
    if ($Fetch) { Do-Fetch $cfg }
    Update-SingleModule $cfg $m
    if (-not $NoSync -and $m.enabled) { Do-Sync }
}

function Do-UpdateAll {
    $cfg = Load-Config
    if ($Fetch) { Do-Fetch $cfg }
    $failed = @()
    foreach ($m in (Get-EnabledModules $cfg)) {
        try {
            Update-SingleModule $cfg $m
        } catch {
            Write-Warning "[update-all] Skipped $($m.name): $_"
            $failed += $m.name
        }
    }
    if (-not $NoSync) { Do-Sync }
    if ($failed.Count -gt 0) {
        Write-Warning "[update-all] Modules needing manual attention: $($failed -join ', ')"
    }
}

function Do-AddModule {
    if (-not $Target) { throw "Specify a module name: sync.ps1 add-module <name>" }
    $cfg = Load-Config
    if ($cfg.modules | Where-Object { $_.name -eq $Target }) {
        throw "Module '$Target' already exists in modules.json."
    }
    $br = if ($Branch) { $Branch } else { $Target }
    if ($CreateBranch -and -not (Get-RefSha "refs/heads/$br")) {
        Invoke-Git $MainRoot @('branch', $br, $cfg.baseRef) | Out-Null
        Say "[add-module] Created branch '$br' from $($cfg.baseRef)."
    }
    $pluginList = @()
    foreach ($p in $Plugins) {
        foreach ($item in ($p -split ',')) {
            $trimmed = $item.Trim()
            if ($trimmed) { $pluginList += $trimmed }
        }
    }
    $entry = [PSCustomObject]@{
        name        = $Target
        branch      = $br
        enabled     = (-not $Disabled.IsPresent)
        plugins     = $pluginList
        description = $Description
    }
    $cfg.modules = @($cfg.modules) + @($entry)
    Save-Config $cfg
    Say "[add-module] Registered '$Target' (branch: $br, enabled: $($entry.enabled))."
}

function Do-DeleteModule {
    if (-not $Target) { throw "Specify a module name: sync.ps1 delete-module <name> [-Force] [-KeepBranch]" }
    $cfg = Load-Config
    $m = $cfg.modules | Where-Object { $_.name -eq $Target -or $_.branch -eq $Target } | Select-Object -First 1
    if (-not $m) { throw "Unknown module '$Target'." }
    if ($m.name -eq 'project' -or $m.branch -eq 'project') {
        throw "Refusing to delete the core 'project' workspace module."
    }
    $wasEnabled = [bool]$m.enabled
    $br = $m.branch

    # 1. Remove worktree if present (Windows-resilient against transient folder locks)
    $wtMap = Get-WorktreeMap
    if ($wtMap.ContainsKey($br)) {
        $wtPath = $wtMap[$br]
        if ($wtPath -eq $MainRoot) {
            throw "Refusing to remove main checkout (branch '$br' is checked out in $MainRoot)."
        }
        Say "[delete-module] Removing worktree $wtPath..."
        Remove-WorktreeSafe $wtPath -ForceRemove:$Force
    } else {
        $orphanDir = Join-Path $cfg.worktreesRoot $m.name
        if (Test-Path -LiteralPath $orphanDir) {
            Remove-Item -LiteralPath $orphanDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }

    # 2. Delete local branch unless -KeepBranch
    if (-not $KeepBranch -and (Get-RefSha "refs/heads/$br")) {
        $flag = if ($Force) { '-D' } else { '-d' }
        Say "[delete-module] Deleting local branch '$br' (git branch $flag)..."
        Invoke-Git $MainRoot @('branch', $flag, $br) | Out-Null
    }

    # 3. Remove from modules.json
    $cfg.modules = @($cfg.modules | Where-Object { $_.name -ne $m.name })
    Save-Config $cfg
    Say "[delete-module] Removed '$($m.name)' from modules.json."

    if ($wasEnabled -and -not $NoSync) {
        Do-Sync
    }
}

function Do-ToggleModule([bool]$Enable) {
    if (-not $Target) { throw "Specify a module name." }
    $cfg = Load-Config
    $m = $cfg.modules | Where-Object { $_.name -eq $Target -or $_.branch -eq $Target } | Select-Object -First 1
    if (-not $m) { throw "Unknown module '$Target'." }
    $m.enabled = $Enable
    Save-Config $cfg
    Say "[module] '$($m.name)' enabled = $Enable. Run 'project\sync\sync.ps1 sync' to rebuild $($cfg.syncedBranch)."
}

function Write-HookFile([string]$HookName, [string]$Body) {
    $hookPath = Join-Path $HooksDir $HookName
    if ((Test-Path -LiteralPath $hookPath) -and -not ((Get-Content -LiteralPath $hookPath -Raw) -match [regex]::Escape($HookMarker))) {
        $backup = "$hookPath.pre-winrust-sync"
        Copy-Item -LiteralPath $hookPath -Destination $backup -Force
        Say "[hooks] Backed up existing $HookName -> $backup"
    }
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($hookPath, ($Body -replace "`r`n", "`n") + "`n", $utf8NoBom)
}

function Do-InstallHooks {
    $cfg = Load-Config
    Ensure-LocalGitSettings $cfg
    $scriptPath = (Join-Path $PSScriptRoot 'sync.ps1') -replace '\\', '/'
    $wtRootDisp = $cfg.worktreesRoot -replace '\\', '/'

    $preBody = @"
#!/bin/sh
$HookMarker
[ "`${WINRUST_NO_AUTOSYNC:-0}" = "1" ] && exit 0
branch=`$(git symbolic-ref --short HEAD 2>/dev/null || true)
if [ "`$branch" = "$($cfg.syncedBranch)" ]; then
  echo "[winrust-sync] Refusing direct commit on '$($cfg.syncedBranch)' (this branch is auto-rebuilt by sync.ps1)." >&2
  echo "[winrust-sync] Work inside a module worktree ($wtRootDisp/<module>) or create one: project\\sync\\sync.ps1 add-module <name> -CreateBranch" >&2
  exit 1
fi
exit 0
"@
    Write-HookFile 'pre-commit' $preBody

    foreach ($hook in $PostHookNames) {
        $body = @"
#!/bin/sh
$HookMarker
[ "`${WINRUST_NO_AUTOSYNC:-0}" = "1" ] && exit 0
branch=`$(git symbolic-ref --short HEAD 2>/dev/null || true)
[ -z "`$branch" ] && exit 0
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$scriptPath" sync -FromHook -TriggerBranch "`$branch" -Quiet || true
exit 0
"@
        Write-HookFile $hook $body
    }
    Say "[hooks] Installed hooks ($($HookNames -join ', ')) in $HooksDir."
}

function Do-UninstallHooks {
    foreach ($hook in $HookNames) {
        $hookPath = Join-Path $HooksDir $hook
        if ((Test-Path -LiteralPath $hookPath) -and ((Get-Content -LiteralPath $hookPath -Raw) -match [regex]::Escape($HookMarker))) {
            Remove-Item -LiteralPath $hookPath -Force
            $backup = "$hookPath.pre-winrust-sync"
            if (Test-Path -LiteralPath $backup) { Move-Item -LiteralPath $backup -Destination $hookPath -Force }
            Say "[hooks] Removed $hook"
        }
    }
}

switch ($Command) {
    'status'          { Do-Status }
    'doctor'          { Do-Doctor }
    'sync'            { Do-Sync }
    'worktrees'       { Do-Worktrees }
    'worktree'        { Do-Worktrees }
    'remove-worktree' { Do-RemoveWorktree }
    'update-module'   { Do-UpdateModule }
    'update-all'      { Do-UpdateAll }
    'add-module'      { Do-AddModule }
    'delete-module'   { Do-DeleteModule }
    'enable'          { Do-ToggleModule $true }
    'disable'         { Do-ToggleModule $false }
    'check'           { Do-Check }
    'build'           { Do-Build }
    'build-devtools'  { Do-BuildDevTools }
    'install'         { Do-Install }
    'install-hooks'   { Do-InstallHooks }
    'uninstall-hooks' { Do-UninstallHooks }
}
