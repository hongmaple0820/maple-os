# Magpie Deck (鹊枢) Dual-Track Release Entry (Windows PowerShell)
param(
    [ValidateSet("split", "github", "github-only", "rust-only", "npm-only", "pack", "ci", "local")]
    [string]$Mode = "split",
    [string]$Version = "",
    [switch]$DryRun,
    [switch]$BuildRust,
    [switch]$SkipRust,
    [switch]$SkipTests,
    [switch]$SkipGit,
    [switch]$WaitCi,
    [switch]$AllowDirty,
    [switch]$KeepDist,
    [string]$Otp = "",
    [string]$Registry = "https://registry.npmjs.org/"
)

$ErrorActionPreference = "Stop"
$scriptPath = Join-Path $PSScriptRoot "scripts\release.mjs"
$argsList = @($scriptPath, "--mode", $Mode, "--registry", $Registry)
if ($Version)    { $argsList += @("--version", $Version) }
if ($DryRun)     { $argsList += "--dry-run" }
if ($BuildRust)  { $argsList += "--build-rust" }
if ($SkipRust)   { $argsList += "--skip-rust" }
if ($SkipTests)  { $argsList += "--skip-tests" }
if ($SkipGit)    { $argsList += "--skip-git" }
if ($WaitCi)     { $argsList += "--wait-ci" }
if ($AllowDirty) { $argsList += "--allow-dirty" }
if ($KeepDist)   { $argsList += "--keep-dist" }
if ($Otp)        { $argsList += @("--otp", $Otp) }

& node @argsList
exit $LASTEXITCODE
