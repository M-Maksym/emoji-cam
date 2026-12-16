#!/usr/bin/env bash
# Pack dist/MemeCam.app into a drag-to-Applications disk image.
#   ./scripts/make_dmg.sh dist/MemeCam-macos-arm64.dmg
# The app is only ad-hoc signed (no Apple Developer ID), so on first launch
# macOS blocks it; "How to open.txt" inside the image explains the workaround.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${1:-dist/MemeCam.dmg}
APP=dist/MemeCam.app
[ -d "$APP" ] || { echo "missing $APP, run ./scripts/bundle_macos.sh first" >&2; exit 1; }

STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/MemeCam.app"
ln -s /Applications "$STAGE/Applications"
cat > "$STAGE/How to open.txt" <<'EOF'
MemeCam is not signed with an Apple Developer ID, so macOS blocks the first launch.

1. Drag MemeCam into Applications.
2. Double-click MemeCam. macOS says it "could not verify" the app; click Done.
3. Open System Settings -> Privacy & Security, scroll down and click "Open Anyway"
   next to the MemeCam message, then confirm with your password.

Or, in Terminal, once:
    xattr -dr com.apple.quarantine /Applications/MemeCam.app

---

MemeCam не підписаний Apple Developer ID, тому macOS блокує перший запуск.

1. Перетягніть MemeCam у Applications (Програми).
2. Двічі клацніть MemeCam. macOS скаже, що не може перевірити програму; натисніть «Готово».
3. Відкрийте Системні параметри -> Приватність і безпека, прокрутіть униз і натисніть
   «Усе одно відкрити» біля повідомлення про MemeCam, підтвердьте паролем.

Або один раз у Терміналі:
    xattr -dr com.apple.quarantine /Applications/MemeCam.app
EOF

rm -f "$OUT"
hdiutil create -volname MemeCam -srcfolder "$STAGE" -ov -format UDZO "$OUT" >/dev/null
echo "built $OUT"
