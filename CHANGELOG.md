# Changelog

All notable changes to VEXPL are documented here.

## `v1.0.0-beta.4` — Pi CLI, Pi Roam & Pi Durable Harness Detection

- **Pi Suite First-Class Harness Support**:
  - Auto-detects **Pi CLI** (`[PI]`), **Pi Roam** (`[PRM]`), and **Pi Durable** (`[PDR]`) on `PATH` and in `%LOCALAPPDATA%\Pi\bin` / `%LOCALAPPDATA%\Pi\install\bin`, with launch buttons under `AI & MCP → LAUNCH IN THIS VOXEL`.
  - Added distinct 3D voxel badge colors & callsigns (`[PI]` Warm Amber, `[PRM]` Cyan-Mint, `[PDR]` Durable Emerald) and **Machine Watchdogs** process classification for `pi`, `pi-roam`, `pi-durable`, and `pi-agy-bridge`.

---

## `v1.0.0-beta.3` — 1-Click Automatic Hook for Hermes Agent

- **Hermes Agent Automatic YAML Hook (`AI & MCP → 2 · Automatic Hooks`)**:
  - Added 1-click `+ Install` / `Edit` for **Hermes Agent** targeting `$HERMES_HOME/config.yaml`, `%LOCALAPPDATA%\Hermes\config.yaml` (Windows), or `~/.hermes/config.yaml` (Linux/macOS).
  - Non-destructively writes Hermes's native `hooks.post_tool_call` YAML block (creating a `config.yaml.vexpl-backup` on first touch, merging cleanly under an existing `hooks:` section, and updating idempotently in place) to stream live tool activity into VEXPL under `[HRM]`.
  - Added Hermes `config.yaml` hook config inspection to **Machine Watchdogs → Hook Configs**.

---

## `v1.0.0-beta.2` — Hermes Agent Harness & Opt-In Full Agent Settings / External Widget Control

- **Hermes Agent (`[HRM]`) First-Class Harness Support**:
  - Auto-detects Nous Research's **Hermes Agent** (`hermes.exe` / `hermes` / `hermes-agent`, including `%LOCALAPPDATA%\hermes\bin\` and `~/.hermes/bin/`) with a `▸ Launch` button under `AI & MCP → LAUNCH IN THIS VOXEL`, Royal Violet `[HRM]` callsign, and Machine Watchdogs process classification.
- **Opt-In Agent Full Settings Control & External Widget Authoring (`AI & MCP → AGENT PERMISSIONS`)**:
  - Added user-controlled opt-in permission toggles (OFF by default, persisted in `vexpl.conf`, 1-click `Revoke All`, never self-grantable over HTTP) plus `GET /v1/permissions`.
  - When granted: `GET /v1/settings`, `POST /v1/settings` (every persisted & runtime setting — panels, 3D views, backdrop, pan/navigation, Follow AI, editor, RustyFiles, tabs, pins, cache, LAN bridge; Secrets Vault strictly off-limits), and `POST /v1/settings/revert` (1-step rollback).
  - When granted: `POST /v1/widgets/install` (design & install validated persistent `widget.toml` + optional companion script into `<config_dir>/widgets/<id>/` with strict path-traversal guards), `DELETE /v1/widgets/<id>/uninstall`, and `POST /v1/widgets/library`.
  - Updated `/onboarding`, `/onboarding.json`, and `GET /` so agents automatically discover all new endpoints.

---

## `v1.0.0-beta.1` — Deep RustyFiles Integration & Cross-Edition Auto-Updater

- **Deep RustyFiles Integration**:
  - **Two-Way Color Tags (`%APPDATA%\RustyFiles\tags.json`)**: Read and write RustyFiles color tags directly from the 3D Voxel Right-Click Context Menu (`RustyFiles Color Tags`) and the RustyFiles Hub; tagged folders automatically render as colored 3D voxel badges (`RF: <tag>`) in VEXPL.
  - **Default File Manager Mode (`prefer_rustyfiles_fm`)**: Persisted in `vexpl.conf` — routes `Open in OS File Manager` across the breadcrumb bar, hotkeys, and 3D Context Menu straight to RustyFiles when installed.
  - **1-Click `⇄ Import Tabs to VEXPL`**: Imports all open RustyFiles tabs and dual panes into VEXPL Multi-Workspace Tabs (up to 8).
  - **1-Click `▸ Enable State API in RustyFiles`**: Safely enables `state_api = true` in `%APPDATA%\RustyFiles\settings.toml` (with `.bak` backup) for instant live dual-pane & tab sync.
  - **Live Top-Bar `RF` Pill**: Displays running/sync status (`RF ●`, `RF ⇄`, `RF ○`); left-click opens the RustyFiles Hub, right-click toggles Two-Way Sync.
- **Cross-Edition In-App Updater (`updater.rs`)**:
  - Resolves GitHub's authoritative `/releases/latest` (`main`) instead of getting overshadowed by archived pre-releases, strictly filters Core vs. NINETENTWO Edition assets, and allows both Core and NINETENTWO Edition builds to upgrade to `main` at any time without ever downgrading.

---

## `v0.1.0-beta` — Split Core & With-Widget Installers, 1-Click Downloads & Ubuntu Install Fixes

- **Core vs. With-Widget Split**:
  - `main` now ships **Core VEXPL (`v0.1.0-beta`)** cleanly without the Labyrinth widget.
  - The **With-Widget Edition** (including NINETENTWO's Voxel Labyrinth) is now maintained on its own forked branch (`with-widget`) with separate Windows (`.exe`) and Linux (`.deb` / `.AppImage`) installers published alongside Core VEXPL.
- **1-Click README Downloads & Automated Installers**:
  - Moved **Download & Install** to the top of `README.md` with direct 1-click download links for Windows Setup (`.exe`), Windows Portable (`.zip`), Ubuntu/Debian (`.deb`), Linux AppImage, and the separate With-Widget Edition installers.
  - Added `install.sh` (1-command Ubuntu/Debian/Linux installer with SHA-256 verification, automatic `apt-get` runtime library installation, and `--with-widget` / `--appimage` flags) and `install.ps1` (1-command Windows PowerShell installer).
  - Published as a **GitHub Latest** release so `/releases/latest/download/...` links resolve cleanly.
- **Ubuntu / Linux Packaging Fixes**:
  - Updated `.deb` dependencies (`packaging/linux/build-deb.sh`) to automatically pull required X11, Wayland, Vulkan, ALSA, and udev runtime libraries on fresh Ubuntu installations.
  - Added `--version` (`-V`) and `--help` (`-h`) flags to `vexpl-linux` so CLI verification exits cleanly without launching a GUI window.
  - Documented Ubuntu/Debian `apt-get` build dependencies in `README.md` and `docs/GETTING_STARTED.md`.

---

## `v0.9.10-beta.1` — Optional Widget Library, Full Widget API v2 & Deep Security Audit

- **Optional Widget Library & Background Grid / Wallpaper Customizer**:
  - Added an opt-in Widget Library (`View → Widget Library…` or Right Panel `+ Library`; all optional widgets start uninstalled): **Background Grid & Wallpaper** (grid visibility/presets/color/opacity/spacing/thickness, solid studio color, or local wallpaper with aspect-ratio/resolution checks, dismissible warnings, `Cover`/`Contain`/`Fill` fitting, dim overlay, and pan parallax), **Workspace Storage Meter**, **Quick-Run Scripts** (cached per-folder ecosystem & script detection plus Global/Workspace pinned commands), and **Live Session Pulse** (24-slot activity sparkline, structured counters, clickable agent callsigns, and Git status).
- **Full Custom Widget API v2 & Starter Scaffolding**:
  - Expanded `widget.toml` and the local HTTP bridge with sparklines, colored badge strips, 2D vector canvases (`rect`, `line`, `circle`, `text`), persisted interactive controls (`toggle`, `slider`, `select`, `input`, `color` saved in `<widget-id>/state.conf`), draggable floating 3D viewport HUD overlays (`[overlay]`), custom 3D voxel badges (`POST /v1/hooks/voxel-badge`), live context (`GET /v1/context`), incremental event polling (`GET /v1/events`), non-blocking Server-Sent Events (`GET /v1/stream`), VEXPL visual/toast hooks (`POST /v1/hooks/toast|view|backdrop`), and an opt-in companion script launcher (`vexpl_widget.py`).
- **VEXPL-Wide Security, Reliability & Audit Fixes**:
  - **Bridge Security & Concurrency**: Fixed slice-underflow panics on `/widgets/state` and `/widgets/overlay`; moved `GET /v1/stream` SSE onto bounded background threads (up to 16 concurrent clients) and scoped `live_agents` locking so SSE never stalls HTTP requests; removed wildcard `Access-Control-Allow-Origin: *` and enforced loopback `Host`/`Origin` validation to block browser CSRF and DNS-rebinding; upgraded JSON parser to depth-1 object scanning, UTF-8 string-array decoding, and full RFC-8259 control-character escaping; safely escaped `vexpl-notify.sh` CLI arguments.
  - **Widget, Shell & Vault Hardening**: Added pre-extraction Zip-Slip path validation, same-folder import guards, and RAII temp cleanup in `import_widget_from_path`; enforced canonical widget-folder containment and OS-native shell quoting on companion scripts; restricted `OpenUrl` actions to `http://`/`https://`; blocked UNC/network wallpaper paths; switched Windows terminal launchers to `-EncodedCommand` / `-WorkingDirectory` and quoted all auto-detected Quick-Run scripts; hardened Linux Secrets Vault creation with atomic `0600` mode and proper `.env` escaping.
  - **Recovery & UI Fixes**: Synced live LAN bridge stop/start on Factory Reset and 1-Step Rollback and wiped `widgets/` cleanly on Factory Reset; fixed `apply_overlay_mode_by_name` (`Size`/`Heat` recomputation), per-node 3D custom badge stacking, wallpaper reload error surfacing, terminal `run_id` race + Linux process-group kill, `Esc` modal handling across all modals, and zero-warning Clippy cleanliness.

---

## `v0.7.1-beta` — Viewport Pan & Context Menu, Editor Change Highlighting & Streamlined AI Bridge

- **Viewport Pan Fix, Configurable Pan Controls & Auto-Swapping 3D Context Menu**:
  - Fixed middle-mouse panning jumping out of view by switching from raw OS motion deltas to anchored logical cursor deltas with spike clamping and world bounds.
  - Added configurable pan button (`Middle` default, `Right`, or `Middle + Right`) and optional keyboard hold-pan (`None` default, `Space`, `Alt`, or `Shift` + Left-Drag) under `View → Viewport Pan & Mouse…` and `Ctrl+K`, persisted in `vexpl.conf`.
  - Added a 3D Viewport Context Menu that automatically swaps to the free mouse button (`Right-Click` when Middle pans, `Middle-Click` when Right pans, or quick Right-Click `< 5px` when both pan) with tailored actions for the active voxel (6-face jump bar, `Term`, IDE, OS file manager, copy path, new file/folder, pin, new tab, make root, Watchdog protect), neighbor voxels, and empty background.
- **Code Viewer Changed-Line Highlighting & Always-Populated Live Diff**:
  - Added a persistent `Highlight Changes` (`HL`) option in both the full IDE window and docked editor that paints full-line emerald (`+`) and amber (`~`) washes over syntax-highlighted lines changed by you or an AI agent.
  - Added in-session file baselines (snapshotting on `Read`/open before an agent writes) plus automatic `Git HEAD` fallback so the `Diff` and `Split` tabs immediately show `+A / -R` changes even when first switching to a modified file.
- **Heatmap Center Text Legibility**: Switched hot/warm FLIR thermal voxel cores (`t >= 0.38`) to dark ink with a light halo so folder names and counts remain crisp over bright yellow/orange centers.
- **Redesigned 2-Step AI Agent Bridge & Universal Launchers**:
  - Reorganized `AI & MCP` into `1 · Quick Connect (Any AI Chat)` (prominent onboarding prompt, root/focused scope auto-discovery buttons with active status badges, and collapsible `Advanced / Manual Setup`) and `2 · Automatic Hooks` (auto-updating event filters, `Copy 1-Line Command`, and detected harness hooks including `~/.codex/hooks.json` with direct `Edit`).
  - Upgraded Connected Agents with colored 3-letter callsigns (`[CDX]`, `[AGY]`, `[FRH]`) and universal `▸ Launch` buttons, plus a grouped `LAUNCH IN THIS VOXEL` section covering installed IDEs, CLI agent harnesses (`FreeHand`, `OpenClaw`, `Codex`, `Claude Code`, etc.), and AI desktop apps (`LM Studio`, `Ollama`, `Claude Desktop`, `Jan`, `AnythingLLM`).

---

## `v0.7.0-beta` — 3D Visual Views, Built-In Terminal, Rich Previews, Bulk Ops & Git Remotes/Stashes

- **Straight-On 3D Visual Views (`3D VIEW: Std / Git / Size / Heat`)**: Added four live 3D visual modes in the top menu bar (and synchronized Pan Minimap overlays), keeping a fixed straight-on view and fixed outer pipe diameter while rendering inside clear glass tubes and 90° elbows:
  - **`Size`**: Aqua glass liquid tanks inside every voxel filled to each folder's storage share with a live undulating 3D liquid meniscus wave, plus proportional internal liquid columns and tributary flow droplets inside clear glass pipes.
  - **`Heat`**: Multi-band FLIR thermal regions (`White-Yellow → Orange → Magenta → Purple → Deep Indigo`) blending workspace-relative recency with live disk and AI activity, paired with thermal pipe illumination.
  - **`Git`**: Dims clean folders and highlights modified (amber) and staged (emerald) folders with changed filenames right on the cube face and matching internal pipe circuits.
- **Built-In Terminal & Project Command Runner (`Term` tab / `Ctrl+\``)**: Added an embedded streaming shell panel (PowerShell on Windows, `/bin/sh` on Linux) with ANSI stripping, `× Stop` process-tree termination, `Copy`, `Clear`, `↑`/`↓` history, `Follow Focused 3D Voxel` CWD syncing, and auto-detected quick-run chips (`cargo`, `npm`, `pytest`, `go`, `git`).
- **Rich File Previews & Bulk File Operations**: Added interactive Image Preview (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico` with alpha checkerboard and `Fit`/`50%`/`100%`/`200%` zoom), RFC-4180 CSV/TSV Table Preview with filtering, and collapsible JSON Tree Inspector inside VEXPL's editor window (`Img`/`Tbl`/`Tree`), plus multi-select bulk `Copy`, `Cut`, `Paste Here` / `Move Here`, pure-Rust `Zip` creation, and confirmed `Delete`.
- **Git Remote & Stash Controls**: Extended the `Git` panel with `↑ahead ↓behind` tracking, background `Fetch` / `Pull` / `Push`, `3D Git` view toggle, and `Stashes` (`+ Stash`, `Pop`, `Drop`).
- **Compact Menu-Bar Workspace Tabs & Tab Controls**: Folded Workspace Tabs, `3D VIEW`, and `git:<branch>` cleanly into the existing top menu bar (removing the extra 3rd top bar), fixed active-tab close overwrite and cancelled folder-picker lock bugs, and added right-click (`Change Tab Folder (Browse)…`, `Change Tab Folder by Path…`, `Close Tab`, `Close Other Tabs`) and middle-click close on tabs.
- **Rendering, Navigation & UI Polish**:
  - Added a pre-warmed unlit dark architectural grid core material for bare voxels and removed manual `images.remove` calls in `VoxelTextureCache` (relying on Bevy strong `Handle<Image>` refcounting) to eliminate solid-grey voxel blinks on focus switches.
  - Switched background Git inspection to read-only `GIT_OPTIONAL_LOCKS=0` / `--no-optional-locks`, skipped redundant Git rescans on same-repo clicks, and filtered `.git/`/lock noise + added a manual navigation grace window in `Follow AI` so clicking voxels never bounces back to `.git`.
  - Fixed floating 3D callout clipping and off-screen edge radar pill wrapping (`TextWrapMode::Extend`), replaced hardcoded left-drawer widths with live `left_panel_width`, separated Telemetry `Pause`/`Resume` from `Clear`, and added Freehand (`[FRH]`) harness recognition.

---

## `v0.6.0-beta` — Multi-Workspace Tabs, Git & Branch Panel & Actionable Machine Watchdogs v2

- **Multi-Workspace Tabs (`WORKSPACES` bar)**: Added a persistent workspace tab strip at the top of the HUD (`+ Tab` from OS folder picker, Pinned Folders, or Recent Workspaces; `×` to close; up to 8 saved as `workspace_tab` in `vexpl.conf`). Switching tabs caches and restores each tab's scanned 3D tree and focused folder in memory without rescanning from disk while retargeting the OS filesystem watcher.
- **Git & Branch Panel (`Git` tab & top `git:<branch>` pill)**: Added a dedicated `Git` tab in the Left Operations Panel and an always-fresh `git:<branch> (N)` shortcut pill in the workspace bar. Supports whole-repo or focused-folder status filtering, staging/unstaging individual files or all, switching or creating local branches, committing staged changes, browsing recent commit history (with `Copy Hash`), jumping to a file's folder in 3D (`Go`), editing files (`Edit`), and 1-click `Diff` opening `HEAD` vs working tree directly in VEXPL's side-by-side Split Diff editor.
- **Actionable Machine Watchdogs v2 (`Ctrl+Shift+W`)**: Added direct `Edit Config` buttons on detected hook/config cards (`~/.codex/hooks.json`, `.claude/settings.json`, `.agents/hooks.json`, `vexpl-notify.ps1`/`.sh`, `bridge.json`) to open them directly in VEXPL's Code Editor, added a `Ports` category probing active local AI/MCP/dev listeners (`47835`, `47836`, `11434`, `1234`, `3000`, `5173`, `8000`, `8080`, `8787`), added an `Auto (5s)` live auto-refresh toggle, and parallelized port and process scans for sub-second refresh.

---

## `v0.5.5-beta` — Linux `.deb` Auto-Relaunch Updater Fix

- **Linux `.deb` Updater Terminal & Auto-Relaunch Fix**: Preferred native terminals (`gnome-terminal --`, `konsole -e`, `xfce4-terminal -x`, `mate-terminal --`, `kitty`, `alacritty -e`, `tilix -e`) ahead of `x-terminal-emulator -e`, closed the old VEXPL window cleanly before upgrading, and automatically relaunched `/usr/bin/vexpl` once `sudo apt install` completes (pausing with the error output if `apt` fails).

---

## `v0.5.4-beta` — Live Machine Watchdogs Inspector & Cross-OS IDE Detection Fix

- **Live Machine Watchdogs Inspector (`Ctrl+Shift+W`)**: Added a dedicated `Machine Watchdogs` tab inside Watchdog Manager showing VEXPL's built-in live watchers (OS Kernel Watcher, Workspace Security Watchdog with `events_inspected` and active write-hotspot counters, and AI Agent Bridge/LAN status) plus a non-blocking machine scan detecting running VEXPL bridges, installed hook configs, virtual/MCP mount daemons, dev file watchers (`git-fsmonitor`, `watchman`, `watchexec`, `nodemon`, `vite`, etc.), running AI harnesses, and OS file monitors — with category filters, plain-English descriptions, expandable command-line/path details, and `Copy Details`.
- **Clearer Watchdog Terminology**: Replaced `"Root-Up"` wording across Watchdog Manager, hotkeys, and in-app `F1` Help with plain `"Workspace Watchdog"` descriptions.
- **Cross-OS IDE Detection Fix**: Fixed the broken `Program Files\Programs\...` Windows path lookup, added system-wide Windows paths (`Antigravity IDE\Antigravity IDE.exe`, `cursor\Cursor.exe`, `Microsoft VS Code\Code.exe`, Scoop shims, JetBrains folders), and added Linux `/opt`, `/usr/share`, `/snap/bin`, Flatpak, `~/Applications/*.AppImage`, and `.desktop` `Exec=` detection.
- **Docs & In-App Help Sync**: Synced `F1` Help modal, `docs/WATCHDOG_AND_TELEMETRY.md`, `docs/GETTING_STARTED.md`, and `docs/SETTINGS_AND_RECOVERY.md`.

---

## `v0.5.3-beta` — Native `apply_patch` Hooks, Pinned Places, Opt-In LAN Bridge & Live Demo

- **Native `apply_patch` & Shell Parsing in Universal Hooks**: Upgraded `vexpl-notify.ps1` and `vexpl-notify.sh` to natively parse `apply_patch` diffs (`Update File`, `Add File`, `Delete File`, `Move to`) and infer read/search/delete actions from common shell commands (`rg`, `grep`, `cat`, `Get-Content`, `rm`, etc.).
- **Recent Workspaces & Pinned Folders (`Pin` / `Places`)**: Added persistent `pinned_folders` in `vexpl.conf` (restored by rollback and cleared by factory reset), a `Pin`/`Pinned` toggle and `Places` quick-switcher dropdown right in the breadcrumb bar, and a `Pinned Folders` submenu under `Go`.
- **Opt-In Authenticated LAN Agent Bridge**: Added an optional multi-machine LAN listener (`0.0.0.0:47835..47845`, OFF by default; loopback `127.0.0.1` remains local-only) protected by a 32-hex-char `Authorization: Bearer` token (constant-time verified, `401 Unauthorized` without valid header), with `Copy Remote Prompt`, `Copy Token`, `Show/Hide`, and `Rotate Token` controls in `AI & MCP`.
- **README Live Demo & Faster Releases**: Added a live animated demo (`assets/screenshots/vexpl-demo.gif`) to `README.md` and optimized `.github/workflows/release.yml` with single release-profile test/build, cross-tag Rust caching, and per-version release notes.

---

## `v0.5.2-beta` — Agent Onboarding Gate, Dynamic Port Discovery & Auto-Registration

- **Live Onboarding Gate (`GET /onboarding` & `GET /onboarding.json`)**: Running VEXPL instances now serve a machine-detected self-onboarding guide (Markdown and JSON) containing the detected machine hostname, OS/arch, VEXPL version, executable path, config/hooks paths, open workspace root, focused folder, live port, and full endpoint/hook instructions.
- **Dynamic Port Discovery (`bridge.json`)**: VEXPL automatically writes `<config_dir>/bridge.json` on startup and whenever the active workspace changes. Both `vexpl-notify.ps1` and `vexpl-notify.sh` read `bridge.json` first so automatic port fallbacks (`47821`–`47831`) work without reinstalling hooks.
- **Auto-Register on First Live Event or Search**: Sending `POST /event` or `POST /search` with a named `"agent"` (such as `"Codex"`) now automatically registers the agent in Connected Agents and returns `registered`/`auto_registered` status in the JSON response.
- **Upgraded `Copy Onboarding Prompt` & `Copy Gate URL`**: Copies a complete, machine-aware onboarding prompt (including target machine check for multi-machine setups, install location, `/onboarding` gate URL, `bridge.json` discovery file, and automatic harness-hook setup instructions), and displays the active machine name and port in the `AI & MCP` header.

---

## `v0.5.1-beta` — System Clipboard & External Links Fix

- **System Clipboard Support (`manage_clipboard`)**: Enabled `bevy_egui`'s `manage_clipboard` feature so all in-app `Copy` buttons (`Copy 1-Line Hook`, `Copy Onboarding Prompt`, Search `Copy Paths`, Secrets Vault `Copy`, Linux `Copy apt command`) and `Ctrl+C` / `Ctrl+V` / `Ctrl+X` inside search boxes, forms, and editors write to and read from the Windows/Linux system clipboard.
- **Clickable External Links (`open_url`)**: Enabled `bevy_egui`'s `open_url` feature so hyperlinks in the About modal and Update Center open in the default browser.
- **Clearer Hook Copy Labels**: Renamed `Copy 1-Line Command` to `Copy 1-Line Hook` with updated tooltips and status toasts explaining where to paste copied prompts and hooks, and removed a leftover Unicode arrow on `Update AGENTS.md`.

---

## `v0.5.0-beta` — Unified 3D & AI Agent Search + UI Audit

### Unified Search (Human & AI Agent)
- **Shared Search Engine (`crates/voxel-core/src/search.rs`)**: Supports folder and file name search, parallel full-text content search (with instant `× Stop` cancel), `@symbol` and `#heading` lookup, `.zip` archive inner-filename search, exact duplicate file finder, fuzzy matching, regex (`.*`), case-sensitive (`Aa`), inline query operators (`ext:`, `type:`, `size:>`, `size:<`, `modified:`, `empty:`, `git:dirty`, `agent:`, `secret:`, `in:focused`, `-exclude`), search history (`↑`/`↓`), and saved searches (`saved-searches.tsv`).
- **Persistent Search Panel & 3D Visualization (`Ctrl+Shift+F`)**: Dedicated `Search` tab in the Left Operations Panel with 120ms typing debounce, grouping (`Folder` / `Type` / `Flat`), sorting (`Relevance` / `Largest` / `Newest` / `Name A–Z` / `Most Hits`), 3D voxel & ancestor illumination, floating 3D `[N hits]` badges above matching voxels, Pan Minimap hit-count badges and hover counts, `F3` / `Shift+F3` pipe-riding hit stepper, editor search-term highlighting, and 1-click `.zip` archive inspection.
- **AI Agent Search API & Separate `Follow AI Searches` (`Alt+S`)**: Added `GET /map`, `GET|POST /search`, and `POST /search/symbols` to the loopback bridge (`127.0.0.1:47821`), shared active search state in `GET /status`, automatic search-tool capture in `vexpl-notify.ps1` / `vexpl-notify.sh`, a Recent AI Agent Searches replay strip, and a separate `Follow AI Searches` toggle (off by default, persisted in `vexpl.conf`).

### UI Audit, OS Parity & Packaging
- **Menu Deduplication & Glyph Cleanup**: Removed duplicate items across `File`, `Edit`, `Selection`, `View`, `Go`, `Terminal`, and `Help`; replaced emoji and missing-glyph symbols across menus, tabs, and buttons with clean font-safe labels; hid RustyFiles-only hotkeys and links when RustyFiles is not installed.
- **No Unsolicited Hardcoded Harnesses**: Harness hook rows in `AI & MCP` now appear only for harnesses installed in the workspace or registered by the user; optional templates live under `+ Add Hook Template…`.
- **OS-Specific Polish & Release Reliability**: Fixed Linux wording in Windows menus/hotkeys/About, fixed root breadcrumb path separator on Linux, polished inset Pan Minimap sizing and hover hints, stripped raw Markdown markers in Update Center release notes, added `docs/SEARCH.md` and `.github/ISSUE_TEMPLATE/config.yml`, and switched Linux release builds to `public.ecr.aws/ubuntu/ubuntu:20.04`.

---

## `v0.4.4-beta` — 3D Voxel Update Stage, Readable Inset Minimap & Docs Audit

- **3D Voxel Update Center**: Replaced the sparkle/sheen update banner with a 3D dark-studio stage showing two rotating 6-sided voxel cubes (`INSTALLED` and `LATEST`) linked by an optical glass pipe matching the onboarding screen, with drag-to-orbit support.
- **Pan Minimap Readability**: Switched minimap tiles to per-node neighbor spacing so dense child rows no longer shrink the focused voxel or parent into blank squares, added short tags on compact tiles, tightened canvas framing, replaced small text callsign overlays with colored corner dots, and added a hover tooltip card showing full folder name, size, file count, and active agents.
- **Factory Reset & Documentation Fixes**: Fixed `factory_reset` to remove `registered-agents.tsv` (matching `agent_bridge.rs`) and updated all documentation (`README.md`, `docs/*.md`, `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`) to match the current codebase in plain, factual language.

---

## `v0.4.3-beta` — Update Dialog Layout & Linux OpenGL 3.3 Fallback

- **Update Dialog Layout & Anti-Downgrade Guard**: Placed the download/verify action button directly under the version header banner so it is not clipped at higher DPI settings, added a status notice if a release package is still uploading, and prevented downgrading when running a version newer than the latest published tag.
- **Automatic Legacy Linux GPU Fallback (`voxel-linux`)**: Detects startup GPU crashes on older OpenGL 3.3 drivers (such as NVIDIA `NVA8`/`nouveau`, Intel HD 3000/4000, or Mesa 21.x without `GL_EXT_texture_shadow_lod`) via `.vexpl_booting` and enables Mesa `llvmpipe` software rendering on the next launch (persisted in `.vexpl_software_gpu`; configurable via `--software-render`, `--hardware-gpu`, or Factory Reset).

---

## `v0.4.2-beta` — Update Dialog Alignment & Cross-Machine Portability

- **Update Dialog Alignment**: Fixed modal width (`580px`), aligned `INSTALLED` / `LATEST` version boxes, clipped banner effects to the banner bounds, and wrapped release notes cleanly.
- **Cross-Machine Portability**: Added embedded fallback font + Linux `fontconfig` (`fc-match`) + Windows `%WINDIR%` font resolution, removed the console window on Windows release builds (`windows_subsystem = "windows"`), defaulted native Linux startup size to `1280×720`, added `curl`/`wget`/`python3`/PowerShell fallbacks in the updater, added `<config_dir>/crash.log` panic logging, and switched `.deb` packaging to `-Zxz` with minimal runtime dependencies.

---

## `v0.4.1-beta` — In-App Update Checker & Universal Linux glibc 2.31 Builds

- **In-App Update Checker (`Help → Check for Updates…`)**:
  - Checks GitHub Releases (read-only), displays installed vs latest version and release notes, and shows a menu bar indicator when a newer release is available.
  - Verifies downloaded packages against `SHA256SUMS.txt` (SHA-256) before running Windows `Setup.exe`, replacing a Linux `.AppImage`, or opening a terminal to install a `.deb`.
  - Persists `auto_check_updates = true` in `vexpl.conf` (one check 4 seconds after launch).
- **Universal Linux glibc 2.31 Build**: Linux `.deb` and `.AppImage` packages are now built inside `ubuntu:20.04` (glibc 2.31) so they run on Ubuntu 20.04/22.04/24.04, Debian 11/12, Zorin OS 16+, Linux Mint, and newer distributions.

---

## `v0.4.0-beta` — Public Beta & Packaged Installers

### Code Editor (`⤢ IDE`)
- **Syntax Highlighting** (`crates/voxel-core/src/ui/syntax.rs`): Added syntax highlighting in the side-panel editor and expandable IDE window for Rust, Python, JavaScript/TypeScript, JSON, TOML/YAML/CONF/INI/`.env`, Markdown, and Shell/PowerShell.
- **Multi-File Open Tabs**: Switch between agent-touched and manually opened files while keeping unsaved edits, diff hunks, and scroll state (`×` close button and agent color indicator per tab).
- **Gutter Diff Markers & Split Diff (`⫼ Split`)**: Added `+`/`~` line diff markers beside line numbers in Code view, unified `⇄ Live Diff`, and side-by-side `⫼ Split` diff.
- **Auto-Scroll to Edited Line**: Scrolls to the first changed line on agent edits, with a `↓ L{line}` jump button.

### Settings Persistence, 1-Step Rollback & Factory Reset
- **Settings Persistence (`vexpl.conf`)**: Saves workspace root, recent roots, panel open states and widths, widget visibility and order, Telemetry Console visibility, Follow AI / Auto-Turn / Follow Agent Edits, System Folders / Symlinks / Direct-Only mode, RustyFiles accent match, and cache settings on change and on clean exit.
- **1-Step Rollback (`vexpl.conf.prev` / `Ctrl+Alt+Shift+Z`)**: Keeps a single backup of the previous settings file before each change; revert live from `File` or `Help` without restarting.
- **Factory Reset (`Ctrl+Alt+Shift+Backspace`)**: Resets settings, hotkeys, custom rules, Watchdog config, registered agents, and default cache back to defaults while keeping the Encrypted Secrets Vault intact unless explicitly checked.
- **Startup Recovery**: `.vexpl_booting` crash sentinel opens the Startup Recovery dialog if the previous launch crashed or hung; added `--safe-mode`, `--revert-settings`, and `--factory-reset` CLI flags and Safe Mode Recovery installer shortcuts.

### Scan Safety, Above-Root Stub & MCP Mounts
- **Scan Cancel (`✕ Stop` / `✕ Cancel`) & Folder Cap**: Added `AtomicBool` scan cancellation from the `SCANNING…` indicator and scan overlay, plus a 25,000-folder cap.
- **Labeled Above-Root Parent Stub (`↓`) & WSL Drive-Root Guard**: Added a `PARENT ABOVE ROOT` nameplate on the stub below root, debounced clicks during scanning, and guarded `/mnt/c`, `/mnt/d`, `/mnt`, and `/media` with the drive-root confirmation dialog.
- **MCP Mounts (Windows & Linux)**: Verified on Windows (`WinFsp 2.2` + `Xopoko/mcpmount v0.3.2`) and Linux WSL 2 (`openai/mcpfs` `mcpfs-fusefs` + `/dev/fuse` + `fusermount3`); added `~/.local/bin` and `~/.cargo/bin` discovery, `stdio:// -- <cmd>` support, and stderr diagnostics in `voxel-linux`.

### Packaging, CI & Documentation
- **GitHub Actions CI & Releases** (`.github/workflows/ci.yml`, `.github/workflows/release.yml`): Added Windows + Linux `cargo test` CI and automated release builds for Windows NSIS Setup `.exe`, Portable `.zip`, Linux `.deb`, `.AppImage`, and `SHA256SUMS.txt`.
- **Repository Documentation & Templates**: Added `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, GitHub Issue/PR templates, `docs/GETTING_STARTED.md`, `docs/SETTINGS_AND_RECOVERY.md`, `docs/ARCHITECTURE.md`, and dynamic version/action counts (`64` rebindable actions).

---

## `v0.3.0-alpha` — Alpha Milestone

- 6-sided voxel folders (`Front`, `Back`, `Left`, `Right`, `Top`, `Bottom`) with folder names on all 6 faces, 90° glass pipes on a fixed straight-ahead camera, and an Above-Root Parent Stub (`↓`).
- Pipe activity pulses, multi-hop `Follow AI` (`Alt+F`), `Auto-Turn Face` (`Alt+T`), illuminated side panels, active-file highlights on voxel faces, outside-root notices, 3D callouts, and Telemetry Console (`Alt+L`).
- Minimal top toolbar and rearrangeable Right-Side Widgets Panel (`Guide` default top, `Live Controls`, `Alerts`, `Pan Minimap`).
- Watchdog Manager (`Ctrl+Shift+W`), modular `crates/voxel-core/src/ui/` layout, neutral 3-letter multi-agent callsigns (`[AGY]`, `[CLD]`, `[CDX]`, etc.), 2-Side AI Onboarding, Markdown Studio, Encrypted Secrets Vault (Windows DPAPI & Linux OpenSSL AES-256), Opt-In Cache Manager, and optional RustyFiles integration.
