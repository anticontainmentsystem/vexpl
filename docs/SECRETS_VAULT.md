# Encrypted Secrets Vault

The Secrets Vault (`■ Vault` tab in the Left Operations Panel, `Ctrl+Alt+V`, or `View → Encrypted Secrets Vault`) stores Git tokens, `.env` variables, AI API keys, and MCP credentials separately from the Markdown Scanner & Editor.

---

## Encryption at Rest

Secrets are stored encrypted in `<config_dir>/vault/secrets.vexplvault`:

| Platform | Encryption Backend |
| :--- | :--- |
| Windows | Windows DPAPI (`System.Security.Cryptography.ProtectedData`, `DataProtectionScope.CurrentUser`) bound to the current Windows user profile |
| Linux | OpenSSL `AES-256-CBC` + `PBKDF2` (200,000 iterations, random salt) using an owner-only `0600` 256-bit keyfile in `<config_dir>/vault/.vault.key` (directory `0700`) |

Secret values are masked by default in the UI (`sk-p••••••9a2f`) until you click `Show` on an entry.

---

## Folder Secret Audit & `.gitignore` Check

When a folder is focused, VEXPL checks it for common credential files:
- Detects `.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa`, `id_ed25519`, `secrets.json`, and `credentials.json`.
- Checks the Git repository root `.gitignore` to see whether `.env` is ignored.
- If `.env` exists and is not ignored, shows an `UNPROTECTED!` warning with a `Shield .env in .gitignore` button that appends `.env`, `.env.*`, `!.env.example`, `*.pem`, `*.key`, and `secrets.json` without removing existing rules.

---

## `.env` Actions

- `Import .env`: Reads `KEY=VALUE` entries from the focused folder's `.env`, categorizes them (`AI & LLM`, `Git & Auth`, `MCP & Agents`, `Project .env`), and saves them to the Vault.
- `Export Checked -> .env` / `Export All -> .env`: Writes selected Vault entries into the focused folder's `.env` and updates `.gitignore` first so `.env` is ignored.
- `.env.example`: Generates a `.env.example` file with key names only (no secret values).
