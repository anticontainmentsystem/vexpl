use std::fs;
use std::path::{Path, PathBuf};

const SETTINGS_FILE: &str = "vexpl.conf";
const PREV_SETTINGS_FILE: &str = "vexpl.conf.prev";
const BOOT_SENTINEL_FILE: &str = ".vexpl_booting";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanMouseButton {
    #[default]
    Middle,
    Right,
    MiddleOrRight,
}

impl PanMouseButton {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Middle => "middle",
            Self::Right => "right",
            Self::MiddleOrRight => "both",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Middle => "Middle Mouse (Wheel)",
            Self::Right => "Right Mouse (Swaps Menu → Wheel)",
            Self::MiddleOrRight => "Middle or Right Drag",
        }
    }

    pub fn pan_short_label(self) -> &'static str {
        match self {
            Self::Middle => "Middle Mouse",
            Self::Right => "Right Mouse",
            Self::MiddleOrRight => "Middle / Right Drag",
        }
    }

    pub fn context_menu_short_label(self) -> &'static str {
        match self {
            Self::Middle => "Right-Click",
            Self::Right => "Middle-Click (Wheel)",
            Self::MiddleOrRight => "Quick Right-Click",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "right" | "rmb" | "secondary" => Self::Right,
            "both" | "middle_or_right" | "either" => Self::MiddleOrRight,
            _ => Self::Middle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanHoldKey {
    #[default]
    None,
    Space,
    Alt,
    Shift,
}

impl PanHoldKey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Space => "space",
            Self::Alt => "alt",
            Self::Shift => "shift",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None (Default)",
            Self::Space => "Space + Left-Drag",
            Self::Alt => "Alt + Left-Drag",
            Self::Shift => "Shift + Left-Drag",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "space" | "spacebar" => Self::Space,
            "alt" => Self::Alt,
            "shift" => Self::Shift,
            _ => Self::None,
        }
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceLayoutSettings {
    pub drawer_open: bool,
    pub right_panel_open: bool,
    pub show_telemetry_terminal: bool,
    pub show_legend: bool,
    pub show_controls_widget: bool,
    pub show_notifications: bool,
    pub minimap_pinned: bool,
    pub left_panel_width: f32,
    pub right_panel_width: f32,
    pub include_system: bool,
    pub include_symlinks: bool,
    pub direct_only: bool,
    pub editor_follow_agent: bool,
    pub editor_highlight_changes: bool,
    pub match_rf_accent: bool,
    pub prefer_rustyfiles_fm: bool,
    pub auto_check_updates: bool,
    pub pan_mouse_button: PanMouseButton,
    pub pan_hold_key: PanHoldKey,
}

impl Default for WorkspaceLayoutSettings {
    fn default() -> Self {
        Self {
            drawer_open: false,
            right_panel_open: true,
            show_telemetry_terminal: true,
            show_legend: true,
            show_controls_widget: true,
            show_notifications: true,
            minimap_pinned: true,
            left_panel_width: 392.0,
            right_panel_width: 308.0,
            include_system: false,
            include_symlinks: true,
            direct_only: false,
            editor_follow_agent: true,
            editor_highlight_changes: true,
            match_rf_accent: false,
            prefer_rustyfiles_fm: true,
            auto_check_updates: true,
            pan_mouse_button: PanMouseButton::Middle,
            pan_hold_key: PanHoldKey::None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppSettings {
    pub saved_root: Option<PathBuf>,
    pub recent_roots: Vec<PathBuf>,
    /// User-pinned favorite folders (workspace roots or subfolders inside any workspace).
    pub pinned_folders: Vec<PathBuf>,
    /// Open workspace tab roots persisted across restarts (up to 8).
    pub workspace_tabs: Vec<PathBuf>,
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
    /// Follow high-frequency AI search events with the 3D camera (OFF by default, persisted).
    pub follow_ai_searches: bool,
    /// Auto-turn the focused voxel to its matching functional face on edit/create/delete/read (ON by default, persisted).
    pub auto_turn_face: bool,
    /// Opt-in authenticated LAN bridge listener (OFF by default; loopback 127.0.0.1 is always active).
    pub lan_bridge_enabled: bool,
    /// Bearer token required on all LAN bridge requests when `lan_bridge_enabled` is true.
    pub lan_bridge_token: String,
    /// Opt-in grant allowing connected AI agents to read/modify ALL VEXPL settings via `POST /v1/settings` (OFF by default).
    pub agent_full_control: bool,
    /// Opt-in grant allowing connected AI agents to design & install persistent external widgets via `POST /v1/widgets/install` (OFF by default).
    pub agent_widget_install: bool,
    /// Persisted panel open states, widget visibility, and drawer widths.
    pub layout: WorkspaceLayoutSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            saved_root: None,
            recent_roots: Vec::new(),
            pinned_folders: Vec::new(),
            workspace_tabs: Vec::new(),
            cache_enabled: false,
            cache_dir: None,
            cache_exit_policy: CacheExitPolicy::Ask,
            right_widget_order: RightWidgetKind::default_order(),
            follow_ai_camera: true,
            follow_ai_searches: false,
            auto_turn_face: true,
            lan_bridge_enabled: false,
            lan_bridge_token: String::new(),
            agent_full_control: false,
            agent_widget_install: false,
            layout: WorkspaceLayoutSettings::default(),
        }
    }
}

impl AppSettings {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join(SETTINGS_FILE)
    }

    pub fn prev_file_path(config_dir: &Path) -> PathBuf {
        config_dir.join(PREV_SETTINGS_FILE)
    }

    pub fn boot_sentinel_path(config_dir: &Path) -> PathBuf {
        config_dir.join(BOOT_SENTINEL_FILE)
    }

    pub fn has_last_good_backup(config_dir: &Path) -> bool {
        Self::prev_file_path(config_dir).is_file()
            || crate::widgets::has_widget_prev_snapshot(config_dir)
    }

    /// Checks whether a previous startup crashed/froze before completing boot, and writes a fresh sentinel.
    pub fn check_and_mark_booting(config_dir: &Path) -> bool {
        let _ = fs::create_dir_all(config_dir);
        let p = Self::boot_sentinel_path(config_dir);
        let crashed_previously = p.is_file();
        let _ = fs::write(&p, "booting\n");
        crashed_previously
    }

    /// Clears the startup crash sentinel once VEXPL is healthy and responsive.
    pub fn clear_boot_sentinel(config_dir: &Path) {
        let _ = fs::remove_file(Self::boot_sentinel_path(config_dir));
    }

    /// Restores the single-slot previous settings backup (`vexpl.conf.prev` + widget/backdrop `.prev`).
    pub fn revert_to_last_good(config_dir: &Path) -> Result<Self, String> {
        let prev_path = Self::prev_file_path(config_dir);
        let cur_path = Self::file_path(config_dir);
        let mut reverted_any = false;
        if let Ok(prev_text) = fs::read_to_string(&prev_path) {
            let cur_text = fs::read_to_string(&cur_path).ok();
            fs::write(&cur_path, &prev_text)
                .map_err(|e| format!("Could not restore vexpl.conf: {e}"))?;
            // Swap current into .prev so the user can even toggle back if desired (still strictly 1 slot!)
            if let Some(ct) = cur_text {
                if ct != prev_text {
                    let _ = fs::write(&prev_path, ct);
                }
            }
            reverted_any = true;
        }
        if crate::widgets::revert_widgets_to_last_good(config_dir) {
            reverted_any = true;
        }
        if !reverted_any {
            return Err("No previous settings snapshot (vexpl.conf.prev) exists yet.".to_string());
        }
        Ok(Self::load(config_dir))
    }

    /// Resets VEXPL configuration files back to factory defaults.
    /// Keeps the Encrypted Secrets Vault (`vault/`) SAFE by default unless `also_wipe_vault` is true!
    pub fn factory_reset(config_dir: &Path, also_wipe_vault: bool) -> Result<String, String> {
        let files_to_remove = [
            SETTINGS_FILE,
            PREV_SETTINGS_FILE,
            BOOT_SENTINEL_FILE,
            ".vexpl_software_gpu",
            "hotkeys.conf",
            "custom_rules.conf",
            "watchdog.conf",
            "registered-agents.tsv",
            "saved-searches.tsv",
            "agent-events.jsonl",
            "bridge.json",
            "widgets/installed-library.conf",
            "widgets/installed-library.conf.prev",
            "widgets/backdrop.conf",
            "widgets/backdrop.conf.prev",
            "widgets/quick-scripts.conf",
            "widgets/quick-scripts.conf.prev",
        ];
        for name in files_to_remove {
            let p = config_dir.join(name);
            if p.is_file() {
                let _ = fs::remove_file(&p);
            }
        }
        // Also remove custom widget folders & persisted per-widget state.conf files under widgets/
        let widgets_dir = config_dir.join("widgets");
        if widgets_dir.is_dir() {
            let _ = fs::remove_dir_all(&widgets_dir);
        }
        let default_cache = Self::default_cache_dir(config_dir);
        if default_cache.is_dir() {
            let _ = fs::remove_dir_all(&default_cache);
        }
        if also_wipe_vault {
            let vdir = config_dir.join("vault");
            if vdir.is_dir() {
                let _ = fs::remove_dir_all(&vdir);
            }
            Ok("Factory reset complete (settings, hotkeys, watchdog, agents & Secrets Vault wiped).".to_string())
        } else {
            Ok("Factory reset complete (Encrypted Secrets Vault kept safe).".to_string())
        }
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
                "pinned_folder" => {
                    if pb.exists()
                        && pb.is_dir()
                        && !settings
                            .pinned_folders
                            .iter()
                            .any(|r| r.as_os_str().eq_ignore_ascii_case(pb.as_os_str()))
                    {
                        settings.pinned_folders.push(pb);
                    }
                }
                "workspace_tab" => {
                    if pb.exists()
                        && pb.is_dir()
                        && !settings
                            .workspace_tabs
                            .iter()
                            .any(|r| r.as_os_str().eq_ignore_ascii_case(pb.as_os_str()))
                    {
                        settings.workspace_tabs.push(pb);
                    }
                }
                "lan_bridge_enabled" => {
                    let lower = val.to_ascii_lowercase();
                    settings.lan_bridge_enabled = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "agent_full_control" => {
                    let lower = val.to_ascii_lowercase();
                    settings.agent_full_control = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "agent_widget_install" => {
                    let lower = val.to_ascii_lowercase();
                    settings.agent_widget_install = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "lan_bridge_token" => {
                    settings.lan_bridge_token = val.to_string();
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
                "follow_ai_searches" => {
                    let lower = val.to_ascii_lowercase();
                    settings.follow_ai_searches = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "auto_turn_face" => {
                    let lower = val.to_ascii_lowercase();
                    settings.auto_turn_face = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "drawer_open" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.drawer_open = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "right_panel_open" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.right_panel_open = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "show_telemetry_terminal" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.show_telemetry_terminal = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "show_legend" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.show_legend = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "show_controls_widget" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.show_controls_widget = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "show_notifications" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.show_notifications = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "minimap_pinned" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.minimap_pinned = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "left_panel_width" => {
                    if let Ok(w) = val.parse::<f32>() {
                        settings.layout.left_panel_width = w.clamp(280.0, 560.0);
                    }
                }
                "right_panel_width" => {
                    if let Ok(w) = val.parse::<f32>() {
                        settings.layout.right_panel_width = w.clamp(268.0, 440.0);
                    }
                }
                "include_system" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.include_system = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "include_symlinks" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.include_symlinks = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "direct_only" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.direct_only = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "editor_follow_agent" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.editor_follow_agent = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "editor_highlight_changes" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.editor_highlight_changes = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "match_rf_accent" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.match_rf_accent = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "prefer_rustyfiles_fm" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.prefer_rustyfiles_fm = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "auto_check_updates" => {
                    let lower = val.to_ascii_lowercase();
                    settings.layout.auto_check_updates = matches!(lower.as_str(), "1" | "true" | "yes" | "on");
                }
                "pan_mouse_button" => {
                    settings.layout.pan_mouse_button = PanMouseButton::from_str(val);
                }
                "pan_hold_key" => {
                    settings.layout.pan_hold_key = PanHoldKey::from_str(val);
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
        for p in self.pinned_folders.iter().take(16) {
            out.push_str(&format!("pinned_folder = {}\n", p.display()));
        }
        for wt in self.workspace_tabs.iter().take(8) {
            out.push_str(&format!("workspace_tab = {}\n", wt.display()));
        }
        out.push_str(&format!(
            "lan_bridge_enabled = {}\n",
            if self.lan_bridge_enabled { "true" } else { "false" }
        ));
        out.push_str(&format!(
            "agent_full_control = {}\n",
            if self.agent_full_control { "true" } else { "false" }
        ));
        out.push_str(&format!(
            "agent_widget_install = {}\n",
            if self.agent_widget_install { "true" } else { "false" }
        ));
        if !self.lan_bridge_token.trim().is_empty() {
            out.push_str(&format!(
                "lan_bridge_token = {}\n",
                self.lan_bridge_token.trim()
            ));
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
            "follow_ai_searches = {}\n",
            if self.follow_ai_searches { "true" } else { "false" }
        ));
        out.push_str(&format!(
            "auto_turn_face = {}\n",
            if self.auto_turn_face { "true" } else { "false" }
        ));
        out.push_str(&format!("drawer_open = {}\n", self.layout.drawer_open));
        out.push_str(&format!(
            "right_panel_open = {}\n",
            self.layout.right_panel_open
        ));
        out.push_str(&format!(
            "show_telemetry_terminal = {}\n",
            self.layout.show_telemetry_terminal
        ));
        out.push_str(&format!("show_legend = {}\n", self.layout.show_legend));
        out.push_str(&format!(
            "show_controls_widget = {}\n",
            self.layout.show_controls_widget
        ));
        out.push_str(&format!(
            "show_notifications = {}\n",
            self.layout.show_notifications
        ));
        out.push_str(&format!(
            "minimap_pinned = {}\n",
            self.layout.minimap_pinned
        ));
        out.push_str(&format!(
            "left_panel_width = {:.0}\n",
            self.layout.left_panel_width.clamp(280.0, 560.0)
        ));
        out.push_str(&format!(
            "right_panel_width = {:.0}\n",
            self.layout.right_panel_width.clamp(268.0, 440.0)
        ));
        out.push_str(&format!("include_system = {}\n", self.layout.include_system));
        out.push_str(&format!("include_symlinks = {}\n", self.layout.include_symlinks));
        out.push_str(&format!("direct_only = {}\n", self.layout.direct_only));
        out.push_str(&format!(
            "editor_follow_agent = {}\n",
            self.layout.editor_follow_agent
        ));
        out.push_str(&format!(
            "editor_highlight_changes = {}\n",
            self.layout.editor_highlight_changes
        ));
        out.push_str(&format!(
            "match_rf_accent = {}\n",
            self.layout.match_rf_accent
        ));
        out.push_str(&format!(
            "prefer_rustyfiles_fm = {}\n",
            self.layout.prefer_rustyfiles_fm
        ));
        out.push_str(&format!(
            "auto_check_updates = {}\n",
            self.layout.auto_check_updates
        ));
        out.push_str(&format!(
            "pan_mouse_button = {}\n",
            self.layout.pan_mouse_button.as_str()
        ));
        out.push_str(&format!(
            "pan_hold_key = {}\n",
            self.layout.pan_hold_key.as_str()
        ));

        // 1-step "Last Good Settings" history: preserve ONLY the single previous state before this change!
        let cur_path = Self::file_path(config_dir);
        if let Ok(existing) = fs::read_to_string(&cur_path) {
            if existing == out {
                return Ok(());
            }
            let _ = fs::write(Self::prev_file_path(config_dir), existing);
        }
        fs::write(&cur_path, out).map_err(|e| format!("Could not save VEXPL settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_single_slot_rollback_factory_reset_and_boot_sentinel() {
        let dir = std::env::temp_dir().join(format!("vexpl_settings_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");

        // 1. Save state A
        let mut s_a = AppSettings::default();
        s_a.layout.drawer_open = true;
        s_a.layout.left_panel_width = 450.0;
        s_a.layout.direct_only = true;
        s_a.save(&dir).expect("save A");
        assert!(!AppSettings::has_last_good_backup(&dir));

        // No-op save of identical A must NOT create .prev
        s_a.save(&dir).expect("save A again");
        assert!(!AppSettings::has_last_good_backup(&dir));

        // 2. Save state B -> .prev must hold A
        let mut s_b = s_a.clone();
        s_b.layout.drawer_open = false;
        s_b.layout.left_panel_width = 320.0;
        s_b.save(&dir).expect("save B");
        assert!(AppSettings::has_last_good_backup(&dir));

        // 3. Save state C -> .prev must be overwritten with B (strictly 1 history slot!)
        let mut s_c = s_b.clone();
        s_c.layout.direct_only = false;
        s_c.layout.include_system = true;
        s_c.save(&dir).expect("save C");

        // Revert must restore B (not A!)
        let reverted = AppSettings::revert_to_last_good(&dir).expect("revert to B");
        assert!(!reverted.layout.drawer_open);
        assert_eq!(reverted.layout.left_panel_width, 320.0);
        assert!(reverted.layout.direct_only);
        assert!(!reverted.layout.include_system);

        // 4. Boot crash sentinel
        assert!(!AppSettings::check_and_mark_booting(&dir));
        assert!(AppSettings::check_and_mark_booting(&dir));
        AppSettings::clear_boot_sentinel(&dir);
        assert!(!AppSettings::check_and_mark_booting(&dir));
        AppSettings::clear_boot_sentinel(&dir);

        // 5. Factory reset preserves Secrets Vault by default, wipes only when requested
        let vault_file = dir.join("vault").join("secrets.vexplvault");
        fs::create_dir_all(vault_file.parent().unwrap()).unwrap();
        fs::write(&vault_file, "encrypted-vault-bytes").unwrap();

        AppSettings::factory_reset(&dir, false).expect("factory reset keep vault");
        assert!(!AppSettings::file_path(&dir).exists());
        assert!(!AppSettings::prev_file_path(&dir).exists());
        assert!(vault_file.is_file(), "Secrets Vault must survive default factory reset!");

        AppSettings::factory_reset(&dir, true).expect("factory reset wipe vault");
        assert!(!vault_file.exists(), "Secrets Vault should be wiped when explicitly requested");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_tabs_persistence_roundtrip() {
        let dir = std::env::temp_dir().join(format!("vexpl_tabs_test_{}", std::process::id()));
        let ws_a = dir.join("ws_alpha");
        let ws_b = dir.join("ws_beta");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&ws_a).expect("create ws_a");
        fs::create_dir_all(&ws_b).expect("create ws_b");

        let mut cfg = AppSettings::default();
        cfg.workspace_tabs = vec![ws_a.clone(), ws_b.clone(), ws_a.clone()];
        cfg.layout.pan_mouse_button = PanMouseButton::Right;
        cfg.layout.pan_hold_key = PanHoldKey::Space;
        cfg.save(&dir).expect("save workspace tabs");

        let loaded = AppSettings::load(&dir);
        assert_eq!(loaded.workspace_tabs.len(), 2);
        assert_eq!(loaded.workspace_tabs[0], ws_a);
        assert_eq!(loaded.workspace_tabs[1], ws_b);
        assert_eq!(loaded.layout.pan_mouse_button, PanMouseButton::Right);
        assert_eq!(loaded.layout.pan_hold_key, PanHoldKey::Space);

        let _ = fs::remove_dir_all(&dir);
    }
}
