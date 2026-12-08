#!/usr/bin/env pwsh
param(
    [string]$HostAddr = "127.0.0.1",
    [int]$Port = 3477,
    [string]$Locale = "zh",
    [string]$HomeDir = "",
    [switch]$LaunchStage,
    [switch]$OpenCockpit
)
$ErrorActionPreference = "Stop"
$scriptPath = Join-Path $PSScriptRoot "scripts\dev-demo.mjs"
$argsList = @($scriptPath, "--host", $HostAddr, "--port", "$Port", "--locale", $Locale)
if ($HomeDir) { $argsList += @("--home", $HomeDir) }
if ($LaunchStage) { $argsList += "--launch-stage" }
if ($OpenCockpit) { $argsList += "--open-cockpit" }
& node @argsList
exit $LASTEXITCODE
