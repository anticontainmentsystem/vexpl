# MCP Filesystem Mounting (Windows & Linux)

VEXPL can mount Model Context Protocol (MCP) servers as local directories (`tools/`, `resources/`, `skills/`) so they can be browsed as folders and tools can be inspected or run from the UI.

---

## Windows: `Xopoko/mcpmount` + WinFsp 2.x

`openai/mcpfs` is Linux-only (FUSE 3 / `virtio-fs`). On Windows, VEXPL uses [Xopoko/mcpmount](https://github.com/Xopoko/mcpmount) with WinFsp 2.x to mount MCP servers as drive letters (e.g. `M:\`) or new NTFS folders containing `tools\*.exe` executables.

### Prerequisites
Open `⚡ AI & MCP` (`Ctrl+Shift+A`) in VEXPL on Windows:
1. **WinFsp 2.x**: Click `Install WinFsp (winget)` (runs `winget install --id WinFsp.WinFsp -e`) or install from [winfsp.dev](https://winfsp.dev/rel/).
2. **`mcpmount.exe` + `mcpfs.exe`**: Click `Download mcpmount` to download the Windows x64 release into `<config_dir>/tools/mcpmount/` with both `mcpmount.exe` and `mcpfs.exe` in the same folder.

### Mounting HTTP or Local Stdio Servers
Click `Mount MCP Server…` (or `Mount` next to a detected MCP server config from Antigravity, Gemini CLI, Claude, Codex, Cursor, or Windsurf):
- **Mount Target**: An unused drive letter (`M:`) or a new NTFS folder path that does not already exist (WinFsp creates and removes the mount folder).
- **Remote HTTP / SSE**: e.g. `https://developers.openai.com/mcp` -> `mcpmount.exe mount <URL> <TARGET>`.
- **Local Stdio**: e.g. `npx`, `uvx`, `python` with arguments -> `mcpmount.exe mount <TARGET> --server <name> stdio:// --command <cmd> <args...>`.

### Browsing, Running Tools & Unmounting
- Active mounts are tagged `[MCPMOUNT]`; click `Open Root` to open the mounted drive or folder in VEXPL.
- Inside `tools\`, click `▶` on an `.exe` tool to run it with `--help` in PowerShell.
- Click `Unmount` to run `mcpmount unmount <PID>`. Closing VEXPL also unmounts sessions started by VEXPL.

---

## Linux: OpenAI `mcpfs` (FUSE 3 & `virtio-fs`) + Virtual Folders

On Linux (including Ubuntu under WSL 2), the Virtual Folders Manager (`File → Virtual Folders…` or `⚡ AI & MCP`) supports:

| Mode | Underlying Tool | Use Case |
| :--- | :--- | :--- |
| MCPFS (FUSE) | `mcpfs-fusefs mount <url> <mountpoint>` (or `stdio:// <mountpoint> -- <cmd>`) | Mount remote HTTP or local `stdio://` MCP servers as read-only Linux directories (`tools/`, `resources/`, `skills/`). Searched in `PATH`, `~/.local/bin`, and `~/.cargo/bin`. |
| MCPFS (`virtio-fs`) | `mount -t virtiofs <tag> <mountpoint>` | Mount an `mcpfs-virtiofs` host device inside a Linux VM or sandbox |
| FUSE Merged Overlay | `fuse-overlayfs` | Merge multiple directories into one virtual folder |
| FUSE Bind Mirror | `bindfs` | Mirror a source folder at another path |
| `virtio-fs` Host Share | `mount -t virtiofs` | Mount host shares inside a VM |
| Symlink Virtual Folder | POSIX symlinks | Group scattered folders or files into one directory |

### Building `openai/mcpfs` on Ubuntu / WSL 2
```bash
sudo apt-get install -y libssl-dev pkg-config fuse3
git clone --depth 1 https://github.com/openai/mcpfs.git
cd mcpfs && cargo build --workspace --locked --release
mkdir -p ~/.local/bin
cp target/release/mcpfs-fusefs target/release/mcpfs-virtiofs ~/.local/bin/
```

Inside an `[MCPFS]` `tools/` folder on Linux, click `▶` on an executable tool script to inspect `--help` or run it in a terminal.
