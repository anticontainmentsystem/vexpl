#!/usr/bin/env bash
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

echo "=== VEXPL (Linux / WSLg) Setup & Launcher ==="

# 1. Install Linux build, Bevy (X11/Wayland/Vulkan), font, and FUSE dependencies if missing
if ! dpkg -s build-essential pkg-config libwayland-dev libxkbcommon-dev libudev-dev fuse-overlayfs bindfs fonts-dejavu-core >/dev/null 2>&1; then
  echo "[1/3] Installing Linux build, Bevy GPU/Wayland/X11, and FUSE packages..."
  sudo apt-get update
  sudo apt-get install -y \
    build-essential pkg-config curl \
    libudev-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev \
    libwayland-dev libxkbcommon-dev libvulkan-dev mesa-vulkan-drivers \
    fuse-overlayfs bindfs fonts-dejavu-core zenity wl-clipboard xclip xdg-utils
fi

# 2. Install Rust inside Ubuntu if missing
if ! command -v cargo >/dev/null 2>&1; then
  if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck source=/dev/null
    source "$HOME/.cargo/env"
  else
    echo "[2/3] Installing Rust toolchain in Ubuntu..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    # shellcheck source=/dev/null
    source "$HOME/.cargo/env"
  fi
fi

# 3. Build & run voxel-linux using a fast Linux-native target dir (avoids colliding with Windows target/)
export CARGO_TARGET_DIR="$HOME/.cache/voxel-explorer-target"
# Prefer dark decorations & GTK dialogs on Linux/WSLg
export GTK_THEME="${GTK_THEME:-Adwaita:dark}"
# Under WSLg, unset WAYLAND_DISPLAY (keep DISPLAY=:0) so winit 0.30 uses X11/XWayland
# where exact window centering (set_outer_position) works reliably instead of Wayland's random cascade
if [ -n "${WSL_DISTRO_NAME:-}" ] && [ -n "${DISPLAY:-}" ]; then
  unset WAYLAND_DISPLAY
  export WINIT_X11_SCALE_FACTOR="${WINIT_X11_SCALE_FACTOR:-1}"
fi
cd "$REPO"
echo "[3/3] Launching VEXPL from $REPO..."
exec cargo run -p voxel-linux
