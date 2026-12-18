# Settings Persistence, 1-Step Rollback & Recovery

VEXPL saves workspace and UI layout settings to disk, keeps one previous backup for rollback, and includes startup recovery flags if a launch fails.

---

## 1. Saved Settings (`vexpl.conf`)

Config directory:
- **Windows**: `%APPDATA%\VoxelExplorer\vexpl.conf`
- **Linux**: `~/.config/voxel-explorer/vexpl.conf`

Saved on change (debounced) and on clean exit:
- Workspace root, open workspace tabs (`workspace_tab`, up to 8), recent roots (up to 10), and pinned favorite folders (`pinned_folder`, up to 16)
- Opt-in LAN Bridge toggle (`lan_bridge_enabled`, off by default) and Bearer token (`lan_bridge_token`)
- Left Operations Panel and Right Widgets Panel open states and widths
- Right Panel widget visibility (`Guide`, `Live Controls`, `Alerts`, `Pan Minimap`) and order
- Telemetry Console visibility
- `Follow AI Camera`, `Follow AI Searches` (off by default), `Auto-Turn Voxel Face`, `Follow Agent Edits`
- Viewport navigation & editor preferences: `pan_mouse_button` (`middle` / `right` / `both`), `pan_hold_key` (`none` / `space` / `alt` / `shift`), and `editor_highlight_changes` (`true` by default)
- `System Folders`, `Symlinks & Links`, `Direct` vs `Subtree` front-face mode, RustyFiles accent matching
- `auto_check_updates` — background GitHub Releases check on startup (`true` by default)
- Tree Snapshot Cache settings (`cache_enabled`, `cache_dir`, `cache_exit_policy`)

Other files in the same config directory:
- `hotkeys.conf` — 68 customizable shortcuts
- `watchdog.conf` — Watchdog rules, sensitive patterns, protected folders, and muted folders
- `custom_rules.conf` — Custom file-extension classification rules
- `registered-agents.tsv` — Registered AI agents
- `bridge.json` — Live bridge port, machine hostname, executable path, and active workspace discovery file
- `saved-searches.tsv` — Pinned / saved search queries
- `widgets/installed-library.conf` (+ `.prev`) — Installed/hidden optional and custom widget visibility
- `widgets/backdrop.conf` (+ `.prev`) — Background Grid & Wallpaper customizer settings
- `widgets/quick-scripts.conf` (+ `.prev`) — User-pinned Quick-Run commands
- `widgets/labyrinth.conf` — NINETENTWO's Voxel Labyrinth high scores and pace mode
- `widgets/<widget-id>/widget.toml` & `state.conf` — Installed custom widgets and persisted control values
- `.vexpl_software_gpu` — Created on Linux if a hardware OpenGL driver crashes during startup (cleared by `--hardware-gpu` or Factory Reset)
- `crash.log` — Panic log written if VEXPL crashes
- `vault/secrets.vexplvault` — Encrypted Secrets Vault (Windows DPAPI / Linux OpenSSL AES-256)

---

## 2. 1-Step Rollback (`vexpl.conf.prev`)

Whenever a changed setting is written to `vexpl.conf`, the previous `vexpl.conf` is copied to a single-slot backup file: `vexpl.conf.prev`.

- Only one previous snapshot is kept.
- Unchanged saves do not overwrite `vexpl.conf.prev`.
- How to revert (applies immediately without restart, restoring `vexpl.conf.prev`, widget library/backdrop/quick-scripts `.prev` snapshots, and syncing the live LAN bridge listener):
  - Menu: `File → Revert to Last Good Settings`
  - Hotkey: `Ctrl+Alt+Shift+Z` (rebindable in `Ctrl+K`)
  - CLI: `vexpl --revert-settings` (Windows) or `vexpl-linux --revert-settings` (Linux)

---

## 3. Factory Reset

To reset VEXPL configuration to defaults:
- Menu: `File → Factory Reset VEXPL…`
- Hotkey: `Ctrl+Alt+Shift+Backspace` (rebindable in `Ctrl+K`)
- Removes `vexpl.conf`, `vexpl.conf.prev`, `.vexpl_software_gpu`, `hotkeys.conf`, `custom_rules.conf`, `watchdog.conf`, `registered-agents.tsv`, `saved-searches.tsv`, `agent-events.jsonl`, `bridge.json`, the entire `widgets/` folder (optional library state, backdrop config, pinned scripts, Labyrinth scores, and custom widgets), and default cache snapshots, stops any active LAN bridge listener, and returns to the workspace initializer.
- The `vault/` folder (Encrypted Secrets Vault) is kept intact by default unless you check *"Also permanently wipe Encrypted Secrets Vault (irreversible)"* in the confirmation dialog.

---

## 4. Startup Recovery

### Startup Crash Sentinel
At startup, VEXPL writes `.vexpl_booting` and deletes it after rendering normally for 2 seconds.
If VEXPL exits or crashes before startup completes, the next launch sees `.vexpl_booting` and opens the Startup Recovery dialog with:
- `Revert to Last Good Settings`
- `Factory Reset (Keep Vault)`
- `Continue Normally`

On Linux, if `.vexpl_booting` is present on the next launch, VEXPL also enables Mesa software rendering (`LIBGL_ALWAYS_SOFTWARE=1`) and writes `.vexpl_software_gpu` to work around older OpenGL 3.3 drivers.

### CLI Recovery Flags & Shortcuts
The Windows installer and Linux `.desktop` entry include a **Safe Mode Recovery** entry. CLI flags:

| Command | Effect |
| :--- | :--- |
| `vexpl --safe-mode` | Starts with default settings without modifying `vexpl.conf` or Vault, and opens the Recovery dialog |
| `vexpl --revert-settings` | Restores `vexpl.conf.prev` before GPU/UI startup |
| `vexpl --factory-reset` | Resets settings to defaults before startup (keeps Encrypted Secrets Vault intact) |
| `vexpl-linux --software-render` | Forces Mesa software rendering (`LIBGL_ALWAYS_SOFTWARE=1`) on Linux |
| `vexpl-linux --hardware-gpu` | Removes `.vexpl_software_gpu` so Linux attempts hardware GPU rendering again |
