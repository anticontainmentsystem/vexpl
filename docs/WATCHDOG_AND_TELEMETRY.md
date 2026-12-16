# VEXPL Live Telemetry Terminal, Multi-Agent Visualization & Root-Up Watchdog Manager

VEXPL turns filesystem activity and AI agent execution into an observable, ground-truth 3D cockpit across both **Windows** and **Linux**.

---

## 1. VEXPL-Owned Live Telemetry Terminal (`■ Log`)

Rather than trusting AI agents to self-report every edit, VEXPL directly observes native OS kernel events (`ReadDirectoryChangesW` on Windows / `inotify` on Linux) — including **`CREATE`**, **`WRITE`**, **`DELETE`**, **`RENAME`**, and **`PERM`** (metadata/permission/attribute changes) — and merges them with live events from the Agent Onboarding Bridge:

- Live session counters in the header: `+created ~written -deleted P:perms ⚠:alerts`.
- Instant filters: `All` | `Agents` | `Disk` | `Writes` | `Deletes` | `Perms` | `Alerts`, plus `Pause/Resume` and `Clear`.
- Every line includes **`Go`** (glide the 3D camera straight to the folder voxel) and **`Edit`** (open the file inline or in the Split Markdown Editor).

---

## 2. Multi-Agent Identity, Comet-Tail Pipes, 3D Callouts & Minimap Radar

- **Multi-Agent Differentiation**: Each registered agent gets a deterministic high-contrast identity color and 2-letter callsign (e.g., `[AG]` Violet, `[CC]` Cyan, `[CX]` Mint, `[GM]` Amber, `[CR]` Sky).
- **Full-Path Comet-Tail Pipes**: Events fire staggered 3-orb glowing comet trains along every visible 90° pipe segment (`READ` flows outward toward the viewer; `CREATE`/`WRITE`/`AGENT` flows inward toward the touched voxel).
- **Floating 3D Voxel Callouts & Off-Screen Edge Radar**: On-screen voxels display crisp sharp-cornered activity tags directly above them (stacking cleanly when multiple agents touch the same folder); off-screen activity displays clickable edge jump pills (`⚡ [AG] WRITE ui.rs →`) and pulses the Pan Minimap with radar squares + agent callsign badges.
- **Optional `⌖ Follow AI` & `↻ Auto-Face`** (OFF by default):
  - **`⌖ Follow AI`**: Smoothly glides along the 90° pipes to whichever folder a connected AI agent is working in.
  - **`↻ Auto-Face`**: Turns the active voxel to the functionally relevant face (`CREATE` → Left, `WRITE`/`READ` → Right, `DELETE`/`PERM`/`RENAME` → Back).

---

## 3. Root-Up Watchdog Manager (`File → ⚙ Watchdog Manager…`)

Persisted in `<config_dir>/watchdog.conf` and governing everything from the active workspace root upward:

- **Sensitive File & Secret Watchdog**: Editable pattern list (`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `secrets.json`, `credentials.json`, `.mcp.json`, `.git/config`, `id_rsa`, `id_ed25519` — excludes `.env.example`).
- **Permission & Metadata Change Watchdog (`PERM`)**: Alerts on permission/attribute modifications.
- **Multi-Agent Write Collision Guard (`COLLISION`)**: Alerts immediately when two different agents write to the same file within the configurable window (default `6s`).
- **Runaway Loop / Write Hotspot Detector (`HOTSPOT`)**: Flags any folder exceeding the configurable write rate (default `15 writes / 5s`).
- **Protected Folders & Muted Folders**: 1-click **`+ Protect Focused Voxel`** to alert on any write/delete inside critical folders, plus muted folder rules (`target`, `node_modules`, `__pycache__`, `.venv`).
- **Live Alerts Inbox**: View all fired alerts, **`Go`** directly to the affected voxel, **`✓ Ack All`**, or **`Clear Alerts`**.
