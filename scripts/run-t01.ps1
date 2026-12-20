<#
.SYNOPSIS
  T01 interactive desktop check: repeat the Notepad task N times through the
  real broker and real Windows Notepad.

.DESCRIPTION
  Run in an interactive Windows test account, signed in, with the desktop
  unlocked and nobody using mouse or keyboard. Every run opens ONE new
  Notepad window and leaves an unsaved note in it. Close them afterwards.
  Writes tests\reports\t01-<timestamp>.local.json.
#>
param([int]$Runs = 10, [switch]$Voice)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location (Join-Path $root "apps\desktop\src-tauri")
cargo build -p zeno-broker --bin zeno-cli
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$report = Join-Path $root "tests\reports\t01-$stamp.local.json"
$cliArgs = @("t01", "--grant", "notepad", "--runs", $Runs, "--quiet", "--report", $report)
if ($Voice) { $cliArgs += "--voice" }
& .\target\debug\zeno-cli.exe @cliArgs
$code = $LASTEXITCODE
Pop-Location
Write-Host "Report: $report"
exit $code
