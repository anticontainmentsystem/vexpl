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
            let action = json_get_str(body, "action").unwrap_or_else(|| "agent".to_string());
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
