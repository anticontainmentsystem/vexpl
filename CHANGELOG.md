# Changelog

All notable changes to **VEXPL** are documented here.

## `v0.4.3-beta` — Prominent Update CTA & Self-Healing Legacy Linux GPU Fallback

- **Prominent Full-Width Update CTA Button**: Moved **`✦ DOWNLOAD & VERIFY vX.Y.Z`** to a full-width glowing button right under the hero banner (never clipped in the footer at any DPI), with auto-sized modal height and an explicit status banner if an OS package is still uploading.
- **Self-Healing Legacy Linux GPU Fallback (`voxel-linux`)**: Automatically detects startup GPU crashes on older OpenGL 3.3 drivers (e.g. NVIDIA `NVA8`/`nouveau`, Intel HD 3000/4000, Mesa 21.x without `GL_EXT_texture_shadow_lod`) via the `.vexpl_booting` sentinel and switches to Mesa `llvmpipe` software rendering automatically on the next launch (persisted in `.vexpl_software_gpu`, resettable via `--hardware-gpu` or Factory Reset; manual `--software-render` flag also supported).

---

## `v0.4.2-beta` — Centered Update Center & Universal OS Hardening

- **Centered & Clipped Holographic Update Center**: Locked modal width (`580px`), symmetric `INSTALLED ──✦──▶ LATEST` version cards, cleanly clipped light-sheen sweep, and wrapped release notes so nothing drifts off-center at any DPI.
- **Universal OS Hardening ("Any Computer on Earth")**: Zero-panic embedded font fallback + Linux `fontconfig` (`fc-match`) + Windows `%WINDIR%`, zero-console Windows release subsystem, safe `1280×720` native Linux startup sizing, `curl`/`wget`/`python3`/PowerShell updater fallbacks, `<config_dir>/crash.log` panic hook, and minimal-dependency `-Zxz` `.deb` packaging.

---

## `v0.4.1-beta` — Fancy Update Center & Universal Linux Compatibility

- **✦ Fancy Holographic VEXPL Update Center (`Help → ✦ Check for Updates…`)**:
  - Animated sharp-90° holographic hero banner with sweeping light sheen, optical-pipe energy orb gliding from `INSTALLED` → `LATEST`, celebratory diamond sparkles when a new release unlocks, and a subtle breathing **`✦ UPDATE vX.Y.Z`** pill in the menu bar only when an update is available.
  - Cryptographic **SHA-256 verification** against `SHA256SUMS.txt` (`■ SHA-256 VERIFIED` emerald shield) before launching Windows `Setup.exe`, upgrading Linux `.AppImage` in place, or opening a terminal for Linux `.deb` installation.
  - Persisted `auto_check_updates = true` in `vexpl.conf` (1 lightweight read-only check 4s after launch, zero telemetry).
- **Universal Linux glibc 2.31 Build**: Linux `.deb` and `.AppImage` releases now compile inside `ubuntu:20.04` (glibc 2.31), eliminating `GLIBC_2.35`/`2.38`/`2.39` errors on Debian 11/12, Ubuntu 20.04/22.04, Linux Mint, Pop!_OS, and all newer distros.

---

## `v0.4.0-beta` — Public Beta & Packaged Installers Milestone

### Live Agent IDE (`⤢ IDE`)
- **Zero-Dependency Live Syntax Highlighting** (`crates/voxel-core/src/ui/syntax.rs`): Real-time dark-studio highlighting inside both the side-panel editor and full IDE window for Rust, Python, JavaScript/TypeScript, JSON, TOML/YAML/CONF/INI/`.env`, Markdown, and Shell/PowerShell.
- **Multi-File Open Tabs**: Switch cleanly between agent-touched and manually opened files without losing unsaved edits, live diff hunks, or scroll focus (`×` close button + agent color indicator per tab).
- **Gutter Diff Markers & Side-by-Side Split Diff (`⫼ Split`)**: Live green `+` / amber `~` markers right beside line numbers in Code view, alongside unified `⇄ Live Diff` and side-by-side Before/After `⫼ Split` diff.
- **Auto-Scroll to Exact Edited Line**: Automatically scrolls straight to the first changed line on agent edits, with a clickable `↓ L{line}` jump button.

### Settings Persistence, 1-Step Rollback & Emergency Factory Reset
- **Full Settings Persistence (`vexpl.conf`)**: Persists workspace root, recent roots, panel open states & widths, widget visibility & order, Live Telemetry Console, Follow AI / Auto-Turn / Follow Agent Edits, System Folders / Symlinks / Direct-Only mode, RustyFiles accent match, and cache settings on change and on clean exit.
- **1-Step "Last Good Settings" Rollback (`vexpl.conf.prev` / `Ctrl+Alt+Shift+Z`)**: Maintains strictly one previous snapshot before the latest changed setting; 1-click live revert from `File` or `Help` menu (no restart required).
- **Vault-Safe Factory Reset (`Ctrl+Alt+Shift+Backspace`)**: Resets settings, hotkeys, custom rules, Watchdog, agents, and default cache back to factory defaults while keeping your **Encrypted Secrets Vault protected by default** (opt-in unchecked checkbox to wipe Vault).
- **Emergency Startup Recovery**: Automatic `.vexpl_booting` startup crash sentinel (opens the Startup Recovery modal automatically if a previous launch crashed or hung) + CLI recovery flags (`--safe-mode`, `--revert-settings`, `--factory-reset`) and dedicated Safe Mode Recovery shortcuts in installers.

### Scan Safety, Above-Root Stub & Live-Verified MCP Mounts
- **Instant Scan Cancel (`✕ Stop` / `✕ Cancel`) & Huge-Folder Safety Cap**: Cancel any running scan immediately via `AtomicBool` right from the `SCANNING…` pill or first-scan overlay, plus a 25,000-folder safety cap.
- **Labeled Above-Root Parent Stub (`↓`) & WSL Drive-Root Guard**: Renders a crisp 90° `PARENT ABOVE ROOT` nameplate on the violet stub beneath Root, debounces clicks while scanning, and guards WSL Windows drive mounts (`/mnt/c`, `/mnt/d`, `/mnt`, `/media`) with the Drive-Root Safety Confirmation modal.
- **End-to-End Verified MCP Mounts (Windows & Linux)**: Tested live on Windows (`WinFsp 2.2` + `Xopoko/mcpmount v0.3.2`) and Linux WSL 2 (`openai/mcpfs` `mcpfs-fusefs` + `/dev/fuse` + `fusermount3`); added `~/.local/bin` & `~/.cargo/bin` discovery, `stdio:// -- <cmd>` support, and stderr fast-fail diagnostics in `voxel-linux`.

### Packaging, CI & Open-Source Public Beta Readiness
- **Automated GitHub Actions CI & Release Pipeline** (`.github/workflows/ci.yml`, `.github/workflows/release.yml`): Cross-OS `cargo test` + automated release builds for **Windows NSIS Setup `.exe` + Portable `.zip`** and **Linux `.deb` + `.AppImage`** with `SHA256SUMS.txt`.
- **Complete Public Documentation & Community Templates**: Added `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, GitHub Issue/PR templates, `docs/GETTING_STARTED.md`, `docs/SETTINGS_AND_RECOVERY.md`, `docs/ARCHITECTURE.md`, and dynamic version/action counts across UI & In-App Help (`64` rebindable actions).

---

## `v0.3.0-alpha` — Alpha Release Milestone

### 3D Spatial Explorer & Live Activity
- 6-sided interactive voxel folders (`Front`, `Back`, `Left`, `Right`, `Top`, `Bottom`) with folder names on all 6 faces, translucent refractive 90° glass pipes on a fixed straight-ahead camera, and clickable violet Above-Root Parent Stub (`↓`).
- Live 3D in-pipe 3-orb comet trains, multi-hop **`⌖ Follow AI` (`Alt+F`)** pipe riding, **`↻ Auto-Turn Face` (`Alt+T`)**, illuminated 3D side panels, exact active-file highlights directly on 3D voxel faces, Out-of-Root AI Radar pills, floating 3D callouts, and VEXPL-owned Live Telemetry Console (`Alt+L`).
- Decluttered top toolbar and rearrangeable Right-Side Widgets Panel (`Guide` default top, `Live Controls`, `Alerts`, `Pan Minimap`).
- Root-Up Watchdog Manager (`Ctrl+Shift+W`), modular `crates/voxel-core/src/ui/` architecture, neutral 3-letter multi-agent callsigns (`[AGY]`, `[CLD]`, `[CDX]`, etc.), 2-Side Universal AI Onboarding, AI Markdown Studio, Encrypted Secrets Vault (Windows DPAPI & Linux OpenSSL AES-256), Opt-In Cache Manager, and optional RustyFiles integration.
