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
- **All-in-One Local AI, Agent Harness, IDE & Git Cockpit (`⚡ AI & Agents`)** (100% auto-detected & optional):
  - **AI Coding Agent Harnesses**: Auto-detects **Claude Code**, **OpenAI Codex CLI**, **Gemini CLI**, **Antigravity CLI**, **Aider**, **OpenCode**, and **Goose**—drop any agent directly into any focused voxel folder.
  - **IDEs & Git Telemetry**: Auto-detects **Antigravity IDE**, **VS Code**, **VS Code Insiders**, **Cursor**, **Windsurf**, **Zed**, **RustRover**, **IntelliJ IDEA**, **PyCharm**, and **Neovim**, plus live Git branch & dirty/untracked status per voxel.
  - **Local AI Runtimes & Model Header Inspector**: Non-blocking probes for **Ollama**, **LM Studio**, **llama.cpp**, **ComfyUI**, and **vLLM/Local API**, plus pure-Rust `.gguf` (version, quant, tensor/metadata counts) and `.safetensors` (dtype, tensor count) header inspection directly in the file list.
  - **Cross-Tool MCP Discovery**: Auto-discovers configured MCP servers from Antigravity, Gemini CLI, Claude Code, Claude Desktop, Codex (`config.toml`), Cursor, and Windsurf.
- **First-Class OpenAI `mcpfs` Support (Linux FUSE & `virtio-fs`)**: Mount remote MCP servers as live navigable voxels via `mcpfs-fusefs` (e.g., `https://developers.openai.com/mcp`) or `mcpfs-virtiofs`, with `[MCPFS]` mount badges and 1-click execution of `mcpfs` `tools/*` scripts directly from the file list.
- **Workspace, Knowledge Vault, Markdown & Environment Scaffolder**: Turn any voxel (or new subfolder) into an **MCP & Agent Workspace** (`.mcp.json`, `AGENTS.md`, `CLAUDE.md`, `tools/`, `resources/`, `skills/`), **Obsidian/Logseq Knowledge Vault**, **Markdown Docs + Auto-Index** (`docs/INDEX.md`), **Python/AI Env** (+ optional `uv venv`/`python -m venv`), **Rust Project**, **Node/TS App**, **Local AI / ComfyUI Studio**, or **Git Repo**. Includes a live **Markdown Vault & Docs Scanner** (headings, words, tasks, `#tags`, `[[WikiLinks]]`) and auto-detected launchers for **Obsidian**, **Logseq**, **Typora**, **MarkText**, and **Zettlr**.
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
