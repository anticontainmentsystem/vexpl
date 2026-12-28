use crate::scanner::{format_bytes, format_number, ActivityKind, NodeId, ScannedTree};
use crate::textures::{FaceKind, VoxelTextureCache};
use bevy::prelude::*;
use chrono::Local;
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::{Path, PathBuf};

pub const ACTIVE_VOXEL_SIZE: f32 = 2.30;
pub const SIBLING_VOXEL_SIZE: f32 = 1.90;
pub const CHILD_VOXEL_SIZE: f32 = 1.84;
pub const PARENT_VOXEL_SIZE: f32 = 1.90;

pub const CHILD_ROW_Y: f32 = 3.55;
pub const CHILD_BUS_Y: f32 = 2.02;
pub const PARENT_FIRST_Y: f32 = -3.55;

pub const DEFAULT_CAMERA_Z: f32 = 10.6;
pub const MIN_CAMERA_Z: f32 = 5.2;
pub const MAX_CAMERA_Z: f32 = 26.0;

#[derive(Component)]
pub struct MainCamera;

#[derive(Component)]
pub struct SceneRootEntity;

#[derive(Component)]
pub struct ActiveVoxelSpinner;

#[derive(Component)]
pub struct OnboardingHeroEntity;

#[derive(Component)]
pub struct OnboardingHeroRig {
    pub base_pos: Vec3,
    pub base_yaw: f32,
}

#[derive(Component)]
pub struct OnboardingPulsePacket {
    pub branch: f32, // -1.0 = left child, +1.0 = right child
    pub phase: f32,
}

#[derive(Component)]
pub struct OnboardingHoloItem {
    pub phase: f32,
    pub speed: f32,
    pub material: Handle<StandardMaterial>,
    pub tint: LinearRgba,
}

#[derive(Component)]
pub struct OnboardingVoxelParticle {
    pub start_pos: Vec3,
    pub drift_dir: Vec2,
    pub phase: f32,
    pub speed: f32,
    pub rise_height: f32,
    pub base_size: f32,
}

#[derive(Component)]
pub struct PipeVisual {
    pub route_targets: Vec<NodeId>,
    pub base_color: Color,
    pub glass_material: Handle<StandardMaterial>,
    pub core_material: Handle<StandardMaterial>,
}

/// Inner fluid column inside a fixed-diameter 90° optical glass pipe.
/// Outer glass tube diameter NEVER changes — only this internal fluid column fills/ripples/glows!
#[derive(Component)]
pub struct PipeCoreVisual {
    pub route_targets: Vec<NodeId>,
    pub phase: f32,
    pub is_joint: bool,
}

/// Live animated liquid surface meniscus ribbon inside each voxel cube (visible in Size view).
#[derive(Component)]
pub struct VoxelLiquidMeniscus {
    pub node_id: NodeId,
    pub cube_size: f32,
    pub phase: f32,
    pub material: Handle<StandardMaterial>,
}

#[derive(Component)]
pub struct VoxelEdgeVisual {
    pub node_id: NodeId,
    pub base_color: Color,
    pub material: Handle<StandardMaterial>,
}

#[derive(Component)]
pub struct VoxelCubeBody {
    pub node_id: NodeId,
    pub base_pos: Vec3,
    pub base_size: f32,
    pub is_active: bool,
}

#[derive(Component)]
pub struct VoxelFaceVisual {
    pub node_id: NodeId,
    pub face_kind: FaceKind,
    pub is_active: bool,
    pub material: Handle<StandardMaterial>,
}

#[derive(Component)]
pub struct LivePipeFlowOrb {
    pub waypoints: Vec<Vec2>,
    pub seg_lengths: Vec<f32>,
    pub total_len: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub scale_mult: f32,
}

#[derive(Debug, Clone)]
pub struct PendingPipePulse {
    pub waypoints: Vec<Vec2>,
    pub rgb: [u8; 3],
    pub delay: f32,
    pub scale_mult: f32,
    pub glow_mult: f32,
}

#[derive(Debug, Clone)]
pub struct ActivityLogEntry {
    pub time_str: String,
    pub source: String,
    pub label: String,
    pub kind: ActivityKind,
    pub node_id: Option<NodeId>,
}

#[derive(Debug, Clone, Default)]
pub struct TelemetryCounters {
    pub created: u64,
    pub modified: u64,
    pub removed: u64,
    pub reads: u64,
    pub searches: u64,
    pub perms: u64,
    pub alerts: u64,
}

#[derive(Debug, Clone)]
pub struct TelemetryEntry {
    pub time_str: String,
    pub actor: String,
    pub callsign: String,
    pub actor_rgb: [u8; 3],
    pub kind: ActivityKind,
    pub file_label: String,
    pub full_path: PathBuf,
    pub node_id: Option<NodeId>,
    pub detail: String,
    pub is_agent: bool,
    pub is_alert: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveVoxelCallout {
    pub node_id: NodeId,
    pub node_name: String,
    pub actor: String,
    pub callsign: String,
    pub rgb: [u8; 3],
    pub action_label: String,
    pub file_label: String,
    pub is_alert: bool,
    pub remaining_secs: f32,
}

#[derive(Debug, Clone)]
pub struct OutOfRootActivity {
    pub callsign: String,
    pub actor: String,
    pub rgb: [u8; 3],
    pub action_label: String,
    pub file_label: String,
    pub folder_path: PathBuf,
    pub remaining_secs: f32,
}

#[derive(Debug, Clone)]
pub struct AgentFileActivity {
    pub path: PathBuf,
    pub file_name: String,
    pub actor: String,
    pub callsign: String,
    pub rgb: [u8; 3],
    pub action_label: String,
    pub kind: ActivityKind,
    pub is_agent: bool,
    pub time_str: String,
}

#[derive(Debug, Clone)]
pub struct ProjectedVoxelCallout {
    pub node_id: NodeId,
    pub node_name: String,
    pub callsign: String,
    pub actor: String,
    pub rgb: [u8; 3],
    pub action_label: String,
    pub file_label: String,
    pub is_alert: bool,
    pub on_screen: bool,
    pub screen_pos: Vec2,
    pub alpha: f32,
}

/// Deterministic high-contrast multi-agent identity color + neutral 3-letter callsign.
/// Every major agentic IDE, CLI harness, framework, and local runtime gets its own
/// authentic brand color & 3-letter callsign — with automatic deterministic fallback
/// for any future or custom agent.
pub fn agent_identity_color_and_callsign(source: &str) -> ([u8; 3], String, bool) {
    let raw = source.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("disk") {
        return ([148, 163, 184], "DSK".to_string(), false);
    }
    // Extract base agent name before ` (` or `: `
    let base = raw
        .split(" (")
        .next()
        .unwrap_or(raw)
        .split(": ")
        .next()
        .unwrap_or(raw)
        .trim();
    let lower = base.to_ascii_lowercase();

    // Agentic IDEs & Editors
    if lower.contains("antigravity") || lower == "agy" {
        return ([192, 132, 252], "AGY".to_string(), true); // Electric Violet
    }
    if lower.contains("cursor") {
        return ([125, 211, 252], "CSR".to_string(), true); // Ice Sky
    }
    if lower.contains("windsurf") || lower.contains("codeium") {
        return ([45, 212, 191], "WND".to_string(), true); // Teal
    }
    if lower.contains("cline") {
        return ([56, 189, 248], "CLN".to_string(), true); // Sky Cyan
    }
    if lower.contains("roo") {
        return ([244, 114, 182], "ROO".to_string(), true); // Hot Pink
    }
    if lower.contains("copilot") {
        return ([96, 165, 250], "COP".to_string(), true); // GitHub Blue
    }
    if lower.contains("zed") {
        return ([59, 130, 246], "ZED".to_string(), true); // Cobalt Blue
    }

    // CLI Agent Harnesses & Desktop Clients
    if lower.contains("claude") {
        return ([245, 158, 11], "CLD".to_string(), true); // Anthropic Terracotta / Amber
    }
    if lower.contains("codex") {
        return ([52, 211, 153], "CDX".to_string(), true); // Luminous Mint
    }
    if lower.contains("chatgpt") || lower.contains("openai") {
        return ([16, 185, 129], "GPT".to_string(), true); // OpenAI Emerald
    }
    if lower.contains("gemini") {
        return ([66, 133, 244], "GEM".to_string(), true); // Gemini Spark Blue
    }
    if lower.contains("opencode") {
        return ([251, 113, 133], "OPC".to_string(), true); // Rose
    }
    if lower.contains("goose") {
        return ([251, 191, 36], "GSE".to_string(), true); // Golden Amber
    }
    if lower.contains("openclaw") {
        return ([249, 115, 22], "OCW".to_string(), true); // Claw Orange
    }
    if lower.contains("aider") {
        return ([163, 230, 53], "AID".to_string(), true); // Vivid Lime
    }
    if lower.contains("freehand") {
        return ([255, 138, 42], "FRH".to_string(), true); // Freehand Amber Orange
    }
    if lower.contains("hermes") {
        return ([139, 92, 246], "HRM".to_string(), true); // Nous Hermes Royal Violet
    }
    if lower.contains("pi roam") || lower.contains("pi-roam") {
        return ([34, 211, 238], "PRM".to_string(), true); // Pi Roam Cyan-Mint
    }
    if lower.contains("pi durable") || lower.contains("pi-durable") {
        return ([16, 185, 129], "PDR".to_string(), true); // Pi Durable Emerald
    }
    if lower == "pi"
        || lower.contains("pi cli")
        || lower.contains("pi-cli")
        || lower.contains("pi-coding-agent")
    {
        return ([245, 158, 11], "PI".to_string(), true); // Pi CLI Warm Amber
    }

    // Local Model Runtimes & Multi-Agent Frameworks
    if lower.contains("ollama") {
        return ([226, 232, 240], "OLM".to_string(), true); // Crisp Silver
    }
    if lower.contains("lm studio") || lower.contains("lmstudio") {
        return ([129, 140, 248], "LMS".to_string(), true); // Indigo
    }
    if lower.contains("langchain") || lower.contains("langgraph") {
        return ([20, 184, 166], "LCH".to_string(), true); // Deep Teal
    }
    if lower.contains("crewai") {
        return ([248, 113, 113], "CRW".to_string(), true); // Coral Red
    }
    if lower.contains("autogen") {
        return ([34, 211, 238], "AGN".to_string(), true); // Bright Cyan
    }
    if lower.contains("n8n") {
        return ([239, 68, 68], "N8N".to_string(), true); // Workflow Red
    }

    // Generic deterministic hash palette + 3-letter callsign for any future harness
    const PALETTE: [[u8; 3]; 8] = [
        [192, 132, 252],
        [56, 189, 248],
        [52, 211, 153],
        [251, 191, 36],
        [251, 113, 133],
        [163, 230, 53],
        [249, 115, 22],
        [129, 140, 248],
    ];
    let mut h: usize = 5381;
    for b in lower.as_bytes() {
        h = h.wrapping_mul(33).wrapping_add(*b as usize);
    }
    let words: Vec<&str> = base.split_whitespace().collect();
    let callsign = if words.len() >= 3 {
        let c1 = words[0].chars().next().unwrap_or('A');
        let c2 = words[1].chars().next().unwrap_or('G');
        let c3 = words[2].chars().next().unwrap_or('T');
        format!(
            "{}{}{}",
            c1.to_ascii_uppercase(),
            c2.to_ascii_uppercase(),
            c3.to_ascii_uppercase()
        )
    } else if words.len() == 2 {
        let mut w0 = words[0].chars().filter(|c| c.is_ascii_alphanumeric());
        let c1 = w0.next().unwrap_or('A');
        let c2 = w0.next().unwrap_or('G');
        let c3 = words[1]
            .chars()
            .find(|c| c.is_ascii_alphanumeric())
            .unwrap_or('T');
        format!(
            "{}{}{}",
            c1.to_ascii_uppercase(),
            c2.to_ascii_uppercase(),
            c3.to_ascii_uppercase()
        )
    } else {
        let cs: String = base
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(3)
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if cs.is_empty() { "AGT".to_string() } else { cs }
    };
    (PALETTE[h % PALETTE.len()], callsign, true)
}

#[derive(Debug, Clone)]
pub struct HitTarget {
    pub kind: HitKind,
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
}

#[derive(Debug, Clone)]
pub enum HitKind {
    ActiveVoxel,
    Pipe {
        target_id: NodeId,
        waypoints: Vec<Vec2>,
        direction_label: String,
    },
    NeighborVoxel {
        target_id: NodeId,
        waypoints: Vec<Vec2>,
        direction_label: String,
    },
    AboveRootParent {
        parent_path: PathBuf,
        label: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportContextTarget {
    ActiveVoxel(NodeId),
    NeighborVoxel(NodeId),
    Background,
}

#[derive(Debug, Clone)]
pub struct ViewportContextMenuState {
    pub screen_pos: Vec2,
    pub target: ViewportContextTarget,
}

#[derive(Debug, Clone)]
pub struct HoverInfo {
    pub title: String,
    pub meta: String,
    pub hint: String,
    pub screen_pos: Vec2,
}

#[derive(Debug, Clone)]
pub struct PipeTravelAnim {
    pub target_id: NodeId,
    pub waypoints: Vec<Vec2>,
    pub seg_lengths: Vec<f32>,
    pub total_length: f32,
    pub start_pan: Vec2,
    pub elapsed: f32,
    pub duration: f32,
}

impl PipeTravelAnim {
    pub fn new(target_id: NodeId, raw_waypoints: Vec<Vec2>, start_pan: Vec2) -> Self {
        // Collapse zero-length duplicate points
        let mut waypoints: Vec<Vec2> = Vec::with_capacity(raw_waypoints.len());
        for pt in raw_waypoints {
            if waypoints.last().map_or(true, |last| last.distance(pt) > 0.01) {
                waypoints.push(pt);
            }
        }
        let mut seg_lengths = Vec::new();
        let mut total_length = 0.0f32;
        for w in waypoints.windows(2) {
            let len = w[0].distance(w[1]);
            seg_lengths.push(len);
            total_length += len;
        }
        // Smooth, brisk constant-feeling travel time scaled gently by pipe length
        let duration = (0.34 + total_length * 0.048).clamp(0.38, 1.05);
        Self {
            target_id,
            waypoints,
            seg_lengths,
            total_length: total_length.max(0.001),
            start_pan,
            elapsed: 0.0,
            duration,
        }
    }

    pub fn new_fast_hop(target_id: NodeId, raw_waypoints: Vec<Vec2>, start_pan: Vec2) -> Self {
        let mut anim = Self::new(target_id, raw_waypoints, start_pan);
        anim.duration = (0.20 + anim.total_length * 0.028).clamp(0.22, 0.42);
        anim
    }

    pub fn sample_xy(&self, t01: f32) -> Vec2 {
        if self.waypoints.is_empty() {
            return Vec2::ZERO;
        }
        if self.waypoints.len() == 1 {
            return self.waypoints[0];
        }
        // Smooth cubic ease-in-out along total orthogonal pipe distance
        let eased = if t01 < 0.5 {
            4.0 * t01 * t01 * t01
        } else {
            1.0 - (-2.0 * t01 + 2.0).powi(3) * 0.5
        };
        let target_dist = eased * self.total_length;
        let mut accum = 0.0f32;
        for (i, &seg_len) in self.seg_lengths.iter().enumerate() {
            if accum + seg_len >= target_dist || i + 1 == self.seg_lengths.len() {
                let local_t = if seg_len > 0.0001 {
                    ((target_dist - accum) / seg_len).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                return self.waypoints[i].lerp(self.waypoints[i + 1], local_t);
            }
            accum += seg_len;
        }
        *self.waypoints.last().unwrap()
    }
}

#[derive(Debug, Clone)]
pub enum VoxelRotAnim {
    /// Clean 180° spin around Y between Front and Back
    SpinY {
        start_angle: f32,
        end_angle: f32,
        target_face: FaceKind,
        elapsed: f32,
        duration: f32,
    },
    /// Smooth quaternion slerp snap onto any of the 6 upright faces
    Snap {
        start: Quat,
        end: Quat,
        target_face: FaceKind,
        elapsed: f32,
        duration: f32,
    },
}

#[derive(Debug, Clone)]
pub struct VoxelDragState {
    pub start_cursor: Vec2,
    pub start_face: FaceKind,
    pub snapped: bool,
}

pub fn face_upright_rotation(face: FaceKind) -> Quat {
    match face {
        FaceKind::Front => Quat::IDENTITY,
        FaceKind::Back => Quat::from_rotation_y(PI),
        FaceKind::Bottom => Quat::from_rotation_x(-FRAC_PI_2),
        FaceKind::Top => Quat::from_rotation_x(FRAC_PI_2),
        FaceKind::Left => Quat::from_rotation_y(FRAC_PI_2),
        FaceKind::Right => Quat::from_rotation_y(-FRAC_PI_2),
    }
}

pub fn face_label(face: FaceKind) -> &'static str {
    match face {
        FaceKind::Front => "Front (Contents)",
        FaceKind::Back => "Back (Size & Specs)",
        FaceKind::Bottom => "Bottom (Anchor & Parent)",
        FaceKind::Top => "Top (Subtree Map)",
        FaceKind::Left => "Left (Create)",
        FaceKind::Right => "Right (Open & Edit)",
    }
}

#[derive(Clone, Copy)]
enum CardinalDir {
    Up,
    Down,
    Left,
    Right,
}

fn next_face_for_swipe(current: FaceKind, dir: CardinalDir) -> FaceKind {
    match (current, dir) {
        (FaceKind::Front, CardinalDir::Up) => FaceKind::Bottom,
        (FaceKind::Front, CardinalDir::Down) => FaceKind::Top,
        (FaceKind::Front, CardinalDir::Left) => FaceKind::Right,
        (FaceKind::Front, CardinalDir::Right) => FaceKind::Left,

        (FaceKind::Bottom, CardinalDir::Down) => FaceKind::Front,
        (FaceKind::Bottom, CardinalDir::Up) => FaceKind::Back,
        (FaceKind::Bottom, CardinalDir::Left) => FaceKind::Right,
        (FaceKind::Bottom, CardinalDir::Right) => FaceKind::Left,

        (FaceKind::Top, CardinalDir::Up) => FaceKind::Front,
        (FaceKind::Top, CardinalDir::Down) => FaceKind::Back,
        (FaceKind::Top, CardinalDir::Left) => FaceKind::Right,
        (FaceKind::Top, CardinalDir::Right) => FaceKind::Left,

        (FaceKind::Left, CardinalDir::Left) => FaceKind::Front,
        (FaceKind::Left, CardinalDir::Right) => FaceKind::Back,
        (FaceKind::Left, CardinalDir::Up) => FaceKind::Bottom,
        (FaceKind::Left, CardinalDir::Down) => FaceKind::Top,

        (FaceKind::Right, CardinalDir::Right) => FaceKind::Front,
        (FaceKind::Right, CardinalDir::Left) => FaceKind::Back,
        (FaceKind::Right, CardinalDir::Up) => FaceKind::Bottom,
        (FaceKind::Right, CardinalDir::Down) => FaceKind::Top,

        (FaceKind::Back, CardinalDir::Up) => FaceKind::Bottom,
        (FaceKind::Back, CardinalDir::Down) => FaceKind::Top,
        (FaceKind::Back, CardinalDir::Left) => FaceKind::Left,
        (FaceKind::Back, CardinalDir::Right) => FaceKind::Right,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VoxelOverlayMode {
    #[default]
    Standard,
    Git,
    Size,
    Heat,
}

impl VoxelOverlayMode {
    pub fn short_label(self) -> &'static str {
        match self {
            VoxelOverlayMode::Standard => "Std",
            VoxelOverlayMode::Git => "Git",
            VoxelOverlayMode::Size => "Size",
            VoxelOverlayMode::Heat => "Heat",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            VoxelOverlayMode::Standard => "Standard View — File Categories",
            VoxelOverlayMode::Git => "Git Change Circuit — Highlighted Dirty Folders & Lit Pipes",
            VoxelOverlayMode::Size => "Storage Volume — Liquid Tanks & Internal Pipe Fill",
            VoxelOverlayMode::Heat => "FLIR Thermal Map — File Recency & Live Activity Hotspots",
        }
    }

    pub fn accent_rgb(self) -> [u8; 3] {
        match self {
            VoxelOverlayMode::Standard => [125, 211, 252],
            VoxelOverlayMode::Git => [251, 191, 36],
            VoxelOverlayMode::Size => [56, 189, 248],
            VoxelOverlayMode::Heat => [249, 115, 22],
        }
    }
}

/// Clean aqua-cyan liquid color intensity for storage volume (NO thermal red/orange — size is volume!).
pub fn size_volume_rgb(fill_frac: f32) -> [u8; 3] {
    let f = fill_frac.clamp(0.0, 1.0);
    [
        (30.0 + f * 95.0).round() as u8,
        (115.0 + f * 112.0).round() as u8,
        (185.0 + f * 67.0).round() as u8,
    ]
}

/// True FLIR infrared thermal color ramp:
/// 0.0 (Frozen) = Deep Indigo -> 0.30 Royal Purple -> 0.55 Hot Magenta-Red -> 0.80 Blazing Orange -> 1.0 White-Hot Yellow
pub fn thermal_flir_rgb(t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let stops: &[(f32, [f32; 3])] = &[
        (0.00, [29.0, 78.0, 216.0]),   // Deep Infrared Indigo-Blue (Cold / Old)
        (0.28, [126.0, 34.0, 206.0]),  // Royal Purple (Cool / Weeks)
        (0.54, [225.0, 29.0, 72.0]),   // Hot Magenta-Crimson (Warm / Days)
        (0.80, [249.0, 115.0, 22.0]),  // Blazing Thermal Orange (Hot / Hours-Mins)
        (1.00, [254.0, 240.0, 138.0]), // Incandescent Yellow-White (White-Hot / Live)
    ];
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = ((t - t0) / (t1 - t0).max(0.0001)).clamp(0.0, 1.0);
            return [
                (c0[0] + (c1[0] - c0[0]) * f).round() as u8,
                (c0[1] + (c1[1] - c0[1]) * f).round() as u8,
                (c0[2] + (c1[2] - c0[2]) * f).round() as u8,
            ];
        }
    }
    [254, 240, 138]
}

/// Computes folder thermal score (0.0..=1.0) & human age label from real `latest_mtime_ms` + live ops/heat.
pub fn compute_folder_thermal(latest_mtime_ms: i64, live_ops: u32, live_heat: f32) -> (f32, String) {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let age_secs = ((now_ms - latest_mtime_ms).max(0) / 1000) as u64;
    let (base_temp, age_lbl) = if latest_mtime_ms <= 0 {
        (0.05_f32, "unknown".to_string())
    } else if age_secs < 120 {
        (0.92, "just now".to_string())
    } else if age_secs < 3600 {
        let m = (age_secs / 60).max(1);
        (0.82 - (m as f32 / 60.0) * 0.14, format!("{m}m ago"))
    } else if age_secs < 86_400 {
        let h = (age_secs / 3600).max(1);
        (0.66 - (h as f32 / 24.0) * 0.16, format!("{h}h ago"))
    } else if age_secs < 86_400 * 7 {
        let d = (age_secs / 86_400).max(1);
        (0.48 - (d as f32 / 7.0) * 0.18, format!("{d}d ago"))
    } else if age_secs < 86_400 * 30 {
        let d = age_secs / 86_400;
        (0.28 - ((d as f32 - 7.0) / 23.0).clamp(0.0, 1.0) * 0.14, format!("{d}d ago"))
    } else {
        let mo = (age_secs / (86_400 * 30)).max(1);
        (0.08, format!("{mo}mo ago"))
    };
    let live_boost = (live_ops as f32 * 0.12).min(0.45).max(live_heat * 0.50);
    ((base_temp + live_boost).clamp(0.0, 1.0), age_lbl)
}

#[derive(Debug, Clone)]
pub struct MinimapNode {
    pub node_id: NodeId,
    pub name: String,
    pub pos: Vec2,
    pub size: f32,
    pub rgb: [u8; 3],
    pub total_bytes: u64,
    pub total_file_count: u64,
    pub is_archive: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct MinimapPipe {
    pub start: Vec2,
    pub end: Vec2,
    pub rgb: [u8; 3],
}

#[derive(Resource)]
pub struct VoxelWorldState {
    pub tree: Option<ScannedTree>,
    pub active_id: NodeId,
    pub active_rel_path: String,
    pub direct_only: bool,
    pub include_system: bool,
    pub include_symlinks: bool,
    pub active_face: FaceKind,
    pub face_just_snapped: Option<FaceKind>,
    pub active_flipped: bool,
    pub voxel_rotation: Quat,
    pub rot_anim: Option<VoxelRotAnim>,
    pub voxel_drag: Option<VoxelDragState>,
    pub pipe_travel: Option<PipeTravelAnim>,
    pub camera_z: f32,
    pub target_camera_z: f32,
    pub camera_pan: Vec2,
    pub target_camera_pan: Vec2,
    pub view_pitch: f32,
    pub view_yaw: f32,
    pub view_dist_mult: f32,
    pub is_panning: bool,
    pub last_pan_cursor: Option<Vec2>,
    /// User-configurable mouse button for 3D viewport panning (automatically swaps 3D context menu button!).
    pub pan_mouse_button: crate::settings::PanMouseButton,
    /// Optional keyboard hold-key + Left-Drag to pan (None by default).
    pub pan_hold_key: crate::settings::PanHoldKey,
    /// Live frame flag: true when the configured PanHoldKey is held outside text inputs.
    pub pan_hold_key_down: bool,
    /// Tracks Right-Mouse press position in MiddleOrRight mode to distinguish quick click (<5px) vs pan drag.
    pub pending_rmb_press: Option<Vec2>,
    /// Open 3D viewport contextual menu (on active voxel, neighbor voxel, or empty background).
    pub viewport_context_menu: Option<ViewportContextMenuState>,
    pub viewport_aspect: f32,
    pub needs_rebuild: bool,
    pub hit_targets: Vec<HitTarget>,
    pub route_map: HashMap<NodeId, Vec<Vec2>>,
    pub minimap_nodes: Vec<MinimapNode>,
    pub minimap_pipes: Vec<MinimapPipe>,
    pub hover: Option<HoverInfo>,
    pub last_hot_update_time: Option<f64>,
    pub hot_update_count: u64,
    pub ui_wants_pointer: bool,
    pub ui_blocks_pan: bool,
    pub ui_wants_keyboard: bool,
    pub history_back: Vec<String>,
    pub history_forward: Vec<String>,
    pub status_toast: Option<(String, f64, bool)>,
    pub is_scanning: bool,
    pub first_scan_started_at: Option<f64>,
    pub deferred_first_tree: Option<ScannedTree>,
    pub onboarding_swoosh: f32,
    pub scan_recent_items: VecDeque<(String, bool)>,
    pub scan_folders_seen: u64,
    pub scan_files_seen: u64,
    pub scan_replay_cursor: usize,
    pub node_heat: HashMap<NodeId, (f32, [u8; 3])>,
    /// Per-face illumination glow when a specific voxel side panel is being used: (node_id, face_kind) -> (heat 0..1, rgb)
    pub face_heat: HashMap<(NodeId, FaceKind), (f32, [u8; 3])>,
    /// Queued live file highlights to paint directly onto the 3D voxel face texture
    pub pending_file_highlights: Vec<(NodeId, crate::textures::LiveFileHighlight)>,
    pub pending_pipe_pulses: Vec<PendingPipePulse>,
    pub activity_log: VecDeque<ActivityLogEntry>,
    pub telemetry_lines: VecDeque<TelemetryEntry>,
    pub telemetry_counters: TelemetryCounters,
    pub telemetry_paused: bool,
    pub active_callouts: Vec<ActiveVoxelCallout>,
    pub projected_callouts: Vec<ProjectedVoxelCallout>,
    pub out_of_root_events: Vec<OutOfRootActivity>,
    /// Live file events for the Inline/IDE Live Editor (strictly tracks agent-touched files + live reloads open files)
    pub recent_agent_file_events: VecDeque<AgentFileActivity>,
    /// Multi-agent active voxel positions for Pan Minimap radar: agent_key -> (node_id, callsign, rgb, remaining_secs)
    pub active_agent_nodes: HashMap<String, (NodeId, String, [u8; 3], f32)>,
    pub follow_ai_camera: bool,
    pub follow_ai_searches: bool,
    pub auto_turn_face: bool,
    /// Multi-hop pipe-riding queue for smooth Follow-AI travel up/down nested directories
    pub follow_path_queue: VecDeque<NodeId>,
    /// Queued post-arrival voxel face turn once multi-hop pipe travel finishes: (target_node_id, face)
    pub pending_arrival_face: Option<(NodeId, FaceKind)>,
    /// Queued post-rebuild arrival comet pulse when Follow-AI shifts the scene/map to a deep folder: (target_node_id, rgb, is_read_outward)
    pub pending_arrival_pulse: Option<(NodeId, [u8; 3], bool)>,
    pub last_auto_follow_secs: f64,
    pub last_search_follow_secs: f64,
    /// Timestamp of the user's most recent manual voxel/pipe click so background OS disk noise
    /// never bounces the camera back right after a manual selection!
    pub last_manual_nav_secs: f64,
    /// Active 3D spatial search highlight map: node_id -> match count in that folder
    pub search_highlighted_nodes: HashMap<NodeId, usize>,
    /// Ancestor nodes along pipes connecting root to search matches
    pub search_ancestor_nodes: std::collections::HashSet<NodeId>,
    pub search_highlight_rgb: [u8; 3],
    pub search_highlights_dirty: bool,
    /// Projected on-screen 3D search hit badges: (node_id, hit_count, screen_pos, rgb)
    pub projected_search_badges: Vec<(NodeId, usize, Vec2, [u8; 3])>,
    /// Custom 3D voxel badges pinned by Widget API v2: (node_id, badge_id, label, rgb)
    pub active_custom_voxel_badges: Vec<(NodeId, String, String, [u8; 3])>,
    /// Projected on-screen Widget API v2 voxel badges: (badge_id, label, screen_pos, rgb)
    pub projected_custom_badges: Vec<(String, String, Vec2, [u8; 3])>,
    /// Active 3D visual overlay mode (Standard / Git Dirty / Disk Size Heatmap / Live Activity Heatmap)
    pub overlay_mode: VoxelOverlayMode,
    pub overlay_dirty: bool,
    /// Per-folder aggregated Git status: node_id -> (staged_files, total_dirty_files)
    pub git_node_status: HashMap<NodeId, (usize, usize)>,
    /// Per-folder sample changed filenames for Git view cube faces
    pub git_node_files: HashMap<NodeId, Vec<String>>,
    /// Per-folder liquid fill level (0.0..=1.0, fraction of parent or root bytes) for Size volume view
    pub node_size_norm: HashMap<NodeId, f32>,
    /// Per-folder FLIR thermal temperature (0.0..=1.0) computed from latest_mtime_ms + live activity
    pub node_thermal_temp: HashMap<NodeId, f32>,
    /// Cumulative per-folder activity operations count for Thermal view
    pub node_activity_ops: HashMap<NodeId, u32>,
    /// Timer accumulator for gentle ambient pipe flow droplets in Size / Heat / Git views
    pub ambient_flow_timer: f32,
    /// Recent searches performed by AI agents (HTTP /search, /search/symbols, or search hooks)
    pub recent_agent_searches: VecDeque<crate::search::AgentSearchRecord>,
    /// Clicked Above-Root Parent stub below the root voxel -> ui.rs invokes request_set_root (with drive-root safety check!)
    pub pending_above_root_jump: Option<PathBuf>,
    pub watchdog: crate::watchdog::WatchdogEngine,
    /// True while NINETENTWO's 3D Third-Person Voxel Labyrinth occupies the 3D viewport.
    pub labyrinth_3d_active: bool,
}

impl Default for VoxelWorldState {
    fn default() -> Self {
        Self {
            tree: None,
            active_id: 0,
            active_rel_path: String::new(),
            direct_only: false,
            include_system: false,
            include_symlinks: true,
            active_face: FaceKind::Front,
            face_just_snapped: None,
            active_flipped: false,
            voxel_rotation: Quat::IDENTITY,
            rot_anim: None,
            voxel_drag: None,
            pipe_travel: None,
            camera_z: DEFAULT_CAMERA_Z,
            target_camera_z: DEFAULT_CAMERA_Z,
            camera_pan: Vec2::ZERO,
            target_camera_pan: Vec2::ZERO,
            view_pitch: 0.0,
            view_yaw: 0.0,
            view_dist_mult: 1.0,
            is_panning: false,
            last_pan_cursor: None,
            pan_mouse_button: crate::settings::PanMouseButton::Middle,
            pan_hold_key: crate::settings::PanHoldKey::None,
            pan_hold_key_down: false,
            pending_rmb_press: None,
            viewport_context_menu: None,
            viewport_aspect: 16.0 / 9.0,
            needs_rebuild: false,
            hit_targets: Vec::new(),
            route_map: HashMap::new(),
            minimap_nodes: Vec::new(),
            minimap_pipes: Vec::new(),
            hover: None,
            last_hot_update_time: None,
            hot_update_count: 0,
            ui_wants_pointer: false,
            ui_blocks_pan: false,
            ui_wants_keyboard: false,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            status_toast: None,
            is_scanning: true,
            first_scan_started_at: None,
            deferred_first_tree: None,
            onboarding_swoosh: 0.0,
            scan_recent_items: VecDeque::new(),
            scan_folders_seen: 0,
            scan_files_seen: 0,
            scan_replay_cursor: 0,
            node_heat: HashMap::new(),
            face_heat: HashMap::new(),
            pending_file_highlights: Vec::new(),
            pending_pipe_pulses: Vec::new(),
            activity_log: VecDeque::new(),
            telemetry_lines: VecDeque::new(),
            telemetry_counters: TelemetryCounters::default(),
            telemetry_paused: false,
            active_callouts: Vec::new(),
            projected_callouts: Vec::new(),
            out_of_root_events: Vec::new(),
            recent_agent_file_events: VecDeque::new(),
            active_agent_nodes: HashMap::new(),
            follow_ai_camera: true,
            follow_ai_searches: false,
            auto_turn_face: true,
            follow_path_queue: VecDeque::new(),
            pending_arrival_face: None,
            pending_arrival_pulse: None,
            last_auto_follow_secs: 0.0,
            last_search_follow_secs: 0.0,
            last_manual_nav_secs: 0.0,
            search_highlighted_nodes: HashMap::new(),
            search_ancestor_nodes: std::collections::HashSet::new(),
            search_highlight_rgb: [34, 211, 238],
            search_highlights_dirty: false,
            projected_search_badges: Vec::new(),
            active_custom_voxel_badges: Vec::new(),
            projected_custom_badges: Vec::new(),
            overlay_mode: VoxelOverlayMode::Standard,
            overlay_dirty: false,
            git_node_status: HashMap::new(),
            git_node_files: HashMap::new(),
            node_size_norm: HashMap::new(),
            node_thermal_temp: HashMap::new(),
            node_activity_ops: HashMap::new(),
            ambient_flow_timer: 0.0,
            recent_agent_searches: VecDeque::new(),
            pending_above_root_jump: None,
            watchdog: crate::watchdog::WatchdogEngine::default(),
            labyrinth_3d_active: false,
        }
    }
}

impl VoxelWorldState {
    pub fn apply_search_highlights(&mut self, folder_counts: HashMap<NodeId, usize>, rgb: [u8; 3]) {
        self.search_highlighted_nodes = folder_counts;
        self.search_ancestor_nodes.clear();
        self.search_highlight_rgb = rgb;
        if let Some(ref tree) = self.tree {
            for &nid in self.search_highlighted_nodes.keys() {
                if nid < tree.nodes.len() {
                    for anc in tree.ancestors(nid) {
                        self.search_ancestor_nodes.insert(anc);
                    }
                }
            }
        }
        self.search_highlights_dirty = true;
    }

    pub fn clear_search_highlights(&mut self) {
        if !self.search_highlighted_nodes.is_empty() || !self.search_ancestor_nodes.is_empty() {
            self.search_highlighted_nodes.clear();
            self.search_ancestor_nodes.clear();
            self.search_highlights_dirty = true;
            self.overlay_dirty = true;
        }
    }

    pub fn set_overlay_mode(&mut self, mode: VoxelOverlayMode) {
        if self.overlay_mode != mode {
            self.overlay_mode = mode;
            self.overlay_dirty = true;
            if matches!(mode, VoxelOverlayMode::Size | VoxelOverlayMode::Heat) {
                self.recompute_size_heatmap();
            }
        }
    }

    pub fn recompute_size_heatmap(&mut self) {
        self.node_size_norm.clear();
        self.node_thermal_temp.clear();
        let Some(ref tree) = self.tree else {
            return;
        };
        let root_bytes = tree.nodes.first().map(|n| n.total_bytes).unwrap_or(1).max(1) as f64;
        // Find min/max mtime across workspace so Heat view ALWAYS shows rich Cold -> Warm -> Hot contrast!
        let mut min_mt = i64::MAX;
        let mut max_mt = i64::MIN;
        for n in &tree.nodes {
            if n.latest_mtime_ms > 0 {
                min_mt = min_mt.min(n.latest_mtime_ms);
                max_mt = max_mt.max(n.latest_mtime_ms);
            }
        }
        let mt_span = (max_mt - min_mt).max(1) as f64;

        for n in &tree.nodes {
            // Liquid fill fraction: share of parent folder's bytes (or 0.86 for root tank)
            let fill = if n.id == 0 {
                0.86_f32
            } else if n.total_bytes == 0 {
                0.05_f32
            } else {
                let parent_bytes = n
                    .parent
                    .map(|pid| tree.node(pid).total_bytes)
                    .unwrap_or(root_bytes as u64)
                    .max(1) as f64;
                let linear = (n.total_bytes as f64 / parent_bytes).clamp(0.0, 1.0) as f32;
                (0.06 + linear.sqrt() * 0.88).clamp(0.05, 0.94)
            };
            self.node_size_norm.insert(n.id, fill);

            let ops = self.node_activity_ops.get(&n.id).copied().unwrap_or(0);
            let live_h = self.node_heat.get(&n.id).map(|&(h, _)| h).unwrap_or(0.0);
            let (abs_temp, _) = compute_folder_thermal(n.latest_mtime_ms, ops, live_h);
            // Relative recency across this workspace (0.08 = oldest folder, 0.92 = newest folder)
            let rel_temp = if n.latest_mtime_ms > 0 && max_mt > min_mt {
                (0.08 + ((n.latest_mtime_ms - min_mt) as f64 / mt_span) as f32 * 0.84).clamp(0.08, 0.94)
            } else {
                abs_temp
            };
            // Blend 65% workspace-relative + 35% absolute + live activity boost so Hot/Warm/Cold regions pop unmistakably
            let live_boost = (ops as f32 * 0.16).min(0.45).max(live_h * 0.50);
            let final_temp = (rel_temp * 0.65 + abs_temp * 0.35 + live_boost).clamp(0.05, 1.0);
            self.node_thermal_temp.insert(n.id, final_temp);
        }
        self.overlay_dirty = true;
    }

    pub fn sync_git_overlay(&mut self, git: Option<&crate::integrations::GitRepoInfo>) {
        self.git_node_status.clear();
        self.git_node_files.clear();
        let (Some(git), Some(ref tree)) = (git, &self.tree) else {
            self.overlay_dirty = true;
            return;
        };
        if git.status_entries.is_empty() {
            self.overlay_dirty = true;
            return;
        }
        let mut norm_to_id: Vec<(String, NodeId)> = tree
            .nodes
            .iter()
            .map(|n| {
                (
                    n.full_path
                        .to_string_lossy()
                        .replace('\\', "/")
                        .trim_end_matches('/')
                        .to_ascii_lowercase(),
                    n.id,
                )
            })
            .collect();
        norm_to_id.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

        for entry in &git.status_entries {
            let full = git.repo_root.join(&entry.rel_path);
            let fnorm = full
                .to_string_lossy()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_ascii_lowercase();
            let short_name = Path::new(&entry.rel_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&entry.rel_path)
                .to_string();
            let mut matched: Option<NodeId> = None;
            for (npath, nid) in &norm_to_id {
                if fnorm == *npath || fnorm.starts_with(&format!("{npath}/")) {
                    matched = Some(*nid);
                    break;
                }
            }
            if let Some(mut cur) = matched {
                loop {
                    let slot = self.git_node_status.entry(cur).or_insert((0, 0));
                    if entry.staged && !entry.unstaged && !entry.untracked {
                        slot.0 += 1;
                    }
                    slot.1 += 1;
                    let flist = self.git_node_files.entry(cur).or_default();
                    if flist.len() < 6 && !flist.contains(&short_name) {
                        flist.push(short_name.clone());
                    }
                    match tree.node(cur).parent {
                        Some(p) => cur = p,
                        None => break,
                    }
                }
            }
        }
        self.overlay_dirty = true;
    }

    pub fn record_agent_search(
        &mut self,
        agent: String,
        query: String,
        mode: String,
        hit_count: usize,
        mut matched_folders: Vec<NodeId>,
        primary_path: Option<PathBuf>,
        now_secs: f64,
    ) {
        let (agent_rgb, callsign, _) = agent_identity_color_and_callsign(&agent);
        if matched_folders.is_empty() {
            if let (Some(ref tree), Some(ref pp)) = (&self.tree, &primary_path) {
                let p_norm = pp.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
                let mut best: Option<(usize, NodeId)> = None;
                for n in &tree.nodes {
                    let nn = n
                        .full_path
                        .to_string_lossy()
                        .replace('\\', "/")
                        .to_ascii_lowercase();
                    if p_norm == nn || p_norm.starts_with(&format!("{nn}/")) {
                        if best.map_or(true, |(l, _)| nn.len() >= l) {
                            best = Some((nn.len(), n.id));
                        }
                    }
                }
                if let Some((_, nid)) = best {
                    matched_folders.push(nid);
                }
            }
        }

        // Light up matched folders + send outward radar pulses along visible pipes
        let mut pulsed = 0usize;
        for &fid in matched_folders.iter().take(12) {
            self.node_heat.insert(fid, (0.95, agent_rgb));
            if pulsed < 4 {
                if let Some(wps) = self.route_map.get(&fid) {
                    let mut pts = wps.clone();
                    pts.reverse();
                    if self.pending_pipe_pulses.len() < 42 {
                        self.pending_pipe_pulses.push(PendingPipePulse {
                            waypoints: pts,
                            rgb: agent_rgb,
                            delay: (pulsed as f32) * 0.08,
                            scale_mult: 1.05,
                            glow_mult: 4.2,
                        });
                        pulsed += 1;
                    }
                }
            }
        }

        // Floating 3D callout on the primary matched folder
        if let (Some(ref tree), Some(&primary_nid)) = (&self.tree, matched_folders.first()) {
            if primary_nid < tree.nodes.len() {
                let node_name = tree.node(primary_nid).name.clone();
                let short_q: String = query.chars().take(26).collect();
                let file_lbl = if hit_count > 0 {
                    format!("\"{short_q}\" · {hit_count} hits")
                } else {
                    format!("\"{short_q}\"")
                };
                self.active_callouts.retain(|c| {
                    !(c.node_id == primary_nid
                        && c.actor.eq_ignore_ascii_case(&agent)
                        && c.action_label == "SEARCH")
                });
                self.active_callouts.push(ActiveVoxelCallout {
                    node_id: primary_nid,
                    node_name,
                    actor: agent.clone(),
                    callsign: callsign.clone(),
                    rgb: agent_rgb,
                    action_label: "SEARCH".to_string(),
                    file_label: file_lbl,
                    is_alert: false,
                    remaining_secs: 6.5,
                });
                while self.active_callouts.len() > 14 {
                    self.active_callouts.remove(0);
                }
                if self.follow_ai_searches
                    && self.voxel_drag.is_none()
                    && !self.is_panning
                    && primary_nid != self.active_id
                    && (now_secs - self.last_search_follow_secs) >= 2.2
                {
                    self.last_search_follow_secs = now_secs;
                    self.pending_arrival_pulse = Some((primary_nid, agent_rgb, true));
                    self.navigate_along_tree(primary_nid);
                }
            }
        }

        // Log into Telemetry Console (only when triggered by direct /search API where /event didn't log it)
        if !self.telemetry_paused {
            self.telemetry_counters.searches += 1;
            let short_q: String = query.chars().take(48).collect();
            self.telemetry_lines.push_front(TelemetryEntry {
                time_str: Local::now().format("%H:%M:%S").to_string(),
                actor: agent.clone(),
                callsign: callsign.clone(),
                actor_rgb: agent_rgb,
                kind: ActivityKind::Search,
                file_label: format!("\"{short_q}\" ({mode})"),
                full_path: primary_path.unwrap_or_default(),
                node_id: matched_folders.first().copied(),
                detail: format!("{hit_count} hits"),
                is_agent: true,
                is_alert: false,
            });
            while self.telemetry_lines.len() > 140 {
                self.telemetry_lines.pop_back();
            }
        }

        // Store in Recent Agent Searches strip for 1-click replay inside Search Panel
        self.recent_agent_searches.push_front(crate::search::AgentSearchRecord {
            agent,
            callsign,
            rgb: agent_rgb,
            query,
            mode,
            hit_count,
            matched_folders,
            timestamp_sec: now_secs,
        });
        while self.recent_agent_searches.len() > 16 {
            self.recent_agent_searches.pop_back();
        }
    }

    pub fn trigger_flip(&mut self) {
        if self.pipe_travel.is_some() {
            return;
        }
        self.voxel_drag = None;
        if self.active_face == FaceKind::Front {
            self.active_face = FaceKind::Back;
            self.face_just_snapped = Some(FaceKind::Back);
            self.active_flipped = true;
            self.rot_anim = Some(VoxelRotAnim::SpinY {
                start_angle: 0.0,
                end_angle: PI,
                target_face: FaceKind::Back,
                elapsed: 0.0,
                duration: 0.44,
            });
        } else if self.active_face == FaceKind::Back {
            self.active_face = FaceKind::Front;
            self.active_flipped = false;
            self.rot_anim = Some(VoxelRotAnim::SpinY {
                start_angle: PI,
                end_angle: 2.0 * PI,
                target_face: FaceKind::Front,
                elapsed: 0.0,
                duration: 0.44,
            });
        } else {
            // Currently showing Bottom, Top, Left, or Right -> smoothly snap back to Front
            self.snap_to_face(FaceKind::Front, 0.30);
        }
    }

    pub fn snap_to_face(&mut self, face: FaceKind, duration: f32) {
        self.active_face = face;
        self.face_just_snapped = Some(face);
        self.active_flipped = face == FaceKind::Back;
        self.rot_anim = Some(VoxelRotAnim::Snap {
            start: self.voxel_rotation,
            end: face_upright_rotation(face),
            target_face: face,
            elapsed: 0.0,
            duration,
        });
    }

    pub fn navigate_to(&mut self, target_id: NodeId) {
        self.last_manual_nav_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        self.follow_path_queue.clear();
        self.pending_arrival_face = None;
        if self.active_id == target_id && self.pipe_travel.is_none() {
            return;
        }
        if let Some(waypoints) = self.route_map.get(&target_id).cloned() {
            let start_pan = self.camera_pan;
            self.pipe_travel = Some(PipeTravelAnim::new(target_id, waypoints, start_pan));
            self.target_camera_pan = Vec2::ZERO;
            self.is_panning = false;
            self.last_pan_cursor = None;
            self.voxel_drag = None;
            self.rot_anim = None;
        } else {
            // Instant jump (e.g. from search or distant breadcrumb)
            self.pipe_travel = None;
            self.set_active_immediate(target_id);
        }
    }

    /// Smoothly rides the 90° pipes hop-by-hop up/down/across folders from the current voxel to `target_id`!
    pub fn navigate_along_tree(&mut self, target_id: NodeId) {
        self.follow_path_queue.clear();
        if self.active_id == target_id && self.pipe_travel.is_none() {
            return;
        }
        if let Some(waypoints) = self.route_map.get(&target_id).cloned() {
            let start_pan = self.camera_pan;
            self.pipe_travel = Some(PipeTravelAnim::new_fast_hop(target_id, waypoints, start_pan));
            self.target_camera_pan = Vec2::ZERO;
            self.is_panning = false;
            self.last_pan_cursor = None;
            self.voxel_drag = None;
            self.rot_anim = None;
            return;
        }
        let hops = self
            .tree
            .as_ref()
            .map(|t| t.shortest_path(self.active_id, target_id))
            .unwrap_or_default();
        if hops.is_empty() {
            self.pipe_travel = None;
            self.set_active_immediate(target_id);
            return;
        }
        // If very deep (>7 hops), jump to 3 hops before destination so user still sees the final 3 pipe glides!
        if hops.len() > 7 {
            let jump_idx = hops.len() - 4;
            let jump_node = hops[jump_idx];
            for &h in &hops[jump_idx + 1..] {
                self.follow_path_queue.push_back(h);
            }
            self.pipe_travel = None;
            self.set_active_immediate(jump_node);
            return;
        }
        for h in hops {
            self.follow_path_queue.push_back(h);
        }
        // Start first hop immediately if we're not mid-travel
        if self.pipe_travel.is_none() {
            if let Some(first_hop) = self.follow_path_queue.pop_front() {
                if let Some(waypoints) = self.route_map.get(&first_hop).cloned() {
                    let start_pan = self.camera_pan;
                    self.pipe_travel =
                        Some(PipeTravelAnim::new_fast_hop(first_hop, waypoints, start_pan));
                    self.target_camera_pan = Vec2::ZERO;
                    self.is_panning = false;
                    self.last_pan_cursor = None;
                    self.voxel_drag = None;
                    self.rot_anim = None;
                } else {
                    self.set_active_immediate(first_hop);
                }
            }
        }
    }

    pub fn set_active_immediate(&mut self, id: NodeId) {
        self.set_active_with_history(id, true);
    }

    pub fn set_active_with_history(&mut self, id: NodeId, record_history: bool) {
        if let Some(ref tree) = self.tree {
            if id < tree.nodes.len() {
                let next_rel = tree.node(id).rel_path.clone();
                if record_history && next_rel != self.active_rel_path {
                    self.history_back.push(self.active_rel_path.clone());
                    if self.history_back.len() > 64 {
                        self.history_back.remove(0);
                    }
                    self.history_forward.clear();
                }
                self.active_id = id;
                self.active_rel_path = next_rel;
                self.active_face = FaceKind::Front;
                self.active_flipped = false;
                self.voxel_rotation = Quat::IDENTITY;
                self.rot_anim = None;
                self.voxel_drag = None;
                self.camera_pan = Vec2::ZERO;
                self.target_camera_pan = Vec2::ZERO;
                self.is_panning = false;
                self.last_pan_cursor = None;
                self.needs_rebuild = true;
            }
        }
    }

    pub fn go_history_back(&mut self) {
        while let Some(prev_rel) = self.history_back.pop() {
            if let Some(id) = self
                .tree
                .as_ref()
                .and_then(|t| t.by_rel_path.get(&prev_rel).copied())
            {
                let cur = self.active_rel_path.clone();
                self.history_forward.push(cur);
                self.set_active_with_history(id, false);
                break;
            }
        }
    }

    pub fn go_history_forward(&mut self) {
        while let Some(next_rel) = self.history_forward.pop() {
            if let Some(id) = self
                .tree
                .as_ref()
                .and_then(|t| t.by_rel_path.get(&next_rel).copied())
            {
                let cur = self.active_rel_path.clone();
                self.history_back.push(cur);
                self.set_active_with_history(id, false);
                break;
            }
        }
    }

    /// Records a real-time disk or AI-agent activity event:
    /// - Evaluates Workspace Watchdog rules (sensitive files, permissions, multi-agent collisions, hotspots, protected folders)
    /// - Queues 3-orb glowing comet-tail packet trains along every visible 90° pipe segment to the target
    /// - Posts floating 3D voxel callouts, updates Pan Minimap multi-agent radar, and logs structured telemetry
    /// - Optionally glides camera (`follow_ai_camera`) and turns the voxel to the matching functional face (`auto_turn_face`)
    pub fn record_activity(&mut self, path: &Path, kind: ActivityKind, source: String) {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let file_label = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());

        let (agent_rgb, callsign, is_agent) = agent_identity_color_and_callsign(&source);
        let actor_short = source
            .split(" (")
            .next()
            .unwrap_or(&source)
            .split(": ")
            .next()
            .unwrap_or(&source)
            .trim()
            .to_string();
        let pulse_rgb = if is_agent { agent_rgb } else { kind.rgb() };

        let mut target_node: Option<NodeId> = None;
        let mut target_folder_path = path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| path.to_path_buf());
        let mut target_node_name = file_label.clone();
        let mut pipe_routes: Vec<Vec<Vec2>> = Vec::new();

        if let Some(ref tree) = self.tree {
            let path_norm = path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            let mut best_len = 0usize;
            for node in &tree.nodes {
                let n_norm = node
                    .full_path
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_ascii_lowercase();
                if path_norm == n_norm || path_norm.starts_with(&format!("{n_norm}/")) {
                    if n_norm.len() >= best_len {
                        best_len = n_norm.len();
                        target_node = Some(node.id);
                    }
                }
            }

            if let Some(tid) = target_node {
                let tnode = tree.node(tid);
                target_folder_path = tnode.full_path.clone();
                target_node_name = tnode.name.clone();
                self.node_heat.insert(tid, (1.0, pulse_rgb));
                *self.node_activity_ops.entry(tid).or_insert(0) += 1;
                if let Some(pid) = tnode.parent {
                    *self.node_activity_ops.entry(pid).or_insert(0) += 1;
                }
                self.overlay_dirty = true;

                // Collect multi-hop visible pipe segments along the ancestor chain
                let mut cur = Some(tid);
                while let Some(cid) = cur {
                    if let Some(wps) = self.route_map.get(&cid) {
                        self.node_heat.insert(cid, (1.0, pulse_rgb));
                        let mut pts = wps.clone();
                        // Read & Search flow OUT toward camera/active; Create/Write/Agent flow IN toward target
                        if matches!(kind, ActivityKind::Read | ActivityKind::Search) {
                            pts.reverse();
                        }
                        pipe_routes.push(pts);
                    }
                    if cid == self.active_id {
                        self.node_heat.insert(cid, (1.0, pulse_rgb));
                        break;
                    }
                    cur = tree.node(cid).parent;
                }
            }
        }

        if pipe_routes.is_empty() {
            if let Some((_, wps)) = self.route_map.iter().next() {
                pipe_routes.push(wps.clone());
            }
        }

        // Evaluate Workspace Watchdog rules (sensitive files, permissions, collisions, hotspots, protected folders)
        let watchdog_alerts = self.watchdog.evaluate_event(
            path,
            &target_folder_path,
            kind,
            if is_agent { Some(actor_short.as_str()) } else { None },
            target_node,
            now_secs,
        );
        let has_alert = !watchdog_alerts.is_empty();
        let final_rgb = if has_alert {
            watchdog_alerts[0].kind.rgb()
        } else {
            pulse_rgb
        };

        // Queue 3-orb glowing comet-tail packet train along each segment
        for (seg_idx, wps) in pipe_routes.into_iter().take(4).enumerate() {
            if self.pending_pipe_pulses.len() < 42 {
                let base_delay = (seg_idx as f32) * 0.14;
                for (delay_off, scale_m, glow_m) in [
                    (0.0_f32, 1.18_f32, 5.4_f32),
                    (0.055_f32, 0.78_f32, 3.2_f32),
                    (0.11_f32, 0.48_f32, 1.7_f32),
                ] {
                    self.pending_pipe_pulses.push(PendingPipePulse {
                        waypoints: wps.clone(),
                        rgb: final_rgb,
                        delay: base_delay + delay_off,
                        scale_mult: scale_m,
                        glow_mult: glow_m,
                    });
                }
            }
        }

        // Update Pan Minimap multi-agent radar + Floating 3D Voxel Callout (or Out-of-Root radar pill!)
        if let Some(tid) = target_node {
            if is_agent {
                self.active_agent_nodes.insert(
                    actor_short.clone(),
                    (tid, callsign.clone(), agent_rgb, 10.0),
                );
            }
            // Replace existing callout for same (node_id, actor) so multiple agents stack cleanly!
            self.active_callouts
                .retain(|c| !(c.node_id == tid && c.actor.eq_ignore_ascii_case(&actor_short)));
            self.active_callouts.push(ActiveVoxelCallout {
                node_id: tid,
                node_name: target_node_name.clone(),
                actor: actor_short.clone(),
                callsign: callsign.clone(),
                rgb: final_rgb,
                action_label: if has_alert {
                    watchdog_alerts[0].kind.badge().to_string()
                } else {
                    kind.label().to_string()
                },
                file_label: file_label.clone(),
                is_alert: has_alert,
                remaining_secs: if has_alert { 10.0 } else { 7.5 },
            });
            while self.active_callouts.len() > 14 {
                self.active_callouts.remove(0);
            }

            let target_face = match kind {
                ActivityKind::Created => FaceKind::Left,
                ActivityKind::Modified | ActivityKind::Read => FaceKind::Right,
                ActivityKind::Search => FaceKind::Top,
                ActivityKind::Removed | ActivityKind::Permission | ActivityKind::Rename => {
                    FaceKind::Back
                }
                ActivityKind::Agent => FaceKind::Front,
            };
            // Light up the specific 3D voxel face panel AND highlight the exact touched file right on the voxel!
            self.face_heat.insert((tid, target_face), (1.0, final_rgb));
            let badge_str = if has_alert {
                format!("[{}] {}", callsign, watchdog_alerts[0].kind.badge())
            } else {
                format!("[{}] {}", callsign, kind.label())
            };
            self.pending_file_highlights.push((
                tid,
                crate::textures::LiveFileHighlight {
                    file_name: file_label.clone(),
                    rgb: final_rgb,
                    badge: badge_str,
                    face: target_face,
                },
            ));

            // Stream file-level activity to the Live Inline / IDE Editor (strictly files, never directories)
            if path.is_file() || kind == ActivityKind::Removed {
                self.recent_agent_file_events.push_back(AgentFileActivity {
                    path: path.to_path_buf(),
                    file_name: file_label.clone(),
                    actor: actor_short.clone(),
                    callsign: callsign.clone(),
                    rgb: final_rgb,
                    action_label: kind.label().to_string(),
                    kind,
                    is_agent,
                    time_str: Local::now().format("%H:%M:%S").to_string(),
                });
                while self.recent_agent_file_events.len() > 32 {
                    self.recent_agent_file_events.pop_front();
                }
            }

            // Optional Follow-AI / Live-Activity Camera (never hijacks while user is dragging or panning!)
            // Only follow raw OS Disk FS events when `tid` is the EXACT folder containing the touched file
            // (so unscanned/hidden subfolders like `.git` or `.agents` NEVER yank the camera back to root!)
            let parent_norm = path
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/").to_ascii_lowercase())
                .unwrap_or_default();
            let tfolder_norm = target_folder_path
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase();
            let path_norm_exact = path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
            let is_exact_folder = parent_norm == tfolder_norm || path_norm_exact == tfolder_norm;
            // Never let internal VCS metadata (.git/index.lock, .git/objects, etc.), lock files,
            // or background OS noise yank the camera away from what the user is exploring!
            let is_vcs_or_lock_noise = path_norm_exact.contains("/.git/")
                || path_norm_exact.ends_with("/.git")
                || path_norm_exact.contains("/.hg/")
                || path_norm_exact.contains("/.svn/")
                || path_norm_exact.ends_with(".lock")
                || path_norm_exact.ends_with(".tmp")
                || path_norm_exact.ends_with("desktop.ini")
                || path_norm_exact.ends_with("thumbs.db");
            let user_just_navigated = (now_secs - self.last_manual_nav_secs) < 4.0;

            let fs_follow_ready = !is_agent
                && is_exact_folder
                && !is_vcs_or_lock_noise
                && !user_just_navigated
                && matches!(
                    kind,
                    ActivityKind::Created
                        | ActivityKind::Modified
                        | ActivityKind::Removed
                        | ActivityKind::Rename
                        | ActivityKind::Permission
                )
                && (now_secs - self.last_auto_follow_secs) >= 1.0;
            let mut did_auto_follow = false;
            if kind == ActivityKind::Search {
                // Separate Search Follow toggle (OFF by default!) with burst debounce so high-frequency
                // agent searches never yank the camera around unless explicitly enabled.
                if self.follow_ai_searches
                    && self.voxel_drag.is_none()
                    && !self.is_panning
                    && tid != self.active_id
                    && (now_secs - self.last_search_follow_secs) >= 2.2
                {
                    self.last_search_follow_secs = now_secs;
                    self.pending_arrival_pulse = Some((tid, final_rgb, true));
                    self.navigate_along_tree(tid);
                    did_auto_follow = true;
                }
            } else if (is_agent || fs_follow_ready)
                && self.follow_ai_camera
                && self.voxel_drag.is_none()
                && !self.is_panning
                && tid != self.active_id
            {
                self.last_auto_follow_secs = now_secs;
                self.pending_arrival_pulse = Some((tid, final_rgb, kind == ActivityKind::Read));
                self.navigate_along_tree(tid);
                did_auto_follow = true;
            }

            // Optional Functional Auto-Turn Voxel Face (skip passive Search events unless search-follow moved here)
            if self.auto_turn_face
                && self.voxel_drag.is_none()
                && (kind != ActivityKind::Search || did_auto_follow)
                && (tid == self.active_id || did_auto_follow)
            {
                if did_auto_follow || self.pipe_travel.is_some() || !self.follow_path_queue.is_empty()
                {
                    // Defer spin until pipe travel finishes arriving at `tid` so `set_active_immediate` never wipes it!
                    self.pending_arrival_face = Some((tid, target_face));
                } else if self.active_face != target_face {
                    self.snap_to_face(target_face, 0.34);
                }
            }
        } else if is_agent {
            let switch_dir = if path.is_dir() {
                path.to_path_buf()
            } else {
                path.parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| path.to_path_buf())
            };
            self.out_of_root_events
                .retain(|o| !o.actor.eq_ignore_ascii_case(&actor_short));
            self.out_of_root_events.push(OutOfRootActivity {
                callsign: callsign.clone(),
                actor: actor_short.clone(),
                rgb: final_rgb,
                action_label: if has_alert {
                    watchdog_alerts[0].kind.badge().to_string()
                } else {
                    kind.label().to_string()
                },
                file_label: file_label.clone(),
                folder_path: switch_dir,
                remaining_secs: 9.0,
            });
            while self.out_of_root_events.len() > 4 {
                self.out_of_root_events.remove(0);
            }
        }

        // Update session counters & structured Telemetry Terminal feed
        if !self.telemetry_paused {
            match kind {
                ActivityKind::Created => self.telemetry_counters.created += 1,
                ActivityKind::Modified => self.telemetry_counters.modified += 1,
                ActivityKind::Removed => self.telemetry_counters.removed += 1,
                ActivityKind::Read => self.telemetry_counters.reads += 1,
                ActivityKind::Search => self.telemetry_counters.searches += 1,
                ActivityKind::Permission => self.telemetry_counters.perms += 1,
                ActivityKind::Rename => self.telemetry_counters.modified += 1,
                ActivityKind::Agent => {}
            }
            let size_hint = std::fs::metadata(path)
                .map(|m| crate::scanner::format_bytes(m.len()))
                .unwrap_or_else(|_| String::new());
            let time_str = Local::now().format("%H:%M:%S").to_string();
            self.telemetry_lines.push_front(TelemetryEntry {
                time_str: time_str.clone(),
                actor: actor_short.clone(),
                callsign: callsign.clone(),
                actor_rgb: pulse_rgb,
                kind,
                file_label: file_label.clone(),
                full_path: path.to_path_buf(),
                node_id: target_node,
                detail: size_hint,
                is_agent,
                is_alert: false,
            });
            for al in &watchdog_alerts {
                self.telemetry_counters.alerts += 1;
                self.telemetry_lines.push_front(TelemetryEntry {
                    time_str: al.time_str.clone(),
                    actor: "WATCHDOG".to_string(),
                    callsign: "!!".to_string(),
                    actor_rgb: al.kind.rgb(),
                    kind,
                    file_label: al.message.clone(),
                    full_path: al.path.clone(),
                    node_id: al.node_id,
                    detail: al.kind.badge().to_string(),
                    is_agent: false,
                    is_alert: true,
                });
            }
            while self.telemetry_lines.len() > 140 {
                self.telemetry_lines.pop_back();
            }
        }

        self.activity_log.push_front(ActivityLogEntry {
            time_str: Local::now().format("%H:%M:%S").to_string(),
            source,
            label: file_label,
            kind,
            node_id: target_node,
        });
        while self.activity_log.len() > 30 {
            self.activity_log.pop_back();
        }
    }

    /// Fires glowing demonstration / diagnostic comet-tail pulses along every visible 90° pipe in the scene.
    pub fn fire_demo_pipe_pulses(&mut self, kind: ActivityKind) {
        let rgb = kind.rgb();
        let routes: Vec<Vec<Vec2>> = self.route_map.values().take(12).cloned().collect();
        for (i, wps) in routes.into_iter().enumerate() {
            if self.pending_pipe_pulses.len() < 48 {
                let base_d = (i as f32) * 0.05;
                for (off, sc, gl) in [(0.0, 1.15, 5.2), (0.055, 0.72, 2.8)] {
                    self.pending_pipe_pulses.push(PendingPipePulse {
                        waypoints: wps.clone(),
                        rgb,
                        delay: base_d + off,
                        scale_mult: sc,
                        glow_mult: gl,
                    });
                }
            }
        }
        self.node_heat.insert(self.active_id, (1.0, rgb));
    }
}

/* ---------------- Scene Builder ---------------- */

#[allow(clippy::too_many_arguments)]
pub fn rebuild_voxel_scene_system(
    mut commands: Commands,
    mut state: ResMut<VoxelWorldState>,
    mut tex_cache: ResMut<VoxelTextureCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    old_roots: Query<Entity, With<SceneRootEntity>>,
    mut cam_q: Query<&mut Transform, With<MainCamera>>,
) {
    if state.labyrinth_3d_active || !state.needs_rebuild {
        return;
    }
    let Some(tree) = state.tree.clone() else {
        return;
    };
    state.needs_rebuild = false;
    let wanted_overlay_tag = match state.overlay_mode {
        VoxelOverlayMode::Standard => 0u8,
        VoxelOverlayMode::Git => 1u8,
        VoxelOverlayMode::Size => 2u8,
        VoxelOverlayMode::Heat => 3u8,
    };
    if tex_cache.current_overlay_tag() != wanted_overlay_tag {
        state.overlay_dirty = true;
    }
    state.hit_targets.clear();
    state.route_map.clear();
    state.minimap_nodes.clear();
    state.minimap_pipes.clear();

    // Despawn previous scene entities
    for e in old_roots.iter() {
        commands.entity(e).despawn_recursive();
    }

    // Snap fixed straight-ahead camera centered on active origin + current pan
    if let Ok(mut cam_tf) = cam_q.get_single_mut() {
        cam_tf.translation = Vec3::new(state.camera_pan.x, state.camera_pan.y, state.camera_z);
        cam_tf.rotation = Quat::IDENTITY;
    }

    let active_id = state.active_id.min(tree.nodes.len().saturating_sub(1));
    let active_node = tree.node(active_id);
    let direct_only = state.direct_only;

    // 1. ACTIVE VOXEL AT (0, 0, 0)
    let active_pos = Vec3::ZERO;
    spawn_voxel(
        &mut commands,
        &tree,
        active_id,
        active_pos,
        ACTIVE_VOXEL_SIZE,
        true,
        direct_only,
        state.voxel_rotation,
        &mut tex_cache,
        &mut meshes,
        &mut materials,
        &mut images,
    );

    let ah = ACTIVE_VOXEL_SIZE * 0.5;
    state.minimap_nodes.push(MinimapNode {
        node_id: active_id,
        name: active_node.name.clone(),
        pos: Vec2::ZERO,
        size: ACTIVE_VOXEL_SIZE,
        rgb: active_node.accent_rgb(direct_only),
        total_bytes: active_node.total_bytes,
        total_file_count: active_node.total_file_count,
        is_archive: active_node.is_archive,
        is_active: true,
    });
    state.hit_targets.push(HitTarget {
        kind: HitKind::ActiveVoxel,
        aabb_min: Vec3::new(-ah, -ah, -ah),
        aabb_max: Vec3::new(ah, ah, ah),
    });

    // 2. SIBLINGS LEFT (-X) & RIGHT (+X) IN ALPHABETICAL ORDER + HORIZONTAL PIPES
    let siblings = tree.siblings(active_id);
    let my_idx = active_node.sibling_index;
    let max_sib_dist = 8usize;

    // Compute exact X positions for visible left & right siblings
    let mut left_chain: Vec<(NodeId, f32)> = Vec::new();
    let mut right_chain: Vec<(NodeId, f32)> = Vec::new();

    for (i, &sid) in siblings.iter().enumerate() {
        if i == my_idx {
            continue;
        }
        let dist = i.abs_diff(my_idx);
        if dist > max_sib_dist {
            continue;
        }
        let x_mag = 3.55 + (dist - 1) as f32 * 3.05;
        if i < my_idx {
            left_chain.push((sid, -x_mag));
        } else {
            right_chain.push((sid, x_mag));
        }
    }
    // Order outward from active voxel
    left_chain.sort_by(|a, b| b.1.total_cmp(&a.1)); // -3.55, -6.60, ...
    right_chain.sort_by(|a, b| a.1.total_cmp(&b.1)); // +3.55, +6.60, ...

    let pipe_cyan = Color::srgb(0.22, 0.74, 0.97);
    let pipe_indigo = Color::srgb(0.51, 0.55, 0.97);
    let pipe_emerald = Color::srgb(0.20, 0.83, 0.60);
    let pipe_violet = Color::srgb(0.75, 0.52, 0.99);

    // Spawn Left Siblings & Left Horizontal 90° Pipes
    {
        let mut prev_edge_x = -ah;
        let sh = SIBLING_VOXEL_SIZE * 0.5;
        for (chain_idx, &(sid, sx)) in left_chain.iter().enumerate() {
            let pos = Vec3::new(sx, 0.0, 0.0);
            spawn_voxel(
                &mut commands,
                &tree,
                sid,
                pos,
                SIBLING_VOXEL_SIZE,
                false,
                direct_only,
                Quat::IDENTITY,
                &mut tex_cache,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            if !tree.node(sid).children.is_empty() {
                spawn_subfolder_pips(
                    &mut commands,
                    pos,
                    SIBLING_VOXEL_SIZE,
                    tree.node(sid).children.len(),
                    pipe_emerald,
                    &mut meshes,
                    &mut materials,
                );
            }

            let waypoints = vec![Vec2::ZERO, Vec2::new(sx, 0.0)];
            state.route_map.insert(sid, waypoints.clone());
            let snode = tree.node(sid);
            state.minimap_nodes.push(MinimapNode {
                node_id: sid,
                name: snode.name.clone(),
                pos: Vec2::new(sx, 0.0),
                size: SIBLING_VOXEL_SIZE,
                rgb: snode.accent_rgb(direct_only),
                total_bytes: snode.total_bytes,
                total_file_count: snode.total_file_count,
                is_archive: snode.is_archive,
                is_active: false,
            });
            state.hit_targets.push(HitTarget {
                kind: HitKind::NeighborVoxel {
                    target_id: sid,
                    waypoints: waypoints.clone(),
                    direction_label: "← Left Sibling (A–Z)".to_string(),
                },
                aabb_min: pos - Vec3::splat(sh),
                aabb_max: pos + Vec3::splat(sh),
            });

            // Pipe segment between prev voxel's left face and this voxel's right face
            let seg_start = Vec3::new(prev_edge_x, 0.0, 0.0);
            let seg_end = Vec3::new(sx + sh, 0.0, 0.0);
            state.minimap_pipes.push(MinimapPipe {
                start: seg_start.truncate(),
                end: seg_end.truncate(),
                rgb: [0x38, 0xbd, 0xf8],
            });
            let affected: Vec<NodeId> = left_chain[chain_idx..].iter().map(|x| x.0).collect();
            spawn_pipe_segment(
                &mut commands,
                seg_start,
                seg_end,
                0.085,
                pipe_cyan,
                affected,
                true,
                true,
                &mut meshes,
                &mut materials,
            );
            state.hit_targets.push(pipe_hitbox(
                seg_start,
                seg_end,
                0.24,
                HitKind::Pipe {
                    target_id: sid,
                    waypoints,
                    direction_label: format!("← Pipe to {}", tree.node(sid).name),
                },
            ));

            prev_edge_x = sx - sh;
        }
    }

    // Spawn Right Siblings & Right Horizontal 90° Pipes
    {
        let mut prev_edge_x = ah;
        let sh = SIBLING_VOXEL_SIZE * 0.5;
        for (chain_idx, &(sid, sx)) in right_chain.iter().enumerate() {
            let pos = Vec3::new(sx, 0.0, 0.0);
            spawn_voxel(
                &mut commands,
                &tree,
                sid,
                pos,
                SIBLING_VOXEL_SIZE,
                false,
                direct_only,
                Quat::IDENTITY,
                &mut tex_cache,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            if !tree.node(sid).children.is_empty() {
                spawn_subfolder_pips(
                    &mut commands,
                    pos,
                    SIBLING_VOXEL_SIZE,
                    tree.node(sid).children.len(),
                    pipe_emerald,
                    &mut meshes,
                    &mut materials,
                );
            }

            let waypoints = vec![Vec2::ZERO, Vec2::new(sx, 0.0)];
            state.route_map.insert(sid, waypoints.clone());
            let snode = tree.node(sid);
            state.minimap_nodes.push(MinimapNode {
                node_id: sid,
                name: snode.name.clone(),
                pos: Vec2::new(sx, 0.0),
                size: SIBLING_VOXEL_SIZE,
                rgb: snode.accent_rgb(direct_only),
                total_bytes: snode.total_bytes,
                total_file_count: snode.total_file_count,
                is_archive: snode.is_archive,
                is_active: false,
            });
            state.hit_targets.push(HitTarget {
                kind: HitKind::NeighborVoxel {
                    target_id: sid,
                    waypoints: waypoints.clone(),
                    direction_label: "Right Sibling (A–Z) →".to_string(),
                },
                aabb_min: pos - Vec3::splat(sh),
                aabb_max: pos + Vec3::splat(sh),
            });

            let seg_start = Vec3::new(prev_edge_x, 0.0, 0.0);
            let seg_end = Vec3::new(sx - sh, 0.0, 0.0);
            state.minimap_pipes.push(MinimapPipe {
                start: seg_start.truncate(),
                end: seg_end.truncate(),
                rgb: [0x81, 0x8c, 0xf8],
            });
            let affected: Vec<NodeId> = right_chain[chain_idx..].iter().map(|x| x.0).collect();
            spawn_pipe_segment(
                &mut commands,
                seg_start,
                seg_end,
                0.085,
                pipe_indigo,
                affected,
                true,
                true,
                &mut meshes,
                &mut materials,
            );
            state.hit_targets.push(pipe_hitbox(
                seg_start,
                seg_end,
                0.24,
                HitKind::Pipe {
                    target_id: sid,
                    waypoints,
                    direction_label: format!("Pipe to {} →", tree.node(sid).name),
                },
            ));

            prev_edge_x = sx + sh;
        }
    }

    // 3. CHILD FOLDERS ABOVE (+Y) + STRICTLY 90° RIGHT-ANGLE MANIFOLD PIPES
    let children = &active_node.children;
    if !children.is_empty() {
        let max_vis_children = 24usize;
        let vis_children = &children[..children.len().min(max_vis_children)];
        let ch = CHILD_VOXEL_SIZE * 0.5;
        let spacing_x = 2.65f32;
        let count = vis_children.len();

        let child_xs: Vec<(NodeId, f32)> = vis_children
            .iter()
            .enumerate()
            .map(|(i, &cid)| {
                let x = (i as f32 - (count as f32 - 1.0) * 0.5) * spacing_x;
                (cid, x)
            })
            .collect();

        // Central vertical riser trunk from Top face (0, ah, 0) up to manifold (0, CHILD_BUS_Y, 0)
        let trunk_start = Vec3::new(0.0, ah, 0.0);
        let trunk_top = Vec3::new(0.0, CHILD_BUS_Y, 0.0);
        state.minimap_pipes.push(MinimapPipe {
            start: trunk_start.truncate(),
            end: trunk_top.truncate(),
            rgb: [0x34, 0xd3, 0x99],
        });
        let all_child_ids: Vec<NodeId> = child_xs.iter().map(|x| x.0).collect();
        spawn_pipe_segment(
            &mut commands,
            trunk_start,
            trunk_top,
            0.095,
            pipe_emerald,
            all_child_ids.clone(),
            true,
            false,
            &mut meshes,
            &mut materials,
        );
        spawn_pipe_joint(
            &mut commands,
            trunk_top,
            0.135,
            pipe_emerald,
            all_child_ids,
            &mut meshes,
            &mut materials,
        );
        // Clicking the central trunk enters the center/first child cleanly
        let trunk_default_child = child_xs[count / 2];
        let trunk_waypoints = vec![
            Vec2::ZERO,
            Vec2::new(0.0, CHILD_BUS_Y),
            Vec2::new(trunk_default_child.1, CHILD_BUS_Y),
            Vec2::new(trunk_default_child.1, CHILD_ROW_Y),
        ];
        state.hit_targets.push(pipe_hitbox(
            trunk_start,
            trunk_top,
            0.26,
            HitKind::Pipe {
                target_id: trunk_default_child.0,
                waypoints: trunk_waypoints,
                direction_label: format!("↑ Main Pipe → {}", tree.node(trunk_default_child.0).name),
            },
        ));

        // Build left-half horizontal bus segments & right-half horizontal bus segments cleanly
        let mut left_kids: Vec<(NodeId, f32)> = child_xs
            .iter()
            .copied()
            .filter(|&(_, x)| x < -0.01)
            .collect();
        left_kids.sort_by(|a, b| b.1.total_cmp(&a.1)); // closest to 0 first

        let mut right_kids: Vec<(NodeId, f32)> = child_xs
            .iter()
            .copied()
            .filter(|&(_, x)| x > 0.01)
            .collect();
        right_kids.sort_by(|a, b| a.1.total_cmp(&b.1)); // closest to 0 first

        // Horizontal bus left side
        let mut prev_x = 0.0f32;
        for (idx, &(cid, cx)) in left_kids.iter().enumerate() {
            let p0 = Vec3::new(prev_x, CHILD_BUS_Y, 0.0);
            let p1 = Vec3::new(cx, CHILD_BUS_Y, 0.0);
            state.minimap_pipes.push(MinimapPipe {
                start: p0.truncate(),
                end: p1.truncate(),
                rgb: [0x34, 0xd3, 0x99],
            });
            let downstream: Vec<NodeId> = left_kids[idx..].iter().map(|k| k.0).collect();
            spawn_pipe_segment(
                &mut commands,
                p0,
                p1,
                0.085,
                pipe_emerald,
                downstream.clone(),
                false,
                false,
                &mut meshes,
                &mut materials,
            );
            spawn_pipe_joint(
                &mut commands,
                p1,
                0.12,
                pipe_emerald,
                downstream,
                &mut meshes,
                &mut materials,
            );
            let wp = vec![
                Vec2::ZERO,
                Vec2::new(0.0, CHILD_BUS_Y),
                Vec2::new(cx, CHILD_BUS_Y),
                Vec2::new(cx, CHILD_ROW_Y),
            ];
            state.hit_targets.push(pipe_hitbox(
                p0,
                p1,
                0.22,
                HitKind::Pipe {
                    target_id: cid,
                    waypoints: wp,
                    direction_label: format!("↑ Pipe to {}", tree.node(cid).name),
                },
            ));
            prev_x = cx;
        }

        // Horizontal bus right side
        prev_x = 0.0f32;
        for (idx, &(cid, cx)) in right_kids.iter().enumerate() {
            let p0 = Vec3::new(prev_x, CHILD_BUS_Y, 0.0);
            let p1 = Vec3::new(cx, CHILD_BUS_Y, 0.0);
            state.minimap_pipes.push(MinimapPipe {
                start: p0.truncate(),
                end: p1.truncate(),
                rgb: [0x34, 0xd3, 0x99],
            });
            let downstream: Vec<NodeId> = right_kids[idx..].iter().map(|k| k.0).collect();
            spawn_pipe_segment(
                &mut commands,
                p0,
                p1,
                0.085,
                pipe_emerald,
                downstream.clone(),
                false,
                false,
                &mut meshes,
                &mut materials,
            );
            spawn_pipe_joint(
                &mut commands,
                p1,
                0.12,
                pipe_emerald,
                downstream,
                &mut meshes,
                &mut materials,
            );
            let wp = vec![
                Vec2::ZERO,
                Vec2::new(0.0, CHILD_BUS_Y),
                Vec2::new(cx, CHILD_BUS_Y),
                Vec2::new(cx, CHILD_ROW_Y),
            ];
            state.hit_targets.push(pipe_hitbox(
                p0,
                p1,
                0.22,
                HitKind::Pipe {
                    target_id: cid,
                    waypoints: wp,
                    direction_label: format!("↑ Pipe to {}", tree.node(cid).name),
                },
            ));
            prev_x = cx;
        }

        // Individual vertical riser up into each child voxel + spawn child voxel
        for &(cid, cx) in &child_xs {
            let pos = Vec3::new(cx, CHILD_ROW_Y, 0.0);
            spawn_voxel(
                &mut commands,
                &tree,
                cid,
                pos,
                CHILD_VOXEL_SIZE,
                false,
                direct_only,
                Quat::IDENTITY,
                &mut tex_cache,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            if !tree.node(cid).children.is_empty() {
                spawn_subfolder_pips(
                    &mut commands,
                    pos,
                    CHILD_VOXEL_SIZE,
                    tree.node(cid).children.len(),
                    pipe_emerald,
                    &mut meshes,
                    &mut materials,
                );
            }

            let waypoints = vec![
                Vec2::ZERO,
                Vec2::new(0.0, CHILD_BUS_Y),
                Vec2::new(cx, CHILD_BUS_Y),
                Vec2::new(cx, CHILD_ROW_Y),
            ];
            state.route_map.insert(cid, waypoints.clone());

            let r0 = Vec3::new(cx, CHILD_BUS_Y, 0.0);
            let r1 = Vec3::new(cx, CHILD_ROW_Y - ch, 0.0);
            state.minimap_pipes.push(MinimapPipe {
                start: r0.truncate(),
                end: r1.truncate(),
                rgb: [0x34, 0xd3, 0x99],
            });
            let cnode = tree.node(cid);
            state.minimap_nodes.push(MinimapNode {
                node_id: cid,
                name: cnode.name.clone(),
                pos: Vec2::new(cx, CHILD_ROW_Y),
                size: CHILD_VOXEL_SIZE,
                rgb: cnode.accent_rgb(direct_only),
                total_bytes: cnode.total_bytes,
                total_file_count: cnode.total_file_count,
                is_archive: cnode.is_archive,
                is_active: false,
            });
            spawn_pipe_segment(
                &mut commands,
                r0,
                r1,
                0.085,
                pipe_emerald,
                vec![cid],
                false,
                true,
                &mut meshes,
                &mut materials,
            );
            state.hit_targets.push(pipe_hitbox(
                r0,
                r1,
                0.24,
                HitKind::Pipe {
                    target_id: cid,
                    waypoints: waypoints.clone(),
                    direction_label: format!("↑ Enter {}", tree.node(cid).name),
                },
            ));
            state.hit_targets.push(HitTarget {
                kind: HitKind::NeighborVoxel {
                    target_id: cid,
                    waypoints,
                    direction_label: "↑ Child Folder Inside".to_string(),
                },
                aabb_min: pos - Vec3::splat(ch),
                aabb_max: pos + Vec3::splat(ch),
            });
        }
    }

    // 4. PARENT FOLDER(S) BELOW (-Y) + VERTICAL 90° ANCESTRY PIPE
    let ancestors = tree.ancestors(active_id);
    if !ancestors.is_empty() {
        let mut prev_bottom_y = -ah;
        let mut anc_positions: Vec<(NodeId, f32, f32)> = Vec::new();
        for (d_idx, &aid) in ancestors.iter().take(5).enumerate() {
            let sz = (PARENT_VOXEL_SIZE - d_idx as f32 * 0.18).max(1.25);
            let y = if d_idx == 0 {
                PARENT_FIRST_Y
            } else {
                PARENT_FIRST_Y - d_idx as f32 * 2.95
            };
            anc_positions.push((aid, y, sz));
        }

        for (d_idx, &(aid, ay, asz)) in anc_positions.iter().enumerate() {
            let pos = Vec3::new(0.0, ay, 0.0);
            let h = asz * 0.5;
            spawn_voxel(
                &mut commands,
                &tree,
                aid,
                pos,
                asz,
                false,
                direct_only,
                Quat::IDENTITY,
                &mut tex_cache,
                &mut meshes,
                &mut materials,
                &mut images,
            );

            let waypoints = vec![Vec2::ZERO, Vec2::new(0.0, ay)];
            state.route_map.insert(aid, waypoints.clone());

            let p0 = Vec3::new(0.0, prev_bottom_y, 0.0);
            let p1 = Vec3::new(0.0, ay + h, 0.0);
            state.minimap_pipes.push(MinimapPipe {
                start: p0.truncate(),
                end: p1.truncate(),
                rgb: [0xc0, 0x84, 0xfc],
            });
            let anode = tree.node(aid);
            state.minimap_nodes.push(MinimapNode {
                node_id: aid,
                name: anode.name.clone(),
                pos: Vec2::new(0.0, ay),
                size: asz,
                rgb: anode.accent_rgb(direct_only),
                total_bytes: anode.total_bytes,
                total_file_count: anode.total_file_count,
                is_archive: anode.is_archive,
                is_active: false,
            });
            let downstream: Vec<NodeId> = anc_positions[d_idx..].iter().map(|x| x.0).collect();
            spawn_pipe_segment(
                &mut commands,
                p0,
                p1,
                0.09,
                pipe_violet,
                downstream,
                true,
                true,
                &mut meshes,
                &mut materials,
            );

            state.hit_targets.push(pipe_hitbox(
                p0,
                p1,
                0.26,
                HitKind::Pipe {
                    target_id: aid,
                    waypoints: waypoints.clone(),
                    direction_label: format!("↓ Parent Pipe → {}", tree.node(aid).name),
                },
            ));
            state.hit_targets.push(HitTarget {
                kind: HitKind::NeighborVoxel {
                    target_id: aid,
                    waypoints,
                    direction_label: if d_idx == 0 {
                        "↓ Parent Folder Below".to_string()
                    } else {
                        "↓ Ancestor Folder Below".to_string()
                    },
                },
                aabb_min: pos - Vec3::splat(h),
                aabb_max: pos + Vec3::splat(h),
            });

            prev_bottom_y = ay - h;
        }
    } else if let Some(os_parent) = tree.root_path.parent().map(|p| p.to_path_buf()) {
        // 4b. ABOVE-ROOT PARENT STUB (-Y) when focused on Root: shows OS parent folder below & lets user step out (with drive-root safety prompt!)
        let os_parent_str = os_parent.display().to_string();
        let parent_lbl = {
            let fn_opt = os_parent
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty());
            match fn_opt {
                Some(name) if name.len() == 1 && os_parent_str.starts_with("/mnt/") => {
                    os_parent_str.clone()
                }
                Some(name) => name,
                None => os_parent_str.clone(),
            }
        };
        let stub_pipe_col = Color::srgb(0.62, 0.42, 0.92);
        let p0 = Vec3::new(0.0, -ah, 0.0);
        let p1 = Vec3::new(0.0, -2.35, 0.0);
        spawn_pipe_segment(
            &mut commands,
            p0,
            p1,
            0.072,
            stub_pipe_col,
            Vec::new(),
            false,
            false,
            &mut meshes,
            &mut materials,
        );
        let stub_pos = Vec3::new(0.0, -2.68, 0.0);
        let stub_core_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.08, 0.07, 0.16),
            emissive: LinearRgba::from(stub_pipe_col) * 0.45,
            perceptual_roughness: 0.45,
            ..default()
        });
        let stub_rim_mat = materials.add(StandardMaterial {
            base_color: stub_pipe_col,
            emissive: LinearRgba::from(stub_pipe_col) * 1.15,
            perceptual_roughness: 0.3,
            ..default()
        });
        commands.spawn((
            SceneRootEntity,
            Mesh3d(meshes.add(Cuboid::new(1.12, 0.56, 0.56))),
            MeshMaterial3d(stub_core_mat),
            Transform::from_translation(stub_pos),
        ));
        // Crisp front nameplate so the user immediately sees "PARENT ABOVE ROOT" + folder name!
        let stub_tex = tex_cache.render_above_root_stub_face(&parent_lbl, &os_parent_str, &mut images);
        let stub_face_mat = materials.add(StandardMaterial {
            base_color_texture: Some(stub_tex),
            unlit: true,
            ..default()
        });
        commands.spawn((
            SceneRootEntity,
            Mesh3d(meshes.add(Rectangle::new(1.06, 0.52))),
            MeshMaterial3d(stub_face_mat),
            Transform::from_xyz(0.0, stub_pos.y, 0.285),
        ));
        commands.spawn((
            SceneRootEntity,
            Mesh3d(meshes.add(Cuboid::new(1.18, 0.045, 0.62))),
            MeshMaterial3d(stub_rim_mat.clone()),
            Transform::from_xyz(0.0, stub_pos.y + 0.28, 0.0),
        ));
        commands.spawn((
            SceneRootEntity,
            Mesh3d(meshes.add(Cuboid::new(1.18, 0.045, 0.62))),
            MeshMaterial3d(stub_rim_mat),
            Transform::from_xyz(0.0, stub_pos.y - 0.28, 0.0),
        ));
        let hit_kind = HitKind::AboveRootParent {
            parent_path: os_parent,
            label: parent_lbl,
        };
        state.hit_targets.push(pipe_hitbox(p0, p1, 0.22, hit_kind.clone()));
        state.hit_targets.push(HitTarget {
            kind: hit_kind,
            aabb_min: stub_pos - Vec3::new(0.62, 0.34, 0.34),
            aabb_max: stub_pos + Vec3::new(0.62, 0.34, 0.34),
        });
    }

    // 5. Continue multi-hop Follow-AI pipe ride, OR replay arrival comet pulse + functional voxel face turn!
    if !state.follow_path_queue.is_empty() && state.pipe_travel.is_none() {
        while let Some(next_hop) = state.follow_path_queue.pop_front() {
            if next_hop == active_id {
                continue;
            }
            if let Some(wps) = state.route_map.get(&next_hop).cloned() {
                let start_pan = state.camera_pan;
                state.pipe_travel = Some(PipeTravelAnim::new_fast_hop(next_hop, wps, start_pan));
                state.target_camera_pan = Vec2::ZERO;
                state.rot_anim = None;
                break;
            } else {
                // Fallback if tree changed mid-flight: jump straight to next_hop
                state.set_active_immediate(next_hop);
                break;
            }
        }
    } else {
        if let Some((arrival_id, arrival_rgb, is_read)) = state.pending_arrival_pulse {
            if arrival_id == active_id {
                state.pending_arrival_pulse = None;
                state.node_heat.insert(active_id, (1.0, arrival_rgb));
                let incoming_wps = tree
                    .node(active_id)
                    .parent
                    .and_then(|pid| state.route_map.get(&pid).cloned())
                    .map(|mut pts| {
                        // route_map[parent] goes active(0,0) -> parent(0,y); reverse so write/create arrives FROM parent INTO active!
                        if !is_read {
                            pts.reverse();
                        }
                        pts
                    });
                if let Some(wps) = incoming_wps {
                    for (delay_off, scale_m, glow_m) in [
                        (0.02_f32, 1.22_f32, 5.6_f32),
                        (0.075_f32, 0.80_f32, 3.4_f32),
                        (0.13_f32, 0.50_f32, 1.8_f32),
                    ] {
                        state.pending_pipe_pulses.push(PendingPipePulse {
                            waypoints: wps.clone(),
                            rgb: arrival_rgb,
                            delay: delay_off,
                            scale_mult: scale_m,
                            glow_mult: glow_m,
                        });
                    }
                }
            }
        }
        if let Some((face_target_id, target_face)) = state.pending_arrival_face {
            if face_target_id == active_id {
                state.pending_arrival_face = None;
                if state.auto_turn_face && state.active_face != target_face {
                    state.snap_to_face(target_face, 0.36);
                }
            }
        }
    }
}

/* ---------------- Geometry Spawners ---------------- */

#[allow(clippy::too_many_arguments)]
fn spawn_voxel(
    commands: &mut Commands,
    tree: &ScannedTree,
    node_id: NodeId,
    position: Vec3,
    size: f32,
    is_active: bool,
    direct_only: bool,
    initial_rotation: Quat,
    tex_cache: &mut VoxelTextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let half = size * 0.5;
    let node = tree.node(node_id);
    let accent_rgb = node.accent_rgb(direct_only);
    let accent_color = Color::srgb_u8(accent_rgb[0], accent_rgb[1], accent_rgb[2]);

    let face_mesh = meshes.add(Rectangle::new(size, size));
    let faces = [
        (FaceKind::Front, Vec3::new(0.0, 0.0, half), Quat::IDENTITY),
        (
            FaceKind::Back,
            Vec3::new(0.0, 0.0, -half),
            Quat::from_rotation_y(PI),
        ),
        (
            FaceKind::Right,
            Vec3::new(half, 0.0, 0.0),
            Quat::from_rotation_y(FRAC_PI_2),
        ),
        (
            FaceKind::Left,
            Vec3::new(-half, 0.0, 0.0),
            Quat::from_rotation_y(-FRAC_PI_2),
        ),
        (
            FaceKind::Top,
            Vec3::new(0.0, half, 0.0),
            Quat::from_rotation_x(-FRAC_PI_2),
        ),
        (
            FaceKind::Bottom,
            Vec3::new(0.0, -half, 0.0),
            Quat::from_rotation_x(FRAC_PI_2),
        ),
    ];

    // Edge frame material (crisp glowing architectural trim around all 12 cube edges)
    let edge_emissive = if is_active { 1.35 } else { 0.45 };
    let edge_mat = materials.add(StandardMaterial {
        base_color: accent_color,
        emissive: LinearRgba::from(accent_color) * edge_emissive,
        perceptual_roughness: 0.3,
        metallic: 0.4,
        ..default()
    });
    let edge_thick = if is_active { 0.036 } else { 0.022 };
    let edge_x = meshes.add(Cuboid::new(size + edge_thick, edge_thick, edge_thick));
    let edge_y = meshes.add(Cuboid::new(edge_thick, size + edge_thick, edge_thick));
    let edge_z = meshes.add(Cuboid::new(edge_thick, edge_thick, size + edge_thick));

    commands
        .spawn((
            SceneRootEntity,
            VoxelCubeBody {
                node_id,
                base_pos: position,
                base_size: size,
                is_active,
            },
            Transform::from_translation(position),
            Visibility::default(),
        ))
        .with_children(|root_parent| {
            let mut spinner = root_parent.spawn((
                Transform::from_rotation(initial_rotation),
                Visibility::default(),
            ));
            if is_active {
                spinner.insert(ActiveVoxelSpinner);
            }

            spinner.with_children(|body| {
                // In-theme unlit dark architectural grid inner core (pre-baked & never evicted!)
                // Guarantees zero solid grey blinks during focus switches or 180° flips.
                let core_mat = tex_cache.get_dark_grid_material(images, materials);
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(size * 0.992, size * 0.992, size * 0.992))),
                    MeshMaterial3d(core_mat),
                ));

                // 6 crisp textured faces
                for (face_kind, offset, rot) in faces {
                    let tex = tex_cache.get_face_texture(
                        tree,
                        node_id,
                        face_kind,
                        is_active,
                        direct_only,
                        images,
                    );
                    let mat = materials.add(StandardMaterial {
                        base_color_texture: Some(tex),
                        unlit: true,
                        ..default()
                    });
                    body.spawn((
                        Mesh3d(face_mesh.clone()),
                        MeshMaterial3d(mat.clone()),
                        Transform::from_translation(offset).with_rotation(rot),
                        VoxelFaceVisual {
                            node_id,
                            face_kind,
                            is_active,
                            material: mat,
                        },
                    ));
                }

                // Live 3D liquid meniscus wave ribbon on front face (clearly visible & gently undulating in Size view!)
                let meniscus_mat = materials.add(StandardMaterial {
                    base_color: Color::srgba(0.82, 0.98, 1.0, 0.92),
                    emissive: LinearRgba::rgb(0.65, 1.95, 2.60),
                    alpha_mode: AlphaMode::Blend,
                    perceptual_roughness: 0.1,
                    ..default()
                });
                body.spawn((
                    Mesh3d(meshes.add(Cuboid::new(size * 0.92, size * 0.034, 0.014))),
                    MeshMaterial3d(meniscus_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, half + 0.010),
                    Visibility::Hidden,
                    VoxelLiquidMeniscus {
                        node_id,
                        cube_size: size,
                        phase: (node_id as f32) * 1.17,
                        material: meniscus_mat,
                    },
                ));

                // 12 architectural edge beams
                let signs = [-1.0f32, 1.0];
                for &sy in &signs {
                    for &sz in &signs {
                        body.spawn((
                            Mesh3d(edge_x.clone()),
                            MeshMaterial3d(edge_mat.clone()),
                            Transform::from_xyz(0.0, sy * half, sz * half),
                            VoxelEdgeVisual {
                                node_id,
                                base_color: accent_color,
                                material: edge_mat.clone(),
                            },
                        ));
                    }
                }
                for &sx in &signs {
                    for &sz in &signs {
                        body.spawn((
                            Mesh3d(edge_y.clone()),
                            MeshMaterial3d(edge_mat.clone()),
                            Transform::from_xyz(sx * half, 0.0, sz * half),
                        ));
                    }
                }
                for &sx in &signs {
                    for &sy in &signs {
                        body.spawn((
                            Mesh3d(edge_z.clone()),
                            MeshMaterial3d(edge_mat.clone()),
                            Transform::from_xyz(sx * half, sy * half, 0.0),
                        ));
                    }
                }
            });
        });
}

fn make_glass_pipe_material(
    color: Color,
    materials: &mut Assets<StandardMaterial>,
) -> Handle<StandardMaterial> {
    let lin = LinearRgba::from(color);
    // Pale crystal tint so the center is ultra-clear while grazing glass edges show rich color
    let glass_tint = Color::linear_rgb(
        0.55 + lin.red * 0.45,
        0.55 + lin.green * 0.45,
        0.55 + lin.blue * 0.45,
    );
    materials.add(StandardMaterial {
        base_color: glass_tint,
        emissive: lin * 0.22,
        specular_transmission: 0.88,
        ior: 1.50,
        thickness: 0.36,
        attenuation_color: color,
        attenuation_distance: 0.78,
        perceptual_roughness: 0.04,
        metallic: 0.0,
        reflectance: 0.96,
        clearcoat: 1.0,
        clearcoat_perceptual_roughness: 0.03,
        ..default()
    })
}

fn make_inner_core_material(
    color: Color,
    materials: &mut Assets<StandardMaterial>,
) -> Handle<StandardMaterial> {
    let lin = LinearRgba::from(color);
    materials.add(StandardMaterial {
        base_color: Color::linear_rgb(
            (lin.red * 0.7 + 0.3).min(1.0),
            (lin.green * 0.7 + 0.3).min(1.0),
            (lin.blue * 0.7 + 0.3).min(1.0),
        ),
        emissive: lin * 1.15,
        perceptual_roughness: 0.2,
        metallic: 0.0,
        ..default()
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_pipe_segment(
    commands: &mut Commands,
    start: Vec3,
    end: Vec3,
    radius: f32,
    color: Color,
    route_targets: Vec<NodeId>,
    flange_start: bool,
    flange_end: bool,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let delta = end - start;
    let len = delta.length();
    if len < 0.005 {
        return;
    }
    let mid = (start + end) * 0.5;
    let dir = delta / len;
    // Cylinder default axis is +Y
    let rot = Quat::from_rotation_arc(Vec3::Y, dir);

    let outer_r = radius * 1.48;
    let inner_r = radius * 0.27;

    let glass_mat = make_glass_pipe_material(color, materials);
    let core_mat = make_inner_core_material(color, materials);

    // 1. Inner fluid column inside the fixed-diameter hollow glass pipe (outer pipe NEVER resizes!)
    let inner_mesh = meshes.add(Cylinder::new(inner_r, len).mesh().resolution(16));
    let phase = (mid.x * 0.7 + mid.y * 1.1).abs();
    commands.spawn((
        SceneRootEntity,
        Mesh3d(inner_mesh),
        MeshMaterial3d(core_mat.clone()),
        Transform::from_translation(mid).with_rotation(rot),
        PipeCoreVisual {
            route_targets: route_targets.clone(),
            phase,
            is_joint: false,
        },
    ));

    // 2. Smooth translucent optical glass outer pipe shell (physical refraction + clearcoat gleam)
    let outer_mesh = meshes.add(Cylinder::new(outer_r, len).mesh().resolution(28));
    commands.spawn((
        SceneRootEntity,
        Mesh3d(outer_mesh),
        MeshMaterial3d(glass_mat.clone()),
        Transform::from_translation(mid).with_rotation(rot),
        PipeVisual {
            route_targets,
            base_color: color,
            glass_material: glass_mat,
            core_material: core_mat.clone(),
        },
    ));

    // 3. Machined dark-chrome docking flanges + glowing gasket rings at voxel faces
    if flange_start || flange_end {
        let flange_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.14, 0.19, 0.28),
            metallic: 0.92,
            perceptual_roughness: 0.16,
            clearcoat: 0.65,
            clearcoat_perceptual_roughness: 0.08,
            ..default()
        });
        let flange_mesh = meshes.add(Cylinder::new(outer_r * 1.38, 0.11).mesh().resolution(24));
        let gasket_mesh = meshes.add(Cylinder::new(outer_r * 1.18, 0.035).mesh().resolution(24));

        if flange_start {
            let f_pos = start + dir * 0.055;
            commands.spawn((
                SceneRootEntity,
                Mesh3d(flange_mesh.clone()),
                MeshMaterial3d(flange_mat.clone()),
                Transform::from_translation(f_pos).with_rotation(rot),
            ));
            commands.spawn((
                SceneRootEntity,
                Mesh3d(gasket_mesh.clone()),
                MeshMaterial3d(core_mat.clone()),
                Transform::from_translation(start + dir * 0.125).with_rotation(rot),
            ));
        }
        if flange_end {
            let f_pos = end - dir * 0.055;
            commands.spawn((
                SceneRootEntity,
                Mesh3d(flange_mesh),
                MeshMaterial3d(flange_mat),
                Transform::from_translation(f_pos).with_rotation(rot),
            ));
            commands.spawn((
                SceneRootEntity,
                Mesh3d(gasket_mesh),
                MeshMaterial3d(core_mat),
                Transform::from_translation(end - dir * 0.125).with_rotation(rot),
            ));
        }
    }
}

fn spawn_pipe_joint(
    commands: &mut Commands,
    pos: Vec3,
    radius: f32,
    color: Color,
    route_targets: Vec<NodeId>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let outer_r = radius * 1.36;
    let inner_r = radius * 0.34;

    let glass_mat = make_glass_pipe_material(color, materials);
    let core_mat = make_inner_core_material(color, materials);

    // Inner luminous corner node (scales in sync with straight pipe liquid column!)
    let phase = (pos.x * 0.7 + pos.y * 1.1).abs();
    commands.spawn((
        SceneRootEntity,
        Mesh3d(meshes.add(Sphere::new(inner_r).mesh().uv(16, 12))),
        MeshMaterial3d(core_mat.clone()),
        Transform::from_translation(pos),
        PipeCoreVisual {
            route_targets: route_targets.clone(),
            phase,
            is_joint: true,
        },
    ));

    // Outer optical glass 90° elbow bulb
    commands.spawn((
        SceneRootEntity,
        Mesh3d(meshes.add(Sphere::new(outer_r).mesh().uv(28, 18))),
        MeshMaterial3d(glass_mat.clone()),
        Transform::from_translation(pos),
        PipeVisual {
            route_targets,
            base_color: color,
            glass_material: glass_mat,
            core_material: core_mat,
        },
    ));
}

fn spawn_subfolder_pips(
    commands: &mut Commands,
    base_pos: Vec3,
    base_size: f32,
    child_count: usize,
    accent: Color,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let pips = child_count.min(5);
    let pip_sz = 0.17f32;
    let gap = 0.25f32;
    let y = base_pos.y + base_size * 0.5 + 0.22;
    let mesh = meshes.add(Cuboid::new(pip_sz, pip_sz, pip_sz));
    let mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.14, 0.25),
        emissive: LinearRgba::from(accent) * 0.95,
        perceptual_roughness: 0.3,
        ..default()
    });
    for i in 0..pips {
        let x = base_pos.x + (i as f32 - (pips as f32 - 1.0) * 0.5) * gap;
        commands.spawn((
            SceneRootEntity,
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_xyz(x, y, base_pos.z),
        ));
    }
}

fn pipe_hitbox(start: Vec3, end: Vec3, pad: f32, kind: HitKind) -> HitTarget {
    let min = start.min(end) - Vec3::splat(pad);
    let max = start.max(end) + Vec3::splat(pad);
    HitTarget {
        kind,
        aabb_min: min,
        aabb_max: max,
    }
}

/* ---------------- Picking, Hover Highlight, Flip & Pipe Travel Systems ---------------- */

fn ray_aabb_hit(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = 1000.0f32;
    for axis in 0..3 {
        let d = dir[axis];
        if d.abs() < 1e-6 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (min[axis] - origin[axis]) * inv;
            let mut t2 = (max[axis] - origin[axis]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

pub fn pointer_pick_and_click_system(
    windows: Query<&Window>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut state: ResMut<VoxelWorldState>,
    pipes: Query<&PipeVisual>,
    edges: Query<&VoxelEdgeVisual>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if state.labyrinth_3d_active {
        return;
    }
    let Ok(window) = windows.get_single() else {
        return;
    };
    let Ok((camera, cam_gtf)) = cam_q.get_single() else {
        return;
    };

    // Handle active voxel click-hold directional snap (no free tumble — crisp 90° snap!)
    if let Some(mut drag) = state.voxel_drag.clone() {
        state.hover = None;
        update_pipe_highlights(&pipes, &mut materials, None, state.overlay_mode);
        update_edge_highlights(&edges, &mut materials, state.active_id, None, state.overlay_mode);

        if mouse_buttons.pressed(MouseButton::Left) && state.pipe_travel.is_none() {
            if !drag.snapped {
                if let Some(cur) = window.cursor_position() {
                    let delta = cur - drag.start_cursor;
                    let threshold = 22.0_f32;
                    if delta.x.abs() >= threshold || delta.y.abs() >= threshold {
                        let dir = if delta.y.abs() >= delta.x.abs() {
                            if delta.y < 0.0 {
                                CardinalDir::Up
                            } else {
                                CardinalDir::Down
                            }
                        } else if delta.x < 0.0 {
                            CardinalDir::Left
                        } else {
                            CardinalDir::Right
                        };
                        let next_face = next_face_for_swipe(drag.start_face, dir);
                        state.snap_to_face(next_face, 0.28);
                        drag.snapped = true;
                    }
                }
            }
            state.voxel_drag = Some(drag);
        } else {
            // Released: if user didn't drag past threshold, treat as a quick click (Front <-> Back)
            state.voxel_drag = None;
            if !drag.snapped {
                state.trigger_flip();
            }
        }
        return;
    }

    if state.ui_wants_pointer || state.pipe_travel.is_some() || state.is_panning {
        state.hover = None;
        update_pipe_highlights(&pipes, &mut materials, None, state.overlay_mode);
        update_edge_highlights(&edges, &mut materials, state.active_id, None, state.overlay_mode);
        return;
    }

    let Some(cursor_pos) = window.cursor_position() else {
        state.hover = None;
        update_pipe_highlights(&pipes, &mut materials, None, state.overlay_mode);
        update_edge_highlights(&edges, &mut materials, state.active_id, None, state.overlay_mode);
        return;
    };

    let Ok(ray) = camera.viewport_to_world(cam_gtf, cursor_pos) else {
        return;
    };
    let origin = ray.origin;
    let dir = *ray.direction;

    // Pick closest hit target
    let mut best_hit: Option<(f32, HitTarget)> = None;
    for ht in &state.hit_targets {
        if let Some(t) = ray_aabb_hit(origin, dir, ht.aabb_min, ht.aabb_max) {
            if best_hit.as_ref().map_or(true, |(bt, _)| t < *bt) {
                best_hit = Some((t, ht.clone()));
            }
        }
    }

    // 3D Viewport Context Menu trigger (automatically swaps between Right-Click & Middle-Click based on pan_mouse_button!)
    let ctx_target_from_hit = |bh: &Option<(f32, HitTarget)>, active_id: NodeId| -> ViewportContextTarget {
        match bh.as_ref().map(|(_, h)| &h.kind) {
            Some(HitKind::ActiveVoxel) => ViewportContextTarget::ActiveVoxel(active_id),
            Some(HitKind::NeighborVoxel { target_id, .. })
            | Some(HitKind::Pipe { target_id, .. }) => {
                ViewportContextTarget::NeighborVoxel(*target_id)
            }
            _ => ViewportContextTarget::Background,
        }
    };
    let open_ctx_now = match state.pan_mouse_button {
        crate::settings::PanMouseButton::Middle => mouse_buttons.just_pressed(MouseButton::Right),
        crate::settings::PanMouseButton::Right => mouse_buttons.just_pressed(MouseButton::Middle),
        crate::settings::PanMouseButton::MiddleOrRight => {
            if mouse_buttons.just_released(MouseButton::Right) {
                state
                    .pending_rmb_press
                    .take()
                    .map(|start| start.distance(cursor_pos) < 5.0)
                    .unwrap_or(false)
            } else {
                false
            }
        }
    };
    if open_ctx_now && state.tree.is_some() {
        state.viewport_context_menu = Some(ViewportContextMenuState {
            screen_pos: cursor_pos,
            target: ctx_target_from_hit(&best_hit, state.active_id),
        });
        return;
    }

    if mouse_buttons.just_pressed(MouseButton::Left) && !state.pan_hold_key_down {
        state.viewport_context_menu = None;
    }

    let Some((_, hit)) = best_hit else {
        state.hover = None;
        update_pipe_highlights(&pipes, &mut materials, None, state.overlay_mode);
        update_edge_highlights(&edges, &mut materials, state.active_id, None, state.overlay_mode);
        return;
    };

    let mut highlight_id = None;
    if let Some(ref tree) = state.tree {
        match &hit.kind {
            HitKind::ActiveVoxel => {
                let n = tree.node(state.active_id);
                state.hover = Some(HoverInfo {
                    title: format!("{} · {}", n.name, face_label(state.active_face)),
                    meta: format!(
                        "{} files · {} folders · {}",
                        format_number(n.total_file_count),
                        n.children.len(),
                        format_bytes(n.total_bytes)
                    ),
                    hint: "Click: flip Front ↔ Back · Hold & drag UP (Bottom) / DOWN (Top) / SIDE"
                        .to_string(),
                    screen_pos: cursor_pos,
                });
            }
            HitKind::Pipe {
                target_id,
                direction_label,
                ..
            }
            | HitKind::NeighborVoxel {
                target_id,
                direction_label,
                ..
            } => {
                let n = tree.node(*target_id);
                highlight_id = Some(*target_id);
                state.hover = Some(HoverInfo {
                    title: n.name.clone(),
                    meta: format!(
                        "{} files · {} folders · {}",
                        format_number(n.total_file_count),
                        n.children.len(),
                        format_bytes(n.total_bytes)
                    ),
                    hint: format!("{direction_label} · Click to follow 90° pipe"),
                    screen_pos: cursor_pos,
                });
            }
            HitKind::AboveRootParent { parent_path, label } => {
                state.hover = Some(HoverInfo {
                    title: format!("↓ Parent Above Root: {label}"),
                    meta: parent_path.display().to_string(),
                    hint: "Click to expand root down to this parent folder (drive roots prompt first)".to_string(),
                    screen_pos: cursor_pos,
                });
            }
        }
    }

    update_pipe_highlights(&pipes, &mut materials, highlight_id, state.overlay_mode);
    update_edge_highlights(&edges, &mut materials, state.active_id, highlight_id, state.overlay_mode);

    if mouse_buttons.just_pressed(MouseButton::Left) && !state.pan_hold_key_down {
        state.viewport_context_menu = None;
        state.follow_path_queue.clear();
        state.pending_arrival_face = None;
        match hit.kind {
            HitKind::ActiveVoxel => {
                state.rot_anim = None;
                state.voxel_drag = Some(VoxelDragState {
                    start_cursor: cursor_pos,
                    start_face: state.active_face,
                    snapped: false,
                });
            }
            HitKind::Pipe {
                target_id,
                waypoints,
                ..
            }
            | HitKind::NeighborVoxel {
                target_id,
                waypoints,
                ..
            } => {
                state.last_manual_nav_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or(0.0);
                let start_pan = state.camera_pan;
                state.pipe_travel = Some(PipeTravelAnim::new(target_id, waypoints, start_pan));
                state.target_camera_pan = Vec2::ZERO;
                state.rot_anim = None;
                state.voxel_drag = None;
            }
            HitKind::AboveRootParent { parent_path, .. } => {
                if !state.is_scanning {
                    state.pending_above_root_jump = Some(parent_path);
                }
            }
        }
    }
}

fn update_edge_highlights(
    edges: &Query<&VoxelEdgeVisual>,
    materials: &mut Assets<StandardMaterial>,
    active_id: NodeId,
    hovered_target: Option<NodeId>,
    overlay_mode: VoxelOverlayMode,
) {
    // When a 3D visual overlay (Size / Heat / Git) is active, animate_live_pipe_flow_system owns edge colors!
    if overlay_mode != VoxelOverlayMode::Standard {
        return;
    }
    for ev in edges.iter() {
        if let Some(mat) = materials.get_mut(&ev.material) {
            if hovered_target == Some(ev.node_id) {
                mat.emissive = LinearRgba::from(ev.base_color) * 2.2;
            } else if ev.node_id == active_id {
                mat.emissive = LinearRgba::from(ev.base_color) * 1.35;
            } else {
                mat.emissive = LinearRgba::from(ev.base_color) * 0.45;
            }
        }
    }
}

fn update_pipe_highlights(
    pipes: &Query<&PipeVisual>,
    materials: &mut Assets<StandardMaterial>,
    active_target: Option<NodeId>,
    overlay_mode: VoxelOverlayMode,
) {
    // When Size / Heat / Git overlay is active, keep outer glass crystal-clear & internal fluid color intact!
    if overlay_mode != VoxelOverlayMode::Standard {
        return;
    }
    for pv in pipes.iter() {
        let is_lit = active_target.map_or(false, |tid| pv.route_targets.contains(&tid));
        let lin = LinearRgba::from(pv.base_color);

        if let Some(glass) = materials.get_mut(&pv.glass_material) {
            if is_lit {
                glass.emissive = lin * 0.95 + LinearRgba::rgb(0.25, 0.30, 0.35);
                glass.specular_transmission = 0.78;
            } else {
                glass.emissive = lin * 0.22;
                glass.specular_transmission = 0.88;
            }
        }
        if let Some(core) = materials.get_mut(&pv.core_material) {
            if is_lit {
                core.emissive = lin * 3.4 + LinearRgba::rgb(0.8, 0.85, 0.95);
            } else {
                core.emissive = lin * 1.15;
            }
        }
    }
}

pub fn animate_voxel_and_pipe_travel_system(
    time: Res<Time>,
    mut state: ResMut<VoxelWorldState>,
    mut spinner_q: Query<
        &mut Transform,
        (
            With<ActiveVoxelSpinner>,
            Without<MainCamera>,
            Without<VoxelCubeBody>,
        ),
    >,
    mut cubes_q: Query<(&VoxelCubeBody, &mut Transform), Without<MainCamera>>,
    mut cam_q: Query<&mut Transform, With<MainCamera>>,
    pipes: Query<&PipeVisual>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if state.labyrinth_3d_active {
        return;
    }
    let dt = time.delta_secs();

    // Smooth Z-only zoom & XY straight-ahead pan
    let lerp_t = (dt * 14.0).min(1.0);
    state.camera_z += (state.target_camera_z - state.camera_z) * lerp_t;
    if state.is_panning {
        // Direct 1:1 locked feel while actively holding middle mouse button
        state.camera_pan = state.target_camera_pan;
    } else {
        state.camera_pan = state.camera_pan.lerp(state.target_camera_pan, lerp_t);
    }

    // 1. In-place Active Voxel Rotation Animation (180° SpinY or 6-Face Snap)
    if let Some(anim) = state.rot_anim.clone() {
        match anim {
            VoxelRotAnim::SpinY {
                start_angle,
                end_angle,
                target_face,
                mut elapsed,
                duration,
            } => {
                elapsed += dt;
                let t = (elapsed / duration).clamp(0.0, 1.0);
                let ease = if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
                };
                let angle = start_angle + (end_angle - start_angle) * ease;
                let rot = Quat::from_rotation_y(angle);
                state.voxel_rotation = rot;
                if let Ok(mut tf) = spinner_q.get_single_mut() {
                    tf.rotation = rot;
                }
                if t >= 1.0 {
                    state.voxel_rotation = face_upright_rotation(target_face);
                    if let Ok(mut tf) = spinner_q.get_single_mut() {
                        tf.rotation = state.voxel_rotation;
                    }
                    state.rot_anim = None;
                } else {
                    state.rot_anim = Some(VoxelRotAnim::SpinY {
                        start_angle,
                        end_angle,
                        target_face,
                        elapsed,
                        duration,
                    });
                }
            }
            VoxelRotAnim::Snap {
                start,
                end,
                target_face,
                mut elapsed,
                duration,
            } => {
                elapsed += dt;
                let t = (elapsed / duration).clamp(0.0, 1.0);
                let ease = 1.0 - (1.0 - t).powi(3);
                let rot = start.slerp(end, ease);
                state.voxel_rotation = rot;
                if let Ok(mut tf) = spinner_q.get_single_mut() {
                    tf.rotation = rot;
                }
                if t >= 1.0 {
                    state.voxel_rotation = face_upright_rotation(target_face);
                    if let Ok(mut tf) = spinner_q.get_single_mut() {
                        tf.rotation = state.voxel_rotation;
                    }
                    state.rot_anim = None;
                } else {
                    state.rot_anim = Some(VoxelRotAnim::Snap {
                        start,
                        end,
                        target_face,
                        elapsed,
                        duration,
                    });
                }
            }
        }
    }

    // 2. Keep all cubes flush at scale 1.0 on z=0.0 and camera dead straight-on (0°)
    // so every 6-sided face stays razor-sharp and every 90° pipe stays 100% rigidly docked!
    for (cube, mut tf) in cubes_q.iter_mut() {
        tf.scale = Vec3::ONE;
        tf.translation = cube.base_pos;
    }

    // 3. Camera Rides Strictly Along 90° Pipe Segments (always facing straight ahead!)
    if let Some(mut travel) = state.pipe_travel.clone() {
        travel.elapsed += dt;
        let t = (travel.elapsed / travel.duration).clamp(0.0, 1.0);
        let xy = travel.sample_xy(t);
        let pan_decay = (1.0 - t).powi(3);
        let pos_xy = xy + travel.start_pan * pan_decay;

        update_pipe_highlights(&pipes, &mut materials, Some(travel.target_id), state.overlay_mode);

        if let Ok(mut cam_tf) = cam_q.get_single_mut() {
            cam_tf.translation = Vec3::new(pos_xy.x, pos_xy.y, state.camera_z);
            cam_tf.rotation = Quat::IDENTITY;
        }

        if t >= 1.0 {
            let dest = travel.target_id;
            state.pipe_travel = None;
            state.set_active_immediate(dest);
        } else {
            state.pipe_travel = Some(travel);
        }
    } else if let Ok(mut cam_tf) = cam_q.get_single_mut() {
        cam_tf.translation = Vec3::new(state.camera_pan.x, state.camera_pan.y, state.camera_z);
        cam_tf.rotation = Quat::IDENTITY;
    }
}

/// Spawns and animates the live 3D VEXPL Brand Hero Trio (3 clean hollow glowing wireframe voxels
/// with crisp upward-phasing holographic code/file sheets dissolving smoothly into fine particles,
/// connected by a rigidly docked refractive 90° mint glass T-pipe and streaming HDR data pulses).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn onboarding_hero_system(
    mut commands: Commands,
    time: Res<Time>,
    mut state: ResMut<VoxelWorldState>,
    tex_cache: Res<VoxelTextureCache>,
    hero_entities: Query<Entity, With<OnboardingHeroEntity>>,
    mut rig_q: Query<
        (&OnboardingHeroRig, &mut Transform),
        (
            Without<OnboardingPulsePacket>,
            Without<OnboardingHoloItem>,
            Without<OnboardingVoxelParticle>,
        ),
    >,
    mut pulses_q: Query<
        (&OnboardingPulsePacket, &mut Transform),
        (
            Without<OnboardingHeroRig>,
            Without<OnboardingHoloItem>,
            Without<OnboardingVoxelParticle>,
        ),
    >,
    mut holo_q: Query<
        (&OnboardingHoloItem, &mut Transform),
        (
            Without<OnboardingHeroRig>,
            Without<OnboardingPulsePacket>,
            Without<OnboardingVoxelParticle>,
        ),
    >,
    mut particles_q: Query<
        (&OnboardingVoxelParticle, &mut Transform),
        (
            Without<OnboardingHeroRig>,
            Without<OnboardingPulsePacket>,
            Without<OnboardingHoloItem>,
        ),
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let want_hero = state.tree.is_none();
    if !want_hero {
        for e in hero_entities.iter() {
            commands.entity(e).despawn_recursive();
        }
        return;
    }

    // Center the 3D Hero Trio in the open left half of the viewport, angled squarely toward the camera
    // so perspective foreshortening never makes it look cock-eyed.
    let base_pos = Vec3::new(-2.85, 0.05, 0.6);
    let base_yaw = (2.85_f32 / (DEFAULT_CAMERA_Z - 0.6)).atan();

    if hero_entities.is_empty() {
        let cyan = Color::srgb_u8(125, 211, 252); // VEXPL Ice Sky Blue #7DD3FC
        let mint = Color::srgb_u8(127, 227, 181); // VEXPL Luminous Mint #7FE3B5 (pipe accent)
        let ice_white = Color::srgb_u8(239, 247, 255);

        let voxel_blue_mat = materials.add(StandardMaterial {
            base_color: cyan,
            emissive: LinearRgba::from(cyan) * 1.45,
            perceptual_roughness: 0.25,
            metallic: 0.3,
            ..default()
        });

        // Cohesive VEXPL-brand 2-tone particle materials (Sky Cyan + Luminous Mint + Ice White)
        let spark_mats = [
            materials.add(StandardMaterial {
                base_color: cyan,
                emissive: LinearRgba::from(cyan) * 3.0,
                ..default()
            }),
            materials.add(StandardMaterial {
                base_color: mint,
                emissive: LinearRgba::from(mint) * 3.2,
                ..default()
            }),
            materials.add(StandardMaterial {
                base_color: ice_white,
                emissive: LinearRgba::from(ice_white) * 2.6,
                ..default()
            }),
        ];

        // 3 razor-sharp rendered holographic code/file textures (main.rs, workspace/, voxel.toml)
        let holo_texs = [
            tex_cache.render_holo_card(0, &mut images),
            tex_cache.render_holo_card(1, &mut images),
            tex_cache.render_holo_card(2, &mut images),
        ];

        // All 3 cubes share identical size (1.56) and parallel alignment — matching the VEXPL icon
        let size = 1.56_f32;
        let half = size * 0.5; // 0.78
        let t_edge = 0.125_f32;
        let ex = meshes.add(Cuboid::new(size + t_edge, t_edge, t_edge));
        let ey = meshes.add(Cuboid::new(t_edge, size + t_edge, t_edge));
        let ez = meshes.add(Cuboid::new(t_edge, t_edge, size + t_edge));

        // Clean flat quad for the crisp holographic code/file plane + pinpoint cube for micro-sparks
        let holo_quad = meshes.add(Rectangle::new(0.96, 0.96));
        let particle_mesh = meshes.add(Cuboid::new(1.0, 1.0, 1.0));

        let glass_mat = make_glass_pipe_material(mint, &mut materials);
        let core_pipe_mat = make_inner_core_material(mint, &mut materials);
        let flange_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.12, 0.18, 0.26),
            metallic: 0.92,
            perceptual_roughness: 0.18,
            ..default()
        });

        let pulse_mesh = meshes.add(Cuboid::new(0.125, 0.125, 0.125));
        let pulse_mat_mint = materials.add(StandardMaterial {
            base_color: Color::srgb(0.88, 1.0, 0.95),
            emissive: LinearRgba::from(mint) * 4.4,
            ..default()
        });
        let pulse_mat_cyan = materials.add(StandardMaterial {
            base_color: Color::srgb(0.88, 0.97, 1.0),
            emissive: LinearRgba::from(cyan) * 4.4,
            ..default()
        });

        let parent_pos = Vec3::new(0.0, -1.70, 0.0);
        let left_child_pos = Vec3::new(-1.82, 1.56, 0.0);
        let right_child_pos = Vec3::new(1.82, 1.56, 0.0);

        // Exact pipe endpoints locked to the centers of the parent top face and child bottom faces
        let p_top = Vec3::new(0.0, parent_pos.y + half, 0.0); // (0.0, -0.92, 0.0)
        let p_junc = Vec3::new(0.0, 0.02, 0.0);
        let p_left_elbow = Vec3::new(-1.82, 0.02, 0.0);
        let p_right_elbow = Vec3::new(1.82, 0.02, 0.0);
        let p_left_bot = Vec3::new(-1.82, left_child_pos.y - half, 0.0); // (-1.82, 0.78, 0.0)
        let p_right_bot = Vec3::new(1.82, right_child_pos.y - half, 0.0); // (1.82, 0.78, 0.0)

        commands
            .spawn((
                OnboardingHeroEntity,
                OnboardingHeroRig { base_pos, base_yaw },
                Transform::from_translation(base_pos)
                    .with_rotation(Quat::from_euler(EulerRot::YXZ, base_yaw, 0.15, 0.0)),
                Visibility::default(),
            ))
            .with_children(|rig| {
                // 1. Spawn the 3 clean hollow glowing wireframe VEXPL voxels
                for (idx, pos) in [parent_pos, left_child_pos, right_child_pos]
                    .into_iter()
                    .enumerate()
                {
                    let node_seed = (idx as f32) * 0.33;
                    rig.spawn((Transform::from_translation(pos), Visibility::default()))
                        .with_children(|cube| {
                            // 12 crisp architectural edges in pure, slightly deeper VEXPL blue (pipe stays green!)
                            for &sy in &[-half, half] {
                                for &sz in &[-half, half] {
                                    cube.spawn((
                                        Mesh3d(ex.clone()),
                                        MeshMaterial3d(voxel_blue_mat.clone()),
                                        Transform::from_xyz(0.0, sy, sz),
                                    ));
                                }
                            }
                            for &sx in &[-half, half] {
                                for &sz in &[-half, half] {
                                    cube.spawn((
                                        Mesh3d(ey.clone()),
                                        MeshMaterial3d(voxel_blue_mat.clone()),
                                        Transform::from_xyz(sx, 0.0, sz),
                                    ));
                                }
                            }
                            for &sx in &[-half, half] {
                                for &sy in &[-half, half] {
                                    cube.spawn((
                                        Mesh3d(ez.clone()),
                                        MeshMaterial3d(voxel_blue_mat.clone()),
                                        Transform::from_xyz(sx, sy, 0.0),
                                    ));
                                }
                            }

                            // 1a. ONLY 2 clean, centered, non-overlapping holographic code/file sheets per voxel!
                            // Spaced 0.5 phase apart so one glides cleanly up as the other phases out at the top.
                            for slot in 0..2usize {
                                let tex = holo_texs[(idx + slot) % holo_texs.len()].clone();
                                let tint = if (idx + slot) % 2 == 0 {
                                    LinearRgba::from(cyan)
                                } else {
                                    LinearRgba::from(mint)
                                };
                                let mat = materials.add(StandardMaterial {
                                    base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
                                    base_color_texture: Some(tex),
                                    emissive: tint * 0.45,
                                    alpha_mode: AlphaMode::Blend,
                                    unlit: true,
                                    cull_mode: None,
                                    ..default()
                                });
                                let z_off = if slot == 0 { 0.04 } else { -0.04 };
                                cube.spawn((
                                    OnboardingHoloItem {
                                        phase: (node_seed + slot as f32 * 0.50).fract(),
                                        speed: 0.16,
                                        material: mat.clone(),
                                        tint,
                                    },
                                    Mesh3d(holo_quad.clone()),
                                    MeshMaterial3d(mat),
                                    Transform::from_xyz(0.0, 0.0, z_off),
                                ));
                            }

                            // 1b. 10 delicate, pinpoint luminous cyan/mint particles lifting off the dissolving top edge!
                            for pi in 0..10usize {
                                let fi = pi as f32;
                                let h1 = ((fi * 17.31 + idx as f32 * 53.7).sin() * 43758.5453)
                                    .fract()
                                    .abs();
                                let h2 = ((fi * 41.19 + idx as f32 * 29.3).sin() * 24634.6345)
                                    .fract()
                                    .abs();
                                let h3 = ((fi * 73.07 + idx as f32 * 13.9).sin() * 19384.2134)
                                    .fract()
                                    .abs();
                                // Spawn cleanly across the upper plane of the fading hologram
                                let sx = (h1 - 0.5) * 0.78;
                                let sz = (h2 - 0.5) * 0.36;
                                let sy = 0.24 + h3 * 0.22;
                                let drift_x = (h1 - 0.5) * 0.24;
                                let drift_z = (h2 - 0.5) * 0.18;
                                let p_mat = spark_mats[(pi + idx) % spark_mats.len()].clone();
                                cube.spawn((
                                    OnboardingVoxelParticle {
                                        start_pos: Vec3::new(sx, sy, sz),
                                        drift_dir: Vec2::new(drift_x, drift_z),
                                        phase: (fi / 10.0 + node_seed).fract(),
                                        speed: 0.24 + h3 * 0.14,
                                        rise_height: 0.58 + h1 * 0.34,
                                        base_size: 0.015 + h2 * 0.011,
                                    },
                                    Mesh3d(particle_mesh.clone()),
                                    MeshMaterial3d(p_mat),
                                    Transform::from_xyz(sx, sy, sz)
                                        .with_scale(Vec3::splat(0.001)),
                                ));
                            }
                        });
                }

                // 2. Refractive translucent luminous mint 90° T-pipe (rigidly docked to all 3 voxels!)
                let segments = [
                    (p_top, p_junc),
                    (p_left_elbow, p_right_elbow),
                    (p_left_elbow, p_left_bot),
                    (p_right_elbow, p_right_bot),
                ];
                for (a, b) in segments {
                    let delta = b - a;
                    let len = delta.length();
                    let mid = (a + b) * 0.5;
                    let rot = Quat::from_rotation_arc(Vec3::Y, delta / len);
                    rig.spawn((
                        Mesh3d(meshes.add(Cylinder::new(0.044, len).mesh().resolution(16))),
                        MeshMaterial3d(core_pipe_mat.clone()),
                        Transform::from_translation(mid).with_rotation(rot),
                    ));
                    rig.spawn((
                        Mesh3d(meshes.add(Cylinder::new(0.155, len).mesh().resolution(28))),
                        MeshMaterial3d(glass_mat.clone()),
                        Transform::from_translation(mid).with_rotation(rot),
                    ));
                }

                // Glass elbows, T-junction & machined docking collars
                let joint_glass = meshes.add(Sphere::new(0.182).mesh().uv(24, 16));
                let joint_core = meshes.add(Sphere::new(0.066).mesh().uv(16, 12));
                for pt in [p_junc, p_left_elbow, p_right_elbow] {
                    rig.spawn((
                        Mesh3d(joint_glass.clone()),
                        MeshMaterial3d(glass_mat.clone()),
                        Transform::from_translation(pt),
                    ));
                    rig.spawn((
                        Mesh3d(joint_core.clone()),
                        MeshMaterial3d(core_pipe_mat.clone()),
                        Transform::from_translation(pt),
                    ));
                }
                let ring_mesh = meshes.add(Cylinder::new(0.22, 0.085).mesh().resolution(24));
                for pt in [p_top, p_left_bot, p_right_bot] {
                    rig.spawn((
                        Mesh3d(ring_mesh.clone()),
                        MeshMaterial3d(flange_mat.clone()),
                        Transform::from_translation(pt),
                    ));
                }

                // 3. Streaming HDR data packets riding dead-center inside the glass T-pipe!
                for i in 0..6 {
                    let branch = if i % 2 == 0 { -1.0 } else { 1.0 };
                    let phase = (i as f32) / 6.0;
                    rig.spawn((
                        OnboardingPulsePacket { branch, phase },
                        Mesh3d(pulse_mesh.clone()),
                        MeshMaterial3d(if i % 2 == 0 {
                            pulse_mat_mint.clone()
                        } else {
                            pulse_mat_cyan.clone()
                        }),
                        Transform::from_translation(p_top),
                    ));
                }
            });
    }

    // Smooth, dignified whole-rig hover & symmetrical showcase sway — PLUS a crisp cinematic SWOOSH
    // from left (-2.85) straight into dead-center (0.0) when scanning the workspace for the first time!
    let t = time.elapsed_secs();
    let dt = time.delta_secs();
    let scanning_first = state.is_scanning && state.tree.is_none();
    if scanning_first {
        state.onboarding_swoosh = (state.onboarding_swoosh + dt / 0.62).clamp(0.0, 1.0);
    } else {
        state.onboarding_swoosh = (state.onboarding_swoosh - dt * 2.4).clamp(0.0, 1.0);
    }
    let s = state.onboarding_swoosh;
    // Quintic ease-out swoosh curve + dynamic banking roll during the lateral glide!
    let swoosh_ease = 1.0 - (1.0 - s).powi(4);
    let bank_roll = -(s * std::f32::consts::PI).sin() * 0.14;
    let center_pos = Vec3::new(0.0, 0.22, 1.15);

    for (rig, mut tf) in rig_q.iter_mut() {
        let bob = (t * 1.05).sin() * 0.08;
        let anchor = rig.base_pos.lerp(center_pos, swoosh_ease);
        // Subtle upward arc during the swoosh so the glide feels buoyant & cinematic
        let arc_y = (s * std::f32::consts::PI).sin() * 0.28;
        tf.translation = anchor + Vec3::new(0.0, bob + arc_y, 0.0);

        let cur_base_yaw = rig.base_yaw * (1.0 - swoosh_ease);
        let sway_amp = 0.22 * (1.0 - 0.35 * swoosh_ease);
        let yaw = cur_base_yaw + (t * (0.42 + 0.35 * swoosh_ease)).sin() * sway_amp;
        let pitch = 0.15 + (t * 0.34).cos() * 0.04;
        tf.rotation = Quat::from_euler(EulerRot::YXZ, yaw, pitch, bank_roll);
    }

    // Subtle energy boost during active first-time scanning
    let scan_boost = 1.0 + 0.75 * swoosh_ease;

    // Animate crisp holographic code/file sheets gliding calmly upward with true smooth alpha phasing!
    for (item, mut tf) in holo_q.iter_mut() {
        let u = (t * item.speed * scan_boost + item.phase).fract();
        let y = -0.34 + u * 0.72; // clean centered upward glide strictly inside the hollow voxel
        tf.translation.y = y;

        // Smooth alpha fade-in at bottom, crisp readable hold in center, smooth fade-out at top
        let alpha = if u < 0.24 {
            let p = u / 0.24;
            p * p * (3.0 - 2.0 * p)
        } else if u > 0.70 {
            let p = (u - 0.70) / 0.30;
            let f = (1.0 - p).max(0.0);
            f * f * (3.0 - 2.0 * f)
        } else {
            1.0
        };
        if let Some(mat) = materials.get_mut(&item.material) {
            mat.base_color = Color::srgba(1.0, 1.0, 1.0, alpha * 0.92);
            mat.emissive = item.tint * (alpha * (0.48 + 0.24 * swoosh_ease));
        }
        // Maintain clean undistorted aspect ratio (tiny dignified scale-in only)
        let sc = 0.88 + 0.12 * alpha;
        tf.scale = Vec3::splat(sc);
    }

    // Animate 10 delicate pinpoint cyan/mint sparks lifting softly off the top and evaporating cleanly
    for (pt, mut tf) in particles_q.iter_mut() {
        let u = (t * pt.speed * scan_boost + pt.phase).fract();
        let ease_out = 1.0 - (1.0 - u).powi(2);
        let drift_sway = (t * 1.6 + pt.phase * 9.0).sin() * 0.03 * u;
        tf.translation = Vec3::new(
            pt.start_pos.x + pt.drift_dir.x * ease_out + drift_sway,
            pt.start_pos.y + pt.rise_height * u,
            pt.start_pos.z + pt.drift_dir.y * ease_out,
        );
        tf.rotation = Quat::from_euler(
            EulerRot::XYZ,
            t * 1.2 + pt.phase * 4.0,
            t * 1.5 + pt.phase * 3.0,
            0.0,
        );
        let env = if u < 0.18 {
            u / 0.18
        } else {
            ((1.0 - u) / 0.82).powf(1.5)
        };
        tf.scale = Vec3::splat((pt.base_size * env).max(0.0001));
    }

    // Animate in-pipe light pulses along exact local T-pipe coordinates (accelerates smoothly when scanning!)
    let pipe_speed = 0.42 + 0.46 * swoosh_ease;
    for (pkt, mut tf) in pulses_q.iter_mut() {
        let u = (t * pipe_speed + pkt.phase).fract();
        // Path in rig local space:
        // (0, -0.92) -> (0, 0.02) [0.94] -> (branch*1.82, 0.02) [1.82] -> (branch*1.82, 0.78) [0.76]
        // Total = 3.52
        let d = u * 3.52;
        let local = if d < 0.94 {
            Vec3::new(0.0, -0.92 + d, 0.0)
        } else if d < 2.76 {
            let s = d - 0.94;
            Vec3::new(pkt.branch * s, 0.02, 0.0)
        } else {
            let s = d - 2.76;
            Vec3::new(pkt.branch * 1.82, 0.02 + s, 0.0)
        };
        tf.translation = local;
        tf.rotation = Quat::from_rotation_z(t * 2.4 + pkt.phase * 6.0);
        let scale = 0.80 + 0.28 * (t * 5.0 + pkt.phase * 12.0).sin().abs();
        tf.scale = Vec3::splat(scale);
    }
}

/// Spawns & animates live HDR comet-tail data pulses gliding inside the 90° translucent glass pipes,
/// pulses heated voxel edges smoothly, and projects active 3D voxel callouts into screen coordinates.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn animate_live_pipe_flow_system(
    mut commands: Commands,
    time: Res<Time>,
    mut state: ResMut<VoxelWorldState>,
    mut tex_cache: ResMut<VoxelTextureCache>,
    mut orbs_q: Query<
        (Entity, &mut LivePipeFlowOrb, &mut Transform),
        (Without<PipeCoreVisual>, Without<VoxelLiquidMeniscus>),
    >,
    mut pipe_cores_q: Query<
        (&PipeCoreVisual, &mut Transform),
        (Without<LivePipeFlowOrb>, Without<VoxelLiquidMeniscus>),
    >,
    pipes_q: Query<&PipeVisual>,
    mut meniscus_q: Query<
        (&VoxelLiquidMeniscus, &mut Transform, &mut Visibility),
        (Without<LivePipeFlowOrb>, Without<PipeCoreVisual>),
    >,
    edges_q: Query<&VoxelEdgeVisual>,
    faces_q: Query<&VoxelFaceVisual>,
    added_faces_q: Query<(), Added<VoxelFaceVisual>>,
    cam_q: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let dt = time.delta_secs();
    let t = time.elapsed_secs();

    // 1. Spawn any ready PendingPipePulse comet orbs (staggered cleanly via delay)
    if !state.pending_pipe_pulses.is_empty() && state.tree.is_some() {
        let mut remaining = Vec::new();
        let queued = std::mem::take(&mut state.pending_pipe_pulses);
        let orb_mesh = meshes.add(Cuboid::new(0.145, 0.145, 0.145));
        for mut p in queued {
            p.delay -= dt;
            if p.delay > 0.0 {
                remaining.push(p);
                continue;
            }
            if p.waypoints.len() < 2 {
                continue;
            }
            let mut seg_lengths = Vec::with_capacity(p.waypoints.len() - 1);
            let mut total_len = 0.0_f32;
            for w in p.waypoints.windows(2) {
                let d = w[0].distance(w[1]);
                seg_lengths.push(d);
                total_len += d;
            }
            if total_len < 0.05 {
                continue;
            }
            let col = Color::srgb_u8(p.rgb[0], p.rgb[1], p.rgb[2]);
            let mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.95, 0.99, 1.0),
                emissive: LinearRgba::from(col) * p.glow_mult,
                ..default()
            });
            let start = p.waypoints[0];
            let duration = (0.48 + total_len * 0.068).clamp(0.48, 1.45);
            commands.spawn((
                SceneRootEntity,
                LivePipeFlowOrb {
                    waypoints: p.waypoints,
                    seg_lengths,
                    total_len,
                    elapsed: 0.0,
                    duration,
                    scale_mult: p.scale_mult,
                },
                Mesh3d(orb_mesh.clone()),
                MeshMaterial3d(mat),
                Transform::from_xyz(start.x, start.y, 0.0),
            ));
        }
        state.pending_pipe_pulses = remaining;
    }

    // 2. Advance live pipe comet orbs along their 90° orthogonal glass pipes
    for (ent, mut orb, mut tf) in orbs_q.iter_mut() {
        orb.elapsed += dt;
        let u = (orb.elapsed / orb.duration).clamp(0.0, 1.0);
        if u >= 1.0 {
            commands.entity(ent).despawn();
            continue;
        }
        let ease = u * u * (3.0 - 2.0 * u);
        let mut target_d = ease * orb.total_len;
        let mut pos = orb.waypoints[0];
        for (i, &seg) in orb.seg_lengths.iter().enumerate() {
            if target_d <= seg || i + 1 == orb.seg_lengths.len() {
                let f = if seg > 0.0001 {
                    (target_d / seg).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                pos = orb.waypoints[i].lerp(orb.waypoints[i + 1], f);
                break;
            }
            target_d -= seg;
        }
        tf.translation = Vec3::new(pos.x, pos.y, 0.0);
        tf.rotation = Quat::from_rotation_z(t * 3.8);
        let env = (u * 8.0).min(1.0).min(((1.0 - u) * 8.0).min(1.0));
        tf.scale = Vec3::splat(((0.72 + 0.35 * env) * orb.scale_mult).max(0.01));
    }

    // 3. Smoothly decay voxel activity heat & render active 3D search or visual overlay illumination
    let has_search_hl = !state.search_highlighted_nodes.is_empty();
    let search_dirty = state.search_highlights_dirty;
    let overlay_mode = state.overlay_mode;
    let has_overlay = overlay_mode != VoxelOverlayMode::Standard;
    let wanted_overlay_tag = match overlay_mode {
        VoxelOverlayMode::Standard => 0u8,
        VoxelOverlayMode::Git => 1u8,
        VoxelOverlayMode::Size => 2u8,
        VoxelOverlayMode::Heat => 3u8,
    };
    let overlay_dirty = state.overlay_dirty
        || (has_overlay
            && !added_faces_q.is_empty()
            && tex_cache.current_overlay_tag() != wanted_overlay_tag);
    if !state.node_heat.is_empty() || has_search_hl || search_dirty || has_overlay || overlay_dirty {
        let mut cooled_nodes = Vec::new();
        for (&nid, (heat, _)) in state.node_heat.iter_mut() {
            *heat -= dt * 0.22;
            if *heat <= 0.01 {
                cooled_nodes.push(nid);
            }
        }
        let srgb = state.search_highlight_rgb;
        let scol = LinearRgba::from(Color::srgb_u8(srgb[0], srgb[1], srgb[2]));
        let search_pulse = 0.72 + 0.28 * (t * 4.2).sin().abs();
        let overlay_pulse = 0.80 + 0.20 * (t * 3.1).sin().abs();

        for ev in edges_q.iter() {
            let Some(mat) = materials.get_mut(&ev.material) else {
                continue;
            };
            if let Some(&(heat, rgb)) = state.node_heat.get(&ev.node_id) {
                if heat > 0.01 {
                    let hcol = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                    let pulse = 0.75 + 0.25 * (t * 7.0).sin().abs();
                    mat.emissive = LinearRgba::from(ev.base_color) * (1.0 - heat * 0.5)
                        + hcol * (heat * 3.4 * pulse);
                    continue;
                }
            }
            if has_search_hl {
                if state.search_highlighted_nodes.contains_key(&ev.node_id) {
                    mat.emissive = scol * (2.6 * search_pulse);
                } else if state.search_ancestor_nodes.contains(&ev.node_id) {
                    mat.emissive = LinearRgba::from(ev.base_color) * 0.7 + scol * 0.85;
                } else {
                    mat.emissive = LinearRgba::from(ev.base_color) * 0.32;
                }
                continue;
            }
            match overlay_mode {
                VoxelOverlayMode::Git => {
                    if let Some(&(staged, total)) = state.git_node_status.get(&ev.node_id) {
                        if total > 0 {
                            let rgb = if staged == total {
                                [52, 211, 153] // staged-only emerald
                            } else {
                                [251, 191, 36] // dirty amber
                            };
                            let col = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                            mat.emissive = col * (2.35 * overlay_pulse);
                        } else {
                            mat.emissive = LinearRgba::from(ev.base_color) * 0.36;
                        }
                    } else {
                        mat.emissive = LinearRgba::from(ev.base_color) * 0.36;
                    }
                }
                VoxelOverlayMode::Size => {
                    let fill = state.node_size_norm.get(&ev.node_id).copied().unwrap_or(0.08);
                    let rgb = size_volume_rgb(fill);
                    let col = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                    let wave = 0.88 + 0.12 * (t * 2.3 + ev.node_id as f32).sin();
                    mat.emissive = col * ((0.85 + fill * 1.35) * wave);
                }
                VoxelOverlayMode::Heat => {
                    let temp = state.node_thermal_temp.get(&ev.node_id).copied().unwrap_or(0.08);
                    let rgb = thermal_flir_rgb(temp);
                    let col = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                    let pulse = 0.85 + 0.15 * (t * (2.2 + temp * 3.5) + ev.node_id as f32).sin().abs();
                    mat.emissive = col * ((0.70 + temp * 2.1) * pulse);
                }
                VoxelOverlayMode::Standard => {
                    if search_dirty || overlay_dirty || state.node_heat.contains_key(&ev.node_id) {
                        mat.emissive = LinearRgba::from(ev.base_color);
                    }
                }
            }
        }
        for nid in cooled_nodes {
            state.node_heat.remove(&nid);
        }
        state.search_highlights_dirty = false;
    }

    // 3-pipe. Animate INTERNAL fluid volume & glow inside the fixed-diameter glass pipes!
    // Outer glass tube diameter NEVER changes — only the internal fluid column fills, ripples & lights up!
    let pipe_lerp = (dt * 7.0).min(1.0);
    for (core, mut tf) in pipe_cores_q.iter_mut() {
        let target_rad = match overlay_mode {
            VoxelOverlayMode::Standard => 1.0_f32,
            VoxelOverlayMode::Size => {
                let fill = core
                    .route_targets
                    .iter()
                    .filter_map(|nid| state.node_size_norm.get(nid).copied())
                    .fold(0.05_f32, f32::max);
                // Fills inside the fixed glass container from 0.55 trickle up to 4.45 (~85% of hollow glass bore!)
                let slosh = 0.08 * (t * 2.5 + core.phase).sin();
                (0.55 + fill * 3.85 + slosh).clamp(0.45, 4.65)
            }
            VoxelOverlayMode::Heat => {
                let temp = core
                    .route_targets
                    .iter()
                    .filter_map(|nid| state.node_thermal_temp.get(nid).copied())
                    .fold(0.05_f32, f32::max);
                let shimmer = 0.10 * (t * (2.0 + temp * 3.2) + core.phase).sin();
                (0.75 + temp * 3.15 + shimmer).clamp(0.55, 4.25)
            }
            VoxelOverlayMode::Git => {
                let dirty = core.route_targets.iter().any(|nid| {
                    state
                        .git_node_status
                        .get(nid)
                        .map(|&(_, tot)| tot > 0)
                        .unwrap_or(false)
                });
                if dirty {
                    3.65 + 0.12 * (t * 3.0 + core.phase).sin()
                } else {
                    0.45
                }
            }
        };
        let cur_x = tf.scale.x + (target_rad - tf.scale.x) * pipe_lerp;
        if core.is_joint {
            // Joint inner sphere radius is 0.34*r vs cylinder inner 0.27*r; keep inside 1.36*r outer glass bulb!
            let js = (cur_x * 0.78).clamp(0.45, 3.60);
            tf.scale = Vec3::splat(js);
        } else {
            tf.scale = Vec3::new(cur_x, 1.0, cur_x);
        }
    }

    // Color-match the internal pipe fluid & make outer glass crystal-clear so the inner fluid column pops!
    if has_overlay || overlay_dirty {
        for pv in pipes_q.iter() {
            match overlay_mode {
                VoxelOverlayMode::Standard => {
                    let lin = LinearRgba::from(pv.base_color);
                    let glass_tint = Color::linear_rgb(
                        0.55 + lin.red * 0.45,
                        0.55 + lin.green * 0.45,
                        0.55 + lin.blue * 0.45,
                    );
                    if let Some(cm) = materials.get_mut(&pv.core_material) {
                        cm.base_color = Color::srgb(0.92, 0.98, 1.0);
                        cm.emissive = lin * 2.4;
                    }
                    if let Some(gm) = materials.get_mut(&pv.glass_material) {
                        gm.base_color = glass_tint;
                        gm.alpha_mode = AlphaMode::Opaque;
                        gm.specular_transmission = 0.88;
                        gm.attenuation_color = pv.base_color;
                        gm.emissive = lin * 0.22;
                    }
                }
                VoxelOverlayMode::Size => {
                    let fill = pv
                        .route_targets
                        .iter()
                        .filter_map(|nid| state.node_size_norm.get(nid).copied())
                        .fold(0.06_f32, f32::max);
                    let rgb = size_volume_rgb(fill);
                    let lin = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                    if let Some(cm) = materials.get_mut(&pv.core_material) {
                        cm.base_color = Color::srgb_u8(rgb[0], rgb[1], rgb[2]);
                        cm.emissive = lin * (1.75 + fill * 1.55);
                    }
                    // Crystal-clear transparent outer glass cylinder so you SEE the internal liquid volume clearly!
                    if let Some(gm) = materials.get_mut(&pv.glass_material) {
                        gm.base_color = Color::srgba(0.82, 0.95, 1.0, 0.18);
                        gm.alpha_mode = AlphaMode::Blend;
                        gm.specular_transmission = 0.0;
                        gm.emissive = LinearRgba::rgb(0.04, 0.11, 0.18);
                    }
                }
                VoxelOverlayMode::Heat => {
                    let temp = pv
                        .route_targets
                        .iter()
                        .filter_map(|nid| state.node_thermal_temp.get(nid).copied())
                        .fold(0.08_f32, f32::max);
                    let rgb = thermal_flir_rgb(temp);
                    let lin = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                    if let Some(cm) = materials.get_mut(&pv.core_material) {
                        cm.base_color = Color::srgb_u8(rgb[0], rgb[1], rgb[2]);
                        cm.emissive = lin * (1.25 + temp * 2.55);
                    }
                    if let Some(gm) = materials.get_mut(&pv.glass_material) {
                        gm.base_color = Color::srgba(
                            rgb[0] as f32 / 255.0,
                            rgb[1] as f32 / 255.0,
                            rgb[2] as f32 / 255.0,
                            0.22,
                        );
                        gm.alpha_mode = AlphaMode::Blend;
                        gm.specular_transmission = 0.0;
                        gm.emissive = lin * (0.12 + temp * 0.25);
                    }
                }
                VoxelOverlayMode::Git => {
                    let mut any_dirty = false;
                    let mut all_staged = true;
                    for nid in &pv.route_targets {
                        if let Some(&(st, tot)) = state.git_node_status.get(nid) {
                            if tot > 0 {
                                any_dirty = true;
                                if st < tot {
                                    all_staged = false;
                                }
                            }
                        }
                    }
                    let (rgb, cmult, galpha, gmult) = if any_dirty {
                        let c = if all_staged { [52, 211, 153] } else { [251, 191, 36] };
                        (c, 2.75, 0.24, 0.30)
                    } else {
                        ([51, 65, 85], 0.35, 0.14, 0.04)
                    };
                    let lin = LinearRgba::from(Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                    if let Some(cm) = materials.get_mut(&pv.core_material) {
                        cm.base_color = Color::srgb_u8(rgb[0], rgb[1], rgb[2]);
                        cm.emissive = lin * cmult;
                    }
                    if let Some(gm) = materials.get_mut(&pv.glass_material) {
                        gm.base_color = Color::srgba(
                            rgb[0] as f32 / 255.0,
                            rgb[1] as f32 / 255.0,
                            rgb[2] as f32 / 255.0,
                            galpha,
                        );
                        gm.alpha_mode = AlphaMode::Blend;
                        gm.specular_transmission = 0.0;
                        gm.emissive = lin * gmult;
                    }
                }
            }
        }
    }

    // 3-meniscus. Gently animate the live 3D liquid surface wave inside every voxel tank in Size view!
    for (men, mut tf, mut vis) in meniscus_q.iter_mut() {
        if overlay_mode == VoxelOverlayMode::Size {
            *vis = Visibility::Visible;
            let fill = state
                .node_size_norm
                .get(&men.node_id)
                .copied()
                .unwrap_or(0.08)
                .clamp(0.04, 0.94);
            // Map fill [0..1] to vertical local Y inside the cube face [-0.458..+0.458] * cube_size
            let usable = men.cube_size * 0.916;
            let base_y = -usable * 0.5 + usable * fill;
            let bob = (t * 2.3 + men.phase).sin() * (men.cube_size * 0.012);
            let tilt = (t * 1.55 + men.phase * 1.3).cos() * 0.032;
            tf.translation.y = base_y + bob;
            tf.rotation = Quat::from_rotation_z(tilt);
            if let Some(mat) = materials.get_mut(&men.material) {
                let sheen = 0.90 + 0.35 * (t * 3.0 + men.phase).sin().abs();
                mat.emissive = LinearRgba::rgb(0.55 * sheen, 1.55 * sheen, 2.20 * sheen);
            }
        } else if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }

    // 3-flow. Gentle ambient current droplets inside fixed glass pipes when Size / Heat / Git mode is active
    if has_overlay && state.tree.is_some() && state.pending_pipe_pulses.len() < 8 {
        state.ambient_flow_timer += dt;
        let interval = match overlay_mode {
            VoxelOverlayMode::Size => 0.95_f32,
            VoxelOverlayMode::Heat => 0.85_f32,
            VoxelOverlayMode::Git => 1.15_f32,
            VoxelOverlayMode::Standard => 99.0_f32,
        };
        if state.ambient_flow_timer >= interval {
            state.ambient_flow_timer = 0.0;
            let mut candidates: Vec<(NodeId, Vec<Vec2>, [u8; 3], f32)> = Vec::new();
            for (&nid, wps) in &state.route_map {
                if wps.len() < 2 {
                    continue;
                }
                match overlay_mode {
                    VoxelOverlayMode::Size => {
                        let fill = state.node_size_norm.get(&nid).copied().unwrap_or(0.0);
                        if fill >= 0.16 {
                            // Tributary storage flows from child down into parent!
                            let mut rev = wps.clone();
                            rev.reverse();
                            candidates.push((nid, rev, size_volume_rgb(fill), 0.55 + fill * 0.45));
                        }
                    }
                    VoxelOverlayMode::Heat => {
                        let temp = state.node_thermal_temp.get(&nid).copied().unwrap_or(0.0);
                        if temp >= 0.45 {
                            candidates.push((nid, wps.clone(), thermal_flir_rgb(temp), 0.55 + temp * 0.55));
                        }
                    }
                    VoxelOverlayMode::Git => {
                        if let Some(&(st, tot)) = state.git_node_status.get(&nid) {
                            if tot > 0 {
                                let rgb = if st == tot { [52, 211, 153] } else { [251, 191, 36] };
                                let mut rev = wps.clone();
                                rev.reverse();
                                candidates.push((nid, rev, rgb, 0.72));
                            }
                        }
                    }
                    VoxelOverlayMode::Standard => {}
                }
            }
            if !candidates.is_empty() {
                let pick = ((t * 1.7) as usize) % candidates.len();
                let (_, wps, rgb, sc) = candidates.swap_remove(pick);
                state.pending_pipe_pulses.push(PendingPipePulse {
                    waypoints: wps,
                    rgb,
                    delay: 0.0,
                    scale_mult: sc,
                    glow_mult: 2.4,
                });
            }
        }
    }

    // 3a. Swap bespoke 3D Front-Face textures in-place whenever the 3D View Mode or overlay data changes
    if overlay_dirty {
        if let Some(tree) = state.tree.clone() {
            let tag = match state.overlay_mode {
                VoxelOverlayMode::Standard => 0u8,
                VoxelOverlayMode::Git => 1u8,
                VoxelOverlayMode::Size => 2u8,
                VoxelOverlayMode::Heat => 3u8,
            };
            let root_bytes = tree.nodes.first().map(|n| n.total_bytes).unwrap_or(1).max(1) as f64;
            let mut styles = HashMap::new();
            for n in &tree.nodes {
                let st = match state.overlay_mode {
                    VoxelOverlayMode::Standard => crate::textures::FaceOverlayStyle::Standard,
                    VoxelOverlayMode::Git => {
                        let (staged, total) = state
                            .git_node_status
                            .get(&n.id)
                            .copied()
                            .unwrap_or((0, 0));
                        let sample_files = state
                            .git_node_files
                            .get(&n.id)
                            .cloned()
                            .unwrap_or_default();
                        crate::textures::FaceOverlayStyle::Git {
                            staged,
                            total,
                            sample_files,
                        }
                    }
                    VoxelOverlayMode::Size => {
                        let fill_frac = state.node_size_norm.get(&n.id).copied().unwrap_or(0.08);
                        let pct = ((n.total_bytes as f64 / root_bytes) * 100.0).clamp(0.0, 100.0) as f32;
                        crate::textures::FaceOverlayStyle::Size {
                            fill_frac,
                            pct_of_root: pct,
                        }
                    }
                    VoxelOverlayMode::Heat => {
                        let ops = state.node_activity_ops.get(&n.id).copied().unwrap_or(0);
                        let live_h = state.node_heat.get(&n.id).map(|&(h, _)| h).unwrap_or(0.0);
                        let (_, age_label) = compute_folder_thermal(n.latest_mtime_ms, ops, live_h);
                        let temp = state
                            .node_thermal_temp
                            .get(&n.id)
                            .copied()
                            .unwrap_or(0.35);
                        crate::textures::FaceOverlayStyle::Heat {
                            temp,
                            ops,
                            age_label,
                            flir_rgb: thermal_flir_rgb(temp),
                        }
                    }
                };
                styles.insert(n.id, st);
            }
            tex_cache.set_overlay_styles(tag, styles, &mut images);
            let direct_only = state.direct_only;
            for fv in faces_q.iter() {
                if fv.face_kind == FaceKind::Front {
                    let new_tex = tex_cache.get_face_texture(
                        &tree,
                        fv.node_id,
                        FaceKind::Front,
                        fv.is_active,
                        direct_only,
                        &mut images,
                    );
                    if let Some(mat) = materials.get_mut(&fv.material) {
                        mat.base_color_texture = Some(new_tex);
                    }
                }
            }
        }
        state.overlay_dirty = false;
    }

    // 3b. Refresh 3D voxel face textures in-place when a live file highlight arrives (zero scene flicker!)
    if !state.pending_file_highlights.is_empty() {
        let updates = std::mem::take(&mut state.pending_file_highlights);
        let direct_only = state.direct_only;
        if let Some(tree) = state.tree.clone() {
            let mut touched_nodes: Vec<NodeId> = Vec::new();
            for (nid, hl) in updates {
                if nid < tree.nodes.len() {
                    tex_cache.set_file_highlight(nid, hl, &mut images);
                    if !touched_nodes.contains(&nid) {
                        touched_nodes.push(nid);
                    }
                }
            }
            for fv in faces_q.iter() {
                if touched_nodes.contains(&fv.node_id)
                    && matches!(fv.face_kind, FaceKind::Left | FaceKind::Right | FaceKind::Back)
                {
                    let new_tex = tex_cache.get_face_texture(
                        &tree,
                        fv.node_id,
                        fv.face_kind,
                        fv.is_active,
                        direct_only,
                        &mut images,
                    );
                    if let Some(mat) = materials.get_mut(&fv.material) {
                        mat.base_color_texture = Some(new_tex);
                    }
                }
            }
        }
    }

    // 3c. Illuminate active 3D voxel side panels (face_heat) so the side being used visibly lights up!
    if !state.face_heat.is_empty() {
        let mut cooled_faces: Vec<(NodeId, FaceKind)> = Vec::new();
        for (&key, (heat, _)) in state.face_heat.iter_mut() {
            *heat = (*heat - dt * 0.22).max(0.0);
            if *heat <= 0.005 {
                cooled_faces.push(key);
            }
        }
        for fv in faces_q.iter() {
            if let Some(&(heat, rgb)) = state.face_heat.get(&(fv.node_id, fv.face_kind)) {
                if let Some(mat) = materials.get_mut(&fv.material) {
                    if heat <= 0.01 {
                        mat.base_color = Color::WHITE;
                    } else {
                        let pulse = 0.78 + 0.22 * (t * 6.5).sin().abs();
                        let boost = heat * 0.58 * pulse;
                        let r = 1.0 + (rgb[0] as f32 / 255.0) * boost;
                        let g = 1.0 + (rgb[1] as f32 / 255.0) * boost;
                        let b = 1.0 + (rgb[2] as f32 / 255.0) * boost;
                        mat.base_color = Color::srgb(r, g, b);
                    }
                }
            }
        }
        for key in cooled_faces {
            state.face_heat.remove(&key);
        }
    }

    // 4. Decay Pan Minimap active agent radar pings & out-of-root AI radar pills
    state.active_agent_nodes.retain(|_, (_, _, _, rem)| {
        *rem -= dt;
        *rem > 0.0
    });
    state.out_of_root_events.retain_mut(|o| {
        o.remaining_secs -= dt;
        o.remaining_secs > 0.0
    });

    // 5. Decay & 3D-project floating voxel callouts into viewport screen coordinates
    state.active_callouts.retain_mut(|c| {
        c.remaining_secs -= dt;
        c.remaining_secs > 0.0
    });
    state.projected_callouts.clear();
    if !state.active_callouts.is_empty() {
        if let Ok((camera, cam_gtf)) = cam_q.get_single() {
            let vp_size = camera
                .logical_viewport_size()
                .unwrap_or(Vec2::new(1280.0, 720.0));
            let mut projected = Vec::with_capacity(state.active_callouts.len());
            for c in &state.active_callouts {
                let alpha = (c.remaining_secs / 1.5).clamp(0.0, 1.0);
                if let Some(mn) = state.minimap_nodes.iter().find(|m| m.node_id == c.node_id) {
                    let world_pt = Vec3::new(mn.pos.x, mn.pos.y + mn.size * 0.62, 0.0);
                    if let Ok(sp) = camera.world_to_viewport(cam_gtf, world_pt) {
                        let on_screen = sp.x >= 40.0
                            && sp.x <= vp_size.x - 40.0
                            && sp.y >= 64.0
                            && sp.y <= vp_size.y - 90.0;
                        projected.push(ProjectedVoxelCallout {
                            node_id: c.node_id,
                            node_name: c.node_name.clone(),
                            callsign: c.callsign.clone(),
                            actor: c.actor.clone(),
                            rgb: c.rgb,
                            action_label: c.action_label.clone(),
                            file_label: c.file_label.clone(),
                            is_alert: c.is_alert,
                            on_screen,
                            screen_pos: sp,
                            alpha,
                        });
                        continue;
                    }
                }
                // Off-screen (different branch or panned away) -> expose as clickable edge indicator
                projected.push(ProjectedVoxelCallout {
                    node_id: c.node_id,
                    node_name: c.node_name.clone(),
                    callsign: c.callsign.clone(),
                    actor: c.actor.clone(),
                    rgb: c.rgb,
                    action_label: c.action_label.clone(),
                    file_label: c.file_label.clone(),
                    is_alert: c.is_alert,
                    on_screen: false,
                    screen_pos: Vec2::ZERO,
                    alpha,
                });
            }
            state.projected_callouts = projected;
        }
    }

    // 5b. Project floating 3D search hit-count badges above visible matching voxels
    state.projected_search_badges.clear();
    if !state.search_highlighted_nodes.is_empty() {
        if let Ok((camera, cam_gtf)) = cam_q.get_single() {
            let vp_size = camera
                .logical_viewport_size()
                .unwrap_or(Vec2::new(1280.0, 720.0));
            let srgb = state.search_highlight_rgb;
            let mut badges = Vec::new();
            for mn in &state.minimap_nodes {
                if let Some(&cnt) = state.search_highlighted_nodes.get(&mn.node_id) {
                    if cnt == 0 {
                        continue;
                    }
                    let world_pt = Vec3::new(mn.pos.x, mn.pos.y + mn.size * 0.56, 0.0);
                    if let Ok(sp) = camera.world_to_viewport(cam_gtf, world_pt) {
                        if sp.x >= 40.0
                            && sp.x <= vp_size.x - 40.0
                            && sp.y >= 64.0
                            && sp.y <= vp_size.y - 80.0
                        {
                            badges.push((mn.node_id, cnt, sp, srgb));
                        }
                    }
                }
            }
            state.projected_search_badges = badges;
        }
    }

    // 5c. Project custom 3D voxel badges pinned via Widget API v2 (`POST /v1/hooks/voxel-badge`)
    state.projected_custom_badges.clear();
    if !state.active_custom_voxel_badges.is_empty() && !state.labyrinth_3d_active {
        if let Ok((camera, cam_gtf)) = cam_q.get_single() {
            let vp_size = camera
                .logical_viewport_size()
                .unwrap_or(Vec2::new(1280.0, 720.0));
            let mut out = Vec::with_capacity(state.active_custom_voxel_badges.len());
            let mut per_node_stack: HashMap<NodeId, usize> = HashMap::new();
            for (nid, bid, lbl, rgb) in &state.active_custom_voxel_badges {
                if let Some(mn) = state.minimap_nodes.iter().find(|m| m.node_id == *nid) {
                    let world_pt = Vec3::new(mn.pos.x, mn.pos.y + mn.size * 0.68, 0.0);
                    if let Ok(mut sp) = camera.world_to_viewport(cam_gtf, world_pt) {
                        let stack_idx = per_node_stack.entry(*nid).or_insert(0);
                        sp.y -= (*stack_idx as f32) * 22.0;
                        *stack_idx += 1;
                        if sp.x >= 40.0
                            && sp.x <= vp_size.x - 40.0
                            && sp.y >= 64.0
                            && sp.y <= vp_size.y - 72.0
                        {
                            out.push((bid.clone(), lbl.clone(), sp, *rgb));
                        }
                    }
                }
            }
            state.projected_custom_badges = out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_three_letter_agent_callsigns_and_fallback() {
        let cases = [
            ("Antigravity", "AGY", true),
            ("Claude Code", "CLD", true),
            ("Codex CLI", "CDX", true),
            ("ChatGPT Desktop", "GPT", true),
            ("Gemini CLI", "GEM", true),
            ("Cursor", "CSR", true),
            ("Windsurf", "WND", true),
            ("OpenCode", "OPC", true),
            ("Goose", "GSE", true),
            ("OpenClaw", "OCW", true),
            ("Hermes Agent", "HRM", true),
            ("Pi CLI", "PI", true),
            ("Pi Roam", "PRM", true),
            ("Pi Durable", "PDR", true),
            ("Aider", "AID", true),
            ("Cline", "CLN", true),
            ("Roo Code", "ROO", true),
            ("GitHub Copilot", "COP", true),
            ("Zed AI", "ZED", true),
            ("Ollama", "OLM", true),
            ("LM Studio", "LMS", true),
            ("LangGraph", "LCH", true),
            ("CrewAI", "CRW", true),
            ("AutoGen", "AGN", true),
            ("n8n", "N8N", true),
            ("Disk", "DSK", false),
            ("My Future Harness", "MFH", true),
        ];
        for (name, expected_cs, expected_is_agent) in cases {
            let (_rgb, cs, is_agent) = agent_identity_color_and_callsign(name);
            assert_eq!(cs, expected_cs, "wrong callsign for {name}");
            assert_eq!(is_agent, expected_is_agent, "wrong agent flag for {name}");
        }
    }
}
