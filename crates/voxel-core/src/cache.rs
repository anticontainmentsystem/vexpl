use crate::classifier::ClassificationStats;
use crate::scanner::{Category, FilePreview, FolderNode, IndexedFile, ScannedTree, ALL_CATEGORIES};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const CACHE_MAGIC: &[u8; 4] = b"VXPC";
const CACHE_VERSION: u32 = 1;
pub const CACHE_FILE_EXT: &str = "vexplcache";

#[derive(Debug, Clone)]
pub struct CacheEntryInfo {
    pub file_path: PathBuf,
    pub file_size_bytes: u64,
    pub root_path: PathBuf,
    pub saved_at_ms: i64,
    pub folder_count: u64,
    pub file_count: u64,
    pub include_system: bool,
    pub include_symlinks: bool,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn normalize_root_key(root: &Path) -> String {
    let s = root.to_string_lossy().replace('\\', "/");
    let trimmed = s.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

pub fn cache_file_for_root(cache_dir: &Path, root_path: &Path) -> PathBuf {
    let key = normalize_root_key(root_path);
    let hash = fnv1a_64(key.as_bytes());
    let slug: String = root_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("root")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(24)
        .collect();
    let slug = if slug.is_empty() {
        "root".to_string()
    } else {
        slug
    };
    cache_dir.join(format!("{slug}-{hash:016x}.{CACHE_FILE_EXT}"))
}

/* ---------------- Compact Pure-Rust Binary Helpers ---------------- */

fn w_u8<W: Write>(w: &mut W, v: u8) -> std::io::Result<()> {
    w.write_all(&[v])
}
fn w_bool<W: Write>(w: &mut W, v: bool) -> std::io::Result<()> {
    w_u8(w, u8::from(v))
}
fn w_u32<W: Write>(w: &mut W, v: u32) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}
fn w_u64<W: Write>(w: &mut W, v: u64) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}
fn w_i64<W: Write>(w: &mut W, v: i64) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}
fn w_str<W: Write>(w: &mut W, s: &str) -> std::io::Result<()> {
    let b = s.as_bytes();
    w_u32(w, b.len() as u32)?;
    w.write_all(b)
}
fn w_opt_str<W: Write>(w: &mut W, s: &Option<String>) -> std::io::Result<()> {
    match s {
        Some(v) => {
            w_u8(w, 1)?;
            w_str(w, v)
        }
        None => w_u8(w, 0),
    }
}
fn w_opt_cat<W: Write>(w: &mut W, c: Option<Category>) -> std::io::Result<()> {
    match c {
        Some(cat) => w_u8(w, cat.index() as u8),
        None => w_u8(w, 255),
    }
}
fn w_opt_preview<W: Write>(w: &mut W, p: &Option<FilePreview>) -> std::io::Result<()> {
    match p {
        Some(fp) => {
            w_u8(w, 1)?;
            w_str(w, &fp.name)?;
            w_u64(w, fp.size)?;
            w_u8(w, fp.category.index() as u8)
        }
        None => w_u8(w, 0),
    }
}

fn r_u8<R: Read>(r: &mut R) -> Option<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b).ok()?;
    Some(b[0])
}
fn r_bool<R: Read>(r: &mut R) -> Option<bool> {
    Some(r_u8(r)? != 0)
}
fn r_u32<R: Read>(r: &mut R) -> Option<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}
fn r_u64<R: Read>(r: &mut R) -> Option<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).ok()?;
    Some(u64::from_le_bytes(b))
}
fn r_i64<R: Read>(r: &mut R) -> Option<i64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b).ok()?;
    Some(i64::from_le_bytes(b))
}
fn r_str<R: Read>(r: &mut R) -> Option<String> {
    let len = r_u32(r)? as usize;
    if len > 16 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}
fn r_opt_str<R: Read>(r: &mut R) -> Option<Option<String>> {
    match r_u8(r)? {
        0 => Some(None),
        1 => Some(Some(r_str(r)?)),
        _ => None,
    }
}
fn cat_from_u8(idx: u8) -> Option<Category> {
    ALL_CATEGORIES.get(idx as usize).copied()
}
fn r_opt_cat<R: Read>(r: &mut R) -> Option<Option<Category>> {
    let v = r_u8(r)?;
    if v == 255 {
        Some(None)
    } else {
        Some(Some(cat_from_u8(v)?))
    }
}
fn r_opt_preview<R: Read>(r: &mut R) -> Option<Option<FilePreview>> {
    match r_u8(r)? {
        0 => Some(None),
        1 => {
            let name = r_str(r)?;
            let size = r_u64(r)?;
            let category = cat_from_u8(r_u8(r)?)?;
            Some(Some(FilePreview {
                name,
                size,
                category,
            }))
        }
        _ => None,
    }
}

fn static_symlink_kind(s: &str) -> &'static str {
    match s {
        "Junction" => "Junction",
        "Symlink" => "Symlink",
        "Dir Symlink" => "Dir Symlink",
        "Mount" => "Mount",
        _ => "",
    }
}

fn static_archive_fmt(s: &str) -> &'static str {
    match s {
        "ZIP" => "ZIP",
        "7Z" => "7Z",
        "RAR" => "RAR",
        "TAR" => "TAR",
        "TAR.GZ" => "TAR.GZ",
        "TAR.XZ" => "TAR.XZ",
        "TAR.BZ2" => "TAR.BZ2",
        "TAR.ZST" => "TAR.ZST",
        "ISO" => "ISO",
        "GZ" => "GZ",
        _ => "",
    }
}

/* ---------------- Public Cache Operations ---------------- */

pub fn save_tree_snapshot(cache_dir: &Path, tree: &ScannedTree) -> Result<PathBuf, String> {
    fs::create_dir_all(cache_dir)
        .map_err(|e| format!("Could not create cache folder {}: {e}", cache_dir.display()))?;

    let final_path = cache_file_for_root(cache_dir, &tree.root_path);
    let tmp_path = final_path.with_extension(format!("{CACHE_FILE_EXT}.tmp"));

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    let write_res: std::io::Result<()> = (|| {
        let f = File::create(&tmp_path)?;
        let mut w = BufWriter::with_capacity(64 * 1024, f);

        // Header (read by list_cache_entries without loading body)
        w.write_all(CACHE_MAGIC)?;
        w_u32(&mut w, CACHE_VERSION)?;
        w_i64(&mut w, now_ms)?;
        w_str(&mut w, &tree.root_path.to_string_lossy())?;
        w_bool(&mut w, tree.include_system)?;
        w_bool(&mut w, tree.include_symlinks)?;
        w_u64(&mut w, tree.nodes.len() as u64)?;
        w_u64(&mut w, tree.root().total_file_count)?;

        // Tree metadata
        w_u64(&mut w, tree.root_id as u64)?;
        w_u64(&mut w, tree.scan_duration_ms)?;

        // Nodes
        w_u32(&mut w, tree.nodes.len() as u32)?;
        for n in &tree.nodes {
            w_u64(&mut w, n.id as u64)?;
            w_str(&mut w, &n.rel_path)?;
            w_str(&mut w, &n.name)?;
            w_str(&mut w, &n.full_path.to_string_lossy())?;
            w_u32(&mut w, n.depth as u32)?;
            match n.parent {
                Some(pid) => {
                    w_u8(&mut w, 1)?;
                    w_u64(&mut w, pid as u64)?;
                }
                None => w_u8(&mut w, 0)?,
            }
            w_u32(&mut w, n.sibling_index as u32)?;
            w_u32(&mut w, n.children.len() as u32)?;
            for &cid in &n.children {
                w_u64(&mut w, cid as u64)?;
            }

            w_i64(&mut w, n.mtime_ms)?;
            w_i64(&mut w, n.birthtime_ms)?;
            w_i64(&mut w, n.latest_mtime_ms)?;

            w_u64(&mut w, n.direct_file_count)?;
            w_u64(&mut w, n.direct_bytes)?;
            for v in n.direct_categories {
                w_u64(&mut w, v)?;
            }
            for v in n.direct_category_bytes {
                w_u64(&mut w, v)?;
            }

            w_u64(&mut w, n.total_file_count)?;
            w_u64(&mut w, n.total_bytes)?;
            w_u64(&mut w, n.total_dir_count)?;
            w_u32(&mut w, n.max_sub_depth as u32)?;
            for v in n.total_categories {
                w_u64(&mut w, v)?;
            }
            for v in n.total_category_bytes {
                w_u64(&mut w, v)?;
            }

            w_opt_cat(&mut w, n.dominant_category)?;
            w_opt_cat(&mut w, n.dominant_direct_category)?;
            w_opt_cat(&mut w, n.dominant_by_bytes)?;

            w_opt_preview(&mut w, &n.largest_direct_file)?;
            w_opt_preview(&mut w, &n.largest_subtree_file)?;
            w_u32(&mut w, n.top_direct_files.len() as u32)?;
            for fp in &n.top_direct_files {
                w_str(&mut w, &fp.name)?;
                w_u64(&mut w, fp.size)?;
                w_u8(&mut w, fp.category.index() as u8)?;
            }

            w_u64(&mut w, n.skipped_dirs)?;
            w_u64(&mut w, n.total_skipped_dirs)?;

            w_bool(&mut w, n.is_symlink_dir)?;
            w_bool(&mut w, n.symlink_broken)?;
            w_str(&mut w, n.symlink_kind)?;
            w_opt_str(&mut w, &n.symlink_target)?;
            w_u64(&mut w, n.direct_symlink_count)?;
            w_u64(&mut w, n.total_symlink_count)?;
            w_u64(&mut w, n.broken_symlink_count)?;
            w_opt_str(&mut w, &n.mount_badge)?;

            w_bool(&mut w, n.is_archive)?;
            w_str(&mut w, n.archive_format)?;
            w_u64(&mut w, n.archive_compressed_bytes)?;
            w_u64(&mut w, n.archive_uncompressed_bytes)?;
        }

        // File index
        w_u32(&mut w, tree.file_index.len() as u32)?;
        for fi in &tree.file_index {
            w_str(&mut w, &fi.name)?;
            w_u64(&mut w, fi.folder_id as u64)?;
            w_str(&mut w, &fi.folder_rel)?;
            w_u64(&mut w, fi.size)?;
            w_u8(&mut w, fi.category.index() as u8)?;
        }

        // Classification stats
        let cs = &tree.classification_stats;
        w_u64(&mut w, cs.by_custom)?;
        w_u64(&mut w, cs.by_curated)?;
        w_u64(&mut w, cs.by_mime)?;
        w_u64(&mut w, cs.by_os_lookup)?;
        w_u64(&mut w, cs.by_magic_bytes)?;
        w_u64(&mut w, cs.remaining_other)?;
        w_u32(&mut w, cs.other_extensions.len() as u32)?;
        for (ext, count) in &cs.other_extensions {
            w_str(&mut w, ext)?;
            w_u64(&mut w, *count)?;
        }

        w.flush()
    })();

    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed writing cache snapshot: {e}"));
    }

    #[cfg(windows)]
    let _ = fs::remove_file(&final_path);
    fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed finalizing cache snapshot: {e}")
    })?;

    Ok(final_path)
}

fn read_header<R: Read>(r: &mut R) -> Option<(i64, PathBuf, bool, bool, u64, u64)> {
    let mut magic = [0u8; 4];
    r.read_exact(&mut magic).ok()?;
    if &magic != CACHE_MAGIC {
        return None;
    }
    let ver = r_u32(r)?;
    if ver != CACHE_VERSION {
        return None;
    }
    let saved_at_ms = r_i64(r)?;
    let root_path = PathBuf::from(r_str(r)?);
    let include_system = r_bool(r)?;
    let include_symlinks = r_bool(r)?;
    let folder_count = r_u64(r)?;
    let file_count = r_u64(r)?;
    Some((
        saved_at_ms,
        root_path,
        include_system,
        include_symlinks,
        folder_count,
        file_count,
    ))
}

pub fn load_tree_snapshot(
    cache_dir: &Path,
    root_path: &Path,
    include_system: bool,
    include_symlinks: bool,
) -> Option<ScannedTree> {
    let path = cache_file_for_root(cache_dir, root_path);
    let f = File::open(path).ok()?;
    let mut r = BufReader::with_capacity(64 * 1024, f);

    let (_saved_at_ms, cached_root, inc_sys, inc_sym, _fc, _filec) = read_header(&mut r)?;
    if normalize_root_key(&cached_root) != normalize_root_key(root_path)
        || inc_sys != include_system
        || inc_sym != include_symlinks
    {
        return None;
    }

    let root_id = r_u64(&mut r)? as usize;
    let scan_duration_ms = r_u64(&mut r)?;

    let node_len = r_u32(&mut r)? as usize;
    if node_len == 0 || node_len > 2_000_000 {
        return None;
    }
    let mut nodes = Vec::with_capacity(node_len);
    let mut by_rel_path = HashMap::with_capacity(node_len);

    for _ in 0..node_len {
        let id = r_u64(&mut r)? as usize;
        let rel_path = r_str(&mut r)?;
        let name = r_str(&mut r)?;
        let full_path = PathBuf::from(r_str(&mut r)?);
        let depth = r_u32(&mut r)? as usize;
        let parent = match r_u8(&mut r)? {
            0 => None,
            1 => Some(r_u64(&mut r)? as usize),
            _ => return None,
        };
        let sibling_index = r_u32(&mut r)? as usize;
        let child_len = r_u32(&mut r)? as usize;
        let mut children = Vec::with_capacity(child_len);
        for _ in 0..child_len {
            children.push(r_u64(&mut r)? as usize);
        }

        let mtime_ms = r_i64(&mut r)?;
        let birthtime_ms = r_i64(&mut r)?;
        let latest_mtime_ms = r_i64(&mut r)?;

        let direct_file_count = r_u64(&mut r)?;
        let direct_bytes = r_u64(&mut r)?;
        let mut direct_categories = [0u64; 10];
        for v in &mut direct_categories {
            *v = r_u64(&mut r)?;
        }
        let mut direct_category_bytes = [0u64; 10];
        for v in &mut direct_category_bytes {
            *v = r_u64(&mut r)?;
        }

        let total_file_count = r_u64(&mut r)?;
        let total_bytes = r_u64(&mut r)?;
        let total_dir_count = r_u64(&mut r)?;
        let max_sub_depth = r_u32(&mut r)? as usize;
        let mut total_categories = [0u64; 10];
        for v in &mut total_categories {
            *v = r_u64(&mut r)?;
        }
        let mut total_category_bytes = [0u64; 10];
        for v in &mut total_category_bytes {
            *v = r_u64(&mut r)?;
        }

        let dominant_category = r_opt_cat(&mut r)?;
        let dominant_direct_category = r_opt_cat(&mut r)?;
        let dominant_by_bytes = r_opt_cat(&mut r)?;

        let largest_direct_file = r_opt_preview(&mut r)?;
        let largest_subtree_file = r_opt_preview(&mut r)?;
        let top_len = r_u32(&mut r)? as usize;
        let mut top_direct_files = Vec::with_capacity(top_len);
        for _ in 0..top_len {
            let pname = r_str(&mut r)?;
            let psize = r_u64(&mut r)?;
            let pcat = cat_from_u8(r_u8(&mut r)?)?;
            top_direct_files.push(FilePreview {
                name: pname,
                size: psize,
                category: pcat,
            });
        }

        let skipped_dirs = r_u64(&mut r)?;
        let total_skipped_dirs = r_u64(&mut r)?;

        let is_symlink_dir = r_bool(&mut r)?;
        let symlink_broken = r_bool(&mut r)?;
        let symlink_kind = static_symlink_kind(&r_str(&mut r)?);
        let symlink_target = r_opt_str(&mut r)?;
        let direct_symlink_count = r_u64(&mut r)?;
        let total_symlink_count = r_u64(&mut r)?;
        let broken_symlink_count = r_u64(&mut r)?;
        let mount_badge = r_opt_str(&mut r)?;

        let is_archive = r_bool(&mut r)?;
        let archive_format = static_archive_fmt(&r_str(&mut r)?);
        let archive_compressed_bytes = r_u64(&mut r)?;
        let archive_uncompressed_bytes = r_u64(&mut r)?;

        let name_lower = name.to_ascii_lowercase();
        let path_lower = rel_path.to_ascii_lowercase();
        by_rel_path.insert(rel_path.clone(), id);

        nodes.push(FolderNode {
            id,
            rel_path,
            name,
            name_lower,
            path_lower,
            full_path,
            depth,
            parent,
            sibling_index,
            children,
            mtime_ms,
            birthtime_ms,
            latest_mtime_ms,
            direct_file_count,
            direct_bytes,
            direct_categories,
            direct_category_bytes,
            total_file_count,
            total_bytes,
            total_dir_count,
            max_sub_depth,
            total_categories,
            total_category_bytes,
            dominant_category,
            dominant_direct_category,
            dominant_by_bytes,
            largest_direct_file,
            largest_subtree_file,
            top_direct_files,
            skipped_dirs,
            total_skipped_dirs,
            is_symlink_dir,
            symlink_broken,
            symlink_kind,
            symlink_target,
            direct_symlink_count,
            total_symlink_count,
            broken_symlink_count,
            mount_badge,
            is_archive,
            archive_format,
            archive_compressed_bytes,
            archive_uncompressed_bytes,
        });
    }

    if root_id >= nodes.len() {
        return None;
    }

    let fi_len = r_u32(&mut r)? as usize;
    if fi_len > 5_000_000 {
        return None;
    }
    let mut file_index = Vec::with_capacity(fi_len);
    for _ in 0..fi_len {
        let name = r_str(&mut r)?;
        let name_lower = name.to_ascii_lowercase();
        let folder_id = r_u64(&mut r)? as usize;
        let folder_rel = r_str(&mut r)?;
        let size = r_u64(&mut r)?;
        let category = cat_from_u8(r_u8(&mut r)?)?;
        file_index.push(IndexedFile {
            name,
            name_lower,
            folder_id,
            folder_rel,
            size,
            category,
        });
    }

    let by_custom = r_u64(&mut r)?;
    let by_curated = r_u64(&mut r)?;
    let by_mime = r_u64(&mut r)?;
    let by_os_lookup = r_u64(&mut r)?;
    let by_magic_bytes = r_u64(&mut r)?;
    let remaining_other = r_u64(&mut r)?;
    let ext_len = r_u32(&mut r)? as usize;
    let mut other_extensions = HashMap::with_capacity(ext_len.min(4096));
    for _ in 0..ext_len {
        let ext = r_str(&mut r)?;
        let cnt = r_u64(&mut r)?;
        other_extensions.insert(ext, cnt);
    }

    Some(ScannedTree {
        root_path: cached_root,
        root_id,
        nodes,
        by_rel_path,
        file_index,
        scan_duration_ms,
        include_system: inc_sys,
        include_symlinks: inc_sym,
        generation: 0,
        classification_stats: ClassificationStats {
            by_custom,
            by_curated,
            by_mime,
            by_os_lookup,
            by_magic_bytes,
            remaining_other,
            other_extensions,
        },
    })
}

pub fn list_cache_entries(cache_dir: &Path) -> Vec<CacheEntryInfo> {
    let Ok(rd) = fs::read_dir(cache_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let is_cache = p
            .extension()
            .and_then(|e| e.to_str())
            .map_or(false, |e| e.eq_ignore_ascii_case(CACHE_FILE_EXT));
        if !is_cache {
            continue;
        }
        let file_size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        if let Ok(f) = File::open(&p) {
            let mut r = BufReader::new(f);
            if let Some((
                saved_at_ms,
                root_path,
                include_system,
                include_symlinks,
                folder_count,
                file_count,
            )) = read_header(&mut r)
            {
                out.push(CacheEntryInfo {
                    file_path: p,
                    file_size_bytes,
                    root_path,
                    saved_at_ms,
                    folder_count,
                    file_count,
                    include_system,
                    include_symlinks,
                });
            }
        }
    }
    out.sort_by(|a, b| b.saved_at_ms.cmp(&a.saved_at_ms));
    out
}

pub fn delete_cache_entry(file_path: &Path) -> Result<u64, String> {
    let ok_ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .map_or(false, |e| e.eq_ignore_ascii_case(CACHE_FILE_EXT));
    if !ok_ext {
        return Err("Refusing to delete non-VEXPL cache file".to_string());
    }
    let sz = fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
    fs::remove_file(file_path)
        .map_err(|e| format!("Failed deleting {}: {e}", file_path.display()))?;
    Ok(sz)
}

pub fn clear_all_cache(cache_dir: &Path) -> Result<(usize, u64), String> {
    if !cache_dir.exists() {
        return Ok((0, 0));
    }
    let rd = fs::read_dir(cache_dir)
        .map_err(|e| format!("Could not read cache folder {}: {e}", cache_dir.display()))?;
    let mut removed = 0usize;
    let mut bytes_freed = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if fname.ends_with(".vexplcache") || fname.ends_with(".vexplcache.tmp") {
            let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if fs::remove_file(&p).is_ok() {
                removed += 1;
                bytes_freed += sz;
            }
        }
    }
    Ok((removed, bytes_freed))
}
