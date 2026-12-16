use std::fs;
use std::path::{Path, PathBuf};

const SETTINGS_FILE: &str = "vexpl.conf";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CacheExitPolicy {
    #[default]
    Ask,
    UpdateAndKeep,
    LeaveAsIs,
    ClearOnExit,
}

impl CacheExitPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            CacheExitPolicy::Ask => "ask",
            CacheExitPolicy::UpdateAndKeep => "update",
            CacheExitPolicy::LeaveAsIs => "keep",
            CacheExitPolicy::ClearOnExit => "clear",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CacheExitPolicy::Ask => "Ask every time",
            CacheExitPolicy::UpdateAndKeep => "Update & Keep",
            CacheExitPolicy::LeaveAsIs => "Leave As-Is",
            CacheExitPolicy::ClearOnExit => "Clear on Exit",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "update" | "update_and_keep" => CacheExitPolicy::UpdateAndKeep,
            "keep" | "leave" | "leave_as_is" => CacheExitPolicy::LeaveAsIs,
            "clear" | "clear_on_exit" => CacheExitPolicy::ClearOnExit,
            _ => CacheExitPolicy::Ask,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RightWidgetKind {
    Guide,
    Controls,
    Notifications,
    Minimap,
}

impl RightWidgetKind {
    pub fn default_order() -> Vec<Self> {
        vec![
            Self::Guide,
            Self::Controls,
            Self::Notifications,
            Self::Minimap,
        ]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Guide => "guide",
            Self::Controls => "controls",
            Self::Notifications => "notifications",
            Self::Minimap => "minimap",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "guide" | "legend" => Some(Self::Guide),
            "controls" | "live_controls" | "watchdog" => Some(Self::Controls),
            "notifications" | "alerts" => Some(Self::Notifications),
            "minimap" | "map" => Some(Self::Minimap),
            _ => None,
        }
    }

    pub fn parse_order(raw: &str) -> Vec<Self> {
        let mut out = Vec::new();
        for tok in raw.split(',') {
            if let Some(kind) = Self::from_str(tok) {
                if !out.contains(&kind) {
                    out.push(kind);
                }
            }
        }
        for def in Self::default_order() {
            if !out.contains(&def) {
                out.push(def);
            }
        }
        out
    }

    pub fn format_order(order: &[Self]) -> String {
        order
            .iter()
            .map(|k| k.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Debug, Clone)]
pub struct AppSettings {
    pub saved_root: Option<PathBuf>,
    pub recent_roots: Vec<PathBuf>,
    /// Tree snapshot cache is OFF by default — user explicitly opts in and confirms location.
    pub cache_enabled: bool,
    /// Optional custom cache directory; when None, uses `<config_dir>/cache`.
    pub cache_dir: Option<PathBuf>,
    /// What VEXPL should do with cached snapshots when closing (when cache is ON).
    pub cache_exit_policy: CacheExitPolicy,
    /// Persisted order of widgets in the Right-Side Panel (Guide is default top).
    pub right_widget_order: Vec<RightWidgetKind>,
    /// Follow live AI & disk activity across folders automatically (ON by default, persisted).
    pub follow_ai_camera: bool,
    /// Auto-turn the focused voxel to its matching functional face on edit/create/delete/read (ON by default, persisted).
    pub auto_turn_face: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            saved_root: None,
            recent_roots: Vec::new(),
            cache_enabled: false,
            cache_dir: None,
            cache_exit_policy: CacheExitPolicy::Ask,
            right_widget_order: RightWidgetKind::default_order(),
            follow_ai_camera: true,
            auto_turn_face: true,
        }
    }
}

impl AppSettings {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join(SETTINGS_FILE)
    }

    pub fn default_cache_dir(config_dir: &Path) -> PathBuf {
        config_dir.join("cache")
    }

    pub fn effective_cache_dir(&self, config_dir: &Path) -> PathBuf {
        self.cache_dir
            .clone()
            .unwrap_or_else(|| Self::default_cache_dir(config_dir))
    }

    pub fn load(config_dir: &Path) -> Self {
        let mut settings = Self::default();
        let path = Self::file_path(config_dir);
        let Ok(text) = fs::read_to_string(path) else {
            return settings;
        };

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            let pb = PathBuf::from(val);
            match key {
                "root_path" => {
                    if pb.exists() && pb.is_dir() {
                        settings.saved_root = Some(pb);
                    }
                }
                "recent_root" => {
                    if pb.exists()
                        && pb.is_dir()
                        && !settings
                            .recent_roots
                            .iter()
                            .any(|r| r.as_os_str().eq_ignore_ascii_case(pb.as_os_str()))
                    {
                        settings.recent_roots.push(pb);
                    }
                }
                "cache_enabled" => {
                    let lower = val.to_ascii_lowercase();
                    settings.cache_enabled = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "cache_dir" => {
                    settings.cache_dir = Some(pb);
                }
                "cache_exit_policy" => {
                    settings.cache_exit_policy = CacheExitPolicy::from_str(val);
                }
                "right_widget_order" => {
                    settings.right_widget_order = RightWidgetKind::parse_order(val);
                }
                "follow_ai_camera" => {
                    let lower = val.to_ascii_lowercase();
                    settings.follow_ai_camera = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "auto_turn_face" => {
                    let lower = val.to_ascii_lowercase();
                    settings.auto_turn_face = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                _ => {}
            }
        }

        if let Some(ref root) = settings.saved_root {
            settings
                .recent_roots
                .retain(|r| !r.as_os_str().eq_ignore_ascii_case(root.as_os_str()));
            settings.recent_roots.insert(0, root.clone());
        }
        settings.recent_roots.truncate(10);
        settings
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(config_dir)
            .map_err(|e| format!("Could not create config directory: {e}"))?;
        let mut out = String::from(
            "# VEXPL User Settings\n# Auto-managed by VEXPL — safe to edit or delete to re-run first-time setup.\n\n",
        );
        if let Some(ref root) = self.saved_root {
            out.push_str(&format!("root_path = {}\n", root.display()));
        }
        for r in self.recent_roots.iter().take(10) {
            out.push_str(&format!("recent_root = {}\n", r.display()));
        }
        out.push_str(&format!(
            "cache_enabled = {}\n",
            if self.cache_enabled { "true" } else { "false" }
        ));
        if let Some(ref cdir) = self.cache_dir {
            out.push_str(&format!("cache_dir = {}\n", cdir.display()));
        }
        out.push_str(&format!(
            "cache_exit_policy = {}\n",
            self.cache_exit_policy.as_str()
        ));
        out.push_str(&format!(
            "right_widget_order = {}\n",
            RightWidgetKind::format_order(&self.right_widget_order)
        ));
        out.push_str(&format!(
            "follow_ai_camera = {}\n",
            if self.follow_ai_camera { "true" } else { "false" }
        ));
        out.push_str(&format!(
            "auto_turn_face = {}\n",
            if self.auto_turn_face { "true" } else { "false" }
        ));
        fs::write(Self::file_path(config_dir), out)
            .map_err(|e| format!("Could not save VEXPL settings: {e}"))
    }
}
