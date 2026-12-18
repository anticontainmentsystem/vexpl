# Custom Widgets & Widget API v2

VEXPL includes an optional **Widget Library**, a portable **`widget.toml`** manifest format, a starter template generator, and a full **Widget API v2** over VEXPL's local HTTP bridge (`127.0.0.1:47821`, or the live port in `bridge.json`).

Community widgets can use the **same capabilities as built-in widgets and more**: rich charts & 2D vector canvases, interactive persisted controls, floating draggable 3D viewport HUD overlays, custom 3D voxel badges, live workspace/Git/Watchdog context, real-time SSE event streaming, and VEXPL visual hooks.

Open the manager from **View → Widget Library & Custom Widgets…** or the **`+ Library`** button in the Right Panel header.

---

## 1. Optional Built-In Widgets

Optional library widgets are **uninstalled by default** so VEXPL starts clean. Install or uninstall any widget in one click from the **Optional Library** tab:

| Widget | Category | Description |
| :--- | :--- | :--- |
| **Background Grid & Wallpaper** | Appearance | Customize the 3D viewport background grid (visibility, presets, RGB color, opacity, spacing, thickness), solid studio color, or custom desktop wallpaper with aspect-ratio/resolution validation, `Cover`/`Contain`/`Fill` fitting, dim overlay, grid overlay, and pan parallax. |
| **Workspace Storage Meter** | Workspace | Displays total workspace size, active voxel share bar, and the 4 largest child folders with 1-click `Go` 3D jumps. |
| **Quick-Run Scripts** | Developer | Detects project commands (`cargo`, `bun`/`pnpm`/`yarn`/`npm`, `uv`/`poetry`/`pytest`, `make`, `just`, `dotnet`, `docker`, `mvn`/`gradle`, `cmake`, scripts) plus user-pinned Global or Workspace commands. |
| **Live Session Pulse** | Telemetry | 24-slot live activity sparkline, structured `W`/`R`/`S`/`D` counters, clickable active AI agent callsign badges, latest event ticker with `Go`, and Git status. |
| **NINETENTWO's Voxel Labyrinth** | Mini-Game | Full 3D third-person copper-and-glass voxel labyrinth driven one-way by VEXPL's live workspace folders (biomes), real files (shards), Git/Watchdog/AI workspace annoyances (enemies), and 3D VIEW state. |

---

## 2. Creating a Custom Widget (`widget.toml` v2)

Custom widgets live in `<config_dir>/widgets/<widget-id>/`:
- **Windows**: `%APPDATA%\VoxelExplorer\widgets\<widget-id>\`
- **Linux**: `~/.config/voxel-explorer/widgets/<widget-id>/`

Click **Widget Library → + Create & Import → + Create Starter Widget & Edit widget.toml** to scaffold a working v2 widget (`widget.toml`, `vexpl_widget.py`, `README.md`, and push examples).

### Supported `[[row]]` Kinds (v2)
- `kv` (`label`, `value`, `color`) — Key-value readout
- `progress` (`label`, `percent`, `detail`, `color`) — Sharp 90° progress bar
- `text` (`text`, `muted`) — Status or description line
- `sparkline` (`label`, `values = [10, 40, 80]`, `detail`, `color`) — Real-time bar sparkline chart
- `badges` (`label`, `items = ["OK|#7fe3b5", "WARN|#fbbf24"]`) — Colored pill strip
- `canvas` (`widget.toml` & JSON API) (`height`, `shapes`: `rect`, `line`, `circle`, `text`) — Custom 2D vector canvas for radars, heatmaps, graphs, or 2D mini-games
- **Persisted Interactive Controls** (auto-saved to `<widget-id>/state.conf` and streamed via `widget_interaction` events):
  - `toggle` (`key`, `label`, `value = true`)
  - `slider` (`key`, `label`, `value`, `min`, `max`, `step`, `unit`)
  - `select` (`key`, `label`, `value`, `options = ["a", "b"]`)
  - `input` (`key`, `label`, `value`, `placeholder`)
  - `color` (`key`, `label`, `value = "#38bdf8"`)

### Supported `[[action]]` Kinds (v2)
- `command` (`label`, `command`) — Run a command in VEXPL's Built-In Terminal (user-clicked only)
- `focus` (`label`, `path`) — Jump VEXPL's 3D camera to a workspace folder
- `copy` (`label`, `text`) — Copy text to clipboard
- `url` (`label`, `url`) — Open an external `http://` or `https://` URL (other URI schemes are blocked)
- `view` (`label`, `mode = "standard" | "git" | "size" | "heat"`) — Switch VEXPL's 3D VIEW mode
- `backdrop` (`label`, `mode`, `grid_color`, `bg_color`, `wallpaper_path`, …) — Adjust VEXPL's 3D Backdrop
- `toast` (`label`, `message`, `is_alert`) — Post a VEXPL notification & status toast
- `emit` (`label`, `event`, `payload`) — Emit a custom interaction event to the widget's companion script

### Optional `[overlay]` & `[[overlay.row]]` (Floating 3D Viewport HUD)
Any custom widget can render a draggable floating HUD panel over VEXPL's 3D viewport:
```toml
[overlay]
title = "Live Radar"
anchor = "top_right"   # top_left | top_right | bottom_left | bottom_right | center_top | center_bottom
movable = true
width = 240
visible = true

[[overlay.row]]
kind = "kv"
label = "Branch"
value = "{branch} ({git_dirty})"
```

### Opt-In Companion Script (`script` in `[widget]`)
Declare `script = "vexpl_widget.py"` (supports `.py`, `.js`, `.mjs`, `.ps1` on Windows, `.sh` on Linux/macOS) in `[widget]`. The script path must stay inside the widget's own directory (absolute paths, `..`, and escaping symlinks are blocked). VEXPL displays it in the import permission summary, **never** auto-runs it, and provides a **`▸ Script`** launch button that runs it inside VEXPL's Built-In Terminal with `VEXPL_BRIDGE_URL` and `VEXPL_WIDGET_ID` pre-populated.

### Template Variables
`{root}`, `{folder}`, `{name}`, `{branch}`, `{git_dirty}`, `{view}`, `{agents}`, `{alerts}`, `{total_files}`, `{total_size}`, and `{state.<control_key>}` expand dynamically in rows, overlays, and actions.

---

## 3. Widget Bridge HTTP API v2

All routes run locally on `http://127.0.0.1:47821` (or the live port in `bridge.json`). Cross-origin browser requests and non-loopback `Host` headers are rejected on the loopback bridge (`403 Forbidden`); when using the opt-in LAN bridge (`0.0.0.0:47835..47845`), include `Authorization: Bearer <token>`. SSE streams (`GET /v1/stream`) run on dedicated background threads (up to 16 concurrent clients) so they never block HTTP requests.

| Method & Route | Purpose |
| :--- | :--- |
| `GET /v1/context` | Full read-only VEXPL snapshot: workspace tree stats & top folders, active voxel, 3D VIEW & backdrop state, Git branch/commit/dirty files, telemetry counters & recent events, Watchdog alerts, connected agents, active widgets, and current `event_seq` |
| `GET /v1/events?since=<seq>` | Delta JSON list of live VEXPL events (`file_event`, `watchdog_alert`, `view_changed`, `widget_interaction`) |
| `GET /v1/stream?since=<seq>` | Real-time **Server-Sent Events (`text/event-stream`)** push stream |
| `GET /widgets` | List active custom widgets |
| `POST /widgets/register` | Create or replace a live widget card (`rows`, `actions`, optional `overlay`) |
| `GET /widgets/<id>/state` | Read a widget's persisted interactive control values (`state`) and recent `interactions` |
| `POST /widgets/<id>/state` | Update `status_badge`, `rows`, `actions`, and/or `overlay` on an existing widget |
| `POST /widgets/<id>/overlay` | Create or update a widget's floating 3D viewport HUD / 2D canvas overlay |
| `DELETE /widgets/<id>/overlay` | Remove a widget's floating viewport overlay |
| `DELETE /widgets/<id>` | Remove a live widget card |
| `POST /v1/hooks/toast` | Send a VEXPL notification & status toast (`message`, `is_alert`) |
| `POST /v1/hooks/view` | Switch VEXPL's active 3D VIEW (`mode`: `standard`/`git`/`size`/`heat`) |
| `POST /v1/hooks/backdrop` | Update VEXPL's 3D Backdrop (`mode`, `grid_visible`, `grid_color`, `grid_opacity`, `grid_spacing`, `bg_color`, `wallpaper_path`, `wallpaper_fit`, `wallpaper_dim`) |
| `POST /v1/hooks/voxel-badge` | Pin a custom glowing 3D badge above any folder voxel (`id`, `path`, `label`, `color`, `ttl_secs`) |
| `DELETE /v1/hooks/voxel-badge/<id>` | Remove a pinned 3D voxel badge |

### Example: Pin a 3D Voxel Badge & Push a 2D Canvas Overlay (`curl`)
```bash
# Pin a custom glowing 3D badge onto a folder voxel
curl -s -X POST http://127.0.0.1:47821/v1/hooks/voxel-badge \
  -H 'Content-Type: application/json' \
  -d '{"id":"ci-fail","path":"/path/to/repo/crates","label":"CI: 2 FAILED","color":"#f87171","ttl_secs":120}'

# Push a floating 2D canvas HUD overlay over VEXPL's 3D viewport
curl -s -X POST http://127.0.0.1:47821/widgets/ci-watch/overlay \
  -H 'Content-Type: application/json' \
  -d '{"title":"Build Radar","anchor":"top_right","width":220,"rows":[{"kind":"canvas","width":200,"height":90,"bg":"#080d18","shapes":[{"kind":"rect","x":10,"y":12,"w":80,"h":24,"color":"#7fe3b5","filled":true},{"kind":"circle","x":150,"y":45,"r":22,"color":"#38bdf8","filled":false},{"kind":"text","x":16,"y":18,"text":"PASS 100%","color":"#080d18","size":10}]}]}'
```
