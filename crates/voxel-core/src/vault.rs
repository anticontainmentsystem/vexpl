use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const VAULT_MAGIC: &str = "VEXPL_VAULT_V1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretGroup {
    AiApiKeys,
    GitAndSsh,
    McpAndAgents,
    ProjectEnv,
}

pub const ALL_SECRET_GROUPS: [SecretGroup; 4] = [
    SecretGroup::AiApiKeys,
    SecretGroup::GitAndSsh,
    SecretGroup::McpAndAgents,
    SecretGroup::ProjectEnv,
];

impl SecretGroup {
    pub fn as_str(self) -> &'static str {
        match self {
            SecretGroup::AiApiKeys => "ai",
            SecretGroup::GitAndSsh => "git",
            SecretGroup::McpAndAgents => "mcp",
            SecretGroup::ProjectEnv => "env",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SecretGroup::AiApiKeys => "AI & LLM",
            SecretGroup::GitAndSsh => "Git & Auth",
            SecretGroup::McpAndAgents => "MCP & Agents",
            SecretGroup::ProjectEnv => "Project .env",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ai" => SecretGroup::AiApiKeys,
            "git" => SecretGroup::GitAndSsh,
            "mcp" => SecretGroup::McpAndAgents,
            _ => SecretGroup::ProjectEnv,
        }
    }

    pub fn infer_for_key(key: &str) -> Self {
        let up = key.to_ascii_uppercase();
        if up.contains("OPENAI")
            || up.contains("ANTHROPIC")
            || up.contains("CLAUDE")
            || up.contains("GEMINI")
            || up.contains("GOOGLE_API")
            || up.contains("HF_")
            || up.contains("HUGGING")
            || up.contains("OLLAMA")
            || up.contains("GROQ")
            || up.contains("DEEPSEEK")
            || up.contains("OPENROUTER")
        {
            SecretGroup::AiApiKeys
        } else if up.contains("GIT")
            || up.contains("GH_")
            || up.contains("SSH")
            || up.contains("NPM_")
            || up.contains("CARGO_")
        {
            SecretGroup::GitAndSsh
        } else if up.contains("MCP") || up.contains("AGENT") {
            SecretGroup::McpAndAgents
        } else {
            SecretGroup::ProjectEnv
        }
    }
}

#[derive(Debug, Clone)]
pub struct SecretEntry {
    pub key: String,
    pub value: String,
    pub group: SecretGroup,
    pub note: String,
    pub updated_ms: i64,
}

impl SecretEntry {
    pub fn masked_value(&self) -> String {
        let chars: Vec<char> = self.value.chars().collect();
        if chars.len() <= 8 {
            "••••••••".to_string()
        } else {
            let head: String = chars[..3].iter().collect();
            let tail: String = chars[chars.len() - 4..].iter().collect();
            format!("{head}••••••{tail}")
        }
    }
}

pub fn vault_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("vault")
}

pub fn vault_file_path(config_dir: &Path) -> PathBuf {
    vault_dir(config_dir).join("secrets.vexplvault")
}

pub fn encryption_backend_label() -> &'static str {
    #[cfg(windows)]
    {
        "Windows DPAPI (CurrentUser AES-256)"
    }
    #[cfg(not(windows))]
    {
        "OpenSSL AES-256-CBC + PBKDF2 (0600 key)"
    }
}

fn escape_field(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "")
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn serialize_entries(entries: &[SecretEntry]) -> String {
    let mut out = String::from(VAULT_MAGIC);
    out.push('\n');
    for e in entries {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            escape_field(&e.key),
            escape_field(&e.value),
            e.group.as_str(),
            escape_field(&e.note),
            e.updated_ms
        ));
    }
    out
}

fn deserialize_entries(text: &str) -> Result<Vec<SecretEntry>, String> {
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return Ok(Vec::new());
    };
    if header.trim() != VAULT_MAGIC {
        return Err("Invalid or corrupt VEXPL vault format".to_string());
    }
    let mut out = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 5 {
            continue;
        }
        out.push(SecretEntry {
            key: unescape_field(parts[0]),
            value: unescape_field(parts[1]),
            group: SecretGroup::from_str(parts[2]),
            note: unescape_field(parts[3]),
            updated_ms: parts[4].trim().parse::<i64>().unwrap_or(0),
        });
    }
    Ok(out)
}

/* ---------------- OS-Native Encryption Layer ---------------- */

#[cfg(windows)]
fn encrypt_and_write(config_dir: &Path, plaintext: &str) -> Result<(), String> {
    let vdir = vault_dir(config_dir);
    fs::create_dir_all(&vdir)
        .map_err(|e| format!("Could not create vault folder {}: {e}", vdir.display()))?;
    let vfile = vault_file_path(config_dir);
    let escaped_path = vfile.to_string_lossy().replace('\'', "''");

    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         Add-Type -AssemblyName System.Security; \
         $plain = [Console]::In.ReadToEnd(); \
         $bytes = [System.Text.Encoding]::UTF8.GetBytes($plain); \
         $enc = [System.Security.Cryptography.ProtectedData]::Protect($bytes, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser); \
         [System.IO.File]::WriteAllBytes('{escaped_path}', $enc)"
    );

    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Could not launch Windows DPAPI encryptor: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(plaintext.as_bytes())
            .map_err(|e| format!("Failed writing vault data to DPAPI: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("DPAPI wait failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Windows DPAPI encryption failed: {}", err.trim()));
    }
    Ok(())
}

#[cfg(windows)]
fn read_and_decrypt(config_dir: &Path) -> Result<Option<String>, String> {
    let vfile = vault_file_path(config_dir);
    if !vfile.is_file() {
        return Ok(None);
    }
    let escaped_path = vfile.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         Add-Type -AssemblyName System.Security; \
         $enc = [System.IO.File]::ReadAllBytes('{escaped_path}'); \
         $dec = [System.Security.Cryptography.ProtectedData]::Unprotect($enc, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser); \
         [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         [Console]::Out.Write([System.Text.Encoding]::UTF8.GetString($dec))"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not launch Windows DPAPI decryptor: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Windows DPAPI decryption failed: {}", err.trim()));
    }
    let text = String::from_utf8(out.stdout)
        .map_err(|e| format!("Vault UTF-8 decode failed: {e}"))?;
    Ok(Some(text))
}

#[cfg(not(windows))]
fn ensure_linux_vault_key(config_dir: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::PermissionsExt;
    let vdir = vault_dir(config_dir);
    fs::create_dir_all(&vdir)
        .map_err(|e| format!("Could not create vault folder {}: {e}", vdir.display()))?;
    let _ = fs::set_permissions(&vdir, fs::Permissions::from_mode(0o700));
    let key_path = vdir.join(".vault.key");
    if !key_path.is_file() {
        use std::os::unix::fs::OpenOptionsExt;
        let out = Command::new("openssl")
            .args(["rand", "-hex", "32"])
            .output()
            .map_err(|e| format!("OpenSSL is required for Linux vault encryption (`sudo apt install openssl`): {e}"))?;
        if !out.status.success() {
            return Err("OpenSSL failed generating vault key".to_string());
        }
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&key_path)
            .map_err(|e| format!("Could not create vault key with 0600 permissions: {e}"))?;
        f.write_all(&out.stdout)
            .map_err(|e| format!("Could not write vault key: {e}"))?;
        let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
    }
    Ok(key_path)
}

#[cfg(not(windows))]
fn encrypt_and_write(config_dir: &Path, plaintext: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let key_path = ensure_linux_vault_key(config_dir)?;
    let vfile = vault_file_path(config_dir);
    // Pre-create encrypted vault file with mode 0600 before OpenSSL writes to prevent 0644 window
    if !vfile.exists() {
        use std::os::unix::fs::OpenOptionsExt;
        let _ = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .mode(0o600)
            .open(&vfile);
    }
    let mut child = Command::new("openssl")
        .args([
            "enc",
            "-aes-256-cbc",
            "-pbkdf2",
            "-iter",
            "200000",
            "-salt",
            "-pass",
            &format!("file:{}", key_path.display()),
            "-out",
            &vfile.to_string_lossy(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed launching openssl: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(plaintext.as_bytes())
            .map_err(|e| format!("Failed writing vault data to openssl: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("openssl wait failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Vault encryption failed: {}", err.trim()));
    }
    let _ = fs::set_permissions(&vfile, fs::Permissions::from_mode(0o600));
    Ok(())
}

#[cfg(not(windows))]
fn read_and_decrypt(config_dir: &Path) -> Result<Option<String>, String> {
    let vfile = vault_file_path(config_dir);
    if !vfile.is_file() {
        return Ok(None);
    }
    let key_path = vault_dir(config_dir).join(".vault.key");
    if !key_path.is_file() {
        return Err("Linux vault key missing (.vault.key)".to_string());
    }
    let out = Command::new("openssl")
        .args([
            "enc",
            "-d",
            "-aes-256-cbc",
            "-pbkdf2",
            "-iter",
            "200000",
            "-pass",
            &format!("file:{}", key_path.display()),
            "-in",
            &vfile.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("Failed launching openssl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Vault decryption failed: {}", err.trim()));
    }
    let text = String::from_utf8(out.stdout)
        .map_err(|e| format!("Vault UTF-8 decode failed: {e}"))?;
    Ok(Some(text))
}

pub fn load_vault(config_dir: &Path) -> Result<Vec<SecretEntry>, String> {
    match read_and_decrypt(config_dir)? {
        Some(text) => deserialize_entries(&text),
        None => Ok(Vec::new()),
    }
}

pub fn save_vault(config_dir: &Path, entries: &[SecretEntry]) -> Result<(), String> {
    let serialized = serialize_entries(entries);
    encrypt_and_write(config_dir, &serialized)
}

pub fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/* ---------------- Folder Secret Safety Audit & .env Sync ---------------- */

#[derive(Debug, Clone, Default)]
pub struct FolderSecretAudit {
    pub has_dotenv: bool,
    pub has_dotenv_example: bool,
    pub has_gitignore: bool,
    pub dotenv_ignored_by_git: bool,
    pub sensitive_files: Vec<String>,
    pub dotenv_key_count: usize,
}

pub fn audit_folder_secrets(dir: &Path) -> FolderSecretAudit {
    let mut audit = FolderSecretAudit::default();
    let dotenv_path = dir.join(".env");
    if dotenv_path.is_file() {
        audit.has_dotenv = true;
        if let Ok(txt) = fs::read_to_string(&dotenv_path) {
            audit.dotenv_key_count = txt
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    !t.is_empty() && !t.starts_with('#') && t.contains('=')
                })
                .count();
        }
    }
    audit.has_dotenv_example = dir.join(".env.example").is_file();

    // Check .gitignore in dir or parent repo root
    let mut cur = dir.to_path_buf();
    for _ in 0..5 {
        let gi = cur.join(".gitignore");
        if gi.is_file() {
            audit.has_gitignore = true;
            if let Ok(txt) = fs::read_to_string(&gi) {
                for raw in txt.lines() {
                    let l = raw.trim();
                    if l == ".env" || l == ".env*" || l == "*.env" || l == "/.env" {
                        audit.dotenv_ignored_by_git = true;
                        break;
                    }
                }
            }
            if audit.dotenv_ignored_by_git {
                break;
            }
        }
        if cur.join(".git").exists() || !cur.pop() {
            break;
        }
    }

    if let Ok(rd) = fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            let is_sensitive = lower == ".env"
                || (lower.starts_with(".env.") && lower != ".env.example" && lower != ".env.sample")
                || lower.ends_with(".pem")
                || lower.ends_with(".key")
                || lower.ends_with(".p12")
                || lower.ends_with(".pfx")
                || lower == "id_rsa"
                || lower == "id_ed25519"
                || lower == "secrets.json"
                || lower == "credentials.json";
            if is_sensitive {
                audit.sensitive_files.push(name.to_string());
            }
        }
    }
    audit.sensitive_files.sort();
    audit
}

pub fn shield_gitignore(dir: &Path) -> Result<String, String> {
    let gi_path = dir.join(".gitignore");
    let existing = fs::read_to_string(&gi_path).unwrap_or_default();
    let rules = [".env", ".env.*", "!.env.example", "*.pem", "*.key", "secrets.json"];
    let mut missing = Vec::new();
    for r in rules {
        if !existing.lines().any(|l| l.trim() == r) {
            missing.push(r);
        }
    }
    if missing.is_empty() {
        return Ok(".gitignore already protects .env and secret key files".to_string());
    }
    let mut out = existing;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("\n# Secret safety guard (added by VEXPL Secrets Vault)\n");
    for r in &missing {
        out.push_str(r);
        out.push('\n');
    }
    fs::write(&gi_path, out).map_err(|e| format!("Failed updating .gitignore: {e}"))?;
    Ok(format!(
        "Protected {} secret patterns in {}",
        missing.len(),
        gi_path.display()
    ))
}

pub fn import_dotenv_into_vault(dir: &Path, entries: &mut Vec<SecretEntry>) -> Result<usize, String> {
    let dotenv_path = dir.join(".env");
    let text = fs::read_to_string(&dotenv_path)
        .map_err(|e| format!("Could not read {}: {e}", dotenv_path.display()))?;
    let folder_note = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("folder")
        .to_string();
    let ts = now_epoch_ms();
    let mut count = 0usize;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_string();
        if key.is_empty() {
            continue;
        }
        let val = v
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        let group = SecretGroup::infer_for_key(&key);
        if let Some(existing) = entries.iter_mut().find(|e| e.key == key) {
            existing.value = val;
            existing.updated_ms = ts;
        } else {
            entries.push(SecretEntry {
                key,
                value: val,
                group,
                note: format!("Imported from {folder_note}/.env"),
                updated_ms: ts,
            });
        }
        count += 1;
    }
    entries.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(count)
}

pub fn export_vault_to_dotenv(
    dir: &Path,
    selected: &[&SecretEntry],
    auto_shield_gitignore: bool,
) -> Result<String, String> {
    if selected.is_empty() {
        return Err("No secrets selected to export.".to_string());
    }
    if auto_shield_gitignore {
        let _ = shield_gitignore(dir);
    }
    let dotenv_path = dir.join(".env");
    let existing = fs::read_to_string(&dotenv_path).unwrap_or_default();
    let mut lines: Vec<String> = existing.lines().map(|s| s.to_string()).collect();

    for s in selected {
        let needs_quote = s.value.chars().any(|c| {
            c.is_whitespace() || matches!(c, '#' | '$' | '\'' | '"' | '\\' | '\n' | '\r')
        });
        let formatted_val = if needs_quote {
            let escaped = s
                .value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$")
                .replace('\r', "")
                .replace('\n', "\\n");
            format!("\"{escaped}\"")
        } else {
            s.value.clone()
        };
        let new_line = format!("{}={}", s.key, formatted_val);
        if let Some(slot) = lines.iter_mut().find(|l| {
            let t = l.trim();
            t.starts_with(&format!("{}=", s.key)) || t.starts_with(&format!("export {}=", s.key))
        }) {
            *slot = new_line;
        } else {
            lines.push(new_line);
        }
    }

    let mut content = lines.join("\n");
    if !content.ends_with('\n') {
        content.push('\n');
    }
    fs::write(&dotenv_path, content)
        .map_err(|e| format!("Failed writing {}: {e}", dotenv_path.display()))?;
    Ok(format!(
        "Exported {} secret(s) to {} (.gitignore shielded)",
        selected.len(),
        dotenv_path.display()
    ))
}

pub fn generate_dotenv_example(dir: &Path, selected: &[&SecretEntry]) -> Result<String, String> {
    let example_path = dir.join(".env.example");
    let mut out = String::from("# Safe template — key names only, zero secret values\n");
    if selected.is_empty() {
        // Fallback: extract key names from existing .env if present
        if let Ok(txt) = fs::read_to_string(dir.join(".env")) {
            for raw in txt.lines() {
                let t = raw.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, _)) = t.split_once('=') {
                    out.push_str(&format!("{}=\n", k.trim()));
                }
            }
        }
    } else {
        for s in selected {
            out.push_str(&format!("{}=\n", s.key));
        }
    }
    fs::write(&example_path, out)
        .map_err(|e| format!("Failed writing {}: {e}", example_path.display()))?;
    Ok(format!("Generated safe template {}", example_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_os_encrypt_decrypt_and_dotenv_safety_roundtrip() {
        let base = std::env::temp_dir().join(format!(
            "vexpl_vault_test_{}_{}",
            std::process::id(),
            now_epoch_ms()
        ));
        let cfg_dir = base.join("config");
        let proj_dir = base.join("project");
        fs::create_dir_all(&proj_dir).expect("create temp project dir");

        let entries = vec![
            SecretEntry {
                key: "OPENAI_API_KEY".to_string(),
                value: "sk-test-secret-1234567890".to_string(),
                group: SecretGroup::AiApiKeys,
                note: "Alpha roundtrip test".to_string(),
                updated_ms: now_epoch_ms(),
            },
            SecretEntry {
                key: "GITHUB_TOKEN".to_string(),
                value: "ghp_supersecret_token_xyz".to_string(),
                group: SecretGroup::GitAndSsh,
                note: "CI token".to_string(),
                updated_ms: now_epoch_ms(),
            },
        ];

        // 1. OS-native encryption roundtrip (Windows DPAPI or Linux OpenSSL AES-256-CBC)
        save_vault(&cfg_dir, &entries).expect("save encrypted vault");
        let raw_disk = fs::read(vault_file_path(&cfg_dir)).expect("read ciphertext");
        let raw_lossy = String::from_utf8_lossy(&raw_disk);
        assert!(
            !raw_lossy.contains("sk-test-secret-1234567890"),
            "plaintext secret leaked in vault file!"
        );

        let loaded = load_vault(&cfg_dir).expect("decrypt vault");
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].key, "OPENAI_API_KEY");
        assert_eq!(loaded[0].value, "sk-test-secret-1234567890");
        assert_eq!(loaded[1].key, "GITHUB_TOKEN");
        assert_eq!(loaded[1].value, "ghp_supersecret_token_xyz");

        // 2. Export to .env (with auto .gitignore shield) + audit + .env.example check
        let refs: Vec<&SecretEntry> = loaded.iter().collect();
        export_vault_to_dotenv(&proj_dir, &refs, true).expect("export .env");
        generate_dotenv_example(&proj_dir, &refs).expect("generate .env.example");

        let audit = audit_folder_secrets(&proj_dir);
        assert!(audit.has_dotenv);
        assert!(audit.has_dotenv_example);
        assert!(audit.has_gitignore);
        assert!(audit.dotenv_ignored_by_git);
        assert_eq!(audit.dotenv_key_count, 2);

        let example_txt =
            fs::read_to_string(proj_dir.join(".env.example")).expect("read .env.example");
        assert!(example_txt.contains("OPENAI_API_KEY="));
        assert!(!example_txt.contains("sk-test-secret-1234567890"));
        assert!(!example_txt.contains("ghp_supersecret_token_xyz"));

        // 3. Re-import .env into a fresh vault entry vec
        let mut reimported = Vec::new();
        let count = import_dotenv_into_vault(&proj_dir, &mut reimported).expect("import .env");
        assert_eq!(count, 2);
        assert!(reimported.iter().any(|e| e.key == "OPENAI_API_KEY"));

        let _ = fs::remove_dir_all(&base);
    }
}
