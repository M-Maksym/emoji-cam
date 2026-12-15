#!/usr/bin/env bash
# Build ONNX Runtime as static libraries for Intel macOS (x86_64-apple-darwin).
#
# `ort` has no prebuilt ONNX Runtime for Intel Macs, so we build it from source
# and point `ort` at the result with ORT_LIB_LOCATION (static linking):
#   ./scripts/build_ort_macos_x64.sh            # ~1 h on a 4-core runner
#   export ORT_LIB_LOCATION="$PWD/third_party/onnxruntime/build/MacOS/Release"
#   cargo build --release
#
# The version must match the ONNX Runtime API that the pinned `ort` crate
# expects (ort 2.0.0-rc.15 → ONNX Runtime 1.31).
set -euo pipefail
cd "$(dirname "$0")/.."

ORT_VERSION="${ORT_VERSION:-1.31.0}"
SRC=third_party/onnxruntime
OUT="$SRC/build/MacOS/Release"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"

if [[ "$(uname -m)" != "x86_64" ]]; then
  echo "warning: building on $(uname -m); output is still x86_64" >&2
fi

if [[ -f "$OUT/libonnxruntime_session.a" ]]; then
  echo "ONNX Runtime $ORT_VERSION already built in $OUT"
  exit 0
fi

if [[ ! -d "$SRC/.git" ]]; then
  git clone --depth 1 --branch "v$ORT_VERSION" --recurse-submodules --shallow-submodules \
    https://github.com/microsoft/onnxruntime.git "$SRC"
fi

python3 "$SRC/tools/ci_build/build.py" \
  --build_dir "$SRC/build/MacOS" \
  --config Release \
  --parallel \
  --update --build \
  --skip_tests \
  --compile_no_warning_as_error \
  --cmake_extra_defines \
    CMAKE_OSX_ARCHITECTURES=x86_64 \
    CMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" \
    onnxruntime_BUILD_UNIT_TESTS=OFF

# Keep the CI cache small: only the static libraries are needed for linking.
find "$OUT" -name '*.o' -delete

echo "built ONNX Runtime $ORT_VERSION: export ORT_LIB_LOCATION=$PWD/$OUT"
