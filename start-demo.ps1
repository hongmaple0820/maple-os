#!/usr/bin/env pwsh
param(
    [int]$Port = 3477,
    [string]$Locale = "zh",
    [switch]$LaunchStage
)
$ErrorActionPreference = "Stop"
$scriptPath = Join-Path $PSScriptRoot "scripts\dev-demo.mjs"
$argsList = @($scriptPath, "--port", "$Port", "--locale", $Locale)
if ($LaunchStage) { $argsList += "--launch-stage" }
& node @argsList
exit $LASTEXITCODE
