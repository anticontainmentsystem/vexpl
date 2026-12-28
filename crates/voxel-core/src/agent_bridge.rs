use crate::scanner::{ActivityKind, NodeId, ScannedTree};
use crate::search::{
    results_to_json, run_search_sync, workspace_map_to_json, SearchExternalContext, SearchMode,
    SearchRequest,
};
use crate::widgets::{
    parse_rgb_hex_or_csv, sanitize_widget_id, BackdropHookPatch, BackdropMode, CanvasShape,
    CustomVoxelBadge, CustomWidgetDef, CustomWidgetSource, WallpaperFit, WidgetAction,
    WidgetOverlay, WidgetOverlayAnchor, WidgetRow,
};
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    WidgetRegister(Box<CustomWidgetDef>),
    WidgetState {
        id: String,
        status_badge: Option<String>,
        rows: Option<Vec<WidgetRow>>,
        actions: Option<Vec<WidgetAction>>,
        overlay: Option<Option<WidgetOverlay>>,
    },
    WidgetRemove(String),
    HookToast {
        message: String,
        is_alert: bool,
    },
    HookSetView(String),
    HookSetBackdrop(BackdropHookPatch),
    HookUpsertVoxelBadge(CustomVoxelBadge),
    HookRemoveVoxelBadge(String),
    AgentSettingsPatch(Box<AgentSettingsPatch>),
    AgentSettingsRevert,
    AgentReloadWidgets {
        id: String,
        installed: bool,
    },
    AgentLibraryWidget {
        id: String,
        install: bool,
    },
}

/// Complete patch payload for `POST /v1/settings` (gated by user opt-in `agent_full_control`).
/// Covers EVERY persisted and runtime VEXPL setting (Secrets Vault remains strictly off-limits).
#[derive(Debug, Clone, Default)]
pub struct AgentSettingsPatch {
    // Workspace & Navigation
    pub root_path: Option<String>,
    pub saved_root: Option<String>,
    pub pinned_folders: Option<Vec<String>>,
    pub workspace_tabs: Option<Vec<String>>,
    // Cache
    pub cache_enabled: Option<bool>,
    pub cache_dir: Option<String>,
    pub cache_exit_policy: Option<String>,
    // Right panel & Follow AI
    pub right_widget_order: Option<Vec<String>>,
    pub follow_ai_camera: Option<bool>,
    pub follow_ai_searches: Option<bool>,
    pub auto_turn_face: Option<bool>,
    pub lan_bridge_enabled: Option<bool>,
    // WorkspaceLayoutSettings (ALL 19 fields)
    pub drawer_open: Option<bool>,
    pub right_panel_open: Option<bool>,
    pub show_telemetry_terminal: Option<bool>,
    pub show_legend: Option<bool>,
    pub show_controls_widget: Option<bool>,
    pub show_notifications: Option<bool>,
    pub minimap_pinned: Option<bool>,
    pub left_panel_width: Option<f32>,
    pub right_panel_width: Option<f32>,
    pub include_system: Option<bool>,
    pub include_symlinks: Option<bool>,
    pub direct_only: Option<bool>,
    pub editor_follow_agent: Option<bool>,
    pub editor_highlight_changes: Option<bool>,
    pub match_rf_accent: Option<bool>,
    pub prefer_rustyfiles_fm: Option<bool>,
    pub auto_check_updates: Option<bool>,
    pub pan_mouse_button: Option<String>,
    pub pan_hold_key: Option<String>,
    // Runtime view, drawer tab, RustyFiles live sync, and 3D Backdrop
    pub view_mode: Option<String>,
    pub drawer_tab: Option<String>,
    pub follow_rustyfiles: Option<bool>,
    pub sync_vexpl_to_rf: Option<bool>,
    pub follow_rf_auto_root: Option<bool>,
    pub backdrop: Option<BackdropHookPatch>,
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
    pub active_widgets: Vec<(String, String)>,
    // Widget API v2 live context & event bus
    pub overlay_mode_name: String,
    pub backdrop_mode_name: String,
    pub grid_visible: bool,
    pub labyrinth_active: bool,
    pub git_branch: String,
    pub git_head_commit: String,
    pub git_dirty_files: Vec<String>,
    pub telemetry_counts: [u64; 6], // [created, modified, removed, reads, searches, alerts]
    pub recent_telemetry: Vec<(String, String, String, String, bool)>,
    pub watchdog_unack: usize,
    pub widget_states: HashMap<String, HashMap<String, String>>,
    pub event_seq: u64,
    pub event_log: Vec<(u64, String, String)>, // (seq, event_type, raw_json_payload)
    // Opt-in Agent Control Grants (strictly user-controlled, OFF by default)
    pub agent_full_control: bool,
    pub agent_widget_install: bool,
    /// Complete JSON snapshot of EVERY VEXPL setting served by `GET /v1/settings`.
    pub settings_json: String,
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

impl AgentBridgeHandle {
    /// Appends a live event to the Widget API v2 event stream (`GET /v1/events` & `GET /v1/stream`).
    pub fn push_live_event(&self, event_type: &str, payload_json: String) {
        if let Ok(mut st) = self.shared_state.lock() {
            st.event_seq = st.event_seq.wrapping_add(1).max(1);
            let seq = st.event_seq;
            st.event_log
                .push((seq, event_type.to_string(), payload_json));
            if st.event_log.len() > 120 {
                let drop_n = st.event_log.len() - 120;
                st.event_log.drain(0..drop_n);
            }
        }
    }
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
    \"POST /focus\",\n\
    \"GET /widgets\",\n\
    \"POST /widgets/register\",\n\
    \"GET /widgets/<id>/state\",\n\
    \"POST /widgets/<id>/state\",\n\
    \"POST /widgets/<id>/overlay\",\n\
    \"DELETE /widgets/<id>/overlay\",\n\
    \"DELETE /widgets/<id>\",\n\
    \"GET /v1/context\",\n\
    \"GET /v1/events\",\n\
    \"GET /v1/stream\",\n\
    \"POST /v1/hooks/toast\",\n\
    \"POST /v1/hooks/view\",\n\
    \"POST /v1/hooks/backdrop\",\n\
    \"POST /v1/hooks/voxel-badge\",\n\
    \"DELETE /v1/hooks/voxel-badge/<id>\",\n\
    \"GET /v1/permissions\",\n\
    \"GET /v1/settings\",\n\
    \"POST /v1/settings\",\n\
    \"POST /v1/settings/revert\",\n\
    \"POST /v1/widgets/install\",\n\
    \"DELETE /v1/widgets/<id>/uninstall\",\n\
    \"POST /v1/widgets/library\"\n\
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
   - **Widget API v2:** `GET {base}/v1/context`, `GET {base}/v1/events?since=0`, `GET {base}/v1/stream` (SSE), `GET/POST {base}/widgets/<id>/state`, `POST/DELETE {base}/widgets/<id>/overlay`, `POST {base}/v1/hooks/toast|view|backdrop|voxel-badge`, `DELETE {base}/v1/hooks/voxel-badge/<id>`\n\
   - **Full Settings & External Widget Authoring (if granted by user in AI & MCP):** `GET {base}/v1/permissions`, `GET {base}/v1/settings`, `POST {base}/v1/settings` (all settings), `POST {base}/v1/settings/revert`, `POST {base}/v1/widgets/install` (`id`, `widget_toml`, optional `script_name`/`script_content`), `DELETE {base}/v1/widgets/<id>/uninstall`, `POST {base}/v1/widgets/library`\n\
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

/// Finds the value slice right after `:` for a top-level key in a JSON object `{ ... }`.
/// Properly skips nested objects, arrays, and string literals so nested keys (e.g. `overlay.rows`)
/// never shadow top-level keys (e.g. `rows`).
fn json_find_top_level_value<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let bytes = json.as_bytes();
    let start_brace = bytes.iter().position(|&b| b == b'{')?;
    let mut i = start_brace + 1;
    let mut obj_depth = 1usize;
    let mut arr_depth = 0usize;
    let mut expect_key = true;

    while i < bytes.len() && obj_depth > 0 {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' | b'\n' => {
                i += 1;
            }
            b'"' => {
                let str_start = i + 1;
                i += 1;
                let mut esc = false;
                while i < bytes.len() {
                    if esc {
                        esc = false;
                    } else if bytes[i] == b'\\' {
                        esc = true;
                    } else if bytes[i] == b'"' {
                        break;
                    }
                    i += 1;
                }
                if i >= bytes.len() {
                    return None;
                }
                let str_end = i;
                i += 1; // past closing '"'

                if obj_depth == 1 && arr_depth == 0 && expect_key {
                    let mut j = i;
                    while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j] == b':' {
                        let candidate = &json[str_start..str_end];
                        if candidate == key {
                            return Some(json[j + 1..].trim_start());
                        }
                        expect_key = false;
                        i = j + 1;
                        continue;
                    }
                }
            }
            b'{' => {
                obj_depth += 1;
                i += 1;
            }
            b'}' => {
                obj_depth = obj_depth.saturating_sub(1);
                i += 1;
            }
            b'[' => {
                arr_depth += 1;
                i += 1;
            }
            b']' => {
                arr_depth = arr_depth.saturating_sub(1);
                i += 1;
            }
            b',' => {
                if obj_depth == 1 && arr_depth == 0 {
                    expect_key = true;
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    None
}

fn json_get_str(json: &str, key: &str) -> Option<String> {
    let after = json_find_top_level_value(json, key)?;
    let after_q = after.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = after_q.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('b') => out.push('\x08'),
                Some('f') => out.push('\x0c'),
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    if let Ok(code) = u32::from_str_radix(&hex, 16) {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                }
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
    let after = json_find_top_level_value(json, key)?;
    if after.starts_with("true") {
        Some(true)
    } else if after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn json_get_usize(json: &str, key: &str) -> Option<usize> {
    let after = json_find_top_level_value(json, key)?;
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

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            _ => out.push(c),
        }
    }
    out
}

fn json_get_f32(body: &str, key: &str) -> Option<f32> {
    let rest = json_find_top_level_value(body, key)?;
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+' || *c == 'e' || *c == 'E')
        .collect();
    num.parse::<f32>().ok()
}

/// Extracts top-level JSON objects inside `"<key>": [ { ... }, { ... } ]`.
fn json_get_array_objects(body: &str, key: &str) -> Option<Vec<String>> {
    let rest = json_find_top_level_value(body, key)?;
    if !rest.starts_with('[') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::new();
    let mut i = 1usize;
    let mut in_str = false;
    let mut esc = false;
    let mut arr_depth = 1usize;
    let mut obj_depth = 0usize;
    let mut obj_start = 0usize;
    while i < bytes.len() && arr_depth > 0 {
        let b = bytes[i];
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else {
            match b {
                b'"' => in_str = true,
                b'[' => arr_depth += 1,
                b']' => arr_depth -= 1,
                b'{' => {
                    if obj_depth == 0 {
                        obj_start = i;
                    }
                    obj_depth += 1;
                }
                b'}' => {
                    if obj_depth > 0 {
                        obj_depth -= 1;
                        if obj_depth == 0 {
                            out.push(rest[obj_start..=i].to_string());
                        }
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    Some(out)
}

fn json_get_object(body: &str, key: &str) -> Option<String> {
    let after = json_find_top_level_value(body, key)?;
    if !after.starts_with('{') {
        return None;
    }
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(after[..=i].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

fn json_get_f32_array(body: &str, key: &str) -> Option<Vec<f32>> {
    let after = json_find_top_level_value(body, key)?;
    if !after.starts_with('[') {
        return None;
    }
    let end = after.find(']')?;
    let inner = &after[1..end];
    Some(
        inner
            .split(',')
            .filter_map(|t| t.trim().parse::<f32>().ok())
            .collect(),
    )
}

fn json_get_str_array(body: &str, key: &str) -> Option<Vec<String>> {
    let after = json_find_top_level_value(body, key)?;
    if !after.starts_with('[') {
        return None;
    }
    let mut out = Vec::new();
    let mut chars = after[1..].chars();
    let mut in_str = false;
    let mut esc = false;
    let mut cur = String::new();
    while let Some(c) = chars.next() {
        if in_str {
            if esc {
                match c {
                    'n' => cur.push('\n'),
                    'r' => cur.push('\r'),
                    't' => cur.push('\t'),
                    'b' => cur.push('\x08'),
                    'f' => cur.push('\x0c'),
                    '"' => cur.push('"'),
                    '\\' => cur.push('\\'),
                    '/' => cur.push('/'),
                    'u' => {
                        let hex: String = chars.by_ref().take(4).collect();
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(ch) = char::from_u32(code) {
                                cur.push(ch);
                            }
                        }
                    }
                    other => cur.push(other),
                }
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_str = true;
        } else if c == ']' {
            break;
        }
    }
    Some(out)
}

fn parse_canvas_shapes_json(obj: &str) -> Vec<CanvasShape> {
    let Some(shape_objs) = json_get_array_objects(obj, "shapes") else {
        return Vec::new();
    };
    let mut shapes = Vec::new();
    for s in shape_objs {
        let kind = json_get_str(&s, "kind")
            .unwrap_or_else(|| "rect".to_string())
            .to_ascii_lowercase();
        let color_rgb = json_get_str(&s, "color")
            .and_then(|c| parse_rgb_hex_or_csv(&c))
            .unwrap_or([56, 189, 248]);
        let alpha = json_get_f32(&s, "alpha")
            .map(|a| {
                if a <= 1.0 {
                    (a.clamp(0.0, 1.0) * 255.0) as u8
                } else {
                    a.clamp(0.0, 255.0) as u8
                }
            })
            .unwrap_or(230);
        match kind.as_str() {
            "line" => shapes.push(CanvasShape::Line {
                x1: json_get_f32(&s, "x1").unwrap_or(0.0),
                y1: json_get_f32(&s, "y1").unwrap_or(0.0),
                x2: json_get_f32(&s, "x2").unwrap_or(10.0),
                y2: json_get_f32(&s, "y2").unwrap_or(10.0),
                color_rgb,
                width: json_get_f32(&s, "width").unwrap_or(1.5).clamp(0.5, 12.0),
            }),
            "circle" => shapes.push(CanvasShape::Circle {
                x: json_get_f32(&s, "x").unwrap_or(0.0),
                y: json_get_f32(&s, "y").unwrap_or(0.0),
                r: json_get_f32(&s, "r").unwrap_or(4.0).clamp(0.5, 200.0),
                color_rgb,
                alpha,
                filled: json_get_bool(&s, "filled").unwrap_or(true),
            }),
            "text" => {
                let text = json_get_str(&s, "text").unwrap_or_default();
                if !text.is_empty() {
                    shapes.push(CanvasShape::Text {
                        x: json_get_f32(&s, "x").unwrap_or(4.0),
                        y: json_get_f32(&s, "y").unwrap_or(4.0),
                        text,
                        color_rgb,
                        size: json_get_f32(&s, "size").unwrap_or(10.0).clamp(7.0, 28.0),
                    });
                }
            }
            _ => shapes.push(CanvasShape::Rect {
                x: json_get_f32(&s, "x").unwrap_or(0.0),
                y: json_get_f32(&s, "y").unwrap_or(0.0),
                w: json_get_f32(&s, "w").unwrap_or(10.0).max(1.0),
                h: json_get_f32(&s, "h").unwrap_or(10.0).max(1.0),
                color_rgb,
                alpha,
                filled: json_get_bool(&s, "filled").unwrap_or(true),
            }),
        }
    }
    shapes
}

fn parse_widget_rows_json(body: &str) -> Option<Vec<WidgetRow>> {
    let objs = json_get_array_objects(body, "rows")?;
    let mut rows = Vec::new();
    for obj in objs {
        let kind = json_get_str(&obj, "kind")
            .unwrap_or_else(|| "kv".to_string())
            .to_ascii_lowercase();
        let color_rgb = json_get_str(&obj, "color").and_then(|c| parse_rgb_hex_or_csv(&c));
        match kind.as_str() {
            "progress" | "bar" => {
                rows.push(WidgetRow::Progress {
                    label: json_get_str(&obj, "label").unwrap_or_default(),
                    percent: json_get_f32(&obj, "percent").unwrap_or(0.0).clamp(0.0, 100.0),
                    detail: json_get_str(&obj, "detail").unwrap_or_default(),
                    color_rgb,
                });
            }
            "text" | "note" => {
                let text = json_get_str(&obj, "text")
                    .or_else(|| json_get_str(&obj, "value"))
                    .unwrap_or_default();
                let muted = json_get_bool(&obj, "muted").unwrap_or(false);
                if !text.is_empty() {
                    rows.push(WidgetRow::Text { text, muted });
                }
            }
            "sparkline" | "chart" => {
                rows.push(WidgetRow::Sparkline {
                    label: json_get_str(&obj, "label").unwrap_or_default(),
                    values: json_get_f32_array(&obj, "values").unwrap_or_default(),
                    color_rgb,
                    detail: json_get_str(&obj, "detail").unwrap_or_default(),
                });
            }
            "badges" | "pills" => {
                let label = json_get_str(&obj, "label").unwrap_or_default();
                let default_rgb = color_rgb.unwrap_or([56, 189, 248]);
                let mut items = Vec::new();
                if let Some(badge_objs) = json_get_array_objects(&obj, "items") {
                    for bo in badge_objs {
                        if let Some(txt) = json_get_str(&bo, "text").or_else(|| json_get_str(&bo, "label")) {
                            let c = json_get_str(&bo, "color")
                                .and_then(|s| parse_rgb_hex_or_csv(&s))
                                .unwrap_or(default_rgb);
                            items.push((txt, c));
                        }
                    }
                }
                if items.is_empty() {
                    if let Some(strs) = json_get_str_array(&obj, "items") {
                        for s in strs {
                            if let Some((txt, col)) = s.split_once('|') {
                                items.push((
                                    txt.trim().to_string(),
                                    parse_rgb_hex_or_csv(col).unwrap_or(default_rgb),
                                ));
                            } else {
                                items.push((s, default_rgb));
                            }
                        }
                    }
                }
                rows.push(WidgetRow::Badges { label, items });
            }
            "canvas" => {
                rows.push(WidgetRow::Canvas {
                    width: json_get_f32(&obj, "width").unwrap_or(220.0).clamp(60.0, 480.0),
                    height: json_get_f32(&obj, "height").unwrap_or(110.0).clamp(40.0, 360.0),
                    bg_rgb: json_get_str(&obj, "bg")
                        .and_then(|c| parse_rgb_hex_or_csv(&c))
                        .unwrap_or([8, 13, 24]),
                    shapes: parse_canvas_shapes_json(&obj),
                });
            }
            "toggle" | "checkbox" | "switch" => {
                let label = json_get_str(&obj, "label").unwrap_or_else(|| "Toggle".to_string());
                let key = json_get_str(&obj, "key")
                    .map(|s| sanitize_widget_id(&s))
                    .unwrap_or_else(|| sanitize_widget_id(&label));
                let value = json_get_bool(&obj, "value").unwrap_or(false);
                rows.push(WidgetRow::Toggle { key, label, value });
            }
            "slider" | "range" => {
                let label = json_get_str(&obj, "label").unwrap_or_else(|| "Slider".to_string());
                let key = json_get_str(&obj, "key")
                    .map(|s| sanitize_widget_id(&s))
                    .unwrap_or_else(|| sanitize_widget_id(&label));
                let min = json_get_f32(&obj, "min").unwrap_or(0.0);
                let max = json_get_f32(&obj, "max").unwrap_or(100.0).max(min + 0.01);
                let step = json_get_f32(&obj, "step").unwrap_or(1.0).max(0.01);
                let value = json_get_f32(&obj, "value").unwrap_or(min).clamp(min, max);
                let unit = json_get_str(&obj, "unit").unwrap_or_default();
                rows.push(WidgetRow::Slider {
                    key,
                    label,
                    value,
                    min,
                    max,
                    step,
                    unit,
                });
            }
            "select" | "dropdown" => {
                let label = json_get_str(&obj, "label").unwrap_or_else(|| "Select".to_string());
                let key = json_get_str(&obj, "key")
                    .map(|s| sanitize_widget_id(&s))
                    .unwrap_or_else(|| sanitize_widget_id(&label));
                let options = json_get_str_array(&obj, "options").unwrap_or_default();
                let value = json_get_str(&obj, "value")
                    .filter(|s| !s.is_empty())
                    .or_else(|| options.first().cloned())
                    .unwrap_or_default();
                rows.push(WidgetRow::Select {
                    key,
                    label,
                    value,
                    options,
                });
            }
            "input" | "text_input" => {
                let label = json_get_str(&obj, "label").unwrap_or_else(|| "Input".to_string());
                let key = json_get_str(&obj, "key")
                    .map(|s| sanitize_widget_id(&s))
                    .unwrap_or_else(|| sanitize_widget_id(&label));
                let value = json_get_str(&obj, "value").unwrap_or_default();
                let placeholder = json_get_str(&obj, "placeholder").unwrap_or_default();
                rows.push(WidgetRow::Input {
                    key,
                    label,
                    value,
                    placeholder,
                });
            }
            "color" | "rgb" => {
                let label = json_get_str(&obj, "label").unwrap_or_else(|| "Color".to_string());
                let key = json_get_str(&obj, "key")
                    .map(|s| sanitize_widget_id(&s))
                    .unwrap_or_else(|| sanitize_widget_id(&label));
                let rgb = json_get_str(&obj, "value")
                    .or_else(|| json_get_str(&obj, "color"))
                    .and_then(|c| parse_rgb_hex_or_csv(&c))
                    .unwrap_or([56, 189, 248]);
                rows.push(WidgetRow::Color { key, label, rgb });
            }
            _ => {
                let label = json_get_str(&obj, "label").unwrap_or_default();
                let value = json_get_str(&obj, "value").unwrap_or_default();
                if !label.is_empty() || !value.is_empty() {
                    rows.push(WidgetRow::KeyValue {
                        label,
                        value,
                        color_rgb,
                    });
                }
            }
        }
    }
    Some(rows)
}

fn is_safe_widget_filename(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() || t.len() > 96 {
        return false;
    }
    if t.contains('/') || t.contains('\\') || t.contains("..") || t.contains(':') || t.contains('\0') {
        return false;
    }
    !t.starts_with('.')
}

fn parse_agent_settings_patch_json(body: &str) -> AgentSettingsPatch {
    let backdrop_obj = json_get_object(body, "backdrop");
    let has_flat_backdrop = json_get_str(body, "backdrop_mode").is_some()
        || json_get_bool(body, "grid_visible").is_some()
        || json_get_str(body, "grid_color").is_some()
        || json_get_f32(body, "grid_opacity").is_some()
        || json_get_f32(body, "grid_spacing").is_some()
        || json_get_f32(body, "grid_thickness").is_some()
        || json_get_str(body, "bg_color").is_some()
        || json_get_str(body, "wallpaper_path").is_some()
        || json_get_str(body, "wallpaper_fit").is_some()
        || json_get_f32(body, "wallpaper_dim").is_some()
        || json_get_bool(body, "wallpaper_grid_overlay").is_some()
        || json_get_bool(body, "wallpaper_parallax").is_some();

    let backdrop = if let Some(ref bobj) = backdrop_obj {
        Some(parse_backdrop_patch_json(bobj))
    } else if has_flat_backdrop {
        let mut p = parse_backdrop_patch_json(body);
        if let Some(bm) = json_get_str(body, "backdrop_mode") {
            p.mode = Some(BackdropMode::from_str(&bm));
        }
        Some(p)
    } else {
        None
    };

    AgentSettingsPatch {
        root_path: json_get_str(body, "root_path"),
        saved_root: json_get_str(body, "saved_root"),
        pinned_folders: json_get_str_array(body, "pinned_folders"),
        workspace_tabs: json_get_str_array(body, "workspace_tabs"),
        cache_enabled: json_get_bool(body, "cache_enabled"),
        cache_dir: json_get_str(body, "cache_dir"),
        cache_exit_policy: json_get_str(body, "cache_exit_policy"),
        right_widget_order: json_get_str_array(body, "right_widget_order"),
        follow_ai_camera: json_get_bool(body, "follow_ai_camera"),
        follow_ai_searches: json_get_bool(body, "follow_ai_searches"),
        auto_turn_face: json_get_bool(body, "auto_turn_face"),
        lan_bridge_enabled: json_get_bool(body, "lan_bridge_enabled"),
        drawer_open: json_get_bool(body, "drawer_open"),
        right_panel_open: json_get_bool(body, "right_panel_open"),
        show_telemetry_terminal: json_get_bool(body, "show_telemetry_terminal"),
        show_legend: json_get_bool(body, "show_legend"),
        show_controls_widget: json_get_bool(body, "show_controls_widget"),
        show_notifications: json_get_bool(body, "show_notifications"),
        minimap_pinned: json_get_bool(body, "minimap_pinned"),
        left_panel_width: json_get_f32(body, "left_panel_width"),
        right_panel_width: json_get_f32(body, "right_panel_width"),
        include_system: json_get_bool(body, "include_system"),
        include_symlinks: json_get_bool(body, "include_symlinks"),
        direct_only: json_get_bool(body, "direct_only"),
        editor_follow_agent: json_get_bool(body, "editor_follow_agent"),
        editor_highlight_changes: json_get_bool(body, "editor_highlight_changes"),
        match_rf_accent: json_get_bool(body, "match_rf_accent"),
        prefer_rustyfiles_fm: json_get_bool(body, "prefer_rustyfiles_fm"),
        auto_check_updates: json_get_bool(body, "auto_check_updates"),
        pan_mouse_button: json_get_str(body, "pan_mouse_button"),
        pan_hold_key: json_get_str(body, "pan_hold_key"),
        view_mode: json_get_str(body, "view_mode"),
        drawer_tab: json_get_str(body, "drawer_tab"),
        follow_rustyfiles: json_get_bool(body, "follow_rustyfiles"),
        sync_vexpl_to_rf: json_get_bool(body, "sync_vexpl_to_rf"),
        follow_rf_auto_root: json_get_bool(body, "follow_rf_auto_root"),
        backdrop,
    }
}

fn parse_backdrop_patch_json(obj: &str) -> BackdropHookPatch {
    BackdropHookPatch {
        mode: json_get_str(obj, "mode").map(|m| BackdropMode::from_str(&m)),
        grid_visible: json_get_bool(obj, "grid_visible"),
        grid_color: json_get_str(obj, "grid_color").and_then(|c| parse_rgb_hex_or_csv(&c)),
        grid_opacity: json_get_f32(obj, "grid_opacity"),
        grid_spacing: json_get_f32(obj, "grid_spacing"),
        grid_thickness: json_get_f32(obj, "grid_thickness"),
        bg_color: json_get_str(obj, "bg_color").and_then(|c| parse_rgb_hex_or_csv(&c)),
        wallpaper_path: json_get_str(obj, "wallpaper_path"),
        wallpaper_fit: json_get_str(obj, "wallpaper_fit").map(|f| WallpaperFit::from_str(&f)),
        wallpaper_dim: json_get_f32(obj, "wallpaper_dim"),
        wallpaper_grid_overlay: json_get_bool(obj, "wallpaper_grid_overlay"),
        wallpaper_parallax: json_get_bool(obj, "wallpaper_parallax"),
    }
}

fn parse_widget_overlay_json(obj: &str) -> WidgetOverlay {
    WidgetOverlay {
        title: json_get_str(obj, "title").unwrap_or_else(|| "Widget Overlay".to_string()),
        anchor: json_get_str(obj, "anchor")
            .map(|s| WidgetOverlayAnchor::from_str(&s))
            .unwrap_or(WidgetOverlayAnchor::TopRight),
        movable: json_get_bool(obj, "movable").unwrap_or(true),
        custom_pos: None,
        width: json_get_f32(obj, "width").unwrap_or(240.0).clamp(140.0, 520.0),
        rows: parse_widget_rows_json(obj).unwrap_or_default(),
        visible: json_get_bool(obj, "visible").unwrap_or(true),
    }
}

fn parse_widget_actions_json(body: &str) -> Option<Vec<WidgetAction>> {
    let objs = json_get_array_objects(body, "actions")?;
    let mut actions = Vec::new();
    for obj in objs {
        let kind = json_get_str(&obj, "kind")
            .unwrap_or_else(|| "command".to_string())
            .to_ascii_lowercase();
        let label = json_get_str(&obj, "label").unwrap_or_else(|| "Run".to_string());
        match kind.as_str() {
            "focus" | "focus_path" => {
                if let Some(path) = json_get_str(&obj, "path") {
                    actions.push(WidgetAction::FocusPath { label, path });
                }
            }
            "url" | "open_url" => {
                if let Some(url) = json_get_str(&obj, "url") {
                    actions.push(WidgetAction::OpenUrl { label, url });
                }
            }
            "copy" | "copy_text" => {
                if let Some(text) = json_get_str(&obj, "text") {
                    actions.push(WidgetAction::CopyText { label, text });
                }
            }
            "view" | "overlay" | "set_overlay" | "set_view" => {
                let mode = json_get_str(&obj, "mode")
                    .or_else(|| json_get_str(&obj, "value"))
                    .unwrap_or_else(|| "standard".to_string());
                actions.push(WidgetAction::SetOverlay { label, mode });
            }
            "backdrop" | "set_backdrop" => {
                actions.push(WidgetAction::SetBackdrop {
                    label,
                    patch: parse_backdrop_patch_json(&obj),
                });
            }
            "toast" | "notify" => {
                let message = json_get_str(&obj, "message")
                    .or_else(|| json_get_str(&obj, "text"))
                    .unwrap_or_else(|| label.clone());
                let is_alert = json_get_bool(&obj, "is_alert").unwrap_or(false);
                actions.push(WidgetAction::Toast {
                    label,
                    message,
                    is_alert,
                });
            }
            "emit" | "event" | "callback" => {
                let event_name = json_get_str(&obj, "event")
                    .or_else(|| json_get_str(&obj, "event_name"))
                    .unwrap_or_else(|| sanitize_widget_id(&label));
                let payload = json_get_str(&obj, "payload").unwrap_or_default();
                actions.push(WidgetAction::EmitEvent {
                    label,
                    event_name,
                    payload,
                });
            }
            _ => {
                if let Some(command) =
                    json_get_str(&obj, "command").or_else(|| json_get_str(&obj, "cmd"))
                {
                    actions.push(WidgetAction::RunCommand { label, command });
                }
            }
        }
    }
    Some(actions)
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

    let sse_active = Arc::new(AtomicUsize::new(0));
    if let Some(listener) = listener_opt {
        let state_ref = Arc::clone(&shared_state);
        let cfg_clone = config_dir.clone();
        let tx_clone = tx.clone();
        let agents_ref = Arc::clone(&live_agents);
        let sse_ref = Arc::clone(&sse_active);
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
                    &sse_ref,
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

        let sse_ref = Arc::new(AtomicUsize::new(0));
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
                            &sse_ref,
                            Some(&stop_ref),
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

const MAX_CONCURRENT_SSE: usize = 16;

struct SseSlotGuard(Arc<AtomicUsize>);
impl Drop for SseSlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn is_allowed_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() {
        return true;
    }
    if h == "localhost"
        || h.starts_with("localhost:")
        || h == "127.0.0.1"
        || h.starts_with("127.0.0.1:")
        || h == "[::1]"
        || h.starts_with("[::1]:")
    {
        return true;
    }
    false
}

fn is_allowed_loopback_origin(origin: &str) -> bool {
    let o = origin.trim();
    let rest = o
        .strip_prefix("http://")
        .or_else(|| o.strip_prefix("https://"));
    let Some(authority) = rest else {
        return false;
    };
    let host_port = authority.split('/').next().unwrap_or("");
    !host_port.is_empty() && is_allowed_loopback_host(host_port)
}

fn send_http_json(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn send_http_markdown(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/markdown; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
    sse_active: &Arc<AtomicUsize>,
    stop_flag: Option<&Arc<AtomicBool>>,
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
    let mut origin_header: Option<String> = None;
    let mut host_header: Option<String> = None;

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
                        } else if kl == "origin" {
                            origin_header = Some(vl.to_string());
                        } else if kl == "host" {
                            host_header = Some(vl.to_string());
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

    // Prevent browser CSRF and DNS-rebinding attacks against the unauthenticated loopback bridge
    if required_bearer_token.is_none() {
        if let Some(ref host) = host_header {
            if !is_allowed_loopback_host(host) {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Forbidden Host header for loopback bridge\"}",
                );
                return;
            }
        }
        if let Some(ref origin) = origin_header {
            if !is_allowed_loopback_origin(origin) {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Cross-origin browser requests are blocked on the loopback bridge\"}",
                );
                return;
            }
        }
    }

    if method == "OPTIONS" {
        let acao = origin_header
            .as_deref()
            .filter(|o| is_allowed_loopback_origin(o))
            .map(|o| format!("Access-Control-Allow-Origin: {o}\r\nVary: Origin\r\n"))
            .unwrap_or_default();
        let resp = format!(
            "HTTP/1.1 204 No Content\r\n{acao}Access-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nConnection: close\r\n\r\n"
        );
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

    let (route_path, query_str) = match path.split_once('?') {
        Some((p, q)) => (p, q),
        None => (path, ""),
    };

    match (method, route_path) {
        ("GET", "/") | ("GET", "/health") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let body = format!(
                "{{\"app\":\"VEXPL\",\"version\":\"{}\",\"machine\":\"{}\",\"os\":\"{}\",\"bridge\":\"active\",\"port\":{port},\"base_url\":\"http://127.0.0.1:{port}\",\"onboarding_url\":\"http://127.0.0.1:{port}/onboarding\",\"bridge_file\":\"{}\",\"endpoints\":[\"GET /onboarding\",\"GET /onboarding.json\",\"GET /status\",\"GET /map\",\"GET /search\",\"POST /search\",\"POST /search/symbols\",\"POST /register\",\"POST /unregister\",\"POST /event\",\"POST /focus\",\"GET /widgets\",\"POST /widgets/register\",\"GET /widgets/<id>/state\",\"POST /widgets/<id>/state\",\"POST /widgets/<id>/overlay\",\"DELETE /widgets/<id>/overlay\",\"DELETE /widgets/<id>\",\"GET /v1/context\",\"GET /v1/events\",\"GET /v1/stream\",\"POST /v1/hooks/toast\",\"POST /v1/hooks/view\",\"POST /v1/hooks/backdrop\",\"POST /v1/hooks/voxel-badge\",\"DELETE /v1/hooks/voxel-badge/<id>\",\"GET /v1/permissions\",\"GET /v1/settings\",\"POST /v1/settings\",\"POST /v1/settings/revert\",\"POST /v1/widgets/install\",\"DELETE /v1/widgets/<id>/uninstall\",\"POST /v1/widgets/library\"]}}",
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
            if let Ok(mut live_agents) = live_agents_arc.lock() {
                let _ = ensure_agent_registered(&agent_name, &mut live_agents, config_dir, tx);
            }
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
            if let Ok(mut live_agents) = live_agents_arc.lock() {
                live_agents.insert(id.clone(), agent.clone());
                let list: Vec<RegisteredAgent> = live_agents.values().cloned().collect();
                let _ = save_registered_agents(config_dir, &list);
            }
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
            if let Ok(mut live_agents) = live_agents_arc.lock() {
                live_agents.remove(&id);
                let list: Vec<RegisteredAgent> = live_agents.values().cloned().collect();
                let _ = save_registered_agents(config_dir, &list);
            }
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
            let reg_info = live_agents_arc
                .lock()
                .ok()
                .and_then(|mut live_agents| {
                    ensure_agent_registered(&agent, &mut live_agents, config_dir, tx)
                });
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
        ("GET", "/widgets") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let mut arr = String::from("[");
            for (i, (wid, wname)) in st.active_widgets.iter().enumerate() {
                if i > 0 {
                    arr.push(',');
                }
                arr.push_str(&format!(
                    "{{\"id\":\"{}\",\"name\":\"{}\"}}",
                    json_escape(wid),
                    json_escape(wname)
                ));
            }
            arr.push(']');
            send_http_json(&mut stream, "200 OK", &format!("{{\"widgets\":{arr}}}"));
        }
        ("POST", "/widgets/register") => {
            let raw_name = json_get_str(body, "name")
                .or_else(|| json_get_str(body, "id"))
                .unwrap_or_default();
            if raw_name.trim().is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing name or id\"}");
                return;
            }
            let id = sanitize_widget_id(
                &json_get_str(body, "id").unwrap_or_else(|| raw_name.clone()),
            );
            let accent_rgb = json_get_str(body, "accent")
                .and_then(|c| parse_rgb_hex_or_csv(&c))
                .unwrap_or([56, 189, 248]);
            let overlay = json_get_object(body, "overlay").map(|o| parse_widget_overlay_json(&o));
            let def = CustomWidgetDef {
                id: id.clone(),
                name: raw_name,
                version: json_get_str(body, "version").unwrap_or_else(|| "1.0.0".to_string()),
                author: json_get_str(body, "author").unwrap_or_else(|| "Live API".to_string()),
                description: json_get_str(body, "description").unwrap_or_default(),
                accent_rgb,
                status_badge: json_get_str(body, "status_badge")
                    .or_else(|| json_get_str(body, "badge"))
                    .filter(|s| !s.is_empty()),
                script: None,
                rows: parse_widget_rows_json(body).unwrap_or_default(),
                actions: parse_widget_actions_json(body).unwrap_or_default(),
                state_values: HashMap::new(),
                overlay,
                source: CustomWidgetSource::LiveApi,
                visible: true,
                last_updated_ms: now_ms(),
            };
            let _ = tx.send(AgentBridgeEvent::WidgetRegister(Box::new(def)));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"widget_registered\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("POST", "/widgets/remove") => {
            let Some(id) = json_get_str(body, "id").filter(|s| !s.trim().is_empty()) else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing id\"}");
                return;
            };
            let id = sanitize_widget_id(&id);
            let _ = tx.send(AgentBridgeEvent::WidgetRemove(id.clone()));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"widget_removed\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("GET", p) if p.starts_with("/widgets/") && p.ends_with("/state") => {
            let Some(mid) = p.strip_prefix("/widgets/").and_then(|s| s.strip_suffix("/state")) else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            };
            if mid.is_empty() || mid.contains('/') {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let id = sanitize_widget_id(mid);
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let mut kv_json = String::from("{");
            if let Some(map) = st.widget_states.get(&id) {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        kv_json.push(',');
                    }
                    kv_json.push_str(&format!(
                        "\"{}\":\"{}\"",
                        json_escape(k),
                        json_escape(&map[*k])
                    ));
                }
            }
            kv_json.push('}');
            let mut interactions = String::from("[");
            let mut count = 0usize;
            for (seq, et, payload) in st.event_log.iter().rev() {
                if et == "widget_interaction" && payload.contains(&format!("\"widget_id\":\"{}\"", json_escape(&id))) {
                    if count > 0 {
                        interactions.push(',');
                    }
                    interactions.push_str(&format!("{{\"seq\":{seq},\"data\":{payload}}}"));
                    count += 1;
                    if count >= 20 {
                        break;
                    }
                }
            }
            interactions.push(']');
            send_http_json(
                &mut stream,
                "200 OK",
                &format!(
                    "{{\"id\":\"{}\",\"state\":{kv_json},\"interactions\":{interactions}}}",
                    json_escape(&id)
                ),
            );
        }
        ("POST", p) if p.starts_with("/widgets/") && p.ends_with("/state") => {
            let Some(mid) = p.strip_prefix("/widgets/").and_then(|s| s.strip_suffix("/state")) else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            };
            if mid.is_empty() || mid.contains('/') {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let id = sanitize_widget_id(mid);
            if id.is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let status_badge = json_get_str(body, "status_badge")
                .or_else(|| json_get_str(body, "badge"));
            let rows = parse_widget_rows_json(body);
            let actions = parse_widget_actions_json(body);
            let overlay = json_get_object(body, "overlay").map(|o| Some(parse_widget_overlay_json(&o)));
            let _ = tx.send(AgentBridgeEvent::WidgetState {
                id: id.clone(),
                status_badge,
                rows,
                actions,
                overlay,
            });
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"widget_updated\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("POST", p) if p.starts_with("/widgets/") && p.ends_with("/overlay") => {
            let Some(mid) = p.strip_prefix("/widgets/").and_then(|s| s.strip_suffix("/overlay")) else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            };
            if mid.is_empty() || mid.contains('/') {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let id = sanitize_widget_id(mid);
            if id.is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let ov = parse_widget_overlay_json(body);
            let _ = tx.send(AgentBridgeEvent::WidgetState {
                id: id.clone(),
                status_badge: None,
                rows: None,
                actions: None,
                overlay: Some(Some(ov)),
            });
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"overlay_updated\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("DELETE", p) if p.starts_with("/widgets/") && p.ends_with("/overlay") => {
            let Some(mid) = p.strip_prefix("/widgets/").and_then(|s| s.strip_suffix("/overlay")) else {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            };
            if mid.is_empty() || mid.contains('/') {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let id = sanitize_widget_id(mid);
            let _ = tx.send(AgentBridgeEvent::WidgetState {
                id: id.clone(),
                status_badge: None,
                rows: None,
                actions: None,
                overlay: Some(None),
            });
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"overlay_removed\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("DELETE", p) if p.starts_with("/widgets/") => {
            let raw_id = p.strip_prefix("/widgets/").unwrap_or("");
            if raw_id.is_empty() || raw_id.contains('/') {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let id = sanitize_widget_id(raw_id);
            if id.is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let _ = tx.send(AgentBridgeEvent::WidgetRemove(id.clone()));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"widget_removed\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("GET", "/v1/context") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let (total_files, total_bytes, top_folders_json) = if let Some(ref tree) = st.tree {
                let root = tree.root();
                let active = tree.nodes.get(st.active_node_id).unwrap_or(root);
                let mut kids: Vec<_> = active
                    .children
                    .iter()
                    .filter_map(|&cid| tree.nodes.get(cid))
                    .collect();
                kids.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
                let mut arr = String::from("[");
                for (i, n) in kids.into_iter().take(8).enumerate() {
                    if i > 0 {
                        arr.push(',');
                    }
                    arr.push_str(&format!(
                        "{{\"name\":\"{}\",\"path\":\"{}\",\"files\":{},\"bytes\":{},\"depth\":{}}}",
                        json_escape(&n.name),
                        json_escape(&n.full_path.to_string_lossy()),
                        n.total_file_count,
                        n.total_bytes,
                        n.max_sub_depth
                    ));
                }
                arr.push(']');
                (root.total_file_count, root.total_bytes, arr)
            } else {
                (0, 0, "[]".to_string())
            };
            let dirty_json: String = {
                let mut s = String::from("[");
                for (i, f) in st.git_dirty_files.iter().take(30).enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!("\"{}\"", json_escape(f)));
                }
                s.push(']');
                s
            };
            let agents_json: String = {
                let mut s = String::from("[");
                for (i, a) in st.registered_agent_names.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!("\"{}\"", json_escape(a)));
                }
                s.push(']');
                s
            };
            let recent_json: String = {
                let mut s = String::from("[");
                for (i, (k, cs, act, file, is_al)) in st.recent_telemetry.iter().take(12).enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!(
                        "{{\"kind\":\"{}\",\"callsign\":\"{}\",\"actor\":\"{}\",\"file\":\"{}\",\"is_alert\":{}}}",
                        json_escape(k),
                        json_escape(cs),
                        json_escape(act),
                        json_escape(file),
                        is_al
                    ));
                }
                s.push(']');
                s
            };
            let widgets_json: String = {
                let mut s = String::from("[");
                for (i, (wid, wname)) in st.active_widgets.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    s.push_str(&format!(
                        "{{\"id\":\"{}\",\"name\":\"{}\"}}",
                        json_escape(wid),
                        json_escape(wname)
                    ));
                }
                s.push(']');
                s
            };
            let payload = format!(
                "{{\"app\":\"VEXPL\",\"api_version\":2,\"version\":\"{}\",\"machine\":\"{}\",\"os\":\"{}\",\"port\":{},\"workspace\":{{\"root_path\":\"{}\",\"active_folder\":\"{}\",\"active_name\":\"{}\",\"active_node_id\":{},\"total_files\":{},\"total_bytes\":{},\"top_folders\":{top_folders_json}}},\"view\":{{\"overlay_mode\":\"{}\",\"backdrop_mode\":\"{}\",\"grid_visible\":{},\"labyrinth_active\":{}}},\"git\":{{\"branch\":\"{}\",\"head_commit\":\"{}\",\"dirty_count\":{},\"dirty_files\":{dirty_json}}},\"telemetry\":{{\"created\":{},\"modified\":{},\"removed\":{},\"reads\":{},\"searches\":{},\"alerts\":{},\"recent\":{recent_json}}},\"watchdog\":{{\"unacknowledged\":{},\"alerts\":{}}},\"agents\":{{\"count\":{},\"names\":{agents_json}}},\"widgets\":{widgets_json},\"event_seq\":{}}}",
                json_escape(&st.version),
                json_escape(&st.machine_name),
                json_escape(&st.os_name),
                st.port,
                json_escape(&st.root_path.to_string_lossy()),
                json_escape(&st.active_folder.to_string_lossy()),
                json_escape(&st.active_name),
                st.active_node_id,
                total_files,
                total_bytes,
                json_escape(if st.overlay_mode_name.is_empty() { "standard" } else { &st.overlay_mode_name }),
                json_escape(if st.backdrop_mode_name.is_empty() { "grid" } else { &st.backdrop_mode_name }),
                st.grid_visible,
                st.labyrinth_active,
                json_escape(&st.git_branch),
                json_escape(&st.git_head_commit),
                st.git_dirty_files.len(),
                st.telemetry_counts[0],
                st.telemetry_counts[1],
                st.telemetry_counts[2],
                st.telemetry_counts[3],
                st.telemetry_counts[4],
                st.telemetry_counts[5],
                st.watchdog_unack,
                st.telemetry_counts[5],
                st.agent_count,
                st.event_seq,
            );
            send_http_json(&mut stream, "200 OK", &payload);
        }
        ("GET", "/v1/events") => {
            let qparams = parse_query_params(query_str);
            let since: u64 = qparams
                .get("since")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let mut arr = String::from("[");
            let mut first = true;
            for (seq, et, payload) in &st.event_log {
                if *seq > since {
                    if !first {
                        arr.push(',');
                    }
                    first = false;
                    arr.push_str(&format!(
                        "{{\"seq\":{seq},\"type\":\"{}\",\"data\":{payload}}}",
                        json_escape(et)
                    ));
                }
            }
            arr.push(']');
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"seq\":{},\"events\":{arr}}}", st.event_seq),
            );
        }
        ("GET", "/v1/stream") => {
            let prev = sse_active.fetch_add(1, Ordering::Relaxed);
            if prev >= MAX_CONCURRENT_SSE {
                sse_active.fetch_sub(1, Ordering::Relaxed);
                send_http_json(
                    &mut stream,
                    "503 Service Unavailable",
                    "{\"error\":\"Too many concurrent SSE stream clients\"}",
                );
                return;
            }
            let guard = SseSlotGuard(Arc::clone(sse_active));
            let qparams = parse_query_params(query_str);
            let mut last_seq: u64 = qparams
                .get("since")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or_else(|| {
                    shared_state
                        .lock()
                        .map(|g| g.event_seq)
                        .unwrap_or(0)
                });
            let state_ref = Arc::clone(shared_state);
            let stop_ref = stop_flag.cloned();
            // Spawn dedicated thread so long-lived SSE streams never stall the HTTP accept loop
            thread::spawn(move || {
                let _slot = guard;
                let hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n: connected\n\n";
                if stream.write_all(hdr.as_bytes()).is_err() || stream.flush().is_err() {
                    return;
                }
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                // Stream live VEXPL events for up to ~300s (clients reconnect automatically via EventSource)
                for tick in 0..1200u32 {
                    if let Some(ref sf) = stop_ref {
                        if sf.load(Ordering::Relaxed) {
                            return;
                        }
                    }
                    let batch: Vec<(u64, String, String)> = state_ref
                        .lock()
                        .map(|g| {
                            g.event_log
                                .iter()
                                .filter(|(seq, _, _)| *seq > last_seq)
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    for (seq, et, payload) in batch {
                        last_seq = seq;
                        let safe_et: String = et
                            .chars()
                            .filter(|c| !matches!(c, '\r' | '\n'))
                            .collect();
                        let safe_payload = payload.replace(['\r', '\n'], " ");
                        let chunk = format!("id: {seq}\nevent: {safe_et}\ndata: {safe_payload}\n\n");
                        if stream.write_all(chunk.as_bytes()).is_err() {
                            return;
                        }
                    }
                    if tick % 40 == 39 && stream.write_all(b": keepalive\n\n").is_err() {
                        return;
                    }
                    let _ = stream.flush();
                    thread::sleep(Duration::from_millis(250));
                }
            });
        }
        ("POST", "/v1/hooks/toast") => {
            let message = json_get_str(body, "message")
                .or_else(|| json_get_str(body, "text"))
                .unwrap_or_default();
            if message.trim().is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing message\"}");
                return;
            }
            let is_alert = json_get_bool(body, "is_alert").unwrap_or(false);
            let _ = tx.send(AgentBridgeEvent::HookToast { message, is_alert });
            send_http_json(&mut stream, "200 OK", "{\"status\":\"toast_sent\"}");
        }
        ("POST", "/v1/hooks/view") => {
            let mode = json_get_str(body, "mode")
                .or_else(|| json_get_str(body, "view"))
                .unwrap_or_else(|| "standard".to_string());
            let _ = tx.send(AgentBridgeEvent::HookSetView(mode.clone()));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"view_updated\",\"mode\":\"{}\"}}", json_escape(&mode)),
            );
        }
        ("POST", "/v1/hooks/backdrop") => {
            let patch = parse_backdrop_patch_json(body);
            let _ = tx.send(AgentBridgeEvent::HookSetBackdrop(patch));
            send_http_json(&mut stream, "200 OK", "{\"status\":\"backdrop_updated\"}");
        }
        ("POST", "/v1/hooks/voxel-badge") => {
            let path = json_get_str(body, "path").unwrap_or_default();
            let label = json_get_str(body, "label")
                .or_else(|| json_get_str(body, "text"))
                .unwrap_or_default();
            if path.trim().is_empty() || label.trim().is_empty() {
                send_http_json(
                    &mut stream,
                    "400 Bad Request",
                    "{\"error\":\"Missing path or label\"}",
                );
                return;
            }
            let id = sanitize_widget_id(
                &json_get_str(body, "id").unwrap_or_else(|| format!("badge-{label}")),
            );
            let rgb = json_get_str(body, "color")
                .and_then(|c| parse_rgb_hex_or_csv(&c))
                .unwrap_or([56, 189, 248]);
            let ttl_secs = json_get_f32(body, "ttl_secs").map(|t| t.clamp(1.0, 3600.0) as f64);
            let _ = tx.send(AgentBridgeEvent::HookUpsertVoxelBadge(CustomVoxelBadge {
                id: id.clone(),
                path,
                label,
                rgb,
                expires_at: ttl_secs, // converted to `now + ttl` in render_hud_system!
            }));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"badge_pinned\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("DELETE", p) if p.starts_with("/v1/hooks/voxel-badge/") => {
            let id = sanitize_widget_id(&p["/v1/hooks/voxel-badge/".len()..]);
            let _ = tx.send(AgentBridgeEvent::HookRemoveVoxelBadge(id.clone()));
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"badge_removed\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("GET", "/v1/permissions") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let resp = format!(
                "{{\"agent_full_control\":{},\"agent_widget_install\":{}}}",
                st.agent_full_control, st.agent_widget_install
            );
            send_http_json(&mut stream, "200 OK", &resp);
        }
        ("GET", "/v1/settings") => {
            let st = shared_state.lock().map(|g| g.clone()).unwrap_or_default();
            let body_json = if st.settings_json.trim().is_empty() {
                format!(
                    "{{\"permissions\":{{\"agent_full_control\":{},\"agent_widget_install\":{}}}}}",
                    st.agent_full_control, st.agent_widget_install
                )
            } else {
                st.settings_json
            };
            send_http_json(&mut stream, "200 OK", &body_json);
        }
        ("POST", "/v1/settings") => {
            let granted = shared_state
                .lock()
                .map(|g| g.agent_full_control)
                .unwrap_or(false);
            if !granted {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Agent Full Settings Control is not granted. Ask the user to enable 'Grant Full Control of All VEXPL Settings' in VEXPL -> AI & MCP.\"}",
                );
                return;
            }
            let patch = parse_agent_settings_patch_json(body);
            let _ = tx.send(AgentBridgeEvent::AgentSettingsPatch(Box::new(patch)));
            send_http_json(
                &mut stream,
                "200 OK",
                "{\"status\":\"settings_applied\",\"revert_available\":true}",
            );
        }
        ("POST", "/v1/settings/revert") => {
            let granted = shared_state
                .lock()
                .map(|g| g.agent_full_control)
                .unwrap_or(false);
            if !granted {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Agent Full Settings Control is not granted.\"}",
                );
                return;
            }
            let _ = tx.send(AgentBridgeEvent::AgentSettingsRevert);
            send_http_json(&mut stream, "200 OK", "{\"status\":\"settings_reverted\"}");
        }
        ("POST", "/v1/widgets/install") => {
            let granted = shared_state
                .lock()
                .map(|g| g.agent_widget_install)
                .unwrap_or(false);
            if !granted {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Agent External Widget Install is not granted. Ask the user to enable 'Allow Agents to Design & Install External Widgets' in VEXPL -> AI & MCP.\"}",
                );
                return;
            }
            let raw_id = json_get_str(body, "id").unwrap_or_default();
            let widget_toml = json_get_str(body, "widget_toml")
                .or_else(|| json_get_str(body, "manifest"))
                .unwrap_or_default();
            let id = sanitize_widget_id(&raw_id);
            if id.is_empty() || widget_toml.trim().is_empty() {
                send_http_json(
                    &mut stream,
                    "400 Bad Request",
                    "{\"error\":\"Missing required fields: id and widget_toml\"}",
                );
                return;
            }
            let dest_dir = crate::widgets::widgets_root_dir(config_dir).join(&id);
            // Validate widget.toml before writing to disk
            if let Err(err) = crate::widgets::parse_widget_manifest(&widget_toml, &dest_dir) {
                send_http_json(
                    &mut stream,
                    "400 Bad Request",
                    &format!(
                        "{{\"error\":\"Invalid widget.toml: {}\"}}",
                        json_escape(&err)
                    ),
                );
                return;
            }
            let script_name = json_get_str(body, "script_name");
            let script_content = json_get_str(body, "script_content");
            if let Some(ref sn) = script_name {
                if !is_safe_widget_filename(sn) {
                    send_http_json(
                        &mut stream,
                        "400 Bad Request",
                        "{\"error\":\"Invalid script_name: must be a simple filename without path separators or '..'\"}",
                    );
                    return;
                }
            }
            if let Err(e) = fs::create_dir_all(&dest_dir) {
                send_http_json(
                    &mut stream,
                    "500 Internal Server Error",
                    &format!("{{\"error\":\"Could not create widget dir: {}\"}}", json_escape(&e.to_string())),
                );
                return;
            }
            if let Err(e) = fs::write(dest_dir.join("widget.toml"), widget_toml.as_bytes()) {
                send_http_json(
                    &mut stream,
                    "500 Internal Server Error",
                    &format!("{{\"error\":\"Could not write widget.toml: {}\"}}", json_escape(&e.to_string())),
                );
                return;
            }
            if let (Some(sn), Some(sc)) = (script_name, script_content) {
                let sp = dest_dir.join(&sn);
                if let Err(e) = fs::write(&sp, sc.as_bytes()) {
                    send_http_json(
                        &mut stream,
                        "500 Internal Server Error",
                        &format!("{{\"error\":\"Could not write script {}: {}\"}}", json_escape(&sn), json_escape(&e.to_string())),
                    );
                    return;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&sp, fs::Permissions::from_mode(0o755));
                }
            }
            if let Some(readme) = json_get_str(body, "readme") {
                let _ = fs::write(dest_dir.join("README.md"), readme.as_bytes());
            }
            let _ = tx.send(AgentBridgeEvent::AgentReloadWidgets {
                id: id.clone(),
                installed: true,
            });
            send_http_json(
                &mut stream,
                "200 OK",
                &format!(
                    "{{\"status\":\"widget_installed\",\"id\":\"{}\",\"dir\":\"{}\"}}",
                    json_escape(&id),
                    json_escape(&dest_dir.to_string_lossy())
                ),
            );
        }
        ("DELETE", p) if p.starts_with("/v1/widgets/") && p.ends_with("/uninstall") => {
            let granted = shared_state
                .lock()
                .map(|g| g.agent_widget_install)
                .unwrap_or(false);
            if !granted {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Agent External Widget Install is not granted.\"}",
                );
                return;
            }
            let inner = &p["/v1/widgets/".len()..p.len() - "/uninstall".len()];
            let id = sanitize_widget_id(inner);
            if id.is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Invalid widget id\"}");
                return;
            }
            let dest_dir = crate::widgets::widgets_root_dir(config_dir).join(&id);
            if dest_dir.is_dir() {
                let _ = fs::remove_dir_all(&dest_dir);
            }
            let _ = tx.send(AgentBridgeEvent::AgentReloadWidgets {
                id: id.clone(),
                installed: false,
            });
            send_http_json(
                &mut stream,
                "200 OK",
                &format!("{{\"status\":\"widget_uninstalled\",\"id\":\"{}\"}}", json_escape(&id)),
            );
        }
        ("POST", "/v1/widgets/library") => {
            let granted = shared_state
                .lock()
                .map(|g| g.agent_widget_install)
                .unwrap_or(false);
            if !granted {
                send_http_json(
                    &mut stream,
                    "403 Forbidden",
                    "{\"error\":\"Agent External Widget Install is not granted.\"}",
                );
                return;
            }
            let id = json_get_str(body, "id").unwrap_or_default();
            let install = json_get_bool(body, "install").unwrap_or(true);
            if id.trim().is_empty() {
                send_http_json(&mut stream, "400 Bad Request", "{\"error\":\"Missing widget library id\"}");
                return;
            }
            let _ = tx.send(AgentBridgeEvent::AgentLibraryWidget {
                id: id.clone(),
                install,
            });
            send_http_json(
                &mut stream,
                "200 OK",
                &format!(
                    "{{\"status\":\"library_updated\",\"id\":\"{}\",\"installed\":{install}}}",
                    json_escape(&id)
                ),
            );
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
    Hermes,
}

impl HarnessTarget {
    pub fn label(self) -> &'static str {
        match self {
            HarnessTarget::Antigravity => "Antigravity",
            HarnessTarget::Codex => "Codex",
            HarnessTarget::ClaudeCode => "Claude Code",
            HarnessTarget::Cursor => "Cursor",
            HarnessTarget::Hermes => "Hermes Agent",
        }
    }

    pub fn rel_config_path(self) -> &'static str {
        match self {
            HarnessTarget::Antigravity => ".agents/hooks.json",
            HarnessTarget::Codex => "~/.codex/hooks.json",
            HarnessTarget::ClaudeCode => ".claude/settings.json",
            HarnessTarget::Cursor => ".cursor/hooks.json",
            HarnessTarget::Hermes => "Hermes/config.yaml",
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
            HarnessTarget::Hermes => {
                if let Ok(hh) = std::env::var("HERMES_HOME") {
                    if !hh.trim().is_empty() {
                        return PathBuf::from(hh).join("config.yaml");
                    }
                }
                #[cfg(windows)]
                if let Ok(lad) = std::env::var("LOCALAPPDATA") {
                    let win_dir = PathBuf::from(&lad).join("Hermes");
                    if win_dir.is_dir() {
                        return win_dir.join("config.yaml");
                    }
                }
                let home = std::env::var("USERPROFILE")
                    .or_else(|_| std::env::var("HOME"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|_| target_dir.to_path_buf());
                home.join(".hermes").join("config.yaml")
            }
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
  if command -v python3 >/dev/null 2>&1; then
    VEXPL_BASE="$BASE" VEXPL_AGENT="$AGENT" VEXPL_ACTION="$ACTION" VEXPL_TARGET="$TARGET" python3 - <<'PY' >/dev/null 2>&1 || true
import json, os, urllib.request
body = json.dumps({{'agent': os.environ['VEXPL_AGENT'], 'action': os.environ['VEXPL_ACTION'], 'path': os.environ['VEXPL_TARGET']}}).encode()
req = urllib.request.Request(os.environ['VEXPL_BASE'] + '/event', data=body, headers={{'Content-Type': 'application/json'}})
urllib.request.urlopen(req, timeout=1).read()
PY
  else
    jesc() {{ printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr '\r\n\t' '   '; }}
    J_AG="$(jesc "$AGENT")"; J_AC="$(jesc "$ACTION")"; J_TG="$(jesc "$TARGET")"
    curl -s -m 1 -X POST "$BASE/event" -H "Content-Type: application/json" \
      -d "{{\"agent\":\"$J_AG\",\"action\":\"$J_AC\",\"path\":\"$J_TG\"}}" >/dev/null 2>&1 || true
  fi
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

fn install_hermes_yaml_hook(cfg_path: &Path, raw_cmd: &str) -> Result<PathBuf, String> {
    const START: &str = "# VEXPL-HERMES-HOOK-START";
    const END: &str = "# VEXPL-HERMES-HOOK-END";
    let yaml_cmd = raw_cmd.replace('\'', "''");
    let full_block = format!(
        "{START}\nhooks:\n  post_tool_call:\n    - command: '{yaml_cmd}'\n      timeout: 15\n{END}\n"
    );
    let entry_block = format!(
        "    {START}\n    - command: '{yaml_cmd}'\n      timeout: 15\n    {END}"
    );
    let section_block = format!(
        "  {START}\n  post_tool_call:\n    - command: '{yaml_cmd}'\n      timeout: 15\n  {END}"
    );

    if !cfg_path.exists() {
        fs::write(cfg_path, &full_block)
            .map_err(|e| format!("Failed creating {}: {e}", cfg_path.display()))?;
        return Ok(cfg_path.to_path_buf());
    }

    let existing = fs::read_to_string(cfg_path)
        .map_err(|e| format!("Could not read {}: {e}", cfg_path.display()))?;
    let backup = cfg_path.with_extension("yaml.vexpl-backup");
    if !backup.exists() {
        let _ = fs::write(&backup, &existing);
    }

    // 1. Replace existing VEXPL-managed YAML block in place if present
    if let (Some(s), Some(e)) = (existing.find(START), existing.find(END)) {
        if e > s {
            let line_start = existing[..s].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let after_end = e + END.len();
            let line_end = existing[after_end..]
                .find('\n')
                .map(|i| after_end + i + 1)
                .unwrap_or(existing.len());
            let indent_spaces = existing[line_start..s].len();
            let replacement = if indent_spaces >= 4 {
                format!("{entry_block}\n")
            } else if indent_spaces >= 2 {
                format!("{section_block}\n")
            } else {
                full_block.clone()
            };
            let mut merged = String::with_capacity(existing.len() + replacement.len());
            merged.push_str(&existing[..line_start]);
            merged.push_str(&replacement);
            merged.push_str(&existing[line_end..]);
            fs::write(cfg_path, merged)
                .map_err(|e| format!("Failed updating {}: {e}", cfg_path.display()))?;
            return Ok(cfg_path.to_path_buf());
        }
    }

    // 2. If config.yaml already has a top-level `hooks:` section, merge cleanly under it
    let lines: Vec<&str> = existing.lines().collect();
    if let Some(hooks_idx) = lines.iter().position(|l| l.trim() == "hooks:") {
        // Check if `post_tool_call:` already exists under `hooks:`
        let mut insert_after = hooks_idx;
        let mut has_post = false;
        for (i, line) in lines.iter().enumerate().skip(hooks_idx + 1) {
            if !line.trim().is_empty() && !line.starts_with(' ') && !line.starts_with('#') {
                break;
            }
            if line.trim() == "post_tool_call:" {
                has_post = true;
                insert_after = i;
                break;
            }
        }
        let mut out_lines: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
        let snippet = if has_post { entry_block } else { section_block };
        out_lines.insert(insert_after + 1, snippet);
        fs::write(cfg_path, format!("{}\n", out_lines.join("\n")))
            .map_err(|e| format!("Failed updating {}: {e}", cfg_path.display()))?;
        return Ok(cfg_path.to_path_buf());
    }

    // 3. No `hooks:` section yet — append cleanly at the end of config.yaml
    let mut merged = existing.trim_end().to_string();
    if !merged.is_empty() {
        merged.push_str("\n\n");
    }
    merged.push_str(&full_block);
    fs::write(cfg_path, merged)
        .map_err(|e| format!("Failed updating {}: {e}", cfg_path.display()))?;
    Ok(cfg_path.to_path_buf())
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
    let raw_cmd = harness_hook_command(config_dir, harness);
    if harness == HarnessTarget::Hermes {
        return install_hermes_yaml_hook(&cfg_path, &raw_cmd);
    }
    let cmd = json_escape(&raw_cmd);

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
        HarnessTarget::Hermes => unreachable!(),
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

    #[test]
    fn widget_bridge_api_register_state_and_remove() {
        let tmp = std::env::temp_dir().join(format!(
            "vexpl_widget_api_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).expect("create tmp dir");

        let handle = spawn_agent_bridge("TestOS", tmp.clone());
        let port = handle.port;

        let send = |method: &str, path: &str, body: &str| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect bridge");
            let req = format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(req.as_bytes()).expect("write req");
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            resp
        };

        let reg_body = r##"{"id":"ci-watch","name":"CI Watch","author":"Dev","accent":"#7fe3b5","status_badge":"PASS","rows":[{"kind":"kv","label":"Branch","value":"main"},{"kind":"progress","label":"Tests","percent":100,"detail":"17/17"}],"actions":[{"kind":"copy","label":"Copy","text":"ok"}]}"##;
        let r1 = send("POST", "/widgets/register", reg_body);
        assert!(r1.starts_with("HTTP/1.1 200"));
        assert!(r1.contains("widget_registered"));

        let st_body = r#"{"status_badge":"RUNNING","rows":[{"kind":"progress","label":"Build","percent":50,"detail":"50%"}]}"#;
        let r2 = send("POST", "/widgets/ci-watch/state", st_body);
        assert!(r2.starts_with("HTTP/1.1 200"));
        assert!(r2.contains("widget_updated"));

        let r3 = send("DELETE", "/widgets/ci-watch", "");
        assert!(r3.starts_with("HTTP/1.1 200"));
        assert!(r3.contains("widget_removed"));

        let mut evs = Vec::new();
        if let Ok(rx) = handle.rx.lock() {
            while let Ok(ev) = rx.try_recv() {
                evs.push(ev);
            }
        }
        assert!(matches!(evs.first(), Some(AgentBridgeEvent::WidgetRegister(w)) if w.id == "ci-watch" && w.rows.len() == 2 && w.actions.len() == 1));
        assert!(matches!(evs.get(1), Some(AgentBridgeEvent::WidgetState { id, status_badge: Some(b), rows: Some(rs), .. }) if id == "ci-watch" && b == "RUNNING" && rs.len() == 1));
        assert!(matches!(evs.get(2), Some(AgentBridgeEvent::WidgetRemove(id)) if id == "ci-watch"));

        // Widget API v2: /v1/context, /v1/events, /widgets/<id>/state, /widgets/<id>/overlay, /v1/hooks/*
        handle.push_live_event("widget_interaction", r#"{"widget_id":"ci-watch","key":"auto","value":"true"}"#.to_string());
        let ctx_r = send("GET", "/v1/context", "");
        assert!(ctx_r.starts_with("HTTP/1.1 200"));
        assert!(ctx_r.contains("\"api_version\":2"));

        let ev_r = send("GET", "/v1/events?since=0", "");
        assert!(ev_r.starts_with("HTTP/1.1 200"));
        assert!(ev_r.contains("widget_interaction"));

        let wst_r = send("GET", "/widgets/ci-watch/state", "");
        assert!(wst_r.starts_with("HTTP/1.1 200"));
        assert!(wst_r.contains("interactions"));

        let ov_r = send("POST", "/widgets/ci-watch/overlay", r##"{"title":"HUD","anchor":"top_right","rows":[{"kind":"sparkline","label":"CPU","values":[10,50,90]}]}"##);
        assert!(ov_r.starts_with("HTTP/1.1 200"));
        assert!(ov_r.contains("overlay_updated"));

        let t_r = send("POST", "/v1/hooks/toast", r#"{"message":"Build Green"}"#);
        assert!(t_r.starts_with("HTTP/1.1 200"));
        let v_r = send("POST", "/v1/hooks/view", r#"{"mode":"heat"}"#);
        assert!(v_r.starts_with("HTTP/1.1 200"));
        let b_r = send("POST", "/v1/hooks/backdrop", r##"{"mode":"grid","grid_color":"#7fe3b5"}"##);
        assert!(b_r.starts_with("HTTP/1.1 200"));
        let vb_r = send("POST", "/v1/hooks/voxel-badge", r##"{"id":"hot-1","path":"/tmp","label":"HOT","color":"#f87171","ttl_secs":30}"##);
        assert!(vb_r.starts_with("HTTP/1.1 200"));
        let vbd_r = send("DELETE", "/v1/hooks/voxel-badge/hot-1", "");
        assert!(vbd_r.starts_with("HTTP/1.1 200"));

        // Opt-in Agent Full Control & Widget Install: MUST be 403 Forbidden by default
        let perm_r = send("GET", "/v1/permissions", "");
        assert!(perm_r.contains("\"agent_full_control\":false"), "perm_r: {perm_r}");
        let set_denied = send("POST", "/v1/settings", r#"{"drawer_open":true}"#);
        assert!(set_denied.starts_with("HTTP/1.1 403"), "set_denied: {set_denied}");
        let inst_denied = send("POST", "/v1/widgets/install", r#"{"id":"my-ext","widget_toml":"[widget]\nid=\"my-ext\"\nname=\"My Ext\""}"#);
        assert!(inst_denied.starts_with("HTTP/1.1 403"), "inst_denied: {inst_denied}");

        // Once explicitly granted by user, both /v1/settings and /v1/widgets/install succeed
        {
            let mut st = handle.shared_state.lock().unwrap();
            st.agent_full_control = true;
            st.agent_widget_install = true;
        }
        let set_ok = send("POST", "/v1/settings", r#"{"drawer_open":true,"pan_mouse_button":"right","view_mode":"git"}"#);
        assert!(set_ok.starts_with("HTTP/1.1 200"), "set_ok: {set_ok}");
        let inst_ok = send(
            "POST",
            "/v1/widgets/install",
            r#"{"id":"agent-demo","widget_toml":"[widget]\nid = \"agent-demo\"\nname = \"Agent Demo\"\n\n[[row]]\nkind = \"text\"\ntext = \"Hello from AI\"\n","script_name":"run.py","script_content":"print('ok')\n"}"#,
        );
        assert!(inst_ok.starts_with("HTTP/1.1 200"), "inst_ok: {inst_ok}");
        assert!(tmp.join("widgets").join("agent-demo").join("widget.toml").is_file());
        assert!(tmp.join("widgets").join("agent-demo").join("run.py").is_file());
        // Path traversal in script_name must still be rejected even when granted
        let trav = send(
            "POST",
            "/v1/widgets/install",
            r#"{"id":"agent-demo","widget_toml":"[widget]\nid = \"agent-demo\"\nname = \"Agent Demo\"\n","script_name":"../evil.py","script_content":"bad"}"#,
        );
        assert!(trav.starts_with("HTTP/1.1 400"), "trav: {trav}");
        let uninst = send("DELETE", "/v1/widgets/agent-demo/uninstall", "");
        assert!(uninst.starts_with("HTTP/1.1 200"), "uninst: {uninst}");
        assert!(!tmp.join("widgets").join("agent-demo").exists());

        // Hermes Agent automatic YAML hook: fresh append, merge under existing hooks:, and idempotent update
        let hermes_cfg = tmp.join("hermes_config.yaml");
        fs::write(&hermes_cfg, "model: hermes-3\n").unwrap();
        install_hermes_yaml_hook(&hermes_cfg, "sh /tmp/vexpl-notify.sh Hermes").unwrap();
        let y1 = fs::read_to_string(&hermes_cfg).unwrap();
        assert!(y1.contains("model: hermes-3"));
        assert!(y1.contains("post_tool_call:"));
        assert!(y1.contains("vexpl-notify.sh"));
        install_hermes_yaml_hook(&hermes_cfg, "sh /tmp/vexpl-notify.sh Hermes2").unwrap();
        let y2 = fs::read_to_string(&hermes_cfg).unwrap();
        assert_eq!(y2.matches("VEXPL-HERMES-HOOK-START").count(), 1);
        assert!(y2.contains("Hermes2"));

        // Regression P0-1: short paths `/widgets/state` and `/widgets/overlay` return 400 (never panic)
        let bad_st = send("GET", "/widgets/state", "");
        assert!(bad_st.starts_with("HTTP/1.1 400"));
        let bad_st2 = send("POST", "/widgets/state", "{}");
        assert!(bad_st2.starts_with("HTTP/1.1 400"));
        let bad_ov = send("POST", "/widgets/overlay", "{}");
        assert!(bad_ov.starts_with("HTTP/1.1 400"));
        let bad_ov2 = send("DELETE", "/widgets/overlay", "");
        assert!(bad_ov2.starts_with("HTTP/1.1 400"));

        // Regression P0-5: cross-origin browser requests and non-loopback Host headers are blocked
        assert!(!ctx_r.contains("Access-Control-Allow-Origin: *"));
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect bridge");
            let req = format!(
                "GET /v1/context HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n"
            );
            s.write_all(req.as_bytes()).expect("write csrf req");
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            assert!(resp.starts_with("HTTP/1.1 403"));
        }
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect bridge");
            let req = "GET /v1/context HTTP/1.1\r\nHost: rebind.evil.example\r\nConnection: close\r\n\r\n";
            s.write_all(req.as_bytes()).expect("write rebind req");
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            assert!(resp.starts_with("HTTP/1.1 403"));
        }

        // Regression P0-2: open SSE stream on /v1/stream does NOT stall subsequent /health requests
        let mut sse_stream = TcpStream::connect(("127.0.0.1", port)).expect("connect sse");
        let _ = sse_stream.set_read_timeout(Some(Duration::from_millis(800)));
        let sse_req = format!(
            "GET /v1/stream?since=0 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
        );
        sse_stream.write_all(sse_req.as_bytes()).expect("write sse req");
        let mut sse_buf = [0u8; 256];
        let n = sse_stream.read(&mut sse_buf).expect("read sse header");
        assert!(String::from_utf8_lossy(&sse_buf[..n]).starts_with("HTTP/1.1 200"));
        let health_while_sse = send("GET", "/health", "");
        assert!(health_while_sse.starts_with("HTTP/1.1 200"));
        drop(sse_stream);

        // Regression P1-7: depth-1 JSON parsing, UTF-8 string arrays, and RFC-8259 control escaping
        let nested = r#"{"overlay":{"rows":[{"kind":"text","text":"inner"}]},"rows":[{"kind":"kv","label":"Top","value":"OK"}]}"#;
        let top_rows = parse_widget_rows_json(nested).expect("top rows");
        assert_eq!(top_rows.len(), 1);
        assert!(matches!(&top_rows[0], WidgetRow::KeyValue { label, .. } if label == "Top"));
        let utf8_arr = json_get_str_array(r#"{"options":["日本語","café","🚀"]}"#, "options").expect("utf8 options");
        assert_eq!(utf8_arr, vec!["日本語", "café", "🚀"]);
        assert_eq!(json_escape("a\r\n\t\x01\"\\"), r#"a\r\n\t\u0001\"\\"#);

        let _ = fs::remove_dir_all(&tmp);
    }
}
