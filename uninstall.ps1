#!/usr/bin/env pwsh
<#
.SYNOPSIS
  Safe uninstaller for Magpie Deck (delegates to install.ps1 -Action uninstall).
  Preserves ~/.magpie-deck user data unless -PurgeData is explicitly specified.
#>
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\MagpieDeck",
    [string]$BinDir = "",
    [switch]$NoPath,
    [switch]$PurgeData,
    [switch]$Yes
)

$ErrorActionPreference = "Stop"
$installScript = Join-Path $PSScriptRoot "install.ps1"
$argsHash = @{
    Action     = "uninstall"
    InstallDir = $InstallDir
}
if ($BinDir)    { $argsHash.BinDir = $BinDir }
if ($NoPath)    { $argsHash.NoPath = $true }
if ($PurgeData) { $argsHash.PurgeData = $true }
if ($Yes)       { $argsHash.Yes = $true }

& $installScript @argsHash
exit $LASTEXITCODE
