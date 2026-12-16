use crate::agent_bridge::{
    has_vexpl_agents_md_block, install_harness_hook, install_universal_hook_script,
    install_vexpl_agents_md_block, is_harness_hook_installed, load_registered_agents,
    onboarding_prompt_text, remove_harness_hook, remove_vexpl_agents_md_block,
    save_registered_agents, universal_hook_one_liner, universal_hook_script_path,
    write_vexpl_connect_doc, AgentBridgeEvent, HarnessTarget, HookOptions, RegisteredAgent,
};
use crate::archives::copy_dir_recursive;
use crate::cache::{
    clear_all_cache, delete_cache_entry, list_cache_entries, load_tree_snapshot,
    save_tree_snapshot, CacheEntryInfo,
};
use crate::classifier::{custom_rules_path, load_custom_rules, save_custom_rules};
use crate::hotkeys::{
    Action, AppActionEvent, HotkeyCategory, HotkeyStore, ALL_ACTIONS, ALL_HOTKEY_CATEGORIES,
};
use crate::integrations::{
    inspect_ai_model_file, inspect_git_repo, install_mcpmount_windows, launch_ide_target,
    launch_markdown_app, pick_free_windows_drive_letter, scaffold_workspace_blueprint,
    scan_ai_ecosystem_blocking, scan_markdown_folder, AiEcosystemSnapshot, AiModelHeaderInfo,
    GitRepoInfo, MarkdownDocSummary, WorkspaceBlueprint, ALL_BLUEPRINTS,
};
use crate::vault::{
    audit_folder_secrets, encryption_backend_label, export_vault_to_dotenv,
    generate_dotenv_example, import_dotenv_into_vault, load_vault, now_epoch_ms, save_vault,
    shield_gitignore, vault_dir, FolderSecretAudit, SecretEntry, SecretGroup, ALL_SECRET_GROUPS,
};
use crate::platform::{
    FerryPeer, FolderProperties, PlatformAdapter, PlatformHandle, RustyFilesLiveState,
    RustyFilesRecentFolder, TerminalKind, VirtualFolderSpec, VirtualMountEntry,
};
use crate::scanner::{
    format_bytes, format_datetime, format_number, list_direct_files, nat_cmp, truncate_str,
    ActivityKind, Category, DirectFileEntry, NodeId, WatcherCommand, ALL_CATEGORIES,
};
use crate::scene::{face_label, VoxelWorldState, DEFAULT_CAMERA_Z, MAX_CAMERA_Z, MIN_CAMERA_Z};
use crate::settings::{AppSettings, CacheExitPolicy, RightWidgetKind};
use crate::textures::{FaceKind, VoxelTextureCache};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use chrono::Local;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    Files,
    Create,
    Specs,
    AiHub,
    Markdown,
    Vault,
    RustyFiles,
}

#[derive(Debug, Clone)]
pub enum LiveDiffLine {
    Context(usize, String),
    Added(usize, String),
    Removed(usize, String),
}

#[derive(Debug, Clone)]
pub struct AgentTouchedFile {
    pub path: PathBuf,
    pub file_name: String,
    pub callsign: String,
    pub actor: String,
    pub rgb: [u8; 3],
    pub action_label: String,
    pub time_str: String,
}

#[derive(Debug, Clone)]
pub struct NotificationEntry {
    pub time_str: String,
    pub message: String,
    pub is_err: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderClipboardOp {
    Copy,
    Cut,
}

#[derive(Debug, Clone)]
pub struct FolderClipboard {
    pub path: PathBuf,
    pub name: String,
    pub op: FolderClipboardOp,
    pub is_archive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileSort {
    Name,
    Size,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimapDock {
    Right,
    Left,
    Floating,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualFolderMode {
    FuseOverlay,
    FuseBind,
    VirtioFs,
    SymlinkCollection,
    McpfsFuse,
    McpfsVirtioFs,
    McpmountWinFsp,
}

#[derive(Resource)]
pub struct UiState {
    pub drawer_open: bool,
    pub drawer_tab: DrawerTab,
    pub search_query: String,
    pub request_focus_search: bool,
    pub file_filter: String,
    pub file_sort: FileSort,
    pub selected_category: Option<Category>,
    pub highlight_file: Option<String>,
    pub cached_files_folder: String,
    pub cached_files_gen: u64,
    pub direct_files: Vec<DirectFileEntry>,
    pub selected_files: Vec<String>,
    pub editing_file_path: Option<PathBuf>,
    pub editing_file_content: String,
    pub editing_file_dirty: bool,
    pub editor_follow_agent: bool,
    pub show_ide_editor: bool,
    /// 0 = Code editor, 1 = Live Diff view
    pub editor_view_mode: u8,
    pub editing_prev_content: String,
    pub editing_live_diff: Vec<LiveDiffLine>,
    pub editing_diff_stats: (usize, usize),
    /// (badge e.g. "[AG] WRITE", rgb, time_str, timestamp)
    pub editing_last_agent_badge: Option<(String, [u8; 3], String, f64)>,
    /// Set when file changed on disk while user had unsaved manual edits (non-destructive reload prompt!)
    pub editing_external_changed: Option<(String, [u8; 3])>,
    /// Strictly files touched by AI agents (MRU up to 10) for Live IDE tabs
    pub agent_touched_files: Vec<AgentTouchedFile>,
    pub renaming_file: Option<String>,
    pub rename_input: String,
    pub confirm_delete_file: Option<PathBuf>,
    pub convert_target_file: Option<PathBuf>,
    pub convert_format_input: String,

    // Create Hub (Left Face) & Back Folder Operations / Clipboard
    pub new_sibling_folder_name: String,
    pub new_child_folder_name: String,
    pub new_file_name: String,
    pub new_file_in_parent: bool,
    pub new_file_template_idx: usize,
    pub new_file_open_after: bool,
    pub folder_clipboard: Option<FolderClipboard>,
    pub paste_folder_in_parent: bool,
    pub rename_folder_for_path: PathBuf,
    pub rename_folder_input: String,
    pub confirm_delete_folder: Option<PathBuf>,
    pub folder_props_cache_path: PathBuf,
    pub folder_props: FolderProperties,

    // Right-Side Guides, Notifications & Inline Minimap
    pub right_panel_open: bool,
    pub live_watch_paused: bool,
    pub show_controls_widget: bool,
    pub show_legend: bool,
    pub show_notifications: bool,
    pub right_widget_order: Vec<RightWidgetKind>,
    pub dragging_right_widget: Option<RightWidgetKind>,
    pub notifications: VecDeque<NotificationEntry>,
    pub last_toast_recorded: Option<(String, f64)>,
    pub last_hot_update_recorded: u64,
    pub minimap_pinned: bool,
    pub minimap_pos: Option<egui::Pos2>,
    pub minimap_dock: MinimapDock,
    pub minimap_dragging: bool,
    pub style_applied: bool,
    pub vexpl_icon_tex: Option<egui::TextureHandle>,
    pub vexpl_logo_tex: Option<egui::TextureHandle>,

    // Menu modals & root picker state
    pub show_onboarding: bool,
    pub onboarding_path_input: String,
    pub onboarding_remember_root: bool,
    pub browse_for_onboarding: bool,
    pub browse_for_cache_dir: bool,
    pub persistent_notice: Option<(String, bool)>,
    // Opt-in Tree Snapshot Cache Manager (OFF by default)
    pub cache_enabled: bool,
    pub cache_dir: Option<PathBuf>,
    pub cache_exit_policy: CacheExitPolicy,
    pub show_cache_manager: bool,
    pub cache_confirm_location: bool,
    pub cache_dir_input: String,
    pub cache_entries: Vec<CacheEntryInfo>,
    pub cache_confirm_clear_all: bool,
    pub show_exit_cache_prompt: bool,
    pub exit_prompt_remember: bool,
    pub request_app_exit: bool,
    pub confirmed_exit_now: bool,
    pub show_set_root_modal: bool,
    pub set_root_input: String,
    pub pending_warn_root: Option<PathBuf>,
    pub recent_roots: Vec<PathBuf>,
    pub show_help_controls: bool,
    pub show_about_modal: bool,
    pub show_hotkey_station: bool,
    pub hotkey_filter: String,
    pub hotkey_category: Option<HotkeyCategory>,
    pub show_file_rules_modal: bool,
    pub custom_ext_rules: HashMap<String, Category>,
    pub new_rule_ext: String,
    pub new_rule_cat: Category,
    // Virtual Folders (Linux FUSE/virtio-fs/MCPFS & Windows mcpmount/WinFsp) modal state
    pub show_virtual_folders_modal: bool,
    pub vfs_mode: VirtualFolderMode,
    pub vfs_mount_input: String,
    pub vfs_sources_input: String,
    pub vfs_tag_input: String,
    pub vfs_mcp_url_input: String,
    pub vfs_mcp_server_name: String,
    pub vfs_mcp_is_remote: bool,
    pub vfs_mcp_cmd_input: String,
    pub vfs_mcp_args_input: String,
    pub vfs_mounts_cache: Vec<VirtualMountEntry>,
    pub mcpmount_installing: bool,
    // AI Agent Onboarding Bridge, IDEs, MCP, Git & Model Inspector state
    pub ai_snapshot: AiEcosystemSnapshot,
    pub ai_scan_tx: Sender<AiEcosystemSnapshot>,
    pub ai_scan_rx: Mutex<Receiver<AiEcosystemSnapshot>>,
    pub ai_scan_in_progress: bool,
    pub registered_agents: Vec<RegisteredAgent>,
    pub show_manual_agent_form: bool,
    pub manual_agent_name: String,
    pub manual_agent_kind: String,
    pub manual_agent_cmd: String,
    pub manual_agent_desc: String,
    /// Side 1 / Side 2 onboarding scope & hook options
    pub hook_scope_root: bool,
    pub hook_opts: HookOptions,
    pub git_cache_folder: PathBuf,
    pub git_info: Option<GitRepoInfo>,
    pub git_scan_tx: Sender<(PathBuf, Option<GitRepoInfo>)>,
    pub git_scan_rx: Mutex<Receiver<(PathBuf, Option<GitRepoInfo>)>>,
    // Dedicated AI Markdown Scanner & Built-In Editor/Preview state
    pub md_cache_folder: PathBuf,
    pub md_scope_entire_root: bool,
    pub md_filter_ai_only: bool,
    pub md_search_query: String,
    pub md_docs: Vec<MarkdownDocSummary>,
    pub md_editor_path: Option<PathBuf>,
    pub md_editor_content: String,
    pub md_editor_dirty: bool,
    pub md_editor_view_mode: u8, // 0 = Split, 1 = Edit, 2 = Preview
    // VEXPL-Owned Live Telemetry Terminal & Root-Up Watchdog Manager UI state
    pub show_telemetry_terminal: bool,
    pub telemetry_filter: u8, // 0=All, 1=Agents, 2=Disk, 3=Writes, 4=Deletes, 5=Perms, 6=Alerts
    pub show_watchdog_manager: bool,
    pub watchdog_new_pattern: String,
    pub watchdog_new_muted: String,
    // Dedicated Encrypted Secrets Vault (Git / .env / AI API Keys / MCP) state
    pub vault_loaded: bool,
    pub vault_entries: Vec<SecretEntry>,
    pub vault_selected_keys: Vec<String>,
    pub vault_revealed_keys: Vec<String>,
    pub vault_filter_group: Option<SecretGroup>,
    pub vault_search: String,
    pub vault_new_key: String,
    pub vault_new_value: String,
    pub vault_new_value_visible: bool,
    pub vault_new_group: SecretGroup,
    pub vault_new_note: String,
    pub vault_audit_folder: PathBuf,
    pub vault_audit: FolderSecretAudit,
    pub vault_error: Option<String>,
    pub scaffold_new_subdir: String,
    pub selected_blueprint: WorkspaceBlueprint,
    pub model_inspect_cache: HashMap<PathBuf, Option<AiModelHeaderInfo>>,
    // Optional RustyFiles integration state
    pub rustyfiles_exe: Option<PathBuf>,
    pub directlook_exe: Option<PathBuf>,
    pub inalterm_exe: Option<PathBuf>,
    pub hyperdownload_exe: Option<PathBuf>,
    pub hypertask_exe: Option<PathBuf>,
    pub rustyfiles_addon_installed: bool,
    pub follow_rustyfiles: bool,
    pub sync_vexpl_to_rf: bool,
    pub follow_rf_auto_root: bool,
    pub last_rf_poll_time: f64,
    pub last_rf_seen_path: Option<PathBuf>,
    pub last_vexpl_synced_path: Option<PathBuf>,
    pub pending_vexpl_push: Option<(PathBuf, f64)>,
    pub suppress_rf_pull_until: f64,
    pub pending_follow_target: Option<PathBuf>,
    pub match_rf_accent: bool,
    pub rf_accent_rgb: Option<[u8; 3]>,
    pub last_rf_theme_poll: f64,
    pub rf_recent_cache: Vec<RustyFilesRecentFolder>,
    pub rf_live_state: RustyFilesLiveState,
    pub rf_live_state_poll: f64,
    /// 0 = Active Pane, 1 = Left Pane Only, 2 = Right Pane Only
    pub rf_pane_follow_mode: u8,
    pub rf_dialog_folders: Vec<(String, PathBuf)>,
    pub rf_ferry_peers: Vec<FerryPeer>,
    pub async_msg_tx: Sender<(String, bool)>,
    pub async_msg_rx: Mutex<Receiver<(String, bool)>>,
    pub context_menu_registered: bool,
    pub browse_tx: Sender<PathBuf>,
    pub browse_rx: Mutex<Receiver<PathBuf>>,
    pub browse_in_progress: bool,
}

impl UiState {
    pub fn from_platform(
        platform: &dyn PlatformAdapter,
        show_onboarding: bool,
        saved_recent_roots: Vec<PathBuf>,
        cache_enabled: bool,
        cache_dir: Option<PathBuf>,
        cache_exit_policy: CacheExitPolicy,
        right_widget_order: Vec<RightWidgetKind>,
    ) -> Self {
        let (browse_tx, browse_rx) = mpsc::channel();
        let (async_msg_tx, async_msg_rx) = mpsc::channel();
        let (ai_scan_tx, ai_scan_rx) = mpsc::channel();
        let (git_scan_tx, git_scan_rx) = mpsc::channel();
        let def_root = platform.default_root();
        let cfg_dir = platform.config_dir();
        // Kick off a non-blocking background check of WinFsp/mcpmount/MCPFS/IDEs/MCP configs
        {
            let tx = ai_scan_tx.clone();
            let cfg_clone = cfg_dir.clone();
            std::thread::spawn(move || {
                let snap = scan_ai_ecosystem_blocking(&cfg_clone);
                let _ = tx.send(snap);
            });
        }
        let registered_agents = load_registered_agents(&cfg_dir);
        let recent_roots = saved_recent_roots;
        let rf_exe = platform.rustyfiles_path();
        let rf_recents = if rf_exe.is_some() {
            platform.rustyfiles_recent_folders(16)
        } else {
            Vec::new()
        };
        let rf_ferry_peers = if rf_exe.is_some() {
            platform.rustyfiles_ferry_peers()
        } else {
            Vec::new()
        };
        let rf_dialog_folders = if rf_exe.is_some() {
            platform.rustyfiles_dialog_folders()
        } else {
            Vec::new()
        };
        let rf_accent_rgb = if rf_exe.is_some() {
            platform.rustyfiles_accent_color()
        } else {
            None
        };
        let mut notifications = VecDeque::new();
        notifications.push_front(NotificationEntry {
            time_str: Local::now().format("%H:%M:%S").to_string(),
            message: if rf_exe.is_some() {
                "VEXPL ready · RustyFiles companion detected".to_string()
            } else {
                "VEXPL ready · Live watch active".to_string()
            },
            is_err: false,
        });
        Self {
            drawer_open: false,
            drawer_tab: DrawerTab::Files,
            search_query: String::new(),
            request_focus_search: false,
            file_filter: String::new(),
            file_sort: FileSort::Name,
            selected_category: None,
            highlight_file: None,
            cached_files_folder: String::new(),
            cached_files_gen: 0,
            direct_files: Vec::new(),
            selected_files: Vec::new(),
            editing_file_path: None,
            editing_file_content: String::new(),
            editing_file_dirty: false,
            editor_follow_agent: true,
            show_ide_editor: false,
            editor_view_mode: 0,
            editing_prev_content: String::new(),
            editing_live_diff: Vec::new(),
            editing_diff_stats: (0, 0),
            editing_last_agent_badge: None,
            editing_external_changed: None,
            agent_touched_files: Vec::new(),
            renaming_file: None,
            rename_input: String::new(),
            confirm_delete_file: None,
            convert_target_file: None,
            convert_format_input: "png".to_string(),
            new_sibling_folder_name: String::new(),
            new_child_folder_name: String::new(),
            new_file_name: String::new(),
            new_file_in_parent: false,
            new_file_template_idx: 0,
            new_file_open_after: true,
            folder_clipboard: None,
            paste_folder_in_parent: true,
            rename_folder_for_path: PathBuf::new(),
            rename_folder_input: String::new(),
            confirm_delete_folder: None,
            folder_props_cache_path: PathBuf::new(),
            folder_props: FolderProperties::default(),
            right_panel_open: true,
            live_watch_paused: false,
            show_controls_widget: true,
            show_legend: true,
            show_notifications: true,
            right_widget_order: if right_widget_order.is_empty() {
                RightWidgetKind::default_order()
            } else {
                right_widget_order
            },
            dragging_right_widget: None,
            notifications,
            last_toast_recorded: None,
            last_hot_update_recorded: 0,
            minimap_pinned: true,
            minimap_pos: None,
            minimap_dock: MinimapDock::Right,
            minimap_dragging: false,
            style_applied: false,
            vexpl_icon_tex: None,
            vexpl_logo_tex: None,
            show_onboarding,
            onboarding_path_input: def_root.to_string_lossy().to_string(),
            onboarding_remember_root: true,
            browse_for_onboarding: false,
            browse_for_cache_dir: false,
            persistent_notice: None,
            cache_enabled,
            cache_dir_input: cache_dir
                .clone()
                .unwrap_or_else(|| AppSettings::default_cache_dir(&cfg_dir))
                .to_string_lossy()
                .to_string(),
            cache_dir,
            cache_exit_policy,
            show_cache_manager: false,
            cache_confirm_location: false,
            cache_entries: Vec::new(),
            cache_confirm_clear_all: false,
            show_exit_cache_prompt: false,
            exit_prompt_remember: false,
            request_app_exit: false,
            confirmed_exit_now: false,
            show_set_root_modal: false,
            set_root_input: def_root.to_string_lossy().to_string(),
            pending_warn_root: None,
            recent_roots,
            show_help_controls: false,
            show_about_modal: false,
            show_hotkey_station: false,
            hotkey_filter: String::new(),
            hotkey_category: None,
            show_file_rules_modal: false,
            custom_ext_rules: load_custom_rules(&cfg_dir),
            new_rule_ext: String::new(),
            new_rule_cat: Category::Code,
            show_virtual_folders_modal: false,
            vfs_mode: if cfg!(windows) {
                VirtualFolderMode::McpmountWinFsp
            } else {
                VirtualFolderMode::McpfsFuse
            },
            vfs_mount_input: if cfg!(windows) {
                pick_free_windows_drive_letter()
            } else {
                String::new()
            },
            vfs_sources_input: String::new(),
            vfs_tag_input: String::new(),
            vfs_mcp_url_input: "https://developers.openai.com/mcp".to_string(),
            vfs_mcp_server_name: "openai-docs".to_string(),
            vfs_mcp_is_remote: true,
            vfs_mcp_cmd_input: String::new(),
            vfs_mcp_args_input: String::new(),
            vfs_mounts_cache: platform.list_virtual_mounts(),
            mcpmount_installing: false,
            ai_snapshot: AiEcosystemSnapshot::default(),
            ai_scan_tx,
            ai_scan_rx: Mutex::new(ai_scan_rx),
            ai_scan_in_progress: true,
            registered_agents,
            show_manual_agent_form: false,
            manual_agent_name: String::new(),
            manual_agent_kind: "coding-agent".to_string(),
            manual_agent_cmd: String::new(),
            manual_agent_desc: String::new(),
            hook_scope_root: true,
            hook_opts: HookOptions::default(),
            git_cache_folder: PathBuf::new(),
            git_info: None,
            git_scan_tx,
            git_scan_rx: Mutex::new(git_scan_rx),
            md_cache_folder: PathBuf::new(),
            md_scope_entire_root: true,
            md_filter_ai_only: false,
            md_search_query: String::new(),
            md_docs: Vec::new(),
            md_editor_path: None,
            md_editor_content: String::new(),
            md_editor_dirty: false,
            md_editor_view_mode: 0,
            show_telemetry_terminal: true,
            telemetry_filter: 0,
            show_watchdog_manager: false,
            watchdog_new_pattern: String::new(),
            watchdog_new_muted: String::new(),
            vault_loaded: false,
            vault_entries: Vec::new(),
            vault_selected_keys: Vec::new(),
            vault_revealed_keys: Vec::new(),
            vault_filter_group: None,
            vault_search: String::new(),
            vault_new_key: String::new(),
            vault_new_value: String::new(),
            vault_new_value_visible: false,
            vault_new_group: SecretGroup::AiApiKeys,
            vault_new_note: String::new(),
            vault_audit_folder: PathBuf::new(),
            vault_audit: FolderSecretAudit::default(),
            vault_error: None,
            scaffold_new_subdir: String::new(),
            selected_blueprint: WorkspaceBlueprint::McpWorkspace,
            model_inspect_cache: HashMap::new(),
            rustyfiles_exe: rf_exe,
            directlook_exe: platform.rustyfiles_directlook_path(),
            inalterm_exe: platform.rustyfiles_inalterm_path(),
            hyperdownload_exe: platform.rustyfiles_hyperdownload_path(),
            hypertask_exe: platform.rustyfiles_hypertask_path(),
            rustyfiles_addon_installed: platform.is_installed_as_rustyfiles_addon(),
            follow_rustyfiles: false,
            sync_vexpl_to_rf: false,
            follow_rf_auto_root: false,
            last_rf_poll_time: -10.0,
            last_rf_seen_path: None,
            last_vexpl_synced_path: None,
            pending_vexpl_push: None,
            suppress_rf_pull_until: 0.0,
            pending_follow_target: None,
            match_rf_accent: false,
            rf_accent_rgb,
            last_rf_theme_poll: -10.0,
            rf_recent_cache: rf_recents,
            rf_live_state: RustyFilesLiveState::default(),
            rf_live_state_poll: -10.0,
            rf_pane_follow_mode: 0,
            rf_dialog_folders,
            rf_ferry_peers,
            async_msg_tx,
            async_msg_rx: Mutex::new(async_msg_rx),
            context_menu_registered: platform.is_context_menu_registered(),
            browse_tx,
            browse_rx: Mutex::new(browse_rx),
            browse_in_progress: false,
        }
    }

    pub fn push_notification(&mut self, message: impl Into<String>, is_err: bool) {
        self.notifications.push_front(NotificationEntry {
            time_str: Local::now().format("%H:%M:%S").to_string(),
            message: message.into(),
            is_err,
        });
        while self.notifications.len() > 14 {
            self.notifications.pop_back();
        }
    }

    pub fn effective_cache_dir(&self, config_dir: &Path) -> PathBuf {
        self.cache_dir
            .clone()
            .unwrap_or_else(|| AppSettings::default_cache_dir(config_dir))
    }

    pub fn refresh_cache_entries(&mut self, config_dir: &Path) {
        let dir = self.effective_cache_dir(config_dir);
        self.cache_entries = list_cache_entries(&dir);
    }

    pub fn persist_settings(&self, config_dir: &Path, current_root: Option<&Path>) {
        let mut cfg = AppSettings::load(config_dir);
        if let Some(root) = current_root {
            if self.onboarding_remember_root {
                cfg.saved_root = Some(root.to_path_buf());
            }
        }
        cfg.recent_roots = self.recent_roots.clone();
        cfg.cache_enabled = self.cache_enabled;
        cfg.cache_dir = self.cache_dir.clone();
        cfg.cache_exit_policy = self.cache_exit_policy;
        cfg.right_widget_order = self.right_widget_order.clone();
        let _ = cfg.save(config_dir);
    }

    pub fn persist_live_toggles(&self, config_dir: &Path, follow_ai: bool, auto_turn: bool) {
        let mut cfg = AppSettings::load(config_dir);
        cfg.follow_ai_camera = follow_ai;
        cfg.auto_turn_face = auto_turn;
        let _ = cfg.save(config_dir);
    }

    pub fn trigger_ai_rescan(&mut self, config_dir: PathBuf) {
        if self.ai_scan_in_progress {
            return;
        }
        self.ai_scan_in_progress = true;
        let tx = self.ai_scan_tx.clone();
        std::thread::spawn(move || {
            let snap = scan_ai_ecosystem_blocking(&config_dir);
            let _ = tx.send(snap);
        });
    }

    pub fn record_recent_root(&mut self, path: &Path) {
        let pb = path.to_path_buf();
        self.recent_roots
            .retain(|p| !p.as_os_str().eq_ignore_ascii_case(pb.as_os_str()));
        self.recent_roots.insert(0, pb);
        self.recent_roots.truncate(10);
    }
}

#[derive(Resource)]
pub struct FsCommandSender(pub Sender<WatcherCommand>);

fn c32(r: u8, g: u8, b: u8, a: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn normalize_path_cmp(p: &Path) -> String {
    let s = p.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let lower = stripped.to_ascii_lowercase();
    if lower.len() > 3 && !lower.starts_with(r"\\") {
        lower.trim_end_matches(['\\', '/']).to_string()
    } else {
        lower
    }
}

fn rgb32(rgb: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn decode_png_to_egui_texture(
    ctx: &egui::Context,
    name: &str,
    png_bytes: &[u8],
) -> Option<egui::TextureHandle> {
    let raw = tiny_skia::Pixmap::decode_png(png_bytes).ok()?;
    let max_side = 1024u32;
    let pixmap = if raw.width() > max_side || raw.height() > max_side {
        let scale = (max_side as f32 / raw.width() as f32)
            .min(max_side as f32 / raw.height() as f32);
        let nw = ((raw.width() as f32 * scale).round() as u32).max(1);
        let nh = ((raw.height() as f32 * scale).round() as u32).max(1);
        let mut scaled = tiny_skia::Pixmap::new(nw, nh)?;
        let paint = tiny_skia::PixmapPaint {
            opacity: 1.0,
            blend_mode: tiny_skia::BlendMode::SourceOver,
            quality: tiny_skia::FilterQuality::Bilinear,
        };
        scaled.draw_pixmap(
            0,
            0,
            raw.as_ref(),
            &paint,
            tiny_skia::Transform::from_scale(scale, scale),
            None,
        );
        scaled
    } else {
        raw
    };
    let w = pixmap.width() as usize;
    let h = pixmap.height() as usize;
    let src = pixmap.data();
    let mut rgba = vec![0u8; src.len()];
    for i in (0..src.len()).step_by(4) {
        let a = src[i + 3];
        if a == 255 || a == 0 {
            rgba[i] = src[i];
            rgba[i + 1] = src[i + 1];
            rgba[i + 2] = src[i + 2];
            rgba[i + 3] = a;
        } else {
            let af = a as f32 / 255.0;
            rgba[i] = ((src[i] as f32 / af).min(255.0)) as u8;
            rgba[i + 1] = ((src[i + 1] as f32 / af).min(255.0)) as u8;
            rgba[i + 2] = ((src[i + 2] as f32 / af).min(255.0)) as u8;
            rgba[i + 3] = a;
        }
    }
    let color_image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    Some(ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR))
}

fn ensure_brand_textures(ctx: &egui::Context, ui: &mut UiState) {
    if ui.vexpl_icon_tex.is_none() {
        const ICON_256: &[u8] = include_bytes!("../../../assets/icons/vexpl-256.png");
        ui.vexpl_icon_tex = decode_png_to_egui_texture(ctx, "vexpl_brand_icon_256", ICON_256);
    }
    if ui.vexpl_logo_tex.is_none() {
        const LOGO_DARK: &[u8] = include_bytes!("../../../assets/brand/vexpl-logo-on-dark.png");
        ui.vexpl_logo_tex = decode_png_to_egui_texture(ctx, "vexpl_brand_logo_dark", LOGO_DARK);
    }
}

fn install_symbol_fallback_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates: &[(&str, &str)] = if cfg!(target_os = "windows") {
        &[
            ("sys_symbol", r"C:\Windows\Fonts\seguisym.ttf"),
            ("sys_ui", r"C:\Windows\Fonts\segoeui.ttf"),
            ("sys_mono", r"C:\Windows\Fonts\consola.ttf"),
        ]
    } else {
        &[
            ("sys_symbol", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
            ("sys_mono", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
            ("sys_noto_sym", "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf"),
            ("sys_liberation", "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"),
        ]
    };

    let mut loaded_names: Vec<String> = Vec::new();
    for (name, path) in candidates {
        if let Ok(bytes) = fs::read(path) {
            fonts.font_data.insert(
                (*name).to_string(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            loaded_names.push((*name).to_string());
        }
    }

    if !loaded_names.is_empty() {
        // Insert right after the primary font (index 1) so arrows (←↑↓→⇄), box-drawing (├─└─),
        // bullets (●■▸), and technical symbols resolve cleanly before falling back to tofu!
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&fam) {
                let insert_at = 1.min(list.len());
                for (offset, name) in loaded_names.iter().enumerate() {
                    list.insert(insert_at + offset, name.clone());
                }
            }
        }
        ctx.set_fonts(fonts);
    }
}

fn apply_studio_theme(ctx: &egui::Context, accent_override: Option<[u8; 3]>) {
    install_symbol_fallback_fonts(ctx);
    // Official VEXPL Brand Palette: Midnight Obsidian #080C14 · Ice Sky Cyan #7DD3FC · Luminous Mint #7FE3B5
    // Pure sharp 90° voxel geometry everywhere (CornerRadius::ZERO)
    let acc = accent_override.unwrap_or([125, 211, 252]);
    let mint = [127u8, 227, 181];
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = c32(8, 12, 20, 240);
    visuals.panel_fill = c32(9, 14, 24, 236);
    visuals.faint_bg_color = c32(13, 20, 34, 220);
    visuals.extreme_bg_color = c32(6, 10, 17, 248);
    visuals.window_stroke = egui::Stroke::new(1.0_f32, c32(acc[0], acc[1], acc[2], 78));
    visuals.window_corner_radius = egui::CornerRadius::ZERO;
    visuals.menu_corner_radius = egui::CornerRadius::ZERO;

    visuals.widgets.noninteractive.bg_fill = c32(11, 17, 29, 215);
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, c32(125, 211, 252, 34));
    visuals.widgets.noninteractive.fg_stroke =
        egui::Stroke::new(1.0_f32, c32(232, 242, 252, 255));
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::ZERO;

    visuals.widgets.inactive.bg_fill = c32(13, 20, 34, 220);
    visuals.widgets.inactive.weak_bg_fill = c32(11, 17, 29, 195);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, c32(125, 211, 252, 52));
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, c32(218, 232, 246, 255));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::ZERO;

    visuals.widgets.hovered.bg_fill = c32(19, 30, 48, 240);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, c32(acc[0], acc[1], acc[2], 210));
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, c32(244, 250, 255, 255));
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::ZERO;

    visuals.widgets.active.bg_fill = c32(16, 36, 46, 245);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.2_f32, c32(mint[0], mint[1], mint[2], 240));
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, c32(248, 252, 255, 255));
    visuals.widgets.active.corner_radius = egui::CornerRadius::ZERO;

    visuals.widgets.open.bg_fill = c32(16, 28, 44, 242);
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, c32(acc[0], acc[1], acc[2], 185));
    visuals.widgets.open.corner_radius = egui::CornerRadius::ZERO;

    visuals.selection.bg_fill = c32(acc[0], acc[1], acc[2], 56);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, c32(mint[0], mint[1], mint[2], 225));
    ctx.set_visuals(visuals);
}

#[allow(clippy::too_many_arguments)]
pub fn render_hud_system(
    mut contexts: EguiContexts,
    time: Res<Time>,
    platform: Res<PlatformHandle>,
    agent_bridge: Res<crate::AgentBridgeResource>,
    mut state: ResMut<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut hotkeys: ResMut<HotkeyStore>,
    mut action_events: EventReader<AppActionEvent>,
    mut tex_cache: ResMut<VoxelTextureCache>,
    mut images: ResMut<Assets<Image>>,
    fs_cmd: Res<FsCommandSender>,
) {
    let ctx = contexts.ctx_mut();
    let now = time.elapsed_secs_f64();
    if !ui.style_applied {
        apply_studio_theme(ctx, if ui.match_rf_accent { ui.rf_accent_rgb } else { None });
        ui.style_applied = true;
    }
    ensure_brand_textures(ctx, &mut ui);

    // Live RustyFiles accent theme poll every 2.0s ("One look with RustyFiles")
    if ui.match_rf_accent && ui.rustyfiles_exe.is_some() && (now - ui.last_rf_theme_poll) > 2.0 {
        ui.last_rf_theme_poll = now;
        let fresh = platform.0.rustyfiles_accent_color();
        if fresh != ui.rf_accent_rgb {
            ui.rf_accent_rgb = fresh;
            apply_studio_theme(ctx, ui.rf_accent_rgb);
        }
    }

    // Process keyboard-triggered actions from HotkeyStore
    let triggered: Vec<Action> = action_events.read().map(|e| e.0).collect();
    for action in triggered {
        execute_action(
            action,
            &platform,
            &mut state,
            &mut ui,
            &mut tex_cache,
            &mut images,
            &fs_cmd,
            now,
        );
    }

    // Drain async worker notifications (e.g. rustyfiles convert)
    let mut async_msgs = Vec::new();
    if let Ok(rx) = ui.async_msg_rx.lock() {
        while let Ok(item) = rx.try_recv() {
            async_msgs.push(item);
        }
    }
    for (msg, is_err) in async_msgs {
        ui.push_notification(msg.clone(), is_err);
        state.status_toast = Some((msg, now, is_err));
    }

    // Drain background AI ecosystem scan snapshot
    let mut fresh_ai_snap = None;
    if let Ok(rx) = ui.ai_scan_rx.lock() {
        while let Ok(snap) = rx.try_recv() {
            fresh_ai_snap = Some(snap);
        }
    }
    if let Some(snap) = fresh_ai_snap {
        ui.ai_snapshot = snap;
        ui.ai_scan_in_progress = false;
        ui.mcpmount_installing = false;
    }

    // Drain background Git repo inspector result
    let mut fresh_git = None;
    if let Ok(rx) = ui.git_scan_rx.lock() {
        while let Ok(res) = rx.try_recv() {
            fresh_git = Some(res);
        }
    }
    if let Some((folder, info)) = fresh_git {
        if folder == ui.git_cache_folder {
            ui.git_info = info;
        }
    }

    // Drain live AI Agent Onboarding Bridge events (POST /register, /unregister, /event, /focus)
    let mut bridge_events = Vec::new();
    if let Ok(rx) = agent_bridge.0.rx.lock() {
        while let Ok(ev) = rx.try_recv() {
            bridge_events.push(ev);
        }
    }
    for ev in bridge_events {
        match ev {
            AgentBridgeEvent::Registered(agent) => {
                let name = agent.name.clone();
                if let Some(slot) = ui.registered_agents.iter_mut().find(|a| a.id == agent.id) {
                    *slot = agent;
                } else {
                    ui.registered_agents.push(agent);
                }
                state.fire_demo_pipe_pulses(ActivityKind::Agent);
                let msg = format!("⚡ AI Agent onboarded & connected: {name}");
                ui.push_notification(msg.clone(), false);
                state.status_toast = Some((msg, now, false));
            }
            AgentBridgeEvent::Unregistered(id) => {
                ui.registered_agents.retain(|a| a.id != id);
            }
            AgentBridgeEvent::Activity { path, kind, source } => {
                state.record_activity(&path, kind, source);
            }
            AgentBridgeEvent::FocusPath(target_path) => {
                let target_norm = normalize_path_cmp(&target_path);
                let found_id = state.tree.as_ref().and_then(|t| {
                    t.nodes
                        .iter()
                        .find(|n| normalize_path_cmp(&n.full_path) == target_norm)
                        .map(|n| n.id)
                });
                if let Some(nid) = found_id {
                    state.navigate_to(nid);
                }
            }
        }
    }

    // Keep live bridge GET /status synced with current root & focused voxel
    if let Ok(mut shared) = agent_bridge.0.shared_state.lock() {
        shared.agent_count = ui.registered_agents.len();
        if let Some(ref t) = state.tree {
            shared.root_path = t.root_path.clone();
            if let Some(n) = t.nodes.get(state.active_id) {
                shared.active_folder = n.full_path.clone();
                shared.active_name = n.name.clone();
            }
        }
    }

    // Auto-record new status toasts & live hot-updates into the Right Notifications panel
    if let Some((ref msg, ts, is_err)) = state.status_toast {
        let already = ui
            .last_toast_recorded
            .as_ref()
            .map_or(false, |(m, t)| m == msg && (*t - ts).abs() < 0.001);
        if !already {
            ui.last_toast_recorded = Some((msg.clone(), ts));
            ui.push_notification(msg.clone(), is_err);
        }
    }
    if state.hot_update_count > ui.last_hot_update_recorded {
        ui.last_hot_update_recorded = state.hot_update_count;
        ui.push_notification(
            format!("Live hot-update #{} synced from disk", state.hot_update_count),
            false,
        );
    }

    // Sync voxel face snaps with the Left Operations Panel!
    // Back face = Folder Ops & Properties · Left face = Create & Paste · Right face = Open & Edit files
    if let Some(snapped) = state.face_just_snapped.take() {
        match snapped {
            FaceKind::Back => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Specs;
            }
            FaceKind::Left => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Create;
            }
            FaceKind::Right => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Files;
            }
            FaceKind::Top | FaceKind::Bottom => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Specs;
            }
            _ => {}
        }
    }

    // Complete any pending follow target once the newly switched root finishes scanning
    if let Some(pending_path) = ui.pending_follow_target.clone() {
        if !state.is_scanning {
            if let Some(ref tree) = state.tree {
                let target_norm = normalize_path_cmp(&pending_path);
                if let Some(node) = tree
                    .nodes
                    .iter()
                    .find(|n| normalize_path_cmp(&n.full_path) == target_norm)
                {
                    let tid = node.id;
                    let tname = node.name.clone();
                    state.set_active_immediate(tid);
                    ui.pending_follow_target = None;
                    ui.push_notification(format!("⚡ Followed RustyFiles → {tname}"), false);
                }
            }
        }
    }

    // Refresh RustyFiles live panes & tabs snapshot (read-only) when RustyFiles tab is open or Follow is active
    if ui.rustyfiles_exe.is_some()
        && ((ui.drawer_open && ui.drawer_tab == DrawerTab::RustyFiles) || ui.follow_rustyfiles)
        && (now - ui.rf_live_state_poll) > 0.85
    {
        ui.rf_live_state_poll = now;
        ui.rf_live_state = platform.0.rustyfiles_live_state();
    }

    // Live "Follow RustyFiles" camera sync (RustyFiles -> VEXPL, polls every 0.25s with anti-loop suppression)
    if ui.follow_rustyfiles
        && ui.rustyfiles_exe.is_some()
        && state.tree.is_some()
        && now >= ui.suppress_rf_pull_until
        && (now - ui.last_rf_poll_time) > 0.25
    {
        ui.last_rf_poll_time = now;
        let active_rf_opt = match ui.rf_pane_follow_mode {
            1 => ui
                .rf_live_state
                .left_pane
                .clone()
                .or_else(|| platform.0.rustyfiles_active_folder()),
            2 => ui
                .rf_live_state
                .right_pane
                .clone()
                .or_else(|| ui.rf_live_state.left_pane.clone())
                .or_else(|| platform.0.rustyfiles_active_folder()),
            _ => {
                if ui.rf_live_state.state_api_live {
                    if ui.rf_live_state.active_pane == 1 {
                        ui.rf_live_state
                            .right_pane
                            .clone()
                            .or_else(|| ui.rf_live_state.left_pane.clone())
                    } else {
                        ui.rf_live_state.left_pane.clone()
                    }
                    .or_else(|| platform.0.rustyfiles_active_folder())
                } else {
                    platform.0.rustyfiles_active_folder()
                }
            }
        };
        if let Some(active_rf_path) = active_rf_opt {
            let active_norm = normalize_path_cmp(&active_rf_path);
            let prev_norm = ui
                .last_rf_seen_path
                .as_ref()
                .map(|p| normalize_path_cmp(p));
            if prev_norm.as_deref() != Some(active_norm.as_str()) {
                ui.last_rf_seen_path = Some(active_rf_path.clone());
                // Record as already synced so VEXPL->RF direction won't echo it back!
                ui.last_vexpl_synced_path = Some(active_rf_path.clone());
                ui.pending_vexpl_push = None;
                ui.rf_recent_cache = platform.0.rustyfiles_recent_folders(16);

                let matched_id = state.tree.as_ref().and_then(|tree| {
                    tree.nodes
                        .iter()
                        .find(|n| normalize_path_cmp(&n.full_path) == active_norm)
                        .map(|n| (n.id, n.name.clone()))
                });

                if let Some((target_id, target_name)) = matched_id {
                    ui.pending_follow_target = None;
                    if state.active_id != target_id {
                        state.navigate_to(target_id);
                        ui.push_notification(
                            format!("⚡ Followed RustyFiles → {target_name}"),
                            false,
                        );
                    }
                } else if ui.follow_rf_auto_root && active_rf_path.is_dir() {
                    if platform.0.is_root_drive(&active_rf_path) {
                        ui.push_notification(
                            format!(
                                "⚡ RustyFiles at {} (skipped full-drive auto-scan)",
                                active_rf_path.display()
                            ),
                            false,
                        );
                    } else {
                        ui.pending_follow_target = Some(active_rf_path.clone());
                        apply_new_root(
                            active_rf_path.clone(),
                            &platform,
                            &mut ui,
                            &mut state,
                            &fs_cmd,
                            now,
                            false,
                        );
                        ui.push_notification(
                            format!(
                                "⚡ Switching root to follow RustyFiles → {}",
                                active_rf_path.display()
                            ),
                            false,
                        );
                    }
                } else {
                    ui.push_notification(
                        format!(
                            "⚡ RustyFiles outside current root: {}",
                            active_rf_path.display()
                        ),
                        false,
                    );
                }
            }
        }
    }

    // Reverse live sync: VEXPL -> RustyFiles (0.55s settle debounce after pipe travel completes!)
    if ui.sync_vexpl_to_rf
        && ui.rustyfiles_exe.is_some()
        && state.pipe_travel.is_none()
        && !state.is_scanning
    {
        if let Some(ref tree) = state.tree {
            let aid = state.active_id.min(tree.nodes.len().saturating_sub(1));
            let cur_node = tree.node(aid);
            let cur_path = cur_node.full_path.clone();
            let cur_norm = normalize_path_cmp(&cur_path);
            let synced_norm = ui
                .last_vexpl_synced_path
                .as_ref()
                .map(|p| normalize_path_cmp(p));

            if synced_norm.as_deref() != Some(cur_norm.as_str()) {
                let arm_needed = ui
                    .pending_vexpl_push
                    .as_ref()
                    .map_or(true, |(p, _)| normalize_path_cmp(p) != cur_norm);
                if arm_needed {
                    ui.pending_vexpl_push = Some((cur_path.clone(), now));
                }
            }

            if let Some((push_path, armed_at)) = ui.pending_vexpl_push.clone() {
                if (now - armed_at) >= 0.55 {
                    ui.pending_vexpl_push = None;
                    ui.last_vexpl_synced_path = Some(push_path.clone());
                    ui.last_rf_seen_path = Some(push_path.clone());
                    ui.suppress_rf_pull_until = now + 1.5;

                    if platform.0.is_rustyfiles_running() {
                        match platform.0.sync_folder_to_rustyfiles(&push_path) {
                            Ok(_) => {
                                let label = push_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| push_path.to_string_lossy().to_string());
                                ui.push_notification(
                                    format!("⚡ Synced RustyFiles → {label}"),
                                    false,
                                );
                            }
                            Err(err) => {
                                ui.push_notification(err, true);
                            }
                        }
                    }
                }
            }
        }
    } else {
        ui.pending_vexpl_push = None;
    }

    // Check if background native OS folder browser returned a chosen folder
    let mut picked_root: Option<PathBuf> = None;
    if let Ok(rx) = ui.browse_rx.lock() {
        while let Ok(p) = rx.try_recv() {
            picked_root = Some(p);
        }
    }
    if let Some(new_root) = picked_root {
        ui.browse_in_progress = false;
        if ui.browse_for_cache_dir && ui.show_cache_manager {
            ui.browse_for_cache_dir = false;
            ui.cache_dir_input = new_root.to_string_lossy().to_string();
        } else if ui.browse_for_onboarding && ui.show_onboarding {
            ui.browse_for_onboarding = false;
            ui.onboarding_path_input = new_root.to_string_lossy().to_string();
        } else {
            ui.browse_for_onboarding = false;
            ui.browse_for_cache_dir = false;
            request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        }
    }

    // Drain live file events for the Inline / IDE Editor (tracks ONLY agent-touched files, plus live-reloads open files)
    while let Some(fev) = state.recent_agent_file_events.pop_front() {
        let ev_norm = normalize_path_cmp(&fev.path);
        if fev.is_agent && fev.path.is_file() {
            ui.agent_touched_files
                .retain(|f| normalize_path_cmp(&f.path) != ev_norm);
            ui.agent_touched_files.insert(
                0,
                AgentTouchedFile {
                    path: fev.path.clone(),
                    file_name: fev.file_name.clone(),
                    callsign: fev.callsign.clone(),
                    actor: fev.actor.clone(),
                    rgb: fev.rgb,
                    action_label: fev.action_label.clone(),
                    time_str: fev.time_str.clone(),
                },
            );
            ui.agent_touched_files.truncate(10);
        }

        let is_currently_open = ui
            .editing_file_path
            .as_ref()
            .map_or(false, |p| normalize_path_cmp(p) == ev_norm);
        let panel_or_ide_visible =
            ui.show_ide_editor || ui.editing_file_path.is_some() || (ui.drawer_open && ui.drawer_tab == DrawerTab::Files);
        let should_follow_new = fev.is_agent
            && ui.editor_follow_agent
            && panel_or_ide_visible
            && !is_currently_open
            && !ui.editing_file_dirty;

        if (is_currently_open || should_follow_new) && fev.path.is_file() {
            let meta_ok = fs::metadata(&fev.path)
                .map(|m| m.len() <= 512 * 1024)
                .unwrap_or(false);
            if meta_ok {
                if let Ok(fresh_text) = fs::read_to_string(&fev.path) {
                    let badge = format!("[{}] {}", fev.callsign, fev.action_label);
                    if is_currently_open && ui.editing_file_dirty {
                        if fresh_text != ui.editing_file_content {
                            ui.editing_external_changed = Some((badge, fev.rgb));
                        }
                    } else if is_currently_open {
                        if fresh_text != ui.editing_file_content {
                            let (add_n, rem_n, dlines) =
                                compute_live_diff(&ui.editing_file_content, &fresh_text);
                            ui.editing_prev_content =
                                std::mem::replace(&mut ui.editing_file_content, fresh_text);
                            ui.editing_diff_stats = (add_n, rem_n);
                            ui.editing_live_diff = dlines;
                            ui.editing_external_changed = None;
                            ui.editing_last_agent_badge =
                                Some((badge, fev.rgb, fev.time_str.clone(), now));
                        } else if fev.is_agent {
                            ui.editing_last_agent_badge =
                                Some((badge, fev.rgb, fev.time_str.clone(), now));
                        }
                    } else if should_follow_new {
                        ui.editing_file_path = Some(fev.path.clone());
                        ui.editing_prev_content = fresh_text.clone();
                        ui.editing_file_content = fresh_text;
                        ui.editing_file_dirty = false;
                        ui.editing_live_diff.clear();
                        ui.editing_diff_stats = (0, 0);
                        ui.editing_external_changed = None;
                        ui.editing_last_agent_badge =
                            Some((badge, fev.rgb, fev.time_str.clone(), now));
                    }
                }
            }
        }
    }

    // Track whether egui owns pointer/keyboard.
    let modal_open = ui.show_onboarding
        || ui.show_set_root_modal
        || ui.pending_warn_root.is_some()
        || ui.show_hotkey_station
        || ui.show_file_rules_modal
        || ui.show_virtual_folders_modal
        || ui.show_cache_manager
        || ui.show_exit_cache_prompt
        || ui.show_watchdog_manager
        || ui.show_ide_editor
        || ui.md_editor_path.is_some()
        || ui.show_help_controls
        || ui.show_about_modal;
    state.ui_wants_pointer = ctx.is_pointer_over_area() || ctx.wants_pointer_input();
    state.ui_blocks_pan = modal_open || ctx.wants_pointer_input() || ctx.is_using_pointer();
    state.ui_wants_keyboard = ctx.wants_keyboard_input();

    if !state.ui_blocks_pan && state.pipe_travel.is_none() {
        let egui_mid = ctx.input(|i| i.pointer.button_down(egui::PointerButton::Middle));
        if egui_mid && !state.is_panning && !ctx.is_pointer_over_area() {
            state.is_panning = true;
        }
    }

    let tree_opt = state.tree.clone();
    let current_root_path = tree_opt
        .as_ref()
        .map(|t| t.root_path.clone())
        .unwrap_or_else(|| platform.0.default_root());
    let current_focus_path = tree_opt
        .as_ref()
        .and_then(|t| t.nodes.get(state.active_id))
        .map(|n| n.full_path.clone())
        .unwrap_or_else(|| current_root_path.clone());

    let mut pending_nav: Option<NodeId> = None;
    let mut pending_jump_instant: Option<NodeId> = None;
    let mut pending_flip = false;
    let mut pending_set_root: Option<PathBuf> = None;
    let mut pending_actions: Vec<Action> = Vec::new();

    let hk_btn = |label: &str, action: Action, hotkeys: &HotkeyStore| -> egui::Button<'_> {
        let sc = hotkeys.label_for(action);
        if sc.is_empty() {
            egui::Button::new(label)
        } else {
            egui::Button::new(label).shortcut_text(sc)
        }
    };

    /* ---------------- 0. TOP IDE MENU BAR (File, Edit, Selection, View, Go, Terminal, Help) ---------------- */
    egui::TopBottomPanel::top("ide_menu_bar")
        .frame(
            egui::Frame::NONE
                .fill(c32(7, 11, 19, 248))
                .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 42)))
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ctx, |panel| {
            egui::menu::bar(panel, |mb| {
                mb.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                if let Some(ref icon_tex) = ui.vexpl_icon_tex {
                    mb.add(
                        egui::Image::new((icon_tex.id(), egui::vec2(18.0, 18.0)))
                            .maintain_aspect_ratio(true),
                    );
                }
                mb.label(
                    egui::RichText::new("VEXPL")
                        .monospace()
                        .strong()
                        .size(12.0)
                        .color(c32(239, 247, 255, 255)),
                );
                mb.separator();

                // ---- FILE ----
                mb.menu_button("File", |m| {
                    m.set_min_width(310.0);
                    if m.add(hk_btn("📄 New File… (Left Ops)", Action::NewFile, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::NewFile);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        "📁 New Sibling Folder… (Left Ops)",
                        Action::NewSiblingFolder,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::NewSiblingFolder);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        "📂 New Child Folder… (Left Ops)",
                        Action::NewChildFolder,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::NewChildFolder);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("📂 Set Parent / Root Folder… (Browse)", Action::SetRootBrowse, &hotkeys))
                        .on_hover_text("Open folder picker to set any folder as the root")
                        .clicked()
                    {
                        pending_actions.push(Action::SetRootBrowse);
                        m.close_menu();
                    }
                    if m.add(hk_btn("⌨ Set Parent / Root Folder by Path…", Action::SetRootByPath, &hotkeys))
                        .on_hover_text("Type or paste any folder path")
                        .clicked()
                    {
                        pending_actions.push(Action::SetRootByPath);
                        m.close_menu();
                    }
                    if let Some(ref tree) = tree_opt {
                        let active = tree.node(state.active_id.min(tree.nodes.len() - 1));
                        let can_promote = active.parent.is_some();
                        let label = format!("📌 Make '{}' the Root", truncate_str(&active.name, 18));
                        let sc = hotkeys.label_for(Action::PromoteCurrentToRoot);
                        let btn = if sc.is_empty() {
                            egui::Button::new(label)
                        } else {
                            egui::Button::new(label).shortcut_text(sc)
                        };
                        if m.add_enabled(can_promote, btn).clicked() {
                            pending_actions.push(Action::PromoteCurrentToRoot);
                            m.close_menu();
                        }
                    }

                    m.menu_button("Recent Root Folders", |sub| {
                        let recents = ui.recent_roots.clone();
                        for r in recents {
                            if sub.button(r.to_string_lossy().as_ref()).clicked() {
                                pending_set_root = Some(r);
                                sub.close_menu();
                            }
                        }
                    });

                    m.separator();

                    if platform.0.supports_virtual_folders() {
                        if m.add(hk_btn(
                            "⚙ Virtual Folders (FUSE / virtio-fs)…",
                            Action::OpenVirtualFolders,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenVirtualFolders);
                            m.close_menu();
                        }
                        m.separator();
                    }

                    if ui.rustyfiles_exe.is_some() {
                        if m.add(hk_btn(
                            "⚡ Open Current Folder in RustyFiles",
                            Action::OpenInExplorer,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInExplorer);
                            m.close_menu();
                        }
                        if m.add(hk_btn(
                            "Open Current Folder in System Explorer",
                            Action::OpenInSystemManager,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInSystemManager);
                            m.close_menu();
                        }
                        let addon_lbl = if ui.rustyfiles_addon_installed {
                            "☑ RustyFiles Dock & Menu Integrated (Refresh)"
                        } else {
                            "■ Integrate into RustyFiles (Dock, Menu & `vexpl .`)"
                        };
                        if m.button(addon_lbl)
                            .on_hover_text("Pins VEXPL to RustyFiles Dock, registers right-click 'Open in VEXPL', and enables `vexpl .` in RustyFiles's address bar")
                            .clicked()
                        {
                            match platform.0.install_as_rustyfiles_addon() {
                                Ok(msg) => {
                                    ui.rustyfiles_addon_installed =
                                        platform.0.is_installed_as_rustyfiles_addon();
                                    ui.context_menu_registered =
                                        platform.0.is_context_menu_registered();
                                    ui.push_notification(msg.clone(), false);
                                    ui.persistent_notice = Some((msg, false));
                                }
                                Err(err) => {
                                    ui.push_notification(err.clone(), true);
                                    ui.persistent_notice = Some((err, true));
                                }
                            }
                            m.close_menu();
                        }
                    } else {
                        if m.add(hk_btn(
                            "Open Current Folder in File Manager",
                            Action::OpenInExplorer,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInExplorer);
                            m.close_menu();
                        }
                        if m.button("✨ Optional Companion: RustyFiles…")
                            .on_hover_text(
                                "Not required — VEXPL works standalone, and auto-integrates with RustyFiles if installed",
                            )
                            .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(
                                "https://github.com/gelenmedya/rustyfiles",
                            ));
                            m.close_menu();
                        }
                    }

                    if platform.0.supports_context_menu_integration() {
                        let ctx_lbl = if ui.context_menu_registered {
                            "☑ 'Open in VEXPL' Context Menu (Remove)"
                        } else {
                            "📌 Register 'Open in VEXPL' Context Menu"
                        };
                        if m.button(ctx_lbl)
                            .on_hover_text("Adds right-click 'Open in VEXPL' inside RustyFiles and Windows Explorer (no admin needed)")
                            .clicked()
                        {
                            let res = if ui.context_menu_registered {
                                platform.0.unregister_context_menu()
                            } else {
                                platform.0.register_context_menu()
                            };
                            match res {
                                Ok(msg) => {
                                    ui.context_menu_registered =
                                        platform.0.is_context_menu_registered();
                                    ui.push_notification(msg.clone(), false);
                                    ui.persistent_notice = Some((msg, false));
                                }
                                Err(err) => {
                                    ui.push_notification(err.clone(), true);
                                    ui.persistent_notice = Some((err, true));
                                }
                            }
                            m.close_menu();
                        }
                    }

                    if m.add(hk_btn("↻ Rescan Root Folder", Action::RescanDisk, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::RescanDisk);
                        m.close_menu();
                    }

                    let unack_wd = state.watchdog.unacknowledged_count();
                    let wd_menu_lbl = if unack_wd > 0 {
                        format!("⚙ Watchdog Manager…  [{unack_wd} ALERT]")
                    } else if state.watchdog.config.enabled {
                        "⚙ Watchdog Manager…  [ON]".to_string()
                    } else {
                        "⚙ Watchdog Manager…  [OFF]".to_string()
                    };
                    if m.add(hk_btn(&wd_menu_lbl, Action::OpenWatchdogManager, &hotkeys))
                        .on_hover_text(
                            "Root-Up Watchdog Manager: sensitive file rules, permission alerts, multi-agent collision guard, hotspot loops & protected folders",
                        )
                        .clicked()
                    {
                        pending_actions.push(Action::OpenWatchdogManager);
                        m.close_menu();
                    }

                    let cache_menu_lbl = if ui.cache_enabled {
                        "⚙ Cache Manager…  [ON]"
                    } else {
                        "⚙ Cache Manager…  [OFF]"
                    };
                    if m.add(hk_btn(cache_menu_lbl, Action::OpenCacheManager, &hotkeys))
                        .on_hover_text(
                            "Opt-in tree snapshot cache (OFF by default): pick cache folder, inspect snapshots & clear any or all cache",
                        )
                        .clicked()
                    {
                        pending_actions.push(Action::OpenCacheManager);
                        m.close_menu();
                    }

                    m.separator();
                    if m.add(hk_btn("⌨ Hotkey Assigning Station…", Action::OpenHotkeyStation, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenHotkeyStation);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(egui::Button::new("Exit").shortcut_text("Alt+F4")).clicked() {
                        ui.request_app_exit = true;
                        m.close_menu();
                    }
                });

                // ---- EDIT ----
                mb.menu_button("Edit", |m| {
                    m.set_min_width(270.0);
                    if m.add(hk_btn("Copy Folder Path", Action::CopyFolderPath, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CopyFolderPath);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Copy Folder Name", Action::CopyFolderName, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CopyFolderName);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Copy Folder Specs Summary", Action::CopyFolderSummary, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CopyFolderSummary);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("Find Folders & Files…", Action::FocusSearch, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::FocusSearch);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Clear Search & File Filters", Action::ClearFilters, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::ClearFilters);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("⌨ Hotkey Assigning Station…", Action::OpenHotkeyStation, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenHotkeyStation);
                        m.close_menu();
                    }
                    if m.button("⚙ File Type Rules & Unknown Extensions…")
                        .on_hover_text("View 5-tier auto-classification stats and assign custom categories to extensions")
                        .clicked()
                    {
                        ui.show_file_rules_modal = true;
                        m.close_menu();
                    }
                });

                // ---- SELECTION ----
                mb.menu_button("Selection", |m| {
                    m.set_min_width(280.0);
                    if m.add(hk_btn("Flip Active Voxel (Front ↔ Back)", Action::FlipFrontBack, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::FlipFrontBack);
                        m.close_menu();
                    }
                    m.menu_button("Snap Active Voxel to Face", |sub| {
                        sub.set_min_width(235.0);
                        for (lbl, act) in [
                            ("Front (Contents)", Action::SnapFaceFront),
                            ("Back (Size & Specs)", Action::SnapFaceBack),
                            ("Top (Subtree Map)", Action::SnapFaceTop),
                            ("Bottom (Anchor & Parent)", Action::SnapFaceBottom),
                            ("Left (Create Siblings & Files)", Action::SnapFaceLeft),
                            ("Right (Open & Edit Files)", Action::SnapFaceRight),
                        ] {
                            if sub.add(hk_btn(lbl, act, &hotkeys)).clicked() {
                                pending_actions.push(act);
                                sub.close_menu();
                            }
                        }
                    });
                    m.separator();
                    if m.add(hk_btn("Inspect Direct Files", Action::ToggleFilesDrawer, &hotkeys))
                        .clicked()
                    {
                        ui.drawer_open = true;
                        ui.drawer_tab = DrawerTab::Files;
                        m.close_menu();
                    }
                    if m.add(hk_btn("Inspect 6 Faces & Specs", Action::InspectSpecsTab, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::InspectSpecsTab);
                        m.close_menu();
                    }
                    m.separator();
                    m.menu_button("Filter Files by Category", |sub| {
                        if sub
                            .selectable_label(ui.selected_category.is_none(), "All Categories")
                            .clicked()
                        {
                            ui.selected_category = None;
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::Files;
                            sub.close_menu();
                        }
                        for cat in ALL_CATEGORIES {
                            if sub
                                .selectable_label(ui.selected_category == Some(cat), cat.label())
                                .clicked()
                            {
                                ui.selected_category = Some(cat);
                                ui.drawer_open = true;
                                ui.drawer_tab = DrawerTab::Files;
                                sub.close_menu();
                            }
                        }
                    });
                });

                // ---- VIEW ----
                mb.menu_button("View", |m| {
                    m.set_min_width(290.0);
                    if m.add(hk_btn("↻ Flip Voxel: Front ↔ Back", Action::FlipFrontBack, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::FlipFrontBack);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.direct_only {
                            "Front Mode: Direct Only (Switch to Subtree)"
                        } else {
                            "Front Mode: Subtree Totals (Switch to Direct)"
                        },
                        Action::ToggleSubtreeDirect,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleSubtreeDirect);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn(
                        if state.include_system {
                            "☑ System Folders (.git, target, .venv)"
                        } else {
                            "☐ System Folders (.git, target, .venv)"
                        },
                        Action::ToggleSystemDirs,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleSystemDirs);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.include_symlinks {
                            "☑ Symlinks & Linked Folders"
                        } else {
                            "☐ Symlinks & Linked Folders"
                        },
                        Action::ToggleSymlinks,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleSymlinks);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.drawer_open {
                            "☑ Left Operations Panel (Files / Create / Tree)"
                        } else {
                            "☐ Left Operations Panel (Files / Create / Tree)"
                        },
                        Action::ToggleFilesDrawer,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleFilesDrawer);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.minimap_pinned {
                            "☑ Inline Pan Minimap (Right Widget)"
                        } else {
                            "☐ Inline Pan Minimap (Right Widget)"
                        },
                        Action::ToggleMinimapPin,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleMinimapPin);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.show_legend {
                            "☑ 6-Sided Voxel Guide (Right)"
                        } else {
                            "☐ 6-Sided Voxel Guide (Right)"
                        },
                        Action::ToggleLegend,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleLegend);
                        m.close_menu();
                    }
                    m.separator();
                    if m.button(if ui.show_controls_widget {
                        "☑ Live Controls Widget (Right)"
                    } else {
                        "☐ Live Controls Widget (Right)"
                    })
                    .clicked()
                    {
                        ui.show_controls_widget = !ui.show_controls_widget;
                        if ui.show_controls_widget {
                            ui.right_panel_open = true;
                        }
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.right_panel_open {
                            "☑ Right Guides & Widgets Panel"
                        } else {
                            "☐ Right Guides & Widgets Panel"
                        },
                        Action::ToggleRightWidgetsPanel,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleRightWidgetsPanel);
                        m.close_menu();
                    }
                    if m.button("↺ Reset Right Widget Order").clicked() {
                        ui.right_widget_order = RightWidgetKind::default_order();
                        let cur_root = state.tree.as_ref().map(|t| t.root_path.clone());
                        ui.persist_settings(&platform.0.config_dir(), cur_root.as_deref());
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.show_telemetry_terminal {
                            "☑ Live Telemetry Console"
                        } else {
                            "☐ Live Telemetry Console"
                        },
                        Action::ToggleTelemetryConsole,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleTelemetryConsole);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.follow_ai_camera {
                            "☑ Follow AI Camera"
                        } else {
                            "☐ Follow AI Camera"
                        },
                        Action::ToggleFollowAiCamera,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleFollowAiCamera);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.auto_turn_face {
                            "☑ Auto-Turn Voxel Face on Activity"
                        } else {
                            "☐ Auto-Turn Voxel Face on Activity"
                        },
                        Action::ToggleAutoTurnFace,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleAutoTurnFace);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("⚡ AI Agents & MCP Hub", Action::OpenAiMcpTab, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenAiMcpTab);
                        m.close_menu();
                    }
                    if m.add(hk_btn("■ AI Markdown Studio", Action::OpenMarkdownStudio, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenMarkdownStudio);
                        m.close_menu();
                    }
                    if m.add(hk_btn("■ Encrypted Secrets Vault", Action::OpenSecretsVault, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenSecretsVault);
                        m.close_menu();
                    }
                    if m.button("⚙ Watchdog Manager…").clicked() {
                        ui.show_watchdog_manager = true;
                        m.close_menu();
                    }
                    if m.button(if ui.show_notifications {
                        "☑ Notifications Feed (Right)"
                    } else {
                        "☐ Notifications Feed (Right)"
                    })
                    .clicked()
                    {
                        ui.show_notifications = !ui.show_notifications;
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("Zoom In", Action::ZoomIn, &hotkeys)).clicked() {
                        pending_actions.push(Action::ZoomIn);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Zoom Out", Action::ZoomOut, &hotkeys)).clicked() {
                        pending_actions.push(Action::ZoomOut);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Center & Reset Zoom", Action::CenterResetView, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CenterResetView);
                        m.close_menu();
                    }
                });

                // ---- GO ----
                mb.menu_button("Go", |m| {
                    m.set_min_width(270.0);
                    if let Some(ref tree) = tree_opt {
                        let active_id = state.active_id.min(tree.nodes.len() - 1);
                        let active = tree.node(active_id);
                        let sibs = tree.siblings(active_id);
                        let prev_sib = active
                            .sibling_index
                            .checked_sub(1)
                            .and_then(|i| sibs.get(i))
                            .copied();
                        let next_sib = sibs.get(active.sibling_index + 1).copied();
                        let first_child = active.children.first().copied();

                        if m.add_enabled(
                            !state.history_back.is_empty(),
                            hk_btn("◀ Back in History", Action::GoBack, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoBack);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            !state.history_forward.is_empty(),
                            hk_btn("▶ Forward in History", Action::GoForward, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoForward);
                            m.close_menu();
                        }
                        m.separator();
                        if m.add(hk_btn("🏠 Root Folder", Action::GoRoot, &hotkeys))
                            .clicked()
                        {
                            pending_actions.push(Action::GoRoot);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            active.parent.is_some(),
                            hk_btn("↓ Parent Below", Action::GoParent, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoParent);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            first_child.is_some(),
                            hk_btn("↑ Enter First Child Above", Action::GoFirstChild, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoFirstChild);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            prev_sib.is_some(),
                            hk_btn("← Previous Sibling (A–Z)", Action::GoPrevSibling, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoPrevSibling);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            next_sib.is_some(),
                            hk_btn("→ Next Sibling (A–Z)", Action::GoNextSibling, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoNextSibling);
                            m.close_menu();
                        }

                        if !active.children.is_empty() {
                            m.separator();
                            m.menu_button(
                                format!("Child Folders Above ({})", active.children.len()),
                                |sub| {
                                    egui::ScrollArea::vertical().max_height(300.0).show(
                                        sub,
                                        |sc| {
                                            for &cid in &active.children {
                                                if sc.button(&tree.node(cid).name).clicked() {
                                                    pending_nav = Some(cid);
                                                    sc.close_menu();
                                                }
                                            }
                                        },
                                    );
                                },
                            );
                        }
                        if sibs.len() > 1 {
                            m.menu_button(
                                format!("Directory Siblings A–Z ({})", sibs.len()),
                                |sub| {
                                    egui::ScrollArea::vertical().max_height(300.0).show(
                                        sub,
                                        |sc| {
                                            for &sid in &sibs {
                                                let is_cur = sid == active_id;
                                                if sc
                                                    .selectable_label(is_cur, &tree.node(sid).name)
                                                    .clicked()
                                                    && !is_cur
                                                {
                                                    pending_nav = Some(sid);
                                                    sc.close_menu();
                                                }
                                            }
                                        },
                                    );
                                },
                            );
                        }
                        if ui.rustyfiles_exe.is_some() {
                            m.separator();
                            let two_way = ui.follow_rustyfiles && ui.sync_vexpl_to_rf;
                            if m.add(hk_btn(
                                if two_way {
                                    "⚡ ☑ Two-Way Sync (VEXPL ↔ RustyFiles)"
                                } else if ui.follow_rustyfiles {
                                    "⚡ ◐ Follow RustyFiles (Click for Off)"
                                } else {
                                    "⚡ ☐ Two-Way Sync (VEXPL ↔ RustyFiles)"
                                },
                                Action::ToggleFollowRustyFiles,
                                &hotkeys,
                            ))
                            .clicked()
                            {
                                pending_actions.push(Action::ToggleFollowRustyFiles);
                                m.close_menu();
                            }
                            if m.button(if ui.sync_vexpl_to_rf {
                                "⚡ ☑ Sync VEXPL → RustyFiles"
                            } else {
                                "⚡ ☐ Sync VEXPL → RustyFiles"
                            })
                            .clicked()
                            {
                                ui.sync_vexpl_to_rf = !ui.sync_vexpl_to_rf;
                                ui.last_vexpl_synced_path = Some(active.full_path.clone());
                                ui.pending_vexpl_push = None;
                                state.status_toast = Some((
                                    if ui.sync_vexpl_to_rf {
                                        "⚡ Sync VEXPL → RustyFiles enabled".to_string()
                                    } else {
                                        "Sync VEXPL → RustyFiles paused".to_string()
                                    },
                                    now,
                                    false,
                                ));
                                m.close_menu();
                            }
                            m.menu_button("⚡ Recent in RustyFiles", |sub| {
                                sub.set_min_width(300.0);
                                let recents = ui.rf_recent_cache.clone();
                                if recents.is_empty() {
                                    sub.label("No RustyFiles folder history yet");
                                } else {
                                    egui::ScrollArea::vertical().max_height(300.0).show(sub, |sc| {
                                        for item in recents {
                                            let p_str = item.path.to_string_lossy().to_string();
                                            let lower = p_str.to_ascii_lowercase();
                                            let in_tree = tree
                                                .nodes
                                                .iter()
                                                .find(|n| {
                                                    n.full_path
                                                        .to_string_lossy()
                                                        .to_ascii_lowercase()
                                                        == lower
                                                })
                                                .map(|n| n.id);
                                            let label = if in_tree.is_some() {
                                                format!("⚡ {}", truncate_str(&p_str, 38))
                                            } else {
                                                format!("📂 {}", truncate_str(&p_str, 38))
                                            };
                                            if sc.button(label).on_hover_text(&p_str).clicked() {
                                                if let Some(nid) = in_tree {
                                                    pending_jump_instant = Some(nid);
                                                } else if item.path.is_dir() {
                                                    pending_set_root = Some(item.path.clone());
                                                } else {
                                                    let _ = platform.0.open_in_rustyfiles(&item.path);
                                                }
                                                sc.close_menu();
                                            }
                                        }
                                    });
                                }
                            });
                        }
                    }
                });

                // ---- TERMINAL ----
                let (t_primary, t_secondary, t_modern) = platform.0.terminal_labels();
                mb.menu_button("Terminal", |m| {
                    m.set_min_width(330.0);
                    let lbl1 = format!("Open {t_primary} (Current Folder)");
                    let lbl2 = format!("Open {t_secondary} (Current Folder)");
                    let lbl3 = format!("Open {t_modern} (Current Folder)");
                    let lbl1a = format!("[ADMIN] {t_primary} as Admin (Current)");
                    let lbl2a = format!("[ADMIN] {t_secondary} as Admin (Current)");
                    let lbl3a = format!("[ADMIN] {t_modern} as Admin (Current)");
                    let lblr = format!("Open {t_primary} (Root Folder)");
                    let lblra = format!("[ADMIN] {t_primary} as Admin (Root)");

                    if m.add(hk_btn(&lbl1, Action::OpenPowerShell, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShell);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl2, Action::OpenCmd, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenCmd);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl3, Action::OpenWindowsTerminal, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenWindowsTerminal);
                        m.close_menu();
                    }
                    if ui.inalterm_exe.is_some() {
                        if m.add(hk_btn(
                            "⚡ Open Inalterm (RustyFiles Add-on)",
                            Action::OpenInalterm,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInalterm);
                            m.close_menu();
                        }
                    }
                    m.separator();
                    if m.add(hk_btn(&lbl1a, Action::OpenPowerShellAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShellAdmin);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl2a, Action::OpenCmdAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenCmdAdmin);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl3a, Action::OpenWindowsTerminalAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenWindowsTerminalAdmin);
                        m.close_menu();
                    }
                    if ui.inalterm_exe.is_some() {
                        if m.add(hk_btn(
                            "[ADMIN] Inalterm as Admin (RustyFiles)",
                            Action::OpenInaltermAdmin,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInaltermAdmin);
                            m.close_menu();
                        }
                    }
                    m.separator();
                    if m.add(hk_btn(&lblr, Action::OpenPowerShellRoot, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShellRoot);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lblra, Action::OpenPowerShellRootAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShellRootAdmin);
                        m.close_menu();
                    }
                    m.separator();
                    let detected_ides = ui.ai_snapshot.ides.clone();
                    m.menu_button("■ Open Focused Voxel in IDE", |sub| {
                        sub.set_min_width(230.0);
                        if detected_ides.is_empty() {
                            sub.label(
                                egui::RichText::new("No supported IDEs detected in PATH")
                                    .size(11.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            for ide in &detected_ides {
                                if sub.button(format!("▸ {}", ide.name)).clicked() {
                                    match launch_ide_target(ide, &current_focus_path) {
                                        Ok(_) => {
                                            state.record_activity(
                                                &current_focus_path,
                                                ActivityKind::Agent,
                                                format!("Opened in {}", ide.name),
                                            );
                                            state.status_toast = Some((
                                                format!("Opened folder in {}", ide.name),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                    sub.close_menu();
                                }
                            }
                        }
                    });
                    let detected_harnesses = ui.ai_snapshot.harnesses.clone();
                    m.menu_button("⚡ Drop AI Agent Here", |sub| {
                        sub.set_min_width(250.0);
                        if detected_harnesses.is_empty() {
                            sub.label(
                                egui::RichText::new(
                                    "No agent CLIs in PATH (claude, codex, gemini, agy, aider...)",
                                )
                                .size(11.0)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            for h in &detected_harnesses {
                                if sub
                                    .button(format!("⚡ {} ({})", h.name, h.command_name))
                                    .on_hover_text(h.tagline)
                                    .clicked()
                                {
                                    match platform.0.open_terminal_with_command(
                                        &current_focus_path,
                                        h.command_name,
                                    ) {
                                        Ok(_) => {
                                            state.record_activity(
                                                &current_focus_path,
                                                ActivityKind::Agent,
                                                format!("Launched {}", h.name),
                                            );
                                            state.status_toast = Some((
                                                format!(
                                                    "Launched {} in {}",
                                                    h.name,
                                                    current_focus_path.display()
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                    sub.close_menu();
                                }
                            }
                        }
                    });
                    if !ui.ai_snapshot.markdown_apps.is_empty() {
                        let md_apps = ui.ai_snapshot.markdown_apps.clone();
                        m.menu_button("■ Open in Markdown App", |sub| {
                            sub.set_min_width(210.0);
                            for app in &md_apps {
                                if sub.button(format!("▸ {}", app.name)).clicked() {
                                    match launch_markdown_app(app, &current_focus_path) {
                                        Ok(_) => {
                                            state.status_toast = Some((
                                                format!("Opened in {}", app.name),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => state.status_toast = Some((e, now, true)),
                                    }
                                    sub.close_menu();
                                }
                            }
                        });
                    }
                    if m.button("⚡ AI, Agents, MCP & Vault Hub…").clicked() {
                        ui.drawer_open = true;
                        ui.drawer_tab = DrawerTab::AiHub;
                        m.close_menu();
                    }
                });

                // ---- HELP ----
                mb.menu_button("Help", |m| {
                    m.set_min_width(270.0);
                    if m.add(hk_btn("⌨ Hotkey Assigning Station…", Action::OpenHotkeyStation, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenHotkeyStation);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Controls & Mouse Gestures", Action::OpenHelpControls, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenHelpControls);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Toggle 6-Sided Voxel Legend", Action::ToggleLegend, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::ToggleLegend);
                        m.close_menu();
                    }
                    m.separator();
                    if m.button("✨ Welcome / Choose Root Setup…").clicked() {
                        ui.onboarding_path_input = current_root_path.to_string_lossy().to_string();
                        ui.show_onboarding = true;
                        m.close_menu();
                    }
                    if m.button("About VEXPL").clicked() {
                        ui.show_about_modal = true;
                        m.close_menu();
                    }
                });
            });
        });

    let Some(tree) = tree_opt else {
        if state.is_scanning {
            ctx.request_repaint();
            let t = now as f32;
            let cyan = c32(125, 211, 252, 255);
            let mint = c32(127, 227, 181, 255);
            let scan_label = ui
                .recent_roots
                .first()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| current_root_path.to_string_lossy().to_string());

            // Sleek sharp-cornered live scanning telemetry feed at bottom-center so the swooshing 3D Hero Trio owns center stage!
            egui::Area::new(egui::Id::new("loading_banner"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -28.0])
                .interactable(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui_area| {
                    egui::Frame::NONE
                        .fill(c32(8, 12, 20, 240))
                        .stroke(egui::Stroke::new(1.2_f32, c32(125, 211, 252, 145)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(18, 12))
                        .show(ui_area, |ui_card| {
                            ui_card.set_width(520.0);
                            ui_card.horizontal(|h| {
                                let led_a = (150.0 + (0.5 + 0.5 * (t * 5.0).sin()) * 105.0) as u8;
                                h.label(
                                    egui::RichText::new("■")
                                        .monospace()
                                        .size(11.0)
                                        .color(c32(127, 227, 181, led_a)),
                                );
                                h.label(
                                    egui::RichText::new("SCANNING WORKSPACE")
                                        .monospace()
                                        .strong()
                                        .size(11.5)
                                        .color(cyan),
                                );
                                h.label(
                                    egui::RichText::new(format!(
                                        "· {}",
                                        truncate_str(&scan_label, 30)
                                    ))
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 235)),
                                );
                                h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                    r.label(
                                        egui::RichText::new(format!(
                                            "{} folders · {} files",
                                            format_number(state.scan_folders_seen),
                                            format_number(state.scan_files_seen)
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(10.5)
                                        .color(mint),
                                    );
                                });
                            });
                            ui_card.add_space(7.0);
                            // Mini glowing optical glass ring-pipe progress bar
                            let (bar_rect, _) = ui_card
                                .allocate_exact_size(egui::vec2(520.0, 10.0), egui::Sense::hover());
                            let p = ui_card.painter();
                            p.rect_filled(bar_rect, egui::CornerRadius::ZERO, c32(14, 32, 38, 185));
                            p.line_segment(
                                [
                                    egui::pos2(bar_rect.left(), bar_rect.center().y),
                                    egui::pos2(bar_rect.right(), bar_rect.center().y),
                                ],
                                egui::Stroke::new(1.2_f32, c32(127, 227, 181, 105)),
                            );
                            for i in 0..5 {
                                let u = (t * 0.55 + i as f32 / 5.0).fract();
                                let rx = bar_rect.left() + 6.0 + u * (bar_rect.width() - 12.0);
                                let col = if i % 2 == 0 { mint } else { cyan };
                                let ring = egui::Rect::from_center_size(
                                    egui::pos2(rx, bar_rect.center().y),
                                    egui::vec2(10.0, 6.0),
                                );
                                p.rect_filled(ring, egui::CornerRadius::ZERO, col);
                            }
                            p.rect_stroke(
                                bar_rect,
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.0_f32, c32(127, 227, 181, 165)),
                                egui::StrokeKind::Inside,
                            );

                            // Live item-by-item scan stream (shows each folder & file as it's scanned!)
                            ui_card.add_space(7.0);
                            egui::Frame::NONE
                                .fill(c32(6, 10, 17, 235))
                                .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 48)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui_card, |feed| {
                                    feed.set_width(500.0);
                                    let count = state.scan_recent_items.len();
                                    if count == 0 {
                                        feed.label(
                                            egui::RichText::new("▸ Indexing root directory…")
                                                .monospace()
                                                .size(10.5)
                                                .color(c32(203, 218, 235, 240)),
                                        );
                                    } else {
                                        let start = count.saturating_sub(4);
                                        for (i, (item, is_dir)) in
                                            state.scan_recent_items.iter().enumerate().skip(start)
                                        {
                                            let is_latest = i + 1 == count;
                                            let prefix = if *is_dir { "📁" } else { "📄" };
                                            let text = if is_latest {
                                                format!("▸ {prefix} {}", truncate_str(item, 58))
                                            } else {
                                                format!("  {prefix} {}", truncate_str(item, 58))
                                            };
                                            let col = if is_latest {
                                                if *is_dir { mint } else { c32(239, 247, 255, 255) }
                                            } else {
                                                c32(130, 148, 172, 185)
                                            };
                                            feed.label(
                                                egui::RichText::new(text)
                                                    .monospace()
                                                    .size(if is_latest { 10.5 } else { 9.5 })
                                                    .color(col),
                                            );
                                        }
                                    }
                                });
                        });
                });
        }
        // Still allow applying Set Root or menu actions while loading or during onboarding
        for act in pending_actions {
            execute_action(
                act,
                &platform,
                &mut state,
                &mut ui,
                &mut tex_cache,
                &mut images,
                &fs_cmd,
                now,
            );
        }
        if let Some(new_root) = pending_set_root {
            request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        }
        if let Some((new_root, confirmed)) = render_modals(
            ctx,
            &platform,
            &mut ui,
            &mut state,
            &mut hotkeys,
            &current_root_path,
            &fs_cmd,
            now,
        ) {
            if confirmed {
                apply_new_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now, true);
            } else {
                request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
            }
        }
        // Render any status toast or persistent notice even before a tree is loaded
        render_toasts_and_notices(ctx, &mut state, &mut ui, now);
        return;
    };

    let active_id = state.active_id.min(tree.nodes.len().saturating_sub(1));
    let active_node = tree.node(active_id);

    // Refresh direct files cache whenever folder or hot-update generation changes while drawer open
    if ui.drawer_open
        && (ui.cached_files_folder != active_node.rel_path || ui.cached_files_gen != tree.generation)
    {
        ui.direct_files = list_direct_files(
            &active_node.full_path,
            state.include_symlinks,
            &ui.custom_ext_rules,
            &platform.0,
        );
        ui.cached_files_folder = active_node.rel_path.clone();
        ui.cached_files_gen = tree.generation;
    }

    /* ---------------- 1. TOP TOOLBAR (Breadcrumbs, Live Badge, Search, Quick Actions) ---------------- */
    egui::TopBottomPanel::top("top_hud_bar")
        .frame(
            egui::Frame::NONE
                .fill(c32(9, 14, 24, 226))
                .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 48)))
                .inner_margin(egui::Margin::symmetric(12, 7)),
        )
        .show(ctx, |bar| {
            bar.horizontal_wrapped(|row| {
                row.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);

                // Interactive Watcher Status Badge (`● ACTIVE` / `● UPDATED` / `⏸ PAUSED` / `SCANNING…`)
                // Hover shows live watcher diagnostics; click opens live watcher options!
                let recently_updated = !ui.live_watch_paused
                    && state
                        .last_hot_update_time
                        .map(|t| (now - t) < 2.5)
                        .unwrap_or(false);
                if state.is_scanning {
                    row.spinner();
                }
                let (badge_text, badge_color) = if state.is_scanning {
                    ("SCANNING…", c32(56, 189, 248, 255))
                } else if ui.live_watch_paused {
                    ("⏸ PAUSED", c32(251, 191, 36, 255))
                } else if recently_updated {
                    ("● UPDATED", c32(52, 211, 153, 255))
                } else {
                    ("● ACTIVE", c32(34, 197, 94, 235))
                };
                let watcher_engine = if platform.0.os_name() == "Windows" {
                    "ReadDirectoryChangesW (Windows)"
                } else {
                    "inotify (Linux)"
                };
                let last_upd_str = state
                    .last_hot_update_time
                    .map(|t| format!("{:.0}s ago", (now - t).max(0.0)))
                    .unwrap_or_else(|| "None yet".to_string());
                let badge_resp = row.menu_button(
                    egui::RichText::new(badge_text)
                        .monospace()
                        .size(11.0)
                        .strong()
                        .color(badge_color),
                    |m| {
                        m.set_min_width(240.0);
                        m.label(
                            egui::RichText::new(if ui.live_watch_paused {
                                "FILESYSTEM WATCHER · PAUSED"
                            } else {
                                "FILESYSTEM WATCHER · ACTIVE"
                            })
                            .monospace()
                            .size(10.0)
                            .strong()
                            .color(badge_color),
                        );
                        m.separator();
                        let pause_lbl = if ui.live_watch_paused {
                            "▶ Resume Live Watch"
                        } else {
                            "⏸ Pause Live Watch"
                        };
                        if m.button(pause_lbl).clicked() {
                            ui.live_watch_paused = !ui.live_watch_paused;
                            let _ = fs_cmd
                                .0
                                .send(WatcherCommand::SetWatchPaused(ui.live_watch_paused));
                            state.status_toast = Some((
                                if ui.live_watch_paused {
                                    "Paused automatic filesystem hot-updates".to_string()
                                } else {
                                    "Resumed automatic filesystem hot-updates".to_string()
                                },
                                now,
                                false,
                            ));
                            m.close_menu();
                        }
                        if m.add(hk_btn("↻ Rescan Disk Now", Action::RescanDisk, &hotkeys))
                            .clicked()
                        {
                            pending_actions.push(Action::RescanDisk);
                            m.close_menu();
                        }
                        if ui.rustyfiles_exe.is_some() {
                            let two_way = ui.follow_rustyfiles && ui.sync_vexpl_to_rf;
                            if m.button(if two_way {
                                "⚡ ☑ Two-Way RustyFiles Sync (⇄)"
                            } else if ui.follow_rustyfiles || ui.sync_vexpl_to_rf {
                                "⚡ ◐ RustyFiles Sync Active"
                            } else {
                                "⚡ ☐ Two-Way RustyFiles Sync (⇄)"
                            })
                            .clicked()
                            {
                                pending_actions.push(Action::ToggleFollowRustyFiles);
                                m.close_menu();
                            }
                        }
                        m.separator();
                        if m.button(if state.include_system {
                            "☑ Watch System Folders (.git, target…)"
                        } else {
                            "☐ Watch System Folders (.git, target…)"
                        })
                        .clicked()
                        {
                            pending_actions.push(Action::ToggleSystemDirs);
                            m.close_menu();
                        }
                        if m.button(if state.include_symlinks {
                            "☑ Watch Symlinks & Junctions"
                        } else {
                            "☐ Watch Symlinks & Junctions"
                        })
                        .clicked()
                        {
                            pending_actions.push(Action::ToggleSymlinks);
                            m.close_menu();
                        }
                        m.separator();
                        if m.button(if state.watchdog.config.enabled {
                            "⚙ Watchdog Manager… [ON]"
                        } else {
                            "⚙ Watchdog Manager… [OFF]"
                        })
                        .clicked()
                        {
                            ui.show_watchdog_manager = true;
                            m.close_menu();
                        }
                        if m.button(if ui.cache_enabled {
                            "⚙ Cache Manager… [ON]"
                        } else {
                            "⚙ Cache Manager… [OFF]"
                        })
                        .clicked()
                        {
                            let cfg_dir = platform.0.config_dir();
                            ui.cache_dir_input = ui
                                .effective_cache_dir(&cfg_dir)
                                .to_string_lossy()
                                .to_string();
                            ui.refresh_cache_entries(&cfg_dir);
                            ui.cache_confirm_clear_all = false;
                            ui.show_cache_manager = true;
                            m.close_menu();
                        }
                        if m.button("■ Clear Notifications").clicked() {
                            ui.notifications.clear();
                            m.close_menu();
                        }
                    },
                );
                badge_resp.response.on_hover_ui(|tip| {
                    tip.label(
                        egui::RichText::new(if ui.live_watch_paused {
                            "⏸ Live Watcher Paused"
                        } else {
                            "● Live Watcher Active"
                        })
                        .strong()
                        .color(badge_color),
                    );
                    tip.label(
                        egui::RichText::new(format!(
                            "Engine: {watcher_engine}\nRoot: {}\nLast scan: {}ms · Hot updates: {} (last: {last_upd_str})",
                            tree.root_path.display(),
                            tree.scan_duration_ms,
                            state.hot_update_count
                        ))
                        .monospace()
                        .size(10.5)
                        .color(c32(203, 213, 225, 255)),
                    );
                    tip.label(
                        egui::RichText::new("Click for pause/resume, rescan & watch options")
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });

                row.label(
                    egui::RichText::new(format!(
                        "{} folders · {} files · {} ({}ms)",
                        format_number(tree.root().total_dir_count + 1),
                        format_number(tree.root().total_file_count),
                        format_bytes(tree.root().total_bytes),
                        tree.scan_duration_ms
                    ))
                    .monospace()
                    .size(11.0)
                    .color(c32(148, 163, 184, 255)),
                );

                if let Some(ref mb) = active_node.mount_badge {
                    row.label(
                        egui::RichText::new(format!("[{mb}]"))
                            .monospace()
                            .strong()
                            .size(11.0)
                            .color(c32(52, 211, 153, 255)),
                    );
                }

                row.separator();

                // Clickable Breadcrumbs
                let mut chain = tree.ancestors(active_id);
                chain.reverse();
                chain.push(active_id);
                for (i, cid) in chain.iter().copied().enumerate() {
                    if i > 0 {
                        row.label(
                            egui::RichText::new("›")
                                .color(c32(100, 116, 139, 255))
                                .size(13.0),
                        );
                    }
                    let cn = tree.node(cid);
                    let is_cur = cid == active_id;
                    let label = if i == 0 {
                        format!("{}\\", cn.name)
                    } else {
                        cn.name.clone()
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .monospace()
                            .size(12.0)
                            .color(if is_cur {
                                c32(248, 250, 252, 255)
                            } else {
                                c32(148, 163, 184, 255)
                            }),
                    )
                    .fill(if is_cur {
                        c32(56, 189, 248, 52)
                    } else {
                        egui::Color32::TRANSPARENT
                    });
                    if row.add(btn).clicked() && !is_cur {
                        pending_nav = Some(cid);
                    }
                }

                // Right-aligned controls
                row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right| {
                    if right
                        .button("↻")
                        .on_hover_text("Force rescan root folder from disk (F5)")
                        .clicked()
                    {
                        if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
                        let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                            include_system: state.include_system,
                            include_symlinks: state.include_symlinks,
                        });
                    }

                    if ui.rustyfiles_exe.is_some() {
                        let rf_sync_on = ui.follow_rustyfiles || ui.sync_vexpl_to_rf;
                        let rf_lbl = match (ui.follow_rustyfiles, ui.sync_vexpl_to_rf) {
                            (true, true) => "⚡ RF: ⇄",
                            (true, false) => "⚡ RF: ←",
                            (false, true) => "⚡ RF: →",
                            (false, false) => "⚡ RF",
                        };
                        let rf_btn = egui::Button::new(rf_lbl).fill(if rf_sync_on {
                            c32(52, 211, 153, 68)
                        } else {
                            c32(30, 41, 59, 195)
                        });
                        if right
                            .add(rf_btn)
                            .on_hover_text("Open Left Ops → RustyFiles Hub (Two-Way Sync, Theme Sync, Ecosystem Tools, DirectLook, Ferry & Dock Pin)")
                            .clicked()
                        {
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::RustyFiles;
                            ui.rf_recent_cache = platform.0.rustyfiles_recent_folders(16);
                            ui.rf_dialog_folders = platform.0.rustyfiles_dialog_folders();
                            ui.rf_ferry_peers = platform.0.rustyfiles_ferry_peers();
                            ui.rf_accent_rgb = platform.0.rustyfiles_accent_color();
                            ui.rustyfiles_addon_installed =
                                platform.0.is_installed_as_rustyfiles_addon();
                        }
                    }

                    let unack_wd = state.watchdog.unacknowledged_count();
                    let ai_live_cnt = ui
                        .registered_agents
                        .iter()
                        .filter(|a| a.connected_live)
                        .count();
                    let ai_label = if unack_wd > 0 {
                        format!("⚡ AI · ⚠{unack_wd}")
                    } else if ai_live_cnt > 0 {
                        format!("⚡ AI ({ai_live_cnt})")
                    } else {
                        "⚡ AI".to_string()
                    };
                    let ai_btn = egui::Button::new(
                        egui::RichText::new(ai_label)
                            .strong()
                            .color(if unack_wd > 0 {
                                c32(254, 226, 226, 255)
                            } else {
                                c32(233, 213, 255, 255)
                            }),
                    )
                    .fill(if unack_wd > 0 {
                        c32(185, 28, 28, 165)
                    } else if ui.drawer_open
                        && matches!(
                            ui.drawer_tab,
                            DrawerTab::AiHub | DrawerTab::Markdown | DrawerTab::Vault
                        )
                    {
                        c32(192, 132, 252, 78)
                    } else {
                        c32(192, 132, 252, 30)
                    })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if unack_wd > 0 {
                            c32(248, 113, 113, 215)
                        } else {
                            c32(192, 132, 252, 160)
                        },
                    ));
                    if right
                        .add(ai_btn)
                        .on_hover_text("Open Left Ops → AI & MCP, Markdown Scanner & Secrets Vault")
                        .clicked()
                    {
                        if ui.drawer_open && ui.drawer_tab == DrawerTab::AiHub {
                            ui.drawer_open = false;
                        } else {
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::AiHub;
                        }
                    }

                    let files_btn = egui::Button::new(format!(
                        "☰ Ops & Files ({})",
                        format_number(active_node.direct_file_count)
                    ))
                    .fill(if ui.drawer_open && ui.drawer_tab == DrawerTab::Files {
                        c32(56, 189, 248, 60)
                    } else {
                        c32(30, 41, 59, 195)
                    });
                    if right
                        .add(files_btn)
                        .on_hover_text("Toggle Left Operations & Files Panel (I)")
                        .clicked()
                    {
                        if ui.drawer_open && ui.drawer_tab == DrawerTab::Files {
                            ui.drawer_open = false;
                        } else {
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::Files;
                        }
                    }

                    // Search box
                    let search_resp = right.add(
                        egui::TextEdit::singleline(&mut ui.search_query)
                            .desired_width(195.0)
                            .hint_text("Search folders & files… (Ctrl+F)"),
                    );
                    if ui.request_focus_search {
                        search_resp.request_focus();
                        ui.request_focus_search = false;
                    }
                });
            });
        });

    /* ---------------- 1b. SEARCH DROPDOWN OVERLAY ---------------- */
    if !ui.search_query.trim().is_empty() {
        let (folder_hits, file_hits) = tree.search(&ui.search_query);
        egui::Area::new(egui::Id::new("search_results_popup"))
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, 78.0])
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                egui::Frame::window(area.style())
                    .fill(c32(9, 14, 28, 246))
                    .show(area, |box_ui| {
                        box_ui.set_width(360.0);
                        box_ui.horizontal(|h| {
                            h.label(
                                egui::RichText::new("SEARCH RESULTS")
                                    .monospace()
                                    .size(10.5)
                                    .color(c32(100, 116, 139, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("✕").clicked() {
                                    ui.search_query.clear();
                                }
                            });
                        });
                        box_ui.separator();

                        egui::ScrollArea::vertical()
                            .max_height(360.0)
                            .show(box_ui, |sc| {
                                if folder_hits.is_empty() && file_hits.is_empty() {
                                    sc.label(
                                        egui::RichText::new("No matching folders or files.")
                                            .color(c32(148, 163, 184, 255)),
                                    );
                                }

                                if !folder_hits.is_empty() {
                                    sc.label(
                                        egui::RichText::new(format!(
                                            "FOLDERS ({})",
                                            folder_hits.len()
                                        ))
                                        .monospace()
                                        .size(10.0)
                                        .color(c32(56, 189, 248, 255)),
                                    );
                                    for fid in folder_hits {
                                        let n = tree.node(fid);
                                        let label = format!(
                                            "📁 {}   ({})",
                                            truncate_str(&n.name, 24),
                                            format_bytes(n.total_bytes)
                                        );
                                        if sc.selectable_label(false, label).clicked() {
                                            pending_jump_instant = Some(fid);
                                            ui.search_query.clear();
                                        }
                                    }
                                    sc.add_space(6.0);
                                }

                                if !file_hits.is_empty() {
                                    sc.label(
                                        egui::RichText::new(format!("FILES ({})", file_hits.len()))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(251, 191, 36, 255)),
                                    );
                                    for fi in file_hits {
                                        let label = format!(
                                            "• {}  [{}]  {}",
                                            truncate_str(&fi.name, 22),
                                            fi.category.short(),
                                            format_bytes(fi.size)
                                        );
                                        if sc
                                            .selectable_label(false, label)
                                            .on_hover_text(&fi.folder_rel)
                                            .clicked()
                                        {
                                            pending_jump_instant = Some(fi.folder_id);
                                            ui.drawer_open = true;
                                            ui.drawer_tab = DrawerTab::Files;
                                            ui.highlight_file = Some(fi.name.clone());
                                            ui.search_query.clear();
                                        }
                                    }
                                }
                            });
                    });
            });
    }

    /* ---------------- 2. UNIFIED RIGHT SIDE PANEL (Guides, Notifications & Inline Minimap) ---------------- */
    let is_panned_away =
        state.camera_pan.length() > 0.12 || state.target_camera_pan.length() > 0.12;
    let show_minimap = state.is_panning || is_panned_away || ui.minimap_pinned || ui.minimap_dragging;
    let minimap_inline_right =
        ui.right_panel_open && show_minimap && ui.minimap_dock == MinimapDock::Right && !ui.minimap_dragging;
    let mut pointer_in_right_drawer = false;

    if ui.right_panel_open {
        let right_resp = egui::SidePanel::right("widgets_dock_panel")
            .resizable(true)
            .default_width(308.0)
            .min_width(268.0)
            .max_width(440.0)
            .frame(
                egui::Frame::NONE
                    .fill(c32(9, 14, 24, 236))
                    .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 56)))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |panel| {
                let panel_w = panel.available_width().floor();
                // Keep all right cards strictly narrower than panel_w - (margin 20 + stroke 3 + slack)
                // so SidePanel never receives a growth feedback request!
                let right_card_w = (panel_w - 30.0).max(160.0);
                let sc_card_w = right_card_w;
                let map_card_w = right_card_w;

                // Matching studio header bar
                panel.horizontal(|h| {
                    h.vertical(|v| {
                        v.label(
                            egui::RichText::new("Guides & Widgets")
                                .strong()
                                .size(14.5)
                                .color(c32(248, 250, 252, 255)),
                        );
                        v.label(
                            egui::RichText::new(format!("Face: {}", face_label(state.active_face)))
                                .monospace()
                                .size(10.0)
                                .color(c32(56, 189, 248, 255)),
                        );
                    });
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.button("✕")
                            .on_hover_text("Collapse Right Widgets Panel")
                            .clicked()
                        {
                            ui.right_panel_open = false;
                        }
                        if ui.right_widget_order != RightWidgetKind::default_order()
                            && r.small_button("↺")
                                .on_hover_text("Reset widget order (Guide at top)")
                                .clicked()
                        {
                            ui.right_widget_order = RightWidgetKind::default_order();
                            ui.persist_settings(&platform.0.config_dir(), Some(&tree.root_path));
                        }
                    });
                });

                panel.add_space(6.0);
                // Compact widget visibility toggles (Guide first — matching default top widget!)
                panel.horizontal_wrapped(|t| {
                    if t.selectable_label(ui.show_legend, "■ Guide").clicked() {
                        ui.show_legend = !ui.show_legend;
                    }
                    if t.selectable_label(ui.show_controls_widget, "⚙ Controls").clicked() {
                        ui.show_controls_widget = !ui.show_controls_widget;
                    }
                    if t.selectable_label(
                        ui.show_notifications,
                        format!("■ Alerts ({})", ui.notifications.len()),
                    )
                    .clicked()
                    {
                        ui.show_notifications = !ui.show_notifications;
                    }
                    if t.selectable_label(ui.minimap_pinned, "⌖ Map").clicked() {
                        ui.minimap_pinned = !ui.minimap_pinned;
                        if ui.minimap_pinned {
                            ui.minimap_dock = MinimapDock::Right;
                        }
                    }
                });
                panel.separator();

                let panel_left_x = panel.min_rect().left();
                let visible_widgets: Vec<RightWidgetKind> = ui
                    .right_widget_order
                    .iter()
                    .copied()
                    .filter(|k| match k {
                        RightWidgetKind::Guide => ui.show_legend,
                        RightWidgetKind::Controls => ui.show_controls_widget,
                        RightWidgetKind::Notifications => ui.show_notifications,
                        RightWidgetKind::Minimap => minimap_inline_right,
                    })
                    .collect();

                let mut move_req: Option<(RightWidgetKind, isize)> = None;
                let mut widget_rects: Vec<(RightWidgetKind, egui::Rect)> = Vec::new();
                let mut order_changed = false;

                egui::ScrollArea::vertical()
                    .id_salt("right_widgets_scroll")
                    .auto_shrink([false, false])
                    .show(panel, |sc| {
                        sc.set_max_width(panel_w - 10.0);

                        for (vis_idx, &kind) in visible_widgets.iter().enumerate() {
                            let can_up = vis_idx > 0;
                            let can_down = vis_idx + 1 < visible_widgets.len();
                            let is_dragged = ui.dragging_right_widget == Some(kind);

                            let border_col = if is_dragged {
                                c32(127, 227, 181, 240)
                            } else {
                                match kind {
                                    RightWidgetKind::Guide => c32(56, 189, 248, 120),
                                    RightWidgetKind::Controls => c32(127, 227, 181, 120),
                                    RightWidgetKind::Notifications => c32(251, 191, 36, 120),
                                    RightWidgetKind::Minimap => {
                                        if state.is_panning {
                                            c32(56, 189, 248, 225)
                                        } else {
                                            c32(56, 189, 248, 115)
                                        }
                                    }
                                }
                            };
                            let fill_col = match kind {
                                RightWidgetKind::Minimap => c32(15, 23, 42, 222),
                                _ => c32(10, 16, 27, 224),
                            };

                            let frame_resp = egui::Frame::NONE
                                .fill(fill_col)
                                .stroke(egui::Stroke::new(if is_dragged { 1.6_f32 } else { 1.0_f32 }, border_col))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(10))
                                .show(sc, |card| {
                                    card.set_width(sc_card_w);
                                    card.set_max_width(sc_card_w);

                                    match kind {
                                        RightWidgetKind::Guide => {
                                            card.horizontal(|h| {
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new("⋮⋮ ■ 6-SIDED VOXEL GUIDE")
                                                                .monospace()
                                                                .size(10.0)
                                                                .strong()
                                                                .color(c32(56, 189, 248, 255)),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag vertically to reorder widget");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Hide Guide (L)")
                                                            .clicked()
                                                        {
                                                            ui.show_legend = false;
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            let rows: [(FaceKind, [u8; 3], &str, &str); 6] = [
                                                (FaceKind::Front, [0x38, 0xbd, 0xf8], "Front", "File categories (click spin)"),
                                                (FaceKind::Back, [0xf5, 0x9e, 0x0b], "Back", "Folder ops, props & specs"),
                                                (FaceKind::Left, [0xa3, 0xe6, 0x35], "Left ←", "Create & paste folders/files"),
                                                (FaceKind::Right, [0xe2, 0xe8, 0xf0], "Right →", "Open, edit & preview files"),
                                                (FaceKind::Top, [0x34, 0xd3, 0x99], "Top ↑", "Deep subtree hierarchy"),
                                                (FaceKind::Bottom, [0xc0, 0x84, 0xfc], "Bottom ↓", "Parent, anchor & storage"),
                                            ];
                                            for (fk, rgb, key, desc) in rows {
                                                let is_active = state.active_face == fk;
                                                card.horizontal_wrapped(|r| {
                                                    r.label(
                                                        egui::RichText::new("●")
                                                            .color(rgb32(rgb))
                                                            .size(9.5),
                                                    );
                                                    let lbl = egui::RichText::new(key)
                                                        .strong()
                                                        .size(11.0)
                                                        .color(if is_active {
                                                            c32(248, 250, 252, 255)
                                                        } else {
                                                            rgb32(rgb)
                                                        });
                                                    if r.selectable_label(is_active, lbl)
                                                        .on_hover_text("Click to snap voxel to this face")
                                                        .clicked()
                                                    {
                                                        state.snap_to_face(fk, 0.28);
                                                    }
                                                    r.label(
                                                        egui::RichText::new(desc)
                                                            .size(10.5)
                                                            .color(c32(148, 163, 184, 255)),
                                                    );
                                                });
                                            }
                                            card.add_space(4.0);
                                            card.separator();
                                            card.label(
                                                egui::RichText::new("LIVE GLOW & AGENT COLORS")
                                                    .monospace()
                                                    .strong()
                                                    .size(9.2)
                                                    .color(c32(127, 227, 181, 255)),
                                            );
                                            card.horizontal_wrapped(|r| {
                                                r.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                                                for (col, lbl) in [
                                                    (ActivityKind::Created.rgb(), "Create"),
                                                    (ActivityKind::Modified.rgb(), "Write"),
                                                    (ActivityKind::Read.rgb(), "Read"),
                                                    (ActivityKind::Removed.rgb(), "Delete"),
                                                    (ActivityKind::Permission.rgb(), "Perm"),
                                                    ([0xef, 0x44, 0x44], "Alert"),
                                                ] {
                                                    r.label(
                                                        egui::RichText::new(format!("■ {lbl}"))
                                                            .monospace()
                                                            .size(9.2)
                                                            .color(rgb32(col)),
                                                    );
                                                }
                                            });
                                            if !ui.registered_agents.is_empty() {
                                                card.horizontal_wrapped(|r| {
                                                    r.spacing_mut().item_spacing = egui::vec2(7.0, 2.0);
                                                    for ag in ui.registered_agents.iter().take(6) {
                                                        let (argb, cs, _) =
                                                            crate::scene::agent_identity_color_and_callsign(
                                                                &ag.name,
                                                            );
                                                        r.label(
                                                            egui::RichText::new(format!(
                                                                "■ [{cs}] {}",
                                                                truncate_str(&ag.name, 14)
                                                            ))
                                                            .monospace()
                                                            .strong()
                                                            .size(9.3)
                                                            .color(rgb32(argb)),
                                                        );
                                                    }
                                                });
                                            }
                                        }
                                        RightWidgetKind::Controls => {
                                            card.horizontal(|h| {
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new("⋮⋮ ⚙ LIVE CONTROLS")
                                                                .monospace()
                                                                .size(10.0)
                                                                .strong()
                                                                .color(c32(127, 227, 181, 255)),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag vertically to reorder widget");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Hide Live Controls Widget")
                                                            .clicked()
                                                        {
                                                            ui.show_controls_widget = false;
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            if card
                                                .checkbox(&mut state.follow_ai_camera, "⌖ Follow AI Camera")
                                                .changed()
                                            {
                                                ui.persist_live_toggles(
                                                    &platform.0.config_dir(),
                                                    state.follow_ai_camera,
                                                    state.auto_turn_face,
                                                );
                                            }
                                            if card
                                                .checkbox(
                                                    &mut state.auto_turn_face,
                                                    "↻ Auto-Turn Voxel Face",
                                                )
                                                .changed()
                                            {
                                                ui.persist_live_toggles(
                                                    &platform.0.config_dir(),
                                                    state.follow_ai_camera,
                                                    state.auto_turn_face,
                                                );
                                            }
                                            card.checkbox(
                                                &mut ui.show_telemetry_terminal,
                                                "■ Live Telemetry Console",
                                            );
                                            card.separator();
                                            if card
                                                .checkbox(&mut state.include_symlinks, "↪ Symlinks & Links")
                                                .changed()
                                            {
                                                state.is_scanning = true;
                                                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                                    include_system: state.include_system,
                                                    include_symlinks: state.include_symlinks,
                                                });
                                            }
                                            if card
                                                .checkbox(&mut state.include_system, "System Folders (.git…)")
                                                .changed()
                                            {
                                                state.is_scanning = true;
                                                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                                    include_system: state.include_system,
                                                    include_symlinks: state.include_symlinks,
                                                });
                                            }
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("Front:")
                                                        .monospace()
                                                        .size(9.8)
                                                        .color(c32(148, 163, 184, 255)),
                                                );
                                                if h.selectable_label(!state.direct_only, "Subtree")
                                                    .clicked()
                                                    && state.direct_only
                                                {
                                                    state.direct_only = false;
                                                    tex_cache.clear(&mut images);
                                                    state.needs_rebuild = true;
                                                }
                                                if h.selectable_label(state.direct_only, "Direct")
                                                    .clicked()
                                                    && !state.direct_only
                                                {
                                                    state.direct_only = true;
                                                    tex_cache.clear(&mut images);
                                                    state.needs_rebuild = true;
                                                }
                                            });
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                let unack = state.watchdog.unacknowledged_count();
                                                let wd_lbl = if unack > 0 {
                                                    format!("⚠ Watchdog ({unack})")
                                                } else {
                                                    "⚙ Watchdog".to_string()
                                                };
                                                let wd_btn = egui::Button::new(
                                                    egui::RichText::new(wd_lbl)
                                                        .size(10.0)
                                                        .color(if unack > 0 {
                                                            c32(254, 226, 226, 255)
                                                        } else {
                                                            c32(226, 232, 240, 255)
                                                        }),
                                                )
                                                .fill(if unack > 0 {
                                                    c32(185, 28, 28, 175)
                                                } else {
                                                    c32(15, 23, 42, 195)
                                                });
                                                if h.add(wd_btn).clicked() {
                                                    ui.show_watchdog_manager = true;
                                                }
                                                let cache_lbl = if ui.cache_enabled {
                                                    "⚙ Cache [ON]"
                                                } else {
                                                    "⚙ Cache [OFF]"
                                                };
                                                if h.small_button(cache_lbl).clicked() {
                                                    let cfg_dir = platform.0.config_dir();
                                                    ui.cache_dir_input = ui
                                                        .effective_cache_dir(&cfg_dir)
                                                        .to_string_lossy()
                                                        .to_string();
                                                    ui.refresh_cache_entries(&cfg_dir);
                                                    ui.cache_confirm_clear_all = false;
                                                    ui.show_cache_manager = true;
                                                }
                                            });
                                        }
                                        RightWidgetKind::Notifications => {
                                            card.horizontal(|h| {
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new(format!(
                                                                "⋮⋮ ■ ALERTS ({})",
                                                                ui.notifications.len()
                                                            ))
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(251, 191, 36, 255)),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag vertically to reorder widget");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Hide notifications")
                                                            .clicked()
                                                        {
                                                            ui.show_notifications = false;
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                        if !ui.notifications.is_empty()
                                                            && r.small_button("Clr")
                                                                .on_hover_text("Clear notifications")
                                                                .clicked()
                                                        {
                                                            ui.notifications.clear();
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            if ui.notifications.is_empty() {
                                                card.label(
                                                    egui::RichText::new("No recent activity.")
                                                        .size(10.5)
                                                        .color(c32(100, 116, 139, 255)),
                                                );
                                            } else {
                                                for item in ui.notifications.iter().take(10) {
                                                    card.horizontal_wrapped(|r| {
                                                        r.label(
                                                            egui::RichText::new(&item.time_str)
                                                                .monospace()
                                                                .size(9.5)
                                                                .color(c32(100, 116, 139, 255)),
                                                        );
                                                        r.label(
                                                            egui::RichText::new(&item.message)
                                                                .size(10.5)
                                                                .color(if item.is_err {
                                                                    c32(248, 113, 113, 255)
                                                                } else {
                                                                    c32(226, 232, 240, 255)
                                                                }),
                                                        );
                                                    });
                                                }
                                            }
                                        }
                                        RightWidgetKind::Minimap => {
                                            card.horizontal(|h| {
                                                let status_dot = if state.is_panning {
                                                    egui::RichText::new("⋮⋮ ● PANNING")
                                                        .color(c32(56, 189, 248, 255))
                                                } else {
                                                    egui::RichText::new("⋮⋮ ⌖ PAN MAP")
                                                        .color(c32(56, 189, 248, 255))
                                                };
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            status_dot.monospace().strong().size(10.0),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag up/down to reorder, or drag left outside panel to float/undock");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "X{:+.0} Y{:+.0}",
                                                        state.camera_pan.x, state.camera_pan.y
                                                    ))
                                                    .monospace()
                                                    .size(9.2)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Unpin Pan Minimap (M)")
                                                            .clicked()
                                                        {
                                                            ui.minimap_pinned = false;
                                                        }
                                                        if r.small_button("⬈")
                                                            .on_hover_text("Float / undock Pan Minimap")
                                                            .clicked()
                                                        {
                                                            ui.minimap_dock = MinimapDock::Floating;
                                                            if ui.minimap_pos.is_none() {
                                                                ui.minimap_pos = Some(egui::pos2(
                                                                    (panel_left_x - map_card_w - 24.0).max(24.0),
                                                                    120.0,
                                                                ));
                                                            }
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            render_minimap_canvas_and_footer(
                                                card,
                                                &mut state,
                                                active_node.name.as_str(),
                                                tree.root_id,
                                                map_card_w,
                                                178.0,
                                            );
                                        }
                                    }
                                });

                            widget_rects.push((kind, frame_resp.response.rect));
                            sc.add_space(8.0);
                        }
                    });

                // Apply explicit ↑ / ↓ widget reorder button clicks (skipping hidden widgets)
                if let Some((kind, dir)) = move_req {
                    if let Some(vis_pos) = visible_widgets.iter().position(|&k| k == kind) {
                        let target_vis = if dir < 0 {
                            vis_pos.checked_sub(1)
                        } else if vis_pos + 1 < visible_widgets.len() {
                            Some(vis_pos + 1)
                        } else {
                            None
                        };
                        if let Some(t_vis) = target_vis {
                            let other = visible_widgets[t_vis];
                            if let (Some(a), Some(b)) = (
                                ui.right_widget_order.iter().position(|&k| k == kind),
                                ui.right_widget_order.iter().position(|&k| k == other),
                            ) {
                                ui.right_widget_order.swap(a, b);
                                order_changed = true;
                            }
                        }
                    }
                }

                // Live tactile vertical drag-and-drop reordering (plus horizontal undock for Minimap)
                if let Some(dragged) = ui.dragging_right_widget {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(ptr) = ctx.pointer_interact_pos() {
                        if dragged == RightWidgetKind::Minimap && ptr.x < panel_left_x - 18.0 {
                            ui.minimap_dock = MinimapDock::Floating;
                            ui.minimap_dragging = true;
                            ui.minimap_pos = Some(egui::pos2(ptr.x - map_card_w * 0.5, ptr.y - 12.0));
                            ui.dragging_right_widget = None;
                        } else if let Some(drag_pos) =
                            ui.right_widget_order.iter().position(|&k| k == dragged)
                        {
                            for &(other_kind, rect) in &widget_rects {
                                if other_kind == dragged {
                                    continue;
                                }
                                if let Some(other_pos) =
                                    ui.right_widget_order.iter().position(|&k| k == other_kind)
                                {
                                    let mid_y = rect.center().y;
                                    let crossed_up = drag_pos > other_pos && ptr.y < mid_y;
                                    let crossed_down = drag_pos < other_pos && ptr.y > mid_y;
                                    if crossed_up || crossed_down {
                                        let item = ui.right_widget_order.remove(drag_pos);
                                        ui.right_widget_order.insert(other_pos, item);
                                        order_changed = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if !ctx.input(|i| i.pointer.any_down()) {
                        ui.dragging_right_widget = None;
                        order_changed = true;
                    }
                }

                if order_changed {
                    ui.persist_settings(&platform.0.config_dir(), Some(&tree.root_path));
                }
            });
        if let Some(pos) = ctx.pointer_hover_pos() {
            if right_resp.response.rect.contains(pos) {
                pointer_in_right_drawer = true;
            }
        }
    } else {
        // Sleek compact re-open pill when the Right Widgets Panel is collapsed
        egui::Area::new(egui::Id::new("reopen_right_widgets_pill"))
            .anchor(egui::Align2::RIGHT_TOP, [-12.0, 82.0])
            .show(ctx, |area| {
                if area
                    .add(
                        egui::Button::new("◨ Widgets")
                            .fill(c32(9, 14, 24, 228))
                            .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 140))),
                    )
                    .on_hover_text("Open Right Guides, Notifications & Minimap Panel")
                    .clicked()
                {
                    ui.right_panel_open = true;
                }
            });
    }

    /* ---------------- 3. COLLAPSIBLE LEFT OPERATIONS PANEL (Files & Edit, Create, Tree & Anchor, RustyFiles) ---------------- */
    let mut trigger_rescan = false;
    let mut pointer_in_left_drawer = false;
    if ui.drawer_open {
        let side_resp = egui::SidePanel::left("operations_drawer")
            .resizable(true)
            .default_width(390.0)
            .min_width(320.0)
            .max_width(580.0)
            .frame(
                egui::Frame::NONE
                    .fill(c32(9, 14, 24, 236))
                    .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 56)))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |panel| {
                // Header
                panel.horizontal(|h| {
                    h.vertical(|v| {
                        v.label(
                            egui::RichText::new(&active_node.name)
                                .strong()
                                .size(15.5)
                                .color(c32(248, 250, 252, 255)),
                        );
                        v.label(
                            egui::RichText::new(truncate_str(
                                &active_node.full_path.to_string_lossy(),
                                44,
                            ))
                            .monospace()
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.button("✕").on_hover_text("Close operations panel (I)").clicked() {
                            ui.drawer_open = false;
                        }
                        if ui.rustyfiles_exe.is_some() {
                            if r.button("⚡")
                                .on_hover_text("Open folder in RustyFiles (Ctrl+E)")
                                .clicked()
                            {
                                if let Err(err) =
                                    platform.0.open_in_rustyfiles(&active_node.full_path)
                                {
                                    state.status_toast = Some((err, now, true));
                                }
                            }
                        }
                        if r.button("📂")
                            .on_hover_text("Open folder in system file manager")
                            .clicked()
                        {
                            platform.0.open_in_file_manager(&active_node.full_path);
                        }
                        if r.button("⚙")
                            .on_hover_text("File Type Rules & Unknown Extensions")
                            .clicked()
                        {
                            ui.show_file_rules_modal = true;
                        }
                    });
                });

                panel.add_space(6.0);
                // Operations Tabs
                panel.horizontal_wrapped(|tabs| {
                    if tabs
                        .selectable_label(
                            ui.drawer_tab == DrawerTab::Files,
                            format!("■ Files ({})", format_number(ui.direct_files.len() as u64)),
                        )
                        .on_hover_text("Right Face: Open, Edit, Preview, Model Inspect & Manage Files")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Files;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Create, "+ Create")
                        .on_hover_text("Left Face: Create Folders/Files & Workspace/Vault/Env Scaffolder")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Create;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Specs, "⚙ Folder & Tree")
                        .on_hover_text("Back/Top/Bottom Faces: Git, Rename, Delete, Properties, Copy/Cut & Subtree")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Specs;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::AiHub, "⚡ AI & MCP")
                        .on_hover_text("Self-Service AI Agent Onboarding Bridge, Live 3D Pipe Activity & MCP Mounts (WinFsp / FUSE)")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::AiHub;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Markdown, "■ Markdown")
                        .on_hover_text("AI Markdown Scanner, Viewer & Editor (AGENTS.md, CLAUDE.md, SKILL.md, Prompts & Docs)")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Markdown;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Vault, "■ Secrets Vault")
                        .on_hover_text("Encrypted Secrets Vault for Git, .env, AI API Keys, MCP Tokens & .gitignore Leak Guard")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Vault;
                    }
                    if ui.rustyfiles_exe.is_some() {
                        if tabs
                            .selectable_label(ui.drawer_tab == DrawerTab::RustyFiles, "⚡ RustyFiles")
                            .on_hover_text("Two-Way Sync, Accent Theme Sync, Ecosystem Tools, DirectLook, Ferry & Dock Pin")
                            .clicked()
                        {
                            ui.drawer_tab = DrawerTab::RustyFiles;
                            ui.rf_recent_cache = platform.0.rustyfiles_recent_folders(16);
                            ui.rf_dialog_folders = platform.0.rustyfiles_dialog_folders();
                            ui.rf_ferry_peers = platform.0.rustyfiles_ferry_peers();
                            ui.rf_accent_rgb = platform.0.rustyfiles_accent_color();
                            ui.rustyfiles_addon_installed =
                                platform.0.is_installed_as_rustyfiles_addon();
                        }
                    }
                });
                panel.separator();

                match ui.drawer_tab {
                    DrawerTab::Files => {
                        let has_rf = ui.rustyfiles_exe.is_some();
                        let has_dl = ui.directlook_exe.is_some();
                        let full_panel_w = panel.available_width();

                        // [ZIP] Compressed Folder Banner & Archive Options (when focused on an archive voxel!)
                        if active_node.is_archive {
                            let arch_path = active_node.full_path.clone();
                            let parent_dir = arch_path.parent().map(|p| p.to_path_buf());
                            let stem = arch_path
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "extracted".to_string());
                            egui::Frame::NONE
                                .fill(c32(10, 16, 27, 238))
                                .stroke(egui::Stroke::new(1.2_f32, c32(245, 158, 11, 190)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(9))
                                .show(panel, |ac| {
                                    ac.set_width((full_panel_w - 20.0).max(180.0));
                                    ac.label(
                                        egui::RichText::new(format!(
                                            "[ZIP] COMPRESSED FOLDER [{}] · {} zip / {} unpacked",
                                            active_node.archive_format,
                                            format_bytes(active_node.archive_compressed_bytes),
                                            if active_node.archive_uncompressed_bytes > 0 {
                                                format_bytes(active_node.archive_uncompressed_bytes)
                                            } else {
                                                "—".to_string()
                                            }
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(c32(251, 191, 36, 255)),
                                    );
                                    ac.add_space(5.0);
                                    ac.horizontal_wrapped(|btns| {
                                        if has_rf
                                            && btns
                                                .button("⚡ Browse & Edit in RustyFiles")
                                                .on_hover_text("Open this archive directly as a live editable folder in RustyFiles")
                                                .clicked()
                                        {
                                            if let Err(err) = platform.0.open_in_rustyfiles(&arch_path) {
                                                state.status_toast = Some((err, now, true));
                                            }
                                        }
                                        if let Some(ref pdir) = parent_dir {
                                            if btns
                                                .button(format!("📂 Extract → {}/", truncate_str(&stem, 14)))
                                                .on_hover_text("Extract contents into a new subfolder right beside this archive")
                                                .clicked()
                                            {
                                                let dest = pdir.join(&stem);
                                                platform.0.extract_archive(
                                                    &arch_path,
                                                    &dest,
                                                    ui.async_msg_tx.clone(),
                                                );
                                                state.status_toast = Some((
                                                    format!("Extracting '{}' → {}/…", active_node.name, stem),
                                                    now,
                                                    false,
                                                ));
                                            }
                                            if btns
                                                .button("📂 Extract Here")
                                                .on_hover_text("Extract directly into the parent folder")
                                                .clicked()
                                            {
                                                platform.0.extract_archive(
                                                    &arch_path,
                                                    pdir,
                                                    ui.async_msg_tx.clone(),
                                                );
                                                state.status_toast = Some((
                                                    format!("Extracting '{}' into parent…", active_node.name),
                                                    now,
                                                    false,
                                                ));
                                            }
                                        }
                                        if has_rf && btns.button("↻ Convert…").clicked() {
                                            ui.convert_target_file = Some(arch_path.clone());
                                            ui.convert_format_input = if active_node.archive_format == "ZIP" {
                                                "7z".to_string()
                                            } else {
                                                "zip".to_string()
                                            };
                                        }
                                    });
                                });
                            panel.add_space(6.0);
                        }

                        // Built-in Inline Quick Editor (when editing a file!)
                        // Agent-Touched Files Strip (shows ONLY files AI agents are actively working on!)
                        if !ui.agent_touched_files.is_empty() {
                            let strip_w = (full_panel_w - 28.0).max(180.0);
                            egui::Frame::NONE
                                .fill(c32(9, 15, 27, 224))
                                .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 115)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(panel, |af| {
                                    af.set_width(strip_w);
                                    af.set_max_width(strip_w);
                                    af.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new(format!(
                                                "⚡ AGENT FILES ({})",
                                                ui.agent_touched_files.len()
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(9.4)
                                            .color(c32(192, 132, 252, 255)),
                                        );
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("⤢ IDE")
                                                    .on_hover_text("Open Full Live IDE Editor Window")
                                                    .clicked()
                                                {
                                                    if ui.editing_file_path.is_none() {
                                                        if let Some(first) = ui.agent_touched_files.first() {
                                                            if let Ok(txt) = fs::read_to_string(&first.path) {
                                                                ui.editing_file_path = Some(first.path.clone());
                                                                ui.editing_prev_content = txt.clone();
                                                                ui.editing_file_content = txt;
                                                                ui.editing_file_dirty = false;
                                                            }
                                                        }
                                                    }
                                                    ui.show_ide_editor = true;
                                                }
                                                r.checkbox(&mut ui.editor_follow_agent, "Live")
                                                    .on_hover_text("Auto-load & live-update files as AI agents touch them");
                                            },
                                        );
                                    });
                                    af.add_space(2.0);
                                    let mut open_agent_file: Option<AgentTouchedFile> = None;
                                    af.horizontal_wrapped(|r| {
                                        r.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                        for item in ui.agent_touched_files.iter().take(6) {
                                            let active_sel = ui
                                                .editing_file_path
                                                .as_ref()
                                                .map_or(false, |p| {
                                                    normalize_path_cmp(p) == normalize_path_cmp(&item.path)
                                                });
                                            let lbl = egui::RichText::new(format!(
                                                "● [{}] {}",
                                                item.callsign,
                                                truncate_str(&item.file_name, 14)
                                            ))
                                            .monospace()
                                            .size(9.4)
                                            .color(if active_sel {
                                                c32(255, 255, 255, 255)
                                            } else {
                                                rgb32(item.rgb)
                                            });
                                            if r.selectable_label(active_sel, lbl)
                                                .on_hover_text(format!(
                                                    "[{}] {} · {} ({})",
                                                    item.callsign,
                                                    item.action_label,
                                                    item.path.display(),
                                                    item.time_str
                                                ))
                                                .clicked()
                                            {
                                                open_agent_file = Some(item.clone());
                                            }
                                        }
                                    });
                                    if let Some(af_item) = open_agent_file {
                                        if let Ok(txt) = fs::read_to_string(&af_item.path) {
                                            ui.editing_file_path = Some(af_item.path.clone());
                                            ui.editing_prev_content = txt.clone();
                                            ui.editing_file_content = txt;
                                            ui.editing_file_dirty = false;
                                            ui.editing_live_diff.clear();
                                            ui.editing_diff_stats = (0, 0);
                                            ui.editing_external_changed = None;
                                            ui.editing_last_agent_badge = Some((
                                                format!("[{}] {}", af_item.callsign, af_item.action_label),
                                                af_item.rgb,
                                                af_item.time_str,
                                                now,
                                            ));
                                        }
                                    }
                                });
                            panel.add_space(6.0);
                        }

                        // Inline live code editor (when docked in Left Panel — click ⤢ IDE to expand to full IDE window!)
                        if !ui.show_ide_editor {
                        if let Some(edit_path) = ui.editing_file_path.clone() {
                            let fname = edit_path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| edit_path.to_string_lossy().to_string());
                            let ed_w = (full_panel_w - 28.0).max(180.0);
                            let live_flash = ui
                                .editing_last_agent_badge
                                .as_ref()
                                .map_or(false, |(_, _, _, ts)| (now - *ts) < 4.0);
                            let ed_stroke_col = if live_flash {
                                ui.editing_last_agent_badge
                                    .as_ref()
                                    .map(|(_, rgb, _, _)| c32(rgb[0], rgb[1], rgb[2], 235))
                                    .unwrap_or_else(|| c32(127, 227, 181, 220))
                            } else {
                                c32(129, 140, 248, 175)
                            };
                            egui::Frame::NONE
                                .fill(c32(8, 13, 25, 235))
                                .stroke(egui::Stroke::new(1.2_f32, ed_stroke_col))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(8))
                                .show(panel, |ed| {
                                    ed.set_width(ed_w);
                                    ed.set_max_width(ed_w);
                                    ed.horizontal(|h| {
                                        let dirty = if ui.editing_file_dirty { " *" } else { "" };
                                        let short_fn = truncate_str(&fname, 15);
                                        h.label(
                                            egui::RichText::new(format!("■ {short_fn}{dirty}"))
                                                .monospace()
                                                .strong()
                                                .size(10.4)
                                                .color(c32(165, 180, 252, 255)),
                                        )
                                        .on_hover_text(edit_path.display().to_string());
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("✕").on_hover_text("Close editor").clicked() {
                                                    ui.editing_file_path = None;
                                                    ui.editing_file_content.clear();
                                                    ui.editing_file_dirty = false;
                                                    ui.editing_external_changed = None;
                                                }
                                                if r.small_button("⤢ IDE")
                                                    .on_hover_text("Expand into large IDE-style live editor window")
                                                    .clicked()
                                                {
                                                    ui.show_ide_editor = true;
                                                }
                                                if r.small_button("↗ Ext")
                                                    .on_hover_text("Open in external editor")
                                                    .clicked()
                                                {
                                                    if let Err(err) =
                                                        platform.0.open_file_in_editor(&edit_path)
                                                    {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                                if r.small_button("Save").clicked() {
                                                    match fs::write(&edit_path, &ui.editing_file_content) {
                                                        Ok(_) => {
                                                            ui.editing_file_dirty = false;
                                                            ui.editing_prev_content =
                                                                ui.editing_file_content.clone();
                                                            ui.editing_external_changed = None;
                                                            state.status_toast = Some((
                                                                format!("Saved {fname}"),
                                                                now,
                                                                false,
                                                            ));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((
                                                                format!("Save failed: {e}"),
                                                                now,
                                                                true,
                                                            ));
                                                        }
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    // Live status & [Code | Diff] bar
                                    ed.horizontal_wrapped(|bar| {
                                        if bar
                                            .selectable_label(ui.editor_view_mode == 0, "Code")
                                            .clicked()
                                        {
                                            ui.editor_view_mode = 0;
                                        }
                                        let diff_lbl = if ui.editing_diff_stats.0 > 0
                                            || ui.editing_diff_stats.1 > 0
                                        {
                                            format!(
                                                "Diff (+{} -{})",
                                                ui.editing_diff_stats.0, ui.editing_diff_stats.1
                                            )
                                        } else {
                                            "Diff".to_string()
                                        };
                                        if bar
                                            .selectable_label(ui.editor_view_mode == 1, diff_lbl)
                                            .clicked()
                                        {
                                            ui.editor_view_mode = 1;
                                        }
                                        if let Some((ref badge, rgb, ref tstr, _)) =
                                            ui.editing_last_agent_badge
                                        {
                                            bar.label(
                                                egui::RichText::new(format!("● {badge} {tstr}"))
                                                    .monospace()
                                                    .size(9.0)
                                                    .color(rgb32(rgb)),
                                            );
                                        }
                                    });
                                    if let Some((ref who, rgb)) = ui.editing_external_changed.clone() {
                                        ed.horizontal_wrapped(|warn| {
                                            warn.label(
                                                egui::RichText::new(format!("⚠ Updated by {who}"))
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(rgb32(rgb)),
                                            );
                                            if warn.small_button("↻ Reload").clicked() {
                                                if let Ok(fresh) = fs::read_to_string(&edit_path) {
                                                    let (a, r, dl) = compute_live_diff(
                                                        &ui.editing_file_content,
                                                        &fresh,
                                                    );
                                                    ui.editing_prev_content =
                                                        std::mem::replace(&mut ui.editing_file_content, fresh);
                                                    ui.editing_diff_stats = (a, r);
                                                    ui.editing_live_diff = dl;
                                                    ui.editing_file_dirty = false;
                                                    ui.editing_external_changed = None;
                                                }
                                            }
                                        });
                                    }
                                    ed.add_space(3.0);
                                    if ui.editor_view_mode == 1 {
                                        egui::ScrollArea::both()
                                            .id_salt("inline_file_diff_scroll")
                                            .max_width(ed_w - 4.0)
                                            .max_height(190.0)
                                            .auto_shrink([false, false])
                                            .show(ed, |sc| {
                                                render_live_diff_lines(sc, &ui.editing_live_diff);
                                            });
                                    } else {
                                        egui::ScrollArea::both()
                                            .id_salt("inline_file_editor_scroll")
                                            .max_width(ed_w - 4.0)
                                            .max_height(190.0)
                                            .auto_shrink([false, false])
                                            .show(ed, |sc| {
                                                let resp = sc.add(
                                                    egui::TextEdit::multiline(
                                                        &mut ui.editing_file_content,
                                                    )
                                                    .code_editor()
                                                    .desired_width((ed_w - 18.0).max(140.0))
                                                    .desired_rows(10),
                                                );
                                                if resp.changed() {
                                                    ui.editing_file_dirty = true;
                                                }
                                            });
                                    }
                                });
                            panel.add_space(6.0);
                        }
                        }

                        // Inline RustyFiles Convert bar (when triggered on a file)
                        if let Some(conv_path) = ui.convert_target_file.clone() {
                            let cname = conv_path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            egui::Frame::NONE
                                .fill(c32(15, 23, 42, 235))
                                .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 180)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(8))
                                .show(panel, |cb| {
                                    cb.set_width((full_panel_w - 18.0).max(180.0));
                                    cb.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new(format!("↻ Convert {cname} →"))
                                                .strong()
                                                .size(11.0)
                                                .color(c32(251, 191, 36, 255)),
                                        );
                                        h.add(
                                            egui::TextEdit::singleline(&mut ui.convert_format_input)
                                                .desired_width(64.0)
                                                .hint_text("png / pdf"),
                                        );
                                        if h.small_button("Run").clicked() {
                                            let fmt = ui.convert_format_input.trim().to_string();
                                            if !fmt.is_empty() {
                                                platform.0.convert_with_rustyfiles(
                                                    &[conv_path.clone()],
                                                    &fmt,
                                                    ui.async_msg_tx.clone(),
                                                );
                                                state.status_toast = Some((
                                                    format!("Converting {cname} → .{fmt} via RustyFiles…"),
                                                    now,
                                                    false,
                                                ));
                                                ui.convert_target_file = None;
                                            }
                                        }
                                        if h.small_button("✕").clicked() {
                                            ui.convert_target_file = None;
                                        }
                                    });
                                    cb.horizontal_wrapped(|p| {
                                        for quick in ["png", "jpg", "webp", "pdf", "mp3", "mp4", "zip", "json", "csv"] {
                                            if p.small_button(format!(".{quick}")).clicked() {
                                                ui.convert_format_input = quick.to_string();
                                            }
                                        }
                                    });
                                });
                            panel.add_space(5.0);
                        }

                        // Multi-select batch action bar (DirectLook Preview / 2-File Compare / Batch Convert)
                        if !ui.selected_files.is_empty() {
                            let sel_paths: Vec<PathBuf> = ui
                                .selected_files
                                .iter()
                                .map(|n| active_node.full_path.join(n))
                                .collect();
                            egui::Frame::NONE
                                .fill(c32(11, 20, 32, 215))
                                .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 160)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(panel, |bar| {
                                    bar.set_width((full_panel_w - 18.0).max(180.0));
                                    bar.horizontal_wrapped(|h| {
                                        h.label(
                                            egui::RichText::new(format!(
                                                "{} selected",
                                                sel_paths.len()
                                            ))
                                            .strong()
                                            .size(11.0),
                                        );
                                        if has_dl {
                                            let dl_lbl = if sel_paths.len() == 2 {
                                                "▸ Compare in DirectLook"
                                            } else {
                                                "▸ DirectLook (Space)"
                                            };
                                            if h.small_button(dl_lbl).clicked() {
                                                if let Err(err) =
                                                    platform.0.preview_in_directlook(&sel_paths)
                                                {
                                                    state.status_toast = Some((err, now, true));
                                                }
                                            }
                                        }
                                        if has_rf && h.small_button("↻ Convert…").clicked() {
                                            if let Some(first) = sel_paths.first() {
                                                ui.convert_target_file = Some(first.clone());
                                            }
                                        }
                                        if h.small_button("Clear").clicked() {
                                            ui.selected_files.clear();
                                        }
                                    });
                                });
                            panel.add_space(5.0);
                        }

                        // Inline Delete Confirmation bar
                        if let Some(del_path) = ui.confirm_delete_file.clone() {
                            let dname = del_path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            egui::Frame::NONE
                                .fill(c32(69, 10, 10, 220))
                                .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 210)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(8))
                                .show(panel, |cf| {
                                    cf.set_width((full_panel_w - 18.0).max(180.0));
                                    cf.horizontal_wrapped(|h| {
                                        h.label(
                                            egui::RichText::new(format!("Delete '{dname}'?"))
                                                .strong()
                                                .color(c32(254, 202, 202, 255)),
                                        );
                                        if h.small_button("✕ Confirm Delete").clicked() {
                                            match fs::remove_file(&del_path) {
                                                Ok(_) => {
                                                    if ui.editing_file_path.as_ref() == Some(&del_path) {
                                                        ui.editing_file_path = None;
                                                    }
                                                    ui.selected_files.retain(|n| n != &dname);
                                                    state.status_toast = Some((
                                                        format!("Deleted {dname}"),
                                                        now,
                                                        false,
                                                    ));
                                                    trigger_rescan = true;
                                                }
                                                Err(e) => {
                                                    state.status_toast = Some((
                                                        format!("Delete failed: {e}"),
                                                        now,
                                                        true,
                                                    ));
                                                }
                                            }
                                            ui.confirm_delete_file = None;
                                        }
                                        if h.small_button("Cancel").clicked() {
                                            ui.confirm_delete_file = None;
                                        }
                                    });
                                });
                            panel.add_space(5.0);
                        }

                        let mut counts = [0u64; 10];
                        for f in &ui.direct_files {
                            counts[f.category.index()] += 1;
                        }
                        panel.horizontal_wrapped(|chips| {
                            if chips
                                .selectable_label(
                                    ui.selected_category.is_none(),
                                    format!("All ({})", ui.direct_files.len()),
                                )
                                .clicked()
                            {
                                ui.selected_category = None;
                            }
                            for cat in ALL_CATEGORIES {
                                let c = counts[cat.index()];
                                if c == 0 {
                                    continue;
                                }
                                let active = ui.selected_category == Some(cat);
                                let text = egui::RichText::new(format!("● {} ({c})", cat.short()))
                                    .size(11.0)
                                    .color(if active {
                                        c32(248, 250, 252, 255)
                                    } else {
                                        rgb32(cat.rgb())
                                    });
                                if chips.selectable_label(active, text).clicked() {
                                    ui.selected_category = Some(cat);
                                }
                            }
                        });

                        panel.add_space(4.0);
                        panel.horizontal(|ctl| {
                            let filter_w = (full_panel_w - 168.0).max(110.0);
                            ctl.add(
                                egui::TextEdit::singleline(&mut ui.file_filter)
                                    .desired_width(filter_w)
                                    .hint_text("Filter direct files…"),
                            );
                            egui::ComboBox::from_id_salt("file_sort_combo")
                                .selected_text(match ui.file_sort {
                                    FileSort::Name => "Name (A–Z)",
                                    FileSort::Size => "Largest",
                                    FileSort::Modified => "Recent",
                                })
                                .width(100.0)
                                .show_ui(ctl, |cb| {
                                    cb.selectable_value(&mut ui.file_sort, FileSort::Name, "Name (A–Z)");
                                    cb.selectable_value(&mut ui.file_sort, FileSort::Size, "Largest First");
                                    cb.selectable_value(
                                        &mut ui.file_sort,
                                        FileSort::Modified,
                                        "Recently Modified",
                                    );
                                });
                            if ctl
                                .small_button("+ File")
                                .on_hover_text("Switch to Create tab (Left Face)")
                                .clicked()
                            {
                                ui.drawer_tab = DrawerTab::Create;
                            }
                        });
                        panel.add_space(4.0);

                        let q = ui.file_filter.trim().to_ascii_lowercase();
                        let mut filtered: Vec<DirectFileEntry> = ui
                            .direct_files
                            .iter()
                            .filter(|f| {
                                ui.selected_category
                                    .map_or(true, |cat| f.category == cat)
                            })
                            .filter(|f| q.is_empty() || f.name.to_ascii_lowercase().contains(&q))
                            .cloned()
                            .collect();

                        match ui.file_sort {
                            FileSort::Name => filtered.sort_by(|a, b| nat_cmp(&a.name, &b.name)),
                            FileSort::Size => filtered.sort_by(|a, b| {
                                b.size.cmp(&a.size).then_with(|| nat_cmp(&a.name, &b.name))
                            }),
                            FileSort::Modified => {
                                filtered.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms))
                            }
                        }

                        egui::ScrollArea::vertical()
                            .id_salt("left_files_list_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let row_inner_w = (sc.available_width() - 20.0).max(180.0);
                                if filtered.is_empty() {
                                    sc.add_space(14.0);
                                    let msg = if ui.direct_files.is_empty()
                                        && !active_node.children.is_empty()
                                    {
                                        format!(
                                            "No direct files in {}.\n{} subfolders sit above along the green 90° pipe ({} total files).",
                                            active_node.name,
                                            active_node.children.len(),
                                            format_number(active_node.total_file_count)
                                        )
                                    } else {
                                        "No matching direct files in this folder.".to_string()
                                    };
                                    sc.label(egui::RichText::new(msg).color(c32(148, 163, 184, 255)));
                                } else {
                                    for f in filtered.into_iter().take(400) {
                                        let is_sel = ui.selected_files.iter().any(|s| s == &f.name);
                                        let is_hl = ui
                                            .highlight_file
                                            .as_deref()
                                            .map_or(false, |h| h == f.name);
                                        let full_file = active_node.full_path.join(&f.name);
                                        egui::Frame::NONE
                                            .fill(if is_sel || is_hl {
                                                c32(56, 189, 248, 45)
                                            } else {
                                                c32(15, 23, 42, 172)
                                            })
                                            .corner_radius(egui::CornerRadius::ZERO)
                                            .inner_margin(egui::Margin::symmetric(8, 5))
                                            .show(sc, |row_ui| {
                                                row_ui.set_width(row_inner_w);
                                                row_ui.horizontal(|r| {
                                                    let mut checked = is_sel;
                                                    if r.checkbox(&mut checked, "").changed() {
                                                        if checked {
                                                            ui.selected_files.push(f.name.clone());
                                                        } else {
                                                            ui.selected_files.retain(|s| s != &f.name);
                                                        }
                                                    }
                                                    r.label(
                                                        egui::RichText::new("●")
                                                            .color(rgb32(f.category.rgb()))
                                                            .size(9.5),
                                                    );
                                                    r.vertical(|v| {
                                                        let disp_name = if f.is_symlink {
                                                            format!("↪ {}", truncate_str(&f.name, 22))
                                                        } else {
                                                            truncate_str(&f.name, 24)
                                                        };
                                                        let name_col = if f.symlink_broken {
                                                            c32(248, 113, 113, 255)
                                                        } else if f.is_symlink {
                                                            c32(103, 232, 249, 255)
                                                        } else {
                                                            c32(241, 245, 249, 255)
                                                        };
                                                        let tip = if let Some(ref tgt) = f.symlink_target {
                                                            format!("{}\n{} → {}\nClick to open", f.name, f.symlink_kind, tgt)
                                                        } else {
                                                            format!("{}\nClick to open with default app", f.name)
                                                        };
                                                        if v.link(
                                                            egui::RichText::new(disp_name)
                                                                .size(12.0)
                                                                .color(name_col),
                                                        )
                                                        .on_hover_text(tip)
                                                        .clicked()
                                                        {
                                                            if let Err(err) =
                                                                platform.0.open_file_default(&full_file)
                                                            {
                                                                state.status_toast =
                                                                    Some((err, now, true));
                                                            }
                                                        }

                                                        let sub_text = format!(
                                                            "{} · {} · {}",
                                                            f.category.short(),
                                                            f.ext,
                                                            format_bytes(f.size)
                                                        );
                                                        v.label(
                                                            egui::RichText::new(sub_text)
                                                                .monospace()
                                                                .size(9.5)
                                                                .color(c32(100, 116, 139, 255)),
                                                        );

                                                        // Pure-Rust AI Model Header Inspector (.gguf / .safetensors / .onnx / .pt)
                                                        if matches!(
                                                            f.ext.as_str(),
                                                            ".gguf"
                                                                | ".safetensors"
                                                                | ".onnx"
                                                                | ".pt"
                                                                | ".pth"
                                                                | ".ckpt"
                                                        ) {
                                                            let info_opt = ui
                                                                .model_inspect_cache
                                                                .entry(full_file.clone())
                                                                .or_insert_with(|| {
                                                                    inspect_ai_model_file(&full_file)
                                                                })
                                                                .clone();
                                                            if let Some(mi) = info_opt {
                                                                v.label(
                                                                    egui::RichText::new(format!(
                                                                        "[{}] {}",
                                                                        mi.format, mi.summary
                                                                    ))
                                                                    .monospace()
                                                                    .size(9.5)
                                                                    .color(c32(125, 211, 252, 255)),
                                                                );
                                                            }
                                                        }
                                                    });

                                                    r.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |acts| {
                                                            acts.spacing_mut().item_spacing =
                                                                egui::vec2(3.0, 2.0);
                                                            if acts
                                                                .small_button("✕")
                                                                .on_hover_text("Delete file")
                                                                .clicked()
                                                            {
                                                                ui.confirm_delete_file =
                                                                    Some(full_file.clone());
                                                            }
                                                            // MCPFS (Linux) & mcpmount (Windows) tools/* 1-click runner
                                                            let is_mcp_mount = matches!(
                                                                active_node.mount_badge.as_deref(),
                                                                Some("MCPFS") | Some("MCPMOUNT")
                                                            );
                                                            let is_mcpfs_tool = platform
                                                                .0
                                                                .supports_virtual_folders()
                                                                && (is_mcp_mount
                                                                    || active_node
                                                                        .name
                                                                        .eq_ignore_ascii_case("tools"));
                                                            if is_mcpfs_tool
                                                                && acts
                                                                    .small_button("▶")
                                                                    .on_hover_text(
                                                                        "Run MCP tool (--help) in terminal",
                                                                    )
                                                                    .clicked()
                                                            {
                                                                let cmd = if cfg!(windows) {
                                                                    let esc = full_file
                                                                        .to_string_lossy()
                                                                        .replace('\'', "''");
                                                                    format!(
                                                                        "& '{esc}' --help\nWrite-Host ''\nWrite-Host 'Tool ready: {esc}' -ForegroundColor Cyan"
                                                                    )
                                                                } else {
                                                                    format!(
                                                                        "'{}' --help; echo ''; echo 'MCPFS tool path: {}'",
                                                                        full_file.display(),
                                                                        full_file.display()
                                                                    )
                                                                };
                                                                match platform
                                                                    .0
                                                                    .open_terminal_with_command(
                                                                        &active_node.full_path,
                                                                        &cmd,
                                                                    ) {
                                                                    Ok(_) => {
                                                                        state.record_activity(
                                                                            &active_node.full_path,
                                                                            ActivityKind::Agent,
                                                                            format!(
                                                                                "MCP tool {}",
                                                                                f.name
                                                                            ),
                                                                        );
                                                                        state.status_toast = Some((
                                                                            format!(
                                                                                "Opened MCP tool '{}' in terminal",
                                                                                f.name
                                                                            ),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                    }
                                                                    Err(err) => {
                                                                        state.status_toast =
                                                                            Some((err, now, true));
                                                                    }
                                                                }
                                                            }
                                                            if acts
                                                                .small_button("↗")
                                                                .on_hover_text(if has_rf {
                                                                    "Reveal in RustyFiles"
                                                                } else {
                                                                    "Reveal in system file manager"
                                                                })
                                                                .clicked()
                                                            {
                                                                if has_rf {
                                                                    if let Err(err) = platform
                                                                        .0
                                                                        .reveal_file_in_rustyfiles(
                                                                            &full_file,
                                                                        )
                                                                    {
                                                                        state.status_toast =
                                                                            Some((err, now, true));
                                                                    }
                                                                } else {
                                                                    platform
                                                                        .0
                                                                        .reveal_file_in_file_manager(
                                                                            &full_file,
                                                                        );
                                                                }
                                                            }
                                                            let is_rf_archive = has_rf
                                                                && matches!(
                                                                    f.ext.as_str(),
                                                                    ".zip"
                                                                        | ".7z"
                                                                        | ".rar"
                                                                        | ".tar"
                                                                        | ".iso"
                                                                );
                                                            if is_rf_archive
                                                                && acts
                                                                    .small_button("[ZIP]")
                                                                    .on_hover_text(
                                                                        "Browse archive as folder in RustyFiles",
                                                                    )
                                                                    .clicked()
                                                            {
                                                                if let Err(err) = platform
                                                                    .0
                                                                    .open_in_rustyfiles(&full_file)
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                            if has_rf
                                                                && acts
                                                                    .small_button("↻")
                                                                    .on_hover_text("Convert via RustyFiles CLI")
                                                                    .clicked()
                                                            {
                                                                ui.convert_target_file =
                                                                    Some(full_file.clone());
                                                            }
                                                            if has_dl
                                                                && acts
                                                                    .small_button("▸")
                                                                    .on_hover_text("Quick preview in DirectLook")
                                                                    .clicked()
                                                            {
                                                                if let Err(err) = platform
                                                                    .0
                                                                    .preview_in_directlook(&[
                                                                        full_file.clone(),
                                                                    ])
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                            if acts
                                                                .small_button("✏")
                                                                .on_hover_text("Edit inline (text/code) or external editor")
                                                                .clicked()
                                                            {
                                                                if f.size <= 512 * 1024 {
                                                                    if let Ok(text) =
                                                                        fs::read_to_string(&full_file)
                                                                    {
                                                                        ui.editing_file_path =
                                                                            Some(full_file.clone());
                                                                        ui.editing_file_content = text;
                                                                        ui.editing_file_dirty = false;
                                                                    } else if let Err(err) = platform
                                                                        .0
                                                                        .open_file_in_editor(&full_file)
                                                                    {
                                                                        state.status_toast =
                                                                            Some((err, now, true));
                                                                    }
                                                                } else if let Err(err) = platform
                                                                    .0
                                                                    .open_file_in_editor(&full_file)
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                        },
                                                    );
                                                });

                                                // Compact rename/duplicate micro-row when selected
                                                if is_sel {
                                                    row_ui.add_space(3.0);
                                                    row_ui.horizontal(|sub| {
                                                        if ui.renaming_file.as_deref()
                                                            == Some(f.name.as_str())
                                                        {
                                                            sub.add(
                                                                egui::TextEdit::singleline(
                                                                    &mut ui.rename_input,
                                                                )
                                                                .desired_width(180.0),
                                                            );
                                                            if sub.small_button("Apply").clicked() {
                                                                let nn = ui.rename_input.trim().to_string();
                                                                if !nn.is_empty() && nn != f.name {
                                                                    let dst = active_node.full_path.join(&nn);
                                                                    match fs::rename(&full_file, &dst) {
                                                                        Ok(_) => {
                                                                            state.status_toast = Some((
                                                                                format!("Renamed {} → {nn}", f.name),
                                                                                now,
                                                                                false,
                                                                            ));
                                                                            ui.renaming_file = None;
                                                                            ui.selected_files.retain(|s| s != &f.name);
                                                                            trigger_rescan = true;
                                                                        }
                                                                        Err(e) => {
                                                                            state.status_toast = Some((
                                                                                format!("Rename failed: {e}"),
                                                                                now,
                                                                                true,
                                                                            ));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if sub.small_button("✕").clicked() {
                                                                ui.renaming_file = None;
                                                            }
                                                        } else {
                                                            if sub.small_button("Rename").clicked() {
                                                                ui.renaming_file = Some(f.name.clone());
                                                                ui.rename_input = f.name.clone();
                                                            }
                                                            if sub.small_button("Duplicate").clicked() {
                                                                let stem = full_file
                                                                    .file_stem()
                                                                    .map(|s| s.to_string_lossy().to_string())
                                                                    .unwrap_or_else(|| f.name.clone());
                                                                let ext = full_file
                                                                    .extension()
                                                                    .map(|e| format!(".{}", e.to_string_lossy()))
                                                                    .unwrap_or_default();
                                                                let copy_name = format!("{stem}_copy{ext}");
                                                                let dst = active_node.full_path.join(&copy_name);
                                                                match fs::copy(&full_file, &dst) {
                                                                    Ok(_) => {
                                                                        state.status_toast = Some((
                                                                            format!("Duplicated → {copy_name}"),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                        trigger_rescan = true;
                                                                    }
                                                                    Err(e) => {
                                                                        state.status_toast = Some((
                                                                            format!("Duplicate failed: {e}"),
                                                                            now,
                                                                            true,
                                                                        ));
                                                                    }
                                                                }
                                                            }
                                                            if sub.small_button("Open App").clicked() {
                                                                if let Err(err) =
                                                                    platform.0.open_file_default(&full_file)
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                            if let Some(ide) = ui.ai_snapshot.ides.first().cloned() {
                                                                if sub
                                                                    .small_button("IDE")
                                                                    .on_hover_text(format!("Open in {}", ide.name))
                                                                    .clicked()
                                                                {
                                                                    match launch_ide_target(&ide, &full_file) {
                                                                        Ok(_) => {
                                                                            state.record_activity(
                                                                                &active_node.full_path,
                                                                                ActivityKind::Agent,
                                                                                format!("{} -> {}", ide.name, f.name),
                                                                            );
                                                                        }
                                                                        Err(err) => {
                                                                            state.status_toast =
                                                                                Some((err, now, true));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if matches!(f.ext.as_str(), ".md" | ".mdx" | ".markdown") {
                                                                if let Some(md_app) = ui.ai_snapshot.markdown_apps.first().cloned() {
                                                                    if sub
                                                                        .small_button("MD")
                                                                        .on_hover_text(format!("Open in {}", md_app.name))
                                                                        .clicked()
                                                                    {
                                                                        if let Err(err) = launch_markdown_app(&md_app, &full_file) {
                                                                            state.status_toast = Some((err, now, true));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                        sc.add_space(3.0);
                                    }
                                }
                            });
                    }
                    DrawerTab::Create => {
                        egui::ScrollArea::vertical()
                            .id_salt("left_create_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);
                                let input_w = (card_inner_w - 118.0).max(120.0);
                                sc.label(
                                    egui::RichText::new("LEFT FACE (-X) · CREATE & PASTE FOLDERS / FILES")
                                        .monospace()
                                        .size(10.5)
                                        .strong()
                                        .color(c32(52, 211, 153, 255)),
                                );
                                sc.add_space(6.0);

                                let parent_dir = active_node.full_path.parent().map(|p| p.to_path_buf());

                                // 0. 📋 PASTE COPIED / CUT FOLDER CARD
                                if let Some(clip) = ui.folder_clipboard.clone() {
                                    let is_cut = clip.op == FolderClipboardOp::Cut;
                                    let badge = if is_cut { "CUT / MOVE" } else { "COPY" };
                                    egui::Frame::NONE
                                        .fill(c32(11, 20, 32, 235))
                                        .stroke(egui::Stroke::new(
                                            1.3_f32,
                                            if is_cut {
                                                c32(251, 191, 36, 200)
                                            } else {
                                                c32(52, 211, 153, 200)
                                            },
                                        ))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .inner_margin(egui::Margin::same(10))
                                        .show(sc, |card| {
                                            card.set_width(card_inner_w);
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "📋 Paste {} [{badge}]",
                                                        if clip.is_archive { "Archive" } else { "Folder" }
                                                    ))
                                                    .strong()
                                                    .size(12.5)
                                                    .color(if is_cut {
                                                        c32(251, 191, 36, 255)
                                                    } else {
                                                        c32(52, 211, 153, 255)
                                                    }),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("Clear").clicked() {
                                                            ui.folder_clipboard = None;
                                                        }
                                                    },
                                                );
                                            });
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Source: {} ({})",
                                                    clip.name,
                                                    truncate_str(&clip.path.to_string_lossy(), 36)
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c32(203, 213, 225, 255)),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal(|h| {
                                                if parent_dir.is_some() {
                                                    h.selectable_value(
                                                        &mut ui.paste_folder_in_parent,
                                                        true,
                                                        "Paste as Sibling",
                                                    );
                                                }
                                                if !active_node.is_archive {
                                                    h.selectable_value(
                                                        &mut ui.paste_folder_in_parent,
                                                        false,
                                                        format!("Inside '{}'", truncate_str(&active_node.name, 14)),
                                                    );
                                                }
                                            });
                                            card.add_space(5.0);
                                            let paste_label = if is_cut {
                                                "▸ Paste & Move Here"
                                            } else {
                                                "📋 Paste Folder Here"
                                            };
                                            if card.button(paste_label).clicked() {
                                                let target_parent = if ui.paste_folder_in_parent || active_node.is_archive {
                                                    parent_dir
                                                        .clone()
                                                        .unwrap_or_else(|| active_node.full_path.clone())
                                                } else {
                                                    active_node.full_path.clone()
                                                };
                                                let mut dst = target_parent.join(&clip.name);
                                                if !is_cut && dst.exists() {
                                                    let stem = Path::new(&clip.name)
                                                        .file_stem()
                                                        .map(|s| s.to_string_lossy().to_string())
                                                        .unwrap_or_else(|| clip.name.clone());
                                                    let ext = if clip.is_archive {
                                                        Path::new(&clip.name)
                                                            .extension()
                                                            .map(|e| format!(".{}", e.to_string_lossy()))
                                                            .unwrap_or_default()
                                                    } else {
                                                        String::new()
                                                    };
                                                    let mut n = 1u32;
                                                    loop {
                                                        let cand = target_parent.join(if n == 1 {
                                                            format!("{stem}_copy{ext}")
                                                        } else {
                                                            format!("{stem}_copy{n}{ext}")
                                                        });
                                                        if !cand.exists() {
                                                            dst = cand;
                                                            break;
                                                        }
                                                        n += 1;
                                                    }
                                                }
                                                let res = if is_cut {
                                                    fs::rename(&clip.path, &dst).or_else(|_| {
                                                        copy_dir_recursive(&clip.path, &dst)?;
                                                        if clip.path.is_file() {
                                                            fs::remove_file(&clip.path)
                                                                .map_err(|e| format!("Cleanup failed: {e}"))
                                                        } else {
                                                            fs::remove_dir_all(&clip.path)
                                                                .map_err(|e| format!("Cleanup failed: {e}"))
                                                        }
                                                    })
                                                    .map(|_| format!("Moved '{}' → {}", clip.name, dst.display()))
                                                } else {
                                                    copy_dir_recursive(&clip.path, &dst).map(|cnt| {
                                                        format!(
                                                            "Pasted '{}' ({} files) → {}",
                                                            clip.name,
                                                            cnt,
                                                            dst.display()
                                                        )
                                                    })
                                                };
                                                match res {
                                                    Ok(msg) => {
                                                        if is_cut {
                                                            ui.folder_clipboard = None;
                                                        }
                                                        state.status_toast = Some((msg, now, false));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                        });
                                    sc.add_space(8.0);
                                }

                                // 1. Create New Sibling Folder
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("📁 New Sibling Folder (A–Z Pipe)")
                                                .strong()
                                                .size(12.5)
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        if let Some(ref pdir) = parent_dir {
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Creates alongside '{}' inside {}",
                                                    active_node.name,
                                                    truncate_str(&pdir.to_string_lossy(), 36)
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal(|h| {
                                                let r = h.add(
                                                    egui::TextEdit::singleline(
                                                        &mut ui.new_sibling_folder_name,
                                                    )
                                                    .desired_width(input_w)
                                                    .hint_text("sibling-folder-name"),
                                                );
                                                let enter = r.lost_focus()
                                                    && h.input(|i| i.key_pressed(egui::Key::Enter));
                                                if h.button("+ Create Sibling").clicked() || enter {
                                                    let nm = ui.new_sibling_folder_name.trim().to_string();
                                                    if !nm.is_empty() {
                                                        let dst = pdir.join(&nm);
                                                        match fs::create_dir_all(&dst) {
                                                            Ok(_) => {
                                                                ui.new_sibling_folder_name.clear();
                                                                state.status_toast = Some((
                                                                    format!("Created sibling folder '{nm}'"),
                                                                    now,
                                                                    false,
                                                                ));
                                                                trigger_rescan = true;
                                                            }
                                                            Err(e) => {
                                                                state.status_toast = Some((
                                                                    format!("Create sibling failed: {e}"),
                                                                    now,
                                                                    true,
                                                                ));
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                        } else {
                                            card.label(
                                                egui::RichText::new(
                                                    "Current voxel is at a filesystem drive root (no parent directory).",
                                                )
                                                .size(11.0)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                        }
                                    });

                                sc.add_space(8.0);

                                // 2. Create New Child Folder
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(52, 211, 153, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("📂 New Child Folder (Top Pipe ↑)")
                                                .strong()
                                                .size(12.5)
                                                .color(c32(52, 211, 153, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(format!(
                                                "Grows above '{}' along the green 90° pipe",
                                                active_node.name
                                            ))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal(|h| {
                                            let r = h.add(
                                                egui::TextEdit::singleline(
                                                    &mut ui.new_child_folder_name,
                                                )
                                                .desired_width(input_w)
                                                .hint_text("new-subfolder"),
                                            );
                                            let enter = r.lost_focus()
                                                && h.input(|i| i.key_pressed(egui::Key::Enter));
                                            if h.button("+ Create Child").clicked() || enter {
                                                let nm = ui.new_child_folder_name.trim().to_string();
                                                if !nm.is_empty() {
                                                    let dst = active_node.full_path.join(&nm);
                                                    match fs::create_dir_all(&dst) {
                                                        Ok(_) => {
                                                            ui.new_child_folder_name.clear();
                                                            state.status_toast = Some((
                                                                format!("Created child folder '{nm}'"),
                                                                now,
                                                                false,
                                                            ));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((
                                                                format!("Create folder failed: {e}"),
                                                                now,
                                                                true,
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // 3. Create New File + Templates
                                const FILE_TEMPLATES: [(&str, &str, &str); 9] = [
                                    ("Blank", ".txt", ""),
                                    ("Markdown", ".md", "# Notes\n\n"),
                                    ("JSON", ".json", "{\n  \"name\": \"\"\n}\n"),
                                    ("TOML", ".toml", "[config]\nenabled = true\n"),
                                    ("Rust", ".rs", "fn main() {\n    println!(\"Hello from VEXPL!\");\n}\n"),
                                    ("Python", ".py", "def main():\n    print(\"Hello from VEXPL!\")\n\nif __name__ == \"__main__\":\n    main()\n"),
                                    ("PowerShell", ".ps1", "# PowerShell script\nWrite-Host \"Hello from VEXPL\"\n"),
                                    ("Bash", ".sh", "#!/usr/bin/env bash\nset -euo pipefail\necho \"Hello from VEXPL\"\n"),
                                    ("HTML", ".html", "<!doctype html>\n<html>\n<head><meta charset=\"utf-8\"><title>VEXPL</title></head>\n<body></body>\n</html>\n"),
                                ];

                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("📄 New File & Starter Templates")
                                                .strong()
                                                .size(12.5)
                                                .color(c32(251, 191, 36, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal(|h| {
                                            h.selectable_value(
                                                &mut ui.new_file_in_parent,
                                                false,
                                                format!("Inside '{}'", truncate_str(&active_node.name, 14)),
                                            );
                                            if let Some(ref pdir) = parent_dir {
                                                let pname = pdir
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().to_string())
                                                    .unwrap_or_else(|| "Parent".to_string());
                                                h.selectable_value(
                                                    &mut ui.new_file_in_parent,
                                                    true,
                                                    format!("Sibling in '{}'", truncate_str(&pname, 14)),
                                                );
                                            }
                                        });
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|tpl| {
                                            for (idx, (lbl, ext, _)) in FILE_TEMPLATES.iter().enumerate() {
                                                if tpl
                                                    .selectable_label(
                                                        ui.new_file_template_idx == idx,
                                                        format!("{lbl} ({ext})"),
                                                    )
                                                    .clicked()
                                                {
                                                    ui.new_file_template_idx = idx;
                                                }
                                            }
                                        });
                                        card.add_space(6.0);
                                        let (_, default_ext, default_body) =
                                            FILE_TEMPLATES[ui.new_file_template_idx.min(FILE_TEMPLATES.len() - 1)];
                                        card.horizontal(|h| {
                                            let r = h.add(
                                                egui::TextEdit::singleline(&mut ui.new_file_name)
                                                    .desired_width(input_w)
                                                    .hint_text(format!("filename{default_ext}")),
                                            );
                                            let enter = r.lost_focus()
                                                && h.input(|i| i.key_pressed(egui::Key::Enter));
                                            if h.button("+ Create File").clicked() || enter {
                                                let raw = ui.new_file_name.trim().to_string();
                                                if !raw.is_empty() {
                                                    let final_name = if raw.contains('.') {
                                                        raw
                                                    } else {
                                                        format!("{raw}{default_ext}")
                                                    };
                                                    let base_dir = if ui.new_file_in_parent {
                                                        parent_dir
                                                            .clone()
                                                            .unwrap_or_else(|| active_node.full_path.clone())
                                                    } else {
                                                        active_node.full_path.clone()
                                                    };
                                                    let dst = base_dir.join(&final_name);
                                                    match fs::write(&dst, default_body) {
                                                        Ok(_) => {
                                                            ui.new_file_name.clear();
                                                            state.status_toast = Some((
                                                                format!("Created file '{final_name}'"),
                                                                now,
                                                                false,
                                                            ));
                                                            if ui.new_file_open_after {
                                                                ui.editing_file_path = Some(dst);
                                                                ui.editing_file_content =
                                                                    default_body.to_string();
                                                                ui.editing_file_dirty = false;
                                                                ui.drawer_tab = DrawerTab::Files;
                                                            }
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((
                                                                format!("Create file failed: {e}"),
                                                                now,
                                                                true,
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                        card.checkbox(
                                            &mut ui.new_file_open_after,
                                            "Open in inline editor immediately after creating",
                                        );
                                    });

                                sc.add_space(10.0);

                                // 4. Workspace, Vault, MCP & Environment Scaffolder
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 115)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("⚙ WORKSPACE, VAULT & ENVIRONMENT SETUP")
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(192, 132, 252, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Turn the current voxel (or a new child folder) into an MCP workspace, Obsidian/Logseq vault, Markdown hub, Python/AI env, Rust/Node project, or Local AI studio.",
                                            )
                                            .size(10.5)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(6.0);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("Subfolder:")
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                            h.add(
                                                egui::TextEdit::singleline(&mut ui.scaffold_new_subdir)
                                                    .desired_width((card_inner_w - 86.0).max(120.0))
                                                    .hint_text("(optional — blank = current voxel)"),
                                            );
                                        });
                                        card.add_space(6.0);
                                        card.horizontal_wrapped(|w| {
                                            for bp in ALL_BLUEPRINTS {
                                                let sel = ui.selected_blueprint == bp;
                                                let btn = egui::Button::new(
                                                    egui::RichText::new(bp.label())
                                                        .size(10.5)
                                                        .color(if sel {
                                                            c32(248, 250, 252, 255)
                                                        } else {
                                                            c32(148, 163, 184, 255)
                                                        }),
                                                )
                                                .fill(if sel {
                                                    c32(192, 132, 252, 62)
                                                } else {
                                                    c32(15, 23, 42, 190)
                                                })
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    if sel {
                                                        c32(192, 132, 252, 200)
                                                    } else {
                                                        c32(51, 65, 85, 130)
                                                    },
                                                ));
                                                if w.add(btn).clicked() {
                                                    ui.selected_blueprint = bp;
                                                }
                                            }
                                        });
                                        card.add_space(5.0);
                                        card.label(
                                            egui::RichText::new(ui.selected_blueprint.summary())
                                                .monospace()
                                                .size(9.8)
                                                .color(c32(127, 227, 181, 255)),
                                        );
                                        card.add_space(6.0);
                                        let sub = ui.scaffold_new_subdir.trim().to_string();
                                        let target_dir = if sub.is_empty() {
                                            active_node.full_path.clone()
                                        } else {
                                            active_node.full_path.join(&sub)
                                        };
                                        card.horizontal_wrapped(|h| {
                                            let run_btn = egui::Button::new(
                                                egui::RichText::new("▸ Set Up Blueprint")
                                                    .strong()
                                                    .color(c32(248, 250, 252, 255)),
                                            )
                                            .fill(c32(192, 132, 252, 65))
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(192, 132, 252, 210),
                                            ));
                                            if h.add(run_btn).clicked() {
                                                match scaffold_workspace_blueprint(
                                                    &target_dir,
                                                    ui.selected_blueprint,
                                                ) {
                                                    Ok(msg) => {
                                                        state.record_activity(
                                                            &target_dir,
                                                            ActivityKind::Created,
                                                            format!("Setup {}", ui.selected_blueprint.label()),
                                                        );
                                                        state.status_toast = Some((msg, now, false));
                                                        ui.scaffold_new_subdir.clear();
                                                        ui.md_cache_folder.clear();
                                                        ui.git_cache_folder.clear();
                                                        trigger_rescan = true;
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if let Some(setup_cmd) =
                                                ui.selected_blueprint.setup_shell_command()
                                            {
                                                if h.button(format!("▸ Run: {setup_cmd}"))
                                                    .on_hover_text(
                                                        "Open a terminal in the target folder and run environment initialization",
                                                    )
                                                    .clicked()
                                                {
                                                    let _ = fs::create_dir_all(&target_dir);
                                                    match platform
                                                        .0
                                                        .open_terminal_with_command(&target_dir, setup_cmd)
                                                    {
                                                        Ok(_) => {
                                                            state.record_activity(
                                                                &target_dir,
                                                                ActivityKind::Agent,
                                                                format!("Env cmd: {setup_cmd}"),
                                                            );
                                                            state.status_toast = Some((
                                                                format!("Running `{setup_cmd}` in terminal"),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                        Err(err) => {
                                                            state.status_toast =
                                                                Some((err, now, true));
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });
                            });
                    }
                    DrawerTab::Specs => {
                        // Refresh cached folder rename buffer & OS attributes whenever active folder changes
                        if ui.rename_folder_for_path != active_node.full_path {
                            ui.rename_folder_for_path = active_node.full_path.clone();
                            ui.rename_folder_input = active_node.name.clone();
                        }
                        if ui.folder_props_cache_path != active_node.full_path {
                            ui.folder_props_cache_path = active_node.full_path.clone();
                            ui.folder_props = platform.0.get_folder_properties(&active_node.full_path);
                        }
                        if ui.git_cache_folder != active_node.full_path {
                            ui.git_cache_folder = active_node.full_path.clone();
                            ui.git_info = None;
                            let target_p = active_node.full_path.clone();
                            let tx = ui.git_scan_tx.clone();
                            std::thread::spawn(move || {
                                let info = inspect_git_repo(&target_p);
                                let _ = tx.send((target_p, info));
                            });
                        }

                        egui::ScrollArea::vertical()
                            .id_salt("left_tree_anchor_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);
                                let rename_w = (card_inner_w - 96.0).max(120.0);

                                // 6-Face Quick Snap Strip (always pinned at top of Folder & Tree tab)
                                sc.label(
                                    egui::RichText::new("SNAP ACTIVE VOXEL TO FACE (REORDERS PANELS BELOW)")
                                        .monospace()
                                        .size(9.5)
                                        .strong()
                                        .color(c32(56, 189, 248, 255)),
                                );
                                sc.horizontal_wrapped(|w| {
                                    for (fk, lbl) in [
                                        (FaceKind::Front, "Front"),
                                        (FaceKind::Back, "Back"),
                                        (FaceKind::Left, "Left (Create)"),
                                        (FaceKind::Right, "Right (Edit)"),
                                        (FaceKind::Top, "Top (Tree)"),
                                        (FaceKind::Bottom, "Bottom (Anchor)"),
                                    ] {
                                        if w.selectable_label(state.active_face == fk, lbl).clicked() {
                                            state.snap_to_face(fk, 0.28);
                                        }
                                    }
                                });
                                sc.add_space(6.0);

                                // Git Repository & Dev Cockpit Card
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 85)))
                                    .inner_margin(egui::Margin::same(9))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        if let Some(ref gi) = ui.git_info.clone() {
                                            card.horizontal_wrapped(|h| {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "■ GIT · {}",
                                                        gi.branch
                                                    ))
                                                    .monospace()
                                                    .strong()
                                                    .size(10.5)
                                                    .color(c32(127, 227, 181, 255)),
                                                );
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "~{} mod · +{} untracked",
                                                        gi.modified_count, gi.untracked_count
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(if gi.modified_count + gi.untracked_count > 0 {
                                                        c32(251, 191, 36, 255)
                                                    } else {
                                                        c32(148, 163, 184, 255)
                                                    }),
                                                );
                                            });
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                if let Some(ide) = ui.ai_snapshot.ides.first().cloned() {
                                                    if h.small_button(format!("▸ {}", ide.name)).clicked() {
                                                        match launch_ide_target(&ide, &active_node.full_path) {
                                                            Ok(_) => {
                                                                state.record_activity(
                                                                    &active_node.full_path,
                                                                    ActivityKind::Agent,
                                                                    format!("Opened in {}", ide.name),
                                                                );
                                                            }
                                                            Err(e) => state.status_toast = Some((e, now, true)),
                                                        }
                                                    }
                                                }
                                                if let Some(agent) = ui.ai_snapshot.harnesses.first().cloned() {
                                                    if h.small_button(format!("⚡ {}", agent.name)).clicked() {
                                                        match platform.0.open_terminal_with_command(
                                                            &active_node.full_path,
                                                            agent.command_name,
                                                        ) {
                                                            Ok(_) => {
                                                                state.record_activity(
                                                                    &active_node.full_path,
                                                                    ActivityKind::Agent,
                                                                    format!("Launched {}", agent.name),
                                                                );
                                                            }
                                                            Err(e) => state.status_toast = Some((e, now, true)),
                                                        }
                                                    }
                                                }
                                                if h.small_button("↻").on_hover_text("Refresh git status").clicked() {
                                                    ui.git_cache_folder.clear();
                                                }
                                            });
                                        } else {
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("■ GIT · Not a repository")
                                                        .monospace()
                                                        .size(10.0)
                                                        .color(c32(148, 163, 184, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("+ git init").clicked() {
                                                            match scaffold_workspace_blueprint(
                                                                &active_node.full_path,
                                                                WorkspaceBlueprint::GitInit,
                                                            ) {
                                                                Ok(msg) => {
                                                                    state.record_activity(
                                                                        &active_node.full_path,
                                                                        ActivityKind::Created,
                                                                        "git init".to_string(),
                                                                    );
                                                                    state.status_toast = Some((msg, now, false));
                                                                    ui.git_cache_folder.clear();
                                                                    trigger_rescan = true;
                                                                }
                                                                Err(e) => state.status_toast = Some((e, now, true)),
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });
                                sc.add_space(8.0);

                                // Dynamically reorder Back, Top, and Bottom panels based on the active face being viewed!
                                let face_order: [FaceKind; 3] = match state.active_face {
                                    FaceKind::Top => [FaceKind::Top, FaceKind::Back, FaceKind::Bottom],
                                    FaceKind::Bottom => [FaceKind::Bottom, FaceKind::Back, FaceKind::Top],
                                    _ => [FaceKind::Back, FaceKind::Top, FaceKind::Bottom],
                                };

                                for section in face_order {
                                    let is_viewing = state.active_face == section;
                                    match section {
                                        FaceKind::Back => {
                                            // BACK FACE (-Z): FOLDER / COMPRESSED FOLDER OPERATIONS, PROPERTIES & SPECS
                                            let is_root_node = active_node.parent.is_none();
                                            let kind_word = if active_node.is_archive {
                                                "Compressed Folder"
                                            } else {
                                                "Folder"
                                            };
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, if is_viewing { 232 } else { 200 }))
                                                .stroke(egui::Stroke::new(
                                                    if is_viewing { 1.6_f32 } else { 1.0_f32 },
                                                    c32(251, 191, 36, if is_viewing { 225 } else { 125 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    let hdr = if is_viewing {
                                                        format!(
                                                            "● VIEWING · BACK FACE (-Z) · {} OPS",
                                                            kind_word.to_ascii_uppercase()
                                                        )
                                                    } else {
                                                        format!(
                                                            "BACK FACE (-Z) · {} OPERATIONS",
                                                            kind_word.to_ascii_uppercase()
                                                        )
                                                    };
                                                    card.label(
                                                        egui::RichText::new(hdr)
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(251, 191, 36, 255)),
                                                    );
                                                    card.add_space(5.0);

                                                    // Rename Folder / Archive
                                                    card.horizontal(|h| {
                                                        h.add_enabled(
                                                            !is_root_node,
                                                            egui::TextEdit::singleline(&mut ui.rename_folder_input)
                                                                .desired_width(rename_w)
                                                                .hint_text("Folder name…"),
                                                        );
                                                        if h.add_enabled(
                                                            !is_root_node,
                                                            egui::Button::new("✏ Rename"),
                                                        )
                                                        .on_hover_text(if is_root_node {
                                                            "Cannot rename the workspace root while open"
                                                        } else {
                                                            "Rename this folder or archive on disk"
                                                        })
                                                        .clicked()
                                                        {
                                                            let nn = ui.rename_folder_input.trim().to_string();
                                                            if !nn.is_empty() && nn != active_node.name {
                                                                if let Some(pdir) = active_node.full_path.parent() {
                                                                    let dst = pdir.join(&nn);
                                                                    match fs::rename(&active_node.full_path, &dst) {
                                                                        Ok(_) => {
                                                                            state.status_toast = Some((
                                                                                format!("Renamed '{}' → '{nn}'", active_node.name),
                                                                                now,
                                                                                false,
                                                                            ));
                                                                            if let Some(pid) = active_node.parent {
                                                                                pending_jump_instant = Some(pid);
                                                                            }
                                                                            trigger_rescan = true;
                                                                        }
                                                                        Err(e) => {
                                                                            state.status_toast = Some((
                                                                                format!("Rename failed: {e}"),
                                                                                now,
                                                                                true,
                                                                            ));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });

                                                    card.add_space(6.0);
                                                    card.horizontal_wrapped(|btns| {
                                                        if btns
                                                            .add_enabled(!is_root_node, egui::Button::new("📋 Copy"))
                                                            .on_hover_text("Copy folder — switch to Left Face / Create tab to Paste")
                                                            .clicked()
                                                        {
                                                            ui.folder_clipboard = Some(FolderClipboard {
                                                                path: active_node.full_path.clone(),
                                                                name: active_node.name.clone(),
                                                                op: FolderClipboardOp::Copy,
                                                                is_archive: active_node.is_archive,
                                                            });
                                                            state.status_toast = Some((
                                                                format!(
                                                                    "Copied '{}' — open Left Face / Create to Paste",
                                                                    active_node.name
                                                                ),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                        if btns
                                                            .add_enabled(!is_root_node, egui::Button::new("▸ Cut"))
                                                            .on_hover_text("Cut folder — switch to Left Face / Create tab to Move")
                                                            .clicked()
                                                        {
                                                            ui.folder_clipboard = Some(FolderClipboard {
                                                                path: active_node.full_path.clone(),
                                                                name: active_node.name.clone(),
                                                                op: FolderClipboardOp::Cut,
                                                                is_archive: active_node.is_archive,
                                                            });
                                                            state.status_toast = Some((
                                                                format!(
                                                                    "Cut '{}' — open Left Face / Create to Paste/Move",
                                                                    active_node.name
                                                                ),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                        if active_node.is_archive {
                                                            if ui.rustyfiles_exe.is_some()
                                                                && btns.button("⚡ Open in RustyFiles").clicked()
                                                            {
                                                                let _ = platform.0.open_in_rustyfiles(&active_node.full_path);
                                                            }
                                                            if let Some(pdir) = active_node.full_path.parent() {
                                                                let stem = active_node
                                                                    .full_path
                                                                    .file_stem()
                                                                    .map(|s| s.to_string_lossy().to_string())
                                                                    .unwrap_or_else(|| "extracted".to_string());
                                                                if btns.button("📂 Extract Here").clicked() {
                                                                    platform.0.extract_archive(
                                                                        &active_node.full_path,
                                                                        &pdir.join(&stem),
                                                                        ui.async_msg_tx.clone(),
                                                                    );
                                                                    state.status_toast = Some((
                                                                        format!("Extracting '{}' → {stem}/…", active_node.name),
                                                                        now,
                                                                        false,
                                                                    ));
                                                                }
                                                            }
                                                        } else if !is_root_node {
                                                            if btns
                                                                .button("[ZIP] Compress .zip")
                                                                .on_hover_text("Create a compressed .zip folder right beside this folder")
                                                                .clicked()
                                                            {
                                                                if let Some(pdir) = active_node.full_path.parent() {
                                                                    let zip_dst = pdir.join(format!("{}.zip", active_node.name));
                                                                    platform.0.compress_folder_to_zip(
                                                                        &active_node.full_path,
                                                                        &zip_dst,
                                                                        ui.async_msg_tx.clone(),
                                                                    );
                                                                    state.status_toast = Some((
                                                                        format!("Compressing '{}' → {}.zip…", active_node.name, active_node.name),
                                                                        now,
                                                                        false,
                                                                    ));
                                                                }
                                                            }
                                                        }
                                                        let del_btn = egui::Button::new(
                                                            egui::RichText::new("✕ Delete…")
                                                                .color(c32(254, 202, 202, 255)),
                                                        )
                                                        .fill(c32(127, 29, 29, 145))
                                                        .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 180)));
                                                        if btns
                                                            .add_enabled(!is_root_node, del_btn)
                                                            .on_hover_text("Delete folder/archive (requires confirmation)")
                                                            .clicked()
                                                        {
                                                            ui.confirm_delete_folder =
                                                                Some(active_node.full_path.clone());
                                                        }
                                                    });

                                                    // ⚠ Red Permanent Delete Warning Confirmation
                                                    if ui.confirm_delete_folder.as_ref()
                                                        == Some(&active_node.full_path)
                                                    {
                                                        card.add_space(6.0);
                                                        egui::Frame::NONE
                                                            .fill(c32(69, 10, 10, 235))
                                                            .stroke(egui::Stroke::new(1.4_f32, c32(248, 113, 113, 230)))
                                                            .corner_radius(egui::CornerRadius::ZERO)
                                                            .inner_margin(egui::Margin::same(8))
                                                            .show(card, |warn| {
                                                                warn.set_width((card_inner_w - 18.0).max(160.0));
                                                                warn.label(
                                                                    egui::RichText::new(format!(
                                                                        "⚠ PERMANENT DELETE WARNING: '{}'",
                                                                        active_node.name
                                                                    ))
                                                                    .strong()
                                                                    .size(11.5)
                                                                    .color(c32(254, 202, 202, 255)),
                                                                );
                                                                warn.label(
                                                                    egui::RichText::new(format!(
                                                                        "{} files · {} subfolders · {}\nThis permanently removes it from disk (not Recycle Bin).",
                                                                        format_number(active_node.total_file_count),
                                                                        active_node.total_dir_count,
                                                                        format_bytes(active_node.total_bytes)
                                                                    ))
                                                                    .monospace()
                                                                    .size(10.0)
                                                                    .color(c32(252, 165, 165, 255)),
                                                                );
                                                                warn.add_space(4.0);
                                                                warn.horizontal(|h| {
                                                                    let confirm_btn = egui::Button::new(
                                                                        egui::RichText::new("✕ Confirm Permanent Delete")
                                                                            .strong()
                                                                            .color(c32(255, 255, 255, 255)),
                                                                    )
                                                                    .fill(c32(185, 28, 28, 240));
                                                                    if h.add(confirm_btn).clicked() {
                                                                        let res = if active_node.is_archive {
                                                                            fs::remove_file(&active_node.full_path)
                                                                        } else {
                                                                            fs::remove_dir_all(&active_node.full_path)
                                                                        };
                                                                        match res {
                                                                            Ok(_) => {
                                                                                state.status_toast = Some((
                                                                                    format!("Deleted '{}'", active_node.name),
                                                                                    now,
                                                                                    false,
                                                                                ));
                                                                                if let Some(pid) = active_node.parent {
                                                                                    pending_jump_instant = Some(pid);
                                                                                }
                                                                                trigger_rescan = true;
                                                                            }
                                                                            Err(e) => {
                                                                                state.status_toast = Some((
                                                                                    format!("Delete failed: {e}"),
                                                                                    now,
                                                                                    true,
                                                                                ));
                                                                            }
                                                                        }
                                                                        ui.confirm_delete_folder = None;
                                                                    }
                                                                    if h.button("Cancel").clicked() {
                                                                        ui.confirm_delete_folder = None;
                                                                    }
                                                                });
                                                            });
                                                    }

                                                    card.add_space(6.0);
                                                    card.separator();
                                                    card.add_space(4.0);
                                                    card.label(
                                                        egui::RichText::new("⚙ PROPERTIES & ATTRIBUTES")
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(56, 189, 248, 255)),
                                                    );
                                                    card.horizontal_wrapped(|props| {
                                                        props.checkbox(&mut ui.folder_props.read_only, "Read-Only");
                                                        if platform.0.os_name() == "Windows" {
                                                            props.checkbox(&mut ui.folder_props.hidden, "Hidden");
                                                            props.checkbox(&mut ui.folder_props.system, "System");
                                                            props.checkbox(&mut ui.folder_props.archive_attr, "Archive");
                                                        }
                                                    });
                                                    if card.small_button("💾 Apply Properties").clicked() {
                                                        match platform.0.set_folder_properties(
                                                            &active_node.full_path,
                                                            ui.folder_props,
                                                        ) {
                                                            Ok(msg) => {
                                                                ui.folder_props = platform
                                                                    .0
                                                                    .get_folder_properties(&active_node.full_path);
                                                                state.status_toast = Some((msg, now, false));
                                                            }
                                                            Err(err) => {
                                                                state.status_toast = Some((err, now, true));
                                                            }
                                                        }
                                                    }
                                                });

                                            sc.add_space(6.0);

                                            // BACK FACE: Size & Specs Card (paired directly beneath Back Ops)
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, 188))
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    c32(251, 191, 36, if is_viewing { 145 } else { 70 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    card.label(
                                                        egui::RichText::new("BACK FACE (-Z) · SIZE & SPECS")
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(251, 191, 36, 255)),
                                                    );
                                                    card.add_space(4.0);
                                                    let largest = active_node
                                                        .largest_subtree_file
                                                        .as_ref()
                                                        .or(active_node.largest_direct_file.as_ref())
                                                        .map(|l| {
                                                            format!(
                                                                "{} ({})",
                                                                truncate_str(&l.name, 16),
                                                                format_bytes(l.size)
                                                            )
                                                        })
                                                        .unwrap_or_else(|| "—".to_string());
                                                    let kvs = [
                                                        ("Total Size", format_bytes(active_node.total_bytes)),
                                                        ("Direct Size", format_bytes(active_node.direct_bytes)),
                                                        ("Total Files", format_number(active_node.total_file_count)),
                                                        ("Direct Files", format_number(active_node.direct_file_count)),
                                                        (
                                                            "Subfolders",
                                                            format!(
                                                                "{} direct / {} total",
                                                                active_node.children.len(),
                                                                active_node.total_dir_count
                                                            ),
                                                        ),
                                                        (
                                                            "Last Modified",
                                                            format_datetime(
                                                                active_node.latest_mtime_ms.max(active_node.mtime_ms),
                                                            ),
                                                        ),
                                                        ("Created", format_datetime(active_node.birthtime_ms)),
                                                        ("Largest File", largest),
                                                    ];
                                                    egui::Grid::new("specs_kv_grid")
                                                        .num_columns(2)
                                                        .spacing([12.0, 4.0])
                                                        .show(card, |g| {
                                                            for (k, v) in kvs {
                                                                g.label(
                                                                    egui::RichText::new(k)
                                                                        .size(11.5)
                                                                        .color(c32(148, 163, 184, 255)),
                                                                );
                                                                g.label(
                                                                    egui::RichText::new(v)
                                                                        .monospace()
                                                                        .size(11.5)
                                                                        .strong()
                                                                        .color(c32(241, 245, 249, 255)),
                                                                );
                                                                g.end_row();
                                                            }
                                                        });
                                                });
                                        }
                                        FaceKind::Top => {
                                            // TOP FACE (+Y): Deep Interactive Subtree Hierarchy
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, if is_viewing { 232 } else { 195 }))
                                                .stroke(egui::Stroke::new(
                                                    if is_viewing { 1.6_f32 } else { 1.0_f32 },
                                                    c32(52, 211, 153, if is_viewing { 225 } else { 110 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    let prefix = if is_viewing { "● VIEWING · " } else { "" };
                                                    card.label(
                                                        egui::RichText::new(format!(
                                                            "{prefix}TOP (+Y) · SUBTREE TREE ({} direct · {} total · depth +{})",
                                                            active_node.children.len(),
                                                            format_number(active_node.total_dir_count),
                                                            active_node.max_sub_depth
                                                        ))
                                                        .monospace()
                                                        .size(10.0)
                                                        .strong()
                                                        .color(c32(52, 211, 153, 255)),
                                                    );
                                                    card.add_space(4.0);
                                                    if active_node.children.is_empty() {
                                                        card.label(
                                                            egui::RichText::new("Leaf folder — no subfolders inside.")
                                                                .size(11.0)
                                                                .color(c32(100, 116, 139, 255)),
                                                        );
                                                    } else {
                                                        for (ci, &cid) in active_node.children.iter().take(40).enumerate() {
                                                            let ch = tree.node(cid);
                                                            let branch = if ci + 1 == active_node.children.len() {
                                                                "└─"
                                                            } else {
                                                                "├─"
                                                            };
                                                            let icon = if ch.is_archive { "[ZIP]" } else { "📁" };
                                                            card.horizontal(|r| {
                                                                if r.button(format!("{branch} {icon} {}", ch.name))
                                                                    .clicked()
                                                                {
                                                                    pending_nav = Some(cid);
                                                                }
                                                                r.with_layout(
                                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                                    |m| {
                                                                        m.label(
                                                                            egui::RichText::new(format!(
                                                                                "{}d · {}f · {}",
                                                                                ch.children.len(),
                                                                                format_number(ch.total_file_count),
                                                                                format_bytes(ch.total_bytes)
                                                                            ))
                                                                            .monospace()
                                                                            .size(10.0)
                                                                            .color(c32(148, 163, 184, 255)),
                                                                        );
                                                                    },
                                                                );
                                                            });
                                                            for &gcid in ch.children.iter().take(2) {
                                                                let gc = tree.node(gcid);
                                                                card.horizontal(|gr| {
                                                                    gr.add_space(18.0);
                                                                    if gr
                                                                        .small_button(format!("└─ {}", gc.name))
                                                                        .clicked()
                                                                    {
                                                                        pending_jump_instant = Some(gcid);
                                                                    }
                                                                    gr.label(
                                                                        egui::RichText::new(format_bytes(gc.total_bytes))
                                                                            .monospace()
                                                                            .size(9.5)
                                                                            .color(c32(100, 116, 139, 255)),
                                                                    );
                                                                });
                                                            }
                                                        }
                                                    }
                                                });
                                        }
                                        FaceKind::Bottom => {
                                            // BOTTOM FACE (-Y): Parent Lineage, Storage Weight & Anchor Utilities
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, if is_viewing { 232 } else { 195 }))
                                                .stroke(egui::Stroke::new(
                                                    if is_viewing { 1.6_f32 } else { 1.0_f32 },
                                                    c32(192, 132, 252, if is_viewing { 225 } else { 115 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    let ancs = tree.ancestors(active_id);
                                                    let prefix = if is_viewing { "● VIEWING · " } else { "" };
                                                    card.label(
                                                        egui::RichText::new(format!(
                                                            "{prefix}BOTTOM (-Y) · ANCHOR, PARENT & STORAGE ({} levels above root)",
                                                            ancs.len()
                                                        ))
                                                        .monospace()
                                                        .size(10.0)
                                                        .strong()
                                                        .color(c32(192, 132, 252, 255)),
                                                    );
                                                    card.add_space(4.0);
                                                    card.horizontal_wrapped(|w| {
                                                        if ancs.is_empty() {
                                                            w.label(
                                                                egui::RichText::new("⚓ At workspace root")
                                                                    .size(11.0)
                                                                    .color(c32(192, 132, 252, 255)),
                                                            );
                                                        } else {
                                                            for &aid in &ancs {
                                                                if w.button(format!("↓ {}", tree.node(aid).name))
                                                                    .clicked()
                                                                {
                                                                    pending_nav = Some(aid);
                                                                }
                                                            }
                                                        }
                                                    });
                                                    card.add_space(6.0);
                                                    card.horizontal_wrapped(|tools| {
                                                        if tools
                                                            .add_enabled(
                                                                active_node.parent.is_some(),
                                                                egui::Button::new("📌 Promote to Root"),
                                                            )
                                                            .clicked()
                                                        {
                                                            pending_actions.push(Action::PromoteCurrentToRoot);
                                                        }
                                                        if tools.button("💻 Open Terminal").clicked() {
                                                            pending_actions.push(Action::OpenPowerShell);
                                                        }
                                                        if tools.button("↻ Rescan").clicked() {
                                                            pending_actions.push(Action::RescanDisk);
                                                        }
                                                    });
                                                });
                                        }
                                        _ => {}
                                    }
                                    sc.add_space(8.0);
                                }
                            });
                    }
                    DrawerTab::RustyFiles => {
                        egui::ScrollArea::vertical()
                            .id_salt("left_rustyfiles_hub_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);
                                sc.label(
                                    egui::RichText::new("⚡ RUSTYFILES COMPANION HUB (OPTIONAL INTEGRATION)")
                                        .monospace()
                                        .size(10.0)
                                        .strong()
                                        .color(c32(52, 211, 153, 255)),
                                );
                                sc.add_space(6.0);

                                // 0. Live Dual Panes & Open Tabs (Read-Only State Reader)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 130)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ RUSTYFILES LIVE PANES & TABS")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(56, 189, 248, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻")
                                                        .on_hover_text("Refresh RustyFiles live panes & tabs")
                                                        .clicked()
                                                    {
                                                        ui.rf_live_state =
                                                            platform.0.rustyfiles_live_state();
                                                        ui.rf_live_state_poll = now;
                                                    }
                                                    let (badge, col) = if ui.rf_live_state.state_api_live {
                                                        ("● STATE API LIVE", c32(52, 211, 153, 255))
                                                    } else {
                                                        ("○ SESSION FILE", c32(148, 163, 184, 255))
                                                    };
                                                    r.label(
                                                        egui::RichText::new(badge)
                                                            .monospace()
                                                            .size(9.0)
                                                            .color(col),
                                                    );
                                                },
                                            );
                                        });
                                        card.add_space(4.0);

                                        let mut jump_rf_path: Option<PathBuf> = None;
                                        let left_p = ui.rf_live_state.left_pane.clone();
                                        let right_p = ui.rf_live_state.right_pane.clone();
                                        let active_pane = ui.rf_live_state.active_pane;

                                        if left_p.is_none() && right_p.is_none() {
                                            card.label(
                                                egui::RichText::new(
                                                    "Open a folder in RustyFiles to see its live panes & tabs here (read-only).",
                                                )
                                                .size(10.0)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                        } else {
                                            for (tag, pane_idx, path_opt) in [
                                                ("[L]", 0u8, left_p),
                                                ("[R]", 1u8, right_p),
                                            ] {
                                                if let Some(p) = path_opt {
                                                    let is_act = active_pane == pane_idx;
                                                    let disp = truncate_str(
                                                        &p.to_string_lossy(),
                                                        34,
                                                    );
                                                    card.horizontal(|r| {
                                                        r.label(
                                                            egui::RichText::new(tag)
                                                                .monospace()
                                                                .strong()
                                                                .size(10.0)
                                                                .color(if is_act {
                                                                    c32(52, 211, 153, 255)
                                                                } else {
                                                                    c32(56, 189, 248, 255)
                                                                }),
                                                        );
                                                        if r.button(
                                                            egui::RichText::new(disp)
                                                                .monospace()
                                                                .size(10.0),
                                                        )
                                                        .on_hover_text(format!(
                                                            "Jump VEXPL to {}",
                                                            p.display()
                                                        ))
                                                        .clicked()
                                                        {
                                                            jump_rf_path = Some(p.clone());
                                                        }
                                                        if is_act {
                                                            r.label(
                                                                egui::RichText::new("●")
                                                                    .size(9.0)
                                                                    .color(c32(52, 211, 153, 255)),
                                                            );
                                                        }
                                                    });
                                                }
                                            }
                                        }

                                        card.add_space(3.0);
                                        card.horizontal_wrapped(|h| {
                                            h.label(
                                                egui::RichText::new("Follow:")
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                            for (mode, lbl) in [
                                                (0u8, "Active Pane"),
                                                (1u8, "Left Only"),
                                                (2u8, "Right Only"),
                                            ] {
                                                if h.selectable_label(
                                                    ui.rf_pane_follow_mode == mode,
                                                    egui::RichText::new(lbl).size(10.0),
                                                )
                                                .clicked()
                                                {
                                                    ui.rf_pane_follow_mode = mode;
                                                    ui.last_rf_seen_path = None;
                                                    ui.last_rf_poll_time = -10.0;
                                                }
                                            }
                                        });

                                        if !ui.rf_live_state.tabs.is_empty() {
                                            card.add_space(3.0);
                                            card.horizontal_wrapped(|h| {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "Tabs ({}):",
                                                        ui.rf_live_state.tabs.len()
                                                    ))
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                                for tab_p in ui.rf_live_state.tabs.iter().take(6) {
                                                    let tname = tab_p
                                                        .file_name()
                                                        .map(|n| n.to_string_lossy().to_string())
                                                        .unwrap_or_else(|| {
                                                            tab_p.to_string_lossy().to_string()
                                                        });
                                                    if h.small_button(truncate_str(&tname, 16))
                                                        .on_hover_text(format!(
                                                            "Jump VEXPL to tab: {}",
                                                            tab_p.display()
                                                        ))
                                                        .clicked()
                                                    {
                                                        jump_rf_path = Some(tab_p.clone());
                                                    }
                                                }
                                            });
                                        }

                                        if !ui.rf_live_state.state_api_live {
                                            card.add_space(3.0);
                                            card.label(
                                                egui::RichText::new(
                                                    "Tip: Turn on RustyFiles Settings > Advanced > \"Let scripts read the open folders\" for instant live dual-pane & tab switching (read-only).",
                                                )
                                                .size(9.2)
                                                .color(c32(148, 163, 184, 210)),
                                            );
                                        }

                                        if let Some(jp) = jump_rf_path {
                                            let jp_norm = normalize_path_cmp(&jp);
                                            if let Some(nid) = tree
                                                .nodes
                                                .iter()
                                                .find(|n| normalize_path_cmp(&n.full_path) == jp_norm)
                                                .map(|n| n.id)
                                            {
                                                state.navigate_along_tree(nid);
                                            } else {
                                                pending_set_root = Some(jp);
                                            }
                                        }
                                    });
                                sc.add_space(8.0);

                                // 1. Two-Way Live Directory Sync (VEXPL <-> RustyFiles) & Theme Sync
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(52, 211, 153, 130)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        let two_way_active =
                                            ui.follow_rustyfiles && ui.sync_vexpl_to_rf;
                                        card.horizontal_wrapped(|h| {
                                            let tw_btn = egui::Button::new(
                                                egui::RichText::new(if two_way_active {
                                                    "⇄ Two-Way Sync: ON"
                                                } else {
                                                    "⇄ Enable Two-Way Sync"
                                                })
                                                .strong()
                                                .size(11.5)
                                                .color(if two_way_active {
                                                    c32(236, 253, 245, 255)
                                                } else {
                                                    c32(226, 232, 240, 255)
                                                }),
                                            )
                                            .fill(if two_way_active {
                                                c32(16, 185, 129, 130)
                                            } else {
                                                c32(30, 41, 59, 210)
                                            })
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(52, 211, 153, 180),
                                            ));
                                            if h.add(tw_btn)
                                                .on_hover_text("Keep VEXPL and RustyFiles synchronized in both directions (note: VEXPL → RustyFiles opens a new tab in RustyFiles until RustyFiles adds same-tab navigation)")
                                                .clicked()
                                            {
                                                let next = !two_way_active;
                                                ui.follow_rustyfiles = next;
                                                ui.sync_vexpl_to_rf = next;
                                                if next {
                                                    ui.last_rf_seen_path = None;
                                                    ui.last_rf_poll_time = -10.0;
                                                    ui.last_vexpl_synced_path =
                                                        Some(active_node.full_path.clone());
                                                    ui.pending_vexpl_push = None;
                                                }
                                                let msg = if next {
                                                    "⚡ Two-Way Sync enabled (VEXPL ↔ RustyFiles)"
                                                } else {
                                                    "Two-Way Sync paused"
                                                };
                                                state.status_toast =
                                                    Some((msg.to_string(), now, false));
                                            }
                                            if h.small_button("Sync Now")
                                                .on_hover_text("Immediately pull RustyFiles's active tab into VEXPL")
                                                .clicked()
                                            {
                                                ui.follow_rustyfiles = true;
                                                ui.last_rf_seen_path = None;
                                                ui.last_rf_poll_time = -10.0;
                                            }
                                        });
                                        card.add_space(4.0);
                                        if card
                                            .checkbox(
                                                &mut ui.follow_rustyfiles,
                                                "← Follow RustyFiles (RustyFiles → VEXPL)",
                                            )
                                            .changed()
                                        {
                                            if ui.follow_rustyfiles {
                                                ui.last_rf_seen_path = None;
                                                ui.last_rf_poll_time = -10.0;
                                            }
                                            let msg = if ui.follow_rustyfiles {
                                                "⚡ Follow RustyFiles enabled"
                                            } else {
                                                "Follow RustyFiles paused"
                                            };
                                            state.status_toast =
                                                Some((msg.to_string(), now, false));
                                        }
                                        if card
                                            .checkbox(
                                                &mut ui.sync_vexpl_to_rf,
                                                "→ Sync VEXPL to RustyFiles (opens a new tab)",
                                            )
                                            .on_hover_text("Sends focused VEXPL folder to RustyFiles after a brief settle pause. RustyFiles currently opens external folder jumps in a new tab (upstream feature request #2622).")
                                            .changed()
                                        {
                                            ui.last_vexpl_synced_path =
                                                Some(active_node.full_path.clone());
                                            ui.pending_vexpl_push = None;
                                            let msg = if ui.sync_vexpl_to_rf {
                                                "⚡ Sync VEXPL → RustyFiles enabled (opens new tab per jump)"
                                            } else {
                                                "Sync VEXPL → RustyFiles paused"
                                            };
                                            state.status_toast =
                                                Some((msg.to_string(), now, false));
                                        }
                                        card.label(
                                            egui::RichText::new(
                                                "   Note: RustyFiles opens each pushed folder in a new tab (waiting on RustyFiles same-tab API).",
                                            )
                                            .size(9.5)
                                            .color(c32(148, 163, 184, 220)),
                                        );
                                        card.checkbox(
                                            &mut ui.follow_rf_auto_root,
                                            "Temp-switch view when RustyFiles leaves root (never overwrites saved root)",
                                        );
                                        card.separator();
                                        card.horizontal(|h| {
                                            if h.checkbox(
                                                &mut ui.match_rf_accent,
                                                "▸ Match RustyFiles Accent Color",
                                            )
                                            .changed()
                                            {
                                                ui.rf_accent_rgb =
                                                    platform.0.rustyfiles_accent_color();
                                                apply_studio_theme(
                                                    ctx,
                                                    if ui.match_rf_accent {
                                                        ui.rf_accent_rgb
                                                    } else {
                                                        None
                                                    },
                                                );
                                                let msg = if ui.match_rf_accent {
                                                    "▸ Matched VEXPL accent color to RustyFiles"
                                                } else {
                                                    "Restored default VEXPL cyan accent"
                                                };
                                                state.status_toast =
                                                    Some((msg.to_string(), now, false));
                                            }
                                            if let Some(rgb) = ui.rf_accent_rgb {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "● #{:02X}{:02X}{:02X}",
                                                        rgb[0], rgb[1], rgb[2]
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(rgb32(rgb)),
                                                );
                                            }
                                        });
                                        if let Some(ref lp) = ui.last_rf_seen_path {
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "RustyFiles active tab: {}",
                                                    truncate_str(&lp.to_string_lossy(), 40)
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c32(56, 189, 248, 255)),
                                            );
                                        }
                                        card.label(
                                            egui::RichText::new(format!(
                                                "VEXPL focused voxel:  {}",
                                                truncate_str(
                                                    &active_node.full_path.to_string_lossy(),
                                                    40
                                                )
                                            ))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(52, 211, 153, 255)),
                                        );
                                    });

                                sc.add_space(8.0);

                                // 1b. RustyFiles Ecosystem Tools (Snip & OCR, HyperDownload, HyperTask, Inalterm)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(129, 140, 248, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("⚙ RUSTYFILES ECOSYSTEM TOOLS")
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(165, 180, 252, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|btns| {
                                            if btns
                                                .button("⚡ Open in RustyFiles")
                                                .on_hover_text("Open focused voxel folder in RustyFiles")
                                                .clicked()
                                            {
                                                if let Err(err) = platform
                                                    .0
                                                    .open_in_rustyfiles(&active_node.full_path)
                                                {
                                                    state.status_toast = Some((err, now, true));
                                                }
                                            }
                                            if btns
                                                .button("▸ Snip & OCR")
                                                .on_hover_text("Launch RustyFiles screen capture & OCR tool (`rustyfiles --snip`)")
                                                .clicked()
                                            {
                                                match platform.0.launch_rustyfiles_snip() {
                                                    Ok(_) => {
                                                        state.status_toast = Some((
                                                            "Launched RustyFiles Snip & OCR".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if ui.hyperdownload_exe.is_some()
                                                && btns
                                                    .button("↓ HyperDownload")
                                                    .on_hover_text("Launch RustyFiles HyperDownload add-on")
                                                    .clicked()
                                            {
                                                match platform.0.launch_hyperdownload() {
                                                    Ok(_) => {
                                                        state.status_toast = Some((
                                                            "Launched HyperDownload".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if ui.hypertask_exe.is_some()
                                                && btns
                                                    .button("■ HyperTask")
                                                    .on_hover_text("Launch RustyFiles HyperTask system monitor add-on")
                                                    .clicked()
                                            {
                                                match platform.0.launch_hypertask() {
                                                    Ok(_) => {
                                                        state.status_toast = Some((
                                                            "Launched HyperTask".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if ui.inalterm_exe.is_some() {
                                                if btns.button("💻 Inalterm").clicked() {
                                                    pending_actions.push(Action::OpenInalterm);
                                                }
                                                if btns.button("[ADMIN] Inalterm Admin").clicked() {
                                                    pending_actions.push(Action::OpenInaltermAdmin);
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // 2. Two-Way Add-on Installation (VEXPL as an Add-on to RustyFiles!)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("■ RUSTYFILES DOCK, MENU & LAUNCHER")
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Pins VEXPL to RustyFiles's Dock (dock-pins.json), registers right-click 'Open in VEXPL', and enables typing `vexpl .` in RustyFiles's address bar. (Note: RustyFiles's Settings › Add-ons list only shows add-ons published in gelenmedya/rustyfiles/addons.json.)",
                                            )
                                            .size(10.5)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(5.0);
                                        card.horizontal_wrapped(|h| {
                                            let lbl = if ui.rustyfiles_addon_installed {
                                                "↻ Refresh RustyFiles Integration"
                                            } else {
                                                "■ Integrate into RustyFiles"
                                            };
                                            if h.button(lbl).clicked() {
                                                match platform.0.install_as_rustyfiles_addon() {
                                                    Ok(msg) => {
                                                        ui.rustyfiles_addon_installed =
                                                            platform.0.is_installed_as_rustyfiles_addon();
                                                        ui.context_menu_registered =
                                                            platform.0.is_context_menu_registered();
                                                        ui.push_notification(msg.clone(), false);
                                                        ui.persistent_notice = Some((msg, false));
                                                    }
                                                    Err(err) => {
                                                        ui.push_notification(err.clone(), true);
                                                        ui.persistent_notice = Some((err, true));
                                                    }
                                                }
                                            }
                                            if ui.rustyfiles_addon_installed
                                                && h.button("Remove Integration").clicked()
                                            {
                                                match platform.0.uninstall_rustyfiles_addon() {
                                                    Ok(msg) => {
                                                        ui.rustyfiles_addon_installed =
                                                            platform.0.is_installed_as_rustyfiles_addon();
                                                        ui.push_notification(msg.clone(), false);
                                                        ui.persistent_notice = Some((msg, false));
                                                    }
                                                    Err(err) => {
                                                        ui.push_notification(err.clone(), true);
                                                        ui.persistent_notice = Some((err, true));
                                                    }
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // 3. Ferry LAN Paired Peers
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(format!(
                                                    "▸ FERRY LAN PEERS ({})",
                                                    ui.rf_ferry_peers.len()
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(192, 132, 252, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻").clicked() {
                                                        ui.rf_ferry_peers =
                                                            platform.0.rustyfiles_ferry_peers();
                                                    }
                                                },
                                            );
                                        });
                                        if ui.rf_ferry_peers.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "No paired Ferry LAN machines found in AppData\\Roaming\\rustyfiles\\ferry.",
                                                )
                                                .size(10.5)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                        } else {
                                            let peers = ui.rf_ferry_peers.clone();
                                            for peer in peers {
                                                card.horizontal(|r| {
                                                    r.label(
                                                        egui::RichText::new(format!("🖥 {}", peer.name))
                                                            .strong()
                                                            .size(11.5),
                                                    );
                                                    r.label(
                                                        egui::RichText::new(truncate_str(
                                                            &peer.fingerprint,
                                                            12,
                                                        ))
                                                        .monospace()
                                                        .size(9.5)
                                                        .color(c32(100, 116, 139, 255)),
                                                    );
                                                    r.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |b| {
                                                            if b.small_button("Send Folder ↗")
                                                                .on_hover_text(
                                                                    "Open current folder in RustyFiles to send via Ferry",
                                                                )
                                                                .clicked()
                                                            {
                                                                let _ = platform.0.open_in_rustyfiles(
                                                                    &active_node.full_path,
                                                                );
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Opened '{}' in RustyFiles for Ferry → {}",
                                                                        active_node.name, peer.name
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // 3b. RustyFiles App Dialog Folders & Aliases
                                if !ui.rf_dialog_folders.is_empty() {
                                    egui::Frame::NONE
                                        .fill(c32(10, 16, 27, 224))
                                        .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 95)))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .inner_margin(egui::Margin::same(10))
                                        .show(sc, |card| {
                                            card.set_width(card_inner_w);
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("📌 APP FOLDERS & ALIASES")
                                                        .monospace()
                                                        .size(10.0)
                                                        .strong()
                                                        .color(c32(56, 189, 248, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("↻").clicked() {
                                                            ui.rf_dialog_folders = platform
                                                                .0
                                                                .rustyfiles_dialog_folders();
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            let dfolders = ui.rf_dialog_folders.clone();
                                            for (app_label, path) in dfolders {
                                                let p_str = path.to_string_lossy().to_string();
                                                let lower = p_str.to_ascii_lowercase();
                                                let in_tree = tree
                                                    .nodes
                                                    .iter()
                                                    .find(|n| {
                                                        n.full_path
                                                            .to_string_lossy()
                                                            .to_ascii_lowercase()
                                                            == lower
                                                    })
                                                    .map(|n| n.id);
                                                card.horizontal(|r| {
                                                    let tag = if in_tree.is_some() { "⚡" } else { "📂" };
                                                    if r.button(format!(
                                                        "{tag} {}: {}",
                                                        truncate_str(&app_label, 14),
                                                        truncate_str(&p_str, 24)
                                                    ))
                                                    .on_hover_text(&p_str)
                                                    .clicked()
                                                    {
                                                        if let Some(nid) = in_tree {
                                                            pending_jump_instant = Some(nid);
                                                        } else if path.is_dir() {
                                                            pending_set_root = Some(path.clone());
                                                        }
                                                    }
                                                });
                                            }
                                        });
                                    sc.add_space(8.0);
                                }

                                // 4. Recent in RustyFiles Jump List
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("▸ RECENT IN RUSTYFILES")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(251, 191, 36, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻").clicked() {
                                                        ui.rf_recent_cache =
                                                            platform.0.rustyfiles_recent_folders(16);
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);
                                        let recents = ui.rf_recent_cache.clone();
                                        if recents.is_empty() {
                                            card.label(
                                                egui::RichText::new("No folder history found yet.")
                                                    .size(10.5)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                        } else {
                                            for item in recents {
                                                let p_str = item.path.to_string_lossy().to_string();
                                                let lower = p_str.to_ascii_lowercase();
                                                let in_tree = tree
                                                    .nodes
                                                    .iter()
                                                    .find(|n| {
                                                        n.full_path
                                                            .to_string_lossy()
                                                            .to_ascii_lowercase()
                                                            == lower
                                                    })
                                                    .map(|n| n.id);
                                                card.horizontal(|r| {
                                                    let tag = if in_tree.is_some() { "⚡" } else { "📂" };
                                                    if r.button(format!(
                                                        "{tag} {}",
                                                        truncate_str(&p_str, 34)
                                                    ))
                                                    .on_hover_text(&p_str)
                                                    .clicked()
                                                    {
                                                        if let Some(nid) = in_tree {
                                                            pending_jump_instant = Some(nid);
                                                        } else if item.path.is_dir() {
                                                            pending_set_root = Some(item.path.clone());
                                                        } else {
                                                            let _ =
                                                                platform.0.open_in_rustyfiles(&item.path);
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                    });
                            });
                    }
                    DrawerTab::AiHub => {
                        let cfg_dir = platform.0.config_dir();
                        let bridge_port = agent_bridge.0.port;
                        egui::ScrollArea::vertical()
                            .id_salt("left_ai_hub_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);

                                // CARD 1: Self-Service AI Agent Onboarding & Registration Bridge
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 135)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("⚡ AI AGENT ONBOARDING BRIDGE")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(192, 132, 252, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    r.label(
                                                        egui::RichText::new(format!(
                                                            "● 127.0.0.1:{bridge_port}"
                                                        ))
                                                        .monospace()
                                                        .size(9.3)
                                                        .color(c32(127, 227, 181, 255)),
                                                    );
                                                },
                                            );
                                        });
                                        card.add_space(3.0);
                                        let target_scope_dir = if ui.hook_scope_root {
                                            tree.root_path.clone()
                                        } else {
                                            active_node.full_path.clone()
                                        };
                                        card.horizontal_wrapped(|h| {
                                            h.label(
                                                egui::RichText::new("Scope:")
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                            if h.selectable_label(ui.hook_scope_root, "Workspace Root")
                                                .clicked()
                                            {
                                                ui.hook_scope_root = true;
                                            }
                                            if h.selectable_label(!ui.hook_scope_root, "Focused Voxel")
                                                .clicked()
                                            {
                                                ui.hook_scope_root = false;
                                            }
                                        });
                                        card.separator();

                                        // ---- SIDE 1: AGENT SELF-ONBOARDING (ANY HARNESS) ----
                                        card.label(
                                            egui::RichText::new(
                                                "SIDE 1 · AGENT SELF-ONBOARDING (ANY HARNESS)",
                                            )
                                            .monospace()
                                            .strong()
                                            .size(9.6)
                                            .color(c32(192, 132, 252, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Works with OpenCode, Goose, OpenClaw, Codex, Claude Code, Antigravity & any future AI — agents read AGENTS.md or your pasted prompt and register via localhost HTTP.",
                                            )
                                            .size(9.6)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(4.0);
                                        let agents_md_installed =
                                            has_vexpl_agents_md_block(&target_scope_dir);
                                        card.horizontal_wrapped(|h| {
                                            let copy_btn = egui::Button::new(
                                                egui::RichText::new("▸ Copy Onboarding Prompt")
                                                    .strong()
                                                    .size(10.0)
                                                    .color(c32(248, 250, 252, 255)),
                                            )
                                            .fill(c32(192, 132, 252, 62))
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(192, 132, 252, 200),
                                            ));
                                            if h.add(copy_btn)
                                                .on_hover_text(
                                                    "Paste into any AI chat so it immediately registers with VEXPL and streams live 3D activity",
                                                )
                                                .clicked()
                                            {
                                                ctx.copy_text(onboarding_prompt_text(
                                                    bridge_port,
                                                    &cfg_dir,
                                                ));
                                                state.status_toast = Some((
                                                    format!(
                                                        "Copied AI onboarding prompt (http://127.0.0.1:{bridge_port})"
                                                    ),
                                                    now,
                                                    false,
                                                ));
                                            }
                                            if agents_md_installed {
                                                if h.small_button("↻ Update AGENTS.md")
                                                    .on_hover_text("Refresh VEXPL section inside AGENTS.md")
                                                    .clicked()
                                                {
                                                    match install_vexpl_agents_md_block(
                                                        &target_scope_dir,
                                                        bridge_port,
                                                        &cfg_dir,
                                                    ) {
                                                        Ok(p) => {
                                                            state.status_toast = Some((
                                                                format!("Updated {}", p.display()),
                                                                now,
                                                                false,
                                                            ));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((e, now, true))
                                                        }
                                                    }
                                                }
                                                if h.small_button("Remove AGENTS.md Block")
                                                    .on_hover_text("Removes only VEXPL's marked block; preserves your other AGENTS.md content")
                                                    .clicked()
                                                {
                                                    match remove_vexpl_agents_md_block(
                                                        &target_scope_dir,
                                                    ) {
                                                        Ok(msg) => {
                                                            state.status_toast =
                                                                Some((msg, now, false));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((e, now, true))
                                                        }
                                                    }
                                                }
                                            } else if h
                                                .small_button("+ Add to AGENTS.md")
                                                .on_hover_text(
                                                    "Adds a cleanly marked VEXPL onboarding block to AGENTS.md (OpenCode, Goose, OpenClaw, Codex, Cline, etc.)",
                                                )
                                                .clicked()
                                            {
                                                match install_vexpl_agents_md_block(
                                                    &target_scope_dir,
                                                    bridge_port,
                                                    &cfg_dir,
                                                ) {
                                                    Ok(p) => {
                                                        state.record_activity(
                                                            &p,
                                                            ActivityKind::Modified,
                                                            "Added VEXPL block to AGENTS.md"
                                                                .to_string(),
                                                        );
                                                        state.status_toast = Some((
                                                            format!("Added VEXPL block to {}", p.display()),
                                                            now,
                                                            false,
                                                        ));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true))
                                                    }
                                                }
                                            }
                                            if h.small_button("+ VEXPL_CONNECT.md")
                                                .on_hover_text(
                                                    "Drop VEXPL_CONNECT.md into selected scope so any AI opened there knows how to connect",
                                                )
                                                .clicked()
                                            {
                                                match write_vexpl_connect_doc(
                                                    &target_scope_dir,
                                                    bridge_port,
                                                    &cfg_dir,
                                                ) {
                                                    Ok(p) => {
                                                        state.record_activity(
                                                            &p,
                                                            ActivityKind::Created,
                                                            "Created VEXPL_CONNECT.md".to_string(),
                                                        );
                                                        state.status_toast = Some((
                                                            format!("Wrote {}", p.display()),
                                                            now,
                                                            false,
                                                        ));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => state.status_toast = Some((e, now, true)),
                                                }
                                            }
                                            if h.small_button(if ui.show_manual_agent_form {
                                                "✕ Close Form"
                                            } else {
                                                "+ Register Manually"
                                            })
                                            .clicked()
                                            {
                                                ui.show_manual_agent_form =
                                                    !ui.show_manual_agent_form;
                                            }
                                        });

                                        card.add_space(6.0);
                                        card.separator();

                                        // ---- SIDE 2: AUTOMATIC HARNESS HOOKS (DETERMINISTIC) ----
                                        card.label(
                                            egui::RichText::new(
                                                "SIDE 2 · AUTOMATIC HARNESS HOOKS (DETERMINISTIC)",
                                            )
                                            .monospace()
                                            .strong()
                                            .size(9.6)
                                            .color(c32(127, 227, 181, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "The harness itself auto-registers & streams reads/writes — zero LLM memory needed. (OS Watcher always catches disk edits even with zero hooks.)",
                                            )
                                            .size(9.5)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(3.0);
                                        card.horizontal_wrapped(|h| {
                                            h.checkbox(&mut ui.hook_opts.stream_reads, "Reads");
                                            h.checkbox(
                                                &mut ui.hook_opts.stream_writes,
                                                "Writes/Creates/Deletes",
                                            );
                                            h.checkbox(
                                                &mut ui.hook_opts.extract_shell_paths,
                                                "Shell Paths",
                                            );
                                        });
                                        card.add_space(3.0);
                                        let script_exists =
                                            universal_hook_script_path(&cfg_dir).is_file();
                                        card.horizontal_wrapped(|h| {
                                            let scr_lbl = if script_exists {
                                                "↻ Update Universal Script"
                                            } else {
                                                "+ Install Universal Script"
                                            };
                                            if h.small_button(scr_lbl)
                                                .on_hover_text(
                                                    "Writes vexpl-notify script (supports both 1-line CLI args and JSON hook stdin)",
                                                )
                                                .clicked()
                                            {
                                                match install_universal_hook_script(
                                                    &cfg_dir,
                                                    bridge_port,
                                                    ui.hook_opts,
                                                ) {
                                                    Ok(p) => {
                                                        state.status_toast = Some((
                                                            format!("Installed {}", p.display()),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true))
                                                    }
                                                }
                                            }
                                            if h.small_button("Copy 1-Line Command")
                                                .on_hover_text(
                                                    "Drop into ANY custom/future harness hook: vexpl-notify <agent> <action> <path>",
                                                )
                                                .clicked()
                                            {
                                                let _ = install_universal_hook_script(
                                                    &cfg_dir,
                                                    bridge_port,
                                                    ui.hook_opts,
                                                );
                                                ctx.copy_text(universal_hook_one_liner(&cfg_dir));
                                                state.status_toast = Some((
                                                    "Copied universal 1-line hook command".into(),
                                                    now,
                                                    false,
                                                ));
                                            }
                                        });
                                        card.add_space(4.0);
                                        card.label(
                                            egui::RichText::new(
                                                "NATIVE HOOK TEMPLATES (● installed in scope · ○ not installed)",
                                            )
                                            .monospace()
                                            .size(8.8)
                                            .color(c32(148, 163, 184, 215)),
                                        );
                                        for harness in [
                                            HarnessTarget::Antigravity,
                                            HarnessTarget::ClaudeCode,
                                            HarnessTarget::Cursor,
                                        ] {
                                            let installed = is_harness_hook_installed(
                                                &target_scope_dir,
                                                harness,
                                            );
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new(if installed {
                                                        "●"
                                                    } else {
                                                        "○"
                                                    })
                                                    .size(9.5)
                                                    .color(if installed {
                                                        c32(52, 211, 153, 255)
                                                    } else {
                                                        c32(100, 116, 139, 255)
                                                    }),
                                                );
                                                h.label(
                                                    egui::RichText::new(harness.label())
                                                        .strong()
                                                        .size(10.2)
                                                        .color(c32(226, 232, 240, 255)),
                                                );
                                                h.label(
                                                    egui::RichText::new(harness.rel_config_path())
                                                        .monospace()
                                                        .size(9.2)
                                                        .color(c32(148, 163, 184, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |r| {
                                                        if installed {
                                                            if r.small_button("Remove")
                                                                .on_hover_text(
                                                                    "Cleanly remove VEXPL hook (restores backup if original settings existed)",
                                                                )
                                                                .clicked()
                                                            {
                                                                match remove_harness_hook(
                                                                    &target_scope_dir,
                                                                    harness,
                                                                ) {
                                                                    Ok(msg) => {
                                                                        state.status_toast = Some((
                                                                            msg, now, false,
                                                                        ));
                                                                        trigger_rescan = true;
                                                                    }
                                                                    Err(e) => {
                                                                        state.status_toast = Some((
                                                                            e, now, true,
                                                                        ));
                                                                    }
                                                                }
                                                            }
                                                            if r.small_button("↻")
                                                                .on_hover_text(
                                                                    "Update hook with current options",
                                                                )
                                                                .clicked()
                                                            {
                                                                match install_harness_hook(
                                                                    &target_scope_dir,
                                                                    &cfg_dir,
                                                                    bridge_port,
                                                                    ui.hook_opts,
                                                                    harness,
                                                                ) {
                                                                    Ok(p) => {
                                                                        state.status_toast = Some((
                                                                            format!(
                                                                                "Updated {}",
                                                                                p.display()
                                                                            ),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                    }
                                                                    Err(e) => {
                                                                        state.status_toast = Some((
                                                                            e, now, true,
                                                                        ));
                                                                    }
                                                                }
                                                            }
                                                        } else if r
                                                            .small_button("+ Install")
                                                            .on_hover_text(format!(
                                                                "Install VEXPL hook into {}",
                                                                harness.rel_config_path()
                                                            ))
                                                            .clicked()
                                                        {
                                                            match install_harness_hook(
                                                                &target_scope_dir,
                                                                &cfg_dir,
                                                                bridge_port,
                                                                ui.hook_opts,
                                                                harness,
                                                            ) {
                                                                Ok(p) => {
                                                                    state.status_toast = Some((
                                                                        format!(
                                                                            "Installed {}",
                                                                            p.display()
                                                                        ),
                                                                        now,
                                                                        false,
                                                                    ));
                                                                    trigger_rescan = true;
                                                                }
                                                                Err(e) => {
                                                                    state.status_toast =
                                                                        Some((e, now, true));
                                                                }
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        }

                                        if ui.show_manual_agent_form {
                                            card.add_space(6.0);
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, 195))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(8))
                                                .show(card, |f| {
                                                    f.horizontal(|r| {
                                                        r.label("Name:");
                                                        r.add(
                                                            egui::TextEdit::singleline(
                                                                &mut ui.manual_agent_name,
                                                            )
                                                            .desired_width(140.0)
                                                            .hint_text("e.g. Claude Code"),
                                                        );
                                                    });
                                                    f.horizontal(|r| {
                                                        r.label("Cmd:");
                                                        r.add(
                                                            egui::TextEdit::singleline(
                                                                &mut ui.manual_agent_cmd,
                                                            )
                                                            .desired_width(180.0)
                                                            .hint_text("e.g. claude  (or codex / gemini)"),
                                                        );
                                                    });
                                                    f.horizontal(|r| {
                                                        r.label("Role:");
                                                        r.add(
                                                            egui::TextEdit::singleline(
                                                                &mut ui.manual_agent_desc,
                                                            )
                                                            .desired_width(180.0)
                                                            .hint_text("Optional tagline"),
                                                        );
                                                    });
                                                    f.add_space(4.0);
                                                    if f.small_button("✓ Save Registered Agent")
                                                        .clicked()
                                                    {
                                                        let name = ui.manual_agent_name.trim().to_string();
                                                        if !name.is_empty() {
                                                            let id: String = name
                                                                .to_ascii_lowercase()
                                                                .chars()
                                                                .map(|c| {
                                                                    if c.is_ascii_alphanumeric() {
                                                                        c
                                                                    } else {
                                                                        '-'
                                                                    }
                                                                })
                                                                .collect();
                                                            let agent = RegisteredAgent {
                                                                id: id.clone(),
                                                                name: name.clone(),
                                                                kind: ui.manual_agent_kind.clone(),
                                                                command: ui.manual_agent_cmd.trim().to_string(),
                                                                description: ui.manual_agent_desc.trim().to_string(),
                                                                last_seen_ms: now_epoch_ms(),
                                                                connected_live: false,
                                                            };
                                                            if let Some(slot) = ui
                                                                .registered_agents
                                                                .iter_mut()
                                                                .find(|a| a.id == id)
                                                            {
                                                                *slot = agent;
                                                            } else {
                                                                ui.registered_agents.push(agent);
                                                            }
                                                            let _ = save_registered_agents(
                                                                &cfg_dir,
                                                                &ui.registered_agents,
                                                            );
                                                            ui.manual_agent_name.clear();
                                                            ui.manual_agent_cmd.clear();
                                                            ui.manual_agent_desc.clear();
                                                            ui.show_manual_agent_form = false;
                                                            state.status_toast = Some((
                                                                format!("Registered agent '{name}'"),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                    }
                                                });
                                        }

                                        card.add_space(6.0);
                                        let agents_list = ui.registered_agents.clone();
                                        if agents_list.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "No AI agents onboarded yet. Copy the Onboarding Prompt above and paste it into any AI to connect it live!",
                                                )
                                                .monospace()
                                                .size(9.5)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            let mut remove_id: Option<String> = None;
                                            for ag in &agents_list {
                                                card.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(if ag.connected_live {
                                                            "●"
                                                        } else {
                                                            "■"
                                                        })
                                                        .color(if ag.connected_live {
                                                            c32(127, 227, 181, 255)
                                                        } else {
                                                            c32(192, 132, 252, 255)
                                                        }),
                                                    );
                                                    h.label(
                                                        egui::RichText::new(truncate_str(
                                                            &ag.name, 16,
                                                        ))
                                                        .strong()
                                                        .size(10.5)
                                                        .color(c32(248, 250, 252, 255)),
                                                    )
                                                    .on_hover_text(format!(
                                                        "{} · cmd: {}",
                                                        ag.description, ag.command
                                                    ));
                                                    h.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |r| {
                                                            if r.small_button("✕")
                                                                .on_hover_text("Unregister agent")
                                                                .clicked()
                                                            {
                                                                remove_id = Some(ag.id.clone());
                                                            }
                                                            if !ag.command.trim().is_empty()
                                                                && r.small_button("▸ Launch")
                                                                    .on_hover_text(format!(
                                                                        "Open terminal in {} running `{}`",
                                                                        active_node.name,
                                                                        ag.command
                                                                    ))
                                                                    .clicked()
                                                            {
                                                                match platform
                                                                    .0
                                                                    .open_terminal_with_command(
                                                                        &active_node.full_path,
                                                                        &ag.command,
                                                                    ) {
                                                                    Ok(_) => {
                                                                        state.record_activity(
                                                                            &active_node.full_path,
                                                                            ActivityKind::Agent,
                                                                            format!(
                                                                                "Launched {}",
                                                                                ag.name
                                                                            ),
                                                                        );
                                                                        state.status_toast = Some((
                                                                            format!(
                                                                                "Launched {} in {}",
                                                                                ag.name,
                                                                                active_node.name
                                                                            ),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                    }
                                                                    Err(e) => {
                                                                        state.status_toast =
                                                                            Some((e, now, true));
                                                                    }
                                                                }
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                            if let Some(rid) = remove_id {
                                                ui.registered_agents.retain(|a| a.id != rid);
                                                let _ = save_registered_agents(
                                                    &cfg_dir,
                                                    &ui.registered_agents,
                                                );
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 2: Live 3D Pipe Activity Log
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 228))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 100)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ LIVE 3D PIPE ACTIVITY")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(127, 227, 181, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("⚡ Pulse")
                                                        .on_hover_text("Fire live HDR data orbs through the 3D glass pipes now")
                                                        .clicked()
                                                    {
                                                        state.fire_demo_pipe_pulses(ActivityKind::Agent);
                                                        state.record_activity(
                                                            &active_node.full_path,
                                                            ActivityKind::Agent,
                                                            "Live pipe pulse test".to_string(),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);
                                        let recent_acts: Vec<_> =
                                            state.activity_log.iter().take(7).cloned().collect();
                                        if recent_acts.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "Disk writes & agent /event calls animate live orbs inside the 90° pipes.",
                                                )
                                                .monospace()
                                                .size(9.5)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            for entry in recent_acts {
                                                let [r, g, b] = entry.kind.rgb();
                                                let col = c32(r, g, b, 255);
                                                let lbl = format!(
                                                    "{} [{}] {} · {}",
                                                    entry.time_str,
                                                    entry.kind.label(),
                                                    truncate_str(&entry.source, 14),
                                                    truncate_str(&entry.label, 20)
                                                );
                                                if card
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(lbl)
                                                                .monospace()
                                                                .size(9.8)
                                                                .color(col),
                                                        )
                                                        .fill(c32(15, 23, 42, 160)),
                                                    )
                                                    .on_hover_text("Click to jump directly to this touched voxel")
                                                    .clicked()
                                                {
                                                    if let Some(nid) = entry.node_id {
                                                        pending_jump_instant = Some(nid);
                                                    }
                                                }
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 3: MCP Servers & Real OS Filesystem Mounting (Windows mcpmount/WinFsp OR Linux mcpfs FUSE/virtio-fs)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 228))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 115)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(if cfg!(windows) {
                                                    "■ MCP MOUNTS (WINDOWS WINFSP / MCPMOUNT)"
                                                } else {
                                                    "■ MCP MOUNTS (LINUX MCPFS FUSE / VIRTIO-FS)"
                                                })
                                                .monospace()
                                                .size(9.8)
                                                .strong()
                                                .color(c32(56, 189, 248, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻")
                                                        .on_hover_text("Re-check WinFsp / mcpmount / MCP configs")
                                                        .clicked()
                                                    {
                                                        ui.trigger_ai_rescan(cfg_dir.clone());
                                                        ui.vfs_mounts_cache =
                                                            platform.0.list_virtual_mounts();
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);

                                        if cfg!(windows) {
                                            let winfsp_ok = ui.ai_snapshot.winfsp_installed;
                                            let mcpm_ok = ui.ai_snapshot.mcpmount_bin.is_some();
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "WinFsp 2.x: {}  ·  mcpmount.exe: {}",
                                                    if winfsp_ok { "ready" } else { "not installed" },
                                                    if mcpm_ok {
                                                        "ready"
                                                    } else if ui.mcpmount_installing {
                                                        "downloading…"
                                                    } else {
                                                        "not installed"
                                                    }
                                                ))
                                                .monospace()
                                                .size(9.6)
                                                .color(if winfsp_ok && mcpm_ok {
                                                    c32(127, 227, 181, 255)
                                                } else {
                                                    c32(251, 191, 36, 255)
                                                }),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                if !winfsp_ok {
                                                    if h.small_button("▸ Install WinFsp (winget)")
                                                        .on_hover_text(
                                                            "Opens terminal to install WinFsp 2.x (required by mcpmount on Windows)",
                                                        )
                                                        .clicked()
                                                    {
                                                        let _ = platform
                                                            .0
                                                            .open_terminal_with_command(
                                                                &active_node.full_path,
                                                                "winget install --id WinFsp.WinFsp -e",
                                                            );
                                                    }
                                                }
                                                if !mcpm_ok && !ui.mcpmount_installing {
                                                    if h.small_button("▸ Download mcpmount")
                                                        .on_hover_text(
                                                            "Downloads official Xopoko/mcpmount v0.3.2 (mcpmount.exe + mcpfs.exe) into VEXPL's tools folder",
                                                        )
                                                        .clicked()
                                                    {
                                                        ui.mcpmount_installing = true;
                                                        let tx_msg = ui.async_msg_tx.clone();
                                                        let tx_ai = ui.ai_scan_tx.clone();
                                                        let cfg_dl = cfg_dir.clone();
                                                        std::thread::spawn(move || {
                                                            match install_mcpmount_windows(&cfg_dl) {
                                                                Ok(exe) => {
                                                                    let _ = tx_msg.send((
                                                                        format!(
                                                                            "Installed mcpmount -> {}",
                                                                            exe.display()
                                                                        ),
                                                                        false,
                                                                    ));
                                                                }
                                                                Err(err) => {
                                                                    let _ = tx_msg.send((err, true));
                                                                }
                                                            }
                                                            let snap =
                                                                scan_ai_ecosystem_blocking(&cfg_dl);
                                                            let _ = tx_ai.send(snap);
                                                        });
                                                    }
                                                }
                                                if h.small_button("▸ Mount MCP Server…").clicked() {
                                                    ui.vfs_mode = VirtualFolderMode::McpmountWinFsp;
                                                    if ui.vfs_mount_input.trim().is_empty() {
                                                        ui.vfs_mount_input =
                                                            pick_free_windows_drive_letter();
                                                    }
                                                    ui.vfs_mounts_cache =
                                                        platform.0.list_virtual_mounts();
                                                    ui.show_virtual_folders_modal = true;
                                                }
                                            });
                                        } else {
                                            let fuse_ok = ui.ai_snapshot.mcpfs_fuse_bin.is_some();
                                            let virt_ok = ui.ai_snapshot.mcpfs_virtio_bin.is_some();
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Linux MCPFS binaries: fuse={} · virtio-fs={}",
                                                    if fuse_ok { "ready" } else { "not in PATH" },
                                                    if virt_ok { "ready" } else { "not in PATH" }
                                                ))
                                                .monospace()
                                                .size(9.5)
                                                .color(if fuse_ok || virt_ok {
                                                    c32(127, 227, 181, 255)
                                                } else {
                                                    c32(148, 163, 184, 255)
                                                }),
                                            );
                                            card.add_space(4.0);
                                            if card
                                                .button("▸ Mount OpenAI MCPFS (FUSE / virtio-fs)…")
                                                .clicked()
                                            {
                                                ui.vfs_mode = VirtualFolderMode::McpfsFuse;
                                                if ui.vfs_mcp_url_input.trim().is_empty() {
                                                    ui.vfs_mcp_url_input =
                                                        "https://developers.openai.com/mcp"
                                                            .to_string();
                                                }
                                                if ui.vfs_mount_input.trim().is_empty() {
                                                    ui.vfs_mount_input =
                                                        "/tmp/mcpfs-openai-docs".to_string();
                                                }
                                                ui.vfs_mounts_cache =
                                                    platform.0.list_virtual_mounts();
                                                ui.show_virtual_folders_modal = true;
                                            }
                                        }

                                        card.add_space(5.0);
                                        let servers = ui.ai_snapshot.mcp_servers.clone();
                                        if servers.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "No local MCP configs discovered yet (scans Antigravity, Gemini, Claude, Codex, Cursor, Windsurf).",
                                                )
                                                .size(9.8)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            for srv in servers.iter().take(12) {
                                                card.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(format!(
                                                            "[{}]",
                                                            srv.source_tool
                                                        ))
                                                        .monospace()
                                                        .size(9.2)
                                                        .color(c32(125, 211, 252, 255)),
                                                    );
                                                    let tip = if srv.args.is_empty() {
                                                        srv.target.clone()
                                                    } else {
                                                        format!(
                                                            "{} {}",
                                                            srv.target,
                                                            srv.args.join(" ")
                                                        )
                                                    };
                                                    h.label(
                                                        egui::RichText::new(truncate_str(
                                                            &srv.name, 15,
                                                        ))
                                                        .strong()
                                                        .size(10.2)
                                                        .color(c32(248, 250, 252, 255)),
                                                    )
                                                    .on_hover_text(tip);
                                                    let can_mount =
                                                        cfg!(windows) || srv.is_remote_url;
                                                    if can_mount {
                                                        h.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |r| {
                                                                if r.small_button("Mount").clicked()
                                                                {
                                                                    if cfg!(windows) {
                                                                        ui.vfs_mode =
                                                                            VirtualFolderMode::McpmountWinFsp;
                                                                        ui.vfs_mount_input =
                                                                            pick_free_windows_drive_letter();
                                                                        ui.vfs_mcp_server_name =
                                                                            srv.name.clone();
                                                                        ui.vfs_mcp_is_remote =
                                                                            srv.is_remote_url;
                                                                        if srv.is_remote_url {
                                                                            ui.vfs_mcp_url_input =
                                                                                srv.target.clone();
                                                                        } else {
                                                                            ui.vfs_mcp_cmd_input =
                                                                                srv.target.clone();
                                                                            ui.vfs_mcp_args_input =
                                                                                srv.args.join(" ");
                                                                        }
                                                                    } else {
                                                                        ui.vfs_mode =
                                                                            VirtualFolderMode::McpfsFuse;
                                                                        ui.vfs_mcp_url_input =
                                                                            srv.target.clone();
                                                                        ui.vfs_mount_input = format!(
                                                                            "/tmp/mcpfs-{}",
                                                                            srv.name
                                                                        );
                                                                    }
                                                                    ui.vfs_mounts_cache = platform
                                                                        .0
                                                                        .list_virtual_mounts();
                                                                    ui.show_virtual_folders_modal =
                                                                        true;
                                                                }
                                                            },
                                                        );
                                                    }
                                                });
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 4: Open Focused Voxel in Installed IDEs
                                let ides = ui.ai_snapshot.ides.clone();
                                if !ides.is_empty() {
                                    egui::Frame::NONE
                                        .fill(c32(10, 16, 27, 224))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 80)))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(sc, |card| {
                                            card.set_width(card_inner_w);
                                            card.label(
                                                egui::RichText::new("■ OPEN THIS VOXEL IN IDE")
                                                    .monospace()
                                                    .size(9.8)
                                                    .strong()
                                                    .color(c32(125, 211, 252, 255)),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|w| {
                                                for ide in &ides {
                                                    if w.small_button(format!("▸ {}", ide.name))
                                                        .clicked()
                                                    {
                                                        match launch_ide_target(
                                                            ide,
                                                            &active_node.full_path,
                                                        ) {
                                                            Ok(_) => {
                                                                state.record_activity(
                                                                    &active_node.full_path,
                                                                    ActivityKind::Agent,
                                                                    format!(
                                                                        "Opened in {}",
                                                                        ide.name
                                                                    ),
                                                                );
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Opened {} in {}",
                                                                        active_node.name, ide.name
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                state.status_toast =
                                                                    Some((e, now, true));
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                }
                            });
                    }
                    DrawerTab::Markdown => {
                        let scan_target = if ui.md_scope_entire_root {
                            tree.root_path.clone()
                        } else {
                            active_node.full_path.clone()
                        };
                        if ui.md_cache_folder != scan_target {
                            ui.md_cache_folder = scan_target.clone();
                            ui.md_docs = scan_markdown_folder(&scan_target);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("left_markdown_hub_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);

                                // Header + Scope + Quick AI Markdown Creators
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(163, 230, 53, 120)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ AI MARKDOWN SCANNER & EDITOR")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(163, 230, 53, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻ Rescan").clicked() {
                                                        ui.md_docs =
                                                            scan_markdown_folder(&scan_target);
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|h| {
                                            if h.selectable_label(
                                                ui.md_scope_entire_root,
                                                "Entire Workspace",
                                            )
                                            .clicked()
                                            {
                                                ui.md_scope_entire_root = true;
                                                ui.md_cache_folder.clear();
                                            }
                                            if h.selectable_label(
                                                !ui.md_scope_entire_root,
                                                "This Voxel Only",
                                            )
                                            .clicked()
                                            {
                                                ui.md_scope_entire_root = false;
                                                ui.md_cache_folder.clear();
                                            }
                                            h.separator();
                                            if h.selectable_label(
                                                !ui.md_filter_ai_only,
                                                format!("All ({})", ui.md_docs.len()),
                                            )
                                            .clicked()
                                            {
                                                ui.md_filter_ai_only = false;
                                            }
                                            let ai_cnt = ui
                                                .md_docs
                                                .iter()
                                                .filter(|d| d.role.is_ai_context())
                                                .count();
                                            if h.selectable_label(
                                                ui.md_filter_ai_only,
                                                format!("AI Context ({ai_cnt})"),
                                            )
                                            .on_hover_text(
                                                "AGENTS.md, CLAUDE.md, GEMINI.md, SKILL.md, .cursorrules & prompts/",
                                            )
                                            .clicked()
                                            {
                                                ui.md_filter_ai_only = true;
                                            }
                                        });
                                        card.add_space(5.0);
                                        card.add(
                                            egui::TextEdit::singleline(&mut ui.md_search_query)
                                                .desired_width(card_inner_w - 8.0)
                                                .hint_text("Filter by filename, heading, or #tag…"),
                                        );
                                        card.add_space(5.0);
                                        card.horizontal_wrapped(|h| {
                                            for (fname, template) in [
                                                (
                                                    "AGENTS.md",
                                                    "# Agent Instructions\n\n## Project Rules\n- \n\n## Build & Verify\n- \n",
                                                ),
                                                (
                                                    "CLAUDE.md",
                                                    "# Claude Context\n\nSee `AGENTS.md` for shared rules.\n",
                                                ),
                                                (
                                                    "GEMINI.md",
                                                    "# Gemini Context\n\nSee `AGENTS.md` for shared rules.\n",
                                                ),
                                                (
                                                    "SKILL.md",
                                                    "---\nname: new-skill\ndescription: Describe when an agent should load this skill.\n---\n\n# Instructions\n\n1. \n",
                                                ),
                                            ] {
                                                if h.small_button(format!("+ {fname}"))
                                                    .on_hover_text(format!(
                                                        "Create/open {fname} in {} and launch built-in Markdown editor",
                                                        active_node.name
                                                    ))
                                                    .clicked()
                                                {
                                                    let p = active_node.full_path.join(fname);
                                                    if !p.exists() {
                                                        let _ = fs::write(&p, template);
                                                        state.record_activity(
                                                            &active_node.full_path,
                                                            ActivityKind::Created,
                                                            format!("Created {fname}"),
                                                        );
                                                        trigger_rescan = true;
                                                        ui.md_cache_folder.clear();
                                                    }
                                                    if let Ok(txt) = fs::read_to_string(&p) {
                                                        ui.md_editor_path = Some(p);
                                                        ui.md_editor_content = txt;
                                                        ui.md_editor_dirty = false;
                                                    }
                                                }
                                            }
                                            if h.small_button("↻ INDEX.md").clicked() {
                                                match scaffold_workspace_blueprint(
                                                    &active_node.full_path,
                                                    WorkspaceBlueprint::MarkdownDocs,
                                                ) {
                                                    Ok(msg) => {
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                        ui.md_cache_folder.clear();
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(6.0);

                                let q = ui.md_search_query.trim().to_ascii_lowercase();
                                let filtered: Vec<MarkdownDocSummary> = ui
                                    .md_docs
                                    .iter()
                                    .filter(|d| !ui.md_filter_ai_only || d.role.is_ai_context())
                                    .filter(|d| {
                                        q.is_empty()
                                            || d.rel_name.to_ascii_lowercase().contains(&q)
                                            || d.title.to_ascii_lowercase().contains(&q)
                                            || d.tags
                                                .iter()
                                                .any(|t| t.to_ascii_lowercase().contains(&q))
                                    })
                                    .cloned()
                                    .collect();

                                if filtered.is_empty() {
                                    sc.label(
                                        egui::RichText::new(
                                            "No Markdown files matched. Try 'Entire Workspace' or click + AGENTS.md above.",
                                        )
                                        .monospace()
                                        .size(10.0)
                                        .color(c32(148, 163, 184, 255)),
                                    );
                                } else {
                                    for doc in filtered {
                                        let [r, g, b] = doc.role.rgb();
                                        egui::Frame::NONE
                                            .fill(c32(12, 19, 32, 224))
                                            .corner_radius(egui::CornerRadius::ZERO)
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(r, g, b, 85),
                                            ))
                                            .inner_margin(egui::Margin::symmetric(8, 6))
                                            .show(sc, |row| {
                                                row.set_width(card_inner_w);
                                                row.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(format!(
                                                            "[{}]",
                                                            doc.role.badge()
                                                        ))
                                                        .monospace()
                                                        .strong()
                                                        .size(9.3)
                                                        .color(c32(r, g, b, 255)),
                                                    );
                                                    if h.link(
                                                        egui::RichText::new(truncate_str(
                                                            &doc.rel_name,
                                                            32,
                                                        ))
                                                        .monospace()
                                                        .strong()
                                                        .size(10.5)
                                                        .color(c32(248, 250, 252, 255)),
                                                    )
                                                    .on_hover_text(format!(
                                                        "Open '{}' in built-in Markdown Editor & Preview",
                                                        doc.rel_name
                                                    ))
                                                    .clicked()
                                                    {
                                                        if let Ok(txt) =
                                                            fs::read_to_string(&doc.path)
                                                        {
                                                            ui.md_editor_path =
                                                                Some(doc.path.clone());
                                                            ui.md_editor_content = txt;
                                                            ui.md_editor_dirty = false;
                                                        }
                                                    }
                                                });
                                                row.label(
                                                    egui::RichText::new(format!(
                                                        "{} · {}w · {}/{} tasks {}",
                                                        truncate_str(&doc.title, 26),
                                                        doc.words,
                                                        doc.tasks_done,
                                                        doc.tasks_open + doc.tasks_done,
                                                        doc.tags.join(" ")
                                                    ))
                                                    .monospace()
                                                    .size(9.3)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                            });
                                        sc.add_space(4.0);
                                    }
                                }
                            });
                    }
                    DrawerTab::Vault => {
                        let cfg_dir = platform.0.config_dir();
                        if !ui.vault_loaded {
                            ui.vault_loaded = true;
                            match load_vault(&cfg_dir) {
                                Ok(entries) => {
                                    ui.vault_entries = entries;
                                    ui.vault_error = None;
                                }
                                Err(e) => {
                                    ui.vault_error = Some(e);
                                }
                            }
                        }
                        if ui.vault_audit_folder != active_node.full_path {
                            ui.vault_audit_folder = active_node.full_path.clone();
                            ui.vault_audit = audit_folder_secrets(&active_node.full_path);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("left_secrets_vault_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);

                                // CARD 1: Encrypted Vault Status + Folder .env / .gitignore Safety Audit
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(245, 158, 11, 130)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ SECRETS VAULT (GIT · .ENV · AI)")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(251, 191, 36, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻").clicked() {
                                                        ui.vault_loaded = false;
                                                        ui.vault_audit_folder.clear();
                                                    }
                                                },
                                            );
                                        });
                                        card.label(
                                            egui::RichText::new(format!(
                                                "Encryption: {}",
                                                encryption_backend_label()
                                            ))
                                            .monospace()
                                            .size(9.3)
                                            .color(c32(127, 227, 181, 255)),
                                        );
                                        if let Some(ref verr) = ui.vault_error {
                                            card.label(
                                                egui::RichText::new(verr)
                                                    .size(9.8)
                                                    .color(c32(248, 113, 113, 255)),
                                            );
                                        }
                                        card.add_space(5.0);
                                        let aud = ui.vault_audit.clone();
                                        let unshielded =
                                            aud.has_dotenv && !aud.dotenv_ignored_by_git;
                                        card.label(
                                            egui::RichText::new(format!(
                                                "Folder '{}': .env={} ({} keys) · .gitignore={}",
                                                truncate_str(&active_node.name, 16),
                                                if aud.has_dotenv { "present" } else { "none" },
                                                aud.dotenv_key_count,
                                                if aud.dotenv_ignored_by_git {
                                                    "SHIELDED"
                                                } else if aud.has_dotenv {
                                                    "UNPROTECTED!"
                                                } else {
                                                    "not configured"
                                                }
                                            ))
                                            .monospace()
                                            .size(9.5)
                                            .color(if unshielded {
                                                c32(248, 113, 113, 255)
                                            } else if aud.dotenv_ignored_by_git {
                                                c32(127, 227, 181, 255)
                                            } else {
                                                c32(148, 163, 184, 255)
                                            }),
                                        );
                                        if !aud.sensitive_files.is_empty() {
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Sensitive files: {}",
                                                    aud.sensitive_files.join(", ")
                                                ))
                                                .monospace()
                                                .size(9.3)
                                                .color(c32(251, 191, 36, 255)),
                                            );
                                        }
                                        card.add_space(5.0);
                                        card.horizontal_wrapped(|h| {
                                            if !aud.dotenv_ignored_by_git {
                                                let sh_btn = egui::Button::new(
                                                    egui::RichText::new(
                                                        "▸ Shield .env in .gitignore",
                                                    )
                                                    .strong()
                                                    .size(10.0)
                                                    .color(c32(248, 250, 252, 255)),
                                                )
                                                .fill(c32(245, 158, 11, 75))
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    c32(251, 191, 36, 200),
                                                ));
                                                if h.add(sh_btn).clicked() {
                                                    match shield_gitignore(&active_node.full_path) {
                                                        Ok(msg) => {
                                                            ui.vault_audit_folder.clear();
                                                            state.status_toast =
                                                                Some((msg, now, false));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast =
                                                                Some((e, now, true));
                                                        }
                                                    }
                                                }
                                            }
                                            if aud.has_dotenv
                                                && h.small_button("▸ Import .env").clicked()
                                            {
                                                match import_dotenv_into_vault(
                                                    &active_node.full_path,
                                                    &mut ui.vault_entries,
                                                ) {
                                                    Ok(cnt) => {
                                                        match save_vault(
                                                            &cfg_dir,
                                                            &ui.vault_entries,
                                                        ) {
                                                            Ok(_) => {
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Imported & encrypted {cnt} key(s) from .env"
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                state.status_toast =
                                                                    Some((e, now, true));
                                                            }
                                                        }
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                            let export_owned: Vec<SecretEntry> = {
                                                let checked: Vec<SecretEntry> = ui
                                                    .vault_entries
                                                    .iter()
                                                    .filter(|e| {
                                                        ui.vault_selected_keys.contains(&e.key)
                                                    })
                                                    .cloned()
                                                    .collect();
                                                if checked.is_empty() {
                                                    ui.vault_entries.clone()
                                                } else {
                                                    checked
                                                }
                                            };
                                            let export_set: Vec<&SecretEntry> =
                                                export_owned.iter().collect();
                                            if !export_set.is_empty()
                                                && h.small_button(if ui
                                                    .vault_selected_keys
                                                    .is_empty()
                                                {
                                                    "▸ Export All -> .env"
                                                } else {
                                                    "▸ Export Checked -> .env"
                                                })
                                                .on_hover_text(
                                                    "Writes selected secrets to .env AND automatically shields .env in .gitignore",
                                                )
                                                .clicked()
                                            {
                                                match export_vault_to_dotenv(
                                                    &active_node.full_path,
                                                    &export_set,
                                                    true,
                                                ) {
                                                    Ok(msg) => {
                                                        ui.vault_audit_folder.clear();
                                                        state.record_activity(
                                                            &active_node.full_path,
                                                            ActivityKind::Created,
                                                            "Exported .env from Vault".to_string(),
                                                        );
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                            if h.small_button("▸ .env.example")
                                                .on_hover_text(
                                                    "Writes key names only (zero values) to .env.example — safe to commit to Git",
                                                )
                                                .clicked()
                                            {
                                                match generate_dotenv_example(
                                                    &active_node.full_path,
                                                    &export_set,
                                                ) {
                                                    Ok(msg) => {
                                                        ui.vault_audit_folder.clear();
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                            if vault_dir(&cfg_dir).exists()
                                                && h.small_button("📂 Vault Dir").clicked()
                                            {
                                                platform.0.open_in_file_manager(&vault_dir(&cfg_dir));
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // CARD 2: Add / Update Encrypted Secret
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 228))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 95)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("+ ADD / UPDATE ENCRYPTED SECRET")
                                                .monospace()
                                                .size(9.8)
                                                .strong()
                                                .color(c32(125, 211, 252, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|p| {
                                            for (preset_k, grp) in [
                                                ("OPENAI_API_KEY", SecretGroup::AiApiKeys),
                                                ("ANTHROPIC_API_KEY", SecretGroup::AiApiKeys),
                                                ("GEMINI_API_KEY", SecretGroup::AiApiKeys),
                                                ("GITHUB_TOKEN", SecretGroup::GitAndSsh),
                                                ("HF_TOKEN", SecretGroup::AiApiKeys),
                                            ] {
                                                if p.small_button(preset_k).clicked() {
                                                    ui.vault_new_key = preset_k.to_string();
                                                    ui.vault_new_group = grp;
                                                }
                                            }
                                        });
                                        card.add_space(4.0);
                                        card.horizontal(|r| {
                                            r.label("Key:");
                                            r.add(
                                                egui::TextEdit::singleline(&mut ui.vault_new_key)
                                                    .desired_width((card_inner_w - 50.0).max(120.0))
                                                    .hint_text("OPENAI_API_KEY"),
                                            );
                                        });
                                        card.horizontal(|r| {
                                            r.label("Val:");
                                            let hide_val = !ui.vault_new_value_visible;
                                            r.add(
                                                egui::TextEdit::singleline(&mut ui.vault_new_value)
                                                    .password(hide_val)
                                                    .desired_width((card_inner_w - 92.0).max(100.0))
                                                    .hint_text("Secret token / key"),
                                            );
                                            if r.small_button(if ui.vault_new_value_visible {
                                                "Hide"
                                            } else {
                                                "Show"
                                            })
                                            .clicked()
                                            {
                                                ui.vault_new_value_visible =
                                                    !ui.vault_new_value_visible;
                                            }
                                        });
                                        card.horizontal_wrapped(|r| {
                                            for g in ALL_SECRET_GROUPS {
                                                r.selectable_value(
                                                    &mut ui.vault_new_group,
                                                    g,
                                                    g.label(),
                                                );
                                            }
                                        });
                                        card.add_space(4.0);
                                        if card.button("✓ Save to Encrypted Vault").clicked() {
                                            let key = ui.vault_new_key.trim().to_string();
                                            let val = ui.vault_new_value.trim().to_string();
                                            if key.is_empty() || val.is_empty() {
                                                state.status_toast = Some((
                                                    "Enter both a Key name and Secret value."
                                                        .to_string(),
                                                    now,
                                                    true,
                                                ));
                                            } else {
                                                let ts = now_epoch_ms();
                                                let new_grp = ui.vault_new_group;
                                                let new_note = ui.vault_new_note.trim().to_string();
                                                if let Some(ex) = ui
                                                    .vault_entries
                                                    .iter_mut()
                                                    .find(|e| e.key == key)
                                                {
                                                    ex.value = val;
                                                    ex.group = new_grp;
                                                    ex.note = new_note;
                                                    ex.updated_ms = ts;
                                                } else {
                                                    ui.vault_entries.push(SecretEntry {
                                                        key: key.clone(),
                                                        value: val,
                                                        group: new_grp,
                                                        note: new_note,
                                                        updated_ms: ts,
                                                    });
                                                    ui.vault_entries
                                                        .sort_by(|a, b| a.key.cmp(&b.key));
                                                }
                                                match save_vault(&cfg_dir, &ui.vault_entries) {
                                                    Ok(_) => {
                                                        ui.vault_new_key.clear();
                                                        ui.vault_new_value.clear();
                                                        ui.vault_new_note.clear();
                                                        ui.vault_error = None;
                                                        state.status_toast = Some((
                                                            format!(
                                                                "Encrypted & stored secret '{key}'"
                                                            ),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(e) => {
                                                        ui.vault_error = Some(e.clone());
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 3: Stored Secrets List (Masked by default)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 70)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal_wrapped(|h| {
                                            if h.selectable_label(
                                                ui.vault_filter_group.is_none(),
                                                format!("All ({})", ui.vault_entries.len()),
                                            )
                                            .clicked()
                                            {
                                                ui.vault_filter_group = None;
                                            }
                                            for g in ALL_SECRET_GROUPS {
                                                if h.selectable_label(
                                                    ui.vault_filter_group == Some(g),
                                                    g.label(),
                                                )
                                                .clicked()
                                                {
                                                    ui.vault_filter_group = Some(g);
                                                }
                                            }
                                        });
                                        card.add_space(4.0);
                                        let list = ui.vault_entries.clone();
                                        let mut delete_key: Option<String> = None;
                                        if list.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "Vault is empty. Add an AI/Git/MCP key above or click 'Import .env'.",
                                                )
                                                .monospace()
                                                .size(9.5)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            for item in list {
                                                if let Some(fg) = ui.vault_filter_group {
                                                    if item.group != fg {
                                                        continue;
                                                    }
                                                }
                                                let mut checked =
                                                    ui.vault_selected_keys.contains(&item.key);
                                                let revealed =
                                                    ui.vault_revealed_keys.contains(&item.key);
                                                card.horizontal(|h| {
                                                    if h.checkbox(&mut checked, "").changed() {
                                                        if checked {
                                                            ui.vault_selected_keys
                                                                .push(item.key.clone());
                                                        } else {
                                                            ui.vault_selected_keys
                                                                .retain(|k| k != &item.key);
                                                        }
                                                    }
                                                    h.vertical(|v| {
                                                        v.label(
                                                            egui::RichText::new(&item.key)
                                                                .monospace()
                                                                .strong()
                                                                .size(10.2)
                                                                .color(c32(253, 230, 138, 255)),
                                                        );
                                                        v.label(
                                                            egui::RichText::new(if revealed {
                                                                item.value.clone()
                                                            } else {
                                                                item.masked_value()
                                                            })
                                                            .monospace()
                                                            .size(9.3)
                                                            .color(c32(148, 163, 184, 255)),
                                                        );
                                                    });
                                                    h.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |r| {
                                                            if r.small_button("✕")
                                                                .on_hover_text("Delete secret")
                                                                .clicked()
                                                            {
                                                                delete_key = Some(item.key.clone());
                                                            }
                                                            if r.small_button("Copy")
                                                                .on_hover_text("Copy secret value")
                                                                .clicked()
                                                            {
                                                                ctx.copy_text(item.value.clone());
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Copied '{}' to clipboard",
                                                                        item.key
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            if r.small_button(if revealed {
                                                                "Hide"
                                                            } else {
                                                                "Show"
                                                            })
                                                            .clicked()
                                                            {
                                                                if revealed {
                                                                    ui.vault_revealed_keys
                                                                        .retain(|k| k != &item.key);
                                                                } else {
                                                                    ui.vault_revealed_keys
                                                                        .push(item.key.clone());
                                                                }
                                                            }
                                                        },
                                                    );
                                                });
                                                card.separator();
                                            }
                                            if let Some(dk) = delete_key {
                                                ui.vault_entries.retain(|e| e.key != dk);
                                                ui.vault_selected_keys.retain(|k| k != &dk);
                                                ui.vault_revealed_keys.retain(|k| k != &dk);
                                                let _ = save_vault(&cfg_dir, &ui.vault_entries);
                                                state.status_toast = Some((
                                                    format!("Removed secret '{dk}' from Vault"),
                                                    now,
                                                    false,
                                                ));
                                            }
                                        }
                                    });
                            });
                    }
                }
            });
        if let Some(pos) = ctx.pointer_hover_pos() {
            if side_resp.response.rect.contains(pos) {
                pointer_in_left_drawer = true;
            }
        }
    }
    if trigger_rescan {
        if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
        let _ = fs_cmd.0.send(WatcherCommand::Rescan {
            include_system: state.include_system,
            include_symlinks: state.include_symlinks,
        });
    }

    /* ---------------- 4. BOTTOM FLOATING PIPE-NAV & FLIP DOCK ---------------- */
    let sibs = tree.siblings(active_id);
    let my_idx = active_node.sibling_index;
    let prev_sib = my_idx.checked_sub(1).and_then(|i| sibs.get(i)).copied();
    let next_sib = sibs.get(my_idx + 1).copied();
    let first_child = active_node.children.first().copied();
    let parent_id = active_node.parent;

    egui::Area::new(egui::Id::new("bottom_pipe_dock"))
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -14.0])
        .show(ctx, |area| {
            egui::Frame::window(area.style())
                .fill(c32(9, 14, 24, 232))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(area, |dock| {
                    dock.horizontal(|h| {
                        h.spacing_mut().item_spacing = egui::vec2(7.0, 4.0);

                        let left_label = prev_sib
                            .map(|id| format!("← {}", truncate_str(&tree.node(id).name, 14)))
                            .unwrap_or_else(|| "← Start (A–Z)".to_string());
                        if h.add_enabled(prev_sib.is_some(), egui::Button::new(left_label))
                            .on_hover_text("Follow Left pipe (← / A)")
                            .clicked()
                        {
                            pending_nav = prev_sib;
                        }

                        let up_label = first_child
                            .map(|id| {
                                if active_node.children.len() > 1 {
                                    format!(
                                        "↑ {} (+{})",
                                        truncate_str(&tree.node(id).name, 11),
                                        active_node.children.len() - 1
                                    )
                                } else {
                                    format!("↑ {}", truncate_str(&tree.node(id).name, 14))
                                }
                            })
                            .unwrap_or_else(|| "↑ No Subfolders".to_string());
                        if h.add_enabled(first_child.is_some(), egui::Button::new(up_label))
                            .on_hover_text("Follow Top 90° pipe into folder (↑ / W / Enter)")
                            .clicked()
                        {
                            pending_nav = first_child;
                        }

                        let down_label = parent_id
                            .map(|id| format!("↓ {}", truncate_str(&tree.node(id).name, 14)))
                            .unwrap_or_else(|| "↓ At Root".to_string());
                        if h.add_enabled(parent_id.is_some(), egui::Button::new(down_label))
                            .on_hover_text("Follow Bottom pipe back to parent (↓ / S / Backspace)")
                            .clicked()
                        {
                            pending_nav = parent_id;
                        }

                        let right_label = next_sib
                            .map(|id| format!("{} →", truncate_str(&tree.node(id).name, 14)))
                            .unwrap_or_else(|| "End (A–Z) →".to_string());
                        if h.add_enabled(next_sib.is_some(), egui::Button::new(right_label))
                            .on_hover_text("Follow Right pipe (→ / D)")
                            .clicked()
                        {
                            pending_nav = next_sib;
                        }

                        h.separator();

                        let flip_text = match state.active_face {
                            FaceKind::Front => "↻ Flip to Back (Specs)".to_string(),
                            FaceKind::Back => "↻ Back: Specs → Front".to_string(),
                            other => format!("↻ {} → Front", face_label(other)),
                        };
                        let flip_btn = egui::Button::new(
                            egui::RichText::new(flip_text)
                                .strong()
                                .color(c32(254, 243, 199, 255)),
                        )
                        .fill(if state.active_face != FaceKind::Front {
                            c32(245, 158, 11, 80)
                        } else {
                            c32(245, 158, 11, 42)
                        })
                        .stroke(egui::Stroke::new(1.0_f32, c32(245, 158, 11, 165)));
                        if h.add(flip_btn)
                            .on_hover_text(
                                "Click active voxel (or F) to flip Front ↔ Back · Hold & drag UP to view Bottom",
                            )
                            .clicked()
                        {
                            pending_flip = true;
                        }

                        h.separator();

                        if h.button("−").on_hover_text("Zoom out (Scroll down)").clicked() {
                            state.target_camera_z = (state.target_camera_z + 2.2).min(MAX_CAMERA_Z);
                        }
                        if h.button("Center")
                            .on_hover_text(
                                "Reset pan & zoom to active voxel (0) · Hold mouse wheel to pan",
                            )
                            .clicked()
                        {
                            state.target_camera_z = DEFAULT_CAMERA_Z;
                            state.target_camera_pan = Vec2::ZERO;
                        }
                        if h.button("+").on_hover_text("Zoom in (Scroll up)").clicked() {
                            state.target_camera_z = (state.target_camera_z - 2.2).max(MIN_CAMERA_Z);
                        }
                    });
                });
        });

    /* ---------------- 5. STATUS TOAST & PERSISTENT DISMISSIBLE NOTICE BANNER ---------------- */
    render_toasts_and_notices(ctx, &mut state, &mut ui, now);

    /* ---------------- 5b. FLOATING / LEFT-DOCKED PAN MINIMAP (when undocked from Right Panel) ---------------- */
    if show_minimap && !minimap_inline_right {
        render_pan_minimap(ctx, &mut state, &mut ui, active_node.name.as_str(), tree.root_id);
    }

    /* ---------------- 6. FLOATING HOVER TOOLTIP ---------------- */
    if let Some(ref hover) = state.hover {
        let pos = egui::pos2(hover.screen_pos.x + 18.0, hover.screen_pos.y + 18.0);
        egui::Area::new(egui::Id::new("scene_hover_tooltip"))
            .fixed_pos(pos)
            .interactable(false)
            .order(egui::Order::Tooltip)
            .show(ctx, |area| {
                egui::Frame::window(area.style())
                    .fill(c32(9, 14, 28, 242))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(area, |tt| {
                        tt.label(
                            egui::RichText::new(&hover.title)
                                .strong()
                                .size(13.0)
                                .color(c32(248, 250, 252, 255)),
                        );
                        tt.label(
                            egui::RichText::new(&hover.meta)
                                .monospace()
                                .size(11.0)
                                .color(c32(56, 189, 248, 255)),
                        );
                        tt.label(
                            egui::RichText::new(&hover.hint)
                                .size(11.0)
                                .color(c32(148, 163, 184, 255)),
                        );
                    });
            });
    }

    /* ---------------- 6b. FLOATING 3D VOXEL ACTIVITY CALLOUTS & OFF-SCREEN EDGE RADAR ---------------- */
    if !state.projected_callouts.is_empty() && !modal_open {
        let callouts = state.projected_callouts.clone();
        let mut stack_per_node: HashMap<NodeId, usize> = HashMap::new();
        let mut off_screen_items = Vec::new();

        for c in &callouts {
            if c.on_screen {
                let stack_idx = *stack_per_node.entry(c.node_id).or_insert(0);
                *stack_per_node.entry(c.node_id).or_insert(0) += 1;
                let a = (c.alpha * 245.0).clamp(40.0, 245.0) as u8;
                let border_a = (c.alpha * 230.0).clamp(40.0, 230.0) as u8;
                let pos = egui::pos2(
                    (c.screen_pos.x - 86.0).max(8.0),
                    (c.screen_pos.y - 34.0 - (stack_idx as f32) * 32.0).max(66.0),
                );
                egui::Area::new(egui::Id::new(("voxel_callout", c.node_id, stack_idx)))
                    .fixed_pos(pos)
                    .order(egui::Order::Foreground)
                    .show(ctx, |area| {
                        let fill_col = if c.is_alert {
                            c32(45, 10, 14, a)
                        } else {
                            c32(8, 14, 24, a)
                        };
                        let resp = egui::Frame::NONE
                            .fill(fill_col)
                            .corner_radius(egui::CornerRadius::ZERO)
                            .stroke(egui::Stroke::new(
                                1.2_f32,
                                c32(c.rgb[0], c.rgb[1], c.rgb[2], border_a),
                            ))
                            .inner_margin(egui::Margin::symmetric(7, 4))
                            .show(area, |box_ui| {
                                box_ui.horizontal(|h| {
                                    h.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);
                                    h.label(
                                        egui::RichText::new(format!("[{}]", c.callsign))
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(c32(c.rgb[0], c.rgb[1], c.rgb[2], a)),
                                    );
                                    h.label(
                                        egui::RichText::new(&c.action_label)
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(c32(248, 250, 252, a)),
                                    );
                                    h.label(
                                        egui::RichText::new(truncate_str(&c.file_label, 22))
                                            .monospace()
                                            .size(9.5)
                                            .color(c32(203, 213, 225, a)),
                                    );
                                });
                            });
                        if resp.response.interact(egui::Sense::click()).clicked() {
                            pending_nav = Some(c.node_id);
                        }
                    });
            } else {
                off_screen_items.push(c.clone());
            }
        }

        // Off-screen clickable edge radar pills (so you never miss AI work in another branch!)
        if !off_screen_items.is_empty() || !state.out_of_root_events.is_empty() {
            let left_offset = if ui.drawer_open { 408.0 } else { 14.0 };
            let out_of_root = state.out_of_root_events.clone();
            egui::Area::new(egui::Id::new("offscreen_activity_radar"))
                .anchor(egui::Align2::LEFT_TOP, [left_offset, 78.0])
                .order(egui::Order::Foreground)
                .show(ctx, |area| {
                    for c in off_screen_items.iter().take(4) {
                        let btn = egui::Button::new(
                            egui::RichText::new(format!(
                                "⚡ [{}] {} {} ({}) →",
                                c.callsign,
                                c.action_label,
                                truncate_str(&c.file_label, 18),
                                truncate_str(&c.node_name, 14)
                            ))
                            .monospace()
                            .size(9.8)
                            .color(c32(c.rgb[0], c.rgb[1], c.rgb[2], 255)),
                        )
                        .fill(if c.is_alert {
                            c32(50, 12, 16, 236)
                        } else {
                            c32(9, 15, 27, 232)
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            c32(c.rgb[0], c.rgb[1], c.rgb[2], 195),
                        ));
                        if area
                            .add(btn)
                            .on_hover_text("Off-screen activity — click to glide straight to this voxel")
                            .clicked()
                        {
                            pending_nav = Some(c.node_id);
                        }
                        area.add_space(3.0);
                    }
                    for o in out_of_root.iter().take(3) {
                        let btn = egui::Button::new(
                            egui::RichText::new(format!(
                                "⚡ [{}] {} {} (outside root) · Open →",
                                o.callsign,
                                o.action_label,
                                truncate_str(&o.file_label, 20),
                            ))
                            .monospace()
                            .size(9.8)
                            .color(c32(o.rgb[0], o.rgb[1], o.rgb[2], 255)),
                        )
                        .fill(c32(16, 14, 30, 236))
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            c32(o.rgb[0], o.rgb[1], o.rgb[2], 195),
                        ));
                        if area
                            .add(btn)
                            .on_hover_text(format!(
                                "AI active outside current root: {} — click to open that folder as root",
                                o.folder_path.display()
                            ))
                            .clicked()
                        {
                            if o.folder_path.exists() && o.folder_path.is_dir() {
                                pending_set_root = Some(o.folder_path.clone());
                            }
                        }
                        area.add_space(3.0);
                    }
                });
        }
    } else if !state.out_of_root_events.is_empty() && !modal_open {
        let left_offset = if ui.drawer_open { 408.0 } else { 14.0 };
        let out_of_root = state.out_of_root_events.clone();
        egui::Area::new(egui::Id::new("out_of_root_activity_radar"))
            .anchor(egui::Align2::LEFT_TOP, [left_offset, 78.0])
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                for o in out_of_root.iter().take(3) {
                    let btn = egui::Button::new(
                        egui::RichText::new(format!(
                            "⚡ [{}] {} {} (outside root) · Open →",
                            o.callsign,
                            o.action_label,
                            truncate_str(&o.file_label, 20),
                        ))
                        .monospace()
                        .size(9.8)
                        .color(c32(o.rgb[0], o.rgb[1], o.rgb[2], 255)),
                    )
                    .fill(c32(16, 14, 30, 236))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        c32(o.rgb[0], o.rgb[1], o.rgb[2], 195),
                    ));
                    if area
                        .add(btn)
                        .on_hover_text(format!(
                            "AI active outside current root: {} — click to open that folder as root",
                            o.folder_path.display()
                        ))
                        .clicked()
                    {
                        if o.folder_path.exists() && o.folder_path.is_dir() {
                            pending_set_root = Some(o.folder_path.clone());
                        }
                    }
                    area.add_space(3.0);
                }
            });
    }

    /* ---------------- 6c. VEXPL-OWNED LIVE TELEMETRY TERMINAL WIDGET ---------------- */
    if ui.show_telemetry_terminal {
        let left_x = if ui.drawer_open { 406.0 } else { 14.0 };
        let term_resp = egui::Area::new(egui::Id::new("vexpl_live_telemetry_terminal"))
            .anchor(egui::Align2::LEFT_BOTTOM, [left_x, -58.0])
            .order(egui::Order::Middle)
            .show(ctx, |area| {
                egui::Frame::NONE
                    .fill(c32(7, 11, 20, 238))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 95)))
                    .inner_margin(egui::Margin::symmetric(9, 6))
                    .show(area, |box_ui| {
                        box_ui.set_width(530.0);
                        // Terminal Header + Live Counters + Controls
                        box_ui.horizontal(|h| {
                            h.label(
                                egui::RichText::new("■ VEXPL TELEMETRY")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(127, 227, 181, 255)),
                            );
                            let tc = &state.telemetry_counters;
                            h.label(
                                egui::RichText::new(format!(
                                    "+{} ~{} -{} P:{} ⚠:{}",
                                    tc.created, tc.modified, tc.removed, tc.perms, tc.alerts
                                ))
                                .monospace()
                                .size(9.5)
                                .color(if tc.alerts > 0 {
                                    c32(251, 191, 36, 255)
                                } else {
                                    c32(148, 163, 184, 255)
                                }),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("✕")
                                    .on_hover_text("Hide Telemetry Terminal (toggle via top bar '■ Log')")
                                    .clicked()
                                {
                                    ui.show_telemetry_terminal = false;
                                }
                                if r.small_button("⚙ Watchdog").clicked() {
                                    ui.show_watchdog_manager = true;
                                }
                                if r.small_button("Clear").clicked() {
                                    state.telemetry_lines.clear();
                                    state.telemetry_paused = !state.telemetry_paused;
                                }
                            });
                        });

                        // Filter Strip
                        box_ui.horizontal_wrapped(|f| {
                            f.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                            for (idx, lbl) in [
                                (0u8, "All"),
                                (1, "Agents"),
                                (2, "Disk"),
                                (3, "Writes"),
                                (4, "Deletes"),
                                (5, "Perms"),
                                (6, "Alerts"),
                            ] {
                                f.selectable_value(&mut ui.telemetry_filter, idx, lbl);
                            }
                        });
                        box_ui.separator();

                        // Live Ground-Truth Event Stream
                        egui::ScrollArea::vertical()
                            .id_salt("vexpl_telemetry_lines_scroll")
                            .max_height(124.0)
                            .auto_shrink([false, false])
                            .show(box_ui, |sc| {
                                let lines: Vec<_> = state
                                    .telemetry_lines
                                    .iter()
                                    .filter(|e| match ui.telemetry_filter {
                                        1 => e.is_agent,
                                        2 => !e.is_agent && !e.is_alert,
                                        3 => matches!(
                                            e.kind,
                                            ActivityKind::Created
                                                | ActivityKind::Modified
                                                | ActivityKind::Rename
                                        ),
                                        4 => e.kind == ActivityKind::Removed,
                                        5 => e.kind == ActivityKind::Permission,
                                        6 => e.is_alert,
                                        _ => true,
                                    })
                                    .take(40)
                                    .cloned()
                                    .collect();

                                if lines.is_empty() {
                                    sc.label(
                                        egui::RichText::new(
                                            "Watching OS kernel events + AI Agent Bridge (CREATE · WRITE · DELETE · PERM · WATCHDOG)…",
                                        )
                                        .monospace()
                                        .size(9.5)
                                        .color(c32(100, 116, 139, 255)),
                                    );
                                } else {
                                    for entry in lines {
                                        let col = c32(
                                            entry.actor_rgb[0],
                                            entry.actor_rgb[1],
                                            entry.actor_rgb[2],
                                            255,
                                        );
                                        let kind_rgb = entry.kind.rgb();
                                        let kind_col = if entry.is_alert {
                                            col
                                        } else {
                                            c32(kind_rgb[0], kind_rgb[1], kind_rgb[2], 255)
                                        };
                                        sc.horizontal(|row| {
                                            row.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);
                                            row.label(
                                                egui::RichText::new(&entry.time_str)
                                                    .monospace()
                                                    .size(9.3)
                                                    .color(c32(100, 116, 139, 255)),
                                            );
                                            row.label(
                                                egui::RichText::new(format!(
                                                    "[{}]",
                                                    entry.callsign
                                                ))
                                                .monospace()
                                                .strong()
                                                .size(9.3)
                                                .color(col),
                                            )
                                            .on_hover_text(&entry.actor);
                                            row.label(
                                                egui::RichText::new(if entry.is_alert {
                                                    &entry.detail
                                                } else {
                                                    entry.kind.label()
                                                })
                                                .monospace()
                                                .strong()
                                                .size(9.3)
                                                .color(kind_col),
                                            );
                                            row.label(
                                                egui::RichText::new(truncate_str(
                                                    &entry.file_label,
                                                    34,
                                                ))
                                                .monospace()
                                                .size(9.5)
                                                .color(if entry.is_alert {
                                                    c32(254, 226, 226, 255)
                                                } else {
                                                    c32(226, 232, 240, 255)
                                                }),
                                            )
                                            .on_hover_text(entry.full_path.to_string_lossy().as_ref());
                                            row.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |acts| {
                                                    if entry.full_path.is_file()
                                                        && acts
                                                            .small_button("Edit")
                                                            .on_hover_text("Open file inline")
                                                            .clicked()
                                                    {
                                                        if let Ok(txt) =
                                                            fs::read_to_string(&entry.full_path)
                                                        {
                                                            let same_file = ui
                                                                .editing_file_path
                                                                .as_ref()
                                                                .map_or(false, |p| {
                                                                    normalize_path_cmp(p)
                                                                        == normalize_path_cmp(
                                                                            &entry.full_path,
                                                                        )
                                                                });
                                                            if !same_file {
                                                                ui.editing_file_path =
                                                                    Some(entry.full_path.clone());
                                                                ui.editing_prev_content = txt.clone();
                                                                ui.editing_file_content = txt;
                                                                ui.editing_file_dirty = false;
                                                                ui.editing_live_diff.clear();
                                                                ui.editing_diff_stats = (0, 0);
                                                                ui.editing_external_changed = None;
                                                            }
                                                            ui.editing_last_agent_badge = Some((
                                                                format!(
                                                                    "[{}] {}",
                                                                    entry.callsign,
                                                                    entry.kind.label()
                                                                ),
                                                                entry.actor_rgb,
                                                                entry.time_str.clone(),
                                                                now,
                                                            ));
                                                            ui.show_ide_editor = true;
                                                        }
                                                    }
                                                    if let Some(nid) = entry.node_id {
                                                        if acts
                                                            .small_button("Go")
                                                            .on_hover_text("Glide camera to voxel")
                                                            .clicked()
                                                        {
                                                            pending_nav = Some(nid);
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    }
                                }
                            });
                    });
            });
        if let Some(pos) = ctx.pointer_hover_pos() {
            if term_resp.response.rect.contains(pos) {
                pointer_in_left_drawer = true;
            }
        }
    }

    /* ---------------- 7. MODALS (Set Root by Path, Drive Warning, Hotkey Station, Virtual Folders, Help, About) ---------------- */
    if let Some((new_root, confirmed)) = render_modals(
        ctx,
        &platform,
        &mut ui,
        &mut state,
        &mut hotkeys,
        &current_root_path,
        &fs_cmd,
        now,
    ) {
        if confirmed {
            apply_new_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now, true);
        } else {
            pending_set_root = Some(new_root);
        }
    }

    // Apply deferred actions cleanly
    for act in pending_actions {
        execute_action(
            act,
            &platform,
            &mut state,
            &mut ui,
            &mut tex_cache,
            &mut images,
            &fs_cmd,
            now,
        );
    }
    if let Some(new_root) = pending_set_root {
        request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
    }
    if pending_flip {
        state.trigger_flip();
    }
    if let Some(id) = pending_nav {
        state.navigate_to(id);
    }
    if let Some(id) = pending_jump_instant {
        state.set_active_immediate(id);
    }

    // Re-sample pointer ownership AFTER all panels, side drawers, widgets, and modals have laid out
    // so wheel scrolling and clicks over any UI panel never bleed through into the 3D scene!
    state.ui_wants_pointer = pointer_in_left_drawer
        || pointer_in_right_drawer
        || ctx.is_pointer_over_area()
        || ctx.wants_pointer_input()
        || ctx.is_using_pointer();
    state.ui_blocks_pan = modal_open
        || pointer_in_left_drawer
        || pointer_in_right_drawer
        || ctx.wants_pointer_input()
        || ctx.is_using_pointer();
    state.ui_wants_keyboard = ctx.wants_keyboard_input();
}

#[allow(clippy::too_many_arguments)]
fn execute_action(
    action: Action,
    platform: &PlatformHandle,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tex_cache: &mut VoxelTextureCache,
    images: &mut Assets<Image>,
    fs_cmd: &FsCommandSender,
    now: f64,
) {
    let current_root = state
        .tree
        .as_ref()
        .map(|t| t.root_path.clone())
        .unwrap_or_else(|| platform.0.default_root());

    let active_info = state.tree.as_ref().map(|tree| {
        let aid = state.active_id.min(tree.nodes.len() - 1);
        (aid, tree.node(aid).clone(), tree.root_id, tree.siblings(aid))
    });

    match action {
        // ---- GO ----
        Action::GoRoot => {
            if let Some((_, _, root_id, _)) = active_info {
                state.set_active_immediate(root_id);
            }
        }
        Action::GoParent => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, _)) = active_info {
                    if let Some(pid) = node.parent {
                        state.navigate_to(pid);
                    }
                }
            }
        }
        Action::GoFirstChild => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, _)) = active_info {
                    if let Some(&cid) = node.children.first() {
                        state.navigate_to(cid);
                    }
                }
            }
        }
        Action::GoPrevSibling => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, sibs)) = active_info {
                    if let Some(&prev) = node.sibling_index.checked_sub(1).and_then(|i| sibs.get(i))
                    {
                        state.navigate_to(prev);
                    }
                }
            }
        }
        Action::GoNextSibling => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, sibs)) = active_info {
                    if let Some(&next) = sibs.get(node.sibling_index + 1) {
                        state.navigate_to(next);
                    }
                }
            }
        }
        Action::GoBack => state.go_history_back(),
        Action::GoForward => state.go_history_forward(),

        // ---- VOXEL & FACES ----
        Action::FlipFrontBack => state.trigger_flip(),
        Action::SnapFaceFront => state.snap_to_face(FaceKind::Front, 0.28),
        Action::SnapFaceBack => state.snap_to_face(FaceKind::Back, 0.28),
        Action::SnapFaceTop => state.snap_to_face(FaceKind::Top, 0.28),
        Action::SnapFaceBottom => state.snap_to_face(FaceKind::Bottom, 0.28),
        Action::SnapFaceLeft => state.snap_to_face(FaceKind::Left, 0.28),
        Action::SnapFaceRight => state.snap_to_face(FaceKind::Right, 0.28),

        // ---- FILE ----
        Action::NewFile => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Create;
            ui.new_file_in_parent = false;
            state.snap_to_face(FaceKind::Left, 0.24);
        }
        Action::NewSiblingFolder => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Create;
            state.snap_to_face(FaceKind::Left, 0.24);
        }
        Action::NewChildFolder => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Create;
            state.snap_to_face(FaceKind::Left, 0.24);
        }
        Action::PreviewDirectLook => {
            if let Some((_, node, _, _)) = active_info {
                let paths: Vec<PathBuf> = if !ui.selected_files.is_empty() {
                    ui.selected_files
                        .iter()
                        .take(2)
                        .map(|n| node.full_path.join(n))
                        .collect()
                } else if let Some(first) = ui.direct_files.first() {
                    vec![node.full_path.join(&first.name)]
                } else {
                    Vec::new()
                };
                if !paths.is_empty() {
                    if let Err(err) = platform.0.preview_in_directlook(&paths) {
                        state.status_toast = Some((err, now, true));
                    }
                } else {
                    state.status_toast = Some((
                        "Select a file in the Left Files panel to preview with DirectLook".into(),
                        now,
                        false,
                    ));
                }
            }
        }
        Action::ToggleFollowRustyFiles => {
            if ui.rustyfiles_exe.is_some() {
                let next = !(ui.follow_rustyfiles && ui.sync_vexpl_to_rf);
                ui.follow_rustyfiles = next;
                ui.sync_vexpl_to_rf = next;
                if next {
                    ui.last_rf_seen_path = None;
                    ui.last_rf_poll_time = -10.0;
                    if let Some((_, ref node, _, _)) = active_info {
                        ui.last_vexpl_synced_path = Some(node.full_path.clone());
                    }
                    ui.pending_vexpl_push = None;
                }
                let msg = if next {
                    "⚡ Two-Way Sync enabled (VEXPL ↔ RustyFiles)"
                } else {
                    "Two-Way RustyFiles sync paused"
                };
                state.status_toast = Some((msg.into(), now, false));
            } else {
                state.status_toast = Some((
                    "Install optional RustyFiles to enable Two-Way Live Sync".into(),
                    now,
                    false,
                ));
            }
        }
        Action::SetRootBrowse => {
            ui.browse_in_progress = true;
            platform.0.spawn_folder_picker(current_root, ui.browse_tx.clone());
        }
        Action::SetRootByPath => {
            ui.set_root_input = current_root.to_string_lossy().to_string();
            ui.show_set_root_modal = true;
        }
        Action::PromoteCurrentToRoot => {
            if let Some((_, node, _, _)) = active_info {
                if node.parent.is_some() {
                    request_set_root(node.full_path, platform, ui, state, fs_cmd, now);
                }
            }
        }
        Action::OpenInExplorer => {
            let path = active_info
                .map(|(_, n, _, _)| n.full_path)
                .unwrap_or(current_root);
            if ui.rustyfiles_exe.is_some() {
                match platform.0.open_in_rustyfiles(&path) {
                    Ok(_) => {
                        state.status_toast = Some((
                            format!("Opened in RustyFiles: {}", path.display()),
                            now,
                            false,
                        ));
                    }
                    Err(_) => {
                        platform.0.open_in_file_manager(&path);
                    }
                }
            } else {
                platform.0.open_in_file_manager(&path);
            }
        }
        Action::OpenInSystemManager => {
            let path = active_info
                .map(|(_, n, _, _)| n.full_path)
                .unwrap_or(current_root);
            platform.0.open_in_file_manager(&path);
        }
        Action::RescanDisk => {
            if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
            let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                include_system: state.include_system,
                include_symlinks: state.include_symlinks,
            });
        }
        Action::OpenVirtualFolders => {
            if platform.0.supports_virtual_folders() {
                ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                ui.show_virtual_folders_modal = !ui.show_virtual_folders_modal;
            } else {
                state.status_toast = Some((
                    "FUSE / virtio-fs Virtual Folders are available in VEXPL for Linux".into(),
                    now,
                    false,
                ));
            }
        }

        // ---- EDIT ----
        Action::FocusSearch => {
            ui.request_focus_search = true;
        }
        Action::CopyFolderPath => {
            if let Some((_, node, _, _)) = active_info {
                let p = node.full_path.to_string_lossy().to_string();
                platform.0.copy_to_clipboard(&p);
                state.status_toast = Some((format!("Copied path: {p}"), now, false));
            }
        }
        Action::CopyFolderName => {
            if let Some((_, node, _, _)) = active_info {
                platform.0.copy_to_clipboard(&node.name);
                state.status_toast = Some((format!("Copied name: {}", node.name), now, false));
            }
        }
        Action::CopyFolderSummary => {
            if let Some((_, node, _, _)) = active_info {
                let summary = format!(
                    "{} | Path: {} | Total Size: {} (Direct: {}) | Files: {} ({} direct) | Subfolders: {} ({} total)",
                    node.name,
                    node.full_path.display(),
                    format_bytes(node.total_bytes),
                    format_bytes(node.direct_bytes),
                    format_number(node.total_file_count),
                    format_number(node.direct_file_count),
                    node.children.len(),
                    node.total_dir_count
                );
                platform.0.copy_to_clipboard(&summary);
                state.status_toast = Some(("Copied folder specs summary".into(), now, false));
            }
        }
        Action::ClearFilters => {
            ui.search_query.clear();
            ui.file_filter.clear();
            ui.selected_category = None;
            ui.highlight_file = None;
            state.status_toast = Some(("Cleared search & file filters".into(), now, false));
        }

        // ---- VIEW ----
        Action::ToggleFilesDrawer => {
            ui.drawer_open = !ui.drawer_open;
        }
        Action::InspectSpecsTab => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Specs;
        }
        Action::ToggleSubtreeDirect => {
            state.direct_only = !state.direct_only;
            tex_cache.clear(images);
            state.needs_rebuild = true;
        }
        Action::ToggleSystemDirs => {
            state.include_system = !state.include_system;
            if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
            let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                include_system: state.include_system,
                include_symlinks: state.include_symlinks,
            });
        }
        Action::ToggleSymlinks => {
            state.include_symlinks = !state.include_symlinks;
            if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
            let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                include_system: state.include_system,
                include_symlinks: state.include_symlinks,
            });
        }
        Action::ToggleMinimapPin => {
            ui.minimap_pinned = !ui.minimap_pinned;
        }
        Action::ToggleLegend => {
            ui.show_legend = !ui.show_legend;
        }
        Action::ZoomIn => {
            state.target_camera_z = (state.target_camera_z - 2.2).max(MIN_CAMERA_Z);
        }
        Action::ZoomOut => {
            state.target_camera_z = (state.target_camera_z + 2.2).min(MAX_CAMERA_Z);
        }
        Action::CenterResetView => {
            state.target_camera_z = DEFAULT_CAMERA_Z;
            state.target_camera_pan = Vec2::ZERO;
        }

        // ---- TERMINAL ----
        Action::OpenPowerShell => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Primary, false);
            state.status_toast = Some((format!("Opened terminal in {}", dir.display()), now, false));
        }
        Action::OpenPowerShellAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Primary, true);
            state.status_toast = Some((format!("Launching Admin terminal in {}", dir.display()), now, false));
        }
        Action::OpenCmd => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Secondary, false);
            state.status_toast = Some((format!("Opened shell in {}", dir.display()), now, false));
        }
        Action::OpenCmdAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Secondary, true);
            state.status_toast = Some((format!("Launching Admin shell in {}", dir.display()), now, false));
        }
        Action::OpenWindowsTerminal => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Modern, false);
            state.status_toast = Some((format!("Opened terminal in {}", dir.display()), now, false));
        }
        Action::OpenWindowsTerminalAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Modern, true);
            state.status_toast = Some((format!("Launching Admin terminal in {}", dir.display()), now, false));
        }
        Action::OpenInalterm => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            match platform.0.open_inalterm(&dir, false) {
                Ok(_) => {
                    state.status_toast =
                        Some((format!("Opened Inalterm in {}", dir.display()), now, false));
                }
                Err(err) => state.status_toast = Some((err, now, true)),
            }
        }
        Action::OpenInaltermAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            match platform.0.open_inalterm(&dir, true) {
                Ok(_) => {
                    state.status_toast = Some((
                        format!("Launching Admin Inalterm in {}", dir.display()),
                        now,
                        false,
                    ));
                }
                Err(err) => state.status_toast = Some((err, now, true)),
            }
        }
        Action::OpenPowerShellRoot => {
            platform.0.open_terminal(&current_root, TerminalKind::Primary, false);
            state.status_toast = Some((format!("Opened terminal in {}", current_root.display()), now, false));
        }
        Action::OpenPowerShellRootAdmin => {
            platform.0.open_terminal(&current_root, TerminalKind::Primary, true);
            state.status_toast = Some((format!("Launching Admin terminal in {}", current_root.display()), now, false));
        }

        // ---- AI, WATCHDOG & TOOLS ----
        Action::ToggleFollowAiCamera => {
            state.follow_ai_camera = !state.follow_ai_camera;
            ui.persist_live_toggles(
                &platform.0.config_dir(),
                state.follow_ai_camera,
                state.auto_turn_face,
            );
            state.status_toast = Some((
                if state.follow_ai_camera {
                    "⌖ Follow AI Camera: ON (rides pipes to live activity)".into()
                } else {
                    "⌖ Follow AI Camera: OFF".into()
                },
                now,
                false,
            ));
        }
        Action::ToggleAutoTurnFace => {
            state.auto_turn_face = !state.auto_turn_face;
            ui.persist_live_toggles(
                &platform.0.config_dir(),
                state.follow_ai_camera,
                state.auto_turn_face,
            );
            state.status_toast = Some((
                if state.auto_turn_face {
                    "↻ Auto-Turn Voxel Face: ON".into()
                } else {
                    "↻ Auto-Turn Voxel Face: OFF".into()
                },
                now,
                false,
            ));
        }
        Action::ToggleTelemetryConsole => {
            ui.show_telemetry_terminal = !ui.show_telemetry_terminal;
        }
        Action::OpenWatchdogManager => {
            ui.show_watchdog_manager = !ui.show_watchdog_manager;
        }
        Action::OpenCacheManager => {
            if ui.show_cache_manager {
                ui.show_cache_manager = false;
            } else {
                let cfg_dir = platform.0.config_dir();
                ui.cache_dir_input = ui
                    .effective_cache_dir(&cfg_dir)
                    .to_string_lossy()
                    .to_string();
                ui.refresh_cache_entries(&cfg_dir);
                ui.cache_confirm_clear_all = false;
                ui.show_cache_manager = true;
            }
        }
        Action::OpenAiMcpTab => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::AiHub;
        }
        Action::OpenMarkdownStudio => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Markdown;
        }
        Action::OpenSecretsVault => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Vault;
        }
        Action::ToggleRightWidgetsPanel => {
            ui.right_panel_open = !ui.right_panel_open;
        }

        // ---- HELP ----
        Action::OpenHotkeyStation => {
            ui.show_hotkey_station = !ui.show_hotkey_station;
        }
        Action::OpenHelpControls => {
            ui.show_help_controls = !ui.show_help_controls;
        }
    }
}

fn render_toasts_and_notices(
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    now: f64,
) {
    let mut y_offset = 82.0_f32;

    // Persistent dismissible notice banner (e.g. RustyFiles integration / context menu result)
    if let Some((msg, is_err)) = ui.persistent_notice.clone() {
        let mut dismissed = false;
        egui::Area::new(egui::Id::new("persistent_notice_banner"))
            .anchor(egui::Align2::CENTER_TOP, [0.0, y_offset])
            .interactable(true)
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                egui::Frame::window(area.style())
                    .fill(if is_err {
                        c32(69, 10, 10, 246)
                    } else {
                        c32(10, 28, 44, 246)
                    })
                    .stroke(egui::Stroke::new(
                        1.4_f32,
                        if is_err {
                            c32(248, 113, 113, 220)
                        } else {
                            c32(52, 211, 153, 210)
                        },
                    ))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(area, |box_ui| {
                        box_ui.set_max_width(600.0);
                        box_ui.horizontal(|h| {
                            h.label(
                                egui::RichText::new(if is_err { "⚠" } else { "✅" })
                                    .size(14.0),
                            );
                            h.add(
                                egui::Label::new(
                                    egui::RichText::new(&msg)
                                        .size(12.0)
                                        .color(c32(241, 245, 249, 255)),
                                )
                                .wrap(),
                            );
                            h.add_space(10.0);
                            let dismiss_btn = egui::Button::new(
                                egui::RichText::new("✕ Dismiss")
                                    .strong()
                                    .size(11.0)
                                    .color(c32(248, 250, 252, 255)),
                            )
                            .fill(c32(11, 17, 29, 235))
                            .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 150)));
                            if h.add(dismiss_btn).clicked() {
                                dismissed = true;
                            }
                        });
                    });
            });
        if dismissed {
            ui.persistent_notice = None;
        }
        y_offset += 64.0;
    }

    // Transient status toast banner (with optional × quick dismiss)
    if let Some((msg, ts, is_err)) = state.status_toast.clone() {
        if now - ts < 3.6 {
            let mut dismiss_toast = false;
            egui::Area::new(egui::Id::new("status_toast"))
                .anchor(egui::Align2::CENTER_TOP, [0.0, y_offset])
                .interactable(true)
                .order(egui::Order::Foreground)
                .show(ctx, |area| {
                    egui::Frame::window(area.style())
                        .fill(if is_err {
                            c32(69, 10, 10, 235)
                        } else {
                            c32(12, 24, 44, 235)
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if is_err {
                                c32(248, 113, 113, 180)
                            } else {
                                c32(56, 189, 248, 150)
                            },
                        ))
                        .inner_margin(egui::Margin::symmetric(14, 7))
                        .show(area, |box_ui| {
                            box_ui.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(msg)
                                        .size(12.0)
                                        .color(c32(241, 245, 249, 255)),
                                );
                                if h.small_button("×").clicked() {
                                    dismiss_toast = true;
                                }
                            });
                        });
                });
            if dismiss_toast {
                state.status_toast = None;
            }
        } else {
            state.status_toast = None;
        }
    }
}

fn request_set_root(
    new_root: PathBuf,
    platform: &PlatformHandle,
    ui: &mut UiState,
    state: &mut VoxelWorldState,
    fs_cmd: &FsCommandSender,
    now: f64,
) {
    if platform.0.is_root_drive(&new_root) {
        ui.pending_warn_root = Some(new_root);
        return;
    }
    apply_new_root(new_root, platform, ui, state, fs_cmd, now, true);
}

fn apply_new_root(
    new_root: PathBuf,
    platform: &PlatformHandle,
    ui: &mut UiState,
    state: &mut VoxelWorldState,
    fs_cmd: &FsCommandSender,
    now: f64,
    persist_as_default: bool,
) {
    ui.record_recent_root(&new_root);
    ui.show_onboarding = false;
    let cfg_dir = platform.0.config_dir();
    if persist_as_default && ui.onboarding_remember_root {
        let cfg = AppSettings {
            saved_root: Some(new_root.clone()),
            recent_roots: ui.recent_roots.clone(),
            cache_enabled: ui.cache_enabled,
            cache_dir: ui.cache_dir.clone(),
            cache_exit_policy: ui.cache_exit_policy,
            right_widget_order: ui.right_widget_order.clone(),
            follow_ai_camera: state.follow_ai_camera,
            auto_turn_face: state.auto_turn_face,
        };
        let _ = cfg.save(&cfg_dir);
    }
    // If the user explicitly enabled tree snapshot cache, hydrate immediately while syncing fresh changes in the background
    let mut loaded_from_cache = false;
    if ui.cache_enabled {
        let cdir = ui.effective_cache_dir(&cfg_dir);
        if let Some(cached) = load_tree_snapshot(
            &cdir,
            &new_root,
            state.include_system,
            state.include_symlinks,
        ) {
            state.active_id = cached.root_id;
            state.active_rel_path = String::new();
            state.tree = Some(cached);
            state.needs_rebuild = true;
            loaded_from_cache = true;
        }
    }
    if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.scan_recent_items.clear();
    state.scan_folders_seen = 0;
    state.scan_files_seen = 0;
    state.scan_replay_cursor = 0;
    state.is_scanning = true;
    state.status_toast = Some((
        if loaded_from_cache {
            format!("Loaded cached snapshot for {} · syncing live…", new_root.display())
        } else {
            format!("Loading root folder {}…", new_root.display())
        },
        now,
        false,
    ));
    let _ = fs_cmd.0.send(WatcherCommand::SetRoot {
        root_path: new_root,
        include_system: state.include_system,
        include_symlinks: state.include_symlinks,
    });
}

#[allow(clippy::too_many_arguments)]
fn render_modals(
    ctx: &egui::Context,
    platform: &PlatformHandle,
    ui: &mut UiState,
    state: &mut VoxelWorldState,
    hotkeys: &mut HotkeyStore,
    current_root_path: &Path,
    fs_cmd: &FsCommandSender,
    now: f64,
) -> Option<(PathBuf, bool)> {
    let mut chosen_root: Option<(PathBuf, bool)> = None;
    let cfg_dir = platform.0.config_dir();

    // ✨ Branded Animated Welcome Studio (sharp 90° VEXPL geometry + live 3D trio backdrop)
    if ui.show_onboarding {
        let has_tree = state.tree.is_some();
        // Keep 60fps animation alive while Welcome Studio is visible
        ctx.request_repaint();

        let t = now as f32;
        let pulse01 = 0.5 + 0.5 * (t * 2.4).sin();
        let cyan = c32(125, 211, 252, 255); // VEXPL Ice Sky Cyan #7DD3FC
        let mint = c32(127, 227, 181, 255); // VEXPL Luminous Mint #7FE3B5
        let ice_white = c32(239, 247, 255, 255);

        // When on first install (no tree yet), paint subtle animated brand hex-grid framing
        // & live 3D showcase telemetry on the left side of the viewport (non-interactive!)
        if !has_tree {
            let screen = ctx.screen_rect();
            let bg_painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::new("vexpl_onboarding_hex_bg"),
            ));
            // Subtle isometric hex/voxel lattice matching assets/brand/vexpl-banner.png
            let hex_r = 68.0_f32;
            let dx = hex_r * 1.732_050_8;
            let dy = hex_r * 1.5;
            let sweep_x = screen.left() + ((t * 0.14).fract()) * (screen.width() + 260.0) - 130.0;
            let cols = (screen.width() / dx).ceil() as i32 + 2;
            let rows = (screen.height() / dy).ceil() as i32 + 2;
            for row in 0..rows {
                for col in 0..cols {
                    let cx = screen.left() + col as f32 * dx + if row % 2 == 1 { dx * 0.5 } else { 0.0 };
                    let cy = screen.top() + row as f32 * dy;
                    let dist = (cx - sweep_x).abs();
                    let wave = (1.0 - (dist / 220.0).min(1.0)).powi(2);
                    let alpha = (18.0 + wave * 34.0) as u8;
                    let stroke_col = if wave > 0.35 {
                        c32(127, 227, 181, alpha)
                    } else {
                        c32(125, 211, 252, alpha)
                    };
                    let mut pts = [egui::Pos2::ZERO; 6];
                    for k in 0..6 {
                        let ang = (k as f32) * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_6;
                        pts[k] = egui::pos2(cx + hex_r * ang.cos(), cy + hex_r * ang.sin());
                    }
                    for k in 0..6 {
                        bg_painter.line_segment(
                            [pts[k], pts[(k + 1) % 6]],
                            egui::Stroke::new(1.0_f32, stroke_col),
                        );
                    }
                }
            }

            // Bottom-left outlined Rust & Bevy credit badge
            egui::Area::new(egui::Id::new("vexpl_hero_stage_credit"))
                .anchor(egui::Align2::LEFT_BOTTOM, [30.0, -24.0])
                .interactable(false)
                .order(egui::Order::Middle)
                .show(ctx, |area| {
                    egui::Frame::NONE
                        .fill(c32(8, 12, 20, 212))
                        .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 72)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(area, |hud| {
                            hud.horizontal(|h| {
                                let dot_a = (150.0 + pulse01 * 105.0) as u8;
                                h.label(
                                    egui::RichText::new("■")
                                        .monospace()
                                        .size(11.0)
                                        .color(c32(127, 227, 181, dot_a)),
                                );
                                h.label(
                                    egui::RichText::new("BUILT ON RUST & BEVY")
                                        .monospace()
                                        .strong()
                                        .size(11.0)
                                        .color(cyan),
                                );
                            });
                        });
                });
        }

        let mut keep_open = ui.show_onboarding;
        let anchor_align = if has_tree {
            egui::Align2::CENTER_CENTER
        } else {
            egui::Align2::RIGHT_CENTER
        };
        let anchor_offset = if has_tree { [0.0, 0.0] } else { [-42.0, 14.0] };

        let mut win = egui::Window::new("VEXPL // WORKSPACE INITIALIZER")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(anchor_align, anchor_offset)
            .frame(
                egui::Frame::NONE
                    .fill(c32(8, 12, 20, 242))
                    .stroke(egui::Stroke::new(1.2_f32, c32(125, 211, 252, 135)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::same(22)),
            );
        if has_tree {
            win = win.open(&mut keep_open);
        }

        let win_resp = win.show(ctx, |w| {
            w.set_width(510.0);

            // Top Brand Row: Official VEXPL Logo (icon + geometric wordmark) + live status badge
            w.horizontal(|top| {
                if let Some(ref logo_tex) = ui.vexpl_logo_tex {
                    let sz = logo_tex.size_vec2();
                    let h = 44.0_f32;
                    let w_img = (sz.x / sz.y.max(1.0)) * h;
                    top.add(
                        egui::Image::new((logo_tex.id(), egui::vec2(w_img, h)))
                            .maintain_aspect_ratio(true),
                    );
                } else {
                    top.label(
                        egui::RichText::new("VEXPL")
                            .monospace()
                            .strong()
                            .size(28.0)
                            .color(ice_white),
                    );
                }
                top.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |r| {
                    if has_tree {
                        if r.button("✕").clicked() {
                            ui.show_onboarding = false;
                        }
                    }
                    let led_a = (140.0 + pulse01 * 115.0) as u8;
                    egui::Frame::NONE
                        .fill(c32(10, 18, 28, 230))
                        .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 130)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(r, |b| {
                            b.horizontal(|bh| {
                                bh.label(
                                    egui::RichText::new("■")
                                        .monospace()
                                        .size(9.0)
                                        .color(c32(127, 227, 181, led_a)),
                                );
                                bh.label(
                                    egui::RichText::new(format!(
                                        "{} · ALPHA",
                                        platform.0.os_name().to_ascii_uppercase()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.5)
                                    .color(mint),
                                );
                            });
                        });
                });
            });

            w.add_space(10.0);

            // Translucent optical glass pipe with glowing rings gliding smoothly through it (matches the 3D render!)
            let (pipe_box, _) =
                w.allocate_exact_size(egui::vec2(510.0, 18.0), egui::Sense::hover());
            let rp = w.painter();
            let cy = pipe_box.center().y;
            let tube_top = cy - 5.5;
            let tube_bot = cy + 5.5;
            let flange_w = 8.0_f32;
            let tube_left = pipe_box.left() + flange_w;
            let tube_right = pipe_box.right() - flange_w;
            let tube_rect = egui::Rect::from_min_max(
                egui::pos2(tube_left, tube_top),
                egui::pos2(tube_right, tube_bot),
            );

            // Glass tube interior tint & luminous centerline conduit filament
            rp.rect_filled(tube_rect, egui::CornerRadius::ZERO, c32(14, 34, 38, 170));
            rp.line_segment(
                [egui::pos2(tube_left, cy), egui::pos2(tube_right, cy)],
                egui::Stroke::new(1.5_f32, c32(127, 227, 181, 95)),
            );

            // Calmly gliding luminous rings moving inside the translucent glass pipe
            let inner_span = (tube_right - tube_left - 12.0).max(1.0);
            for i in 0..5 {
                let u = (t * 0.17 + i as f32 / 5.0).fract();
                let rx = tube_left + 6.0 + u * inner_span;
                // Smooth fade-in/fade-out at the docking flanges
                let edge_fade = (u * 8.0).min(1.0).min(((1.0 - u) * 8.0).min(1.0));
                let is_mint = i % 2 == 0;
                let base_r = if is_mint { 127 } else { 125 };
                let base_g = if is_mint { 227 } else { 211 };
                let base_b = if is_mint { 181 } else { 252 };

                // Soft bloom halo around the ring inside the glass
                let halo = egui::Rect::from_min_max(
                    egui::pos2((rx - 10.0).max(tube_left), tube_top + 1.0),
                    egui::pos2((rx + 10.0).min(tube_right), tube_bot - 1.0),
                );
                rp.rect_filled(
                    halo,
                    egui::CornerRadius::ZERO,
                    c32(base_r, base_g, base_b, (48.0 * edge_fade) as u8),
                );

                // Glowing 3D ring collar (outer luminous rim + bright white-mint specular core)
                let ring_outer = egui::Rect::from_min_max(
                    egui::pos2((rx - 3.5).max(tube_left), tube_top + 1.0),
                    egui::pos2((rx + 3.5).min(tube_right), tube_bot - 1.0),
                );
                rp.rect_stroke(
                    ring_outer,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(
                        1.4_f32,
                        c32(base_r, base_g, base_b, (230.0 * edge_fade) as u8),
                    ),
                    egui::StrokeKind::Inside,
                );
                let ring_core = egui::Rect::from_min_max(
                    egui::pos2((rx - 1.2).max(tube_left), tube_top + 2.0),
                    egui::pos2((rx + 1.2).min(tube_right), tube_bot - 2.0),
                );
                rp.rect_filled(
                    ring_core,
                    egui::CornerRadius::ZERO,
                    c32(236, 253, 250, (240.0 * edge_fade) as u8),
                );
            }

            // Glass outer walls + crisp upper specular reflection streak
            rp.line_segment(
                [egui::pos2(tube_left, tube_top), egui::pos2(tube_right, tube_top)],
                egui::Stroke::new(1.0_f32, c32(127, 227, 181, 165)),
            );
            rp.line_segment(
                [egui::pos2(tube_left, tube_bot), egui::pos2(tube_right, tube_bot)],
                egui::Stroke::new(1.0_f32, c32(125, 211, 252, 125)),
            );
            rp.line_segment(
                [
                    egui::pos2(tube_left + 2.0, tube_top + 2.2),
                    egui::pos2(tube_right - 2.0, tube_top + 2.2),
                ],
                egui::Stroke::new(1.0_f32, c32(239, 247, 255, 85)),
            );

            // Machined dark-chrome docking flanges + glowing mint gaskets at both pipe ends
            for is_left in [true, false] {
                let fx0 = if is_left {
                    pipe_box.left()
                } else {
                    pipe_box.right() - flange_w
                };
                let flange = egui::Rect::from_min_max(
                    egui::pos2(fx0, pipe_box.top() + 1.0),
                    egui::pos2(fx0 + flange_w, pipe_box.bottom() - 1.0),
                );
                rp.rect_filled(flange, egui::CornerRadius::ZERO, c32(24, 35, 52, 250));
                rp.rect_stroke(
                    flange,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(1.0_f32, c32(125, 211, 252, 115)),
                    egui::StrokeKind::Inside,
                );
                let gx = if is_left { fx0 + flange_w } else { fx0 - 2.0 };
                let gasket = egui::Rect::from_min_max(
                    egui::pos2(gx, tube_top - 1.0),
                    egui::pos2(gx + 2.0, tube_bot + 1.0),
                );
                rp.rect_filled(gasket, egui::CornerRadius::ZERO, mint);
            }

            w.add_space(10.0);
            w.label(
                egui::RichText::new(
                    "Choose a folder below to explore in 3D — every folder is a 6-sided voxel showing its files, stats, and subfolders live.",
                )
                .size(12.0)
                .color(c32(203, 218, 235, 255)),
            );
            w.add_space(10.0);

            // 6 True 1:1 Voxel Face Squares (78x78 sharp squares lined up like actual voxel faces!)
            let auto_face_idx = ((t / 1.8) as usize) % 6;
            let face_specs = [
                ("01", "FRONT", "Categories", "& archives", cyan),
                ("02", "BACK", "Stats, ops", "& delete", c32(251, 191, 36, 255)),
                ("03", "LEFT", "Create new", "& paste", c32(163, 230, 53, 255)),
                ("04", "RIGHT", "Open, edit", "& preview", ice_white),
                ("05", "TOP", "Subtree", "map above", mint),
                ("06", "BOTTOM", "Parent &", "storage", c32(192, 132, 252, 255)),
            ];
            let sq = 78.0_f32;
            w.horizontal(|row| {
                row.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                for (idx, (num, title, line1, line2, col)) in face_specs.iter().enumerate() {
                    let (rect, resp) =
                        row.allocate_exact_size(egui::vec2(sq, sq), egui::Sense::hover());
                    let lit = resp.hovered() || idx == auto_face_idx;
                    let p = row.painter();

                    // Sharp 1:1 obsidian voxel square face
                    p.rect_filled(
                        rect,
                        egui::CornerRadius::ZERO,
                        if lit {
                            c32(14, 24, 38, 244)
                        } else {
                            c32(10, 15, 25, 228)
                        },
                    );
                    // Subtle internal voxel crosshairs
                    p.line_segment(
                        [
                            egui::pos2(rect.center().x, rect.top() + 4.0),
                            egui::pos2(rect.center().x, rect.bottom() - 4.0),
                        ],
                        egui::Stroke::new(1.0_f32, c32(125, 211, 252, 14)),
                    );
                    p.line_segment(
                        [
                            egui::pos2(rect.left() + 4.0, rect.center().y),
                            egui::pos2(rect.right() - 4.0, rect.center().y),
                        ],
                        egui::Stroke::new(1.0_f32, c32(125, 211, 252, 14)),
                    );
                    // Crisp 2.5px top accent bar (matches 3D voxel face headers)
                    p.rect_filled(
                        egui::Rect::from_min_max(
                            rect.left_top(),
                            egui::pos2(rect.right(), rect.top() + 2.5),
                        ),
                        egui::CornerRadius::ZERO,
                        if lit {
                            *col
                        } else {
                            c32(col.r(), col.g(), col.b(), 125)
                        },
                    );
                    // Outer sharp 90° border
                    p.rect_stroke(
                        rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(
                            if lit { 1.3_f32 } else { 1.0_f32 },
                            if lit { *col } else { c32(125, 211, 252, 42) },
                        ),
                        egui::StrokeKind::Inside,
                    );

                    // Top-left face index number + top-right pip
                    p.text(
                        egui::pos2(rect.left() + 6.0, rect.top() + 7.0),
                        egui::Align2::LEFT_TOP,
                        *num,
                        egui::FontId::monospace(8.5),
                        c32(120, 140, 165, 230),
                    );
                    p.rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(rect.right() - 10.0, rect.top() + 8.5),
                            egui::vec2(4.0, 4.0),
                        ),
                        egui::CornerRadius::ZERO,
                        if lit { *col } else { c32(col.r(), col.g(), col.b(), 110) },
                    );

                    // Centered bold face title
                    p.text(
                        egui::pos2(rect.center().x, rect.top() + 29.0),
                        egui::Align2::CENTER_CENTER,
                        *title,
                        egui::FontId::monospace(10.5),
                        if lit { *col } else { c32(226, 238, 250, 255) },
                    );

                    // Crisp 2-line face role caption inside the square
                    p.text(
                        egui::pos2(rect.center().x, rect.top() + 48.0),
                        egui::Align2::CENTER_CENTER,
                        *line1,
                        egui::FontId::proportional(9.5),
                        c32(162, 180, 200, 255),
                    );
                    p.text(
                        egui::pos2(rect.center().x, rect.top() + 60.0),
                        egui::Align2::CENTER_CENTER,
                        *line2,
                        egui::FontId::proportional(9.5),
                        c32(138, 156, 178, 255),
                    );
                }
            });

            w.add_space(12.0);

            // 01 // SELECT WORKSPACE ROOT
            w.label(
                egui::RichText::new("01 // SELECT WORKSPACE ROOT FOLDER")
                    .monospace()
                    .strong()
                    .size(10.5)
                    .color(cyan),
            );
            w.add_space(6.0);

            let mut enter_pressed = false;
            w.horizontal(|row| {
                let resp = row.add(
                    egui::TextEdit::singleline(&mut ui.onboarding_path_input)
                        .desired_width(404.0)
                        .hint_text("Select or paste any folder path…"),
                );
                if resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enter_pressed = true;
                }
                let browse_btn = egui::Button::new(
                    egui::RichText::new("BROWSE…")
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(ice_white),
                )
                .fill(c32(14, 24, 38, 240))
                .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 130)))
                .corner_radius(egui::CornerRadius::ZERO);
                if row.add(browse_btn).clicked() {
                    let seed = {
                        let p = PathBuf::from(ui.onboarding_path_input.trim());
                        if p.exists() && p.is_dir() {
                            p
                        } else {
                            platform.0.default_root()
                        }
                    };
                    ui.browse_in_progress = true;
                    ui.browse_for_onboarding = true;
                    platform.0.spawn_folder_picker(seed, ui.browse_tx.clone());
                }
            });

            w.add_space(7.0);
            let presets = platform.0.quick_root_presets();
            if !presets.is_empty() {
                w.horizontal_wrapped(|q| {
                    q.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                    q.label(
                        egui::RichText::new("QUICK:")
                            .monospace()
                            .size(10.0)
                            .color(c32(128, 148, 172, 255)),
                    );
                    for (lbl, preset_path) in presets {
                        let selected = ui
                            .onboarding_path_input
                            .trim()
                            .eq_ignore_ascii_case(&preset_path.to_string_lossy());
                        let btn = egui::Button::new(
                            egui::RichText::new(lbl)
                                .monospace()
                                .size(10.5)
                                .color(if selected { mint } else { c32(214, 228, 244, 255) }),
                        )
                        .fill(if selected {
                            c32(14, 30, 38, 245)
                        } else {
                            c32(11, 17, 29, 220)
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if selected {
                                mint
                            } else {
                                c32(125, 211, 252, 55)
                            },
                        ))
                        .corner_radius(egui::CornerRadius::ZERO);
                        if q.add(btn).clicked() {
                            ui.onboarding_path_input =
                                preset_path.to_string_lossy().to_string();
                        }
                    }
                });
            }

            w.add_space(8.0);
            w.checkbox(
                &mut ui.onboarding_remember_root,
                "Remember this folder as my default VEXPL root on startup",
            );

            w.add_space(6.0);
            // Sharp companion status strip (optional RustyFiles)
            egui::Frame::NONE
                .fill(c32(10, 16, 26, 225))
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if ui.rustyfiles_exe.is_some() {
                        c32(127, 227, 181, 110)
                    } else {
                        c32(125, 211, 252, 42)
                    },
                ))
                .corner_radius(egui::CornerRadius::ZERO)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(w, |st| {
                    st.set_width(488.0);
                    if ui.rustyfiles_exe.is_some() {
                        st.label(
                            egui::RichText::new(
                                "⚡ RUSTYFILES DETECTED · Optional Two-Way Sync, DirectLook & tools ready",
                            )
                            .monospace()
                            .size(10.0)
                            .color(mint),
                        );
                    } else {
                        st.label(
                            egui::RichText::new(
                                "STANDALONE MODE · Works independently (optional RustyFiles companion supported)",
                            )
                            .monospace()
                            .size(10.0)
                            .color(c32(148, 163, 184, 255)),
                        );
                    }
                });

            w.add_space(14.0);

            // Bold animated sharp-cornered primary CTA button
            let cta_stroke_a = (165.0 + pulse01 * 90.0) as u8;
            let cta_btn = egui::Button::new(
                egui::RichText::new("▸  INITIALIZE VOXEL WORKSPACE")
                    .monospace()
                    .strong()
                    .size(12.5)
                    .color(ice_white),
            )
            .min_size(egui::vec2(if has_tree { 390.0 } else { 510.0 }, 36.0))
            .fill(c32(14, 34, 46, 245))
            .stroke(egui::Stroke::new(1.5_f32, c32(127, 227, 181, cta_stroke_a)))
            .corner_radius(egui::CornerRadius::ZERO);

            w.horizontal(|btns| {
                if btns.add(cta_btn).clicked() || enter_pressed {
                    let trimmed = ui.onboarding_path_input.trim().trim_matches('"');
                    let pb = PathBuf::from(trimmed);
                    if pb.exists() && pb.is_dir() {
                        chosen_root = Some((pb.clone(), false));
                        if !platform.0.is_root_drive(&pb) {
                            ui.show_onboarding = false;
                        }
                    } else {
                        state.status_toast = Some((
                            format!("Folder does not exist: {trimmed}"),
                            now,
                            true,
                        ));
                    }
                }
                if has_tree {
                    let cancel_btn = egui::Button::new(
                        egui::RichText::new("CANCEL")
                            .monospace()
                            .size(11.5)
                            .color(c32(180, 198, 220, 255)),
                    )
                    .min_size(egui::vec2(110.0, 36.0))
                    .fill(c32(11, 17, 29, 235))
                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 65)))
                    .corner_radius(egui::CornerRadius::ZERO);
                    if btns.add(cancel_btn).clicked() {
                        ui.show_onboarding = false;
                    }
                }
            });
        });

        // Paint crisp glowing L-shaped voxel corner brackets on the Welcome Studio outer frame!
        if let Some(inner) = win_resp {
            let r = inner.response.rect;
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("vexpl_onboarding_brackets"),
            ));
            let b_len = 16.0_f32;
            let b_col = c32(127, 227, 181, (175.0 + pulse01 * 80.0) as u8);
            let st = egui::Stroke::new(2.0_f32, b_col);
            // Top-left
            p.line_segment([r.left_top(), egui::pos2(r.left() + b_len, r.top())], st);
            p.line_segment([r.left_top(), egui::pos2(r.left(), r.top() + b_len)], st);
            // Top-right
            p.line_segment([r.right_top(), egui::pos2(r.right() - b_len, r.top())], st);
            p.line_segment([r.right_top(), egui::pos2(r.right(), r.top() + b_len)], st);
            // Bottom-left
            p.line_segment([r.left_bottom(), egui::pos2(r.left() + b_len, r.bottom())], st);
            p.line_segment([r.left_bottom(), egui::pos2(r.left(), r.bottom() - b_len)], st);
            // Bottom-right
            p.line_segment([r.right_bottom(), egui::pos2(r.right() - b_len, r.bottom())], st);
            p.line_segment([r.right_bottom(), egui::pos2(r.right(), r.bottom() - b_len)], st);
        }

        if has_tree && !keep_open {
            ui.show_onboarding = false;
        }
    }

    // ⚙ Virtual Folders & MCP Mount Manager (Windows mcpmount/WinFsp + Linux FUSE/virtio-fs/MCPFS)
    if ui.show_virtual_folders_modal && platform.0.supports_virtual_folders() {
        let mut open = ui.show_virtual_folders_modal;
        let win_title = if cfg!(windows) {
            "⚙ MCP Mounts (Windows WinFsp / mcpmount)"
        } else {
            "⚙ Virtual Folders (FUSE / virtio-fs / MCPFS)"
        };
        egui::Window::new(win_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(590.0)
            .default_height(520.0)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                w.horizontal(|h| {
                    h.label(
                        egui::RichText::new(if cfg!(windows) {
                            "ACTIVE WINDOWS MCPMOUNT (WINFSP) VOLUMES"
                        } else {
                            "ACTIVE FUSE, MCPFS & VIRTIO-FS MOUNTS"
                        })
                        .monospace()
                        .size(10.5)
                        .strong()
                        .color(c32(52, 211, 153, 255)),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("↻ Refresh Mounts").clicked() {
                            ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                        }
                    });
                });
                w.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("vfs_mounts_scroll")
                    .max_height(155.0)
                    .show(w, |sc| {
                        if ui.vfs_mounts_cache.is_empty() {
                            sc.label(
                                egui::RichText::new(if cfg!(windows) {
                                    "No active mcpmount volumes yet. Mount an MCP server below to explore its tools/, resources/ & skills/ as 3D voxels."
                                } else {
                                    "No active FUSE or virtio-fs mounts detected in /proc/mounts."
                                })
                                .size(11.0)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            let mounts = ui.vfs_mounts_cache.clone();
                            for m in mounts {
                                egui::Frame::NONE
                                    .fill(c32(15, 23, 42, 175))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::symmetric(9, 6))
                                    .show(sc, |row| {
                                        row.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(format!("[{}]", m.badge))
                                                    .monospace()
                                                    .strong()
                                                    .size(10.5)
                                                    .color(if m.badge == "MCPFS" || m.badge == "MCPMOUNT" {
                                                        c32(125, 211, 252, 255)
                                                    } else if m.badge == "virtio-fs" {
                                                        c32(192, 132, 252, 255)
                                                    } else {
                                                        c32(52, 211, 153, 255)
                                                    }),
                                            );
                                            h.vertical(|v| {
                                                v.label(
                                                    egui::RichText::new(
                                                        m.mount_point.to_string_lossy().as_ref(),
                                                    )
                                                    .monospace()
                                                    .size(11.5),
                                                );
                                                v.label(
                                                    egui::RichText::new(format!(
                                                        "{} · source: {}",
                                                        m.fs_type, m.source
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(c32(100, 116, 139, 255)),
                                                );
                                            });
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("Unmount").clicked() {
                                                        match platform.0.unmount_virtual_folder(&m.mount_point) {
                                                            Ok(msg) => {
                                                                state.status_toast = Some((msg, now, false));
                                                                ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                                                                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                                                    include_system: state.include_system,
                                                                    include_symlinks: state.include_symlinks,
                                                                });
                                                            }
                                                            Err(err) => {
                                                                state.status_toast = Some((err, now, true));
                                                            }
                                                        }
                                                    }
                                                    if r.small_button("Open Root").clicked() {
                                                        chosen_root = Some((m.mount_point.clone(), false));
                                                        ui.show_virtual_folders_modal = false;
                                                    }
                                                },
                                            );
                                        });
                                    });
                                sc.add_space(3.0);
                            }
                        }
                    });

                w.add_space(8.0);
                w.separator();
                w.add_space(4.0);

                w.label(
                    egui::RichText::new(if cfg!(windows) {
                        "MOUNT AN MCP SERVER AS A WINDOWS DRIVE OR FOLDER (MCPMOUNT + WINFSP)"
                    } else {
                        "CREATE / MOUNT A VIRTUAL FOLDER"
                    })
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(56, 189, 248, 255)),
                );
                w.add_space(4.0);
                if cfg!(windows) {
                    ui.vfs_mode = VirtualFolderMode::McpmountWinFsp;
                } else {
                    w.horizontal_wrapped(|modes| {
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::McpfsFuse, "MCPFS (FUSE)");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::McpfsVirtioFs, "MCPFS (virtio-fs)");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::FuseOverlay, "FUSE Merged Overlay");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::FuseBind, "FUSE Bind Mirror");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::VirtioFs, "virtio-fs Host Share");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::SymlinkCollection, "Symlink Virtual Folder");
                    });
                    w.add_space(6.0);
                }

                w.horizontal(|r| {
                    r.label(if cfg!(windows) {
                        "Drive Letter or New Folder:"
                    } else {
                        "Virtual Folder / Mountpoint:"
                    });
                    r.add(
                        egui::TextEdit::singleline(&mut ui.vfs_mount_input)
                            .desired_width(300.0)
                            .hint_text(if cfg!(windows) {
                                "M:  (or C:\\path\\new-mcp-dir)"
                            } else {
                                "/tmp/mcpfs-openai-docs"
                            }),
                    );
                    if cfg!(windows) && r.small_button("Free Drive").clicked() {
                        ui.vfs_mount_input = pick_free_windows_drive_letter();
                    }
                });

                match ui.vfs_mode {
                    VirtualFolderMode::McpmountWinFsp => {
                        w.add_space(4.0);
                        w.horizontal(|r| {
                            r.label("Transport:");
                            r.selectable_value(&mut ui.vfs_mcp_is_remote, true, "Remote HTTP / SSE URL");
                            r.selectable_value(&mut ui.vfs_mcp_is_remote, false, "Local Stdio Command");
                        });
                        if ui.vfs_mcp_is_remote {
                            w.horizontal(|r| {
                                r.label("MCP Server URL:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_url_input)
                                        .desired_width(380.0)
                                        .hint_text("https://developers.openai.com/mcp"),
                                );
                            });
                        } else {
                            w.horizontal(|r| {
                                r.label("Server Name:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_server_name)
                                        .desired_width(180.0)
                                        .hint_text("e.g. eden"),
                                );
                            });
                            w.horizontal(|r| {
                                r.label("Command:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_cmd_input)
                                        .desired_width(380.0)
                                        .hint_text("e.g. npx  or  uvx  or  python"),
                                );
                            });
                            w.horizontal(|r| {
                                r.label("Arguments:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_args_input)
                                        .desired_width(380.0)
                                        .hint_text("Space-separated args, e.g. -y @modelcontextprotocol/server-filesystem"),
                                );
                            });
                        }
                        w.add_space(4.0);
                        w.horizontal_wrapped(|q| {
                            q.label(
                                egui::RichText::new("Presets:")
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                            if q.small_button("OpenAI Docs MCP").clicked() {
                                ui.vfs_mcp_is_remote = true;
                                ui.vfs_mcp_server_name = "openai-docs".to_string();
                                ui.vfs_mcp_url_input =
                                    "https://developers.openai.com/mcp".to_string();
                                if ui.vfs_mount_input.trim().is_empty() {
                                    ui.vfs_mount_input = pick_free_windows_drive_letter();
                                }
                            }
                            for srv in ui.ai_snapshot.mcp_servers.iter().take(6).cloned().collect::<Vec<_>>() {
                                if q.small_button(&srv.name).clicked() {
                                    ui.vfs_mcp_server_name = srv.name.clone();
                                    ui.vfs_mcp_is_remote = srv.is_remote_url;
                                    if srv.is_remote_url {
                                        ui.vfs_mcp_url_input = srv.target.clone();
                                    } else {
                                        ui.vfs_mcp_cmd_input = srv.target.clone();
                                        ui.vfs_mcp_args_input = srv.args.join(" ");
                                    }
                                    if ui.vfs_mount_input.trim().is_empty() {
                                        ui.vfs_mount_input = pick_free_windows_drive_letter();
                                    }
                                }
                            }
                        });
                        w.label(
                            egui::RichText::new(
                                "Uses Xopoko/mcpmount + WinFsp 2.x to mount tools\\*.exe, resources\\ & skills\\ natively on Windows.",
                            )
                            .size(10.2)
                            .color(c32(125, 211, 252, 255)),
                        );
                    }
                    VirtualFolderMode::McpfsFuse => {
                        w.horizontal(|r| {
                            r.label("MCP Server URL:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_mcp_url_input)
                                    .desired_width(360.0)
                                    .hint_text("https://developers.openai.com/mcp"),
                            );
                        });
                        w.horizontal_wrapped(|q| {
                            q.label(
                                egui::RichText::new("Presets:")
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                            if q.small_button("OpenAI Docs MCP").clicked() {
                                ui.vfs_mcp_url_input =
                                    "https://developers.openai.com/mcp".to_string();
                                if ui.vfs_mount_input.trim().is_empty() {
                                    ui.vfs_mount_input = "/tmp/mcpfs-openai-docs".to_string();
                                }
                            }
                            for srv in ui
                                .ai_snapshot
                                .mcp_servers
                                .iter()
                                .filter(|s| s.is_remote_url)
                                .take(4)
                                .cloned()
                                .collect::<Vec<_>>()
                            {
                                if q.small_button(&srv.name).clicked() {
                                    ui.vfs_mcp_url_input = srv.target.clone();
                                    ui.vfs_mount_input = format!("/tmp/mcpfs-{}", srv.name);
                                }
                            }
                        });
                        w.label(
                            egui::RichText::new(
                                "Mounts a remote MCP server via OpenAI `mcpfs-fusefs` exposing tools/, resources/ & skills/ as live voxels.",
                            )
                            .size(10.5)
                            .color(c32(125, 211, 252, 255)),
                        );
                    }
                    VirtualFolderMode::McpfsVirtioFs => {
                        w.horizontal(|r| {
                            r.label("MCPFS virtio-fs Tag:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_tag_input)
                                    .desired_width(240.0)
                                    .hint_text("e.g. mcpfs"),
                            );
                        });
                        w.label(
                            egui::RichText::new(
                                "Mounts an OpenAI `mcpfs-virtiofs` host device into a Linux VM/sandbox using `mount -t virtiofs`.",
                            )
                            .size(10.5)
                            .color(c32(192, 132, 252, 255)),
                        );
                    }
                    VirtualFolderMode::FuseOverlay | VirtualFolderMode::SymlinkCollection => {
                        w.label(
                            egui::RichText::new("Source folders (comma-separated):")
                                .size(11.5)
                                .color(c32(148, 163, 184, 255)),
                        );
                        w.add(
                            egui::TextEdit::singleline(&mut ui.vfs_sources_input)
                                .desired_width(560.0)
                                .hint_text("/path/folderA, /path/folderB"),
                        );
                    }
                    VirtualFolderMode::FuseBind => {
                        w.horizontal(|r| {
                            r.label("Source Folder:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_sources_input)
                                    .desired_width(420.0)
                                    .hint_text("/path/to/source"),
                            );
                        });
                    }
                    VirtualFolderMode::VirtioFs => {
                        w.horizontal(|r| {
                            r.label("virtio-fs Tag:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_tag_input)
                                    .desired_width(240.0)
                                    .hint_text("e.g. shared_fs"),
                            );
                        });
                    }
                }

                w.add_space(8.0);
                if w.button("▸ Create & Mount Virtual Folder").clicked() {
                    let mount_pt = PathBuf::from(ui.vfs_mount_input.trim());
                    let sources: Vec<PathBuf> = ui
                        .vfs_sources_input
                        .split(',')
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .collect();
                    let spec = match ui.vfs_mode {
                        VirtualFolderMode::McpmountWinFsp => VirtualFolderSpec::McpmountWinFsp {
                            mount_point: mount_pt.clone(),
                            server_name: ui.vfs_mcp_server_name.trim().to_string(),
                            server_target: if ui.vfs_mcp_is_remote {
                                ui.vfs_mcp_url_input.trim().to_string()
                            } else {
                                ui.vfs_mcp_cmd_input.trim().to_string()
                            },
                            server_args: if ui.vfs_mcp_is_remote {
                                Vec::new()
                            } else {
                                ui.vfs_mcp_args_input
                                    .split_whitespace()
                                    .map(|s| s.to_string())
                                    .collect()
                            },
                            is_remote_url: ui.vfs_mcp_is_remote,
                        },
                        VirtualFolderMode::McpfsFuse => VirtualFolderSpec::McpfsFuse {
                            mount_point: mount_pt.clone(),
                            server_url: ui.vfs_mcp_url_input.trim().to_string(),
                        },
                        VirtualFolderMode::McpfsVirtioFs => VirtualFolderSpec::McpfsVirtioFs {
                            mount_point: mount_pt.clone(),
                            tag: ui.vfs_tag_input.trim().to_string(),
                        },
                        VirtualFolderMode::FuseOverlay => VirtualFolderSpec::FuseOverlay {
                            mount_point: mount_pt.clone(),
                            sources,
                        },
                        VirtualFolderMode::FuseBind => VirtualFolderSpec::FuseBind {
                            mount_point: mount_pt.clone(),
                            source: sources.into_iter().next().unwrap_or_default(),
                        },
                        VirtualFolderMode::VirtioFs => VirtualFolderSpec::VirtioFs {
                            mount_point: mount_pt.clone(),
                            tag: ui.vfs_tag_input.trim().to_string(),
                        },
                        VirtualFolderMode::SymlinkCollection => VirtualFolderSpec::SymlinkCollection {
                            folder_path: mount_pt.clone(),
                            targets: sources,
                        },
                    };
                    match platform.0.create_virtual_folder(spec) {
                        Ok(msg) => {
                            state.status_toast = Some((msg, now, false));
                            ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                            let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                include_system: state.include_system,
                                include_symlinks: state.include_symlinks,
                            });
                        }
                        Err(err) => {
                            state.status_toast = Some((err, now, true));
                        }
                    }
                }
            });
        if !open {
            ui.show_virtual_folders_modal = false;
        }
    }

    // ■ Built-In AI Markdown Editor & Live Preview Modal
    if let Some(md_path) = ui.md_editor_path.clone() {
        let mut open = true;
        let fname = md_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Markdown".to_string());
        let title = if ui.md_editor_dirty {
            format!("■ Markdown Editor · {fname} *")
        } else {
            format!("■ Markdown Editor · {fname}")
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(860.0)
            .default_height(560.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                w.horizontal_wrapped(|bar| {
                    bar.selectable_value(&mut ui.md_editor_view_mode, 0, "Split");
                    bar.selectable_value(&mut ui.md_editor_view_mode, 1, "Edit");
                    bar.selectable_value(&mut ui.md_editor_view_mode, 2, "Preview");
                    bar.separator();
                    let save_btn = egui::Button::new(
                        egui::RichText::new("✓ Save")
                            .strong()
                            .color(c32(248, 250, 252, 255)),
                    )
                    .fill(if ui.md_editor_dirty {
                        c32(127, 227, 181, 75)
                    } else {
                        c32(30, 41, 59, 185)
                    });
                    if bar.add(save_btn).clicked() {
                        match fs::write(&md_path, &ui.md_editor_content) {
                            Ok(_) => {
                                ui.md_editor_dirty = false;
                                ui.md_cache_folder.clear();
                                if let Some(parent) = md_path.parent() {
                                    state.record_activity(
                                        parent,
                                        ActivityKind::Modified,
                                        format!("Saved {fname}"),
                                    );
                                }
                                state.status_toast = Some((
                                    format!("Saved {}", md_path.display()),
                                    now,
                                    false,
                                ));
                            }
                            Err(e) => {
                                state.status_toast =
                                    Some((format!("Save failed: {e}"), now, true));
                            }
                        }
                    }
                    if let Some(app) = ui.ai_snapshot.markdown_apps.first().cloned() {
                        if bar.small_button(format!("▸ Open in {}", app.name)).clicked() {
                            if let Err(e) = launch_markdown_app(&app, &md_path) {
                                state.status_toast = Some((e, now, true));
                            }
                        }
                    }
                    if let Some(ide) = ui.ai_snapshot.ides.first().cloned() {
                        if bar.small_button(format!("▸ Open in {}", ide.name)).clicked() {
                            if let Err(e) = launch_ide_target(&ide, &md_path) {
                                state.status_toast = Some((e, now, true));
                            }
                        }
                    }
                    bar.label(
                        egui::RichText::new(truncate_str(&md_path.to_string_lossy(), 54))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });
                w.separator();

                let avail = w.available_size();
                let body_h = (avail.y - 8.0).max(240.0);
                let render_preview = |p_ui: &mut egui::Ui, content: &str| {
                    let mut in_code = false;
                    for raw_line in content.lines() {
                        let line = raw_line.trim_end();
                        if line.trim_start().starts_with("```") {
                            in_code = !in_code;
                            p_ui.separator();
                            continue;
                        }
                        if in_code {
                            p_ui.label(
                                egui::RichText::new(line)
                                    .monospace()
                                    .size(11.0)
                                    .color(c32(125, 211, 252, 255)),
                            );
                        } else if let Some(h1) = line.strip_prefix("# ") {
                            p_ui.add_space(4.0);
                            p_ui.label(
                                egui::RichText::new(h1)
                                    .strong()
                                    .size(18.0)
                                    .color(c32(248, 250, 252, 255)),
                            );
                            p_ui.separator();
                        } else if let Some(h2) = line.strip_prefix("## ") {
                            p_ui.add_space(4.0);
                            p_ui.label(
                                egui::RichText::new(h2)
                                    .strong()
                                    .size(14.5)
                                    .color(c32(127, 227, 181, 255)),
                            );
                        } else if let Some(h3) = line.strip_prefix("### ") {
                            p_ui.label(
                                egui::RichText::new(h3)
                                    .strong()
                                    .size(12.5)
                                    .color(c32(192, 132, 252, 255)),
                            );
                        } else if let Some(t) = line.trim_start().strip_prefix("- [ ] ") {
                            p_ui.label(
                                egui::RichText::new(format!("☐ {t}"))
                                    .size(11.5)
                                    .color(c32(253, 230, 138, 255)),
                            );
                        } else if let Some(t) = line
                            .trim_start()
                            .strip_prefix("- [x] ")
                            .or_else(|| line.trim_start().strip_prefix("- [X] "))
                        {
                            p_ui.label(
                                egui::RichText::new(format!("☑ {t}"))
                                    .size(11.5)
                                    .color(c32(127, 227, 181, 255)),
                            );
                        } else if let Some(b) = line.trim_start().strip_prefix("- ") {
                            p_ui.label(
                                egui::RichText::new(format!("• {b}"))
                                    .size(11.5)
                                    .color(c32(226, 232, 240, 255)),
                            );
                        } else if let Some(q) = line.trim_start().strip_prefix("> ") {
                            p_ui.label(
                                egui::RichText::new(format!("│ {q}"))
                                    .italics()
                                    .size(11.2)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        } else if line.is_empty() {
                            p_ui.add_space(4.0);
                        } else {
                            p_ui.label(
                                egui::RichText::new(line)
                                    .size(11.5)
                                    .color(c32(226, 232, 240, 255)),
                            );
                        }
                    }
                };

                match ui.md_editor_view_mode {
                    1 => {
                        egui::ScrollArea::vertical()
                            .id_salt("md_editor_only_scroll")
                            .max_height(body_h)
                            .show(w, |sc| {
                                let resp = sc.add(
                                    egui::TextEdit::multiline(&mut ui.md_editor_content)
                                        .code_editor()
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(28),
                                );
                                if resp.changed() {
                                    ui.md_editor_dirty = true;
                                }
                            });
                    }
                    2 => {
                        egui::ScrollArea::vertical()
                            .id_salt("md_preview_only_scroll")
                            .max_height(body_h)
                            .show(w, |sc| {
                                render_preview(sc, &ui.md_editor_content);
                            });
                    }
                    _ => {
                        let col_w = ((avail.x - 22.0) * 0.5).max(200.0);
                        w.horizontal_top(|cols| {
                            cols.vertical(|left| {
                                left.set_width(col_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("md_split_edit_scroll")
                                    .max_height(body_h)
                                    .show(left, |sc| {
                                        let resp = sc.add(
                                            egui::TextEdit::multiline(&mut ui.md_editor_content)
                                                .code_editor()
                                                .desired_width(col_w - 14.0)
                                                .desired_rows(28),
                                        );
                                        if resp.changed() {
                                            ui.md_editor_dirty = true;
                                        }
                                    });
                            });
                            cols.separator();
                            cols.vertical(|right| {
                                right.set_width(col_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("md_split_preview_scroll")
                                    .max_height(body_h)
                                    .show(right, |sc| {
                                        render_preview(sc, &ui.md_editor_content);
                                    });
                            });
                        });
                    }
                }
            });
        if !open {
            ui.md_editor_path = None;
        }
    }

    // ■ Expandable Full IDE-Style Live Editor Window (Agent-Touched Sidebar + Live Reload + [Code | Live Diff])
    if ui.show_ide_editor {
        let mut open = ui.show_ide_editor;
        let mut dock_back = false;
        let cur_fname = ui
            .editing_file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "No File Open".to_string());
        let dirty_mark = if ui.editing_file_dirty { " *" } else { "" };

        let screen_sz = ctx.screen_rect().size();
        let max_win_sz = egui::vec2((screen_sz.x - 48.0).max(680.0), (screen_sz.y - 68.0).max(420.0));
        let def_win_sz = egui::vec2(1040.0_f32.min(max_win_sz.x), 640.0_f32.min(max_win_sz.y));

        egui::Window::new(format!("■ VEXPL LIVE IDE · {cur_fname}{dirty_mark}"))
            .id(egui::Id::new("vexpl_full_ide_editor_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(def_win_sz)
            .min_size([640.0, 400.0])
            .max_size(max_win_sz)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .show(ctx, |w| {
                // Top IDE Toolbar
                w.horizontal_wrapped(|bar| {
                    bar.checkbox(&mut ui.editor_follow_agent, "⚡ Follow Agent Edits")
                        .on_hover_text(
                            "Automatically switch to and live-reload files as AI agents edit/create/read them",
                        );
                    bar.separator();
                    if bar
                        .selectable_label(ui.editor_view_mode == 0, "■ Code")
                        .clicked()
                    {
                        ui.editor_view_mode = 0;
                    }
                    let diff_lbl = if ui.editing_diff_stats.0 > 0 || ui.editing_diff_stats.1 > 0 {
                        format!(
                            "⇄ Live Diff (+{} / -{})",
                            ui.editing_diff_stats.0, ui.editing_diff_stats.1
                        )
                    } else {
                        "⇄ Live Diff".to_string()
                    };
                    if bar
                        .selectable_label(ui.editor_view_mode == 1, diff_lbl)
                        .clicked()
                    {
                        ui.editor_view_mode = 1;
                    }
                    if let Some((ref badge, rgb, ref tstr, _)) = ui.editing_last_agent_badge {
                        bar.separator();
                        bar.label(
                            egui::RichText::new(format!("● {badge} · {tstr}"))
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(rgb32(rgb)),
                        );
                    }
                    bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("⤡ Dock")
                            .on_hover_text("Dock back into the Left Side Panel")
                            .clicked()
                        {
                            dock_back = true;
                        }
                        if let Some(ref ep) = ui.editing_file_path.clone() {
                            if r.small_button("↗ External")
                                .on_hover_text("Open in external IDE / editor")
                                .clicked()
                            {
                                if let Err(err) = platform.0.open_file_in_editor(ep) {
                                    state.status_toast = Some((err, now, true));
                                }
                            }
                            if r.small_button("↻ Reload")
                                .on_hover_text("Reload latest file contents from disk")
                                .clicked()
                            {
                                if let Ok(fresh) = fs::read_to_string(ep) {
                                    let (a, rem, dl) =
                                        compute_live_diff(&ui.editing_file_content, &fresh);
                                    ui.editing_prev_content =
                                        std::mem::replace(&mut ui.editing_file_content, fresh);
                                    ui.editing_diff_stats = (a, rem);
                                    ui.editing_live_diff = dl;
                                    ui.editing_file_dirty = false;
                                    ui.editing_external_changed = None;
                                }
                            }
                            let ctrl_s = ctx.input(|i| {
                                i.modifiers.ctrl && i.key_pressed(egui::Key::S)
                            });
                            if r.button(
                                egui::RichText::new(if ui.editing_file_dirty {
                                    "Save * (Ctrl+S)"
                                } else {
                                    "Save (Ctrl+S)"
                                })
                                .strong()
                                .size(10.5),
                            )
                            .clicked()
                                || ctrl_s
                            {
                                match fs::write(ep, &ui.editing_file_content) {
                                    Ok(_) => {
                                        ui.editing_file_dirty = false;
                                        ui.editing_prev_content = ui.editing_file_content.clone();
                                        ui.editing_external_changed = None;
                                        state.status_toast = Some((
                                            format!("Saved {cur_fname}"),
                                            now,
                                            false,
                                        ));
                                        let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                            include_system: state.include_system,
                                            include_symlinks: state.include_symlinks,
                                        });
                                    }
                                    Err(e) => {
                                        state.status_toast =
                                            Some((format!("Save failed: {e}"), now, true));
                                    }
                                }
                            }
                        }
                    });
                });

                if let Some(ref ep) = ui.editing_file_path {
                    w.label(
                        egui::RichText::new(format!(
                            "{}  ·  {} lines",
                            ep.display(),
                            ui.editing_file_content.lines().count()
                        ))
                        .monospace()
                        .size(9.5)
                        .color(c32(148, 163, 184, 255)),
                    );
                }

                if let Some((ref who, rgb)) = ui.editing_external_changed.clone() {
                    w.add_space(3.0);
                    egui::Frame::NONE
                        .fill(c32(55, 36, 12, 220))
                        .stroke(egui::Stroke::new(1.0_f32, rgb32(rgb)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(w, |warn| {
                            warn.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(format!(
                                        "⚠ File updated on disk by {who} while you have unsaved edits."
                                    ))
                                    .size(10.5)
                                    .color(c32(254, 243, 199, 255)),
                                );
                                if let Some(ref ep) = ui.editing_file_path.clone() {
                                    if h.small_button("↻ Reload & View Diff").clicked() {
                                        if let Ok(fresh) = fs::read_to_string(ep) {
                                            let (a, rem, dl) =
                                                compute_live_diff(&ui.editing_file_content, &fresh);
                                            ui.editing_prev_content = std::mem::replace(
                                                &mut ui.editing_file_content,
                                                fresh,
                                            );
                                            ui.editing_diff_stats = (a, rem);
                                            ui.editing_live_diff = dl;
                                            ui.editing_file_dirty = false;
                                            ui.editing_external_changed = None;
                                            ui.editor_view_mode = 1;
                                        }
                                    }
                                }
                                if h.small_button("Keep Mine").clicked() {
                                    ui.editing_external_changed = None;
                                }
                            });
                        });
                }

                w.separator();
                let avail_w = w.available_width().floor();
                let body_h = (w.available_height() - 16.0).max(200.0).floor();
                let sidebar_w = 220.0_f32.min((avail_w * 0.25).floor()).max(140.0);
                // Leave generous horizontal slack (36px) so inner columns NEVER trigger Window auto-growth!
                let main_w = (avail_w - sidebar_w - 36.0).max(240.0).floor();

                w.horizontal_top(|cols| {
                    // Left IDE Sidebar: Strictly Agent-Touched Files + Current Folder Files
                    cols.vertical(|sb| {
                        sb.set_width(sidebar_w);
                        sb.set_max_width(sidebar_w);
                        egui::ScrollArea::vertical()
                            .id_salt("ide_sidebar_scroll")
                            .max_height(body_h)
                            .auto_shrink([false, false])
                            .show(sb, |sc| {
                                sc.label(
                                    egui::RichText::new(format!(
                                        "⚡ AGENT-TOUCHED ({})",
                                        ui.agent_touched_files.len()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.6)
                                    .color(c32(192, 132, 252, 255)),
                                );
                                sc.add_space(3.0);
                                let mut pick_path: Option<(PathBuf, Option<(String, [u8; 3], String)>)> =
                                    None;
                                if ui.agent_touched_files.is_empty() {
                                    sc.label(
                                        egui::RichText::new(
                                            "No agent file edits yet — files touched by connected agents appear here automatically.",
                                        )
                                        .size(9.5)
                                        .color(c32(100, 116, 139, 255)),
                                    );
                                } else {
                                    for item in &ui.agent_touched_files {
                                        let is_sel = ui
                                            .editing_file_path
                                            .as_ref()
                                            .map_or(false, |p| {
                                                normalize_path_cmp(p)
                                                    == normalize_path_cmp(&item.path)
                                            });
                                        let lbl = egui::RichText::new(format!(
                                            "● [{}] {} · {}",
                                            item.callsign,
                                            truncate_str(&item.file_name, 16),
                                            item.action_label
                                        ))
                                        .monospace()
                                        .size(9.6)
                                        .color(if is_sel {
                                            c32(255, 255, 255, 255)
                                        } else {
                                            rgb32(item.rgb)
                                        });
                                        if sc
                                            .selectable_label(is_sel, lbl)
                                            .on_hover_text(format!(
                                                "{} ({})",
                                                item.path.display(),
                                                item.time_str
                                            ))
                                            .clicked()
                                        {
                                            pick_path = Some((
                                                item.path.clone(),
                                                Some((
                                                    format!("[{}] {}", item.callsign, item.action_label),
                                                    item.rgb,
                                                    item.time_str.clone(),
                                                )),
                                            ));
                                        }
                                    }
                                }

                                sc.add_space(8.0);
                                sc.separator();
                                sc.label(
                                    egui::RichText::new(format!(
                                        "■ FOLDER FILES ({})",
                                        ui.direct_files.len()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.6)
                                    .color(c32(56, 189, 248, 255)),
                                );
                                sc.add_space(3.0);
                                let active_dir_for_ide = state
                                    .tree
                                    .as_ref()
                                    .and_then(|t| t.nodes.get(state.active_id))
                                    .map(|n| n.full_path.clone())
                                    .unwrap_or_default();
                                for f in ui.direct_files.iter().take(40) {
                                    let fpath = active_dir_for_ide.join(&f.name);
                                    let is_sel = ui
                                        .editing_file_path
                                        .as_ref()
                                        .map_or(false, |p| {
                                            normalize_path_cmp(p) == normalize_path_cmp(&fpath)
                                        });
                                    let lbl = egui::RichText::new(truncate_str(&f.name, 26))
                                        .monospace()
                                        .size(9.8)
                                        .color(if is_sel {
                                            c32(248, 250, 252, 255)
                                        } else {
                                            c32(203, 213, 225, 255)
                                        });
                                    if sc.selectable_label(is_sel, lbl).clicked() {
                                        pick_path = Some((fpath, None));
                                    }
                                }

                                if let Some((pp, badge_opt)) = pick_path {
                                    match fs::read_to_string(&pp) {
                                        Ok(txt) => {
                                            ui.editing_file_path = Some(pp);
                                            ui.editing_prev_content = txt.clone();
                                            ui.editing_file_content = txt;
                                            ui.editing_file_dirty = false;
                                            ui.editing_live_diff.clear();
                                            ui.editing_diff_stats = (0, 0);
                                            ui.editing_external_changed = None;
                                            if let Some((b, rgb, ts)) = badge_opt {
                                                ui.editing_last_agent_badge = Some((b, rgb, ts, now));
                                            }
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((
                                                format!("Cannot open as text: {e}"),
                                                now,
                                                true,
                                            ));
                                        }
                                    }
                                }
                            });
                    });

                    cols.separator();

                    // Right Main IDE Editor / Live Diff Surface
                    cols.vertical(|main| {
                        main.set_width(main_w);
                        main.set_max_width(main_w);
                        if ui.editing_file_path.is_none() {
                            main.add_space(24.0);
                            main.label(
                                egui::RichText::new(
                                    "Pick a file from the sidebar, or wait for an AI agent to edit a file while ⚡ Follow Agent Edits is ON.",
                                )
                                .size(11.5)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else if ui.editor_view_mode == 1 {
                            egui::ScrollArea::both()
                                .id_salt("ide_main_diff_scroll")
                                .max_width(main_w)
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(main, |sc| {
                                    render_live_diff_lines(sc, &ui.editing_live_diff);
                                });
                        } else {
                            let line_count = ui.editing_file_content.lines().count().max(1);
                            let gutter_text: String = (1..=line_count)
                                .map(|n| format!("{n:>4}"))
                                .collect::<Vec<_>>()
                                .join("\n");
                            egui::ScrollArea::both()
                                .id_salt("ide_main_code_scroll")
                                .max_width((main_w - 8.0).max(220.0))
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(main, |sc| {
                                    sc.horizontal_top(|ed_row| {
                                        ed_row.add(
                                            egui::Label::new(
                                                egui::RichText::new(gutter_text)
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(c32(100, 116, 139, 185)),
                                            )
                                            .selectable(false),
                                        );
                                        ed_row.separator();
                                        let resp = ed_row.add(
                                            egui::TextEdit::multiline(&mut ui.editing_file_content)
                                                .code_editor()
                                                .desired_width((main_w - 88.0).max(160.0))
                                                .desired_rows(24),
                                        );
                                        if resp.changed() {
                                            ui.editing_file_dirty = true;
                                        }
                                    });
                                });
                        }
                    });
                });
            });
        ui.show_ide_editor = open && !dock_back;
    }

    // ⚙ Opt-In Tree Snapshot Cache Manager (OFF by default · Tidy & User-Controlled)
    if ui.show_cache_manager {
        let mut open = ui.show_cache_manager;
        let cfg_dir = platform.0.config_dir();
        let default_cache_path = AppSettings::default_cache_dir(&cfg_dir);
        let active_cache_dir = ui.effective_cache_dir(&cfg_dir);
        let total_cache_bytes: u64 = ui.cache_entries.iter().map(|e| e.file_size_bytes).sum();
        let snapshot_count = ui.cache_entries.len();

        egui::Window::new("⚙ Cache Manager")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(600.0)
            .default_height(490.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                // Status header bar
                egui::Frame::NONE
                    .fill(c32(10, 16, 27, 232))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if ui.cache_enabled {
                            c32(127, 227, 181, 145)
                        } else {
                            c32(71, 85, 105, 130)
                        },
                    ))
                    .inner_margin(egui::Margin::same(10))
                    .show(w, |hdr| {
                        hdr.horizontal(|h| {
                            h.label(
                                egui::RichText::new(if ui.cache_enabled {
                                    "● CACHE: ON"
                                } else {
                                    "○ CACHE: OFF (DEFAULT)"
                                })
                                .monospace()
                                .strong()
                                .size(11.5)
                                .color(if ui.cache_enabled {
                                    c32(127, 227, 181, 255)
                                } else {
                                    c32(148, 163, 184, 255)
                                }),
                            );
                            h.label(
                                egui::RichText::new(format!(
                                    "· {} snapshot(s) · {} on disk",
                                    snapshot_count,
                                    format_bytes(total_cache_bytes)
                                ))
                                .monospace()
                                .size(10.5)
                                .color(c32(125, 211, 252, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("↻ Refresh").clicked() {
                                    ui.refresh_cache_entries(&cfg_dir);
                                }
                            });
                        });
                        hdr.add_space(4.0);
                        hdr.label(
                            egui::RichText::new(
                                "Cache is OFF by default so VEXPL leaves zero cache files on disk unless you opt in. When enabled, VEXPL saves compact .vexplcache snapshots for instant relaunch and refreshes live changes in the background.",
                            )
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });

                w.add_space(8.0);

                // First-enable / Change Location Confirmation Prompt
                if ui.cache_confirm_location {
                    egui::Frame::NONE
                        .fill(c32(12, 22, 36, 240))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 175)))
                        .inner_margin(egui::Margin::same(10))
                        .show(w, |box_ui| {
                            box_ui.label(
                                egui::RichText::new("CHOOSE & CONFIRM CACHE LOCATION")
                                    .monospace()
                                    .strong()
                                    .size(10.5)
                                    .color(c32(125, 211, 252, 255)),
                            );
                            box_ui.label(
                                egui::RichText::new(
                                    "Is this cache folder okay, or would you like to pick a different location? VEXPL only creates and deletes *.vexplcache files inside it.",
                                )
                                .size(10.8)
                                .color(c32(226, 232, 240, 255)),
                            );
                            box_ui.add_space(6.0);
                            box_ui.horizontal(|h| {
                                h.add(
                                    egui::TextEdit::singleline(&mut ui.cache_dir_input)
                                        .desired_width(370.0)
                                        .hint_text(default_cache_path.to_string_lossy().as_ref()),
                                );
                                if h.button("Browse…")
                                    .on_hover_text("Pick a custom cache folder using the native OS dialog")
                                    .clicked()
                                {
                                    let seed = PathBuf::from(ui.cache_dir_input.trim());
                                    let seed = if seed.exists() && seed.is_dir() {
                                        seed
                                    } else {
                                        cfg_dir.clone()
                                    };
                                    ui.browse_for_cache_dir = true;
                                    ui.browse_in_progress = true;
                                    platform.0.spawn_folder_picker(seed, ui.browse_tx.clone());
                                }
                                if h.small_button("Default")
                                    .on_hover_text(format!(
                                        "Reset to default: {}",
                                        default_cache_path.display()
                                    ))
                                    .clicked()
                                {
                                    ui.cache_dir_input =
                                        default_cache_path.to_string_lossy().to_string();
                                }
                            });
                            box_ui.add_space(8.0);
                            box_ui.horizontal(|h| {
                                let ok_btn = egui::Button::new(
                                    egui::RichText::new("✓ Use This Location & Enable Cache")
                                        .strong()
                                        .color(c32(248, 250, 252, 255)),
                                )
                                .fill(c32(127, 227, 181, 65))
                                .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 210)));
                                if h.add(ok_btn).clicked() {
                                    let trimmed = ui.cache_dir_input.trim();
                                    let chosen = if trimmed.is_empty() {
                                        default_cache_path.clone()
                                    } else {
                                        PathBuf::from(trimmed)
                                    };
                                    match fs::create_dir_all(&chosen) {
                                        Ok(_) => {
                                            ui.cache_enabled = true;
                                            ui.cache_dir = if chosen == default_cache_path {
                                                None
                                            } else {
                                                Some(chosen.clone())
                                            };
                                            ui.cache_confirm_location = false;
                                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                                            // Immediately snapshot the currently open tree if available
                                            if let Some(ref tree) = state.tree {
                                                let _ = save_tree_snapshot(&chosen, tree);
                                            }
                                            ui.refresh_cache_entries(&cfg_dir);
                                            state.status_toast = Some((
                                                format!("Cache enabled -> {}", chosen.display()),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((
                                                format!(
                                                    "Could not use folder {}: {e}",
                                                    chosen.display()
                                                ),
                                                now,
                                                true,
                                            ));
                                        }
                                    }
                                }
                                if h.button("Cancel").clicked() {
                                    ui.cache_confirm_location = false;
                                }
                            });
                        });
                } else {
                    // Normal ON/OFF Controls Strip
                    w.horizontal_wrapped(|h| {
                        if !ui.cache_enabled {
                            let enable_btn = egui::Button::new(
                                egui::RichText::new("▸ Enable Tree Snapshot Cache…")
                                    .strong()
                                    .color(c32(248, 250, 252, 255)),
                            )
                            .fill(c32(127, 227, 181, 58))
                            .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 195)));
                            if h.add(enable_btn).clicked() {
                                ui.cache_dir_input =
                                    active_cache_dir.to_string_lossy().to_string();
                                ui.cache_confirm_location = true;
                            }
                        } else {
                            if h.button("Turn Cache Off").clicked() {
                                ui.cache_enabled = false;
                                ui.persist_settings(&cfg_dir, Some(current_root_path));
                                state.status_toast = Some((
                                    "Tree snapshot cache turned OFF (existing snapshots can be cleared below)"
                                        .to_string(),
                                    now,
                                    false,
                                ));
                            }
                            if h.button("Change Location…").clicked() {
                                ui.cache_dir_input =
                                    active_cache_dir.to_string_lossy().to_string();
                                ui.cache_confirm_location = true;
                            }
                            if let Some(ref tree) = state.tree {
                                if h.button("▸ Save Current Root Now").clicked() {
                                    match save_tree_snapshot(&active_cache_dir, tree) {
                                        Ok(_) => {
                                            ui.refresh_cache_entries(&cfg_dir);
                                            state.status_toast = Some((
                                                format!(
                                                    "Saved snapshot for {}",
                                                    tree.root_path.display()
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                }
                            }
                        }
                        if active_cache_dir.exists()
                            && h.button("📂 Open Cache Folder").clicked()
                        {
                            platform.0.open_in_file_manager(&active_cache_dir);
                        }
                    });

                    w.add_space(4.0);
                    w.label(
                        egui::RichText::new(format!(
                            "Location: {}",
                            active_cache_dir.display()
                        ))
                        .monospace()
                        .size(10.0)
                        .color(c32(148, 163, 184, 255)),
                    );

                    if ui.cache_enabled {
                        w.add_space(6.0);
                        w.horizontal_wrapped(|pol| {
                            pol.label(
                                egui::RichText::new("ON EXIT:")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(125, 211, 252, 255)),
                            );
                            for policy in [
                                CacheExitPolicy::Ask,
                                CacheExitPolicy::UpdateAndKeep,
                                CacheExitPolicy::LeaveAsIs,
                                CacheExitPolicy::ClearOnExit,
                            ] {
                                let sel = ui.cache_exit_policy == policy;
                                let btn = egui::Button::new(
                                    egui::RichText::new(policy.label())
                                        .size(10.2)
                                        .color(if sel {
                                            c32(248, 250, 252, 255)
                                        } else {
                                            c32(148, 163, 184, 255)
                                        }),
                                )
                                .fill(if sel {
                                    c32(125, 211, 252, 55)
                                } else {
                                    c32(15, 23, 42, 185)
                                })
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if sel {
                                        c32(125, 211, 252, 190)
                                    } else {
                                        c32(51, 65, 85, 130)
                                    },
                                ));
                                if pol.add(btn).clicked() {
                                    ui.cache_exit_policy = policy;
                                    ui.persist_settings(&cfg_dir, Some(current_root_path));
                                }
                            }
                        });
                    }
                }

                w.add_space(8.0);
                w.separator();
                w.add_space(6.0);

                // Stored Snapshots Header + Clear All Controls
                w.horizontal(|h| {
                    h.label(
                        egui::RichText::new("STORED SNAPSHOTS (.vexplcache)")
                            .monospace()
                            .strong()
                            .size(10.5)
                            .color(c32(125, 211, 252, 255)),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if snapshot_count > 0 {
                            if ui.cache_confirm_clear_all {
                                if r.small_button("Cancel").clicked() {
                                    ui.cache_confirm_clear_all = false;
                                }
                                let confirm_btn = egui::Button::new(
                                    egui::RichText::new(format!(
                                        "Confirm Clear All ({snapshot_count})"
                                    ))
                                    .strong()
                                    .color(c32(254, 226, 226, 255)),
                                )
                                .fill(c32(185, 28, 28, 185));
                                if r.add(confirm_btn).clicked() {
                                    match clear_all_cache(&active_cache_dir) {
                                        Ok((cnt, freed)) => {
                                            ui.cache_confirm_clear_all = false;
                                            ui.refresh_cache_entries(&cfg_dir);
                                            state.status_toast = Some((
                                                format!(
                                                    "Cleared {cnt} cache snapshot(s) · freed {}",
                                                    format_bytes(freed)
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            ui.cache_confirm_clear_all = false;
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                }
                            } else if r.small_button("✕ Clear All Cache").clicked() {
                                ui.cache_confirm_clear_all = true;
                            }
                        }
                    });
                });
                w.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("cache_entries_scroll")
                    .max_height(210.0)
                    .show(w, |sc| {
                        if ui.cache_entries.is_empty() {
                            sc.label(
                                egui::RichText::new(
                                    "Clean — zero cache snapshots stored on disk.",
                                )
                                .monospace()
                                .size(10.5)
                                .color(c32(127, 227, 181, 255)),
                            );
                        } else {
                            let entries = ui.cache_entries.clone();
                            for item in entries {
                                egui::Frame::NONE
                                    .fill(c32(15, 23, 42, 185))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::symmetric(9, 6))
                                    .show(sc, |row| {
                                        row.horizontal(|h| {
                                            h.vertical(|v| {
                                                v.label(
                                                    egui::RichText::new(
                                                        item.root_path.to_string_lossy().as_ref(),
                                                    )
                                                    .monospace()
                                                    .strong()
                                                    .size(11.0)
                                                    .color(c32(248, 250, 252, 255)),
                                                );
                                                v.label(
                                                    egui::RichText::new(format!(
                                                        "{} folders · {} files · {} on disk · saved {}",
                                                        format_number(item.folder_count),
                                                        format_number(item.file_count),
                                                        format_bytes(item.file_size_bytes),
                                                        format_datetime(item.saved_at_ms)
                                                    ))
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                            });
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("✕ Delete")
                                                        .on_hover_text("Delete this cached snapshot file")
                                                        .clicked()
                                                    {
                                                        match delete_cache_entry(&item.file_path) {
                                                            Ok(freed) => {
                                                                ui.refresh_cache_entries(&cfg_dir);
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Deleted snapshot ({} freed)",
                                                                        format_bytes(freed)
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                state.status_toast =
                                                                    Some((e, now, true));
                                                            }
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    });
                                sc.add_space(3.0);
                            }
                        }
                    });
            });
        if !open {
            ui.show_cache_manager = false;
            ui.cache_confirm_location = false;
            ui.cache_confirm_clear_all = false;
        }
    }

    // ⚙ Cache On Exit Confirmation Modal (shown on close when Cache is ON and policy == Ask)
    if ui.show_exit_cache_prompt {
        let mut open = ui.show_exit_cache_prompt;
        let cfg_dir = platform.0.config_dir();
        let active_cache_dir = ui.effective_cache_dir(&cfg_dir);
        let total_cache_bytes: u64 = ui.cache_entries.iter().map(|e| e.file_size_bytes).sum();
        let snapshot_count = ui.cache_entries.len();

        egui::Window::new("⚙ Cache On Exit")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(470.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                w.label(
                    egui::RichText::new("Tree Snapshot Cache is currently ON.")
                        .strong()
                        .size(12.5)
                        .color(c32(127, 227, 181, 255)),
                );
                w.add_space(4.0);
                w.label(
                    egui::RichText::new(
                        "What should VEXPL do with your cached snapshots as you close?",
                    )
                    .size(11.5)
                    .color(c32(226, 232, 240, 255)),
                );
                w.add_space(5.0);
                w.label(
                    egui::RichText::new(format!(
                        "Folder: {}\nCurrent cache: {} snapshot(s) · {} on disk",
                        active_cache_dir.display(),
                        snapshot_count,
                        format_bytes(total_cache_bytes)
                    ))
                    .monospace()
                    .size(10.0)
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(8.0);
                w.checkbox(
                    &mut ui.exit_prompt_remember,
                    "Remember my choice on future exits (changeable anytime in Cache Manager)",
                );
                w.add_space(10.0);
                w.horizontal_wrapped(|h| {
                    let upd_btn = egui::Button::new(
                        egui::RichText::new("▸ Update & Keep")
                            .strong()
                            .color(c32(248, 250, 252, 255)),
                    )
                    .fill(c32(127, 227, 181, 65))
                    .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 210)));
                    if h.add(upd_btn)
                        .on_hover_text("Save latest scanned tree to cache for instant next launch, then exit")
                        .clicked()
                    {
                        if let Some(ref tree) = state.tree {
                            let _ = save_tree_snapshot(&active_cache_dir, tree);
                        }
                        if ui.exit_prompt_remember {
                            ui.cache_exit_policy = CacheExitPolicy::UpdateAndKeep;
                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                        }
                        ui.show_exit_cache_prompt = false;
                        ui.confirmed_exit_now = true;
                    }

                    if h.button("Leave As-Is")
                        .on_hover_text("Exit immediately without rewriting existing cache snapshots")
                        .clicked()
                    {
                        if ui.exit_prompt_remember {
                            ui.cache_exit_policy = CacheExitPolicy::LeaveAsIs;
                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                        }
                        ui.show_exit_cache_prompt = false;
                        ui.confirmed_exit_now = true;
                    }

                    let clr_btn = egui::Button::new(
                        egui::RichText::new("✕ Clear Cache & Exit")
                            .strong()
                            .color(c32(254, 226, 226, 255)),
                    )
                    .fill(c32(185, 28, 28, 175))
                    .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 180)));
                    if h.add(clr_btn)
                        .on_hover_text("Delete all *.vexplcache files cleanly, then exit")
                        .clicked()
                    {
                        let _ = clear_all_cache(&active_cache_dir);
                        if ui.exit_prompt_remember {
                            ui.cache_exit_policy = CacheExitPolicy::ClearOnExit;
                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                        }
                        ui.show_exit_cache_prompt = false;
                        ui.confirmed_exit_now = true;
                    }

                    if h.button("Cancel").clicked() {
                        ui.show_exit_cache_prompt = false;
                    }
                });
            });
        if !open {
            ui.show_exit_cache_prompt = false;
        }
    }

    // ⚙ Root-Up Watchdog Manager Modal (Sensitive Files, Permissions, Collisions, Hotspots, Protected Folders & Alerts)
    if ui.show_watchdog_manager {
        let mut open = ui.show_watchdog_manager;
        let cfg_dir = platform.0.config_dir();
        let focused_folder = state
            .tree
            .as_ref()
            .and_then(|t| t.nodes.get(state.active_id))
            .map(|n| n.full_path.clone())
            .unwrap_or_else(|| current_root_path.to_path_buf());

        egui::Window::new("⚙ Watchdog Manager (Root-Up Rules & Alerts)")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .default_height(560.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                let mut changed = false;
                let unack = state.watchdog.unacknowledged_count();

                // Master status bar
                egui::Frame::NONE
                    .fill(c32(10, 16, 27, 232))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if state.watchdog.config.enabled {
                            c32(127, 227, 181, 140)
                        } else {
                            c32(71, 85, 105, 130)
                        },
                    ))
                    .inner_margin(egui::Margin::same(10))
                    .show(w, |hdr| {
                        hdr.horizontal(|h| {
                            let wd_on = state.watchdog.config.enabled;
                            if h.checkbox(
                                &mut state.watchdog.config.enabled,
                                egui::RichText::new(if wd_on {
                                    "● ROOT-UP WATCHDOG ACTIVE"
                                } else {
                                    "○ WATCHDOG PAUSED"
                                })
                                .monospace()
                                .strong()
                                .size(11.0)
                                .color(if wd_on {
                                    c32(127, 227, 181, 255)
                                } else {
                                    c32(148, 163, 184, 255)
                                }),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            h.label(
                                egui::RichText::new(format!(
                                    "· Root: {} · {} unread alert(s)",
                                    truncate_str(&current_root_path.to_string_lossy(), 30),
                                    unack
                                ))
                                .monospace()
                                .size(9.8)
                                .color(c32(125, 211, 252, 255)),
                            );
                        });
                    });

                w.add_space(6.0);

                egui::ScrollArea::vertical()
                    .id_salt("watchdog_mgr_scroll")
                    .max_height(460.0)
                    .show(w, |sc| {
                        // 1. Detection Rules
                        sc.label(
                            egui::RichText::new("ROOT-UP DETECTION RULES")
                                .monospace()
                                .strong()
                                .size(10.2)
                                .color(c32(125, 211, 252, 255)),
                        );
                        if sc
                            .checkbox(
                                &mut state.watchdog.config.watch_sensitive_files,
                                "Sensitive File & Secret Watchdog (.env, *.pem, *.key, .mcp.json, .git/config)",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        if sc
                            .checkbox(
                                &mut state.watchdog.config.watch_permissions,
                                "Permission / Attribute / Metadata Change Watchdog (PERM)",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        sc.horizontal(|h| {
                            if h.checkbox(
                                &mut state.watchdog.config.watch_collisions,
                                "Multi-Agent Write Collision Guard — window (secs):",
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            if h.add(
                                egui::DragValue::new(
                                    &mut state.watchdog.config.collision_window_secs,
                                )
                                .range(1.0..=60.0)
                                .speed(0.5),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                        });
                        sc.horizontal(|h| {
                            if h.checkbox(
                                &mut state.watchdog.config.watch_hotspots,
                                "Runaway Loop / Hotspot Detector — threshold writes:",
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            if h.add(
                                egui::DragValue::new(
                                    &mut state.watchdog.config.hotspot_writes_threshold,
                                )
                                .range(3..=200),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            h.label("in");
                            if h.add(
                                egui::DragValue::new(
                                    &mut state.watchdog.config.hotspot_window_secs,
                                )
                                .range(1.0..=60.0)
                                .speed(0.5),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            h.label("s");
                        });

                        sc.add_space(8.0);
                        sc.separator();
                        sc.add_space(6.0);

                        // 2. Protected Folders (Alert on ANY write/delete inside!)
                        sc.horizontal(|h| {
                            h.label(
                                egui::RichText::new("PROTECTED FOLDERS (ALERT ON ANY WRITE/DELETE)")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(248, 113, 113, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("+ Protect Focused Voxel").clicked() {
                                    if !state
                                        .watchdog
                                        .config
                                        .protected_folders
                                        .iter()
                                        .any(|p| p == &focused_folder)
                                    {
                                        state
                                            .watchdog
                                            .config
                                            .protected_folders
                                            .push(focused_folder.clone());
                                        changed = true;
                                    }
                                }
                            });
                        });
                        if state.watchdog.config.protected_folders.is_empty() {
                            sc.label(
                                egui::RichText::new(
                                    "None yet. Click '+ Protect Focused Voxel' to guard critical folders from accidental AI writes.",
                                )
                                .size(10.0)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            let mut rm_pf = None;
                            for (i, pf) in state
                                .watchdog
                                .config
                                .protected_folders
                                .iter()
                                .enumerate()
                            {
                                sc.horizontal(|h| {
                                    h.label(
                                        egui::RichText::new(format!("[PROTECTED] {}", pf.display()))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(254, 202, 202, 255)),
                                    );
                                    if h.small_button("✕").clicked() {
                                        rm_pf = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = rm_pf {
                                state.watchdog.config.protected_folders.remove(i);
                                changed = true;
                            }
                        }

                        sc.add_space(6.0);

                        // 3. Sensitive File Patterns + Muted Folders
                        sc.label(
                            egui::RichText::new("SENSITIVE FILE PATTERNS")
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(c32(251, 191, 36, 255)),
                        );
                        let mut rm_pat = None;
                        sc.horizontal_wrapped(|h| {
                            for (i, pat) in
                                state.watchdog.config.sensitive_patterns.iter().enumerate()
                            {
                                if h.small_button(format!("{pat}  ✕")).clicked() {
                                    rm_pat = Some(i);
                                }
                            }
                        });
                        if let Some(i) = rm_pat {
                            state.watchdog.config.sensitive_patterns.remove(i);
                            changed = true;
                        }
                        sc.horizontal(|h| {
                            h.add(
                                egui::TextEdit::singleline(&mut ui.watchdog_new_pattern)
                                    .desired_width(220.0)
                                    .hint_text("e.g. *.crt  or  production.toml"),
                            );
                            if h.small_button("+ Add Pattern").clicked() {
                                let p = ui.watchdog_new_pattern.trim().to_string();
                                if !p.is_empty() {
                                    state.watchdog.config.sensitive_patterns.push(p);
                                    ui.watchdog_new_pattern.clear();
                                    changed = true;
                                }
                            }
                        });

                        sc.add_space(6.0);
                        sc.label(
                            egui::RichText::new("MUTED FOLDERS (IGNORED BY WATCHDOG)")
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(c32(148, 163, 184, 255)),
                        );
                        let mut rm_mut = None;
                        sc.horizontal_wrapped(|h| {
                            for (i, mf) in state.watchdog.config.muted_folders.iter().enumerate() {
                                if h.small_button(format!("{mf}  ✕")).clicked() {
                                    rm_mut = Some(i);
                                }
                            }
                        });
                        if let Some(i) = rm_mut {
                            state.watchdog.config.muted_folders.remove(i);
                            changed = true;
                        }
                        sc.horizontal(|h| {
                            h.add(
                                egui::TextEdit::singleline(&mut ui.watchdog_new_muted)
                                    .desired_width(220.0)
                                    .hint_text("e.g. dist  or  .cache"),
                            );
                            if h.small_button("+ Mute Folder").clicked() {
                                let m = ui.watchdog_new_muted.trim().to_string();
                                if !m.is_empty() {
                                    state.watchdog.config.muted_folders.push(m);
                                    ui.watchdog_new_muted.clear();
                                    changed = true;
                                }
                            }
                        });

                        sc.add_space(8.0);
                        sc.separator();
                        sc.add_space(6.0);

                        // 4. Live Watchdog Alerts Inbox
                        sc.horizontal(|h| {
                            h.label(
                                egui::RichText::new(format!(
                                    "LIVE WATCHDOG ALERTS ({})",
                                    state.watchdog.alerts.len()
                                ))
                                .monospace()
                                .strong()
                                .size(10.2)
                                .color(c32(248, 113, 113, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if !state.watchdog.alerts.is_empty() {
                                    if r.small_button("Clear Alerts").clicked() {
                                        state.watchdog.alerts.clear();
                                    }
                                    if r.small_button("✓ Ack All").clicked() {
                                        state.watchdog.acknowledge_all();
                                    }
                                }
                            });
                        });
                        sc.add_space(4.0);
                        let alerts_list: Vec<_> =
                            state.watchdog.alerts.iter().take(30).cloned().collect();
                        if alerts_list.is_empty() {
                            sc.label(
                                egui::RichText::new("All clear — zero Watchdog alerts fired.")
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(127, 227, 181, 255)),
                            );
                        } else {
                            for al in alerts_list {
                                let [r, g, b] = al.kind.rgb();
                                egui::Frame::NONE
                                    .fill(c32(28, 12, 18, 210))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(r, g, b, 130)))
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .show(sc, |row| {
                                        row.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(format!(
                                                    "{} [{}]",
                                                    al.time_str,
                                                    al.kind.badge()
                                                ))
                                                .monospace()
                                                .strong()
                                                .size(9.5)
                                                .color(c32(r, g, b, 255)),
                                            );
                                            h.label(
                                                egui::RichText::new(&al.message)
                                                    .size(10.2)
                                                    .color(c32(248, 250, 252, 255)),
                                            );
                                            if let Some(nid) = al.node_id {
                                                h.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |act| {
                                                        if act.small_button("Go").clicked() {
                                                            state.navigate_to(nid);
                                                            ui.show_watchdog_manager = false;
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                    });
                                sc.add_space(3.0);
                            }
                        }
                    });

                if changed {
                    let _ = state.watchdog.config.save(&cfg_dir);
                }
            });
        if !open {
            ui.show_watchdog_manager = false;
        }
    }

    // ⚙ File Type Rules & Multi-Tier Classification Inspector Modal
    if ui.show_file_rules_modal {
        let mut open = ui.show_file_rules_modal;
        let mut rules_changed = false;

        egui::Window::new("⚙ File Type Rules & Auto-Classifier")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .default_height(490.0)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                // Live 5-tier classification summary
                if let Some(ref tree) = state.tree {
                    let st = &tree.classification_stats;
                    egui::Frame::NONE
                        .fill(c32(15, 23, 42, 185))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::same(10))
                        .show(w, |box_ui| {
                            box_ui.label(
                                egui::RichText::new("5-TIER AUTOMATIC CLASSIFICATION BREAKDOWN")
                                    .monospace()
                                    .size(10.5)
                                    .strong()
                                    .color(c32(56, 189, 248, 255)),
                            );
                            box_ui.add_space(5.0);
                            box_ui.horizontal_wrapped(|r| {
                                r.spacing_mut().item_spacing = egui::vec2(12.0, 4.0);
                                for (lbl, val, col) in [
                                    ("Custom", st.by_custom, c32(251, 191, 36, 255)),
                                    ("Curated", st.by_curated, c32(56, 189, 248, 255)),
                                    ("MIME (1,000+)", st.by_mime, c32(52, 211, 153, 255)),
                                    ("OS Lookup", st.by_os_lookup, c32(192, 132, 252, 255)),
                                    ("Magic Bytes", st.by_magic_bytes, c32(45, 212, 191, 255)),
                                    ("Still Other", st.remaining_other, c32(148, 163, 184, 255)),
                                ] {
                                    r.label(
                                        egui::RichText::new(format!(
                                            "{lbl}: {}",
                                            format_number(val)
                                        ))
                                        .monospace()
                                        .size(11.0)
                                        .color(col),
                                    );
                                }
                            });
                        });
                }

                w.add_space(8.0);

                // Add a custom extension rule
                w.horizontal(|add| {
                    add.label(egui::RichText::new("Assign extension:").size(12.0));
                    add.add(
                        egui::TextEdit::singleline(&mut ui.new_rule_ext)
                            .desired_width(110.0)
                            .hint_text(".ext (e.g. .xyz)"),
                    );
                    egui::ComboBox::from_id_salt("new_rule_cat_combo")
                        .selected_text(ui.new_rule_cat.label())
                        .width(130.0)
                        .show_ui(add, |cb| {
                            for cat in ALL_CATEGORIES {
                                cb.selectable_value(&mut ui.new_rule_cat, cat, cat.label());
                            }
                        });
                    if add.button("+ Add Rule").clicked() {
                        let clean = ui
                            .new_rule_ext
                            .trim()
                            .trim_start_matches('.')
                            .to_ascii_lowercase();
                        if !clean.is_empty() {
                            ui.custom_ext_rules.insert(clean, ui.new_rule_cat);
                            ui.new_rule_ext.clear();
                            rules_changed = true;
                        }
                    }
                });

                w.add_space(6.0);
                w.separator();

                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(w, |sc| {
                        // Section A: User Custom Rules
                        sc.label(
                            egui::RichText::new(format!(
                                "YOUR CUSTOM RULES ({})",
                                ui.custom_ext_rules.len()
                            ))
                            .monospace()
                            .size(10.5)
                            .color(c32(251, 191, 36, 255)),
                        );
                        if ui.custom_ext_rules.is_empty() {
                            sc.label(
                                egui::RichText::new(
                                    "No custom overrides yet. Assign any extension above or from 'Still in Other' below.",
                                )
                                .size(11.0)
                                .color(c32(100, 116, 139, 255)),
                            );
                        } else {
                            let mut sorted: Vec<(String, Category)> = ui
                                .custom_ext_rules
                                .iter()
                                .map(|(k, v)| (k.clone(), *v))
                                .collect();
                            sorted.sort_by(|a, b| a.0.cmp(&b.0));
                            let mut to_remove: Option<String> = None;
                            for (ext, cat) in sorted {
                                sc.horizontal(|row| {
                                    row.label(
                                        egui::RichText::new(format!(".{ext}"))
                                            .monospace()
                                            .strong()
                                            .size(12.0),
                                    );
                                    row.label("→");
                                    row.label(
                                        egui::RichText::new(cat.label())
                                            .color(rgb32(cat.rgb()))
                                            .strong()
                                            .size(12.0),
                                    );
                                    row.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |r| {
                                            if r.small_button("Remove").clicked() {
                                                to_remove = Some(ext.clone());
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(rem) = to_remove {
                                ui.custom_ext_rules.remove(&rem);
                                rules_changed = true;
                            }
                        }

                        sc.add_space(10.0);
                        sc.separator();

                        // Section B: Unknown extensions still in `Other`
                        if let Some(ref tree) = state.tree {
                            let mut others: Vec<(&String, &u64)> = tree
                                .classification_stats
                                .other_extensions
                                .iter()
                                .collect();
                            others.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));

                            sc.label(
                                egui::RichText::new(format!(
                                    "EXTENSIONS STILL IN 'OTHER' ({} unique)",
                                    others.len()
                                ))
                                .monospace()
                                .size(10.5)
                                .color(c32(148, 163, 184, 255)),
                            );

                            if others.is_empty() {
                                sc.label(
                                    egui::RichText::new(
                                        "Every file in the current root was recognized automatically!",
                                    )
                                    .size(11.5)
                                    .color(c32(52, 211, 153, 255)),
                                );
                            } else {
                                for (ext_disp, cnt) in others.into_iter().take(60) {
                                    sc.horizontal(|row| {
                                        row.label(
                                            egui::RichText::new(format!("{ext_disp}"))
                                                .monospace()
                                                .size(11.5)
                                                .color(c32(226, 232, 240, 255)),
                                        );
                                        row.label(
                                            egui::RichText::new(format!(
                                                "({} files)",
                                                format_number(*cnt)
                                            ))
                                            .monospace()
                                            .size(10.5)
                                            .color(c32(100, 116, 139, 255)),
                                        );
                                        if ext_disp != "(none)" {
                                            row.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    let clean = ext_disp.trim_start_matches('.').to_string();
                                                    egui::ComboBox::from_id_salt(format!("assign_{clean}"))
                                                        .selected_text("Assign to…")
                                                        .width(118.0)
                                                        .show_ui(r, |cb| {
                                                            for cat in ALL_CATEGORIES {
                                                                if cat == Category::Other {
                                                                    continue;
                                                                }
                                                                if cb.selectable_label(false, cat.label()).clicked() {
                                                                    ui.custom_ext_rules.insert(clean.clone(), cat);
                                                                    rules_changed = true;
                                                                }
                                                            }
                                                        });
                                                },
                                            );
                                        }
                                    });
                                }
                            }
                        }
                    });

                w.separator();
                w.label(
                    egui::RichText::new(format!(
                        "Rules file: {}",
                        custom_rules_path(&cfg_dir).display()
                    ))
                    .monospace()
                    .size(10.0)
                    .color(c32(100, 116, 139, 255)),
                );
            });

        if rules_changed {
            let _ = save_custom_rules(&cfg_dir, &ui.custom_ext_rules);
            if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
            state.status_toast = Some(("Updated file type rules — rescanning…".into(), now, false));
            let _ = fs_cmd.0.send(WatcherCommand::UpdateCustomRules {
                rules: ui.custom_ext_rules.clone(),
                include_system: state.include_system,
                include_symlinks: state.include_symlinks,
            });
        }

        if !open {
            ui.show_file_rules_modal = false;
        }
    }

    // ⌨ Hotkey Assigning Station Modal
    if ui.show_hotkey_station {
        let mut open = ui.show_hotkey_station;
        egui::Window::new("⌨ Hotkey Assigning Station")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .default_height(520.0)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                w.horizontal(|top| {
                    top.add(
                        egui::TextEdit::singleline(&mut ui.hotkey_filter)
                            .desired_width(260.0)
                            .hint_text("Filter actions or assigned keys…"),
                    );
                    top.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.button("↺ Reset All Defaults").clicked() {
                            hotkeys.recording_action = None;
                            hotkeys.reset_all_to_defaults(true);
                        }
                    });
                });

                w.add_space(6.0);
                // Category filter bar
                w.horizontal_wrapped(|cats| {
                    if cats
                        .selectable_label(ui.hotkey_category.is_none(), "All")
                        .clicked()
                    {
                        ui.hotkey_category = None;
                    }
                    for cat in ALL_HOTKEY_CATEGORIES {
                        if cats
                            .selectable_label(ui.hotkey_category == Some(cat), cat.label())
                            .clicked()
                        {
                            ui.hotkey_category = Some(cat);
                        }
                    }
                });

                if let Some(rec) = hotkeys.recording_action {
                    w.add_space(5.0);
                    egui::Frame::NONE
                        .fill(c32(120, 53, 15, 160))
                        .stroke(egui::Stroke::new(1.0_f32, c32(245, 158, 11, 220)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(w, |banner| {
                            banner.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(format!(
                                        "● Listening for hotkey for '{}' — press any key combo (Ctrl / Alt / Shift + Key), or Esc to cancel",
                                        rec.label()
                                    ))
                                    .strong()
                                    .size(11.5)
                                    .color(c32(254, 243, 199, 255)),
                                );
                            });
                        });
                }

                w.add_space(6.0);
                w.separator();

                let q = ui.hotkey_filter.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(355.0)
                    .show(w, |sc| {
                        for action in ALL_ACTIONS {
                            if let Some(cat) = ui.hotkey_category {
                                if action.category() != cat {
                                    continue;
                                }
                            }
                            let cur_label = hotkeys.label_for(action);
                            if !q.is_empty()
                                && !action.label().to_ascii_lowercase().contains(&q)
                                && !action.category().label().to_ascii_lowercase().contains(&q)
                                && !cur_label.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }

                            let is_recording = hotkeys.recording_action == Some(action);
                            let conflicts = hotkeys.conflicts_for(action);

                            egui::Frame::NONE
                                .fill(if is_recording {
                                    c32(69, 39, 12, 175)
                                } else {
                                    c32(15, 23, 42, 165)
                                })
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(sc, |row| {
                                    row.horizontal(|h| {
                                        // Category badge
                                        h.label(
                                            egui::RichText::new(format!(
                                                "[{}]",
                                                action.category().label()
                                            ))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(100, 116, 139, 255)),
                                        );

                                        // Action title + conflict warning if any
                                        h.vertical(|v| {
                                            v.label(
                                                egui::RichText::new(action.label())
                                                    .size(12.0)
                                                    .color(c32(241, 245, 249, 255)),
                                            );
                                            if !conflicts.is_empty() {
                                                let names = conflicts
                                                    .iter()
                                                    .map(|c| c.label())
                                                    .collect::<Vec<_>>()
                                                    .join(", ");
                                                v.label(
                                                    egui::RichText::new(format!(
                                                        "⚠ Duplicate binding with: {names}"
                                                    ))
                                                    .size(10.0)
                                                    .color(c32(251, 191, 36, 255)),
                                                );
                                            }
                                        });

                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("↺")
                                                    .on_hover_text("Reset this hotkey to default")
                                                    .clicked()
                                                {
                                                    hotkeys.recording_action = None;
                                                    hotkeys.reset_one(action);
                                                }
                                                if r.small_button("Clear")
                                                    .on_hover_text("Unbind this action")
                                                    .clicked()
                                                {
                                                    hotkeys.recording_action = None;
                                                    hotkeys.set(action, None);
                                                }

                                                let key_text = if is_recording {
                                                    "Press key…".to_string()
                                                } else if cur_label.is_empty() {
                                                    "Unbound".to_string()
                                                } else {
                                                    cur_label.clone()
                                                };
                                                let bind_btn = egui::Button::new(
                                                    egui::RichText::new(key_text)
                                                        .monospace()
                                                        .strong()
                                                        .size(11.5)
                                                        .color(if is_recording {
                                                            c32(254, 243, 199, 255)
                                                        } else if cur_label.is_empty() {
                                                            c32(100, 116, 139, 255)
                                                        } else {
                                                            c32(56, 189, 248, 255)
                                                        }),
                                                )
                                                .min_size(egui::vec2(118.0, 22.0))
                                                .fill(if is_recording {
                                                    c32(245, 158, 11, 90)
                                                } else {
                                                    c32(15, 23, 42, 235)
                                                })
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    if is_recording {
                                                        c32(245, 158, 11, 230)
                                                    } else if !conflicts.is_empty() {
                                                        c32(245, 158, 11, 180)
                                                    } else {
                                                        c32(56, 189, 248, 110)
                                                    },
                                                ));
                                                if r.add(bind_btn)
                                                    .on_hover_text("Click then press any key combo to assign")
                                                    .clicked()
                                                {
                                                    hotkeys.recording_action = if is_recording {
                                                        None
                                                    } else {
                                                        Some(action)
                                                    };
                                                }
                                            },
                                        );
                                    });
                                });
                            sc.add_space(3.0);
                        }
                    });

                w.separator();
                w.horizontal(|foot| {
                    let info = if hotkeys.last_status.is_empty() {
                        format!("Config: {}", hotkeys.config_path.display())
                    } else {
                        hotkeys.last_status.clone()
                    };
                    foot.label(
                        egui::RichText::new(info)
                            .monospace()
                            .size(10.0)
                            .color(c32(100, 116, 139, 255)),
                    );
                });
            });
        if !open {
            hotkeys.recording_action = None;
            ui.show_hotkey_station = false;
        }
    }

    // Warning confirmation before scanning a root drive (C:\, D:\, etc.)
    if let Some(warn_path) = ui.pending_warn_root.clone() {
        let mut keep_open = true;
        egui::Window::new("⚠ Warning: Scanning a Root Drive")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(c32(22, 16, 12, 246))
                    .stroke(egui::Stroke::new(1.5_f32, c32(245, 158, 11, 210))),
            )
            .show(ctx, |w| {
                w.set_width(450.0);
                w.label(
                    egui::RichText::new(format!(
                        "You selected the root drive: {}",
                        warn_path.display()
                    ))
                    .strong()
                    .size(13.5)
                    .color(c32(253, 224, 71, 255)),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(
                        "Recursively scanning and live-watching an entire drive can traverse hundreds of thousands of system folders and files. This may be very slow and use high CPU, disk, and memory.",
                    )
                    .size(12.0)
                    .color(c32(226, 232, 240, 255)),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(
                        "Tip: For fast, responsive exploration, choose a specific folder (such as Documents or a project directory) instead.",
                    )
                    .size(11.5)
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(12.0);
                w.horizontal(|btns| {
                    let cancel_btn = egui::Button::new(
                        egui::RichText::new("Cancel (Recommended)").strong(),
                    )
                    .fill(c32(11, 20, 32, 235))
                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 180)));
                    if btns.add(cancel_btn).clicked() {
                        ui.pending_warn_root = None;
                        if state.tree.is_none() {
                            ui.show_onboarding = true;
                        }
                    }

                    if btns.button("📂 Pick a Subfolder Instead…").clicked() {
                        ui.pending_warn_root = None;
                        ui.browse_in_progress = true;
                        platform
                            .0
                            .spawn_folder_picker(warn_path.clone(), ui.browse_tx.clone());
                    }

                    let proceed_btn = egui::Button::new(
                        egui::RichText::new("⚠ Scan Drive Anyway")
                            .color(c32(254, 226, 226, 255)),
                    )
                    .fill(c32(127, 29, 29, 175))
                    .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 200)));
                    if btns.add(proceed_btn).clicked() {
                        chosen_root = Some((warn_path.clone(), true));
                        ui.pending_warn_root = None;
                    }
                });
            });
        if !keep_open {
            ui.pending_warn_root = None;
        }
    }

    // Set Parent / Root Folder by Path Modal
    if ui.show_set_root_modal {
        let mut open = ui.show_set_root_modal;
        egui::Window::new("Set Parent / Root Folder")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                w.set_width(440.0);
                w.label(
                    egui::RichText::new(
                        "Enter any folder path on your PC to become the root voxel (watched live):",
                    )
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(6.0);
                let resp = w.add(
                    egui::TextEdit::singleline(&mut ui.set_root_input)
                        .desired_width(420.0)
                        .hint_text("Enter full folder path (e.g. Documents or Projects folder)"),
                );
                let enter_pressed =
                    resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));

                w.add_space(6.0);
                w.horizontal_wrapped(|q| {
                    q.label(
                        egui::RichText::new("Quick:")
                            .size(11.0)
                            .color(c32(100, 116, 139, 255)),
                    );
                    for (lbl, preset_path) in platform.0.quick_root_presets() {
                        if q.small_button(lbl).clicked() {
                            ui.set_root_input = preset_path.to_string_lossy().to_string();
                        }
                    }
                    if let Some(ref tree) = state.tree {
                        let active = tree.node(state.active_id.min(tree.nodes.len() - 1));
                        if q.small_button("Current Voxel").clicked() {
                            ui.set_root_input = active.full_path.to_string_lossy().to_string();
                        }
                    }
                    if q.small_button("📂 Browse…").clicked() {
                        ui.browse_in_progress = true;
                        platform
                            .0
                            .spawn_folder_picker(current_root_path.to_path_buf(), ui.browse_tx.clone());
                        ui.show_set_root_modal = false;
                    }
                });

                w.add_space(10.0);
                w.horizontal(|btns| {
                    if btns.button("Set Root Folder").clicked() || enter_pressed {
                        let trimmed = ui.set_root_input.trim().trim_matches('"');
                        let pb = PathBuf::from(trimmed);
                        if pb.exists() && pb.is_dir() {
                            chosen_root = Some((pb, false));
                            ui.show_set_root_modal = false;
                        } else {
                            state.status_toast = Some((
                                format!("Folder does not exist: {trimmed}"),
                                now,
                                true,
                            ));
                        }
                    }
                    if btns.button("Cancel").clicked() {
                        ui.show_set_root_modal = false;
                    }
                });
            });
        if !open {
            ui.show_set_root_modal = false;
        }
    }

    // Help -> Controls & Shortcuts Modal
    if ui.show_help_controls {
        let mut open = ui.show_help_controls;
        let mut close_help = false;
        egui::Window::new("VEXPL · Controls, Shortcuts & Features (F1)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, [-14.0, 82.0])
            .show(ctx, |w| {
                w.set_width(470.0);
                egui::ScrollArea::vertical()
                    .id_salt("help_controls_scroll")
                    .max_height(520.0)
                    .show(w, |sc| {
                        let sections: [(&str, [u8; 3], &[(&str, &str)]); 3] = [
                            (
                                "■ 3D VOXEL, PIPES & RIGHT WIDGETS",
                                [0x38, 0xbd, 0xf8],
                                &[
                                    ("Click any 90° Pipe / Neighbor", "Ride camera along pipe to that folder"),
                                    ("Click Active Voxel / F", "Spin voxel 180° (Front ↔ Back Specs)"),
                                    ("1 / 2 / 3 / 4 / 5 / 6", "Snap to Front / Back / Top / Bottom / Left / Right"),
                                    ("Drag Active Voxel Face", "Turn cube in place to any of the 6 sides"),
                                    ("Hold Middle Mouse + Drag", "1:1 XY pan + opens interactive Pan Minimap"),
                                    ("Mouse Wheel / 0", "Zoom straight in/out · Reset pan & zoom"),
                                    ("← / → / ↑ / ↓ / Home", "Siblings (A–Z) · Child ↑ · Parent ↓ · Root"),
                                    ("Alt+← / Alt+→", "Navigate back / forward in folder history"),
                                    ("Drag ⋮⋮ or ↑ / ↓ on Right Cards", "Rearrange Right Panel widgets (Guide default top)"),
                                    ("Ctrl+Shift+B / M / L", "Toggle Right Panel · Pin Minimap · Toggle Guide"),
                                ],
                            ),
                            (
                                "⚡ LIVE AI COCKPIT, GLOWING FACES & WATCHDOG",
                                [0x7f, 0xe3, 0xb5],
                                &[
                                    ("Alt+F · Follow AI Camera", "Ride pipes hop-by-hop to live AI & OS file edits"),
                                    ("Alt+T · Auto-Turn Voxel Face", "Spin voxel to Right (Edit/Read), Left (Create), Back (Delete)"),
                                    ("Glowing Side Panels & File Row", "Active side panel lights up + exact touched file highlights on the 3D cube"),
                                    ("Alt+L · Live Telemetry Console", "Open/hide VEXPL-owned activity log & live counters"),
                                    ("Ctrl+Shift+W · Watchdog Manager", "Root-up rules: sensitive files, perms, collisions, hotspots & protected folders"),
                                    ("Out-of-Root AI Radar Pill", "1-click jump when a connected AI edits outside your open root"),
                                ],
                            ),
                            (
                                "⚙ WORKSPACE TOOLS, MCP, VAULT & HOTKEYS",
                                [0xfb, 0xbf, 0x24],
                                &[
                                    ("Ctrl+Shift+A · AI & MCP Hub", "Self-service Agent Bridge (127.0.0.1:47821) + IDE/harness launchers"),
                                    ("Ctrl+Shift+D · Markdown Studio", "AI Markdown scanner (AGENTS/CLAUDE/SKILL/docs) + Split Editor"),
                                    ("Ctrl+Alt+V · Secrets Vault", "Encrypted Git/.env/AI vault (DPAPI / OpenSSL) + .gitignore leak guard"),
                                    ("Ctrl+Shift+V · Virtual Folders", "Windows mcpmount+WinFsp / Linux mcpfs FUSE & virtio-fs mounts"),
                                    ("Ctrl+Alt+S · Cache Manager", "Opt-in snapshot cache (OFF by default) + Cache On Exit policy"),
                                    ("Ctrl+F / I / F5", "Search files & folders · Toggle Ops Panel · Rescan disk"),
                                    ("Ctrl+K · Hotkey Station", "Rebind all 62 VEXPL keyboard shortcuts"),
                                ],
                            ),
                        ];

                        for (title, rgb, rows) in sections {
                            sc.label(
                                egui::RichText::new(title)
                                    .monospace()
                                    .strong()
                                    .size(10.5)
                                    .color(rgb32(rgb)),
                            );
                            sc.add_space(3.0);
                            egui::Grid::new(title)
                                .num_columns(2)
                                .spacing([12.0, 4.5])
                                .show(sc, |g| {
                                    for &(k, v) in rows {
                                        g.label(
                                            egui::RichText::new(k)
                                                .monospace()
                                                .strong()
                                                .size(10.5)
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        g.label(
                                            egui::RichText::new(v)
                                                .size(10.8)
                                                .color(c32(226, 232, 240, 255)),
                                        );
                                        g.end_row();
                                    }
                                });
                            sc.add_space(8.0);
                        }
                    });
                w.separator();
                w.horizontal(|h| {
                    if h.button("⌨ Open Hotkey Station (Ctrl+K)").clicked() {
                        ui.show_hotkey_station = true;
                        close_help = true;
                    }
                    h.label(
                        egui::RichText::new("62 rebindable actions · Saved in hotkeys.conf")
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });
            });
        ui.show_help_controls = open && !close_help;
    }

    // Help -> About Modal
    if ui.show_about_modal {
        let mut open = ui.show_about_modal;
        egui::Window::new("About VEXPL")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                w.set_width(410.0);
                if let Some(ref logo_tex) = ui.vexpl_logo_tex {
                    let sz = logo_tex.size_vec2();
                    let h = 34.0_f32;
                    let w_img = (sz.x / sz.y.max(1.0)) * h;
                    w.add(
                        egui::Image::new((logo_tex.id(), egui::vec2(w_img, h)))
                            .maintain_aspect_ratio(true),
                    );
                    w.add_space(6.0);
                }
                w.label(
                    egui::RichText::new("VOXEL-BASED FILE EXPLORER · v0.3.0-ALPHA")
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(c32(127, 227, 181, 255)),
                );
                w.add_space(4.0);
                w.label("6-sided 3D voxel file explorer & live AI/Agent visual cockpit: multi-hop 90° pipe rides, glowing face & active-file highlights, Root-Up Watchdog, Live Telemetry Console, Self-Service Agent Bridge, native MCP mounts (mcpmount/WinFsp & mcpfs FUSE/virtio-fs), AI Markdown Studio, Encrypted Secrets Vault, and opt-in Cache Manager.");
                w.add_space(8.0);
                w.label(
                    egui::RichText::new(format!(
                        "Platform: {}\nRoot: {}\nRegistered AI Agents: {}\nWatchdog: {} ({} alerts)\nLive Hot Updates: {}\nEngine: Rust + Bevy 0.15 + egui + notify",
                        platform.0.os_name(),
                        current_root_path.display(),
                        ui.registered_agents.len(),
                        if state.watchdog.config.enabled { "ACTIVE" } else { "PAUSED" },
                        state.watchdog.alerts.len(),
                        state.hot_update_count
                    ))
                    .monospace()
                    .size(10.5)
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(8.0);
                w.separator();
                w.add_space(4.0);
                if let Some(ref rf) = ui.rustyfiles_exe {
                    w.label(
                        egui::RichText::new(format!(
                            "⚡ RustyFiles Integration Active ({})",
                            rf.display()
                        ))
                        .monospace()
                        .size(10.5)
                        .color(c32(52, 211, 153, 255)),
                    );
                } else {
                    w.horizontal_wrapped(|r| {
                        r.label(
                            egui::RichText::new(
                                "Optional companion (not required): pairs seamlessly with",
                            )
                            .size(11.0)
                            .color(c32(148, 163, 184, 255)),
                        );
                        r.hyperlink_to(
                            "RustyFiles",
                            "https://github.com/gelenmedya/rustyfiles",
                        );
                        r.label(
                            egui::RichText::new(
                                "for zero-freeze tabs, dual panes, and browsing archives as folders.",
                            )
                            .size(11.0)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });
                }
            });
        ui.show_about_modal = open;
    }

    chosen_root
}

fn render_pan_minimap(
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    active_name: &str,
    root_id: NodeId,
) {
    let screen = ctx.screen_rect();
    let map_w = 276.0_f32;
    let map_h = 192.0_f32;
    let win_w = map_w + 22.0; // includes frame margin
    let win_h = map_h + 102.0;
    let edge_pad = 14.0_f32;
    let snap_threshold = 42.0_f32;

    let min_x_screen = screen.left() + if ui.drawer_open { 408.0 } else { edge_pad };
    let max_x_screen = (screen.right() - edge_pad - win_w).max(min_x_screen);
    let min_y_screen = screen.top() + 82.0;
    let max_y_screen = (screen.bottom() - win_h - 14.0).max(min_y_screen);

    // Default spot: inline with the Right-side widgets column in the bottom-right corner
    let mut pos = ui
        .minimap_pos
        .unwrap_or_else(|| egui::pos2(max_x_screen, max_y_screen));

    if !ui.minimap_dragging {
        match ui.minimap_dock {
            MinimapDock::Left => pos.x = min_x_screen,
            MinimapDock::Right => pos.x = max_x_screen,
            MinimapDock::Floating => {}
        }
    }
    pos.x = pos.x.clamp(min_x_screen, max_x_screen);
    pos.y = pos.y.clamp(min_y_screen, max_y_screen);

    // Show magnetic snap edge guide rail while dragging near Left or Right edge
    if ui.minimap_dragging {
        let fg = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("minimap_snap_guide"),
        ));
        let near_left = (pos.x - min_x_screen).abs() <= snap_threshold;
        let near_right = (max_x_screen - pos.x).abs() <= snap_threshold;
        if near_left {
            let guide = egui::Rect::from_min_max(
                egui::pos2(min_x_screen - 8.0, min_y_screen),
                egui::pos2(min_x_screen - 3.0, screen.bottom() - 18.0),
            );
            fg.rect_filled(guide, egui::CornerRadius::ZERO, c32(56, 189, 248, 220));
        } else if near_right {
            let rx = max_x_screen + win_w + 4.0;
            let guide = egui::Rect::from_min_max(
                egui::pos2(rx, min_y_screen),
                egui::pos2(rx + 5.0, screen.bottom() - 18.0),
            );
            fg.rect_filled(guide, egui::CornerRadius::ZERO, c32(56, 189, 248, 220));
        }
    }

    let area_resp = egui::Area::new(egui::Id::new("pan_minimap_window"))
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .show(ctx, |area| {
            egui::Frame::window(area.style())
                .fill(c32(9, 14, 28, 238))
                .stroke(egui::Stroke::new(
                    1.2_f32,
                    if ui.minimap_dragging || state.is_panning {
                        c32(56, 189, 248, 230)
                    } else {
                        c32(148, 163, 184, 90)
                    },
                ))
                .inner_margin(egui::Margin::same(10))
                .show(area, |box_ui| {
                    box_ui.set_width(map_w);

                    // Draggable header bar (drag to move minimap anywhere; snaps to left/right edges!)
                    let (hdr_rect, hdr_resp) = box_ui.allocate_exact_size(
                        egui::vec2(map_w, 22.0),
                        egui::Sense::drag(),
                    );
                    if hdr_resp.hovered() || hdr_resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if hdr_resp.dragged() {
                        ui.minimap_dragging = true;
                        let d = hdr_resp.drag_delta();
                        pos.x = (pos.x + d.x).clamp(min_x_screen, max_x_screen);
                        pos.y = (pos.y + d.y).clamp(min_y_screen, max_y_screen);
                        ui.minimap_dock = MinimapDock::Floating;
                    } else if hdr_resp.drag_stopped() {
                        ui.minimap_dragging = false;
                        // Magnetic edge snapping when released near Left or Right edge
                        if (pos.x - min_x_screen).abs() <= snap_threshold {
                            pos.x = min_x_screen;
                            ui.minimap_dock = MinimapDock::Left;
                        } else if (max_x_screen - pos.x).abs() <= snap_threshold {
                            pos.x = max_x_screen;
                            ui.minimap_dock = MinimapDock::Right;
                        } else {
                            ui.minimap_dock = MinimapDock::Floating;
                        }
                    }

                    // Render header controls cleanly inside hdr_rect
                    let mut hdr_ui = box_ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(hdr_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    hdr_ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);

                    let dock_tag = match ui.minimap_dock {
                        MinimapDock::Left => "L",
                        MinimapDock::Right => "R",
                        MinimapDock::Floating => "•",
                    };
                    let status_dot = if state.is_panning {
                        egui::RichText::new("⋮⋮ ● PANNING").color(c32(56, 189, 248, 255))
                    } else {
                        egui::RichText::new(format!("⋮⋮ MAP [{dock_tag}]"))
                            .color(c32(203, 213, 225, 255))
                    };
                    hdr_ui
                        .label(status_dot.monospace().strong().size(10.5))
                        .on_hover_text("Drag header to move minimap (snaps to left/right edges)");

                    hdr_ui.label(
                        egui::RichText::new(format!(
                            "X {:+.1} Y {:+.1}",
                            state.camera_pan.x, state.camera_pan.y
                        ))
                        .monospace()
                        .size(10.0)
                        .color(c32(148, 163, 184, 255)),
                    );

                    hdr_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        let pin_btn = egui::Button::new(
                            egui::RichText::new(if ui.minimap_pinned { "📌" } else { "📍" })
                                .size(11.0),
                        )
                        .fill(if ui.minimap_pinned {
                            c32(56, 189, 248, 65)
                        } else {
                            c32(30, 41, 59, 160)
                        });
                        if r.add(pin_btn)
                            .on_hover_text("Pin/unpin Pan Minimap (M)")
                            .clicked()
                        {
                            ui.minimap_pinned = !ui.minimap_pinned;
                        }
                        let away_from_default = ui.minimap_dock != MinimapDock::Right
                            || (pos.y - max_y_screen).abs() > 8.0;
                        if away_from_default
                            && r.small_button("↩")
                                .on_hover_text("Return minimap to default bottom-right inline corner")
                                .clicked()
                        {
                            ui.minimap_dock = MinimapDock::Right;
                            pos = egui::pos2(max_x_screen, max_y_screen);
                        }
                    });

                    box_ui.add_space(4.0);
                    render_minimap_canvas_and_footer(
                        box_ui,
                        state,
                        active_name,
                        root_id,
                        map_w,
                        map_h,
                    );
                });
        });

    let _ = area_resp;
    ui.minimap_pos = Some(pos);
}

fn render_minimap_canvas_and_footer(
    box_ui: &mut egui::Ui,
    state: &mut VoxelWorldState,
    active_name: &str,
    root_id: NodeId,
    map_w: f32,
    map_h: f32,
) {
                    // Compute world bounding box covering all visible voxels + current camera frustum
                    let fov_rad = 42.0_f32.to_radians();
                    let view_h = 2.0 * state.camera_z * (fov_rad * 0.5).tan();
                    let view_w = view_h * state.viewport_aspect;

                    let mut min_x = -8.0_f32;
                    let mut max_x = 8.0_f32;
                    let mut min_y = -6.0_f32;
                    let mut max_y = 6.0_f32;

                    for n in &state.minimap_nodes {
                        let hs = n.size * 0.5 + 1.5;
                        min_x = min_x.min(n.pos.x - hs);
                        max_x = max_x.max(n.pos.x + hs);
                        min_y = min_y.min(n.pos.y - hs);
                        max_y = max_y.max(n.pos.y + hs);
                    }
                    min_x = min_x.min(state.camera_pan.x - view_w * 0.55);
                    max_x = max_x.max(state.camera_pan.x + view_w * 0.55);
                    min_y = min_y.min(state.camera_pan.y - view_h * 0.55);
                    max_y = max_y.max(state.camera_pan.y + view_h * 0.55);

                    let span_x = (max_x - min_x).max(6.0);
                    let span_y = (max_y - min_y).max(6.0);
                    let center_x = (min_x + max_x) * 0.5;
                    let center_y = (min_y + max_y) * 0.5;

                    let (rect, resp) = box_ui.allocate_exact_size(
                        egui::vec2(map_w, map_h),
                        egui::Sense::click_and_drag(),
                    );
                    let painter = box_ui.painter_at(rect);

                    // Dark tactical map canvas background
                    painter.rect_filled(
                        rect,
                        egui::CornerRadius::ZERO,
                        c32(6, 10, 20, 255),
                    );
                    painter.rect_stroke(
                        rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0_f32, c32(51, 65, 85, 160)),
                        egui::StrokeKind::Inside,
                    );

                    // Uniform scale so aspect ratio is preserved cleanly
                    let pad = 12.0_f32;
                    let scale = ((rect.width() - pad * 2.0) / span_x)
                        .min((rect.height() - pad * 2.0) / span_y);

                    let world_to_map = |wx: f32, wy: f32| -> egui::Pos2 {
                        egui::pos2(
                            rect.center().x + (wx - center_x) * scale,
                            rect.center().y - (wy - center_y) * scale,
                        )
                    };
                    let map_to_world = |p: egui::Pos2| -> Vec2 {
                        Vec2::new(
                            center_x + (p.x - rect.center().x) / scale,
                            center_y - (p.y - rect.center().y) / scale,
                        )
                    };

                    // Subtle grid crosshairs through origin (focused voxel)
                    let origin_pt = world_to_map(0.0, 0.0);
                    painter.line_segment(
                        [
                            egui::pos2(rect.left() + 4.0, origin_pt.y),
                            egui::pos2(rect.right() - 4.0, origin_pt.y),
                        ],
                        egui::Stroke::new(1.0_f32, c32(30, 41, 59, 150)),
                    );
                    painter.line_segment(
                        [
                            egui::pos2(origin_pt.x, rect.top() + 4.0),
                            egui::pos2(origin_pt.x, rect.bottom() - 4.0),
                        ],
                        egui::Stroke::new(1.0_f32, c32(30, 41, 59, 150)),
                    );

                    // 1. Draw all 90° orthogonal pipes
                    for pipe in &state.minimap_pipes {
                        let p0 = world_to_map(pipe.start.x, pipe.start.y);
                        let p1 = world_to_map(pipe.end.x, pipe.end.y);
                        painter.line_segment(
                            [p0, p1],
                            egui::Stroke::new(
                                2.0_f32,
                                c32(pipe.rgb[0], pipe.rgb[1], pipe.rgb[2], 195),
                            ),
                        );
                    }

                    // 2. Draw all voxel nodes as info-rich mini voxel cubes (Name + Size + File Count)
                    let hover_pos = resp.hover_pos();
                    let mut hovered_node_label: Option<String> = None;
                    let mut double_clicked_node: Option<NodeId> = None;

                    // Compute nearest horizontal/vertical center spacing so cubes expand to a readable
                    // mini-card size without overlapping neighboring cubes!
                    let mut min_dx_px = 76.0_f32;
                    let mut min_dy_px = 52.0_f32;
                    for (i, a) in state.minimap_nodes.iter().enumerate() {
                        let pa = world_to_map(a.pos.x, a.pos.y);
                        for b in state.minimap_nodes.iter().skip(i + 1) {
                            let pb = world_to_map(b.pos.x, b.pos.y);
                            let dx = (pa.x - pb.x).abs();
                            let dy = (pa.y - pb.y).abs();
                            if dy < 16.0 && dx > 1.0 {
                                min_dx_px = min_dx_px.min(dx);
                            }
                            if dx < 28.0 && dy > 1.0 {
                                min_dy_px = min_dy_px.min(dy);
                            }
                        }
                    }
                    let max_tile_w = (min_dx_px - 4.0).clamp(14.0, 68.0);
                    let max_tile_h = (min_dy_px - 4.0).clamp(14.0, 44.0);

                    for n in &state.minimap_nodes {
                        let c = world_to_map(n.pos.x, n.pos.y);
                        let raw_side = (n.size * scale).max(12.0);
                        let target_w = if n.is_active { 62.0 } else { 54.0 };
                        let target_h = if n.is_active { 38.0 } else { 34.0 };
                        let tile_w = raw_side.max(target_w).min(max_tile_w);
                        let tile_h = raw_side.max(target_h).min(max_tile_h);
                        let nrect = egui::Rect::from_center_size(c, egui::vec2(tile_w, tile_h));

                        let is_hovered = hover_pos
                            .map(|hp| nrect.expand(3.0).contains(hp))
                            .unwrap_or(false);
                        if is_hovered {
                            hovered_node_label = Some(format!(
                                "{} · {}f · {} (2× click focus)",
                                truncate_str(&n.name, 14),
                                format_number(n.total_file_count),
                                format_bytes(n.total_bytes),
                            ));
                            if resp.double_clicked() && !n.is_active {
                                double_clicked_node = Some(n.node_id);
                            }
                        }

                        // Dark voxel cube interior + colored top accent strip + glowing border
                        let bg = if n.is_active {
                            c32(12, 42, 68, 245)
                        } else if is_hovered {
                            c32(22, 34, 58, 245)
                        } else {
                            c32(11, 18, 34, 240)
                        };
                        let accent_col = if n.is_active {
                            c32(56, 189, 248, 255)
                        } else {
                            c32(n.rgb[0], n.rgb[1], n.rgb[2], 235)
                        };
                        painter.rect_filled(nrect, egui::CornerRadius::ZERO, bg);
                        if tile_h >= 18.0 {
                            let cap = egui::Rect::from_min_max(
                                nrect.left_top(),
                                egui::pos2(nrect.right(), nrect.top() + 2.5),
                            );
                            painter.rect_filled(cap, egui::CornerRadius::ZERO, accent_col);
                        }
                        painter.rect_stroke(
                            nrect,
                            egui::CornerRadius::ZERO,
                            egui::Stroke::new(
                                if n.is_active || is_hovered { 1.5_f32 } else { 1.0_f32 },
                                if is_hovered {
                                    c32(248, 250, 252, 250)
                                } else {
                                    accent_col
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if n.is_active {
                            painter.rect_stroke(
                                nrect.expand(2.0),
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.2_f32, c32(248, 250, 252, 225)),
                                egui::StrokeKind::Outside,
                            );
                        }
                        // Live Activity Heat Radar + Multi-Agent Callsign Badges on Pan Minimap!
                        if let Some(&(heat, hrgb)) = state.node_heat.get(&n.node_id) {
                            let expand_px = 2.0 + (1.0 - heat) * 6.0;
                            let alpha = (heat * 240.0).clamp(30.0, 240.0) as u8;
                            painter.rect_stroke(
                                nrect.expand(expand_px),
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.6_f32, c32(hrgb[0], hrgb[1], hrgb[2], alpha)),
                                egui::StrokeKind::Outside,
                            );
                        }
                        let mut badge_x = nrect.right() - 2.0;
                        for (nid, callsign, argb, _rem) in state.active_agent_nodes.values() {
                            if *nid == n.node_id {
                                let brect = egui::Rect::from_min_max(
                                    egui::pos2(badge_x - 16.0, nrect.top() - 7.0),
                                    egui::pos2(badge_x, nrect.top() + 3.0),
                                );
                                painter.rect_filled(
                                    brect,
                                    egui::CornerRadius::ZERO,
                                    c32(argb[0], argb[1], argb[2], 240),
                                );
                                painter.text(
                                    brect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    callsign,
                                    egui::FontId::monospace(7.5),
                                    c32(8, 12, 20, 255),
                                );
                                badge_x -= 18.0;
                            }
                        }

                        // Render Name (with [ZIP] for compressed folders), Size, and File Count directly inside the voxel cube!
                        let clip_painter = painter.with_clip_rect(nrect.shrink(1.5));
                        let max_chars = ((tile_w - 4.0) / 4.8).floor().max(3.0) as usize;
                        let disp_cube_name = if n.is_archive {
                            format!("[ZIP]{}", n.name)
                        } else {
                            n.name.clone()
                        };
                        if tile_h >= 30.0 && tile_w >= 34.0 {
                            let name_txt = truncate_str(&disp_cube_name, max_chars);
                            let size_txt = format_bytes(n.total_bytes);
                            let files_txt = format!("{} files", format_number(n.total_file_count));
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.top() + 4.0),
                                egui::Align2::CENTER_TOP,
                                name_txt,
                                egui::FontId::proportional(8.5),
                                c32(248, 250, 252, 255),
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.center().y + 1.0),
                                egui::Align2::CENTER_CENTER,
                                size_txt,
                                egui::FontId::monospace(7.5),
                                accent_col,
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.bottom() - 2.0),
                                egui::Align2::CENTER_BOTTOM,
                                truncate_str(&files_txt, max_chars + 2),
                                egui::FontId::monospace(7.0),
                                c32(148, 163, 184, 255),
                            );
                        } else if tile_h >= 20.0 && tile_w >= 26.0 {
                            let name_txt = truncate_str(&disp_cube_name, max_chars);
                            let meta_txt = format!(
                                "{}·{}f",
                                format_bytes(n.total_bytes).replace(' ', ""),
                                format_number(n.total_file_count)
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.top() + 3.0),
                                egui::Align2::CENTER_TOP,
                                name_txt,
                                egui::FontId::proportional(7.5),
                                c32(248, 250, 252, 255),
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.bottom() - 2.0),
                                egui::Align2::CENTER_BOTTOM,
                                truncate_str(&meta_txt, max_chars + 2),
                                egui::FontId::monospace(6.8),
                                accent_col,
                            );
                        }
                    }

                    // 3. Draw live Camera Viewport Rectangle + center reticle
                    let cam_center = world_to_map(state.camera_pan.x, state.camera_pan.y);
                    let cam_rect = egui::Rect::from_center_size(
                        cam_center,
                        egui::vec2((view_w * scale).max(10.0), (view_h * scale).max(8.0)),
                    );
                    painter.rect_filled(
                        cam_rect,
                        egui::CornerRadius::ZERO,
                        c32(56, 189, 248, 28),
                    );
                    painter.rect_stroke(
                        cam_rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.6_f32, c32(56, 189, 248, 235)),
                        egui::StrokeKind::Inside,
                    );
                    painter.circle_filled(cam_center, 2.6, c32(248, 250, 252, 240));

                    // Click or drag anywhere inside the minimap to bring camera to that map region!
                    if let Some(nid) = double_clicked_node {
                        state.navigate_to(nid);
                    } else if resp.clicked() || resp.dragged() {
                        if let Some(p) = resp.interact_pointer_pos() {
                            let target_xy = map_to_world(p);
                            state.target_camera_pan.x = target_xy.x.clamp(-80.0, 80.0);
                            state.target_camera_pan.y = target_xy.y.clamp(-50.0, 50.0);
                            if resp.dragged() {
                                state.camera_pan = state.target_camera_pan;
                            }
                        }
                    }

                    box_ui.add_space(5.0);

                    // Hover readout / hint line
                    let hint_line = if let Some(detail) = hovered_node_label {
                        detail
                    } else {
                        "Click/drag map to move · Drag header to dock L/R".to_string()
                    };
                    box_ui.label(
                        egui::RichText::new(truncate_str(&hint_line, 44))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );

                    box_ui.add_space(5.0);

                    // Footer Controls: Snap to Focused Voxel + Snap to Root + Reset Zoom
                    box_ui.horizontal_wrapped(|foot| {
                        foot.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);

                        let snap_btn = egui::Button::new(
                            egui::RichText::new(format!(
                                "⌖ {}",
                                truncate_str(active_name, 11)
                            ))
                            .strong()
                            .size(11.0)
                            .color(c32(248, 250, 252, 255)),
                        )
                        .fill(c32(12, 22, 34, 225))
                        .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 210)));

                        if foot
                            .add(snap_btn)
                            .on_hover_text("Snap camera back onto the focused voxel node (0)")
                            .clicked()
                        {
                            state.target_camera_pan = Vec2::ZERO;
                        }

                        let at_root = state.active_id == root_id;
                        let root_btn = egui::Button::new(
                            egui::RichText::new("🏠 Root")
                                .strong()
                                .size(11.0)
                                .color(c32(243, 232, 255, 255)),
                        )
                        .fill(c32(12, 22, 34, 225))
                        .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 195)));

                        if foot
                            .add(root_btn)
                            .on_hover_text("Jump to the Root voxel node and snap camera to center (Home)")
                            .clicked()
                        {
                            if at_root {
                                state.target_camera_pan = Vec2::ZERO;
                            } else {
                                state.set_active_immediate(root_id);
                            }
                        }

                        foot.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                            if r.button("1:1")
                                .on_hover_text("Reset both pan and zoom to default (0)")
                                .clicked()
                            {
                                state.target_camera_pan = Vec2::ZERO;
                                state.target_camera_z = DEFAULT_CAMERA_Z;
                            }
                        });
                    });
}

/// Fast pure-Rust line diff for Live Agent Editor (returns added_count, removed_count, and hunk lines with context).
fn compute_live_diff(old: &str, new: &str) -> (usize, usize, Vec<LiveDiffLine>) {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut suffix = 0usize;
    while suffix + prefix < old_lines.len()
        && suffix + prefix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let old_mid_end = old_lines.len().saturating_sub(suffix);
    let new_mid_end = new_lines.len().saturating_sub(suffix);

    let mut out = Vec::new();
    let mut added = 0usize;
    let mut removed = 0usize;

    let ctx_before = prefix.saturating_sub(3);
    for idx in ctx_before..prefix {
        out.push(LiveDiffLine::Context(idx + 1, old_lines[idx].to_string()));
    }

    let mut i = prefix;
    let mut j = prefix;
    while i < old_mid_end || j < new_mid_end {
        if i < old_mid_end && j < new_mid_end && old_lines[i] == new_lines[j] {
            out.push(LiveDiffLine::Context(j + 1, new_lines[j].to_string()));
            i += 1;
            j += 1;
            continue;
        }
        // Look ahead up to 16 lines to resync cleanly on insertions/deletions
        let mut resync_new = None;
        if i < old_mid_end {
            for k in (j + 1)..(j + 17).min(new_mid_end) {
                if old_lines[i] == new_lines[k] {
                    resync_new = Some(k);
                    break;
                }
            }
        }
        let mut resync_old = None;
        if j < new_mid_end {
            for k in (i + 1)..(i + 17).min(old_mid_end) {
                if old_lines[k] == new_lines[j] {
                    resync_old = Some(k);
                    break;
                }
            }
        }

        match (resync_new, resync_old) {
            (Some(kn), Some(ko)) if (kn - j) <= (ko - i) => {
                while j < kn {
                    out.push(LiveDiffLine::Added(j + 1, new_lines[j].to_string()));
                    added += 1;
                    j += 1;
                }
            }
            (Some(kn), None) => {
                while j < kn {
                    out.push(LiveDiffLine::Added(j + 1, new_lines[j].to_string()));
                    added += 1;
                    j += 1;
                }
            }
            (_, Some(ko)) => {
                while i < ko {
                    out.push(LiveDiffLine::Removed(i + 1, old_lines[i].to_string()));
                    removed += 1;
                    i += 1;
                }
            }
            (None, None) => {
                if i < old_mid_end {
                    out.push(LiveDiffLine::Removed(i + 1, old_lines[i].to_string()));
                    removed += 1;
                    i += 1;
                }
                if j < new_mid_end {
                    out.push(LiveDiffLine::Added(j + 1, new_lines[j].to_string()));
                    added += 1;
                    j += 1;
                }
            }
        }
        if out.len() > 600 {
            break;
        }
    }

    let ctx_after_end = (new_mid_end + 3).min(new_lines.len());
    for idx in new_mid_end..ctx_after_end {
        out.push(LiveDiffLine::Context(idx + 1, new_lines[idx].to_string()));
    }

    (added, removed, out)
}

fn render_live_diff_lines(ui: &mut egui::Ui, lines: &[LiveDiffLine]) {
    if lines.is_empty() {
        ui.label(
            egui::RichText::new(
                "No live diff yet — waiting for the next save/edit on this file by an agent.",
            )
            .monospace()
            .size(10.5)
            .color(c32(148, 163, 184, 255)),
        );
        return;
    }
    ui.spacing_mut().item_spacing.y = 1.5;
    for line in lines {
        match line {
            LiveDiffLine::Added(ln, text) => {
                egui::Frame::NONE
                    .fill(c32(16, 72, 52, 165))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .show(ui, |r| {
                        r.label(
                            egui::RichText::new(format!("{ln:>4} + {text}"))
                                .monospace()
                                .size(11.0)
                                .color(c32(167, 243, 208, 255)),
                        );
                    });
            }
            LiveDiffLine::Removed(ln, text) => {
                egui::Frame::NONE
                    .fill(c32(95, 22, 32, 165))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(4, 1))
                    .show(ui, |r| {
                        r.label(
                            egui::RichText::new(format!("{ln:>4} - {text}"))
                                .monospace()
                                .size(11.0)
                                .color(c32(254, 202, 202, 255)),
                        );
                    });
            }
            LiveDiffLine::Context(ln, text) => {
                ui.label(
                    egui::RichText::new(format!("{ln:>4}   {text}"))
                        .monospace()
                        .size(10.8)
                        .color(c32(148, 163, 184, 215)),
                );
            }
        }
    }
}
