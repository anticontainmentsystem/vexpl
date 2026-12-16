# VEXPL Architecture

VEXPL is a three-crate Rust workspace engineered for native 60 FPS 3D rendering, real-time OS filesystem watching, and strict Windows + Linux parity.

---

## Workspace Layout

```text
voxel-explorer-rs/
├── crates/
│   ├── voxel-core/        # Shared 3D Bevy engine, scanner, watcher, AI bridge, Watchdog, Vault & UI
│   │   └── src/
│   │       ├── lib.rs             # App bootstrap, CLI recovery flags, Bevy plugin wiring, exit handler
│   │       ├── scene.rs           # 3D voxel & 90° pipe scene graph, comet pulses, callouts, multi-hop Follow-AI
│   │       ├── textures.rs        # High-DPI tiny-skia + fontdue 6-sided voxel face & active-file highlight renderer
│   │       ├── scanner.rs         # Recursive tree scanner (AtomicBool cancel + 25k-folder cap) & OS live watcher
│   │       ├── classifier.rs      # 5-tier automatic file classifier (rules -> ext -> MIME -> OS -> magic bytes)
│   │       ├── archives.rs        # Pure-Rust .zip central-directory reader & archive operations
│   │       ├── agent_bridge.rs    # Loopback HTTP/JSON bridge (127.0.0.1:47821), AGENTS.md & harness hooks
│   │       ├── watchdog.rs        # Root-Up Watchdog engine (sensitive, perm, collision, hotspot, protected)
│   │       ├── vault.rs           # Encrypted Secrets Vault (Windows DPAPI / Linux OpenSSL AES-256) & .env audit
│   │       ├── integrations.rs    # Git telemetry, Markdown scanner, AI model header inspector, IDE/MCP detection
│   │       ├── cache.rs           # Opt-in binary .vexplcache tree snapshot persistence (OFF by default)
│   │       ├── settings.rs        # vexpl.conf persistence, single-slot .prev rollback, factory reset & crash sentinel
│   │       ├── hotkeys.rs         # 64-action rebindable shortcut store (hotkeys.conf)
│   │       ├── platform.rs        # Cross-OS PlatformAdapter trait
│   │       └── ui/                # Modular egui HUD & IDE layer
│   │           ├── mod.rs         # Main HUD orchestrator, menu bar, toolbar & Left Operations drawer
│   │           ├── state.rs       # UiState, IdeTab multi-file tabs & layout sync helpers
│   │           ├── syntax.rs      # Zero-dependency syntax highlighter (Rust, Python, JS/TS, JSON, TOML, MD, Shell)
│   │           ├── live_diff.rs   # Line diff engine, gutter +/- markers & side-by-side Split Diff renderer
│   │           ├── modals.rs      # Live Agent IDE window, Onboarding, Watchdog, Cache, Hotkeys, Recovery & Reset
│   │           ├── right_panel.rs # Rearrangeable Right Panel widgets (Guide, Live Controls, Alerts, Minimap)
│   │           ├── minimap.rs     # Interactive Pan Minimap + multi-agent radar pulses
│   │           ├── telemetry.rs   # Floating 3D voxel callouts, off-screen radar & Live Telemetry Console
│   │           └── actions.rs     # Action dispatcher, live settings rollback, factory reset & root switcher
│   ├── voxel-windows/     # Windows binary (`vexpl`): Win32 registry, WinFsp/mcpmount, DPAPI, RustyFiles bridge
│   └── voxel-linux/       # Linux binary (`vexpl-linux`): XDG/X11/Wayland, mcpfs FUSE/virtio-fs, OpenSSL vault
├── packaging/
│   ├── windows/vexpl.nsi          # Per-user NSIS Setup installer script
│   └── linux/                     # .desktop entry, build-deb.sh & build-appimage.sh
├── .github/workflows/
│   ├── ci.yml                     # Automated Windows + Linux cargo test & check on push/PR
│   └── release.yml                # Automated Windows (.exe + .zip) & Linux (.deb + .AppImage) release builder
└── docs/                          # User & developer guides
```

---

## Key Data Flows

1. **Filesystem & Watcher Thread (`LiveFsService`)**: Runs off the render thread, streams live scan progress (`FsUpdate::Progress`), obeys instant cancellation via `Arc<AtomicBool>` (`ScanCancelHandle`), enforces a `MAX_SCAN_FOLDERS = 25_000` safety cap, and forwards native OS `notify` events (`ReadDirectoryChangesW` / `inotify`) as `FsUpdate::Activity`.
2. **Loopback AI Agent Bridge (`127.0.0.1:47821`)**: Lightweight stdlib TCP HTTP server accepting `/status`, `/register`, `/unregister`, `/event`, and `/agents`. Events merge into the same 3D comet-pipe, Watchdog, Telemetry Console, and Live IDE pipeline as native OS disk events.
3. **Zero-Stall 3D Face Rendering (`VoxelTextureCache`)**: Faces are rasterized lazily with `tiny-skia` + `fontdue` and cached by `(generation, node_id, face, active, direct_only)`. When an agent or OS event touches a file, `set_file_highlight` invalidates only that single voxel's cached faces so the touched filename illuminates immediately on the 3D cube.
