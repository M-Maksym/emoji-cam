#!/usr/bin/env bash
# Download the ONNX models MemeCam needs into assets/models/ and verify SHA-256.
#   ./scripts/fetch_models.sh          # models used at runtime
#   ./scripts/fetch_models.sh --all    # + originals needed to regenerate the derived models
# Derived models (committed): face_detection_yunet_2023mar_dyn.onnx (scripts/yunet_dynamic.py),
# emotion-ferplus-8-int8.onnx (scripts/quantize_ferplus.py).
set -euo pipefail
cd "$(dirname "$0")/../assets/models"

ZOO=https://github.com/opencv/opencv_zoo/raw/main/models
MODELS=(
  "palm_detection_mediapipe_2023feb.onnx|$ZOO/palm_detection_mediapipe/palm_detection_mediapipe_2023feb.onnx|78ff51c38496b7fc8b8ebdb6cc8c1abb02fa6c38427c6848254cdaba57fcce7c"
  "handpose_estimation_mediapipe_2023feb.onnx|$ZOO/handpose_estimation_mediapipe/handpose_estimation_mediapipe_2023feb.onnx|db0898ae717b76b075d9bf563af315b29562e11f8df5027a1ef07b02bef6d81c"
)
if [[ "${1:-}" == "--all" ]]; then
  MODELS+=(
    "face_detection_yunet_2023mar.onnx|$ZOO/face_detection_yunet/face_detection_yunet_2023mar.onnx|8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4"
    "emotion-ferplus-8.onnx|https://github.com/onnx/models/raw/main/validated/vision/body_analysis/emotion_ferplus/model/emotion-ferplus-8.onnx|a2a2ba6a335a3b29c21acb6272f962bd3d47f84952aaffa03b60986e04efa61c"
  )
fi

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

for entry in "${MODELS[@]}"; do
  IFS='|' read -r file url sum <<<"$entry"
  if [[ -f "$file" && "$(sha256 "$file")" == "$sum" ]]; then
    echo "ok        $file"
    continue
  fi
  echo "download  $file"
  curl -fSL --retry 3 -o "$file.part" "$url"
  got="$(sha256 "$file.part")"
  if [[ "$got" != "$sum" ]]; then
    rm -f "$file.part"
    echo "SHA-256 mismatch for $file: expected $sum, got $got" >&2
    exit 1
  fi
  mv "$file.part" "$file"
done
echo "models ready in $(pwd)"
