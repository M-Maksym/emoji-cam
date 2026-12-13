# Download the ONNX models MemeCam needs into assets/models/ and verify SHA-256.
#   ./scripts/fetch_models.ps1          # models used at runtime
#   ./scripts/fetch_models.ps1 -All     # + originals needed to regenerate derived models
param([switch]$All)
$ErrorActionPreference = "Stop"
$dir = Join-Path $PSScriptRoot "..\assets\models"
Set-Location $dir

$zoo = "https://github.com/opencv/opencv_zoo/raw/main/models"
$models = @(
  @{ File = "palm_detection_mediapipe_2023feb.onnx"; Url = "$zoo/palm_detection_mediapipe/palm_detection_mediapipe_2023feb.onnx"; Sha = "78ff51c38496b7fc8b8ebdb6cc8c1abb02fa6c38427c6848254cdaba57fcce7c" },
  @{ File = "handpose_estimation_mediapipe_2023feb.onnx"; Url = "$zoo/handpose_estimation_mediapipe/handpose_estimation_mediapipe_2023feb.onnx"; Sha = "db0898ae717b76b075d9bf563af315b29562e11f8df5027a1ef07b02bef6d81c" }
)
if ($All) {
  $models += @{ File = "face_detection_yunet_2023mar.onnx"; Url = "$zoo/face_detection_yunet/face_detection_yunet_2023mar.onnx"; Sha = "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4" }
  $models += @{ File = "emotion-ferplus-8.onnx"; Url = "https://github.com/onnx/models/raw/main/validated/vision/body_analysis/emotion_ferplus/model/emotion-ferplus-8.onnx"; Sha = "a2a2ba6a335a3b29c21acb6272f962bd3d47f84952aaffa03b60986e04efa61c" }
}

foreach ($m in $models) {
  if ((Test-Path $m.File) -and ((Get-FileHash $m.File -Algorithm SHA256).Hash.ToLower() -eq $m.Sha)) {
    Write-Host "ok        $($m.File)"; continue
  }
  Write-Host "download  $($m.File)"
  $part = "$($m.File).part"
  Invoke-WebRequest -Uri $m.Url -OutFile $part -UseBasicParsing
  $got = (Get-FileHash $part -Algorithm SHA256).Hash.ToLower()
  if ($got -ne $m.Sha) { Remove-Item $part; throw "SHA-256 mismatch for $($m.File): expected $($m.Sha), got $got" }
  Move-Item -Force $part $m.File
}
Write-Host "models ready in $dir"
