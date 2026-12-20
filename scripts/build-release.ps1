<#
.SYNOPSIS
  Builds the x64 NSIS installer (unsigned unless signing is configured).

.DESCRIPTION
  Stage 5 work is not complete: the Python sidecar is NOT yet bundled into the
  installer, update signature checks are not configured, and no signing key
  is present. The produced installer is for internal testing in a disposable
  Windows environment only. Do not distribute it.
#>
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
npm ci
npm run tauri:build -w apps/desktop
Pop-Location
Get-ChildItem (Join-Path $root "apps\desktop\src-tauri\target\release\bundle\nsis") -Filter *.exe |
  ForEach-Object { Write-Host "Installer (UNSIGNED, internal testing only): $($_.FullName)" }
