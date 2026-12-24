#!/usr/bin/env bash
set -euo pipefail

# Build a Debian/Ubuntu .deb package for VEXPL Linux
# Usage: ./packaging/linux/build-deb.sh <version> <binary_path> [out_dir] [file_prefix]
VERSION="${1:-0.1.0-beta}"
BIN_PATH="${2:-target/release/vexpl-linux}"
OUT_DIR="${3:-dist}"
FILE_PREFIX="${4:-vexpl}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DEB_VER="${VERSION//-/\~}"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$OUT_DIR"
mkdir -p "$STAGE/DEBIAN"
mkdir -p "$STAGE/usr/bin"
mkdir -p "$STAGE/usr/share/applications"
mkdir -p "$STAGE/usr/share/icons/hicolor/64x64/apps"
mkdir -p "$STAGE/usr/share/icons/hicolor/128x128/apps"
mkdir -p "$STAGE/usr/share/icons/hicolor/256x256/apps"
mkdir -p "$STAGE/usr/share/icons/hicolor/512x512/apps"
mkdir -p "$STAGE/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$STAGE/usr/share/doc/vexpl"

install -m 0755 "$BIN_PATH" "$STAGE/usr/bin/vexpl-linux"
ln -sf vexpl-linux "$STAGE/usr/bin/vexpl"
install -m 0644 "$REPO_ROOT/packaging/linux/vexpl.desktop" "$STAGE/usr/share/applications/vexpl.desktop"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl-64.png" "$STAGE/usr/share/icons/hicolor/64x64/apps/vexpl.png"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl-128.png" "$STAGE/usr/share/icons/hicolor/128x128/apps/vexpl.png"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl-256.png" "$STAGE/usr/share/icons/hicolor/256x256/apps/vexpl.png"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl-512.png" "$STAGE/usr/share/icons/hicolor/512x512/apps/vexpl.png"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/vexpl.svg"
install -m 0644 "$REPO_ROOT/LICENSE" "$STAGE/usr/share/doc/vexpl/copyright"

INSTALLED_KB="$(du -sk "$STAGE/usr" | awk '{print $1}')"
cat > "$STAGE/DEBIAN/control" <<EOF
Package: vexpl
Version: ${DEB_VER}
Section: utils
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Depends: libc6, libgcc-s1 | libgcc1, openssl, libx11-6, libxcursor1, libxi6, libxrandr2, libwayland-client0, libxkbcommon0, libasound2t64 | libasound2, libudev1, libvulkan1
Recommends: mesa-vulkan-drivers, fuse3, fonts-dejavu-core, curl
Maintainer: VEXPL Contributors <https://github.com/anticontainmentsystem/vexpl>
Homepage: https://github.com/anticontainmentsystem/vexpl
Description: 3D Voxel File Explorer & AI Workspace Viewer
 Native Rust 6-sided 3D voxel file explorer with real-time filesystem
 and AI agent activity, Watchdog rules, syntax-highlighted code editor,
 MCPFS FUSE/virtio-fs mounting, Markdown Studio, and encrypted Secrets Vault.
EOF

OUT_DEB="$OUT_DIR/${FILE_PREFIX}_${VERSION}_amd64.deb"
dpkg-deb -Zxz --build --root-owner-group "$STAGE" "$OUT_DEB"
echo "Built Debian package: $OUT_DEB"
