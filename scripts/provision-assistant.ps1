<#
.SYNOPSIS
  Provisions ZENO's local speech engine for an installed build.

.DESCRIPTION
  Run by ZENO's first-run wizard only after the user clicks "Set up voice"
  (it downloads Python packages and, optionally, the speech model). It can
  also be run by hand. Nothing here needs administrator rights.

  * Finds Python 3.11+ (the py launcher or python.exe on PATH; or -Python).
  * Creates %LOCALAPPDATA%\ZENO\engine\.venv and installs a private copy
    of the bundled zeno-assistant package from -Source (the install folder
    is never written to) with pinned extras (speech, and
    gpu when -Gpu: CUDA 12 cuBLAS + cuDNN 9, ~1.1 GB).
  * With -DownloadModel, fetches the multilingual faster-whisper model
    (Systran/faster-whisper-<Model>, MIT) into %LOCALAPPDATA%\ZENO\models.
  * Verifies the result by importing faster_whisper in the new venv.

  Progress lines start with "ZENO-STEP " so the wizard can show them.
  Re-running repairs the environment (pip resumes; the venv is reused).

.EXAMPLE
  .\provision-assistant.ps1 -Source "C:\Program Files\ZENO\assistant" -DownloadModel -Gpu
#>
param(
  [Parameter(Mandatory = $true)][string]$Source,
  [switch]$DownloadModel,
  [switch]$Gpu,
  [ValidateSet("small", "base", "tiny")][string]$Model = "small",
  [string]$Python = ""
)
$ErrorActionPreference = "Stop"
function Step($m) { Write-Output "ZENO-STEP $m" }

$root = Join-Path $env:LOCALAPPDATA "ZENO"
$dest = Join-Path $root "engine"
New-Item -ItemType Directory -Force $dest | Out-Null

if (-not (Test-Path (Join-Path $Source "pyproject.toml"))) { throw "The bundled assistant source is missing at $Source (repair the installation)." }

Step "Looking for Python 3.11 or newer"
$candidates = @()
if ($Python) { $candidates += , @($Python) }
if (Get-Command py -ErrorAction SilentlyContinue) { $candidates += , @("py", "-3.12"); $candidates += , @("py", "-3.11"); $candidates += , @("py", "-3") }
if (Get-Command python -ErrorAction SilentlyContinue) { $candidates += , @("python") }
$py = $null
foreach ($c in $candidates) {
  try {
    $exe = $c[0]; $rest = @(); if ($c.Length -gt 1) { $rest = $c[1..($c.Length - 1)] }
    $ver = & $exe @rest -c "import sys; print('%d.%d' % sys.version_info[:2])" 2>$null
    if ($LASTEXITCODE -eq 0 -and $ver -and [version]$ver -ge [version]"3.11") { $py = $c; break }
  } catch { }
}
if (-not $py) { throw "Python 3.11+ was not found. Install it from python.org (or: winget install Python.Python.3.12), then click Set up again." }
Step "Using Python $ver"

$venv = Join-Path $dest ".venv"
$vpy = Join-Path $venv "Scripts\python.exe"
if (-not (Test-Path $vpy)) {
  Step "Creating the private environment"
  $exe = $py[0]; $rest = @(); if ($py.Length -gt 1) { $rest = $py[1..($py.Length - 1)] }
  & $exe @rest -m venv $venv
  if ($LASTEXITCODE) { throw "Could not create the Python environment." }
}

Step "Installing the speech engine (this can take several minutes)"
# Build from a private copy so pip's build files never land in the install folder.
$src = Join-Path $dest "src"
if (Test-Path $src) { Remove-Item -Recurse -Force $src }
New-Item -ItemType Directory -Force (Join-Path $src "zeno_assistant") | Out-Null
Copy-Item (Join-Path $Source "pyproject.toml") $src
Copy-Item (Join-Path $Source "zeno_assistant\*.py") (Join-Path $src "zeno_assistant")
& $vpy -m pip install --disable-pip-version-check --upgrade pip | Out-Null
$extras = if ($Gpu) { "speech,browser,gpu" } else { "speech,browser" }
& $vpy -m pip install --disable-pip-version-check --upgrade "$src[$extras]"
if ($LASTEXITCODE) { throw "Installing the speech engine failed (check the network and run Set up again to resume)." }

if ($DownloadModel) {
  $mdir = Join-Path $root "models\faster-whisper-$Model"
  New-Item -ItemType Directory -Force $mdir | Out-Null
  Step "Downloading the $Model speech model"
  & $vpy -c "from huggingface_hub import snapshot_download; snapshot_download('Systran/faster-whisper-$Model', local_dir=r'$mdir')"
  if ($LASTEXITCODE) { throw "The model download failed (run Set up again to resume)." }
}

Step "Checking the installation"
& $vpy -I -c "import faster_whisper, zeno_assistant; print('ok')"
if ($LASTEXITCODE) { throw "The speech engine was installed but does not start." }
Step "Done"
