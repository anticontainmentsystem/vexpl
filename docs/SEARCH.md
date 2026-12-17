# Search (Human & AI Agent)

VEXPL shares one search engine (`crates/voxel-core/src/search.rs`) between the desktop UI and the local loopback AI Agent Bridge (`127.0.0.1:47821`).

---

## 1. Using Search in VEXPL

- **Quick Jump**: Press `Ctrl+F` to filter folders and files from the top bar. Press `Enter` (or click `Full Search & Content`) to open the persistent Search Panel.
- **Persistent Search Panel**: Press `Ctrl+Shift+F` or open the `⌕ Search` tab in the Left Operations Panel. Results remain open while you inspect folders or open files into editor tabs.
- **3D Highlighting & Stepping**:
  - While results are active, matching voxels and ancestor paths light up in 3D, non-matching voxels dim, and matching nodes show hit-count badges on the Pan Minimap.
  - Press `F3` / `Shift+F3` (or click `◀` / `▶`) to ride the 90° pipes directly from hit to hit.
  - Clicking `Edit` on a content or symbol hit opens the file in the editor scrolled to the matched line.

### Modes
| Mode | What It Searches |
| :--- | :--- |
| `All` | Folder names, file names, `.zip` archive entries (when enabled), and file contents |
| `Names` | Folder and file names (supports fuzzy matching, regex, and metadata filters) |
| `Content` | Parallel text search across non-binary files up to 4 MB with line numbers and snippets (`AtomicBool` cancel via `✕ Stop`) |
| `Symbols` | Functions, structs, enums, classes, traits, and Markdown `#` headings with line numbers |
| `Archives` | Filenames inside `.zip` archives using the central-directory reader |
| `Duplicates` | Exact duplicate files in scope (size grouping -> 4 KB head/tail fingerprint -> byte-for-byte check) |

### Inline Query Operators
Combine plain terms (or `"quoted phrases"`) with any of these filters:
- `ext:rs,toml` — Filter by file extension
- `type:code,model,image,archive,docs,data,media,binaries,cad3d` — Filter by VEXPL category
- `size:>50mb` / `size:<10kb` — File or folder byte size
- `modified:today` / `modified:7d` / `modified:24h` — Recently modified items
- `empty:` — Empty files or folders
- `git:dirty` — Uncommitted Git files
- `agent:CLD` or `touched:agent` — Files touched by an AI agent during this session
- `secret:` — Files matching sensitive patterns (`.env`, `*.pem`, `*.key`, etc.)
- `in:focused` — Restrict to the focused voxel subtree (same as the `Subtree` toggle)
- `-target` / `!*.lock` — Exclude paths or suffixes
- `@symbol` / `#heading` — Jump directly into Symbols / Markdown headings mode

### Toggles, History & Saved Searches
- **Toggles**: `Subtree`, `.*` (Regex), `Aa` (Case-Sensitive), `Fuzzy`, `Ignored` (include `.git`, `target`, `node_modules`, `.venv`), and `Share w/ AI` (exposes active query and top hits in `GET /status`).
- **Grouping & Sorting**: Group by `Folder`, `Type`, or `Flat`; sort by `Relevance`, `Largest`, `Newest`, `Name A–Z`, or `Most Hits`.
- **History & Saved Searches**: Use `↑` / `↓` in the search box for recent queries. Click `+ Save` to store a query in `<config_dir>/saved-searches.tsv` (right-click a saved chip to remove it).
- **Bulk Actions**: `Open IDE` opens up to 6 unique matched files in editor tabs; `Copy Paths` copies all matched paths to the clipboard.

---

## 2. AI Agent Search & Separate Search Follow

### How Agents Search Through VEXPL
Any connected agent can query VEXPL's indexed tree directly over localhost instead of running repeated shell scans:
- `GET /map` (`?scope=focused&max=80`) — Compact JSON workspace overview (folder counts, sizes, top types, instruction docs like `AGENTS.md`/`CLAUDE.md`/`SKILL.md`, Git dirty file count).
- `POST /search` (or `GET /search?q=...&mode=content`) — Runs the unified search engine and returns compact JSON with paths, line numbers, snippets, and optional `context_lines`.
- `POST /search/symbols` — Fast symbol and Markdown heading lookup with line numbers.
- **Automatic Hook Capture**: `vexpl-notify.ps1` and `vexpl-notify.sh` classify `*grep*`, `*glob*`, `*find*`, and `*search*` tool calls as `action: "search"` and forward their query string when present.

### Observing Agent Searches Without Camera Whiplash
- Every agent search highlights matched folders in 3D, pulses pipes, displays a `[CALLSIGN] SEARCH "query" · N hits` callout, logs to the Telemetry Console (`Searches` filter), and appears in the **Recent AI Agent Searches** strip inside the Search Panel (click any entry to load the agent's exact query into your own view).
- **`Follow AI Searches` (`Alt+S`) is a separate toggle from `Follow AI Camera` (`Alt+F`) and is OFF by default** (persisted in `vexpl.conf`). Because agents run searches frequently, leaving it off lets you see search highlights and callouts without moving your camera. When enabled, camera movement is debounced (`2.2s`).
