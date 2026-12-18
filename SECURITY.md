# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.9.x-beta` | Yes |
| `< 0.9.0` | Upgrade to latest beta |

---

## Security Model

- **Encrypted Secrets Vault**:
  - Windows: Encrypted at rest using Windows DPAPI (`ProtectedData::Protect`, `DataProtectionScope::CurrentUser`).
  - Linux: Encrypted at rest using OpenSSL `AES-256-CBC` + `PBKDF2` (200,000 iterations) with a keyfile and vault file created atomically with `0600` user-only permissions.
  - Exporting to `.env` updates `.gitignore` first so `.env` is ignored and properly quotes/escapes special characters; `.env.example` writes key names only.
  - Factory Reset keeps the Secrets Vault intact by default unless the wipe checkbox is explicitly checked.
- **Loopback-Default AI Agent & Widget Bridge + Opt-In Bearer LAN Bridge**:
  - The local HTTP onboarding, search, widget, and event bridge binds strictly to loopback (`127.0.0.1:47821..47831`) by default, reachable only from the local machine.
  - Wildcard CORS (`Access-Control-Allow-Origin: *`) is disabled, and the unauthenticated loopback bridge validates `Host` and `Origin` headers to block cross-origin browser CSRF and DNS-rebinding attacks.
  - An optional multi-machine LAN listener (`0.0.0.0:47835..47845`) is **disabled by default**. When explicitly enabled by the user in `AI & MCP`, every request requires a constant-time verified `Authorization: Bearer <token>` header (`401 Unauthorized` otherwise), with 1-click token rotation. Stopping or resetting settings immediately shuts down the live LAN listener.
- **Custom Widget Sandboxing & Archive Validation**:
  - Imported `.zip` / `.vexplwidget` archives have every entry path validated before extraction to block Zip-Slip directory traversal.
  - Companion widget scripts are never auto-executed, must resolve inside the widget's own directory after symlink canonicalization, and are launched with platform-native single-quote escaping.
  - Widget `OpenUrl` actions allow only `http://` and `https://` URLs, and wallpaper paths reject UNC/SMB network paths (`\\server\share`) to prevent outbound credential leaks.
- **Watchdog Manager & Machine Monitors**:
  - Monitors sensitive file patterns (`.env`, `*.pem`, `*.key`, `.mcp.json`, `.git/config`, SSH keys), permission changes (`PERM`), multi-agent write collisions, high-frequency write hotspots, and user-protected folders, plus a read-only `Machine Watchdogs` inspector showing active local bridges, hooks, mount daemons, file watchers, and OS monitors.
- **Update Verification**:
  - The in-app update checker downloads release assets from GitHub Releases and verifies their SHA-256 checksum against `SHA256SUMS.txt` before launching the installer or replacing the AppImage.

---

## Reporting a Vulnerability

If you find a security issue in VEXPL (for example, in Secrets Vault encryption, archive extraction path handling, MCP mount invocation, update verification, or the loopback Agent Bridge):

1. Do not open a public GitHub issue with exploit details.
2. Use GitHub's Private Vulnerability Reporting ("Security → Report a vulnerability" on the repository page) or contact the maintainers via GitHub.
3. Include steps to reproduce, affected OS/version, and any suggested fix.

We aim to acknowledge reports within 72 hours.
