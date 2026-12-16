use crate::scanner::{ActivityKind, NodeId};
use chrono::Local;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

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
            "# VEXPL Root-Up Watchdog Manager Configuration\n# Auto-managed by VEXPL.\n\n",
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
            WatchdogAlertKind::ProtectedFolder => [239, 68, 68],   // red shield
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
    }
}
