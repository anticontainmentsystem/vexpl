# VEXPL Architecture

VEXPL is a three-crate Rust workspace using Bevy 0.15, egui 0.31 (`bevy_egui` 0.33), `tiny-skia`, `fontdue`, and `notify`, targeting Windows and Linux.

---

## Workspace Layout

```text
voxel-explorer-rs/
├── crates/
│   ├── voxel-core/        # Shared 3D Bevy engine, scanner, watcher, AI bridge, Watchdog, Vault & UI
│   │   └── src/
│   │       ├── lib.rs             # App bootstrap, CLI recovery flags, Bevy plugin wiring, exit handler
│   │       ├── scene.rs           # 3D voxel & 90° pipe scene graph, 3D overlay pipe/meniscus views, pulses, callouts, Follow AI
│   │       ├── textures.rs        # tiny-skia + fontdue 6-sided face, dark-grid core & Std/Git/Size/Heat overlay renderer
│   │       ├── scanner.rs         # Recursive tree scanner (AtomicBool cancel + 25k-folder cap) & OS watcher
│   │       ├── search.rs          # Unified search engine (names, parallel content, symbols, archives, duplicates, JSON API)
│   │       ├── classifier.rs      # 5-tier file classifier (rules -> ext -> MIME -> OS -> magic bytes)
│   │       ├── archives.rs        # Pure-Rust .zip reader, extractor & PKZIP creator
│   │       ├── terminal_runner.rs # Streaming background shell runner (PowerShell / /bin/sh), ANSI stripper & script detector
│   │       ├── agent_bridge.rs    # Loopback HTTP/JSON + SSE bridge (127.0.0.1:47821), /onboarding gate, Widget API v2, opt-in Bearer LAN bridge & hooks
│   │       ├── widgets.rs         # Optional Widget Library, Backdrop/Wallpaper config, widget.toml v2 parser & Zip-Slip-safe importer
│   │       ├── labyrinth.rs       # NINETENTWO's Voxel Labyrinth procedural maze, biomes & live VEXPL workspace annoyance engine
│   │       ├── labyrinth_3d.rs    # Full 3D third-person copper-and-glass voxel labyrinth renderer, chase camera & holographic walls
│   │       ├── watchdog.rs        # Workspace Watchdog engine + read-only Machine Watchdogs & Monitors scanner
│   │       ├── vault.rs           # Encrypted Secrets Vault (Windows DPAPI / Linux OpenSSL AES-256) & .env audit
│   │       ├── integrations.rs    # Git status, Markdown scanner, AI model header inspector, IDE/MCP detection
│   │       ├── cache.rs           # Opt-in binary .vexplcache tree snapshot persistence (off by default)
│   │       ├── settings.rs        # vexpl.conf persistence, single-slot .prev rollback, factory reset & sentinel
│   │       ├── updater.rs         # GitHub Releases check, SHA-256 verification & OS installer launch
│   │       ├── hotkeys.rs         # 68-action rebindable shortcut store (hotkeys.conf)
│   │       ├── platform.rs        # Cross-OS PlatformAdapter trait
│   │       └── ui/                # Modular egui HUD & editor layer
│   │           ├── mod.rs         # Main HUD layout, menu bar, toolbar & Left Operations panel
│   │           ├── state.rs       # UiState, IdeTab multi-file tabs & layout sync helpers
│   │           ├── syntax.rs      # Syntax highlighter (Rust, Python, JS/TS, JSON, TOML/YAML/CONF, MD, Shell)
│   │           ├── live_diff.rs   # Line diff engine, gutter +/- markers & side-by-side Split Diff renderer
│   │           ├── modals.rs      # Code editor window, Onboarding, Watchdog, Cache, Hotkeys, Updater & Recovery
│   │           ├── right_panel.rs # Rearrangeable Right Panel widgets (Guide, Live Controls, Alerts, Minimap, optional & custom cards)
│   │           ├── widget_library.rs # Widget Library modal, optional widgets, custom v2 renderer, overlays & 3D Labyrinth HUD
│   │           ├── search_panel.rs# Persistent Search Panel tab, filters, history, saved searches & agent search replay
│   │           ├── git_panel.rs   # Git & Branch Panel tab (stage/unstage, branches, Fetch/Pull/Push, Stashes, commit, Split Diff)
│   │           ├── terminal_panel.rs # Built-in terminal drawer tab (Ctrl+`), output viewport & quick-run project chips
│   │           ├── previews.rs    # Interactive Image, RFC-4180 CSV/TSV Table & collapsible JSON Tree previewers
│   │           ├── minimap.rs     # Pan Minimap + multi-agent activity indicators
│   │           ├── telemetry.rs   # 3D voxel callouts, off-screen indicators & Telemetry Console
│   │           └── actions.rs     # Action dispatcher, settings rollback, factory reset & root switcher
│   ├── voxel-windows/     # Windows binary (`vexpl`): Win32 registry, WinFsp/mcpmount, DPAPI, RustyFiles bridge
│   └── voxel-linux/       # Linux binary (`vexpl-linux`): XDG/X11/Wayland, mcpfs FUSE/virtio-fs, OpenSSL vault
├── packaging/
│   ├── windows/vexpl.nsi          # Per-user NSIS Setup installer script
│   └── linux/                     # .desktop entry, build-deb.sh & build-appimage.sh
├── .github/workflows/
│   ├── ci.yml                     # Windows + Linux cargo test & check on push/PR
│   └── release.yml                # Windows (.exe + .zip) & Linux (.deb + .AppImage) release builder
└── docs/                          # User and developer documentation
```

---

## Key Data Flows

1. **Filesystem & Watcher Thread (`LiveFsService`)**: Runs off the render thread, sends scan progress (`FsUpdate::Progress`), supports cancellation via `Arc<AtomicBool>` (`ScanCancelHandle`), enforces a `MAX_SCAN_FOLDERS = 25_000` cap, and forwards OS `notify` events (`ReadDirectoryChangesW` / `inotify`) as `FsUpdate::Activity`.
2. **AI Agent & Widget Bridge (`127.0.0.1:47821..47831` + opt-in LAN `0.0.0.0:47835..47845`)**: Standard-library TCP HTTP server with loopback `Host`/`Origin` CSRF protection exposing `/onboarding`, `/onboarding.json`, `/health`, `/status`, `/map`, `/search`, `/search/symbols`, `/register`, `/unregister`, `/event`, `/focus`, and Widget API v2 (`/v1/context`, `/v1/events`, non-blocking `/v1/stream` SSE, `/widgets/*`, `/v1/hooks/*`), plus `<config_dir>/bridge.json` live port discovery and automatic agent registration on first event/search. Events enter the same pipe animation, Watchdog, Telemetry Console, and editor update path as OS disk events.
3. **3D Face Texture Cache (`VoxelTextureCache`)**: Faces are rasterized lazily with `tiny-skia` + `fontdue` and cached by `(generation, node_id, face, active, direct_only, overlay_tag)`, relying on Bevy strong `Handle<Image>` refcounting alongside a permanent pre-warmed unlit dark-grid core material so focus switches never flash blank grey. When an event touches a file, `set_file_highlight` invalidates only that voxel's cached faces so the affected filename highlights on the cube.
