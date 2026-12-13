# Stage, zip and build the installer for Windows x64. Run from the repo root
# after `cargo build --release` (and scripts\fetch_models.ps1):
#   powershell -ExecutionPolicy Bypass -File scripts\package_windows.ps1 [-Version 0.1.0] [-NoInstaller]
param([string]$Version = "0.1.0", [switch]$NoInstaller)
$ErrorActionPreference = "Stop"
$root = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $root
$release = Join-Path $root "target\release"
$dist = Join-Path $root "dist"
$stage = Join-Path $dist "MemeCam"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null

# Binaries
Copy-Item (Join-Path $release "memecam.exe") (Join-Path $stage "MemeCam.exe")
Copy-Item (Join-Path $release "memecam_cam.dll") $stage
# ONNX Runtime's prebuilt ships DirectML.dll (copied into target\ by ort's build script).
$dml = Get-ChildItem -Path $release, (Join-Path $root "target") -Recurse -Filter "DirectML.dll" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($dml) { Copy-Item $dml.FullName $stage } else { Write-Warning "DirectML.dll not found next to the build output" }

# App-local VC++ runtime (the exe uses the dynamic CRT because ONNX Runtime's
# prebuilt does) — users do not need to install the VC++ Redistributable.
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products * -property installationPath
$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $crt) { throw "VC++ CRT redist folder not found under $vs" }
foreach ($f in "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll") {
  Copy-Item (Join-Path $crt.FullName $f) $stage
}

# Assets (only what runs: derived + downloaded models, starter memes, UI images)
$assets = Join-Path $stage "assets"
New-Item -ItemType Directory -Force (Join-Path $assets "models") | Out-Null
foreach ($m in "face_detection_yunet_2023mar_dyn.onnx", "emotion-ferplus-8-int8.onnx", "palm_detection_mediapipe_2023feb.onnx", "handpose_estimation_mediapipe_2023feb.onnx", "LICENSES.md") {
  $src = Join-Path $root "assets\models\$m"
  if (-not (Test-Path $src)) { throw "missing $src (run scripts\fetch_models.ps1)" }
  Copy-Item $src (Join-Path $assets "models")
}
Copy-Item -Recurse (Join-Path $root "assets\default_memes") $assets
Copy-Item -Recurse (Join-Path $root "assets\ui") $assets
Copy-Item (Join-Path $root "assets\icon.png") $assets

# Licences
$lic = Join-Path $stage "licenses"
New-Item -ItemType Directory -Force $lic | Out-Null
Copy-Item (Join-Path $root "third_party\softcam\LICENSE") (Join-Path $lic "softcam-LICENSE.txt")
Copy-Item (Join-Path $root "assets\models\LICENSES.md") (Join-Path $lic "models-LICENSES.md")
Copy-Item (Join-Path $root "LICENSE") (Join-Path $lic "MemeCam-LICENSE.txt")

# Camera helper scripts
Copy-Item (Join-Path $root "packaging\windows\install_camera.bat") $stage
Copy-Item (Join-Path $root "packaging\windows\uninstall_camera.bat") $stage

# Portable zip (data folder next to the exe)
$portable = Join-Path $dist "MemeCam-portable-x64.zip"
if (Test-Path $portable) { Remove-Item $portable }
$tmpPortable = Join-Path $dist "portable-stage\MemeCam"
if (Test-Path (Join-Path $dist "portable-stage")) { Remove-Item -Recurse -Force (Join-Path $dist "portable-stage") }
New-Item -ItemType Directory -Force $tmpPortable | Out-Null
Copy-Item -Recurse "$stage\*" $tmpPortable
Copy-Item (Join-Path $root "packaging\windows\portable.txt") $tmpPortable
Compress-Archive -Path $tmpPortable -DestinationPath $portable
Remove-Item -Recurse -Force (Join-Path $dist "portable-stage")
Write-Host "portable: $portable"

if (-not $NoInstaller) {
  $iscc = Get-Command iscc -ErrorAction SilentlyContinue
  $isccPath = if ($iscc) { $iscc.Source } else { "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
  & $isccPath "/DAppVersion=$Version" "/DSourceDir=$stage" (Join-Path $root "installer\memecam.iss")
  if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
  Write-Host "installer: $(Join-Path $dist 'MemeCam-Setup-x64.exe')"
}
