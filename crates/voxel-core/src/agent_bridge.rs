use crate::scanner::{ActivityKind, NodeId, ScannedTree};
use crate::search::{
    results_to_json, run_search_sync, workspace_map_to_json, SearchExternalContext, SearchMode,
    SearchRequest,
};
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_BRIDGE_PORT: u16 = 47821;
pub const DEFAULT_LAN_BRIDGE_PORT: u16 = 47835;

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
    Search {
        agent: String,
        query: String,
        mode: String,
        hit_count: usize,
        matched_folders: Vec<NodeId>,
        primary_path: Option<PathBuf>,
    },
    FocusPath(PathBuf),
}

#[derive(Debug, Clone, Default)]
pub struct SharedWorkspaceState {
    pub os_name: String,
    pub machine_name: String,
    pub version: String,
    pub install_exe: PathBuf,
    pub port: u16,
    pub root_path: PathBuf,
    pub active_folder: PathBuf,
    pub active_name: String,
    pub active_node_id: NodeId,
    pub agent_count: usize,
    pub registered_agent_names: Vec<String>,
    pub tree: Option<Arc<ScannedTree>>,
    pub dirty_paths: HashSet<String>,
    pub active_search_query: String,
    pub pinned_hits: Vec<String>,
}

struct LanBridgeRuntime {
    stop: Arc<AtomicBool>,
    port: u16,
    token: Arc<Mutex<String>>,
}

pub struct AgentBridgeHandle {
    pub port: u16,
    pub machine_name: String,
    pub install_exe: PathBuf,
    pub config_dir: PathBuf,
    pub shared_state: Arc<Mutex<SharedWorkspaceState>>,
    pub rx: Mutex<Receiver<AgentBridgeEvent>>,
    tx: Sender<AgentBridgeEvent>,
    live_agents: Arc<Mutex<HashMap<String, RegisteredAgent>>>,
    lan_runtime: Mutex<Option<LanBridgeRuntime>>,
}

pub fn generate_lan_token() -> String {
    #[cfg(unix)]
    {
        let mut bytes = [0u8; 16];
        if let Ok(mut f) = fs::File::open("/dev/urandom") {
            if f.read_exact(&mut bytes).is_ok() {
                return bytes.iter().map(|b| format!("{b:02x}")).collect();
            }
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    let stack_addr = (&nanos as *const u128) as usize as u64;
    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(nanos);
    h1.write_u64(pid ^ stack_addr);
    let a = h1.finish();
    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(a.rotate_left(17));
    h2.write_u128(nanos.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let b = h2.finish();
    format!("{a:016x}{b:016x}")
}

pub fn detect_lan_ipv4() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if !ip.starts_with("127.") && ip != "0.0.0.0" {
                    return ip;
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn remote_onboarding_prompt_text(
    lan_ip: &str,
    lan_port: u16,
    token: &str,
    st: &SharedWorkspaceState,
) -> String {
    let base = format!("http://{lan_ip}:{lan_port}");
    let machine = if st.machine_name.is_empty() {
        detect_machine_name()
    } else {
        st.machine_name.clone()
    };
    let root_str = if st.root_path.as_os_str().is_empty() {
        "(open workspace in VEXPL)".to_string()
    } else {
        st.root_path.to_string_lossy().to_string()
    };
    format!(
        "Connect to my VEXPL LAN bridge on machine `{machine}` ({os}):\n\
- Bridge URL: {base}\n\
- Auth header (required on EVERY request): Authorization: Bearer {token}\n\
- Target workspace root on `{machine}`: {root_str}\n\
\n\
Steps:\n\
1. Check status & onboarding guide:\n\
   GET {base}/onboarding  (with header `Authorization: Bearer {token}`)\n\
2. Register yourself:\n\
   POST {base}/register\n\
   Headers: Content-Type: application/json, Authorization: Bearer {token}\n\
   Body: {{\"id\":\"<your-id>\",\"name\":\"<Your Name>\",\"kind\":\"coding-agent\"}}\n\
3. Use `GET {base}/map`, `POST {base}/search`, `POST {base}/event`, and `POST {base}/focus` with the same Bearer header (fail silently if unreachable).",
        os = st.os_name,
    )
}

pub fn detect_machine_name() -> String {
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    #[cfg(unix)]
    if let Ok(raw) = fs::read_to_string("/etc/hostname") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "local-machine".to_string()
}

pub fn detect_install_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| {
        if cfg!(target_os = "windows") {
            PathBuf::from("vexpl.exe")
        } else {
            PathBuf::from("vexpl")
        }
    })
}

pub fn bridge_info_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("bridge.json")
}

pub fn build_bridge_info_json(
    port: u16,
    config_dir: &Path,
    st: &SharedWorkspaceState,
) -> String {
    let base = format!("http://127.0.0.1:{port}");
    let hook_script = universal_hook_script_path(config_dir);
    let events_file = config_dir.join("agent-events.jsonl");
    let bridge_file = bridge_info_file_path(config_dir);
    let version = if st.version.is_empty() {
        env!("CARGO_PKG_VERSION")
    } else {
        st.version.as_str()
    };
    let machine = if st.machine_name.is_empty() {
        detect_machine_name()
    } else {
        st.machine_name.clone()
    };
    let exe_str = if st.install_exe.as_os_str().is_empty() {
        detect_install_exe().to_string_lossy().to_string()
    } else {
        st.install_exe.to_string_lossy().to_string()
    };
    let mut agents_json = String::from("[");
    for (i, a) in st.registered_agent_names.iter().take(24).enumerate() {
        if i > 0 {
            agents_json.push(',');
        }
        agents_json.push('"');
        agents_json.push_str(&json_escape(a));
        agents_json.push('"');
    }
    agents_json.push(']');
    format!(
        "{{\n\
  \"app\": \"VEXPL\",\n\
  \"version\": \"{}\",\n\
  \"machine\": \"{}\",\n\
  \"os\": \"{}\",\n\
  \"arch\": \"{}\",\n\
  \"pid\": {},\n\
  \"port\": {},\n\
  \"port_range\": \"{}-{}\",\n\
  \"base_url\": \"{}\",\n\
  \"onboarding_url\": \"{}/onboarding\",\n\
  \"onboarding_json_url\": \"{}/onboarding.json\",\n\
  \"install_exe\": \"{}\",\n\
  \"config_dir\": \"{}\",\n\
  \"bridge_file\": \"{}\",\n\
  \"hook_script\": \"{}\",\n\
  \"hook_one_liner\": \"{}\",\n\
  \"events_file\": \"{}\",\n\
  \"root_path\": \"{}\",\n\
  \"active_folder\": \"{}\",\n\
  \"registered_agents\": {},\n\
  \"auto_register_on_event\": true,\n\
  \"endpoints\": [\n\
    \"GET /onboarding\",\n\
    \"GET /onboarding.json\",\n\
    \"GET /health\",\n\
    \"GET /status\",\n\
    \"GET /map\",\n\
    \"GET /search\",\n\
    \"POST /search\",\n\
    \"POST /search/symbols\",\n\
    \"POST /register\",\n\
    \"POST /unregister\",\n\
    \"POST /event\",\n\
    \"POST /focus\"\n\
  ]\n\
}}\n",
        json_escape(version),
        json_escape(&machine),
        json_escape(&st.os_name),
        json_escape(std::env::consts::ARCH),
        std::process::id(),
        port,
        DEFAULT_BRIDGE_PORT,
        DEFAULT_BRIDGE_PORT + 10,
        json_escape(&base),
        json_escape(&base),
        json_escape(&base),
        json_escape(&exe_str),
        json_escape(&config_dir.to_string_lossy()),
        json_escape(&bridge_file.to_string_lossy()),
        json_escape(&hook_script.to_string_lossy()),
        json_escape(&universal_hook_one_liner(config_dir)),
        json_escape(&events_file.to_string_lossy()),
        json_escape(&st.root_path.to_string_lossy()),
        json_escape(&st.active_folder.to_string_lossy()),
        agents_json,
    )
}

pub fn write_bridge_info_file(
    port: u16,
    config_dir: &Path,
    st: &SharedWorkspaceState,
) -> Result<PathBuf, String> {
    fs::create_dir_all(config_dir)
        .map_err(|e| format!("Could not create config dir {}: {e}", config_dir.display()))?;
    let dest = bridge_info_file_path(config_dir);
    let json = build_bridge_info_json(port, config_dir, st);
    fs::write(&dest, json).map_err(|e| format!("Failed writing {}: {e}", dest.display()))?;
    Ok(dest)
}

pub fn build_onboarding_markdown(
    port: u16,
    config_dir: &Path,
    st: &SharedWorkspaceState,
) -> String {
    let base = format!("http://127.0.0.1:{port}");
    let hook_script = universal_hook_script_path(config_dir);
    let one_liner = universal_hook_one_liner(config_dir);
    let bridge_file = bridge_info_file_path(config_dir);
    let events_file = config_dir.join("agent-events.jsonl");
    let version = if st.version.is_empty() {
        env!("CARGO_PKG_VERSION")
    } else {
        st.version.as_str()
    };
    let machine = if st.machine_name.is_empty() {
        detect_machine_name()
    } else {
        st.machine_name.clone()
    };
    let exe_str = if st.install_exe.as_os_str().is_empty() {
        detect_install_exe().to_string_lossy().to_string()
    } else {
        st.install_exe.to_string_lossy().to_string()
    };
    let root_str = if st.root_path.as_os_str().is_empty() {
        "(not loaded yet)".to_string()
    } else {
        st.root_path.to_string_lossy().to_string()
    };
    let active_str = if st.active_folder.as_os_str().is_empty() {
        root_str.clone()
    } else {
        st.active_folder.to_string_lossy().to_string()
    };
    let agents_str = if st.registered_agent_names.is_empty() {
        "(none yet)".to_string()
    } else {
        st.registered_agent_names.join(", ")
    };
    format!(
        "# VEXPL Agent Onboarding Gate\n\n\
## Detected Machine & Installation\n\
- **Machine:** `{machine}` ({os} / {arch})\n\
- **VEXPL Version:** `v{version}`\n\
- **Executable:** `{exe_str}`\n\
- **Config Folder:** `{cfg}`\n\
- **Live Discovery File:** `{bridge}`\n\
- **Bridge URL:** `{base}` (loopback only; tries ports `{pmin}`–`{pmax}` automatically — always read `{bridge}` if port `{pmin}` does not answer)\n\
- **Open Workspace Root:** `{root_str}`\n\
- **Focused Voxel:** `{active_str}`\n\
- **Connected Agents:** {agents_str}\n\n\
## How to Connect & Track Automatically\n\
1. **Confirm machine match:** This bridge only serves local machine `{machine}`. If you are running on a different machine on the network, tell the user instead of calling `127.0.0.1`.\n\
2. **Register yourself (or auto-register):**\n\
   - Explicit: `POST {base}/register` with `{{\"id\":\"<your-id>\",\"name\":\"<Your Name>\",\"kind\":\"coding-agent\",\"command\":\"<cli-if-any>\",\"description\":\"<short role>\"}}`\n\
   - Automatic: Sending your first `POST {base}/event` or `POST {base}/search` with `\"agent\":\"<Your Name>\"` also auto-registers you in Connected Agents.\n\
3. **Configure automatic tracking in your harness (recommended):**\n\
   - Universal hook script: `{hook}` (automatically reads `{bridge}` for the live port)\n\
   - **CLI args mode:** `{one_liner}`\n\
     - Valid `<action>`: `read`, `search`, `edit`, `create`, `delete`, `rename`, `perm`, `agent`\n\
   - **JSON stdin hook mode:** Pipe standard hook JSON (`toolCall`/`tool_name` + `file_path`/`Path` or `SessionStart`) to `{hook}`.\n\
   - If your harness supports workspace/user hooks, configure it to invoke the script above automatically on file reads, writes, and searches. If your sandbox cannot edit your own hook config, give the user the exact config snippet to paste.\n\
4. **Workspace map, fast search & live camera:**\n\
   - `GET {base}/status` — Machine, OS, root, focused voxel, active user search, pinned hits\n\
   - `GET {base}/map` — Fast workspace folder summary (counts, sizes, top file types, agent docs, Git dirty count)\n\
   - `POST {base}/search` — Fast indexed search (`{{\"agent\":\"<Your Name>\",\"query\":\"<terms or ext:rs size:>10kb>\",\"mode\":\"all|names|content|symbols|archives|duplicates\",\"max_results\":40,\"context_lines\":1}}`)\n\
   - `POST {base}/search/symbols` — Fast function/struct/class/heading index\n\
   - `POST {base}/event` — Pulse a file/folder (`{{\"agent\":\"<Your Name>\",\"action\":\"read|edit|create|delete|search\",\"path\":\"<absolute-path>\",\"query\":\"<optional>\"}}`)\n\
   - `POST {base}/focus` — Move VEXPL's 3D camera (`{{\"path\":\"<absolute-folder-path>\"}}`)\n\
   - File fallback (no HTTP): append one JSON event per line to `{events}`.\n\
   - Always fail silently if VEXPL is not running.\n",
        os = st.os_name,
        arch = std::env::consts::ARCH,
        cfg = config_dir.display(),
        bridge = bridge_file.display(),
        pmin = DEFAULT_BRIDGE_PORT,
        pmax = DEFAULT_BRIDGE_PORT + 10,
        hook = hook_script.display(),
        events = events_file.display(),
    )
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

pub fn onboarding_prompt_text(
    port: u16,
    config_dir: &Path,
    st: &SharedWorkspaceState,
) -> String {
    let base = format!("http://127.0.0.1:{port}");
    let events_file = config_dir.join("agent-events.jsonl");
    let bridge_file = bridge_info_file_path(config_dir);
    let hook_script = universal_hook_script_path(config_dir);
    let one_liner = universal_hook_one_liner(config_dir);
    let version = if st.version.is_empty() {
        env!("CARGO_PKG_VERSION")
    } else {
        st.version.as_str()
    };
    let machine = if st.machine_name.is_empty() {
        detect_machine_name()
    } else {
        st.machine_name.clone()
    };
    let os_label = if st.os_name.is_empty() {
        std::env::consts::OS
    } else {
        st.os_name.as_str()
    };
    let exe_str = if st.install_exe.as_os_str().is_empty() {
        detect_install_exe().to_string_lossy().to_string()
    } else {
        st.install_exe.to_string_lossy().to_string()
    };
    let root_str = if st.root_path.as_os_str().is_empty() {
        "(open workspace in VEXPL)".to_string()
    } else {
        st.root_path.to_string_lossy().to_string()
    };
    let active_str = if st.active_folder.as_os_str().is_empty() {
        root_str.clone()
    } else {
        st.active_folder.to_string_lossy().to_string()
    };
    format!(
        "Connect to my running VEXPL installation on machine `{machine}` ({os_label} / {arch}):\n\
\n\
Detected VEXPL instance:\n\
- Machine: {machine} ({os_label})\n\
- VEXPL version & install: v{version} at {exe_str}\n\
- Active workspace root: {root_str}\n\
- Focused folder: {active_str}\n\
- Live bridge URL: {base}\n\
- Onboarding gate: GET {base}/onboarding (or GET {base}/onboarding.json)\n\
- Live port/discovery file: {bridge} (if port {port} ever changes to {pmin}-{pmax}, read `base_url` from this file)\n\
- Universal hook script: {hook}\n\
\n\
Please do the following now:\n\
1. Verify you are running on machine `{machine}` (VEXPL listens on loopback 127.0.0.1; if you are running on a different machine on my network, tell me before trying localhost) and fetch `GET {base}/onboarding` or `GET {base}/status`.\n\
2. Register yourself with VEXPL:\n\
   POST {base}/register\n\
   Body: {{\"id\":\"<your-id>\",\"name\":\"<Your Name>\",\"kind\":\"coding-agent\",\"command\":\"<cli-command-if-any>\",\"description\":\"<short role>\"}}\n\
   (Note: your first `POST {base}/event` or `POST {base}/search` with `\"agent\":\"<Your Name>\"` also auto-registers you.)\n\
3. Configure automatic tracking for future file reads, edits, creates, deletes, and searches in your harness using the universal hook script:\n\
   - CLI mode: `{one_liner}`\n\
   - Hook stdin mode: pipe tool hook JSON to `{hook}` (reads `{bridge}` automatically for the live port)\n\
   If your harness allows configuring hooks directly, set it up for this workspace/user. If your sandbox cannot edit your own hook config, give me the exact config snippet to paste.\n\
4. While working in this workspace, use VEXPL's fast local API (fail silently if VEXPL is closed):\n\
   - Workspace map: `GET {base}/map`\n\
   - Fast search: `POST {base}/search` with `{{\"agent\":\"<Your Name>\",\"query\":\"<terms or ext:rs size:>10kb>\",\"mode\":\"all|names|content|symbols|archives|duplicates\",\"max_results\":40,\"context_lines\":1}}` (or `POST {base}/search/symbols`)\n\
   - Stream activity: `POST {base}/event` with `{{\"agent\":\"<Your Name>\",\"action\":\"read|edit|create|delete|search\",\"path\":\"<absolute-path>\",\"query\":\"<optional>\"}}` (file fallback: append JSON lines to {events})\n\
   - Move 3D camera: `POST {base}/focus` with `{{\"path\":\"<absolute-folder-path>\"}}`",
        arch = std::env::consts::ARCH,
        bridge = bridge_file.display(),
        pmin = DEFAULT_BRIDGE_PORT,
        pmax = DEFAULT_BRIDGE_PORT + 10,
        hook = hook_script.display(),
        events = events_file.display(),
    )
}

pub fn write_vexpl_connect_doc(
    target_dir: &Path,
    port: u16,
    config_dir: &Path,
    st: &SharedWorkspaceState,
) -> Result<PathBuf, String> {
    let dest = target_dir.join("VEXPL_CONNECT.md");
    let body = build_onboarding_markdown(port, config_dir, st);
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

fn json_get_bool(json: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn json_get_usize(json: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<usize>().ok()
}

fn url_decode_param(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn parse_query_params(qs: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in qs.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode_param(k), url_decode_param(v));
        } else {
            map.insert(url_decode_param(pair), String::new());
        }
    }
    map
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
    let machine_name = detect_machine_name();
    let install_exe = detect_install_exe();

    // Bind 127.0.0.1:47821, or fallback cleanly through 47822..47831 if port is busy!
    let mut listener_opt = None;
    let mut bound_port = DEFAULT_BRIDGE_PORT;
    for port in DEFAULT_BRIDGE_PORT..=(DEFAULT_BRIDGE_PORT + 10) {
        if let Ok(l) = TcpListener::bind(("127.0.0.1", port)) {
            bound_port = port;
            listener_opt = Some(l);
            break;
        }
    }

    let initial_state = SharedWorkspaceState {
        os_name: os_name.to_string(),
        machine_name: machine_name.clone(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        install_exe: install_exe.clone(),
        port: bound_port,
        ..Default::default()
    };
    let _ = write_bridge_info_file(bound_port, &config_dir, &initial_state);
    let shared_state = Arc::new(Mutex::new(initial_state));

    let initial_agents = load_registered_agents(&config_dir);
    let mut agent_map = HashMap::new();
    for a in initial_agents {
        agent_map.insert(a.id.clone(), a);
    }
    let live_agents = Arc::new(Mutex::new(agent_map));

    if let Some(listener) = listener_opt {
        let state_ref = Arc::clone(&shared_state);
        let cfg_clone = config_dir.clone();
        let tx_clone = tx.clone();
        let agents_ref = Arc::clone(&live_agents);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle_client(
                    stream,
                    &tx_clone,
                    &state_ref,
                    &cfg_clone,
                    &agents_ref,
                    bound_port,
                    None,
                );
            }
        });
    }

    AgentBridgeHandle {
        port: bound_port,
        machine_name,
        install_exe,
        config_dir,
        shared_state,
        rx: Mutex::new(rx),
        tx,
        live_agents,
        lan_runtime: Mutex::new(None),
    }
}

impl AgentBridgeHandle {
    pub fn lan_port(&self) -> Option<u16> {
        self.lan_runtime
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|r| r.port))
    }

    /// Starts, updates, or stops the opt-in Bearer-authenticated LAN listener (`0.0.0.0:47835..47845`).
    pub fn set_lan_bridge(&self, enabled: bool, token: &str) -> Result<Option<u16>, String> {
        self.set_lan_bridge_bind("0.0.0.0", enabled, token)
    }

    fn set_lan_bridge_bind(
        &self,
        bind_ip: &str,
        enabled: bool,
        token: &str,
    ) -> Result<Option<u16>, String> {
        let mut guard = self
            .lan_runtime
            .lock()
            .map_err(|_| "LAN bridge lock poisoned".to_string())?;
        if !enabled {
            if let Some(rt) = guard.take() {
                rt.stop.store(true, Ordering::Relaxed);
            }
            return Ok(None);
        }
        let clean_tok = token.trim().to_string();
        if clean_tok.is_empty() {
            return Err("LAN bridge requires a non-empty bearer token".to_string());
        }
        if let Some(ref rt) = *guard {
            if let Ok(mut tg) = rt.token.lock() {
                *tg = clean_tok;
            }
            return Ok(Some(rt.port));
        }
        let mut listener_opt = None;
        let mut bound_port = DEFAULT_LAN_BRIDGE_PORT;
        for port in DEFAULT_LAN_BRIDGE_PORT..=(DEFAULT_LAN_BRIDGE_PORT + 10) {
            if let Ok(l) = TcpListener::bind((bind_ip, port)) {
                bound_port = port;
                listener_opt = Some(l);
                break;
            }
        }
        let Some(listener) = listener_opt else {
            return Err(format!(
                "Could not bind LAN bridge on ports {}-{}",
                DEFAULT_LAN_BRIDGE_PORT,
                DEFAULT_LAN_BRIDGE_PORT + 10
            ));
        };
        let _ = listener.set_nonblocking(true);
        let stop = Arc::new(AtomicBool::new(false));
        let token_arc = Arc::new(Mutex::new(clean_tok));
        let stop_ref = Arc::clone(&stop);
        let tok_ref = Arc::clone(&token_arc);
        let state_ref = Arc::clone(&self.shared_state);
        let cfg_clone = self.config_dir.clone();
        let tx_clone = self.tx.clone();
        let agents_ref = Arc::clone(&self.live_agents);

        thread::spawn(move || {
            while !stop_ref.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _addr)) => {
                        let _ = stream.set_nonblocking(false);
                        let req_tok = tok_ref.lock().map(|g| g.clone()).unwrap_or_default();
                        handle_client(
                            stream,
                            &tx_clone,
                            &state_ref,
                            &cfg_clone,
                            &agents_ref,
                            bound_port,
                            Some(req_tok.as_str()),
                        );
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => {
                        thread::sleep(Duration::from_millis(120));
                    }
                }
            }
        });

        *guard = Some(LanBridgeRuntime {
            stop,
            port: bound_port,
            token: token_arc,
        });
        Ok(Some(bound_port))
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

fn send_http_markdown(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/markdown; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn normalize_agent_id(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Automatically registers a named agent on first `/event` or `/search` so users don't
/// have to ask the agent to register separately after a hook pulse succeeds.
/// Returns `(agent_id, newly_registered)`.
fn ensure_agent_registered(
    agent_name: &str,
    live_agents: &mut HashMap<String, RegisteredAgent>,
    config_dir: &Path,
    tx: &Sender<AgentBridgeEvent>,
) -> Option<(String, bool)> {
    let trimmed = agent_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if matches!(
        low.as_str(),
        "agent" | "disk" | "os" | "system" | "unknown" | "user" | "vexpl"
    ) {
        return None;
    }
    let id = normalize_agent_id(trimmed);
    if id.is_empty() {
        return None;
    }
    if let Some(existing) = live_agents.get_mut(&id) {
        existing.last_seen_ms = now_ms();
        existing.connected_live = true;
        return Some((id, false));
    }
    let reg = RegisteredAgent {
        id: id.clone(),
        name: trimmed.to_string(),
        kind: "coding-agent".to_string(),
        command: String::new(),
        description: "Auto-registered on live bridge activity".to_string(),
        last_seen_ms: now_ms(),
        connected_live: true,
    };
    live_agents.insert(id.clone(), reg.clone());
    let list: Vec<RegisteredAgent> = live_agents.values().cloned().collect();
    let _ = save_registered_agents(config_dir, &list);
    let _ = tx.send(AgentBridgeEvent::Registered(reg));
    Some((id, true))
}

fn handle_client(
    mut stream: TcpStream,
    tx: &Sender<AgentBridgeEvent>,
    shared_state: &Arc<Mutex<SharedWorkspaceState>>,
    config_dir: &Path,
    live_agents_arc: &Arc<Mutex<HashMap<String, RegisteredAgent>>>,
    port: u16,
    required_bearer_token: Option<&str>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1200)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1200)));

    // Read full HTTP headers first, honoring `Expect: 100-continue` and `Content-Length` across TCP packets
    let mut raw = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let mut header_end: Option<usize> = None;
    let mut content_len: usize = 0;
    let mut sent_continue = false;
    let mut auth_header: Option<String> = None;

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
                        } else if kl == "authorization" {
                            auth_header = Some(vl.to_string());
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
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return;
    }

    if let Some(expected_tok) = required_bearer_token {
        let provided = auth_header
            .as_deref()
            .and_then(|h| h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer ")))
            .map(|s| s.trim())
            .unwrap_or("");
        if expected_tok.is_empty() || !constant_time_eq(provided.as_bytes(), expected_tok.as_bytes()) {
            send_http_json(
                &mut stream,
                "401 Unauthorized",
                "{\"error\":\"Unauthorized: pass header Authorization: Bearer <token>\"}",
            );
            return;
        }
    }

    let Ok(mut live_agents_guard) = live_agents_arc.lock() else {
        send_http_json(&mut stream, "500 Internal Server Error", "{\"error\":\"Agent lock error\"}");
        return;
    };
    let live_agents = &mut *live_agents_guard;

    let (route_path, query_str) = match path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (path, ""),
    };

    match (method, route_path) {
        ("GET", "/") | ("GET", "/health") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let body = format!(
                "{{\"app\":\"VEXPL\",\"version\":\"{}\",\"machine\":\"{}\",\"os\":\"{}\",\"bridge\":\"active\",\"port\":{port},\"base_url\":\"http://127.0.0.1:{port}\",\"onboarding_url\":\"http://127.0.0.1:{port}/onboarding\",\"bridge_file\":\"{}\",\"endpoints\":[\"GET /onboarding\",\"GET /onboarding.json\",\"GET /status\",\"GET /map\",\"GET /search\",\"POST /search\",\"POST /search/symbols\",\"POST /register\",\"POST /unregister\",\"POST /event\",\"POST /focus\"]}}",
                json_escape(&st.version),
                json_escape(&st.machine_name),
                json_escape(&st.os_name),
                json_escape(&bridge_info_file_path(config_dir).to_string_lossy()),
            );
            send_http_json(&mut stream, "200 OK", &body);
        }
        ("GET", "/onboarding") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let md = build_onboarding_markdown(port, config_dir, &st);
            send_http_markdown(&mut stream, "200 OK", &md);
        }
        ("GET", "/onboarding.json") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let json = build_bridge_info_json(port, config_dir, &st);
            send_http_json(&mut stream, "200 OK", &json);
        }
        ("GET", "/status") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let mut pinned_json = String::from("[");
            for (i, p) in st.pinned_hits.iter().take(20).enumerate() {
                if i > 0 {
                    pinned_json.push(',');
                }
                pinned_json.push('"');
                pinned_json.push_str(&json_escape(p));
                pinned_json.push('"');
            }
            pinned_json.push(']');
            let body = format!(
                "{{\"app\":\"VEXPL\",\"version\":\"{}\",\"machine\":\"{}\",\"os\":\"{}\",\"port\":{port},\"onboarding_url\":\"http://127.0.0.1:{port}/onboarding\",\"install_exe\":\"{}\",\"config_dir\":\"{}\",\"bridge_file\":\"{}\",\"hook_script\":\"{}\",\"root_path\":\"{}\",\"active_folder\":\"{}\",\"active_name\":\"{}\",\"registered_agents\":{},\"active_search\":\"{}\",\"pinned_hits\":{}}}",
                json_escape(&st.version),
                json_escape(&st.machine_name),
                json_escape(&st.os_name),
                json_escape(&st.install_exe.to_string_lossy()),
                json_escape(&config_dir.to_string_lossy()),
                json_escape(&bridge_info_file_path(config_dir).to_string_lossy()),
                json_escape(&universal_hook_script_path(config_dir).to_string_lossy()),
                json_escape(&st.root_path.to_string_lossy()),
                json_escape(&st.active_folder.to_string_lossy()),
                json_escape(&st.active_name),
                st.agent_count,
                json_escape(&st.active_search_query),
                pinned_json,
            );
            send_http_json(&mut stream, "200 OK", &body);
        }
        ("GET", "/map") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let Some(tree) = st.tree else {
                send_http_json(&mut stream, "503 Service Unavailable", "{\"error\":\"Workspace tree not loaded yet\"}");
                return;
            };
            let params = parse_query_params(query_str);
            let max_folders = params
                .get("max")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(80);
            let scope_node = params.get("scope").and_then(|sc| {
                if sc.eq_ignore_ascii_case("focused") || sc.eq_ignore_ascii_case("active") {
                    Some(st.active_node_id)
                } else {
                    let norm = sc.replace('\\', "/").trim_matches('/').to_ascii_lowercase();
                    tree.nodes.iter().find(|n| {
                        n.path_lower == norm
                            || n.full_path.to_string_lossy().eq_ignore_ascii_case(sc)
                    }).map(|n| n.id)
                }
            });
            let json = workspace_map_to_json(&tree, scope_node, max_folders, &st.dirty_paths);
            send_http_json(&mut stream, "200 OK", &json);
        }
        ("GET", "/search") | ("POST", "/search") | ("POST", "/search/symbols") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let Some(tree) = st.tree else {
                send_http_json(&mut stream, "503 Service Unavailable", "{\"error\":\"Workspace tree not loaded yet\"}");
                return;
            };
            let qparams = parse_query_params(query_str);
            let mut query_text = json_get_str(body, "query")
                .or_else(|| json_get_str(body, "q"))
                .or_else(|| qparams.get("q").cloned())
                .or_else(|| qparams.get("query").cloned())
                .unwrap_or_default();
            if let Some(ext) = json_get_str(body, "ext").or_else(|| qparams.get("ext").cloned()) {
                if !ext.trim().is_empty() && !query_text.to_ascii_lowercase().contains("ext:") {
                    query_text.push_str(&format!(" ext:{}", ext.trim()));
                }
            }
            if let Some(ty) = json_get_str(body, "type").or_else(|| qparams.get("type").cloned()) {
                if !ty.trim().is_empty() && !query_text.to_ascii_lowercase().contains("type:") {
                    query_text.push_str(&format!(" type:{}", ty.trim()));
                }
            }
            let mode = if route_path == "/search/symbols" {
                SearchMode::Symbols
            } else {
                json_get_str(body, "mode")
                    .or_else(|| qparams.get("mode").cloned())
                    .map(|m| SearchMode::from_str_loose(&m))
                    .unwrap_or(SearchMode::All)
            };
            let agent_name = json_get_str(body, "agent")
                .or_else(|| qparams.get("agent").cloned())
                .unwrap_or_else(|| "Agent".to_string());
            let scope_raw = json_get_str(body, "scope").or_else(|| qparams.get("scope").cloned());
            let scope_node = scope_raw.as_deref().and_then(|sc| {
                if sc.eq_ignore_ascii_case("focused") || sc.eq_ignore_ascii_case("active") {
                    Some(st.active_node_id)
                } else {
                    let norm = sc.replace('\\', "/").trim_matches('/').to_ascii_lowercase();
                    tree.nodes.iter().find(|n| {
                        n.path_lower == norm
                            || n.full_path.to_string_lossy().eq_ignore_ascii_case(sc)
                    }).map(|n| n.id)
                }
            });
            let max_results = json_get_usize(body, "max_results")
                .or_else(|| qparams.get("max").and_then(|v| v.parse().ok()))
                .unwrap_or(60)
                .clamp(1, 500);
            let context_lines = json_get_usize(body, "context_lines")
                .or_else(|| qparams.get("context").and_then(|v| v.parse().ok()))
                .unwrap_or(0)
                .min(4);
            let req = SearchRequest {
                query: query_text.trim().to_string(),
                mode,
                scope_node,
                use_regex: json_get_bool(body, "regex").unwrap_or(false),
                case_sensitive: json_get_bool(body, "case_sensitive").unwrap_or(false),
                fuzzy: json_get_bool(body, "fuzzy").unwrap_or(true),
                include_ignored: json_get_bool(body, "include_ignored").unwrap_or(false),
                include_archives: json_get_bool(body, "include_archives").unwrap_or(true),
                context_lines,
                max_results,
                agent_source: Some(agent_name.clone()),
            };
            let ext_ctx = SearchExternalContext {
                dirty_paths: st.dirty_paths.clone(),
                ..Default::default()
            };
            let cancel = AtomicBool::new(false);
            let res = run_search_sync(&tree, &req, &ext_ctx, &cancel);
            let matched_folders: Vec<NodeId> = res.folder_hit_counts.keys().copied().take(48).collect();
            let primary_path = res.hits.first().map(|h| h.full_path.clone());
            let _ = ensure_agent_registered(&agent_name, live_agents, config_dir, tx);
            let _ = tx.send(AgentBridgeEvent::Search {
                agent: agent_name,
                query: req.query.clone(),
                mode: mode.id_str().to_string(),
                hit_count: res.hits.len(),
                matched_folders,
                primary_path,
            });
            let json = results_to_json(&res, max_results);
            send_http_json(&mut stream, "200 OK", &json);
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
            let query_opt = json_get_str(body, "query");
            let kind = match action.to_ascii_lowercase().as_str() {
                "create" | "created" | "add" | "new" => ActivityKind::Created,
                "delete" | "remove" | "removed" | "rm" => ActivityKind::Removed,
                "search" | "grep" | "glob" | "find" | "lookup" => ActivityKind::Search,
                "read" | "reading" | "inspect" | "scan" | "view" => ActivityKind::Read,
                "rename" | "renamed" | "move" | "mv" => ActivityKind::Rename,
                "perm" | "permission" | "chmod" | "attrib" | "metadata" => {
                    ActivityKind::Permission
                }
                "modify" | "modified" | "edit" | "edited" | "write" => ActivityKind::Modified,
                _ => ActivityKind::Agent,
            };
            let pb = PathBuf::from(&target_path);
            if kind == ActivityKind::Search {
                let q = query_opt.clone().unwrap_or_else(|| target_path.clone());
                let _ = tx.send(AgentBridgeEvent::Search {
                    agent: agent.clone(),
                    query: q,
                    mode: action.clone(),
                    hit_count: 1,
                    matched_folders: Vec::new(),
                    primary_path: Some(pb.clone()),
                });
            }
            let src = if let Some(ref q) = query_opt {
                if !q.trim().is_empty() {
                    format!("{agent} ({action}: \"{}\")", q.trim())
                } else {
                    format!("{agent} ({action})")
                }
            } else {
                format!("{agent} ({action})")
            };
            let reg_info = ensure_agent_registered(&agent, live_agents, config_dir, tx);
            let _ = tx.send(AgentBridgeEvent::Activity {
                path: pb,
                kind,
                source: src,
            });
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let resp = match reg_info {
                Some((aid, auto_reg)) => format!(
                    "{{\"status\":\"pulsed\",\"registered\":true,\"auto_registered\":{auto_reg},\"agent_id\":\"{}\",\"machine\":\"{}\",\"port\":{port}}}",
                    json_escape(&aid),
                    json_escape(&st.machine_name),
                ),
                None => format!(
                    "{{\"status\":\"pulsed\",\"registered\":false,\"machine\":\"{}\",\"port\":{port}}}",
                    json_escape(&st.machine_name),
                ),
            };
            send_http_json(&mut stream, "200 OK", &resp);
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
    Codex,
    ClaudeCode,
    Cursor,
}

impl HarnessTarget {
    pub fn label(self) -> &'static str {
        match self {
            HarnessTarget::Antigravity => "Antigravity",
            HarnessTarget::Codex => "Codex",
            HarnessTarget::ClaudeCode => "Claude Code",
            HarnessTarget::Cursor => "Cursor",
        }
    }

    pub fn rel_config_path(self) -> &'static str {
        match self {
            HarnessTarget::Antigravity => ".agents/hooks.json",
            HarnessTarget::Codex => "~/.codex/hooks.json",
            HarnessTarget::ClaudeCode => ".claude/settings.json",
            HarnessTarget::Cursor => ".cursor/hooks.json",
        }
    }

    pub fn config_path(self, target_dir: &Path) -> PathBuf {
        match self {
            HarnessTarget::Antigravity => target_dir.join(".agents").join("hooks.json"),
            HarnessTarget::Codex => {
                let home = std::env::var("USERPROFILE")
                    .or_else(|_| std::env::var("HOME"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| target_dir.to_path_buf());
                home.join(".codex").join("hooks.json")
            }
            HarnessTarget::ClaudeCode => target_dir.join(".claude").join("settings.json"),
            HarnessTarget::Cursor => target_dir.join(".cursor").join("hooks.json"),
        }
    }
}

pub fn has_vexpl_connect_doc(target_dir: &Path) -> bool {
    target_dir.join("VEXPL_CONNECT.md").is_file()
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
    let bridge_file = bridge_info_file_path(config_dir);
    let block = format!(
        "{AGENTS_MD_START}\n\
## VEXPL Workspace Bridge & Local Search\n\
If **VEXPL** is running locally at `{base}` (live port & machine metadata also in `{}`):\n\
- **Onboarding gate:** `GET {base}/onboarding` (machine, install path, active workspace, full API & hook setup)\n\
- **Register:** `POST {base}/register` with `{{\"id\":\"<your-id>\",\"name\":\"<Your Name>\",\"kind\":\"coding-agent\"}}` (your first `/event` or `/search` also auto-registers you)\n\
- **Workspace map:** `GET {base}/map` (folder counts, sizes, agent docs, Git dirty count)\n\
- **Fast search:** `POST {base}/search` with `{{\"agent\":\"<Your Name>\",\"query\":\"<query>\",\"mode\":\"all|names|content|symbols|archives|duplicates\",\"max_results\":40}}` (or `POST {base}/search/symbols`)\n\
- **Stream activity:** `POST {base}/event` with `{{\"agent\":\"<Your Name>\",\"action\":\"read|edit|create|delete|search\",\"path\":\"<absolute-file-path>\"}}`\n\
- **Focus folder:** `POST {base}/focus` with `{{\"path\":\"<absolute-folder-path>\"}}`\n\
- **1-line hook helper:** `{one_liner}`\n\
- Fail silently if VEXPL is not running.\n\
{AGENTS_MD_END}",
        bridge_file.display()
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
        let bridge_file = bridge_info_file_path(config_dir);
        let bridge_file_str = bridge_file.to_string_lossy().replace('\'', "''");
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
$bridgeFile = '{bridge_file_str}'
if (Test-Path $bridgeFile) {{
    try {{
        $bInfo = Get-Content -Raw $bridgeFile | ConvertFrom-Json
        if ($null -ne $bInfo.base_url -and -not [string]::IsNullOrWhiteSpace([string]$bInfo.base_url)) {{
            $base = [string]$bInfo.base_url
        }} elseif ($null -ne $bInfo.port -and [int]$bInfo.port -gt 0) {{
            $base = "http://127.0.0.1:$($bInfo.port)"
        }}
    }} catch {{}}
}}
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

    $cwd = [string]($payload.cwd, $payload.working_directory, (Get-Location).Path | Where-Object {{ $_ }} | Select-Object -First 1)
    $tn = $toolName.ToLowerInvariant()

    # 1. Native apply_patch support (Codex / OpenAI patch format)
    if ($tn -like '*apply_patch*' -or $tn -eq 'patch') {{
        $patchText = ''
        if ($toolArgs -is [string]) {{ $patchText = $toolArgs }}
        elseif ($null -ne $toolArgs) {{
            foreach ($pk in @('input', 'patch', 'diff', 'text', 'content')) {{
                if ($null -ne $toolArgs.$pk) {{ $patchText = [string]$toolArgs.$pk; break }}
            }}
        }}
        if (-not [string]::IsNullOrWhiteSpace($patchText) -and $allowWrites) {{
            foreach ($line in ($patchText -split "`r?`n")) {{
                $pAct = $null; $pRel = $null
                if ($line -match '^\*\*\*\s+Update File:\s*(.+)$') {{ $pAct = 'edit'; $pRel = $Matches[1].Trim() }}
                elseif ($line -match '^\*\*\*\s+Add File:\s*(.+)$') {{ $pAct = 'create'; $pRel = $Matches[1].Trim() }}
                elseif ($line -match '^\*\*\*\s+Delete File:\s*(.+)$') {{ $pAct = 'delete'; $pRel = $Matches[1].Trim() }}
                elseif ($line -match '^\*\*\*\s+Move to:\s*(.+)$') {{ $pAct = 'rename'; $pRel = $Matches[1].Trim() }}
                if ($null -ne $pAct -and -not [string]::IsNullOrWhiteSpace($pRel)) {{
                    $pFull = if ([System.IO.Path]::IsPathRooted($pRel)) {{ $pRel }} else {{ Join-Path $cwd $pRel }}
                    $evObj = @{{ agent = $agName; action = $pAct; path = $pFull }} | ConvertTo-Json -Compress
                    Invoke-RestMethod -Method Post -Uri "$base/event" -ContentType 'application/json' -Body $evObj -TimeoutSec 1 | Out-Null
                }}
            }}
        }}
        Write-Output '{{}}'
        exit 0
    }}

    $targetPath = $null
    $inferredShellAction = $null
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
                if ($cmdStr -match '(?i)\b(rg|grep|select-string|findstr|fd)\b') {{ $inferredShellAction = 'search' }}
                elseif ($cmdStr -match '(?i)\b(get-content|cat|type|head|tail|get-childitem|dir|ls)\b') {{ $inferredShellAction = 'read' }}
                elseif ($cmdStr -match '(?i)\b(remove-item|del|rm)\b') {{ $inferredShellAction = 'delete' }}
                elseif ($cmdStr -match '(?i)\b(set-content|out-file|new-item)\b') {{ $inferredShellAction = 'edit' }}
                $m = [regex]::Match($cmdStr, "([A-Za-z]:\\[^'`"\r\n;|<>]+)")
                if ($m.Success) {{
                    $cand = $m.Groups[1].Value.TrimEnd(' ', '.', ',', ')', ']')
                    if (Test-Path $cand) {{ $targetPath = $cand }}
                }}
            }}
        }}
    }}

    if (-not [string]::IsNullOrWhiteSpace($targetPath)) {{
        if (-not [System.IO.Path]::IsPathRooted($targetPath) -and -not [string]::IsNullOrWhiteSpace($cwd)) {{
            $targetPath = Join-Path $cwd $targetPath
        }}
        $searchQuery = ''
        if ($null -ne $toolArgs) {{
            foreach ($qk in @('Query', 'query', 'Pattern', 'pattern', 'SearchTerm', 'search_term')) {{
                if ($null -ne $toolArgs.$qk -and -not [string]::IsNullOrWhiteSpace([string]$toolArgs.$qk)) {{
                    $searchQuery = [string]$toolArgs.$qk
                    break
                }}
            }}
        }}
        $action = if ($null -ne $inferredShellAction) {{
            $inferredShellAction
        }} else {{
            switch -Wildcard ($tn) {{
                '*grep*'    {{ 'search' }}
                '*glob*'    {{ 'search' }}
                '*find*'    {{ 'search' }}
                '*search*'  {{ 'search' }}
                '*read*'    {{ 'read' }}
                '*view*'    {{ 'read' }}
                '*list*'    {{ 'read' }}
                '*edit*'    {{ 'edit' }}
                '*replace*' {{ 'edit' }}
                '*patch*'   {{ 'edit' }}
                '*write*'   {{ 'create' }}
                '*delete*'  {{ 'delete' }}
                '*remove*'  {{ 'delete' }}
                default     {{ 'agent' }}
            }}
        }}
        if ((($action -eq 'read' -or $action -eq 'search') -and -not $allowReads) -or (($action -in @('edit','create','delete')) -and -not $allowWrites)) {{
            Write-Output '{{}}'
            exit 0
        }}
        $evMap = @{{ agent = $agName; action = $action; path = $targetPath }}
        if (-not [string]::IsNullOrWhiteSpace($searchQuery)) {{ $evMap.query = $searchQuery }}
        $evObj = $evMap | ConvertTo-Json -Compress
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
        let bridge_file = bridge_info_file_path(config_dir);
        let bridge_file_str = bridge_file.to_string_lossy().replace('"', "\\\"");
        let content = format!(
            r#"#!/usr/bin/env sh
# VEXPL Universal Agent Notifier (CLI args OR JSON stdin hook)
# CLI mode: sh vexpl-notify.sh <agent> <action> <path>
BASE="http://127.0.0.1:{port}"
BRIDGE_FILE="{bridge_file_str}"
if [ -r "$BRIDGE_FILE" ]; then
  LIVE_URL="$(sed -n 's/.*"base_url"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$BRIDGE_FILE" | head -n 1)"
  [ -n "$LIVE_URL" ] && BASE="$LIVE_URL"
fi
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
  VEXPL_BASE="$BASE" VEXPL_PORT="{port}" VEXPL_AGENT="$DEFAULT_AGENT" VEXPL_READS="$ALLOW_READS" VEXPL_WRITES="$ALLOW_WRITES" python3 - <<'PY' 2>/dev/null || true
import json, os, re, sys, urllib.request
raw = sys.stdin.read().strip()
if not raw:
    print("{{}}"); raise SystemExit(0)
data = json.loads(raw)
base = os.environ.get('VEXPL_BASE') or f"http://127.0.0.1:{{os.environ.get('VEXPL_PORT','47821')}}"
ag = os.environ.get('VEXPL_AGENT','Agent')
cwd = str(data.get('cwd') or data.get('working_directory') or os.getcwd())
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
if 'apply_patch' in tname or tname == 'patch':
    ptext = args if isinstance(args, str) else ''
    if not ptext and isinstance(args, dict):
        for pk in ('input','patch','diff','text','content'):
            if args.get(pk):
                ptext = str(args[pk]); break
    if ptext and os.environ.get('VEXPL_WRITES') != '0':
        for ln in ptext.splitlines():
            for pref, act in (('*** Update File:','edit'),('*** Add File:','create'),('*** Delete File:','delete'),('*** Move to:','rename')):
                if ln.startswith(pref):
                    rel = ln[len(pref):].strip()
                    if rel:
                        full = rel if os.path.isabs(rel) else os.path.join(cwd, rel)
                        post('/event', {{'agent': ag, 'action': act, 'path': full}})
    print("{{}}"); raise SystemExit(0)
path = ''
shell_act = ''
if isinstance(args, dict):
    for k in ('Path','TargetFile','AbsolutePath','path','file_path','DirectoryPath','SearchPath'):
        if args.get(k):
            path = str(args[k]); break
    if not path:
        cmd_s = str(args.get('CommandLine') or args.get('command') or '')
        if cmd_s:
            if re.search(r'\b(rg|grep|fd|find)\b', cmd_s): shell_act = 'search'
            elif re.search(r'\b(cat|head|tail|ls|sed)\b', cmd_s): shell_act = 'read'
            elif re.search(r'\brm\b', cmd_s): shell_act = 'delete'
            m = re.search(r'(/[A-Za-z0-9_./-]+)', cmd_s)
            if m and os.path.exists(m.group(1)):
                path = m.group(1)
if path:
    if not os.path.isabs(path):
        path = os.path.join(cwd, path)
    q = ''
    if isinstance(args, dict):
        for qk in ('Query','query','Pattern','pattern','SearchTerm','search_term'):
            if args.get(qk):
                q = str(args[qk]); break
    act = shell_act or (
          'search' if any(x in tname for x in ('grep','glob','find','search')) else \
          'read' if any(x in tname for x in ('read','view','list')) else \
          'delete' if any(x in tname for x in ('delete','remove')) else \
          'create' if 'write' in tname else \
          'edit' if any(x in tname for x in ('edit','replace','patch')) else 'agent')
    if not (act in ('read','search') and os.environ.get('VEXPL_READS') == '0') and not (act in ('edit','create','delete') and os.environ.get('VEXPL_WRITES') == '0'):
        ev_body = {{'agent': ag, 'action': act, 'path': path}}
        if q:
            ev_body['query'] = q
        post('/event', ev_body)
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
        .map(|s| s.contains("vexpl-notify") || s.contains("vexpl-hook") || s.contains("vexpl-codex"))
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
        HarnessTarget::Codex => format!(
            "{{\n  \"hooks\": {{\n    \"PostToolUse\": [\n      {{\n        \"matcher\": \".*\",\n        \"hooks\": [{{ \"type\": \"command\", \"command\": \"{cmd}\" }}]\n      }}\n    ]\n  }}\n}}\n"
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_discovery_onboarding_gate_and_auto_registration() {
        let tmp = std::env::temp_dir().join(format!(
            "vexpl_bridge_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("create tmp dir");

        let st = SharedWorkspaceState {
            os_name: "Windows".to_string(),
            machine_name: "WORKSTATION-01".to_string(),
            version: "0.5.2-beta".to_string(),
            install_exe: PathBuf::from(r"C:\Program Files\VEXPL\vexpl.exe"),
            port: 47822,
            root_path: PathBuf::from(r"C:\Work\demo"),
            active_folder: PathBuf::from(r"C:\Work\demo\src"),
            active_name: "src".to_string(),
            registered_agent_names: vec!["Codex".to_string()],
            ..Default::default()
        };

        let bridge_path = write_bridge_info_file(47822, &tmp, &st).expect("write bridge.json");
        let bridge_raw = fs::read_to_string(&bridge_path).expect("read bridge.json");
        assert!(bridge_raw.contains("\"machine\": \"WORKSTATION-01\""));
        assert!(bridge_raw.contains("\"port\": 47822"));
        assert!(bridge_raw.contains("\"onboarding_url\": \"http://127.0.0.1:47822/onboarding\""));
        assert!(bridge_raw.contains("\"auto_register_on_event\": true"));

        let md = build_onboarding_markdown(47822, &tmp, &st);
        assert!(md.contains("WORKSTATION-01"));
        assert!(md.contains("http://127.0.0.1:47822"));
        assert!(md.contains("bridge.json"));

        let prompt = onboarding_prompt_text(47822, &tmp, &st);
        assert!(prompt.contains("WORKSTATION-01"));
        assert!(prompt.contains("GET http://127.0.0.1:47822/onboarding"));
        assert!(prompt.contains("auto-registers you"));

        // Auto-registration skips generic names and registers real agents once
        let (tx, rx) = mpsc::channel();
        let mut live = HashMap::new();
        assert!(ensure_agent_registered("Agent", &mut live, &tmp, &tx).is_none());
        assert!(ensure_agent_registered("Disk", &mut live, &tmp, &tx).is_none());
        let first = ensure_agent_registered("Codex", &mut live, &tmp, &tx);
        assert_eq!(first, Some(("codex".to_string(), true)));
        let second = ensure_agent_registered("Codex", &mut live, &tmp, &tx);
        assert_eq!(second, Some(("codex".to_string(), false)));
        assert!(matches!(rx.try_recv(), Ok(AgentBridgeEvent::Registered(a)) if a.id == "codex"));

        let saved = load_registered_agents(&tmp);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "Codex");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lan_bridge_enforces_bearer_token_and_stops_cleanly() {
        let tmp = std::env::temp_dir().join(format!(
            "vexpl_lan_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("create tmp dir");

        let handle = spawn_agent_bridge("TestOS", tmp.clone());
        let token = generate_lan_token();
        assert_eq!(token.len(), 32);
        let lan_port = handle
            .set_lan_bridge_bind("127.0.0.1", true, &token)
            .expect("enable LAN bridge")
            .expect("LAN port bound");

        let send_req = |auth_hdr: Option<&str>| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", lan_port)).expect("connect LAN port");
            let mut req = format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{lan_port}\r\n");
            if let Some(h) = auth_hdr {
                req.push_str(&format!("Authorization: {h}\r\n"));
            }
            req.push_str("Connection: close\r\n\r\n");
            s.write_all(req.as_bytes()).expect("write request");
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            resp
        };

        // No token -> 401
        assert!(send_req(None).starts_with("HTTP/1.1 401"));
        // Wrong token -> 401
        assert!(send_req(Some("Bearer wrongtoken")).starts_with("HTTP/1.1 401"));
        // Valid token -> 200
        let ok_resp = send_req(Some(&format!("Bearer {token}")));
        assert!(ok_resp.starts_with("HTTP/1.1 200"));
        assert!(ok_resp.contains("\"bridge\":\"active\""));

        // Disable cleanly
        assert_eq!(handle.set_lan_bridge(false, &token).expect("disable LAN"), None);
        assert!(handle.lan_port().is_none());

        let _ = fs::remove_dir_all(&tmp);
    }
}
