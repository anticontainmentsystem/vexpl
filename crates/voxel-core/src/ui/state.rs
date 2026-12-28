use crate::agent_bridge::{load_registered_agents, HookOptions, RegisteredAgent};
use crate::cache::{list_cache_entries, CacheEntryInfo};
use crate::classifier::load_custom_rules;
use crate::hotkeys::HotkeyCategory;
use crate::integrations::{
    pick_free_windows_drive_letter, scan_ai_ecosystem_blocking, AiEcosystemSnapshot,
    AiModelHeaderInfo, GitCommitSummary, GitRepoInfo, MarkdownDocSummary, WorkspaceBlueprint,
};
use crate::platform::{
    FerryPeer, FolderProperties, PlatformAdapter, RustyFilesLiveState, RustyFilesRecentFolder,
    RustyFilesTagStore, VirtualMountEntry,
};
use crate::scanner::{Category, DirectFileEntry, NodeId, ScannedTree, WatcherCommand};
use crate::search::{
    load_saved_searches, SavedSearch, SearchGroup, SearchMode, SearchResults, SearchSort,
};
use crate::settings::{AppSettings, CacheExitPolicy, RightWidgetKind, WorkspaceLayoutSettings};
use crate::terminal_runner::EmbeddedTerminalState;
use crate::vault::{FolderSecretAudit, SecretEntry, SecretGroup};
use crate::watchdog::{scan_machine_watchdogs_blocking, MachineWatchdogSnapshot};
use bevy::prelude::*;
use bevy_egui::egui;
use chrono::Local;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    Files,
    Search,
    Git,
    Terminal,
    Create,
    Specs,
    AiHub,
    Markdown,
    Vault,
    RustyFiles,
}

#[derive(Debug, Clone)]
pub struct WorkspaceTab {
    pub root_path: PathBuf,
    pub label: String,
    pub tree: Option<Arc<ScannedTree>>,
    pub active_id: NodeId,
    pub active_rel_path: String,
}

impl WorkspaceTab {
    pub fn from_root(root_path: PathBuf) -> Self {
        let label = root_path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| root_path.to_string_lossy().to_string());
        Self {
            root_path,
            label,
            tree: None,
            active_id: 0,
            active_rel_path: String::new(),
        }
    }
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
pub struct IdeTab {
    pub path: PathBuf,
    pub content: String,
    pub prev_content: String,
    pub dirty: bool,
    pub live_diff: Vec<LiveDiffLine>,
    pub diff_stats: (usize, usize),
    pub focus_line: Option<usize>,
    pub last_agent_badge: Option<(String, [u8; 3], String, f64)>,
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
    pub request_focus_search_panel: bool,
    pub search_mode: SearchMode,
    pub search_sort: SearchSort,
    pub search_group: SearchGroup,
    pub search_scope_focused: bool,
    pub search_regex: bool,
    pub search_case_sensitive: bool,
    pub search_fuzzy: bool,
    pub search_include_ignored: bool,
    pub search_include_archives: bool,
    pub search_pin_for_agents: bool,
    pub search_in_progress: bool,
    pub search_results: SearchResults,
    pub search_selected_hit: usize,
    pub search_last_executed_key: String,
    pub search_pending_key: String,
    pub search_debounce_at: Option<f64>,
    pub search_history: Vec<String>,
    pub search_history_cursor: Option<usize>,
    pub saved_searches: Vec<SavedSearch>,
    pub search_rx: Option<Mutex<Receiver<SearchResults>>>,
    pub search_cancel_flag: Option<Arc<AtomicBool>>,
    pub bridge_synced_tree_gen: u64,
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
    /// When enabled, highlights live added (+) and modified (~) lines with full-line color washes inside the code editor.
    pub editor_highlight_changes: bool,
    pub show_ide_editor: bool,
    /// 0 = Code editor, 1 = Live Diff view, 2 = Split Diff, 3 = Rich Preview
    pub editor_view_mode: u8,
    pub editing_prev_content: String,
    pub editing_live_diff: Vec<LiveDiffLine>,
    pub editing_diff_stats: (usize, usize),
    /// Human-readable source label for the active diff (e.g. "vs Previous Edit", "vs Git HEAD", "New File").
    pub editing_diff_source: String,
    /// In-session pre-edit baseline text cache (normalized path -> text) so Live Diff works even on first-switch agent edits!
    pub file_baselines: HashMap<String, String>,
    /// 1-based line number of the most recent live agent edit (auto-scrolls both side-panel & IDE editor directly to the change!)
    pub editing_focus_line: Option<usize>,
    pub editing_scroll_to_line: Option<usize>,
    /// (badge e.g. "[AGY] WRITE", rgb, time_str, timestamp)
    pub editing_last_agent_badge: Option<(String, [u8; 3], String, f64)>,
    /// Set when file changed on disk while user had unsaved manual edits (non-destructive reload prompt!)
    pub editing_external_changed: Option<(String, [u8; 3])>,
    /// Strictly files touched by AI agents (MRU up to 10) for Live IDE tabs
    pub agent_touched_files: Vec<AgentTouchedFile>,
    /// Multi-file open tabs inside the Live Agent IDE (preserves unsaved edits, live diffs & focus lines per tab)
    pub ide_tabs: Vec<IdeTab>,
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
    pub left_panel_width: f32,
    pub right_panel_width: f32,
    pub last_persisted_layout: WorkspaceLayoutSettings,
    pub layout_dirty_since: Option<f64>,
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
    pub browse_for_new_tab: bool,
    pub browse_for_tab_idx: Option<usize>,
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
    pub pinned_folders: Vec<PathBuf>,
    pub workspace_tabs: Vec<WorkspaceTab>,
    pub active_workspace_tab: usize,
    pub lan_bridge_enabled: bool,
    pub agent_full_control: bool,
    pub agent_widget_install: bool,
    pub lan_bridge_token: String,
    pub show_lan_token_plain: bool,
    pub show_help_controls: bool,
    pub show_about_modal: bool,
    pub show_hotkey_station: bool,
    pub show_factory_reset_modal: bool,
    pub factory_reset_wipe_vault: bool,
    pub show_startup_recovery_modal: bool,
    pub startup_recovery_reason: String,
    pub boot_sentinel_cleared: bool,

    // In-App GitHub Release Update Center (SHA-256 verified)
    pub show_update_modal: bool,
    pub auto_check_updates: bool,
    pub auto_update_check_done: bool,
    pub update_checking: bool,
    pub update_info: Option<crate::updater::UpdateInfo>,
    pub update_error: Option<String>,
    pub update_downloading: bool,
    pub update_downloaded: Option<(PathBuf, bool, String)>,
    pub update_check_tx: Sender<crate::updater::UpdateCheckResult>,
    pub update_check_rx: Mutex<Receiver<crate::updater::UpdateCheckResult>>,
    pub update_dl_tx: Sender<crate::updater::UpdateDownloadResult>,
    pub update_dl_rx: Mutex<Receiver<crate::updater::UpdateDownloadResult>>,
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
    pub git_commit_msg: String,
    pub git_new_branch_input: String,
    pub git_scope_focused: bool,
    pub git_folder_commits_cache: (PathBuf, Vec<GitCommitSummary>),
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
    // VEXPL-Owned Live Telemetry Terminal & Watchdog Manager UI state
    pub show_telemetry_terminal: bool,
    pub telemetry_filter: u8, // 0=All, 1=Agents, 2=Disk, 3=Writes, 4=Deletes, 5=Perms, 6=Alerts
    pub show_watchdog_manager: bool,
    pub watchdog_tab: u8, // 0 = Machine Watchdogs (Live), 1 = Workspace Rules & Alerts
    pub watchdog_cat_filter: u8, // 0=All, 1=VEXPL, 2=Hooks, 3=Watchers/Mounts, 4=AI Agents, 5=Ports, 6=System
    pub watchdog_expanded_idx: Option<usize>,
    pub watchdog_auto_refresh: bool,
    pub watchdog_last_auto_scan: f64,
    pub machine_watchdogs: Option<MachineWatchdogSnapshot>,
    pub watchdog_scan_in_progress: bool,
    pub watchdog_scan_tx: Sender<MachineWatchdogSnapshot>,
    pub watchdog_scan_rx: Mutex<Receiver<MachineWatchdogSnapshot>>,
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
    pub prefer_rustyfiles_fm: bool,
    pub rf_is_running: bool,
    pub rf_tags: RustyFilesTagStore,
    pub rf_tags_poll: f64,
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
    // Git Remote (Fetch/Pull/Push) & Stash UI state
    pub git_remote_busy: Option<String>,
    pub git_remote_tx: Sender<(String, Result<String, String>)>,
    pub git_remote_rx: Mutex<Receiver<(String, Result<String, String>)>>,
    pub git_stash_msg: String,
    // Built-In Terminal & Project Command Runner state
    pub terminal: EmbeddedTerminalState,
    pub request_focus_terminal: bool,
    // Multi-Select Bulk File Operations state (Files tab)
    pub bulk_file_clipboard: Vec<PathBuf>,
    pub bulk_clipboard_is_move: bool,
    pub confirm_bulk_delete: bool,
    // Rich Inline Previewer state (Image / CSV Table / JSON Tree)
    pub image_preview_cache: Option<super::previews::CachedImagePreview>,
    pub image_preview_error: Option<String>,
    pub image_preview_zoom: f32,
    pub preview_filter: String,
    // Community Custom Widgets, Optional Widget Library & Backdrop Customizer state
    pub widgets: crate::widgets::WidgetRegistry,
    pub show_widget_library: bool,
    pub widget_library_tab: u8, // 0 = Library (Optional), 1 = Installed, 2 = Create & Import
    pub widget_tpl_name: String,
    pub widget_tpl_author: String,
    pub widget_tpl_accent_idx: usize,
    pub widget_import_input: String,
    pub widget_wallpaper_input: String,
    pub widget_picker_tx: Sender<PathBuf>,
    pub widget_picker_rx: Mutex<Receiver<PathBuf>>,
    pub wallpaper_picker_tx: Sender<PathBuf>,
    pub wallpaper_picker_rx: Mutex<Receiver<PathBuf>>,
    pub browse_for_widget_folder: bool,
    pub show_quick_cmd_form: bool,
    pub quick_cmd_label_input: String,
    pub quick_cmd_input: String,
    pub quick_cmd_workspace_only: bool,
}

impl UiState {
    pub fn from_platform(
        platform: &dyn PlatformAdapter,
        show_onboarding: bool,
        saved_recent_roots: Vec<PathBuf>,
        saved_pinned_folders: Vec<PathBuf>,
        saved_workspace_tabs: Vec<PathBuf>,
        lan_bridge_enabled: bool,
        lan_bridge_token: String,
        cache_enabled: bool,
        cache_dir: Option<PathBuf>,
        cache_exit_policy: CacheExitPolicy,
        right_widget_order: Vec<RightWidgetKind>,
        saved_layout: WorkspaceLayoutSettings,
    ) -> Self {
        let (browse_tx, browse_rx) = mpsc::channel();
        let (async_msg_tx, async_msg_rx) = mpsc::channel();
        let (ai_scan_tx, ai_scan_rx) = mpsc::channel();
        let (git_scan_tx, git_scan_rx) = mpsc::channel();
        let (update_check_tx, update_check_rx) = mpsc::channel();
        let (update_dl_tx, update_dl_rx) = mpsc::channel();
        let (watchdog_scan_tx, watchdog_scan_rx) = mpsc::channel();
        let (git_remote_tx, git_remote_rx) = mpsc::channel();
        let (widget_picker_tx, widget_picker_rx) = mpsc::channel();
        let (wallpaper_picker_tx, wallpaper_picker_rx) = mpsc::channel();
        let def_root = platform.default_root();
        let cfg_dir = platform.config_dir();
        let persisted_grants = AppSettings::load(&cfg_dir);
        let widgets = crate::widgets::WidgetRegistry::load_all(&cfg_dir);
        let widget_wallpaper_input = widgets
            .backdrop
            .wallpaper_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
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
            drawer_open: saved_layout.drawer_open,
            drawer_tab: DrawerTab::Files,
            search_query: String::new(),
            request_focus_search: false,
            request_focus_search_panel: false,
            search_mode: SearchMode::All,
            search_sort: SearchSort::Relevance,
            search_group: SearchGroup::Folder,
            search_scope_focused: false,
            search_regex: false,
            search_case_sensitive: false,
            search_fuzzy: true,
            search_include_ignored: false,
            search_include_archives: true,
            search_pin_for_agents: true,
            search_in_progress: false,
            search_results: SearchResults::default(),
            search_selected_hit: 0,
            search_last_executed_key: String::new(),
            search_pending_key: String::new(),
            search_debounce_at: None,
            search_history: Vec::new(),
            search_history_cursor: None,
            saved_searches: load_saved_searches(&cfg_dir),
            search_rx: None,
            search_cancel_flag: None,
            bridge_synced_tree_gen: 0,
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
            editor_follow_agent: saved_layout.editor_follow_agent,
            editor_highlight_changes: saved_layout.editor_highlight_changes,
            show_ide_editor: false,
            editor_view_mode: 0,
            editing_prev_content: String::new(),
            editing_live_diff: Vec::new(),
            editing_diff_stats: (0, 0),
            editing_diff_source: String::new(),
            file_baselines: HashMap::new(),
            editing_focus_line: None,
            editing_scroll_to_line: None,
            editing_last_agent_badge: None,
            editing_external_changed: None,
            agent_touched_files: Vec::new(),
            ide_tabs: Vec::new(),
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
            right_panel_open: saved_layout.right_panel_open,
            live_watch_paused: false,
            show_controls_widget: saved_layout.show_controls_widget,
            show_legend: saved_layout.show_legend,
            show_notifications: saved_layout.show_notifications,
            right_widget_order: if right_widget_order.is_empty() {
                RightWidgetKind::default_order()
            } else {
                right_widget_order
            },
            dragging_right_widget: None,
            left_panel_width: saved_layout.left_panel_width.clamp(280.0, 560.0),
            right_panel_width: saved_layout.right_panel_width.clamp(268.0, 440.0),
            last_persisted_layout: saved_layout.clone(),
            layout_dirty_since: None,
            notifications,
            last_toast_recorded: None,
            last_hot_update_recorded: 0,
            minimap_pinned: saved_layout.minimap_pinned,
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
            browse_for_new_tab: false,
            browse_for_tab_idx: None,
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
            pinned_folders: saved_pinned_folders,
            workspace_tabs: saved_workspace_tabs
                .into_iter()
                .take(8)
                .map(WorkspaceTab::from_root)
                .collect(),
            active_workspace_tab: 0,
            lan_bridge_enabled,
            agent_full_control: persisted_grants.agent_full_control,
            agent_widget_install: persisted_grants.agent_widget_install,
            lan_bridge_token,
            show_lan_token_plain: false,
            show_help_controls: false,
            show_about_modal: false,
            show_hotkey_station: false,
            show_factory_reset_modal: false,
            factory_reset_wipe_vault: false,
            show_startup_recovery_modal: false,
            startup_recovery_reason: String::new(),
            boot_sentinel_cleared: false,
            show_update_modal: false,
            auto_check_updates: saved_layout.auto_check_updates,
            auto_update_check_done: false,
            update_checking: false,
            update_info: None,
            update_error: None,
            update_downloading: false,
            update_downloaded: None,
            update_check_tx,
            update_check_rx: Mutex::new(update_check_rx),
            update_dl_tx,
            update_dl_rx: Mutex::new(update_dl_rx),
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
            git_commit_msg: String::new(),
            git_new_branch_input: String::new(),
            git_scope_focused: false,
            git_folder_commits_cache: (PathBuf::new(), Vec::new()),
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
            show_telemetry_terminal: saved_layout.show_telemetry_terminal,
            telemetry_filter: 0,
            show_watchdog_manager: false,
            watchdog_tab: 0,
            watchdog_cat_filter: 0,
            watchdog_expanded_idx: None,
            watchdog_auto_refresh: false,
            watchdog_last_auto_scan: 0.0,
            machine_watchdogs: None,
            watchdog_scan_in_progress: false,
            watchdog_scan_tx,
            watchdog_scan_rx: Mutex::new(watchdog_scan_rx),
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
            match_rf_accent: saved_layout.match_rf_accent,
            prefer_rustyfiles_fm: saved_layout.prefer_rustyfiles_fm,
            rf_is_running: platform.is_rustyfiles_running(),
            rf_tags: platform.rustyfiles_tags(),
            rf_tags_poll: -10.0,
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
            git_remote_busy: None,
            git_remote_tx,
            git_remote_rx: Mutex::new(git_remote_rx),
            git_stash_msg: String::new(),
            terminal: EmbeddedTerminalState::default(),
            request_focus_terminal: false,
            bulk_file_clipboard: Vec::new(),
            bulk_clipboard_is_move: false,
            confirm_bulk_delete: false,
            image_preview_cache: None,
            image_preview_error: None,
            image_preview_zoom: 0.0,
            preview_filter: String::new(),
            widgets,
            show_widget_library: false,
            widget_library_tab: 0,
            widget_tpl_name: "My Custom Widget".to_string(),
            widget_tpl_author: String::new(),
            widget_tpl_accent_idx: 0,
            widget_import_input: String::new(),
            widget_wallpaper_input,
            widget_picker_tx,
            widget_picker_rx: Mutex::new(widget_picker_rx),
            wallpaper_picker_tx,
            wallpaper_picker_rx: Mutex::new(wallpaper_picker_rx),
            browse_for_widget_folder: false,
            show_quick_cmd_form: false,
            quick_cmd_label_input: String::new(),
            quick_cmd_input: String::new(),
            quick_cmd_workspace_only: true,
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

    pub fn current_layout_settings(&self) -> WorkspaceLayoutSettings {
        WorkspaceLayoutSettings {
            drawer_open: self.drawer_open,
            right_panel_open: self.right_panel_open,
            show_telemetry_terminal: self.show_telemetry_terminal,
            show_legend: self.show_legend,
            show_controls_widget: self.show_controls_widget,
            show_notifications: self.show_notifications,
            minimap_pinned: self.minimap_pinned,
            left_panel_width: self.left_panel_width.round().clamp(280.0, 560.0),
            right_panel_width: self.right_panel_width.round().clamp(268.0, 440.0),
            include_system: self.last_persisted_layout.include_system,
            include_symlinks: self.last_persisted_layout.include_symlinks,
            direct_only: self.last_persisted_layout.direct_only,
            editor_follow_agent: self.editor_follow_agent,
            editor_highlight_changes: self.editor_highlight_changes,
            match_rf_accent: self.match_rf_accent,
            prefer_rustyfiles_fm: self.prefer_rustyfiles_fm,
            auto_check_updates: self.auto_check_updates,
            pan_mouse_button: self.last_persisted_layout.pan_mouse_button,
            pan_hold_key: self.last_persisted_layout.pan_hold_key,
        }
    }

    pub fn trigger_update_check(&mut self) {
        if self.update_checking {
            return;
        }
        self.update_checking = true;
        self.update_error = None;
        let tx = self.update_check_tx.clone();
        std::thread::spawn(move || {
            let res = crate::updater::check_for_updates_blocking();
            let _ = tx.send(res);
        });
    }

    pub fn trigger_update_download(&mut self, config_dir: PathBuf) {
        if self.update_downloading {
            return;
        }
        let Some(ref info) = self.update_info else {
            return;
        };
        let Some(asset) = info.recommended_asset.clone() else {
            self.update_error = Some("No matching installer asset found for this OS.".to_string());
            return;
        };
        let checksums = info.checksums_asset.clone();
        self.update_downloading = true;
        self.update_error = None;
        self.update_downloaded = None;
        let tx = self.update_dl_tx.clone();
        std::thread::spawn(move || {
            let res = crate::updater::download_and_verify_update_blocking(
                &config_dir,
                &asset,
                checksums.as_ref(),
            );
            let _ = tx.send(res);
        });
    }

    pub fn current_layout_with_world(
        &self,
        state: &crate::scene::VoxelWorldState,
    ) -> WorkspaceLayoutSettings {
        let mut l = self.current_layout_settings();
        l.include_system = state.include_system;
        l.include_symlinks = state.include_symlinks;
        l.direct_only = state.direct_only;
        l.pan_mouse_button = state.pan_mouse_button;
        l.pan_hold_key = state.pan_hold_key;
        l
    }

    pub fn persist_full_state(&self, config_dir: &Path, state: &crate::scene::VoxelWorldState) {
        let mut cfg = AppSettings::load(config_dir);
        if let Some(ref tree) = state.tree {
            if self.onboarding_remember_root {
                cfg.saved_root = Some(tree.root_path.clone());
            }
        }
        cfg.recent_roots = self.recent_roots.clone();
        cfg.pinned_folders = self.pinned_folders.clone();
        cfg.workspace_tabs = self
            .workspace_tabs
            .iter()
            .take(8)
            .map(|t| t.root_path.clone())
            .collect();
        cfg.lan_bridge_enabled = self.lan_bridge_enabled;
        cfg.lan_bridge_token = self.lan_bridge_token.clone();
        cfg.agent_full_control = self.agent_full_control;
        cfg.agent_widget_install = self.agent_widget_install;
        cfg.cache_enabled = self.cache_enabled;
        cfg.cache_dir = self.cache_dir.clone();
        cfg.cache_exit_policy = self.cache_exit_policy;
        cfg.right_widget_order = self.right_widget_order.clone();
        cfg.follow_ai_camera = state.follow_ai_camera;
        cfg.follow_ai_searches = state.follow_ai_searches;
        cfg.auto_turn_face = state.auto_turn_face;
        cfg.layout = self.current_layout_with_world(state);
        let _ = cfg.save(config_dir);
    }

    pub fn persist_settings(&self, config_dir: &Path, current_root: Option<&Path>) {
        let mut cfg = AppSettings::load(config_dir);
        if let Some(root) = current_root {
            if self.onboarding_remember_root {
                cfg.saved_root = Some(root.to_path_buf());
            }
        }
        cfg.recent_roots = self.recent_roots.clone();
        cfg.pinned_folders = self.pinned_folders.clone();
        cfg.workspace_tabs = self
            .workspace_tabs
            .iter()
            .take(8)
            .map(|t| t.root_path.clone())
            .collect();
        cfg.lan_bridge_enabled = self.lan_bridge_enabled;
        cfg.lan_bridge_token = self.lan_bridge_token.clone();
        cfg.agent_full_control = self.agent_full_control;
        cfg.agent_widget_install = self.agent_widget_install;
        cfg.cache_enabled = self.cache_enabled;
        cfg.cache_dir = self.cache_dir.clone();
        cfg.cache_exit_policy = self.cache_exit_policy;
        cfg.right_widget_order = self.right_widget_order.clone();
        cfg.layout = self.current_layout_settings();
        let _ = cfg.save(config_dir);
    }

    pub fn is_folder_pinned(&self, path: &Path) -> bool {
        self.pinned_folders
            .iter()
            .any(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    }

    pub fn toggle_pinned_folder(&mut self, path: &Path) -> bool {
        if let Some(pos) = self
            .pinned_folders
            .iter()
            .position(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            self.pinned_folders.remove(pos);
            false
        } else {
            self.pinned_folders.insert(0, path.to_path_buf());
            self.pinned_folders.truncate(16);
            true
        }
    }

    pub fn ensure_workspace_tab_for_root(&mut self, root_path: &Path) {
        if let Some(idx) = self
            .workspace_tabs
            .iter()
            .position(|t| t.root_path.as_os_str().eq_ignore_ascii_case(root_path.as_os_str()))
        {
            self.active_workspace_tab = idx;
            return;
        }
        if self.workspace_tabs.is_empty() {
            self.workspace_tabs
                .push(WorkspaceTab::from_root(root_path.to_path_buf()));
            self.active_workspace_tab = 0;
        } else if self.active_workspace_tab < self.workspace_tabs.len() {
            let tab = WorkspaceTab::from_root(root_path.to_path_buf());
            self.workspace_tabs[self.active_workspace_tab] = tab;
        } else {
            self.workspace_tabs
                .push(WorkspaceTab::from_root(root_path.to_path_buf()));
            self.active_workspace_tab = self.workspace_tabs.len() - 1;
        }
    }

    pub fn snapshot_active_workspace_tab(&mut self, state: &crate::scene::VoxelWorldState) {
        let Some(ref tree) = state.tree else {
            return;
        };
        if let Some(idx) = self.workspace_tabs.iter().position(|t| {
            t.root_path
                .as_os_str()
                .eq_ignore_ascii_case(tree.root_path.as_os_str())
        }) {
            self.active_workspace_tab = idx;
            let tab = &mut self.workspace_tabs[idx];
            tab.tree = Some(Arc::new(tree.clone()));
            tab.active_id = state.active_id;
            tab.active_rel_path = state.active_rel_path.clone();
        }
    }

    pub fn persist_live_toggles(
        &self,
        config_dir: &Path,
        follow_ai: bool,
        follow_searches: bool,
        auto_turn: bool,
    ) {
        let mut cfg = AppSettings::load(config_dir);
        cfg.follow_ai_camera = follow_ai;
        cfg.follow_ai_searches = follow_searches;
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

    pub fn trigger_watchdog_scan(&mut self, config_dir: PathBuf, workspace_root: PathBuf) {
        if self.watchdog_scan_in_progress {
            return;
        }
        self.watchdog_scan_in_progress = true;
        let tx = self.watchdog_scan_tx.clone();
        std::thread::spawn(move || {
            let snap = scan_machine_watchdogs_blocking(&config_dir, &workspace_root);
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

    /// Saves the currently open file state into `ide_tabs` (creating or updating its tab).
    pub fn sync_active_to_ide_tabs(&mut self) {
        let Some(ref active_path) = self.editing_file_path else {
            return;
        };
        let norm = normalize_path_cmp(active_path);
        if let Some(tab) = self
            .ide_tabs
            .iter_mut()
            .find(|t| normalize_path_cmp(&t.path) == norm)
        {
            tab.content = self.editing_file_content.clone();
            tab.prev_content = self.editing_prev_content.clone();
            tab.dirty = self.editing_file_dirty;
            tab.live_diff = self.editing_live_diff.clone();
            tab.diff_stats = self.editing_diff_stats;
            tab.focus_line = self.editing_focus_line;
            tab.last_agent_badge = self.editing_last_agent_badge.clone();
        } else {
            self.ide_tabs.push(IdeTab {
                path: active_path.clone(),
                content: self.editing_file_content.clone(),
                prev_content: self.editing_prev_content.clone(),
                dirty: self.editing_file_dirty,
                live_diff: self.editing_live_diff.clone(),
                diff_stats: self.editing_diff_stats,
                focus_line: self.editing_focus_line,
                last_agent_badge: self.editing_last_agent_badge.clone(),
            });
            if self.ide_tabs.len() > 10 {
                self.ide_tabs.remove(0);
            }
        }
    }

    /// Switches to an existing IDE tab by index, saving the current tab first.
    pub fn switch_ide_tab(&mut self, idx: usize) {
        if idx >= self.ide_tabs.len() {
            return;
        }
        self.sync_active_to_ide_tabs();
        let tab = self.ide_tabs[idx].clone();
        self.editing_file_path = Some(tab.path);
        self.editing_file_content = tab.content;
        self.editing_prev_content = tab.prev_content;
        self.editing_file_dirty = tab.dirty;
        self.editing_live_diff = tab.live_diff;
        self.editing_diff_stats = tab.diff_stats;
        self.editing_focus_line = tab.focus_line;
        self.editing_scroll_to_line = tab.focus_line;
        self.editing_last_agent_badge = tab.last_agent_badge;
        self.editing_external_changed = None;
    }

    /// Opens a file into the multi-file IDE (or switches to its existing tab) and scrolls to `focus_line`.
    pub fn open_or_switch_ide_file(
        &mut self,
        path: PathBuf,
        content: String,
        focus_line: Option<usize>,
    ) {
        self.sync_active_to_ide_tabs();
        let norm = normalize_path_cmp(&path);
        if let Some(idx) = self
            .ide_tabs
            .iter()
            .position(|t| normalize_path_cmp(&t.path) == norm)
        {
            self.switch_ide_tab(idx);
            if focus_line.is_some() {
                self.editing_focus_line = focus_line;
                self.editing_scroll_to_line = focus_line;
            }
            return;
        }
        self.editing_file_path = Some(path.clone());
        self.editing_file_content = content.clone();
        self.editing_prev_content = content.clone();
        self.editing_file_dirty = false;
        self.editing_live_diff.clear();
        self.editing_diff_stats = (0, 0);
        self.editing_diff_source.clear();
        self.editing_focus_line = focus_line;
        self.editing_scroll_to_line = focus_line;
        self.editing_last_agent_badge = None;
        self.editing_external_changed = None;
        self.populate_best_diff_for_active(&path, &content, false);
        if focus_line.is_some() {
            self.editing_focus_line = focus_line;
            self.editing_scroll_to_line = focus_line;
        }
        self.sync_active_to_ide_tabs();
    }

    /// Snapshots a file's text as an in-session baseline (e.g., on Read or first Open) so the next
    /// agent Edit can immediately compute an exact pre-vs-post Live Diff even if the file wasn't open yet.
    pub fn record_file_baseline(&mut self, path: &Path, text: &str) {
        if text.len() > 512 * 1024 {
            return;
        }
        let key = normalize_path_cmp(path);
        if self.file_baselines.len() >= 64 && !self.file_baselines.contains_key(&key) {
            if let Some(first_k) = self.file_baselines.keys().next().cloned() {
                self.file_baselines.remove(&first_k);
            }
        }
        self.file_baselines.insert(key, text.to_string());
    }

    /// Computes the best available diff for the currently active file:
    /// 1) Existing open tab content or in-session `file_baselines` snapshot ("vs Previous Edit"),
    /// 2) Git `HEAD` content if inside a Git repo ("vs Git HEAD"),
    /// 3) All lines marked Added if `is_new_file` ("New File").
    pub fn populate_best_diff_for_active(
        &mut self,
        path: &Path,
        current_text: &str,
        is_new_file: bool,
    ) {
        let key = normalize_path_cmp(path);
        let tab_prev = self
            .ide_tabs
            .iter()
            .find(|t| normalize_path_cmp(&t.path) == key)
            .map(|t| t.content.clone())
            .filter(|prev| prev != current_text);
        let base_prev = tab_prev.or_else(|| {
            self.file_baselines
                .get(&key)
                .filter(|prev| prev.as_str() != current_text)
                .cloned()
        });

        if let Some(old_txt) = base_prev {
            let (a, r, dl) = super::live_diff::compute_live_diff(&old_txt, current_text);
            if a > 0 || r > 0 {
                let first_ln = dl.iter().find_map(|d| match d {
                    LiveDiffLine::Added(ln, _) | LiveDiffLine::Removed(ln, _) => Some(*ln),
                    LiveDiffLine::Context(_, _) => None,
                });
                self.editing_prev_content = old_txt;
                self.editing_live_diff = dl;
                self.editing_diff_stats = (a, r);
                self.editing_diff_source = "vs Previous Edit".to_string();
                self.editing_focus_line = first_ln;
                self.editing_scroll_to_line = first_ln;
                return;
            }
        }

        // Fallback: compare against Git HEAD when inside a Git repository
        if let Some(ref git) = self.git_info {
            if let Ok(rel) = path.strip_prefix(&git.repo_root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                let head_txt = crate::integrations::git_file_head_content(&git.repo_root, &rel_str);
                if !head_txt.is_empty() && head_txt != current_text {
                    let (a, r, dl) = super::live_diff::compute_live_diff(&head_txt, current_text);
                    if a > 0 || r > 0 {
                        let first_ln = dl.iter().find_map(|d| match d {
                            LiveDiffLine::Added(ln, _) | LiveDiffLine::Removed(ln, _) => Some(*ln),
                            LiveDiffLine::Context(_, _) => None,
                        });
                        self.editing_prev_content = head_txt;
                        self.editing_live_diff = dl;
                        self.editing_diff_stats = (a, r);
                        self.editing_diff_source = "vs Git HEAD".to_string();
                        self.editing_focus_line = first_ln;
                        self.editing_scroll_to_line = first_ln;
                        return;
                    }
                }
            }
        }

        if is_new_file && !current_text.is_empty() {
            let lines: Vec<LiveDiffLine> = current_text
                .lines()
                .take(300)
                .enumerate()
                .map(|(idx, l)| LiveDiffLine::Added(idx + 1, l.to_string()))
                .collect();
            let add_n = lines.len();
            self.editing_prev_content.clear();
            self.editing_live_diff = lines;
            self.editing_diff_stats = (add_n, 0);
            self.editing_diff_source = "New File".to_string();
            self.editing_focus_line = Some(1);
            self.editing_scroll_to_line = Some(1);
            return;
        }

        // Remember baseline so the next edit to this file immediately produces a live diff
        self.record_file_baseline(path, current_text);
    }

    /// Closes an IDE tab by index (activating a neighbor if it was the active tab).
    pub fn close_ide_tab(&mut self, idx: usize) {
        if idx >= self.ide_tabs.len() {
            return;
        }
        let closing_norm = normalize_path_cmp(&self.ide_tabs[idx].path);
        let was_active = self
            .editing_file_path
            .as_ref()
            .is_some_and(|p| normalize_path_cmp(p) == closing_norm);
        self.ide_tabs.remove(idx);
        if was_active {
            if self.ide_tabs.is_empty() {
                self.editing_file_path = None;
                self.editing_file_content.clear();
                self.editing_prev_content.clear();
                self.editing_file_dirty = false;
                self.editing_live_diff.clear();
                self.editing_diff_stats = (0, 0);
                self.editing_focus_line = None;
                self.editing_scroll_to_line = None;
                self.editing_last_agent_badge = None;
                self.editing_external_changed = None;
            } else {
                let next_idx = idx.min(self.ide_tabs.len() - 1);
                let tab = self.ide_tabs[next_idx].clone();
                self.editing_file_path = Some(tab.path);
                self.editing_file_content = tab.content;
                self.editing_prev_content = tab.prev_content;
                self.editing_file_dirty = tab.dirty;
                self.editing_live_diff = tab.live_diff;
                self.editing_diff_stats = tab.diff_stats;
                self.editing_focus_line = tab.focus_line;
                self.editing_scroll_to_line = tab.focus_line;
                self.editing_last_agent_badge = tab.last_agent_badge;
                self.editing_external_changed = None;
            }
        }
    }
}

#[derive(Resource)]
pub struct FsCommandSender(pub Sender<WatcherCommand>);

pub(super) fn c32(r: u8, g: u8, b: u8, a: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub(super) fn normalize_path_cmp(p: &Path) -> String {
    let s = p.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let lower = stripped.to_ascii_lowercase();
    if lower.len() > 3 && !lower.starts_with(r"\\") {
        lower.trim_end_matches(['\\', '/']).to_string()
    } else {
        lower
    }
}

pub(super) fn rgb32(rgb: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

pub(super) fn decode_png_to_egui_texture(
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

pub(super) fn ensure_brand_textures(ctx: &egui::Context, ui: &mut UiState) {
    if ui.vexpl_icon_tex.is_none() {
        const ICON_256: &[u8] = include_bytes!("../../../../assets/icons/vexpl-256.png");
        ui.vexpl_icon_tex = decode_png_to_egui_texture(ctx, "vexpl_brand_icon_256", ICON_256);
    }
    if ui.vexpl_logo_tex.is_none() {
        const LOGO_DARK: &[u8] = include_bytes!("../../../../assets/brand/vexpl-logo-on-dark.png");
        ui.vexpl_logo_tex = decode_png_to_egui_texture(ctx, "vexpl_brand_logo_dark", LOGO_DARK);
    }
}

pub(super) fn install_symbol_fallback_fonts(ctx: &egui::Context) {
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

pub(super) fn apply_studio_theme(ctx: &egui::Context, accent_override: Option<[u8; 3]>) {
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

