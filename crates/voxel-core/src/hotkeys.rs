use bevy::prelude::*;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyCategory {
    Go,
    VoxelFaces,
    AiAndTools,
    File,
    Edit,
    View,
    Terminal,
    Help,
}

pub const ALL_HOTKEY_CATEGORIES: [HotkeyCategory; 8] = [
    HotkeyCategory::Go,
    HotkeyCategory::VoxelFaces,
    HotkeyCategory::AiAndTools,
    HotkeyCategory::File,
    HotkeyCategory::Edit,
    HotkeyCategory::View,
    HotkeyCategory::Terminal,
    HotkeyCategory::Help,
];

impl HotkeyCategory {
    pub fn label(self) -> &'static str {
        match self {
            HotkeyCategory::Go => "Go",
            HotkeyCategory::VoxelFaces => "Voxel & Faces",
            HotkeyCategory::AiAndTools => "AI, Watchdog & Tools",
            HotkeyCategory::File => "File",
            HotkeyCategory::Edit => "Edit",
            HotkeyCategory::View => "View",
            HotkeyCategory::Terminal => "Terminal",
            HotkeyCategory::Help => "Help",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    // Go
    GoRoot,
    GoParent,
    GoFirstChild,
    GoPrevSibling,
    GoNextSibling,
    GoBack,
    GoForward,

    // Voxel & Faces
    FlipFrontBack,
    SnapFaceFront,
    SnapFaceBack,
    SnapFaceTop,
    SnapFaceBottom,
    SnapFaceLeft,
    SnapFaceRight,

    // AI, Watchdog & Tools
    ToggleFollowAiCamera,
    ToggleFollowAiSearches,
    ToggleAutoTurnFace,
    ToggleTelemetryConsole,
    OpenWatchdogManager,
    OpenCacheManager,
    OpenAiMcpTab,
    OpenMarkdownStudio,
    OpenSecretsVault,
    ToggleRightWidgetsPanel,
    RevertLastGoodSettings,
    FactoryResetVexpl,

    // File
    NewFile,
    NewSiblingFolder,
    NewChildFolder,
    PreviewDirectLook,
    ToggleFollowRustyFiles,
    SetRootBrowse,
    SetRootByPath,
    PromoteCurrentToRoot,
    OpenInExplorer,
    OpenInSystemManager,
    RescanDisk,
    OpenVirtualFolders,

    // Edit
    FocusSearch,
    OpenSearchPanel,
    NextSearchHit,
    PrevSearchHit,
    CopyFolderPath,
    CopyFolderName,
    CopyFolderSummary,
    ClearFilters,

    // View
    ToggleFilesDrawer,
    InspectSpecsTab,
    ToggleSubtreeDirect,
    ToggleSystemDirs,
    ToggleSymlinks,
    ToggleMinimapPin,
    ToggleLegend,
    ZoomIn,
    ZoomOut,
    CenterResetView,

    // Terminal
    OpenPowerShell,
    OpenPowerShellAdmin,
    OpenCmd,
    OpenCmdAdmin,
    OpenWindowsTerminal,
    OpenWindowsTerminalAdmin,
    OpenInalterm,
    OpenInaltermAdmin,
    OpenPowerShellRoot,
    OpenPowerShellRootAdmin,

    // Help
    OpenHotkeyStation,
    OpenHelpControls,
}

pub const ALL_ACTIONS: [Action; 68] = [
    Action::GoRoot,
    Action::GoParent,
    Action::GoFirstChild,
    Action::GoPrevSibling,
    Action::GoNextSibling,
    Action::GoBack,
    Action::GoForward,
    Action::FlipFrontBack,
    Action::SnapFaceFront,
    Action::SnapFaceBack,
    Action::SnapFaceTop,
    Action::SnapFaceBottom,
    Action::SnapFaceLeft,
    Action::SnapFaceRight,
    Action::ToggleFollowAiCamera,
    Action::ToggleFollowAiSearches,
    Action::ToggleAutoTurnFace,
    Action::ToggleTelemetryConsole,
    Action::OpenWatchdogManager,
    Action::OpenCacheManager,
    Action::OpenAiMcpTab,
    Action::OpenMarkdownStudio,
    Action::OpenSecretsVault,
    Action::ToggleRightWidgetsPanel,
    Action::RevertLastGoodSettings,
    Action::FactoryResetVexpl,
    Action::NewFile,
    Action::NewSiblingFolder,
    Action::NewChildFolder,
    Action::PreviewDirectLook,
    Action::ToggleFollowRustyFiles,
    Action::SetRootBrowse,
    Action::SetRootByPath,
    Action::PromoteCurrentToRoot,
    Action::OpenInExplorer,
    Action::OpenInSystemManager,
    Action::RescanDisk,
    Action::OpenVirtualFolders,
    Action::FocusSearch,
    Action::OpenSearchPanel,
    Action::NextSearchHit,
    Action::PrevSearchHit,
    Action::CopyFolderPath,
    Action::CopyFolderName,
    Action::CopyFolderSummary,
    Action::ClearFilters,
    Action::ToggleFilesDrawer,
    Action::InspectSpecsTab,
    Action::ToggleSubtreeDirect,
    Action::ToggleSystemDirs,
    Action::ToggleSymlinks,
    Action::ToggleMinimapPin,
    Action::ToggleLegend,
    Action::ZoomIn,
    Action::ZoomOut,
    Action::CenterResetView,
    Action::OpenPowerShell,
    Action::OpenPowerShellAdmin,
    Action::OpenCmd,
    Action::OpenCmdAdmin,
    Action::OpenWindowsTerminal,
    Action::OpenWindowsTerminalAdmin,
    Action::OpenInalterm,
    Action::OpenInaltermAdmin,
    Action::OpenPowerShellRoot,
    Action::OpenPowerShellRootAdmin,
    Action::OpenHotkeyStation,
    Action::OpenHelpControls,
];

impl Action {
    pub fn id_str(self) -> &'static str {
        match self {
            Action::GoRoot => "go_root",
            Action::GoParent => "go_parent",
            Action::GoFirstChild => "go_first_child",
            Action::GoPrevSibling => "go_prev_sibling",
            Action::GoNextSibling => "go_next_sibling",
            Action::GoBack => "go_back",
            Action::GoForward => "go_forward",
            Action::FlipFrontBack => "flip_front_back",
            Action::SnapFaceFront => "snap_face_front",
            Action::SnapFaceBack => "snap_face_back",
            Action::SnapFaceTop => "snap_face_top",
            Action::SnapFaceBottom => "snap_face_bottom",
            Action::SnapFaceLeft => "snap_face_left",
            Action::SnapFaceRight => "snap_face_right",
            Action::ToggleFollowAiCamera => "toggle_follow_ai_camera",
            Action::ToggleFollowAiSearches => "toggle_follow_ai_searches",
            Action::ToggleAutoTurnFace => "toggle_auto_turn_face",
            Action::ToggleTelemetryConsole => "toggle_telemetry_console",
            Action::OpenWatchdogManager => "open_watchdog_manager",
            Action::OpenCacheManager => "open_cache_manager",
            Action::OpenAiMcpTab => "open_ai_mcp_tab",
            Action::OpenMarkdownStudio => "open_markdown_studio",
            Action::OpenSecretsVault => "open_secrets_vault",
            Action::ToggleRightWidgetsPanel => "toggle_right_widgets_panel",
            Action::RevertLastGoodSettings => "revert_last_good_settings",
            Action::FactoryResetVexpl => "factory_reset_vexpl",
            Action::NewFile => "new_file",
            Action::NewSiblingFolder => "new_sibling_folder",
            Action::NewChildFolder => "new_child_folder",
            Action::PreviewDirectLook => "preview_directlook",
            Action::ToggleFollowRustyFiles => "toggle_follow_rustyfiles",
            Action::SetRootBrowse => "set_root_browse",
            Action::SetRootByPath => "set_root_by_path",
            Action::PromoteCurrentToRoot => "promote_current_to_root",
            Action::OpenInExplorer => "open_in_explorer",
            Action::OpenInSystemManager => "open_in_system_manager",
            Action::RescanDisk => "rescan_disk",
            Action::OpenVirtualFolders => "open_virtual_folders",
            Action::FocusSearch => "focus_search",
            Action::OpenSearchPanel => "open_search_panel",
            Action::NextSearchHit => "next_search_hit",
            Action::PrevSearchHit => "prev_search_hit",
            Action::CopyFolderPath => "copy_folder_path",
            Action::CopyFolderName => "copy_folder_name",
            Action::CopyFolderSummary => "copy_folder_summary",
            Action::ClearFilters => "clear_filters",
            Action::ToggleFilesDrawer => "toggle_files_drawer",
            Action::InspectSpecsTab => "inspect_specs_tab",
            Action::ToggleSubtreeDirect => "toggle_subtree_direct",
            Action::ToggleSystemDirs => "toggle_system_dirs",
            Action::ToggleSymlinks => "toggle_symlinks",
            Action::ToggleMinimapPin => "toggle_minimap_pin",
            Action::ToggleLegend => "toggle_legend",
            Action::ZoomIn => "zoom_in",
            Action::ZoomOut => "zoom_out",
            Action::CenterResetView => "center_reset_view",
            Action::OpenPowerShell => "open_powershell",
            Action::OpenPowerShellAdmin => "open_powershell_admin",
            Action::OpenCmd => "open_cmd",
            Action::OpenCmdAdmin => "open_cmd_admin",
            Action::OpenWindowsTerminal => "open_windows_terminal",
            Action::OpenWindowsTerminalAdmin => "open_windows_terminal_admin",
            Action::OpenInalterm => "open_inalterm",
            Action::OpenInaltermAdmin => "open_inalterm_admin",
            Action::OpenPowerShellRoot => "open_powershell_root",
            Action::OpenPowerShellRootAdmin => "open_powershell_root_admin",
            Action::OpenHotkeyStation => "open_hotkey_station",
            Action::OpenHelpControls => "open_help_controls",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        ALL_ACTIONS.iter().copied().find(|a| a.id_str() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::GoRoot => "Go to Root Folder",
            Action::GoParent => "Go to Parent Below",
            Action::GoFirstChild => "Enter First Child Above",
            Action::GoPrevSibling => "Previous Sibling Left (A–Z)",
            Action::GoNextSibling => "Next Sibling Right (A–Z)",
            Action::GoBack => "Navigate Back in History",
            Action::GoForward => "Navigate Forward in History",
            Action::FlipFrontBack => "Flip Voxel (Front ↔ Back)",
            Action::SnapFaceFront => "Turn Voxel → Front (Contents)",
            Action::SnapFaceBack => "Turn Voxel → Back (Specs)",
            Action::SnapFaceTop => "Turn Voxel → Top (Subtree Map)",
            Action::SnapFaceBottom => "Turn Voxel → Bottom (Anchor & Parent)",
            Action::SnapFaceLeft => "Turn Voxel → Left (Create)",
            Action::SnapFaceRight => "Turn Voxel → Right (Open & Edit)",
            Action::ToggleFollowAiCamera => "Toggle Follow AI / Live Activity Camera",
            Action::ToggleFollowAiSearches => "Toggle Follow AI Searches (Off by Default)",
            Action::ToggleAutoTurnFace => "Toggle Auto-Turn Voxel Face on Activity",
            Action::ToggleTelemetryConsole => "Toggle Live Telemetry Console",
            Action::OpenWatchdogManager => "Open Root-Up Watchdog Manager",
            Action::OpenCacheManager => "Open Tree Snapshot Cache Manager",
            Action::OpenAiMcpTab => "Open AI Agents & MCP Hub",
            Action::OpenMarkdownStudio => "Open AI Markdown Scanner & Editor",
            Action::OpenSecretsVault => "Open Encrypted Secrets Vault",
            Action::ToggleRightWidgetsPanel => "Toggle Right Guides & Widgets Panel",
            Action::RevertLastGoodSettings => "Revert to Last Good Settings (1-Step Rollback)",
            Action::FactoryResetVexpl => "Factory Reset VEXPL (Confirm Modal)",
            Action::NewFile => "Create New File",
            Action::NewSiblingFolder => "Create New Sibling Folder",
            Action::NewChildFolder => "Create New Child Folder",
            Action::PreviewDirectLook => "Preview Selected File(s) in DirectLook",
            Action::ToggleFollowRustyFiles => "Toggle Live Follow RustyFiles Sync",
            Action::SetRootBrowse => "Set Root Folder (Browse)",
            Action::SetRootByPath => "Set Root Folder by Path",
            Action::PromoteCurrentToRoot => "Make Current Folder the Root",
            Action::OpenInExplorer => "Open Folder in Default File Manager",
            Action::OpenInSystemManager => "Open Folder in System File Manager",
            Action::RescanDisk => "Rescan Root Folder from Disk",
            Action::OpenVirtualFolders => {
                if cfg!(windows) {
                    "MCP Mounts Manager (WinFsp / mcpmount)"
                } else {
                    "Virtual Folders & MCPFS Manager (FUSE / virtio-fs)"
                }
            }
            Action::FocusSearch => "Search Folders & Files",
            Action::OpenSearchPanel => "Open Persistent Search Panel",
            Action::NextSearchHit => "Next Search Hit in 3D",
            Action::PrevSearchHit => "Previous Search Hit in 3D",
            Action::CopyFolderPath => "Copy Current Folder Path",
            Action::CopyFolderName => "Copy Current Folder Name",
            Action::CopyFolderSummary => "Copy Folder Specs Summary",
            Action::ClearFilters => "Clear Search & File Filters",
            Action::ToggleFilesDrawer => "Toggle Files & Specs Panel",
            Action::InspectSpecsTab => "Open 6 Faces & Specs Tab",
            Action::ToggleSubtreeDirect => "Toggle Front Face: Subtree / Direct",
            Action::ToggleSystemDirs => "Toggle System Folders Visibility",
            Action::ToggleSymlinks => "Toggle Symlinks / Junctions Visibility",
            Action::ToggleMinimapPin => "Pin / Unpin Pan Minimap",
            Action::ToggleLegend => "Toggle 6-Sided Voxel Legend",
            Action::ZoomIn => "Zoom In",
            Action::ZoomOut => "Zoom Out",
            Action::CenterResetView => "Center Pan & Reset Zoom",
            Action::OpenPowerShell => "Open Primary Terminal (Current Folder)",
            Action::OpenPowerShellAdmin => "Open Primary Terminal as Admin",
            Action::OpenCmd => "Open Secondary Shell (Current Folder)",
            Action::OpenCmdAdmin => "Open Secondary Shell as Admin",
            Action::OpenWindowsTerminal => "Open Modern Terminal (Current Folder)",
            Action::OpenWindowsTerminalAdmin => "Open Modern Terminal as Admin",
            Action::OpenInalterm => "Open RustyFiles Inalterm (Current Folder)",
            Action::OpenInaltermAdmin => "Open RustyFiles Inalterm as Admin",
            Action::OpenPowerShellRoot => "Open Primary Terminal (Root Folder)",
            Action::OpenPowerShellRootAdmin => "Open Primary Terminal as Admin (Root)",
            Action::OpenHotkeyStation => "Open Hotkey Assigning Station",
            Action::OpenHelpControls => "Controls & Mouse Gestures",
        }
    }

    pub fn is_rustyfiles_only(self) -> bool {
        matches!(
            self,
            Action::PreviewDirectLook
                | Action::ToggleFollowRustyFiles
                | Action::OpenInalterm
                | Action::OpenInaltermAdmin
        )
    }

    pub fn category(self) -> HotkeyCategory {
        match self {
            Action::GoRoot
            | Action::GoParent
            | Action::GoFirstChild
            | Action::GoPrevSibling
            | Action::GoNextSibling
            | Action::GoBack
            | Action::GoForward => HotkeyCategory::Go,

            Action::FlipFrontBack
            | Action::SnapFaceFront
            | Action::SnapFaceBack
            | Action::SnapFaceTop
            | Action::SnapFaceBottom
            | Action::SnapFaceLeft
            | Action::SnapFaceRight => HotkeyCategory::VoxelFaces,

            Action::ToggleFollowAiCamera
            | Action::ToggleFollowAiSearches
            | Action::ToggleAutoTurnFace
            | Action::ToggleTelemetryConsole
            | Action::OpenWatchdogManager
            | Action::OpenCacheManager
            | Action::OpenAiMcpTab
            | Action::OpenMarkdownStudio
            | Action::OpenSecretsVault
            | Action::RevertLastGoodSettings
            | Action::FactoryResetVexpl => HotkeyCategory::AiAndTools,

            Action::NewFile
            | Action::NewSiblingFolder
            | Action::NewChildFolder
            | Action::PreviewDirectLook
            | Action::ToggleFollowRustyFiles
            | Action::SetRootBrowse
            | Action::SetRootByPath
            | Action::PromoteCurrentToRoot
            | Action::OpenInExplorer
            | Action::OpenInSystemManager
            | Action::RescanDisk
            | Action::OpenVirtualFolders => HotkeyCategory::File,

            Action::FocusSearch
            | Action::OpenSearchPanel
            | Action::NextSearchHit
            | Action::PrevSearchHit
            | Action::CopyFolderPath
            | Action::CopyFolderName
            | Action::CopyFolderSummary
            | Action::ClearFilters => HotkeyCategory::Edit,

            Action::ToggleFilesDrawer
            | Action::InspectSpecsTab
            | Action::ToggleSubtreeDirect
            | Action::ToggleSystemDirs
            | Action::ToggleSymlinks
            | Action::ToggleMinimapPin
            | Action::ToggleLegend
            | Action::ToggleRightWidgetsPanel
            | Action::ZoomIn
            | Action::ZoomOut
            | Action::CenterResetView => HotkeyCategory::View,

            Action::OpenPowerShell
            | Action::OpenPowerShellAdmin
            | Action::OpenCmd
            | Action::OpenCmdAdmin
            | Action::OpenWindowsTerminal
            | Action::OpenWindowsTerminalAdmin
            | Action::OpenInalterm
            | Action::OpenInaltermAdmin
            | Action::OpenPowerShellRoot
            | Action::OpenPowerShellRootAdmin => HotkeyCategory::Terminal,

            Action::OpenHotkeyStation | Action::OpenHelpControls => HotkeyCategory::Help,
        }
    }

    pub fn default_binding(self) -> Option<HotkeyBinding> {
        let k = |key| Some(HotkeyBinding::plain(key));
        let c = |key| Some(HotkeyBinding::ctrl(key));
        let cs = |key| Some(HotkeyBinding::ctrl_shift(key));
        let a = |key| Some(HotkeyBinding::alt(key));
        let ca = |key| Some(HotkeyBinding::ctrl_alt(key));

        match self {
            Action::GoRoot => k(KeyCode::Home),
            Action::GoParent => k(KeyCode::ArrowDown),
            Action::GoFirstChild => k(KeyCode::ArrowUp),
            Action::GoPrevSibling => k(KeyCode::ArrowLeft),
            Action::GoNextSibling => k(KeyCode::ArrowRight),
            Action::GoBack => a(KeyCode::ArrowLeft),
            Action::GoForward => a(KeyCode::ArrowRight),

            Action::FlipFrontBack => k(KeyCode::KeyF),
            Action::SnapFaceFront => k(KeyCode::Digit1),
            Action::SnapFaceBack => k(KeyCode::Digit2),
            Action::SnapFaceTop => k(KeyCode::Digit3),
            Action::SnapFaceBottom => k(KeyCode::Digit4),
            Action::SnapFaceLeft => k(KeyCode::Digit5),
            Action::SnapFaceRight => k(KeyCode::Digit6),

            Action::ToggleFollowAiCamera => a(KeyCode::KeyF),
            Action::ToggleFollowAiSearches => a(KeyCode::KeyS),
            Action::ToggleAutoTurnFace => a(KeyCode::KeyT),
            Action::ToggleTelemetryConsole => a(KeyCode::KeyL),
            Action::OpenWatchdogManager => cs(KeyCode::KeyW),
            Action::OpenCacheManager => ca(KeyCode::KeyS),
            Action::OpenAiMcpTab => cs(KeyCode::KeyA),
            Action::OpenMarkdownStudio => cs(KeyCode::KeyD),
            Action::OpenSecretsVault => ca(KeyCode::KeyV),
            Action::ToggleRightWidgetsPanel => cs(KeyCode::KeyB),
            Action::RevertLastGoodSettings => Some(HotkeyBinding {
                key: KeyCode::KeyZ,
                ctrl: true,
                shift: true,
                alt: true,
            }),
            Action::FactoryResetVexpl => Some(HotkeyBinding {
                key: KeyCode::Backspace,
                ctrl: true,
                shift: true,
                alt: true,
            }),

            Action::NewFile => c(KeyCode::KeyN),
            Action::NewSiblingFolder => cs(KeyCode::KeyN),
            Action::NewChildFolder => ca(KeyCode::KeyF),
            Action::PreviewDirectLook => k(KeyCode::Space),
            Action::ToggleFollowRustyFiles => ca(KeyCode::KeyR),
            Action::SetRootBrowse => c(KeyCode::KeyO),
            Action::SetRootByPath => cs(KeyCode::KeyO),
            Action::PromoteCurrentToRoot => cs(KeyCode::KeyR),
            Action::OpenInExplorer => c(KeyCode::KeyE),
            Action::OpenInSystemManager => cs(KeyCode::KeyE),
            Action::RescanDisk => k(KeyCode::F5),
            Action::OpenVirtualFolders => cs(KeyCode::KeyV),

            Action::FocusSearch => c(KeyCode::KeyF),
            Action::OpenSearchPanel => cs(KeyCode::KeyF),
            Action::NextSearchHit => k(KeyCode::F3),
            Action::PrevSearchHit => Some(HotkeyBinding {
                key: KeyCode::F3,
                ctrl: false,
                alt: false,
                shift: true,
            }),
            Action::CopyFolderPath => cs(KeyCode::KeyC),
            Action::CopyFolderName => ca(KeyCode::KeyN),
            Action::CopyFolderSummary => ca(KeyCode::KeyC),
            Action::ClearFilters => cs(KeyCode::KeyX),

            Action::ToggleFilesDrawer => k(KeyCode::KeyI),
            Action::InspectSpecsTab => c(KeyCode::KeyI),
            Action::ToggleSubtreeDirect => k(KeyCode::KeyT),
            Action::ToggleSystemDirs => k(KeyCode::KeyH),
            Action::ToggleSymlinks => k(KeyCode::KeyY),
            Action::ToggleMinimapPin => k(KeyCode::KeyM),
            Action::ToggleLegend => k(KeyCode::KeyL),
            Action::ZoomIn => k(KeyCode::Equal),
            Action::ZoomOut => k(KeyCode::Minus),
            Action::CenterResetView => k(KeyCode::Digit0),

            Action::OpenPowerShell => c(KeyCode::KeyT),
            Action::OpenPowerShellAdmin => cs(KeyCode::KeyT),
            Action::OpenCmd => ca(KeyCode::KeyT),
            Action::OpenCmdAdmin => cs(KeyCode::KeyM),
            Action::OpenWindowsTerminal => c(KeyCode::Backquote),
            Action::OpenWindowsTerminalAdmin => cs(KeyCode::Backquote),
            Action::OpenInalterm => cs(KeyCode::KeyI),
            Action::OpenInaltermAdmin => ca(KeyCode::KeyI),
            Action::OpenPowerShellRoot => ca(KeyCode::KeyP),
            Action::OpenPowerShellRootAdmin => cs(KeyCode::KeyP),

            Action::OpenHotkeyStation => c(KeyCode::KeyK),
            Action::OpenHelpControls => k(KeyCode::F1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct HotkeyBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: KeyCode,
}

impl HotkeyBinding {
    pub const fn plain(key: KeyCode) -> Self {
        Self { ctrl: false, alt: false, shift: false, key }
    }
    pub const fn ctrl(key: KeyCode) -> Self {
        Self { ctrl: true, alt: false, shift: false, key }
    }
    pub const fn alt(key: KeyCode) -> Self {
        Self { ctrl: false, alt: true, shift: false, key }
    }
    pub const fn ctrl_shift(key: KeyCode) -> Self {
        Self { ctrl: true, alt: false, shift: true, key }
    }
    pub const fn ctrl_alt(key: KeyCode) -> Self {
        Self { ctrl: true, alt: true, shift: false, key }
    }

    pub fn display_string(self) -> String {
        let mut parts = Vec::with_capacity(4);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(keycode_display(self.key));
        parts.join("+")
    }

    pub fn serialize(self) -> String {
        let mut parts = Vec::with_capacity(4);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(keycode_token(self.key));
        parts.join("+")
    }

    pub fn parse(s: &str) -> Option<Self> {
        let trimmed = s.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NONE") {
            return None;
        }
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key = None;
        for part in trimmed.split('+') {
            let p = part.trim();
            if p.eq_ignore_ascii_case("Ctrl") {
                ctrl = true;
            } else if p.eq_ignore_ascii_case("Alt") {
                alt = true;
            } else if p.eq_ignore_ascii_case("Shift") {
                shift = true;
            } else {
                key = parse_keycode_token(p);
            }
        }
        key.map(|k| Self { ctrl, alt, shift, key: k })
    }
}

#[derive(Resource)]
pub struct HotkeyStore {
    pub bindings: HashMap<Action, Option<HotkeyBinding>>,
    pub recording_action: Option<Action>,
    pub config_path: PathBuf,
    pub last_status: String,
}

impl HotkeyStore {
    pub fn from_config_dir(config_dir: &Path) -> Self {
        let mut store = Self {
            bindings: HashMap::new(),
            recording_action: None,
            config_path: config_dir.join("hotkeys.cfg"),
            last_status: String::new(),
        };
        store.reset_all_to_defaults(false);
        store.load_from_disk();
        store
    }

    pub fn get(&self, action: Action) -> Option<HotkeyBinding> {
        self.bindings.get(&action).copied().flatten()
    }

    pub fn label_for(&self, action: Action) -> String {
        self.get(action)
            .map(|b| b.display_string())
            .unwrap_or_default()
    }

    pub fn set(&mut self, action: Action, binding: Option<HotkeyBinding>) {
        self.bindings.insert(action, binding);
        self.save_to_disk();
    }

    pub fn reset_one(&mut self, action: Action) {
        self.bindings.insert(action, action.default_binding());
        self.save_to_disk();
    }

    pub fn reset_all_to_defaults(&mut self, persist: bool) {
        self.bindings.clear();
        for a in ALL_ACTIONS {
            self.bindings.insert(a, a.default_binding());
        }
        if persist {
            self.save_to_disk();
        }
    }

    pub fn conflicts_for(&self, action: Action) -> Vec<Action> {
        let Some(mine) = self.get(action) else {
            return Vec::new();
        };
        ALL_ACTIONS
            .iter()
            .copied()
            .filter(|&other| other != action && self.get(other) == Some(mine))
            .collect()
    }

    pub fn load_from_disk(&mut self) {
        let Ok(contents) = fs::read_to_string(&self.config_path) else {
            return;
        };
        for line in contents.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                if let Some(action) = Action::from_id_str(k.trim()) {
                    let val = v.trim();
                    if val.eq_ignore_ascii_case("NONE") || val.is_empty() {
                        self.bindings.insert(action, None);
                    } else if let Some(b) = HotkeyBinding::parse(val) {
                        self.bindings.insert(action, Some(b));
                    }
                }
            }
        }
    }

    pub fn save_to_disk(&mut self) {
        if let Some(parent) = self.config_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = String::from("# VEXPL Hotkeys\n");
        for a in ALL_ACTIONS {
            let val = self
                .get(a)
                .map(|b| b.serialize())
                .unwrap_or_else(|| "NONE".to_string());
            out.push_str(&format!("{}={}\n", a.id_str(), val));
        }
        match fs::write(&self.config_path, out) {
            Ok(_) => {
                self.last_status = format!("Saved to {}", self.config_path.display());
            }
            Err(e) => {
                self.last_status = format!("Save failed: {e}");
            }
        }
    }

    pub fn try_capture_recording(&mut self, keys: &ButtonInput<KeyCode>) -> Option<bool> {
        let action = self.recording_action?;
        if keys.just_pressed(KeyCode::Escape) {
            self.recording_action = None;
            return Some(false);
        }

        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
        let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);

        for &kc in RECORDABLE_KEYS {
            if keys.just_pressed(kc) {
                let binding = HotkeyBinding { ctrl, alt, shift, key: kc };
                self.set(action, Some(binding));
                self.recording_action = None;
                return Some(true);
            }
        }
        None
    }

    pub fn triggered_actions(
        &self,
        keys: &ButtonInput<KeyCode>,
        ui_wants_keyboard: bool,
    ) -> Vec<Action> {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
        let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);

        let mut out = Vec::new();
        for action in ALL_ACTIONS {
            let Some(b) = self.get(action) else {
                continue;
            };
            if b.ctrl != ctrl || b.alt != alt || b.shift != shift {
                continue;
            }
            if !keys.just_pressed(b.key) {
                continue;
            }
            if ui_wants_keyboard && !b.ctrl && !b.alt && !is_function_key(b.key) {
                continue;
            }
            out.push(action);
        }
        out
    }
}

#[derive(Event, Debug, Clone, Copy)]
pub struct AppActionEvent(pub Action);

fn is_function_key(k: KeyCode) -> bool {
    matches!(
        k,
        KeyCode::F1
            | KeyCode::F2
            | KeyCode::F3
            | KeyCode::F4
            | KeyCode::F5
            | KeyCode::F6
            | KeyCode::F7
            | KeyCode::F8
            | KeyCode::F9
            | KeyCode::F10
            | KeyCode::F11
            | KeyCode::F12
    )
}

const RECORDABLE_KEYS: &[KeyCode] = &[
    KeyCode::KeyA, KeyCode::KeyB, KeyCode::KeyC, KeyCode::KeyD, KeyCode::KeyE, KeyCode::KeyF,
    KeyCode::KeyG, KeyCode::KeyH, KeyCode::KeyI, KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL,
    KeyCode::KeyM, KeyCode::KeyN, KeyCode::KeyO, KeyCode::KeyP, KeyCode::KeyQ, KeyCode::KeyR,
    KeyCode::KeyS, KeyCode::KeyT, KeyCode::KeyU, KeyCode::KeyV, KeyCode::KeyW, KeyCode::KeyX,
    KeyCode::KeyY, KeyCode::KeyZ,
    KeyCode::Digit0, KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4,
    KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9,
    KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4, KeyCode::F5, KeyCode::F6,
    KeyCode::F7, KeyCode::F8, KeyCode::F9, KeyCode::F10, KeyCode::F11, KeyCode::F12,
    KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight,
    KeyCode::Home, KeyCode::End, KeyCode::PageUp, KeyCode::PageDown,
    KeyCode::Space, KeyCode::Enter, KeyCode::Backspace, KeyCode::Tab, KeyCode::Delete,
    KeyCode::Minus, KeyCode::Equal, KeyCode::BracketLeft, KeyCode::BracketRight,
    KeyCode::Backslash, KeyCode::Semicolon, KeyCode::Quote, KeyCode::Comma, KeyCode::Period,
    KeyCode::Slash, KeyCode::Backquote,
];

fn keycode_display(k: KeyCode) -> &'static str {
    match k {
        KeyCode::KeyA => "A", KeyCode::KeyB => "B", KeyCode::KeyC => "C", KeyCode::KeyD => "D",
        KeyCode::KeyE => "E", KeyCode::KeyF => "F", KeyCode::KeyG => "G", KeyCode::KeyH => "H",
        KeyCode::KeyI => "I", KeyCode::KeyJ => "J", KeyCode::KeyK => "K", KeyCode::KeyL => "L",
        KeyCode::KeyM => "M", KeyCode::KeyN => "N", KeyCode::KeyO => "O", KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q", KeyCode::KeyR => "R", KeyCode::KeyS => "S", KeyCode::KeyT => "T",
        KeyCode::KeyU => "U", KeyCode::KeyV => "V", KeyCode::KeyW => "W", KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y", KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0", KeyCode::Digit1 => "1", KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3", KeyCode::Digit4 => "4", KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6", KeyCode::Digit7 => "7", KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::F1 => "F1", KeyCode::F2 => "F2", KeyCode::F3 => "F3", KeyCode::F4 => "F4",
        KeyCode::F5 => "F5", KeyCode::F6 => "F6", KeyCode::F7 => "F7", KeyCode::F8 => "F8",
        KeyCode::F9 => "F9", KeyCode::F10 => "F10", KeyCode::F11 => "F11", KeyCode::F12 => "F12",
        KeyCode::ArrowUp => "↑",
        KeyCode::ArrowDown => "↓",
        KeyCode::ArrowLeft => "←",
        KeyCode::ArrowRight => "→",
        KeyCode::Home => "Home",
        KeyCode::End => "End",
        KeyCode::PageUp => "PgUp",
        KeyCode::PageDown => "PgDn",
        KeyCode::Space => "Space",
        KeyCode::Enter => "Enter",
        KeyCode::Backspace => "Backspace",
        KeyCode::Tab => "Tab",
        KeyCode::Delete => "Del",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::BracketLeft => "[",
        KeyCode::BracketRight => "]",
        KeyCode::Backslash => "\\",
        KeyCode::Semicolon => ";",
        KeyCode::Quote => "'",
        KeyCode::Comma => ",",
        KeyCode::Period => ".",
        KeyCode::Slash => "/",
        KeyCode::Backquote => "`",
        _ => "?",
    }
}

fn keycode_token(k: KeyCode) -> &'static str {
    match k {
        KeyCode::ArrowUp => "ArrowUp",
        KeyCode::ArrowDown => "ArrowDown",
        KeyCode::ArrowLeft => "ArrowLeft",
        KeyCode::ArrowRight => "ArrowRight",
        KeyCode::PageUp => "PageUp",
        KeyCode::PageDown => "PageDown",
        KeyCode::Delete => "Delete",
        KeyCode::Minus => "Minus",
        KeyCode::Equal => "Equal",
        KeyCode::BracketLeft => "BracketLeft",
        KeyCode::BracketRight => "BracketRight",
        KeyCode::Backslash => "Backslash",
        KeyCode::Semicolon => "Semicolon",
        KeyCode::Quote => "Quote",
        KeyCode::Comma => "Comma",
        KeyCode::Period => "Period",
        KeyCode::Slash => "Slash",
        KeyCode::Backquote => "Backquote",
        other => keycode_display(other),
    }
}

fn parse_keycode_token(s: &str) -> Option<KeyCode> {
    RECORDABLE_KEYS
        .iter()
        .copied()
        .find(|&k| keycode_token(k).eq_ignore_ascii_case(s))
}
