use chrono::Local;
use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalLineKind {
    Command,
    Stdout,
    Stderr,
    SystemOk,
    SystemErr,
}

#[derive(Debug, Clone)]
pub struct TerminalLine {
    pub time_str: String,
    pub kind: TerminalLineKind,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct DetectedProjectCommand {
    pub label: String,
    pub command: String,
    pub badge: &'static str,
    pub rgb: [u8; 3],
}

#[derive(Debug)]
enum RunnerMsg {
    Line(TerminalLineKind, String),
    Done { exit_code: i32, elapsed_ms: u128 },
}

pub struct EmbeddedTerminalState {
    pub input: String,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    pub lines: VecDeque<TerminalLine>,
    pub sync_cwd_to_voxel: bool,
    pub custom_cwd: Option<PathBuf>,
    pub running_cmd: Option<String>,
    pub running_pid: Arc<Mutex<Option<u32>>>,
    pub cancel_flag: Arc<AtomicBool>,
    pub scroll_to_bottom: bool,
    pub detected_cache_dir: PathBuf,
    pub detected_commands: Vec<DetectedProjectCommand>,
    tx: Sender<RunnerMsg>,
    rx: Mutex<Receiver<RunnerMsg>>,
}

impl Default for EmbeddedTerminalState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            input: String::new(),
            history: Vec::new(),
            history_idx: None,
            lines: VecDeque::new(),
            sync_cwd_to_voxel: true,
            custom_cwd: None,
            running_cmd: None,
            running_pid: Arc::new(Mutex::new(None)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            scroll_to_bottom: false,
            detected_cache_dir: PathBuf::new(),
            detected_commands: Vec::new(),
            tx,
            rx: Mutex::new(rx),
        }
    }
}

impl EmbeddedTerminalState {
    pub fn is_running(&self) -> bool {
        self.running_cmd.is_some()
    }

    pub fn effective_cwd(&self, focused_folder: &Path) -> PathBuf {
        if self.sync_cwd_to_voxel {
            focused_folder.to_path_buf()
        } else {
            self.custom_cwd
                .clone()
                .filter(|p| p.is_dir())
                .unwrap_or_else(|| focused_folder.to_path_buf())
        }
    }

    pub fn push_line(&mut self, kind: TerminalLineKind, text: String) {
        self.lines.push_back(TerminalLine {
            time_str: Local::now().format("%H:%M:%S").to_string(),
            kind,
            text,
        });
        while self.lines.len() > 1500 {
            self.lines.pop_front();
        }
        self.scroll_to_bottom = true;
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    pub fn all_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn poll(&mut self) {
        let mut msgs = Vec::new();
        if let Ok(rx) = self.rx.lock() {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            match m {
                RunnerMsg::Line(kind, text) => self.push_line(kind, text),
                RunnerMsg::Done {
                    exit_code,
                    elapsed_ms,
                } => {
                    self.running_cmd = None;
                    if let Ok(mut slot) = self.running_pid.lock() {
                        *slot = None;
                    }
                    let secs = elapsed_ms as f64 / 1000.0;
                    if exit_code == 0 {
                        self.push_line(
                            TerminalLineKind::SystemOk,
                            format!("[exit 0 · {secs:.2}s]"),
                        );
                    } else if self.cancel_flag.load(Ordering::Relaxed) {
                        self.push_line(
                            TerminalLineKind::SystemErr,
                            format!("[stopped by user · {secs:.2}s]"),
                        );
                    } else {
                        self.push_line(
                            TerminalLineKind::SystemErr,
                            format!("[exit {exit_code} · {secs:.2}s]"),
                        );
                    }
                }
            }
        }
    }

    pub fn stop_running(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        let pid_opt = self.running_pid.lock().ok().and_then(|g| *g);
        if let Some(pid) = pid_opt {
            kill_process_tree(pid);
        }
    }

    pub fn run_command(&mut self, raw_cmd: &str, cwd: &Path) {
        let cmd_str = raw_cmd.trim().to_string();
        if cmd_str.is_empty() {
            return;
        }
        if self.is_running() {
            self.stop_running();
        }
        if self.history.last().map(|s| s.as_str()) != Some(cmd_str.as_str()) {
            self.history.push(cmd_str.clone());
            if self.history.len() > 80 {
                self.history.remove(0);
            }
        }
        self.history_idx = None;

        // Handle simple `cd <dir>` directly so custom_cwd updates seamlessly
        if let Some(rest) = cmd_str.strip_prefix("cd ").map(|s| s.trim().trim_matches('"')) {
            let target = if Path::new(rest).is_absolute() {
                PathBuf::from(rest)
            } else {
                cwd.join(rest)
            };
            if target.is_dir() {
                let resolved = fs::canonicalize(&target).unwrap_or(target);
                self.sync_cwd_to_voxel = false;
                self.custom_cwd = Some(resolved.clone());
                self.push_line(
                    TerminalLineKind::SystemOk,
                    format!("$ cd {} (Sync to Voxel paused)", resolved.display()),
                );
            } else {
                self.push_line(
                    TerminalLineKind::SystemErr,
                    format!("cd: directory not found: {}", target.display()),
                );
            }
            return;
        }

        let dir_name = cwd
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(".");
        self.push_line(
            TerminalLineKind::Command,
            format!("{dir_name}> {cmd_str}"),
        );
        self.running_cmd = Some(cmd_str.clone());
        self.cancel_flag.store(false, Ordering::Relaxed);

        let tx = self.tx.clone();
        let pid_slot = self.running_pid.clone();
        let cwd_owned = cwd.to_path_buf();
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut proc_cmd = if cfg!(windows) {
                let mut c = Command::new("powershell.exe");
                c.args(["-NoProfile", "-Command", &cmd_str]);
                #[cfg(windows)]
                c.creation_flags(CREATE_NO_WINDOW);
                c
            } else {
                let mut c = Command::new("/bin/sh");
                c.args(["-c", &cmd_str]);
                c
            };
            proc_cmd
                .current_dir(&cwd_owned)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let Ok(mut child) = proc_cmd.spawn() else {
                let _ = tx.send(RunnerMsg::Line(
                    TerminalLineKind::SystemErr,
                    "Failed to launch shell process.".to_string(),
                ));
                let _ = tx.send(RunnerMsg::Done {
                    exit_code: -1,
                    elapsed_ms: started.elapsed().as_millis(),
                });
                return;
            };
            if let Ok(mut slot) = pid_slot.lock() {
                *slot = Some(child.id());
            }

            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let tx_out = tx.clone();
            let h_out = std::thread::spawn(move || {
                if let Some(out) = stdout {
                    let reader = BufReader::new(out);
                    for line in reader.lines().map_while(Result::ok) {
                        let clean = strip_ansi_codes(&line);
                        let _ = tx_out.send(RunnerMsg::Line(TerminalLineKind::Stdout, clean));
                    }
                }
            });
            let tx_err = tx.clone();
            let h_err = std::thread::spawn(move || {
                if let Some(err) = stderr {
                    let reader = BufReader::new(err);
                    for line in reader.lines().map_while(Result::ok) {
                        let clean = strip_ansi_codes(&line);
                        let _ = tx_err.send(RunnerMsg::Line(TerminalLineKind::Stderr, clean));
                    }
                }
            });

            let status = child.wait();
            let _ = h_out.join();
            let _ = h_err.join();
            let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
            let _ = tx.send(RunnerMsg::Done {
                exit_code: code,
                elapsed_ms: started.elapsed().as_millis(),
            });
        });
    }

    pub fn refresh_detected_commands(&mut self, folder: &Path, workspace_root: &Path) {
        if self.detected_cache_dir == folder {
            return;
        }
        self.detected_cache_dir = folder.to_path_buf();
        self.detected_commands = detect_project_commands(folder, workspace_root);
    }
}

fn kill_process_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Strips ANSI CSI escape sequences so shell output renders cleanly in monospace UI.
pub fn strip_ansi_codes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                let _ = chars.next();
                while let Some(nc) = chars.next() {
                    if ('@'..='~').contains(&nc) {
                        break;
                    }
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// Detects project commands from Cargo.toml, package.json, pyproject.toml, go.mod, and Makefile.
pub fn detect_project_commands(folder: &Path, workspace_root: &Path) -> Vec<DetectedProjectCommand> {
    let mut out = Vec::new();
    let check_dir = if folder.join("Cargo.toml").is_file()
        || folder.join("package.json").is_file()
        || folder.join("pyproject.toml").is_file()
        || folder.join("go.mod").is_file()
        || folder.join("Makefile").is_file()
    {
        folder
    } else {
        workspace_root
    };

    if check_dir.join("Cargo.toml").is_file() {
        out.push(DetectedProjectCommand {
            label: "cargo test".into(),
            command: "cargo test".into(),
            badge: "RS",
            rgb: [251, 146, 60],
        });
        out.push(DetectedProjectCommand {
            label: "cargo check".into(),
            command: "cargo check".into(),
            badge: "RS",
            rgb: [251, 146, 60],
        });
        out.push(DetectedProjectCommand {
            label: "cargo build".into(),
            command: "cargo build".into(),
            badge: "RS",
            rgb: [251, 146, 60],
        });
    }

    if let Ok(pkg) = fs::read_to_string(check_dir.join("package.json")) {
        for script in extract_package_json_scripts(&pkg).into_iter().take(5) {
            out.push(DetectedProjectCommand {
                label: format!("npm run {script}"),
                command: format!("npm run {script}"),
                badge: "JS",
                rgb: [56, 189, 248],
            });
        }
    }

    if check_dir.join("pyproject.toml").is_file()
        || check_dir.join("pytest.ini").is_file()
        || check_dir.join("requirements.txt").is_file()
    {
        out.push(DetectedProjectCommand {
            label: "pytest".into(),
            command: "pytest".into(),
            badge: "PY",
            rgb: [52, 211, 153],
        });
    }

    if check_dir.join("go.mod").is_file() {
        out.push(DetectedProjectCommand {
            label: "go test ./...".into(),
            command: "go test ./...".into(),
            badge: "GO",
            rgb: [34, 211, 238],
        });
    }

    if check_dir.join(".git").exists() || workspace_root.join(".git").exists() {
        out.push(DetectedProjectCommand {
            label: "git status".into(),
            command: "git status -sb".into(),
            badge: "GIT",
            rgb: [251, 191, 36],
        });
    }

    out.push(DetectedProjectCommand {
        label: if cfg!(windows) { "dir" } else { "ls -la" }.into(),
        command: if cfg!(windows) {
            "Get-ChildItem | Format-Table Name, Length, LastWriteTime -AutoSize"
        } else {
            "ls -la"
        }
        .into(),
        badge: "SH",
        rgb: [148, 163, 184],
    });

    out
}

fn extract_package_json_scripts(text: &str) -> Vec<String> {
    let Some(idx) = text.find("\"scripts\"") else {
        return Vec::new();
    };
    let rest = &text[idx + 9..];
    let Some(open) = rest.find('{') else {
        return Vec::new();
    };
    let body = &rest[open + 1..];
    let mut depth = 1usize;
    let mut end = body.len();
    for (i, ch) in body.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    let slice = &body[..end];
    let mut names = Vec::new();
    for line in slice.lines() {
        let trimmed = line.trim();
        if let Some(after_q) = trimmed.strip_prefix('"') {
            if let Some((key, rest)) = after_q.split_once('"') {
                if rest.trim_start().starts_with(':') && !key.is_empty() {
                    names.push(key.to_string());
                }
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_ansi_and_detect_project_scripts() {
        assert_eq!(strip_ansi_codes("\x1b[32mhello\x1b[0m world\r"), "hello world");

        let pkg = r#"{
            "name": "demo",
            "scripts": {
                "dev": "vite",
                "build": "vite build",
                "test": "vitest"
            }
        }"#;
        let scripts = extract_package_json_scripts(pkg);
        assert_eq!(scripts, vec!["dev", "build", "test"]);

        let dir = std::env::temp_dir().join(format!("vexpl_term_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nname = \"t\"\n").unwrap();
        fs::write(dir.join("package.json"), pkg).unwrap();

        let cmds = detect_project_commands(&dir, &dir);
        assert!(cmds.iter().any(|c| c.command == "cargo test"));
        assert!(cmds.iter().any(|c| c.command == "npm run dev"));

        let _ = fs::remove_dir_all(&dir);
    }
}
