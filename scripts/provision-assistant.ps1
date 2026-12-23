<#
.SYNOPSIS
  Provisions ZENO's local speech engine for an installed build.

.DESCRIPTION
  Run by ZENO's first-run wizard only after the user clicks "Set up voice"
  (it downloads Python packages and, optionally, the speech model). It can
  also be run by hand. Nothing here needs administrator rights.

  * Finds Python 3.11+ (ZENO's own per-user copy, the py launcher or
    python.exe on PATH; or -Python). With -InstallPython and none found, it
    downloads the official Python package from nuget.org, checks the
    Authenticode signature (Python Software Foundation) and unpacks it into
    %LOCALAPPDATA%\ZENO\python: no installer, no registry, no PATH change.
  * Creates %LOCALAPPDATA%\ZENO\engine\.venv and installs a private copy
    of the bundled zeno-assistant package from -Source (the install folder
    is never written to) with pinned extras (speech, and
    gpu when -Gpu: CUDA 12 cuBLAS + cuDNN 9, ~1.1 GB).
  * With -DownloadModel, fetches the multilingual faster-whisper model
    (Systran/faster-whisper-<Model>, MIT) into %LOCALAPPDATA%\ZENO\models.
  * With -TamilVoice, adds Piper (GPL-3.0, from PyPI) and the Tamil voice
    "Rasa female" (CC-BY-4.0, AI4Bharat Rasa dataset, ~63 MB, checksum
    pinned) into %LOCALAPPDATA%\ZENO\voices.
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
  [string]$Python = "",
  [switch]$InstallPython,
  [switch]$TamilVoice,
  # Only add the Tamil voice to an engine that is already there.
  [switch]$TamilVoiceOnly
)
$ErrorActionPreference = "Stop"
function Step($m) { Write-Output "ZENO-STEP $m" }

$root = Join-Path $env:LOCALAPPDATA "ZENO"
$dest = Join-Path $root "engine"
New-Item -ItemType Directory -Force $dest | Out-Null

function Add-TamilVoice([string]$py) {
  Step "Adding the voice engine"
  & $py -m pip install --disable-pip-version-check "piper-tts==1.9.2"
  if ($LASTEXITCODE) { throw "Installing the voice engine failed (check the network and try again)." }
  $rev = "89e15edafc8b31e66ddf25f2adbe3bd3f20a9496"
  $sha = "1befd7c4034429cecf3143d5eab4810b29833420aedb951bef4092779d074d59"
  $base = "https://huggingface.co/tinisoft/piper-ta_IN-rasa_female-medium/resolve/$rev"
  $vdir = Join-Path $root "voices"
  New-Item -ItemType Directory -Force $vdir | Out-Null
  $onnx = Join-Path $vdir "ta_IN-rasa_female-medium.onnx"
  $have = (Test-Path $onnx) -and ((Get-FileHash $onnx -Algorithm SHA256).Hash -eq $sha)
  if (-not $have) {
    Step "Downloading the Tamil voice (63 MB)"
    $part = "$onnx.part"
    # curl.exe ships with Windows 10 1803 and newer; -C - resumes.
    & (Join-Path $env:SystemRoot "System32\curl.exe") -sSL --fail --retry 5 -C - -o $part "$base/ta_IN-rasa_female-medium.onnx"
    if ($LASTEXITCODE) { throw "The voice download failed (try again to resume)." }
    if ((Get-FileHash $part -Algorithm SHA256).Hash -ne $sha) { Remove-Item $part; throw "The voice file didn't match its checksum, so it was removed." }
    Move-Item -Force $part $onnx
  }
  & (Join-Path $env:SystemRoot "System32\curl.exe") -sSL --fail --retry 5 -o "$onnx.json" "$base/ta_IN-rasa_female-medium.onnx.json"
  if ($LASTEXITCODE) { throw "The voice settings didn't download (try again)." }
}

if ($TamilVoiceOnly) {
  $vpy = Join-Path $dest ".venv\Scripts\python.exe"
  if (-not (Test-Path $vpy)) { throw "Set up the voice engine first." }
  Add-TamilVoice $vpy
  Step "Done"
  return
}

if (-not (Test-Path (Join-Path $Source "pyproject.toml"))) { throw "The bundled assistant source is missing at $Source (repair the installation)." }

Step "Looking for Python 3.11 or newer"
$candidates = @()
if ($Python) { $candidates += , @($Python) }
$own = Join-Path $root "python\python.exe"
if (Test-Path $own) { $candidates += , @($own) }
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
if (-not $py -and $InstallPython) {
  # The official Python package on nuget.org: the same signed program as the
  # python.org installer, but only files. It registers nothing, so a Python
  # you already have (or install later) is never touched.
  $pv = "3.12.8"
  $pkg = if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") { "pythonarm64" } else { "python" }
  $tmp = Join-Path $env:TEMP "zeno-$pkg-$pv.zip"
  $curl = Join-Path $env:SystemRoot "System32\curl.exe"
  Step "Downloading Python $pv (about 15 MB) from nuget.org"
  & $curl -sSL --fail --retry 5 -C - -o $tmp "https://www.nuget.org/api/v2/package/$pkg/$pv"
  if ($LASTEXITCODE) { throw "The Python download failed (check the network and run Set up again to resume)." }
  Step "Unpacking Python into ZENO's own folder"
  $unpack = Join-Path $root "python.new"
  if (Test-Path $unpack) { Remove-Item -Recurse -Force $unpack }
  try { Expand-Archive -LiteralPath $tmp -DestinationPath $unpack -Force }
  catch { Remove-Item $tmp -ErrorAction SilentlyContinue; throw "The Python package was damaged; run Set up again." }
  Remove-Item $tmp -ErrorAction SilentlyContinue
  foreach ($f in "python.exe", "python312.dll") {
    $sig = Get-AuthenticodeSignature -LiteralPath (Join-Path $unpack "tools\$f")
    if ($sig.Status -ne "Valid" -or $sig.SignerCertificate.Subject -notmatch "O=Python Software Foundation") {
      Remove-Item -Recurse -Force $unpack
      throw "Python's signature didn't verify; nothing was installed."
    }
  }
  $target = Join-Path $root "python"
  if (Test-Path $target) { Remove-Item -Recurse -Force $target }
  Move-Item (Join-Path $unpack "tools") $target
  Remove-Item -Recurse -Force $unpack -ErrorAction SilentlyContinue
  if (-not (Test-Path $own)) { throw "Python setup failed." }
  $py = @($own)
  $ver = & $own -c "import sys; print('%d.%d' % sys.version_info[:2])"
}
if (-not $py) { throw "Python 3.11+ was not found. Click Set up again and allow ZENO to install it, or install it from python.org." }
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

if ($TamilVoice) { Add-TamilVoice $vpy }

Step "Checking the installation"
& $vpy -I -c "import faster_whisper, zeno_assistant; print('ok')"
if ($LASTEXITCODE) { throw "The speech engine was installed but does not start." }
Step "Done"
