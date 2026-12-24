#!/usr/bin/env bash
set -euo pipefail

# Build a portable Linux x86_64 AppImage for VEXPL
# Usage: ./packaging/linux/build-appimage.sh <version> <binary_path> [out_dir] [file_prefix]
VERSION="${1:-0.1.0-beta}"
BIN_PATH="${2:-target/release/vexpl-linux}"
OUT_DIR="${3:-dist}"
FILE_PREFIX="${4:-VEXPL}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
APPDIR="$(mktemp -d)/VEXPL.AppDir"
trap 'rm -rf "$(dirname "$APPDIR")"' EXIT

mkdir -p "$OUT_DIR"
mkdir -p "$APPDIR/usr/bin"
mkdir -p "$APPDIR/usr/share/applications"
mkdir -p "$APPDIR/usr/share/icons/hicolor/256x256/apps"

install -m 0755 "$BIN_PATH" "$APPDIR/usr/bin/vexpl-linux"
install -m 0644 "$REPO_ROOT/packaging/linux/vexpl.desktop" "$APPDIR/vexpl.desktop"
install -m 0644 "$REPO_ROOT/packaging/linux/vexpl.desktop" "$APPDIR/usr/share/applications/vexpl.desktop"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl-256.png" "$APPDIR/vexpl.png"
install -m 0644 "$REPO_ROOT/assets/icons/vexpl-256.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/vexpl.png"
ln -sf vexpl.png "$APPDIR/.DirIcon"

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "${0}")")"
exec "$HERE/usr/bin/vexpl-linux" "$@"
EOF
chmod +x "$APPDIR/AppRun"

APPIMAGETOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [ -z "$APPIMAGETOOL" ]; then
  APPIMAGETOOL="$(dirname "$APPDIR")/appimagetool-x86_64.AppImage"
  curl -fsSL -o "$APPIMAGETOOL" \
    "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
  chmod +x "$APPIMAGETOOL"
fi

OUT_FILE="$OUT_DIR/${FILE_PREFIX}-${VERSION}-x86_64.AppImage"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL" --no-appstream "$APPDIR" "$OUT_FILE"
chmod +x "$OUT_FILE"
echo "Built AppImage: $OUT_FILE"
