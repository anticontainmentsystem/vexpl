# Getting Started with VEXPL

Welcome to **VEXPL** — a native Rust 3D 6-sided voxel file explorer and live AI/Agent visual cockpit for **Windows** and **Linux**.

---

## 1. Installation

### Windows
- **Setup Installer (Recommended)**: Download `VEXPL-<version>-Windows-x64-Setup.exe` from [GitHub Releases](https://github.com/anticontainmentsystem/vexpl/releases). Installs per-user (no admin required) with Start Menu shortcuts including **VEXPL (Safe Mode Recovery)**.
- **Portable**: Download `VEXPL-<version>-Windows-x64-Portable.zip`, unzip anywhere, and run `vexpl.exe`.

### Linux
- **Debian / Ubuntu (`.deb`)**:
  ```bash
  sudo apt install ./vexpl_<version>_amd64.deb
  vexpl-linux
  ```
- **Universal AppImage**:
  ```bash
  chmod +x VEXPL-<version>-x86_64.AppImage
  ./VEXPL-<version>-x86_64.AppImage
  ```
- **WSL 2 (WSLg)**: VEXPL automatically pins X11 scaling cleanly on WSLg (`WINIT_X11_SCALE_FACTOR=1`).

### Build From Source
```bash
git clone https://github.com/anticontainmentsystem/vexpl.git
cd vexpl
cargo run --release -p voxel-windows   # Windows
cargo run --release -p voxel-linux     # Linux
```

---

## 2. First Launch & Choosing Your Workspace Root

On first run, VEXPL opens the 3D Welcome screen:
1. Pick or browse to your project/workspace folder (avoid full drives like `C:\` or `/mnt/c` — VEXPL prompts with a Drive-Root Safety Warning if selected).
2. Click **INITIALIZE VOXEL WORKSPACE**.
3. If you ever start scanning a massive folder by mistake, click **`✕ Stop`** right beside the **`SCANNING…`** spinner in the top bar (or **`✕ Cancel`** in the scan banner) to stop immediately.

---

## 3. Navigating the 6-Sided Voxel World

| Action | Mouse / Keyboard |
| :--- | :--- |
| **Ride a 90° pipe to a neighbor** | Click any pipe or neighboring voxel, or press `←` / `→` / `↑` / `↓` |
| **Spin Front ↔ Back** | Click active voxel or press `F` |
| **Snap directly to any face** | `1` Front · `2` Back · `3` Top · `4` Bottom · `5` Left · `6` Right |
| **Step above your workspace root** | Click the violet **`PARENT ABOVE ROOT`** stub beneath the root voxel |
| **Pan 1:1 & open Pan Minimap** | Hold **Middle Mouse** and drag (`0` resets pan & zoom) |
| **Zoom in / out** | Mouse Wheel |
| **Jump to folder / file** | `Ctrl+F` (instant search across the entire scanned tree) |
| **Toggle Left Ops / Right Widgets** | `I` (Left Ops Panel) · `Ctrl+Shift+B` (Right Panel) |
| **Rearrange Right Panel widgets** | Drag `⋮⋮` vertically or use `↑`/`↓` arrows on each card (`Guide` defaults to top) |
| **Rebind any shortcut (64 actions)** | `Ctrl+K` (Hotkey Assigning Station) |
| **In-App Quick Reference** | `F1` |

---

## 4. Watching AI Agents Work Live

1. Open the **AI Agents & MCP Hub** (`Ctrl+Shift+A`).
2. Connect *any* AI harness (Antigravity, Claude Code, Codex, ChatGPT, Gemini, Cursor, Windsurf, OpenCode, Goose, OpenClaw, Aider, Cline, Roo, Copilot, Zed, Ollama, LM Studio, or any future agent) using:
   - **Side 1 (Agent Self-Onboarding)**: Click **`+ Add to AGENTS.md`**, **`Copy Onboarding Prompt`**, or **`+ VEXPL_CONNECT.md`**.
   - **Side 2 (Automatic Harness Hooks)**: Install the Universal Notifier script or 1-click harness hooks.
3. Keep **`⌖ Follow AI Camera` (`Alt+F`)** and **`↻ Auto-Turn Voxel Face` (`Alt+T`)** enabled in the Right Panel **`⚙ LIVE CONTROLS`** card.
4. Click **`Edit`** on any file in the **Live Telemetry Console (`Alt+L`)** to open the full syntax-highlighted **Live Agent IDE (`⤢ IDE`)** with multi-file tabs, auto-scroll to edited lines, gutter `+`/`~` diff markers, and **`⫼ Split`** side-by-side diffs!
