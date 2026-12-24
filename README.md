<p align="center">
  <img src="assets/brand/vexpl-banner.png" alt="VEXPL — 3D Voxel File Explorer" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/anticontainmentsystem/vexpl/releases"><img src="https://img.shields.io/github/v/release/anticontainmentsystem/vexpl?include_prereleases&style=flat-square&color=7fe3b5&label=Release" alt="Release" /></a>
  <a href="https://github.com/anticontainmentsystem/vexpl/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/anticontainmentsystem/vexpl/ci.yml?branch=main&style=flat-square&label=CI%20(Win%20%2B%20Linux)" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-7dd3fc?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux-c084fc?style=flat-square" alt="Platforms" />
  <img src="https://img.shields.io/badge/Built%20With-Rust%20%2B%20Bevy%20%2B%20egui-fbbf24?style=flat-square" alt="Built with Rust" />
</p>

# VEXPL

> **Beta 0.1 (`v0.1.0-beta`)** — Native `x86_64` desktop builds for **Windows** and **Linux** (Ubuntu 20.04+ / Debian / AppImage).

**VEXPL** is a native Rust 3D file explorer and AI/agent workspace viewer built with Bevy and egui. Folders and compressed archives are rendered as 6-sided cubes connected by 90° glass pipes. Filesystem changes and events from connected AI agents animate through the pipes and highlight the affected folder face and file.

---

## Download & Install (`v0.1.0-beta`)

### Core VEXPL (Recommended — Clean Core, Without Labyrinth Widget)

| Platform | 1-Click Direct Download | Quick Install |
| :--- | :--- | :--- |
| **Windows (Installer)** | **[Download VEXPL-0.1.0-beta-Windows-x64-Setup.exe](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-0.1.0-beta-Windows-x64-Setup.exe)** | Run `.exe` (per-user, no admin needed) |
| **Windows (Portable)** | **[Download VEXPL-0.1.0-beta-Windows-x64-Portable.zip](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-0.1.0-beta-Windows-x64-Portable.zip)** | Unzip and run `vexpl.exe` |
| **Ubuntu / Debian (`.deb`)** | **[Download vexpl_0.1.0-beta_amd64.deb](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/vexpl_0.1.0-beta_amd64.deb)** | `sudo apt install -y ./vexpl_0.1.0-beta_amd64.deb` |
| **Linux Universal (AppImage)** | **[Download VEXPL-0.1.0-beta-x86_64.AppImage](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-0.1.0-beta-x86_64.AppImage)** | `chmod +x VEXPL-*.AppImage && ./VEXPL-*.AppImage` |

**1-Command Ubuntu / Linux Install** (downloads, verifies SHA-256, installs dependencies, adds app menu icon):
```bash
curl -fsSL https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.sh | bash
```

**1-Command Windows PowerShell Install**:
```powershell
irm https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.ps1 | iex
```

### With-Widget Edition (Forked Branch: [`with-widget`](https://github.com/anticontainmentsystem/vexpl/tree/with-widget))

The **With-Widget Edition** (which includes NINETENTWO's Voxel Labyrinth widget) is maintained as a separate fork/branch from `v0.1.0-beta` onward with its own installers:

| Platform | 1-Click Direct Download (With-Widget) |
| :--- | :--- |
| **Windows (`.exe`)** | **[Download VEXPL-WithWidget-0.1.0-beta-Windows-x64-Setup.exe](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-WithWidget-0.1.0-beta-Windows-x64-Setup.exe)** |
| **Ubuntu / Debian (`.deb`)** | **[Download vexpl-with-widget_0.1.0-beta_amd64.deb](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/vexpl-with-widget_0.1.0-beta_amd64.deb)** |
| **Linux (`.AppImage`)** | **[Download VEXPL-WithWidget-0.1.0-beta-x86_64.AppImage](https://github.com/anticontainmentsystem/vexpl/releases/download/v0.1.0-beta/VEXPL-WithWidget-0.1.0-beta-x86_64.AppImage)** |

Or on Ubuntu/Linux in one command:
```bash
curl -fsSL https://raw.githubusercontent.com/anticontainmentsystem/vexpl/main/install.sh | bash -s -- --with-widget
```

All releases & `SHA256SUMS.txt`: **[GitHub Releases](https://github.com/anticontainmentsystem/vexpl/releases/latest)**

---

## Preview

<p align="center">
  <img src="assets/screenshots/vexpl-demo.gif" alt="VEXPL 3D voxel workspace, live AI agent pipe animation, code editor tracking, and 3D Search" width="100%" />
</p>

<p align="center">
  <img src="assets/screenshots/vexpl-workspace.png" alt="VEXPL 3D voxel workspace, Right Panel widgets, Pan Minimap, and Telemetry Console" width="100%" />
</p>

<p align="center">
  <img src="assets/screenshots/vexpl-search.png" alt="VEXPL unified 3D search panel with matched voxels, hit badges, and Pan Minimap indicators" width="100%" />
</p>

---

## 6-Sided Voxel Layout

| Face | Contents & Actions |
| :--- | :--- |
| **Front (`+Z`)** | Folder summary and 10-category breakdown (or active `3D VIEW` overlay); click to flip Front ↔ Back |
| **Back (`-Z`)** | Folder size, timestamps, dominant file type, rename, copy/cut, properties, and confirmed delete |
| **Left (`-X`)** | Create sibling/child folders, starter files, paste folders, workspace templates, and previous A–Z sibling |
| **Right (`+X`)** | Open, edit, preview, inspect GGUF / Safetensors headers, run mounted MCP tools, and next A–Z sibling |
| **Top (`+Y`)** | Subtree hierarchy map and child folders connected above |
| **Bottom (`-Y`)** | Parent ancestry chain, `% of parent` / `% of root` bars, watch status, and parent-above-root stub |

## 3D Visual Views (`3D VIEW`)

Switch views straight-on from the top menu bar without changing camera angle or outer pipe diameter:

| View | Voxel Faces | Internal Glass Pipes |
| :--- | :--- | :--- |
| **`Std`** | 6-sided file category breakdown | Standard refractive optical pipes |
| **`Git`** | Clean folders dim; modified (amber) and staged (emerald) folders list changed files | Amber/emerald change circuits inside clear glass pipes |
| **`Size`** | Calibrated aqua liquid tanks filled to each folder's storage share with animated surface wave | Proportional aqua liquid columns and tributary flow droplets |
| **`Heat`** | Multi-band FLIR thermal regions combining workspace recency and live disk/AI activity | Thermal-colored internal glow along active routes |

---

## Features

### Workspace, Filesystem & Git
- **Multi-Workspace Tabs**: Keep up to 8 workspace roots open in the top menu bar with instant cached switching, right-click retarget/close, middle-click close, and persistence in `vexpl.conf`.
- **3D Viewport Navigation & Context Menu**: Smooth logical-cursor panning with configurable mouse binding (`Middle`, `Right`, or `Both`) and optional keyboard hold-pan (`None`, `Space`, `Alt`, `Shift` + Left-Drag), paired with an auto-swapping 3D Context Menu for active voxels (6-face jump bar, terminal, IDE, OS file manager, pin, tab, Watchdog protect), neighbor voxels, and empty space.
- **Unified 3D Search (`Ctrl+F` / `Ctrl+Shift+F`)**: Parallel filename, full-text content, `@symbol` / `#heading`, `.zip` entry, and exact duplicate search with inline operators (`ext:`, `type:`, `size:>`, `modified:`, `git:dirty`, `agent:`, `secret:`, `-exclude`), regex, fuzzy matching, saved searches, and `F3` / `Shift+F3` 3D stepping.
- **Built-In Terminal (`Term` / `Ctrl+\``)**: Embedded PowerShell (Windows) / `/bin/sh` (Linux) runner with streaming output, ANSI stripping, `× Stop`, `Copy`, `Clear`, `↑`/`↓` history, optional focused-voxel CWD sync, and auto-detected quick-run chips (`cargo`, `npm`, `pytest`, `go`, `git`).
- **Rich File Previews & Bulk Ops**: Inline Image preview (`.png`, `.jpg`, `.gif`, `.webp`, `.bmp`, `.ico` with alpha checkerboard and zoom), RFC-4180 CSV/TSV filterable table, and collapsible JSON tree (`Img`/`Tbl`/`Tree`), plus multi-select `Copy`, `Cut`, `Paste Here` / `Move Here`, pure-Rust `Zip`, and confirmed `Delete`.
- **Git & Branch Panel (`Git` tab / `git:<branch>`)**: Whole-repo or focused-folder status, stage/unstage, branch switch/create, commit, `↑ahead ↓behind` tracking, background `Fetch` / `Pull` / `Push`, `Stashes` (`+ Stash`, `Pop`, `Drop`), `3D Git` toggle, commit log, and `HEAD` side-by-side Split Diff. Uses read-only `--no-optional-locks` polling and launches installed IDEs (`Cursor`, `VS Code`, `Antigravity IDE`, `Windsurf`, `Zed`, `RustRover`, `IntelliJ`, `PyCharm`, `Neovim`).
- **Real-Time Disk Watching & Archives**: `ReadDirectoryChangesW` (Windows) and `inotify` (Linux) watching with cancellable scans (`× Stop`, 25,000-folder cap), pure-Rust `.zip` inspect/extract/create, 5-tier file classification, and `.gguf` / `.safetensors` / `.onnx` / `.pt` header inspection.

### AI Agents, Editor & Watchdog
- **Local & Opt-In LAN Agent Bridge (`Ctrl+Shift+A`)**: Loopback HTTP/JSON server (`127.0.0.1:47821..47831`) with a 2-step setup (`1 · Quick Connect` via machine-aware prompt, `AGENTS.md`, or `VEXPL_CONNECT.md`; `2 · Automatic Hooks` via `vexpl-notify.ps1`/`vexpl-notify.sh` and detected harness hook editors including Codex, Antigravity, Claude Code, and Cursor), `GET /onboarding` gate, `bridge.json` port discovery, universal `▸ Launch` buttons for detected IDEs, CLI harnesses, and AI desktop apps, and an optional Bearer-authenticated LAN listener (`0.0.0.0:47835..47845`, off by default).
- **Multi-Agent Identification**: 3-letter callsigns and colors for common IDEs, CLI harnesses, frameworks, and runtimes (`AGY`, `CLD`, `CDX`, `FRH`, `GPT`, `GEM`, `CSR`, `WND`, `OPC`, `GSE`, `OCW`, `AID`, `CLN`, `ROO`, `COP`, `ZED`, `OLM`, `LMS`, `LCH`, `CRW`, `AGN`, `N8N`), with deterministic fallback callsigns for any other agent.
- **Telemetry Console (`Alt+L`) & Camera Controls**: Filterable live stream of OS disk and agent events with `Pause`/`Resume`, `Clear`, `Go`, and `Edit`. Independent `Follow AI Camera` (`Alt+F`), `Follow AI Searches` (`Alt+S`, off by default), and `Auto-Turn Face` (`Alt+T`) toggles.
- **Code Editor (`IDE`)**: Syntax highlighting, multi-file tabs, auto-reload without clobbering unsaved edits, toggleable inline `Highlight Changes` washes (emerald additions, amber modifications), in-session file baselines plus automatic `Git HEAD` fallback so Live Diff and side-by-side Split Diff stay populated even on first file open.
- **Watchdog Manager (`Ctrl+Shift+W`)**: Live `Machine Watchdogs` inspector (built-in watchers, local bridges, hook configs with direct `Edit Config`, mount daemons, dev watchers, running AI harnesses, local TCP `Ports`, and OS monitors with `Auto 5s` refresh) plus `Workspace Rules & Alerts` (`watchdog.conf`) for sensitive files, permissions, multi-agent collisions, write hotspots, and protected/muted folders.

### MCP Mounts, Widget Library, Vault & Recovery
- **Optional Widget Library & Custom Widget API v2 (`View → Widget Library…`)**: All optional widgets start uninstalled for a clean default workspace and install in one click: **Background Grid & Wallpaper** (custom grid, solid studio, or local wallpaper with ratio/resolution validation and parallax), **Workspace Storage Meter**, **Quick-Run Scripts**, and **Live Session Pulse**. Community authors can build and import `.zip`/`.vexplwidget` widgets using `widget.toml` or the full HTTP/SSE **Widget API v2** (sparklines, 2D canvases, persisted controls, draggable viewport HUD overlays, 3D voxel badges, and VEXPL hooks).
- **MCP Filesystem Mounts (`Ctrl+Shift+V`)**: Windows integration with [Xopoko/mcpmount](https://github.com/Xopoko/mcpmount) + WinFsp 2.x; Linux integration with [openai/mcpfs](https://github.com/openai/mcpfs), `fuse-overlayfs`, `bindfs`, and `virtio-fs`.
- **Markdown Studio (`Ctrl+Shift+D`)**: Groups workspace agent instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `.cursorrules`) and docs with a split editor/preview.
- **Encrypted Secrets Vault (`Ctrl+Alt+V`)**: Windows DPAPI (`CurrentUser`) and Linux OpenSSL `AES-256-CBC` + `PBKDF2` (atomic `0600` keyfile) with `.gitignore` auditing and escaped `.env` import/export.
- **Settings, Cache, Recovery & Updates**: Debounced `vexpl.conf` persistence with 1-step rollback (`vexpl.conf.prev` + widget/backdrop snapshots, `Ctrl+Alt+Shift+Z`), Factory Reset (preserving Secrets Vault by default), CLI recovery flags (`--safe-mode`, `--revert-settings`, `--factory-reset`, Linux `--software-render` / `--hardware-gpu`), opt-in snapshot cache (`Ctrl+Alt+S`, off by default), SHA-256 verified in-app GitHub Releases updater, 68 rebindable hotkeys (`Ctrl+K`), and optional [RustyFiles](https://github.com/gelenmedya/rustyfiles) integration.

---

## Build From Source

### Ubuntu / Debian Prerequisites
```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libasound2-dev libudev-dev \
  libx11-dev libxcursor-dev libxi-dev libxrandr-dev libwayland-dev libxkbcommon-dev
```

### Compile & Run
```bash
# Windows
cargo run --release -p voxel-windows

# Linux
cargo run --release -p voxel-linux

# Run unit and integration tests
cargo test -p voxel-core
```

---

## Documentation

| Document | Contents |
| :--- | :--- |
| [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) | Installation, first launch, navigation, views, terminal, and workflows |
| [docs/SEARCH.md](docs/SEARCH.md) | Unified 3D search, content/symbol/duplicate modes, operators, and AI Search API |
| [docs/SETTINGS_AND_RECOVERY.md](docs/SETTINGS_AND_RECOVERY.md) | Config files, 1-step rollback, factory reset, and startup recovery flags |
| [docs/WATCHDOG_AND_TELEMETRY.md](docs/WATCHDOG_AND_TELEMETRY.md) | Telemetry console, agent callsigns, pipe animation, and Watchdog Manager |
| [docs/AGENT_BRIDGE.md](docs/AGENT_BRIDGE.md) | Loopback & opt-in LAN HTTP/JSON bridge, `/onboarding` gate, `bridge.json`, and hooks |
| [docs/CUSTOM_WIDGETS.md](docs/CUSTOM_WIDGETS.md) | Optional Widget Library, `widget.toml` v2 manifests, and HTTP/SSE Widget API v2 |
| [docs/MCP_MOUNTS.md](docs/MCP_MOUNTS.md) | MCP mounting on Windows (`mcpmount` + WinFsp) and Linux (`mcpfs` FUSE / `virtio-fs`) |
| [docs/SECRETS_VAULT.md](docs/SECRETS_VAULT.md) | Vault encryption backends, `.gitignore` checks, and `.env` import/export |
| [docs/CACHE_MANAGER.md](docs/CACHE_MANAGER.md) | Opt-in tree snapshot cache and exit policies |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Workspace crate layout and data flow |
| [CHANGELOG.md](CHANGELOG.md) | Release history |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development setup, design guidelines, and PR checklist |
| [SECURITY.md](SECURITY.md) | Security model and vulnerability reporting |

---

## Contributing & Community

Contributions, bug reports, forks, and platform testing are welcome.
- Join [GitHub Discussions](https://github.com/anticontainmentsystem/vexpl/discussions) for questions, ideas, and feedback.
- Open an issue using the templates in [Issues](https://github.com/anticontainmentsystem/vexpl/issues).
- See [CONTRIBUTING.md](CONTRIBUTING.md) for local build setup and pull request guidelines.

---

## License

[MIT](LICENSE)
