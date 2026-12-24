#!/usr/bin/env bash
set -euo pipefail

# VEXPL 1-Command Linux Installer (Ubuntu / Debian .deb + Universal AppImage)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.sh | bash -s -- --with-widget
#   curl -fsSL https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.sh | bash -s -- --appimage

REPO="anticontainmentsystem/vexpl"
WITH_WIDGET=0
FORCE_APPIMAGE=0
TAG="${VEXPL_TAG:-}"

for arg in "$@"; do
  case "$arg" in
    --with-widget) WITH_WIDGET=1 ;;
    --appimage) FORCE_APPIMAGE=1 ;;
    --tag=*) TAG="${arg#*=}" ;;
    -h|--help)
      echo "VEXPL Linux Installer"
      echo "  --with-widget   Install the With-Widget edition (includes NINETENTWO's Voxel Labyrinth)"
      echo "  --appimage      Install portable AppImage to ~/.local/bin/vexpl instead of .deb"
      echo "  --tag=<tag>     Install a specific release tag (default: latest)"
      exit 0
      ;;
  esac
done

ARCH="$(uname -m)"
if [ "$ARCH" != "x86_64" ] && [ "$ARCH" != "amd64" ]; then
  echo "Error: Pre-built VEXPL Linux binaries currently support x86_64/amd64 (detected: $ARCH)." >&2
  exit 1
fi

if ! command -v curl >/dev/null 2>&1; then
  echo "Error: curl is required. Install it with: sudo apt-get update && sudo apt-get install -y curl" >&2
  exit 1
fi

# Resolve latest release tag (falls back to most recent release in API if needed)
if [ -z "$TAG" ]; then
  TAG="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1 || true)"
fi
if [ -z "$TAG" ]; then
  TAG="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases?per_page=1" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1 || true)"
fi
if [ -z "$TAG" ]; then
  echo "Error: Could not determine latest VEXPL release from GitHub." >&2
  exit 1
fi

VER="${TAG#v}"
BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

USE_DEB=0
if [ "$FORCE_APPIMAGE" -eq 0 ] && command -v apt-get >/dev/null 2>&1 && command -v dpkg >/dev/null 2>&1; then
  USE_DEB=1
fi

if [ "$WITH_WIDGET" -eq 1 ]; then
  DEB_NAME="vexpl-with-widget_${VER}_amd64.deb"
  APPIMAGE_NAME="VEXPL-WithWidget-${VER}-x86_64.AppImage"
  EDITION_LABEL="VEXPL ${TAG} (With-Widget Edition)"
else
  DEB_NAME="vexpl_${VER}_amd64.deb"
  APPIMAGE_NAME="VEXPL-${VER}-x86_64.AppImage"
  EDITION_LABEL="VEXPL ${TAG}"
fi

echo "==> Installing ${EDITION_LABEL}..."
curl -fsSL -o "${TMP_DIR}/SHA256SUMS.txt" "${BASE_URL}/SHA256SUMS.txt" || true

verify_sha256() {
  local file="$1"
  local name="$2"
  if [ -f "${TMP_DIR}/SHA256SUMS.txt" ] && command -v sha256sum >/dev/null 2>&1; then
    local expected
    expected="$(grep " ${name}$" "${TMP_DIR}/SHA256SUMS.txt" | awk '{print $1}' | head -n 1 || true)"
    if [ -n "$expected" ]; then
      local actual
      actual="$(sha256sum "$file" | awk '{print $1}')"
      if [ "$expected" != "$actual" ]; then
        echo "Error: SHA-256 mismatch for ${name}!" >&2
        echo "  Expected: ${expected}" >&2
        echo "  Actual:   ${actual}" >&2
        exit 1
      fi
      echo "==> Verified SHA-256 checksum for ${name}"
    fi
  fi
}

if [ "$USE_DEB" -eq 1 ]; then
  echo "==> Downloading ${DEB_NAME}..."
  curl -fL --progress-bar -o "${TMP_DIR}/${DEB_NAME}" "${BASE_URL}/${DEB_NAME}"
  verify_sha256 "${TMP_DIR}/${DEB_NAME}" "${DEB_NAME}"

  echo "==> Installing .deb package via apt-get (installing any missing graphics/window libs)..."
  SUDO=""
  if [ "$(id -u)" -ne 0 ]; then
    SUDO="sudo"
  fi
  $SUDO apt-get update -qq || true
  $SUDO apt-get install -y "${TMP_DIR}/${DEB_NAME}"

  echo ""
  echo "Installed $(vexpl --version 2>/dev/null || echo "${EDITION_LABEL}")!"
  echo "Launch from your application menu or run: vexpl"
else
  echo "==> Downloading ${APPIMAGE_NAME}..."
  curl -fL --progress-bar -o "${TMP_DIR}/${APPIMAGE_NAME}" "${BASE_URL}/${APPIMAGE_NAME}"
  verify_sha256 "${TMP_DIR}/${APPIMAGE_NAME}" "${APPIMAGE_NAME}"

  BIN_DIR="${HOME}/.local/bin"
  APP_DIR="${HOME}/.local/share/applications"
  mkdir -p "$BIN_DIR" "$APP_DIR"
  install -m 0755 "${TMP_DIR}/${APPIMAGE_NAME}" "${BIN_DIR}/vexpl"

  cat > "${APP_DIR}/vexpl.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=VEXPL
GenericName=3D Voxel File Explorer
Comment=6-sided 3D voxel file explorer and AI workspace viewer
Exec=${BIN_DIR}/vexpl %f
Terminal=false
Categories=Utility;FileTools;FileManager;Development;
StartupNotify=true
EOF

  echo ""
  echo "Installed ${EDITION_LABEL} to ${BIN_DIR}/vexpl"
  if [[ ":${PATH}:" != *":${BIN_DIR}:"* ]]; then
    echo "Note: Add ${BIN_DIR} to your PATH, or run: ${BIN_DIR}/vexpl"
  else
    echo "Run: vexpl"
  fi
fi
