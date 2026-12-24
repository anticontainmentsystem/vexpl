# AI Agent Onboarding Bridge

VEXPL runs a local loopback HTTP/JSON server so AI coding agents, IDEs, or scripts can register themselves and send file activity events.

## Address, Ports & Live Discovery (`bridge.json`)

- Default bind address: `http://127.0.0.1:47821` (loopback only, not exposed to the network). Cross-origin browser `Origin` headers and non-loopback `Host` headers are rejected with `403 Forbidden` to prevent browser CSRF and DNS-rebinding attacks.
- If port `47821` is already in use (for example, by another process or a second VEXPL window), VEXPL automatically binds the next free port in `47822..47831`. The active machine name and port are shown in the `AI & MCP` tab (`Ctrl+Shift+A`).
- On startup and whenever the active workspace changes, VEXPL writes `<config_dir>/bridge.json` (`%APPDATA%\VoxelExplorer\bridge.json` on Windows, `~/.config/voxel-explorer/bridge.json` on Linux) containing the machine hostname, OS, VEXPL version, executable path, live `port`/`base_url`, `onboarding_url`, hook script path, and open workspace root.
- Both `vexpl-notify.ps1` and `vexpl-notify.sh` read `bridge.json` automatically, so port fallbacks (`47821` → `47822..47831`) work without reinstalling hooks.

## Two Onboarding Steps (`AI & MCP`)

- **1 · Quick Connect (Any AI Chat)**: Works with Codex, Claude Code, Antigravity, FreeHand, OpenCode, Goose, OpenClaw, Cursor, and any agent that can read instructions or call localhost HTTP.
  - `Copy Onboarding Prompt` — ensures the hook script and `bridge.json` exist, then copies a full machine-detected prompt to the clipboard (target machine name, OS, VEXPL install path, open workspace root, `GET /onboarding` gate URL, `bridge.json` discovery path, and instructions to register and configure automatic hooks).
  - `Auto-discover in: [Root] [Focused Voxel]` — toggle `AGENTS.md` (inserts/removes a `<!-- VEXPL-ONBOARDING-START -->` block without modifying the rest of the file) or `VEXPL_CONNECT.md` with clear active status indicators.
  - `Advanced / Manual Setup` — collapsible drawer containing `Copy Gate URL` (`http://127.0.0.1:<port>/onboarding`) and manual agent registration.
- **2 · Automatic Hooks**:
  - Event filters for `Reads`, `Writes/Creates/Deletes`, and `Shell Paths` automatically rewrite the universal notifier script on toggle.
  - **Notifier Script** (`<config_dir>/hooks/vexpl-notify.ps1` on Windows / `vexpl-notify.sh` on Linux) — reads `bridge.json` for the live port, works as a CLI command (`vexpl-notify <agent> <action> <path>`) or as a JSON stdin hook, and natively parses `apply_patch` diffs (`Update`/`Add`/`Delete`/`Move`) and common shell read/search/delete commands.
  - **Detected Harness Hooks** — detects and manages Codex (`~/.codex/hooks.json`), Antigravity (`.agents/hooks.json`), Claude Code (`.claude/settings.json`), and Cursor (`.cursor/hooks.json`), preserving existing user settings and offering direct `Edit` access in VEXPL's editor.
  - **Opt-In Authenticated LAN Bridge (Multi-Machine)** — disabled by default (`127.0.0.1` loopback only). When enabled in `AI & MCP`, starts a separate listener on `0.0.0.0:47835..47845` that requires `Authorization: Bearer <token>` on every request (returning `401 Unauthorized` without a valid token), with `Copy Remote Prompt`, `Copy Token`, and `Rotate Token` controls.
- **Universal `▸ Launch` Buttons**: Connected Agents and `LAUNCH IN THIS VOXEL` resolve installed IDEs, CLI harnesses (`FreeHand`, `OpenClaw`, `Codex`, `Claude Code`, etc.), and AI desktop apps (`LM Studio`, `Ollama`, `Claude Desktop`, `Jan`, `AnythingLLM`) to launch directly in the focused folder.

---

## HTTP/JSON Endpoints

### `GET /onboarding` & `GET /onboarding.json`
Live self-onboarding gate served directly by the running VEXPL instance. `GET /onboarding` returns a Markdown guide (and `GET /onboarding.json` returns structured JSON) with the detected machine name, OS, VEXPL version and executable path, active workspace root and focused folder, `bridge.json` path, hook script path, and full API reference.

### `GET /health`
Checks that the bridge is running and returns machine, version, OS, active port, onboarding URL, `bridge.json` path, and available endpoints.

```json
{
  "app": "VEXPL",
  "version": "0.9.10-beta.1",
  "machine": "<hostname>",
  "os": "Windows",
  "bridge": "active",
  "port": 47821,
  "base_url": "http://127.0.0.1:47821",
  "onboarding_url": "http://127.0.0.1:47821/onboarding",
  "bridge_file": "<config_dir>/bridge.json",
  "endpoints": [
    "GET /onboarding",
    "GET /onboarding.json",
    "GET /status",
    "GET /map",
    "GET /search",
    "POST /search",
    "POST /search/symbols",
    "POST /register",
    "POST /unregister",
    "POST /event",
    "POST /focus",
    "GET /widgets",
    "POST /widgets/register",
    "GET /widgets/<id>/state",
    "POST /widgets/<id>/state",
    "POST /widgets/<id>/overlay",
    "DELETE /widgets/<id>/overlay",
    "DELETE /widgets/<id>",
    "GET /v1/context",
    "GET /v1/events",
    "GET /v1/stream",
    "POST /v1/hooks/toast",
    "POST /v1/hooks/view",
    "POST /v1/hooks/backdrop",
    "POST /v1/hooks/voxel-badge",
    "DELETE /v1/hooks/voxel-badge/<id>"
  ]
}
```

### `GET /status`
Returns the detected machine name, OS, VEXPL version, executable path, config/hook/discovery paths, workspace root, focused folder path, registered agent count, and (when `Share w/ AI` is enabled) the user's active search query and top hits.

```json
{
  "os": "Windows",
  "root_path": "<workspace-root>",
  "active_folder": "<focused-voxel-path>",
  "active_name": "<focused-folder-name>",
  "registered_agents": 1,
  "active_search": "",
  "pinned_hits": []
}
```

### `GET /map`
Returns a compact JSON overview of the workspace or focused subtree (`?scope=focused&max=80`): folder counts, sizes, top categories, instruction docs (`AGENTS.md`, `CLAUDE.md`, `SKILL.md`, `README.md`), and Git dirty file count.

### `POST /search` & `GET /search`
Runs VEXPL's indexed search engine across names, file contents, symbols, `.zip` archives, or duplicates, returns compact JSON, and highlights matching voxels in 3D.

```json
{
  "agent": "Claude Code",
  "query": "factory_reset ext:rs",
  "mode": "content",
  "scope": "focused",
  "context_lines": 1,
  "max_results": 40
}
```

Modes: `all`, `names`, `content`, `symbols`, `archives`, `duplicates`. Optional booleans: `regex`, `case_sensitive`, `fuzzy`, `include_ignored`, `include_archives`.

### `POST /search/symbols`
Same parameters as `POST /search`, locked to `symbols` mode (functions, structs, enums, classes, traits, and Markdown `#` headings with exact 1-based line numbers).

### `POST /register`
Registers an agent in `AI & MCP` and saves it to `<config_dir>/registered-agents.tsv`. Note: sending your first `POST /event` or `POST /search` with a named `"agent"` also auto-registers the agent automatically.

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
Sends a file or folder activity event to animate along the pipes and highlight the affected folder face. If `"agent"` is a named agent not yet registered (e.g. `"Codex"`), VEXPL automatically registers it in Connected Agents and returns `{"status":"pulsed","registered":true,"auto_registered":true,"agent_id":"codex",...}`.

```json
{
  "agent": "Claude Code",
  "action": "edit",
  "path": "<absolute-file-or-folder-path>"
}
```

Supported `action` values: `create` (`created`/`add`/`new`), `edit` (`modify`/`modified`/`edited`/`write`), `read` (`reading`/`inspect`/`scan`/`view`), `search` (`grep`/`glob`/`find`/`lookup`, accepts optional `"query"`), `delete` (`remove`/`removed`/`rm`), `rename` (`renamed`/`move`/`mv`), `perm` (`permission`/`chmod`/`attrib`/`metadata`), and `agent`.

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

### Widget API v2 & Live SSE Stream
The same bridge also exposes VEXPL's full **Widget API v2** for custom cards, interactive controls, floating viewport overlays, 3D voxel badges, live context (`GET /v1/context`), incremental events (`GET /v1/events?since=0`), non-blocking Server-Sent Events (`GET /v1/stream`, up to 16 concurrent clients), and visual hooks (`POST /v1/hooks/toast|view|backdrop|voxel-badge`). See [docs/CUSTOM_WIDGETS.md](CUSTOM_WIDGETS.md) for the complete reference.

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
