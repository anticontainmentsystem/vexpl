use crate::scanner::ActivityKind;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_BRIDGE_PORT: u16 = 47821;

#[derive(Debug, Clone)]
pub struct RegisteredAgent {
    pub id: String,
    pub name: String,
    pub kind: String,        // "coding-agent" | "ide" | "local-llm" | "mcp-tool" | "custom"
    pub command: String,     // Optional shell command or executable path to launch
    pub description: String, // Short tagline/capabilities
    pub last_seen_ms: i64,
    pub connected_live: bool,
}

#[derive(Debug, Clone)]
pub enum AgentBridgeEvent {
    Registered(RegisteredAgent),
    Unregistered(String),
    Activity {
        path: PathBuf,
        kind: ActivityKind,
        source: String,
    },
    FocusPath(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct SharedWorkspaceState {
    pub os_name: String,
    pub root_path: PathBuf,
    pub active_folder: PathBuf,
    pub active_name: String,
    pub agent_count: usize,
}

pub struct AgentBridgeHandle {
    pub port: u16,
    pub config_dir: PathBuf,
    pub shared_state: Arc<Mutex<SharedWorkspaceState>>,
    pub rx: Mutex<Receiver<AgentBridgeEvent>>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn registry_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("registered-agents.tsv")
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\t', " ")
        .replace('\n', " ")
        .replace('\r', "")
}

pub fn load_registered_agents(config_dir: &Path) -> Vec<RegisteredAgent> {
    let Ok(text) = fs::read_to_string(registry_file_path(config_dir)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('\t').collect();
        if parts.len() < 5 {
            continue;
        }
        out.push(RegisteredAgent {
            id: parts[0].to_string(),
            name: parts[1].to_string(),
            kind: parts[2].to_string(),
            command: parts[3].to_string(),
            description: parts[4].to_string(),
            last_seen_ms: parts.get(5).and_then(|s| s.parse().ok()).unwrap_or(0),
            connected_live: false,
        });
    }
    out
}

pub fn save_registered_agents(config_dir: &Path, agents: &[RegisteredAgent]) -> Result<(), String> {
    fs::create_dir_all(config_dir)
        .map_err(|e| format!("Could not create config dir {}: {e}", config_dir.display()))?;
    let mut out = String::from("# VEXPL Registered AI Agents & Tools (auto-managed)\n");
    for a in agents {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            esc(&a.id),
            esc(&a.name),
            esc(&a.kind),
            esc(&a.command),
            esc(&a.description),
            a.last_seen_ms
        ));
    }
    fs::write(registry_file_path(config_dir), out)
        .map_err(|e| format!("Could not save registered agents: {e}"))
}

pub fn onboarding_prompt_text(port: u16, config_dir: &Path) -> String {
    let base = format!("http://127.0.0.1:{port}");
    let events_file = config_dir.join("agent-events.jsonl");
    format!(
        "Connect to my running VEXPL 3D workspace (local loopback bridge at {base}):\n\
1. Register yourself with VEXPL:\n\
   POST {base}/register\n\
   Body: {{\"id\":\"<your-id>\",\"name\":\"<Your Name>\",\"kind\":\"coding-agent\",\"command\":\"<cli-command-if-any>\",\"description\":\"<short role>\"}}\n\
2. Check which 3D folder voxel I am currently looking at:\n\
   GET {base}/status\n\
3. Stream live visual activity into VEXPL's 3D glass pipes whenever you read, create, edit, or delete files:\n\
   POST {base}/event\n\
   Body: {{\"agent\":\"<Your Name>\",\"action\":\"edit\",\"path\":\"<absolute-file-or-folder-path>\"}}\n\
   (Actions: create | edit | remove | agent — or append JSON lines to {})\n\
4. Glide VEXPL's 3D camera to a folder you want to highlight:\n\
   POST {base}/focus\n\
   Body: {{\"path\":\"<absolute-folder-path>\"}}",
        events_file.display()
    )
}

pub fn write_vexpl_connect_doc(target_dir: &Path, port: u16, config_dir: &Path) -> Result<PathBuf, String> {
    let dest = target_dir.join("VEXPL_CONNECT.md");
    let body = format!(
        "# VEXPL Agent Onboarding & Live 3D Bridge\n\n\
This workspace is visually explored with **VEXPL** (3D Voxel File & AI Workspace).\n\
AI coding agents, IDEs, and local tools can onboard themselves by connecting to VEXPL's local loopback bridge.\n\n\
## Endpoints (`http://127.0.0.1:{port}`)\n\n\
- `GET /status` — Returns the currently open root folder and active focused voxel path.\n\
- `POST /register` — Register yourself in VEXPL's Connected Agents panel:\n\
```json\n\
{{\"id\": \"my-agent\", \"name\": \"My AI Agent\", \"kind\": \"coding-agent\", \"command\": \"claude\", \"description\": \"Project coding assistant\"}}\n\
```\n\
- `POST /event` — Animate glowing 3D data pulses along VEXPL's translucent pipes and highlight the touched voxel:\n\
```json\n\
{{\"agent\": \"My AI Agent\", \"action\": \"edit\", \"path\": \"/absolute/path/to/file\"}}\n\
```\n\
- `POST /focus` — Glide VEXPL's 3D camera to a specific folder:\n\
```json\n\
{{\"path\": \"/absolute/path/to/folder\"}}\n\
```\n\
- `POST /unregister` — Remove your registration (`{{\"id\": \"my-agent\"}}`).\n\n\
## File Fallback (No HTTP Required)\n\
Append one JSON line per event to `{}`.\n",
        config_dir.join("agent-events.jsonl").display()
    );
    fs::write(&dest, body).map_err(|e| format!("Failed writing {}: {e}", dest.display()))?;
    Ok(dest)
}

/* ---------------- Lightweight JSON Field Extractor ---------------- */

fn json_get_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let after_q = after.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = after_q.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => {}
                Some(other) => out.push(other),
                None => break,
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/* ---------------- Loopback HTTP Server ---------------- */

pub fn spawn_agent_bridge(os_name: &'static str, config_dir: PathBuf) -> AgentBridgeHandle {
    let (tx, rx) = mpsc::channel();
    let shared_state = Arc::new(Mutex::new(SharedWorkspaceState {
        os_name: os_name.to_string(),
        ..Default::default()
    }));

    // Bind 127.0.0.1:47821, or fallback cleanly through 47822..47830 if both Windows & Linux VEXPL run together!
    let mut listener_opt = None;
    let mut bound_port = DEFAULT_BRIDGE_PORT;
    for port in DEFAULT_BRIDGE_PORT..=(DEFAULT_BRIDGE_PORT + 10) {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", port)) {
            bound_port = port;
            listener_opt = Some(l);
            break;
        }
    }

    if let Some(listener) = listener_opt {
        let state_ref = Arc::clone(&shared_state);
        let cfg_clone = config_dir.clone();
        thread::spawn(move || {
            let mut live_agents: HashMap<String, RegisteredAgent> = HashMap::new();
            for a in load_registered_agents(&cfg_clone) {
                live_agents.insert(a.id.clone(), a);
            }
            for stream in listener.incoming().flatten() {
                handle_client(stream, &tx, &state_ref, &cfg_clone, &mut live_agents, bound_port);
            }
        });
    }

    AgentBridgeHandle {
        port: bound_port,
        config_dir,
        shared_state,
        rx: Mutex::new(rx),
    }
}

fn send_http_json(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn handle_client(
    mut stream: TcpStream,
    tx: &Sender<AgentBridgeEvent>,
    shared_state: &Arc<Mutex<SharedWorkspaceState>>,
    config_dir: &Path,
    live_agents: &mut HashMap<String, RegisteredAgent>,
    port: u16,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1200)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1200)));

    // Read full HTTP headers first, honoring `Expect: 100-continue` and `Content-Length` across TCP packets
    let mut raw = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;
    let mut sent_continue = false;

    while raw.len() < 65536 {
        let Ok(n) = stream.read(&mut tmp) else {
            break;
        };
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&tmp[..n]);

        if header_end.is_none() {
            if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                let hend = pos + 4;
                header_end = Some(hend);
                let hdr_text = String::from_utf8_lossy(&raw[..pos]);
                for hline in hdr_text.lines().skip(1) {
                    if let Some((k, v)) = hline.split_once(':') {
                        let kl = k.trim().to_ascii_lowercase();
                        let vl = v.trim();
                        if kl == "content-length" {
                            content_len = vl.parse::<usize>().unwrap_or(0).min(60000);
                        } else if kl == "expect" && vl.eq_ignore_ascii_case("100-continue") && !sent_continue {
                            let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
                            let _ = stream.flush();
                            sent_continue = true;
                        }
                    }
                }
            }
        }

        if let Some(hend) = header_end {
            if raw.len() >= hend + content_len {
                break;
            }
        }
    }

    let Some(hend) = header_end else {
        return;
    };
    let hdr_str = String::from_utf8_lossy(&raw[..hend - 4]);
    let first_line = hdr_str.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");
    let body_end = (hend + content_len).min(raw.len());
    let body = String::from_utf8_lossy(&raw[hend..body_end]).trim().to_string();
    let body = body.as_str();

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    match (method, path) {
        ("GET", "/") | ("GET", "/health") => {
            let body = format!(
                "{{\"app\":\"VEXPL\",\"bridge\":\"active\",\"port\":{port},\"endpoints\":[\"GET /status\",\"POST /register\",\"POST /unregister\",\"POST /event\",\"POST /focus\"]}}"
            );
            send_http_json(&mut stream, "200 OK", &body);
        }
        ("GET", "/status") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let body = format!(
                "{{\"os\":\"{}\",\"root_path\":\"{}\",\"active_folder\":\"{}\",\"active_name\":\"{}\",\"registered_agents\":{}}}",
                json_escape(&st.os_name),
                json_escape(&st.root_path.to_string_lossy()),
                json_escape(&st.active_folder.to_string_lossy()),
                json_escape(&st.active_name),
                st.agent_count
            );
            send_http_json(&mut stream, "200 OK", &body);
        }
        ("POST", "/register") => {
            let name = json_get_str(body, "name")
                .or_else(|| json_get_str(body, "id"))
                .unwrap_or_default();
            if name.trim().is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing name or id\"}");
                return;
            }
            let id = json_get_str(body, "id").unwrap_or_else(|| {
                name.to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect()
            });
            let kind = json_get_str(body, "kind").unwrap_or_else(|| "coding-agent".to_string());
            let command = json_get_str(body, "command").unwrap_or_default();
            let description = json_get_str(body, "description").unwrap_or_default();
            let agent = RegisteredAgent {
                id: id.clone(),
                name: name.clone(),
                kind,
                command,
                description,
                last_seen_ms: now_ms(),
                connected_live: true,
            };
            live_agents.insert(id.clone(), agent.clone());
            let list: Vec<RegisteredAgent> = live_agents.values().cloned().collect();
            let _ = save_registered_agents(config_dir, &list);
            let _ = tx.send(AgentBridgeEvent::Registered(agent));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"registered\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("POST", "/unregister") => {
            let Some(id) = json_get_str(body, "id") else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing id\"}");
                return;
            };
            live_agents.remove(&id);
            let list: Vec<RegisteredAgent> = live_agents.values().cloned().collect();
            let _ = save_registered_agents(config_dir, &list);
            let _ = tx.send(AgentBridgeEvent::Unregistered(id.clone()));
            send_http_json(&mut stream, "200 OK", "{\"status\":\"unregistered\"}");
        }
        ("POST", "/event") => {
            let Some(target_path) = json_get_str(body, "path") else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing path\"}");
                return;
            };
            let agent = json_get_str(body, "agent").unwrap_or_else(|| "Agent".to_string());
            let action = json_get_str(body, "action")
                .or_else(|| json_get_str(body, "kind"))
                .unwrap_or_else(|| "agent".to_string());
            let kind = match action.to_ascii_lowercase().as_str() {
                "create" | "created" | "add" | "new" => ActivityKind::Created,
                "delete" | "remove" | "removed" | "rm" => ActivityKind::Removed,
                "read" | "reading" | "inspect" | "scan" | "view" => ActivityKind::Read,
                "rename" | "renamed" | "move" | "mv" => ActivityKind::Rename,
                "perm" | "permission" | "chmod" | "attrib" | "metadata" => {
                    ActivityKind::Permission
                }
                "modify" | "modified" | "edit" | "edited" | "write" => ActivityKind::Modified,
                _ => ActivityKind::Agent,
            };
            let _ = tx.send(AgentBridgeEvent::Activity {
                path: PathBuf::from(target_path),
                kind,
                source: format!("{agent} ({action})"),
            });
            send_http_json(&mut stream, "200 OK", "{\"status\":\"pulsed\"}");
        }
        ("POST", "/focus") => {
            let Some(target_path) = json_get_str(body, "path") else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing path\"}");
                return;
            };
            let _ = tx.send(AgentBridgeEvent::FocusPath(PathBuf::from(target_path)));
            send_http_json(&mut stream, "200 OK", "{\"status\":\"focusing\"}");
        }
        _ => {
            send_http_json(&mut stream, "404 Not Found", "{\"error\":\"Unknown endpoint\"}");
        }
    }
}

/* ============================================================================
   2-SIDE UNIVERSAL ONBOARDING & AUTOMATIC HARNESS HOOKS
   Side 1: Agent Self-Onboarding (AGENTS.md / VEXPL_CONNECT.md / Onboarding Prompt)
   Side 2: Automatic Harness Hooks (Universal Notifier + Antigravity / Claude Code / Cursor)
   ============================================================================ */

const AGENTS_MD_START: &str = "<!-- VEXPL-ONBOARDING-START -->";
const AGENTS_MD_END: &str = "<!-- VEXPL-ONBOARDING-END -->";

#[derive(Debug, Clone, Copy)]
pub struct HookOptions {
    pub stream_reads: bool,
    pub stream_writes: bool,
    pub extract_shell_paths: bool,
}

impl Default for HookOptions {
    fn default() -> Self {
        Self {
            stream_reads: true,
            stream_writes: true,
            extract_shell_paths: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarnessTarget {
    Antigravity,
    ClaudeCode,
    Cursor,
}

impl HarnessTarget {
    pub fn label(self) -> &'static str {
        match self {
            HarnessTarget::Antigravity => "Antigravity",
            HarnessTarget::ClaudeCode => "Claude Code",
            HarnessTarget::Cursor => "Cursor",
        }
    }

    pub fn rel_config_path(self) -> &'static str {
        match self {
            HarnessTarget::Antigravity => ".agents/hooks.json",
            HarnessTarget::ClaudeCode => ".claude/settings.json",
            HarnessTarget::Cursor => ".cursor/hooks.json",
        }
    }

    pub fn config_path(self, target_dir: &Path) -> PathBuf {
        match self {
            HarnessTarget::Antigravity => target_dir.join(".agents").join("hooks.json"),
            HarnessTarget::ClaudeCode => target_dir.join(".claude").join("settings.json"),
            HarnessTarget::Cursor => target_dir.join(".cursor").join("hooks.json"),
        }
    }
}

pub fn has_vexpl_agents_md_block(target_dir: &Path) -> bool {
    let p = target_dir.join("AGENTS.md");
    fs::read_to_string(p)
        .map(|s| s.contains(AGENTS_MD_START) && s.contains(AGENTS_MD_END))
        .unwrap_or(false)
}

pub fn install_vexpl_agents_md_block(
    target_dir: &Path,
    port: u16,
    config_dir: &Path,
) -> Result<PathBuf, String> {
    let p = target_dir.join("AGENTS.md");
    let base = format!("http://127.0.0.1:{port}");
    let one_liner = universal_hook_one_liner(config_dir);
    let block = format!(
        "{AGENTS_MD_START}\n\
## VEXPL 3D Live Cockpit Onboarding\n\
If **VEXPL** is running locally at `{base}`, register yourself once at session start so your activity visualizes live in 3D:\n\
- **Register:** `POST {base}/register` with `{{\"id\":\"<your-id>\",\"name\":\"<Your Name>\",\"kind\":\"coding-agent\"}}`\n\
- **Stream activity:** `POST {base}/event` with `{{\"agent\":\"<Your Name>\",\"action\":\"read|edit|create|delete\",\"path\":\"<absolute-file-path>\"}}`\n\
- **Focus folder:** `POST {base}/focus` with `{{\"path\":\"<absolute-folder-path>\"}}`\n\
- **Universal 1-line hook helper:** `{one_liner}`\n\
- Fail silently if VEXPL is not running.\n\
{AGENTS_MD_END}"
    );

    let next_content = if let Ok(existing) = fs::read_to_string(&p) {
        if let (Some(s_idx), Some(e_idx)) =
            (existing.find(AGENTS_MD_START), existing.find(AGENTS_MD_END))
        {
            if e_idx >= s_idx {
                let before = &existing[..s_idx];
                let after = &existing[e_idx + AGENTS_MD_END.len()..];
                format!("{before}{block}{after}")
            } else {
                format!("{}\n\n{}\n", existing.trim_end(), block)
            }
        } else if existing.trim().is_empty() {
            format!("{block}\n")
        } else {
            format!("{}\n\n{}\n", existing.trim_end(), block)
        }
    } else {
        format!("{block}\n")
    };

    fs::write(&p, next_content).map_err(|e| format!("Failed writing {}: {e}", p.display()))?;
    Ok(p)
}

pub fn remove_vexpl_agents_md_block(target_dir: &Path) -> Result<String, String> {
    let p = target_dir.join("AGENTS.md");
    let existing = fs::read_to_string(&p)
        .map_err(|e| format!("Could not read {}: {e}", p.display()))?;
    let (Some(s_idx), Some(e_idx)) = (existing.find(AGENTS_MD_START), existing.find(AGENTS_MD_END))
    else {
        return Ok("No VEXPL block found in AGENTS.md".to_string());
    };
    if e_idx < s_idx {
        return Err("Malformed VEXPL markers in AGENTS.md".to_string());
    }
    let before = existing[..s_idx].trim_end();
    let after = existing[e_idx + AGENTS_MD_END.len()..].trim_start();
    let remaining = match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!("{after}\n"),
        (false, true) => format!("{before}\n"),
        (false, false) => format!("{before}\n\n{after}\n"),
    };
    if remaining.trim().is_empty() {
        let _ = fs::remove_file(&p);
        Ok(format!("Removed VEXPL block and empty {}", p.display()))
    } else {
        fs::write(&p, remaining).map_err(|e| format!("Failed updating {}: {e}", p.display()))?;
        Ok(format!("Removed VEXPL block from {} (other content preserved)", p.display()))
    }
}

pub fn universal_hook_script_path(config_dir: &Path) -> PathBuf {
    let hooks_dir = config_dir.join("hooks");
    if cfg!(target_os = "windows") {
        hooks_dir.join("vexpl-notify.ps1")
    } else {
        hooks_dir.join("vexpl-notify.sh")
    }
}

pub fn universal_hook_one_liner(config_dir: &Path) -> String {
    let script = universal_hook_script_path(config_dir);
    if cfg!(target_os = "windows") {
        format!(
            "powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\" <agent> <action> <path>",
            script.display()
        )
    } else {
        format!("sh \"{}\" <agent> <action> <path>", script.display())
    }
}

pub fn install_universal_hook_script(
    config_dir: &Path,
    port: u16,
    opts: HookOptions,
) -> Result<PathBuf, String> {
    let script_path = universal_hook_script_path(config_dir);
    if let Some(parent) = script_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create hooks dir {}: {e}", parent.display()))?;
    }

    if cfg!(target_os = "windows") {
        let reads = if opts.stream_reads { "$true" } else { "$false" };
        let writes = if opts.stream_writes { "$true" } else { "$false" };
        let shell_paths = if opts.extract_shell_paths { "$true" } else { "$false" };
        let content = format!(
            r#"# VEXPL Universal Agent Notifier (CLI args OR JSON stdin hook)
# CLI mode:  powershell -NoProfile -ExecutionPolicy Bypass -File vexpl-notify.ps1 <agent> <action> <path>
# Hook mode: reads Antigravity / Claude Code / Cursor / generic JSON from stdin and always outputs {{}}.
param(
    [string]$CliAgent = '',
    [string]$CliAction = '',
    [string]$CliPath = '',
    [string]$DefaultAgent = 'Agent'
)
$ErrorActionPreference = 'SilentlyContinue'
$base = 'http://127.0.0.1:{port}'
$allowReads = {reads}
$allowWrites = {writes}
$extractShellPaths = {shell_paths}

try {{
    if (-not [string]::IsNullOrWhiteSpace($CliPath)) {{
        $ag = if ([string]::IsNullOrWhiteSpace($CliAgent)) {{ $DefaultAgent }} else {{ $CliAgent }}
        $ac = if ([string]::IsNullOrWhiteSpace($CliAction)) {{ 'edit' }} else {{ $CliAction }}
        $evObj = @{{ agent = $ag; action = $ac; path = $CliPath }} | ConvertTo-Json -Compress
        Invoke-RestMethod -Method Post -Uri "$base/event" -ContentType 'application/json' -Body $evObj -TimeoutSec 1 | Out-Null
        Write-Output '{{}}'
        exit 0
    }}

    $raw = [Console]::In.ReadToEnd()
    if ([string]::IsNullOrWhiteSpace($raw)) {{ Write-Output '{{}}'; exit 0 }}
    $payload = $raw | ConvertFrom-Json
    $evName = [string]($payload.hookEventName, $payload.hook_event_name | Where-Object {{ $_ }} | Select-Object -First 1)
    $agName = if (-not [string]::IsNullOrWhiteSpace($DefaultAgent)) {{ $DefaultAgent }} else {{ 'Agent' }}
    $agId = ($agName.ToLowerInvariant() -replace '[^a-z0-9]+', '-').Trim('-')

    if ($evName -eq 'SessionStart' -or $evName -eq 'sessionStart') {{
        $reg = @{{ id = $agId; name = $agName; kind = 'coding-agent'; command = $agId; description = 'Auto-connected via VEXPL Universal Hook' }} | ConvertTo-Json -Compress
        Invoke-RestMethod -Method Post -Uri "$base/register" -ContentType 'application/json' -Body $reg -TimeoutSec 1 | Out-Null
        Write-Output '{{}}'
        exit 0
    }}

    $toolName = ''
    $toolArgs = $null
    if ($null -ne $payload.toolCall) {{
        $toolName = [string]$payload.toolCall.name
        $toolArgs = $payload.toolCall.args
    }} elseif ($null -ne $payload.tool_name) {{
        $toolName = [string]$payload.tool_name
        $toolArgs = $payload.tool_input
    }} elseif ($null -ne $payload.file_path) {{
        $toolName = 'edit'
        $toolArgs = $payload
    }}

    $targetPath = $null
    if ($null -ne $toolArgs) {{
        foreach ($k in @('Path', 'TargetFile', 'AbsolutePath', 'path', 'file_path', 'DirectoryPath', 'SearchPath')) {{
            if ($null -ne $toolArgs.$k -and -not [string]::IsNullOrWhiteSpace([string]$toolArgs.$k)) {{
                $targetPath = [string]$toolArgs.$k
                break
            }}
        }}
        if ([string]::IsNullOrWhiteSpace($targetPath) -and $extractShellPaths) {{
            $cmdStr = [string]($toolArgs.CommandLine, $toolArgs.command | Where-Object {{ $_ }} | Select-Object -First 1)
            if (-not [string]::IsNullOrWhiteSpace($cmdStr)) {{
                $m = [regex]::Match($cmdStr, "([A-Za-z]:\\[^'`"\r\n;|<>]+)")
                if ($m.Success) {{
                    $cand = $m.Groups[1].Value.TrimEnd(' ', '.', ',', ')', ']')
                    if (Test-Path $cand) {{ $targetPath = $cand }}
                }}
            }}
        }}
    }}

    if (-not [string]::IsNullOrWhiteSpace($targetPath)) {{
        $tn = $toolName.ToLowerInvariant()
        $action = switch -Wildcard ($tn) {{
            '*read*'    {{ 'read' }}
            '*view*'    {{ 'read' }}
            '*grep*'    {{ 'read' }}
            '*glob*'    {{ 'read' }}
            '*find*'    {{ 'read' }}
            '*list*'    {{ 'read' }}
            '*edit*'    {{ 'edit' }}
            '*replace*' {{ 'edit' }}
            '*patch*'   {{ 'edit' }}
            '*write*'   {{ 'create' }}
            '*delete*'  {{ 'delete' }}
            '*remove*'  {{ 'delete' }}
            default     {{ 'agent' }}
        }}
        if (($action -eq 'read' -and -not $allowReads) -or (($action -in @('edit','create','delete')) -and -not $allowWrites)) {{
            Write-Output '{{}}'
            exit 0
        }}
        $evObj = @{{ agent = $agName; action = $action; path = $targetPath }} | ConvertTo-Json -Compress
        Invoke-RestMethod -Method Post -Uri "$base/event" -ContentType 'application/json' -Body $evObj -TimeoutSec 1 | Out-Null
    }}
}} catch {{}}
Write-Output '{{}}'
"#
        );
        fs::write(&script_path, content)
            .map_err(|e| format!("Failed writing {}: {e}", script_path.display()))?;
    } else {
        let reads = if opts.stream_reads { "1" } else { "0" };
        let writes = if opts.stream_writes { "1" } else { "0" };
        let content = format!(
            r#"#!/usr/bin/env sh
# VEXPL Universal Agent Notifier (CLI args OR JSON stdin hook)
# CLI mode: sh vexpl-notify.sh <agent> <action> <path>
BASE="http://127.0.0.1:{port}"
ALLOW_READS="{reads}"
ALLOW_WRITES="{writes}"
if [ -n "$3" ]; then
  AGENT="$1"; ACTION="$2"; TARGET="$3"
  [ "$ACTION" = "read" ] && [ "$ALLOW_READS" = "0" ] && echo '{{}}' && exit 0
  if [ "$ALLOW_WRITES" = "0" ] && [ "$ACTION" != "read" ] && [ "$ACTION" != "agent" ]; then echo '{{}}'; exit 0; fi
  curl -s -m 1 -X POST "$BASE/event" -H "Content-Type: application/json" \
    -d "{{\"agent\":\"$AGENT\",\"action\":\"$ACTION\",\"path\":\"$TARGET\"}}" >/dev/null 2>&1 || true
  echo '{{}}'
  exit 0
fi
DEFAULT_AGENT="${{1:-Agent}}"
if command -v python3 >/dev/null 2>&1; then
  VEXPL_PORT="{port}" VEXPL_AGENT="$DEFAULT_AGENT" VEXPL_READS="$ALLOW_READS" VEXPL_WRITES="$ALLOW_WRITES" python3 - <<'PY' 2>/dev/null || true
import json, os, sys, urllib.request
raw = sys.stdin.read().strip()
if not raw:
    print("{{}}"); raise SystemExit(0)
data = json.loads(raw)
base = f"http://127.0.0.1:{{os.environ.get('VEXPL_PORT','47821')}}"
ag = os.environ.get('VEXPL_AGENT','Agent')
ev = str(data.get('hookEventName') or data.get('hook_event_name') or '')
def post(ep, obj):
    req = urllib.request.Request(base + ep, data=json.dumps(obj).encode(), headers={{'Content-Type':'application/json'}})
    urllib.request.urlopen(req, timeout=1).read()
if ev.lower() == 'sessionstart':
    post('/register', {{'id': ag.lower().replace(' ','-'), 'name': ag, 'kind': 'coding-agent', 'description': 'Auto-connected via VEXPL Universal Hook'}})
    print("{{}}"); raise SystemExit(0)
tc = data.get('toolCall') or {{}}
tname = str(tc.get('name') or data.get('tool_name') or '').lower()
args = tc.get('args') or data.get('tool_input') or data
path = ''
if isinstance(args, dict):
    for k in ('Path','TargetFile','AbsolutePath','path','file_path','DirectoryPath','SearchPath'):
        if args.get(k):
            path = str(args[k]); break
if path:
    act = 'read' if any(x in tname for x in ('read','view','grep','glob','find','list')) else \
          'delete' if any(x in tname for x in ('delete','remove')) else \
          'create' if 'write' in tname else \
          'edit' if any(x in tname for x in ('edit','replace','patch')) else 'agent'
    if not (act == 'read' and os.environ.get('VEXPL_READS') == '0') and not (act in ('edit','create','delete') and os.environ.get('VEXPL_WRITES') == '0'):
        post('/event', {{'agent': ag, 'action': act, 'path': path}})
print("{{}}")
PY
else
  echo '{{}}'
fi
"#
        );
        fs::write(&script_path, content)
            .map_err(|e| format!("Failed writing {}: {e}", script_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755));
        }
    }

    Ok(script_path)
}

pub fn is_harness_hook_installed(target_dir: &Path, harness: HarnessTarget) -> bool {
    let p = harness.config_path(target_dir);
    fs::read_to_string(p)
        .map(|s| s.contains("vexpl-notify") || s.contains("vexpl-hook"))
        .unwrap_or(false)
}

fn harness_hook_command(config_dir: &Path, harness: HarnessTarget) -> String {
    let script = universal_hook_script_path(config_dir);
    let agent = harness.label();
    if cfg!(target_os = "windows") {
        format!(
            "powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\" -DefaultAgent \"{}\"",
            script.display(),
            agent
        )
    } else {
        format!("sh \"{}\" \"{}\"", script.display(), agent)
    }
}

pub fn install_harness_hook(
    target_dir: &Path,
    config_dir: &Path,
    port: u16,
    opts: HookOptions,
    harness: HarnessTarget,
) -> Result<PathBuf, String> {
    install_universal_hook_script(config_dir, port, opts)?;
    let cfg_path = harness.config_path(target_dir);
    if let Some(parent) = cfg_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let cmd = json_escape(&harness_hook_command(config_dir, harness));

    let fresh_json = match harness {
        HarnessTarget::Antigravity => format!(
            "{{\n  \"hooks\": {{\n    \"SessionStart\": [\n      {{ \"command\": \"{cmd}\" }}\n    ],\n    \"PostToolUse\": [\n      {{ \"command\": \"{cmd}\" }}\n    ]\n  }}\n}}\n"
        ),
        HarnessTarget::ClaudeCode => format!(
            "{{\n  \"hooks\": {{\n    \"SessionStart\": [\n      {{\n        \"hooks\": [{{ \"type\": \"command\", \"command\": \"{cmd}\" }}]\n      }}\n    ],\n    \"PostToolUse\": [\n      {{\n        \"matcher\": \".*\",\n        \"hooks\": [{{ \"type\": \"command\", \"command\": \"{cmd}\" }}]\n      }}\n    ]\n  }}\n}}\n"
        ),
        HarnessTarget::Cursor => format!(
            "{{\n  \"version\": 1,\n  \"hooks\": {{\n    \"afterFileEdit\": [\n      {{ \"command\": \"{cmd}\" }}\n    ],\n    \"afterShellExecution\": [\n      {{ \"command\": \"{cmd}\" }}\n    ]\n  }}\n}}\n"
        ),
    };

    if cfg_path.exists() {
        let existing = fs::read_to_string(&cfg_path)
            .map_err(|e| format!("Could not read {}: {e}", cfg_path.display()))?;
        if existing.contains("vexpl-notify") || existing.contains("vexpl-hook") {
            // Update our own VEXPL-managed hook file in place
            fs::write(&cfg_path, &fresh_json)
                .map_err(|e| format!("Failed updating {}: {e}", cfg_path.display()))?;
            return Ok(cfg_path);
        }
        // Safe non-destructive backup when existing custom user settings exist without VEXPL
        let backup = cfg_path.with_extension("json.vexpl-backup");
        if !backup.exists() {
            let _ = fs::write(&backup, &existing);
        }
        // If existing JSON has no `"hooks"` key, safely inject `"hooks"` before the final `}`!
        if !existing.contains("\"hooks\"") {
            if let Some(last_brace) = existing.rfind('}') {
                let prefix = existing[..last_brace].trim_end();
                let hooks_start = fresh_json.find("\"hooks\"").unwrap_or(0);
                let hooks_end = fresh_json.rfind('}').unwrap_or(fresh_json.len());
                let hooks_fragment = fresh_json[hooks_start..hooks_end].trim();
                let sep = if prefix.ends_with('{') || prefix.ends_with(',') {
                    "\n  "
                } else {
                    ",\n  "
                };
                let merged = format!("{prefix}{sep}{hooks_fragment}\n}}\n");
                fs::write(&cfg_path, merged)
                    .map_err(|e| format!("Failed merging {}: {e}", cfg_path.display()))?;
                return Ok(cfg_path);
            }
        }
        return Err(format!(
            "{} already has custom hooks — backed up & left untouched. Paste the Universal 1-Line Command into it directly.",
            cfg_path.display()
        ));
    }

    fs::write(&cfg_path, fresh_json)
        .map_err(|e| format!("Failed writing {}: {e}", cfg_path.display()))?;
    Ok(cfg_path)
}

pub fn remove_harness_hook(target_dir: &Path, harness: HarnessTarget) -> Result<String, String> {
    let cfg_path = harness.config_path(target_dir);
    if !cfg_path.exists() {
        return Ok(format!("{} hook not installed", harness.label()));
    }
    let backup = cfg_path.with_extension("json.vexpl-backup");
    if backup.exists() {
        let orig = fs::read_to_string(&backup)
            .map_err(|e| format!("Could not read backup: {e}"))?;
        fs::write(&cfg_path, orig)
            .map_err(|e| format!("Could not restore backup: {e}"))?;
        let _ = fs::remove_file(&backup);
        return Ok(format!(
            "Removed VEXPL from {} and restored original config",
            harness.label()
        ));
    }
    let text = fs::read_to_string(&cfg_path).unwrap_or_default();
    if text.contains("vexpl-notify") || text.contains("vexpl-hook") {
        fs::remove_file(&cfg_path)
            .map_err(|e| format!("Could not remove {}: {e}", cfg_path.display()))?;
        Ok(format!("Removed VEXPL {} hook ({})", harness.label(), cfg_path.display()))
    } else {
        Ok(format!(
            "{} has non-VEXPL config — left untouched",
            cfg_path.display()
        ))
    }
}
