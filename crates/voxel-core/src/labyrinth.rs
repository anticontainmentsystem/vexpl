use crate::scanner::ActivityKind;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

pub const LAB_W: usize = 19;
pub const LAB_H: usize = 15;
pub const MAX_AMMO: u8 = 5;
pub const CAPACITOR_STEPS: u8 = 3;
pub const BARRIER_TTL_TURNS: u8 = 5;
pub const BARRIER_DROP_COOLDOWN: u8 = 10;

const LABYRINTH_CONF_FILE: &str = "labyrinth.conf";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Floor,
    CopperWall,
    /// AI-dropped temporary firewall block: destructible with 1 ammo and auto-decays after TTL turns.
    AmberBarrier { ttl: u8 },
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    Up,
    Down,
    Left,
    #[default]
    Right,
}

impl Direction {
    pub fn delta(self) -> (isize, isize) {
        match self {
            Self::Up => (0, -1),
            Self::Down => (0, 1),
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Up => "UP",
            Self::Down => "DN",
            Self::Left => "LT",
            Self::Right => "RT",
        }
    }

    pub fn turn_left(self) -> Self {
        match self {
            Self::Up => Self::Left,
            Self::Left => Self::Down,
            Self::Down => Self::Right,
            Self::Right => Self::Up,
        }
    }

    pub fn turn_right(self) -> Self {
        match self {
            Self::Up => Self::Right,
            Self::Right => Self::Down,
            Self::Down => Self::Left,
            Self::Left => Self::Up,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabyrinthPaceMode {
    /// Player moves advance Sentinels 1 step, AND live VEXPL AI events trigger immediate Sentinel actions.
    #[default]
    Hybrid,
    /// Sentinels only move/react when real VEXPL AI/disk events occur.
    LiveAiOnly,
    /// Classic turn-based solo mode (ignores background VEXPL events).
    SoloTurnBased,
}

impl LabyrinthPaceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hybrid => "hybrid",
            Self::LiveAiOnly => "live_ai",
            Self::SoloTurnBased => "solo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hybrid => "Hybrid",
            Self::LiveAiOnly => "Live AI",
            Self::SoloTurnBased => "Solo",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "live_ai" | "live" => Self::LiveAiOnly,
            "solo" | "turn" => Self::SoloTurnBased,
            _ => Self::Hybrid,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileShard {
    pub x: usize,
    pub y: usize,
    pub file_name: String,
    pub folder_name: String,
    pub size_bytes: u64,
    pub tag: String,
    pub rgb: [u8; 3],
    pub bonus_score: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderBiome {
    #[default]
    Code,
    Docs,
    Config,
    Media,
    Bloat,
}

impl FolderBiome {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Code => "CODE",
            Self::Docs => "DOCS",
            Self::Config => "CONFIG",
            Self::Media => "VAULT",
            Self::Bloat => "BLOAT",
        }
    }

    pub fn perk_short(self) -> &'static str {
        match self {
            Self::Code => "EMP +1 Range",
            Self::Docs => "2x Barrier Decay",
            Self::Config => "Fast Charge",
            Self::Media => "2x Shard Score",
            Self::Bloat => "Cleanup Bounty",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Code => [56, 189, 248],   // Ice Cyan
            Self::Docs => [127, 227, 181],  // Luminous Mint
            Self::Config => [251, 191, 36], // Amber Gold
            Self::Media => [192, 132, 252], // Royal Violet
            Self::Bloat => [249, 115, 22],  // Molten Orange
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnnoyanceKind {
    #[default]
    AiThrash,
    DirtyDrift,
    BloatHog,
    WatchdogCollide,
    DuplicateClone,
    BrokenSymlink,
    StaleJunk,
}

impl AnnoyanceKind {
    pub fn default_callsign(self) -> &'static str {
        match self {
            Self::AiThrash => "AI",
            Self::DirtyDrift => "DIRTY",
            Self::BloatHog => "BLOAT",
            Self::WatchdogCollide => "WD",
            Self::DuplicateClone => "DUP",
            Self::BrokenSymlink => "LINK",
            Self::StaleJunk => "JUNK",
        }
    }

    pub fn role_hint(self) -> &'static str {
        match self {
            Self::AiThrash => "AI Loop",
            Self::DirtyDrift => "Uncommitted Drift",
            Self::BloatHog => "Storage Hog (2 HP)",
            Self::WatchdogCollide => "Watchdog Alert",
            Self::DuplicateClone => "Duplicate Clone",
            Self::BrokenSymlink => "Broken Link (Phases)",
            Self::StaleJunk => "Temp Clutter (1-Hit Purge)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct WorkspaceAnnoyance {
    pub kind: AnnoyanceKind,
    pub callsign: String,
    pub name: String,
    pub detail: String,
    pub rgb: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct WorkspaceSector {
    pub quadrant: usize, // 0=NW, 1=NE, 2=SW, 3=SE
    pub name: String,
    pub file_count: u64,
    pub total_bytes: u64,
    pub git_dirty: usize,
    pub is_hot: bool,
    pub biome: FolderBiome,
    pub max_sub_depth: usize,
    pub direct_files: u64,
}

#[derive(Debug, Clone)]
pub struct LabyrinthFeedItem {
    pub tag: String,
    pub text: String,
    pub rgb: [u8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectedLabKind {
    Sector,
    FileShard,
    Barrier,
    Sentinel,
    Exit,
}

#[derive(Debug, Clone)]
pub struct ProjectedLabLabel {
    pub kind: ProjectedLabKind,
    pub screen_pos: [f32; 2],
    pub title: String,
    pub subtitle: String,
    pub rgb: [u8; 3],
}

pub fn format_short_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes / 1024).max(1))
    } else if bytes > 0 {
        format!("{bytes} B")
    } else {
        "FILE".to_string()
    }
}

#[derive(Debug, Clone)]
pub struct Sentinel {
    pub kind: AnnoyanceKind,
    pub callsign: String,
    pub actor_name: String,
    pub rgb: [u8; 3],
    pub x: usize,
    pub y: usize,
    pub hp: u8,
    pub max_hp: u8,
    pub step_tick: u8,
    pub stunned_turns: u8,
    pub last_action: String,
    pub last_file: String,
}

#[derive(Debug, Clone)]
pub struct LabyrinthState {
    pub cells: Vec<Cell>,
    pub shards: Vec<FileShard>,
    pub player_x: usize,
    pub player_y: usize,
    pub facing: Direction,
    pub trail: VecDeque<(usize, usize)>,
    pub ammo: u8,
    pub capacitor: u8,
    pub breach_armed: bool,
    pub sentinels: Vec<Sentinel>,
    pub floor: u32,
    pub best_floor: u32,
    pub score: u32,
    pub best_score: u32,
    pub moves: u32,
    pub ai_moves: u32,
    pub seed: u64,
    pub pace_mode: LabyrinthPaceMode,
    pub game_over: bool,
    pub status_line: String,
    pub last_blast_cells: Vec<(usize, usize)>,
    pub last_blast_at: f64,
    pub last_seen_telemetry_total: u64,
    pub last_seen_active_id: Option<usize>,
    pub workspace_seed_name: String,
    pub has_keyboard_focus: bool,
    /// When true, VEXPL's full 3D Bevy viewport switches into Third-Person 3D Labyrinth Adventure mode!
    pub active_3d_mode: bool,
    /// Incremented whenever walls/barriers/shards/floor change so the Bevy 3D scene syncs meshes cleanly.
    pub scene_revision: u64,
    /// User-controlled 3rd-person camera orbit yaw, pitch, and zoom distance.
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub camera_dist: f32,
    /// Last blast direction & target cells for 3D HDR violet EMP beam + shattering voxel sparks.
    pub last_blast_origin: (usize, usize),
    pub last_blast_dir: Direction,
    pub last_blast_shattered: Option<(usize, usize, bool)>, // (x, y, was_copper_wall)
    /// 1-hit Copper Aegis Shield earned from real VEXPL Git commits or floor streaks.
    pub shield_active: bool,
    /// Last real VEXPL event pulse to spawn a 3D glowing orb along the overhead VEXPL glass pipes:
    /// (timestamp_secs, rgb, was_scan_event, sentinel_index)
    pub last_pipe_pulse: Option<(f64, [u8; 3], bool, usize)>,
    /// Snapshot of live VEXPL workspace state (read-only mirror from VEXPL -> Game)
    pub vexpl_sector_label: String,
    pub vexpl_git_branch: String,
    pub vexpl_git_dirty: usize,
    pub vexpl_overlay_tag: String,
    pub last_seen_git_commit_hash: String,
    /// Real VEXPL workspace sectors mapped to the 4 quadrants of the labyrinth (NW, NE, SW, SE)
    pub sectors: Vec<WorkspaceSector>,
    /// Candidate real files from VEXPL workspace: (file_name, folder_name, size_bytes, tag, rgb)
    pub vexpl_workspace_files: Vec<(String, String, u64, String, [u8; 3])>,
    /// Real VEXPL-detected workspace annoyances powering live enemies on each floor
    pub vexpl_annoyances: Vec<WorkspaceAnnoyance>,
    /// Active purge combo streak & total purged annoyances this run
    pub combo: u32,
    pub purged_count: u32,
    /// Last quadrant index player stood in (used to announce biome perk transitions cleanly)
    pub last_player_quadrant: Option<usize>,
    /// Last player step direction (used by DuplicateClone enemies to mirror movement)
    pub last_move_dir: Option<Direction>,
    /// Real VEXPL filename/event that created each active Amber Barrier
    pub barrier_sources: HashMap<(usize, usize), String>,
    /// Minimum steps before another Amber Barrier may be dropped (prevents vanish-and-respawn traps!)
    pub barrier_drop_cooldown: u8,
    /// Live VEXPL -> Labyrinth event feed shown inside the 3D viewport dock
    pub vexpl_feed: VecDeque<LabyrinthFeedItem>,
    /// Live 3D-to-2D projected labels for Barriers (with wait steps!), File Shards, Sentinels, and Sectors
    pub projected_labels: Vec<ProjectedLabLabel>,
    /// Count of active VEXPL Watchdog alerts mirrored read-only
    pub vexpl_watchdog_alerts: u64,
    /// Whether the Live VEXPL Link dock in 3D mode is expanded
    pub show_vexpl_dock: bool,
    /// Shows the in-game How to Play guide (defaults true on first launch, toggleable with `H` or `? Guide`).
    pub show_help: bool,
    /// Optional user-dragged Tactical Radar screen position (`None` = anchored bottom-left).
    pub radar_pos: Option<[f32; 2]>,
    /// True only when sentinels spawned from fallback defaults before real workspace scan data arrived.
    pub sentinels_need_backfill: bool,
}

impl Default for LabyrinthState {
    fn default() -> Self {
        let mut s = Self {
            cells: vec![Cell::CopperWall; LAB_W * LAB_H],
            shards: Vec::new(),
            player_x: 1,
            player_y: 1,
            facing: Direction::Right,
            trail: VecDeque::new(),
            ammo: 0,
            capacitor: 0,
            breach_armed: false,
            sentinels: Vec::new(),
            floor: 1,
            best_floor: 1,
            score: 0,
            best_score: 0,
            moves: 0,
            ai_moves: 0,
            seed: 0x9102_5EED_CAFE_1337,
            pace_mode: LabyrinthPaceMode::Hybrid,
            game_over: false,
            status_line: "Collect Amber shards for ammo · Reach the Emerald Exit".to_string(),
            last_blast_cells: Vec::new(),
            last_blast_at: -10.0,
            last_seen_telemetry_total: 0,
            last_seen_active_id: None,
            workspace_seed_name: String::new(),
            has_keyboard_focus: false,
            active_3d_mode: false,
            scene_revision: 1,
            camera_yaw: 0.0,
            camera_pitch: 0.64,
            camera_dist: 9.6,
            last_blast_origin: (1, 1),
            last_blast_dir: Direction::Right,
            last_blast_shattered: None,
            shield_active: false,
            last_pipe_pulse: None,
            vexpl_sector_label: String::new(),
            vexpl_git_branch: String::new(),
            vexpl_git_dirty: 0,
            vexpl_overlay_tag: "Std".to_string(),
            last_seen_git_commit_hash: String::new(),
            sectors: Vec::new(),
            vexpl_workspace_files: Vec::new(),
            vexpl_annoyances: Vec::new(),
            combo: 0,
            purged_count: 0,
            last_player_quadrant: None,
            last_move_dir: None,
            barrier_sources: HashMap::new(),
            barrier_drop_cooldown: 0,
            vexpl_feed: VecDeque::new(),
            projected_labels: Vec::new(),
            vexpl_watchdog_alerts: 0,
            show_vexpl_dock: true,
            show_help: true,
            radar_pos: None,
            sentinels_need_backfill: true,
        };
        s.generate_floor(&[]);
        s
    }
}

struct Rng64(u64);

impl Rng64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 { 0x9102_0001_55AA_33CC } else { seed })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, max: usize) -> usize {
        if max <= 1 {
            0
        } else {
            (self.next_u64() as usize) % max
        }
    }
}

fn fnv1a_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

impl LabyrinthState {
    pub fn idx(x: usize, y: usize) -> usize {
        y * LAB_W + x
    }

    pub fn bump_scene(&mut self) {
        self.scene_revision = self.scene_revision.wrapping_add(1).max(1);
    }

    pub fn push_feed(&mut self, tag: impl Into<String>, text: impl Into<String>, rgb: [u8; 3]) {
        self.vexpl_feed.push_front(LabyrinthFeedItem {
            tag: tag.into(),
            text: text.into(),
            rgb,
        });
        while self.vexpl_feed.len() > 6 {
            self.vexpl_feed.pop_back();
        }
    }

    /// Returns `(active_barrier_count, minimum_steps_remaining)` if any Amber AI Barriers exist.
    pub fn barrier_summary(&self) -> Option<(usize, u8)> {
        let mut count = 0usize;
        let mut min_ttl = u8::MAX;
        for cell in &self.cells {
            if let Cell::AmberBarrier { ttl } = *cell {
                count += 1;
                if ttl < min_ttl {
                    min_ttl = ttl;
                }
            }
        }
        if count > 0 {
            Some((count, min_ttl))
        } else {
            None
        }
    }

    /// Maps any `(x, y)` cell to its quadrant index (0=NW, 1=NE, 2=SW, 3=SE).
    pub fn quadrant_of(x: usize, y: usize) -> usize {
        let east = usize::from(x >= LAB_W / 2);
        let south = usize::from(y >= LAB_H / 2);
        south * 2 + east
    }

    /// Returns the mirrored real VEXPL folder sector for `(x, y)`, if available.
    pub fn sector_at(&self, x: usize, y: usize) -> Option<&WorkspaceSector> {
        let q = Self::quadrant_of(x, y);
        self.sectors.iter().find(|s| s.quadrant == q)
    }

    /// Returns the active FolderBiome at `(x, y)` (defaults to `FolderBiome::Code`).
    pub fn biome_at(&self, x: usize, y: usize) -> FolderBiome {
        self.sector_at(x, y)
            .map(|s| s.biome)
            .unwrap_or(FolderBiome::Code)
    }

    /// Syncs real VEXPL workspace sectors, real files & real workspace annoyances (one-way VEXPL -> Game)
    /// and backfills existing shards/enemies if the initial floor spawned before scan data arrived.
    pub fn update_workspace_mirror(
        &mut self,
        sectors: Vec<WorkspaceSector>,
        files: Vec<(String, String, u64, String, [u8; 3])>,
        annoyances: Vec<WorkspaceAnnoyance>,
    ) {
        let sectors_changed = self.sectors.len() != sectors.len()
            || self
                .sectors
                .iter()
                .zip(sectors.iter())
                .any(|(a, b)| a.name != b.name || a.biome != b.biome || a.is_hot != b.is_hot);
        self.sectors = sectors;

        let mut scene_dirty = sectors_changed;
        if !files.is_empty() {
            let had_placeholder = self
                .shards
                .iter()
                .any(|s| s.tag == "SHARD" || s.file_name.starts_with("sector_node_"));
            self.vexpl_workspace_files = files;
            if had_placeholder && !self.vexpl_workspace_files.is_empty() {
                for (i, sh) in self.shards.iter_mut().enumerate() {
                    if sh.tag == "SHARD" || sh.file_name.starts_with("sector_node_") {
                        let (fname, folder, bytes, tag, rgb) =
                            &self.vexpl_workspace_files[i % self.vexpl_workspace_files.len()];
                        sh.file_name = fname.clone();
                        sh.folder_name = folder.clone();
                        sh.size_bytes = *bytes;
                        sh.tag = tag.clone();
                        sh.rgb = *rgb;
                        sh.bonus_score = Self::shard_bonus_for(tag, *bytes);
                        scene_dirty = true;
                    }
                }
            }
        }

        if !annoyances.is_empty() {
            self.vexpl_annoyances = annoyances;
            if self.sentinels_need_backfill {
                self.sentinels_need_backfill = false;
                for (i, s) in self.sentinels.iter_mut().enumerate() {
                    let a = &self.vexpl_annoyances[i % self.vexpl_annoyances.len()];
                    s.kind = a.kind;
                    s.callsign = a.callsign.clone();
                    s.actor_name = a.name.clone();
                    s.rgb = a.rgb;
                    s.last_file = a.detail.clone();
                    s.last_action = a.kind.default_callsign().to_string();
                    let mhp = if a.kind == AnnoyanceKind::BloatHog { 2 } else { 1 };
                    s.max_hp = mhp;
                    s.hp = mhp;
                }
                scene_dirty = true;
            }
        }

        if scene_dirty {
            self.bump_scene();
        }
    }

    /// Triggered when a real Git commit happens in VEXPL: purges all Amber Uncommitted Barriers,
    /// weakens `[DIRTY]` enemies, and awards a 1-hit Copper Aegis Shield!
    pub fn on_real_git_commit(&mut self, short_hash: &str) {
        self.shield_active = true;
        let mut cleared = 0usize;
        for y in 0..LAB_H {
            for x in 0..LAB_W {
                let idx = Self::idx(x, y);
                if matches!(self.cells[idx], Cell::AmberBarrier { .. }) {
                    self.cells[idx] = Cell::Floor;
                    self.barrier_sources.remove(&(x, y));
                    cleared += 1;
                }
            }
        }
        for s in &mut self.sentinels {
            if s.kind == AnnoyanceKind::DirtyDrift {
                s.stunned_turns = s.stunned_turns.max(4);
            }
        }
        if cleared > 0 {
            self.bump_scene();
        }
        self.status_line = format!(
            "GIT COMMIT ({short_hash})! Copper Aegis Shield granted{}",
            if cleared > 0 {
                format!(" + {cleared} Drift barrier(s) purged!")
            } else {
                String::new()
            }
        );
        self.push_feed(
            "GIT",
            format!("Commit {short_hash} -> Aegis Shield!"),
            [127, 227, 181],
        );
    }

    fn shard_bonus_for(tag: &str, bytes: u64) -> u32 {
        let mut b = 0u32;
        if tag == "GIT DIRTY" {
            b += 25;
        } else if tag == "HOT" {
            b += 20;
        } else if tag == "LARGE" {
            b += 15;
        }
        if bytes >= 100 * 1024 {
            b += 10;
        }
        b
    }

    /// Waits 1 full step in place without moving: decays Amber AI Barriers by 1 step and
    /// ticks Sentinels/stuns, showing exact remaining wait steps.
    pub fn wait_step(&mut self, config_dir: &Path) {
        if self.game_over {
            return;
        }
        self.moves += 1;
        if self.barrier_drop_cooldown > 0 {
            self.barrier_drop_cooldown -= 1;
        }
        let before = self.barrier_summary();
        let decay_steps = if self.biome_at(self.player_x, self.player_y) == FolderBiome::Docs {
            2
        } else {
            1
        };
        self.decay_barriers_by(decay_steps);
        let after = self.barrier_summary();

        // Waiting out a barrier NEVER drops a fresh barrier on the same turn!
        if matches!(
            self.pace_mode,
            LabyrinthPaceMode::Hybrid | LabyrinthPaceMode::SoloTurnBased
        ) {
            self.advance_all_sentinels(1, false, config_dir);
        }
        if self.game_over {
            return;
        }
        match (before, after) {
            (Some(_), None) => {
                self.status_line = "Waited 1 step · AI Barrier decayed & cleared!".to_string();
                self.push_feed("CLEAR", "Amber AI Barrier decayed", [127, 227, 181]);
            }
            (_, Some((cnt, min_t))) => {
                let s = if min_t == 1 { "" } else { "s" };
                self.status_line = format!(
                    "Waited 1 step · {cnt} barrier{} active (clears in {min_t} step{s})",
                    if cnt == 1 { "" } else { "s" }
                );
            }
            (None, None) => {
                self.status_line = "Waited 1 step in place".to_string();
            }
        }
    }

    pub fn cell(&self, x: usize, y: usize) -> Cell {
        if x >= LAB_W || y >= LAB_H {
            Cell::CopperWall
        } else {
            self.cells[Self::idx(x, y)]
        }
    }

    pub fn is_interior_wall(x: usize, y: usize) -> bool {
        x > 0 && x + 1 < LAB_W && y > 0 && y + 1 < LAB_H
    }

    pub fn load(config_dir: &Path) -> Self {
        let mut s = Self::default();
        let path = Self::conf_path(config_dir);
        if let Ok(raw) = fs::read_to_string(&path) {
            for line in raw.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let Some((k, v)) = t.split_once('=') else {
                    continue;
                };
                match k.trim() {
                    "best_floor" => {
                        if let Ok(n) = v.trim().parse::<u32>() {
                            s.best_floor = n.max(1);
                        }
                    }
                    "best_score" => {
                        if let Ok(n) = v.trim().parse::<u32>() {
                            s.best_score = n;
                        }
                    }
                    "pace_mode" => s.pace_mode = LabyrinthPaceMode::from_str(v),
                    "seen_help" => {
                        if v.trim() == "true" || v.trim() == "1" {
                            s.show_help = false;
                        }
                    }
                    _ => {}
                }
            }
        }
        s
    }

    pub fn save(&self, config_dir: &Path) {
        let dir = crate::widgets::widgets_root_dir(config_dir);
        let _ = fs::create_dir_all(&dir);
        let out = format!(
            "# NINETENTWO's Voxel Labyrinth High Scores\nbest_floor = {}\nbest_score = {}\npace_mode = {}\nseen_help = {}\n",
            self.best_floor,
            self.best_score,
            self.pace_mode.as_str(),
            !self.show_help,
        );
        let _ = fs::write(Self::conf_path(config_dir), out);
    }

    fn conf_path(config_dir: &Path) -> PathBuf {
        crate::widgets::widgets_root_dir(config_dir).join(LABYRINTH_CONF_FILE)
    }

    /// Starts a fresh random run from Floor 1 with 0 ammo (earned-only!).
    pub fn start_new_run(
        &mut self,
        workspace_name: &str,
        salt: u64,
        agent_roster: &[(String, String, [u8; 3])],
    ) {
        self.workspace_seed_name = workspace_name.to_string();
        self.seed = fnv1a_hash(workspace_name) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x9102;
        self.floor = 1;
        self.score = 0;
        self.moves = 0;
        self.ai_moves = 0;
        self.ammo = 0;
        self.capacitor = 0;
        self.combo = 0;
        self.purged_count = 0;
        self.last_player_quadrant = None;
        self.last_move_dir = None;
        self.shield_active = false;
        self.vexpl_feed.clear();
        self.last_blast_cells.clear();
        self.last_blast_shattered = None;
        self.last_pipe_pulse = None;
        self.breach_armed = false;
        self.game_over = false;
        self.generate_floor(agent_roster);
        self.status_line = format!(
            "FLOOR {:02} · Scavenge Amber shards for ammo · Reach Exit",
            self.floor
        );
    }

    /// Procedurally generates a fresh copper labyrinth and proves solvability via BFS.
    pub fn generate_floor(&mut self, agent_roster: &[(String, String, [u8; 3])]) {
        let floor_seed = self
            .seed
            .wrapping_add((self.floor as u64).wrapping_mul(0x517C_C1B7_2722_0A95))
            ^ fnv1a_hash(&self.workspace_seed_name);
        let mut rng = Rng64::new(floor_seed);

        self.cells = vec![Cell::CopperWall; LAB_W * LAB_H];
        self.shards.clear();
        self.barrier_sources.clear();
        self.barrier_drop_cooldown = 4;
        self.trail.clear();
        self.breach_armed = false;
        self.player_x = 1;
        self.player_y = 1;
        self.facing = Direction::Right;
        self.trail.push_back((1, 1));

        // 1. Randomized DFS Recursive Backtracker (spanning tree over odd cells -> 100% connected!)
        let mut visited = vec![false; LAB_W * LAB_H];
        let mut stack: Vec<(usize, usize)> = vec![(1, 1)];
        visited[Self::idx(1, 1)] = true;
        self.cells[Self::idx(1, 1)] = Cell::Floor;

        while let Some(&(cx, cy)) = stack.last() {
            let mut neighbors: Vec<(usize, usize, usize, usize)> = Vec::new();
            let dirs: [(isize, isize); 4] = [(0, -2), (0, 2), (-2, 0), (2, 0)];
            for (dx, dy) in dirs {
                let nx = cx as isize + dx;
                let ny = cy as isize + dy;
                if nx > 0 && nx < (LAB_W as isize - 1) && ny > 0 && ny < (LAB_H as isize - 1) {
                    let (ux, uy) = (nx as usize, ny as usize);
                    if !visited[Self::idx(ux, uy)] {
                        let mx = (cx as isize + dx / 2) as usize;
                        let my = (cy as isize + dy / 2) as usize;
                        neighbors.push((ux, uy, mx, my));
                    }
                }
            }
            if neighbors.is_empty() {
                stack.pop();
            } else {
                let pick = neighbors[rng.range(neighbors.len())];
                visited[Self::idx(pick.0, pick.1)] = true;
                self.cells[Self::idx(pick.2, pick.3)] = Cell::Floor;
                self.cells[Self::idx(pick.0, pick.1)] = Cell::Floor;
                stack.push((pick.0, pick.1));
            }
        }

        // 2. Tactical Braiding: knock down ~16% of eligible interior walls to create escape loops
        let mut braid_candidates = Vec::new();
        for y in 1..LAB_H - 1 {
            for x in 1..LAB_W - 1 {
                if self.cells[Self::idx(x, y)] != Cell::CopperWall {
                    continue;
                }
                let horiz = self.cells[Self::idx(x - 1, y)] == Cell::Floor
                    && self.cells[Self::idx(x + 1, y)] == Cell::Floor
                    && self.cells[Self::idx(x, y - 1)] == Cell::CopperWall
                    && self.cells[Self::idx(x, y + 1)] == Cell::CopperWall;
                let vert = self.cells[Self::idx(x, y - 1)] == Cell::Floor
                    && self.cells[Self::idx(x, y + 1)] == Cell::Floor
                    && self.cells[Self::idx(x - 1, y)] == Cell::CopperWall
                    && self.cells[Self::idx(x + 1, y)] == Cell::CopperWall;
                if horiz || vert {
                    braid_candidates.push((x, y));
                }
            }
        }
        let open_count = (braid_candidates.len() / 6).max(2);
        for _ in 0..open_count {
            if braid_candidates.is_empty() {
                break;
            }
            let pick = rng.range(braid_candidates.len());
            let (bx, by) = braid_candidates.swap_remove(pick);
            self.cells[Self::idx(bx, by)] = Cell::Floor;
        }

        // 2b. Folder Architecture Shaping: wide flat folders carve open Vault Courtyards in their quadrant!
        for sec in &self.sectors {
            if sec.direct_files >= 8 && sec.max_sub_depth <= 2 {
                let (qx0, qx1) = if sec.quadrant % 2 == 0 { (2, 7) } else { (11, 16) };
                let (qy0, qy1) = if sec.quadrant < 2 { (2, 5) } else { (9, 12) };
                let mut carved = 0usize;
                for y in qy0..=qy1 {
                    for x in qx0..=qx1 {
                        if carved >= 3 {
                            break;
                        }
                        if Self::is_interior_wall(x, y) && self.cells[Self::idx(x, y)] == Cell::CopperWall {
                            self.cells[Self::idx(x, y)] = Cell::Floor;
                            carved += 1;
                        }
                    }
                }
            }
        }

        // 3. Place Emerald Exit at opposite corner and prove reachability with BFS
        let exit_pos = (LAB_W - 2, LAB_H - 2);
        self.cells[Self::idx(exit_pos.0, exit_pos.1)] = Cell::Exit;

        let main_path = self.bfs_path((1, 1), exit_pos);
        if main_path.is_none() {
            // Hard fallback safety (should never trigger after DFS spanning tree)
            for x in 1..=exit_pos.0 {
                self.cells[Self::idx(x, 1)] = Cell::Floor;
            }
            for y in 1..exit_pos.1 {
                self.cells[Self::idx(exit_pos.0, y)] = Cell::Floor;
            }
            self.cells[Self::idx(exit_pos.0, exit_pos.1)] = Cell::Exit;
        }

        // 4. Compute BFS distances from Start so we place Amber Ammo Shards & AI Sentinels fairly
        let dist_map = self.bfs_distances((1, 1));
        let main_set: HashSet<(usize, usize)> = main_path
            .unwrap_or_default()
            .into_iter()
            .collect();

        // Place 3 Amber Energy Shards (prefer reachable off-path alcoves >= 3 steps from Start)
        let mut shard_pool: Vec<(usize, usize)> = Vec::new();
        let mut fallback_pool: Vec<(usize, usize)> = Vec::new();
        for y in 1..LAB_H - 1 {
            for x in 1..LAB_W - 1 {
                if (x, y) == (1, 1) || (x, y) == exit_pos {
                    continue;
                }
                if self.cells[Self::idx(x, y)] != Cell::Floor {
                    continue;
                }
                let d = dist_map[Self::idx(x, y)];
                if d == u32::MAX || d < 3 {
                    continue;
                }
                if !main_set.contains(&(x, y)) {
                    shard_pool.push((x, y));
                } else {
                    fallback_pool.push((x, y));
                }
            }
        }
        let desired_shards = if self.vexpl_git_dirty >= 4 { 5usize } else { 4usize };
        let mut shard_idx = 0usize;
        while self.shards.len() < desired_shards {
            let pool = if !shard_pool.is_empty() {
                &mut shard_pool
            } else if !fallback_pool.is_empty() {
                &mut fallback_pool
            } else {
                break;
            };
            let idx = rng.range(pool.len());
            let (sx, sy) = pool.swap_remove(idx);
            let (file_name, folder_name, size_bytes, tag, rgb) =
                if !self.vexpl_workspace_files.is_empty() {
                    let pick =
                        (shard_idx + (self.floor as usize).saturating_sub(1) * 2) % self.vexpl_workspace_files.len();
                    self.vexpl_workspace_files[pick].clone()
                } else {
                    (
                        format!("sector_node_{:02}.vox", shard_idx + 1),
                        self.workspace_seed_name.clone(),
                        0,
                        "SHARD".to_string(),
                        [251, 191, 36],
                    )
                };
            let bonus_score = Self::shard_bonus_for(&tag, size_bytes);
            self.shards.push(FileShard {
                x: sx,
                y: sy,
                file_name,
                folder_name,
                size_bytes,
                tag,
                rgb,
                bonus_score,
            });
            shard_idx += 1;
        }

        // 5. Spawn 1..=3 AI Sentinels (scaling with floor depth) at distant reachable cells
        let sentinel_count = match self.floor {
            1 => 2,
            2..=3 => 3,
            _ => 4,
        };
        let mut spawn_pool: Vec<(usize, usize, u32)> = Vec::new();
        for y in 1..LAB_H - 1 {
            for x in 1..LAB_W - 1 {
                if (x, y) == (1, 1)
                    || (x, y) == exit_pos
                    || self.shards.iter().any(|s| (s.x, s.y) == (x, y))
                {
                    continue;
                }
                if self.cells[Self::idx(x, y)] != Cell::Floor {
                    continue;
                }
                let d = dist_map[Self::idx(x, y)];
                if d != u32::MAX && d >= 6 {
                    spawn_pool.push((x, y, d));
                }
            }
        }
        spawn_pool.sort_by(|a, b| b.2.cmp(&a.2));

        self.sentinels.clear();
        self.sentinels_need_backfill = self.vexpl_annoyances.is_empty();
        let default_roster: [(AnnoyanceKind, &str, &str, &str, [u8; 3]); 4] = [
            (AnnoyanceKind::DirtyDrift, "DIRTY", "Uncommitted Drift", "unstaged changes", [251, 191, 36]),
            (AnnoyanceKind::BloatHog, "BLOAT", "Storage Hog", "build cache", [249, 115, 22]),
            (AnnoyanceKind::StaleJunk, "JUNK", "Temp Clutter", "stale .tmp/.log", [234, 179, 8]),
            (AnnoyanceKind::AiThrash, "AI", "AI Sentinel", "workspace watch", [192, 132, 252]),
        ];
        for i in 0..sentinel_count {
            let Some(&(sx, sy, _)) = spawn_pool.get(i * 3).or_else(|| spawn_pool.get(i)) else {
                break;
            };
            let (kind, cs, name, detail, rgb) = if !self.vexpl_annoyances.is_empty() {
                let a = &self.vexpl_annoyances[(i + (self.floor as usize).saturating_sub(1)) % self.vexpl_annoyances.len()];
                (a.kind, a.callsign.clone(), a.name.clone(), a.detail.clone(), a.rgb)
            } else if let Some((acs, aname, argb)) = agent_roster.get(i % agent_roster.len().max(1)) {
                (AnnoyanceKind::AiThrash, acs.clone(), aname.clone(), "live agent".to_string(), *argb)
            } else {
                let d = default_roster[i % default_roster.len()];
                (d.0, d.1.to_string(), d.2.to_string(), d.3.to_string(), d.4)
            };
            let max_hp = if kind == AnnoyanceKind::BloatHog { 2 } else { 1 };
            self.sentinels.push(Sentinel {
                kind,
                callsign: cs,
                actor_name: name,
                rgb,
                x: sx,
                y: sy,
                hp: max_hp,
                max_hp,
                step_tick: (i as u8) % 2,
                stunned_turns: 0,
                last_action: kind.default_callsign().to_string(),
                last_file: detail,
            });
        }
        self.bump_scene();
    }

    pub fn bfs_distances(&self, start: (usize, usize)) -> Vec<u32> {
        let mut dist = vec![u32::MAX; LAB_W * LAB_H];
        let mut q = VecDeque::new();
        dist[Self::idx(start.0, start.1)] = 0;
        q.push_back(start);
        while let Some((x, y)) = q.pop_front() {
            let cur_d = dist[Self::idx(x, y)];
            for (dx, dy) in [(0isize, -1isize), (0, 1), (-1, 0), (1, 0)] {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= LAB_W as isize || ny >= LAB_H as isize {
                    continue;
                }
                let (ux, uy) = (nx as usize, ny as usize);
                if matches!(self.cells[Self::idx(ux, uy)], Cell::Floor | Cell::Exit)
                    && dist[Self::idx(ux, uy)] == u32::MAX
                {
                    dist[Self::idx(ux, uy)] = cur_d + 1;
                    q.push_back((ux, uy));
                }
            }
        }
        dist
    }

    pub fn bfs_path(&self, start: (usize, usize), goal: (usize, usize)) -> Option<Vec<(usize, usize)>> {
        let mut parent: Vec<Option<(usize, usize)>> = vec![None; LAB_W * LAB_H];
        let mut visited = vec![false; LAB_W * LAB_H];
        let mut q = VecDeque::new();
        visited[Self::idx(start.0, start.1)] = true;
        q.push_back(start);

        while let Some((x, y)) = q.pop_front() {
            if (x, y) == goal {
                let mut path = vec![goal];
                let mut cur = goal;
                while cur != start {
                    cur = parent[Self::idx(cur.0, cur.1)]?;
                    path.push(cur);
                }
                path.reverse();
                return Some(path);
            }
            for (dx, dy) in [(0isize, -1isize), (0, 1), (-1, 0), (1, 0)] {
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                if nx < 0 || ny < 0 || nx >= LAB_W as isize || ny >= LAB_H as isize {
                    continue;
                }
                let (ux, uy) = (nx as usize, ny as usize);
                if !visited[Self::idx(ux, uy)]
                    && matches!(self.cells[Self::idx(ux, uy)], Cell::Floor | Cell::Exit)
                {
                    visited[Self::idx(ux, uy)] = true;
                    parent[Self::idx(ux, uy)] = Some((x, y));
                    q.push_back((ux, uy));
                }
            }
        }
        None
    }

    /// Charges the Containment Capacitor from real VEXPL user actions (`3 actions = +1 Ammo`).
    pub fn record_user_workspace_action(&mut self) {
        if self.game_over || self.ammo >= MAX_AMMO {
            return;
        }
        self.capacitor += 1;
        if self.capacitor >= CAPACITOR_STEPS {
            self.capacitor = 0;
            self.ammo = (self.ammo + 1).min(MAX_AMMO);
            self.status_line = format!("Capacitor full! +1 Breach Charge ({}/{MAX_AMMO})", self.ammo);
        }
    }

    /// Moves player 1 tile, or fires Breach if `breach_armed` is active.
    pub fn step_or_breach(
        &mut self,
        dir: Direction,
        now_secs: f64,
        agent_roster: &[(String, String, [u8; 3])],
        config_dir: &Path,
    ) {
        if self.game_over {
            return;
        }
        self.facing = dir;
        if self.breach_armed {
            self.fire_breach(dir, now_secs);
            return;
        }

        let (dx, dy) = dir.delta();
        let nx = self.player_x as isize + dx;
        let ny = self.player_y as isize + dy;
        if nx < 0 || ny < 0 || nx >= LAB_W as isize || ny >= LAB_H as isize {
            return;
        }
        let (ux, uy) = (nx as usize, ny as usize);
        match self.cell(ux, uy) {
            Cell::CopperWall => {
                self.status_line = if self.ammo > 0 {
                    "Copper wall — press BREACH (Space) + direction to melt through".to_string()
                } else {
                    "Copper wall — collect Amber shards to earn Breach ammo".to_string()
                };
                return;
            }
            Cell::AmberBarrier { ttl } => {
                let s = if ttl == 1 { "" } else { "s" };
                let src = self
                    .barrier_sources
                    .get(&(ux, uy))
                    .map(|f| format!(" [{f}]"))
                    .unwrap_or_default();
                self.status_line = if self.ammo > 0 {
                    format!("AI Barrier{src} ({ttl} step{s} left) — Space to Breach or F to Wait!")
                } else {
                    format!("AI Barrier{src} clears in {ttl} step{s} — press F to wait 1 step")
                };
                return;
            }
            Cell::Floor | Cell::Exit => {}
        }

        self.player_x = ux;
        self.player_y = uy;
        self.moves += 1;
        if self.barrier_drop_cooldown > 0 {
            self.barrier_drop_cooldown -= 1;
        }
        self.last_move_dir = Some(dir);
        self.trail.push_back((ux, uy));
        while self.trail.len() > 14 {
            self.trail.pop_front();
        }

        // Biome Transition Announcement + Config Biome Fast Capacitor perk!
        let cur_q = Self::quadrant_of(ux, uy);
        let cur_biome = self.biome_at(ux, uy);
        if self.last_player_quadrant != Some(cur_q) {
            self.last_player_quadrant = Some(cur_q);
            if let Some(sec) = self.sector_at(ux, uy).cloned() {
                self.status_line = format!(
                    "Entered {}/ [{} BIOME · {}]",
                    sec.name,
                    sec.biome.tag(),
                    sec.biome.perk_short()
                );
            }
        }
        if cur_biome == FolderBiome::Config && self.moves % 4 == 0 {
            self.record_user_workspace_action();
        }

        // Collect VEXPL File Shard -> +1 Ammo (capped at MAX_AMMO) + VEXPL overlay & Media Vault bonus
        if let Some(pos) = self.shards.iter().position(|s| (s.x, s.y) == (ux, uy)) {
            let sh = self.shards.remove(pos);
            self.bump_scene();
            let view_bonus = match self.vexpl_overlay_tag.as_str() {
                "Git" if sh.tag == "GIT DIRTY" => 25,
                "Heat" if sh.tag == "HOT" => 25,
                "Size" if sh.tag == "LARGE" => 25,
                _ => 0,
            };
            let base_gain = 35 + sh.bonus_score + view_bonus;
            let gained = if cur_biome == FolderBiome::Media {
                base_gain * 2
            } else {
                base_gain
            };
            self.score += gained;
            let sz_txt = format_short_bytes(sh.size_bytes);
            let vault_tag = if cur_biome == FolderBiome::Media { " [2x VAULT]" } else { "" };
            if self.ammo < MAX_AMMO {
                self.ammo += 1;
                self.status_line = format!(
                    "Captured [{} · {}] +{}pts{vault_tag} · +1 Ammo ({}/{MAX_AMMO})",
                    sh.file_name, sz_txt, gained, self.ammo
                );
            } else {
                self.score += 25;
                self.status_line = format!(
                    "Captured [{} · {}] +{}pts{vault_tag} (Ammo full)",
                    sh.file_name,
                    sz_txt,
                    gained + 25
                );
            }
            self.push_feed(
                "FILE",
                format!("{} ({}) +1 Ammo", sh.file_name, sz_txt),
                sh.rgb,
            );
        }

        // Check Emerald Exit reached!
        if self.cell(ux, uy) == Cell::Exit {
            let full_clean = self.shards.is_empty();
            self.floor += 1;
            let mut bonus = 100 + self.floor * 20;
            if full_clean {
                bonus += 150;
                self.shield_active = true;
            }
            self.score += bonus;
            self.ammo = (self.ammo + 1).min(MAX_AMMO);
            if self.floor > self.best_floor {
                self.best_floor = self.floor;
            }
            if self.score > self.best_score {
                self.best_score = self.score;
            }
            self.save(config_dir);
            self.generate_floor(agent_roster);
            self.status_line = if full_clean {
                format!(
                    "FULL SECTOR CLEANUP! +150 + Aegis Shield · FLOOR {:02} ({}/{MAX_AMMO} ammo)",
                    self.floor, self.ammo
                )
            } else {
                format!(
                    "BREACHED EXIT! Entered FLOOR {:02} (+1 Ammo -> {}/{MAX_AMMO})",
                    self.floor, self.ammo
                )
            };
            return;
        }

        let decay_steps = if cur_biome == FolderBiome::Docs { 2 } else { 1 };
        self.decay_barriers_by(decay_steps);

        // Did player walk directly into a live (unstunned) Sentinel?
        if self.check_sentinel_collision(config_dir) {
            return;
        }

        // Advance Sentinels on player turn in Hybrid & Solo modes
        if matches!(
            self.pace_mode,
            LabyrinthPaceMode::Hybrid | LabyrinthPaceMode::SoloTurnBased
        ) {
            self.advance_all_sentinels(1, true, config_dir);
        }
    }

    /// Consumes 1 earned Ammo charge to fire an EMP bolt (3 tiles), shatter an adjacent AI Barrier,
    /// or melt an adjacent interior Copper Wall.
    pub fn fire_breach(&mut self, dir: Direction, now_secs: f64) -> bool {
        self.breach_armed = false;
        self.facing = dir;
        if self.game_over {
            return false;
        }
        if self.ammo == 0 {
            self.status_line = "No ammo! Collect Amber shards or work in VEXPL to charge".to_string();
            return false;
        }

        let (dx, dy) = dir.delta();
        let mut beam_cells = Vec::new();

        // 1. Check line-of-sight for an Annoyance Sentinel first
        //    (CODE Biome perk: EMP reaches +1 tile farther -> 4 tiles instead of 3!)
        let cur_biome = self.biome_at(self.player_x, self.player_y);
        let max_range = if cur_biome == FolderBiome::Code { 4isize } else { 3isize };
        for step in 1..=max_range {
            let tx = self.player_x as isize + dx * step;
            let ty = self.player_y as isize + dy * step;
            if tx < 0 || ty < 0 || tx >= LAB_W as isize || ty >= LAB_H as isize {
                break;
            }
            let (ux, uy) = (tx as usize, ty as usize);
            beam_cells.push((ux, uy));

            if let Some(si) = self.sentinels.iter().position(|s| s.x == ux && s.y == uy) {
                self.ammo -= 1;
                let kind = self.sentinels[si].kind;
                let cs = self.sentinels[si].callsign.clone();
                let detail = self.sentinels[si].last_file.clone();
                let was_stunned = self.sentinels[si].stunned_turns > 0;
                let bloat_bounty = if cur_biome == FolderBiome::Bloat { 60 } else { 0 };
                let config_bonus = if cur_biome == FolderBiome::Config { 15 } else { 0 };

                // Destructible Purge:
                // - StaleJunk purges in 1 hit (+90 + 1 Capacitor)
                // - BloatHog cracks armor on 1st hit (2 -> 1 HP) & purges on 2nd hit (+120)
                // - Any already-stunned Annoyance shatters & purges on a 2nd EMP hit!
                let should_purge = kind == AnnoyanceKind::StaleJunk
                    || (kind == AnnoyanceKind::BloatHog && self.sentinels[si].hp <= 1)
                    || was_stunned;

                self.last_blast_cells = beam_cells;
                self.last_blast_origin = (self.player_x, self.player_y);
                self.last_blast_dir = dir;
                self.last_blast_at = now_secs;

                if should_purge {
                    let (px, py) = (self.sentinels[si].x, self.sentinels[si].y);
                    self.sentinels.remove(si);
                    self.combo += 1;
                    self.purged_count += 1;
                    let base = match kind {
                        AnnoyanceKind::BloatHog => 120,
                        AnnoyanceKind::StaleJunk => 90,
                        _ => 80,
                    };
                    let pts = (base + bloat_bounty + config_bonus) * self.combo.min(4);
                    self.score += pts;
                    self.last_blast_shattered = Some((px, py, true));
                    self.bump_scene();
                    if kind == AnnoyanceKind::StaleJunk || cur_biome == FolderBiome::Bloat {
                        self.record_user_workspace_action();
                    }
                    self.status_line = format!(
                        "PURGED [{cs}] ({detail})! +{pts}pts (x{} COMBO · {}/{MAX_AMMO} ammo)",
                        self.combo, self.ammo
                    );
                    self.push_feed(
                        "PURGE",
                        format!("[{cs}] {detail} (+{pts} x{})", self.combo),
                        [192, 132, 252],
                    );
                    return true;
                }

                // Otherwise: crack armor / stun 3 turns & knockback 2 tiles!
                if self.sentinels[si].hp > 1 {
                    self.sentinels[si].hp -= 1;
                }
                self.score += 50 + bloat_bounty + config_bonus;
                self.sentinels[si].stunned_turns = 3;
                for _ in 0..2 {
                    let kx = self.sentinels[si].x as isize + dx;
                    let ky = self.sentinels[si].y as isize + dy;
                    if kx > 0
                        && ky > 0
                        && kx < LAB_W as isize - 1
                        && ky < LAB_H as isize - 1
                        && self.cell(kx as usize, ky as usize) == Cell::Floor
                        && !self
                            .sentinels
                            .iter()
                            .enumerate()
                            .any(|(j, s)| j != si && s.x == kx as usize && s.y == ky as usize)
                    {
                        self.sentinels[si].x = kx as usize;
                        self.sentinels[si].y = ky as usize;
                    } else {
                        break;
                    }
                }
                if cur_biome == FolderBiome::Bloat {
                    self.record_user_workspace_action();
                }
                self.last_blast_shattered = None;
                self.status_line = if kind == AnnoyanceKind::BloatHog {
                    format!(
                        "CRACKED [{cs}] armor (1 HP left, stunned 3 steps)! Hit again to purge ({}/{MAX_AMMO})",
                        self.ammo
                    )
                } else {
                    format!(
                        "EMP HIT [{cs}]! Stunned 3 steps (hit again to purge · {}/{MAX_AMMO} ammo)",
                        self.ammo
                    )
                };
                return true;
            }

            // Stop beam at solid tiles (handle adjacent shatter/breach on step == 1)
            match self.cell(ux, uy) {
                Cell::AmberBarrier { .. } if step == 1 => {
                    self.ammo -= 1;
                    self.cells[Self::idx(ux, uy)] = Cell::Floor;
                    let src = self.barrier_sources.remove(&(ux, uy));
                    self.bump_scene();
                    self.score += 25;
                    self.last_blast_cells = vec![(ux, uy)];
                    self.last_blast_origin = (self.player_x, self.player_y);
                    self.last_blast_dir = dir;
                    self.last_blast_shattered = Some((ux, uy, false));
                    self.last_blast_at = now_secs;
                    self.status_line = format!("Shattered AI Barrier! ({}/{MAX_AMMO} ammo)", self.ammo);
                    self.push_feed(
                        "BREACH",
                        format!(
                            "Shattered barrier{}",
                            src.map(|s| format!(" ({s})")).unwrap_or_default()
                        ),
                        [192, 132, 252],
                    );
                    return true;
                }
                Cell::CopperWall if step == 1 && Self::is_interior_wall(ux, uy) => {
                    self.ammo -= 1;
                    self.cells[Self::idx(ux, uy)] = Cell::Floor;
                    self.bump_scene();
                    self.score += 15;
                    self.last_blast_cells = vec![(ux, uy)];
                    self.last_blast_origin = (self.player_x, self.player_y);
                    self.last_blast_dir = dir;
                    self.last_blast_shattered = Some((ux, uy, true));
                    self.last_blast_at = now_secs;
                    self.status_line = format!("Breached Copper Wall! ({}/{MAX_AMMO} ammo)", self.ammo);
                    return true;
                }
                Cell::CopperWall | Cell::AmberBarrier { .. } => {
                    break;
                }
                Cell::Floor | Cell::Exit => {}
            }
        }

        // If fired down an empty corridor or at outer border wall, preserve ammo with helpful hint
        self.status_line = "No barrier, interior wall, or Sentinel in aim (ammo preserved)".to_string();
        false
    }

    /// Reacts to a live VEXPL AI / disk event — making the AI's workspace activity drive Sentinel moves!
    pub fn on_live_vexpl_event(
        &mut self,
        kind: ActivityKind,
        callsign: &str,
        actor_name: &str,
        file_label: &str,
        rgb: [u8; 3],
        is_alert: bool,
        now_secs: f64,
        config_dir: &Path,
    ) {
        if self.game_over || !self.active_3d_mode || self.pace_mode == LabyrinthPaceMode::SoloTurnBased {
            return;
        }
        if self.sentinels.is_empty() {
            return;
        }
        // Adopt the active AI agent's identity onto a matching or AiThrash sentinel (without corrupting BloatHog/DirtyDrift kinds!)
        let mut s_idx = 0usize;
        if !callsign.is_empty() && callsign != "DSK" && callsign != "!!" {
            if let Some(pos) = self.sentinels.iter().position(|s| s.callsign == callsign) {
                s_idx = pos;
            } else if let Some(ai_pos) = self
                .sentinels
                .iter()
                .position(|s| s.kind == AnnoyanceKind::AiThrash)
            {
                s_idx = ai_pos;
                self.sentinels[ai_pos].callsign = callsign.to_string();
                self.sentinels[ai_pos].actor_name = actor_name.to_string();
                self.sentinels[ai_pos].rgb = rgb;
            }
        }
        let short_file: String = file_label.chars().take(24).collect();
        let is_scan = matches!(kind, ActivityKind::Read | ActivityKind::Search);
        self.last_pipe_pulse = Some((now_secs, rgb, is_scan, s_idx));
        let act_tag = if is_alert {
            "ALERT"
        } else {
            match kind {
                ActivityKind::Created => "CREATE",
                ActivityKind::Modified => "EDIT",
                ActivityKind::Removed => "DELETE",
                ActivityKind::Read => "READ",
                ActivityKind::Search => "SEARCH",
                ActivityKind::Rename | ActivityKind::Permission => "PERM",
                ActivityKind::Agent => "AGENT",
            }
        };
        self.sentinels[s_idx].last_action = act_tag.to_string();
        self.sentinels[s_idx].last_file = short_file.clone();

        self.ai_moves += 1;
        if is_alert || kind == ActivityKind::Removed {
            self.status_line = format!("[{callsign}] WATCHDOG SURGE ({short_file}) -> Sentinels x2");
            self.push_feed(
                callsign,
                format!("{act_tag} {short_file} -> Surge x2"),
                [248, 113, 113],
            );
            self.advance_all_sentinels(2, false, config_dir);
        } else if matches!(kind, ActivityKind::Modified | ActivityKind::Created) {
            if self.try_drop_ai_barrier_near_player(&short_file) {
                self.status_line = format!(
                    "[{callsign}] edited {short_file} -> Barrier ({BARRIER_TTL_TURNS} steps)"
                );
                self.push_feed(
                    callsign,
                    format!("{act_tag} {short_file} -> Barrier ({BARRIER_TTL_TURNS}t)"),
                    [251, 191, 36],
                );
            } else {
                self.status_line = format!("[{callsign}] edited {short_file} -> Sentinels advance");
                self.push_feed(
                    callsign,
                    format!("{act_tag} {short_file} -> Advance"),
                    rgb,
                );
                self.advance_all_sentinels(1, false, config_dir);
            }
        } else {
            self.status_line = format!("[{callsign}] scanned {short_file} -> Sentinel scan sweep");
            self.push_feed(
                callsign,
                format!("{act_tag} {short_file} -> Scan"),
                rgb,
            );
            self.advance_all_sentinels(1, false, config_dir);
        }
    }

    fn try_drop_ai_barrier_near_player(&mut self, source_file: &str) -> bool {
        // Strict cooldown & max 2 barriers so barriers NEVER vanish-and-respawn or spam!
        if self.barrier_drop_cooldown > 0 {
            return false;
        }
        let cur_barriers = self
            .cells
            .iter()
            .filter(|c| matches!(c, Cell::AmberBarrier { .. }))
            .count();
        if cur_barriers >= 2 {
            return false;
        }
        // Only drop 2-3 tiles ahead along path to Exit — NEVER directly adjacent to the player!
        let exit_pos = (LAB_W - 2, LAB_H - 2);
        let Some(path) = self.bfs_path((self.player_x, self.player_y), exit_pos) else {
            return false;
        };
        let target_opt = path.get(3).or_else(|| path.get(2)).copied();
        let Some((bx, by)) = target_opt else {
            return false;
        };
        let manhattan =
            (bx as isize - self.player_x as isize).abs() + (by as isize - self.player_y as isize).abs();
        if manhattan <= 1
            || (bx, by) == exit_pos
            || self.shards.iter().any(|s| (s.x, s.y) == (bx, by))
            || self.sentinels.iter().any(|s| (s.x, s.y) == (bx, by))
        {
            return false;
        }
        if self.cells[Self::idx(bx, by)] == Cell::Floor {
            self.cells[Self::idx(bx, by)] = Cell::AmberBarrier {
                ttl: BARRIER_TTL_TURNS,
            };
            // Hard no-trap guarantee: player must always keep at least 1 open adjacent tile!
            let open_adj = [(0isize, -1isize), (0, 1), (-1, 0), (1, 0)]
                .iter()
                .filter(|&&(dx, dy)| {
                    let nx = self.player_x as isize + dx;
                    let ny = self.player_y as isize + dy;
                    nx >= 0
                        && ny >= 0
                        && nx < LAB_W as isize
                        && ny < LAB_H as isize
                        && matches!(self.cell(nx as usize, ny as usize), Cell::Floor | Cell::Exit)
                })
                .count();
            if open_adj == 0 {
                self.cells[Self::idx(bx, by)] = Cell::Floor;
                return false;
            }
            if !source_file.is_empty() {
                self.barrier_sources
                    .insert((bx, by), source_file.to_string());
            }
            self.barrier_drop_cooldown = BARRIER_DROP_COOLDOWN;
            self.bump_scene();
            return true;
        }
        false
    }

    fn decay_barriers_by(&mut self, amount: u8) {
        let mut changed = false;
        let mut any_cleared = false;
        for y in 0..LAB_H {
            for x in 0..LAB_W {
                let idx = Self::idx(x, y);
                if let Cell::AmberBarrier { ttl } = self.cells[idx] {
                    if ttl <= amount {
                        self.cells[idx] = Cell::Floor;
                        self.barrier_sources.remove(&(x, y));
                        changed = true;
                        any_cleared = true;
                    } else {
                        self.cells[idx] = Cell::AmberBarrier { ttl: ttl - amount };
                        changed = true;
                    }
                }
            }
        }
        if any_cleared {
            // Guarantee at least 6 barrier-free steps after a barrier clears so it never pops right back!
            self.barrier_drop_cooldown = self.barrier_drop_cooldown.max(6);
        }
        if changed {
            self.bump_scene();
        }
    }

    fn advance_all_sentinels(&mut self, steps: usize, allow_barrier_drops: bool, config_dir: &Path) {
        for _ in 0..steps {
            if self.game_over {
                break;
            }
            for i in 0..self.sentinels.len() {
                if self.sentinels[i].stunned_turns > 0 {
                    self.sentinels[i].stunned_turns -= 1;
                    // If a stunned Sentinel wakes up while overlapping the player, push it 1 tile away instead of instant-killing
                    if self.sentinels[i].stunned_turns == 0
                        && self.sentinels[i].x == self.player_x
                        && self.sentinels[i].y == self.player_y
                    {
                        self.push_sentinel_off_player(i);
                    }
                    continue;
                }
                self.sentinels[i].step_tick = self.sentinels[i].step_tick.wrapping_add(1);
                let kind = self.sentinels[i].kind;
                let tick = self.sentinels[i].step_tick;
                let start = (self.sentinels[i].x, self.sentinels[i].y);
                let goal = (self.player_x, self.player_y);

                // BloatHog is heavy/massive: moves every 2nd step!
                if kind == AnnoyanceKind::BloatHog && tick % 2 == 1 {
                    continue;
                }

                // DirtyDrift drops an Amber Uncommitted Firewall at most every 12th step when board is clear & off cooldown!
                if allow_barrier_drops
                    && kind == AnnoyanceKind::DirtyDrift
                    && tick % 12 == 0
                    && self.barrier_summary().is_none()
                    && self.barrier_drop_cooldown == 0
                {
                    let src = self.sentinels[i].last_file.clone();
                    if self.try_drop_ai_barrier_near_player(&src) {
                        self.push_feed(
                            "DIRTY",
                            format!("Uncommitted barrier ({src}) · {BARRIER_TTL_TURNS}t"),
                            [251, 191, 36],
                        );
                    }
                }

                // BrokenSymlink Phantom: every 4th step can phase 1 tile through an interior wall toward player!
                if kind == AnnoyanceKind::BrokenSymlink && tick % 4 == 0 {
                    let dx = (goal.0 as isize - start.0 as isize).signum();
                    let dy = (goal.1 as isize - start.1 as isize).signum();
                    let (step_x, step_y) = if (goal.0 as isize - start.0 as isize).abs()
                        >= (goal.1 as isize - start.1 as isize).abs()
                    {
                        (dx, 0)
                    } else {
                        (0, dy)
                    };
                    let wx = start.0 as isize + step_x;
                    let wy = start.1 as isize + step_y;
                    let lx = start.0 as isize + step_x * 2;
                    let ly = start.1 as isize + step_y * 2;
                    if wx > 0
                        && wy > 0
                        && lx > 0
                        && ly > 0
                        && (lx as usize) < LAB_W - 1
                        && (ly as usize) < LAB_H - 1
                        && self.cell(wx as usize, wy as usize) == Cell::CopperWall
                        && matches!(self.cell(lx as usize, ly as usize), Cell::Floor | Cell::Exit)
                    {
                        let occupied = self
                            .sentinels
                            .iter()
                            .enumerate()
                            .any(|(j, s)| j != i && s.x == lx as usize && s.y == ly as usize);
                        if !occupied {
                            self.sentinels[i].x = lx as usize;
                            self.sentinels[i].y = ly as usize;
                            continue;
                        }
                    }
                }

                // DuplicateClone: mirrors the player's last movement direction when clear (falls back to BFS)
                if kind == AnnoyanceKind::DuplicateClone {
                    if let Some(mdir) = self.last_move_dir {
                        let (mdx, mdy) = mdir.delta();
                        let mx = start.0 as isize - mdx;
                        let my = start.1 as isize - mdy;
                        if mx > 0 && my > 0 && (mx as usize) < LAB_W - 1 && (my as usize) < LAB_H - 1
                        {
                            let (ux, uy) = (mx as usize, my as usize);
                            if matches!(self.cell(ux, uy), Cell::Floor | Cell::Exit)
                                && !self
                                    .sentinels
                                    .iter()
                                    .enumerate()
                                    .any(|(j, s)| j != i && s.x == ux && s.y == uy)
                            {
                                self.sentinels[i].x = ux;
                                self.sentinels[i].y = uy;
                                continue;
                            }
                        }
                    }
                }

                // Default tactical BFS chase toward player
                if let Some(path) = self.bfs_path(start, goal) {
                    if let Some(&(nx, ny)) = path.get(1) {
                        let occupied_by_other = self
                            .sentinels
                            .iter()
                            .enumerate()
                            .any(|(j, s)| j != i && s.x == nx && s.y == ny);
                        if !occupied_by_other {
                            self.sentinels[i].x = nx;
                            self.sentinels[i].y = ny;
                        }
                    }
                }
            }
            if self.check_sentinel_collision(config_dir) {
                break;
            }
        }
    }

    fn push_sentinel_off_player(&mut self, idx: usize) {
        let Some((sx, sy)) = self.sentinels.get(idx).map(|s| (s.x, s.y)) else {
            return;
        };
        for (dx, dy) in [(0isize, -1isize), (0, 1), (-1, 0), (1, 0)] {
            let nx = sx as isize + dx;
            let ny = sy as isize + dy;
            if nx > 0 && ny > 0 && (nx as usize) < LAB_W - 1 && (ny as usize) < LAB_H - 1 {
                let (ux, uy) = (nx as usize, ny as usize);
                if matches!(self.cell(ux, uy), Cell::Floor | Cell::Exit)
                    && (ux, uy) != (self.player_x, self.player_y)
                    && !self
                        .sentinels
                        .iter()
                        .enumerate()
                        .any(|(j, s)| j != idx && s.x == ux && s.y == uy)
                {
                    self.sentinels[idx].x = ux;
                    self.sentinels[idx].y = uy;
                    return;
                }
            }
        }
    }

    fn check_sentinel_collision(&mut self, config_dir: &Path) -> bool {
        if let Some(idx) = self
            .sentinels
            .iter()
            .position(|s| s.stunned_turns == 0 && s.x == self.player_x && s.y == self.player_y)
        {
            // If Copper Aegis Shield is active (earned from real VEXPL Git commit), deflect, stun & push back!
            if self.shield_active {
                self.shield_active = false;
                self.sentinels[idx].stunned_turns = 3;
                self.push_sentinel_off_player(idx);
                let cs = self.sentinels[idx].callsign.clone();
                self.status_line = format!("COPPER AEGIS deflected [{cs}]! Sentinel stunned 3 turns");
                return false;
            }
            let cs = self.sentinels[idx].callsign.clone();
            self.game_over = true;
            if self.floor > self.best_floor {
                self.best_floor = self.floor;
            }
            if self.score > self.best_score {
                self.best_score = self.score;
            }
            self.save(config_dir);
            self.status_line = format!(
                "CONTAINED BY [{cs}] on FLOOR {:02}! Press New Run to retry",
                self.floor
            );
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifty_random_labyrinths_are_all_bfs_solvable_with_reachable_shards() {
        let roster = vec![
            ("CDX".to_string(), "Codex".to_string(), [192, 132, 252]),
            ("AGY".to_string(), "Antigravity".to_string(), [56, 189, 248]),
        ];
        for i in 0..50u64 {
            let mut st = LabyrinthState::default();
            st.start_new_run(&format!("workspace_{i}"), i * 7919 + 13, &roster);
            for floor in 1..=3 {
                st.floor = floor;
                st.generate_floor(&roster);
                let exit = (LAB_W - 2, LAB_H - 2);
                let path = st.bfs_path((1, 1), exit);
                assert!(path.is_some(), "seed {i} floor {floor} must be solvable");
                let dists = st.bfs_distances((1, 1));
                for sh in &st.shards {
                    assert_ne!(
                        dists[LabyrinthState::idx(sh.x, sh.y)],
                        u32::MAX,
                        "shard at ({},{}) must be reachable",
                        sh.x,
                        sh.y
                    );
                }
            }
        }
    }

    #[test]
    fn earned_ammo_breaches_barriers_interior_walls_and_stuns_sentinels() {
        let tmp = std::env::temp_dir().join(format!("vexpl_lab_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut st = LabyrinthState::default();
        st.pace_mode = LabyrinthPaceMode::SoloTurnBased;
        // Start with 0 ammo -> cannot fire
        assert_eq!(st.ammo, 0);
        assert!(!st.fire_breach(Direction::Right, 1.0));

        // 3 user workspace actions charge capacitor -> +1 ammo
        st.record_user_workspace_action();
        st.record_user_workspace_action();
        assert_eq!(st.ammo, 0);
        st.record_user_workspace_action();
        assert_eq!(st.ammo, 1);

        // Place an AI barrier right of player -> Breach shatters it
        st.cells[LabyrinthState::idx(2, 1)] = Cell::AmberBarrier { ttl: 7 };
        assert!(st.fire_breach(Direction::Right, 2.0));
        assert_eq!(st.cell(2, 1), Cell::Floor);
        assert_eq!(st.ammo, 0);

        // Outer border wall cannot be breached (preserves ammo)
        st.ammo = 2;
        assert!(!st.fire_breach(Direction::Up, 3.0));
        assert_eq!(st.ammo, 2);

        // Interior copper wall CAN be breached
        st.cells[LabyrinthState::idx(2, 1)] = Cell::CopperWall;
        assert!(st.fire_breach(Direction::Right, 4.0));
        assert_eq!(st.cell(2, 1), Cell::Floor);
        assert_eq!(st.ammo, 1);

        // Sentinel 2 tiles away in line-of-sight gets EMP stunned
        st.cells[LabyrinthState::idx(2, 1)] = Cell::Floor;
        st.cells[LabyrinthState::idx(3, 1)] = Cell::Floor;
        st.sentinels[0].x = 3;
        st.sentinels[0].y = 1;
        st.sentinels[0].stunned_turns = 0;
        assert!(st.fire_breach(Direction::Right, 5.0));
        assert_eq!(st.sentinels[0].stunned_turns, 3);
        assert_eq!(st.ammo, 0);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wait_step_decays_barriers_and_counts_steps() {
        let tmp = std::env::temp_dir().join(format!("vexpl_lab_wait_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mut st = LabyrinthState::default();
        st.pace_mode = LabyrinthPaceMode::LiveAiOnly;
        st.cells[LabyrinthState::idx(2, 1)] = Cell::AmberBarrier { ttl: 3 };
        st.barrier_sources
            .insert((2, 1), "labyrinth.rs".to_string());

        assert_eq!(st.barrier_summary(), Some((1, 3)));
        st.wait_step(&tmp);
        assert_eq!(st.barrier_summary(), Some((1, 2)));
        assert!(st.status_line.contains("2 steps"));
        st.wait_step(&tmp);
        assert_eq!(st.barrier_summary(), Some((1, 1)));
        assert!(st.status_line.contains("1 step"));
        st.wait_step(&tmp);
        assert_eq!(st.barrier_summary(), None);
        assert_eq!(st.cell(2, 1), Cell::Floor);

        // Turn-in-place helpers wrap cleanly around all 4 cardinal directions
        assert_eq!(Direction::Up.turn_left(), Direction::Left);
        assert_eq!(Direction::Up.turn_right(), Direction::Right);
        assert_eq!(Direction::Right.turn_right().turn_right(), Direction::Left);

        // Docs biome decays barriers 2x faster on wait_step!
        st.sectors = vec![WorkspaceSector {
            quadrant: 0,
            name: "docs".to_string(),
            file_count: 5,
            total_bytes: 12000,
            git_dirty: 0,
            is_hot: false,
            biome: FolderBiome::Docs,
            max_sub_depth: 1,
            direct_files: 5,
        }];
        st.cells[LabyrinthState::idx(2, 1)] = Cell::AmberBarrier { ttl: 4 };
        st.wait_step(&tmp);
        assert_eq!(st.barrier_summary(), Some((1, 2)));

        // StaleJunk purges in 1 hit & increments combo; BloatHog takes 2 hits!
        st.ammo = 3;
        st.cells[LabyrinthState::idx(2, 1)] = Cell::Floor;
        st.cells[LabyrinthState::idx(3, 1)] = Cell::Floor;
        st.sentinels = vec![
            Sentinel {
                kind: AnnoyanceKind::StaleJunk,
                callsign: "JUNK".to_string(),
                actor_name: "Temp Clutter".to_string(),
                rgb: [234, 179, 8],
                x: 2,
                y: 1,
                hp: 1,
                max_hp: 1,
                step_tick: 0,
                stunned_turns: 0,
                last_action: "JUNK".to_string(),
                last_file: "cache.tmp".to_string(),
            },
            Sentinel {
                kind: AnnoyanceKind::BloatHog,
                callsign: "BLOAT".to_string(),
                actor_name: "Storage Hog".to_string(),
                rgb: [249, 115, 22],
                x: 3,
                y: 1,
                hp: 2,
                max_hp: 2,
                step_tick: 0,
                stunned_turns: 0,
                last_action: "BLOAT".to_string(),
                last_file: "target (2.4 GB)".to_string(),
            },
        ];
        assert!(st.fire_breach(Direction::Right, 10.0));
        assert_eq!(st.sentinels.len(), 1); // StaleJunk purged in 1 hit!
        assert_eq!(st.combo, 1);
        assert!(st.fire_breach(Direction::Right, 11.0));
        assert_eq!(st.sentinels.len(), 1); // BloatHog armor cracked to 1 HP!
        assert_eq!(st.sentinels[0].hp, 1);

        // Waiting out a barrier with a DirtyDrift enemy MUST clear cleanly & enforce cooldown (never pop right back!)
        st.pace_mode = LabyrinthPaceMode::Hybrid;
        st.sectors.clear();
        st.sentinels = vec![Sentinel {
            kind: AnnoyanceKind::DirtyDrift,
            callsign: "DIRTY".to_string(),
            actor_name: "Uncommitted Drift".to_string(),
            rgb: [251, 191, 36],
            x: LAB_W - 2,
            y: 1,
            hp: 1,
            max_hp: 1,
            step_tick: 11, // Next tick is 12!
            stunned_turns: 0,
            last_action: "DIRTY".to_string(),
            last_file: "mod.rs".to_string(),
        }];
        st.cells[LabyrinthState::idx(2, 1)] = Cell::AmberBarrier { ttl: 1 };
        st.barrier_drop_cooldown = 0;
        st.wait_step(&tmp);
        assert_eq!(st.barrier_summary(), None, "barrier must clear on wait_step without respawning");
        assert!(st.barrier_drop_cooldown >= 6, "cooldown must prevent immediate respawn");

        let _ = fs::remove_dir_all(&tmp);
    }
}
