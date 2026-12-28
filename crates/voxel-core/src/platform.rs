use crate::scanner::Category;
use bevy::prelude::Resource;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalKind {
    Primary,
    Secondary,
    Modern,
}

#[derive(Debug, Clone)]
pub struct SymlinkInspection {
    pub is_dir_link: bool,
    pub is_broken: bool,
    pub kind_label: &'static str,
    pub target_display: String,
    pub target_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct VirtualMountEntry {
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub source: String,
    pub badge: String,
}

#[derive(Debug, Clone, Default)]
pub struct RustyFilesLiveState {
    /// True when RustyFiles `Settings > Advanced > "Let scripts read the open folders"` is ON and `--state` returned live JSON
    pub state_api_live: bool,
    pub left_pane: Option<PathBuf>,
    pub right_pane: Option<PathBuf>,
    /// 0 = left/single pane active, 1 = right pane active
    pub active_pane: u8,
    pub tabs: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct RustyFilesRecentFolder {
    pub path: PathBuf,
    pub last_ms: u64,
    pub count: u64,
}

#[derive(Debug, Clone)]
pub struct FerryPeer {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone)]
pub struct RustyFilesTagDef {
    pub id: u32,
    pub name: String,
    pub rgb: [u8; 3],
}

#[derive(Debug, Clone, Default)]
pub struct RustyFilesTagStore {
    pub defs: Vec<RustyFilesTagDef>,
    /// Map of normalized lowercase forward-slash path -> list of tag IDs
    pub items: std::collections::HashMap<String, Vec<u32>>,
}

impl RustyFilesTagStore {
    pub fn normalize_key(path: &Path) -> String {
        let mut s = path.to_string_lossy().replace('\\', "/");
        if let Some(stripped) = s.strip_prefix("//?/") {
            s = stripped.to_string();
        }
        s.trim_end_matches('/').to_ascii_lowercase()
    }

    pub fn tags_for_path(&self, path: &Path) -> Vec<&RustyFilesTagDef> {
        let key = Self::normalize_key(path);
        let Some(ids) = self.items.get(&key) else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|&id| self.defs.iter().find(|d| d.id == id))
            .collect()
    }

    pub fn has_tag(&self, path: &Path, tag_id: u32) -> bool {
        let key = Self::normalize_key(path);
        self.items
            .get(&key)
            .map_or(false, |ids| ids.contains(&tag_id))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FolderProperties {
    pub read_only: bool,
    pub hidden: bool,
    pub system: bool,
    pub archive_attr: bool,
}

#[derive(Debug, Clone)]
pub enum VirtualFolderSpec {
    /// Linux FUSE overlay merging multiple directories into one virtual folder (fuse-overlayfs)
    FuseOverlay {
        mount_point: PathBuf,
        sources: Vec<PathBuf>,
    },
    /// Linux FUSE user-space bind mount (bindfs)
    FuseBind {
        mount_point: PathBuf,
        source: PathBuf,
    },
    /// Linux virtio-fs host share mount (mount -t virtiofs <tag> <mount_point>)
    VirtioFs {
        mount_point: PathBuf,
        tag: String,
    },
    /// OpenAI MCPFS over Linux FUSE (`mcpfs-fusefs mount <server_url> <mount_point>`)
    McpfsFuse {
        mount_point: PathBuf,
        server_url: String,
    },
    /// OpenAI MCPFS over Linux virtio-fs (`mount -t virtiofs <tag> <mount_point>`)
    McpfsVirtioFs {
        mount_point: PathBuf,
        tag: String,
    },
    /// Windows native MCP filesystem via Xopoko/mcpmount + WinFsp 2.x (`mcpmount.exe mount ...`)
    McpmountWinFsp {
        mount_point: PathBuf,
        server_name: String,
        server_target: String,
        server_args: Vec<String>,
        is_remote_url: bool,
    },
    /// User-space virtual folder populated with symlinks to chosen source folders/files
    SymlinkCollection {
        folder_path: PathBuf,
        targets: Vec<PathBuf>,
    },
}

pub trait PlatformAdapter: Send + Sync + 'static {
    fn os_name(&self) -> &'static str;
    fn default_root(&self) -> PathBuf;
    fn config_dir(&self) -> PathBuf;
    fn quick_root_presets(&self) -> Vec<(String, PathBuf)>;

    /// Returns candidate font paths for (sans, sans_bold, mono, mono_bold)
    fn font_candidates(
        &self,
    ) -> (
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    );

    /// True if path is a root drive (e.g. C:\ on Windows, / on Linux)
    fn is_root_drive(&self, path: &Path) -> bool;

    /// OS-specific extension lookup (Windows Registry HKCR on Windows, MIME helpers on Linux)
    fn lookup_os_ext_category(&self, _ext: &str) -> Option<Category> {
        None
    }

    /// Inspects whether a directory entry is a symlink (or NTFS junction on Windows)
    fn inspect_symlink(&self, path: &Path, is_symlink_hint: bool) -> Option<SymlinkInspection>;

    fn open_in_file_manager(&self, dir: &Path);
    fn reveal_file_in_file_manager(&self, file_path: &Path) {
        if let Some(parent) = file_path.parent() {
            self.open_in_file_manager(parent);
        }
    }
    fn open_file_default(&self, _path: &Path) -> Result<(), String> {
        Err("Opening files is not supported on this platform".to_string())
    }
    fn open_file_in_editor(&self, path: &Path) -> Result<(), String> {
        self.open_file_default(path)
    }
    fn copy_to_clipboard(&self, text: &str);
    fn spawn_folder_picker(&self, initial_dir: PathBuf, tx: Sender<PathBuf>);

    /// RustyFiles integration (auto-detected on machines where RustyFiles is installed)
    fn rustyfiles_path(&self) -> Option<PathBuf> {
        None
    }
    fn rustyfiles_directlook_path(&self) -> Option<PathBuf> {
        None
    }
    fn rustyfiles_inalterm_path(&self) -> Option<PathBuf> {
        None
    }
    fn open_in_rustyfiles(&self, _path: &Path) -> Result<(), String> {
        Err("RustyFiles was not found on this machine".to_string())
    }
    fn reveal_file_in_rustyfiles(&self, _file_path: &Path) -> Result<(), String> {
        Err("RustyFiles was not found on this machine".to_string())
    }
    fn preview_in_directlook(&self, _files: &[PathBuf]) -> Result<(), String> {
        Err("RustyFiles DirectLook was not found on this machine".to_string())
    }
    fn convert_with_rustyfiles(
        &self,
        _files: &[PathBuf],
        _target_format: &str,
        result_tx: Sender<(String, bool)>,
    ) {
        let _ = result_tx.send(("RustyFiles was not found on this machine".to_string(), true));
    }
    fn rustyfiles_recent_folders(&self, _limit: usize) -> Vec<RustyFilesRecentFolder> {
        Vec::new()
    }
    fn rustyfiles_active_folder(&self) -> Option<PathBuf> {
        None
    }
    fn rustyfiles_live_state(&self) -> RustyFilesLiveState {
        RustyFilesLiveState::default()
    }
    fn is_rustyfiles_running(&self) -> bool {
        false
    }
    fn sync_folder_to_rustyfiles(&self, path: &Path) -> Result<(), String> {
        self.open_in_rustyfiles(path)
    }
    fn rustyfiles_accent_color(&self) -> Option<[u8; 3]> {
        None
    }
    fn rustyfiles_hyperdownload_path(&self) -> Option<PathBuf> {
        None
    }
    fn rustyfiles_hypertask_path(&self) -> Option<PathBuf> {
        None
    }
    fn launch_hyperdownload(&self) -> Result<(), String> {
        Err("HyperDownload add-on was not found".to_string())
    }
    fn launch_hypertask(&self) -> Result<(), String> {
        Err("HyperTask add-on was not found".to_string())
    }
    fn launch_rustyfiles_snip(&self) -> Result<(), String> {
        Err("RustyFiles was not found on this machine".to_string())
    }
    fn rustyfiles_dialog_folders(&self) -> Vec<(String, PathBuf)> {
        Vec::new()
    }
    fn rustyfiles_ferry_peers(&self) -> Vec<FerryPeer> {
        Vec::new()
    }
    fn open_inalterm(&self, _dir: &Path, _as_admin: bool) -> Result<(), String> {
        Err("RustyFiles Inalterm addon was not found on this machine".to_string())
    }
    fn is_installed_as_rustyfiles_addon(&self) -> bool {
        false
    }
    fn install_as_rustyfiles_addon(&self) -> Result<String, String> {
        Err("RustyFiles add-on installation is supported on Windows".to_string())
    }
    fn uninstall_rustyfiles_addon(&self) -> Result<String, String> {
        Err("RustyFiles add-on removal is supported on Windows".to_string())
    }
    /// Two-way RustyFiles Color Tags (`%APPDATA%\RustyFiles\tags.json`)
    fn rustyfiles_tags(&self) -> RustyFilesTagStore {
        RustyFilesTagStore::default()
    }
    fn set_rustyfiles_tag(&self, _path: &Path, _tag_id: u32, _enable: bool) -> Result<String, String> {
        Err("RustyFiles color tags are supported on Windows".to_string())
    }
    /// One-click enable `state_api = true` in RustyFiles `settings.toml` (with `.bak` backup)
    fn enable_rustyfiles_state_api(&self) -> Result<String, String> {
        Err("RustyFiles State API configuration is supported on Windows".to_string())
    }

    /// Folder properties editing (Read-only, Hidden, System, Archive attributes)
    fn get_folder_properties(&self, path: &Path) -> FolderProperties {
        let ro = std::fs::metadata(path)
            .map(|m| m.permissions().readonly())
            .unwrap_or(false);
        let hidden = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.starts_with('.'))
            .unwrap_or(false);
        FolderProperties {
            read_only: ro,
            hidden,
            system: false,
            archive_attr: false,
        }
    }
    fn set_folder_properties(
        &self,
        path: &Path,
        props: FolderProperties,
    ) -> Result<String, String> {
        let mut perms = std::fs::metadata(path)
            .map_err(|e| format!("Could not read metadata: {e}"))?
            .permissions();
        perms.set_readonly(props.read_only);
        std::fs::set_permissions(path, perms)
            .map_err(|e| format!("Could not update permissions: {e}"))?;
        Ok("Updated folder properties".to_string())
    }

    /// Archive / Compressed Folder operations (Extract, Compress, List non-ZIP archives)
    fn extract_archive(
        &self,
        _archive_path: &Path,
        _dest_dir: &Path,
        result_tx: Sender<(String, bool)>,
    ) {
        let _ = result_tx.send(("Archive extraction is not configured on this OS".into(), true));
    }
    fn compress_folder_to_zip(
        &self,
        _folder_path: &Path,
        _dest_zip: &Path,
        result_tx: Sender<(String, bool)>,
    ) {
        let _ = result_tx.send(("Folder compression is not configured on this OS".into(), true));
    }
    fn list_archive_entries_fallback(&self, _archive_path: &Path) -> Vec<(String, u64, bool)> {
        Vec::new()
    }

    /// Optional two-way shell context menu ("Open in VEXPL" right-click in RustyFiles & Explorer)
    fn supports_context_menu_integration(&self) -> bool {
        false
    }
    fn is_context_menu_registered(&self) -> bool {
        false
    }
    fn register_context_menu(&self) -> Result<String, String> {
        Err("Context menu integration is not supported on this OS".to_string())
    }
    fn unregister_context_menu(&self) -> Result<String, String> {
        Err("Context menu integration is not supported on this OS".to_string())
    }

    /// Labels for (Primary, Secondary, Modern) terminals in the Terminal menu
    fn terminal_labels(&self) -> (&'static str, &'static str, &'static str);
    fn open_terminal(&self, dir: &Path, kind: TerminalKind, as_admin: bool);
    /// Opens an interactive terminal inside `dir` and executes `command` (e.g. an AI agent CLI or MCPFS tool script)
    fn open_terminal_with_command(&self, dir: &Path, _command: &str) -> Result<(), String> {
        self.open_terminal(dir, TerminalKind::Modern, false);
        Ok(())
    }

    /// Whether this OS supports FUSE / virtio-fs Virtual Folders
    fn supports_virtual_folders(&self) -> bool {
        false
    }
    fn list_virtual_mounts(&self) -> Vec<VirtualMountEntry> {
        Vec::new()
    }
    fn detect_mount_badge(&self, _path: &Path) -> Option<String> {
        None
    }
    fn create_virtual_folder(&self, _spec: VirtualFolderSpec) -> Result<String, String> {
        Err("Virtual folders (FUSE / virtio-fs) are available in VEXPL for Linux".to_string())
    }
    fn unmount_virtual_folder(&self, _mount_point: &Path) -> Result<String, String> {
        Err("Virtual folders (FUSE / virtio-fs) are available in VEXPL for Linux".to_string())
    }
}

#[derive(Resource, Clone)]
pub struct PlatformHandle(pub Arc<dyn PlatformAdapter>);
