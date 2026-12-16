# Changelog

All notable changes to **VEXPL** are documented here.

## `v0.3.0-alpha` — Alpha Release Milestone

### 3D Spatial Explorer & Live Activity
- 6-sided interactive voxel folders (`Front`, `Back`, `Left`, `Right`, `Top`, `Bottom`) with folder names on all 6 faces, translucent refractive 90° glass pipes on a fixed straight-ahead camera, and a clickable violet **`↓` Above-Root Parent Stub** beneath the root voxel to ascend above the workspace root (with Drive-Root safety confirmation).
- Full **Workspace Layout Persistence** in `vexpl.conf` (left/right drawer state & widths, Live Telemetry Console, Guide, Live Controls, Alerts, Minimap pin, and widget order).
- Modular `crates/voxel-core/src/ui/` architecture split cleanly into focused submodules (`mod.rs`, `state.rs`, `actions.rs`, `live_diff.rs`, `minimap.rs`, `modals.rs`, `right_panel.rs`, `telemetry.rs`).
- Live 3D in-pipe 3-orb comet trains, multi-hop **`⌖ Follow AI` (`Alt+F`)** pipe riding, **`↻ Auto-Turn Face` (`Alt+T`)**, **illuminated 3D side panels**, **exact active-file highlights directly on 3D voxel faces**, Out-of-Root AI Radar pills, floating 3D callouts, and VEXPL-owned Live Telemetry Console (`Alt+L`).
- Decluttered top toolbar and **rearrangeable Right-Side Widgets Panel** (`Guide` default top, `Live Controls`, `Alerts`, `Pan Minimap`) supporting `⋮⋮` drag-and-drop and `↑`/`↓` reordering persisted in `vexpl.conf`.
- Root-Up Watchdog Manager (`Ctrl+Shift+W`) with sensitive file rules, permission alerts (`PERM`), multi-agent write collision detection, runaway loop/hotspot alerts, protected folders, and muted folders.
- Sharp 90° VEXPL brand theme (`CornerRadius::ZERO` everywhere), live 3D hollow hero trio onboarding screen with swoosh-to-center first scan, and real-time item-by-item scan progress.
- Compressed archives (`.zip`, `.7z`, `.rar`, `.tar`, `.tgz`, `.iso`) rendered as first-class voxel folders with pure-Rust `.zip` inspection, extraction, and compression.
- 5-tier automatic file classifier (custom rules → curated extensions → 1,000+ IANA MIME → OS Registry/XDG → magic-byte sniffing) plus pure-Rust `.gguf` and `.safetensors` AI model header inspection.
- Draggable, edge-snapping Pan Minimap showing folder names, sizes, and file counts inside each cube.
- Full IDE menu bar, updated In-App Help (`F1`), **62-action Hotkey Assigning Station (`Ctrl+K`)**, OS symbol fallback fonts (`seguisym.ttf` / `DejaVuSans.ttf`), and zero machine-specific paths.

### AI Agent Onboarding, MCP Mounts, Markdown & Secrets Vault
- **2-Side Universal AI Onboarding & Automatic Harness Hooks** (`http://127.0.0.1:47821`): Side 1 Self-Onboarding (`+ Add to AGENTS.md`, `Copy Onboarding Prompt`, `+ VEXPL_CONNECT.md`, manual registration) + Side 2 Deterministic Hooks (Universal `vexpl-notify.ps1`/`.sh` script + 1-click Install/Remove for Antigravity, Claude Code, and Cursor).
- **Live Agent-Following Code Editor, Auto-Scroll to Edited Lines, Live Diff & Expandable Full IDE (`⤢ IDE`)**: Tracks agent-touched files (`⚡ AGENT FILES`), live-reloads saves, **automatically scrolls to the exact edited lines** (with clickable `↓ L{line}` jump button) in both the side-panel editor and full IDE window, renders color-coded `+`/`-` diff highlighting, protects unsaved manual edits, and expands into a full resizable line-numbered IDE window (also opened directly from Telemetry `Edit`).
- **Neutral Multi-Agent Callsigns & Brand Colors**: Distinct 3-letter callsigns and authentic brand colors for major agentic IDEs, CLI harnesses, frameworks, and runtimes (`[AGY]`, `[CLD]`, `[CDX]`, `[GPT]`, `[GEM]`, `[CSR]`, `[WND]`, `[OPC]`, `[GSE]`, `[OCW]`, `[AID]`, `[CLN]`, `[ROO]`, `[COP]`, `[ZED]`, `[OLM]`, `[LMS]`, `[LCH]`, `[CRW]`, `[AGN]`, `[N8N]`) plus deterministic 3-letter fallback for any future agent.
- **Live Glow & Agent Color Legend**: Built into the bottom of the top Right Panel `■ 6-SIDED VOXEL GUIDE` widget (action glow colors + registered agent callsigns/colors).
- **Native Windows MCP Mounting** (`Xopoko/mcpmount` + WinFsp 2.x): Mount remote HTTP or local stdio MCP servers to Windows drive letters (`M:`) or new NTFS folders with 1-click WinFsp/mcpmount install helpers, `[MCPMOUNT]` badges, `tools\*.exe` execution, and clean `mcpmount unmount <PID>`.
- **Native Linux MCPFS & Virtual Folders** (`openai/mcpfs` FUSE 3 & `virtio-fs`, `fuse-overlayfs`, `bindfs`, `virtio-fs`, symlink collections) with `[MCPFS]` badges and `tools/*` execution.
- **Dedicated AI Markdown Scanner & Split Editor (`■ Markdown`)**: Workspace-wide scanner prioritizing `[AGENT]` (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.cursorrules`), `[SKILL]`, and `[PROMPT]` files, plus a built-in Split/Edit/Preview Markdown editor.
- **Dedicated Encrypted Secrets Vault (`■ Secrets Vault`)**: Windows DPAPI (`CurrentUser` AES-256) and Linux OpenSSL AES-256-CBC + PBKDF2 (`0600`) encrypted storage for Git/AI/MCP/env secrets, folder `.gitignore` leak auditing, 1-click `.gitignore` shielding, `.env` import/export, and `.env.example` generation.
- **Git Telemetry & IDE Launchers**: Live Git branch/dirty status per voxel and clean launchers for Cursor, VS Code, Antigravity IDE, Windsurf, Zed, RustRover, IntelliJ, PyCharm, and Neovim.
- **Workspace & Environment Scaffolder**: 8 starter blueprints (`MCP & Agent Workspace`, `Secret-Safe Env & .gitignore`, `AI Markdown Docs + Auto-Index`, `Python / AI Environment`, `Rust Project`, `Node / TypeScript App`, `Local AI / ComfyUI Asset Studio`, `Git Init`).

### Cache Management & Platform Parity
- **Opt-In Tree Snapshot Cache Manager (`File → Cache Manager…`)**: Strictly OFF by default, location confirmation & custom folder picker, individual `.vexplcache` snapshot management & Clear All, live-disk precedence, and `Cache On Exit` prompt with `Remember my choice`.
- **Optional RustyFiles Integration**: Standalone by default; unlocks Read-Only Live Dual-Pane & Open Tabs (`rustyfiles --state` + session fallback), Two-Way Live Sync (`VEXPL ↔ RustyFiles`, never overwriting saved truth root), Accent Theme Matching, DirectLook, `rustyfiles convert`, Inalterm, HyperDownload, HyperTask, Ferry peers, and Dock/context-menu registration when RustyFiles is installed.
- **Split Windows & Linux Workspace (`voxel-windows` + `voxel-linux`)**: Native dark window chrome, matched centering & sizing (`1600×900` Windows / `1596×890` Linux via WSLg X11 with `WINIT_X11_SCALE_FACTOR=1`).
