#!/usr/bin/env bash
# Build Ubuntu/Debian .deb installer and portable .tar.gz for Notepad-- RS.
# Usage: ./packaging/linux/package-deb.sh [VERSION] [BINARY_PATH] [OUT_DIR]

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VERSION="${1:-0.1.0}"
VERSION_CLEAN="${VERSION#v}"
BIN_PATH="${2:-${ROOT_DIR}/target/release/notepad-rs}"
OUT_DIR="${3:-${ROOT_DIR}/dist}"
ARCH="${DEB_ARCH:-$(dpkg --print-architecture 2>/dev/null || echo amd64)}"

if [[ ! -f "${BIN_PATH}" ]]; then
  echo "Error: release binary not found at ${BIN_PATH}" >&2
  echo "Run: cargo build --release --bin notepad-rs" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
STAGE="$(mktemp -d)"
trap 'rm -rf "${STAGE}"' EXIT

PKG_ROOT="${STAGE}/deb"
mkdir -p \
  "${PKG_ROOT}/DEBIAN" \
  "${PKG_ROOT}/usr/bin" \
  "${PKG_ROOT}/usr/share/applications" \
  "${PKG_ROOT}/usr/share/icons/hicolor/256x256/apps" \
  "${PKG_ROOT}/usr/share/notepad-rs/plugins/examples" \
  "${PKG_ROOT}/usr/share/doc/notepad-rs"

install -m 0755 "${BIN_PATH}" "${PKG_ROOT}/usr/bin/notepad-rs"
install -m 0644 "${ROOT_DIR}/packaging/linux/notepad-rs.desktop" \
  "${PKG_ROOT}/usr/share/applications/notepad-rs.desktop"
install -m 0644 "${ROOT_DIR}/LICENSE" "${PKG_ROOT}/usr/share/doc/notepad-rs/copyright"
install -m 0644 "${ROOT_DIR}/README.md" "${PKG_ROOT}/usr/share/doc/notepad-rs/README.md"
cp -r "${ROOT_DIR}/plugins/examples/." "${PKG_ROOT}/usr/share/notepad-rs/plugins/examples/"

python3 "${ROOT_DIR}/packaging/generate_icon.py" \
  --png "${PKG_ROOT}/usr/share/icons/hicolor/256x256/apps/notepad-rs.png" \
  --size 256

INSTALLED_KB="$(du -sk "${PKG_ROOT}/usr" | awk '{print $1}')"

cat > "${PKG_ROOT}/DEBIAN/control" <<EOF
Package: notepad-rs
Version: ${VERSION_CLEAN}
Section: editors
Priority: optional
Architecture: ${ARCH}
Installed-Size: ${INSTALLED_KB}
Depends: libc6, libgl1, libx11-6, libxcb1, libxkbcommon0, libfontconfig1
Maintainer: Notepad-- RS Contributors <noreply@github.com>
Homepage: https://github.com/cxasm/notepad--
Description: Cross-platform Rust text editor inspired by Notepad--
 Notepad-- RS is a fast, lightweight cross-platform text and code editor
 built in Rust featuring 65+ syntax highlighters, 18 themes, big-file mmap
 viewing, interactive Hex editing, side-by-side file/directory/binary diff,
 macros, and embedded Lua 5.4 plugins.
EOF

cat > "${PKG_ROOT}/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q /usr/share/applications || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
fi
EOF
chmod 0755 "${PKG_ROOT}/DEBIAN/postinst"

DEB_NAME="notepad-rs-${VERSION_CLEAN}-ubuntu-${ARCH}.deb"
dpkg-deb --root-owner-group --build "${PKG_ROOT}" "${OUT_DIR}/${DEB_NAME}"
echo "Built Debian package: ${OUT_DIR}/${DEB_NAME}"

# Also build portable .tar.gz bundle
PORTABLE_DIR="${STAGE}/notepad-rs-${VERSION_CLEAN}-linux-${ARCH}"
mkdir -p "${PORTABLE_DIR}/plugins/examples"
install -m 0755 "${BIN_PATH}" "${PORTABLE_DIR}/notepad-rs"
cp -r "${ROOT_DIR}/plugins/examples/." "${PORTABLE_DIR}/plugins/examples/"
cp "${ROOT_DIR}/LICENSE" "${ROOT_DIR}/README.md" "${ROOT_DIR}/README_EN.md" "${PORTABLE_DIR}/"

TAR_NAME="notepad-rs-${VERSION_CLEAN}-linux-${ARCH}.tar.gz"
tar -C "${STAGE}" -czf "${OUT_DIR}/${TAR_NAME}" "notepad-rs-${VERSION_CLEAN}-linux-${ARCH}"
echo "Built portable tarball: ${OUT_DIR}/${TAR_NAME}"
