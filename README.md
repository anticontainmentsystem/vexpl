<p align="center">
  <img src="assets/brand/vexpl-banner.png" alt="VEXPL — 3D Voxel-Based File Explorer" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/anticontainmentsystem/vexpl/releases"><img src="https://img.shields.io/github/v/release/anticontainmentsystem/vexpl?include_prereleases&style=flat-square&color=7fe3b5&label=Release" alt="Release" /></a>
  <a href="https://github.com/anticontainmentsystem/vexpl/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/anticontainmentsystem/vexpl/ci.yml?branch=main&style=flat-square&label=CI%20(Win%20%2B%20Linux)" alt="CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-7dd3fc?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20Linux%20(WSLg)-c084fc?style=flat-square" alt="Platforms" />
  <img src="https://img.shields.io/badge/Built%20With-Rust%20%2B%20Bevy%20%2B%20egui-fbbf24?style=flat-square" alt="Built with Rust" />
</p>

# VEXPL — 3D Voxel File Explorer & Live AI/Agent Visual Cockpit

> **Status: Public Beta (`v0.4.0-beta`)**
> VEXPL is now in **Public Beta** for **Windows** and **Linux** with packaged installers (Windows NSIS Setup `.exe` + portable `.zip`, Linux `.deb` + `.AppImage`), automated cross-OS CI, end-to-end verified MCP mounts, a syntax-highlighted multi-tab Live Agent IDE, 1-step settings rollback, and emergency startup recovery.

**VEXPL** is a native Rust 3D spatial workspace, file explorer, and **live AI/Agent visual cockpit** built with Bevy and egui for **Windows** and **Linux**. Every folder (and compressed archive) is rendered as a 6-sided interactive voxel connected by translucent, refractive 90° optical pipes—and when files change on disk or AI agents edit code, glowing HDR comet-tail orbs streak directly through the pipes, illuminate the touched voxel side panel, and highlight the exact file on the 3D cube in real time.

---

## 6-Sided Voxel Grammar

| Face | Role |
| :--- | :--- |
| **Front (`+Z`)** | Folder contents & 10-category file breakdown (click to spin Front ↔ Back) |
| **Back (`-Z`)** | Folder size, timestamps, heaviest type, rename, copy/cut, properties & delete (with confirmation) |
| **Left (`-X`)** | Create new sibling/child folders, starter files, paste folders, and **1-click Secret-Safe Env, MCP & Workspace Scaffolder** (+ previous A–Z sibling along left pipe) |
| **Right (`+X`)** | Open, inline-edit, preview, inspect **GGUF / Safetensors AI model headers**, run **MCP `tools/*`**, and manage files (+ next A–Z sibling along right pipe) |
| **Top (`+Y`)** | Multi-level subtree hierarchy map & child folders rising along the green 90° pipe |
| **Bottom (`-Y`)** | Parent ancestry chain, `% of parent` / `% of root` storage gauges, live watch & anchor tools (plus the violet **`PARENT ABOVE ROOT`** stub beneath your workspace root) |

---

## Key Features

### Live AI/Agent Visual Cockpit & Watchdog
- **Live 3D Multi-Hop Pipe Activity, Glowing Side Panels & Active File Highlights**: Directly observes native OS kernel events (`CREATE`, `WRITE`, `DELETE`, `RENAME`, `PERM`) alongside the loopback Agent Bridge—streaming directional 3-orb comet trains through the 90° translucent pipes, lighting up whichever voxel side panel is being used, highlighting the exact touched file on the 3D cube (with folder names on all 6 faces), floating 3D callouts, off-screen & **Out-of-Root AI Radar pills**, Pan Minimap radar, docked **Live Telemetry Console (`Alt+L`)**, and persisted **`⌖ Follow AI` (`Alt+F`)** + **`↻ Auto-Turn Face` (`Alt+T`)** modes.
- **Neutral Multi-Agent Identity**: Equal first-class 3-letter callsigns & brand colors for 21+ agentic IDEs, CLI harnesses, frameworks, and runtimes (`[AGY]` Antigravity, `[CLD]` Claude Code, `[CDX]` Codex, `[GPT]` ChatGPT/OpenAI, `[GEM]` Gemini, `[CSR]` Cursor, `[WND]` Windsurf, `[OPC]` OpenCode, `[GSE]` Goose, `[OCW]` OpenClaw, `[AID]` Aider, `[CLN]` Cline, `[ROO]` Roo Code, `[COP]` Copilot, `[ZED]` Zed, `[OLM]` Ollama, `[LMS]` LM Studio, `[LCH]` LangGraph, `[CRW]` CrewAI, `[AGN]` AutoGen, `[N8N]` n8n) plus automatic deterministic 3-letter callsigns for any future harness.
- **2-Side Universal AI Agent Onboarding (`Ctrl+Shift+A` / `http://127.0.0.1:47821`)**: **Side 1 (Agent Self-Onboarding)** works with *any* harness via `+ Add to AGENTS.md`, `Copy Onboarding Prompt`, or `+ VEXPL_CONNECT.md`; **Side 2 (Automatic Harness Hooks)** installs deterministic `vexpl-notify.ps1`/`.sh` hooks + 1-click templates.
- **Next-Level Live Agent IDE (`⤢ IDE`)**: Tracks agent-touched files (`⚡ AGENT FILES`), auto-loads & live-reloads saves without clobbering manual edits, **automatically scrolls to the exact edited lines** (`↓ L{line}`), renders **live syntax highlighting** (Rust, Python, JS/TS, JSON, TOML/YAML/CONF, Markdown, Shell/PowerShell), **multi-file open tabs**, **gutter `+`/`~` diff markers** right inside the Code view, unified **`⇄ Live Diff`**, and side-by-side **`⫼ Split`** diff.
- **Root-Up Watchdog Manager (`Ctrl+Shift+W`)**: Sensitive file patterns (`.env`, `*.pem`, `*.key`, `.mcp.json`, `.git/config`, SSH keys), permission/metadata alerts (`PERM`), **multi-agent write collision detection (`COLLISION`)**, **runaway loop/hotspot detection (`HOTSPOT`)**, 1-click **Protected Folders**, muted folders, and live Alerts Inbox.

### MCP Mounts, Markdown Studio & Encrypted Secrets Vault
- **End-to-End Verified Native MCP Mounting (Windows & Linux)**:
  - **Windows (`Xopoko/mcpmount` + WinFsp 2.x)**: Mount remote HTTP or local `stdio://` MCP servers directly as Windows drive letters (`M:\`) or NTFS folders with native `tools\*.exe`, `resources\`, and `skills\`.
  - **Linux (`openai/mcpfs` FUSE 3 & `virtio-fs`)**: Mount remote HTTP or local `stdio://` MCP servers via `mcpfs-fusefs` / `mcpfs-virtiofs` (auto-discovered in `PATH`, `~/.local/bin`, and `~/.cargo/bin`), plus `fuse-overlayfs`, `bindfs`, `virtio-fs`, and symlink collections.
- **Dedicated AI Markdown Studio (`Ctrl+Shift+D`)**: Workspace-wide scanner prioritizing AI instruction files (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `.cursorrules`, `prompts/*.md`) alongside `README.md` & `docs/*.md`, with Split/Edit/Preview editor.
- **Dedicated Encrypted Secrets Vault (`Ctrl+Alt+V`)**: Encrypted at rest with **Windows DPAPI (`CurrentUser`)** on Windows and **OpenSSL `AES-256-CBC` + `PBKDF2` (`0600`)** on Linux—masked display, `.gitignore` leak audit & 1-click shield, `.env` import/export, and safe `.env.example` generation.

### Tidy UX, Safety, Settings Rollback & Emergency Recovery
- **Above-Root Parent Stub (`↓`) & Scan Cancel (`✕ Stop`)**: Step up above your workspace root via the labeled violet stub beneath Root (with Drive-Root safety confirmation on `C:\`, `/`, `/mnt/c`, etc.), cancel any active scan in 1 click, and rely on a 25,000-folder huge-drive safety cap.
- **Full Settings Persistence, 1-Step Rollback & Vault-Safe Factory Reset**:
  - Restores your exact layout, widths, widget order, filters, and toggles across restarts (`vexpl.conf`).
  - **1-Step "Last Good Settings" Rollback** (`vexpl.conf.prev` · `Ctrl+Alt+Shift+Z`): Strictly single-slot history overwritten only when settings change—revert live in 1 click without restarting.
  - **Vault-Safe Factory Reset** (`Ctrl+Alt+Shift+Backspace`) & **Emergency Startup Recovery** (automatic crash sentinel + `--safe-mode`, `--revert-settings`, and `--factory-reset` CLI flags; Encrypted Secrets Vault stays protected by default).
- **Opt-In Tree Snapshot Cache (`Ctrl+Alt+S`)**: Strictly **OFF by default**, user-chosen cache folder, per-snapshot delete & Clear All, live-disk precedence, and configurable `Cache On Exit` policy.
- **64 Rebindable Hotkeys (`Ctrl+K`), In-App Help (`F1`), Compressed Archives as Voxels, 5-Tier Classifier, Pure-Rust GGUF/Safetensors Header Inspector, Git Telemetry & Optional [RustyFiles](https://github.com/gelenmedya/rustyfiles) Integration**.

---

## Install & Run

### Pre-Built Packages (Recommended)
Download from **[GitHub Releases](https://github.com/anticontainmentsystem/vexpl/releases)**:
- **Windows**: `VEXPL-<version>-Windows-x64-Setup.exe` (per-user installer, includes Safe Mode Recovery shortcut) or `VEXPL-<version>-Windows-x64-Portable.zip`
- **Linux**: `vexpl_<version>_amd64.deb` (`sudo apt install ./vexpl_*.deb`) or portable `VEXPL-<version>-x86_64.AppImage`

### Build From Source
```bash
# Windows
cargo run --release -p voxel-windows

# Linux / WSLg
cargo run --release -p voxel-linux

# Run cross-OS test suite (Vault DPAPI/OpenSSL, Watchdog, Settings Rollback & Reset, Callsigns)
cargo test -p voxel-core
```

---

## Documentation & Guides

| Guide | Covers |
| :--- | :--- |
| [docs/GETTING_STARTED.md](docs/GETTING_STARTED.md) | Installation (Windows & Linux), first launch, 6-sided navigation, pipes & live AI workflow |
| [docs/SETTINGS_AND_RECOVERY.md](docs/SETTINGS_AND_RECOVERY.md) | Full settings save (`vexpl.conf`), 1-step rollback (`vexpl.conf.prev`), Vault-safe Factory Reset & `--safe-mode` |
| [docs/WATCHDOG_AND_TELEMETRY.md](docs/WATCHDOG_AND_TELEMETRY.md) | Live Telemetry Console, Multi-Agent Comet Pipes, 3D Callouts, Follow-AI & Root-Up Watchdog |
| [docs/AGENT_BRIDGE.md](docs/AGENT_BRIDGE.md) | 2-Side Universal AI Onboarding HTTP/JSON Bridge (`127.0.0.1:47821`), endpoints & hooks |
| [docs/MCP_MOUNTS.md](docs/MCP_MOUNTS.md) | Verified native MCP mounting on Windows (`mcpmount` + WinFsp 2.x) and Linux (`openai/mcpfs` FUSE 3 / `virtio-fs`) |
| [docs/SECRETS_VAULT.md](docs/SECRETS_VAULT.md) | Encrypted Secrets Vault (DPAPI / OpenSSL AES-256), `.gitignore` leak guard & `.env` sync |
| [docs/CACHE_MANAGER.md](docs/CACHE_MANAGER.md) | Opt-in Tree Snapshot Cache (OFF by default), location picker & Cache On Exit policy |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Workspace structure, modular `src/ui/` design, scanner/watcher & rendering pipeline |
| [CHANGELOG.md](CHANGELOG.md) | Version history across Windows & Linux |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Design principles, dev setup & PR checklist |
| [SECURITY.md](SECURITY.md) | Security architecture & vulnerability reporting |

---

## License

[MIT](LICENSE)
