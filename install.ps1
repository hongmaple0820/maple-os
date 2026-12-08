#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Hardened atomic installer, updater, health doctor, and safe uninstaller for Magpie Deck (鹊枢) on Windows.
  - Works from any working directory; supports offline ZIP (with SHA-256 verification) or local repo/bundle install.
  - Uses staging + pre-swap CLI self-test + backup/automatic rollback on failure.
  - Preserves ~/.magpie-deck (or MAGPIE_DECK_HOME) user data on update/uninstall unless -PurgeData is passed.
#>
param(
    [ValidateSet("install", "update", "uninstall", "status")]
    [string]$Action = "install",
    [string]$OfflineZip = "",
    [string]$Sha256Sums = "",
    [string]$ExpectedSha256 = "",
    [string]$InstallDir = "$env:LOCALAPPDATA\MagpieDeck",
    [string]$BinDir = "",
    [switch]$NoPath,
    [switch]$PurgeData,
    [switch]$Yes
)

$ErrorActionPreference = "Stop"
$ScriptRoot = $PSScriptRoot
if (-not $BinDir) { $BinDir = Join-Path $InstallDir "bin" }
$DeckHome = if ($env:MAGPIE_DECK_HOME) { $env:MAGPIE_DECK_HOME } else { Join-Path $env:USERPROFILE ".magpie-deck" }

function Assert-SafeTargetDir([string]$PathStr, [string]$Label) {
    if (-not $PathStr -or -not $PathStr.Trim()) {
        throw "$Label cannot be empty."
    }
    $full = [System.IO.Path]::GetFullPath($PathStr).TrimEnd('\', '/')
    $root = [System.IO.Path]::GetPathRoot($full).TrimEnd('\', '/')
    if ($full.Equals($root, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing dangerous $Label equal to drive root: $full"
    }
    $protected = @(
        $env:USERPROFILE,
        $env:LOCALAPPDATA,
        $env:APPDATA,
        $env:ProgramFiles,
        ${env:ProgramFiles(x86)},
        $env:SystemRoot,
        [System.IO.Path]::GetTempPath().TrimEnd('\', '/')
    ) | Where-Object { $_ } | ForEach-Object { [System.IO.Path]::GetFullPath($_).TrimEnd('\', '/') }
    if ($protected -contains $full) {
        throw "Refusing dangerous $Label targeting system/user root directory: $full"
    }
    return $full
}

function Assert-Node22 {
    $nodeCmd = Get-Command node -ErrorAction SilentlyContinue
    if (-not $nodeCmd) {
        throw "Node.js >= 22.0.0 is required but 'node' was not found in PATH."
    }
    $verRaw = (& node -v 2>$null).Trim()
    if ($verRaw -notmatch '^v(\d+)\.') {
        throw "Unable to parse Node.js version: '$verRaw' (Node.js >= 22.0.0 required)."
    }
    $major = [int]$Matches[1]
    if ($major -lt 22) {
        throw "Node.js >= 22.0.0 is required (found $verRaw)."
    }
    return $verRaw
}

function Set-WorkspaceJunctions([string]$RootDir) {
    $nmScope = Join-Path $RootDir "node_modules\@magpie-deck"
    New-Item -ItemType Directory -Path $nmScope -Force | Out-Null
    foreach ($parent in @("packages", "apps", "plugins")) {
        $parentDir = Join-Path $RootDir $parent
        if (-not (Test-Path -LiteralPath $parentDir)) { continue }
        foreach ($dir in (Get-ChildItem -LiteralPath $parentDir -Directory)) {
            $pj = Join-Path $dir.FullName "package.json"
            if (-not (Test-Path -LiteralPath $pj)) { continue }
            $meta = Get-Content -LiteralPath $pj -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($meta.name -and $meta.name.StartsWith("@magpie-deck/")) {
                $shortName = $meta.name.Substring("@magpie-deck/".Length)
                $linkPath = Join-Path $nmScope $shortName
                if (Test-Path -LiteralPath $linkPath) { Remove-Item -LiteralPath $linkPath -Force -Recurse }
                New-Item -ItemType Junction -Path $linkPath -Target $dir.FullName | Out-Null
            }
        }
    }
}

function Invoke-NodeCliVersion([string]$CliPath) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $raw = & node --no-warnings $CliPath --version 2>$null
        $ec = $LASTEXITCODE
        return @{ Ok = ($ec -eq 0); Text = (($raw | Out-String).Trim()) }
    } finally {
        $ErrorActionPreference = $prev
    }
}

function Stop-ScopedInstallProcesses([string]$InstallFull) {
    $norm = $InstallFull.ToLowerInvariant()
    $procs = Get-CimInstance Win32_Process -Filter "Name = 'node.exe' OR Name = 'magpie-deck-stage.exe'" -ErrorAction SilentlyContinue
    $stopped = 0
    foreach ($p in $procs) {
        $exe = ([string]$p.ExecutablePath).ToLowerInvariant()
        $cmd = ([string]$p.CommandLine).ToLowerInvariant()
        if (($exe -and $exe.StartsWith($norm)) -or ($cmd -and $cmd.Contains($norm))) {
            Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
            $stopped += 1
        }
    }
    if ($stopped -gt 0) {
        Start-Sleep -Milliseconds 350
    }
    return $stopped
}

function Remove-DirWithRetry([string]$DirPath, [int]$Attempts = 4) {
    if (-not (Test-Path -LiteralPath $DirPath)) { return }
    for ($i = 1; $i -le $Attempts; $i += 1) {
        try {
            Remove-Item -LiteralPath $DirPath -Recurse -Force -ErrorAction Stop
            return
        } catch {
            if ($i -eq $Attempts) { throw }
            Start-Sleep -Milliseconds (250 * $i)
        }
    }
}

function Verify-ArchiveSha256([string]$ArchivePath, [string]$ExpectedHash, [string]$SumsFile) {
    $actual = (Get-FileHash -LiteralPath $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $targetHash = if ($ExpectedHash) { $ExpectedHash.Trim().ToLowerInvariant() } else { "" }

    $resolvedSums = $SumsFile
    if (-not $resolvedSums -and -not $targetHash) {
        $autoSums = Join-Path (Split-Path -Parent $ArchivePath) "SHA256SUMS.txt"
        if (Test-Path -LiteralPath $autoSums) { $resolvedSums = $autoSums }
    }

    if (-not $targetHash -and $resolvedSums) {
        if (-not (Test-Path -LiteralPath $resolvedSums)) {
            throw "SHA256SUMS file not found: $resolvedSums"
        }
        $archiveName = [System.IO.Path]::GetFileName($ArchivePath)
        foreach ($line in (Get-Content -LiteralPath $resolvedSums -Encoding UTF8)) {
            if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
                $entryFile = [System.IO.Path]::GetFileName($Matches[2].Trim())
                if ($entryFile.Equals($archiveName, [System.StringComparison]::OrdinalIgnoreCase)) {
                    $targetHash = $Matches[1].ToLowerInvariant()
                    break
                }
            }
        }
        if (-not $targetHash) {
            throw "No matching SHA-256 entry for '$archiveName' in $resolvedSums"
        }
    }

    if ($targetHash) {
        if (-not $actual.Equals($targetHash, [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "SHA-256 checksum mismatch for ${ArchivePath}: expected=$targetHash actual=$actual"
        }
        Write-Host "SHA-256 verified: $actual"
    }
    return $actual
}

function Copy-CleanTree([string]$SrcDir, [string]$DstDir) {
    $skipDirs = @("node_modules", ".git", "target", ".gradle", "build", ".hvigor", "oh_modules", "dist", "coverage", ".build")
    $null = New-Item -ItemType Directory -Path $DstDir -Force
    foreach ($ent in (Get-ChildItem -LiteralPath $SrcDir -Force)) {
        if ($ent.PSIsContainer) {
            if ($skipDirs -contains $ent.Name) { continue }
            Copy-CleanTree $ent.FullName (Join-Path $DstDir $ent.Name)
        } else {
            if ($ent.Name -match '\.(apk|hap|rpk|tgz|zip)$' -or $ent.Name -eq "local.properties") { continue }
            Copy-Item -LiteralPath $ent.FullName -Destination (Join-Path $DstDir $ent.Name) -Force
        }
    }
}

function Update-UserPath([string]$TargetBin, [ValidateSet("add", "remove")]$Op) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = @()
    if ($current) {
        $parts = $current.Split(';') | Where-Object { $_ -and $_.Trim() }
    }
    $normTarget = $TargetBin.TrimEnd('\', '/')
    if ($Op -eq "add") {
        $exists = $parts | Where-Object { $_.TrimEnd('\', '/').Equals($normTarget, [System.StringComparison]::OrdinalIgnoreCase) }
        if (-not $exists) {
            $next = ($parts + $normTarget) -join ';'
            [Environment]::SetEnvironmentVariable("Path", $next, "User")
        }
    } else {
        $filtered = $parts | Where-Object { -not $_.TrimEnd('\', '/').Equals($normTarget, [System.StringComparison]::OrdinalIgnoreCase) }
        $next = $filtered -join ';'
        if ($next -ne $current) {
            [Environment]::SetEnvironmentVariable("Path", $next, "User")
        }
    }
}

$InstallFull = Assert-SafeTargetDir $InstallDir "InstallDir"
$BinFull = Assert-SafeTargetDir $BinDir "BinDir"

if ($Action -eq "status") {
    $pkgFile = Join-Path $InstallFull "package.json"
    $manifestFile = Join-Path $InstallFull "install-manifest.json"
    $cliFile = Join-Path $InstallFull "apps\daemon\src\cli.mjs"
    $stageExe = Join-Path $InstallFull "apps\desktop-rust\magpie-deck-stage.exe"
    $shimCmd = Join-Path $BinFull "magpie-deckd.cmd"
    $lockFile = Join-Path $DeckHome "daemon.lock"

    $installed = Test-Path -LiteralPath $pkgFile
    $ver = "not-installed"
    $cliOk = $false
    if ($installed -and (Test-Path -LiteralPath $cliFile)) {
        $chk = Invoke-NodeCliVersion $cliFile
        $cliOk = $chk.Ok
        if ($chk.Text) { $ver = $chk.Text }
    }
    $daemonState = "stopped"
    if (Test-Path -LiteralPath $lockFile) {
        try {
            $lk = Get-Content -LiteralPath $lockFile -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($lk.pid -and (Get-Process -Id ([int]$lk.pid) -ErrorAction SilentlyContinue)) {
                $daemonState = "running (pid=$($lk.pid), port=$($lk.httpPort))"
            } else {
                $daemonState = "stale-lock"
            }
        } catch { $daemonState = "unreadable-lock" }
    }

    Write-Host "Magpie Deck InstallDir : $InstallFull (installed=$installed)"
    Write-Host "Installed Version      : $ver (cliHealthy=$cliOk, manifest=$(Test-Path -LiteralPath $manifestFile))"
    Write-Host "CLI Shim               : $shimCmd (exists=$(Test-Path -LiteralPath $shimCmd))"
    Write-Host "Rust Stage Binary      : $stageExe (exists=$(Test-Path -LiteralPath $stageExe))"
    Write-Host "Daemon Status          : $daemonState"
    Write-Host "Runtime Home (kept)    : $DeckHome (exists=$(Test-Path -LiteralPath $DeckHome))"
    exit 0
}

if ($Action -eq "uninstall") {
    $null = Stop-ScopedInstallProcesses $InstallFull
    foreach ($shim in @("magpie-deckd.cmd", "magpie-deck-stage.cmd")) {
        $p = Join-Path $BinFull $shim
        if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Force }
    }
    if (-not $NoPath) {
        try { Update-UserPath $BinFull "remove" } catch { }
    }
    if (Test-Path -LiteralPath $InstallFull) {
        Remove-DirWithRetry $InstallFull
        Write-Host "Removed program directory: $InstallFull"
    } else {
        Write-Host "Program directory not present: $InstallFull"
    }

    if ($PurgeData) {
        $SafeHome = Assert-SafeTargetDir $DeckHome "MAGPIE_DECK_HOME"
        if (Test-Path -LiteralPath $SafeHome) {
            if (-not $Yes -and [Environment]::UserInteractive) {
                $ans = Read-Host "Delete runtime data & SQLite ledgers at '$SafeHome'? (y/N)"
                if ($ans -notmatch '^(y|yes)$') {
                    Write-Host "Skipped purging user data at $SafeHome."
                    exit 0
                }
            }
            Remove-DirWithRetry $SafeHome
            Write-Host "Purged runtime data directory: $SafeHome"
        }
    } else {
        Write-Host "Preserved user configuration & ledger at: $DeckHome (pass -PurgeData to delete)."
    }
    exit 0
}

$nodeVer = Assert-Node22
$SourceRoot = $ScriptRoot
$TempExtract = $null
$StagingDir = "$InstallFull.staging-$([System.Guid]::NewGuid().ToString('N').Substring(0, 8))"
$BackupDir = "$InstallFull.backup-$([System.Guid]::NewGuid().ToString('N').Substring(0, 8))"
$ArchiveHash = $null
$MovedExisting = $false

try {
    if ($OfflineZip) {
        $resolvedZip = (Resolve-Path -LiteralPath $OfflineZip -ErrorAction Stop).Path
        $ArchiveHash = Verify-ArchiveSha256 $resolvedZip $ExpectedSha256 $Sha256Sums
        $TempExtract = Join-Path ([System.IO.Path]::GetTempPath()) ("magpie-deck-install-" + [System.Guid]::NewGuid().ToString("N").Substring(0, 8))
        New-Item -ItemType Directory -Path $TempExtract -Force | Out-Null
        Expand-Archive -LiteralPath $resolvedZip -DestinationPath $TempExtract -Force
        $SourceRoot = $TempExtract
        $nested = Get-ChildItem -LiteralPath $TempExtract -Directory | Where-Object { Test-Path (Join-Path $_.FullName "packages\core\package.json") } | Select-Object -First 1
        if ($nested) { $SourceRoot = $nested.FullName }
    }

    if (-not (Test-Path -LiteralPath (Join-Path $SourceRoot "apps\daemon\src\cli.mjs"))) {
        throw "Invalid Magpie Deck bundle root: missing apps\daemon\src\cli.mjs under $SourceRoot"
    }

    New-Item -ItemType Directory -Path $StagingDir -Force | Out-Null

    foreach ($file in @("package.json", "LICENSE", "THIRD-PARTY-NOTICES.md")) {
        $src = Join-Path $SourceRoot $file
        if (Test-Path -LiteralPath $src) {
            Copy-Item -LiteralPath $src -Destination (Join-Path $StagingDir $file) -Force
        }
    }

    foreach ($dir in @("packages", "plugins")) {
        $srcDir = Join-Path $SourceRoot $dir
        if (Test-Path -LiteralPath $srcDir) {
            Copy-CleanTree $srcDir (Join-Path $StagingDir $dir)
        }
    }

    foreach ($app in @("daemon", "web-cockpit")) {
        $srcApp = Join-Path $SourceRoot "apps\$app"
        if (Test-Path -LiteralPath $srcApp) {
            Copy-CleanTree $srcApp (Join-Path $StagingDir "apps\$app")
        }
    }

    # Copy native Rust stage binary if present either at apps/desktop-rust/ or target/release/
    $rustStageDst = Join-Path $StagingDir "apps\desktop-rust"
    foreach ($candidateExe in @(
        (Join-Path $SourceRoot "apps\desktop-rust\magpie-deck-stage.exe"),
        (Join-Path $SourceRoot "apps\desktop-rust\target\release\magpie-deck-stage.exe")
    )) {
        if (Test-Path -LiteralPath $candidateExe) {
            New-Item -ItemType Directory -Path $rustStageDst -Force | Out-Null
            Copy-Item -LiteralPath $candidateExe -Destination (Join-Path $rustStageDst "magpie-deck-stage.exe") -Force
            break
        }
    }
    foreach ($candidateDll in @(
        (Join-Path $SourceRoot "apps\desktop-rust\WebView2Loader.dll"),
        (Get-ChildItem -Path (Join-Path $SourceRoot "apps\desktop-rust\target\release\build") -Recurse -Filter "WebView2Loader.dll" -ErrorAction SilentlyContinue | Where-Object { $_.FullName -match '\\x64\\' } | Select-Object -First 1 -ExpandProperty FullName)
    )) {
        if ($candidateDll -and (Test-Path -LiteralPath $candidateDll)) {
            New-Item -ItemType Directory -Path $rustStageDst -Force | Out-Null
            Copy-Item -LiteralPath $candidateDll -Destination (Join-Path $rustStageDst "WebView2Loader.dll") -Force
            break
        }
    }

    # Link workspace junctions inside staging BEFORE swap for pre-swap self-test
    Set-WorkspaceJunctions $StagingDir

    # Pre-swap CLI smoke verification
    $stagedCli = Join-Path $StagingDir "apps\daemon\src\cli.mjs"
    $stagedCheck = Invoke-NodeCliVersion $stagedCli
    if (-not $stagedCheck.Ok) {
        throw "Staged daemon CLI self-check failed: $($stagedCheck.Text)"
    }
    $cliVersionOut = $stagedCheck.Text

    # Preserve installedAt timestamp if updating
    $priorInstalledAt = $null
    $priorManifest = Join-Path $InstallFull "install-manifest.json"
    if (Test-Path -LiteralPath $priorManifest) {
        try {
            $priorInstalledAt = (Get-Content -LiteralPath $priorManifest -Raw -Encoding UTF8 | ConvertFrom-Json).installedAt
        } catch {}
    }

    # Atomic swap with rollback protection
    $null = Stop-ScopedInstallProcesses $InstallFull
    if (Test-Path -LiteralPath $InstallFull) {
        Move-Item -LiteralPath $InstallFull -Destination $BackupDir -Force
        $MovedExisting = $true
    }

    New-Item -ItemType Directory -Path (Split-Path -Parent $InstallFull) -Force | Out-Null
    Move-Item -LiteralPath $StagingDir -Destination $InstallFull -Force
    New-Item -ItemType Directory -Path $BinFull -Force | Out-Null

    # Relink NTFS junctions after atomic move (Windows NTFS junctions store absolute target paths)
    Set-WorkspaceJunctions $InstallFull

    $liveCli = Join-Path $InstallFull "apps\daemon\src\cli.mjs"
    $liveCheck = Invoke-NodeCliVersion $liveCli
    if (-not $liveCheck.Ok) {
        throw "Post-swap daemon CLI check failed: $($liveCheck.Text)"
    }
    $shimPath = Join-Path $BinFull "magpie-deckd.cmd"
    "@echo off`r`nnode --no-warnings `"$liveCli`" %*`r`n" | Set-Content -LiteralPath $shimPath -Encoding ASCII

    $liveStageExe = Join-Path $InstallFull "apps\desktop-rust\magpie-deck-stage.exe"
    if (Test-Path -LiteralPath $liveStageExe) {
        "@echo off`r`n`"$liveStageExe`" %*`r`n" | Set-Content -LiteralPath (Join-Path $BinFull "magpie-deck-stage.cmd") -Encoding ASCII
    }

    $nowIso = [DateTimeOffset]::UtcNow.ToString("o")
    $manifestObj = [ordered]@{
        schema        = "magpie-deck.install.v1"
        version       = $cliVersionOut
        nodeVersion   = $nodeVer
        action        = $Action
        installedAt   = if ($priorInstalledAt) { $priorInstalledAt } else { $nowIso }
        updatedAt     = $nowIso
        source        = if ($OfflineZip) { [System.IO.Path]::GetFileName($OfflineZip) } else { "local-tree" }
        archiveSha256 = $ArchiveHash
        installDir    = $InstallFull
        binDir        = $BinFull
        stageBinary   = (Test-Path -LiteralPath $liveStageExe)
    }
    $manifestJson = ($manifestObj | ConvertTo-Json -Depth 4) + "`n"
    [System.IO.File]::WriteAllText((Join-Path $InstallFull "install-manifest.json"), $manifestJson, [System.Text.UTF8Encoding]::new($false))

    if (-not $NoPath) {
        try { Update-UserPath $BinFull "add" } catch { Write-Warning "Could not update User PATH automatically: $_" }
    }

    if ($MovedExisting -and (Test-Path -LiteralPath $BackupDir)) {
        Remove-DirWithRetry $BackupDir
    }

    Write-Host "Installed Magpie Deck ($cliVersionOut, action=$Action) to $InstallFull"
    Write-Host "Run daemon: `"$shimPath`" --locale zh"
    Write-Host "User data preserved at: $DeckHome"
} catch {
    $origErr = $_
    if ($MovedExisting -and (Test-Path -LiteralPath $BackupDir)) {
        try {
            if (Test-Path -LiteralPath $InstallFull) {
                Remove-DirWithRetry $InstallFull
            }
            Move-Item -LiteralPath $BackupDir -Destination $InstallFull -Force
            Set-WorkspaceJunctions $InstallFull
            Write-Warning "Install/update failed and automatically rolled back previous installation at $InstallFull."
        } catch {
            Write-Warning "Rollback encountered an error: $_"
        }
    }
    throw $origErr
} finally {
    if (Test-Path -LiteralPath $StagingDir) {
        Remove-DirWithRetry $StagingDir
    }
    if ($TempExtract -and (Test-Path -LiteralPath $TempExtract)) {
        Remove-DirWithRetry $TempExtract
    }
}
