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

- **Multi-Agent Callsigns**: Assigns distinct colors and 3-letter callsigns to common IDEs, CLI harnesses, frameworks, and runtimes (`[AGY]` Antigravity, `[CLD]` Claude Code, `[CDX]` Codex, `[GPT]` ChatGPT/OpenAI, `[GEM]` Gemini, `[CSR]` Cursor, `[WND]` Windsurf, `[OPC]` OpenCode, `[GSE]` Goose, `[OCW]` OpenClaw, `[AID]` Aider, `[CLN]` Cline, `[ROO]` Roo Code, `[COP]` Copilot, `[ZED]` Zed, `[OLM]` Ollama, `[LMS]` LM Studio, `[LCH]` LangGraph, `[CRW]` CrewAI, `[AGN]` AutoGen, `[N8N]` n8n), plus a deterministic 3-letter callsign and color for any other agent name.
- **Pipe Animation**: Events send 3-orb pulses along visible 90° pipes (`READ` flows toward the viewer; `CREATE`/`WRITE`/`AGENT` flows toward the affected folder).
- **Voxel Face & File Highlights**: The relevant face lights up in the agent or action color (`Right` for Edit/Read, `Left` for Create, `Back` for Delete/Perm/Rename), and the touched filename is highlighted on the 3D voxel texture (folder names are shown on all 6 faces).
- **3D Callouts, Off-Screen Indicators & Outside-Root Notice**: Visible voxels show activity labels above them; off-screen events show clickable edge buttons and pulse the Pan Minimap with colored activity dots (hovering any minimap node shows full folder name, size, file count, and active agent callsigns); events outside the open workspace root show a clickable `(outside root) · Open →` button.
- **`Follow AI` (`Alt+F`), `Follow AI Searches` (`Alt+S`), & `Auto-Turn Face` (`Alt+T`)** (toggled in Right Panel `LIVE CONTROLS` or the `View` menu, persisted in `vexpl.conf`):
  - `Follow AI`: Moves along pipes hop-by-hop into subfolders and across branches for agent edits, creates, deletes, reads, and disk edits (pauses while dragging/panning, and does not snap back to root on hidden or skipped folders).
  - `Follow AI Searches`: Separate toggle (off by default) for high-frequency agent search events. When off, agent searches still illuminate matching voxels, pulse pipes, show callouts, and appear in Recent Agent Searches without moving the camera.
  - `Auto-Turn Face`: Rotates the active voxel on arrival to the relevant face (`CREATE` → Left, `WRITE`/`READ` → Right, `DELETE`/`PERM`/`RENAME` → Back).

---

## 3. Watchdog Manager (`Ctrl+Shift+W` / `File → Watchdog Manager…`)

Stored in `<config_dir>/watchdog.conf` and applied from the active workspace root downward:

- **Sensitive File Patterns**: Editable list (`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `secrets.json`, `credentials.json`, `.mcp.json`, `.git/config`, `id_rsa`, `id_ed25519`; excludes `.env.example`).
- **Permission & Metadata Changes (`PERM`)**: Alerts on permission or attribute modifications.
- **Multi-Agent Write Collisions (`COLLISION`)**: Alerts when two different agents write to the same file within a configurable window (default `6s`).
- **Write Hotspot Detector (`HOTSPOT`)**: Flags folders exceeding a configurable write rate (default `15 writes / 5s`).
- **Protected & Muted Folders**: `+ Protect Focused Voxel` alerts on any write or delete inside selected folders; muted folder rules suppress noise from directories like `target`, `node_modules`, `__pycache__`, and `.venv`.
- **Alerts Inbox**: View fired alerts, click `Go` to jump to the folder, `Ack All`, or `Clear Alerts`.
