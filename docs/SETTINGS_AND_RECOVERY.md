# Settings Persistence, 1-Step Rollback & Emergency Factory Reset

VEXPL is built so your exact workspace layout returns every time you close and reopen the app—while giving you instant 1-step rollback and emergency recovery if anything ever goes wrong.

---

## 1. What Gets Saved Automatically (`vexpl.conf`)

Stored neatly in your OS config folder:
- **Windows**: `%APPDATA%\VoxelExplorer\vexpl.conf`
- **Linux**: `~/.config/voxel-explorer/vexpl.conf`

Persisted automatically on change (debounced) AND on clean window close:
- Saved workspace root & recent roots (up to 10)
- Left Operations Panel & Right Widgets Panel open states and exact widths
- Right Panel widget visibility (`Guide`, `Live Controls`, `Alerts`, `Pan Minimap`) and drag-and-drop widget order
- Live Telemetry Console visibility
- `Follow AI Camera`, `Auto-Turn Voxel Face`, `Follow Agent Edits` (Live IDE)
- `System Folders`, `Symlinks & Links`, `Direct vs Subtree` front-face mode, RustyFiles accent matching
- Opt-in Tree Snapshot Cache settings (`cache_enabled`, custom `cache_dir`, `cache_exit_policy`)

Companion config files in the same folder:
- `hotkeys.conf` — 64 customizable shortcuts
- `watchdog.conf` — Root-Up Watchdog rules, sensitive patterns, protected & muted folders
- `custom_rules.conf` — User file-extension classification overrides
- `registered_agents.json` — Onboarded AI agents
- `vault/secrets.vexplvault` — Encrypted Secrets Vault (OS DPAPI on Windows / OpenSSL AES-256 on Linux)

---

## 2. 1-Step "Last Good Settings" Rollback (`vexpl.conf.prev`)

Every time you save a *changed* setting to `vexpl.conf`, VEXPL saves the immediately preceding `vexpl.conf` into a **single-slot** backup file: **`vexpl.conf.prev`**.

- Only **one** previous snapshot is ever kept (no growing backup folders or clutter).
- Identical no-op saves never overwrite `vexpl.conf.prev`.
- **How to rollback live (no restart needed)**:
  - Menu: **`File → ↺ Revert to Last Good Settings`** or **`Help → ↺ Revert to Last Good Settings`**
  - Hotkey: **`Ctrl+Alt+Shift+Z`** (rebindable in `Ctrl+K`)
  - CLI: `vexpl --revert-settings` (Windows) / `vexpl-linux --revert-settings` (Linux)

---

## 3. Vault-Safe Factory Reset

If you want a completely fresh VEXPL configuration:
- Menu: **`File → ⚠ Factory Reset VEXPL…`** or **`Help → ⚠ Factory Reset VEXPL…`**
- Hotkey: **`Ctrl+Alt+Shift+Backspace`** (rebindable in `Ctrl+K`)
- Resets `vexpl.conf`, `vexpl.conf.prev`, `hotkeys.conf`, `custom_rules.conf`, `watchdog.conf`, `registered_agents.json`, and default cache snapshots, then returns to the clean First-Run Welcome screen.
- **Encrypted Secrets Vault Protected by Default**: Your `vault/` folder (API keys & tokens) is **NOT deleted** unless you explicitly check *"Also permanently wipe Encrypted Secrets Vault (irreversible)"* in the confirmation modal.

---

## 4. Emergency Startup Recovery (Crashes, Bad Config, or Unresponsive Launch)

### Automatic Crash Sentinel
At launch, VEXPL writes a lightweight `.vexpl_booting` sentinel and deletes it automatically once the app has rendered cleanly for 2 seconds.
If VEXPL crashes or hangs before completing startup, the next launch detects `.vexpl_booting` and automatically opens the **Emergency Startup Recovery** modal with 1-click options:
- **`↺ Revert to Last Good Settings`**
- **`⚠ Factory Reset (Keep Vault)`**
- **`Continue Normally`**

### Emergency CLI Flags & Recovery Shortcuts
Both the Windows Start Menu installer and Linux `.desktop` launcher include a built-in **Safe Mode Recovery** entry. You can also run from any terminal:

| Command | Effect |
| :--- | :--- |
| `vexpl --safe-mode` | Boots with clean default settings (leaves `vexpl.conf` & Vault untouched) and opens the Recovery modal |
| `vexpl --revert-settings` | Restores `vexpl.conf.prev` before GPU/UI initialization |
| `vexpl --factory-reset` | Resets all VEXPL settings to factory defaults before boot (**keeps Encrypted Secrets Vault safe**) |
