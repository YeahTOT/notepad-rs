#!/usr/bin/env bash
# Build macOS .app bundle (with Retina .icns icon & bundled Lua plugins) and .dmg disk image.
# Usage: ./packaging/macos/package-macos.sh [VERSION] [ARCH: arm64|x64] [BINARY_PATH] [OUT_DIR]

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VERSION="${1:-0.1.0}"
VERSION_CLEAN="${VERSION#v}"
ARCH="${2:-arm64}"
BIN_PATH="${3:-${ROOT_DIR}/target/release/notepad-rs}"
OUT_DIR="${4:-${ROOT_DIR}/dist}"

if [[ ! -f "${BIN_PATH}" ]]; then
  echo "Error: macOS binary not found at ${BIN_PATH}" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
STAGE="$(mktemp -d)"
trap 'rm -rf "${STAGE}"' EXIT

APP_NAME="Notepad-- RS.app"
DMG_ROOT="${STAGE}/dmg"
APP_DIR="${DMG_ROOT}/${APP_NAME}"

mkdir -p \
  "${APP_DIR}/Contents/MacOS" \
  "${APP_DIR}/Contents/Resources/plugins/examples"

install -m 0755 "${BIN_PATH}" "${APP_DIR}/Contents/MacOS/notepad-rs"
cp -r "${ROOT_DIR}/plugins/examples/." "${APP_DIR}/Contents/Resources/plugins/examples/"
cp "${ROOT_DIR}/LICENSE" "${APP_DIR}/Contents/Resources/LICENSE"

sed "s/__VERSION__/${VERSION_CLEAN}/g" \
  "${ROOT_DIR}/packaging/macos/Info.plist.template" \
  > "${APP_DIR}/Contents/Info.plist"

# Generate macOS .icns icon using iconutil
ICONSET_DIR="${STAGE}/AppIcon.iconset"
python3 "${ROOT_DIR}/packaging/generate_icon.py" --iconset "${ICONSET_DIR}"
iconutil -c icns "${ICONSET_DIR}" -o "${APP_DIR}/Contents/Resources/AppIcon.icns"

# Ad-hoc codesign so Apple Silicon macOS launches smoothly without linker-signature warnings
codesign --force --deep --sign - "${APP_DIR}" || true

# Add /Applications symlink for drag-and-drop DMG install
ln -s /Applications "${DMG_ROOT}/Applications"

DMG_PATH="${OUT_DIR}/notepad-rs-${VERSION_CLEAN}-macos-${ARCH}.dmg"
rm -f "${DMG_PATH}"
hdiutil create \
  -volname "Notepad-- RS ${VERSION_CLEAN}" \
  -srcfolder "${DMG_ROOT}" \
  -ov \
  -format UDZO \
  "${DMG_PATH}"

echo "Built macOS DMG: ${DMG_PATH}"
