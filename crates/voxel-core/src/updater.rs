use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/anticontainmentsystem/vexpl/releases/latest";
pub const RELEASES_API_URL: &str =
    "https://api.github.com/repos/anticontainmentsystem/vexpl/releases?per_page=10";
pub const RELEASES_WEB_URL: &str =
    "https://github.com/anticontainmentsystem/vexpl/releases";

pub fn is_ninetentwo_edition() -> bool {
    let low = CURRENT_VERSION.to_ascii_lowercase();
    low.contains("ninetentwo") || low.contains("with-widget")
}

#[derive(Debug, Clone)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub is_prerelease: bool,
    pub is_newer: bool,
    pub recommended_asset: Option<ReleaseAsset>,
    pub checksums_asset: Option<ReleaseAsset>,
}

#[derive(Debug, Clone)]
pub enum UpdateCheckResult {
    Ready(UpdateInfo),
    Error(String),
}

#[derive(Debug, Clone)]
pub enum UpdateDownloadResult {
    Ready {
        file_path: PathBuf,
        sha256_verified: bool,
        sha256_hex: String,
    },
    Error(String),
}

/// Parses a semver string like `"v0.4.0-beta"` or `"0.4.1"` into `(major, minor, patch, pre_rank, pre_num)`.
/// Stable releases rank higher than pre-releases of the same `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> (u32, u32, u32, u8, u32) {
    let s = raw.trim().trim_start_matches(['v', 'V']);
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let major = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);

    let (pre_rank, pre_num) = match pre {
        None => (4u8, 0u32), // stable > rc > beta > alpha > other
        Some(p) => {
            let low = p.to_ascii_lowercase();
            let rank = if low.starts_with("rc") {
                3
            } else if low.starts_with("beta") {
                2
            } else if low.starts_with("alpha") {
                1
            } else {
                0
            };
            let digits: String = low.chars().filter(|c| c.is_ascii_digit()).collect();
            let num = digits.parse::<u32>().unwrap_or(0);
            (rank, num)
        }
    };

    (major, minor, patch, pre_rank, pre_num)
}

pub fn is_version_newer(current: &str, candidate: &str) -> bool {
    parse_semver(candidate).cmp(&parse_semver(current)) == Ordering::Greater
}

/// Upgrade eligibility rule across Core (`main`) and NINETENTWO Edition:
/// - Standard semver comparison (`candidate > current`).
/// - Also allows legacy pre-reset `0.9.x` builds to cleanly upgrade to the `0.1.x+` `main` Latest release.
pub fn is_upgrade_available(current: &str, candidate: &str, candidate_is_main_latest: bool) -> bool {
    let cur = parse_semver(current);
    let cand = parse_semver(candidate);
    if cand > cur {
        return true;
    }
    // Legacy 0.9.x builds (before the v0.1.0-beta reset) can upgrade directly onto main Latest
    if candidate_is_main_latest && cur.0 == 0 && cur.1 >= 9 && cand.0 == 0 && cand.1 < 9 {
        return true;
    }
    false
}

/// Parses a standard `sha256sum` file (`<64-hex>  <filename>`) for a given asset filename.
pub fn parse_expected_sha256(checksums_text: &str, asset_name: &str) -> Option<String> {
    for raw in checksums_text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(asset_name) && hash.len() == 64 {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn curl_fetch_string(url: &str) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "--max-time",
        "12",
        "-H",
        "User-Agent: VEXPL-Updater",
        "-H",
        "Accept: application/vnd.github+json",
        url,
    ]);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            return String::from_utf8(out.stdout)
                .map_err(|e| format!("Invalid UTF-8 from GitHub API: {e}"));
        }
    }

    // Fallback for machines without `curl` (clean Ubuntu/Zorin/Debian with `wget`/`python3`, or older Windows 10)
    #[cfg(windows)]
    {
        let esc = url.replace('\'', "''");
        let ps = format!(
            "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             (Invoke-WebRequest -UseBasicParsing -TimeoutSec 12 -Headers @{{'User-Agent'='VEXPL-Updater';'Accept'='application/vnd.github+json'}} -Uri '{esc}').Content"
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Update check failed (curl & PowerShell unavailable): {e}"))?;
        if out.status.success() {
            return String::from_utf8(out.stdout)
                .map_err(|e| format!("Invalid UTF-8 from GitHub API: {e}"));
        }
        Err(format!(
            "Update check failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
    #[cfg(not(windows))]
    {
        if let Ok(out) = Command::new("wget")
            .args([
                "-qO-",
                "--timeout=12",
                "--header=User-Agent: VEXPL-Updater",
                "--header=Accept: application/vnd.github+json",
                url,
            ])
            .output()
        {
            if out.status.success() {
                return String::from_utf8(out.stdout)
                    .map_err(|e| format!("Invalid UTF-8 from GitHub API: {e}"));
            }
        }
        if let Ok(out) = Command::new("python3")
            .args([
                "-c",
                "import sys, urllib.request; req = urllib.request.Request(sys.argv[1], headers={'User-Agent':'VEXPL-Updater','Accept':'application/vnd.github+json'}); print(urllib.request.urlopen(req, timeout=12).read().decode('utf-8'))",
                url,
            ])
            .output()
        {
            if out.status.success() {
                return String::from_utf8(out.stdout)
                    .map_err(|e| format!("Invalid UTF-8 from GitHub API: {e}"));
            }
        }
        Err("Update check failed (could not reach GitHub via curl, wget, or python3).".to_string())
    }
}

fn curl_download_file(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create download directory: {e}"))?;
    }
    let mut cmd = Command::new("curl");
    cmd.args([
        "-fSL",
        "--max-time",
        "180",
        "-H",
        "User-Agent: VEXPL-Updater",
        "-o",
        &dest.to_string_lossy(),
        url,
    ]);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            return Ok(());
        }
    }

    #[cfg(windows)]
    {
        let u_esc = url.replace('\'', "''");
        let d_esc = dest.to_string_lossy().replace('\'', "''");
        let ps = format!(
            "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
             Invoke-WebRequest -UseBasicParsing -TimeoutSec 180 -Headers @{{'User-Agent'='VEXPL-Updater'}} -Uri '{u_esc}' -OutFile '{d_esc}'"
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("Download failed (curl & PowerShell unavailable): {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        Err(format!(
            "Download failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
    #[cfg(not(windows))]
    {
        if let Ok(out) = Command::new("wget")
            .args([
                "-q",
                "--timeout=180",
                "--header=User-Agent: VEXPL-Updater",
                "-O",
                &dest.to_string_lossy(),
                url,
            ])
            .output()
        {
            if out.status.success() {
                return Ok(());
            }
        }
        if let Ok(out) = Command::new("python3")
            .args([
                "-c",
                "import sys, urllib.request; req = urllib.request.Request(sys.argv[1], headers={'User-Agent':'VEXPL-Updater'}); open(sys.argv[2], 'wb').write(urllib.request.urlopen(req, timeout=180).read())",
                url,
                &dest.to_string_lossy(),
            ])
            .output()
        {
            if out.status.success() {
                return Ok(());
            }
        }
        Err("Download failed (could not download via curl, wget, or python3).".to_string())
    }
}

/// Computes lowercase SHA-256 hex of a local file using native OS tools (PowerShell on Windows / sha256sum on Linux).
pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    #[cfg(windows)]
    {
        let esc = path.to_string_lossy().replace('\'', "''");
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                &format!("(Get-FileHash -Algorithm SHA256 -LiteralPath '{esc}').Hash.ToLower()"),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("SHA-256 verification failed: {e}"))?;
        if !out.status.success() {
            return Err("Get-FileHash failed".to_string());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("sha256sum")
            .arg(path)
            .output()
            .map_err(|e| format!("sha256sum failed: {e}"))?;
        if !out.status.success() {
            return Err("sha256sum returned non-zero status".to_string());
        }
        let s = String::from_utf8_lossy(&out.stdout);
        s.split_whitespace()
            .next()
            .map(|h| h.to_ascii_lowercase())
            .ok_or_else(|| "Unexpected sha256sum output".to_string())
    }
}

/* ---------------- Minimal Zero-Dep JSON Scanner for GitHub Releases API ---------------- */

fn extract_json_string(chunk: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = chunk.find(&needle)? + needle.len();
    let rest = chunk[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => {}
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some(other) => out.push(other),
                None => break,
            },
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

fn extract_json_bool(chunk: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\"");
    let start = chunk.find(&needle)? + needle.len();
    let rest = chunk[start..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_u64(chunk: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let start = chunk.find(&needle)? + needle.len();
    let rest = chunk[start..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

/// Splits top-level JSON objects inside a JSON array `[ {...}, {...} ]`.
fn split_json_array_objects(json: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = json.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut obj_start: Option<usize> = None;

    for (i, &b) in bytes.iter().enumerate() {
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
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    obj_start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(st) = obj_start.take() {
                        out.push(&json[st..=i]);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn extract_assets(release_obj: &str) -> Vec<ReleaseAsset> {
    let Some(idx) = release_obj.find("\"assets\"") else {
        return Vec::new();
    };
    let rest = &release_obj[idx + 8..];
    let Some(arr_start) = rest.find('[') else {
        return Vec::new();
    };
    let slice = &rest[arr_start..];
    // Find matching closing bracket of assets array
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut arr_end = slice.len();
    for (i, &b) in slice.as_bytes().iter().enumerate() {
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
        match b {
            b'"' => in_str = true,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    arr_end = i + 1;
                    break;
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    for aobj in split_json_array_objects(&slice[..arr_end]) {
        if let (Some(name), Some(download_url)) = (
            extract_json_string(aobj, "name"),
            extract_json_string(aobj, "browser_download_url"),
        ) {
            let size = extract_json_u64(aobj, "size").unwrap_or(0);
            out.push(ReleaseAsset {
                name,
                download_url,
                size,
            });
        }
    }
    out
}

fn is_variant_asset(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("withwidget") || low.contains("with-widget") || low.contains("ninetentwo")
}

fn pick_os_asset(assets: &[ReleaseAsset], prefer_ninetentwo: bool) -> Option<ReleaseAsset> {
    let pick_from = |slice: &[&ReleaseAsset]| -> Option<ReleaseAsset> {
        #[cfg(windows)]
        {
            slice
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with("setup.exe"))
                .or_else(|| slice.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".exe")))
                .or_else(|| {
                    slice
                        .iter()
                        .find(|a| a.name.to_ascii_lowercase().contains("windows") && a.name.ends_with(".zip"))
                })
                .map(|a| (*a).clone())
        }
        #[cfg(not(windows))]
        {
            let is_appimage = std::env::var_os("APPIMAGE").is_some();
            if is_appimage {
                slice
                    .iter()
                    .find(|a| a.name.ends_with(".AppImage"))
                    .or_else(|| slice.iter().find(|a| a.name.ends_with(".deb")))
                    .map(|a| (*a).clone())
            } else {
                slice
                    .iter()
                    .find(|a| a.name.ends_with(".deb"))
                    .or_else(|| slice.iter().find(|a| a.name.ends_with(".AppImage")))
                    .map(|a| (*a).clone())
            }
        }
    };

    let core_assets: Vec<&ReleaseAsset> = assets.iter().filter(|a| !is_variant_asset(&a.name)).collect();
    if prefer_ninetentwo {
        let variant_assets: Vec<&ReleaseAsset> =
            assets.iter().filter(|a| is_variant_asset(&a.name)).collect();
        if let Some(v) = pick_from(&variant_assets) {
            return Some(v);
        }
    }
    pick_from(&core_assets)
}

fn parse_release_object(
    robj: &str,
    prefer_ninetentwo: bool,
    is_main_latest: bool,
) -> Option<UpdateInfo> {
    if extract_json_bool(robj, "draft").unwrap_or(false) {
        return None;
    }
    let is_pre = extract_json_bool(robj, "prerelease").unwrap_or(false);
    let tag_name = extract_json_string(robj, "tag_name")?;
    let version = tag_name.trim_start_matches(['v', 'V']).to_string();
    let title = extract_json_string(robj, "name").unwrap_or_else(|| tag_name.clone());
    let notes = extract_json_string(robj, "body").unwrap_or_default();
    let html_url =
        extract_json_string(robj, "html_url").unwrap_or_else(|| RELEASES_WEB_URL.to_string());
    let assets = extract_assets(robj);
    let recommended_asset = pick_os_asset(&assets, prefer_ninetentwo);
    let checksums_asset = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .cloned();

    Some(UpdateInfo {
        tag_name,
        version: version.clone(),
        title,
        notes,
        html_url,
        is_prerelease: is_pre,
        is_newer: is_upgrade_available(CURRENT_VERSION, &version, is_main_latest),
        recommended_asset,
        checksums_asset,
    })
}

/// Checks GitHub Releases (blocking — always call from a background thread).
///
/// Cross-edition upgrade policy:
/// - Both Core (`main`) and NINETENTWO Edition can ALWAYS upgrade to the `main` Latest release.
/// - NINETENTWO Edition checks both NINETENTWO Edition releases and `main` Latest: it prefers a
///   newer NINETENTWO release only when that release's version is >= `main` Latest and > current;
///   otherwise, if `main` Latest is newer, it upgrades core VEXPL to `main` (without downgrading).
pub fn check_for_updates_blocking() -> UpdateCheckResult {
    let ntt_edition = is_ninetentwo_edition();

    // 1. Authoritative Core `main` Latest release
    let main_latest = curl_fetch_string(RELEASES_LATEST_URL)
        .ok()
        .and_then(|body| parse_release_object(&body, false, true));

    // 2. If running NINETENTWO Edition, also check recent releases for a newer NINETENTWO build
    let mut ntt_best: Option<UpdateInfo> = None;
    if ntt_edition {
        if let Ok(body) = curl_fetch_string(RELEASES_API_URL) {
            for robj in split_json_array_objects(&body) {
                let Some(tag) = extract_json_string(robj, "tag_name") else {
                    continue;
                };
                let low_tag = tag.to_ascii_lowercase();
                let assets = extract_assets(robj);
                let has_ntt_asset = assets.iter().any(|a| is_variant_asset(&a.name));
                if !low_tag.contains("ninetentwo") && !has_ntt_asset {
                    continue;
                }
                if let Some(info) = parse_release_object(robj, true, false) {
                    let replace = match &ntt_best {
                        None => true,
                        Some(prev) => parse_semver(&info.version) > parse_semver(&prev.version),
                    };
                    if replace {
                        ntt_best = Some(info);
                    }
                }
            }
        }
    }

    // 3. Choose the best upgrade according to cross-edition rule:
    //    - If NINETENTWO build is strictly newer than current AND >= main_latest, use it.
    //    - Otherwise use main_latest (both editions can always upgrade to main!).
    if let (Some(ntt), Some(main_rel)) = (&ntt_best, &main_latest) {
        if ntt.is_newer && parse_semver(&ntt.version) >= parse_semver(&main_rel.version) {
            return UpdateCheckResult::Ready(ntt.clone());
        }
        return UpdateCheckResult::Ready(main_rel.clone());
    }
    if let Some(main_rel) = main_latest {
        return UpdateCheckResult::Ready(main_rel);
    }
    if let Some(ntt) = ntt_best {
        return UpdateCheckResult::Ready(ntt);
    }

    // Fallback if `/releases/latest` is unreachable: scan releases list directly
    match curl_fetch_string(RELEASES_API_URL) {
        Ok(body) => {
            if let Some(first) = split_json_array_objects(&body)
                .into_iter()
                .find_map(|robj| parse_release_object(robj, ntt_edition, true))
            {
                UpdateCheckResult::Ready(first)
            } else {
                UpdateCheckResult::Error("No published releases found on GitHub.".to_string())
            }
        }
        Err(e) => UpdateCheckResult::Error(e),
    }
}

/// Downloads the OS update asset into a tidy `<config_dir>/updates/` folder and verifies SHA-256
/// against `SHA256SUMS.txt` when present.
pub fn download_and_verify_update_blocking(
    config_dir: &Path,
    asset: &ReleaseAsset,
    checksums: Option<&ReleaseAsset>,
) -> UpdateDownloadResult {
    let dest_dir = config_dir.join("updates");
    let dest_path = dest_dir.join(&asset.name);

    if let Err(e) = curl_download_file(&asset.download_url, &dest_path) {
        return UpdateDownloadResult::Error(e);
    }

    let actual_hash = match compute_file_sha256(&dest_path) {
        Ok(h) => h,
        Err(e) => return UpdateDownloadResult::Error(e),
    };

    let mut verified = false;
    if let Some(cs_asset) = checksums {
        if let Ok(cs_txt) = curl_fetch_string(&cs_asset.download_url) {
            if let Some(expected) = parse_expected_sha256(&cs_txt, &asset.name) {
                if expected != actual_hash {
                    let _ = fs::remove_file(&dest_path);
                    return UpdateDownloadResult::Error(format!(
                        "SHA-256 mismatch! Expected {expected}, got {actual_hash}. Download deleted for safety."
                    ));
                }
                verified = true;
            }
        }
    }

    UpdateDownloadResult::Ready {
        file_path: dest_path,
        sha256_verified: verified,
        sha256_hex: actual_hash,
    }
}

/// Launches the verified downloaded update installer cleanly on Windows or Linux.
pub fn launch_downloaded_update(file_path: &Path) -> Result<(String, bool), String> {
    #[cfg(windows)]
    {
        let lower = file_path.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".exe") {
            Command::new(file_path)
                .spawn()
                .map_err(|e| format!("Could not launch installer: {e}"))?;
            Ok((
                "Launched VEXPL Windows Setup installer — closing VEXPL so upgrade completes cleanly.".to_string(),
                true,
            ))
        } else {
            let _ = Command::new("explorer.exe")
                .arg(format!("/select,{}", file_path.display()))
                .spawn();
            Ok((
                format!("Opened downloaded update in Explorer: {}", file_path.display()),
                false,
            ))
        }
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        let lower = file_path.to_string_lossy().to_ascii_lowercase();
        if lower.ends_with(".appimage") {
            let _ = fs::set_permissions(file_path, fs::Permissions::from_mode(0o755));
            if let Ok(cur_ai) = std::env::var("APPIMAGE") {
                let target = PathBuf::from(&cur_ai);
                let backup = PathBuf::from(format!("{cur_ai}.old"));
                let _ = fs::rename(&target, &backup);
                if fs::copy(file_path, &target).is_ok() {
                    let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o755));
                    let _ = fs::remove_file(&backup);
                    let _ = Command::new(&target).spawn();
                    return Ok((
                        "Updated AppImage in place and relaunching VEXPL!".to_string(),
                        true,
                    ));
                } else {
                    let _ = fs::rename(&backup, &target);
                }
            }
            let _ = Command::new(file_path).spawn();
            return Ok((
                format!("Launched updated AppImage: {}", file_path.display()),
                true,
            ));
        }
        // .deb package: open a native terminal (preferring gnome-terminal -- / konsole / xfce4-terminal -x
        // before x-terminal-emulator), run `sudo apt install -y`, close the old VEXPL instance,
        // and automatically relaunch `/usr/bin/vexpl` on success.
        let esc = file_path.to_string_lossy().replace('\'', "'\\''");
        let cmd_str = format!(
            "echo 'Installing VEXPL update...'; \
             if sudo apt install -y '{esc}'; then \
               echo ''; echo 'VEXPL updated! Relaunching...'; \
               nohup /usr/bin/vexpl >/dev/null 2>&1 & \
               sleep 1; \
             else \
               echo ''; read -r -p 'Install failed — press Enter to close...'; \
             fi"
        );
        let terminals: [(&str, Vec<&str>); 8] = [
            ("gnome-terminal", vec!["--", "bash", "-c", &cmd_str]),
            ("konsole", vec!["-e", "bash", "-c", &cmd_str]),
            ("xfce4-terminal", vec!["-x", "bash", "-c", &cmd_str]),
            ("mate-terminal", vec!["--", "bash", "-c", &cmd_str]),
            ("kitty", vec!["bash", "-c", &cmd_str]),
            ("alacritty", vec!["-e", "bash", "-c", &cmd_str]),
            ("tilix", vec!["-e", "bash", "-c", &cmd_str]),
            ("x-terminal-emulator", vec!["-e", "bash", "-c", &cmd_str]),
        ];
        for (term, args) in terminals {
            if Command::new(term).args(&args).spawn().is_ok() {
                return Ok((
                    "Opened terminal to install .deb update — closing VEXPL and relaunching automatically once apt finishes.".to_string(),
                    true,
                ));
            }
        }
        Ok((
            format!(
                "No supported terminal found. Run manually: sudo apt install -y '{}' && /usr/bin/vexpl &",
                file_path.display()
            ),
            false,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_and_sha256_parser() {
        assert!(is_version_newer("0.3.0-alpha", "0.4.0-beta"));
        assert!(is_version_newer("0.4.0-beta", "0.4.1-beta"));
        assert!(is_version_newer("0.4.0-beta", "0.4.0"));
        assert!(is_version_newer("0.4.0", "0.5.0-alpha"));
        assert!(!is_version_newer("0.4.0-beta", "v0.4.0-beta"));
        assert!(!is_version_newer("0.4.0", "0.4.0-beta"));

        let sums = "\
91f8686af384a214d9535798df854c1f8d66a3034bcd271cdb37dfa14c7c160a  VEXPL-0.4.0-beta-Windows-x64-Portable.zip
c9d05d46d1507d30ce10b1daee1e853fc7a1ee3ae21b3d6847683f40240762a4  vexpl_0.4.0-beta_amd64.deb
";
        assert_eq!(
            parse_expected_sha256(sums, "vexpl_0.4.0-beta_amd64.deb").as_deref(),
            Some("c9d05d46d1507d30ce10b1daee1e853fc7a1ee3ae21b3d6847683f40240762a4")
        );
        assert_eq!(parse_expected_sha256(sums, "missing.exe"), None);
    }

    #[test]
    fn cross_edition_upgrade_and_asset_selection() {
        // Core 0.1.0-beta -> main 0.1.1-beta
        assert!(is_upgrade_available("0.1.0-beta", "0.1.1-beta", true));
        // Legacy 0.9.10-beta.2 -> main 0.1.1-beta Latest
        assert!(is_upgrade_available("0.9.10-beta.2", "0.1.1-beta", true));
        // Never downgrade from 0.1.1-beta to 0.1.0-beta
        assert!(!is_upgrade_available("0.1.1-beta", "0.1.0-beta", false));
        assert!(!is_upgrade_available("0.1.1-beta", "0.1.0-beta", true));

        let assets = vec![
            ReleaseAsset {
                name: "VEXPL-WithWidget-0.1.0-beta-Windows-x64-Setup.exe".into(),
                download_url: "https://example.invalid/w.exe".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "VEXPL-0.1.0-beta-Windows-x64-Setup.exe".into(),
                download_url: "https://example.invalid/core.exe".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "vexpl-with-widget_0.1.0-beta_amd64.deb".into(),
                download_url: "https://example.invalid/w.deb".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "vexpl_0.1.0-beta_amd64.deb".into(),
                download_url: "https://example.invalid/core.deb".into(),
                size: 100,
            },
        ];
        // Core always picks core asset, never variant
        let core_pick = pick_os_asset(&assets, false).expect("core asset");
        assert!(!is_variant_asset(&core_pick.name));
        // NINETENTWO Edition picks variant when present, and falls back to core when absent
        let ntt_pick = pick_os_asset(&assets, true).expect("ntt asset");
        assert!(is_variant_asset(&ntt_pick.name));
        let core_only: Vec<ReleaseAsset> = assets
            .into_iter()
            .filter(|a| !is_variant_asset(&a.name))
            .collect();
        let fallback_pick = pick_os_asset(&core_only, true).expect("fallback core asset");
        assert!(!is_variant_asset(&fallback_pick.name));
    }
}
