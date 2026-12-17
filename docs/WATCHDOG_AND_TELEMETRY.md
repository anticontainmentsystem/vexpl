# Telemetry Console, Multi-Agent Visualization & Watchdog Manager

VEXPL displays filesystem activity and AI agent events in 3D on Windows and Linux.

---

## 1. Telemetry Console (`Alt+L`)

VEXPL listens to OS filesystem events (`ReadDirectoryChangesW` on Windows, `inotify` on Linux) — `CREATE`, `WRITE`, `DELETE`, `RENAME`, and `PERM` (metadata/permission/attribute changes) — and merges them with events from the Agent Bridge:

- Header counters: `+created ~written -deleted ?searches P:perms ⚠:alerts`.
- Filters: `All` | `Agents` | `Disk` | `Writes` | `Deletes` | `Perms` | `Alerts` | `Searches`, plus `Pause/Resume` and `Clear`.
- Each entry has `Go` (move the 3D camera to the folder) and `Edit` (open the file in the editor or Markdown split editor).

---

## 2. Multi-Agent Identity, Pipe Animation, Callouts & Minimap

- **Multi-Agent Callsigns**: Assigns distinct colors and 3-letter callsigns to common IDEs, CLI harnesses, frameworks, and runtimes (`[AGY]` Antigravity, `[CLD]` Claude Code, `[CDX]` Codex, `[FRH]` Freehand, `[GPT]` ChatGPT/OpenAI, `[GEM]` Gemini, `[CSR]` Cursor, `[WND]` Windsurf, `[OPC]` OpenCode, `[GSE]` Goose, `[OCW]` OpenClaw, `[AID]` Aider, `[CLN]` Cline, `[ROO]` Roo Code, `[COP]` Copilot, `[ZED]` Zed, `[OLM]` Ollama, `[LMS]` LM Studio, `[LCH]` LangGraph, `[CRW]` CrewAI, `[AGN]` AutoGen, `[N8N]` n8n), plus a deterministic 3-letter callsign and color for any other agent name.
- **Pipe Animation**: Events send 3-orb pulses along visible 90° pipes (`READ` flows toward the viewer; `CREATE`/`WRITE`/`AGENT` flows toward the affected folder).
- **Voxel Face & File Highlights**: The relevant face lights up in the agent or action color (`Right` for Edit/Read, `Left` for Create, `Back` for Delete/Perm/Rename), and the touched filename is highlighted on the 3D voxel texture (folder names are shown on all 6 faces).
- **3D Callouts, Off-Screen Indicators & Outside-Root Notice**: Visible voxels show activity labels above them; off-screen events show clickable edge buttons and pulse the Pan Minimap with colored activity dots (hovering any minimap node shows full folder name, size, file count, and active agent callsigns); events outside the open workspace root show a clickable `(outside root) · Open →` button.
- **`Follow AI` (`Alt+F`), `Follow AI Searches` (`Alt+S`), & `Auto-Turn Face` (`Alt+T`)** (toggled in Right Panel `LIVE CONTROLS` or the `View` menu, persisted in `vexpl.conf`):
  - `Follow AI`: Moves along pipes hop-by-hop into subfolders and across branches for agent edits, creates, deletes, reads, and disk edits (pauses while dragging/panning, ignores `.git`/lock file noise, gives manual clicks a brief grace window, and does not snap back to root on hidden or skipped folders).
  - `Follow AI Searches`: Separate toggle (off by default) for high-frequency agent search events. When off, agent searches still illuminate matching voxels, pulse pipes, show callouts, and appear in Recent Agent Searches without moving the camera.
  - `Auto-Turn Face`: Rotates the active voxel on arrival to the relevant face (`CREATE` → Left, `WRITE`/`READ` → Right, `DELETE`/`PERM`/`RENAME` → Back).

---

## 3. Watchdog Manager (`Ctrl+Shift+W` / `View → Watchdog Manager…`)

Watchdog Manager has two tabs:

### Machine Watchdogs (Live)
Shows every active watchdog and background monitor running on your machine and what it is doing right now:
- **Built-In VEXPL Watchdogs**:
  - **OS Kernel File Watcher** (`ReadDirectoryChangesW` on Windows / `inotify` on Linux) — live active/paused state, watched root path, folder/file count, scan speed, and disk sync counter.
  - **Workspace Security Watchdog** — live `events_inspected` counter, last checked event, active write-hotspot folders, and alert count.
  - **AI Agent Bridge & LAN Monitor** — loopback port, machine name, connected agent count, `/onboarding` URL, and opt-in LAN Bridge status.
- **Detected Machine Watchdogs & Monitors** (parallelized non-blocking background scan with `Auto (5s)` live refresh toggle, filterable by `All` / `VEXPL` / `Hooks` / `Watchers & Mounts` / `AI Agents` / `Ports` / `System`):
  - Active VEXPL bridge instances across ports `47821..47831`
  - Installed hook watchdogs on disk (`vexpl-notify.ps1`/`.sh`, workspace and user `.agents/hooks.json`, `.claude/settings.json`, `.cursor/hooks.json`, `~/.codex/hooks.json`)
  - Running virtual/MCP mount daemons (`mcpmount`, `mcpfs`, `fuse-overlayfs`, `bindfs`, `winfsp`)
  - Running dev/sync file watchers (`git-fsmonitor`, `watchman`, `watchexec`, `cargo-watch`, `nodemon`, `chokidar`, `vite`, `webpack`, `syncthing`, `rclone`)
  - Running AI harnesses/runtimes (`codex`, `claude`, `freehand`, `antigravity`, `cursor`, `windsurf`, `opencode`, `goose`, `ollama`, `lmstudio`)
  - Active local TCP listeners (`Ports`: VEXPL LAN bridge `47835`/`47836`, Ollama `11434`, LM Studio `1234`, local dev/MCP servers `3000`/`5173`/`8000`/`8080`/`8787`)
  - OS file indexers, real-time scanners, and cloud sync watchers (`SearchIndexer`, `MsMpEng`, `auditd`, `tracker-miner`, `baloo_file`, cloud sync clients), plus Linux `inotify` `max_user_watches` limit.
  - Click `Edit Config` on detected hook/bridge cards to open the config file directly in VEXPL's Code Editor, or `Details` to inspect its command line, config path, or watched folder and `Copy Details` to clipboard.

### Workspace Rules & Alerts
Stored in `<config_dir>/watchdog.conf` and applied across your entire workspace from the open root folder through every subfolder:

- **Sensitive File Patterns**: Editable list (`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `secrets.json`, `credentials.json`, `.mcp.json`, `.git/config`, `id_rsa`, `id_ed25519`; excludes `.env.example`).
- **Permission & Metadata Changes (`PERM`)**: Alerts on permission or attribute modifications.
- **Multi-Agent Write Collisions (`COLLISION`)**: Alerts when two different agents write to the same file within a configurable window (default `6s`).
- **Write Hotspot Detector (`HOTSPOT`)**: Flags folders exceeding a configurable write rate (default `15 writes / 5s`).
- **Protected & Muted Folders**: `+ Protect Focused Voxel` alerts on any write or delete inside selected folders; muted folder rules suppress noise from directories like `target`, `node_modules`, `__pycache__`, and `.venv`.
- **Alerts Inbox**: View fired alerts, click `Go` to jump to the folder, `Ack All`, or `Clear Alerts`.
