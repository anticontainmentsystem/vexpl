# VEXPL Self-Service AI Agent Onboarding Bridge

Rather than passively guessing AI tools from `PATH`, VEXPL exposes a zero-dependency local loopback HTTP/JSON bridge so **any AI coding agent, IDE, or local script can onboard and register itself directly with VEXPL**.

## Address & Discovery

- Default bind address: `http://127.0.0.1:47821` (loopback only — never exposed to the LAN).
- If multiple VEXPL instances run side-by-side (e.g., Windows + Linux WSLg), additional instances automatically bind to the next available port in `47822..47831`. The active port is always displayed in the **`⚡ AI & MCP`** tab.
- Click **`▸ Copy Onboarding Prompt`** in VEXPL to copy a self-contained instruction block you can paste into any AI, or click **`+ VEXPL_CONNECT.md`** to drop an onboarding guide directly into the focused folder.

---

## HTTP/JSON Endpoints

### `GET /health`
Verifies the bridge is live and lists supported endpoints.

```json
{
  "app": "VEXPL",
  "bridge": "active",
  "port": 47821,
  "endpoints": [
    "GET /status",
    "POST /register",
    "POST /unregister",
    "POST /event",
    "POST /focus"
  ]
}
```

### `GET /status`
Returns the current OS, workspace root folder, currently focused 3D voxel path, and registered agent count so an AI knows what folder you are looking at right now.

```json
{
  "os": "Windows",
  "root_path": "<workspace-root>",
  "active_folder": "<focused-voxel-path>",
  "active_name": "<focused-folder-name>",
  "registered_agents": 1
}
```

### `POST /register`
Registers an AI agent or tool in VEXPL's **`⚡ AI & MCP`** panel and persists it cleanly in `<config_dir>/registered-agents.tsv`.

```json
{
  "id": "claude-code",
  "name": "Claude Code",
  "kind": "coding-agent",
  "command": "claude",
  "description": "Anthropic agentic coding CLI"
}
```

- `name` (or `id`) is required.
- `command` is optional; when provided, VEXPL enables a **`▸ Launch`** button scoped to whichever 3D voxel you focus.

### `POST /event`
Streams live visual activity into VEXPL's 3D scene — firing glowing HDR data orbs along the 90° translucent glass pipes and lighting up the touched voxel's edges.

```json
{
  "agent": "Claude Code",
  "action": "edit",
  "path": "<absolute-file-or-folder-path>"
}
```

Supported `action` values: `create`, `edit`, `remove`, `agent`.

### `POST /focus`
Glides VEXPL's 3D camera smoothly to the specified folder inside the loaded workspace tree.

```json
{
  "path": "<absolute-folder-path>"
}
```

### `POST /unregister`
Removes a registered agent by `id`.

```json
{
  "id": "claude-code"
}
```

---

## Quick Examples

### PowerShell (Windows)
```powershell
Invoke-RestMethod -Method Post -Uri 'http://127.0.0.1:47821/register' `
  -ContentType 'application/json' `
  -Body '{"id":"my-agent","name":"My Agent","kind":"coding-agent","command":"claude","description":"Workspace assistant"}'
```

### curl (Linux / macOS / Git Bash)
```bash
curl -s -X POST http://127.0.0.1:47821/event \
  -H 'Content-Type: application/json' \
  -d '{"agent":"My Agent","action":"edit","path":"/path/to/project/src/main.rs"}'
```

---

## File Fallback (No HTTP Required)

Sandboxed agents without loopback HTTP access can append one JSON line per event to `<config_dir>/agent-events.jsonl`:

```json
{"agent":"my-agent","action":"edit","path":"/absolute/path/to/file"}
```

VEXPL tails this file automatically every 180 ms and animates the matching voxel and pipes.
