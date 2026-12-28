use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/* ---------------- 1. Git Repo Telemetry ---------------- */

#[derive(Debug, Clone)]
pub struct GitStatusEntry {
    pub code: String,
    pub staged: bool,
    pub unstaged: bool,
    pub untracked: bool,
    pub rel_path: String,
}

#[derive(Debug, Clone)]
pub struct GitCommitSummary {
    pub short_hash: String,
    pub relative_time: String,
    pub author: String,
    pub subject: String,
}

#[derive(Debug, Clone)]
pub struct GitStashEntry {
    pub ref_name: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default)]
pub struct GitRepoInfo {
    pub repo_root: PathBuf,
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub has_upstream: bool,
    pub staged_count: usize,
    pub modified_count: usize,
    pub untracked_count: usize,
    pub changed_files: Vec<String>,
    pub status_entries: Vec<GitStatusEntry>,
    pub local_branches: Vec<String>,
    pub recent_commits: Vec<GitCommitSummary>,
    pub stashes: Vec<GitStashEntry>,
}

fn run_git_readonly(repo_root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .current_dir(repo_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("Failed running git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let out_s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if !err.is_empty() {
            err
        } else if !out_s.is_empty() {
            out_s
        } else {
            format!("git {:?} exited with {}", args, out.status)
        })
    }
}

fn run_git_capture(repo_root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(repo_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("Failed running git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let out_s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if !err.is_empty() {
            err
        } else if !out_s.is_empty() {
            out_s
        } else {
            format!("git {:?} exited with {}", args, out.status)
        })
    }
}

pub fn git_folder_commits(
    repo_root: &Path,
    folder_rel: Option<&str>,
    limit: usize,
) -> Vec<GitCommitSummary> {
    let lim = format!("-n{}", limit.clamp(1, 50));
    let mut args = vec!["log", &lim, "--format=%h%x09%cr%x09%an%x09%s"];
    if let Some(rel) = folder_rel {
        let trimmed = rel.trim().trim_matches('/');
        if !trimmed.is_empty() {
            args.push("--");
            args.push(trimmed);
        }
    }
    let Ok(out) = run_git_readonly(repo_root, &args) else {
        return Vec::new();
    };
    let mut commits = Vec::new();
    for line in out.lines() {
        let parts: Vec<&str> = line.splitn(4, '\t').collect();
        if parts.len() == 4 {
            commits.push(GitCommitSummary {
                short_hash: parts[0].to_string(),
                relative_time: parts[1].to_string(),
                author: parts[2].to_string(),
                subject: parts[3].to_string(),
            });
        }
    }
    commits
}

pub fn git_stage_file(repo_root: &Path, rel_path: &str) -> Result<String, String> {
    run_git_capture(repo_root, &["add", "--", rel_path])?;
    Ok(format!("Staged {rel_path}"))
}

pub fn git_unstage_file(repo_root: &Path, rel_path: &str) -> Result<String, String> {
    if run_git_capture(repo_root, &["restore", "--staged", "--", rel_path]).is_err() {
        run_git_capture(repo_root, &["reset", "HEAD", "--", rel_path])?;
    }
    Ok(format!("Unstaged {rel_path}"))
}

pub fn git_stage_all(repo_root: &Path) -> Result<String, String> {
    run_git_capture(repo_root, &["add", "-A"])?;
    Ok("Staged all changes".to_string())
}

pub fn git_unstage_all(repo_root: &Path) -> Result<String, String> {
    if run_git_capture(repo_root, &["restore", "--staged", "."]).is_err() {
        run_git_capture(repo_root, &["reset", "HEAD"])?;
    }
    Ok("Unstaged all changes".to_string())
}

pub fn git_checkout_branch(repo_root: &Path, branch: &str) -> Result<String, String> {
    let b = branch.trim();
    if b.is_empty() {
        return Err("Branch name is empty".to_string());
    }
    run_git_capture(repo_root, &["checkout", b])?;
    Ok(format!("Switched to branch '{b}'"))
}

pub fn git_create_branch(repo_root: &Path, branch: &str) -> Result<String, String> {
    let b = branch.trim();
    if b.is_empty() {
        return Err("Enter a branch name".to_string());
    }
    run_git_capture(repo_root, &["checkout", "-b", b])?;
    Ok(format!("Created & switched to branch '{b}'"))
}

pub fn git_commit_staged(repo_root: &Path, message: &str) -> Result<String, String> {
    let m = message.trim();
    if m.is_empty() {
        return Err("Enter a commit message".to_string());
    }
    run_git_capture(repo_root, &["commit", "-m", m])?;
    Ok(format!("Committed: {}", m.lines().next().unwrap_or(m)))
}

/// Returns the `HEAD` contents of `rel_path` (normalized with `/`), or empty string for new/untracked files.
pub fn git_file_head_content(repo_root: &Path, rel_path: &str) -> String {
    let norm = rel_path.replace('\\', "/");
    let spec = format!("HEAD:{norm}");
    run_git_readonly(repo_root, &["show", &spec]).unwrap_or_default()
}

pub fn git_fetch(repo_root: &Path) -> Result<String, String> {
    let out = run_git_capture(repo_root, &["fetch", "--all", "--prune"])?;
    let trimmed = out.trim();
    Ok(if trimmed.is_empty() {
        "Fetched remotes (up to date)".to_string()
    } else {
        format!("Fetched: {}", trimmed.lines().next().unwrap_or(trimmed))
    })
}

pub fn git_pull(repo_root: &Path) -> Result<String, String> {
    let out = run_git_capture(repo_root, &["pull", "--ff-only"])?;
    let line = out.trim().lines().last().unwrap_or("Pull complete");
    Ok(format!("Pull: {line}"))
}

pub fn git_push(repo_root: &Path) -> Result<String, String> {
    let out = run_git_capture(repo_root, &["push"])?;
    let line = out.trim().lines().last().unwrap_or("Push complete");
    Ok(if line.is_empty() {
        "Pushed to remote".to_string()
    } else {
        format!("Push: {line}")
    })
}

pub fn git_stash_push(repo_root: &Path, message: &str) -> Result<String, String> {
    let m = message.trim();
    let out = if m.is_empty() {
        run_git_capture(repo_root, &["stash", "push", "-u"])?
    } else {
        run_git_capture(repo_root, &["stash", "push", "-u", "-m", m])?
    };
    let line = out.trim().lines().next().unwrap_or("Saved stash");
    Ok(line.to_string())
}

pub fn git_stash_pop(repo_root: &Path, ref_name: Option<&str>) -> Result<String, String> {
    let out = match ref_name {
        Some(r) if !r.trim().is_empty() => run_git_capture(repo_root, &["stash", "pop", r.trim()])?,
        _ => run_git_capture(repo_root, &["stash", "pop"])?,
    };
    let line = out.trim().lines().last().unwrap_or("Popped stash");
    Ok(format!("Stash pop: {line}"))
}

pub fn git_stash_drop(repo_root: &Path, ref_name: &str) -> Result<String, String> {
    run_git_capture(repo_root, &["stash", "drop", ref_name.trim()])?;
    Ok(format!("Dropped {ref_name}"))
}

/// Fast git repository inspector (walks up for `.git`, reads HEAD, status, local branches & recent commits).
pub fn inspect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    let mut cur = dir.to_path_buf();
    let repo_root = loop {
        if cur.join(".git").exists() {
            break cur;
        }
        if !cur.pop() {
            return None;
        }
    };

    // Fast branch read directly from .git/HEAD (handles normal repos and worktrees)
    let mut branch = String::from("HEAD");
    let dot_git = repo_root.join(".git");
    let head_path = if dot_git.is_dir() {
        dot_git.join("HEAD")
    } else if let Ok(txt) = fs::read_to_string(&dot_git) {
        if let Some(gd) = txt.trim().strip_prefix("gitdir:") {
            let p = PathBuf::from(gd.trim());
            if p.is_absolute() {
                p.join("HEAD")
            } else {
                repo_root.join(p).join("HEAD")
            }
        } else {
            dot_git.join("HEAD")
        }
    } else {
        dot_git.join("HEAD")
    };
    if let Ok(head_txt) = fs::read_to_string(head_path) {
        let h = head_txt.trim();
        if let Some(ref_name) = h.strip_prefix("ref: refs/heads/") {
            branch = ref_name.to_string();
        } else if h.len() >= 7 {
            branch = format!("detached@{}", &h[..7]);
        }
    }

    let mut staged_count = 0usize;
    let mut modified_count = 0usize;
    let mut untracked_count = 0usize;
    let mut changed_files = Vec::new();
    let mut status_entries = Vec::new();
    if let Ok(text) = run_git_readonly(&repo_root, &["--no-optional-locks", "status", "--porcelain=v1", "-uall"]) {
        for line in text.lines() {
            if line.len() < 4 {
                continue;
            }
            let bytes = line.as_bytes();
            let x = bytes[0] as char;
            let y = bytes[1] as char;
            let untracked = x == '?' && y == '?';
            let staged = !untracked && x != ' ';
            let unstaged = !untracked && y != ' ';
            if untracked {
                untracked_count += 1;
            } else {
                if staged {
                    staged_count += 1;
                }
                if unstaged || staged {
                    modified_count += 1;
                }
            }
            let rel = line[3..].trim().trim_matches('"');
            let rel = rel.rsplit(" -> ").next().unwrap_or(rel);
            if !rel.is_empty() {
                changed_files.push(rel.to_string());
                status_entries.push(GitStatusEntry {
                    code: format!("{x}{y}"),
                    staged,
                    unstaged,
                    untracked,
                    rel_path: rel.to_string(),
                });
            }
        }
    }

    let local_branches = run_git_readonly(&repo_root, &["branch", "--format=%(refname:short)"])
        .map(|s| {
            s.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let (has_upstream, ahead, behind) =
        match run_git_readonly(&repo_root, &["rev-list", "--left-right", "--count", "HEAD...@{u}"]) {
            Ok(s) => {
                let mut parts = s.split_whitespace();
                let a = parts.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                let b = parts.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                (true, a, b)
            }
            Err(_) => (false, 0, 0),
        };

    let stashes = run_git_readonly(&repo_root, &["stash", "list", "--format=%gd%x09%gs"])
        .map(|s| {
            s.lines()
                .take(12)
                .filter_map(|line| {
                    let (r, msg) = line.split_once('\t')?;
                    Some(GitStashEntry {
                        ref_name: r.trim().to_string(),
                        summary: msg.trim().to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let recent_commits = git_folder_commits(&repo_root, None, 15);

    Some(GitRepoInfo {
        repo_root,
        branch,
        ahead,
        behind,
        has_upstream,
        staged_count,
        modified_count,
        untracked_count,
        changed_files,
        status_entries,
        local_branches,
        recent_commits,
        stashes,
    })
}

/* ---------------- 2. Common IDE Auto-Detection & Launch ---------------- */

#[derive(Debug, Clone)]
pub struct DetectedIde {
    pub id: &'static str,
    pub name: &'static str,
    pub executable: PathBuf,
    pub is_terminal_editor: bool,
}

fn find_in_path(bins: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for bin in bins {
            let cand = dir.join(bin);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn find_first_existing(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|p| p.is_file()).cloned()
}

#[cfg(not(windows))]
fn parse_desktop_exec_path(desktop_text: &str) -> Option<PathBuf> {
    for raw_line in desktop_text.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix("Exec=") else {
            continue;
        };
        let rest = rest.trim();
        if rest.is_empty() {
            continue;
        }
        // Handle quoted path ("/path/with spaces/app") or unquoted token, skipping leading `env VAR=...`
        let token = if let Some(after_q) = rest.strip_prefix('"') {
            after_q.split('"').next().unwrap_or("")
        } else {
            let mut chosen = "";
            for tok in rest.split_whitespace() {
                if tok == "env" || tok.contains('=') {
                    continue;
                }
                chosen = tok;
                break;
            }
            chosen
        };
        if token.is_empty() {
            continue;
        }
        let pb = PathBuf::from(token);
        if pb.is_absolute() && pb.is_file() {
            return Some(pb);
        }
        if let Some(found) = find_in_path(&[token]) {
            return Some(found);
        }
    }
    None
}

#[cfg(not(windows))]
fn find_linux_desktop_or_appimage(id: &str, name_needles: &[&str]) -> Option<PathBuf> {
    let home = std::env::var("HOME").ok().map(PathBuf::from);
    // 1. Scan standard .desktop entry folders (catches AppImageLauncher, .deb, .rpm, /opt, Flatpak)
    let mut desktop_dirs = vec![
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    if let Some(ref h) = home {
        desktop_dirs.push(h.join(".local/share/applications"));
        desktop_dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
    }
    for dir in &desktop_dirs {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let fname_low = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let fname_matches = name_needles.iter().any(|n| fname_low.contains(n));
            if !fname_matches && !fname_low.contains(id) {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&p) {
                if let Some(exec_path) = parse_desktop_exec_path(&text) {
                    return Some(exec_path);
                }
            }
        }
    }
    // 2. Scan common AppImage directories (`~/Applications`, `~/.local/bin`, `/opt`, `~/Downloads`)
    if let Some(ref h) = home {
        for app_dir in [
            h.join("Applications"),
            h.join(".local/bin"),
            PathBuf::from("/opt"),
            h.join("Downloads"),
        ] {
            let Ok(rd) = fs::read_dir(&app_dir) else { continue };
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let low = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if low.ends_with(".appimage") && name_needles.iter().any(|n| low.contains(n)) {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub fn detect_ides() -> Vec<DetectedIde> {
    let mut out = Vec::new();
    let local_app = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let prog_files = std::env::var("ProgramFiles").ok().map(PathBuf::from);
    let prog_files_x86 = std::env::var("ProgramFiles(x86)").ok().map(PathBuf::from);
    let user_profile = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let home = std::env::var("HOME").ok().map(PathBuf::from);

    // (id, display_name, path_bins, win_subpaths_under_root, linux_abs_paths, linux_desktop_needles, is_terminal)
    let specs: &[(&str, &str, &[&str], &[&str], &[&str], &[&str], bool)] = &[
        (
            "antigravity",
            "Antigravity IDE",
            &[
                "antigravity.cmd",
                "antigravity.exe",
                "agy.cmd",
                "agy.exe",
                "antigravity",
                "agy",
            ],
            &[
                "Antigravity IDE\\Antigravity IDE.exe",
                "Antigravity\\Antigravity.exe",
                "Google Antigravity\\Antigravity.exe",
                "Google\\Antigravity\\Antigravity.exe",
            ],
            &[
                "/usr/bin/antigravity",
                "/usr/local/bin/antigravity",
                "/usr/share/antigravity/antigravity",
                "/opt/Antigravity/antigravity",
                "/opt/antigravity/antigravity",
                "/snap/bin/antigravity",
            ],
            &["antigravity"],
            false,
        ),
        (
            "vscode",
            "VS Code",
            &["code.cmd", "code.exe", "code"],
            &["Microsoft VS Code\\Code.exe"],
            &[
                "/usr/bin/code",
                "/usr/local/bin/code",
                "/usr/share/code/code",
                "/snap/bin/code",
                "/var/lib/flatpak/exports/bin/com.visualstudio.code",
            ],
            &["code.desktop", "visual-studio-code"],
            false,
        ),
        (
            "vscode-insiders",
            "VS Code Insiders",
            &["code-insiders.cmd", "code-insiders.exe", "code-insiders"],
            &["Microsoft VS Code Insiders\\Code - Insiders.exe"],
            &[
                "/usr/bin/code-insiders",
                "/usr/share/code-insiders/code-insiders",
                "/snap/bin/code-insiders",
            ],
            &["code-insiders"],
            false,
        ),
        (
            "cursor",
            "Cursor",
            &["cursor.cmd", "cursor.exe", "cursor"],
            &[
                "cursor\\Cursor.exe",
                "Cursor\\Cursor.exe",
                "cursor\\resources\\app\\bin\\cursor.cmd",
                "Cursor\\resources\\app\\bin\\cursor.cmd",
            ],
            &[
                "/usr/bin/cursor",
                "/usr/local/bin/cursor",
                "/usr/share/cursor/cursor",
                "/opt/cursor/cursor",
                "/opt/Cursor/cursor",
                "/snap/bin/cursor",
            ],
            &["cursor"],
            false,
        ),
        (
            "windsurf",
            "Windsurf",
            &["windsurf.cmd", "windsurf.exe", "windsurf"],
            &["Windsurf\\Windsurf.exe"],
            &[
                "/usr/bin/windsurf",
                "/usr/share/windsurf/windsurf",
                "/opt/windsurf/windsurf",
                "/opt/Windsurf/windsurf",
            ],
            &["windsurf"],
            false,
        ),
        (
            "zed",
            "Zed",
            &["zed.exe", "zed", "zeditor"],
            &["Zed\\Zed.exe", "Zed\\bin\\zed.exe"],
            &["/usr/bin/zed", "/usr/bin/zeditor", "/opt/zed/bin/zed"],
            &["zed"],
            false,
        ),
        (
            "rustrover",
            "RustRover",
            &["rustrover.cmd", "rustrover64.exe", "rustrover"],
            &["JetBrains\\Toolbox\\scripts\\rustrover.cmd"],
            &["/usr/bin/rustrover", "/snap/bin/rustrover"],
            &["rustrover"],
            false,
        ),
        (
            "idea",
            "IntelliJ IDEA",
            &["idea.cmd", "idea64.exe", "idea"],
            &["JetBrains\\Toolbox\\scripts\\idea.cmd"],
            &[
                "/usr/bin/idea",
                "/snap/bin/intellij-idea-community",
                "/snap/bin/intellij-idea-ultimate",
            ],
            &["jetbrains-idea", "intellij"],
            false,
        ),
        (
            "pycharm",
            "PyCharm",
            &["pycharm.cmd", "pycharm64.exe", "pycharm"],
            &["JetBrains\\Toolbox\\scripts\\pycharm.cmd"],
            &[
                "/usr/bin/pycharm",
                "/snap/bin/pycharm-community",
                "/snap/bin/pycharm-professional",
            ],
            &["pycharm"],
            false,
        ),
        (
            "nvim",
            "Neovim",
            &["nvim.exe", "nvim"],
            &["Neovim\\bin\\nvim.exe"],
            &["/usr/bin/nvim", "/usr/local/bin/nvim", "/snap/bin/nvim"],
            &[],
            true,
        ),
    ];

    for &(id, name, path_bins, win_subpaths, linux_abs, linux_needles, is_term) in specs {
        let mut found = find_in_path(path_bins);
        if found.is_none() {
            let mut extra = Vec::new();
            // Windows install roots: `%LOCALAPPDATA%\Programs\...`, `%LOCALAPPDATA%\...`, `%ProgramFiles%\...`, `%ProgramFiles(x86)%\...`, Scoop shims
            for rel in win_subpaths {
                if let Some(ref la) = local_app {
                    extra.push(la.join("Programs").join(rel));
                    extra.push(la.join(rel));
                }
                if let Some(ref pf) = prog_files {
                    extra.push(pf.join(rel));
                }
                if let Some(ref pf86) = prog_files_x86 {
                    extra.push(pf86.join(rel));
                }
            }
            if let Some(ref up) = user_profile {
                for bin in path_bins {
                    extra.push(up.join("scoop").join("shims").join(bin));
                }
            }
            // Linux direct paths & `~/.local/bin` (GUI sessions often strip `~/.local/bin` and `/snap/bin` from PATH)
            for abs in linux_abs {
                extra.push(PathBuf::from(abs));
            }
            if let Some(ref h) = home {
                for bin in path_bins {
                    extra.push(h.join(".local/bin").join(bin));
                }
                if id == "zed" {
                    extra.push(h.join(".local/zed.app/bin/zed"));
                }
            }
            found = find_first_existing(&extra);
        }
        // Windows JetBrains versioned folders (`C:\Program Files\JetBrains\RustRover 2025.x\bin\rustrover64.exe`)
        #[cfg(windows)]
        if found.is_none() && matches!(id, "rustrover" | "idea" | "pycharm") {
            let (prefix, bin_name) = match id {
                "rustrover" => ("rustrover", "rustrover64.exe"),
                "idea" => ("intellij", "idea64.exe"),
                _ => ("pycharm", "pycharm64.exe"),
            };
            if let Some(ref pf) = prog_files {
                if let Ok(rd) = fs::read_dir(pf.join("JetBrains")) {
                    for entry in rd.flatten() {
                        let low = entry.file_name().to_string_lossy().to_ascii_lowercase();
                        if low.contains(prefix) {
                            let cand = entry.path().join("bin").join(bin_name);
                            if cand.is_file() {
                                found = Some(cand);
                                break;
                            }
                        }
                    }
                }
            }
        }
        #[cfg(not(windows))]
        if found.is_none() && !linux_needles.is_empty() {
            found = find_linux_desktop_or_appimage(id, linux_needles);
        }
        #[cfg(windows)]
        let _ = linux_needles;

        if let Some(exe) = found {
            out.push(DetectedIde {
                id,
                name,
                executable: exe,
                is_terminal_editor: is_term,
            });
        }
    }
    out
}

pub fn launch_ide_target(ide: &DetectedIde, target: &Path) -> Result<(), String> {
    if ide.is_terminal_editor {
        #[cfg(windows)]
        {
            let _ = Command::new("cmd")
                .args(["/C", "start", "", "nvim"])
                .arg(target)
                .spawn()
                .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
            return Ok(());
        }
        #[cfg(not(windows))]
        {
            for term in ["x-terminal-emulator", "gnome-terminal", "konsole", "kitty", "alacritty", "xterm"] {
                if Command::new(term).args(["-e", "nvim"]).arg(target).spawn().is_ok() {
                    return Ok(());
                }
            }
            return Err("No Linux terminal found to launch Neovim".into());
        }
    }

    #[cfg(windows)]
    {
        let ext = ide
            .executable
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "cmd" || ext == "bat" {
            // Avoid cmd.exe /C double-quote stripping bug when paths contain spaces (e.g. `C:\Program Files\cursor\...`)
            let exe_s = ide.executable.to_string_lossy().replace('\'', "''");
            let tgt_s = target.to_string_lossy().replace('\'', "''");
            let ps = format!("& '{exe_s}' '{tgt_s}'");
            Command::new("powershell.exe")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
        } else {
            Command::new(&ide.executable)
                .arg(target)
                .spawn()
                .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Command::new(&ide.executable)
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to launch {}: {e}", ide.name))?;
        Ok(())
    }
}

/* ---------------- 3. Common AI Agent Harnesses & MCPFS CLIs ---------------- */

#[derive(Debug, Clone)]
pub struct DetectedAgentHarness {
    pub id: &'static str,
    pub name: &'static str,
    pub command_name: &'static str,
    pub executable: PathBuf,
    pub tagline: &'static str,
}

pub fn detect_agent_harnesses() -> Vec<DetectedAgentHarness> {
    let specs: &[(&str, &str, &str, &[&str], &str)] = &[
        (
            "claude",
            "Claude Code",
            "claude",
            &["claude.exe", "claude.cmd", "claude"],
            "Anthropic agentic coding CLI",
        ),
        (
            "codex",
            "OpenAI Codex CLI",
            "codex",
            &["codex.exe", "codex.cmd", "codex"],
            "OpenAI local coding agent CLI",
        ),
        (
            "freehand",
            "FreeHand",
            "freehand",
            &["freehand.cmd", "freehand.exe", "freehand"],
            "Minimal bash-native AI coding harness",
        ),
        (
            "gemini",
            "Gemini CLI",
            "gemini",
            &["gemini.exe", "gemini.cmd", "gemini"],
            "Google Gemini terminal agent",
        ),
        (
            "agy",
            "Antigravity CLI",
            "agy",
            &["agy.exe", "agy.cmd", "agy"],
            "Google Antigravity agent CLI",
        ),
        (
            "aider",
            "Aider",
            "aider",
            &["aider.exe", "aider"],
            "Git-native AI pair programmer",
        ),
        (
            "opencode",
            "OpenCode",
            "opencode",
            &["opencode.exe", "opencode.cmd", "opencode"],
            "Open-source terminal coding agent",
        ),
        (
            "goose",
            "Goose",
            "goose",
            &["goose.exe", "goose"],
            "Extensible local MCP agent",
        ),
        (
            "openclaw",
            "OpenClaw",
            "openclaw",
            &["openclaw.exe", "openclaw.cmd", "openclaw"],
            "Autonomous local agent harness",
        ),
        (
            "hermes",
            "Hermes Agent",
            "hermes",
            &["hermes.exe", "hermes.cmd", "hermes", "hermes-agent"],
            "Nous Research autonomous agent harness",
        ),
        (
            "pi-cli",
            "Pi CLI",
            "pi",
            &["pi.cmd", "pi.exe", "pi"],
            "Pi modular terminal coding agent",
        ),
        (
            "pi-roam",
            "Pi Roam",
            "pi-roam",
            &["pi-roam.cmd", "pi-roam.exe", "pi-roam"],
            "Pi Roam local AI web workspace & server",
        ),
        (
            "pi-durable",
            "Pi Durable",
            "pi-durable",
            &["pi-durable.cmd", "pi-durable.exe", "pi-durable"],
            "Pi Durable crash-resilient agent harness",
        ),
    ];

    let user_profile = std::env::var("USERPROFILE").ok().map(PathBuf::from);
    let local_appdata = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let appdata = std::env::var("APPDATA").ok().map(PathBuf::from);
    let home = std::env::var("HOME").ok().map(PathBuf::from);

    let mut out = Vec::new();
    for &(id, name, command_name, bins, tagline) in specs {
        let mut found = find_in_path(bins);
        if found.is_none() {
            let mut extra = Vec::new();
            for bin in bins {
                if let Some(ref up) = user_profile {
                    extra.push(up.join(".local").join("bin").join(bin));
                    extra.push(up.join("scoop").join("shims").join(bin));
                    extra.push(up.join(".cargo").join("bin").join(bin));
                    extra.push(up.join(".hermes").join("bin").join(bin));
                }
                if let Some(ref lad) = local_appdata {
                    extra.push(lad.join("hermes").join("bin").join(bin));
                    extra.push(lad.join("Pi").join("bin").join(bin));
                    extra.push(lad.join("Pi").join("install").join("bin").join(bin));
                }
                if let Some(ref ad) = appdata {
                    extra.push(ad.join("npm").join(bin));
                }
                if let Some(ref h) = home {
                    extra.push(h.join(".local/bin").join(bin));
                    extra.push(h.join(".cargo/bin").join(bin));
                    extra.push(h.join(".npm-global/bin").join(bin));
                    extra.push(h.join(".hermes/bin").join(bin));
                }
            }
            found = find_first_existing(&extra);
        }
        if let Some(exe) = found {
            out.push(DetectedAgentHarness {
                id,
                name,
                command_name,
                executable: exe,
                tagline,
            });
        }
    }
    out
}

/// Detects installed local AI desktop apps (LM Studio, Ollama, Claude Desktop, ChatGPT, Jan, AnythingLLM).
pub fn detect_ai_desktop_apps() -> Vec<DetectedIde> {
    let local_app = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let prog_files = std::env::var("ProgramFiles").ok().map(PathBuf::from);
    let home = std::env::var("HOME").ok().map(PathBuf::from);

    // (id, name, path_bins, win_rel_paths, linux_abs_paths, linux_desktop_needles)
    let specs: &[(&str, &str, &[&str], &[&str], &[&str], &[&str])] = &[
        (
            "lmstudio",
            "LM Studio",
            &["lms.exe", "lms"],
            &[
                "Programs\\LM Studio\\LM Studio.exe",
                "LM Studio\\LM Studio.exe",
                "LM-Studio\\LM Studio.exe",
            ],
            &["/usr/bin/lm-studio", "/opt/LM Studio/lm-studio"],
            &["lm-studio", "lmstudio"],
        ),
        (
            "ollama",
            "Ollama",
            &["ollama.exe", "ollama"],
            &[
                "Programs\\Ollama\\ollama app.exe",
                "Programs\\Ollama\\ollama.exe",
            ],
            &["/usr/bin/ollama", "/usr/local/bin/ollama"],
            &["ollama"],
        ),
        (
            "claude-desktop",
            "Claude Desktop",
            &[],
            &[
                "AnthropicClaude\\claude.exe",
                "Programs\\claude-desktop\\Claude.exe",
            ],
            &["/usr/bin/claude-desktop", "/opt/Claude/claude"],
            &["claude-desktop", "claude"],
        ),
        (
            "jan",
            "Jan",
            &[],
            &["Programs\\Jan\\Jan.exe", "Jan\\Jan.exe"],
            &["/usr/bin/jan", "/opt/Jan/jan"],
            &["jan"],
        ),
        (
            "anythingllm",
            "AnythingLLM",
            &[],
            &[
                "Programs\\AnythingLLMDesktop\\AnythingLLMDesktop.exe",
                "AnythingLLMDesktop\\AnythingLLMDesktop.exe",
            ],
            &["/opt/AnythingLLMDesktop/anythingllm-desktop"],
            &["anythingllm"],
        ),
    ];

    let mut out = Vec::new();
    for &(id, name, path_bins, win_rels, linux_abs, linux_needles) in specs {
        let mut extra = Vec::new();
        for rel in win_rels {
            if let Some(ref la) = local_app {
                extra.push(la.join(rel));
            }
            if let Some(ref pf) = prog_files {
                extra.push(pf.join(rel));
            }
        }
        for abs in linux_abs {
            extra.push(PathBuf::from(abs));
        }
        if let Some(ref h) = home {
            for bin in path_bins {
                extra.push(h.join(".local/bin").join(bin));
            }
        }
        // Prefer GUI executable first, then PATH binary fallback
        let mut found = find_first_existing(&extra);
        if found.is_none() && !path_bins.is_empty() {
            found = find_in_path(path_bins);
        }
        #[cfg(not(windows))]
        if found.is_none() && !linux_needles.is_empty() {
            found = find_linux_desktop_or_appimage(id, linux_needles);
        }
        #[cfg(windows)]
        let _ = linux_needles;

        if let Some(exe) = found {
            let is_cli = exe
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| {
                    let low = s.to_ascii_lowercase();
                    low == "ollama" || low == "ollama.exe" || low == "lms" || low == "lms.exe"
                })
                .unwrap_or(false);
            out.push(DetectedIde {
                id,
                name,
                executable: exe,
                is_terminal_editor: is_cli,
            });
        }
    }
    out
}

/// Launches a desktop AI app without passing a folder argument (unlike IDEs which open a workspace path).
pub fn launch_desktop_app(app: &DetectedIde) -> Result<(), String> {
    #[cfg(windows)]
    {
        Command::new(&app.executable)
            .spawn()
            .map_err(|e| format!("Failed to launch {}: {e}", app.name))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Command::new(&app.executable)
            .spawn()
            .map_err(|e| format!("Failed to launch {}: {e}", app.name))?;
        Ok(())
    }
}

pub fn detect_mcpfs_binaries() -> (Option<PathBuf>, Option<PathBuf>) {
    let find_user_or_path = |names: &[&str]| -> Option<PathBuf> {
        if let Some(p) = find_in_path(names) {
            return Some(p);
        }
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            for dir in [home.join(".local").join("bin"), home.join(".cargo").join("bin")] {
                for name in names {
                    let cand = dir.join(name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
        None
    };
    let fuse = find_user_or_path(&["mcpfs-fusefs", "mcpfs"]);
    let virtio = find_user_or_path(&["mcpfs-virtiofs"]);
    (fuse, virtio)
}

/// Checks if the WinFsp 2.x user-mode filesystem runtime is installed on Windows.
pub fn detect_winfsp_installed() -> bool {
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(base) = std::env::var(env_key) {
                let bin = PathBuf::from(base).join("WinFsp").join("bin");
                candidates.push(bin.join("winfsp-x64.dll"));
                candidates.push(bin.join("winfsp-x86.dll"));
                candidates.push(bin.join("winfsp-a64.dll"));
            }
        }
        candidates.iter().any(|p| p.is_file())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Returns the tidy VEXPL-managed directory where `mcpmount.exe` + companion `mcpfs.exe` are installed on Windows.
pub fn managed_mcpmount_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("tools").join("mcpmount")
}

/// Finds `mcpmount.exe` (either in PATH or VEXPL's `<config_dir>/tools/mcpmount/`), verifying companion `mcpfs.exe` sits next to it.
pub fn detect_mcpmount_binary(config_dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let managed = managed_mcpmount_dir(config_dir).join("mcpmount.exe");
        let cand = if managed.is_file() {
            Some(managed)
        } else {
            find_in_path(&["mcpmount.exe", "mcpmount"])
        };
        // Per Xopoko/mcpmount docs, `mcpfs.exe` companion binary MUST sit in the same folder as `mcpmount.exe`
        cand.filter(|p| p.parent().map_or(false, |d| d.join("mcpfs.exe").is_file()))
    }
    #[cfg(not(windows))]
    {
        let _ = config_dir;
        None
    }
}

/// Picks the first unused Windows drive letter starting from `M:` through `Z:` (falls back to `M:`).
pub fn pick_free_windows_drive_letter() -> String {
    #[cfg(windows)]
    {
        for letter in b'M'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            if !Path::new(&root).exists() {
                return format!("{}:", letter as char);
            }
        }
    }
    "M:".to_string()
}

/// Downloads the official `Xopoko/mcpmount` Windows x64 release zip (`mcpmount.exe` + `mcpfs.exe`)
/// cleanly into `<config_dir>/tools/mcpmount/` with zero clutter outside VEXPL's config directory.
pub fn install_mcpmount_windows(config_dir: &Path) -> Result<PathBuf, String> {
    #[cfg(not(windows))]
    {
        let _ = config_dir;
        Err("mcpmount (WinFsp) is only needed on Windows; Linux uses native mcpfs-fusefs / mcpfs-virtiofs.".to_string())
    }
    #[cfg(windows)]
    {
        const RELEASE_ZIP_URL: &str =
            "https://github.com/Xopoko/mcpmount/releases/download/v0.3.2/mcpmount-0.3.2-x86_64-pc-windows-msvc.zip";
        let dest_dir = managed_mcpmount_dir(config_dir);
        fs::create_dir_all(&dest_dir)
            .map_err(|e| format!("Could not create {}: {e}", dest_dir.display()))?;

        let zip_path = dest_dir.join("mcpmount-win.zip");
        let tmp_extract = dest_dir.join("_extract_tmp");
        let _ = fs::remove_dir_all(&tmp_extract);
        let _ = fs::remove_file(&zip_path);

        let ps_escape = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$ErrorActionPreference = 'Stop'; \
             [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             Invoke-WebRequest -Uri '{url}' -OutFile '{zip}' -UseBasicParsing; \
             Expand-Archive -Path '{zip}' -DestinationPath '{tmp}' -Force; \
             $mcpm = Get-ChildItem -Path '{tmp}' -Recurse -Filter 'mcpmount.exe' | Select-Object -First 1; \
             $shim = Get-ChildItem -Path '{tmp}' -Recurse -Filter 'mcpfs.exe' | Select-Object -First 1; \
             if (-not $mcpm -or -not $shim) {{ throw 'Release archive missing mcpmount.exe or mcpfs.exe' }}; \
             Copy-Item -LiteralPath $mcpm.FullName -Destination '{dst_mcpm}' -Force; \
             Copy-Item -LiteralPath $shim.FullName -Destination '{dst_shim}' -Force; \
             Remove-Item -LiteralPath '{zip}' -Force -ErrorAction SilentlyContinue; \
             Remove-Item -LiteralPath '{tmp}' -Recurse -Force -ErrorAction SilentlyContinue",
            url = RELEASE_ZIP_URL,
            zip = ps_escape(&zip_path),
            tmp = ps_escape(&tmp_extract),
            dst_mcpm = ps_escape(&dest_dir.join("mcpmount.exe")),
            dst_shim = ps_escape(&dest_dir.join("mcpfs.exe")),
        );

        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW);
        let out = cmd
            .output()
            .map_err(|e| format!("Failed launching PowerShell downloader: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let msg = err.trim();
            return Err(format!(
                "mcpmount download failed: {}",
                if msg.is_empty() {
                    String::from_utf8_lossy(&out.stdout).trim().to_string()
                } else {
                    msg.to_string()
                }
            ));
        }

        let exe = dest_dir.join("mcpmount.exe");
        let shim = dest_dir.join("mcpfs.exe");
        if exe.is_file() && shim.is_file() {
            Ok(exe)
        } else {
            Err("Downloaded archive did not contain both mcpmount.exe and mcpfs.exe".to_string())
        }
    }
}

/* ---------------- 4. Local AI Runtimes (Background Fast HTTP Probe) ---------------- */

#[derive(Debug, Clone)]
pub struct LocalAiRuntime {
    pub name: &'static str,
    pub endpoint: &'static str,
    pub online: bool,
    pub models: Vec<String>,
    pub detail: String,
}

fn http_get_local(port: u16, path: &str) -> Option<String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(140)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(240)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(140)));
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut buf = Vec::with_capacity(4096);
    let _ = stream.take(65536).read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf);
    if !raw.starts_with("HTTP/1.") {
        return None;
    }
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or(&raw);
    Some(body.to_string())
}

/// Extracts string values for a given JSON key (e.g. `"name"` or `"id"`) from a compact JSON response.
fn extract_json_strings_for_key(json: &str, key: &str, max_items: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let needle = format!("\"{key}\"");
    let mut rest = json;
    while let Some(idx) = rest.find(&needle) {
        rest = &rest[idx + needle.len()..];
        let after_colon = match rest.find(':') {
            Some(c) => rest[c + 1..].trim_start(),
            None => break,
        };
        if let Some(after_q) = after_colon.strip_prefix('"') {
            if let Some(end_q) = after_q.find('"') {
                let val = &after_q[..end_q];
                if !val.is_empty() && seen.insert(val.to_string()) {
                    out.push(val.to_string());
                    if out.len() >= max_items {
                        break;
                    }
                }
                rest = &after_q[end_q + 1..];
                continue;
            }
        }
    }
    out
}

pub fn probe_local_ai_runtimes() -> Vec<LocalAiRuntime> {
    let mut out = Vec::new();

    // 1. Ollama (127.0.0.1:11434)
    if let Some(body) = http_get_local(11434, "/api/tags") {
        let models = extract_json_strings_for_key(&body, "name", 16);
        let detail = if models.is_empty() {
            "Online · no local models pulled".to_string()
        } else {
            format!("Online · {} model(s)", models.len())
        };
        out.push(LocalAiRuntime {
            name: "Ollama",
            endpoint: "http://127.0.0.1:11434",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "Ollama",
            endpoint: "http://127.0.0.1:11434",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 2. LM Studio (127.0.0.1:1234)
    if let Some(body) = http_get_local(1234, "/v1/models") {
        let models = extract_json_strings_for_key(&body, "id", 16);
        let detail = format!("Online · {} model(s)", models.len());
        out.push(LocalAiRuntime {
            name: "LM Studio",
            endpoint: "http://127.0.0.1:1234",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "LM Studio",
            endpoint: "http://127.0.0.1:1234",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 3. llama.cpp server (127.0.0.1:8080)
    if let Some(body) = http_get_local(8080, "/v1/models").or_else(|| http_get_local(8080, "/health")) {
        let models = extract_json_strings_for_key(&body, "id", 8);
        let detail = if models.is_empty() {
            "Online · server ready".to_string()
        } else {
            format!("Online · {}", models[0])
        };
        out.push(LocalAiRuntime {
            name: "llama.cpp",
            endpoint: "http://127.0.0.1:8080",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "llama.cpp",
            endpoint: "http://127.0.0.1:8080",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 4. ComfyUI (127.0.0.1:8188)
    if http_get_local(8188, "/system_stats").is_some() {
        out.push(LocalAiRuntime {
            name: "ComfyUI",
            endpoint: "http://127.0.0.1:8188",
            online: true,
            models: Vec::new(),
            detail: "Online · workflow server active".to_string(),
        });
    } else {
        out.push(LocalAiRuntime {
            name: "ComfyUI",
            endpoint: "http://127.0.0.1:8188",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    // 5. vLLM / OpenAI-compatible local server (127.0.0.1:8000)
    if let Some(body) = http_get_local(8000, "/v1/models") {
        let models = extract_json_strings_for_key(&body, "id", 8);
        let detail = if models.is_empty() {
            "Online".to_string()
        } else {
            format!("Online · {} model(s)", models.len())
        };
        out.push(LocalAiRuntime {
            name: "vLLM / Local API",
            endpoint: "http://127.0.0.1:8000",
            online: true,
            models,
            detail,
        });
    } else {
        out.push(LocalAiRuntime {
            name: "vLLM / Local API",
            endpoint: "http://127.0.0.1:8000",
            online: false,
            models: Vec::new(),
            detail: "Offline".to_string(),
        });
    }

    out
}

/* ---------------- 5. Cross-Tool MCP Server Auto-Discovery ---------------- */

#[derive(Debug, Clone)]
pub struct DiscoveredMcpServer {
    pub name: String,
    pub source_tool: &'static str,
    pub target: String,
    pub args: Vec<String>,
    pub is_remote_url: bool,
}

/// Extracts a JSON string array for a given key (e.g. `"args": ["-y", "pkg"]`) from an object slice.
fn extract_json_string_array(obj: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let Some(idx) = obj.find(&needle) else {
        return Vec::new();
    };
    let rest = &obj[idx + needle.len()..];
    let Some(colon) = rest.find(':') else {
        return Vec::new();
    };
    let after_colon = rest[colon + 1..].trim_start();
    let Some(after_open) = after_colon.strip_prefix('[') else {
        return Vec::new();
    };
    let bytes = after_open.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b']' {
            break;
        }
        if b == b'"' {
            i += 1;
            let mut s = String::new();
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                }
                s.push(bytes[i] as char);
                i += 1;
            }
            out.push(s);
        }
        i += 1;
    }
    out
}

/// Parses a single-line TOML string array like `["-y", "server.js"]`.
fn parse_toml_string_array(val: &str) -> Vec<String> {
    let trimmed = val.trim();
    let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Vec::new();
    };
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let mut s = String::new();
            while i < bytes.len() && bytes[i] != quote {
                if bytes[i] == b'\\' && quote == b'"' && i + 1 < bytes.len() {
                    i += 1;
                }
                s.push(bytes[i] as char);
                i += 1;
            }
            out.push(s);
        }
        i += 1;
    }
    out
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn parse_mcp_servers_from_json(text: &str, source_tool: &'static str, out: &mut Vec<DiscoveredMcpServer>) {
    let Some(idx) = text.find("\"mcpServers\"") else {
        return;
    };
    let rest = &text[idx + "\"mcpServers\"".len()..];
    let Some(open_brace) = rest.find('{') else {
        return;
    };
    let slice = &rest[open_brace + 1..];

    // Lightweight brace-depth scanner for top-level server keys inside `"mcpServers": { ... }`
    let bytes = slice.as_bytes();
    let mut i = 0usize;
    let mut depth = 1i32;
    while i < bytes.len() && depth > 0 {
        let b = bytes[i];
        if b == b'"' && depth == 1 {
            // Candidate server name at depth 1
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            let name = slice.get(start..i).unwrap_or("").to_string();
            i += 1;
            // Find opening `{` of this server object
            while i < bytes.len() && bytes[i] != b'{' && bytes[i] != b'}' {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'{' {
                let obj_start = i;
                let mut obj_depth = 0i32;
                let mut in_str = false;
                while i < bytes.len() {
                    let c = bytes[i];
                    if c == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
                        in_str = !in_str;
                    } else if !in_str {
                        if c == b'{' {
                            obj_depth += 1;
                        } else if c == b'}' {
                            obj_depth -= 1;
                            if obj_depth == 0 {
                                let obj = &slice[obj_start..=i];
                                let url = extract_json_strings_for_key(obj, "url", 1)
                                    .into_iter()
                                    .next()
                                    .or_else(|| {
                                        extract_json_strings_for_key(obj, "serverUrl", 1)
                                            .into_iter()
                                            .next()
                                    });
                                let cmd = extract_json_strings_for_key(obj, "command", 1)
                                    .into_iter()
                                    .next();
                                let args = extract_json_string_array(obj, "args");
                                if !name.is_empty() {
                                    if let Some(u) = url {
                                        let is_remote = u.starts_with("http://") || u.starts_with("https://");
                                        out.push(DiscoveredMcpServer {
                                            name,
                                            source_tool,
                                            target: u,
                                            args: Vec::new(),
                                            is_remote_url: is_remote,
                                        });
                                    } else if let Some(c) = cmd {
                                        out.push(DiscoveredMcpServer {
                                            name,
                                            source_tool,
                                            target: c,
                                            args,
                                            is_remote_url: false,
                                        });
                                    }
                                }
                                break;
                            }
                        }
                    }
                    i += 1;
                }
            }
            i += 1;
            continue;
        }
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
        }
        i += 1;
    }
}

fn parse_mcp_servers_from_codex_toml(text: &str, out: &mut Vec<DiscoveredMcpServer>) {
    let mut cur_name: Option<String> = None;
    let mut cur_target: Option<String> = None;
    let mut cur_args: Vec<String> = Vec::new();
    let mut cur_remote = false;

    let flush = |name: &mut Option<String>,
                 target: &mut Option<String>,
                 args: &mut Vec<String>,
                 remote: &mut bool,
                 out: &mut Vec<DiscoveredMcpServer>| {
        if let (Some(n), Some(t)) = (name.take(), target.take()) {
            out.push(DiscoveredMcpServer {
                name: n,
                source_tool: "Codex",
                target: t,
                args: std::mem::take(args),
                is_remote_url: *remote,
            });
        } else {
            args.clear();
        }
        *remote = false;
    };

    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            flush(&mut cur_name, &mut cur_target, &mut cur_args, &mut cur_remote, out);
            let sec = &line[1..line.len() - 1];
            if let Some(rest) = sec.strip_prefix("mcp_servers.") {
                let sname = rest.split('.').next().unwrap_or("").trim_matches('"');
                if !sname.is_empty() {
                    cur_name = Some(sname.to_string());
                }
            }
            continue;
        }
        if cur_name.is_some() {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim();
                let val_raw = v.trim();
                let val = val_raw.trim_matches('"');
                if key == "url" {
                    cur_target = Some(val.to_string());
                    cur_remote = val.starts_with("http://") || val.starts_with("https://");
                } else if key == "command" && cur_target.is_none() {
                    cur_target = Some(val.to_string());
                    cur_remote = false;
                } else if key == "args" {
                    cur_args = parse_toml_string_array(val_raw);
                }
            }
        }
    }
    flush(&mut cur_name, &mut cur_target, &mut cur_args, &mut cur_remote, out);
}

pub fn discover_mcp_servers() -> Vec<DiscoveredMcpServer> {
    let mut out = Vec::new();
    let Some(home) = user_home_dir() else {
        return out;
    };

    let json_sources: Vec<(&'static str, PathBuf)> = vec![
        ("Antigravity", home.join(".gemini").join("antigravity").join("mcp_config.json")),
        ("Gemini CLI", home.join(".gemini").join("settings.json")),
        ("Claude Code", home.join(".claude.json")),
        ("Cursor", home.join(".cursor").join("mcp.json")),
        ("Windsurf", home.join(".codeium").join("windsurf").join("mcp_config.json")),
    ];
    for (tool, path) in json_sources {
        if let Ok(txt) = fs::read_to_string(path) {
            parse_mcp_servers_from_json(&txt, tool, &mut out);
        }
    }

    if let Ok(appdata) = std::env::var("APPDATA") {
        let claude_desktop = PathBuf::from(appdata)
            .join("Claude")
            .join("claude_desktop_config.json");
        if let Ok(txt) = fs::read_to_string(claude_desktop) {
            parse_mcp_servers_from_json(&txt, "Claude Desktop", &mut out);
        }
    }

    let codex_cfg = home.join(".codex").join("config.toml");
    if let Ok(txt) = fs::read_to_string(codex_cfg) {
        parse_mcp_servers_from_codex_toml(&txt, &mut out);
    }

    // Deduplicate by (source_tool, name)
    let mut seen = HashSet::new();
    out.retain(|s| seen.insert((s.source_tool, s.name.clone())));
    out
}

/* ---------------- 6. Pure-Rust AI Model File Header Inspector (GGUF / Safetensors) ---------------- */

#[derive(Debug, Clone)]
pub struct AiModelHeaderInfo {
    pub format: &'static str,
    pub summary: String,
}

pub fn inspect_ai_model_file(path: &Path) -> Option<AiModelHeaderInfo> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "gguf" => {
            let mut f = fs::File::open(path).ok()?;
            let mut hdr = [0u8; 24];
            f.read_exact(&mut hdr).ok()?;
            if &hdr[0..4] != b"GGUF" {
                return None;
            }
            let ver = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
            let tensors = u64::from_le_bytes([
                hdr[8], hdr[9], hdr[10], hdr[11], hdr[12], hdr[13], hdr[14], hdr[15],
            ]);
            let kvs = u64::from_le_bytes([
                hdr[16], hdr[17], hdr[18], hdr[19], hdr[20], hdr[21], hdr[22], hdr[23],
            ]);
            let fname_up = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_uppercase())
                .unwrap_or_default();
            let quant = [
                "IQ1_S", "IQ2_XXS", "IQ2_XS", "IQ3_XXS", "IQ4_XS", "Q2_K", "Q3_K_M", "Q3_K_L",
                "Q4_0", "Q4_K_S", "Q4_K_M", "Q5_0", "Q5_K_S", "Q5_K_M", "Q6_K", "Q8_0", "BF16",
                "F16", "FP16", "F32",
            ]
            .iter()
            .copied()
            .find(|q| fname_up.contains(q));
            let q_part = quant.map(|q| format!(" · {q}")).unwrap_or_default();
            Some(AiModelHeaderInfo {
                format: "GGUF",
                summary: format!("GGUF v{ver}{q_part} · {tensors} tensors · {kvs} metadata keys"),
            })
        }
        "safetensors" => {
            let mut f = fs::File::open(path).ok()?;
            let mut len_buf = [0u8; 8];
            f.read_exact(&mut len_buf).ok()?;
            let hdr_len = u64::from_le_bytes(len_buf).min(512 * 1024) as usize;
            let mut raw = vec![0u8; hdr_len];
            let n = f.read(&mut raw).ok()?;
            let text = String::from_utf8_lossy(&raw[..n]);
            let tensor_count = text.matches("\"data_offsets\"").count();
            let dtypes = extract_json_strings_for_key(&text, "dtype", 4);
            let dt_str = if dtypes.is_empty() {
                String::new()
            } else {
                format!(" · {}", dtypes.join("/"))
            };
            Some(AiModelHeaderInfo {
                format: "SAFETENSORS",
                summary: format!("Safetensors{dt_str} · {tensor_count} tensors"),
            })
        }
        "onnx" => Some(AiModelHeaderInfo {
            format: "ONNX",
            summary: "ONNX neural network graph".to_string(),
        }),
        "pt" | "pth" | "ckpt" => Some(AiModelHeaderInfo {
            format: "PYTORCH",
            summary: "PyTorch weights / checkpoint".to_string(),
        }),
        _ => None,
    }
}

/* ---------------- 7. Agent Activity Hook Bridge ---------------- */

pub fn agent_events_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("agent-events.jsonl")
}

pub fn agent_hook_snippet(config_dir: &Path) -> String {
    let p = agent_events_file_path(config_dir);
    #[cfg(windows)]
    {
        format!(
            "Add-Content -Path '{}' -Value '{{\"agent\":\"claude\",\"action\":\"edit\",\"path\":\"<FILE_PATH>\"}}'",
            p.display()
        )
    }
    #[cfg(not(windows))]
    {
        format!(
            "printf '{{\"agent\":\"claude\",\"action\":\"edit\",\"path\":\"%s\"}}\\n' \"$FILE_PATH\" >> '{}'",
            p.display()
        )
    }
}

/* ---------------- 8. Markdown Editors/Viewers, Vault Scanner & Workspace Scaffolder ---------------- */

#[derive(Debug, Clone)]
pub struct DetectedMarkdownApp {
    pub id: &'static str,
    pub name: &'static str,
    pub executable: PathBuf,
}

pub fn detect_markdown_apps() -> Vec<DetectedMarkdownApp> {
    let mut out = Vec::new();
    let local_app = std::env::var("LOCALAPPDATA").ok().map(PathBuf::from);
    let prog_files = std::env::var("ProgramFiles").ok().map(PathBuf::from);

    let specs: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "obsidian",
            "Obsidian",
            &["obsidian.exe", "obsidian"],
            &["Programs\\obsidian\\Obsidian.exe", "Obsidian\\Obsidian.exe"],
        ),
        (
            "logseq",
            "Logseq",
            &["logseq.exe", "logseq"],
            &["Logseq\\Logseq.exe"],
        ),
        (
            "typora",
            "Typora",
            &["typora.exe", "typora"],
            &["Typora\\Typora.exe"],
        ),
        (
            "marktext",
            "MarkText",
            &["marktext.exe", "marktext"],
            &["Programs\\MarkText\\MarkText.exe"],
        ),
        (
            "zettlr",
            "Zettlr",
            &["zettlr.exe", "zettlr"],
            &["Programs\\Zettlr\\Zettlr.exe"],
        ),
    ];

    for &(id, name, bins, rel_paths) in specs {
        let mut found = find_in_path(bins);
        if found.is_none() {
            let mut extra = Vec::new();
            for rel in rel_paths {
                if let Some(ref la) = local_app {
                    extra.push(la.join(rel));
                }
                if let Some(ref pf) = prog_files {
                    extra.push(pf.join(rel));
                }
            }
            found = find_first_existing(&extra);
        }
        if let Some(exe) = found {
            out.push(DetectedMarkdownApp {
                id,
                name,
                executable: exe,
            });
        }
    }
    out
}

pub fn launch_markdown_app(app: &DetectedMarkdownApp, target: &Path) -> Result<(), String> {
    Command::new(&app.executable)
        .arg(target)
        .spawn()
        .map_err(|e| format!("Failed to launch {}: {e}", app.name))?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MarkdownRole {
    AgentInstructions,
    Skill,
    Prompt,
    Readme,
    Docs,
}

impl MarkdownRole {
    pub fn badge(self) -> &'static str {
        match self {
            MarkdownRole::AgentInstructions => "AGENT",
            MarkdownRole::Skill => "SKILL",
            MarkdownRole::Prompt => "PROMPT",
            MarkdownRole::Readme => "README",
            MarkdownRole::Docs => "DOC",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            MarkdownRole::AgentInstructions => [192, 132, 252], // violet
            MarkdownRole::Skill => [127, 227, 181],             // mint
            MarkdownRole::Prompt => [251, 191, 36],             // amber
            MarkdownRole::Readme => [125, 211, 252],            // cyan
            MarkdownRole::Docs => [148, 163, 184],              // slate
        }
    }

    pub fn is_ai_context(self) -> bool {
        matches!(
            self,
            MarkdownRole::AgentInstructions | MarkdownRole::Skill | MarkdownRole::Prompt
        )
    }
}

#[derive(Debug, Clone)]
pub struct MarkdownDocSummary {
    pub path: PathBuf,
    pub rel_name: String,
    pub title: String,
    pub role: MarkdownRole,
    pub words: usize,
    pub tasks_open: usize,
    pub tasks_done: usize,
    pub wikilinks: usize,
    pub tags: Vec<String>,
}

fn classify_markdown_role(rel_lower: &str, name_lower: &str) -> MarkdownRole {
    if matches!(
        name_lower,
        "agents.md"
            | "claude.md"
            | "gemini.md"
            | "cursor.md"
            | "copilot-instructions.md"
            | ".cursorrules"
            | ".windsurfrules"
            | "system.md"
            | "instructions.md"
    ) {
        MarkdownRole::AgentInstructions
    } else if name_lower == "skill.md" || rel_lower.contains("/skills/") || rel_lower.starts_with("skills/") {
        MarkdownRole::Skill
    } else if rel_lower.contains("/prompts/")
        || rel_lower.starts_with("prompts/")
        || name_lower.contains("prompt")
    {
        MarkdownRole::Prompt
    } else if name_lower == "readme.md" || name_lower == "readme.mdx" {
        MarkdownRole::Readme
    } else {
        MarkdownRole::Docs
    }
}

/// Scans `.md` / `.mdx` / `.markdown` / `.cursorrules` / `.windsurfrules` inside `dir` (up to depth 6, max 120 docs),
/// prioritizing AI agent instructions (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `SKILL.md`, `prompts/`).
pub fn scan_markdown_folder(dir: &Path) -> Vec<MarkdownDocSummary> {
    let mut out = Vec::new();
    fn visit(root: &Path, cur: &Path, depth: usize, out: &mut Vec<MarkdownDocSummary>) {
        if depth > 6 || out.len() >= 120 {
            return;
        }
        let Ok(rd) = fs::read_dir(cur) else { return };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= 120 {
                break;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name_lower = name.to_ascii_lowercase();
            if matches!(
                name_lower.as_str(),
                ".git"
                    | "node_modules"
                    | "target"
                    | ".venv"
                    | "venv"
                    | "__pycache__"
                    | ".next"
                    | "dist"
                    | "build"
            ) {
                continue;
            }
            if p.is_dir() {
                // Allow scanning `.github` / `.claude` / `.gemini` / `.cursor` / `.codex` for AI markdown rules!
                let allow_dot_dir = matches!(
                    name_lower.as_str(),
                    ".github" | ".claude" | ".gemini" | ".cursor" | ".codex" | ".agent" | ".agents"
                );
                if name.starts_with('.') && !allow_dot_dir {
                    continue;
                }
                visit(root, &p, depth + 1, out);
            } else if p.is_file() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let is_md_or_rule = ext == "md"
                    || ext == "mdx"
                    || ext == "markdown"
                    || name_lower == ".cursorrules"
                    || name_lower == ".windsurfrules";
                if !is_md_or_rule {
                    continue;
                }
                let Ok(meta) = fs::metadata(&p) else { continue };
                if meta.len() > 2 * 1024 * 1024 {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&p) else { continue };
                let rel_name = p
                    .strip_prefix(root)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                let rel_lower = rel_name.to_ascii_lowercase();
                let role = classify_markdown_role(&rel_lower, &name_lower);
                let mut title = name.to_string();
                let mut tasks_open = 0usize;
                let mut tasks_done = 0usize;
                let mut tags = Vec::new();
                let mut tag_seen = HashSet::new();
                for line in text.lines() {
                    let tr = line.trim();
                    if title == name && tr.starts_with("# ") {
                        title = tr.trim_start_matches("# ").trim().to_string();
                    }
                    if tr.starts_with("- [ ] ") || tr.starts_with("* [ ] ") {
                        tasks_open += 1;
                    } else if tr.starts_with("- [x] ")
                        || tr.starts_with("- [X] ")
                        || tr.starts_with("* [x] ")
                        || tr.starts_with("* [X] ")
                    {
                        tasks_done += 1;
                    }
                    for word in tr.split_whitespace() {
                        if let Some(tag) = word.strip_prefix('#') {
                            let clean: String = tag
                                .chars()
                                .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_' || *c == '/')
                                .collect();
                            if !clean.is_empty()
                                && clean.chars().next().map_or(false, |c| c.is_alphabetic())
                                && tags.len() < 5
                                && tag_seen.insert(clean.clone())
                            {
                                tags.push(format!("#{clean}"));
                            }
                        }
                    }
                }
                let wikilinks = text.matches("[[").count();
                let words = text.split_whitespace().count();
                out.push(MarkdownDocSummary {
                    path: p,
                    rel_name,
                    title,
                    role,
                    words,
                    tasks_open,
                    tasks_done,
                    wikilinks,
                    tags,
                });
            }
        }
    }
    visit(dir, dir, 0, &mut out);
    // Prioritize AI instruction/skill/prompt Markdown first, then README, then Docs
    out.sort_by(|a, b| a.role.cmp(&b.role).then_with(|| a.rel_name.cmp(&b.rel_name)));
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceBlueprint {
    McpWorkspace,
    SecretSafeEnv,
    MarkdownDocs,
    PythonAiEnv,
    RustProject,
    NodeTypeScript,
    LocalAiStudio,
    GitInit,
}

pub const ALL_BLUEPRINTS: [WorkspaceBlueprint; 8] = [
    WorkspaceBlueprint::McpWorkspace,
    WorkspaceBlueprint::SecretSafeEnv,
    WorkspaceBlueprint::MarkdownDocs,
    WorkspaceBlueprint::PythonAiEnv,
    WorkspaceBlueprint::RustProject,
    WorkspaceBlueprint::NodeTypeScript,
    WorkspaceBlueprint::LocalAiStudio,
    WorkspaceBlueprint::GitInit,
];

impl WorkspaceBlueprint {
    pub fn label(self) -> &'static str {
        match self {
            WorkspaceBlueprint::McpWorkspace => "MCP & Agent Workspace",
            WorkspaceBlueprint::SecretSafeEnv => "Secret-Safe Env & .gitignore",
            WorkspaceBlueprint::MarkdownDocs => "AI Markdown Docs + Auto-Index",
            WorkspaceBlueprint::PythonAiEnv => "Python / AI Environment",
            WorkspaceBlueprint::RustProject => "Rust Project (Cargo)",
            WorkspaceBlueprint::NodeTypeScript => "Node / TypeScript App",
            WorkspaceBlueprint::LocalAiStudio => "Local AI / ComfyUI Asset Studio",
            WorkspaceBlueprint::GitInit => "Initialize Git Repository",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            WorkspaceBlueprint::McpWorkspace => {
                "Creates .mcp.json, AGENTS.md, CLAUDE.md, tools/, resources/ & skills/ for MCP + MCPFS/mcpmount"
            }
            WorkspaceBlueprint::SecretSafeEnv => {
                "Creates .env.example & shields .env / *.pem / *.key / secrets.json in .gitignore for safe Git & AI workflows"
            }
            WorkspaceBlueprint::MarkdownDocs => {
                "Creates AGENTS.md, README.md, docs/ and scans workspace .md files into docs/INDEX.md"
            }
            WorkspaceBlueprint::PythonAiEnv => {
                "Creates pyproject.toml, requirements.txt, src/main.py, notebooks/, models/ & data/"
            }
            WorkspaceBlueprint::RustProject => {
                "Creates Cargo.toml, src/main.rs, README.md & .gitignore"
            }
            WorkspaceBlueprint::NodeTypeScript => {
                "Creates package.json, tsconfig.json, src/index.ts, README.md & .gitignore"
            }
            WorkspaceBlueprint::LocalAiStudio => {
                "Creates workflows/, models/{checkpoints,loras,gguf}/, prompts/ & outputs/"
            }
            WorkspaceBlueprint::GitInit => {
                "Runs `git init` and creates a starter .gitignore if missing"
            }
        }
    }

    /// Optional follow-up shell command to run in a terminal (e.g. creating a Python `.venv`).
    pub fn setup_shell_command(self) -> Option<&'static str> {
        match self {
            WorkspaceBlueprint::PythonAiEnv => {
                if find_in_path(&["uv.exe", "uv"]).is_some() {
                    Some("uv venv .venv")
                } else if cfg!(windows) {
                    Some("python -m venv .venv")
                } else {
                    Some("python3 -m venv .venv")
                }
            }
            WorkspaceBlueprint::NodeTypeScript => Some("npm install"),
            _ => None,
        }
    }
}

fn write_if_missing(path: &Path, content: &str) -> Result<bool, String> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
    }
    fs::write(path, content).map_err(|e| format!("Failed writing {}: {e}", path.display()))?;
    Ok(true)
}

pub fn scaffold_workspace_blueprint(
    target_dir: &Path,
    blueprint: WorkspaceBlueprint,
) -> Result<String, String> {
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("Could not prepare {}: {e}", target_dir.display()))?;
    let folder_name = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace");
    let pkg_slug: String = folder_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let pkg_slug = if pkg_slug.is_empty() {
        "vexpl-project".to_string()
    } else {
        pkg_slug
    };

    let mut created = 0usize;

    match blueprint {
        WorkspaceBlueprint::McpWorkspace => {
            for sub in ["tools", "resources", "skills", "prompts"] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join(".mcp.json"),
                "{\n  \"mcpServers\": {\n    \"openai-docs\": {\n      \"url\": \"https://developers.openai.com/mcp\"\n    }\n  }\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("AGENTS.md"),
                &format!("# {folder_name} — Agent Instructions\n\n## Overview\nWorkspace configured for MCP, local AI coding agents, and VEXPL spatial navigation.\n\n## Structure\n- `tools/` — executable tool scripts / MCPFS tools\n- `resources/` — reference files & context resources\n- `skills/` — reusable agent skills\n- `prompts/` — prompt templates\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("CLAUDE.md"),
                "# Project Context\n\nSee `AGENTS.md` and `.mcp.json` for shared workspace conventions and MCP endpoints.\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("skills").join("README.md"),
                "# Skills\n\nPlace modular `SKILL.md` bundles here for agent harnesses and MCPFS `skills/`.\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::SecretSafeEnv => {
            if write_if_missing(
                &target_dir.join(".env.example"),
                "# Safe template — commit this file, NEVER commit .env\nOPENAI_API_KEY=\nANTHROPIC_API_KEY=\nGEMINI_API_KEY=\nGITHUB_TOKEN=\n",
            )? {
                created += 1;
            }
            let _ = crate::vault::shield_gitignore(target_dir)?;
            created += 1;
        }
        WorkspaceBlueprint::MarkdownDocs => {
            for sub in ["docs", "notes"] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join("README.md"),
                &format!("# {folder_name}\n\nDocumentation hub — see [docs/INDEX.md](docs/INDEX.md).\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("docs").join("architecture.md"),
                &format!("# {folder_name} Architecture\n\n## Goals\n-\n\n## Components\n-\n"),
            )? {
                created += 1;
            }
            // Scan all Markdown docs in the folder and generate a fresh docs/INDEX.md!
            let scanned = scan_markdown_folder(target_dir);
            let mut idx_md = format!("# {folder_name} — Markdown Index\n\n| File | Title | Words | Open Tasks | Tags |\n| :--- | :--- | ---: | ---: | :--- |\n");
            for d in &scanned {
                idx_md.push_str(&format!(
                    "| `{}` | {} | {} | {} | {} |\n",
                    d.rel_name,
                    d.title,
                    d.words,
                    d.tasks_open,
                    d.tags.join(" ")
                ));
            }
            fs::write(target_dir.join("docs").join("INDEX.md"), idx_md)
                .map_err(|e| format!("Failed writing docs/INDEX.md: {e}"))?;
            created += 1;
        }
        WorkspaceBlueprint::PythonAiEnv => {
            for sub in ["src", "notebooks", "models", "data", "tests"] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join("pyproject.toml"),
                &format!("[project]\nname = \"{pkg_slug}\"\nversion = \"0.1.0\"\nrequires-python = \">=3.11\"\ndependencies = []\n"),
            )? {
                created += 1;
            }
            if write_if_missing(&target_dir.join("requirements.txt"), "# Add Python packages here\n")? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("src").join("main.py"),
                "def main() -> None:\n    print(\"Environment ready.\")\n\n\nif __name__ == \"__main__\":\n    main()\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join(".env.example"),
                "# Local AI endpoints\nOLLAMA_HOST=http://127.0.0.1:11434\nOPENAI_BASE_URL=http://127.0.0.1:1234/v1\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join(".gitignore"),
                ".venv/\n__pycache__/\n*.pyc\n.env\nmodels/*.gguf\nmodels/*.safetensors\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::RustProject => {
            fs::create_dir_all(target_dir.join("src")).map_err(|e| format!("mkdir src: {e}"))?;
            if write_if_missing(
                &target_dir.join("Cargo.toml"),
                &format!("[package]\nname = \"{pkg_slug}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("src").join("main.rs"),
                "fn main() {\n    println!(\"Hello from Rust!\");\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(&target_dir.join(".gitignore"), "/target\n")? {
                created += 1;
            }
        }
        WorkspaceBlueprint::NodeTypeScript => {
            fs::create_dir_all(target_dir.join("src")).map_err(|e| format!("mkdir src: {e}"))?;
            if write_if_missing(
                &target_dir.join("package.json"),
                &format!("{{\n  \"name\": \"{pkg_slug}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"scripts\": {{\n    \"dev\": \"tsx src/index.ts\",\n    \"build\": \"tsc\"\n  }}\n}}\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("tsconfig.json"),
                "{\n  \"compilerOptions\": {\n    \"target\": \"ES2022\",\n    \"module\": \"NodeNext\",\n    \"moduleResolution\": \"NodeNext\",\n    \"strict\": true,\n    \"outDir\": \"dist\"\n  },\n  \"include\": [\"src\"]\n}\n",
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("src").join("index.ts"),
                "console.log(\"TypeScript workspace ready.\");\n",
            )? {
                created += 1;
            }
            if write_if_missing(&target_dir.join(".gitignore"), "node_modules/\ndist/\n.env\n")? {
                created += 1;
            }
        }
        WorkspaceBlueprint::LocalAiStudio => {
            for sub in [
                "workflows",
                "models/checkpoints",
                "models/loras",
                "models/gguf",
                "prompts",
                "outputs",
            ] {
                fs::create_dir_all(target_dir.join(sub))
                    .map_err(|e| format!("mkdir {sub}: {e}"))?;
            }
            if write_if_missing(
                &target_dir.join("README.md"),
                &format!("# {folder_name} — Local AI Studio\n\nOrganized for GGUF / Safetensors weights, ComfyUI workflows, prompt libraries, and generated outputs.\n"),
            )? {
                created += 1;
            }
            if write_if_missing(
                &target_dir.join("prompts").join("starter.md"),
                "# Prompt Library\n\n## System\n-\n\n## Image / Workflow\n-\n",
            )? {
                created += 1;
            }
        }
        WorkspaceBlueprint::GitInit => {
            let mut cmd = Command::new("git");
            cmd.args(["init"]).current_dir(target_dir);
            #[cfg(windows)]
            cmd.creation_flags(CREATE_NO_WINDOW);
            let out = cmd
                .output()
                .map_err(|e| format!("Could not run `git init`: {e}"))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(format!("git init failed: {}", err.trim()));
            }
            let _ = write_if_missing(
                &target_dir.join(".gitignore"),
                ".DS_Store\nThumbs.db\n.env\n",
            )?;
            return Ok(format!(
                "Initialized Git repository in {}",
                target_dir.display()
            ));
        }
    }

    Ok(format!(
        "Set up {} in {} ({created} starter files created; existing files preserved)",
        blueprint.label(),
        target_dir.display()
    ))
}

/* ---------------- Background Refresh Snapshot ---------------- */

#[derive(Debug, Clone, Default)]
pub struct AiEcosystemSnapshot {
    pub ides: Vec<DetectedIde>,
    pub ai_apps: Vec<DetectedIde>,
    pub markdown_apps: Vec<DetectedMarkdownApp>,
    pub harnesses: Vec<DetectedAgentHarness>,
    pub runtimes: Vec<LocalAiRuntime>,
    pub mcp_servers: Vec<DiscoveredMcpServer>,
    pub mcpfs_fuse_bin: Option<PathBuf>,
    pub mcpfs_virtio_bin: Option<PathBuf>,
    pub winfsp_installed: bool,
    pub mcpmount_bin: Option<PathBuf>,
}

pub fn scan_ai_ecosystem_blocking(config_dir: &Path) -> AiEcosystemSnapshot {
    let (mcpfs_fuse_bin, mcpfs_virtio_bin) = detect_mcpfs_binaries();
    let winfsp_installed = detect_winfsp_installed();
    let mcpmount_bin = detect_mcpmount_binary(config_dir);
    AiEcosystemSnapshot {
        ides: detect_ides(),
        ai_apps: detect_ai_desktop_apps(),
        markdown_apps: detect_markdown_apps(),
        harnesses: detect_agent_harnesses(),
        runtimes: probe_local_ai_runtimes(),
        mcp_servers: discover_mcp_servers(),
        mcpfs_fuse_bin,
        mcpfs_virtio_bin,
        winfsp_installed,
        mcpmount_bin,
    }
}
