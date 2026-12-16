# Native MCP Filesystem Mounting (Windows & Linux)

VEXPL supports mounting Model Context Protocol (MCP) servers as real, browsable local filesystems — turning `tools/`, `resources/`, and `skills/` into interactive 3D voxels with 1-click tool execution.

---

## Windows: `Xopoko/mcpmount` + WinFsp 2.x

Official `openai/mcpfs` is Linux-only (FUSE 3 / `virtio-fs` + Bash scripts). On **Windows**, VEXPL integrates with **[Xopoko/mcpmount](https://github.com/Xopoko/mcpmount)** + **WinFsp 2.x**, which mounts MCP servers natively as Windows drive letters (e.g. `M:\`) or new NTFS folders with native `tools\*.exe` executables.

### Prerequisites (1-Click Inside VEXPL)
Open **`⚡ AI & MCP`** in VEXPL [Windows]:
1. **WinFsp 2.x Runtime**: Click **`▸ Install WinFsp (winget)`** (runs `winget install --id WinFsp.WinFsp -e`) or install from [winfsp.dev](https://winfsp.dev/rel/).
2. **`mcpmount.exe` + `mcpfs.exe`**: Click **`▸ Download mcpmount`** to install the official `Xopoko/mcpmount` Windows x64 release cleanly into `<config_dir>/tools/mcpmount/` (keeping `mcpmount.exe` and its companion `mcpfs.exe` side-by-side).

### Mounting Remote HTTP or Local Stdio Servers
Click **`▸ Mount MCP Server…`** (or **`Mount`** next to any auto-discovered MCP server from Antigravity, Gemini CLI, Claude, Codex, Cursor, or Windsurf):
- **Mount Target**: A free drive letter (`M:`) or a **new** NTFS folder path that does not exist yet (WinFsp creates and removes the folder automatically).
- **Remote HTTP / SSE**: e.g. `https://developers.openai.com/mcp` → runs `mcpmount.exe mount <URL> <TARGET>`.
- **Local Stdio**: e.g. `npx`, `uvx`, `python` + arguments → runs `mcpmount.exe mount <TARGET> --server <name> stdio:// --command <cmd> <args...>`.

### Browsing, Running Tools & Unmounting
- Active mounts appear with a **`[MCPMOUNT]`** badge; click **`Open Root`** to explore `M:\` in 3D voxels.
- Inside `tools\`, click **`▶`** on any `.exe` tool to launch PowerShell with `--help` and inspect its schema/flags.
- Click **`Unmount`** (runs graceful `mcpmount unmount <PID>`). Closing VEXPL also cleanly unmounts any sessions spawned by VEXPL.

---

## Linux: OpenAI `mcpfs` (FUSE 3 & `virtio-fs`) + Virtual Folders

On **Linux** (including Ubuntu under WSL 2), VEXPL's Virtual Folders Manager (`File → Virtual Folders…` or **`⚡ AI & MCP`**) supports:

| Mode | Underlying Tool | Use Case |
| :--- | :--- | :--- |
| **MCPFS (FUSE)** | `mcpfs-fusefs mount <url> <mountpoint>` (or `stdio:// <mountpoint> -- <cmd>`) | Mount remote HTTP or local `stdio://` MCP servers as read-only Linux directories (`tools/`, `resources/`, `skills/`). Auto-discovered in `PATH`, `~/.local/bin`, and `~/.cargo/bin`. |
| **MCPFS (`virtio-fs`)** | `mount -t virtiofs <tag> <mountpoint>` | Mount an `mcpfs-virtiofs` host device inside an isolated Linux VM / sandbox |
| **FUSE Merged Overlay** | `fuse-overlayfs` | Merge multiple directories into one virtual voxel folder |
| **FUSE Bind Mirror** | `bindfs` | Mirror a source folder at a custom path |
| **`virtio-fs` Host Share** | `mount -t virtiofs` | Mount standard host shares inside a VM |
| **Symlink Virtual Folder** | POSIX symlinks | Group scattered folders/files into one virtual collection |

### Building `openai/mcpfs` on Ubuntu / WSL 2
```bash
sudo apt-get install -y libssl-dev pkg-config fuse3
git clone --depth 1 https://github.com/openai/mcpfs.git
cd mcpfs && cargo build --workspace --locked --release
mkdir -p ~/.local/bin
cp target/release/mcpfs-fusefs target/release/mcpfs-virtiofs ~/.local/bin/
```

Inside an **`[MCPFS]`** `tools/` voxel on Linux, click **`▶`** on any executable tool script to inspect `--help` and run it in your terminal.
