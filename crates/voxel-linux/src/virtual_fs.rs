use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use voxel_core::platform::{VirtualFolderSpec, VirtualMountEntry};

/// Parses `/proc/mounts` to discover active FUSE (`fuse*`) and `virtio-fs` (`virtiofs`) mounts.
pub fn read_virtual_mounts() -> Vec<VirtualMountEntry> {
    let Ok(text) = fs::read_to_string("/proc/mounts") else {
        return Vec::new();
    };
    let mut mounts = Vec::new();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(source) = parts.next() else { continue };
        let Some(raw_mp) = parts.next() else { continue };
        let Some(fs_type) = parts.next() else { continue };

        let src_lower = source.to_ascii_lowercase();
        let fs_lower = fs_type.to_ascii_lowercase();
        let badge = if src_lower.contains("mcpfs") || fs_lower.contains("mcpfs") {
            Some("MCPFS")
        } else if fs_type == "virtiofs" {
            Some("virtio-fs")
        } else if fs_type == "fuse"
            || fs_type.starts_with("fuse.")
            || fs_type == "fuseblk"
        {
            Some("FUSE")
        } else {
            None
        };

        if let Some(badge_str) = badge {
            let mount_point = PathBuf::from(unescape_mount_path(raw_mp));
            // Skip internal systemd/gvfs control mounts unless inside user/mnt/media paths
            let mp_s = mount_point.to_string_lossy();
            if mp_s.starts_with("/sys/fs/fuse/connections") {
                continue;
            }
            mounts.push(VirtualMountEntry {
                mount_point,
                fs_type: fs_type.to_string(),
                source: unescape_mount_path(source),
                badge: badge_str.to_string(),
            });
        }
    }
    mounts.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    mounts
}

/// Finds the most specific FUSE or `virtio-fs` mount badge containing `path`.
pub fn detect_mount_badge(path: &Path, mounts: &[VirtualMountEntry]) -> Option<String> {
    let mut best_len = 0usize;
    let mut best_badge = None;
    for m in mounts {
        if path == m.mount_point || path.starts_with(&m.mount_point) {
            let len = m.mount_point.as_os_str().len();
            if len >= best_len {
                best_len = len;
                best_badge = Some(m.badge.clone());
            }
        }
    }
    best_badge
}

pub fn create_virtual_folder(spec: VirtualFolderSpec) -> Result<String, String> {
    match spec {
        VirtualFolderSpec::FuseOverlay {
            mount_point,
            sources,
        } => {
            if mount_point.as_os_str().is_empty() {
                return Err("Mountpoint path cannot be empty".into());
            }
            if sources.is_empty() {
                return Err("Provide at least one source folder (comma-separated)".into());
            }
            for s in &sources {
                if !s.exists() || !s.is_dir() {
                    return Err(format!("Source folder not found: {}", s.display()));
                }
            }
            fs::create_dir_all(&mount_point)
                .map_err(|e| format!("Failed to create mountpoint {}: {e}", mount_point.display()))?;

            let lowerdir = sources
                .iter()
                .map(|p| p.to_string_lossy().replace(':', "\\:"))
                .collect::<Vec<_>>()
                .join(":");

            let opt = format!("lowerdir={lowerdir}");
            let out = Command::new("fuse-overlayfs")
                .args(["-o", &opt])
                .arg(&mount_point)
                .output()
                .map_err(|e| {
                    format!(
                        "Could not run `fuse-overlayfs` ({e}). Install it with: sudo apt install fuse-overlayfs"
                    )
                })?;

            if out.status.success() {
                Ok(format!(
                    "Mounted FUSE overlay virtual folder at {}",
                    mount_point.display()
                ))
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                Err(format!("fuse-overlayfs failed: {stderr}"))
            }
        }

        VirtualFolderSpec::FuseBind {
            mount_point,
            source,
        } => {
            if mount_point.as_os_str().is_empty() {
                return Err("Mountpoint path cannot be empty".into());
            }
            if !source.exists() || !source.is_dir() {
                return Err(format!("Source folder not found: {}", source.display()));
            }
            fs::create_dir_all(&mount_point)
                .map_err(|e| format!("Failed to create mountpoint {}: {e}", mount_point.display()))?;

            let out = Command::new("bindfs")
                .arg(&source)
                .arg(&mount_point)
                .output()
                .map_err(|e| {
                    format!("Could not run `bindfs` ({e}). Install it with: sudo apt install bindfs")
                })?;

            if out.status.success() {
                Ok(format!(
                    "Mounted FUSE bind virtual folder at {}",
                    mount_point.display()
                ))
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                Err(format!("bindfs failed: {stderr}"))
            }
        }

        VirtualFolderSpec::VirtioFs { mount_point, tag }
        | VirtualFolderSpec::McpfsVirtioFs { mount_point, tag } => {
            if mount_point.as_os_str().is_empty() || tag.trim().is_empty() {
                return Err("Both virtio-fs tag and mountpoint path are required".into());
            }
            fs::create_dir_all(&mount_point)
                .map_err(|e| format!("Failed to create mountpoint {}: {e}", mount_point.display()))?;

            // Try pkexec mount -t virtiofs first (GUI elevation), fall back to direct mount
            let out = Command::new("pkexec")
                .args(["mount", "-t", "virtiofs", tag.trim()])
                .arg(&mount_point)
                .output()
                .or_else(|_| {
                    Command::new("mount")
                        .args(["-t", "virtiofs", tag.trim()])
                        .arg(&mount_point)
                        .output()
                })
                .map_err(|e| format!("Failed to invoke mount -t virtiofs: {e}"))?;

            if out.status.success() {
                Ok(format!(
                    "Mounted virtio-fs tag '{}' at {}",
                    tag.trim(),
                    mount_point.display()
                ))
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                Err(format!("mount -t virtiofs failed: {stderr}"))
            }
        }

        VirtualFolderSpec::McpfsFuse {
            mount_point,
            server_url,
        } => {
            let raw_spec = server_url.trim();
            if mount_point.as_os_str().is_empty() || raw_spec.is_empty() {
                return Err("Both MCP server URL (or `stdio:// -- <cmd>`) and mountpoint path are required".into());
            }
            fs::create_dir_all(&mount_point)
                .map_err(|e| format!("Failed to create mountpoint {}: {e}", mount_point.display()))?;

            // Resolve `mcpfs-fusefs` across PATH, ~/.local/bin, and ~/.cargo/bin
            let bin_path = voxel_core::integrations::detect_mcpfs_binaries()
                .0
                .unwrap_or_else(|| PathBuf::from("mcpfs-fusefs"));

            let mut cmd = Command::new(&bin_path);
            cmd.arg("mount");
            if let Some((left, right)) = raw_spec.split_once(" -- ") {
                let uri = left.trim();
                let uri = if uri.is_empty() { "stdio://" } else { uri };
                cmd.arg(uri).arg(&mount_point).arg("--");
                for tok in right.split_whitespace() {
                    cmd.arg(tok);
                }
            } else if raw_spec.starts_with("http://") || raw_spec.starts_with("https://") {
                cmd.arg(raw_spec).arg(&mount_point);
            } else {
                // Treat bare command (e.g. `python3 /path/to/server.py`) as stdio:// mount!
                let parts: Vec<&str> = raw_spec.split_whitespace().collect();
                if parts.is_empty() {
                    return Err("MCP server command/URL cannot be empty".into());
                }
                cmd.arg("stdio://").arg(&mount_point).arg("--");
                for tok in parts {
                    cmd.arg(tok);
                }
            }

            let mut child = cmd
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| {
                    format!(
                        "Could not run `{}` ({e}). Build OpenAI mcpfs on Linux with: git clone https://github.com/openai/mcpfs && cargo build --release --workspace",
                        bin_path.display()
                    )
                })?;

            let diag_buf = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
            if let Some(stderr) = child.stderr.take() {
                let diag_clone = std::sync::Arc::clone(&diag_buf);
                std::thread::spawn(move || {
                    use std::io::BufRead;
                    for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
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

            // Wait up to 4s for FUSE mount registration (or fail fast with stderr if mcpfs-fusefs exits)
            let mut mounted = false;
            for _ in 0..20 {
                if let Ok(Some(status)) = child.try_wait() {
                    let diag = diag_buf
                        .lock()
                        .map(|d| d.trim().to_string())
                        .unwrap_or_default();
                    return Err(if diag.is_empty() {
                        format!("mcpfs-fusefs exited early ({status})")
                    } else {
                        format!("mcpfs-fusefs failed: {diag}")
                    });
                }
                if read_virtual_mounts()
                    .iter()
                    .any(|m| m.mount_point == mount_point)
                {
                    mounted = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            if !mounted {
                let diag = diag_buf
                    .lock()
                    .map(|d| d.trim().to_string())
                    .unwrap_or_default();
                if !diag.is_empty() {
                    return Err(format!("mcpfs-fusefs did not mount: {diag}"));
                }
            }
            Ok(format!(
                "Mounted MCPFS ({raw_spec}) at {} — browse tools/, resources/ & skills/ as 3D voxels!",
                mount_point.display()
            ))
        }

        VirtualFolderSpec::McpmountWinFsp { .. } => Err(
            "mcpmount (WinFsp) is for Windows. On Linux, use MCPFS (FUSE) or MCPFS (virtio-fs)."
                .to_string(),
        ),
        VirtualFolderSpec::SymlinkCollection {
            folder_path,
            targets,
        } => {
            if folder_path.as_os_str().is_empty() {
                return Err("Virtual folder path cannot be empty".into());
            }
            if targets.is_empty() {
                return Err("Provide at least one target folder/file (comma-separated)".into());
            }
            fs::create_dir_all(&folder_path)
                .map_err(|e| format!("Failed to create {}: {e}", folder_path.display()))?;

            #[allow(unused_mut)]
            let mut linked = 0usize;
            for tgt in targets {
                if !tgt.exists() {
                    continue;
                }
                let name = tgt
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("link");
                let link_path = folder_path.join(name);
                if link_path.exists() {
                    continue;
                }
                #[cfg(unix)]
                {
                    std::os::unix::fs::symlink(&tgt, &link_path)
                        .map_err(|e| format!("Failed to create symlink {}: {e}", link_path.display()))?;
                    linked += 1;
                }
                #[cfg(not(unix))]
                {
                    let _ = link_path;
                    return Err("POSIX symlink collections are only available on Linux/Unix".into());
                }
            }
            Ok(format!(
                "Created virtual symlink folder at {} ({linked} links)",
                folder_path.display()
            ))
        }
    }
}

pub fn unmount_virtual_folder(mount_point: &Path) -> Result<String, String> {
    // Try user-space fusermount3 -> fusermount -> elevated umount
    for bin in ["fusermount3", "fusermount"] {
        if let Ok(out) = Command::new(bin).arg("-u").arg(mount_point).output() {
            if out.status.success() {
                return Ok(format!("Unmounted {}", mount_point.display()));
            }
        }
    }

    let out = Command::new("pkexec")
        .arg("umount")
        .arg(mount_point)
        .output()
        .or_else(|_| Command::new("umount").arg(mount_point).output())
        .map_err(|e| format!("Failed to unmount {}: {e}", mount_point.display()))?;

    if out.status.success() {
        Ok(format!("Unmounted {}", mount_point.display()))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!("Unmount failed: {stderr}"))
    }
}

/// Decodes octal escapes used by Linux `/proc/mounts` (e.g., `\040` -> space).
fn unescape_mount_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            if let Ok(oct) = std::str::from_utf8(&bytes[i + 1..i + 4]) {
                if let Ok(val) = u8::from_str_radix(oct, 8) {
                    out.push(val);
                    i += 4;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}
