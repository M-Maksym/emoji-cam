#!/usr/bin/env bash
# Build ONNX Runtime as one static library for Intel macOS (x86_64-apple-darwin).
#
# `ort` has no prebuilt ONNX Runtime for Intel Macs, so we build it from source
# and point `ort` at the result with ORT_LIB_LOCATION (static linking):
#   ./scripts/build_ort_macos_x64.sh            # ~1 h on a 4-core runner
#   export ORT_LIB_LOCATION="$PWD/third_party/onnxruntime/dist"
#   cargo build --release
#
# A static ORT build only produces libonnxruntime_*.a; its dependencies (re2,
# onnx, protobuf, abseil, cpuinfo…) are built only when something links them.
# So we also build the shared library, take the exact archive list from its
# link command and merge those archives into dist/libonnxruntime.a — ort-sys
# links a single libonnxruntime.a directly (`static=onnxruntime`).
#
# Telemetry is off (--no_telemetry): ORT 1.31 enables Microsoft's 1DS client by
# default, which phones home and drags in sqlite3, zlib and Network.framework.
#
# The version must match the ONNX Runtime API that the pinned `ort` crate
# expects (ort 2.0.0-rc.15 → ONNX Runtime 1.31).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD

ORT_VERSION="${ORT_VERSION:-1.31.0}"
SRC=third_party/onnxruntime
OUT="$SRC/build/MacOS/Release"
DIST="$SRC/dist"
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"

if [[ -f "$DIST/libonnxruntime.a" ]]; then
  echo "ONNX Runtime already built: $DIST/libonnxruntime.a"
  exit 0
fi

if [[ "$(uname -m)" != "x86_64" ]]; then
  echo "warning: building on $(uname -m); output is still x86_64" >&2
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
  --build_shared_lib \
  --no_telemetry \
  --skip_tests \
  --compile_no_warning_as_error \
  --cmake_extra_defines \
    CMAKE_OSX_ARCHITECTURES=x86_64 \
    CMAKE_OSX_DEPLOYMENT_TARGET="$MACOSX_DEPLOYMENT_TARGET" \
    onnxruntime_BUILD_UNIT_TESTS=OFF

LINK_TXT="$OUT/CMakeFiles/onnxruntime.dir/link.txt"
if [[ ! -f "$LINK_TXT" ]]; then
  echo "error: $LINK_TXT not found (shared library target renamed?)" >&2
  exit 1
fi

# Archives passed to the dylib link, in order; strip -Wl,-force_load, prefixes.
ARCHIVES=()
while IFS= read -r a; do
  ARCHIVES+=("$a")
done < <(tr ' ' '\n' < "$LINK_TXT" | sed 's/^.*,//' | grep '\.a$' | awk '!seen[$0]++')
if [[ ${#ARCHIVES[@]} -lt 10 ]]; then
  echo "error: only ${#ARCHIVES[@]} archives in $LINK_TXT" >&2
  exit 1
fi
echo "merging ${#ARCHIVES[@]} archives into $DIST/libonnxruntime.a"

mkdir -p "$DIST"
(cd "$OUT" && libtool -static -no_warning_for_no_symbols \
  -o "$ROOT/$DIST/libonnxruntime.a" "${ARCHIVES[@]}")

echo "built ONNX Runtime $ORT_VERSION: export ORT_LIB_LOCATION=$ROOT/$DIST"
