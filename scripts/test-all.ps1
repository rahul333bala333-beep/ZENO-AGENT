<#
.SYNOPSIS
  Runs every automated (portable) test suite. Interactive desktop checks are
  separate: see scripts\run-t01.ps1 and docs\TEST_REPORT.md.
.DESCRIPTION
  Rust is compiled once, then its test programs, the contract and UI tests,
  the type check and the assistant tests run side by side. Each suite's
  output is kept; failures are printed in full.
#>
# "Continue": in Windows PowerShell 5.1, "Stop" turns a native tool's stderr
# progress lines (cargo's "Compiling ...") into terminating errors. Failures
# are counted from exit codes instead.
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$tauri = Join-Path $root "apps\desktop\src-tauri"
$out = Join-Path ([IO.Path]::GetTempPath()) ("zeno-tests-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory $out | Out-Null

Write-Host "== Compiling the Rust tests (broker and desktop shell)"
Push-Location $tauri
$lines = cmd /c "cargo test -p zeno-broker -p zeno-desktop --lib --bins --tests --no-run 2>&1"
$built = $LASTEXITCODE
Pop-Location
if ($built) { $lines | Out-Host; throw "The Rust tests don't compile." }
$jobs = @()
foreach ($l in $lines) {
  if ("$l" -match 'Executable .*\((.+\.exe)\)') {
    $exe = $Matches[1]
    if (-not [IO.Path]::IsPathRooted($exe)) { $exe = Join-Path $tauri $exe }
    $name = ([IO.Path]::GetFileNameWithoutExtension($exe) -replace '-[0-9a-f]+$', '')
    if ($name -in "zeno_cli", "zeno-cli") { continue } # no tests of its own
    $dir = if ($name -like "zeno_desktop*") { $tauri } else { Join-Path $tauri "broker" }
    $jobs += @{ Name = "Rust $name"; File = $exe; Args = @("--test-threads=8"); Dir = $dir }
  }
}
$jobs += @{ Name = "Contracts (JSON Schema)"; File = "cmd.exe"; Args = @("/c", "npm run test -w packages/contracts"); Dir = $root }
$jobs += @{ Name = "Desktop UI"; File = "cmd.exe"; Args = @("/c", "npm run test -w apps/desktop"); Dir = $root }
$jobs += @{ Name = "Desktop UI typecheck"; File = "cmd.exe"; Args = @("/c", "npm run typecheck -w apps/desktop"); Dir = $root }
$py = Join-Path $root "workers\assistant\.venv\Scripts\python.exe"
if (Test-Path $py) {
  $jobs += @{ Name = "Assistant (pytest)"; File = $py; Args = @("-m", "pytest", "-q", "workers\assistant\tests"); Dir = $root }
} else {
  Write-Warning "Assistant tests PENDING: run scripts\setup-assistant.ps1 first (Python 3.11+)."
}

$i = 0
foreach ($j in $jobs) {
  $j.Log = Join-Path $out ("{0:d2}.log" -f $i); $i++
  $j.Proc = Start-Process -FilePath $j.File -ArgumentList $j.Args -WorkingDirectory $j.Dir -NoNewWindow -PassThru -RedirectStandardOutput $j.Log -RedirectStandardError "$($j.Log).err"
  $null = $j.Proc.Handle # keeps ExitCode readable
}
$fail = 0; $total = 0
foreach ($j in $jobs) {
  $j.Proc.WaitForExit()
  $text = (Get-Content $j.Log -Raw -Encoding UTF8) -replace "\x1b\[[0-9;]*m", ""
  $n = 0
  foreach ($m in [regex]::Matches($text, '(?m)(?:test result: \w+\. |Tests\s+(?:\d+ failed \| )?|^)(\d+) passed')) { $n += [int]$m.Groups[1].Value }
  $total += $n
  if ($j.Proc.ExitCode) {
    $fail++
    Write-Host "FAILED  $($j.Name)" -ForegroundColor Red
    Write-Host $text; Get-Content "$($j.Log).err" -ErrorAction SilentlyContinue | Out-Host
  } else {
    Write-Host ("ok      {0,-28} {1}" -f $j.Name, $(if ($n) { "$n passed" } else { "" }))
  }
}
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
if ($fail) { throw "$fail suite(s) failed" } else { Write-Host "All automated suites passed: $total tests." }
