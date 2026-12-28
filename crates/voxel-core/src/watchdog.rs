use crate::scanner::{ActivityKind, NodeId};
use chrono::Local;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WATCHDOG_CONF_FILE: &str = "watchdog.conf";

#[derive(Debug, Clone)]
pub struct WatchdogConfig {
    pub enabled: bool,
    pub watch_sensitive_files: bool,
    pub sensitive_patterns: Vec<String>,
    pub watch_permissions: bool,
    pub watch_collisions: bool,
    pub collision_window_secs: f64,
    pub watch_hotspots: bool,
    pub hotspot_writes_threshold: usize,
    pub hotspot_window_secs: f64,
    pub protected_folders: Vec<PathBuf>,
    pub muted_folders: Vec<String>,
}

impl Default for WatchdogConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            watch_sensitive_files: true,
            sensitive_patterns: vec![
                ".env".to_string(),
                ".env.*".to_string(),
                "*.pem".to_string(),
                "*.key".to_string(),
                "*.p12".to_string(),
                "secrets.json".to_string(),
                "credentials.json".to_string(),
                ".mcp.json".to_string(),
                ".git/config".to_string(),
                "id_rsa".to_string(),
                "id_ed25519".to_string(),
            ],
            watch_permissions: true,
            watch_collisions: true,
            collision_window_secs: 6.0,
            watch_hotspots: true,
            hotspot_writes_threshold: 15,
            hotspot_window_secs: 5.0,
            protected_folders: Vec::new(),
            muted_folders: vec![
                "target".to_string(),
                "node_modules".to_string(),
                "__pycache__".to_string(),
                ".venv".to_string(),
            ],
        }
    }
}

impl WatchdogConfig {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join(WATCHDOG_CONF_FILE)
    }

    pub fn load(config_dir: &Path) -> Self {
        let mut cfg = Self::default();
        let Ok(text) = fs::read_to_string(Self::file_path(config_dir)) else {
            return cfg;
        };
        let mut custom_patterns = Vec::new();
        let mut custom_muted = Vec::new();
        let mut saw_pattern_key = false;
        let mut saw_muted_key = false;

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            let as_bool = matches!(val.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
            match key {
                "enabled" => cfg.enabled = as_bool,
                "watch_sensitive_files" => cfg.watch_sensitive_files = as_bool,
                "watch_permissions" => cfg.watch_permissions = as_bool,
                "watch_collisions" => cfg.watch_collisions = as_bool,
                "collision_window_secs" => {
                    if let Ok(n) = val.parse::<f64>() {
                        cfg.collision_window_secs = n.clamp(1.0, 60.0);
                    }
                }
                "watch_hotspots" => cfg.watch_hotspots = as_bool,
                "hotspot_writes_threshold" => {
                    if let Ok(n) = val.parse::<usize>() {
                        cfg.hotspot_writes_threshold = n.clamp(3, 500);
                    }
                }
                "hotspot_window_secs" => {
                    if let Ok(n) = val.parse::<f64>() {
                        cfg.hotspot_window_secs = n.clamp(1.0, 60.0);
                    }
                }
                "sensitive_pattern" => {
                    saw_pattern_key = true;
                    if !val.is_empty() {
                        custom_patterns.push(val.to_string());
                    }
                }
                "protected_folder" => {
                    if !val.is_empty() {
                        cfg.protected_folders.push(PathBuf::from(val));
                    }
                }
                "muted_folder" => {
                    saw_muted_key = true;
                    if !val.is_empty() {
                        custom_muted.push(val.to_string());
                    }
                }
                _ => {}
            }
        }
        if saw_pattern_key {
            cfg.sensitive_patterns = custom_patterns;
        }
        if saw_muted_key {
            cfg.muted_folders = custom_muted;
        }
        cfg
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(config_dir)
            .map_err(|e| format!("Could not create config dir: {e}"))?;
        let mut out = String::from(
            "# VEXPL Workspace Watchdog Configuration\n# Auto-managed by VEXPL.\n\n",
        );
        out.push_str(&format!("enabled = {}\n", self.enabled));
        out.push_str(&format!(
            "watch_sensitive_files = {}\n",
            self.watch_sensitive_files
        ));
        out.push_str(&format!("watch_permissions = {}\n", self.watch_permissions));
        out.push_str(&format!("watch_collisions = {}\n", self.watch_collisions));
        out.push_str(&format!(
            "collision_window_secs = {:.1}\n",
            self.collision_window_secs
        ));
        out.push_str(&format!("watch_hotspots = {}\n", self.watch_hotspots));
        out.push_str(&format!(
            "hotspot_writes_threshold = {}\n",
            self.hotspot_writes_threshold
        ));
        out.push_str(&format!(
            "hotspot_window_secs = {:.1}\n",
            self.hotspot_window_secs
        ));
        for p in &self.sensitive_patterns {
            out.push_str(&format!("sensitive_pattern = {p}\n"));
        }
        for f in &self.protected_folders {
            out.push_str(&format!("protected_folder = {}\n", f.display()));
        }
        for m in &self.muted_folders {
            out.push_str(&format!("muted_folder = {m}\n"));
        }
        fs::write(Self::file_path(config_dir), out)
            .map_err(|e| format!("Could not save watchdog.conf: {e}"))
    }

    pub fn is_folder_protected(&self, path: &Path) -> bool {
        let norm = normalize_cmp(path);
        self.protected_folders.iter().any(|pf| {
            let pn = normalize_cmp(pf);
            !pn.is_empty() && (norm == pn || norm.starts_with(&format!("{pn}/")))
        })
    }

    pub fn is_path_muted(&self, path: &Path) -> bool {
        let norm = normalize_cmp(path);
        for seg in norm.split('/') {
            if self
                .muted_folders
                .iter()
                .any(|m| m.eq_ignore_ascii_case(seg))
            {
                return true;
            }
        }
        false
    }

    pub fn matches_sensitive(&self, path: &Path) -> Option<String> {
        let norm = normalize_cmp(path);
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        for pat in &self.sensitive_patterns {
            let p_low = pat.trim().to_ascii_lowercase();
            if p_low.is_empty() {
                continue;
            }
            if p_low.contains('/') {
                if norm.ends_with(&p_low) {
                    return Some(pat.clone());
                }
            } else if simple_glob_match(&p_low, &fname) {
                // Exclude `.env.example` / `.env.sample` from `.env.*` false alarms!
                if p_low == ".env.*" && (fname == ".env.example" || fname == ".env.sample") {
                    continue;
                }
                return Some(pat.clone());
            }
        }
        None
    }
}

fn normalize_cmp(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let stripped = s.strip_prefix("//?/").unwrap_or(&s);
    let trimmed = stripped.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

fn simple_glob_match(pattern: &str, text: &str) -> bool {
    if let Some(rest) = pattern.strip_prefix('*') {
        text.ends_with(rest)
    } else if let Some(prefix) = pattern.strip_suffix('*') {
        text.starts_with(prefix)
    } else {
        pattern == text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogAlertKind {
    SensitiveFile,
    PermissionChange,
    AgentCollision,
    HotspotLoop,
    ProtectedFolder,
}

impl WatchdogAlertKind {
    pub fn badge(self) -> &'static str {
        match self {
            WatchdogAlertKind::SensitiveFile => "SENSITIVE",
            WatchdogAlertKind::PermissionChange => "PERM",
            WatchdogAlertKind::AgentCollision => "COLLISION",
            WatchdogAlertKind::HotspotLoop => "HOTSPOT",
            WatchdogAlertKind::ProtectedFolder => "PROTECTED",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            WatchdogAlertKind::SensitiveFile => [248, 113, 113],   // bright red
            WatchdogAlertKind::PermissionChange => [249, 115, 22], // vivid orange
            WatchdogAlertKind::AgentCollision => [251, 113, 133],  // rose red
            WatchdogAlertKind::HotspotLoop => [251, 191, 36],      // amber warning
            WatchdogAlertKind::ProtectedFolder => [245, 158, 11],  // warm amber shield
        }
    }
}

#[derive(Debug, Clone)]
pub struct WatchdogAlert {
    pub id: u64,
    pub time_str: String,
    pub kind: WatchdogAlertKind,
    pub message: String,
    pub path: PathBuf,
    pub node_id: Option<NodeId>,
    pub acknowledged: bool,
}

#[derive(Debug, Default)]
pub struct WatchdogEngine {
    pub config: WatchdogConfig,
    pub alerts: VecDeque<WatchdogAlert>,
    pub events_inspected: u64,
    pub last_inspected_summary: Option<String>,
    next_alert_id: u64,
    /// Normalized file path -> recent (agent_name, timestamp) for collision detection
    recent_file_writers: HashMap<String, Vec<(String, f64)>>,
    /// Normalized folder path -> sliding window of write timestamps for runaway loop detection
    folder_write_times: HashMap<String, VecDeque<f64>>,
    /// Normalized folder path -> last hotspot alert time (rate limit)
    last_hotspot_alert: HashMap<String, f64>,
}

impl WatchdogEngine {
    pub fn load(config_dir: &Path) -> Self {
        Self {
            config: WatchdogConfig::load(config_dir),
            ..Default::default()
        }
    }

    pub fn unacknowledged_count(&self) -> usize {
        self.alerts.iter().filter(|a| !a.acknowledged).count()
    }

    pub fn acknowledge_all(&mut self) {
        for a in &mut self.alerts {
            a.acknowledged = true;
        }
    }

    /// Returns currently active folders with writes inside the hotspot window `(folder_path, write_count)`.
    pub fn active_write_hotspots(&self, now_secs: f64) -> Vec<(String, usize)> {
        let win = self.config.hotspot_window_secs.max(1.0);
        let mut out: Vec<(String, usize)> = self
            .folder_write_times
            .iter()
            .filter_map(|(folder, times)| {
                let cnt = times.iter().filter(|&&t| (now_secs - t) <= win).count();
                if cnt > 0 {
                    Some((folder.clone(), cnt))
                } else {
                    None
                }
            })
            .collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out.truncate(8);
        out
    }

    pub fn evaluate_event(
        &mut self,
        path: &Path,
        folder_path: &Path,
        kind: ActivityKind,
        agent_name: Option<&str>,
        node_id: Option<NodeId>,
        now_secs: f64,
    ) -> Vec<WatchdogAlert> {
        if !self.config.enabled || self.config.is_path_muted(path) {
            return Vec::new();
        }
        let mut fired = Vec::new();
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item")
            .to_string();
        let actor = agent_name.unwrap_or("Disk");
        self.events_inspected = self.events_inspected.saturating_add(1);
        self.last_inspected_summary = Some(format!(
            "{} · [{actor}] {} {}",
            Local::now().format("%H:%M:%S"),
            kind.label(),
            file_label
        ));

        let mut push_alert = |engine: &mut WatchdogEngine, kind: WatchdogAlertKind, msg: String| {
            engine.next_alert_id += 1;
            let alert = WatchdogAlert {
                id: engine.next_alert_id,
                time_str: Local::now().format("%H:%M:%S").to_string(),
                kind,
                message: msg,
                path: path.to_path_buf(),
                node_id,
                acknowledged: false,
            };
            engine.alerts.push_front(alert.clone());
            while engine.alerts.len() > 80 {
                engine.alerts.pop_back();
            }
            fired.push(alert);
        };

        // 1. Protected folder guard (writes/deletes/renames/perms inside user-protected folders)
        if kind.is_write_like() && self.config.is_folder_protected(path) {
            push_alert(
                self,
                WatchdogAlertKind::ProtectedFolder,
                format!(
                    "[{actor}] {} inside PROTECTED folder: {file_label}",
                    kind.label()
                ),
            );
        }

        // 2. Sensitive file & secret watchdog
        if self.config.watch_sensitive_files && kind.is_write_like() {
            if let Some(matched) = self.config.matches_sensitive(path) {
                push_alert(
                    self,
                    WatchdogAlertKind::SensitiveFile,
                    format!(
                        "[{actor}] {} sensitive file '{file_label}' (rule: {matched})",
                        kind.label()
                    ),
                );
            }
        }

        // 3. Permission / metadata change watchdog
        if self.config.watch_permissions && kind == ActivityKind::Permission {
            push_alert(
                self,
                WatchdogAlertKind::PermissionChange,
                format!("[{actor}] changed permissions/attributes on '{file_label}'"),
            );
        }

        // 4. Multi-Agent write collision guard (2+ distinct agents writing the same file within window)
        if self.config.watch_collisions && kind.is_write_like() {
            if let Some(ag) = agent_name {
                let key = normalize_cmp(path);
                let win = self.config.collision_window_secs;
                let entry = self.recent_file_writers.entry(key).or_default();
                entry.retain(|(_, ts)| (now_secs - *ts) <= win);
                let other_agent = entry
                    .iter()
                    .find(|(prev_ag, _)| !prev_ag.eq_ignore_ascii_case(ag))
                    .map(|(prev_ag, _)| prev_ag.clone());
                entry.push((ag.to_string(), now_secs));
                if let Some(other) = other_agent {
                    push_alert(
                        self,
                        WatchdogAlertKind::AgentCollision,
                        format!("Multi-agent collision: [{other}] + [{ag}] both wrote '{file_label}'"),
                    );
                }
            }
        }

        // 5. Runaway loop / write hotspot detector
        if self.config.watch_hotspots && kind.is_write_like() {
            let fkey = normalize_cmp(folder_path);
            let win = self.config.hotspot_window_secs;
            let write_count = {
                let q = self.folder_write_times.entry(fkey.clone()).or_default();
                q.push_back(now_secs);
                while let Some(&front) = q.front() {
                    if (now_secs - front) > win {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
                q.len()
            };
            if write_count >= self.config.hotspot_writes_threshold {
                let cooldown_ok = self
                    .last_hotspot_alert
                    .get(&fkey)
                    .map_or(true, |last| (now_secs - *last) >= win);
                if cooldown_ok {
                    self.last_hotspot_alert.insert(fkey, now_secs);
                    let fname = folder_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("folder");
                    push_alert(
                        self,
                        WatchdogAlertKind::HotspotLoop,
                        format!(
                            "Write hotspot in '{fname}': {write_count} writes in {:.0}s (possible loop)",
                            win
                        ),
                    );
                }
            }
        }

        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_detects_collision_sensitive_protected_perm_and_hotspot() {
        let mut wd = WatchdogEngine::default();
        wd.config.protected_folders.push(PathBuf::from("/repo/deploy"));
        wd.config.hotspot_writes_threshold = 4;

        // 1. Multi-agent write collision within 6s
        let shared = Path::new("/repo/src/main.rs");
        let src_dir = Path::new("/repo/src");
        let a1 = wd.evaluate_event(shared, src_dir, ActivityKind::Modified, Some("Antigravity"), None, 10.0);
        assert!(a1.is_empty());
        let a2 = wd.evaluate_event(shared, src_dir, ActivityKind::Modified, Some("Claude Code"), None, 12.5);
        assert!(
            a2.iter().any(|a| a.kind == WatchdogAlertKind::AgentCollision),
            "expected COLLISION alert between Antigravity and Claude Code"
        );

        // 2. Sensitive file alert on .env, zero false alarm on .env.example
        let env_alerts = wd.evaluate_event(
            Path::new("/repo/.env"),
            Path::new("/repo"),
            ActivityKind::Modified,
            Some("Codex"),
            None,
            20.0,
        );
        assert!(env_alerts.iter().any(|a| a.kind == WatchdogAlertKind::SensitiveFile));

        let example_alerts = wd.evaluate_event(
            Path::new("/repo/.env.example"),
            Path::new("/repo"),
            ActivityKind::Modified,
            Some("Codex"),
            None,
            21.0,
        );
        assert!(example_alerts.is_empty());

        // 3. Protected folder guard + permission watch
        let prot_alerts = wd.evaluate_event(
            Path::new("/repo/deploy/prod.yaml"),
            Path::new("/repo/deploy"),
            ActivityKind::Permission,
            Some("Goose"),
            None,
            25.0,
        );
        assert!(prot_alerts.iter().any(|a| a.kind == WatchdogAlertKind::ProtectedFolder));
        assert!(prot_alerts.iter().any(|a| a.kind == WatchdogAlertKind::PermissionChange));

        // 4. Hotspot loop detection
        let mut saw_hotspot = false;
        for i in 0..5 {
            let h = wd.evaluate_event(
                Path::new("/repo/loop/out.log"),
                Path::new("/repo/loop"),
                ActivityKind::Modified,
                Some("OpenCode"),
                None,
                30.0 + (i as f64) * 0.2,
            );
            if h.iter().any(|a| a.kind == WatchdogAlertKind::HotspotLoop) {
                saw_hotspot = true;
            }
        }
        assert!(saw_hotspot, "expected HOTSPOT loop alert");

        // 5. Muted build folder produces zero alerts
        let muted = wd.evaluate_event(
            Path::new("/repo/node_modules/pkg/.env"),
            Path::new("/repo/node_modules/pkg"),
            ActivityKind::Modified,
            Some("Cursor"),
            None,
            40.0,
        );
        assert!(muted.is_empty());
        assert!(wd.events_inspected >= 8);
    }

    #[test]
    fn machine_watchdog_classifier_identifies_monitors_and_ignores_unrelated() {
        let git_mon = classify_machine_process(
            "git.exe",
            "git fsmonitor--daemon run --detach",
        );
        assert!(git_mon.is_some());
        assert_eq!(git_mon.unwrap().0, "WATCHER");

        let mcp = classify_machine_process("mcpmount.exe", "mcpmount mount github M:\\");
        assert!(mcp.is_some());
        assert_eq!(mcp.unwrap().0, "MOUNT");

        let idx = classify_machine_process("SearchIndexer.exe", "C:\\Windows\\system32\\SearchIndexer.exe");
        assert!(idx.is_some());
        assert_eq!(idx.unwrap().0, "SYSTEM");

        let agent = classify_machine_process("codex.exe", "codex --workspace /repo");
        assert!(agent.is_some());
        assert_eq!(agent.unwrap().0, "AI AGENT");

        assert!(classify_machine_process("notepad.exe", "notepad.exe notes.txt").is_none());
    }
}

/* ============================================================================
   MACHINE WATCHDOGS & ACTIVE MONITORS SCANNER (READ-ONLY, CROSS-PLATFORM)
   Surfaces live VEXPL bridges, installed hook watchdogs, virtual/MCP mount
   daemons, dev file watchers, AI harnesses, and OS file monitors with details.
   ============================================================================ */

#[derive(Debug, Clone)]
pub struct MachineWatchdogEntry {
    pub category: &'static str, // "VEXPL" | "HOOK" | "MOUNT" | "WATCHER" | "AI AGENT" | "PORT" | "SYSTEM"
    pub rgb: [u8; 3],
    pub name: String,
    pub pid: Option<u32>,
    pub status: String,
    pub summary: String,
    pub details: String,
    pub config_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct MachineWatchdogSnapshot {
    pub scanned_at: String,
    pub os_note: String,
    pub entries: Vec<MachineWatchdogEntry>,
}

fn classify_machine_process(
    proc_name: &str,
    cmdline: &str,
) -> Option<(&'static str, [u8; 3], &'static str)> {
    let name_l = proc_name.to_ascii_lowercase();
    let cmd_l = cmdline.to_ascii_lowercase();
    let stem = name_l.trim_end_matches(".exe");

    // 1. VEXPL instances
    if stem == "vexpl" || stem == "vexpl-linux" {
        return Some((
            "VEXPL",
            [127, 227, 181],
            "VEXPL 3D explorer & real-time kernel directory watcher",
        ));
    }

    // 2. Virtual / MCP filesystem mount daemons
    if stem.contains("mcpmount")
        || stem.contains("mcpfs")
        || stem.contains("fuse-overlayfs")
        || stem == "bindfs"
        || stem.contains("winfsp")
    {
        return Some((
            "MOUNT",
            [52, 211, 153],
            "Virtual / MCP filesystem mount daemon intercepting file operations",
        ));
    }

    // 3. Developer & sync file watchers
    if stem.contains("fsmonitor") || cmd_l.contains("fsmonitor--daemon") {
        return Some((
            "WATCHER",
            [56, 189, 248],
            "Git background filesystem monitor watching repository changes",
        ));
    }
    if stem == "watchman" {
        return Some((
            "WATCHER",
            [56, 189, 248],
            "Watchman file-watching service triggering rebuilds on file edits",
        ));
    }
    if stem == "watchexec" || stem == "cargo-watch" || stem == "entr" || stem == "fswatch" || stem == "inotifywait" {
        return Some((
            "WATCHER",
            [56, 189, 248],
            "CLI file watcher re-running tasks when source files change",
        ));
    }
    if stem == "syncthing" || stem == "rclone" {
        return Some((
            "WATCHER",
            [56, 189, 248],
            "Background folder synchronization watcher",
        ));
    }
    if (stem == "node" || stem == "bun" || stem == "deno")
        && (cmd_l.contains("nodemon")
            || cmd_l.contains("chokidar")
            || cmd_l.contains("--watch")
            || cmd_l.contains("vite")
            || cmd_l.contains("webpack")
            || cmd_l.contains("next dev"))
    {
        return Some((
            "WATCHER",
            [56, 189, 248],
            "JavaScript/TypeScript dev server or file watcher monitoring project edits",
        ));
    }

    // 4. Running AI coding harnesses & local runtimes
    if stem == "codex" || cmd_l.contains("openai-codex") {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            "Codex coding agent process running on this machine",
        ));
    }
    if stem == "claude" || cmd_l.contains("claude-code") {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            "Claude Code coding harness running on this machine",
        ));
    }
    if stem.contains("antigravity") {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            "Antigravity IDE / agent host running on this machine",
        ));
    }
    if stem == "cursor" {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            "Cursor AI editor process running on this machine",
        ));
    }
    if stem == "windsurf" {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            "Windsurf AI editor process running on this machine",
        ));
    }
    if stem == "opencode"
        || stem == "goose"
        || stem == "openclaw"
        || stem == "aider"
        || stem == "freehand"
        || stem == "hermes"
        || stem == "hermes-acp"
        || stem == "hermes-agent"
        || stem == "pi"
        || stem == "pi-roam"
        || stem == "pi-durable"
        || (stem == "node"
            && (cmd_l.contains("pi-coding-agent")
                || cmd_l.contains("pi-roam")
                || cmd_l.contains("pi-durable")
                || cmd_l.contains("agy-provider")))
    {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            if stem.starts_with("hermes") {
                "Hermes Agent autonomous coding harness running on this machine"
            } else if stem == "pi-roam" || cmd_l.contains("pi-roam") {
                "Pi Roam local AI workspace server running on this machine"
            } else if stem == "pi-durable" || cmd_l.contains("pi-durable") {
                "Pi Durable crash-resilient agent harness running on this machine"
            } else if stem == "pi" || cmd_l.contains("pi-coding-agent") {
                "Pi CLI coding agent running on this machine"
            } else if cmd_l.contains("agy-provider") {
                "Pi Antigravity local bridge running on this machine"
            } else {
                "AI coding CLI agent running on this machine"
            },
        ));
    }
    if stem == "ollama" || stem.contains("lmstudio") {
        return Some((
            "AI AGENT",
            [192, 132, 252],
            "Local LLM runtime server listening for agent requests",
        ));
    }

    // 5. OS file indexers, real-time scanners & cloud folder sync watchers
    if stem == "searchindexer" || stem.starts_with("tracker-miner") || stem == "baloo_file" {
        return Some((
            "SYSTEM",
            [251, 191, 36],
            "OS desktop search indexer watching filesystem updates",
        ));
    }
    if stem == "msmpeng" {
        return Some((
            "SYSTEM",
            [251, 191, 36],
            "Windows Defender real-time file-access scanner",
        ));
    }
    if stem == "auditd" || stem == "systemd-udevd" || stem == "udevd" {
        return Some((
            "SYSTEM",
            [251, 191, 36],
            "Linux kernel device/audit monitor watching system events",
        ));
    }
    if stem == "dropbox" || stem == "googledrivesync" || stem == "nextcloud" || stem == "onedrive" {
        return Some((
            "SYSTEM",
            [251, 191, 36],
            "Cloud storage background sync watcher monitoring synced folders",
        ));
    }

    None
}

fn extract_json_str(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = after.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(o) => out.push(o),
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

fn probe_single_vexpl_bridge(port: u16) -> Option<MachineWatchdogEntry> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(85)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(160)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(120)));
    let req = format!(
        "GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    let idx = resp.find("\r\n\r\n")?;
    let body = &resp[idx + 4..];
    if !body.contains("\"root_path\"") {
        return None;
    }
    let root = extract_json_str(body, "root_path").unwrap_or_else(|| "unknown".into());
    let active = extract_json_str(body, "active_folder").unwrap_or_else(|| root.clone());
    let ver = extract_json_str(body, "version").unwrap_or_else(|| "beta".into());
    let mach = extract_json_str(body, "machine").unwrap_or_else(|| "local".into());
    Some(MachineWatchdogEntry {
        category: "VEXPL",
        rgb: [127, 227, 181],
        name: format!("VEXPL Bridge 127.0.0.1:{port}"),
        pid: None,
        status: "LISTENING".to_string(),
        summary: format!("Watching workspace `{root}` on {mach} (v{ver})"),
        details: format!(
            "Endpoint: http://127.0.0.1:{port}\nOnboarding Gate: http://127.0.0.1:{port}/onboarding\nWorkspace Root: {root}\nFocused Folder: {active}"
        ),
        config_path: extract_json_str(body, "bridge_file").map(PathBuf::from),
    })
}

fn probe_vexpl_bridges() -> Vec<MachineWatchdogEntry> {
    std::thread::scope(|s| {
        let handles: Vec<_> = (47821u16..=47831u16)
            .map(|port| s.spawn(move || probe_single_vexpl_bridge(port)))
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

fn scan_installed_hook_watchdogs(
    config_dir: &Path,
    workspace_root: &Path,
) -> Vec<MachineWatchdogEntry> {
    let mut out = Vec::new();
    let hook_script = if cfg!(windows) {
        config_dir.join("hooks").join("vexpl-notify.ps1")
    } else {
        config_dir.join("hooks").join("vexpl-notify.sh")
    };
    if hook_script.is_file() {
        let bridge_ok = config_dir.join("bridge.json").is_file();
        out.push(MachineWatchdogEntry {
            category: "HOOK",
            rgb: [167, 139, 250],
            name: hook_script
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("vexpl-notify")
                .to_string(),
            pid: None,
            status: "INSTALLED".to_string(),
            summary: format!(
                "Universal agent hook script (dynamic port discovery via bridge.json: {})",
                if bridge_ok { "ready" } else { "pending" }
            ),
            details: format!(
                "Script: {}\nDiscovery: {}\nHandles CLI args, JSON stdin hooks, apply_patch diffs, and shell read/search/delete commands.",
                hook_script.display(),
                config_dir.join("bridge.json").display()
            ),
            config_path: Some(hook_script.clone()),
        });
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from);
    let mut hook_candidates: Vec<(&str, PathBuf)> = vec![
        ("Antigravity Workspace Hook", workspace_root.join(".agents").join("hooks.json")),
        ("Claude Code Workspace Hook", workspace_root.join(".claude").join("settings.json")),
        ("Cursor Workspace Hook", workspace_root.join(".cursor").join("hooks.json")),
    ];
    if let Some(ref h) = home {
        hook_candidates.push(("Codex User Hook", h.join(".codex").join("hooks.json")));
        hook_candidates.push(("Claude Code User Hook", h.join(".claude").join("settings.json")));
        hook_candidates.push(("Cursor User Hook", h.join(".cursor").join("hooks.json")));
        hook_candidates.push(("Antigravity User Hook", h.join(".agents").join("hooks.json")));
        hook_candidates.push(("Hermes User Hook", h.join(".hermes").join("config.yaml")));
    }
    #[cfg(windows)]
    if let Ok(lad) = std::env::var("LOCALAPPDATA") {
        hook_candidates.push(("Hermes User Hook", PathBuf::from(lad).join("Hermes").join("config.yaml")));
    }

    let mut seen_paths = HashSet::new();
    for (label, path) in hook_candidates {
        if !path.is_file() {
            continue;
        }
        let key = normalize_cmp(&path);
        if !seen_paths.insert(key) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let wired_vexpl = text.contains("vexpl-notify") || text.contains("vexpl-codex") || text.contains("47821");
        let has_hooks = text.contains("\"hooks\"") || text.contains("PostToolUse") || text.contains("after_tool");
        if !wired_vexpl && !has_hooks {
            continue;
        }
        out.push(MachineWatchdogEntry {
            category: "HOOK",
            rgb: if wired_vexpl { [127, 227, 181] } else { [148, 163, 184] },
            name: label.to_string(),
            pid: None,
            status: if wired_vexpl { "VEXPL HOOK".into() } else { "HOOK FILE".into() },
            summary: if wired_vexpl {
                "Streams AI tool reads, edits, and searches into VEXPL automatically".to_string()
            } else {
                "Hook configuration file present (not wired to VEXPL)".to_string()
            },
            details: format!("Config path: {}", path.display()),
            config_path: Some(path),
        });
    }
    out
}

#[cfg(windows)]
fn scan_os_watcher_processes() -> (String, Vec<MachineWatchdogEntry>) {
    let mut entries: Vec<MachineWatchdogEntry> = Vec::new();
    let ps_cmd = r#"$procs = Get-CimInstance Win32_Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(vexpl|mcpmount|mcpfs|winfsp|git|watchman|watchexec|cargo-watch|syncthing|rclone|node|bun|deno|codex|claude|antigravity|cursor|windsurf|opencode|goose|openclaw|aider|freehand|hermes|pi|pi-roam|pi-durable|ollama|lmstudio|SearchIndexer|MsMpEng|OneDrive|Dropbox|GoogleDriveFS)' }; foreach ($p in $procs) { $cl = if ($p.CommandLine) { $p.CommandLine -replace '[\r\n\t]+', ' ' } else { '' }; "$($p.ProcessId)`t$($p.Name)`t$cl" }"#;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let mut seen_groups: HashMap<(String, &'static str), usize> = HashMap::new();
    if let Ok(o) = out {
        let stdout = String::from_utf8_lossy(&o.stdout);
        for line in stdout.lines() {
            let mut parts = line.splitn(3, '\t');
            let pid = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
            let name = parts.next().unwrap_or("").trim();
            let cmd = parts.next().unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            if let Some((cat, rgb, desc)) = classify_machine_process(name, cmd) {
                // Deduplicate multi-process Electron helpers (e.g. 12 Cursor renderer tabs -> 1 grouped entry)
                let key = (name.to_ascii_lowercase(), cat);
                if let Some(&idx) = seen_groups.get(&key) {
                    if let Some(existing) = entries.get_mut(idx) {
                        if !existing.status.contains("procs") {
                            existing.status = "RUNNING (2+ procs)".to_string();
                        }
                    }
                    continue;
                }
                seen_groups.insert(key, entries.len());
                entries.push(MachineWatchdogEntry {
                    category: cat,
                    rgb,
                    name: name.to_string(),
                    pid,
                    status: "RUNNING".to_string(),
                    summary: desc.to_string(),
                    details: if cmd.is_empty() {
                        format!("Process: {name} (PID {})", pid.unwrap_or(0))
                    } else {
                        format!("PID: {}\nCommand: {cmd}", pid.unwrap_or(0))
                    },
                    config_path: None,
                });
            }
        }
    }
    (
        "Windows ReadDirectoryChangesW kernel watcher active".to_string(),
        entries,
    )
}

#[cfg(not(windows))]
fn scan_os_watcher_processes() -> (String, Vec<MachineWatchdogEntry>) {
    let mut entries: Vec<MachineWatchdogEntry> = Vec::new();
    let max_watches = fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let mut seen_groups: HashMap<(String, &'static str), usize> = HashMap::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for entry in rd.flatten() {
            let fname = entry.file_name();
            let Some(pid) = fname.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let pdir = entry.path();
            let Ok(comm) = fs::read_to_string(pdir.join("comm")) else {
                continue;
            };
            let name = comm.trim();
            let cmd = fs::read(pdir.join("cmdline"))
                .map(|bytes| {
                    bytes
                        .split(|&b| b == 0)
                        .filter(|s| !s.is_empty())
                        .map(|s| String::from_utf8_lossy(s).to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            if let Some((cat, rgb, desc)) = classify_machine_process(name, &cmd) {
                let key = (name.to_ascii_lowercase(), cat);
                if let Some(&idx) = seen_groups.get(&key) {
                    if let Some(existing) = entries.get_mut(idx) {
                        if !existing.status.contains("procs") {
                            existing.status = "RUNNING (2+ procs)".to_string();
                        }
                    }
                    continue;
                }
                seen_groups.insert(key, entries.len());
                entries.push(MachineWatchdogEntry {
                    category: cat,
                    rgb,
                    name: name.to_string(),
                    pid: Some(pid),
                    status: "RUNNING".to_string(),
                    summary: desc.to_string(),
                    details: if cmd.is_empty() {
                        format!("Process: {name} (PID {pid})")
                    } else {
                        format!("PID: {pid}\nCommand: {cmd}")
                    },
                    config_path: None,
                });
            }
        }
    }
    (
        format!("Linux inotify watcher active · max_user_watches = {max_watches}"),
        entries,
    )
}

fn probe_local_service_ports() -> Vec<MachineWatchdogEntry> {
    let known: &[(u16, &str, &str)] = &[
        (47835, "VEXPL LAN Bridge (47835)", "Opt-in Bearer-authenticated multi-machine VEXPL bridge"),
        (47836, "VEXPL LAN Bridge (47836)", "Opt-in Bearer-authenticated multi-machine VEXPL bridge"),
        (11434, "Ollama API (127.0.0.1:11434)", "Local Ollama LLM inference server listening"),
        (1234, "LM Studio API (127.0.0.1:1234)", "Local LM Studio OpenAI-compatible server listening"),
        (3000, "Local Dev Server (:3000)", "HTTP development server (Next.js / Node / MCP) listening"),
        (5173, "Vite Dev Server (:5173)", "Vite HMR file-watching dev server listening"),
        (8000, "Local HTTP / MCP (:8000)", "Python / FastAPI / local MCP server listening"),
        (8080, "Local HTTP / Proxy (:8080)", "Local web / API / MCP server listening"),
        (8787, "Wrangler / Worker (:8787)", "Local Cloudflare Worker dev server listening"),
    ];
    std::thread::scope(|s| {
        let handles: Vec<_> = known
            .iter()
            .map(|&(port, label, desc)| {
                s.spawn(move || {
                    let addr = SocketAddr::from(([127, 0, 0, 1], port));
                    if TcpStream::connect_timeout(&addr, Duration::from_millis(45)).is_ok() {
                        Some(MachineWatchdogEntry {
                            category: "PORT",
                            rgb: [56, 189, 248],
                            name: label.to_string(),
                            pid: None,
                            status: format!(":{port} OPEN"),
                            summary: desc.to_string(),
                            details: format!("Local TCP listener detected on 127.0.0.1:{port}"),
                            config_path: None,
                        })
                    } else {
                        None
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    })
}

pub fn scan_machine_watchdogs_blocking(
    config_dir: &Path,
    workspace_root: &Path,
) -> MachineWatchdogSnapshot {
    let (bridges, hooks, ports, (os_note, procs)) = std::thread::scope(|s| {
        let h_bridges = s.spawn(probe_vexpl_bridges);
        let h_hooks = s.spawn(move || scan_installed_hook_watchdogs(config_dir, workspace_root));
        let h_ports = s.spawn(probe_local_service_ports);
        let h_procs = s.spawn(scan_os_watcher_processes);
        (
            h_bridges.join().unwrap_or_default(),
            h_hooks.join().unwrap_or_default(),
            h_ports.join().unwrap_or_default(),
            h_procs
                .join()
                .unwrap_or_else(|_| ("OS watcher scan unavailable".to_string(), Vec::new())),
        )
    });
    let mut entries = Vec::new();
    entries.extend(bridges);
    entries.extend(hooks);
    entries.extend(ports);
    entries.extend(procs);
    MachineWatchdogSnapshot {
        scanned_at: Local::now().format("%H:%M:%S").to_string(),
        os_note,
        entries,
    }
}
