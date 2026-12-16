# VEXPL Encrypted Secrets Vault

The **Secrets Vault** (`■ Vault` in the top toolbar / **`■ Secrets Vault`** tab) is strictly dedicated to managing **Git tokens, `.env` variables, AI API keys, and MCP credentials** — completely separate from the AI Markdown Scanner & Editor.

---

## Encryption at Rest

Secrets are **never** stored in plaintext in VEXPL's vault (`<config_dir>/vault/secrets.vexplvault`):

| Platform | Encryption Backend |
| :--- | :--- |
| **Windows** | **Windows DPAPI** (`System.Security.Cryptography.ProtectedData`, `DataProtectionScope.CurrentUser`) — AES-256 encryption bound to your Windows user profile |
| **Linux** | **OpenSSL AES-256-CBC + PBKDF2** (`200,000` iterations, random salt) using an owner-only `0600` 256-bit keyfile in `<config_dir>/vault/.vault.key` (directory `0700`) |

All secret values are masked by default in the UI (`sk-p••••••9a2f`) until you click **`Show`** on a specific key.

---

## Folder Secret Safety Audit & `.gitignore` Leak Guard

Whenever you focus any voxel folder, VEXPL audits it for common secret-leak risks:
- Detects `.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `id_rsa`, `id_ed25519`, `secrets.json`, and `credentials.json`.
- Walks up to the Git repo root to verify whether `.env` is ignored in `.gitignore`.
- If `.env` exists and is **not** ignored, displays a red **`UNPROTECTED!`** warning with a 1-click **`▸ Shield .env in .gitignore`** action (appending `.env`, `.env.*`, `!.env.example`, `*.pem`, `*.key`, and `secrets.json` without touching your existing rules).

---

## `.env` Workflow Actions

- **`▸ Import .env`**: Reads `KEY=VALUE` pairs from the focused folder's `.env`, automatically classifies them (`AI & LLM`, `Git & Auth`, `MCP & Agents`, `Project .env`), and encrypts them into your Vault.
- **`▸ Export Checked -> .env`** (or **`Export All -> .env`**): Writes selected Vault keys into the focused folder's `.env` and **automatically shields `.env` in `.gitignore`** first so credentials are never accidentally committed.
- **`▸ .env.example`**: Generates a commit-safe `.env.example` containing **key names only** (zero secret values).
