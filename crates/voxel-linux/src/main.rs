mod virtual_fs;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::{Duration, Instant};
use voxel_core::classifier::map_mime_str;
use voxel_core::platform::{
    FolderProperties, PlatformAdapter, SymlinkInspection, TerminalKind, VirtualFolderSpec,
    VirtualMountEntry,
};
use voxel_core::scanner::Category;

struct LinuxPlatform {
    mounts_cache: RwLock<(Instant, Vec<VirtualMountEntry>)>,
}

impl LinuxPlatform {
    fn new() -> Self {
        let initial = virtual_fs::read_virtual_mounts();
        Self {
            mounts_cache: RwLock::new((Instant::now(), initial)),
        }
    }

    fn cached_mounts(&self) -> Vec<VirtualMountEntry> {
        if let Ok(guard) = self.mounts_cache.read() {
            if guard.0.elapsed() < Duration::from_secs(3) {
                return guard.1.clone();
            }
        }
        let fresh = virtual_fs::read_virtual_mounts();
        if let Ok(mut guard) = self.mounts_cache.write() {
            *guard = (Instant::now(), fresh.clone());
        }
        fresh
    }
}

impl PlatformAdapter for LinuxPlatform {
    fn os_name(&self) -> &'static str {
        "Linux"
    }

    fn default_root(&self) -> PathBuf {
        if let Ok(home) = std::env::var("HOME") {
            let hp = PathBuf::from(&home);
            let docs = hp.join("Documents");
            if docs.exists() && docs.is_dir() {
                return docs;
            }
            if hp.exists() && hp.is_dir() {
                return hp;
            }
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    }

    fn config_dir(&self) -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("voxel-explorer");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".config").join("voxel-explorer");
        }
        PathBuf::from(".voxel-explorer")
    }

    fn quick_root_presets(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        if let Ok(home) = std::env::var("HOME") {
            let hp = PathBuf::from(&home);
            for (label, sub) in [
                ("Documents", "Documents"),
                ("Desktop", "Desktop"),
                ("Downloads", "Downloads"),
                ("Pictures", "Pictures"),
            ] {
                let p = hp.join(sub);
                if p.exists() && p.is_dir() {
                    out.push((label.to_string(), p));
                }
            }
            if hp.exists() && hp.is_dir() {
                out.push(("Home (~)".to_string(), hp));
            }
        }
        let mnt = PathBuf::from("/mnt");
        if mnt.exists() && mnt.is_dir() {
            out.push(("/mnt".to_string(), mnt));
        }
        out
    }

    fn font_candidates(
        &self,
    ) -> (
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    ) {
        (
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
                "/mnt/c/Windows/Fonts/segoeui.ttf",
            ],
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
                "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
                "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
                "/mnt/c/Windows/Fonts/segoeuib.ttf",
            ],
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
                "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
                "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
                "/mnt/c/Windows/Fonts/consola.ttf",
            ],
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationMono-Bold.ttf",
                "/usr/share/fonts/truetype/ubuntu/UbuntuMono-B.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono-Bold.ttf",
                "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono-Bold.ttf",
                "/mnt/c/Windows/Fonts/consolab.ttf",
            ],
        )
    }

    fn is_root_drive(&self, path: &Path) -> bool {
        let s = path.to_string_lossy();
        let trimmed = s.trim_end_matches('/');
        if trimmed.is_empty() || trimmed == "/" || trimmed == "/mnt" || trimmed == "/media" {
            return true;
        }
        // WSL Windows drive mounts (e.g. /mnt/c, /mnt/d) are full OS drives over slow 9p!
        if let Some(rest) = trimmed.strip_prefix("/mnt/") {
            if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_alphabetic()) {
                return true;
            }
        }
        false
    }

    /// Queries Linux freedesktop shared-mime-info (`/usr/share/mime/globs2`) when available
    fn lookup_os_ext_category(&self, ext: &str) -> Option<Category> {
        let globs = fs::read_to_string("/usr/share/mime/globs2").ok()?;
        let suffix = format!(":*.{ext}");
        for line in globs.lines() {
            if line.ends_with(&suffix) {
                let mut parts = line.split(':');
                let _weight = parts.next();
                if let Some(mime) = parts.next() {
                    if let Some(cat) = map_mime_str(mime) {
                        return Some(cat);
                    }
                }
            }
        }
        None
    }

    /// Detects Linux POSIX File Symlinks, Directory Symlinks, and Broken Symlinks safely!
    fn inspect_symlink(&self, path: &Path, is_symlink_hint: bool) -> Option<SymlinkInspection> {
        if !is_symlink_hint {
            let meta = fs::symlink_metadata(path).ok()?;
            if !meta.file_type().is_symlink() {
                return None;
            }
        }

        let read_target = fs::read_link(path).ok();
        let resolved_meta = fs::metadata(path).ok();
        let is_broken = resolved_meta.is_none();
        let is_dir_link = resolved_meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);

        let target_path = read_target.as_ref().map(|raw| {
            if raw.is_absolute() {
                raw.clone()
            } else {
                path.parent().map(|p| p.join(raw)).unwrap_or_else(|| raw.clone())
            }
        });
        let target_display = read_target
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "(unresolved symlink)".to_string());

        Some(SymlinkInspection {
            is_dir_link,
            is_broken,
            kind_label: "Symlink",
            target_display,
            target_path,
        })
    }

    fn open_in_file_manager(&self, dir: &Path) {
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }

    fn open_file_default(&self, path: &Path) -> Result<(), String> {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }

    fn open_file_in_editor(&self, path: &Path) -> Result<(), String> {
        for var in ["VISUAL", "EDITOR"] {
            if let Ok(ed) = std::env::var(var) {
                let ed = ed.trim().to_string();
                if !ed.is_empty() && Command::new(&ed).arg(path).spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        for cand in ["code", "gedit", "kate", "mousepad", "xed", "xdg-open"] {
            if Command::new(cand).arg(path).spawn().is_ok() {
                return Ok(());
            }
        }
        Err("Could not launch an editor on Linux".to_string())
    }

    fn get_folder_properties(&self, path: &Path) -> FolderProperties {
        let ro = fs::metadata(path)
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
        let mut perms = fs::metadata(path)
            .map_err(|e| format!("Could not read metadata: {e}"))?
            .permissions();
        perms.set_readonly(props.read_only);
        fs::set_permissions(path, perms)
            .map_err(|e| format!("Could not update POSIX permissions: {e}"))?;
        Ok(format!("Updated POSIX permissions on {}", path.display()))
    }

    fn extract_archive(
        &self,
        archive_path: &Path,
        dest_dir: &Path,
        result_tx: Sender<(String, bool)>,
    ) {
        let arch = archive_path.to_path_buf();
        let dest = dest_dir.to_path_buf();
        thread::spawn(move || {
            if let Err(e) = fs::create_dir_all(&dest) {
                let _ = result_tx.send((format!("Failed to create extract folder: {e}"), true));
                return;
            }
            let name = arch
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "archive".to_string());
            let lower = name.to_ascii_lowercase();
            let res = if lower.ends_with(".zip") {
                Command::new("unzip")
                    .args(["-o", &arch.to_string_lossy(), "-d", &dest.to_string_lossy()])
                    .output()
                    .or_else(|_| {
                        Command::new("bsdtar")
                            .args(["-xf", &arch.to_string_lossy(), "-C", &dest.to_string_lossy()])
                            .output()
                    })
            } else if lower.ends_with(".7z") {
                Command::new("7z")
                    .args(["x", "-y", &format!("-o{}", dest.display()), &arch.to_string_lossy()])
                    .output()
            } else {
                Command::new("tar")
                    .args(["-xf", &arch.to_string_lossy(), "-C", &dest.to_string_lossy()])
                    .output()
            };
            match res {
                Ok(o) if o.status.success() => {
                    let _ = result_tx.send((
                        format!("📦 Extracted '{name}' → {}", dest.display()),
                        false,
                    ));
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    let _ = result_tx.send((
                        format!("Extract failed for '{name}': {err}"),
                        true,
                    ));
                }
                Err(e) => {
                    let _ = result_tx.send((format!("Extract tool unavailable: {e}"), true));
                }
            }
        });
    }

    fn compress_folder_to_zip(
        &self,
        folder_path: &Path,
        dest_zip: &Path,
        result_tx: Sender<(String, bool)>,
    ) {
        let src = folder_path.to_path_buf();
        let dst = dest_zip.to_path_buf();
        thread::spawn(move || {
            let folder_name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "folder".to_string());
            let parent = src.parent().unwrap_or(&src);
            let out = Command::new("zip")
                .current_dir(parent)
                .args(["-r", &dst.to_string_lossy(), &folder_name])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    let zname = dst
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "archive.zip".to_string());
                    let _ = result_tx.send((format!("📦 Compressed '{folder_name}' → {zname}"), false));
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    let _ = result_tx.send((format!("Compress failed: {err}"), true));
                }
                Err(e) => {
                    let _ = result_tx.send((format!("Install `zip` on Linux to compress: {e}"), true));
                }
            }
        });
    }

    fn list_archive_entries_fallback(&self, archive_path: &Path) -> Vec<(String, u64, bool)> {
        let Ok(out) = Command::new("tar")
            .args(["-tf", &archive_path.to_string_lossy()])
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .take(500)
            .filter_map(|line| {
                let norm = line.trim().replace('\\', "/");
                let is_dir = norm.ends_with('/');
                let clean = norm.trim_matches('/').to_string();
                if clean.is_empty() {
                    None
                } else {
                    Some((clean, 0, is_dir))
                }
            })
            .collect()
    }

    fn copy_to_clipboard(&self, text: &str) {
        let candidates: &[(&str, &[&str])] = &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ];
        for (bin, args) in candidates {
            if let Ok(mut child) = Command::new(bin)
                .args(*args)
                .stdin(Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = child.wait();
                return;
            }
        }
    }

    fn spawn_folder_picker(&self, initial_dir: PathBuf, tx: Sender<PathBuf>) {
        thread::spawn(move || {
            let init_str = format!("{}/", initial_dir.to_string_lossy().trim_end_matches('/'));
            let picked = Command::new("zenity")
                .args([
                    "--file-selection",
                    "--directory",
                    "--title=Select Parent / Root Folder",
                    &format!("--filename={init_str}"),
                ])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    Command::new("kdialog")
                        .args(["--getexistingdirectory", &init_str])
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                        .filter(|s| !s.is_empty())
                });

            if let Some(p) = picked {
                let _ = tx.send(PathBuf::from(p));
            } else {
                let _ = tx.send(PathBuf::new());
            }
        });
    }

    fn terminal_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("System Terminal", "Bash Shell", "Modern Terminal (kitty/alacritty)")
    }

    fn open_terminal(&self, dir: &Path, kind: TerminalKind, as_admin: bool) {
        let dir_s = dir.to_string_lossy().to_string();
        let shell_cmd = if as_admin {
            format!("cd '{}' && sudo -i", dir_s.replace('\'', "'\\''"))
        } else {
            format!("cd '{}' && exec $SHELL", dir_s.replace('\'', "'\\''"))
        };

        let candidates: &[&str] = match kind {
            TerminalKind::Primary => &[
                "x-terminal-emulator",
                "gnome-terminal",
                "konsole",
                "xfce4-terminal",
                "xterm",
            ],
            TerminalKind::Secondary => &["xterm", "gnome-terminal", "konsole", "x-terminal-emulator"],
            TerminalKind::Modern => &["kitty", "alacritty", "wezterm", "konsole", "gnome-terminal"],
        };

        for term in candidates {
            let res = match *term {
                "gnome-terminal" => Command::new(term)
                    .args(["--working-directory", &dir_s, "--", "bash", "-lc", &shell_cmd])
                    .spawn(),
                "konsole" => Command::new(term)
                    .args(["--workdir", &dir_s, "-e", "bash", "-lc", &shell_cmd])
                    .spawn(),
                "kitty" | "alacritty" => Command::new(term)
                    .args(["--working-directory", &dir_s, "-e", "bash", "-lc", &shell_cmd])
                    .spawn(),
                _ => Command::new(term)
                    .args(["-e", "bash", "-lc", &shell_cmd])
                    .spawn(),
            };
            if res.is_ok() {
                return;
            }
        }
    }

    fn open_terminal_with_command(&self, dir: &Path, command: &str) -> Result<(), String> {
        let dir_s = dir.to_string_lossy().to_string();
        let shell_cmd = format!(
            "cd '{}' && {}; echo ''; exec $SHELL",
            dir_s.replace('\'', "'\\''"),
            command
        );
        let candidates = [
            "x-terminal-emulator",
            "gnome-terminal",
            "konsole",
            "kitty",
            "alacritty",
            "xfce4-terminal",
            "xterm",
        ];
        for term in candidates {
            let res = match term {
                "gnome-terminal" => Command::new(term)
                    .args(["--working-directory", &dir_s, "--", "bash", "-lc", &shell_cmd])
                    .spawn(),
                "konsole" => Command::new(term)
                    .args(["--workdir", &dir_s, "-e", "bash", "-lc", &shell_cmd])
                    .spawn(),
                "kitty" | "alacritty" => Command::new(term)
                    .args(["--working-directory", &dir_s, "-e", "bash", "-lc", &shell_cmd])
                    .spawn(),
                _ => Command::new(term)
                    .args(["-e", "bash", "-lc", &shell_cmd])
                    .spawn(),
            };
            if res.is_ok() {
                return Ok(());
            }
        }
        Err("No supported Linux terminal emulator found".to_string())
    }

    fn supports_virtual_folders(&self) -> bool {
        true
    }

    fn list_virtual_mounts(&self) -> Vec<VirtualMountEntry> {
        let fresh = virtual_fs::read_virtual_mounts();
        if let Ok(mut guard) = self.mounts_cache.write() {
            *guard = (Instant::now(), fresh.clone());
        }
        fresh
    }

    fn detect_mount_badge(&self, path: &Path) -> Option<String> {
        let mounts = self.cached_mounts();
        virtual_fs::detect_mount_badge(path, &mounts)
    }

    fn create_virtual_folder(&self, spec: VirtualFolderSpec) -> Result<String, String> {
        virtual_fs::create_virtual_folder(spec)
    }

    fn unmount_virtual_folder(&self, mount_point: &Path) -> Result<String, String> {
        virtual_fs::unmount_virtual_folder(mount_point)
    }
}

fn main() {
    let cli_args: Vec<String> = std::env::args().collect();
    if cli_args.iter().any(|a| a == "--version" || a == "-V") {
        println!("VEXPL {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if cli_args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "VEXPL {} — 3D Voxel File Explorer & AI Workspace Viewer\n\n\
             Usage:\n\
               vexpl [path] [OPTIONS]\n\n\
             Options:\n\
               -V, --version          Print version and exit\n\
               -h, --help             Print this help message and exit\n\
               --safe-mode            Launch with safe recovery defaults and software rendering\n\
               --software-render      Force Mesa software rendering (LIBGL_ALWAYS_SOFTWARE=1)\n\
               --hardware-gpu         Clear saved software-render fallback and use hardware GPU\n\
               --revert-settings      Revert to previous saved settings snapshot\n\
               --factory-reset        Reset settings to defaults (preserves Secrets Vault)",
            env!("CARGO_PKG_VERSION")
        );
        return;
    }

    // Under WSLg multi-monitor X11, mismatched XRandR physical sizes (e.g. 0mm vs 355x200mm)
    // cause winit X11 to apply a ~1.417x scale transition on startup and shrink the 1596x890 window
    // down to 1127x628. Pinning WINIT_X11_SCALE_FACTOR=1 (and preferring X11 over Wayland under WSLg)
    // keeps the Linux window at full 1596x890 and centered cleanly before Bevy/winit initializes.
    if std::env::var_os("WSL_DISTRO_NAME").is_some() {
        if std::env::var_os("DISPLAY").is_some() {
            std::env::remove_var("WAYLAND_DISPLAY");
        }
        if std::env::var_os("WINIT_X11_SCALE_FACTOR").is_none() {
            std::env::set_var("WINIT_X11_SCALE_FACTOR", "1");
        }
    }

    // Self-healing legacy GPU fallback for older Linux OpenGL 3.3 drivers (e.g. NVIDIA NVA8/nouveau,
    // Intel HD 3000/4000, older Mesa without GL_EXT_texture_shadow_lod):
    // If `--software-render` / `--safe-mode` is passed, OR if the previous boot crashed during GPU init
    // (leaving `.vexpl_booting` behind), enable Mesa llvmpipe software rendering and remember it so
    // desktop icon launches work reliably on that machine going forward.
    let platform = LinuxPlatform::new();
    let cfg_dir = platform.config_dir();
    let sw_marker = cfg_dir.join(".vexpl_software_gpu");
    let boot_sentinel = voxel_core::settings::AppSettings::boot_sentinel_path(&cfg_dir);
    let force_hw = cli_args.iter().any(|a| a == "--hardware-gpu");
    let force_sw = cli_args
        .iter()
        .any(|a| a == "--software-render" || a == "--safe-mode");
    let factory_reset = cli_args
        .iter()
        .any(|a| a == "--factory-reset" || a == "--reset");

    if force_hw || factory_reset {
        let _ = fs::remove_file(&sw_marker);
    } else if force_sw || boot_sentinel.is_file() || sw_marker.is_file() {
        if boot_sentinel.is_file() && !sw_marker.is_file() {
            let _ = fs::create_dir_all(&cfg_dir);
            let _ = fs::write(&sw_marker, "auto-enabled after GPU startup crash\n");
        }
        if std::env::var_os("LIBGL_ALWAYS_SOFTWARE").is_none() {
            std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
        }
    }

    voxel_core::run_app(Arc::new(platform));
}
