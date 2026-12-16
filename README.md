<p align="center">
  <img src="assets/brand/vexpl-banner.png" alt="VEXPL — 3D Voxel-Based File Explorer" width="100%" />
</p>

# VEXPL — Voxel-Based File Explorer

> **Status: Pre-Alpha / Active Development**
> VEXPL has not reached its first alpha release yet. Core interactions, voxel face layouts, UI panels, and platform integrations are actively evolving as the design takes shape—expect breaking changes and rapid iteration.

**VEXPL** is an experimental native Rust 3D spatial workspace, file explorer, and **live AI/Agent visual cockpit** built with Bevy and egui for **Windows** and **Linux**. Every folder (and compressed archive) is rendered as a 6-sided interactive voxel connected by translucent, refractive 90° optical pipes—and when files change on disk or AI agents edit code, glowing HDR orbs streak directly through the pipes and illuminate the touched voxels in real time.

---

## 6-Sided Voxel Grammar

| Face | Role |
| :--- | :--- |
| **Front (`+Z`)** | Folder contents & 10-category file breakdown (click to spin Front ↔ Back) |
| **Back (`-Z`)** | Folder size, timestamps, heaviest type, rename, copy/cut, properties & delete (with confirmation) |
| **Left (`-X`)** | Create new sibling/child folders, starter files, paste folders, and **1-click Workspace, Vault, MCP & Environment Scaffolder** (+ previous A–Z sibling along left pipe) |
| **Right (`+X`)** | Open, inline-edit, preview, inspect **GGUF / Safetensors AI model headers**, run **MCPFS `tools/*`**, and manage files (+ next A–Z sibling along right pipe) |
| **Top (`+Y`)** | Multi-level subtree hierarchy map & child folders rising along the green 90° pipe |
| **Bottom (`-Y`)** | Parent ancestry chain, `% of parent` / `% of root` storage gauges, live watch & anchor tools |

---

## Key Features

- **Live 3D In-Pipe Activity & AI Agent Visualization**: File creates, edits, deletes, and AI agent events automatically stream glowing color-coded HDR data orbs along the 90° translucent glass pipes and light up the touched voxel edges. Includes a live `<config_dir>/agent-events.jsonl` hook bridge (with 1-click Copy Agent Hook) so external coding agents visibly animate what they are touching in 3D space.
- **Self-Service AI Agent Onboarding Bridge (`http://127.0.0.1:47821`)**: Instead of passive `PATH` guessing, AI coding agents and tools onboard & register themselves directly with VEXPL via a local loopback HTTP/JSON bridge (`POST /register`, `GET /status`, `POST /event`, `POST /focus`) or `VEXPL_CONNECT.md` — immediately appearing in Connected Agents, querying your focused 3D voxel, gliding the camera, and pulsing live HDR orbs through the 90° glass pipes.
- **Native MCP Filesystem Mounting on BOTH Windows & Linux**:
  - **Windows (`mcpmount` + WinFsp 2.x)**: Uses [Xopoko/mcpmount](https://github.com/Xopoko/mcpmount) + WinFsp 2.x to mount remote HTTP or local stdio MCP servers directly as Windows drive letters (`M:\`) or NTFS folders with real `tools\*.exe`, `resources\`, and `skills\` (with 1-click `Download mcpmount` and `Install WinFsp (winget)` helpers).
  - **Linux (`openai/mcpfs` FUSE 3 & `virtio-fs`)**: Mount remote MCP servers via `mcpfs-fusefs` or `mcpfs-virtiofs`, plus `fuse-overlayfs`, `bindfs`, `virtio-fs`, and symlink collections, with `[MCPFS]` / `[MCPMOUNT]` voxel badges and 1-click `▶` tool execution.
- **Dedicated AI Markdown Scanner, Viewer & Split Editor (`■ Markdown`)**: Separate workspace-wide scanner prioritizing AI instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `.cursorrules`, `prompts/*.md`) alongside `README.md` & `docs/*.md`, with a built-in Split/Edit/Preview Markdown editor and 1-click AI Markdown templates.
- **Dedicated Encrypted Secrets Vault (`■ Secrets Vault`)**: Completely separate secret manager for Git, `.env`, AI API keys, and MCP tokens — encrypted at rest with **Windows DPAPI (CurrentUser AES-256)** on Windows and **OpenSSL AES-256-CBC + PBKDF2 (`0600`)** on Linux, featuring masked display, live folder `.gitignore` leak auditing, 1-click `.gitignore` shielding, `.env` import, auto-shielded `.env` export, and safe `.env.example` generation.
- **Git Telemetry, Fixed IDE Launchers & Pure-Rust AI Model Inspector**: Live Git branch & dirty counts per voxel, clean IDE launchers (`Cursor`, `VS Code`, `Antigravity IDE`, `Windsurf`, `Zed`, `RustRover`, `Neovim`), and inline `.gguf` / `.safetensors` / `.onnx` / `.pt` model header inspection directly in the file list.
- **First-Run Welcome & Root Picker**: First launch opens a sharp-edged 3D onboarding window with a swoosh-to-center first scan and real-time item-by-item scan progress, asking which folder to make your root (saved to user config, with zero machine-specific paths).
- **Fixed Straight-Ahead Camera & 90° Clickable Glass Pipes**: Click any pipe or neighboring voxel to glide smoothly along orthogonal 90° pipe segments. Hold middle-mouse to pan 1:1 with a unified right-side widgets dock and draggable, edge-snapping **Pan Minimap** displaying folder names, sizes, and file counts inside each cube.
- **Dynamic Face-Aware Operations Panels**: Flip or snap the active voxel (Back, Left, Right, Top, Bottom) to automatically surface and reorder matching folder/file controls—including rename, copy/cut/paste folders, property editing, inline file editing, and delete confirmations.
- **Compressed Folders as First-Class Voxels**: `.zip`, `.7z`, `.rar`, `.tar`, `.tgz`, `.iso` appear directly alongside folders with a vector zipper-folder icon, instant pure-Rust `.zip` central-directory inspection, extraction, compression, and archive management.
- **5-Tier Automatic File Classifier**: Custom user rules → ~280 curated extensions/filenames → 1,000+ IANA MIME types → OS registry/MIME lookup → magic-byte header sniffing (GGUF, Blender, glTF, SQLite, scripts, UTF-8 text).
- **Real-Time OS Hot Updates**: Live `ReadDirectoryChangesW` (Windows) and `inotify` (Linux) watching with an interactive `● ACTIVE` badge (hover diagnostics, pause/resume, rescan, watch options).
- **Opt-In Tree Snapshot Cache Manager (`File → Cache Manager…`)**: Strictly **OFF by default** so VEXPL leaves zero cache files on disk unless you opt in. Enabling asks you to confirm or pick a custom cache folder, lists every individual `.vexplcache` snapshot (folder/file counts, size on disk, timestamp) with per-item delete & Clear All controls, never overrides live disk updates, and asks on close (`Update & Keep`, `Leave As-Is`, or `Clear Cache & Exit`, with an optional `Remember my choice` policy).
- **Full IDE Menu Bar & Hotkey Assigning Station (`Ctrl+K`)**: Rebindable shortcuts for 53 actions, root-drive scan warnings, and admin/elevated terminal launchers.
- **Optional [RustyFiles](https://github.com/gelenmedya/rustyfiles) Integration**: Works 100% standalone—and automatically unlocks **Two-Way Live Directory Sync (`VEXPL ↔ RustyFiles`)**, live **Accent Color Theme Matching**, **DirectLook** quick previews & 2-file compare, **`rustyfiles convert`** CLI, **Snip & OCR**, **HyperDownload**, **HyperTask**, **Inalterm** (`--cwd` + Admin), **Ferry** LAN peer discovery, app dialog folder jump lists, and one-click RustyFiles Dock/context-menu registration when RustyFiles is installed.
- **Split Windows & Linux Workspace**:
  - `crates/voxel-core`: Shared 3D voxel engine, live in-pipe activity animation system, AI/IDE/MCP/Git/Markdown/Scaffolder integrations, pure-Rust archive reader, 5-tier classifier, live watcher, and UI.
  - `crates/voxel-windows` (`vexpl`): Win32 Registry lookup, Windows Symlinks & NTFS Junctions, PowerShell/cmd/Windows Terminal (+ UAC Admin & command launch), Windows folder properties, optional RustyFiles bridge.
  - `crates/voxel-linux` (`vexpl-linux`): POSIX symlinks, **OpenAI `mcpfs` (FUSE & `virtio-fs`)**, `fuse-overlayfs`, `bindfs` & `virtio-fs` Virtual Folders Manager, XDG/X11/Wayland/Linux terminals.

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
