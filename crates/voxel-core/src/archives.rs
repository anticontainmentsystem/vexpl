use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub path: String,
    pub is_dir: bool,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
}

/// Returns a short uppercase badge if the filename is a supported compressed folder archive.
pub fn archive_format_for_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        return Some("TGZ");
    }
    if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
        return Some("TXZ");
    }
    if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") {
        return Some("TBZ");
    }
    if lower.ends_with(".tar.zst") {
        return Some("TZST");
    }
    let ext = Path::new(&lower).extension()?.to_str()?;
    match ext {
        "zip" => Some("ZIP"),
        "7z" => Some("7Z"),
        "rar" => Some("RAR"),
        "tar" => Some("TAR"),
        "iso" => Some("ISO"),
        _ => None,
    }
}

/// Pure-Rust zero-dependency ZIP Central Directory reader.
/// Reads entry names, folder flags, and compressed/uncompressed sizes in microseconds
/// without decompressing any payloads.
pub fn read_zip_entries(zip_path: &Path) -> Option<Vec<ArchiveEntry>> {
    let mut file = File::open(zip_path).ok()?;
    let file_len = file.metadata().ok()?.len();
    if file_len < 22 {
        return None;
    }

    // Search the last min(file_len, 65557) bytes for End of Central Directory signature 0x06054b50
    let tail_len = file_len.min(65557) as usize;
    let tail_start = file_len - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start)).ok()?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail).ok()?;

    let mut eocd_off: Option<usize> = None;
    for i in (0..=tail_len.saturating_sub(22)).rev() {
        if tail[i] == 0x50 && tail[i + 1] == 0x4b && tail[i + 2] == 0x05 && tail[i + 3] == 0x06 {
            let comment_len = u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize;
            if i + 22 + comment_len == tail_len {
                eocd_off = Some(i);
                break;
            }
        }
    }
    let eocd = eocd_off?;
    let total_entries = u16::from_le_bytes([tail[eocd + 10], tail[eocd + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        tail[eocd + 12],
        tail[eocd + 13],
        tail[eocd + 14],
        tail[eocd + 15],
    ]) as u64;
    let cd_offset = u32::from_le_bytes([
        tail[eocd + 16],
        tail[eocd + 17],
        tail[eocd + 18],
        tail[eocd + 19],
    ]) as u64;

    // Guard against huge/corrupt central directories (cap at 16 MB for instant UI scans)
    if cd_size == 0 || cd_size > 16 * 1024 * 1024 || cd_offset + cd_size > file_len {
        return Some(Vec::new());
    }

    file.seek(SeekFrom::Start(cd_offset)).ok()?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).ok()?;

    let mut entries = Vec::with_capacity(total_entries.min(4096));
    let mut pos = 0usize;
    let cap = 8000usize; // safety cap for massive archives
    while pos + 46 <= cd.len() && entries.len() < cap {
        if cd[pos] != 0x50 || cd[pos + 1] != 0x4b || cd[pos + 2] != 0x01 || cd[pos + 3] != 0x02 {
            break;
        }
        let comp_size = u32::from_le_bytes([cd[pos + 20], cd[pos + 21], cd[pos + 22], cd[pos + 23]]) as u64;
        let uncomp_size = u32::from_le_bytes([cd[pos + 24], cd[pos + 25], cd[pos + 26], cd[pos + 27]]) as u64;
        let name_len = u16::from_le_bytes([cd[pos + 28], cd[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[pos + 30], cd[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[pos + 32], cd[pos + 33]]) as usize;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > cd.len() {
            break;
        }
        let raw_name = String::from_utf8_lossy(&cd[name_start..name_end]).to_string();
        let norm_name = raw_name.replace('\\', "/");
        let is_dir = norm_name.ends_with('/');
        let clean = norm_name.trim_matches('/').to_string();
        if !clean.is_empty() {
            entries.push(ArchiveEntry {
                path: clean,
                is_dir,
                compressed_size: comp_size,
                uncompressed_size: uncomp_size,
            });
        }
        pos = name_end + extra_len + comment_len;
    }

    Some(entries)
}

/// Recursively copies a directory tree safely (refuses to copy a folder inside itself).
pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<u64, String> {
    if !src.exists() {
        return Err(format!("Source does not exist: {}", src.display()));
    }
    let src_canon = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    if dst.exists() {
        let dst_canon = fs::canonicalize(dst).unwrap_or_else(|_| dst.to_path_buf());
        if dst_canon.starts_with(&src_canon) {
            return Err("Cannot paste a folder inside itself".to_string());
        }
    } else if let Some(parent) = dst.parent() {
        if let Ok(p_canon) = fs::canonicalize(parent) {
            if p_canon.starts_with(&src_canon) {
                return Err("Cannot paste a folder inside itself".to_string());
            }
        }
    }

    if src.is_file() {
        fs::copy(src, dst).map_err(|e| format!("Copy failed: {e}"))?;
        return Ok(1);
    }

    fs::create_dir_all(dst).map_err(|e| format!("Could not create target folder: {e}"))?;
    let mut copied_files = 0u64;
    let rd = fs::read_dir(src).map_err(|e| format!("Could not read source folder: {e}"))?;
    for entry in rd.flatten() {
        let ep = entry.path();
        let target = dst.join(entry.file_name());
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            copied_files += copy_dir_recursive(&ep, &target)?;
        } else if ft.is_file() {
            fs::copy(&ep, &target).map_err(|e| format!("Copy file failed: {e}"))?;
            copied_files += 1;
        }
    }
    Ok(copied_files)
}
