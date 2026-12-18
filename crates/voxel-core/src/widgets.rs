use crate::archives::{copy_dir_recursive, extract_stored_zip_if_uncompressed, read_zip_entries};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

const WIDGETS_SUBDIR: &str = "widgets";
const LIBRARY_STATE_FILE: &str = "installed-library.conf";
const LIBRARY_STATE_PREV_FILE: &str = "installed-library.conf.prev";
const BACKDROP_CONFIG_FILE: &str = "backdrop.conf";
const BACKDROP_CONFIG_PREV_FILE: &str = "backdrop.conf.prev";
const QUICK_SCRIPTS_FILE: &str = "quick-scripts.conf";
const QUICK_SCRIPTS_PREV_FILE: &str = "quick-scripts.conf.prev";

pub const MIN_RECOMMENDED_WALLPAPER_WIDTH: u32 = 1280;
pub const MIN_RECOMMENDED_WALLPAPER_HEIGHT: u32 = 720;
/// Minimum landscape aspect ratio (`width / height`) recommended for full-bleed 3D viewport wallpapers.
/// 4:3 is 1.33, 16:10 is 1.60, 16:9 is 1.78, 21:9 is 2.33; anything below 1.25 (square/portrait) crops heavily.
pub const MIN_RECOMMENDED_WALLPAPER_RATIO: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackdropMode {
    #[default]
    Grid,
    Wallpaper,
    Solid,
}

impl BackdropMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Wallpaper => "wallpaper",
            Self::Solid => "solid",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Grid => "Grid",
            Self::Wallpaper => "Wallpaper",
            Self::Solid => "Solid",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "wallpaper" | "image" => Self::Wallpaper,
            "solid" | "flat" | "none" => Self::Solid,
            _ => Self::Grid,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WallpaperFit {
    #[default]
    Cover,
    Contain,
    Fill,
}

impl WallpaperFit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cover => "cover",
            Self::Contain => "contain",
            Self::Fill => "fill",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Cover => "Cover (Fill & Crop)",
            Self::Contain => "Contain (Letterbox)",
            Self::Fill => "Stretch to Fit",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "contain" | "fit" => Self::Contain,
            "fill" | "stretch" => Self::Fill,
            _ => Self::Cover,
        }
    }
}

#[derive(Debug, Clone)]
pub struct WallpaperValidation {
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: f32,
    pub meets_resolution: bool,
    pub meets_aspect_ratio: bool,
    pub warnings: Vec<String>,
}

impl WallpaperValidation {
    pub fn is_ideal(&self) -> bool {
        self.meets_resolution && self.meets_aspect_ratio
    }

    pub fn ratio_summary(&self) -> String {
        format!("{}x{} ({:.2}:1)", self.width, self.height, self.aspect_ratio)
    }
}

/// Rejects Windows UNC/SMB network paths (`\\server\share` or `//server/share`) and control chars
/// so remote/untrusted wallpaper paths cannot trigger outbound NTLM/SMB authentication leaks.
pub fn is_unsafe_wallpaper_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
        || trimmed.contains('\r')
        || trimmed.contains('\n')
        || trimmed.contains('\0')
}

/// Inspects an image's pixel dimensions and checks whether it satisfies the recommended
/// landscape aspect ratio (`>= 1.25:1`) and resolution (`>= 1280x720`) for a 3D viewport wallpaper.
pub fn validate_wallpaper_image(path: &Path) -> Result<WallpaperValidation, String> {
    if is_unsafe_wallpaper_path(path) {
        return Err("Network/UNC paths and control characters are not allowed for wallpapers.".to_string());
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff"
    ) {
        return Err("Wallpaper must be a local image file (.png, .jpg, .webp, .bmp, .gif, .tiff).".to_string());
    }
    if !path.is_file() {
        return Err(format!("Image file not found: {}", path.display()));
    }
    let (width, height) =
        image::image_dimensions(path).map_err(|e| format!("Unsupported or unreadable image: {e}"))?;
    if width == 0 || height == 0 {
        return Err("Image has zero dimensions".to_string());
    }
    let aspect_ratio = width as f32 / height as f32;
    let meets_resolution =
        width >= MIN_RECOMMENDED_WALLPAPER_WIDTH && height >= MIN_RECOMMENDED_WALLPAPER_HEIGHT;
    let meets_aspect_ratio = aspect_ratio >= MIN_RECOMMENDED_WALLPAPER_RATIO;
    let mut warnings = Vec::new();
    if !meets_aspect_ratio {
        warnings.push(format!(
            "Aspect ratio {:.2}:1 is narrower than the recommended {:.2}:1 minimum (landscape 16:9 / 16:10 works best behind 3D voxels). Use 'Contain' or pick a wider landscape image.",
            aspect_ratio, MIN_RECOMMENDED_WALLPAPER_RATIO
        ));
    }
    if !meets_resolution {
        warnings.push(format!(
            "Resolution {}x{} is below the recommended {}x{} minimum and may look soft on desktop monitors.",
            width, height, MIN_RECOMMENDED_WALLPAPER_WIDTH, MIN_RECOMMENDED_WALLPAPER_HEIGHT
        ));
    }
    Ok(WallpaperValidation {
        width,
        height,
        aspect_ratio,
        meets_resolution,
        meets_aspect_ratio,
        warnings,
    })
}

#[derive(Debug, Clone)]
pub struct BackdropSettings {
    pub mode: BackdropMode,
    pub grid_visible: bool,
    pub grid_color: [u8; 3],
    pub grid_opacity: f32,
    pub grid_spacing: f32,
    pub grid_thickness: f32,
    pub bg_color: [u8; 3],
    pub wallpaper_path: Option<PathBuf>,
    pub wallpaper_fit: WallpaperFit,
    pub wallpaper_dim: f32,
    pub wallpaper_grid_overlay: bool,
    pub wallpaper_parallax: bool,
    pub wallpaper_warning_dismissed: bool,
    pub revision: u64,
}

impl Default for BackdropSettings {
    fn default() -> Self {
        Self {
            mode: BackdropMode::Grid,
            grid_visible: true,
            grid_color: [41, 59, 92],
            grid_opacity: 0.25,
            grid_spacing: 1.8,
            grid_thickness: 0.018,
            bg_color: [8, 12, 20],
            wallpaper_path: None,
            wallpaper_fit: WallpaperFit::Cover,
            wallpaper_dim: 0.42,
            wallpaper_grid_overlay: false,
            wallpaper_parallax: true,
            wallpaper_warning_dismissed: false,
            revision: 1,
        }
    }
}

impl BackdropSettings {
    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }

    pub fn effective_grid_visible(&self) -> bool {
        match self.mode {
            BackdropMode::Grid => self.grid_visible,
            BackdropMode::Wallpaper => self.wallpaper_grid_overlay,
            BackdropMode::Solid => false,
        }
    }

    pub fn reset_to_default(&mut self) {
        let next_rev = self.revision.wrapping_add(1).max(1);
        *self = Self::default();
        self.revision = next_rev;
    }

    pub fn config_path(config_dir: &Path) -> PathBuf {
        widgets_root_dir(config_dir).join(BACKDROP_CONFIG_FILE)
    }

    pub fn load(config_dir: &Path) -> Self {
        let mut s = Self::default();
        let path = Self::config_path(config_dir);
        let Ok(raw) = fs::read_to_string(&path) else {
            return s;
        };
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let Some((k, v)) = trimmed.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "mode" => s.mode = BackdropMode::from_str(v),
                "grid_visible" => s.grid_visible = v == "true" || v == "1",
                "grid_color" => {
                    if let Some(rgb) = parse_rgb_hex_or_csv(v) {
                        s.grid_color = rgb;
                    }
                }
                "grid_opacity" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.grid_opacity = f.clamp(0.02, 1.0);
                    }
                }
                "grid_spacing" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.grid_spacing = f.clamp(0.8, 4.0);
                    }
                }
                "grid_thickness" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.grid_thickness = f.clamp(0.008, 0.055);
                    }
                }
                "bg_color" => {
                    if let Some(rgb) = parse_rgb_hex_or_csv(v) {
                        s.bg_color = rgb;
                    }
                }
                "wallpaper_path" => {
                    if !v.is_empty() {
                        s.wallpaper_path = Some(PathBuf::from(v));
                    }
                }
                "wallpaper_fit" => s.wallpaper_fit = WallpaperFit::from_str(v),
                "wallpaper_dim" => {
                    if let Ok(f) = v.parse::<f32>() {
                        s.wallpaper_dim = f.clamp(0.0, 0.85);
                    }
                }
                "wallpaper_grid_overlay" => s.wallpaper_grid_overlay = v == "true" || v == "1",
                "wallpaper_parallax" => s.wallpaper_parallax = v == "true" || v == "1",
                "wallpaper_warning_dismissed" => {
                    s.wallpaper_warning_dismissed = v == "true" || v == "1"
                }
                _ => {}
            }
        }
        s.revision = 1;
        s
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), String> {
        let dir = widgets_root_dir(config_dir);
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create widgets dir: {e}"))?;
        let mut out = String::from("# VEXPL Background Grid & Wallpaper Customizer\n");
        out.push_str(&format!("mode = {}\n", self.mode.as_str()));
        out.push_str(&format!("grid_visible = {}\n", self.grid_visible));
        out.push_str(&format!("grid_color = {}\n", format_rgb_hex(self.grid_color)));
        out.push_str(&format!("grid_opacity = {:.3}\n", self.grid_opacity));
        out.push_str(&format!("grid_spacing = {:.3}\n", self.grid_spacing));
        out.push_str(&format!("grid_thickness = {:.4}\n", self.grid_thickness));
        out.push_str(&format!("bg_color = {}\n", format_rgb_hex(self.bg_color)));
        out.push_str(&format!(
            "wallpaper_path = {}\n",
            self.wallpaper_path
                .as_ref()
                .map(|p| p.to_string_lossy().replace(['\r', '\n', '\0'], ""))
                .unwrap_or_default()
        ));
        out.push_str(&format!("wallpaper_fit = {}\n", self.wallpaper_fit.as_str()));
        out.push_str(&format!("wallpaper_dim = {:.3}\n", self.wallpaper_dim));
        out.push_str(&format!(
            "wallpaper_grid_overlay = {}\n",
            self.wallpaper_grid_overlay
        ));
        out.push_str(&format!("wallpaper_parallax = {}\n", self.wallpaper_parallax));
        out.push_str(&format!(
            "wallpaper_warning_dismissed = {}\n",
            self.wallpaper_warning_dismissed
        ));
        let path = Self::config_path(config_dir);
        let prev_path = dir.join(BACKDROP_CONFIG_PREV_FILE);
        if let Ok(existing) = fs::read_to_string(&path) {
            if existing != out {
                // Only rotate `.prev` if the existing file is >= 1.5s old OR mode/wallpaper changed,
                // so dragging a slider doesn't overwrite the pre-drag snapshot with a 1-tick delta.
                let is_old_enough = fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|mt| SystemTime::now().duration_since(mt).ok())
                    .map(|d| d.as_secs_f32() >= 1.5)
                    .unwrap_or(true);
                let prev_mode = existing.lines().find(|l| l.starts_with("mode ="));
                let new_mode = out.lines().find(|l| l.starts_with("mode ="));
                let prev_wp = existing.lines().find(|l| l.starts_with("wallpaper_path ="));
                let new_wp = out.lines().find(|l| l.starts_with("wallpaper_path ="));
                if is_old_enough || prev_mode != new_mode || prev_wp != new_wp || !prev_path.is_file() {
                    let _ = fs::write(&prev_path, &existing);
                }
            }
        }
        fs::write(&path, out)
            .map_err(|e| format!("Could not save backdrop settings: {e}"))
    }
}

/// Optional built-in widgets offered in VEXPL's Widget Library (all OFF / uninstalled by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionalWidgetKind {
    BackdropCustomizer,
    StorageMeter,
    QuickScripts,
    SessionPulse,
    VoxelLabyrinth,
}

pub const ALL_OPTIONAL_WIDGETS: &[OptionalWidgetKind] = &[
    OptionalWidgetKind::BackdropCustomizer,
    OptionalWidgetKind::StorageMeter,
    OptionalWidgetKind::QuickScripts,
    OptionalWidgetKind::SessionPulse,
    OptionalWidgetKind::VoxelLabyrinth,
];

impl OptionalWidgetKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::BackdropCustomizer => "backdrop-customizer",
            Self::StorageMeter => "storage-meter",
            Self::QuickScripts => "quick-scripts",
            Self::SessionPulse => "session-pulse",
            Self::VoxelLabyrinth => "ninetentwo-labyrinth",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "backdrop-customizer" | "backdrop-studio" => Some(Self::BackdropCustomizer),
            "storage-meter" => Some(Self::StorageMeter),
            "quick-scripts" => Some(Self::QuickScripts),
            "session-pulse" => Some(Self::SessionPulse),
            "ninetentwo-labyrinth" | "voxel-labyrinth" => Some(Self::VoxelLabyrinth),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::BackdropCustomizer => "Background Grid & Wallpaper",
            Self::StorageMeter => "Workspace Storage Meter",
            Self::QuickScripts => "Quick-Run Scripts",
            Self::SessionPulse => "Live Session Pulse",
            Self::VoxelLabyrinth => "NINETENTWO's Voxel Labyrinth",
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Self::BackdropCustomizer => "Appearance",
            Self::StorageMeter => "Workspace",
            Self::QuickScripts => "Developer",
            Self::SessionPulse => "Telemetry",
            Self::VoxelLabyrinth => "Mini-Game",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::BackdropCustomizer => {
                "Customize the 3D viewport background grid (color, opacity, spacing, thickness, solid color) or apply a custom desktop wallpaper with aspect-ratio checks, Fit mode, and dimming."
            }
            Self::StorageMeter => {
                "Displays workspace size share for the active voxel and ranks the largest folders with 1-click 3D jumps."
            }
            Self::QuickScripts => {
                "Auto-detects project commands (cargo, npm/pnpm/yarn/bun, uv/pytest, make, just, dotnet, docker, scripts) plus your own pinned commands."
            }
            Self::SessionPulse => {
                "Live telemetry pulse card with a 24-slot activity sparkline, event counters, clickable active AI agent badges, and Git status."
            }
            Self::VoxelLabyrinth => {
                "Copper-on-dark procedural voxel labyrinth mini-game by NINETENTWO. Live VEXPL AI activity moves enemy Sentinel voxels; scavenge Amber shards for finite Breach ammo to shatter barriers, melt copper walls, and EMP-stun Sentinels."
            }
        }
    }

    pub fn accent_rgb(self) -> [u8; 3] {
        match self {
            Self::BackdropCustomizer => [56, 189, 248],  // Cyan
            Self::StorageMeter => [127, 227, 181],       // Emerald
            Self::QuickScripts => [251, 191, 36],        // Amber
            Self::SessionPulse => [192, 132, 252],       // Violet
            Self::VoxelLabyrinth => [214, 138, 84],      // Burnished Copper
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CanvasShape {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color_rgb: [u8; 3],
        alpha: u8,
        filled: bool,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color_rgb: [u8; 3],
        width: f32,
    },
    Circle {
        x: f32,
        y: f32,
        r: f32,
        color_rgb: [u8; 3],
        alpha: u8,
        filled: bool,
    },
    Text {
        x: f32,
        y: f32,
        text: String,
        color_rgb: [u8; 3],
        size: f32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WidgetOverlayAnchor {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
    CenterTop,
    CenterBottom,
}

impl WidgetOverlayAnchor {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "top_left" | "nw" => Self::TopLeft,
            "bottom_left" | "sw" => Self::BottomLeft,
            "bottom_right" | "se" => Self::BottomRight,
            "center_top" | "top" => Self::CenterTop,
            "center_bottom" | "bottom" => Self::CenterBottom,
            _ => Self::TopRight,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WidgetOverlay {
    pub title: String,
    pub anchor: WidgetOverlayAnchor,
    pub movable: bool,
    pub custom_pos: Option<[f32; 2]>,
    pub width: f32,
    pub rows: Vec<WidgetRow>,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CustomVoxelBadge {
    pub id: String,
    pub path: String,
    pub label: String,
    pub rgb: [u8; 3],
    pub expires_at: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BackdropHookPatch {
    pub mode: Option<BackdropMode>,
    pub grid_visible: Option<bool>,
    pub grid_color: Option<[u8; 3]>,
    pub grid_opacity: Option<f32>,
    pub grid_spacing: Option<f32>,
    pub grid_thickness: Option<f32>,
    pub bg_color: Option<[u8; 3]>,
    pub wallpaper_path: Option<String>,
    pub wallpaper_fit: Option<WallpaperFit>,
    pub wallpaper_dim: Option<f32>,
    pub wallpaper_grid_overlay: Option<bool>,
    pub wallpaper_parallax: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WidgetRow {
    KeyValue {
        label: String,
        value: String,
        color_rgb: Option<[u8; 3]>,
    },
    Progress {
        label: String,
        percent: f32,
        detail: String,
        color_rgb: Option<[u8; 3]>,
    },
    Text {
        text: String,
        muted: bool,
    },
    Sparkline {
        label: String,
        values: Vec<f32>,
        color_rgb: Option<[u8; 3]>,
        detail: String,
    },
    Badges {
        label: String,
        items: Vec<(String, [u8; 3])>,
    },
    Canvas {
        width: f32,
        height: f32,
        bg_rgb: [u8; 3],
        shapes: Vec<CanvasShape>,
    },
    Toggle {
        key: String,
        label: String,
        value: bool,
    },
    Slider {
        key: String,
        label: String,
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        unit: String,
    },
    Select {
        key: String,
        label: String,
        value: String,
        options: Vec<String>,
    },
    Input {
        key: String,
        label: String,
        value: String,
        placeholder: String,
    },
    Color {
        key: String,
        label: String,
        rgb: [u8; 3],
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum WidgetAction {
    RunCommand { label: String, command: String },
    FocusPath { label: String, path: String },
    OpenUrl { label: String, url: String },
    CopyText { label: String, text: String },
    SetOverlay { label: String, mode: String },
    SetBackdrop {
        label: String,
        patch: BackdropHookPatch,
    },
    Toast {
        label: String,
        message: String,
        is_alert: bool,
    },
    EmitEvent {
        label: String,
        event_name: String,
        payload: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomWidgetSource {
    /// Loaded from `<config_dir>/widgets/<id>/widget.toml`
    Disk(PathBuf),
    /// Pushed live via `POST /widgets/register` on the local HTTP bridge
    LiveApi,
}

#[derive(Debug, Clone)]
pub struct CustomWidgetDef {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub accent_rgb: [u8; 3],
    pub status_badge: Option<String>,
    /// Optional opt-in companion script inside a disk widget folder (never auto-executed).
    pub script: Option<String>,
    pub rows: Vec<WidgetRow>,
    pub actions: Vec<WidgetAction>,
    /// Persisted interactive control values (`key -> string value`).
    pub state_values: HashMap<String, String>,
    /// Optional floating HUD / 2D canvas overlay rendered over the 3D viewport.
    pub overlay: Option<WidgetOverlay>,
    pub source: CustomWidgetSource,
    pub visible: bool,
    pub last_updated_ms: i64,
}

impl CustomWidgetDef {
    pub fn has_shell_commands(&self) -> bool {
        self.script.is_some()
            || self
                .actions
                .iter()
                .any(|a| matches!(a, WidgetAction::RunCommand { .. }))
    }

    pub fn permission_summary(&self) -> String {
        let mut perms = Vec::new();
        if let Some(ref sc) = self.script {
            perms.push(format!("opt-in script ({sc})"));
        }
        let cmd_count = self
            .actions
            .iter()
            .filter(|a| matches!(a, WidgetAction::RunCommand { .. }))
            .count();
        let url_count = self
            .actions
            .iter()
            .filter(|a| matches!(a, WidgetAction::OpenUrl { .. }))
            .count();
        let visual_count = self
            .actions
            .iter()
            .filter(|a| {
                matches!(
                    a,
                    WidgetAction::SetOverlay { .. }
                        | WidgetAction::SetBackdrop { .. }
                        | WidgetAction::Toast { .. }
                )
            })
            .count()
            + usize::from(self.overlay.is_some());
        if cmd_count > 0 {
            perms.push(format!("{cmd_count} terminal command(s) (user-clicked)"));
        }
        if url_count > 0 {
            perms.push(format!("{url_count} external URL(s)"));
        }
        if visual_count > 0 {
            perms.push("VEXPL visual/overlay hooks".to_string());
        }
        if perms.is_empty() {
            "Read-only display card (no shell commands)".to_string()
        } else {
            perms.join(" · ")
        }
    }

    /// Syncs any loaded `state_values` back into interactive `WidgetRow` controls.
    pub fn apply_state_values_to_rows(&mut self) {
        for row in &mut self.rows {
            match row {
                WidgetRow::Toggle { key, value, .. } => {
                    if let Some(v) = self.state_values.get(key) {
                        *value = v == "true" || v == "1";
                    }
                }
                WidgetRow::Slider {
                    key,
                    value,
                    min,
                    max,
                    ..
                } => {
                    if let Some(v) = self.state_values.get(key) {
                        if let Ok(f) = v.parse::<f32>() {
                            *value = f.clamp(*min, *max);
                        }
                    }
                }
                WidgetRow::Select { key, value, .. } | WidgetRow::Input { key, value, .. } => {
                    if let Some(v) = self.state_values.get(key) {
                        *value = v.clone();
                    }
                }
                WidgetRow::Color { key, rgb, .. } => {
                    if let Some(v) = self.state_values.get(key) {
                        if let Some(c) = parse_rgb_hex_or_csv(v) {
                            *rgb = c;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedQuickCommand {
    pub label: String,
    pub command: String,
    /// `None` = available globally across all workspaces; `Some(root)` = scoped to that workspace root.
    pub scope_root: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct WidgetRegistry {
    /// Installed built-in optional widgets (ordered as displayed in Right Panel)
    pub installed_optional: Vec<OptionalWidgetKind>,
    /// Hidden optional widgets (still installed, temporarily collapsed from Right Panel)
    pub hidden_optional: HashSet<OptionalWidgetKind>,
    /// Installed disk widgets + live HTTP Bridge API widgets
    pub custom_widgets: Vec<CustomWidgetDef>,
    /// User-pinned Quick-Run commands (global or per-workspace)
    pub pinned_commands: Vec<PinnedQuickCommand>,
    /// Live 3D backdrop configuration (used by Background Grid & Wallpaper Customizer)
    pub backdrop: BackdropSettings,
    /// Cached validation for currently selected wallpaper path
    pub wallpaper_validation: Option<Result<WallpaperValidation, String>>,
    /// Custom 3D voxel badges pinned by widgets/API via `POST /v1/hooks/voxel-badge`
    pub voxel_badges: Vec<CustomVoxelBadge>,
}

impl WidgetRegistry {
    pub fn load_all(config_dir: &Path) -> Self {
        let mut reg = Self::default();
        reg.backdrop = BackdropSettings::load(config_dir);
        if let Some(ref wp) = reg.backdrop.wallpaper_path {
            reg.wallpaper_validation = Some(validate_wallpaper_image(wp));
        }

        // Load installed library state
        let lib_file = widgets_root_dir(config_dir).join(LIBRARY_STATE_FILE);
        let mut hidden_custom_ids: HashSet<String> = HashSet::new();
        if let Ok(raw) = fs::read_to_string(&lib_file) {
            for line in raw.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let Some((k, v)) = t.split_once('=') else {
                    continue;
                };
                match k.trim() {
                    "installed_optional" => {
                        for tok in v.split(',') {
                            if let Some(kind) = OptionalWidgetKind::from_id(tok) {
                                if !reg.installed_optional.contains(&kind) {
                                    reg.installed_optional.push(kind);
                                }
                            }
                        }
                    }
                    "hidden_optional" => {
                        for tok in v.split(',') {
                            if let Some(kind) = OptionalWidgetKind::from_id(tok) {
                                reg.hidden_optional.insert(kind);
                            }
                        }
                    }
                    "hidden_custom" => {
                        for tok in v.split(',') {
                            let id = tok.trim();
                            if !id.is_empty() {
                                hidden_custom_ids.insert(id.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        reg.reload_disk_widgets(config_dir);
        reg.pinned_commands = load_pinned_quick_commands(config_dir);
        for w in &mut reg.custom_widgets {
            if hidden_custom_ids.contains(&w.id) {
                w.visible = false;
            }
        }
        reg
    }

    pub fn add_pinned_command(
        &mut self,
        label: String,
        command: String,
        scope_root: Option<PathBuf>,
        config_dir: &Path,
    ) {
        let lbl = label.trim().replace('\t', " ");
        let cmd = command.trim().replace('\t', " ");
        if cmd.is_empty() {
            return;
        }
        let final_lbl = if lbl.is_empty() {
            cmd.chars().take(24).collect()
        } else {
            lbl
        };
        self.pinned_commands.push(PinnedQuickCommand {
            label: final_lbl,
            command: cmd,
            scope_root,
        });
        let _ = save_pinned_quick_commands(config_dir, &self.pinned_commands);
    }

    pub fn remove_pinned_command(&mut self, index: usize, config_dir: &Path) {
        if index < self.pinned_commands.len() {
            self.pinned_commands.remove(index);
            let _ = save_pinned_quick_commands(config_dir, &self.pinned_commands);
        }
    }

    pub fn save_library_state(&self, config_dir: &Path) -> Result<(), String> {
        let dir = widgets_root_dir(config_dir);
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create widgets dir: {e}"))?;
        let installed: Vec<&str> = self.installed_optional.iter().map(|k| k.id()).collect();
        let hidden_opt: Vec<&str> = self.hidden_optional.iter().map(|k| k.id()).collect();
        let hidden_cust: Vec<&str> = self
            .custom_widgets
            .iter()
            .filter(|w| !w.visible)
            .map(|w| w.id.as_str())
            .collect();
        let out = format!(
            "# VEXPL Installed Widget Library State\ninstalled_optional = {}\nhidden_optional = {}\nhidden_custom = {}\n",
            installed.join(","),
            hidden_opt.join(","),
            hidden_cust.join(","),
        );
        let path = dir.join(LIBRARY_STATE_FILE);
        let prev_path = dir.join(LIBRARY_STATE_PREV_FILE);
        if let Ok(existing) = fs::read_to_string(&path) {
            if existing != out {
                let _ = fs::write(&prev_path, &existing);
            }
        }
        fs::write(&path, out)
            .map_err(|e| format!("Could not save widget library state: {e}"))
    }

    pub fn reload_disk_widgets(&mut self, config_dir: &Path) {
        let prev_visibility: HashMap<String, bool> = self
            .custom_widgets
            .iter()
            .map(|w| (w.id.clone(), w.visible))
            .collect();
        // Keep LiveApi widgets, replace Disk widgets fresh from disk
        self.custom_widgets
            .retain(|w| matches!(w.source, CustomWidgetSource::LiveApi));

        let root = widgets_root_dir(config_dir);
        if let Ok(rd) = fs::read_dir(&root) {
            let mut dirs: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for folder in dirs {
                let manifest_path = folder.join("widget.toml");
                if !manifest_path.is_file() {
                    continue;
                }
                if let Ok(raw) = fs::read_to_string(&manifest_path) {
                    if let Ok(mut def) = parse_widget_manifest(&raw, &folder) {
                        if let Some(&vis) = prev_visibility.get(&def.id) {
                            def.visible = vis;
                        }
                        def.state_values = load_widget_state_values(config_dir, &def.id);
                        def.apply_state_values_to_rows();
                        self.custom_widgets.retain(|w| w.id != def.id);
                        self.custom_widgets.push(def);
                    }
                }
            }
        }
    }

    pub fn is_optional_installed(&self, kind: OptionalWidgetKind) -> bool {
        self.installed_optional.contains(&kind)
    }

    pub fn is_optional_visible(&self, kind: OptionalWidgetKind) -> bool {
        self.is_optional_installed(kind) && !self.hidden_optional.contains(&kind)
    }

    pub fn install_optional(&mut self, kind: OptionalWidgetKind, config_dir: &Path) {
        if !self.installed_optional.contains(&kind) {
            self.installed_optional.push(kind);
        }
        self.hidden_optional.remove(&kind);
        let _ = self.save_library_state(config_dir);
    }

    pub fn uninstall_optional(&mut self, kind: OptionalWidgetKind, config_dir: &Path) {
        self.installed_optional.retain(|&k| k != kind);
        self.hidden_optional.remove(&kind);
        if kind == OptionalWidgetKind::BackdropCustomizer {
            self.backdrop.reset_to_default();
            self.wallpaper_validation = None;
            let _ = self.backdrop.save(config_dir);
        }
        let _ = self.save_library_state(config_dir);
    }

    pub fn upsert_live_widget(&mut self, mut def: CustomWidgetDef, config_dir: &Path) {
        if let Some(existing) = self.custom_widgets.iter_mut().find(|w| w.id == def.id) {
            let vis = existing.visible;
            let saved_state = existing.state_values.clone();
            let prev_custom_pos = existing.overlay.as_ref().and_then(|o| o.custom_pos);
            *existing = def;
            existing.visible = vis;
            for (k, v) in saved_state {
                existing.state_values.entry(k).or_insert(v);
            }
            existing.apply_state_values_to_rows();
            if let (Some(ref mut ov), Some(pos)) = (&mut existing.overlay, prev_custom_pos) {
                ov.custom_pos = Some(pos);
            }
        } else {
            let disk_state = load_widget_state_values(config_dir, &def.id);
            for (k, v) in disk_state {
                def.state_values.entry(k).or_insert(v);
            }
            def.apply_state_values_to_rows();
            self.custom_widgets.push(def);
        }
    }

    pub fn update_live_widget_state(
        &mut self,
        id: &str,
        status_badge: Option<String>,
        rows: Option<Vec<WidgetRow>>,
        actions: Option<Vec<WidgetAction>>,
        overlay: Option<Option<WidgetOverlay>>,
    ) -> bool {
        if let Some(w) = self.custom_widgets.iter_mut().find(|w| w.id == id) {
            if let Some(badge) = status_badge {
                w.status_badge = if badge.is_empty() { None } else { Some(badge) };
            }
            if let Some(r) = rows {
                w.rows = r;
                w.apply_state_values_to_rows();
            }
            if let Some(a) = actions {
                w.actions = a;
            }
            if let Some(ov_opt) = overlay {
                let prev_pos = w.overlay.as_ref().and_then(|o| o.custom_pos);
                w.overlay = ov_opt.map(|mut o| {
                    if o.custom_pos.is_none() {
                        o.custom_pos = prev_pos;
                    }
                    o
                });
            }
            w.last_updated_ms = now_ms();
            true
        } else {
            false
        }
    }

    pub fn set_widget_control_value(
        &mut self,
        widget_id: &str,
        key: &str,
        value: String,
        config_dir: &Path,
    ) {
        if let Some(w) = self.custom_widgets.iter_mut().find(|w| w.id == widget_id) {
            w.state_values.insert(key.to_string(), value);
            let _ = save_widget_state_values(config_dir, widget_id, &w.state_values);
        }
    }

    pub fn upsert_voxel_badge(&mut self, badge: CustomVoxelBadge) {
        if let Some(existing) = self.voxel_badges.iter_mut().find(|b| b.id == badge.id) {
            *existing = badge;
        } else {
            self.voxel_badges.push(badge);
        }
    }

    pub fn remove_voxel_badge(&mut self, id: &str) {
        self.voxel_badges.retain(|b| b.id != id);
    }

    pub fn apply_backdrop_patch(&mut self, patch: &BackdropHookPatch, config_dir: &Path) {
        if let Some(mode) = patch.mode {
            self.backdrop.mode = mode;
        }
        if let Some(vis) = patch.grid_visible {
            self.backdrop.grid_visible = vis;
        }
        if let Some(c) = patch.grid_color {
            self.backdrop.grid_color = c;
        }
        if let Some(op) = patch.grid_opacity {
            self.backdrop.grid_opacity = op.clamp(0.02, 1.0);
        }
        if let Some(sp) = patch.grid_spacing {
            self.backdrop.grid_spacing = sp.clamp(0.8, 4.0);
        }
        if let Some(th) = patch.grid_thickness {
            self.backdrop.grid_thickness = th.clamp(0.008, 0.055);
        }
        if let Some(bg) = patch.bg_color {
            self.backdrop.bg_color = bg;
        }
        if let Some(ref wp) = patch.wallpaper_path {
            let trimmed = wp.trim();
            if trimmed.is_empty() {
                self.backdrop.wallpaper_path = None;
                self.wallpaper_validation = None;
            } else {
                let pb = PathBuf::from(trimmed);
                let validation = validate_wallpaper_image(&pb);
                let safe = !is_unsafe_wallpaper_path(&pb);
                self.wallpaper_validation = Some(validation);
                if safe {
                    self.backdrop.wallpaper_path = Some(pb);
                }
            }
        }
        if let Some(fit) = patch.wallpaper_fit {
            self.backdrop.wallpaper_fit = fit;
        }
        if let Some(dim) = patch.wallpaper_dim {
            self.backdrop.wallpaper_dim = dim.clamp(0.0, 0.85);
        }
        if let Some(go) = patch.wallpaper_grid_overlay {
            self.backdrop.wallpaper_grid_overlay = go;
        }
        if let Some(pl) = patch.wallpaper_parallax {
            self.backdrop.wallpaper_parallax = pl;
        }
        self.backdrop.bump();
        let _ = self.backdrop.save(config_dir);
    }

    pub fn remove_custom_widget(&mut self, id: &str, config_dir: &Path) -> Result<(), String> {
        let mut disk_dir: Option<PathBuf> = None;
        if let Some(pos) = self.custom_widgets.iter().position(|w| w.id == id) {
            if let CustomWidgetSource::Disk(ref p) = self.custom_widgets[pos].source {
                disk_dir = Some(p.clone());
            }
            self.custom_widgets.remove(pos);
        }
        if let Some(dir) = disk_dir {
            if dir.exists() && dir.starts_with(widgets_root_dir(config_dir)) {
                fs::remove_dir_all(&dir)
                    .map_err(|e| format!("Could not remove widget folder: {e}"))?;
            }
        }
        let _ = self.save_library_state(config_dir);
        Ok(())
    }

    pub fn total_installed_count(&self) -> usize {
        self.installed_optional.len() + self.custom_widgets.len()
    }
}

pub fn widgets_root_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(WIDGETS_SUBDIR)
}

pub fn load_widget_state_values(config_dir: &Path, widget_id: &str) -> HashMap<String, String> {
    let id = sanitize_widget_id(widget_id);
    let path = widgets_root_dir(config_dir).join(&id).join("state.conf");
    let mut map = HashMap::new();
    let Ok(raw) = fs::read_to_string(&path) else {
        return map;
    };
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let k = k.trim();
            if !k.is_empty() {
                map.insert(k.to_string(), unquote_toml_val(v));
            }
        }
    }
    map
}

pub fn save_widget_state_values(
    config_dir: &Path,
    widget_id: &str,
    values: &HashMap<String, String>,
) -> Result<(), String> {
    let id = sanitize_widget_id(widget_id);
    let dir = widgets_root_dir(config_dir).join(&id);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create widget state dir: {e}"))?;
    let mut keys: Vec<&String> = values.keys().collect();
    keys.sort();
    let mut out = String::from("# VEXPL Persisted Custom Widget Control State\n");
    for k in keys {
        if let Some(v) = values.get(k) {
            let esc = v
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\r', "\\r")
                .replace('\n', "\\n");
            out.push_str(&format!("{k} = \"{esc}\"\n"));
        }
    }
    fs::write(dir.join("state.conf"), out)
        .map_err(|e| format!("Could not save widget state.conf: {e}"))
}

pub fn has_widget_prev_snapshot(config_dir: &Path) -> bool {
    let dir = widgets_root_dir(config_dir);
    dir.join(BACKDROP_CONFIG_PREV_FILE).is_file()
        || dir.join(LIBRARY_STATE_PREV_FILE).is_file()
        || dir.join(QUICK_SCRIPTS_PREV_FILE).is_file()
}

fn swap_prev_file(cur_path: &Path, prev_path: &Path) -> bool {
    let Ok(prev_text) = fs::read_to_string(prev_path) else {
        return false;
    };
    let cur_text = fs::read_to_string(cur_path).ok();
    if fs::write(cur_path, &prev_text).is_err() {
        return false;
    }
    if let Some(ct) = cur_text {
        if ct != prev_text {
            let _ = fs::write(prev_path, ct);
        }
    }
    true
}

/// Reverts single-slot `.prev` snapshots for `backdrop.conf`, `installed-library.conf`, and `quick-scripts.conf`.
pub fn revert_widgets_to_last_good(config_dir: &Path) -> bool {
    let dir = widgets_root_dir(config_dir);
    let a = swap_prev_file(&dir.join(BACKDROP_CONFIG_FILE), &dir.join(BACKDROP_CONFIG_PREV_FILE));
    let b = swap_prev_file(&dir.join(LIBRARY_STATE_FILE), &dir.join(LIBRARY_STATE_PREV_FILE));
    let c = swap_prev_file(&dir.join(QUICK_SCRIPTS_FILE), &dir.join(QUICK_SCRIPTS_PREV_FILE));
    a || b || c
}

pub fn load_pinned_quick_commands(config_dir: &Path) -> Vec<PinnedQuickCommand> {
    let path = widgets_root_dir(config_dir).join(QUICK_SCRIPTS_FILE);
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.splitn(3, '\t').collect();
        if parts.len() < 3 {
            continue;
        }
        let scope = parts[0].trim();
        let label = parts[1].trim();
        let command = parts[2].trim();
        if command.is_empty() {
            continue;
        }
        let scope_root = if scope.is_empty() || scope == "*" {
            None
        } else {
            Some(PathBuf::from(scope))
        };
        out.push(PinnedQuickCommand {
            label: if label.is_empty() {
                command.chars().take(24).collect()
            } else {
                label.to_string()
            },
            command: command.to_string(),
            scope_root,
        });
    }
    out
}

pub fn save_pinned_quick_commands(
    config_dir: &Path,
    cmds: &[PinnedQuickCommand],
) -> Result<(), String> {
    let dir = widgets_root_dir(config_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create widgets dir: {e}"))?;
    let mut out = String::from("# VEXPL User-Pinned Quick-Run Commands (scope<TAB>label<TAB>command)\n");
    for c in cmds {
        let scope = c
            .scope_root
            .as_ref()
            .map(|p| p.to_string_lossy().replace('\t', " "))
            .unwrap_or_else(|| "*".to_string());
        let lbl = c.label.replace(['\t', '\r', '\n'], " ");
        let cmd = c.command.replace(['\t', '\r', '\n'], " ");
        out.push_str(&format!("{scope}\t{lbl}\t{cmd}\n"));
    }
    let path = dir.join(QUICK_SCRIPTS_FILE);
    let prev_path = dir.join(QUICK_SCRIPTS_PREV_FILE);
    if let Ok(existing) = fs::read_to_string(&path) {
        if existing != out {
            let _ = fs::write(&prev_path, &existing);
        }
    }
    fs::write(&path, out).map_err(|e| format!("Could not save quick-scripts.conf: {e}"))
}

pub fn sanitize_widget_id(raw: &str) -> String {
    let id: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = id.trim_matches(|c| c == '-' || c == '_');
    if trimmed.is_empty() {
        "custom-widget".to_string()
    } else {
        trimmed.chars().take(48).collect()
    }
}

pub fn format_rgb_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub fn parse_rgb_hex_or_csv(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_matches('"').trim_matches('\'');
    if let Some(hex) = t.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some([r, g, b]);
        }
    }
    let parts: Vec<&str> = t.split(',').collect();
    if parts.len() == 3 {
        let r = parts[0].trim().parse::<u8>().ok()?;
        let g = parts[1].trim().parse::<u8>().ok()?;
        let b = parts[2].trim().parse::<u8>().ok()?;
        return Some([r, g, b]);
    }
    None
}

fn unquote_toml_val(v: &str) -> String {
    let t = v.trim();
    if t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2 {
        return t[1..t.len() - 1].to_string();
    }
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        let mut out = String::with_capacity(t.len() - 2);
        let mut chars = t[1..t.len() - 1].chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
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
    } else {
        t.to_string()
    }
}

fn escape_toml_str(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

fn parse_canvas_shapes_toml(raw: &str) -> Vec<CanvasShape> {
    let mut shapes = Vec::new();
    let inner = raw.trim().trim_matches(|c| c == '[' || c == ']');
    for item in inner.split(';') {
        let tok = item.trim().trim_matches(',').trim().trim_matches('"').trim_matches('\'');
        if tok.is_empty() {
            continue;
        }
        let Some((kind, rest)) = tok.split_once(':') else {
            continue;
        };
        let parts: Vec<&str> = rest.split(',').map(|p| p.trim()).collect();
        match kind.trim().to_ascii_lowercase().as_str() {
            "rect" if parts.len() >= 4 => {
                let x = parts[0].parse::<f32>().unwrap_or(0.0);
                let y = parts[1].parse::<f32>().unwrap_or(0.0);
                let w = parts[2].parse::<f32>().unwrap_or(0.1);
                let h = parts[3].parse::<f32>().unwrap_or(0.1);
                let color_rgb = parts
                    .get(4)
                    .and_then(|c| parse_rgb_hex_or_csv(c))
                    .unwrap_or([56, 189, 248]);
                let alpha = parts
                    .get(5)
                    .and_then(|a| a.parse::<f32>().ok())
                    .map(|a| if a <= 1.0 { (a * 255.0).round() as u8 } else { a.clamp(0.0, 255.0) as u8 })
                    .unwrap_or(210);
                shapes.push(CanvasShape::Rect {
                    x,
                    y,
                    w,
                    h,
                    color_rgb,
                    alpha,
                    filled: true,
                });
            }
            "line" if parts.len() >= 4 => {
                let x1 = parts[0].parse::<f32>().unwrap_or(0.0);
                let y1 = parts[1].parse::<f32>().unwrap_or(0.0);
                let x2 = parts[2].parse::<f32>().unwrap_or(1.0);
                let y2 = parts[3].parse::<f32>().unwrap_or(1.0);
                let color_rgb = parts
                    .get(4)
                    .and_then(|c| parse_rgb_hex_or_csv(c))
                    .unwrap_or([56, 189, 248]);
                let width = parts.get(5).and_then(|w| w.parse::<f32>().ok()).unwrap_or(1.5).clamp(0.5, 6.0);
                shapes.push(CanvasShape::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    color_rgb,
                    width,
                });
            }
            "circle" if parts.len() >= 3 => {
                let x = parts[0].parse::<f32>().unwrap_or(0.5);
                let y = parts[1].parse::<f32>().unwrap_or(0.5);
                let r = parts[2].parse::<f32>().unwrap_or(0.1);
                let color_rgb = parts
                    .get(3)
                    .and_then(|c| parse_rgb_hex_or_csv(c))
                    .unwrap_or([56, 189, 248]);
                let alpha = parts
                    .get(4)
                    .and_then(|a| a.parse::<f32>().ok())
                    .map(|a| if a <= 1.0 { (a * 255.0).round() as u8 } else { a.clamp(0.0, 255.0) as u8 })
                    .unwrap_or(210);
                shapes.push(CanvasShape::Circle {
                    x,
                    y,
                    r,
                    color_rgb,
                    alpha,
                    filled: true,
                });
            }
            "text" if parts.len() >= 3 => {
                let x = parts[0].parse::<f32>().unwrap_or(0.05);
                let y = parts[1].parse::<f32>().unwrap_or(0.1);
                let (color_rgb, text) = if parts.len() >= 4 {
                    (
                        parse_rgb_hex_or_csv(parts[2]).unwrap_or([226, 232, 240]),
                        parts[3..].join(","),
                    )
                } else {
                    ([226, 232, 240], parts[2].to_string())
                };
                if !text.is_empty() {
                    shapes.push(CanvasShape::Text {
                        x,
                        y,
                        text,
                        color_rgb,
                        size: 10.0,
                    });
                }
            }
            _ => {}
        }
    }
    shapes
}

/// Pure-Rust parser for VEXPL's portable `widget.toml` manifest format (v1 & v2).
pub fn parse_widget_manifest(raw: &str, folder: &Path) -> Result<CustomWidgetDef, String> {
    #[derive(PartialEq, Eq)]
    enum Section {
        Root,
        Widget,
        Row,
        Action,
        Overlay,
        OverlayRow,
    }
    let mut section = Section::Root;
    let mut id = folder
        .file_name()
        .and_then(|s| s.to_str())
        .map(sanitize_widget_id)
        .unwrap_or_else(|| "custom-widget".to_string());
    let mut name = String::new();
    let mut version = "0.1.0".to_string();
    let mut author = "Community".to_string();
    let mut description = String::new();
    let mut accent_rgb = [56u8, 189, 248];
    let mut status_badge: Option<String> = None;
    let mut script: Option<String> = None;

    let mut rows: Vec<WidgetRow> = Vec::new();
    let mut actions: Vec<WidgetAction> = Vec::new();
    let mut overlay: Option<WidgetOverlay> = None;
    let mut cur_map: HashMap<String, String> = HashMap::new();

    let parse_row_map = |map: &HashMap<String, String>| -> Option<WidgetRow> {
        let kind = map
            .get("kind")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_else(|| "kv".to_string());
        let color_rgb = map.get("color").and_then(|c| parse_rgb_hex_or_csv(c));
        match kind.as_str() {
            "progress" | "bar" => {
                let label = map.get("label").cloned().unwrap_or_default();
                let percent = map
                    .get("percent")
                    .and_then(|p| p.parse::<f32>().ok())
                    .unwrap_or(0.0)
                    .clamp(0.0, 100.0);
                let detail = map.get("detail").cloned().unwrap_or_default();
                Some(WidgetRow::Progress {
                    label,
                    percent,
                    detail,
                    color_rgb,
                })
            }
            "text" | "note" => {
                let text = map
                    .get("text")
                    .or_else(|| map.get("value"))
                    .cloned()
                    .unwrap_or_default();
                let muted = map
                    .get("muted")
                    .map(|m| m == "true" || m == "1")
                    .unwrap_or(false);
                if text.is_empty() {
                    None
                } else {
                    Some(WidgetRow::Text { text, muted })
                }
            }
            "sparkline" | "chart" => {
                let label = map.get("label").cloned().unwrap_or_default();
                let detail = map.get("detail").cloned().unwrap_or_default();
                let values: Vec<f32> = map
                    .get("values")
                    .map(|v| {
                        v.trim_matches(|c| c == '[' || c == ']')
                            .split(',')
                            .filter_map(|tok| tok.trim().parse::<f32>().ok())
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WidgetRow::Sparkline {
                    label,
                    values,
                    color_rgb,
                    detail,
                })
            }
            "badges" | "pills" => {
                let label = map.get("label").cloned().unwrap_or_default();
                let default_rgb = color_rgb.unwrap_or([56, 189, 248]);
                let items: Vec<(String, [u8; 3])> = map
                    .get("items")
                    .map(|v| {
                        v.trim_matches(|c| c == '[' || c == ']')
                            .split(',')
                            .filter_map(|tok| {
                                let clean = tok.trim().trim_matches('"').trim_matches('\'');
                                if clean.is_empty() {
                                    return None;
                                }
                                if let Some((txt, col)) = clean.split_once('|') {
                                    Some((
                                        txt.trim().to_string(),
                                        parse_rgb_hex_or_csv(col).unwrap_or(default_rgb),
                                    ))
                                } else {
                                    Some((clean.to_string(), default_rgb))
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(WidgetRow::Badges { label, items })
            }
            "toggle" | "checkbox" | "switch" => {
                let key = map
                    .get("key")
                    .or_else(|| map.get("label"))
                    .map(|s| sanitize_widget_id(s))
                    .unwrap_or_else(|| "toggle".to_string());
                let label = map.get("label").cloned().unwrap_or_else(|| key.clone());
                let value = map
                    .get("value")
                    .map(|v| v == "true" || v == "1")
                    .unwrap_or(false);
                Some(WidgetRow::Toggle { key, label, value })
            }
            "slider" | "range" => {
                let key = map
                    .get("key")
                    .or_else(|| map.get("label"))
                    .map(|s| sanitize_widget_id(s))
                    .unwrap_or_else(|| "slider".to_string());
                let label = map.get("label").cloned().unwrap_or_else(|| key.clone());
                let min = map.get("min").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
                let max = map
                    .get("max")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(100.0)
                    .max(min + 0.01);
                let step = map
                    .get("step")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(1.0)
                    .max(0.01);
                let value = map
                    .get("value")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(min)
                    .clamp(min, max);
                let unit = map.get("unit").cloned().unwrap_or_default();
                Some(WidgetRow::Slider {
                    key,
                    label,
                    value,
                    min,
                    max,
                    step,
                    unit,
                })
            }
            "select" | "dropdown" => {
                let key = map
                    .get("key")
                    .or_else(|| map.get("label"))
                    .map(|s| sanitize_widget_id(s))
                    .unwrap_or_else(|| "select".to_string());
                let label = map.get("label").cloned().unwrap_or_else(|| key.clone());
                let options: Vec<String> = map
                    .get("options")
                    .map(|v| {
                        v.trim_matches(|c| c == '[' || c == ']')
                            .split(',')
                            .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let value = map
                    .get("value")
                    .cloned()
                    .filter(|s| !s.is_empty())
                    .or_else(|| options.first().cloned())
                    .unwrap_or_default();
                Some(WidgetRow::Select {
                    key,
                    label,
                    value,
                    options,
                })
            }
            "input" | "text_input" => {
                let key = map
                    .get("key")
                    .or_else(|| map.get("label"))
                    .map(|s| sanitize_widget_id(s))
                    .unwrap_or_else(|| "input".to_string());
                let label = map.get("label").cloned().unwrap_or_else(|| key.clone());
                let value = map.get("value").cloned().unwrap_or_default();
                let placeholder = map.get("placeholder").cloned().unwrap_or_default();
                Some(WidgetRow::Input {
                    key,
                    label,
                    value,
                    placeholder,
                })
            }
            "canvas" | "draw" | "graphic" => {
                let width = map
                    .get("width")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(200.0)
                    .clamp(48.0, 480.0);
                let height = map
                    .get("height")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(72.0)
                    .clamp(24.0, 240.0);
                let bg_rgb = map
                    .get("bg")
                    .or_else(|| map.get("bg_color"))
                    .and_then(|c| parse_rgb_hex_or_csv(c))
                    .unwrap_or([8, 13, 24]);
                let shapes = map
                    .get("shapes")
                    .map(|s| parse_canvas_shapes_toml(s))
                    .unwrap_or_default();
                Some(WidgetRow::Canvas {
                    width,
                    height,
                    bg_rgb,
                    shapes,
                })
            }
            "color" | "rgb" => {
                let key = map
                    .get("key")
                    .or_else(|| map.get("label"))
                    .map(|s| sanitize_widget_id(s))
                    .unwrap_or_else(|| "color".to_string());
                let label = map.get("label").cloned().unwrap_or_else(|| key.clone());
                let rgb = map
                    .get("value")
                    .or_else(|| map.get("color"))
                    .and_then(|c| parse_rgb_hex_or_csv(c))
                    .unwrap_or([56, 189, 248]);
                Some(WidgetRow::Color { key, label, rgb })
            }
            _ => {
                let label = map.get("label").cloned().unwrap_or_default();
                let value = map.get("value").cloned().unwrap_or_default();
                if label.is_empty() && value.is_empty() {
                    None
                } else {
                    Some(WidgetRow::KeyValue {
                        label,
                        value,
                        color_rgb,
                    })
                }
            }
        }
    };

    let flush_item = |sec: &Section,
                      map: &mut HashMap<String, String>,
                      rows: &mut Vec<WidgetRow>,
                      actions: &mut Vec<WidgetAction>,
                      overlay: &mut Option<WidgetOverlay>| {
        if map.is_empty() {
            return;
        }
        match sec {
            Section::Row => {
                if let Some(r) = parse_row_map(map) {
                    rows.push(r);
                }
            }
            Section::OverlayRow => {
                if let Some(r) = parse_row_map(map) {
                    let ov = overlay.get_or_insert_with(|| WidgetOverlay {
                        title: "Widget Overlay".to_string(),
                        anchor: WidgetOverlayAnchor::TopRight,
                        movable: true,
                        custom_pos: None,
                        width: 240.0,
                        rows: Vec::new(),
                        visible: true,
                    });
                    ov.rows.push(r);
                }
            }
            Section::Overlay => {
                let title = map
                    .get("title")
                    .cloned()
                    .unwrap_or_else(|| "Widget Overlay".to_string());
                let anchor = map
                    .get("anchor")
                    .map(|s| WidgetOverlayAnchor::from_str(s))
                    .unwrap_or(WidgetOverlayAnchor::TopRight);
                let movable = map
                    .get("movable")
                    .map(|v| v != "false" && v != "0")
                    .unwrap_or(true);
                let width = map
                    .get("width")
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(240.0)
                    .clamp(140.0, 520.0);
                let visible = map
                    .get("visible")
                    .map(|v| v != "false" && v != "0")
                    .unwrap_or(true);
                let prev_rows = overlay.take().map(|o| o.rows).unwrap_or_default();
                *overlay = Some(WidgetOverlay {
                    title,
                    anchor,
                    movable,
                    custom_pos: None,
                    width,
                    rows: prev_rows,
                    visible,
                });
            }
            Section::Action => {
                let kind = map
                    .get("kind")
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_else(|| "command".to_string());
                let label = map
                    .get("label")
                    .cloned()
                    .unwrap_or_else(|| "Run".to_string());
                match kind.as_str() {
                    "focus" | "focus_path" => {
                        if let Some(path) = map.get("path").cloned() {
                            actions.push(WidgetAction::FocusPath { label, path });
                        }
                    }
                    "url" | "open_url" => {
                        if let Some(url) = map.get("url").cloned() {
                            actions.push(WidgetAction::OpenUrl { label, url });
                        }
                    }
                    "copy" | "copy_text" => {
                        if let Some(text) = map.get("text").cloned() {
                            actions.push(WidgetAction::CopyText { label, text });
                        }
                    }
                    "view" | "overlay" | "set_overlay" | "set_view" => {
                        let mode = map
                            .get("mode")
                            .or_else(|| map.get("value"))
                            .cloned()
                            .unwrap_or_else(|| "standard".to_string());
                        actions.push(WidgetAction::SetOverlay { label, mode });
                    }
                    "backdrop" | "set_backdrop" => {
                        let patch = BackdropHookPatch {
                            mode: map.get("mode").map(|m| BackdropMode::from_str(m)),
                            grid_visible: map.get("grid_visible").map(|v| v == "true" || v == "1"),
                            grid_color: map.get("grid_color").and_then(|c| parse_rgb_hex_or_csv(c)),
                            grid_opacity: map.get("grid_opacity").and_then(|s| s.parse::<f32>().ok()),
                            grid_spacing: map.get("grid_spacing").and_then(|s| s.parse::<f32>().ok()),
                            grid_thickness: map
                                .get("grid_thickness")
                                .and_then(|s| s.parse::<f32>().ok()),
                            bg_color: map.get("bg_color").and_then(|c| parse_rgb_hex_or_csv(c)),
                            wallpaper_path: map.get("wallpaper_path").cloned(),
                            wallpaper_fit: map
                                .get("wallpaper_fit")
                                .map(|f| WallpaperFit::from_str(f)),
                            wallpaper_dim: map
                                .get("wallpaper_dim")
                                .and_then(|s| s.parse::<f32>().ok()),
                            wallpaper_grid_overlay: map
                                .get("wallpaper_grid_overlay")
                                .map(|v| v == "true" || v == "1"),
                            wallpaper_parallax: map
                                .get("wallpaper_parallax")
                                .map(|v| v == "true" || v == "1"),
                        };
                        actions.push(WidgetAction::SetBackdrop { label, patch });
                    }
                    "toast" | "notify" => {
                        let message = map
                            .get("message")
                            .or_else(|| map.get("text"))
                            .cloned()
                            .unwrap_or_else(|| label.clone());
                        let is_alert = map
                            .get("is_alert")
                            .or_else(|| map.get("alert"))
                            .map(|v| v == "true" || v == "1")
                            .unwrap_or(false);
                        actions.push(WidgetAction::Toast {
                            label,
                            message,
                            is_alert,
                        });
                    }
                    "emit" | "event" | "callback" => {
                        let event_name = map
                            .get("event")
                            .or_else(|| map.get("event_name"))
                            .cloned()
                            .unwrap_or_else(|| sanitize_widget_id(&label));
                        let payload = map.get("payload").cloned().unwrap_or_default();
                        actions.push(WidgetAction::EmitEvent {
                            label,
                            event_name,
                            payload,
                        });
                    }
                    _ => {
                        if let Some(command) = map
                            .get("command")
                            .or_else(|| map.get("cmd"))
                            .cloned()
                        {
                            actions.push(WidgetAction::RunCommand { label, command });
                        }
                    }
                }
            }
            _ => {}
        }
        map.clear();
    };

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t == "[widget]" {
            flush_item(&section, &mut cur_map, &mut rows, &mut actions, &mut overlay);
            section = Section::Widget;
            continue;
        }
        if t == "[[row]]" {
            flush_item(&section, &mut cur_map, &mut rows, &mut actions, &mut overlay);
            section = Section::Row;
            continue;
        }
        if t == "[[action]]" {
            flush_item(&section, &mut cur_map, &mut rows, &mut actions, &mut overlay);
            section = Section::Action;
            continue;
        }
        if t == "[overlay]" {
            flush_item(&section, &mut cur_map, &mut rows, &mut actions, &mut overlay);
            section = Section::Overlay;
            continue;
        }
        if t == "[[overlay.row]]" {
            flush_item(&section, &mut cur_map, &mut rows, &mut actions, &mut overlay);
            section = Section::OverlayRow;
            continue;
        }
        let Some((k, v)) = t.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = unquote_toml_val(v);
        match section {
            Section::Root | Section::Widget => match key.as_str() {
                "id" => {
                    if !val.is_empty() {
                        id = sanitize_widget_id(&val);
                    }
                }
                "name" => name = val,
                "version" => version = val,
                "author" => author = val,
                "description" => description = val,
                "accent" | "accent_rgb" => {
                    if let Some(rgb) = parse_rgb_hex_or_csv(&val) {
                        accent_rgb = rgb;
                    }
                }
                "status_badge" | "badge" => {
                    status_badge = if val.is_empty() { None } else { Some(val) };
                }
                "script" => {
                    script = if val.is_empty() { None } else { Some(val) };
                }
                _ => {}
            },
            Section::Row | Section::Action | Section::Overlay | Section::OverlayRow => {
                cur_map.insert(key, val);
            }
        }
    }
    flush_item(&section, &mut cur_map, &mut rows, &mut actions, &mut overlay);

    if name.trim().is_empty() {
        name = id.clone();
    }

    Ok(CustomWidgetDef {
        id,
        name,
        version,
        author,
        description,
        accent_rgb,
        status_badge,
        script,
        rows,
        actions,
        state_values: HashMap::new(),
        overlay,
        source: CustomWidgetSource::Disk(folder.to_path_buf()),
        visible: true,
        last_updated_ms: now_ms(),
    })
}

#[derive(Debug, Clone)]
pub struct WidgetTemplateContext<'a> {
    pub root: &'a Path,
    pub folder: &'a Path,
    pub folder_name: &'a str,
    pub branch: &'a str,
    pub git_dirty: usize,
    pub view: &'a str,
    pub agents: usize,
    pub alerts: u64,
    pub total_files: u64,
    pub total_size: &'a str,
}

/// Expands VEXPL context variables (`{root}`, `{folder}`, `{name}`) inside custom widget strings.
pub fn expand_widget_vars(template: &str, root: &Path, folder: &Path, folder_name: &str) -> String {
    template
        .replace("{root}", &root.to_string_lossy())
        .replace("{folder}", &folder.to_string_lossy())
        .replace("{name}", folder_name)
}

/// Full Widget API v2 variable expansion including Git, 3D VIEW, agents, alerts, totals, and `{state.<key>}`.
pub fn expand_widget_vars_full(
    template: &str,
    ctx: &WidgetTemplateContext<'_>,
    state_values: &HashMap<String, String>,
) -> String {
    let mut out = template
        .replace("{root}", &ctx.root.to_string_lossy())
        .replace("{folder}", &ctx.folder.to_string_lossy())
        .replace("{name}", ctx.folder_name)
        .replace("{branch}", ctx.branch)
        .replace("{git_dirty}", &ctx.git_dirty.to_string())
        .replace("{view}", ctx.view)
        .replace("{agents}", &ctx.agents.to_string())
        .replace("{alerts}", &ctx.alerts.to_string())
        .replace("{total_files}", &ctx.total_files.to_string())
        .replace("{total_size}", ctx.total_size);
    for (k, v) in state_values {
        let token = format!("{{state.{k}}}");
        if out.contains(&token) {
            out = out.replace(&token, v);
        }
    }
    out
}

/// Generates a styled starter custom widget template in `<config_dir>/widgets/<id>/` so users
/// and community authors can customize or connect live data immediately.
pub fn create_custom_widget_template(
    config_dir: &Path,
    raw_name: &str,
    author: &str,
    accent_rgb: [u8; 3],
    bridge_port: u16,
) -> Result<(CustomWidgetDef, PathBuf), String> {
    let display_name = if raw_name.trim().is_empty() {
        "My Custom Widget"
    } else {
        raw_name.trim()
    };
    let clean_author = if author.trim().is_empty() {
        "Community"
    } else {
        author.trim()
    };
    let id = sanitize_widget_id(display_name);
    let dest = widgets_root_dir(config_dir).join(&id);
    fs::create_dir_all(&dest).map_err(|e| format!("Could not create widget folder: {e}"))?;

    let accent_hex = format_rgb_hex(accent_rgb);
    let toml_name = escape_toml_str(display_name);
    let toml_author = escape_toml_str(clean_author);
    let manifest = format!(
        r##"# VEXPL Custom Widget Manifest (Widget API v2)
# Template vars: {{root}}, {{folder}}, {{name}}, {{branch}}, {{git_dirty}}, {{view}}, {{agents}}, {{alerts}}, {{total_files}}, {{total_size}}, {{state.<key>}}
# Edit this file and click "Reload Widgets" in Widget Library to apply changes live.

[widget]
id = "{id}"
name = "{toml_name}"
version = "0.2.0"
author = "{toml_author}"
description = "Starter Widget API v2 card with live VEXPL context, interactive controls, sparkline, and companion script."
accent = "{accent_hex}"
status_badge = "API v2"
script = "vexpl_widget.py"

[[row]]
kind = "kv"
label = "Focused Voxel"
value = "{{name}} ({{view}})"
color = "{accent_hex}"

[[row]]
kind = "kv"
label = "Git & Agents"
value = "{{branch}} ({{git_dirty}} dirty) · {{agents}} agent(s)"
color = "#7fe3b5"

[[row]]
kind = "sparkline"
label = "Activity Pulse"
values = [12, 24, 18, 45, 32, 68, 52, 84, 61, 90]
detail = "{{total_files}} files ({{total_size}})"
color = "{accent_hex}"

[[row]]
kind = "toggle"
key = "auto_highlight"
label = "Highlight Active Voxel Badge"
value = true

[[row]]
kind = "slider"
key = "refresh_secs"
label = "Poll Interval"
value = 2
min = 1
max = 15
step = 1
unit = "s"

[[row]]
kind = "select"
key = "preset_view"
label = "Quick View"
value = "git"
options = ["standard", "git", "size", "heat"]

[[action]]
kind = "view"
label = "Apply View"
mode = "{{state.preset_view}}"

[[action]]
kind = "toast"
label = "Ping VEXPL"
message = "Hello from {toml_name} in {{name}}!"

[[action]]
kind = "command"
label = "Git Status"
command = "git status -sb"

[[action]]
kind = "copy"
label = "Copy Path"
text = "{{folder}}"
"##
    );

    let manifest_path = dest.join("widget.toml");
    fs::write(&manifest_path, &manifest)
        .map_err(|e| format!("Could not write widget.toml: {e}"))?;

    let py_companion = format!(
        r##"#!/usr/bin/env python3
"""VEXPL Widget API v2 Live Companion Script ({id})
Demonstrates: GET /v1/context, GET /v1/events, GET /widgets/{id}/state,
POST /widgets/{id}/state (with sparkline + canvas), and POST /v1/hooks/voxel-badge.
"""
import json, os, time, urllib.request

BASE = os.environ.get("VEXPL_BRIDGE_URL", "http://127.0.0.1:{bridge_port}")
WID = os.environ.get("VEXPL_WIDGET_ID", "{id}")

def api(method, path, payload=None):
    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    req = urllib.request.Request(
        f"{{BASE}}{{path}}",
        data=data,
        method=method,
        headers={{"Content-Type": "application/json"}} if data else {{}},
    )
    with urllib.request.urlopen(req, timeout=3) as resp:
        return json.loads(resp.read().decode("utf-8"))

seq = 0
history = [10, 15, 20, 12, 28, 35, 24, 40]
print(f"[{{WID}}] Connected to VEXPL Widget API v2 at {{BASE}}")

while True:
    try:
        ctx = api("GET", "/v1/context")
        ev = api("GET", f"/v1/events?since={{seq}}")
        seq = ev.get("seq", seq)
        st = api("GET", f"/widgets/{{WID}}/state")
        vals = st.get("state", {{}})
        interval = max(1.0, float(vals.get("refresh_secs", "2")))

        git = ctx.get("git", {{}})
        ws = ctx.get("workspace", {{}})
        dirty = int(git.get("dirty_count", 0))
        history = (history + [min(100, 15 + dirty * 8 + len(ev.get("events", [])) * 12)])[-16:]

        api("POST", f"/widgets/{{WID}}/state", {{
            "status_badge": f"LIVE ({{dirty}})",
            "rows": [
                {{"kind": "kv", "label": "Focused", "value": ws.get("active_name", "?"), "color": "#38bdf8"}},
                {{"kind": "kv", "label": "Branch", "value": f"{{git.get('branch', '-')}} ({{dirty}} dirty)", "color": "#fbbf24" if dirty else "#7fe3b5"}},
                {{"kind": "sparkline", "label": "Live Pulse", "values": history, "detail": f"seq {{seq}}", "color": "#7fe3b5"}},
            ],
        }})

        if vals.get("auto_highlight", "true") == "true" and ws.get("active_folder"):
            api("POST", "/v1/hooks/voxel-badge", {{
                "id": f"{{WID}}-badge",
                "path": ws["active_folder"],
                "label": f"{{WID}}: {{dirty}} dirty",
                "color": "#7fe3b5",
                "ttl_secs": interval + 2.0,
            }})
        time.sleep(interval)
    except KeyboardInterrupt:
        break
    except Exception as exc:
        print(f"[{{WID}}] Waiting for VEXPL: {{exc}}")
        time.sleep(2.0)
"##
    );
    let _ = fs::write(dest.join("vexpl_widget.py"), py_companion);

    let readme = format!(
        "# {display_name}\n\n\
        A portable VEXPL Custom Widget (`id = \"{id}\"`).\n\n\
        ## Files\n\
        - `widget.toml` — Declarative card layout (rows, progress meters, and button actions).\n\
        - `push-live-example.ps1` / `push-live-example.sh` — Example scripts that push live metrics into this card via VEXPL's local HTTP Widget API.\n\n\
        ## Template Variables\n\
        - `{{root}}` — Active workspace root path\n\
        - `{{folder}}` — Currently focused 3D voxel path\n\
        - `{{name}}` — Currently focused 3D voxel name\n\n\
        ## Sharing\n\
        Zip this folder (keeping `widget.toml` at the top level) and share it! Any VEXPL user can install it from **View → Widget Library → Create & Import**.\n"
    );
    let _ = fs::write(dest.join("README.md"), readme);

    let ps_example = format!(
        "# Push live data into this VEXPL custom widget card\n\
        $body = '{{\"status_badge\":\"LIVE\",\"rows\":[{{\"kind\":\"kv\",\"label\":\"Status\",\"value\":\"Connected\",\"color\":\"#7fe3b5\"}},{{\"kind\":\"progress\",\"label\":\"Build Health\",\"percent\":92,\"detail\":\"92%\"}}]}}'\n\
        Invoke-RestMethod -Method Post -Uri 'http://127.0.0.1:{bridge_port}/widgets/{id}/state' -ContentType 'application/json' -Body $body\n"
    );
    let _ = fs::write(dest.join("push-live-example.ps1"), ps_example);

    let sh_example = format!(
        "#!/usr/bin/env sh\n\
        # Push live data into this VEXPL custom widget card\n\
        curl -s -X POST http://127.0.0.1:{bridge_port}/widgets/{id}/state \\\n\
          -H 'Content-Type: application/json' \\\n\
          -d '{{\"status_badge\":\"LIVE\",\"rows\":[{{\"kind\":\"kv\",\"label\":\"Status\",\"value\":\"Connected\",\"color\":\"#7fe3b5\"}},{{\"kind\":\"progress\",\"label\":\"Build Health\",\"percent\":92,\"detail\":\"92%\"}}]}}'\n"
    );
    let _ = fs::write(dest.join("push-live-example.sh"), sh_example);

    let def = parse_widget_manifest(&manifest, &dest)?;
    Ok((def, manifest_path))
}

struct TempDirGuard(Option<PathBuf>);
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.0 {
            let _ = fs::remove_dir_all(p);
        }
    }
}

fn validate_zip_entries_safe(zip_path: &Path) -> Result<(), String> {
    let Some(entries) = read_zip_entries(zip_path) else {
        return Err("Archive is not a valid ZIP / .vexplwidget file.".to_string());
    };
    if entries.is_empty() {
        return Err("Archive is empty.".to_string());
    }
    for entry in &entries {
        let p = entry.path.replace('\\', "/");
        if p.is_empty()
            || p.starts_with('/')
            || p.contains('\0')
            || p.split('/').any(|seg| seg == "..")
            || (p.len() >= 2 && p.as_bytes()[1] == b':')
        {
            return Err(format!(
                "Blocked unsafe archive entry path (path traversal detected): {}",
                entry.path
            ));
        }
    }
    Ok(())
}

/// Imports a community widget from a folder (containing `widget.toml`) or a `.zip`/`.vexplwidget`
/// archive into `<config_dir>/widgets/<id>/`.
pub fn import_widget_from_path(src: &Path, config_dir: &Path) -> Result<CustomWidgetDef, String> {
    if !src.exists() {
        return Err(format!("Path does not exist: {}", src.display()));
    }

    let mut _temp_guard = TempDirGuard(None);
    let source_folder = if src.is_dir() {
        src.to_path_buf()
    } else {
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "zip" && ext != "vexplwidget" {
            return Err("Select a widget folder containing widget.toml, or a .zip / .vexplwidget archive.".to_string());
        }
        // Pre-validate every ZIP entry to block Zip-Slip path traversal before extraction
        validate_zip_entries_safe(src)?;
        let stage = std::env::temp_dir().join(format!(
            "vexpl_widget_import_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let _ = fs::remove_dir_all(&stage);
        fs::create_dir_all(&stage).map_err(|e| format!("Could not create temp dir: {e}"))?;
        _temp_guard.0 = Some(stage.clone());
        extract_zip_archive(src, &stage)?;
        find_widget_root_in_dir(&stage)
            .ok_or_else(|| "Archive does not contain a widget.toml manifest.".to_string())?
    };

    let manifest_file = source_folder.join("widget.toml");
    if !manifest_file.is_file() {
        return Err(format!(
            "No widget.toml found in {}",
            source_folder.display()
        ));
    }

    let raw = fs::read_to_string(&manifest_file)
        .map_err(|e| format!("Could not read widget.toml: {e}"))?;
    let parsed = parse_widget_manifest(&raw, &source_folder)?;
    let dest = widgets_root_dir(config_dir).join(&parsed.id);

    // Guard against importing an already-installed widget folder directly onto itself
    let same_or_nested = match (fs::canonicalize(&source_folder), fs::canonicalize(&dest)) {
        (Ok(s_can), Ok(d_can)) => s_can == d_can || d_can.starts_with(&s_can),
        _ => source_folder == dest,
    };
    if !same_or_nested {
        if dest.exists() {
            let _ = fs::remove_dir_all(&dest);
        }
        copy_dir_recursive(&source_folder, &dest)?;
    }

    let installed_raw = fs::read_to_string(dest.join("widget.toml"))
        .map_err(|e| format!("Could not read installed widget.toml: {e}"))?;
    parse_widget_manifest(&installed_raw, &dest)
}

fn find_widget_root_in_dir(dir: &Path) -> Option<PathBuf> {
    if dir.join("widget.toml").is_file() {
        return Some(dir.to_path_buf());
    }
    let rd = fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("widget.toml").is_file() {
            return Some(p);
        }
    }
    None
}

fn extract_zip_archive(zip_path: &Path, dest: &Path) -> Result<(), String> {
    if extract_stored_zip_if_uncompressed(zip_path, dest)? {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ps_zip = zip_path.to_string_lossy().replace('\'', "''");
        let ps_dst = dest.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.IO.Compression.FileSystem; [System.IO.Compression.ZipFile]::ExtractToDirectory('{ps_zip}', '{ps_dst}')"
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to extract archive: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err("Could not extract widget archive.".to_string())
        }
    }
    #[cfg(not(windows))]
    {
        let status = Command::new("unzip")
            .args(["-o", "-q"])
            .arg(zip_path)
            .arg("-d")
            .arg(dest)
            .status();
        if let Ok(s) = status {
            if s.success() {
                return Ok(());
            }
        }
        let status = Command::new("python3")
            .args(["-m", "zipfile", "-e"])
            .arg(zip_path)
            .arg(dest)
            .status()
            .map_err(|e| format!("Could not extract zip (install unzip or python3): {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err("Could not extract widget archive.".to_string())
        }
    }
}

/// Spawns a non-blocking native OS file picker (for wallpaper images or `.zip`/`.vexplwidget` files).
pub fn spawn_file_picker_async(
    title: &str,
    filter_desc: &str,
    extensions: &[&str],
    initial_dir: Option<PathBuf>,
    tx: Sender<PathBuf>,
) {
    let title = title.to_string();
    let filter_desc = filter_desc.to_string();
    let exts: Vec<String> = extensions.iter().map(|s| s.to_string()).collect();
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let pattern = exts
                .iter()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(";");
            let init_line = initial_dir
                .as_ref()
                .filter(|p| p.exists())
                .map(|p| {
                    format!(
                        "$dlg.InitialDirectory = '{}';",
                        p.to_string_lossy().replace('\'', "''")
                    )
                })
                .unwrap_or_default();
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                $dlg = New-Object System.Windows.Forms.OpenFileDialog; \
                $dlg.Title = '{}'; \
                $dlg.Filter = '{} ({})|{}|All files (*.*)|*.*'; \
                {init_line} \
                if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Out.Write($dlg.FileName) }}",
                title.replace('\'', "''"),
                filter_desc.replace('\'', "''"),
                pattern,
                pattern,
            );
            if let Ok(out) = Command::new("powershell")
                .args(["-NoProfile", "-STA", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
            {
                let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !picked.is_empty() {
                    let _ = tx.send(PathBuf::from(picked));
                }
            }
        }
        #[cfg(not(windows))]
        {
            let pattern = exts
                .iter()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(" ");
            let mut cmd = Command::new("zenity");
            cmd.args([
                "--file-selection",
                &format!("--title={title}"),
                &format!("--file-filter={filter_desc} | {pattern}"),
            ]);
            if let Some(dir) = initial_dir.as_ref().filter(|p| p.exists()) {
                cmd.arg(format!("--filename={}/", dir.to_string_lossy()));
            }
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !picked.is_empty() {
                        let _ = tx.send(PathBuf::from(picked));
                        return;
                    }
                }
            }
            let kfilter = format!("{pattern}|{filter_desc}");
            let start = initial_dir
                .as_ref()
                .filter(|p| p.exists())
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| ".".to_string());
            if let Ok(out) = Command::new("kdialog")
                .args(["--getopenfilename", &start, &kfilter, "--title", &title])
                .output()
            {
                if out.status.success() {
                    let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !picked.is_empty() {
                        let _ = tx.send(PathBuf::from(picked));
                    }
                }
            }
        }
    });
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archives::create_zip_from_files;

    #[test]
    fn backdrop_settings_persistence_and_wallpaper_ratio_validation() {
        let dir = std::env::temp_dir().join(format!("vexpl_widgets_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. Backdrop settings roundtrip
        let mut bs = BackdropSettings::default();
        bs.mode = BackdropMode::Wallpaper;
        bs.grid_color = [127, 227, 181];
        bs.grid_opacity = 0.45;
        bs.grid_spacing = 2.4;
        bs.grid_thickness = 0.032;
        bs.bg_color = [12, 18, 30];
        bs.wallpaper_fit = WallpaperFit::Contain;
        bs.wallpaper_dim = 0.55;
        bs.wallpaper_grid_overlay = true;
        bs.wallpaper_parallax = false;
        bs.save(&dir).expect("save backdrop");

        let loaded = BackdropSettings::load(&dir);
        assert_eq!(loaded.mode, BackdropMode::Wallpaper);
        assert_eq!(loaded.grid_color, [127, 227, 181]);
        assert!((loaded.grid_opacity - 0.45).abs() < 0.01);
        assert!((loaded.grid_spacing - 2.4).abs() < 0.01);
        assert_eq!(loaded.bg_color, [12, 18, 30]);
        assert_eq!(loaded.wallpaper_fit, WallpaperFit::Contain);
        assert!(loaded.wallpaper_grid_overlay);
        assert!(!loaded.wallpaper_parallax);

        // 1b. Single-slot `.prev` rollback restores prior backdrop mode
        let mut bs2 = loaded.clone();
        bs2.mode = BackdropMode::Solid;
        bs2.bg_color = [255, 0, 0];
        bs2.save(&dir).expect("save second backdrop");
        assert!(has_widget_prev_snapshot(&dir));
        assert!(revert_widgets_to_last_good(&dir));
        let reverted = BackdropSettings::load(&dir);
        assert_eq!(reverted.mode, BackdropMode::Wallpaper);
        assert_eq!(reverted.bg_color, [12, 18, 30]);

        // 2. Wallpaper validation (ideal 16:9 vs portrait)
        let good_png = dir.join("wide.png");
        let wide_img = image::RgbaImage::new(1280, 720);
        wide_img.save(&good_png).unwrap();
        let v_good = validate_wallpaper_image(&good_png).expect("validate good png");
        assert!(v_good.is_ideal());
        assert!(v_good.warnings.is_empty());

        let tall_png = dir.join("portrait.png");
        let tall_img = image::RgbaImage::new(600, 1000);
        tall_img.save(&tall_png).unwrap();
        let v_tall = validate_wallpaper_image(&tall_png).expect("validate portrait png");
        assert!(!v_tall.meets_aspect_ratio);
        assert!(!v_tall.meets_resolution);
        assert_eq!(v_tall.warnings.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn widget_library_defaults_empty_template_import_and_uninstall() {
        let dir = std::env::temp_dir().join(format!("vexpl_wlib_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // Optional library starts completely OFF/uninstalled by default
        let mut reg = WidgetRegistry::load_all(&dir);
        assert!(reg.installed_optional.is_empty());
        assert!(reg.custom_widgets.is_empty());

        // Install optional widget -> persists across reload -> uninstall removes it
        reg.install_optional(OptionalWidgetKind::BackdropCustomizer, &dir);
        let reg2 = WidgetRegistry::load_all(&dir);
        assert!(reg2.is_optional_installed(OptionalWidgetKind::BackdropCustomizer));
        reg.uninstall_optional(OptionalWidgetKind::BackdropCustomizer, &dir);
        let reg3 = WidgetRegistry::load_all(&dir);
        assert!(!reg3.is_optional_installed(OptionalWidgetKind::BackdropCustomizer));

        // Create starter template -> loads cleanly -> zip -> import into fresh config dir -> uninstall
        let (tpl, manifest_path) =
            create_custom_widget_template(&dir, "GPU Telemetry", "Tester", [56, 189, 248], 47821)
                .expect("create template");
        assert_eq!(tpl.id, "gpu-telemetry");
        assert!(manifest_path.is_file());
        assert!(!tpl.rows.is_empty());
        assert!(!tpl.actions.is_empty());

        let zip_path = dir.join("gpu-telemetry.vexplwidget");
        create_zip_from_files(&zip_path, &[manifest_path]).expect("zip widget");

        let dir_b = dir.join("other_user");
        fs::create_dir_all(&dir_b).unwrap();
        let imported = import_widget_from_path(&zip_path, &dir_b).expect("import zip");
        assert_eq!(imported.id, "gpu-telemetry");
        assert_eq!(imported.name, "GPU Telemetry");

        let mut reg_b = WidgetRegistry::load_all(&dir_b);
        assert_eq!(reg_b.custom_widgets.len(), 1);
        reg_b
            .remove_custom_widget("gpu-telemetry", &dir_b)
            .expect("uninstall custom widget");
        assert!(WidgetRegistry::load_all(&dir_b).custom_widgets.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
