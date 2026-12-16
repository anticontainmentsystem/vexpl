# VEXPL Live Telemetry Terminal, Multi-Agent Visualization & Root-Up Watchdog Manager

VEXPL turns filesystem activity and AI agent execution into an observable, ground-truth 3D cockpit across both **Windows** and **Linux**.

---

## 1. VEXPL-Owned Live Telemetry Console (`Alt+L`)

Rather than trusting AI agents to self-report every edit, VEXPL directly observes native OS kernel events (`ReadDirectoryChangesW` on Windows / `inotify` on Linux) — including **`CREATE`**, **`WRITE`**, **`DELETE`**, **`RENAME`**, and **`PERM`** (metadata/permission/attribute changes) — and merges them with live events from the Agent Onboarding Bridge:

- Live session counters in the header: `+created ~written -deleted P:perms ⚠:alerts`.
- Instant filters: `All` | `Agents` | `Disk` | `Writes` | `Deletes` | `Perms` | `Alerts`, plus `Pause/Resume` and `Clear`.
- Every line includes **`Go`** (glide the 3D camera straight to the folder voxel) and **`Edit`** (open the file directly in the full Live IDE window or Split Markdown Editor).

---

## 2. Multi-Agent Identity, Comet-Tail Pipes, 3D Callouts & Minimap Radar

- **Neutral Multi-Agent Differentiation**: Every major agentic IDE, CLI harness, framework, and local runtime gets its own authentic brand color and 3-letter callsign — including `[AGY]` Antigravity, `[CLD]` Claude Code, `[CDX]` Codex, `[GPT]` ChatGPT/OpenAI, `[GEM]` Gemini, `[CSR]` Cursor, `[WND]` Windsurf, `[OPC]` OpenCode, `[GSE]` Goose, `[OCW]` OpenClaw, `[AID]` Aider, `[CLN]` Cline, `[ROO]` Roo Code, `[COP]` Copilot, `[ZED]` Zed, `[OLM]` Ollama, `[LMS]` LM Studio, `[LCH]` LangGraph, `[CRW]` CrewAI, `[AGN]` AutoGen, and `[N8N]` n8n — plus a deterministic 3-letter callsign + vivid color for any future harness.
- **Full-Path Comet-Tail Pipes**: Events fire staggered 3-orb glowing comet trains along every visible 90° pipe segment (`READ` flows outward toward the viewer; `CREATE`/`WRITE`/`AGENT` flows inward toward the touched voxel).
- **Glowing 3D Side Panels & Exact Active File Highlights**: Whichever functional voxel face is being used (`Right` for Edit/Read, `Left` for Create, `Back` for Delete/Perm/Rename) visibly lights up in the agent/action color, and the **exact touched file** illuminates in a glowing banner/row directly on the 3D voxel texture itself (with folder names displayed on all 6 faces).
- **Floating 3D Voxel Callouts, Off-Screen Edge Radar & Out-of-Root AI Radar**: On-screen voxels display crisp sharp-cornered activity tags directly above them (stacking cleanly when multiple agents touch the same folder); off-screen activity displays clickable edge jump pills (`⚡ [CLD] WRITE mod.rs →`) and pulses the Pan Minimap with radar squares + agent callsign badges; activity outside your open root pops up a clickable **`(outside root) · Open →`** radar pill.
- **Multi-Hop `⌖ Follow AI` (`Alt+F`) & `↻ Auto-Turn Face` (`Alt+T`)** (toggled in the Right Panel **`⚙ LIVE CONTROLS`** widget or `View` menu, persisted in `vexpl.conf`):
  - **`⌖ Follow AI`**: Smoothly rides the 90° pipes hop-by-hop up into nested subfolders and down/across branches for both connected AI agents and native OS disk edits (never hijacking while you drag/pan, and never snapping back to root on hidden/skipped folders).
  - **`↻ Auto-Turn Face`**: Turns the active voxel after arrival to the functionally relevant face (`CREATE` → Left, `WRITE`/`READ` → Right, `DELETE`/`PERM`/`RENAME` → Back).

---

## 3. Root-Up Watchdog Manager (`Ctrl+Shift+W` / `File → ⚙ Watchdog Manager…`)

Persisted in `<config_dir>/watchdog.conf` and governing everything from the active workspace root upward:

- **Sensitive File & Secret Watchdog**: Editable pattern list (`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `secrets.json`, `credentials.json`, `.mcp.json`, `.git/config`, `id_rsa`, `id_ed25519` — excludes `.env.example`).
- **Permission & Metadata Change Watchdog (`PERM`)**: Alerts on permission/attribute modifications.
- **Multi-Agent Write Collision Guard (`COLLISION`)**: Alerts immediately when two different agents write to the same file within the configurable window (default `6s`).
- **Runaway Loop / Write Hotspot Detector (`HOTSPOT`)**: Flags any folder exceeding the configurable write rate (default `15 writes / 5s`).
- **Protected Folders & Muted Folders**: 1-click **`+ Protect Focused Voxel`** to alert on any write/delete inside critical folders, plus muted folder rules (`target`, `node_modules`, `__pycache__`, `.venv`).
- **Live Alerts Inbox**: View all fired alerts, **`Go`** directly to the affected voxel, **`✓ Ack All`**, or **`Clear Alerts`**.
