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

> **Status: Beta (`v0.7.0-beta`)**
> Desktop builds are available for Windows (`x86_64`) and Linux (`x86_64`, built on Ubuntu 20.04 / glibc 2.31).

**VEXPL** is a native Rust 3D file explorer and AI/agent workspace viewer built with Bevy and egui for **Windows** and **Linux**. Folders and compressed archives are displayed as 6-sided cubes connected by 90° pipes. Changes on disk and events from connected AI agents animate through the pipes and highlight the affected folder face and file.

---

## Demo & Screenshots

<p align="center">
  <img src="assets/screenshots/vexpl-demo.gif" alt="VEXPL live demo: 3D voxel workspace, live AI agent pipe animation and editor tracking, and 3D Search" width="100%" />
</p>

<p align="center">
  <img src="assets/screenshots/vexpl-workspace.png" alt="VEXPL 3D voxel workspace, Right Panel widgets, Pan Minimap, and Telemetry Console" width="100%" />
</p>

<p align="center">
  <img src="assets/screenshots/vexpl-search.png" alt="VEXPL unified 3D search panel with glowing matched voxels, floating hit badges, and Pan Minimap indicators" width="100%" />
</p>

---

## 6-Sided Voxel Layout

| Face | Contents & Actions |
| :--- | :--- |
| **Front (`+Z`)** | Folder summary and 10-category file breakdown (click to flip Front ↔ Back) |
| **Back (`-Z`)** | Folder size, timestamps, largest file type, rename, copy/cut, properties, and delete (with confirmation) |
| **Left (`-X`)** | Create sibling/child folders, starter files, paste folders, and workspace templates (+ previous A–Z sibling along left pipe) |
| **Right (`+X`)** | Open, inline-edit, preview, inspect GGUF / Safetensors headers, run mounted MCP `tools/*`, and manage files (+ next A–Z sibling along right pipe) |
| **Top (`+Y`)** | Subtree hierarchy map and child folders connected above |
| **Bottom (`-Y`)** | Parent ancestry chain, `% of parent` / `% of root` storage bars, watch status, and a parent-above-root stub when focused on the root folder |

---

## Features

### Filesystem & 3D Navigation
- **Multi-Workspace Tabs & Top Bar**: Keep up to 8 workspace roots open right in the top menu bar (`+` via OS browse, Pinned Folders, or Recent Workspaces; right-click any tab to retarget or close; middle-click to close). Switching tabs restores the cached 3D tree and focused folder in memory without rescanning from disk, and open tabs persist in `vexpl.conf`.
- **3D Visual Views (`3D VIEW: Std / Git / Size / Heat`)**: Switch straight-on 3D face and internal glass-pipe visualizations directly from the top bar without moving the camera or changing outer pipe diameter:
  - **`Std`**: 6-sided category breakdown and standard optical pipes.
  - **`Git`**: Dims clean folders and highlights modified (amber) and staged (emerald) folders with changed filenames on the cube face and matching change circuits inside clear glass pipes.
  - **`Size`**: Renders each voxel as a calibrated aqua glass liquid tank filled to its size share with an undulating surface wave, plus proportional internal liquid columns and tributary flow inside clear glass pipes.
  - **`Heat`**: Renders multi-band FLIR thermal regions (`White-Yellow → Orange → Magenta → Purple → Deep Indigo`) combining workspace-relative recency and live disk/AI activity, with matching thermal pipe glow.
- **Built-In Terminal & Command Runner (`Term` tab / `Ctrl+\``)**: Run PowerShell (Windows) or `/bin/sh` (Linux) commands right inside the focused 3D voxel with streaming stdout/stderr, ANSI stripping, `× Stop` process termination, `Copy`, `Clear`, `↑`/`↓` history, optional CWD tracking (`Follow Focused 3D Voxel`), and auto-detected quick-run chips (`cargo`, `npm`, `pytest`, `go`, `git`).
- **Rich File Previews & Bulk File Ops**: Preview images (`.png`, `.jpg`, `.gif`, `.webp`, `.bmp`, `.ico` with alpha checkerboard and `Fit`/`50%`/`100%`/`200%` zoom), CSV/TSV tables (RFC-4180 filterable grid), and JSON files (collapsible syntax-colored tree) directly inside VEXPL's editor window (`Img`/`Tbl`/`Tree`), plus multi-select bulk `Copy`, `Cut`, `Paste Here` / `Move Here`, pure-Rust `Zip`, and confirmed `Delete`.
- **6-Sided Folders, 90° Pipes & Places**: Click any pipe or neighboring folder to move along the path, hold middle-mouse to pan with the Pan Minimap, use the breadcrumb `Pin` / `Places` menu to jump between pinned favorite folders and recent workspaces, or use keyboard navigation (`←` / `→` / `↑` / `↓`, `1`–`6`, `F`, `Home`, `Ctrl+F`).
- **Unified 3D Search (`Ctrl+F` / `Ctrl+Shift+F`)**: Persistent Search Panel supporting names, parallel full-text content search, `@symbol` / `#heading` lookup, `.zip` archive filenames, exact duplicate finder, inline query operators (`ext:`, `type:`, `size:>`, `modified:`, `git:dirty`, `agent:`, `secret:`, `-exclude`), regex, fuzzy matching, history, and saved searches. Matching voxels and ancestor paths light up in 3D and on the Pan Minimap, with `F3` / `Shift+F3` hit stepping.
- **Real-Time Disk Watching**: Uses `ReadDirectoryChangesW` on Windows and `inotify` on Linux to update the tree and highlight changed files as they happen. Active scans can be cancelled via `✕ Stop` and are capped at 25,000 folders for safety.
- **Compressed Archives**: `.zip`, `.7z`, `.rar`, `.tar`, `.tgz`, and `.iso` files appear alongside folders; `.zip` contents can be inspected, extracted, and created in pure Rust.
- **File Classification & Model Headers**: 5-tier classifier (custom rules, extension/filename table, MIME lookup, OS lookup, magic-byte sniffing) plus header inspection for `.gguf`, `.safetensors`, `.onnx`, and `.pt` files.
- **Git & Branch Panel (`Git` tab / `git:<branch>` pill)**: View staged, modified, and untracked files across the whole repository or focused folder; stage/unstage individual files or all; switch or create local branches; commit staged changes; track `↑ahead ↓behind` status and run background `Fetch`, `Pull`, and `Push`; manage `Stashes` (`+ Stash`, `Pop`, `Drop`); toggle `3D Git` view; browse recent commits (`Copy Hash`); jump to a changed file's folder in 3D (`Go`); or open `HEAD` vs working tree in the side-by-side Split Diff editor (`Diff`). Uses read-only `--no-optional-locks` polling and launches installed IDEs (`Cursor`, `VS Code`, `Antigravity IDE`, `Windsurf`, `Zed`, `RustRover`, `IntelliJ`, `PyCharm`, `Neovim`).

### AI Agent Activity, Live Editor & Watchdog
- **Local & Opt-In LAN Agent Bridge (`127.0.0.1:47821`, `Ctrl+Shift+A`)**: Loopback-only HTTP/JSON server by default with live `GET /onboarding` gate, `bridge.json` dynamic port discovery, auto-registration on first event/search, self-onboarding (`AGENTS.md`, `VEXPL_CONNECT.md`, machine-detected copyable prompt), deterministic hook scripts (`vexpl-notify.ps1` / `vexpl-notify.sh` with native `apply_patch` and shell command parsing), fast local search endpoints (`GET /map`, `GET|POST /search`, `POST /search/symbols`), and an opt-in Bearer-authenticated LAN listener (`0.0.0.0:47835..47845`, off by default) for multi-machine setups.
- **Multi-Agent Identification**: Assigns 3-letter callsigns and colors to common IDEs, CLI harnesses, frameworks, and local runtimes (`AGY`, `CLD`, `CDX`, `FRH`, `GPT`, `GEM`, `CSR`, `WND`, `OPC`, `GSE`, `OCW`, `AID`, `CLN`, `ROO`, `COP`, `ZED`, `OLM`, `LMS`, `LCH`, `CRW`, `AGN`, `N8N`), with deterministic fallback callsigns for any other agent name.
- **Telemetry Console (`Alt+L`) & Camera Follow (`Alt+F` / `Alt+S` / `Alt+T`)**: Logs OS disk events and agent bridge events (including searches) with filters, jump links (`Go`), and direct editor links (`Edit`). Separate `Follow AI Camera` (`Alt+F`, on by default), `Follow AI Searches` (`Alt+S`, off by default), and `Auto-Turn Face` (`Alt+T`) controls.
- **Inline & Expandable Code Editor (`IDE`)**: Tracks agent-touched files, reloads disk changes without overwriting unsaved manual edits, scrolls to the first changed line (`↓ L{line}`), highlights active search terms, and includes syntax highlighting (Rust, Python, JS/TS, JSON, TOML/YAML/CONF/`.env`, Markdown, Shell/PowerShell), multi-file tabs, gutter `+`/`~` diff markers, unified diff, and side-by-side split diff.
- **Watchdog Manager & Live Machine Monitors (`Ctrl+Shift+W`)**: Two-tab monitor combining a live `Machine Watchdogs` view (OS Kernel Watcher, Workspace Security Watchdog with live inspected event counts & write hotspots, AI Agent Bridge/LAN status, plus parallelized read-only detection of VEXPL bridges, installed hooks with direct `Edit Config` in VEXPL's editor, virtual/MCP mount daemons, dev file watchers, AI harnesses, active local service/MCP/dev `Ports`, and OS monitors with `Auto (5s)` live refresh) and `Workspace Rules & Alerts` (stored in `watchdog.conf` for sensitive files, permissions, multi-agent collisions, write hotspots, protected folders, and muted folders).

### MCP Mounts, Markdown Studio & Secrets Vault
- **MCP Filesystem Mounts (`Ctrl+Shift+V`)**:
  - **Windows**: Integrates with [Xopoko/mcpmount](https://github.com/Xopoko/mcpmount) and WinFsp 2.x to mount HTTP or `stdio://` MCP servers as drive letters (`M:\`) or NTFS folders (`tools\*.exe`, `resources\`, `skills\`).
  - **Linux**: Integrates with [openai/mcpfs](https://github.com/openai/mcpfs) (`mcpfs-fusefs` / `mcpfs-virtiofs`, searched in `PATH`, `~/.local/bin`, and `~/.cargo/bin`) along with `fuse-overlayfs`, `bindfs`, `virtio-fs`, and symlink collections.
- **Markdown Studio (`Ctrl+Shift+D`)**: Workspace Markdown scanner grouping agent instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `.cursorrules`, `prompts/*.md`) and documentation files, with a split editor/preview.
- **Encrypted Secrets Vault (`Ctrl+Alt+V`)**: Stores Git, `.env`, AI, and MCP credentials encrypted at rest using Windows DPAPI (`CurrentUser`) on Windows and OpenSSL `AES-256-CBC` + `PBKDF2` (`0600` keyfile) on Linux. Includes `.gitignore` auditing, `.env` import/export, and `.env.example` generation.

### Settings, Cache, Recovery & Updates
- **Settings Persistence & 1-Step Rollback (`vexpl.conf`)**: Saves root path, panel states and widths, widget order, view toggles, and update preferences. Keeps a single previous backup (`vexpl.conf.prev`) that can be restored via `File → Revert to Last Good Settings` or `Ctrl+Alt+Shift+Z`.
- **Factory Reset & Startup Recovery**: `File → Factory Reset VEXPL…` (`Ctrl+Alt+Shift+Backspace`) resets settings, hotkeys, rules, Watchdog config, registered agents, and default cache while keeping the Encrypted Secrets Vault intact unless explicitly checked. CLI flags `--safe-mode`, `--revert-settings`, `--factory-reset`, and (on Linux) `--software-render` / `--hardware-gpu` support recovery if startup fails; a startup sentinel detects crashes and offers recovery automatically (including Mesa software-rendering fallback on legacy OpenGL 3.3 Linux GPUs).
- **Opt-In Tree Snapshot Cache (`Ctrl+Alt+S`)**: Disabled by default. When enabled, lets you pick a cache folder, inspect or delete individual `.vexplcache` files, and choose exit behavior (`Ask`, `Update & Keep`, `Leave As-Is`, `Clear on Exit`).
- **In-App Update Checker (`Help → Check for Updates…`)**: Checks GitHub Releases (read-only), downloads the matching Windows or Linux package, verifies its SHA-256 hash against `SHA256SUMS.txt`, and launches the upgrade (with automatic close and relaunch on Windows Setup, Linux `.deb`, and Linux AppImage).
- **Hotkeys & Optional RustyFiles Integration**: 68 rebindable shortcuts (`Ctrl+K`). Works standalone, with optional integration for [RustyFiles](https://github.com/gelenmedya/rustyfiles) when installed.

---

## Install & Run

### Pre-Built Packages
Download from [GitHub Releases](https://github.com/anticontainmentsystem/vexpl/releases):
- **Windows**: `VEXPL-<version>-Windows-x64-Setup.exe` (per-user NSIS installer) or `VEXPL-<version>-Windows-x64-Portable.zip`
- **Linux**: `vexpl_<version>_amd64.deb` (`sudo apt install -y ./vexpl_*.deb`) or `VEXPL-<version>-x86_64.AppImage`

### Build From Source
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
| [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) | Installation, first launch, navigation, and basic workflow |
| [docs/SEARCH.md](docs/SEARCH.md) | Unified 3D search, content/symbol/duplicate modes, operators, and AI Agent Search API |
| [docs/SETTINGS_AND_RECOVERY.md](docs/SETTINGS_AND_RECOVERY.md) | Config files, 1-step rollback, factory reset, and startup recovery flags |
| [docs/WATCHDOG_AND_TELEMETRY.md](docs/WATCHDOG_AND_TELEMETRY.md) | Telemetry console, agent callsigns, pipe animation, and Watchdog rules |
| [docs/AGENT_BRIDGE.md](docs/AGENT_BRIDGE.md) | Localhost HTTP/JSON bridge (`127.0.0.1:47821`), onboarding, hooks, and file fallback |
| [docs/MCP_MOUNTS.md](docs/MCP_MOUNTS.md) | MCP mounting on Windows (`mcpmount` + WinFsp) and Linux (`mcpfs` FUSE / `virtio-fs`) |
| [docs/SECRETS_VAULT.md](docs/SECRETS_VAULT.md) | Vault encryption backends, `.gitignore` checks, and `.env` import/export |
| [docs/CACHE_MANAGER.md](docs/CACHE_MANAGER.md) | Opt-in tree snapshot cache and exit policies |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Workspace crate layout and data flow |
| [CHANGELOG.md](CHANGELOG.md) | Release history |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development setup and PR guidelines |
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
