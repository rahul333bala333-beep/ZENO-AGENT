<#
.SYNOPSIS
  Offline voice pipeline check without a microphone: synthesizes a command
  with a local Windows (SAPI) voice to a 16 kHz mono WAV, transcribes it with
  the real sidecar, then shows the intent ZENO's parser derives from it.
#>
param([string]$Text = "Open Notepad and type project review at four", [string]$Language = "auto")
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$py = Join-Path $root "workers\assistant\.venv\Scripts\python.exe"
if (-not (Test-Path $py)) { throw "Run scripts\setup-assistant.ps1 -DownloadModel first." }

$dir = Join-Path $env:TEMP "zeno-voice-smoke"
New-Item -ItemType Directory -Force $dir | Out-Null
$wav = Join-Path $dir "utt-smoke.wav"
Add-Type -AssemblyName System.Speech
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$fmt = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo 16000, ([System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen), ([System.Speech.AudioFormat.AudioChannel]::Mono)
$s.SetOutputToWaveFile($wav, $fmt)
$s.Speak($Text)
$s.Dispose()
Write-Host "Synthesized: '$Text' -> $wav ($((Get-Item $wav).Length) bytes)"

& $py -I (Join-Path $root "tests\interactive\voice_smoke.py") $dir $wav $Language | Tee-Object -Variable out
$code = $LASTEXITCODE
$json = ($out -join "`n")
$m = [regex]::Matches($json, '"text":\s*"([^"]*)"')
if ($m.Count -gt 0) {
  $transcript = $m[$m.Count - 1].Groups[1].Value
  Write-Host "`nParser view of the transcript:"
  Push-Location (Join-Path $root "apps\desktop\src-tauri")
  cargo run -q -p zeno-broker --bin zeno-cli -- parse --voice $transcript
  Pop-Location
}
Remove-Item $wav -ErrorAction SilentlyContinue
exit $code
