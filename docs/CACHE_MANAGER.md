# VEXPL Opt-In Tree Snapshot Cache Manager

VEXPL follows a **tidy, clean, zero-surprise** standard: tree caching is **OFF by default**, writes zero files unless you explicitly enable it, and **never** overrides or hides live disk changes.

Open **`File → ⚙ Cache Manager… [OFF/ON]`** (or click the **`● ACTIVE`** badge menu) to manage caching.

---

## Core Guarantees

1. **OFF by Default**: Fresh installs create zero cache folders and zero cache files.
2. **Explicit Location Confirmation**: The first time you click **`▸ Enable Tree Snapshot Cache…`**, VEXPL shows the proposed default path (`<config_dir>/cache`) and explicitly asks whether that location is okay or lets you **`Browse…`** to pick a different folder before writing anything.
3. **Never Interferes with Live Files or Folders**:
   - Cached snapshots are **only** used as an instant startup / root-switch preview (especially helpful for large trees or WSL 2 `/mnt/c` folders).
   - The real background disk scan still runs on every launch and **completely replaces** the preview with live disk truth as soon as it finishes, while native OS file watching (`ReadDirectoryChangesW` / `inotify`) stays active.
   - The Files panel always reads live from disk, never from stale cache.
4. **Safe, Strictly Scoped Storage**:
   - Snapshots use a compact, versioned pure-Rust binary format (`*.vexplcache`, written atomically via `.vexplcache.tmp` → rename).
   - Delete and **`✕ Clear All Cache`** actions strictly check the `.vexplcache` extension and **refuse to touch any non-VEXPL files** even if you point cache at a shared folder.

---

## Managing & Clearing Cache

Inside **`⚙ Cache Manager`**:
- Inspect every cached root snapshot individually (root path, folder count, file count, exact bytes on disk, last saved timestamp).
- **`✕ Delete`** any single snapshot, **`▸ Save Current Root Now`**, **`📂 Open Cache Folder`**, **`Change Location…`**, **`Turn Cache Off`**, or **`✕ Clear All Cache`** (2-step confirmation).

---

## `Cache On Exit` Policy

When cache is **ON** and you close VEXPL (`X`, `Alt+F4`, or `File → Exit`), **`⚙ Cache On Exit`** asks what to do with your snapshots:
- **`▸ Update & Keep`**: Save the latest scanned tree to disk for instant next launch, then exit.
- **`Leave As-Is`**: Exit immediately without rewriting existing snapshots.
- **`✕ Clear Cache & Exit`**: Delete all `*.vexplcache` files cleanly, then exit.
- **`Cancel`**: Stay open in VEXPL.

Check **`Remember my choice on future exits`** to skip the dialog automatically in the future — or change `ON EXIT:` (`Ask every time` | `Update & Keep` | `Leave As-Is` | `Clear on Exit`) anytime inside **`⚙ Cache Manager`**.
