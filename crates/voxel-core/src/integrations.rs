use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/* ---------------- 1. Git Repo Telemetry ---------------- */

#[derive(Debug, Clone, Default)]
pub struct GitRepoInfo {
    pub repo_root: PathBuf,
    pub branch: String,
    pub modified_count: usize,
    pub untracked_count: usize,
}

/// Fast git repository inspector (walks up for `.git`, reads HEAD, and queries `git status --porcelain`).
pub fn inspect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    let mut cur = dir.to_path_buf();
    let repo_root = loop {
        if cur.join(".git").exists() {
            break cur;
        }
        if !cur.pop() {
            return None;
        }
    };

    // Fast branch read directly from .git/HEAD (handles normal repos and worktrees)
    let mut branch = String::from("HEAD");
    let dot_git = repo_root.join(".git");
    let head_path = if dot_git.is_dir() {
        dot_git.join("HEAD")
    } else if let Ok(txt) = fs::read_to_string(&dot_git) {
        if let Some(gd) = txt.trim().strip_prefix("gitdir:") {
            let p = PathBuf::from(gd.trim());
            if p.is_absolute() {
                p.join("HEAD")
            } else {
                repo_root.join(p).join("HEAD")
            }
        } else {
            dot_git.join("HEAD")
        }
    } else {
        dot_git.join("HEAD")
    };
    if let Ok(head_txt) = fs::read_to_string(head_path) {
        let h = head_txt.trim();
        if let Some(ref_name) = h.strip_prefix("ref: refs/heads/") {
            branch = ref_name.to_string();
        } else if h.len() >= 7 {
            branch = format!("detached@{}", &h[..7]);
        }
    }

    let mut modified_count = 0usize;
    let mut untracked_count = 0usize;
    let mut cmd = Command::new("git");
    cmd.args(["status", "--porcelain"])
        .current_dir(&repo_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if line.starts_with("??") {
                    untracked_count += 1;
                } else if !line.trim().is_empty() {
                    modified_count += 1;
                }
            }
        }
    }

    Some(GitRepoInfo {
        repo_root,
        branch,
        modified_count,
        untracked_count,
    })
}

/* ---------------- 2. Common IDE Auto-Detection & Launch ---------------- */

#[derive(Debug, Clone)]
pub struct DetectedIde {
    pub id: &'static str,
    pub name: &'static str,
    pub executable: PathBuf,
    pub is_terminal_editor: bool,
}

fn find_in_path(bins: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for bin in bins {
            let cand = dir.join(bin);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn find_first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|p| p.is_file()).cloned()
}

pub fn detect_ides() -> Vec<DetectedIde> {
    let mut out = Vec::new();
    let local_app = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let prog_files = std::env::var("ProgramFiles").ok().map(PathBuf::from);

    let specs: &[(&str, &str, &[&str], &[&str], bool)] = &[
        (
            "antigravity",
            "Antigravity IDE",
            &["antigravity.cmd", "antigravity.exe", "agy.cmd", "agy.exe", "antigravity", "agy"],
            &["Programs\\Antigravity\\Antigravity.exe"],
            false,
        ),
        (
            "vscode",
            "VS Code",
            &["code.cmd", "code.exe", "code"],
            &["Programs\\Microsoft VS Code\\Code.exe"],
            false,
        ),
        (
            "vscode-insiders",
            "VS Code Insiders",
            &["code-insiders.cmd", "code-insiders.exe", "code-insiders"],
            &["Programs\\Microsoft VS Code Insiders\\Code - Insiders.exe"],
            false,
        ),
        (
            "cursor",
            "Cursor",
            &["cursor.cmd", "cursor.exe", "cursor"],
            &["Programs\\cursor\\Cursor.exe"],
            false,
        ),
        (
            "windsurf",
            "Windsurf",
            &["windsurf.cmd", "windsurf.exe", "windsurf"],
            &["Programs\\Windsurf\\Windsurf.exe"],
            false,
        ),
        (
            "zed",
            "Zed",
            &["zed.exe", "zed"],
            &["Programs\\Zed\\Zed.exe"],
            false,
        ),
        (
            "rustrover",
            "RustRover",
            &["rustrover.cmd", "rustrover64.exe", "rustrover"],
            &[],
            false,
        ),
        (
            "idea",
            "IntelliJ IDEA",
            &["idea.cmd", "idea64.exe", "idea"],
            &[],
            false,
        ),
        (
            "pycharm",
            "PyCharm",
            &["pycharm.cmd", "pycharm64.exe", "pycharm"],
            &[],
            false,
        ),
        (
            "nvim",
            "Neovim",
            &["nvim.exe", "nvim"],
            &[],
            true,
        ),
    ];

    for &(id, name, path_bins, rel_local_paths, is_term) in specs {
        let mut found = find_in_path(path_bins);
        if found.is_none() {
            let mut extra = Vec::new();
            for rel in rel_local_paths {
                if let Some(ref la) = local_app {
                    extra.push(la.join(rel));
                }
                if let Some(ref pf) = prog_files {
                    extra.push(pf.join(rel));
                }
            }
            found = find_first_existing(&extra);
        }
        if let Some(exe) = found {
            out.push(DetectedIde {
                id,
                name,
                executable: exe,
                is_terminal_editor: is_term,
            });
        }
    }
    out
}

pub fn launch_ide_target(ide: &DetectedIde, target: &Path) -> Result<(), String> {
    if ide.is_terminal_editor {
        #[cfg(windows)]
        {
            let _ = Command::new("cmd")
                .args(["/C", "start", "", "nvim"])
                .arg(target)
                .spawn()
                .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
            return Ok(());
        }
        #[cfg(not(windows))]
        {
            for term in ["x-terminal-emulator", "gnome-terminal", "konsole", "kitty", "alacritty", "xterm"] {
                if Command::new(term).args(["-e", "nvim"]).arg(target).spawn().is_ok() {
                    return Ok(());
                }
            }
            return Err("No Linux terminal found to launch Neovim".into());
        }
    }

    #[cfg(windows)]
    {
        let ext = ide
            .executable
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut cmd = if ext == "cmd" || ext == "bat" {
            let mut c = Command::new("cmd");
            c.args(["/C"]).arg(&ide.executable).arg(target);
            c.creation_flags(CREATE_NO_WINDOW);
            c
        } else {
            let mut c = Command::new(&ide.executable);
            c.arg(target);
            c
        };
        cmd.spawn()
            .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Command::new(&ide.executable)
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
        Ok(())
    }
}

/* ---------------- 3. Common AI Agent Harnesses & MCPFS CLIs ---------------- */

#[derive(Debug, Clone)]
pub struct DetectedAgentHarness {
    pub id: &'static str,
    pub name: &'static str,
    pub command_name: &'static str,
    pub executable: PathBuf,
    pub tagline: &'static str,
}

pub fn detect_agent_harnesses() -> Vec<DetectedAgentHarness> {
    let specs: &[(&str, &str, &str, &[&str], &str)] = &[
        (
            "claude",
            "Claude Code",
            "claude",
            &["claude.exe", "claude.cmd", "claude"],
            "Anthropic agentic coding CLI",
        ),
        (
            "codex",
            "OpenAI Codex CLI",
            "codex",
            &["codex.exe", "codex.cmd", "codex"],
            "OpenAI local coding agent CLI",
        ),
        (
            "gemini",
            "Gemini CLI",
            "gemini",
            &["gemini.exe", "gemini.cmd", "gemini"],
            "Google Gemini terminal agent",
        ),
        (
            "agy",
            "Antigravity CLI",
            "agy",
            &["agy.exe", "agy.cmd", "agy"],
            "Google Antigravity agent CLI",
        ),
        (
            "aider",
            "Aider",
            "aider",
            &["aider.exe", "aider"],
            "Git-native AI pair programmer",
        ),
        (
            "opencode",
            "OpenCode",
            "opencode",
            &["opencode.exe", "opencode.cmd", "opencode"],
            "Open-source terminal coding agent",
        ),
        (
            "goose",
            "Goose",
            "goose",
            &["goose.exe", "goose"],
            "Extensible local MCP agent",
        ),
    ];

    let mut out = Vec::new();
    for &(id, name, command_name, bins, tagline) in specs {
        if let Some(exe) = find_in_path(bins) {
            out.push(DetectedAgentHarness {
                id,
                name,
                command_name,
                executable: exe,
                tagline,
            });
        }
    }
    out
}

pub fn detect_mcpfs_binaries() -> (Option<PathBuf>, Option<PathBuf>) {
    let fuse = find_in_path(&["mcpfs-fusefs", "mcpfs"]);
    let virtio = find_in_path(&["mcpfs-virtiofs"]);
    (fuse, virtio)
}

/* ---------------- 4. Local AI Runtimes (Background Fast HTTP Probe) ---------------- */

#[derive(Debug, Clone)]
pub struct LocalAiRuntime {
    pub name: &'static str,
    pub endpoint: &'static str,
    pub online: bool,
    pub models: Vec<String>,
    pub detail: String,
}

fn http_get_local(port: u16, path: &str) -> Option<String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(140)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(240)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(140)));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::with_capacity(4096);
    let _ = stream.take(65536).read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf);
    if !raw.starts_with("HTTP/1.") {
        return None;
    }
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or(&raw);
    Some(body.to_string())
}

/// Extracts string values for a given JSON key (e.g. `"name"` or `"id"`) from a compact JSON response.
fn extract_json_strings_for_key(json: &str, key: &str, max_items: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let needle = format!("\"{key}\"");
    let mut rest = json;
    while let Some(idx) = rest.find(&needle) {
        rest = &rest[idx + needle.len()..];
        let after_colon = match rest.find(':') {
            Some(c) => rest[c + 1..].trim_start(),
            None => break,
        };
        if let Some(after_q) = after_colon.strip_prefix('"') {
            if let Some(end_q) = after_q.find('"') {
                let val = &after_q[..end_q];
                if !val.is_empty() && seen.insert(val.to_string()) {
                    out.push(val.to_string());
                    if out.len() >= max_items {
                        break;
                    }
                }
                rest = &after_q[end_q + 1..];
                continue;
            }
        }
    }
    out
}

pub fn probe_local_ai_runtimes() -> Vec<LocalAiRuntime> {
    let mut out = Vec::new();

    // 1. Ollama (127.0.0.1:11434)
    if let Some(body) = http_get_local(11434, "/api/tags") {
        let models = extract_json_strings_for_key(&body, "name", 16);
        let detail = if models.is_empty() {
            "Online · no local models pulled".to_string()
        } else {
            format!("Online · {} model(s)", models.len())
        };
        out.push(LocalAiRuntime {
            name: "Ollama",
            endpoint: "http://127.0.0.1:11434",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "Ollama",
            endpoint: "http://127.0.0.1:11434",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 2. LM Studio (127.0.0.1:1234)
    if let Some(body) = http_get_local(1234, "/v1/models") {
        let models = extract_json_strings_for_key(&body, "id", 16);
        let detail = format!("Online · {} model(s)", models.len());
        out.push(LocalAiRuntime {
            name: "LM Studio",
            endpoint: "http://127.0.0.1:1234",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "LM Studio",
            endpoint: "http://127.0.0.1:1234",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 3. llama.cpp server (127.0.0.1:8080)
    if let Some(body) = http_get_local(8080, "/v1/models").or_else(|| http_get_local(8080, "/health")) {
        let models = extract_json_strings_for_key(&body, "id", 8);
        let detail = if models.is_empty() {
            "Online · server ready".to_string()
        } else {
            format!("Online · {}", models[0])
        };
        out.push(LocalAiRuntime {
            name: "llama.cpp",
            endpoint: "http://127.0.0.1:8080",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "llama.cpp",
            endpoint: "http://127.0.0.1:8080",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 4. ComfyUI (127.0.0.1:8188)
    if http_get_local(8188, "/system_stats").is_some() {
        out.push(LocalAiRuntime {
            name: "ComfyUI",
            endpoint: "http://127.0.0.1:8188",
            online: true,
            models: Vec::new(),
            detail: "Online · workflow server active".to_string(),
        });
    } else {
        out.push(LocalAiRuntime {
            name: "ComfyUI",
            endpoint: "http://127.0.0.1:8188",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 5. vLLM / OpenAI-compatible local server (127.0.0.1:8000)
    if let Some(body) = http_get_local(8000, "/v1/models") {
        let models = extract_json_strings_for_key(&body, "id", 8);
        let detail = if models.is_empty() {
            "Online".to_string()
        } else {
            format!("Online · {} model(s)", models.len())
        };
        out.push(LocalAiRuntime {
            name: "vLLM / Local API",
            endpoint: "http://127.0.0.1:8000",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "vLLM / Local API",
            endpoint: "http://127.0.0.1:8000",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    out
}

/* ---------------- 5. Cross-Tool MCP Server Auto-Discovery ---------------- */

#[derive(Debug, Clone)]
pub struct DiscoveredMcpServer {
    pub name: String,
    pub source_tool: &'static str,
    pub target: String,
    pub is_remote_url: bool,
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn parse_mcp_servers_from_json(text: &str, source_tool: &'static str, out: &mut Vec<DiscoveredMcpServer>) {
    let Some(idx) = text.find("\"mcpServers\"") else {
        return;
    };
    let rest = &text[idx + "\"mcpServers\"".len()..];
    let Some(open_brace) = rest.find('{') else {
        return;
    };
    let slice = &rest[open_brace + 1..];

    // Lightweight brace-depth scanner for top-level server keys inside `"mcpServers": { ... }`
    let bytes = slice.as_bytes();
    let mut i = 0usize;
    let mut depth = 1i32;
    while i < bytes.len() && depth > 0 {
        let b = bytes[i];
        if b == b'"' && depth == 1 {
            // Candidate server name at depth 1
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            let name = slice.get(start..i).unwrap_or("").to_string();
            i += 1;
            // Find opening `{` of this server object
            while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b'}' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'{' {
                let obj_start = i;
                let mut obj_depth = 0i32;
                let mut in_str = false;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
                        in_str = !in_str;
                    } else if !in_str {
                        if c == b'{' {
                            obj_depth += 1;
                        } else if c == b'}' {
                            obj_depth -= 1;
                            if obj_depth == 0 {
                                let obj = &slice[obj_start..=i];
                                let url = extract_json_strings_for_key(obj, "url", 1)
                                    .into_iter()
                                    .next()
                                    .or_else(|| {
                                        extract_json_strings_for_key(obj, "serverUrl", 1)
                                            .into_iter()
                                            .next()
                                    });
                                let cmd = extract_json_strings_for_key(obj, "command", 1)
                                    .into_iter()
                                    .next();
                                if !name.is_empty() {
                                    if let Some(u) = url {
                                        let is_remote = u.starts_with("http://") || u.starts_with("https://");
                                        out.push(DiscoveredMcpServer {
                                            name,
                                            source_tool,
                                            target: u,
                                            is_remote_url: is_remote,
                                        });
                                    } else if let Some(c) = cmd {
                                        out.push(DiscoveredMcpServer {
                                            name,
                                            source_tool,
                                            target: c,
                                            is_remote_url: false,
                                        });
                                    }
                                }
                                break;
                            }
                        }
                    }
                    i += 1;
                }
            }
            i += 1;
            continue;
        }
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
        }
        i += 1;
    }
}

fn parse_mcp_servers_from_codex_toml(text: &str, out: &mut Vec<DiscoveredMcpServer>) {
    let mut cur_name: Option<String> = None;
    let mut cur_target: Option<String> = None;
    let mut cur_remote = false;

    let flush = |name: &mut Option<String>,
                 target: &mut Option<String>,
                 remote: &mut bool,
                 out: &mut Vec<DiscoveredMcpServer>| {
        if let (Some(n), Some(t)) = (name.take(), target.take()) {
            out.push(DiscoveredMcpServer {
                name: n,
                source_tool: "Codex",
                target: t,
                is_remote_url: *remote,
            });
        }
        *remote = false;
    };

    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            flush(&mut cur_name, &mut cur_target, &mut cur_remote, out);
            let sec = &line[1..line.len() - 1];
            if let Some(rest) = sec.strip_prefix("mcp_servers.") {
                let sname = rest.split('.').next().unwrap_or("").trim_matches('"');
                if !sname.is_empty() {
                    cur_name = Some(sname.to_string());
                }
            }
            continue;
        }
        if cur_name.is_some() {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"');
                if key == "url" {
                    cur_target = Some(val.to_string());
                    cur_remote = val.starts_with("http://") || val.starts_with("https://");
                } else if key == "command" && cur_target.is_none() {
                    cur_target = Some(val.to_string());
                    cur_remote = false;
                }
            }
        }
    }
    flush(&mut cur_name, &mut cur_target, &mut cur_remote, out);
}

pub fn discover_mcp_servers() -> Vec<DiscoveredMcpServer> {
    let mut out = Vec::new();
    let Some(home) = user_home_dir() else {
        return out;
    };

    let json_sources: Vec<(&'static str, PathBuf)> = vec![
        ("Antigravity", home.join(".gemini").join("antigravity").join("mcp_config.json")),
        ("Gemini CLI", home.join(".gemini").join("settings.json")),
        ("Claude Code", home.join(".claude.json")),
        ("Cursor", home.join(".cursor").join("mcp.json")),
        ("Windsurf", home.join(".codeium").join("windsurf").join("mcp_config.json")),
    ];
    for (tool, path) in json_sources {
        if let Ok(txt) = fs::read_to_string(path) {
            parse_mcp_servers_from_json(&txt, tool, &mut out);
        }
    }

    if let Ok(appdata) = std::env::var("APPDATA") {
        let claude_desktop = PathBuf::from(appdata)
            .join("Claude")
            .join("claude_desktop_config.json");
        if let Ok(txt) = fs::read_to_string(claude_desktop) {
            parse_mcp_servers_from_json(&txt, "Claude Desktop", &mut out);
        }
    }

    let codex_cfg = home.join(".codex").join("config.toml");
    if let Ok(txt) = fs::read_to_string(codex_cfg) {
        parse_mcp_servers_from_codex_toml(&txt, &mut out);
    }

    // Deduplicate by (source_tool, name)
    let mut seen = HashSet::new();
    out.retain(|s| seen.insert((s.source_tool, s.name.clone())));
    out
}

/* ---------------- 6. Pure-Rust AI Model File Header Inspector (GGUF / Safetensors) ---------------- */

#[derive(Debug, Clone)]
pub struct AiModelHeaderInfo {
    pub format: &'static str,
    pub summary: String,
}

pub fn inspect_ai_model_file(path: &Path) -> Option<AiModelHeaderInfo> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "gguf" => {
            let mut f = fs::File::open(path).ok()?;
            let mut hdr = [0u8; 24];
            f.read_exact(&mut hdr).ok()?;
            if &hdr[0..4] != b"GGUF" {
                return None;
            }
            let ver = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
            let tensors = u64::from_le_bytes([
                hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
            ]);
            let kvs = u64::from_le_bytes([
                hdr[16], hdr[17], hdr[18], hdr[19], hdr[20], hdr[21], hdr[22], hdr[23],
            ]);
            let fname_up = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_uppercase())
                .unwrap_or_default();
            let quant = [
                "IQ1_S", "IQ2_XXS", "IQ2_XS", "IQ3_XXS", "IQ4_XS", "Q2_K", "Q3_K_M", "Q3_K_L",
                "Q4_0", "Q4_K_S", "Q4_K_M", "Q5_0", "Q5_K_S", "Q5_K_M", "Q6_K", "Q8_0", "BF16",
                "F16", "FP16", "F32",
            ]
            .iter()
            .copied()
            .find(|q| fname_up.contains(q));
            let q_part = quant.map(|q| format!(" · {q}")).unwrap_or_default();
            Some(AiModelHeaderInfo {
                format: "GGUF",
                summary: format!("GGUF v{ver}{q_part} · {tensors} tensors · {kvs} metadata keys"),
            })
        }
        "safetensors" => {
            let mut f = fs::File::open(path).ok()?;
            let mut len_buf = [0u8; 8];
            f.read_exact(&mut len_buf).ok()?;
            let hdr_len = u64::from_le_bytes(len_buf).min(512 * 1024) as usize;
            let mut raw = vec![0u8; hdr_len];
            let n = f.read(&mut raw).ok()?;
            let text = String::from_utf8_lossy(&raw[..n]);
            let tensor_count = text.matches("\"data_offsets\"").count();
            let dtypes = extract_json_strings_for_key(&text, "dtype", 4);
            let dt_str = if dtypes.is_empty() {
                String::new()
            } else {
                format!(" · {}", dtypes.join("/"))
            };
            Some(AiModelHeaderInfo {
                format: "SAFETENSORS",
                summary: format!("Safetensors{dt_str} · {tensor_count} tensors"),
            })
        }
        "onnx" => Some(AiModelHeaderInfo {
            format: "ONNX",
            summary: "ONNX neural network graph".to_string(),
        }),
        "pt" | "pth" | "ckpt" => Some(AiModelHeaderInfo {
            format: "PYTORCH",
            summary: "PyTorch weights / checkpoint".to_string(),
        }),
        _ => None,
    }
}

/* ---------------- 7. Agent Activity Hook Bridge ---------------- */

pub fn agent_events_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("agent-events.jsonl")
}

pub fn agent_hook_snippet(config_dir: &Path) -> String {
    let p = agent_events_file_path(config_dir);
    #[cfg(windows)]
    {
        format!(
            "Add-Content -Path '{}' -Value '{{\"agent\":\"claude\",\"action\":\"edit\",\"path\":\"<FILE_PATH>\"}}'",
            p.display()
        )
    }
    #[cfg(not(windows))]
    {
        format!(
            "printf '{{\"agent\":\"claude\",\"action\":\"edit\",\"path\":\"%s\"}}\\n' \"$FILE_PATH\" >> '{}'",
            p.display()
        )
    }
}

/* ---------------- 8. Markdown Editors/Viewers, Vault Scanner & Workspace Scaffolder ---------------- */

#[derive(Debug, Clone)]
pub struct DetectedMarkdownApp {
    pub id: &'static str,
    pub name: &'static str,
    pub executable: PathBuf,
}

pub fn detect_markdown_apps() -> Vec<DetectedMarkdownApp> {
    let mut out = Vec::new();
    let local_app = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let prog_files = std::env::var("ProgramFiles").ok().map(PathBuf::from);

    let specs: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "obsidian",
            "Obsidian",
            &["obsidian.exe", "obsidian"],
            &["Programs\\obsidian\\Obsidian.exe", "Obsidian\\Obsidian.exe"],
        ),
        (
            "logseq",
            "Logseq",
            &["logseq.exe", "logseq"],
            &["Logseq\\Logseq.exe"],
        ),
        (
            "typora",
            "Typora",
            &["typora.exe", "typora"],
            &["Typora\\Typora.exe"],
        ),
        (
            "marktext",
            "MarkText",
            &["marktext.exe", "marktext"],
            &["Programs\\MarkText\\MarkText.exe"],
        ),
        (
            "zettlr",
            "Zettlr",
            &["zettlr.exe", "zettlr"],
            &["Programs\\Zettlr\\Zettlr.exe"],
        ),
    ];

    for &(id, name, bins, rel_paths) in specs {
        let mut found = find_in_path(bins);
        if found.is_none() {
            let mut extra = Vec::new();
            for rel in rel_paths {
                if let Some(ref la) = local_app {
                    extra.push(la.join(rel));
                }
                if let Some(ref pf) = prog_files {
                    extra.push(pf.join(rel));
                }
            }
            found = find_first_existing(&extra);
        }
        if let Some(exe) = found {
            out.push(DetectedMarkdownApp {
                id,
                name,
                executable: exe,
            });
        }
    }
    out
}

pub fn launch_markdown_app(app: &DetectedMarkdownApp, target: &Path) -> Result<(), String> {
    Command::new(&app.executable)
        .arg(target)
        .spawn()
        .map_err(|e| format!("Failed to launch {}: {e}", app.name))?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct MarkdownDocSummary {
    pub path: PathBuf,
    pub rel_name: String,
    pub title: String,
    pub words: usize,
    pub tasks_open: usize,
    pub tasks_done: usize,
    pub wikilinks: usize,
    pub tags: Vec<String>,
}

/// Scans `.md` / `.mdx` files inside `dir` (up to depth 3, max 40 docs) for headings, tasks, tags & [[WikiLinks]].
pub fn scan_markdown_folder(dir: &Path) -> Vec<MarkdownDocSummary> {
    let mut out = Vec::new();
    fn visit(root: &Path, cur: &Path, depth: usize, out: &mut Vec<MarkdownDocSummary>) {
        if depth > 3 || out.len() >= 40 {
            return;
        }
        let Ok(rd) = fs::read_dir(cur) else { return };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= 40 {
                break;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || name == "node_modules" || name == "target" {
                continue;
            }
            if p.is_dir() {
                visit(root, &p, depth + 1, out);
            } else if p.is_file() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext != "md" && ext != "mdx" && ext != "markdown" {
                    continue;
                }
                let Ok(meta) = fs::metadata(&p) else { continue };
                if meta.len() > 2 * 1024 * 1024 {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&p) else { continue };
                let rel_name = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                let mut title = name.to_string();
                let mut tasks_open = 0usize;
                let mut tasks_done = 0usize;
                let mut tags = Vec::new();
                let mut tag_seen = HashSet::new();
                for line in text.lines() {
                    let tr = line.trim();
                    if title == name && tr.starts_with("# ") {
                        title = tr.trim_start_matches("# ").trim().to_string();
                    }
                    if tr.starts_with("- [ ] ") || tr.starts_with("* [ ] ") {
                        tasks_open += 1;
                    } else if tr.starts_with("- [x] ")
                        || tr.starts_with("- [X] ")
                        || tr.starts_with("* [x] ")
                        || tr.starts_with("* [X] ")
                    {
                        tasks_done += 1;
                    }
                    for word in tr.split_whitespace() {
                        if let Some(tag) = word.strip_prefix('#') {
                            let clean: String = tag
                                .chars()
                                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == '/')
                                .collect();
                            if !clean.is_empty()
                                && clean.chars().next().map_or(false, |c| c.is_alphabetic())
                                && tags.len() < 5
                                && tag_seen.insert(clean.clone())
                            {
                                tags.push(format!("#{clean}"));
                            }
                        }
                    }
                }
                let wikilinks = text.matches("[[").count();
                let words = text.split_whitespace().count();
                out.push(MarkdownDocSummary {
                    path: p,
                    rel_name,
                    title,
                    words,
                    tasks_open,
                    tasks_done,
                    wikilinks,
                    tags,
                });
            }
        }
    }
    visit(dir, dir, 0, &mut out);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceBlueprint {
    McpWorkspace,
    KnowledgeVault,
    MarkdownDocs,
    PythonAiEnv,
    RustProject,
    NodeTypeScript,
    LocalAiStudio,
    GitInit,
}

pub const ALL_BLUEPRINTS: [WorkspaceBlueprint; 8] = [
    WorkspaceBlueprint::McpWorkspace,
    WorkspaceBlueprint::KnowledgeVault,
    WorkspaceBlueprint::MarkdownDocs,
    WorkspaceBlueprint::PythonAiEnv,
    WorkspaceBlueprint::RustProject,
    WorkspaceBlueprint::NodeTypeScript,
    WorkspaceBlueprint::LocalAiStudio,
    WorkspaceBlueprint::GitInit,
];

impl WorkspaceBlueprint {
    pub fn label(self) -> &'static str {
        match self {
            WorkspaceBlueprint::McpWorkspace => "MCP & Agent Workspace",
            WorkspaceBlueprint::KnowledgeVault => "Knowledge Vault (Obsidian / Logseq)",
            WorkspaceBlueprint::MarkdownDocs => "Markdown Docs + Auto-Index",
            WorkspaceBlueprint::PythonAiEnv => "Python / AI Environment",
            WorkspaceBlueprint::RustProject => "Rust Project (Cargo)",
            WorkspaceBlueprint::NodeTypeScript => "Node / TypeScript App",
            WorkspaceBlueprint::LocalAiStudio => "Local AI / ComfyUI Asset Studio",
            WorkspaceBlueprint::GitInit => "Initialize Git Repository",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            WorkspaceBlueprint::McpWorkspace => {
                "Creates .mcp.json, AGENTS.md, CLAUDE.md, tools/, resources/ & skills/ for MCP + MCPFS"
            }
            WorkspaceBlueprint::KnowledgeVault => {
                "Creates .obsidian/, Home.md, 00-Inbox..03-Resources, Templates/ & Attachments/"
            }
            WorkspaceBlueprint::MarkdownDocs => {
                "Creates README.md, docs/, notes/ and scans existing .md files into docs/INDEX.md"
            }
            WorkspaceBlueprint::PythonAiEnv => {
                "Creates pyproject.toml, requirements.txt, src/main.py, notebooks/, models/ & data/"
            }
            WorkspaceBlueprint::RustProject => {
                "Creates Cargo.toml, src/main.rs, README.md & .gitignore"
            }
            WorkspaceBlueprint::NodeTypeScript => {
                "Creates package.json, tsconfig.json, src/index.ts, README.md & .gitignore"
            }
            WorkspaceBlueprint::LocalAiStudio => {
                "Creates workflows/, models/{checkpoints,loras,gguf}/, prompts/ & outputs/"
            }
            WorkspaceBlueprint::GitInit => {
                "Runs `git init` and creates a starter .gitignore if missing"
            }
        }
    }

    /// Optional follow-up shell command to run in a terminal (e.g. creating a Python `.venv`).
    pub fn setup_shell_command(self) -> Option<&'static str> {
        match self {
            WorkspaceBlueprint::PythonAiEnv => {
                if find_in_path(&["uv.exe", "uv"]).is_some() {
                    Some("uv venv .venv")
                } else if cfg!(windows) {
                    Some("python -m venv .venv")
                } else {
                    Some("python3 -m venv .venv")
                }
            }
            WorkspaceBlueprint::NodeTypeScript => Some("npm install"),
            _ => None,
        }
    }
}

fn write_if_missing(path: &Path, content: &str) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("Failed writing {}: {e}", path.display()))?;
    Ok(true)
}

pub fn scaffold_workspace_blueprint(
    target_dir: &Path,
    blueprint: WorkspaceBlueprint,
) -> Result<String, String> {
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("Could not prepare {}: {e}", target_dir.display()))?;
    let folder_name = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    let pkg_slug: String = folder_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let pkg_slug = if pkg_slug.is_empty() {
        "vexpl-project".to_string()
    } else {
        pkg_slug
    };

    let mut created = 0usize;

    match blueprint {
        WorkspaceBlueprint::McpWorkspace => {
            for sub in ["tools", "resources", "skills", "prompts"] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join(".mcp.json"),
                "{\n  \"mcpServers\": {\n    \"openai-docs\": {\n      \"url\": \"https://developers.openai.com/mcp\"\n    }\n  }\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("AGENTS.md"),
                &format!("# {folder_name} — Agent Instructions\n\n## Overview\nWorkspace configured for MCP, local AI coding agents, and VEXPL spatial navigation.\n\n## Structure\n- `tools/` — executable tool scripts / MCPFS tools\n- `resources/` — reference files & context resources\n- `skills/` — reusable agent skills\n- `prompts/` — prompt templates\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("CLAUDE.md"),
                "# Project Context\n\nSee `AGENTS.md` and `.mcp.json` for shared workspace conventions and MCP endpoints.\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("skills").join("README.md"),
                "# Skills\n\nPlace modular `SKILL.md` bundles here for agent harnesses and MCPFS `skills/`.\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::KnowledgeVault => {
            for sub in [
                ".obsidian",
                "00-Inbox",
                "01-Notes",
                "02-Projects",
                "03-Resources",
                "Templates",
                "Attachments",
            ] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join(".obsidian").join("app.json"),
                "{\n  \"attachmentFolderPath\": \"Attachments\",\n  \"newFileLocation\": \"folder\",\n  \"newFileFolderPath\": \"00-Inbox\",\n  \"useMarkdownLinks\": false\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("Home.md"),
                &format!("---\ntags: [vault, index]\n---\n\n# {folder_name} Vault\n\n- [[00-Inbox/Start Here]]\n- [[01-Notes/Ideas]]\n- [[02-Projects/Roadmap]]\n- [[Templates/Daily Note]]\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("00-Inbox").join("Start Here.md"),
                "---\ntags: [inbox]\n---\n\n# Start Here\n\n- [ ] Capture first note\n- [ ] Link related topics with `[[WikiLinks]]`\n- [ ] Explore vault voxels in VEXPL\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("Templates").join("Daily Note.md"),
                "---\ntags: [daily]\n---\n\n# Daily Note\n\n## Focus\n- [ ] \n\n## Notes\n-\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::MarkdownDocs => {
            for sub in ["docs", "notes"] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join("README.md"),
                &format!("# {folder_name}\n\nDocumentation hub — see [docs/INDEX.md](docs/INDEX.md).\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("docs").join("architecture.md"),
                &format!("# {folder_name} Architecture\n\n## Goals\n-\n\n## Components\n-\n"),
            )? {
                created += 1;
            }
            // Scan all Markdown docs in the folder and generate a fresh docs/INDEX.md!
            let scanned = scan_markdown_folder(target_dir);
            let mut idx_md = format!("# {folder_name} — Markdown Index\n\n| File | Title | Words | Open Tasks | Tags |\n| :--- | :--- | ---: | ---: | :--- |\n");
            for d in &scanned {
                idx_md.push_str(&format!(
                    "| `{}` | {} | {} | {} | {} |\n",
                    d.rel_name,
                    d.title,
                    d.words,
                    d.tasks_open,
                    d.tags.join(" ")
                ));
            }
            fs::write(target_dir.join("docs").join("INDEX.md"), idx_md)
                .map_err(|e| format!("Failed writing docs/INDEX.md: {e}"))?;
            created += 1;
        }
        WorkspaceBlueprint::PythonAiEnv => {
            for sub in ["src", "notebooks", "models", "data", "tests"] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join("pyproject.toml"),
                &format!("[project]\nname = \"{pkg_slug}\"\nversion = \"0.1.0\"\nrequires-python = \">=3.11\"\ndependencies = []\n"),
            )? {
                created += 1;
            }
            if write_if_missing(&target_dir.join("requirements.txt"), "# Add Python packages here\n")? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("src").join("main.py"),
                "def main() -> None:\n    print(\"Environment ready.\")\n\n\nif __name__ == \"__main__\":\n    main()\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join(".env.example"),
                "# Local AI endpoints\nOLLAMA_HOST=http://127.0.0.1:11434\nOPENAI_BASE_URL=http://127.0.0.1:1234/v1\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join(".gitignore"),
                ".venv/\n__pycache__/\n*.pyc\n.env\nmodels/*.gguf\nmodels/*.safetensors\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::RustProject => {
            fs::create_dir_all(target_dir.join("src")).map_err(|e| format!("mkdir src: {e}"))?;
            if write_if_missing(
                &target_dir.join("Cargo.toml"),
                &format!("[package]\nname = \"{pkg_slug}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("src").join("main.rs"),
                "fn main() {\n    println!(\"Hello from Rust!\");\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(&target_dir.join(".gitignore"), "/target\n")? {
                created += 1;
            }
        }
        WorkspaceBlueprint::NodeTypeScript => {
            fs::create_dir_all(target_dir.join("src")).map_err(|e| format!("mkdir src: {e}"))?;
            if write_if_missing(
                &target_dir.join("package.json"),
                &format!("{{\n  \"name\": \"{pkg_slug}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"scripts\": {{\n    \"dev\": \"tsx src/index.ts\",\n    \"build\": \"tsc\"\n  }}\n}}\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("tsconfig.json"),
                "{\n  \"compilerOptions\": {\n    \"target\": \"ES2022\",\n    \"module\": \"NodeNext\",\n    \"moduleResolution\": \"NodeNext\",\n    \"strict\": true,\n    \"outDir\": \"dist\"\n  },\n  \"include\": [\"src\"]\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("src").join("index.ts"),
                "console.log(\"TypeScript workspace ready.\");\n",
            )? {
                created += 1;
            }
            if write_if_missing(&target_dir.join(".gitignore"), "node_modules/\ndist/\n.env\n")? {
                created += 1;
            }
        }
        WorkspaceBlueprint::LocalAiStudio => {
            for sub in [
                "workflows",
                "models/checkpoints",
                "models/loras",
                "models/gguf",
                "prompts",
                "outputs",
            ] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join("README.md"),
                &format!("# {folder_name} — Local AI Studio\n\nOrganized for GGUF / Safetensors weights, ComfyUI workflows, prompt libraries, and generated outputs.\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("prompts").join("starter.md"),
                "# Prompt Library\n\n## System\n-\n\n## Image / Workflow\n-\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::GitInit => {
            let mut cmd = Command::new("git");
            cmd.args(["init"]).current_dir(target_dir);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let out = cmd
                .output()
                .map_err(|e| format!("Could not run `git init`: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("git init failed: {}", err.trim()));
            }
            let _ = write_if_missing(
                &target_dir.join(".gitignore"),
                ".DS_Store\nThumbs.db\n.env\n",
            )?;
            return Ok(format!(
                "Initialized Git repository in {}",
                target_dir.display()
            ));
        }
    }

    Ok(format!(
        "Set up {} in {} ({created} starter files created; existing files preserved)",
        blueprint.label(),
        target_dir.display()
    ))
}

/* ---------------- Background Refresh Snapshot ---------------- */

#[derive(Debug, Clone, Default)]
pub struct AiEcosystemSnapshot {
    pub ides: Vec<DetectedIde>,
    pub markdown_apps: Vec<DetectedMarkdownApp>,
    pub harnesses: Vec<DetectedAgentHarness>,
    pub runtimes: Vec<LocalAiRuntime>,
    pub mcp_servers: Vec<DiscoveredMcpServer>,
    pub mcpfs_fuse_bin: Option<PathBuf>,
    pub mcpfs_virtio_bin: Option<PathBuf>,
}

pub fn scan_ai_ecosystem_blocking() -> AiEcosystemSnapshot {
    let (mcpfs_fuse_bin, mcpfs_virtio_bin) = detect_mcpfs_binaries();
    AiEcosystemSnapshot {
        ides: detect_ides(),
        markdown_apps: detect_markdown_apps(),
        harnesses: detect_agent_harnesses(),
        runtimes: probe_local_ai_runtimes(),
        mcp_servers: discover_mcp_servers(),
        mcpfs_fuse_bin,
        mcpfs_virtio_bin,
    }
}
