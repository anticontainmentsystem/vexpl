# AI Agent Onboarding Bridge

VEXPL runs a local loopback HTTP/JSON server so AI coding agents, IDEs, or scripts can register themselves and send file activity events.

## Address & Ports

- Default bind address: `http://127.0.0.1:47821` (loopback only, not exposed to the network).
- If multiple VEXPL instances run at once, additional instances bind to the next free port in `47822..47831`. The active port is shown in the `⚡ AI & MCP` tab (`Ctrl+Shift+A`).

## Two Onboarding Paths (`⚡ AI & MCP`)

Onboarding can be scoped to either the Workspace Root or the Focused Voxel:

- **Side 1 · Agent Self-Onboarding (Any Harness)**: Works with OpenCode, Goose, OpenClaw, Codex, Claude Code, Antigravity, Cursor, and other agents that can read instructions or call localhost HTTP.
  - `Copy Onboarding Prompt` — copies a prompt to paste into an agent chat.
  - `+ Add to AGENTS.md` / `Remove AGENTS.md Block` — inserts or removes a `<!-- VEXPL-ONBOARDING-START -->` section without modifying the rest of the file.
  - `+ VEXPL_CONNECT.md` — writes a standalone connection guide into the selected folder.
- **Side 2 · Automatic Harness Hooks**:
  - Event filters for `Reads`, `Writes/Creates/Deletes`, and `Shell Paths`.
  - **Notifier Script** (`<config_dir>/hooks/vexpl-notify.ps1` on Windows / `vexpl-notify.sh` on Linux) — works as a CLI command (`vexpl-notify <agent> <action> <path>`) or as a JSON stdin hook.
  - **Hook Install / Remove** for Antigravity (`.agents/hooks.json`), Claude Code (`.claude/settings.json`), and Cursor (`.cursor/hooks.json`), preserving existing user settings.

---

## HTTP/JSON Endpoints

### `GET /health`
Checks that the bridge is running and lists available endpoints.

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
Returns the current OS, workspace root, focused folder path, and registered agent count.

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
Registers an agent in `⚡ AI & MCP` and saves it to `<config_dir>/registered-agents.tsv`.

```json
{
  "id": "claude-code",
  "name": "Claude Code",
  "kind": "coding-agent",
  "command": "claude",
  "description": "Anthropic coding CLI"
}
```

- `name` (or `id`) is required.
- `command` is optional; when provided, a `Launch` button appears for the focused folder.

### `POST /event`
Sends a file or folder activity event to animate along the pipes and highlight the affected folder face.

```json
{
  "agent": "Claude Code",
  "action": "edit",
  "path": "<absolute-file-or-folder-path>"
}
```

Supported `action` values: `create` (`created`/`add`/`new`), `edit` (`modify`/`modified`/`edited`/`write`), `read` (`reading`/`inspect`/`scan`/`view`), `delete` (`remove`/`removed`/`rm`), `rename` (`renamed`/`move`/`mv`), `perm` (`permission`/`chmod`/`attrib`/`metadata`), and `agent`.

### `POST /focus`
Moves the 3D camera to the specified folder inside the loaded workspace tree.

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

## Examples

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

## File Fallback (No HTTP)

Sandboxed agents without loopback HTTP access can append one JSON object per line to `<config_dir>/agent-events.jsonl`:

```json
{"agent":"my-agent","action":"edit","path":"/absolute/path/to/file"}
```

VEXPL polls this file every 180 ms and processes events through the same pipeline as HTTP events.
