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

#[cfg(unix)]
use std::os::unix::process::CommandExt as UnixCommandExt;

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
    /// Working directory where the manifest or script actually lives (falls back to focused folder).
    pub cwd: Option<PathBuf>,
}

#[derive(Debug)]
enum RunnerMsg {
    Line(u64, TerminalLineKind, String),
    Done {
        run_id: u64,
        exit_code: i32,
        elapsed_ms: u128,
    },
}

pub struct EmbeddedTerminalState {
    pub input: String,
    pub history: Vec<String>,
    pub history_idx: Option<usize>,
    pub lines: VecDeque<TerminalLine>,
    pub sync_cwd_to_voxel: bool,
    pub custom_cwd: Option<PathBuf>,
    pub running_cmd: Option<String>,
    pub current_run_id: u64,
    pub running_pid: Arc<Mutex<Option<(u64, u32)>>>,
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
            current_run_id: 0,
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
                RunnerMsg::Line(run_id, kind, text) => {
                    if run_id == self.current_run_id {
                        self.push_line(kind, text);
                    }
                }
                RunnerMsg::Done {
                    run_id,
                    exit_code,
                    elapsed_ms,
                } => {
                    if run_id != self.current_run_id {
                        continue;
                    }
                    self.running_cmd = None;
                    if let Ok(mut slot) = self.running_pid.lock() {
                        if slot.map(|(rid, _)| rid) == Some(run_id) {
                            *slot = None;
                        }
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
        let pid_opt = self.running_pid.lock().ok().and_then(|g| *g).map(|(_, pid)| pid);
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
        self.current_run_id = self.current_run_id.wrapping_add(1).max(1);
        let run_id = self.current_run_id;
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
                #[cfg(unix)]
                c.process_group(0);
                c
            };
            proc_cmd
                .current_dir(&cwd_owned)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let Ok(mut child) = proc_cmd.spawn() else {
                let _ = tx.send(RunnerMsg::Line(
                    run_id,
                    TerminalLineKind::SystemErr,
                    "Failed to launch shell process.".to_string(),
                ));
                let _ = tx.send(RunnerMsg::Done {
                    run_id,
                    exit_code: -1,
                    elapsed_ms: started.elapsed().as_millis(),
                });
                return;
            };
            if let Ok(mut slot) = pid_slot.lock() {
                *slot = Some((run_id, child.id()));
            }

            let stdout = child.stdout.take();
            let stderr = child.stderr.take();
            let tx_out = tx.clone();
            let h_out = std::thread::spawn(move || {
                if let Some(out) = stdout {
                    let reader = BufReader::new(out);
                    for line in reader.lines().map_while(Result::ok) {
                        let clean = strip_ansi_codes(&line);
                        let _ = tx_out.send(RunnerMsg::Line(run_id, TerminalLineKind::Stdout, clean));
                    }
                }
            });
            let tx_err = tx.clone();
            let h_err = std::thread::spawn(move || {
                if let Some(err) = stderr {
                    let reader = BufReader::new(err);
                    for line in reader.lines().map_while(Result::ok) {
                        let clean = strip_ansi_codes(&line);
                        let _ = tx_err.send(RunnerMsg::Line(run_id, TerminalLineKind::Stderr, clean));
                    }
                }
            });

            let status = child.wait();
            let _ = h_out.join();
            let _ = h_err.join();
            let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
            let _ = tx.send(RunnerMsg::Done {
                run_id,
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
        // Negative PID targets the entire process group created via `process_group(0)`
        let pgid = format!("-{pid}");
        let _ = Command::new("kill")
            .args(["-TERM", &pgid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Quotes an argument unconditionally for the platform's embedded shell (PowerShell on Windows, POSIX sh on Unix).
pub fn quote_shell_arg(arg: &str) -> String {
    let clean: String = arg.chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).collect();
    if cfg!(windows) {
        format!("'{}'", clean.replace('\'', "''"))
    } else {
        format!("'{}'", clean.replace('\'', "'\\''"))
    }
}

/// Keeps clean identifier tokens (`dev`, `build`, `check`) readable without extra quotes,
/// while single-quoting anything containing spaces, leading dashes, or shell metacharacters.
fn quote_shell_token_if_needed(tok: &str) -> String {
    let is_plain = !tok.is_empty()
        && !tok.starts_with('-')
        && tok
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '/'));
    if is_plain {
        tok.to_string()
    } else {
        quote_shell_arg(tok)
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

fn dir_has_any_manifest(dir: &Path) -> bool {
    const MARKERS: &[&str] = &[
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "pytest.ini",
        "requirements.txt",
        "go.mod",
        "Makefile",
        "GNUmakefile",
        "justfile",
        ".justfile",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "CMakeLists.txt",
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ];
    if MARKERS.iter().any(|m| dir.join(m).is_file()) {
        return true;
    }
    has_extension_in_dir(dir, &["sln", "csproj", "fsproj"])
}

fn has_extension_in_dir(dir: &Path, exts: &[&str]) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    for entry in rd.flatten().take(128) {
        let p = entry.path();
        if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            if exts.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
                return true;
            }
        }
    }
    false
}

/// Detects project & script commands universally across Rust, JS/TS (npm/pnpm/yarn/bun),
/// Python (uv/poetry/.venv/pytest), Go, Makefile, justfile, .NET, Docker Compose, Java/Gradle,
/// CMake, Git, and standalone runnable scripts in the focused folder.
pub fn detect_project_commands(folder: &Path, workspace_root: &Path) -> Vec<DetectedProjectCommand> {
    let mut out = Vec::new();
    let check_dir = if dir_has_any_manifest(folder) {
        folder
    } else {
        workspace_root
    };
    let manifest_cwd = Some(check_dir.to_path_buf());

    // 1. Rust (Cargo.toml)
    if check_dir.join("Cargo.toml").is_file() {
        out.push(DetectedProjectCommand {
            label: "cargo test".into(),
            command: "cargo test".into(),
            badge: "RS",
            rgb: [251, 146, 60],
            cwd: manifest_cwd.clone(),
        });
        out.push(DetectedProjectCommand {
            label: "cargo check".into(),
            command: "cargo check".into(),
            badge: "RS",
            rgb: [251, 146, 60],
            cwd: manifest_cwd.clone(),
        });
        out.push(DetectedProjectCommand {
            label: "cargo build".into(),
            command: "cargo build".into(),
            badge: "RS",
            rgb: [251, 146, 60],
            cwd: manifest_cwd.clone(),
        });
    }

    // 2. JavaScript / TypeScript (package.json with bun / pnpm / yarn / npm lockfile detection)
    if let Ok(pkg) = fs::read_to_string(check_dir.join("package.json")) {
        let (pm_prefix, pm_badge) = if check_dir.join("bun.lock").is_file()
            || check_dir.join("bun.lockb").is_file()
            || workspace_root.join("bun.lock").is_file()
            || workspace_root.join("bun.lockb").is_file()
        {
            ("bun run", "BUN")
        } else if check_dir.join("pnpm-lock.yaml").is_file()
            || workspace_root.join("pnpm-lock.yaml").is_file()
        {
            ("pnpm run", "PNPM")
        } else if check_dir.join("yarn.lock").is_file()
            || workspace_root.join("yarn.lock").is_file()
        {
            ("yarn", "YARN")
        } else {
            ("npm run", "NPM")
        };
        for script in extract_package_json_scripts(&pkg).into_iter().take(5) {
            let quoted = quote_shell_token_if_needed(&script);
            out.push(DetectedProjectCommand {
                label: format!("{pm_prefix} {script}"),
                command: format!("{pm_prefix} {quoted}"),
                badge: pm_badge,
                rgb: [56, 189, 248],
                cwd: manifest_cwd.clone(),
            });
        }
    }

    // 3. Python (uv / poetry / local .venv / pytest)
    if check_dir.join("pyproject.toml").is_file()
        || check_dir.join("pytest.ini").is_file()
        || check_dir.join("requirements.txt").is_file()
    {
        let (py_label, py_cmd) = if check_dir.join("uv.lock").is_file()
            || workspace_root.join("uv.lock").is_file()
        {
            ("uv run pytest".to_string(), "uv run pytest".to_string())
        } else if check_dir.join("poetry.lock").is_file()
            || workspace_root.join("poetry.lock").is_file()
        {
            ("poetry run pytest".to_string(), "poetry run pytest".to_string())
        } else {
            let venv_pytest = if cfg!(windows) {
                [".venv\\Scripts\\pytest.exe", "venv\\Scripts\\pytest.exe"]
                    .iter()
                    .find(|rel| check_dir.join(rel).is_file())
                    .map(|rel| format!(".\\{rel}"))
            } else {
                [".venv/bin/pytest", "venv/bin/pytest"]
                    .iter()
                    .find(|rel| check_dir.join(rel).is_file())
                    .map(|rel| format!("./{rel}"))
            };
            match venv_pytest {
                Some(vp) => ("venv pytest".to_string(), vp),
                None => ("pytest".to_string(), "pytest".to_string()),
            }
        };
        out.push(DetectedProjectCommand {
            label: py_label,
            command: py_cmd,
            badge: "PY",
            rgb: [52, 211, 153],
            cwd: manifest_cwd.clone(),
        });
    }

    // 4. Go
    if check_dir.join("go.mod").is_file() {
        out.push(DetectedProjectCommand {
            label: "go test ./...".into(),
            command: "go test ./...".into(),
            badge: "GO",
            rgb: [34, 211, 238],
            cwd: manifest_cwd.clone(),
        });
        out.push(DetectedProjectCommand {
            label: "go build ./...".into(),
            command: "go build ./...".into(),
            badge: "GO",
            rgb: [34, 211, 238],
            cwd: manifest_cwd.clone(),
        });
    }

    // 5. Makefile / GNUmakefile targets
    let makefile_path = if check_dir.join("Makefile").is_file() {
        Some(check_dir.join("Makefile"))
    } else if check_dir.join("GNUmakefile").is_file() {
        Some(check_dir.join("GNUmakefile"))
    } else {
        None
    };
    if let Some(mf) = makefile_path {
        if let Ok(raw) = fs::read_to_string(&mf) {
            for target in extract_makefile_targets(&raw).into_iter().take(4) {
                let quoted = quote_shell_token_if_needed(&target);
                out.push(DetectedProjectCommand {
                    label: format!("make {target}"),
                    command: format!("make {quoted}"),
                    badge: "MK",
                    rgb: [192, 132, 252],
                    cwd: manifest_cwd.clone(),
                });
            }
        }
    }

    // 6. justfile / .justfile recipes
    let just_path = if check_dir.join("justfile").is_file() {
        Some(check_dir.join("justfile"))
    } else if check_dir.join(".justfile").is_file() {
        Some(check_dir.join(".justfile"))
    } else {
        None
    };
    if let Some(jf) = just_path {
        if let Ok(raw) = fs::read_to_string(&jf) {
            for recipe in extract_justfile_recipes(&raw).into_iter().take(4) {
                let quoted = quote_shell_token_if_needed(&recipe);
                out.push(DetectedProjectCommand {
                    label: format!("just {recipe}"),
                    command: format!("just {quoted}"),
                    badge: "JST",
                    rgb: [192, 132, 252],
                    cwd: manifest_cwd.clone(),
                });
            }
        }
    }

    // 7. .NET / C# / F#
    if has_extension_in_dir(check_dir, &["sln", "csproj", "fsproj"]) {
        out.push(DetectedProjectCommand {
            label: "dotnet build".into(),
            command: "dotnet build".into(),
            badge: "NET",
            rgb: [129, 140, 248],
            cwd: manifest_cwd.clone(),
        });
        out.push(DetectedProjectCommand {
            label: "dotnet test".into(),
            command: "dotnet test".into(),
            badge: "NET",
            rgb: [129, 140, 248],
            cwd: manifest_cwd.clone(),
        });
    }

    // 8. Docker Compose
    if check_dir.join("docker-compose.yml").is_file()
        || check_dir.join("docker-compose.yaml").is_file()
        || check_dir.join("compose.yml").is_file()
        || check_dir.join("compose.yaml").is_file()
    {
        out.push(DetectedProjectCommand {
            label: "docker compose ps".into(),
            command: "docker compose ps".into(),
            badge: "DOC",
            rgb: [56, 189, 248],
            cwd: manifest_cwd.clone(),
        });
        out.push(DetectedProjectCommand {
            label: "docker compose up -d".into(),
            command: "docker compose up -d".into(),
            badge: "DOC",
            rgb: [56, 189, 248],
            cwd: manifest_cwd.clone(),
        });
    }

    // 9. Java / Kotlin (Maven / Gradle)
    if check_dir.join("pom.xml").is_file() {
        out.push(DetectedProjectCommand {
            label: "mvn test".into(),
            command: "mvn test".into(),
            badge: "JVM",
            rgb: [248, 113, 113],
            cwd: manifest_cwd.clone(),
        });
    } else if check_dir.join("build.gradle").is_file() || check_dir.join("build.gradle.kts").is_file() {
        let gcmd = if cfg!(windows) && check_dir.join("gradlew.bat").is_file() {
            ".\\gradlew.bat test"
        } else if !cfg!(windows) && check_dir.join("gradlew").is_file() {
            "./gradlew test"
        } else {
            "gradle test"
        };
        out.push(DetectedProjectCommand {
            label: "gradle test".into(),
            command: gcmd.into(),
            badge: "JVM",
            rgb: [248, 113, 113],
            cwd: manifest_cwd.clone(),
        });
    }

    // 10. CMake
    if check_dir.join("CMakeLists.txt").is_file() {
        out.push(DetectedProjectCommand {
            label: "cmake --build build".into(),
            command: "cmake --build build".into(),
            badge: "CMK",
            rgb: [148, 163, 184],
            cwd: manifest_cwd.clone(),
        });
    }

    // 11. Standalone runnable scripts directly inside the focused folder (up to 4)
    if let Ok(rd) = fs::read_dir(folder) {
        let mut scripts: Vec<String> = rd
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if !p.is_file() {
                    return None;
                }
                let name = p.file_name()?.to_str()?.to_string();
                let ext = p.extension()?.to_str()?.to_ascii_lowercase();
                let allowed = if cfg!(windows) {
                    matches!(ext.as_str(), "ps1" | "bat" | "cmd" | "py")
                } else {
                    matches!(ext.as_str(), "sh" | "py")
                };
                if allowed && !name.starts_with('.') {
                    Some(name)
                } else {
                    None
                }
            })
            .collect();
        scripts.sort();
        for name in scripts.into_iter().take(4) {
            let ext = Path::new(&name)
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let cmd = match ext.as_str() {
                "ps1" => {
                    let q = quote_shell_arg(&format!(".\\{name}"));
                    format!("powershell -NoProfile -ExecutionPolicy Bypass -File {q}")
                }
                "bat" | "cmd" => {
                    let q = quote_shell_arg(&format!(".\\{name}"));
                    format!("& {q}")
                }
                "sh" => {
                    let q = quote_shell_arg(&format!("./{name}"));
                    format!("sh {q}")
                }
                "py" => {
                    let q = quote_shell_arg(&name);
                    if cfg!(windows) {
                        format!("python {q}")
                    } else {
                        format!("python3 {q}")
                    }
                }
                _ => continue,
            };
            out.push(DetectedProjectCommand {
                label: name,
                command: cmd,
                badge: "SCR",
                rgb: [127, 227, 181],
                cwd: Some(folder.to_path_buf()),
            });
        }
    }

    // 12. Git
    if check_dir.join(".git").exists() || workspace_root.join(".git").exists() {
        out.push(DetectedProjectCommand {
            label: "git status".into(),
            command: "git status -sb".into(),
            badge: "GIT",
            rgb: [251, 191, 36],
            cwd: Some(folder.to_path_buf()),
        });
    }

    // 13. Universal OS fallback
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
        cwd: Some(folder.to_path_buf()),
    });

    out
}

fn extract_makefile_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('\t') || line.starts_with(' ') || line.starts_with('#') {
            continue;
        }
        let Some((lhs, _rhs)) = line.split_once(':') else {
            continue;
        };
        if lhs.contains('=') || lhs.contains('$') {
            continue;
        }
        let target = lhs.trim();
        if target.is_empty()
            || target.starts_with('.')
            || target.contains(' ')
            || target.contains('%')
            || target.contains('/')
        {
            continue;
        }
        if !out.iter().any(|t: &String| t == target) {
            out.push(target.to_string());
        }
    }
    out
}

fn extract_justfile_recipes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('\t')
            || line.starts_with(' ')
            || line.starts_with('#')
            || line.starts_with('@')
            || line.starts_with('[')
        {
            continue;
        }
        let Some((lhs, _rhs)) = line.split_once(':') else {
            continue;
        };
        if lhs.contains(":=") || lhs.contains('=') {
            continue;
        }
        let recipe = lhs.split_whitespace().next().unwrap_or("").trim();
        if recipe.is_empty()
            || recipe.starts_with('_')
            || matches!(recipe, "set" | "alias" | "export" | "import" | "mod")
        {
            continue;
        }
        if !out.iter().any(|r: &String| r == recipe) {
            out.push(recipe.to_string());
        }
    }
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

        // Lockfile & Makefile / justfile / uv / subfolder manifest-CWD detection
        let sub = dir.join("src");
        fs::create_dir_all(&sub).unwrap();
        fs::write(dir.join("pnpm-lock.yaml"), "lockfileVersion: '9.0'\n").unwrap();
        fs::write(dir.join("pyproject.toml"), "[project]\nname='x'\n").unwrap();
        fs::write(dir.join("uv.lock"), "version = 1\n").unwrap();
        fs::write(dir.join("Makefile"), ".PHONY: build\nbuild:\n\techo hi\ntest:\n\techo ok\n").unwrap();
        fs::write(dir.join("justfile"), "set shell := ['sh']\ncheck:\n    echo check\n").unwrap();
        fs::write(dir.join("docker-compose.yml"), "services: {}\n").unwrap();
        fs::write(sub.join("hello.py"), "print('hi')\n").unwrap();

        let cmds_sub = detect_project_commands(&sub, &dir);
        let pnpm_dev = cmds_sub.iter().find(|c| c.command == "pnpm run dev").expect("pnpm detected");
        assert_eq!(pnpm_dev.cwd.as_deref(), Some(dir.as_path()));
        assert!(cmds_sub.iter().any(|c| c.command == "uv run pytest"));
        assert!(cmds_sub.iter().any(|c| c.command == "make build"));
        assert!(cmds_sub.iter().any(|c| c.command == "just check"));
        assert!(cmds_sub.iter().any(|c| c.command == "docker compose ps"));
        let py_scr = cmds_sub.iter().find(|c| c.label == "hello.py").expect("standalone script");
        assert_eq!(py_scr.cwd.as_deref(), Some(sub.as_path()));
        // Shell injection defense: metacharacters in script names are single-quoted
        assert_ne!(quote_shell_token_if_needed("build;rm -rf /"), "build;rm -rf /");
        assert!(quote_shell_token_if_needed("build;rm -rf /").starts_with('\''));

        let _ = fs::remove_dir_all(&dir);
    }
}
