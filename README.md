<p align="center">
  <img src="assets/brand/vexpl-banner.png" alt="VEXPL — 3D Voxel-Based File Explorer" width="100%" />
</p>

# VEXPL — Voxel-Based File Explorer

> **Status: Alpha (`v0.3.0-alpha`)**
> VEXPL has entered **Alpha** for both **Windows** and **Linux**. Core 3D voxel navigation, live in-pipe activity, the self-service AI Agent Onboarding Bridge, native MCP mounting (Windows `mcpmount`/WinFsp & Linux `mcpfs` FUSE/`virtio-fs`), AI Markdown Scanner & Split Editor, Encrypted Secrets Vault, and opt-in Cache Manager are implemented and actively tested. Expect polish and iteration toward Beta.

**VEXPL** is an experimental native Rust 3D spatial workspace, file explorer, and **live AI/Agent visual cockpit** built with Bevy and egui for **Windows** and **Linux**. Every folder (and compressed archive) is rendered as a 6-sided interactive voxel connected by translucent, refractive 90° optical pipes—and when files change on disk or AI agents edit code, glowing HDR orbs streak directly through the pipes and illuminate the touched voxels in real time.

---

## 6-Sided Voxel Grammar

| Face | Role |
| :--- | :--- |
| **Front (`+Z`)** | Folder contents & 10-category file breakdown (click to spin Front ↔ Back) |
| **Back (`-Z`)** | Folder size, timestamps, heaviest type, rename, copy/cut, properties & delete (with confirmation) |
| **Left (`-X`)** | Create new sibling/child folders, starter files, paste folders, and **1-click Secret-Safe Env, MCP & Workspace Scaffolder** (+ previous A–Z sibling along left pipe) |
| **Right (`+X`)** | Open, inline-edit, preview, inspect **GGUF / Safetensors AI model headers**, run **MCP `tools/*`**, and manage files (+ next A–Z sibling along right pipe) |
| **Top (`+Y`)** | Multi-level subtree hierarchy map & child folders rising along the green 90° pipe |
| **Bottom (`-Y`)** | Parent ancestry chain, `% of parent` / `% of root` storage gauges, live watch & anchor tools |

---

## Key Features

- **Live 3D Multi-Hop Pipe Activity, Glowing Side Panels & Exact Active File Highlights**: VEXPL directly observes native OS kernel events (`CREATE`, `WRITE`, `DELETE`, `RENAME`, `PERM`) alongside the Agent Bridge — streaming directional 3-orb comet trains along the 90° translucent pipes, **illuminating whichever voxel side panel is being used**, **highlighting the exact touched file right on the 3D cube surface** (with folder names on all 6 faces), rendering floating 3D voxel callouts, off-screen & **Out-of-Root AI Radar pills**, Pan Minimap multi-agent callsign radar (neutral 3-letter callsigns & brand colors for `[AGY]`, `[CLD]`, `[CDX]`, `[GPT]`, `[GEM]`, `[CSR]`, `[WND]`, `[OPC]`, `[GSE]`, `[OCW]`, `[AID]`, `[CLN]`, `[ROO]`, `[COP]`, `[ZED]`, `[OLM]`, `[LMS]`, `[LCH]`, `[CRW]`, `[AGN]`, `[N8N]` + deterministic fallback for any future agent), a docked clickable Live Telemetry Console (`Alt+L`), and persisted **`⌖ Follow AI` (`Alt+F`, hop-by-hop pipe riding)** + **`↻ Auto-Turn Face` (`Alt+T`)** modes.
- **Root-Up Watchdog Manager (`Ctrl+Shift+W` / `File → ⚙ Watchdog Manager…`)**: Persisted safety rules governing your entire workspace root-up: sensitive file patterns (`.env`, `*.pem`, `*.key`, `.mcp.json`, `.git/config`), permission/metadata change alerts (`PERM`), **multi-agent write collision detection**, **runaway loop/hotspot detection**, 1-click **Protected Folders**, muted folders, and a live Alerts Inbox.
- **2-Side Universal AI Agent Onboarding & Automatic Hooks (`Ctrl+Shift+A` / `http://127.0.0.1:47821`)**: Split cleanly into **Side 1 (Agent Self-Onboarding)** — works with OpenCode, Goose, OpenClaw, Codex, Claude Code, Antigravity & any future harness via `+ Add to AGENTS.md`, `Copy Onboarding Prompt`, or `+ VEXPL_CONNECT.md` — and **Side 2 (Automatic Harness Hooks)** — deterministic Universal Notifier script (`vexpl-notify.ps1` / `.sh`) + 1-click Install/Remove for Antigravity, Claude Code & Cursor with `Reads`/`Writes`/`Shell Paths` filters.
- **Live Agent-Following Code Editor, Auto-Scroll to Edited Lines, Color-Coded Live Diff & Expandable Full IDE (`⤢ IDE`)**: Tracks *only* files AI agents are actively touching (`⚡ AGENT FILES`), auto-loads & live-reloads changes from disk without ever clobbering unsaved user edits, **automatically scrolls directly to the exact edited lines** (with a clickable `↓ L{line}` jump button) instead of staying stuck at line 1, highlights exact `+added` / `-removed` lines in **`⇄ Live Diff`** mode, and expands into a full resizable line-numbered IDE window (`⤢ IDE` / `⤡ Dock`, also opened directly via Telemetry `Edit`).
- **Native MCP Filesystem Mounting on BOTH Windows & Linux**:
  - **Windows (`mcpmount` + WinFsp 2.x)**: Uses [Xopoko/mcpmount](https://github.com/Xopoko/mcpmount) + WinFsp 2.x to mount remote HTTP or local stdio MCP servers directly as Windows drive letters (`M:\`) or NTFS folders with real `tools\*.exe`, `resources\`, and `skills\` (with 1-click `Download mcpmount` and `Install WinFsp (winget)` helpers).
  - **Linux (`openai/mcpfs` FUSE 3 & `virtio-fs`)**: Mount remote MCP servers via `mcpfs-fusefs` or `mcpfs-virtiofs`, plus `fuse-overlayfs`, `bindfs`, `virtio-fs`, and symlink collections, with `[MCPFS]` / `[MCPMOUNT]` voxel badges and 1-click `▶` tool execution.
- **Dedicated AI Markdown Scanner, Viewer & Split Editor (`■ Markdown`)**: Separate workspace-wide scanner prioritizing AI instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `.cursorrules`, `prompts/*.md`) alongside `README.md` & `docs/*.md`, with a built-in Split/Edit/Preview Markdown editor and 1-click AI Markdown templates.
- **Dedicated Encrypted Secrets Vault (`■ Secrets Vault`)**: Completely separate secret manager for Git, `.env`, AI API keys, and MCP tokens — encrypted at rest with **Windows DPAPI (CurrentUser AES-256)** on Windows and **OpenSSL AES-256-CBC + PBKDF2 (`0600`)** on Linux, featuring masked display, live folder `.gitignore` leak auditing, 1-click `.gitignore` shielding, `.env` import, auto-shielded `.env` export, and safe `.env.example` generation.
- **Git Telemetry, Fixed IDE Launchers & Pure-Rust AI Model Inspector**: Live Git branch & dirty counts per voxel, clean IDE launchers (`Cursor`, `VS Code`, `Antigravity IDE`, `Windsurf`, `Zed`, `RustRover`, `Neovim`), and inline `.gguf` / `.safetensors` / `.onnx` / `.pt` model header inspection directly in the file list.
- **First-Run Welcome & Root Picker**: First launch opens a sharp-edged 3D onboarding window with a swoosh-to-center first scan and real-time item-by-item scan progress, asking which folder to make your root (saved to user config, with zero machine-specific paths).
- **Fixed Straight-Ahead Camera, 90° Clickable Glass Pipes, Above-Root Parent Stub (`↓`) & Full Workspace Layout Persistence**: Click any pipe or neighboring voxel to glide smoothly along orthogonal 90° pipe segments—and when standing on your workspace root, click the subtle violet downward **`↓` Above-Root Parent Stub** below the root voxel to step upward into its parent directory (with Drive-Root safety confirmation on `C:\` / `/`). Hold middle-mouse to pan 1:1 with a tidy Right-Side Widgets Panel (`Ctrl+Shift+B`) featuring **6-Sided Voxel Guide** (default top), **Live Controls**, **Alerts**, and the draggable, edge-snapping **Pan Minimap** — all rearrangeable via `⋮⋮` vertical drag or `↑`/`↓` buttons, with full panel visibility, widths, and widget order persisted automatically in `vexpl.conf`.
- **Dynamic Face-Aware Operations Panels**: Flip or snap the active voxel (Back, Left, Right, Top, Bottom) to automatically surface and reorder matching folder/file controls—including rename, copy/cut/paste folders, property editing, inline file editing, and delete confirmations.
- **Compressed Folders as First-Class Voxels**: `.zip`, `.7z`, `.rar`, `.tar`, `.tgz`, `.iso` appear directly alongside folders with a vector zipper-folder icon, instant pure-Rust `.zip` central-directory inspection, extraction, compression, and archive management.
- **5-Tier Automatic File Classifier**: Custom user rules → ~280 curated extensions/filenames → 1,000+ IANA MIME types → OS registry/MIME lookup → magic-byte header sniffing (GGUF, Blender, glTF, SQLite, scripts, UTF-8 text).
- **Real-Time OS Hot Updates**: Live `ReadDirectoryChangesW` (Windows) and `inotify` (Linux) watching with an interactive `● ACTIVE` badge (hover diagnostics, pause/resume, rescan, watch options).
- **Opt-In Tree Snapshot Cache Manager (`File → Cache Manager…`)**: Strictly **OFF by default** so VEXPL leaves zero cache files on disk unless you opt in. Enabling asks you to confirm or pick a custom cache folder, lists every individual `.vexplcache` snapshot (folder/file counts, size on disk, timestamp) with per-item delete & Clear All controls, never overrides live disk updates, and asks on close (`Update & Keep`, `Leave As-Is`, or `Clear Cache & Exit`, with an optional `Remember my choice` policy).
- **Full IDE Menu Bar, In-App Help (`F1`) & Hotkey Assigning Station (`Ctrl+K`)**: Rebindable shortcuts for **62 actions** (including AI, Watchdog, Telemetry, Markdown Studio, Secrets Vault, Cache Manager & Right Panel), root-drive scan warnings, and admin/elevated terminal launchers.
- **Optional [RustyFiles](https://github.com/gelenmedya/rustyfiles) Integration**: Works 100% standalone—and automatically unlocks **Read-Only Live Panes & Tabs** (`rustyfiles --state` + session fallback with Active/Left/Right pane follow), **Two-Way Live Directory Sync (`VEXPL ↔ RustyFiles`)**, live **Accent Color Theme Matching**, **DirectLook** quick previews & 2-file compare, **`rustyfiles convert`** CLI, **Snip & OCR**, **HyperDownload**, **HyperTask**, **Inalterm** (`--cwd` + Admin), **Ferry** LAN peer discovery, app dialog folder jump lists, and one-click RustyFiles Dock/context-menu registration when RustyFiles is installed.
- **Split Windows & Linux Workspace**:
  - `crates/voxel-core`: Shared 3D voxel engine, live in-pipe activity animation system, loopback AI Agent Onboarding Bridge, Encrypted Secrets Vault, AI Markdown Scanner & Split Editor, opt-in Tree Snapshot Cache, pure-Rust archive reader, 5-tier classifier, live watcher, and modular UI (`src/ui/`: `mod.rs`, `state.rs`, `actions.rs`, `live_diff.rs`, `minimap.rs`, `modals.rs`, `right_panel.rs`, `telemetry.rs`).
  - `crates/voxel-windows` (`vexpl`): Win32 Registry lookup, **Windows `mcpmount` + WinFsp 2.x** MCP mounts, **Windows DPAPI (`CurrentUser`)** Secrets Vault encryption, Windows Symlinks & NTFS Junctions, PowerShell/cmd/Windows Terminal (+ UAC Admin & `-EncodedCommand` launch), Windows folder properties, optional RustyFiles bridge.
  - `crates/voxel-linux` (`vexpl-linux`): POSIX symlinks, **OpenAI `mcpfs` (FUSE 3 & `virtio-fs`)**, `fuse-overlayfs`, `bindfs` & `virtio-fs` Virtual Folders Manager, **OpenSSL AES-256-CBC + PBKDF2 (`0600`)** Secrets Vault encryption, XDG/X11/Wayland/Linux terminals.

---

## Documentation

| Guide | Covers |
| :--- | :--- |
| [docs/WATCHDOG_AND_TELEMETRY.md](docs/WATCHDOG_AND_TELEMETRY.md) | Live Telemetry Terminal, Multi-Agent Comet Pipes, 3D Callouts, Follow-AI/Auto-Face & Root-Up Watchdog Manager |
| [docs/AGENT_BRIDGE.md](docs/AGENT_BRIDGE.md) | Self-service AI Agent Onboarding HTTP/JSON Bridge (`127.0.0.1:47821`), endpoints, examples & file fallback |
| [docs/MCP_MOUNTS.md](docs/MCP_MOUNTS.md) | Native MCP mounting on Windows (`Xopoko/mcpmount` + WinFsp 2.x) and Linux (`openai/mcpfs` FUSE 3 / `virtio-fs`) |
| [docs/SECRETS_VAULT.md](docs/SECRETS_VAULT.md) | Encrypted Secrets Vault (Windows DPAPI / Linux OpenSSL AES-256), `.gitignore` leak guard & `.env` sync |
| [docs/CACHE_MANAGER.md](docs/CACHE_MANAGER.md) | Opt-in Tree Snapshot Cache (OFF by default), location picker, live-disk precedence & Cache On Exit policy |
| [CHANGELOG.md](CHANGELOG.md) | Alpha milestone changelog across Windows & Linux |

---

## Build & Run

### Windows
```powershell
cargo run -p voxel-windows
```

### Linux (or WSLg)
```bash
./scripts/run-wsl-linux.sh
# or directly:
cargo run -p voxel-linux
```

---

## License

[MIT](LICENSE)
