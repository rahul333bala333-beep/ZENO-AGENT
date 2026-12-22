<#
.SYNOPSIS
  Sets up the ZENO speech sidecar (workers/assistant) in a local venv.

.DESCRIPTION
  Requires Python 3.11+ (https://www.python.org/downloads/windows/ or
  `winget install Python.Python.3.12`). Creates workers\assistant\.venv,
  installs pinned dependencies, and with -DownloadModel fetches the
  multilingual faster-whisper "small" model (Systran/faster-whisper-small,
  MIT) into %LOCALAPPDATA%\ZENO\models\faster-whisper-small. This is the
  only step that uses the network; at runtime the sidecar runs offline.

  With -Gpu it also installs the CUDA 12 cuBLAS and cuDNN 9 runtime wheels
  (~1.1 GB) so an NVIDIA GPU is used; without them the CPU is used.

.EXAMPLE
  .\scripts\setup-assistant.ps1 -DownloadModel -Gpu
#>
param(
  [switch]$DownloadModel,
  [switch]$Gpu,
  # small (~480 MB, best for Tamil), base (~145 MB) or tiny (~75 MB). All multilingual.
  [ValidateSet("small", "base", "tiny")][string]$Model = "small",
  [string]$Python = "python"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$worker = Join-Path $root "workers\assistant"

$ver = & $Python -c "import sys; print('%d.%d' % sys.version_info[:2])" 2>$null
if (-not $ver -or [version]$ver -lt [version]"3.11") {
  throw "Python 3.11+ is required (found: '$ver'). Install it, then rerun with -Python <path-to-python.exe>."
}
& $Python -m venv (Join-Path $worker ".venv")
$py = Join-Path $worker ".venv\Scripts\python.exe"
& $py -m pip install --upgrade pip
$extras = if ($Gpu) { "speech,dev,browser,gpu" } else { "speech,dev,browser" }
& $py -m pip install -e "$worker[$extras]"

if ($DownloadModel) {
  $dest = Join-Path $env:LOCALAPPDATA "ZENO\models\faster-whisper-$Model"
  New-Item -ItemType Directory -Force $dest | Out-Null
  & $py -c "from huggingface_hub import snapshot_download; snapshot_download('Systran/faster-whisper-$Model', local_dir=r'$dest')"
  if ($LASTEXITCODE) { throw "Model download failed (rerun to resume)." }
  Write-Host "Model provisioned at $dest"
}
& $py -m pytest -q $worker\tests
Write-Host "ZENO assistant ready. Restart ZENO to enable voice."
