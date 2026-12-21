<#
.SYNOPSIS
  Runs every automated (portable) test suite. Interactive desktop checks are
  separate: see scripts\run-t01.ps1 and docs\TEST_REPORT.md.
#>
# "Continue": in Windows PowerShell 5.1, "Stop" turns a native tool's stderr
# progress lines (cargo's "Compiling ...") into terminating errors. Failures
# are counted from exit codes instead.
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$fail = 0

Write-Host "== Rust broker (unit, workflow with test doubles, contract fixtures)"
Push-Location (Join-Path $root "apps\desktop\src-tauri")
cargo test -p zeno-broker 2>&1 | Out-Host; if ($LASTEXITCODE) { $fail++ }
Write-Host "== Desktop shell (Rust compile check; the exe may be running)"
cargo check -p zeno-desktop 2>&1 | Out-Host; if ($LASTEXITCODE) { $fail++ }
Pop-Location

Write-Host "== Contracts (JSON Schema fixtures)"
Push-Location $root
npm run test -w packages/contracts; if ($LASTEXITCODE) { $fail++ }
Write-Host "== Desktop UI (reducer) + typecheck"
npm run test -w apps/desktop; if ($LASTEXITCODE) { $fail++ }
npm run typecheck -w apps/desktop; if ($LASTEXITCODE) { $fail++ }
Pop-Location

$py = Join-Path $root "workers\assistant\.venv\Scripts\python.exe"
if (Test-Path $py) {
  Write-Host "== Assistant sidecar (pytest)"
  & $py -m pytest -q (Join-Path $root "workers\assistant\tests"); if ($LASTEXITCODE) { $fail++ }
} else {
  Write-Warning "Assistant sidecar tests PENDING: run scripts\setup-assistant.ps1 first (Python 3.11+)."
}

if ($fail) { throw "$fail suite(s) failed" } else { Write-Host "All automated suites passed." }
