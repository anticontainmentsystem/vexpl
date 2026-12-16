# Contributing to VEXPL

Thank you for your interest in contributing to **VEXPL**! We welcome bug reports, documentation improvements, platform testing, and pull requests from everyone.

---

## Core Design Principles

Before opening a PR, please keep VEXPL's core standards in mind:

1. **Tidy, Organized, Clean**: The top toolbar stays uncluttered (only search, watcher status, and panel/modal openers). Controls live inside their dedicated widgets or menus.
2. **Sharp 90° Visual Identity**: VEXPL uses crisp 90° geometry (`CornerRadius::ZERO`) across all panels, cards, pipes, and modals—avoid rounded pill widgets or tofu-prone color emoji in UI labels.
3. **Neutral Multi-Agent Support**: VEXPL treats all AI IDEs, CLI harnesses, frameworks, and local runtimes equally—never favor a single provider. Every harness works via Side 1 (self-onboarding over localhost HTTP) and Side 2 (deterministic hooks).
4. **Windows + Linux Parity**: Both `voxel-windows` and `voxel-linux` are first-class targets. Platform-specific OS code belongs behind the `PlatformAdapter` trait in `crates/voxel-windows` or `crates/voxel-linux`.
5. **User Control & Zero Clutter**: Caching is strictly OFF by default, Secrets Vault stays encrypted at rest and protected during Factory Reset unless explicitly wiped, and no machine-specific paths are ever committed.

---

## Local Development Setup

### Prerequisites
- **Rust** (`stable` toolchain via [rustup](https://rustup.rs/))
- **Linux additional packages** (Ubuntu/Debian):
  ```bash
  sudo apt-get install -y libasound2-dev libudev-dev libx11-dev libxcursor-dev \
    libxi-dev libxrandr-dev libwayland-dev libxkbcommon-dev pkg-config openssl
  ```

### Running & Testing

```bash
# Run shared unit & integration tests (Vault encryption, Watchdog, Settings, Callsigns)
cargo test -p voxel-core

# Build & run on Windows
cargo run -p voxel-windows

# Build & run on Linux (or WSLg)
cargo run -p voxel-linux
```

---

## Pull Request Checklist

- [ ] `cargo test -p voxel-core` passes with zero failures.
- [ ] Both `cargo check -p voxel-windows` and `cargo check -p voxel-linux` (or CI) pass with **0 errors and 0 warnings**.
- [ ] No hardcoded usernames or local paths (`C:\Users\...`, `/home/...`) anywhere in code or docs.
- [ ] Relevant docs (`README.md`, `CHANGELOG.md`, `docs/*.md`, and In-App Help `F1`) are updated for user-facing changes.
- [ ] UI changes follow VEXPL's sharp 90° dark-studio design and keep the toolbar uncluttered.
