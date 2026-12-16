# Tree Snapshot Cache Manager

Tree caching is off by default, writes no files until enabled, and does not override live disk changes.

Open `File → Cache Manager…` (or `Ctrl+Alt+S`, or `Cache [OFF/ON]` in the Right Panel `LIVE CONTROLS` card) to configure it.

---

## Behavior

1. **Off by default**: Fresh installs create no cache directory and no cache files.
2. **Location confirmation**: The first time you click `Enable Tree Snapshot Cache…`, VEXPL shows the default path (`<config_dir>/cache`) and lets you accept it or click `Browse…` to choose another folder before anything is written.
3. **Preview only**:
   - Cached snapshots are used only to show an initial tree on startup or root switch while the real scan runs (useful for large trees or WSL 2 `/mnt/c` folders).
   - The background disk scan still runs on every launch and replaces the cached tree once complete. OS file watching (`ReadDirectoryChangesW` / `inotify`) remains active.
   - The Files panel always reads directly from disk.
4. **Scoped files**:
   - Snapshots are stored as versioned binary files (`*.vexplcache`), written atomically via `.vexplcache.tmp` and renamed.
   - Single-entry delete and `Clear All Cache` only remove files ending in `.vexplcache` and do not touch other files in the directory.

---

## Managing Cached Snapshots

Inside `Cache Manager`:
- View each cached root snapshot (root path, folder count, file count, size on disk, last saved timestamp).
- Actions: `Delete` an individual snapshot, `Save Current Root Now`, `Open Cache Folder`, `Change Location…`, `Turn Cache Off`, or `Clear All Cache` (2-step confirmation).

---

## Exit Policy

When cache is enabled and you close VEXPL (`X`, `Alt+F4`, or `File → Exit`), the `Cache On Exit` prompt offers:
- `Update & Keep`: Save the current scanned tree, then exit.
- `Leave As-Is`: Exit without rewriting existing snapshots.
- `Clear Cache & Exit`: Delete all `*.vexplcache` files, then exit.
- `Cancel`: Keep VEXPL open.

Check `Remember my choice on future exits` to save the choice, or change `ON EXIT:` (`Ask every time` | `Update & Keep` | `Leave As-Is` | `Clear on Exit`) in `Cache Manager`.
