# Getting Started with VEXPL

VEXPL is a native Rust 3D file explorer and AI/agent workspace viewer for Windows and Linux.

---

## 1. Installation (`v0.1.0-beta`)

### Windows
- **1-Click Setup Installer**: Download **[VEXPL-0.1.0-beta-Windows-x64-Setup.exe](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-0.1.0-beta-Windows-x64-Setup.exe)** (per-user, no admin required, includes Start Menu shortcuts and Safe Mode Recovery).
- **1-Command PowerShell**: `irm https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.ps1 | iex`
- **Portable**: Download **[VEXPL-0.1.0-beta-Windows-x64-Portable.zip](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-0.1.0-beta-Windows-x64-Portable.zip)**, extract, and run `vexpl.exe`.

### Ubuntu / Linux
- **1-Command Installer (Recommended)**:
  ```bash
  curl -fsSL https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.sh | bash
  vexpl
  ```
- **Manual Debian / Ubuntu (`.deb`)**:
  Download **[vexpl_0.1.0-beta_amd64.deb](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/vexpl_0.1.0-beta_amd64.deb)**, then run:
  ```bash
  sudo apt-get update && sudo apt-get install -y ./vexpl_0.1.0-beta_amd64.deb
  vexpl
  ```
  (Installs `/usr/bin/vexpl-linux`, `/usr/bin/vexpl`, desktop launcher, and all required X11/Wayland/Vulkan/ALSA runtime libraries.)
- **Universal AppImage**:
  Download **[VEXPL-0.1.0-beta-x86_64.AppImage](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-0.1.0-beta-x86_64.AppImage)**, then run:
  ```bash
  chmod +x VEXPL-0.1.0-beta-x86_64.AppImage
  ./VEXPL-0.1.0-beta-x86_64.AppImage
  ```
- **With-Widget Edition (Fork)**: Pass `--with-widget` to `install.sh` (or `-WithWidget` to `install.ps1`), or download the separate `VEXPL-WithWidget-0.1.0-beta-*` packages from [GitHub Releases](https://github.com/anticontainmentsystem/vexpl/releases/latest).
- **WSL 2 (WSLg)**: VEXPL sets `WINIT_X11_SCALE_FACTOR=1` automatically when running under WSLg.
- **Older OpenGL 3.3 Linux GPUs**: If hardware OpenGL fails during startup, VEXPL detects the startup crash on the next launch and switches to Mesa software rendering (`LIBGL_ALWAYS_SOFTWARE=1`). You can also pass `--software-render` or `--hardware-gpu`.

### Build From Source
```bash
# Ubuntu / Debian build dependencies
sudo apt-get update && sudo apt-get install -y build-essential pkg-config \
  libasound2-dev libudev-dev libx11-dev libxcursor-dev libxi-dev \
  libxrandr-dev libwayland-dev libxkbcommon-dev

git clone https://github.com/anticontainmentsystem/vexpl.git
cd vexpl
cargo run --release -p voxel-windows   # Windows
cargo run --release -p voxel-linux     # Linux
```

---

## 2. First Launch & Choosing a Workspace Root

On first run, VEXPL opens the workspace initializer:
1. Pick or browse to a folder (selecting a drive root such as `C:\`, `/`, or `/mnt/c` triggers a confirmation prompt).
2. Click `INITIALIZE VOXEL WORKSPACE`.
3. To stop an in-progress scan, click `✕ Stop` next to the `SCANNING…` indicator in the top bar (or `✕ Cancel` in the scan overlay).

---

## 3. Navigation

| Action | Mouse / Keyboard |
| :--- | :--- |
| Move along a pipe to a neighbor | Click a pipe or neighboring voxel, or press `←` / `→` / `↑` / `↓` |
| Flip Front ↔ Back | Click the active voxel or press `F` |
| Jump directly to a face | `1` Front · `2` Back · `3` Top · `4` Bottom · `5` Left · `6` Right |
| Step above workspace root | Click the `PARENT ABOVE ROOT` stub beneath the root voxel |
| Pan and open Pan Minimap | Hold Middle Mouse and drag (configurable to Right or Both + optional `Space`/`Alt`/`Shift` + Left-Drag under `View → Viewport Pan & Mouse…`; `0` resets pan and zoom) |
| 3D Viewport Context Menu | Right-Click on a voxel or background (automatically swaps to Middle-Click if Right-Mouse Pan is enabled) |
| Zoom in / out | Mouse Wheel |
| Quick search / Persistent Search Panel | `Ctrl+F` (quick bar, `Enter` for full panel) · `Ctrl+Shift+F` (Search Panel) · `F3` / `Shift+F3` (step hits in 3D) |
| Multi-Workspace Tabs | Top menu bar (`+` to open another workspace; click for cached switching; right-click to change folder or close; middle-click to close) |
| 3D Visual Views | `3D VIEW` in the top bar: `Std` (categories), `Git` (dirty/staged change circuits), `Size` (aqua liquid volume tanks + glass pipes), `Heat` (FLIR thermal recency & live activity) |
| Built-In Terminal & Command Runner | `Ctrl+\`` or the `Term` tab in the Left Panel (streaming shell synced to the focused 3D voxel + auto-detected quick-run chips) |
| Rich File Previews & Bulk File Ops | `Img` / `Tbl` / `Tree` preview buttons on images, CSV/TSV, and JSON in `Files`, plus multi-select `Copy`, `Cut`, `Paste Here`, `Zip`, and `Delete` |
| Git & Branch Panel | Click `git:<branch> (N)` in the top bar or the `Git` tab to stage, diff, switch/create branches, `Fetch`/`Pull`/`Push`, manage `Stashes`, and commit |
| Pin favorite folders & switch recent roots | `Pin` / `Places` buttons in the top breadcrumb bar, or `Go → Pinned Folders` / `File → Recent Workspaces` |
| Toggle Left Operations / Right Widgets panels | `I` (Left Panel) · `Ctrl+Shift+B` (Right Panel) |
| Widget Library & Optional Widgets | `View → Widget Library…` or `+ Library` in the Right Panel (Background Grid & Wallpaper, Storage Meter, Quick-Run Scripts, Live Session Pulse, and Custom Widget API v2 — see [docs/CUSTOM_WIDGETS.md](CUSTOM_WIDGETS.md)) |
| Reorder Right Panel widgets | Drag `⋮⋮` vertically or use `↑`/`↓` arrows on each card (`Guide` is top by default) |
| Rebind shortcuts (68 actions) | `Ctrl+K` |
| In-App Quick Reference | `F1` |

---

## 4. Connecting AI Agents

1. Open the AI & MCP panel (`Ctrl+Shift+A`).
2. Connect an agent or CLI harness using either step:
   - **1 · Quick Connect (Any AI Chat)**: Click `Copy Onboarding Prompt` (auto-detects machine name, install path, active root, `GET /onboarding` gate, and `bridge.json`), or click `AGENTS.md` / `VEXPL_CONNECT.md` to drop auto-discovery instructions into the workspace root or focused voxel. Manual gate URL and registration live under `Advanced / Manual Setup`.
   - **2 · Automatic Hooks**: Toggle `Reads`, `Writes/Creates/Deletes`, or `Shell Paths` (the notifier script updates automatically), copy the 1-line hook command, or manage detected harness hooks (`Codex`, `Antigravity`, `Claude Code`, `Cursor`) and optional templates under `+ Add Hook Template…`. For multi-machine setups, you can optionally enable the Bearer-authenticated **LAN Bridge**.
3. Use `LAUNCH IN THIS VOXEL` or `▸ Launch` beside any connected agent to open an installed IDE, CLI harness (`FreeHand`, `Codex`, `Claude Code`, etc.), or AI desktop app directly in the focused folder.
4. Enable `Follow AI Camera` (`Alt+F`) and `Auto-Turn Voxel Face` (`Alt+T`) in the Right Panel `LIVE CONTROLS` card if you want the camera and voxel face to track incoming edits (`Follow AI Searches` `Alt+S` is a separate toggle, off by default).
5. Click `Edit` on a file in the Telemetry Console (`Alt+L`) to open it in the editor (`IDE`) with syntax highlighting, multi-file tabs, `Highlight Changes` inline washes, and `Diff` / `Split` comparisons backed by in-session baselines and `Git HEAD`.
