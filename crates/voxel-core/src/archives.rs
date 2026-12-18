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

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Pure-Rust zero-dependency ZIP creator (STORE method, valid PKZIP + CRC-32).
pub fn create_zip_from_files(dest_zip: &Path, files: &[std::path::PathBuf]) -> Result<usize, String> {
    use std::io::Write;
    let mut out = File::create(dest_zip).map_err(|e| format!("Could not create zip: {e}"))?;
    let mut central_dir: Vec<u8> = Vec::new();
    let mut offset: u32 = 0;
    let mut count: u16 = 0;

    for fp in files {
        if !fp.is_file() {
            continue;
        }
        let data = fs::read(fp).map_err(|e| format!("Read {} failed: {e}", fp.display()))?;
        let name = fp
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .as_bytes();
        let crc = crc32_ieee(&data);
        let size = data.len() as u32;
        let nlen = name.len() as u16;

        // Local File Header (30 bytes + name)
        out.write_all(&0x0403_4B50u32.to_le_bytes()).map_err(|e| e.to_string())?;
        out.write_all(&20u16.to_le_bytes()).map_err(|e| e.to_string())?; // version needed
        out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;  // flags
        out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;  // compression: STORE
        out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;  // mod time
        out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;  // mod date
        out.write_all(&crc.to_le_bytes()).map_err(|e| e.to_string())?;
        out.write_all(&size.to_le_bytes()).map_err(|e| e.to_string())?;
        out.write_all(&size.to_le_bytes()).map_err(|e| e.to_string())?;
        out.write_all(&nlen.to_le_bytes()).map_err(|e| e.to_string())?;
        out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;  // extra len
        out.write_all(name).map_err(|e| e.to_string())?;
        out.write_all(&data).map_err(|e| e.to_string())?;

        // Central Directory Entry (46 bytes + name)
        central_dir.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central_dir.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // flags
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // compression: STORE
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // mod time
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // mod date
        central_dir.extend_from_slice(&crc.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&size.to_le_bytes());
        central_dir.extend_from_slice(&nlen.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // extra len
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // comment len
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // disk start
        central_dir.extend_from_slice(&0u16.to_le_bytes());  // internal attrs
        central_dir.extend_from_slice(&0u32.to_le_bytes());  // external attrs
        central_dir.extend_from_slice(&offset.to_le_bytes());
        central_dir.extend_from_slice(name);

        offset = offset.saturating_add(30 + nlen as u32 + size);
        count = count.saturating_add(1);
    }

    let cd_size = central_dir.len() as u32;
    out.write_all(&central_dir).map_err(|e| e.to_string())?;

    // End of Central Directory (22 bytes)
    out.write_all(&0x0605_4B50u32.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&count.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&count.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&cd_size.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&offset.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&0u16.to_le_bytes()).map_err(|e| e.to_string())?;

    Ok(count as usize)
}

/// Pure-Rust zero-dependency extractor for STORE-compressed (method 0) ZIP archives with strict
/// Zip-Slip path containment. Returns `Ok(true)` if all entries were extracted natively, or
/// `Ok(false)` if any entry uses compression (method != 0) so the caller can delegate to an OS tool.
pub fn extract_stored_zip_if_uncompressed(zip_path: &Path, dest: &Path) -> Result<bool, String> {
    let data = fs::read(zip_path).map_err(|e| format!("Could not read zip: {e}"))?;
    if data.len() < 22 {
        return Err("Archive is too small to be a valid ZIP.".to_string());
    }
    let tail_start = data.len().saturating_sub(65557);
    let mut eocd = None;
    for i in (tail_start..=data.len().saturating_sub(22)).rev() {
        if data[i..i + 4] == [0x50, 0x4b, 0x05, 0x06] {
            let comment_len = u16::from_le_bytes([data[i + 20], data[i + 21]]) as usize;
            if i + 22 + comment_len == data.len() {
                eocd = Some(i);
                break;
            }
        }
    }
    let Some(eocd_off) = eocd else {
        return Ok(false);
    };
    let total_entries = u16::from_le_bytes([data[eocd_off + 10], data[eocd_off + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        data[eocd_off + 12],
        data[eocd_off + 13],
        data[eocd_off + 14],
        data[eocd_off + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        data[eocd_off + 16],
        data[eocd_off + 17],
        data[eocd_off + 18],
        data[eocd_off + 19],
    ]) as usize;
    if cd_offset.saturating_add(cd_size) > data.len() {
        return Ok(false);
    }

    // First pass: verify every entry is STORE (method 0) and has a safe relative path
    let mut plan: Vec<(String, bool, usize, usize)> = Vec::with_capacity(total_entries);
    let mut pos = cd_offset;
    let cd_end = cd_offset + cd_size;
    for _ in 0..total_entries {
        if pos + 46 > cd_end || data[pos..pos + 4] != [0x50, 0x4b, 0x01, 0x02] {
            return Ok(false);
        }
        let method = u16::from_le_bytes([data[pos + 10], data[pos + 11]]);
        if method != 0 {
            return Ok(false);
        }
        let comp_size = u32::from_le_bytes([
            data[pos + 20],
            data[pos + 21],
            data[pos + 22],
            data[pos + 23],
        ]) as usize;
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let local_hdr_off = u32::from_le_bytes([
            data[pos + 42],
            data[pos + 43],
            data[pos + 44],
            data[pos + 45],
        ]) as usize;
        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > cd_end {
            return Ok(false);
        }
        let raw_name = String::from_utf8_lossy(&data[name_start..name_end]).replace('\\', "/");
        if raw_name.is_empty()
            || raw_name.starts_with('/')
            || raw_name.contains('\0')
            || raw_name.split('/').any(|seg| seg == "..")
            || (raw_name.len() >= 2 && raw_name.as_bytes()[1] == b':')
        {
            return Err(format!("Blocked unsafe archive entry path: {raw_name}"));
        }
        let is_dir = raw_name.ends_with('/');
        if local_hdr_off + 30 > data.len()
            || data[local_hdr_off..local_hdr_off + 4] != [0x50, 0x4b, 0x03, 0x04]
        {
            return Ok(false);
        }
        let lh_name_len =
            u16::from_le_bytes([data[local_hdr_off + 26], data[local_hdr_off + 27]]) as usize;
        let lh_extra_len =
            u16::from_le_bytes([data[local_hdr_off + 28], data[local_hdr_off + 29]]) as usize;
        let payload_start = local_hdr_off + 30 + lh_name_len + lh_extra_len;
        let payload_end = payload_start.saturating_add(comp_size);
        if payload_end > data.len() {
            return Ok(false);
        }
        plan.push((raw_name, is_dir, payload_start, payload_end));
        pos = name_end + extra_len + comment_len;
    }

    fs::create_dir_all(dest).map_err(|e| format!("Could not create extract dir: {e}"))?;
    for (rel, is_dir, start, end) in plan {
        let trimmed = rel.trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let target = dest.join(trimmed);
        if is_dir {
            fs::create_dir_all(&target).map_err(|e| format!("Could not create dir: {e}"))?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Could not create dir: {e}"))?;
            }
            fs::write(&target, &data[start..end])
                .map_err(|e| format!("Could not write extracted file: {e}"))?;
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_read_zip_roundtrip() {
        let dir = std::env::temp_dir().join(format!("vexpl_zip_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let f1 = dir.join("hello.txt");
        let f2 = dir.join("data.csv");
        fs::write(&f1, "hello voxel").unwrap();
        fs::write(&f2, "a,b\n1,2\n").unwrap();
        let zip_p = dir.join("bundle.zip");

        let n = create_zip_from_files(&zip_p, &[f1, f2]).expect("create zip");
        assert_eq!(n, 2);
        let entries = read_zip_entries(&zip_p).expect("read zip entries");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].path, "hello.txt");
        assert_eq!(entries[0].uncompressed_size, 11);
        assert_eq!(entries[1].path, "data.csv");

        let _ = fs::remove_dir_all(&dir);
    }
}
