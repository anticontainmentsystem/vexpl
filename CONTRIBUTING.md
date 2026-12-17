# Contributing to VEXPL

Bug reports, documentation fixes, platform testing, and pull requests are welcome.

---

## Design Guidelines

1. **Uncluttered Top Bar**: Keep the top toolbar limited to search, watcher status, and panel/modal buttons. Other controls belong in their widgets or menus.
2. **Sharp 90° UI Geometry**: Panels, cards, pipes, and dialogs use `CornerRadius::ZERO`. Avoid rounded pill buttons or color emoji in UI labels.
3. **Neutral Multi-Agent Support**: All AI IDEs, CLI harnesses, frameworks, and local runtimes are treated equally. Do not favor a single provider.
4. **Windows + Linux Parity**: Both `voxel-windows` and `voxel-linux` are supported targets. OS-specific code belongs behind the `PlatformAdapter` trait in `crates/voxel-windows` or `crates/voxel-linux`.
5. **Safe Defaults**: Caching is off by default, the Secrets Vault remains encrypted at rest and is kept intact during Factory Reset unless explicitly checked, and no machine-specific paths should be committed.

---

## Local Development Setup

### Prerequisites
- Rust (`stable` toolchain via [rustup](https://rustup.rs/))
- Linux development packages (Ubuntu/Debian):
  ```bash
  sudo apt-get install -y libasound2-dev libudev-dev libx11-dev libxcursor-dev \
    libxi-dev libxrandr-dev libwayland-dev libxkbcommon-dev pkg-config openssl
  ```

### Running & Testing

```bash
# Run unit and integration tests (Vault, Watchdog, Settings/Tabs, Search, Agent Bridge/LAN, Terminal, Previews, Archives, Callsigns, Updater)
cargo test -p voxel-core

# Build and run on Windows
cargo run -p voxel-windows

# Build and run on Linux (or WSLg)
cargo run -p voxel-linux
```

---

## Pull Request Checklist

- [ ] `cargo test -p voxel-core` passes.
- [ ] `cargo check -p voxel-windows` and `cargo check -p voxel-linux` (or CI) pass with 0 errors and 0 warnings.
- [ ] No hardcoded usernames or local machine paths (`C:\Users\...`, `/home/...`) in code or docs.
- [ ] Relevant docs (`README.md`, `CHANGELOG.md`, `docs/*.md`, and In-App Help `F1`) are updated for user-facing changes.
- [ ] UI changes use `CornerRadius::ZERO` and keep the top toolbar minimal.
