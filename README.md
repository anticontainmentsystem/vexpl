<p align="center">
  <img src="assets/brand/vexpl-banner.png" alt="VEXPL — 3D Voxel-Based File Explorer" width="100%" />
</p>

# VEXPL — Voxel-Based File Explorer

> **Status: Pre-Alpha / Active Development**
> VEXPL has not reached its first alpha release yet. Core interactions, voxel face layouts, UI panels, and platform integrations are actively evolving as the design takes shape—expect breaking changes and rapid iteration.

**VEXPL** is an experimental native Rust 3D file and folder explorer built with Bevy and egui for **Windows** and **Linux**. Every folder (and compressed archive) is rendered as a 6-sided interactive voxel connected by translucent, refractive 90° optical pipes on a fixed straight-ahead camera.

---

## 6-Sided Voxel Grammar

| Face | Role |
| :--- | :--- |
| **Front (`+Z`)** | Folder contents & 10-category file breakdown (click to spin Front ↔ Back) |
| **Back (`-Z`)** | Folder size, timestamps, heaviest type, rename, copy/cut, properties & delete (with confirmation) |
| **Left (`-X`)** | Create new sibling folders, child folders, starter-template files, and paste copied/cut folders (+ previous A–Z sibling along left pipe) |
| **Right (`+X`)** | Open, inline-edit, preview, convert, and manage files (+ next A–Z sibling along right pipe) |
| **Top (`+Y`)** | Multi-level subtree hierarchy map & child folders rising along the green 90° pipe |
| **Bottom (`-Y`)** | Parent ancestry chain, `% of parent` / `% of root` storage gauges, live watch & anchor tools |

---

## Key Features

- **First-Run Welcome & Root Picker**: First launch opens a guided onboarding window asking which folder to make your root (saved to user config for future sessions, with a safety warning before scanning full system drives).
- **Fixed Straight-Ahead Camera & 90° Clickable Glass Pipes**: Click any pipe or neighboring voxel to glide smoothly along orthogonal 90° pipe segments. Hold middle-mouse to pan 1:1 with a unified right-side widgets dock and draggable, edge-snapping **Pan Minimap** displaying folder names, sizes, and file counts inside each cube.
- **Dynamic Face-Aware Operations Panels**: Flip or snap the active voxel (Back, Left, Right, Top, Bottom) to automatically surface and reorder matching folder/file controls—including rename, copy/cut/paste folders, property editing, inline file editing, and delete confirmations.
- **Compressed Folders as First-Class Voxels**: `.zip`, `.7z`, `.rar`, `.tar`, `.tgz`, `.iso` appear directly alongside folders with a vector zipper-folder icon, instant pure-Rust `.zip` central-directory inspection, extraction, compression, and archive management.
- **5-Tier Automatic File Classifier**: Custom user rules → ~280 curated extensions/filenames → 1,000+ IANA MIME types → OS registry/MIME lookup → magic-byte header sniffing (GGUF, Blender, glTF, SQLite, scripts, UTF-8 text).
- **Real-Time OS Hot Updates**: Live `ReadDirectoryChangesW` (Windows) and `inotify` (Linux) watching with an interactive `● ACTIVE` badge (hover diagnostics, pause/resume, rescan, watch options).
- **Full IDE Menu Bar & Hotkey Assigning Station (`Ctrl+K`)**: Rebindable shortcuts for 53 actions, root-drive scan warnings, and admin/elevated terminal launchers.
- **Optional [RustyFiles](https://github.com/gelenmedya/rustyfiles) Integration**: Works 100% standalone—and automatically unlocks **Two-Way Live Directory Sync (`VEXPL ↔ RustyFiles`)**, live **Accent Color Theme Matching**, **DirectLook** quick previews & 2-file compare, **`rustyfiles convert`** CLI, **Snip & OCR**, **HyperDownload**, **HyperTask**, **Inalterm** (`--cwd` + Admin), **Ferry** LAN peer discovery, app dialog folder jump lists, and one-click RustyFiles Dock/context-menu registration when RustyFiles is installed.
- **Split Windows & Linux Workspace**:
  - `crates/voxel-core`: Shared 3D voxel engine, pure-Rust archive reader, 5-tier classifier, live watcher, and UI.
  - `crates/voxel-windows` (`vexpl`): Win32 Registry lookup, Windows Symlinks & NTFS Junctions, PowerShell/cmd/Windows Terminal (+ UAC Admin), Windows folder properties, optional RustyFiles bridge.
  - `crates/voxel-linux` (`vexpl-linux`): POSIX symlinks, FUSE (`fuse-overlayfs`, `bindfs`) & `virtio-fs` Virtual Folders Manager, XDG/Wayland/X11/Linux terminals.

---

## Build & Run

### Windows
```powershell
cargo run -p voxel-windows
```

### Linux (or WSLg)
```bash
./scripts/run-wsl-linux.sh
# or directly:
cargo run -p voxel-linux
```

---

## License

[MIT](LICENSE)
