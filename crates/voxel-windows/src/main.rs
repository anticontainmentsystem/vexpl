#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use voxel_core::classifier::map_mime_str;
use voxel_core::integrations::{detect_mcpmount_binary, detect_winfsp_installed};
use voxel_core::platform::{
    FerryPeer, FolderProperties, PlatformAdapter, RustyFilesLiveState, RustyFilesRecentFolder,
    RustyFilesTagDef, RustyFilesTagStore, SymlinkInspection, TerminalKind, VirtualFolderSpec,
    VirtualMountEntry,
};
use voxel_core::scanner::Category;
use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FILE_ATTRIBUTE_READONLY: u32 = 0x0000_0001;
const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0000_0004;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
const FILE_ATTRIBUTE_ARCHIVE: u32 = 0x0000_0020;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

struct ActiveMcpMount {
    pid: u32,
    mount_point: PathBuf,
    source_desc: String,
    mcpmount_exe: PathBuf,
    child: Child,
}

struct WindowsPlatform {
    mcpmount_sessions: Mutex<Vec<ActiveMcpMount>>,
}

impl WindowsPlatform {
    fn new() -> Self {
        Self {
            mcpmount_sessions: Mutex::new(Vec::new()),
        }
    }
}

impl Drop for WindowsPlatform {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.mcpmount_sessions.lock() {
            for mut s in guard.drain(..) {
                let _ = Command::new(&s.mcpmount_exe)
                    .args(["unmount", &s.pid.to_string()])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
                let _ = s.child.kill();
                let _ = s.child.wait();
            }
        }
    }
}

impl PlatformAdapter for WindowsPlatform {
    fn os_name(&self) -> &'static str {
        "Windows"
    }

    fn default_root(&self) -> PathBuf {
        if let Ok(home) = std::env::var("USERPROFILE") {
            let hp = PathBuf::from(&home);
            let docs = hp.join("Documents");
            if docs.exists() && docs.is_dir() {
                return docs;
            }
            if hp.exists() && hp.is_dir() {
                return hp;
            }
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(r"C:\"))
    }

    fn config_dir(&self) -> PathBuf {
        if let Ok(appdata) = std::env::var("APPDATA") {
            PathBuf::from(appdata).join("VoxelExplorer")
        } else {
            PathBuf::from("VoxelExplorer")
        }
    }

    fn quick_root_presets(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        let push_unique = |list: &mut Vec<(String, PathBuf)>, label: &str, p: PathBuf| {
            if p.exists()
                && p.is_dir()
                && !list
                    .iter()
                    .any(|(_, existing)| existing.as_os_str().eq_ignore_ascii_case(p.as_os_str()))
            {
                list.push((label.to_string(), p));
            }
        };
        if let Ok(home) = std::env::var("USERPROFILE") {
            let hp = PathBuf::from(&home);
            let onedrive = std::env::var("OneDrive").ok().map(PathBuf::from);
            for (label, sub) in [
                ("Documents", "Documents"),
                ("Desktop", "Desktop"),
                ("Downloads", "Downloads"),
                ("Pictures", "Pictures"),
            ] {
                let direct = hp.join(sub);
                if direct.exists() && direct.is_dir() {
                    push_unique(&mut out, label, direct);
                } else if let Some(ref od) = onedrive {
                    push_unique(&mut out, label, od.join(sub));
                }
            }
            push_unique(&mut out, "Home Folder", hp);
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
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\arial.ttf",
                r"C:\Windows\Fonts\calibri.ttf",
            ],
            &[
                r"C:\Windows\Fonts\segoeuib.ttf",
                r"C:\Windows\Fonts\arialbd.ttf",
                r"C:\Windows\Fonts\calibrib.ttf",
            ],
            &[
                r"C:\Windows\Fonts\consola.ttf",
                r"C:\Windows\Fonts\lucon.ttf",
                r"C:\Windows\Fonts\cour.ttf",
            ],
            &[
                r"C:\Windows\Fonts\consolab.ttf",
                r"C:\Windows\Fonts\courbd.ttf",
            ],
        )
    }

    fn is_root_drive(&self, path: &Path) -> bool {
        let mut has_normal = false;
        let mut has_prefix_or_root = false;
        for comp in path.components() {
            match comp {
                Component::Prefix(_) | Component::RootDir => has_prefix_or_root = true,
                Component::Normal(_) => has_normal = true,
                _ => {}
            }
        }
        has_prefix_or_root && !has_normal
    }

    fn lookup_os_ext_category(&self, ext: &str) -> Option<Category> {
        let hkcr = RegKey::predef(HKEY_CLASSES_ROOT);
        let subkey_name = format!(".{ext}");
        let sub = hkcr.open_subkey(&subkey_name).ok()?;

        if let Ok(perceived) = sub.get_value::<String, _>("PerceivedType") {
            match perceived.trim().to_ascii_lowercase().as_str() {
                "image" => return Some(Category::Images),
                "video" | "audio" => return Some(Category::Media),
                "document" | "text" => return Some(Category::Docs),
                "compressed" => return Some(Category::Archives),
                "system" | "application" => return Some(Category::Binaries),
                _ => {}
            }
        }

        if let Ok(content_type) = sub.get_value::<String, _>("Content Type") {
            if let Some(c) = map_mime_str(&content_type.to_ascii_lowercase()) {
                return Some(c);
            }
        }
        None
    }

    /// Detects Windows File Symlinks, Directory Symlinks, and NTFS Junctions safely!
    fn inspect_symlink(&self, path: &Path, is_symlink_hint: bool) -> Option<SymlinkInspection> {
        let sym_meta = fs::symlink_metadata(path).ok()?;
        let attrs = sym_meta.file_attributes();
        let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0;

        if !is_symlink_hint && !is_reparse {
            return None;
        }

        // Ignore OneDrive / Windows cloud placeholder reparse points unless read_link succeeds
        let read_target = fs::read_link(path).ok();
        if !is_symlink_hint && read_target.is_none() {
            return None;
        }

        let resolved_meta = fs::metadata(path).ok();
        let is_broken = resolved_meta.is_none();
        let is_dir_link = resolved_meta
            .as_ref()
            .map(|m| m.is_dir())
            .unwrap_or((attrs & FILE_ATTRIBUTE_DIRECTORY) != 0);

        // Distinguish NTFS Junction vs Symlink
        let kind_label = if !is_symlink_hint && is_reparse && is_dir_link {
            "Junction"
        } else {
            "Symlink"
        };

        let target_path = read_target.as_ref().map(|raw| {
            let abs = if raw.is_absolute() {
                raw.clone()
            } else {
                path.parent().map(|p| p.join(raw)).unwrap_or_else(|| raw.clone())
            };
            strip_win_verbatim(&abs)
        });

        let target_display = target_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "(unresolved link)".to_string());

        Some(SymlinkInspection {
            is_dir_link,
            is_broken,
            kind_label,
            target_display,
            target_path,
        })
    }

    fn open_in_file_manager(&self, dir: &Path) {
        let _ = Command::new("explorer.exe").arg(dir).spawn();
    }

    fn reveal_file_in_file_manager(&self, file_path: &Path) {
        let arg = format!("/select,{}", file_path.to_string_lossy());
        let _ = Command::new("explorer.exe").arg(arg).spawn();
    }

    fn open_file_default(&self, path: &Path) -> Result<(), String> {
        let p = path.to_string_lossy().to_string();
        Command::new("cmd.exe")
            .args(["/C", "start", "", &p])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }

    fn open_file_in_editor(&self, path: &Path) -> Result<(), String> {
        // Prefer user's Notepad++ or standard Windows Notepad (never forces VS Code install)
        let candidates = [
            PathBuf::from(r"C:\Program Files\Notepad++\notepad++.exe"),
            PathBuf::from(r"C:\Program Files (x86)\Notepad++\notepad++.exe"),
        ];
        for cand in candidates {
            if cand.is_file() && Command::new(&cand).arg(path).spawn().is_ok() {
                return Ok(());
            }
        }
        Command::new("notepad.exe")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch Notepad: {e}"))?;
        Ok(())
    }

    fn rustyfiles_path(&self) -> Option<PathBuf> {
        find_rustyfiles_exe()
    }

    fn rustyfiles_directlook_path(&self) -> Option<PathBuf> {
        find_directlook_exe()
    }

    fn rustyfiles_inalterm_path(&self) -> Option<PathBuf> {
        find_inalterm_exe()
    }

    fn open_in_rustyfiles(&self, path: &Path) -> Result<(), String> {
        let exe = find_rustyfiles_exe()
            .ok_or_else(|| "RustyFiles was not found on this machine".to_string())?;
        Command::new(&exe)
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to launch RustyFiles: {e}"))?;
        Ok(())
    }

    fn reveal_file_in_rustyfiles(&self, file_path: &Path) -> Result<(), String> {
        let exe = find_rustyfiles_exe()
            .ok_or_else(|| "RustyFiles was not found on this machine".to_string())?;
        let arg = format!("/select,{}", file_path.to_string_lossy());
        Command::new(&exe)
            .arg(arg)
            .spawn()
            .map_err(|e| format!("Failed to reveal file in RustyFiles: {e}"))?;
        Ok(())
    }

    fn preview_in_directlook(&self, files: &[PathBuf]) -> Result<(), String> {
        if files.is_empty() {
            return Err("Select a file to preview in DirectLook".to_string());
        }
        let exe = find_directlook_exe()
            .ok_or_else(|| "RustyFiles DirectLook (directlook.exe) was not found".to_string())?;
        let mut cmd = Command::new(&exe);
        for f in files.iter().take(2) {
            cmd.arg(f);
        }
        cmd.spawn()
            .map_err(|e| format!("Failed to launch DirectLook: {e}"))?;
        Ok(())
    }

    fn convert_with_rustyfiles(
        &self,
        files: &[PathBuf],
        target_format: &str,
        result_tx: Sender<(String, bool)>,
    ) {
        let Some(exe) = find_rustyfiles_exe() else {
            let _ = result_tx.send(("RustyFiles was not found on this machine".to_string(), true));
            return;
        };
        let files = files.to_vec();
        let fmt = target_format.trim().trim_start_matches('.').to_string();
        thread::spawn(move || {
            let mut cmd = Command::new(&exe);
            cmd.arg("convert");
            for f in &files {
                cmd.arg(f);
            }
            cmd.args(["--to", &fmt]);
            cmd.creation_flags(CREATE_NO_WINDOW);
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    let count = files.len();
                    let label = if count == 1 {
                        files[0]
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "file".to_string())
                    } else {
                        format!("{count} files")
                    };
                    let _ = result_tx.send((
                        format!("RustyFiles converted {label} → .{fmt}"),
                        false,
                    ));
                }
                Ok(out) => {
                    let err_txt = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    let out_txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let detail = if !err_txt.is_empty() {
                        err_txt
                    } else if !out_txt.is_empty() {
                        out_txt
                    } else {
                        format!("exit code {:?}", out.status.code())
                    };
                    let _ = result_tx.send((
                        format!("RustyFiles convert → .{fmt} failed: {detail}"),
                        true,
                    ));
                }
                Err(e) => {
                    let _ = result_tx.send((
                        format!("Failed to invoke rustyfiles convert: {e}"),
                        true,
                    ));
                }
            }
        });
    }

    fn rustyfiles_recent_folders(&self, limit: usize) -> Vec<RustyFilesRecentFolder> {
        read_rustyfiles_folder_history(limit)
    }

    fn rustyfiles_active_folder(&self) -> Option<PathBuf> {
        detect_rustyfiles_active_folder()
    }

    fn rustyfiles_live_state(&self) -> RustyFilesLiveState {
        read_rustyfiles_live_state(self.is_rustyfiles_running())
    }

    fn is_rustyfiles_running(&self) -> bool {
        // Fast, zero-process-spawn check: RustyFiles holds a live named pipe `\\.\pipe\rustyfiles-<user>` while running
        if let Ok(user) = std::env::var("USERNAME") {
            let pipe_path = format!(r"\\.\pipe\rustyfiles-{}", user.to_ascii_lowercase());
            if fs::metadata(&pipe_path).is_ok() {
                return true;
            }
            let pipe_raw = format!(r"\\.\pipe\rustyfiles-{user}");
            if fs::metadata(&pipe_raw).is_ok() {
                return true;
            }
        }
        false
    }

    fn sync_folder_to_rustyfiles(&self, path: &Path) -> Result<(), String> {
        let exe = find_rustyfiles_exe()
            .ok_or_else(|| "RustyFiles was not found on this machine".to_string())?;
        let clean = strip_win_verbatim(path);
        Command::new(&exe)
            .arg(&clean)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to sync folder to RustyFiles: {e}"))?;
        Ok(())
    }

    fn rustyfiles_accent_color(&self) -> Option<[u8; 3]> {
        read_rustyfiles_accent_color()
    }

    fn rustyfiles_hyperdownload_path(&self) -> Option<PathBuf> {
        find_rf_addon_exe("hyperdownload", "hyperdownload.exe")
    }

    fn rustyfiles_hypertask_path(&self) -> Option<PathBuf> {
        find_rf_addon_exe("hypertask", "hypertask.exe")
    }

    fn launch_hyperdownload(&self) -> Result<(), String> {
        let exe = find_rf_addon_exe("hyperdownload", "hyperdownload.exe")
            .ok_or_else(|| "RustyFiles HyperDownload add-on was not found".to_string())?;
        Command::new(&exe)
            .spawn()
            .map_err(|e| format!("Failed to launch HyperDownload: {e}"))?;
        Ok(())
    }

    fn launch_hypertask(&self) -> Result<(), String> {
        let exe = find_rf_addon_exe("hypertask", "hypertask.exe")
            .ok_or_else(|| "RustyFiles HyperTask add-on was not found".to_string())?;
        Command::new(&exe)
            .spawn()
            .map_err(|e| format!("Failed to launch HyperTask: {e}"))?;
        Ok(())
    }

    fn launch_rustyfiles_snip(&self) -> Result<(), String> {
        let exe = find_rustyfiles_exe()
            .ok_or_else(|| "RustyFiles was not found on this machine".to_string())?;
        Command::new(&exe)
            .arg("--snip")
            .spawn()
            .map_err(|e| format!("Failed to launch RustyFiles Snip: {e}"))?;
        Ok(())
    }

    fn rustyfiles_dialog_folders(&self) -> Vec<(String, PathBuf)> {
        read_rustyfiles_dialog_folders()
    }

    fn rustyfiles_ferry_peers(&self) -> Vec<FerryPeer> {
        read_rustyfiles_ferry_peers()
    }

    fn open_inalterm(&self, dir: &Path, as_admin: bool) -> Result<(), String> {
        let exe = find_inalterm_exe()
            .ok_or_else(|| "RustyFiles Inalterm addon was not found".to_string())?;
        let dir_clean = strip_win_verbatim(dir);
        if as_admin {
            let exe_s = exe.to_string_lossy().replace('\'', "''");
            let dir_s = dir_clean.to_string_lossy().replace('\'', "''");
            let dir_arg_s = dir_clean.to_string_lossy().replace('"', "\\\"");
            let script = format!(
                "Start-Process -FilePath '{exe_s}' -WorkingDirectory '{dir_s}' -ArgumentList @('--cwd', '\"{dir_arg_s}\"') -Verb RunAs"
            );
            Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Failed to launch Inalterm as Admin: {e}"))?;
        } else {
            Command::new(&exe)
                .arg("--cwd")
                .arg(&dir_clean)
                .current_dir(&dir_clean)
                .spawn()
                .map_err(|e| format!("Failed to launch Inalterm: {e}"))?;
        }
        Ok(())
    }

    fn is_installed_as_rustyfiles_addon(&self) -> bool {
        let has_app_path = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\App Paths\vexpl.exe")
            .is_ok();
        let has_dock_pin = std::env::var("APPDATA")
            .ok()
            .and_then(|r| fs::read_to_string(PathBuf::from(r).join("rustyfiles").join("dock-pins.json")).ok())
            .map(|raw| raw.contains("\"name\": \"VEXPL\"") || raw.contains("\"name\":\"VEXPL\""))
            .unwrap_or(false);
        has_app_path && has_dock_pin
    }

    fn install_as_rustyfiles_addon(&self) -> Result<String, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve current vexpl.exe: {e}"))?;
        let exe = strip_win_verbatim(&exe);
        let exe_s = exe.to_string_lossy().to_string();
        let exe_lower = exe_s.to_ascii_lowercase();

        // Clean up any oversized debug copy previously placed in addons\vexpl
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let old_addon = PathBuf::from(&local)
                .join("rustyfiles")
                .join("addons")
                .join("vexpl");
            if old_addon.exists() && !exe.starts_with(&old_addon) {
                let _ = fs::remove_dir_all(&old_addon);
            }
        }

        // 1. Register HKCU App Paths so typing `vexpl .` in RustyFiles's address bar works
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok((ap, _)) =
            hkcu.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\App Paths\vexpl.exe")
        {
            let _ = ap.set_value("", &exe_s);
            if let Some(parent) = exe.parent() {
                let _ = ap.set_value("Path", &parent.to_string_lossy().to_string());
            }
        }

        // 2. Register 'Open in VEXPL' right-click menu in RustyFiles & Explorer
        for (base_key, arg_token) in [
            (r"Software\Classes\Directory\shell\VEXPL", "%1"),
            (r"Software\Classes\Directory\Background\shell\VEXPL", "%V"),
        ] {
            if let Ok((key, _)) = hkcu.create_subkey(base_key) {
                let _ = key.set_value("", &"Open in VEXPL");
                let _ = key.set_value("Icon", &format!("{exe_s},0"));
                if let Ok((cmd_key, _)) = key.create_subkey("command") {
                    let _ = cmd_key.set_value("", &format!("\"{exe_s}\" \"{arg_token}\""));
                }
            }
        }

        // 3. Pin VEXPL directly into RustyFiles's Dock (`dock-pins.json`) so it appears on the Dock!
        let mut dock_added = false;
        if let Ok(roaming) = std::env::var("APPDATA") {
            let rf_roaming = PathBuf::from(roaming).join("rustyfiles");
            let dock_json = rf_roaming.join("dock-pins.json");
            if let Ok(raw) = fs::read_to_string(&dock_json) {
                if !raw.contains("\"name\": \"VEXPL\"") && !raw.contains("\"name\":\"VEXPL\"") {
                    if let Some(close_arr) = raw.rfind(']') {
                        let esc_path = exe_s.replace('\\', "\\\\").replace('"', "\\\"");
                        let esc_lower = exe_lower.replace('\\', "\\\\").replace('"', "\\\"");
                        let before = raw[..close_arr].trim_end();
                        let comma = if before.ends_with('[') { "" } else { "," };
                        let entry = format!(
                            "{comma}\n    {{\n      \"name\": \"VEXPL\",\n      \"aumid\": null,\n      \"exe\": \"{esc_lower}\",\n      \"launch\": {{\n        \"kind\": \"exe\",\n        \"path\": \"{esc_path}\",\n        \"args\": \"\"\n      }},\n      \"icon\": {{\n        \"kind\": \"file\",\n        \"path\": \"{esc_path}\"\n      }}\n    }}\n  "
                        );
                        let mut updated = String::with_capacity(raw.len() + entry.len());
                        updated.push_str(before);
                        updated.push_str(&entry);
                        updated.push_str(&raw[close_arr..]);
                        if fs::write(&dock_json, updated).is_ok() {
                            dock_added = true;
                        }
                    }
                } else {
                    dock_added = true;
                }
            }
        }

        Ok(if dock_added {
            "Integrated VEXPL with RustyFiles: Dock Pin, Right-Click 'Open in VEXPL' & `vexpl .` address bar (restart RustyFiles to refresh Dock)".to_string()
        } else {
            "Integrated VEXPL with RustyFiles: Right-Click 'Open in VEXPL' & `vexpl .` address bar".to_string()
        })
    }

    fn uninstall_rustyfiles_addon(&self) -> Result<String, String> {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let addon_root = PathBuf::from(&local)
                .join("rustyfiles")
                .join("addons")
                .join("vexpl");
            if addon_root.exists() {
                let _ = fs::remove_dir_all(&addon_root);
            }
        }
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu
            .delete_subkey_all(r"Software\Microsoft\Windows\CurrentVersion\App Paths\vexpl.exe");
        if let Ok(roaming) = std::env::var("APPDATA") {
            let rf_roaming = PathBuf::from(roaming).join("rustyfiles");
            let lnk = rf_roaming.join("dock-pins").join("VEXPL.lnk");
            let _ = fs::remove_file(lnk);
            // Remove VEXPL object from dock-pins.json cleanly
            let dock_json = rf_roaming.join("dock-pins.json");
            if let Ok(raw) = fs::read_to_string(&dock_json) {
                if let Some(name_idx) = raw.find("\"name\": \"VEXPL\"") {
                    if let Some(obj_start) = raw[..name_idx].rfind('{') {
                        // Find matching closing brace for the pin object
                        let mut depth = 0usize;
                        let mut obj_end = None;
                        for (rel_i, b) in raw[obj_start..].bytes().enumerate() {
                            if b == b'{' {
                                depth += 1;
                            } else if b == b'}' {
                                depth = depth.saturating_sub(1);
                                if depth == 0 {
                                    obj_end = Some(obj_start + rel_i + 1);
                                    break;
                                }
                            }
                        }
                        if let Some(end_i) = obj_end {
                            let mut start_cut = obj_start;
                            let mut end_cut = end_i;
                            // Strip preceding comma/whitespace if not first element, else trailing comma
                            let trimmed_before = raw[..start_cut].trim_end();
                            if trimmed_before.ends_with(',') {
                                start_cut = trimmed_before.len() - 1;
                            } else {
                                let after = &raw[end_cut..];
                                let ws = after.len() - after.trim_start().len();
                                if after[ws..].starts_with(',') {
                                    end_cut += ws + 1;
                                }
                            }
                            let mut cleaned = String::with_capacity(raw.len());
                            cleaned.push_str(&raw[..start_cut]);
                            cleaned.push_str(&raw[end_cut..]);
                            let _ = fs::write(&dock_json, cleaned);
                        }
                    }
                }
            }
        }
        Ok("Removed VEXPL RustyFiles Dock Pin & `vexpl .` App Path".to_string())
    }

    fn rustyfiles_tags(&self) -> RustyFilesTagStore {
        read_rustyfiles_tags_json()
    }

    fn set_rustyfiles_tag(&self, path: &Path, tag_id: u32, enable: bool) -> Result<String, String> {
        update_rustyfiles_tag_json(path, tag_id, enable)
    }

    fn enable_rustyfiles_state_api(&self) -> Result<String, String> {
        enable_rustyfiles_state_api_toml()
    }

    fn get_folder_properties(&self, path: &Path) -> FolderProperties {
        let attrs = fs::metadata(path)
            .map(|m| m.file_attributes())
            .unwrap_or(0);
        FolderProperties {
            read_only: (attrs & FILE_ATTRIBUTE_READONLY) != 0,
            hidden: (attrs & FILE_ATTRIBUTE_HIDDEN) != 0,
            system: (attrs & FILE_ATTRIBUTE_SYSTEM) != 0,
            archive_attr: (attrs & FILE_ATTRIBUTE_ARCHIVE) != 0,
        }
    }

    fn set_folder_properties(
        &self,
        path: &Path,
        props: FolderProperties,
    ) -> Result<String, String> {
        let p = strip_win_verbatim(path);
        let mut args = vec![
            if props.read_only { "+R" } else { "-R" }.to_string(),
            if props.hidden { "+H" } else { "-H" }.to_string(),
            if props.system { "+S" } else { "-S" }.to_string(),
            if props.archive_attr { "+A" } else { "-A" }.to_string(),
            p.to_string_lossy().to_string(),
        ];
        if p.is_dir() {
            args.push("/D".to_string());
        }
        let out = Command::new("attrib.exe")
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Failed to run attrib.exe: {e}"))?;
        if out.status.success() {
            Ok(format!("Updated Windows attributes on {}", p.display()))
        } else {
            let err = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Err(if err.is_empty() {
                "attrib.exe failed (folder may require elevated permissions)".to_string()
            } else {
                err
            })
        }
    }

    fn extract_archive(
        &self,
        archive_path: &Path,
        dest_dir: &Path,
        result_tx: Sender<(String, bool)>,
    ) {
        let arch = strip_win_verbatim(archive_path);
        let dest = strip_win_verbatim(dest_dir);
        thread::spawn(move || {
            if let Err(e) = fs::create_dir_all(&dest) {
                let _ = result_tx.send((format!("Failed to create extract folder: {e}"), true));
                return;
            }
            let name = arch
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "archive".to_string());
            // Windows 10/11 ships libarchive bsdtar supporting .zip, .7z, .tar, .tgz, .iso, .rar
            let out = Command::new("tar.exe")
                .args([
                    "-xf",
                    &arch.to_string_lossy(),
                    "-C",
                    &dest.to_string_lossy(),
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    let _ = result_tx.send((
                        format!("📦 Extracted '{name}' → {}", dest.display()),
                        false,
                    ));
                }
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    let _ = result_tx.send((
                        format!("Extract failed for '{name}': {}", if err.is_empty() { "unsupported format" } else { &err }),
                        true,
                    ));
                }
                Err(e) => {
                    let _ = result_tx.send((format!("Failed to run tar.exe: {e}"), true));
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
        let src = strip_win_verbatim(folder_path);
        let dst = strip_win_verbatim(dest_zip);
        thread::spawn(move || {
            let folder_name = src
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "folder".to_string());
            let parent = src.parent().unwrap_or(&src);
            // bsdtar -a -cf <dest.zip> -C <parent> <folder_name>
            let out = Command::new("tar.exe")
                .args([
                    "-a",
                    "-cf",
                    &dst.to_string_lossy(),
                    "-C",
                    &parent.to_string_lossy(),
                    &folder_name,
                ])
                .creation_flags(CREATE_NO_WINDOW)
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
                    let _ = result_tx.send((
                        format!("Compress failed: {}", if err.is_empty() { "tar.exe error" } else { &err }),
                        true,
                    ));
                }
                Err(e) => {
                    let _ = result_tx.send((format!("Failed to run tar.exe: {e}"), true));
                }
            }
        });
    }

    fn list_archive_entries_fallback(&self, archive_path: &Path) -> Vec<(String, u64, bool)> {
        let arch = strip_win_verbatim(archive_path);
        let Ok(out) = Command::new("tar.exe")
            .args(["-tf", &arch.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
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
                if norm.is_empty() {
                    return None;
                }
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

    fn supports_context_menu_integration(&self) -> bool {
        true
    }

    fn is_context_menu_registered(&self) -> bool {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        hkcu.open_subkey(r"Software\Classes\Directory\shell\VEXPL")
            .is_ok()
    }

    fn register_context_menu(&self) -> Result<String, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Could not determine vexpl.exe path: {e}"))?;
        let exe_s = strip_win_verbatim(&exe).to_string_lossy().to_string();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);

        for (base_key, arg_token) in [
            (r"Software\Classes\Directory\shell\VEXPL", "%1"),
            (r"Software\Classes\Directory\Background\shell\VEXPL", "%V"),
        ] {
            let (key, _) = hkcu
                .create_subkey(base_key)
                .map_err(|e| format!("Registry write failed: {e}"))?;
            let _ = key.set_value("", &"Open in VEXPL");
            let _ = key.set_value("Icon", &format!("{exe_s},0"));
            let (cmd_key, _) = key
                .create_subkey("command")
                .map_err(|e| format!("Registry command write failed: {e}"))?;
            let _ = cmd_key.set_value("", &format!("\"{exe_s}\" \"{arg_token}\""));
        }

        Ok("Registered 'Open in VEXPL' right-click menu for RustyFiles & Explorer".to_string())
    }

    fn unregister_context_menu(&self) -> Result<String, String> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let _ = hkcu.delete_subkey_all(r"Software\Classes\Directory\shell\VEXPL");
        let _ = hkcu.delete_subkey_all(r"Software\Classes\Directory\Background\shell\VEXPL");
        Ok("Removed 'Open in VEXPL' context menu entry".to_string())
    }

    fn supports_virtual_folders(&self) -> bool {
        true
    }

    fn list_virtual_mounts(&self) -> Vec<VirtualMountEntry> {
        let mut out = Vec::new();
        if let Ok(mut guard) = self.mcpmount_sessions.lock() {
            guard.retain_mut(|s| match s.child.try_wait() {
                Ok(Some(_)) => false,
                _ => true,
            });
            for s in guard.iter() {
                out.push(VirtualMountEntry {
                    mount_point: s.mount_point.clone(),
                    fs_type: format!("mcpmount/winfsp (PID {})", s.pid),
                    source: s.source_desc.clone(),
                    badge: "MCPMOUNT".to_string(),
                });
            }
        }
        out
    }

    fn detect_mount_badge(&self, path: &Path) -> Option<String> {
        let norm = strip_win_verbatim(path)
            .to_string_lossy()
            .to_ascii_lowercase();
        if let Ok(guard) = self.mcpmount_sessions.lock() {
            for s in guard.iter() {
                let mp = strip_win_verbatim(&s.mount_point)
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let mp_trim = mp.trim_end_matches('\\');
                let norm_trim = norm.trim_end_matches('\\');
                if norm_trim == mp_trim || norm.starts_with(&format!("{mp_trim}\\")) {
                    return Some("MCPMOUNT".to_string());
                }
            }
        }
        None
    }

    fn create_virtual_folder(&self, spec: VirtualFolderSpec) -> Result<String, String> {
        match spec {
            VirtualFolderSpec::McpmountWinFsp {
                mount_point,
                server_name,
                server_target,
                server_args,
                is_remote_url,
            } => {
                if !detect_winfsp_installed() {
                    return Err(
                        "WinFsp 2.x runtime is not installed. Click 'Install WinFsp (winget)' in the AI & Agents tab first."
                            .to_string(),
                    );
                }
                let cfg_dir = self.config_dir();
                let Some(mcpmount_exe) = detect_mcpmount_binary(&cfg_dir) else {
                    return Err(
                        "mcpmount.exe (+ companion mcpfs.exe) not found. Click 'Download mcpmount' in the AI & Agents tab first."
                            .to_string(),
                    );
                };

                let target_clean = server_target.trim();
                if target_clean.is_empty() {
                    return Err("Enter an MCP server URL or local stdio command.".to_string());
                }

                // Normalize Windows drive letter (`M` / `M:` / `M:\`) vs new NTFS folder path
                let raw_mp = mount_point.to_string_lossy().trim().to_string();
                if raw_mp.is_empty() {
                    return Err(
                        "Enter a free drive letter (e.g. M:) or a new NTFS folder path."
                            .to_string(),
                    );
                }
                let (cli_mp, check_mp) = {
                    let bytes = raw_mp.as_bytes();
                    let is_drive = (bytes.len() == 1 && bytes[0].is_ascii_alphabetic())
                        || (bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
                        || (bytes.len() == 3
                            && bytes[0].is_ascii_alphabetic()
                            && bytes[1] == b':'
                            && (bytes[2] == b'\\' || bytes[2] == b'/'));
                    if is_drive {
                        let ch = (bytes[0] as char).to_ascii_uppercase();
                        (format!("{ch}:"), PathBuf::from(format!("{ch}:\\")))
                    } else {
                        let p = PathBuf::from(&raw_mp);
                        if p.exists() {
                            return Err(format!(
                                "For WinFsp folder mounts, {} must NOT exist yet (WinFsp creates and removes it automatically). Pick a new folder name or a free drive letter like M:.",
                                p.display()
                            ));
                        }
                        if let Some(parent) = p.parent() {
                            if !parent.as_os_str().is_empty() && !parent.exists() {
                                fs::create_dir_all(parent).map_err(|e| {
                                    format!("Could not create parent {}: {e}", parent.display())
                                })?;
                            }
                        }
                        (raw_mp.clone(), p)
                    }
                };

                if check_mp.exists() {
                    return Err(format!(
                        "Mount target {} is already in use — choose a different drive letter or folder.",
                        check_mp.display()
                    ));
                }

                let mut cmd = Command::new(&mcpmount_exe);
                cmd.arg("mount");
                let source_desc = if is_remote_url {
                    cmd.arg(target_clean).arg(&cli_mp);
                    target_clean.to_string()
                } else {
                    let safe_name: String = server_name
                        .trim()
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                                c
                            } else {
                                '-'
                            }
                        })
                        .collect();
                    let safe_name = if safe_name.is_empty() {
                        "local".to_string()
                    } else {
                        safe_name
                    };
                    cmd.arg(&cli_mp)
                        .arg("--server")
                        .arg(&safe_name)
                        .arg("stdio://")
                        .arg("--command")
                        .arg(target_clean);
                    for a in &server_args {
                        if !a.is_empty() {
                            cmd.arg(a);
                        }
                    }
                    if server_args.is_empty() {
                        format!("stdio://{target_clean}")
                    } else {
                        format!("stdio://{target_clean} {}", server_args.join(" "))
                    }
                };

                // Drain stderr on a dedicated thread so unread pipes never block mcpmount (per Xopoko/mcpmount docs)
                let mut child = cmd
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .map_err(|e| format!("Failed starting mcpmount.exe: {e}"))?;

                let pid = child.id();
                let diag_buf = Arc::new(Mutex::new(String::new()));
                if let Some(stderr) = child.stderr.take() {
                    let diag_clone = Arc::clone(&diag_buf);
                    thread::spawn(move || {
                        let reader = BufReader::new(stderr);
                        for line in reader.lines().map_while(Result::ok) {
                            if let Ok(mut d) = diag_clone.lock() {
                                if d.len() < 2048 {
                                    if !d.is_empty() {
                                        d.push('\n');
                                    }
                                    d.push_str(line.trim());
                                }
                            }
                        }
                    });
                }

                // Wait up to 6s for the WinFsp volume to appear (or fail fast if mcpmount exits with an error)
                let mut mounted = false;
                for _ in 0..30 {
                    if let Ok(Some(status)) = child.try_wait() {
                        let diag = diag_buf
                            .lock()
                            .map(|d| d.trim().to_string())
                            .unwrap_or_default();
                        return Err(if diag.is_empty() {
                            format!("mcpmount exited early ({status})")
                        } else {
                            format!("mcpmount failed: {diag}")
                        });
                    }
                    if check_mp.exists() {
                        mounted = true;
                        break;
                    }
                    thread::sleep(Duration::from_millis(200));
                }

                if !mounted {
                    let _ = Command::new(&mcpmount_exe)
                        .args(["unmount", &pid.to_string()])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output();
                    let _ = child.kill();
                    let _ = child.wait();
                    let diag = diag_buf
                        .lock()
                        .map(|d| d.trim().to_string())
                        .unwrap_or_default();
                    return Err(if diag.is_empty() {
                        format!(
                            "Timed out waiting for {} to mount (check MCP server reachability and WinFsp service).",
                            check_mp.display()
                        )
                    } else {
                        format!("mcpmount did not become ready: {diag}")
                    });
                }

                if let Ok(mut guard) = self.mcpmount_sessions.lock() {
                    guard.push(ActiveMcpMount {
                        pid,
                        mount_point: check_mp.clone(),
                        source_desc: source_desc.clone(),
                        mcpmount_exe,
                        child,
                    });
                }

                Ok(format!(
                    "Mounted MCP server ({source_desc}) at {} via mcpmount/WinFsp (PID {pid})",
                    check_mp.display()
                ))
            }
            _ => Err(
                "This virtual folder mode requires Linux (FUSE / virtio-fs). On Windows, use mcpmount (WinFsp)."
                    .to_string(),
            ),
        }
    }

    fn unmount_virtual_folder(&self, mount_point: &Path) -> Result<String, String> {
        let target_norm = strip_win_verbatim(mount_point)
            .to_string_lossy()
            .to_ascii_lowercase()
            .trim_end_matches('\\')
            .to_string();

        let removed = if let Ok(mut guard) = self.mcpmount_sessions.lock() {
            if let Some(pos) = guard.iter().position(|s| {
                strip_win_verbatim(&s.mount_point)
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .trim_end_matches('\\')
                    == target_norm
            }) {
                Some(guard.remove(pos))
            } else {
                None
            }
        } else {
            None
        };

        let Some(mut session) = removed else {
            return Err(format!(
                "No active VEXPL mcpmount session found for {}",
                mount_point.display()
            ));
        };

        // Graceful stop via `mcpmount unmount <PID>` first (per Xopoko/mcpmount docs)
        let _ = Command::new(&session.mcpmount_exe)
            .args(["unmount", &session.pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        let mut exited = false;
        for _ in 0..10 {
            if matches!(session.child.try_wait(), Ok(Some(_))) {
                exited = true;
                break;
            }
            thread::sleep(Duration::from_millis(150));
        }
        if !exited {
            let _ = session.child.kill();
            let _ = session.child.wait();
        }

        Ok(format!(
            "Unmounted {} (PID {})",
            session.mount_point.display(),
            session.pid
        ))
    }

    fn copy_to_clipboard(&self, text: &str) {
        if let Ok(mut child) = Command::new("clip.exe")
            .stdin(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    fn spawn_folder_picker(&self, initial_dir: PathBuf, tx: Sender<PathBuf>) {
        thread::spawn(move || {
            let initial_escaped = initial_dir.to_string_lossy().replace('\'', "''");
            let ps_script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; \
                 $f = New-Object System.Windows.Forms.Form; $f.TopMost = $true; \
                 $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
                 $d.Description = 'Select Parent / Root Folder for VEXPL'; \
                 $d.ShowNewFolderButton = $true; \
                 if (Test-Path -LiteralPath '{initial_escaped}') {{ $d.SelectedPath = '{initial_escaped}' }}; \
                 if ($d.ShowDialog($f) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}"
            );

            let output = Command::new("powershell.exe")
                .args(["-NoProfile", "-STA", "-Command", &ps_script])
                .creation_flags(CREATE_NO_WINDOW)
                .output();

            if let Ok(out) = output {
                let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let _ = tx.send(PathBuf::from(chosen));
            } else {
                let _ = tx.send(PathBuf::new());
            }
        });
    }

    fn terminal_labels(&self) -> (&'static str, &'static str, &'static str) {
        ("PowerShell", "Command Prompt (cmd)", "Windows Terminal")
    }

    fn open_terminal(&self, dir: &Path, kind: TerminalKind, as_admin: bool) {
        match (kind, as_admin) {
            (TerminalKind::Primary, false) => open_powershell_in(dir),
            (TerminalKind::Primary, true) => open_powershell_admin_in(dir),
            (TerminalKind::Secondary, false) => open_cmd_in(dir),
            (TerminalKind::Secondary, true) => open_cmd_admin_in(dir),
            (TerminalKind::Modern, false) => open_windows_terminal_in(dir),
            (TerminalKind::Modern, true) => open_windows_terminal_admin_in(dir),
        }
    }

    fn open_terminal_with_command(&self, dir: &Path, command: &str) -> Result<(), String> {
        let dir_s = strip_win_verbatim(dir).to_string_lossy().to_string();
        let escaped_dir = dir_s.replace('\'', "''");
        let ps_script = format!("Set-Location -LiteralPath '{escaped_dir}'\n{command}");
        let encoded = encode_powershell_utf16le_base64(&ps_script);

        // Using -EncodedCommand avoids Windows Terminal (wt.exe) splitting `;` into tabs
        // and prevents any path/quote escaping failures!
        let wt_res = Command::new("wt.exe")
            .args([
                "-d",
                &dir_s,
                "powershell.exe",
                "-NoExit",
                "-EncodedCommand",
                &encoded,
            ])
            .spawn();
        if wt_res.is_ok() {
            return Ok(());
        }
        Command::new("cmd.exe")
            .args([
                "/C",
                "start",
                "",
                "powershell.exe",
                "-NoExit",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Could not launch terminal command: {e}"))?;
        Ok(())
    }
}

fn find_rustyfiles_exe() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(&local).join("rustyfiles");
        candidates.push(base.join("current").join("rustyfiles.exe"));
        candidates.push(base.join("rustyfiles.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("RustyFiles").join("rustyfiles.exe"));
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("rustyfiles.exe"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn find_directlook_exe() -> Option<PathBuf> {
    if let Some(rf) = find_rustyfiles_exe() {
        if let Some(dir) = rf.parent() {
            let sibling = dir.join("directlook.exe");
            if sibling.is_file() {
                return Some(sibling);
            }
            let current_sub = dir.join("current").join("directlook.exe");
            if current_sub.is_file() {
                return Some(current_sub);
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local)
            .join("rustyfiles")
            .join("current")
            .join("directlook.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn find_inalterm_exe() -> Option<PathBuf> {
    find_rf_addon_exe("inalterm", "inalterm.exe")
}

fn find_rf_addon_exe(addon_id: &str, exe_name: &str) -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    let addon_dir = PathBuf::from(local)
        .join("rustyfiles")
        .join("addons")
        .join(addon_id);
    if !addon_dir.is_dir() {
        return None;
    }
    let mut versions: Vec<PathBuf> = fs::read_dir(&addon_dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();
    for dir in versions.into_iter().rev() {
        let exe = dir.join(exe_name);
        if exe.is_file() {
            return Some(exe);
        }
    }
    None
}

fn extract_json_string_field(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = obj.find(&needle)?;
    let rest = &obj[start + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = rest[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            },
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

fn extract_json_u64_field(obj: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let start = obj.find(&needle)?;
    let rest = &obj[start + needle.len()..];
    let colon = rest.find(':')?;
    let rest = rest[colon + 1..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

fn split_json_objects(src: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_str = false;
    let mut escape = false;
    let mut depth = 0usize;
    let mut obj_start: Option<usize> = None;
    for (idx, b) in src.bytes().enumerate() {
        if in_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    obj_start = Some(idx);
                }
                depth += 1;
            }
            b'}' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(s) = obj_start.take() {
                            out.push(&src[s..=idx]);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn read_rustyfiles_folder_history(limit: usize) -> Vec<RustyFilesRecentFolder> {
    let Ok(local) = std::env::var("LOCALAPPDATA") else {
        return Vec::new();
    };
    let hist_path = PathBuf::from(local)
        .join("rustyfiles")
        .join("folder_history.json");
    let Ok(raw) = fs::read_to_string(&hist_path) else {
        return Vec::new();
    };
    let mut items: Vec<RustyFilesRecentFolder> = split_json_objects(&raw)
        .into_iter()
        .filter_map(|obj| {
            let path_s = extract_json_string_field(obj, "path")?;
            let last_ms = extract_json_u64_field(obj, "last_ms").unwrap_or(0);
            let count = extract_json_u64_field(obj, "count").unwrap_or(1);
            Some(RustyFilesRecentFolder {
                path: PathBuf::from(path_s),
                last_ms,
                count,
            })
        })
        .collect();
    items.sort_by(|a, b| b.last_ms.cmp(&a.last_ms));
    items.truncate(limit);
    items
}

fn normalize_win_path(p: &Path) -> PathBuf {
    let clean = strip_win_verbatim(p);
    let s = clean.to_string_lossy().to_string();
    // Preserve drive roots like C:\, strip trailing \ from subfolders
    if s.len() > 3 && s.ends_with('\\') && !s.starts_with(r"\\") {
        PathBuf::from(s.trim_end_matches('\\'))
    } else {
        clean
    }
}

fn parse_session_from_toml(toml_src: &str) -> (usize, Vec<Option<PathBuf>>) {
    let mut active_idx: usize = 0;
    for line in toml_src.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("session_active") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                if let Ok(idx) = rest.trim().parse::<usize>() {
                    active_idx = idx;
                }
            }
        }
    }

    // Parse single-line or multi-line `session_tabs = [ ... ]`, preserving empty `""` slots
    // (RustyFiles Home tabs) so `session_active` indexes into the exact active tab!
    let mut tabs: Vec<Option<PathBuf>> = Vec::new();
    if let Some(key_pos) = toml_src.find("session_tabs") {
        let after_key = &toml_src[key_pos + "session_tabs".len()..];
        if let Some(eq_pos) = after_key.find('=') {
            let after_eq = &after_key[eq_pos + 1..];
            if let Some(open_b) = after_eq.find('[') {
                let mut chars = after_eq[open_b + 1..].chars();
                while let Some(c) = chars.next() {
                    match c {
                        ']' => break,
                        '\'' => {
                            let mut s = String::new();
                            for ch in chars.by_ref() {
                                if ch == '\'' {
                                    break;
                                }
                                s.push(ch);
                            }
                            if s.is_empty() {
                                tabs.push(None);
                            } else {
                                tabs.push(Some(normalize_win_path(Path::new(&s))));
                            }
                        }
                        '"' => {
                            let mut s = String::new();
                            while let Some(ch) = chars.next() {
                                if ch == '\\' {
                                    if let Some(esc) = chars.next() {
                                        s.push(esc);
                                    }
                                } else if ch == '"' {
                                    break;
                                } else {
                                    s.push(ch);
                                }
                            }
                            if s.is_empty() {
                                tabs.push(None);
                            } else {
                                tabs.push(Some(normalize_win_path(Path::new(&s))));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    (active_idx, tabs)
}

fn detect_rustyfiles_active_folder() -> Option<PathBuf> {
    let settings_path = std::env::var("APPDATA")
        .ok()
        .map(|r| PathBuf::from(r).join("rustyfiles").join("settings.toml"));

    // Primary authoritative source: RustyFiles's live `session_tabs` + `session_active` index.
    if let Some(ref sp) = settings_path {
        if let Ok(raw) = fs::read_to_string(sp) {
            let (active_idx, tabs) = parse_session_from_toml(&raw);
            if !tabs.is_empty() {
                let idx = active_idx.min(tabs.len() - 1);
                return tabs[idx].clone();
            }
            return None;
        }
    }

    // Fallback only if settings.toml is unavailable
    read_rustyfiles_folder_history(1)
        .into_iter()
        .next()
        .map(|r| normalize_win_path(&r.path))
}

fn unescape_json_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('"') => out.push('"'),
                Some('/') => out.push('/'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Extracts all JSON string values for a given `"key":"..."` pair (lightweight zero-dep parser).
fn extract_json_string_values(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(found) = json[pos..].find(&needle) {
        let after_key = pos + found + needle.len();
        let rest = &json[after_key..];
        let trimmed = rest.trim_start();
        if let Some(after_colon) = trimmed.strip_prefix(':') {
            let val_part = after_colon.trim_start();
            if let Some(after_q) = val_part.strip_prefix('"') {
                let mut escaped = false;
                let mut end_idx = None;
                for (i, ch) in after_q.char_indices() {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        end_idx = Some(i);
                        break;
                    }
                }
                if let Some(end) = end_idx {
                    out.push(unescape_json_str(&after_q[..end]));
                }
            }
        }
        pos = after_key;
    }
    out
}

fn parse_session_panes_from_toml(raw: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut in_panes = false;
    let mut buf = String::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if !in_panes {
            if let Some(rest) = trimmed.strip_prefix("session_panes") {
                if let Some(eq) = rest.trim_start().strip_prefix('=') {
                    in_panes = true;
                    buf.push_str(eq);
                    if eq.contains(']') {
                        break;
                    }
                }
            }
        } else {
            buf.push(' ');
            buf.push_str(trimmed);
            if trimmed.contains(']') {
                break;
            }
        }
    }
    let mut chars = buf.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' || c == '"' {
            let q = c;
            let mut s = String::new();
            while let Some(ch) = chars.next() {
                if q == '"' && ch == '\\' {
                    if let Some(esc) = chars.next() {
                        s.push(esc);
                    }
                } else if ch == q {
                    break;
                } else {
                    s.push(ch);
                }
            }
            if !s.is_empty() {
                let pb = normalize_win_path(Path::new(&s));
                if pb.is_dir() {
                    out.push(pb);
                }
            }
        }
    }
    out
}

fn read_rustyfiles_live_state(is_running: bool) -> RustyFilesLiveState {
    let mut state = RustyFilesLiveState::default();

    let raw_toml = std::env::var("APPDATA")
        .ok()
        .map(|r| PathBuf::from(r).join("rustyfiles").join("settings.toml"))
        .and_then(|p| fs::read_to_string(p).ok());

    let state_api_enabled = raw_toml.as_deref().map_or(false, |raw| {
        raw.lines().any(|l| {
            let t = l.trim();
            t.starts_with("state_api")
                && t.split_once('=')
                    .map_or(false, |(_, v)| v.trim().eq_ignore_ascii_case("true"))
        })
    });

    // 1. Live `rustyfiles --state` JSON when user opted in via RustyFiles Settings > Advanced > "Let scripts read the open folders"
    if is_running && state_api_enabled {
        if let Some(exe) = find_rustyfiles_exe() {
            if let Ok(out) = Command::new(&exe)
                .arg("--state")
                .creation_flags(CREATE_NO_WINDOW)
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
            {
                if out.status.success() {
                    let json = String::from_utf8_lossy(&out.stdout);
                    if !json.contains("\"error\"") && json.contains("\"version\"") {
                        state.state_api_live = true;
                        let mut paths: Vec<PathBuf> = Vec::new();
                        for key in ["folder", "path", "left", "right", "secondary"] {
                            for raw_p in extract_json_string_values(&json, key) {
                                let pb = normalize_win_path(Path::new(&raw_p));
                                if pb.is_dir()
                                    && !paths
                                        .iter()
                                        .any(|e| e.as_os_str().eq_ignore_ascii_case(pb.as_os_str()))
                                {
                                    paths.push(pb);
                                }
                            }
                        }
                        if let Some(first) = paths.first().cloned() {
                            state.left_pane = Some(first);
                        }
                        if let Some(right_explicit) = extract_json_string_values(&json, "right")
                            .into_iter()
                            .chain(extract_json_string_values(&json, "secondary"))
                            .chain(extract_json_string_values(&json, "other_pane"))
                            .map(|s| normalize_win_path(Path::new(&s)))
                            .find(|p| p.is_dir())
                        {
                            state.right_pane = Some(right_explicit);
                        } else if paths.len() >= 2 && json.contains("\"panes\"") {
                            state.right_pane = Some(paths[1].clone());
                        }
                        if json.contains("\"active_pane\":1")
                            || json.contains("\"active_pane\":\"right\"")
                            || json.contains("\"focused_pane\":1")
                            || json.contains("\"focused_pane\":\"right\"")
                        {
                            state.active_pane = 1;
                        }
                        state.tabs = paths;
                    }
                }
            }
        }
    }

    // 2. Fallback / supplement from RustyFiles `settings.toml` (`session_tabs`, `session_active`, `session_panes`)
    if let Some(ref raw) = raw_toml {
        let (active_idx, tabs) = parse_session_from_toml(raw);
        let panes = parse_session_panes_from_toml(raw);
        if state.left_pane.is_none() {
            if !tabs.is_empty() {
                let idx = active_idx.min(tabs.len() - 1);
                state.left_pane = tabs[idx].clone();
            }
        }
        if state.right_pane.is_none() {
            if let Some(second) = panes.iter().find(|p| {
                state
                    .left_pane
                    .as_ref()
                    .map_or(true, |l| !l.as_os_str().eq_ignore_ascii_case(p.as_os_str()))
            }) {
                state.right_pane = Some(second.clone());
            }
        }
        if state.tabs.is_empty() {
            for t in tabs.into_iter().flatten() {
                if t.is_dir()
                    && !state
                        .tabs
                        .iter()
                        .any(|e| e.as_os_str().eq_ignore_ascii_case(t.as_os_str()))
                {
                    state.tabs.push(t);
                }
            }
        }
    }

    state
}

fn read_rustyfiles_accent_color() -> Option<[u8; 3]> {
    let roaming = std::env::var("APPDATA").ok()?;
    let raw = fs::read_to_string(PathBuf::from(roaming).join("rustyfiles").join("settings.toml")).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("accent_color") {
            let rest = rest.trim_start().strip_prefix('=')?.trim();
            let hex = rest.trim_matches(|c| c == '"' || c == '\'' || c == '#');
            if hex.len() == 6 {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                return Some([r, g, b]);
            }
        }
    }
    None
}

fn read_rustyfiles_dialog_folders() -> Vec<(String, PathBuf)> {
    let Ok(roaming) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let Ok(raw) = fs::read_to_string(PathBuf::from(roaming).join("rustyfiles").join("settings.toml"))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut in_section = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[dialog_last_folders]" || trimmed == "[folder_aliases]";
            continue;
        }
        if !in_section || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let label = k.trim().trim_matches('"').trim_matches('\'').to_string();
            let val = v.trim().trim_matches('\'').trim_matches('"').replace("\\\\", "\\");
            if !label.is_empty() && !val.is_empty() {
                let pb = normalize_win_path(Path::new(&val));
                out.push((label, pb));
            }
        }
    }
    out
}

fn read_rustyfiles_ferry_peers() -> Vec<FerryPeer> {
    let Ok(roaming) = std::env::var("APPDATA") else {
        return Vec::new();
    };
    let ferry_path = PathBuf::from(roaming)
        .join("rustyfiles")
        .join("ferry")
        .join("trusted.json");
    let Ok(raw) = fs::read_to_string(&ferry_path) else {
        return Vec::new();
    };
    split_json_objects(&raw)
        .into_iter()
        .filter_map(|obj| {
            let id = extract_json_string_field(obj, "id")?;
            let name = extract_json_string_field(obj, "name").unwrap_or_else(|| id.clone());
            let fingerprint = extract_json_string_field(obj, "fingerprint").unwrap_or_default();
            Some(FerryPeer {
                id,
                name,
                fingerprint,
            })
        })
        .collect()
}

fn strip_win_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

fn ps_single_quoted_literal(dir: &Path) -> String {
    let clean: String = strip_win_verbatim(dir)
        .to_string_lossy()
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '\0'))
        .collect();
    clean.replace('\'', "''")
}

fn open_powershell_in(dir: &Path) {
    let dir_clean = strip_win_verbatim(dir);
    let inner = format!("Set-Location -LiteralPath '{}'", ps_single_quoted_literal(&dir_clean));
    let enc = encode_powershell_utf16le_base64(&inner);
    let _ = Command::new("cmd.exe")
        .args(["/C", "start", "", "powershell.exe", "-NoExit", "-EncodedCommand", &enc])
        .current_dir(&dir_clean)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn open_cmd_in(dir: &Path) {
    let dir_clean = strip_win_verbatim(dir);
    let _ = Command::new("cmd.exe")
        .args(["/C", "start", "", "cmd.exe", "/K"])
        .current_dir(&dir_clean)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn open_windows_terminal_in(dir: &Path) {
    let dir_clean = strip_win_verbatim(dir);
    let path_str = dir_clean.to_string_lossy().to_string();
    let res = Command::new("wt.exe").args(["-d", &path_str]).spawn();
    if res.is_err() {
        open_powershell_in(&dir_clean);
    }
}

fn open_powershell_admin_in(dir: &Path) {
    let dir_clean = strip_win_verbatim(dir);
    let escaped = ps_single_quoted_literal(&dir_clean);
    let inner_enc = encode_powershell_utf16le_base64(&format!("Set-Location -LiteralPath '{escaped}'"));
    let outer = format!(
        "Start-Process powershell.exe -Verb RunAs -WorkingDirectory '{escaped}' -ArgumentList @('-NoExit','-EncodedCommand','{inner_enc}')"
    );
    let outer_enc = encode_powershell_utf16le_base64(&outer);
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-EncodedCommand", &outer_enc])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn open_cmd_admin_in(dir: &Path) {
    let dir_clean = strip_win_verbatim(dir);
    let escaped = ps_single_quoted_literal(&dir_clean);
    let outer = format!(
        "Start-Process cmd.exe -Verb RunAs -WorkingDirectory '{escaped}' -ArgumentList @('/K')"
    );
    let outer_enc = encode_powershell_utf16le_base64(&outer);
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-EncodedCommand", &outer_enc])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn open_windows_terminal_admin_in(dir: &Path) {
    let dir_clean = strip_win_verbatim(dir);
    let escaped = ps_single_quoted_literal(&dir_clean);
    let inner_enc = encode_powershell_utf16le_base64(&format!("Set-Location -LiteralPath '{escaped}'"));
    let outer = format!(
        "if (Get-Command wt.exe -ErrorAction SilentlyContinue) {{ \
            Start-Process wt.exe -Verb RunAs -WorkingDirectory '{escaped}' -ArgumentList @('-d', '{escaped}') \
         }} else {{ \
            Start-Process powershell.exe -Verb RunAs -WorkingDirectory '{escaped}' -ArgumentList @('-NoExit','-EncodedCommand','{inner_enc}') \
         }}"
    );
    let outer_enc = encode_powershell_utf16le_base64(&outer);
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-EncodedCommand", &outer_enc])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn encode_powershell_utf16le_base64(script: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn rustyfiles_tags_path() -> Option<PathBuf> {
    let roaming = std::env::var("APPDATA").ok()?;
    let cap = PathBuf::from(&roaming).join("RustyFiles").join("tags.json");
    if cap.exists() {
        return Some(cap);
    }
    Some(PathBuf::from(roaming).join("rustyfiles").join("tags.json"))
}

fn read_rustyfiles_tags_json() -> RustyFilesTagStore {
    let mut store = RustyFilesTagStore::default();
    let Some(path) = rustyfiles_tags_path() else {
        return store;
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return store;
    };

    // Parse "defs": [ { "id": 1, "name": "...", "color": 16729402 }, ... ]
    if let Some(defs_pos) = raw.find("\"defs\"") {
        if let Some(arr_open_rel) = raw[defs_pos..].find('[') {
            let arr_start = defs_pos + arr_open_rel + 1;
            if let Some(arr_close) = find_matching_bracket(&raw, defs_pos + arr_open_rel, b'[', b']') {
                let defs_slice = &raw[arr_start..arr_close];
                let mut cur = 0usize;
                while let Some(obj_rel) = defs_slice[cur..].find('{') {
                    let obj_start = cur + obj_rel;
                    let Some(obj_end) = find_matching_bracket(defs_slice, obj_start, b'{', b'}') else {
                        break;
                    };
                    let obj = &defs_slice[obj_start..=obj_end];
                    let id = extract_json_u64_field(obj, "id").unwrap_or(0) as u32;
                    let color_u32 = extract_json_u64_field(obj, "color").unwrap_or(0x38bdf8) as u32;
                    let name = extract_json_string_values(obj, "name")
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| format!("Tag {id}"));
                    if id > 0 {
                        store.defs.push(RustyFilesTagDef {
                            id,
                            name,
                            rgb: [
                                ((color_u32 >> 16) & 0xff) as u8,
                                ((color_u32 >> 8) & 0xff) as u8,
                                (color_u32 & 0xff) as u8,
                            ],
                        });
                    }
                    cur = obj_end + 1;
                }
            }
        }
    }

    // Parse "items": { "c:\\path": [1, 4], ... }
    if let Some(items_pos) = raw.find("\"items\"") {
        if let Some(obj_open_rel) = raw[items_pos..].find('{') {
            let obj_start = items_pos + obj_open_rel;
            if let Some(obj_end) = find_matching_bracket(&raw, obj_start, b'{', b'}') {
                let body = &raw[obj_start + 1..obj_end];
                let bytes = body.as_bytes();
                let mut i = 0usize;
                while i < bytes.len() {
                    while i < bytes.len() && bytes[i] != b'"' {
                        i += 1;
                    }
                    if i >= bytes.len() {
                        break;
                    }
                    let (key_str, after_key) = parse_json_string_at(body, i);
                    i = after_key;
                    let Some(arr_rel) = body[i..].find('[') else {
                        break;
                    };
                    let arr_pos = i + arr_rel;
                    let Some(arr_end) = find_matching_bracket(body, arr_pos, b'[', b']') else {
                        break;
                    };
                    let nums: Vec<u32> = body[arr_pos + 1..arr_end]
                        .split(',')
                        .filter_map(|s| s.trim().parse::<u32>().ok())
                        .collect();
                    if !nums.is_empty() && !key_str.is_empty() {
                        let norm = RustyFilesTagStore::normalize_key(Path::new(&key_str));
                        store.items.insert(norm, nums);
                    }
                    i = arr_end + 1;
                }
            }
        }
    }

    store
}

fn update_rustyfiles_tag_json(path: &Path, tag_id: u32, enable: bool) -> Result<String, String> {
    let tags_path = rustyfiles_tags_path()
        .ok_or_else(|| "Could not resolve %APPDATA%\\RustyFiles\\tags.json".to_string())?;
    let mut store = read_rustyfiles_tags_json();
    let tag_name = store
        .defs
        .iter()
        .find(|d| d.id == tag_id)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| format!("Tag #{tag_id}"));

    // Keep original raw key formatting from existing file where possible, else clean Windows path
    let clean_path = strip_win_verbatim(path);
    let norm_target = RustyFilesTagStore::normalize_key(&clean_path);
    let entry = store.items.entry(norm_target.clone()).or_default();
    if enable {
        if !entry.contains(&tag_id) {
            entry.push(tag_id);
        }
    } else {
        entry.retain(|&id| id != tag_id);
        if entry.is_empty() {
            store.items.remove(&norm_target);
        }
    }

    let next_id = store
        .defs
        .iter()
        .map(|d| d.id)
        .max()
        .unwrap_or(0)
        .saturating_add(1);

    let mut out = String::from("{\n  \"defs\": [\n");
    for (idx, d) in store.defs.iter().enumerate() {
        let color_u32: u32 = ((d.rgb[0] as u32) << 16) | ((d.rgb[1] as u32) << 8) | (d.rgb[2] as u32);
        let comma = if idx + 1 < store.defs.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\n      \"id\": {},\n      \"name\": \"{}\",\n      \"color\": {}\n    }}{}\n",
            d.id,
            json_escape_win(&d.name),
            color_u32,
            comma
        ));
    }
    out.push_str("  ],\n  \"items\": {\n");
    let mut sorted_items: Vec<(&String, &Vec<u32>)> = store.items.iter().collect();
    sorted_items.sort_by(|a, b| a.0.cmp(b.0));
    for (idx, (k, ids)) in sorted_items.iter().enumerate() {
        let win_key = k.replace('/', "\\");
        let id_list: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        let comma = if idx + 1 < sorted_items.len() { "," } else { "" };
        out.push_str(&format!(
            "    \"{}\": [{}]{}\n",
            json_escape_win(&win_key),
            id_list.join(", "),
            comma
        ));
    }
    out.push_str(&format!("  }},\n  \"next_id\": {next_id}\n}}\n"));

    if let Some(parent) = tags_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = tags_path.with_extension("json.vexpl.tmp");
    fs::write(&tmp, out.as_bytes()).map_err(|e| format!("Failed writing tags.json temp: {e}"))?;
    fs::rename(&tmp, &tags_path)
        .or_else(|_| fs::write(&tags_path, fs::read(&tmp).unwrap_or_default()))
        .map_err(|e| format!("Failed updating RustyFiles tags.json: {e}"))?;
    let _ = fs::remove_file(&tmp);

    Ok(if enable {
        format!("Tagged '{}' with RustyFiles tag '{}'", clean_path.display(), tag_name)
    } else {
        format!("Removed RustyFiles tag '{}' from '{}'", tag_name, clean_path.display())
    })
}

fn enable_rustyfiles_state_api_toml() -> Result<String, String> {
    let roaming = std::env::var("APPDATA")
        .map_err(|_| "APPDATA environment variable not found".to_string())?;
    let mut path = PathBuf::from(&roaming).join("RustyFiles").join("settings.toml");
    if !path.exists() {
        let alt = PathBuf::from(&roaming).join("rustyfiles").join("settings.toml");
        if alt.exists() {
            path = alt;
        }
    }
    let existing = fs::read_to_string(&path).unwrap_or_default();
    if existing.lines().any(|l| {
        let t = l.trim();
        t.starts_with("state_api")
            && t.split_once('=')
                .map_or(false, |(_, v)| v.trim().eq_ignore_ascii_case("true"))
    }) {
        return Ok("RustyFiles State API is already enabled in settings.toml".to_string());
    }
    if path.exists() {
        let _ = fs::copy(&path, path.with_extension("toml.bak"));
    }
    let mut replaced = false;
    let mut lines: Vec<String> = existing
        .lines()
        .map(|l| {
            let t = l.trim();
            if t.starts_with("state_api") && t.contains('=') {
                replaced = true;
                "state_api = true".to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    if !replaced {
        lines.push("state_api = true".to_string());
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&path, format!("{}\n", lines.join("\n")))
        .map_err(|e| format!("Could not update RustyFiles settings.toml: {e}"))?;
    Ok("Enabled RustyFiles State API (state_api = true). Restart RustyFiles if it was already open.".to_string())
}

fn find_matching_bracket(s: &str, open_idx: usize, open_ch: u8, close_ch: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate().skip(open_idx) {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        if b == b'"' {
            in_str = true;
        } else if b == open_ch {
            depth += 1;
        } else if b == close_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn parse_json_string_at(s: &str, quote_idx: usize) -> (String, usize) {
    let mut out = String::new();
    let mut esc = false;
    let mut end_idx = s.len();
    for (rel, ch) in s[quote_idx + 1..].char_indices() {
        if esc {
            match ch {
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            end_idx = quote_idx + 1 + rel + 1;
            break;
        } else {
            out.push(ch);
        }
    }
    (out, end_idx)
}

fn json_escape_win(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn main() {
    voxel_core::run_app(Arc::new(WindowsPlatform::new()));
}
