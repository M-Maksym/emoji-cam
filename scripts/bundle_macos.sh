#!/usr/bin/env bash
# Build dist/MemeCam.app for the host architecture (no virtual camera on macOS).
#   ./scripts/fetch_models.sh && ./scripts/bundle_macos.sh
# Intel Macs: run ./scripts/build_ort_macos_x64.sh first and export ORT_LIB_LOCATION.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
APP=dist/MemeCam.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/assets/models"
cp target/release/memecam "$APP/Contents/MacOS/memecam"
cp packaging/macos/Info.plist "$APP/Contents/Info.plist"
for m in face_detection_yunet_2023mar_dyn.onnx emotion-ferplus-8-int8.onnx \
         palm_detection_mediapipe_2023feb.onnx handpose_estimation_mediapipe_2023feb.onnx LICENSES.md; do
  cp "assets/models/$m" "$APP/Contents/Resources/assets/models/"
done
cp -R assets/default_memes assets/ui "$APP/Contents/Resources/assets/"
cp assets/icon.png "$APP/Contents/Resources/assets/"
# Icon (.icns) from the generated PNG.
ICONSET=$(mktemp -d)/MemeCam.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256; do
  sips -z $s $s assets/icon.png --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) assets/icon.png --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/MemeCam.icns"
# Ad-hoc signature so macOS remembers the camera permission for the bundle.
codesign --force --deep --sign - "$APP"
echo "built $APP"
