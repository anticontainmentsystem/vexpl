# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.4.x-beta` | Yes |
| `< 0.4.0` | Upgrade to latest beta |

---

## Security Architecture Highlights

- **Encrypted Secrets Vault**:
  - **Windows**: Encrypted at rest using native Windows DPAPI (`ProtectedData::Protect`, `DataProtectionScope::CurrentUser`).
  - **Linux**: Encrypted at rest using OpenSSL `AES-256-CBC` + `PBKDF2` (200,000 iterations) with a `0600` user-only keyfile.
  - Exporting to `.env` automatically shields `.gitignore` against accidental commits, and `.env.example` contains key names only (zero values).
  - Factory Reset keeps the Secrets Vault intact by default unless the user explicitly checks the irreversible wipe option.
- **Loopback-Only AI Agent Bridge**:
  - The local HTTP onboarding & event bridge binds strictly to `127.0.0.1:47821` (never `0.0.0.0`) so it is unreachable from remote networks.
- **Root-Up Watchdog Manager**:
  - Monitors sensitive file patterns (`.env`, `*.pem`, `*.key`, `.mcp.json`, `.git/config`, SSH keys), permission changes (`PERM`), multi-agent write collisions, runaway write loops, and user-protected folders.

---

## Reporting a Vulnerability

If you discover a security vulnerability in VEXPL (for example, in Secrets Vault encryption, archive extraction path traversal, MCP mount invocation, or the loopback Agent Bridge):

1. **Do not open a public GitHub issue** with exploit details.
2. Use GitHub's **Private Vulnerability Reporting** ("Security → Report a vulnerability" on the repository page) or contact the maintainers directly via GitHub.
3. Include steps to reproduce, affected OS/version, and any suggested fix.

We aim to acknowledge security reports within 72 hours and release a fix promptly.
