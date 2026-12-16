# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.4.x-beta` | Yes |
| `< 0.4.0` | Upgrade to latest beta |

---

## Security Model

- **Encrypted Secrets Vault**:
  - Windows: Encrypted at rest using Windows DPAPI (`ProtectedData::Protect`, `DataProtectionScope::CurrentUser`).
  - Linux: Encrypted at rest using OpenSSL `AES-256-CBC` + `PBKDF2` (200,000 iterations) with a `0600` user-only keyfile.
  - Exporting to `.env` updates `.gitignore` first so `.env` is ignored; `.env.example` writes key names only.
  - Factory Reset keeps the Secrets Vault intact by default unless the wipe checkbox is explicitly checked.
- **Loopback-Only AI Agent Bridge**:
  - The local HTTP onboarding and event bridge binds to `127.0.0.1:47821` (never `0.0.0.0`), so it is only reachable from the local machine.
- **Watchdog Manager**:
  - Monitors sensitive file patterns (`.env`, `*.pem`, `*.key`, `.mcp.json`, `.git/config`, SSH keys), permission changes (`PERM`), multi-agent write collisions, high-frequency write hotspots, and user-protected folders.
- **Update Verification**:
  - The in-app update checker downloads release assets from GitHub Releases and verifies their SHA-256 checksum against `SHA256SUMS.txt` before launching the installer or replacing the AppImage.

---

## Reporting a Vulnerability

If you find a security issue in VEXPL (for example, in Secrets Vault encryption, archive extraction path handling, MCP mount invocation, update verification, or the loopback Agent Bridge):

1. Do not open a public GitHub issue with exploit details.
2. Use GitHub's Private Vulnerability Reporting ("Security → Report a vulnerability" on the repository page) or contact the maintainers via GitHub.
3. Include steps to reproduce, affected OS/version, and any suggested fix.

We aim to acknowledge reports within 72 hours.
