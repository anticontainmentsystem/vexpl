use std::fs;
use std::path::{Path, PathBuf};

const SETTINGS_FILE: &str = "vexpl.conf";

#[derive(Debug, Clone, Default)]
pub struct AppSettings {
    pub saved_root: Option<PathBuf>,
    pub recent_roots: Vec<PathBuf>,
}

impl AppSettings {
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join(SETTINGS_FILE)
    }

    pub fn load(config_dir: &Path) -> Self {
        let mut settings = Self::default();
        let path = Self::file_path(config_dir);
        let Ok(text) = fs::read_to_string(path) else {
            return settings;
        };

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            if val.is_empty() {
                continue;
            }
            let pb = PathBuf::from(val);
            match key {
                "root_path" => {
                    if pb.exists() && pb.is_dir() {
                        settings.saved_root = Some(pb);
                    }
                }
                "recent_root" => {
                    if pb.exists()
                        && pb.is_dir()
                        && !settings
                            .recent_roots
                            .iter()
                            .any(|r| r.as_os_str().eq_ignore_ascii_case(pb.as_os_str()))
                    {
                        settings.recent_roots.push(pb);
                    }
                }
                _ => {}
            }
        }

        if let Some(ref root) = settings.saved_root {
            settings
                .recent_roots
                .retain(|r| !r.as_os_str().eq_ignore_ascii_case(root.as_os_str()));
            settings.recent_roots.insert(0, root.clone());
        }
        settings.recent_roots.truncate(10);
        settings
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(config_dir)
            .map_err(|e| format!("Could not create config directory: {e}"))?;
        let mut out = String::from(
            "# VEXPL User Settings\n# Auto-managed by VEXPL — safe to edit or delete to re-run first-time setup.\n\n",
        );
        if let Some(ref root) = self.saved_root {
            out.push_str(&format!("root_path = {}\n", root.display()));
        }
        for r in self.recent_roots.iter().take(10) {
            out.push_str(&format!("recent_root = {}\n", r.display()));
        }
        fs::write(Self::file_path(config_dir), out)
            .map_err(|e| format!("Could not save VEXPL settings: {e}"))
    }
}
