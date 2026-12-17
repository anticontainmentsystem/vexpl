use crate::archives::{archive_format_for_name, read_zip_entries};
use crate::classifier::{load_custom_rules, ClassificationStats, FileClassifier};
use crate::platform::PlatformAdapter;
use chrono::{DateTime, Local};
use notify::{
    event::ModifyKind, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Hard safety cap on folder voxels per scan so huge system drives never exhaust RAM.
pub const MAX_SCAN_FOLDERS: usize = 25_000;

pub type NodeId = usize;

pub const SYSTEM_SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    ".runtime",
    ".pytest_cache",
    ".mypy_cache",
    ".next",
    ".nuxt",
    "target",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Code,
    Models,
    Cad3d,
    Images,
    Docs,
    Data,
    Media,
    Binaries,
    Archives,
    Other,
}

pub const ALL_CATEGORIES: [Category; 10] = [
    Category::Code,
    Category::Models,
    Category::Cad3d,
    Category::Images,
    Category::Docs,
    Category::Data,
    Category::Media,
    Category::Binaries,
    Category::Archives,
    Category::Other,
];

impl Category {
    pub fn index(self) -> usize {
        match self {
            Category::Code => 0,
            Category::Models => 1,
            Category::Cad3d => 2,
            Category::Images => 3,
            Category::Docs => 4,
            Category::Data => 5,
            Category::Media => 6,
            Category::Binaries => 7,
            Category::Archives => 8,
            Category::Other => 9,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Code => "Code",
            Category::Models => "AI Models",
            Category::Cad3d => "3D & CAD",
            Category::Images => "Images",
            Category::Docs => "Docs & Text",
            Category::Data => "Data & Config",
            Category::Media => "Video & Audio",
            Category::Binaries => "Binaries & Libs",
            Category::Archives => "Archives",
            Category::Other => "Other",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Category::Code => "CODE",
            Category::Models => "AI/ML",
            Category::Cad3d => "3D/CAD",
            Category::Images => "IMG",
            Category::Docs => "DOCS",
            Category::Data => "DATA",
            Category::Media => "MEDIA",
            Category::Binaries => "BIN",
            Category::Archives => "ARCH",
            Category::Other => "OTHER",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            Category::Code => "code",
            Category::Models => "models",
            Category::Cad3d => "cad3d",
            Category::Images => "images",
            Category::Docs => "docs",
            Category::Data => "data",
            Category::Media => "media",
            Category::Binaries => "binaries",
            Category::Archives => "archives",
            Category::Other => "other",
        }
    }

    pub fn from_id_str(s: &str) -> Option<Self> {
        let lower = s.trim().to_ascii_lowercase();
        ALL_CATEGORIES.iter().copied().find(|c| c.id_str() == lower)
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Category::Code => [0x38, 0xbd, 0xf8],
            Category::Models => [0xc0, 0x84, 0xfc],
            Category::Cad3d => [0xfb, 0xbf, 0x24],
            Category::Images => [0x34, 0xd3, 0x99],
            Category::Docs => [0x60, 0xa5, 0xfa],
            Category::Data => [0x2d, 0xd4, 0xbf],
            Category::Media => [0xfb, 0x71, 0x85],
            Category::Binaries => [0xf9, 0x73, 0x16],
            Category::Archives => [0xa7, 0x8b, 0xfa],
            Category::Other => [0x94, 0xa3, 0xb8],
        }
    }
}

pub fn empty_accent_rgb() -> [u8; 3] {
    [0x47, 0x55, 0x69]
}

#[derive(Debug, Clone)]
pub struct FilePreview {
    pub name: String,
    pub size: u64,
    #[allow(dead_code)]
    pub category: Category,
}

#[derive(Debug, Clone)]
pub struct DirectFileEntry {
    pub name: String,
    pub ext: String,
    pub category: Category,
    pub size: u64,
    pub mtime_ms: i64,
    pub is_symlink: bool,
    pub symlink_broken: bool,
    pub symlink_kind: &'static str,
    pub symlink_target: Option<String>,
}

#[derive(Debug, Clone)]
pub struct IndexedFile {
    pub name: String,
    pub name_lower: String,
    pub folder_id: NodeId,
    pub folder_rel: String,
    pub size: u64,
    pub category: Category,
}

#[derive(Debug, Clone)]
pub struct FolderNode {
    pub id: NodeId,
    pub rel_path: String,
    pub name: String,
    pub name_lower: String,
    pub path_lower: String,
    pub full_path: PathBuf,
    pub depth: usize,
    pub parent: Option<NodeId>,
    pub sibling_index: usize,
    pub children: Vec<NodeId>,

    pub mtime_ms: i64,
    pub birthtime_ms: i64,
    pub latest_mtime_ms: i64,

    pub direct_file_count: u64,
    pub direct_bytes: u64,
    pub direct_categories: [u64; 10],
    pub direct_category_bytes: [u64; 10],

    pub total_file_count: u64,
    pub total_bytes: u64,
    pub total_dir_count: u64,
    pub max_sub_depth: usize,
    pub total_categories: [u64; 10],
    pub total_category_bytes: [u64; 10],

    pub dominant_category: Option<Category>,
    pub dominant_direct_category: Option<Category>,
    pub dominant_by_bytes: Option<Category>,

    pub largest_direct_file: Option<FilePreview>,
    pub largest_subtree_file: Option<FilePreview>,
    pub top_direct_files: Vec<FilePreview>,

    pub skipped_dirs: u64,
    pub total_skipped_dirs: u64,

    // Symlink & Virtual Mount metadata
    pub is_symlink_dir: bool,
    pub symlink_broken: bool,
    pub symlink_kind: &'static str,
    pub symlink_target: Option<String>,
    pub direct_symlink_count: u64,
    pub total_symlink_count: u64,
    pub broken_symlink_count: u64,
    pub mount_badge: Option<String>,

    // Compressed folder (archive treated as a voxel folder) metadata
    pub is_archive: bool,
    pub archive_format: &'static str,
    pub archive_compressed_bytes: u64,
    pub archive_uncompressed_bytes: u64,
}

impl FolderNode {
    pub fn accent_rgb(&self, direct_only: bool) -> [u8; 3] {
        if self.is_archive {
            return [0xf5, 0x9e, 0x0b]; // warm amber-gold for compressed folder voxels
        }
        if self.is_symlink_dir {
            return if self.symlink_broken {
                [0xf8, 0x71, 0x71] // broken link red
            } else {
                [0x22, 0xd3, 0xee] // linked folder bright cyan
            };
        }
        let cat = if direct_only && self.direct_file_count > 0 {
            self.dominant_direct_category
        } else {
            self.dominant_category
        };
        cat.map(|c| c.rgb()).unwrap_or_else(empty_accent_rgb)
    }
}

#[derive(Debug, Clone)]
pub struct ScannedTree {
    pub root_path: PathBuf,
    pub root_id: NodeId,
    pub nodes: Vec<FolderNode>,
    pub by_rel_path: HashMap<String, NodeId>,
    pub file_index: Vec<IndexedFile>,
    pub scan_duration_ms: u64,
    pub include_system: bool,
    pub include_symlinks: bool,
    pub generation: u64,
    pub classification_stats: ClassificationStats,
}

impl ScannedTree {
    pub fn node(&self, id: NodeId) -> &FolderNode {
        &self.nodes[id]
    }

    pub fn root(&self) -> &FolderNode {
        &self.nodes[self.root_id]
    }

    pub fn siblings(&self, id: NodeId) -> Vec<NodeId> {
        let node = self.node(id);
        match node.parent {
            Some(pid) => self.node(pid).children.clone(),
            None => vec![id],
        }
    }

    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.node(id).parent;
        while let Some(pid) = cur {
            out.push(pid);
            cur = self.node(pid).parent;
        }
        out
    }

    /// Computes the shortest sequence of single-pipe hops (parent, sibling, or direct child)
    /// from `from` to `to`, excluding `from` itself and ending at `to`.
    pub fn shortest_path(&self, from: NodeId, to: NodeId) -> Vec<NodeId> {
        if from == to || from >= self.nodes.len() || to >= self.nodes.len() {
            return Vec::new();
        }
        // Direct sibling shortcut (single horizontal sibling pipe!)
        if self.node(from).parent.is_some() && self.node(from).parent == self.node(to).parent {
            return vec![to];
        }
        // Build root->from and root->to chains
        let mut chain_from = vec![from];
        chain_from.extend(self.ancestors(from));
        chain_from.reverse();

        let mut chain_to = vec![to];
        chain_to.extend(self.ancestors(to));
        chain_to.reverse();

        let mut lca_idx = 0usize;
        while lca_idx + 1 < chain_from.len()
            && lca_idx + 1 < chain_to.len()
            && chain_from[lca_idx + 1] == chain_to[lca_idx + 1]
        {
            lca_idx += 1;
        }

        let mut hops = Vec::new();
        // Step down from `from` toward LCA; if we reach a sibling of chain_to[lca_idx+1], hop horizontally!
        let down_steps = &chain_from[lca_idx + 1..];
        let up_steps = &chain_to[lca_idx + 1..];

        if !down_steps.is_empty() && !up_steps.is_empty() {
            // Walk down until the child of LCA on `from`'s side, then hop horizontally to LCA's child on `to`'s side!
            for &nid in down_steps.iter().rev().skip(1) {
                hops.push(nid);
            }
            for &nid in up_steps {
                hops.push(nid);
            }
        } else if !down_steps.is_empty() {
            // `to` is an ancestor of `from` (direct downward pipe!)
            hops.push(to);
        } else {
            // `to` is a descendant of `from`: climb up step by step!
            for &nid in up_steps {
                hops.push(nid);
            }
        }
        hops
    }

    pub fn search(&self, query: &str) -> (Vec<NodeId>, Vec<&IndexedFile>) {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return (Vec::new(), Vec::new());
        }

        let mut folders: Vec<(bool, usize, &str, NodeId)> = self
            .nodes
            .iter()
            .filter(|n| n.name_lower.contains(&q) || n.path_lower.contains(&q))
            .map(|n| (n.name_lower.starts_with(&q), n.depth, n.name.as_str(), n.id))
            .collect();
        folders.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| nat_cmp(a.2, b.2))
        });
        let folder_ids: Vec<NodeId> = folders.into_iter().take(18).map(|x| x.3).collect();

        let mut files: Vec<(bool, u64, &IndexedFile)> = self
            .file_index
            .iter()
            .filter(|f| f.name_lower.contains(&q))
            .take(160)
            .map(|f| (f.name_lower.starts_with(&q), f.size, f))
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        let file_hits: Vec<&IndexedFile> = files.into_iter().take(24).map(|x| x.2).collect();

        (folder_ids, file_hits)
    }
}

pub fn scan_directory_tree(
    root_path: &Path,
    include_system: bool,
    include_symlinks: bool,
    generation: u64,
    custom_rules: &HashMap<String, Category>,
    platform: &Arc<dyn PlatformAdapter>,
    progress_tx: Option<&Sender<FsUpdate>>,
    cancel_flag: Option<&AtomicBool>,
) -> Result<ScannedTree, String> {
    let t0 = Instant::now();
    let skip_set: HashSet<&'static str> = SYSTEM_SKIP_DIRS.iter().copied().collect();
    let mut classifier = FileClassifier::new(platform.clone(), custom_rules.clone());

    let mut nodes: Vec<FolderNode> = Vec::with_capacity(512);
    let mut by_rel_path: HashMap<String, NodeId> = HashMap::with_capacity(512);
    let mut file_index: Vec<IndexedFile> = Vec::with_capacity(4096);

    let resolved = fs::canonicalize(root_path).unwrap_or_else(|_| root_path.to_path_buf());
    let clean_root = strip_verbatim_prefix(&resolved);

    struct ProgressEmitter<'a> {
        tx: Option<&'a Sender<FsUpdate>>,
        last_emit: Instant,
        emitted: u64,
    }
    impl<'a> ProgressEmitter<'a> {
        fn emit(&mut self, item: String, is_dir: bool, folders_seen: u64, files_seen: u64) {
            let Some(tx) = self.tx else { return };
            let now = Instant::now();
            // Emit first 36 items immediately (even for small/fast folders), then throttle to ~55Hz
            if self.emitted < 36 || now.duration_since(self.last_emit) >= Duration::from_millis(18) {
                self.last_emit = now;
                self.emitted += 1;
                let _ = tx.send(FsUpdate::Progress {
                    item,
                    is_dir,
                    folders_seen,
                    files_seen,
                });
            }
        }
    }
    let mut emitter = ProgressEmitter {
        tx: progress_tx,
        last_emit: Instant::now() - Duration::from_secs(1),
        emitted: 0,
    };

    struct PendingChildDir {
        name: String,
        path: PathBuf,
        symlink_info: Option<crate::platform::SymlinkInspection>,
        archive_info: Option<(&'static str, u64, i64, i64)>,
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(
        abs_path: &Path,
        rel_path: String,
        depth: usize,
        parent: Option<NodeId>,
        sibling_index: usize,
        symlink_dir_info: Option<crate::platform::SymlinkInspection>,
        include_system: bool,
        include_symlinks: bool,
        skip_set: &HashSet<&'static str>,
        platform: &Arc<dyn PlatformAdapter>,
        classifier: &mut FileClassifier,
        nodes: &mut Vec<FolderNode>,
        by_rel_path: &mut HashMap<String, NodeId>,
        file_index: &mut Vec<IndexedFile>,
        emitter: &mut ProgressEmitter<'_>,
        cancel_flag: Option<&AtomicBool>,
    ) -> Option<NodeId> {
        if cancel_flag.is_some_and(|c| c.load(AtomicOrdering::Relaxed)) {
            return None;
        }
        if nodes.len() >= MAX_SCAN_FOLDERS {
            return None;
        }
        let meta = fs::symlink_metadata(abs_path)
            .or_else(|_| fs::metadata(abs_path))
            .ok()?;
        let mtime_ms = system_time_to_ms(meta.modified().ok());
        let birthtime_ms = system_time_to_ms(meta.created().ok());

        let id = nodes.len();
        let name = if rel_path.is_empty() {
            abs_path
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| abs_path.to_string_lossy().to_string())
        } else {
            abs_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("?")
                .to_string()
        };

        let name_lower = name.to_ascii_lowercase();
        let path_lower = rel_path.to_ascii_lowercase();
        let mount_badge = platform.detect_mount_badge(abs_path);

        let is_symlink_dir = symlink_dir_info.is_some();
        let (symlink_broken, symlink_kind, symlink_target) = match &symlink_dir_info {
            Some(info) => (
                info.is_broken,
                info.kind_label,
                Some(info.target_display.clone()),
            ),
            None => (false, "", None),
        };

        nodes.push(FolderNode {
            id,
            rel_path: rel_path.clone(),
            name,
            name_lower,
            path_lower,
            full_path: abs_path.to_path_buf(),
            depth,
            parent,
            sibling_index,
            children: Vec::new(),
            mtime_ms,
            birthtime_ms,
            latest_mtime_ms: mtime_ms,
            direct_file_count: 0,
            direct_bytes: 0,
            direct_categories: [0; 10],
            direct_category_bytes: [0; 10],
            total_file_count: 0,
            total_bytes: 0,
            total_dir_count: 0,
            max_sub_depth: 0,
            total_categories: [0; 10],
            total_category_bytes: [0; 10],
            dominant_category: None,
            dominant_direct_category: None,
            dominant_by_bytes: None,
            largest_direct_file: None,
            largest_subtree_file: None,
            top_direct_files: Vec::new(),
            skipped_dirs: 0,
            total_skipped_dirs: 0,
            is_symlink_dir,
            symlink_broken,
            symlink_kind,
            symlink_target,
            direct_symlink_count: 0,
            total_symlink_count: if is_symlink_dir { 1 } else { 0 },
            broken_symlink_count: if is_symlink_dir && symlink_broken { 1 } else { 0 },
            mount_badge,
            is_archive: false,
            archive_format: "",
            archive_compressed_bytes: 0,
            archive_uncompressed_bytes: 0,
        });
        by_rel_path.insert(rel_path.clone(), id);
        let disp_dir = if rel_path.is_empty() {
            format!("{}/", nodes[id].name)
        } else {
            format!("{rel_path}/")
        };
        emitter.emit(disp_dir, true, nodes.len() as u64, file_index.len() as u64);

        // Do NOT recurse inside symlinked directories / NTFS junctions (prevents infinite loops & double counting)
        if is_symlink_dir {
            return Some(id);
        }

        let mut direct_categories = [0u64; 10];
        let mut direct_category_bytes = [0u64; 10];
        let mut total_categories = [0u64; 10];
        let mut total_category_bytes = [0u64; 10];

        let mut direct_file_count = 0u64;
        let mut direct_bytes = 0u64;
        let mut direct_symlink_count = 0u64;
        let mut broken_symlink_count = 0u64;
        let mut latest_mtime_ms = mtime_ms;
        let mut skipped_dirs = 0u64;
        let mut largest_direct: Option<FilePreview> = None;
        let mut largest_subtree: Option<FilePreview> = None;
        let mut direct_previews: Vec<FilePreview> = Vec::new();
        let mut child_dirs: Vec<PendingChildDir> = Vec::new();

        if let Ok(rd) = fs::read_dir(abs_path) {
            for entry in rd.flatten() {
                let Ok(ft) = entry.file_type() else { continue };
                let entry_path = entry.path();
                let fname = entry.file_name().to_string_lossy().to_string();

                // Check OS-specific symlink / NTFS junction status
                let link_info = platform.inspect_symlink(&entry_path, ft.is_symlink());
                if let Some(info) = link_info {
                    if !include_symlinks {
                        continue;
                    }
                    if info.is_dir_link {
                        if !include_system && skip_set.contains(fname.as_str()) {
                            skipped_dirs += 1;
                            continue;
                        }
                        if depth < 16 {
                            child_dirs.push(PendingChildDir {
                                name: fname,
                                path: entry_path,
                                symlink_info: Some(info),
                                archive_info: None,
                            });
                        }
                        continue;
                    } else {
                        // File symlink: classify by target type if valid, count file, do NOT double-count target disk bytes
                        direct_symlink_count += 1;
                        if info.is_broken {
                            broken_symlink_count += 1;
                        }
                        let cat = if info.is_broken {
                            Category::Other
                        } else if let Some(ref tp) = info.target_path {
                            let tname = tp
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or(&fname);
                            classifier.classify(tp, tname)
                        } else {
                            classifier.classify(&entry_path, &fname)
                        };
                        let ci = cat.index();
                        direct_file_count += 1;
                        direct_categories[ci] += 1;
                        total_categories[ci] += 1;

                        direct_previews.push(FilePreview {
                            name: format!("↪ {fname}"),
                            size: 0,
                            category: cat,
                        });
                        file_index.push(IndexedFile {
                            name_lower: fname.to_ascii_lowercase(),
                            name: fname,
                            folder_id: id,
                            folder_rel: rel_path.clone(),
                            size: 0,
                            category: cat,
                        });
                        continue;
                    }
                }

                if ft.is_dir() {
                    if !include_system && skip_set.contains(fname.as_str()) {
                        skipped_dirs += 1;
                        continue;
                    }
                    if depth < 16 && nodes.len() < MAX_SCAN_FOLDERS {
                        child_dirs.push(PendingChildDir {
                            name: fname,
                            path: entry_path,
                            symlink_info: None,
                            archive_info: None,
                        });
                    } else if nodes.len() >= MAX_SCAN_FOLDERS {
                        skipped_dirs += 1;
                    }
                } else if ft.is_file() {
                    let fmeta = match entry.metadata() {
                        Ok(m) => m,
                        Err(_) => continue,
                    };
                    let size = fmeta.len();
                    let fmtime = system_time_to_ms(fmeta.modified().ok());
                    let fbirthtime = system_time_to_ms(fmeta.created().ok());
                    if fmtime > latest_mtime_ms {
                        latest_mtime_ms = fmtime;
                    }
                    let cat = classifier.classify(&entry_path, &fname);
                    let ci = cat.index();
                    let disp_file = if rel_path.is_empty() {
                        fname.clone()
                    } else {
                        format!("{rel_path}/{fname}")
                    };
                    emitter.emit(
                        disp_file,
                        false,
                        nodes.len() as u64,
                        file_index.len() as u64 + 1,
                    );

                    // Surface supported compressed folders (.zip, .7z, .rar, .tar, .tgz, .iso)
                    // as first-class compressed folder voxels alongside regular folders!
                    if depth < 16 {
                        if let Some(arch_fmt) = archive_format_for_name(&fname) {
                            child_dirs.push(PendingChildDir {
                                name: fname.clone(),
                                path: entry_path.clone(),
                                symlink_info: None,
                                archive_info: Some((arch_fmt, size, fmtime, fbirthtime)),
                            });
                        }
                    }

                    direct_file_count += 1;
                    direct_bytes += size;
                    direct_categories[ci] += 1;
                    direct_category_bytes[ci] += size;
                    total_categories[ci] += 1;
                    total_category_bytes[ci] += size;

                    if largest_direct.as_ref().map_or(true, |l| size > l.size) {
                        largest_direct = Some(FilePreview {
                            name: fname.clone(),
                            size,
                            category: cat,
                        });
                    }
                    if largest_subtree.as_ref().map_or(true, |l| size > l.size) {
                        largest_subtree = Some(FilePreview {
                            name: fname.clone(),
                            size,
                            category: cat,
                        });
                    }

                    direct_previews.push(FilePreview {
                        name: fname.clone(),
                        size,
                        category: cat,
                    });

                    file_index.push(IndexedFile {
                        name_lower: fname.to_ascii_lowercase(),
                        name: fname,
                        folder_id: id,
                        folder_rel: rel_path.clone(),
                        size,
                        category: cat,
                    });
                }
            }
        }

        // Strict natural alphabetical ordering for siblings
        child_dirs.sort_by(|a, b| nat_cmp(&a.name, &b.name));

        let mut children_ids = Vec::with_capacity(child_dirs.len());
        let mut total_file_count = direct_file_count;
        let mut total_bytes = direct_bytes;
        let mut total_dir_count = 0u64;
        let mut total_skipped_dirs = skipped_dirs;
        let mut total_symlink_count = direct_symlink_count;
        let mut total_broken_symlinks = broken_symlink_count;
        let mut max_sub_depth = 0usize;

        for (cidx, cdir) in child_dirs.into_iter().enumerate() {
            let child_rel = if rel_path.is_empty() {
                cdir.name.clone()
            } else {
                format!("{rel_path}/{}", cdir.name)
            };

            // Compressed Folder Voxel (.zip, .7z, .rar, .tar, .tgz, .iso)
            if let Some((arch_fmt, comp_bytes, amtime, abirth)) = cdir.archive_info {
                let cid = nodes.len();
                let mut arch_cats = [0u64; 10];
                let mut arch_cat_bytes = [0u64; 10];
                let mut arch_file_count = 0u64;
                let mut arch_dir_count = 0u64;
                let mut arch_uncomp_bytes = 0u64;
                let mut arch_previews: Vec<FilePreview> = Vec::new();
                let mut arch_largest: Option<FilePreview> = None;

                if arch_fmt == "ZIP" && comp_bytes <= 256 * 1024 * 1024 {
                    if let Some(entries) = read_zip_entries(&cdir.path) {
                        for e in entries {
                            if e.is_dir {
                                arch_dir_count += 1;
                                continue;
                            }
                            arch_file_count += 1;
                            arch_uncomp_bytes += e.uncompressed_size;
                            let leaf = e.path.rsplit('/').next().unwrap_or(&e.path);
                            let ecat = classifier.classify(Path::new(leaf), leaf);
                            let eci = ecat.index();
                            arch_cats[eci] += 1;
                            arch_cat_bytes[eci] += e.uncompressed_size;
                            if arch_largest
                                .as_ref()
                                .map_or(true, |l| e.uncompressed_size > l.size)
                            {
                                arch_largest = Some(FilePreview {
                                    name: leaf.to_string(),
                                    size: e.uncompressed_size,
                                    category: ecat,
                                });
                            }
                            if arch_previews.len() < 48 {
                                arch_previews.push(FilePreview {
                                    name: leaf.to_string(),
                                    size: e.uncompressed_size,
                                    category: ecat,
                                });
                            }
                        }
                    }
                }
                arch_previews
                    .sort_by(|a, b| b.size.cmp(&a.size).then_with(|| nat_cmp(&a.name, &b.name)));
                arch_previews.truncate(6);

                let dom_cat = pick_dominant(&arch_cats);
                let dom_bytes = pick_dominant(&arch_cat_bytes);
                nodes.push(FolderNode {
                    id: cid,
                    rel_path: child_rel.clone(),
                    name: cdir.name.clone(),
                    name_lower: cdir.name.to_ascii_lowercase(),
                    path_lower: child_rel.to_ascii_lowercase(),
                    full_path: cdir.path,
                    depth: depth + 1,
                    parent: Some(id),
                    sibling_index: cidx,
                    children: Vec::new(),
                    mtime_ms: amtime,
                    birthtime_ms: abirth,
                    latest_mtime_ms: amtime,
                    direct_file_count: arch_file_count,
                    direct_bytes: comp_bytes,
                    direct_categories: arch_cats,
                    direct_category_bytes: arch_cat_bytes,
                    total_file_count: arch_file_count,
                    total_bytes: comp_bytes,
                    total_dir_count: arch_dir_count,
                    max_sub_depth: if arch_dir_count > 0 { 1 } else { 0 },
                    total_categories: arch_cats,
                    total_category_bytes: arch_cat_bytes,
                    dominant_category: dom_cat,
                    dominant_direct_category: dom_cat,
                    dominant_by_bytes: dom_bytes,
                    largest_direct_file: arch_largest.clone(),
                    largest_subtree_file: arch_largest,
                    top_direct_files: arch_previews,
                    skipped_dirs: 0,
                    total_skipped_dirs: 0,
                    is_symlink_dir: false,
                    symlink_broken: false,
                    symlink_kind: "",
                    symlink_target: None,
                    direct_symlink_count: 0,
                    total_symlink_count: 0,
                    broken_symlink_count: 0,
                    mount_badge: Some(arch_fmt.to_string()),
                    is_archive: true,
                    archive_format: arch_fmt,
                    archive_compressed_bytes: comp_bytes,
                    archive_uncompressed_bytes: arch_uncomp_bytes,
                });
                by_rel_path.insert(child_rel, cid);
                children_ids.push(cid);
                // Do NOT double-count compressed archive bytes/files into parent totals
                // since the archive file is already counted once in the parent's direct files.
                total_dir_count += 1;
                if max_sub_depth < 1 {
                    max_sub_depth = 1;
                }
                continue;
            }

            if cancel_flag.is_some_and(|c| c.load(AtomicOrdering::Relaxed)) {
                return None;
            }
            if let Some(cid) = walk(
                &cdir.path,
                child_rel,
                depth + 1,
                Some(id),
                cidx,
                cdir.symlink_info,
                include_system,
                include_symlinks,
                skip_set,
                platform,
                classifier,
                nodes,
                by_rel_path,
                file_index,
                emitter,
                cancel_flag,
            ) {
                children_ids.push(cid);
                let child = &nodes[cid];
                total_dir_count += 1 + child.total_dir_count;
                total_file_count += child.total_file_count;
                total_bytes += child.total_bytes;
                total_skipped_dirs += child.total_skipped_dirs;
                total_symlink_count += child.total_symlink_count;
                total_broken_symlinks += child.broken_symlink_count;
                if child.max_sub_depth + 1 > max_sub_depth {
                    max_sub_depth = child.max_sub_depth + 1;
                }
                if child.latest_mtime_ms > latest_mtime_ms {
                    latest_mtime_ms = child.latest_mtime_ms;
                }
                for i in 0..10 {
                    total_categories[i] += child.total_categories[i];
                    total_category_bytes[i] += child.total_category_bytes[i];
                }
                if let Some(ref clf) = child.largest_subtree_file {
                    if largest_subtree.as_ref().map_or(true, |l| clf.size > l.size) {
                        largest_subtree = Some(clf.clone());
                    }
                }
            }
        }

        direct_previews
            .sort_by(|a, b| b.size.cmp(&a.size).then_with(|| nat_cmp(&a.name, &b.name)));
        direct_previews.truncate(6);

        let dominant_category = pick_dominant(&total_categories);
        let dominant_direct_category = pick_dominant(&direct_categories);
        let dominant_by_bytes = pick_dominant(&total_category_bytes);

        let node = &mut nodes[id];
        node.children = children_ids;
        node.latest_mtime_ms = latest_mtime_ms;
        node.direct_file_count = direct_file_count;
        node.direct_bytes = direct_bytes;
        node.direct_categories = direct_categories;
        node.direct_category_bytes = direct_category_bytes;
        node.total_file_count = total_file_count;
        node.total_bytes = total_bytes;
        node.total_dir_count = total_dir_count;
        node.max_sub_depth = max_sub_depth;
        node.total_categories = total_categories;
        node.total_category_bytes = total_category_bytes;
        node.dominant_category = dominant_category;
        node.dominant_direct_category = dominant_direct_category;
        node.dominant_by_bytes = dominant_by_bytes;
        node.largest_direct_file = largest_direct;
        node.largest_subtree_file = largest_subtree;
        node.top_direct_files = direct_previews;
        node.skipped_dirs = skipped_dirs;
        node.total_skipped_dirs = total_skipped_dirs;
        node.direct_symlink_count = direct_symlink_count;
        node.total_symlink_count = total_symlink_count;
        node.broken_symlink_count = total_broken_symlinks;

        Some(id)
    }

    let root_id = walk(
        &clean_root,
        String::new(),
        0,
        None,
        0,
        None,
        include_system,
        include_symlinks,
        &skip_set,
        platform,
        &mut classifier,
        &mut nodes,
        &mut by_rel_path,
        &mut file_index,
        &mut emitter,
        cancel_flag,
    );
    if cancel_flag.is_some_and(|c| c.load(AtomicOrdering::Relaxed)) {
        return Err("__CANCELLED__".to_string());
    }
    let root_id = root_id
        .ok_or_else(|| format!("Could not read directory: {}", clean_root.display()))?;

    Ok(ScannedTree {
        root_path: clean_root,
        root_id,
        nodes,
        by_rel_path,
        file_index,
        scan_duration_ms: t0.elapsed().as_millis() as u64,
        include_system,
        include_symlinks,
        generation,
        classification_stats: classifier.stats,
    })
}

pub fn list_direct_files(
    folder_path: &Path,
    include_symlinks: bool,
    custom_rules: &HashMap<String, Category>,
    platform: &Arc<dyn PlatformAdapter>,
) -> Vec<DirectFileEntry> {
    let mut out = Vec::new();
    let mut classifier = FileClassifier::new(platform.clone(), custom_rules.clone());

    // If focused on a Compressed Folder (archive file), inspect its internal contents seamlessly!
    if folder_path.is_file() {
        let fname = folder_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if let Some(fmt) = archive_format_for_name(fname) {
            if fmt == "ZIP" {
                if let Some(entries) = read_zip_entries(folder_path) {
                    for e in entries.into_iter().filter(|e| !e.is_dir).take(600) {
                        let leaf = e.path.rsplit('/').next().unwrap_or(&e.path);
                        let ext = Path::new(leaf)
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(|s| format!(".{}", s.to_ascii_lowercase()))
                            .unwrap_or_else(|| "(none)".to_string());
                        let cat = classifier.classify(Path::new(leaf), leaf);
                        out.push(DirectFileEntry {
                            name: e.path,
                            ext,
                            category: cat,
                            size: e.uncompressed_size,
                            mtime_ms: 0,
                            is_symlink: false,
                            symlink_broken: false,
                            symlink_kind: "",
                            symlink_target: None,
                        });
                    }
                }
            } else {
                for (entry_path, sz, is_dir) in platform.list_archive_entries_fallback(folder_path) {
                    if is_dir {
                        continue;
                    }
                    let leaf = entry_path.rsplit('/').next().unwrap_or(&entry_path);
                    let ext = Path::new(leaf)
                        .extension()
                        .and_then(|s| s.to_str())
                        .map(|s| format!(".{}", s.to_ascii_lowercase()))
                        .unwrap_or_else(|| "(none)".to_string());
                    let cat = classifier.classify(Path::new(leaf), leaf);
                    out.push(DirectFileEntry {
                        name: entry_path,
                        ext,
                        category: cat,
                        size: sz,
                        mtime_ms: 0,
                        is_symlink: false,
                        symlink_broken: false,
                        symlink_kind: "",
                        symlink_target: None,
                    });
                }
            }
            out.sort_by(|a, b| nat_cmp(&a.name, &b.name));
            return out;
        }
    }

    let Ok(rd) = fs::read_dir(folder_path) else {
        return out;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else { continue };
        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let ext = Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e.to_ascii_lowercase()))
            .unwrap_or_else(|| "(none)".to_string());

        if let Some(info) = platform.inspect_symlink(&entry_path, ft.is_symlink()) {
            if !include_symlinks || info.is_dir_link {
                continue;
            }
            let cat = if info.is_broken {
                Category::Other
            } else if let Some(ref tp) = info.target_path {
                let tname = tp.file_name().and_then(|s| s.to_str()).unwrap_or(&name);
                classifier.classify(tp, tname)
            } else {
                classifier.classify(&entry_path, &name)
            };
            let target_size = fs::metadata(&entry_path).map(|m| m.len()).unwrap_or(0);
            let mtime_ms = fs::symlink_metadata(&entry_path)
                .ok()
                .and_then(|m| m.modified().ok());
            out.push(DirectFileEntry {
                name,
                ext,
                category: cat,
                size: target_size,
                mtime_ms: system_time_to_ms(mtime_ms),
                is_symlink: true,
                symlink_broken: info.is_broken,
                symlink_kind: info.kind_label,
                symlink_target: Some(info.target_display),
            });
            continue;
        }

        if !ft.is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let category = classifier.classify(&entry_path, &name);
        out.push(DirectFileEntry {
            name,
            ext,
            category,
            size: meta.len(),
            mtime_ms: system_time_to_ms(meta.modified().ok()),
            is_symlink: false,
            symlink_broken: false,
            symlink_kind: "",
            symlink_target: None,
        });
    }
    out.sort_by(|a, b| nat_cmp(&a.name, &b.name));
    out
}

/* ---------------- Real-Time OS Filesystem Watcher ---------------- */

pub enum WatcherCommand {
    Rescan {
        include_system: bool,
        include_symlinks: bool,
    },
    SetRoot {
        root_path: PathBuf,
        include_system: bool,
        include_symlinks: bool,
    },
    UpdateCustomRules {
        rules: HashMap<String, Category>,
        include_system: bool,
        include_symlinks: bool,
    },
    SetWatchPaused(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Created,
    Modified,
    Removed,
    Read,
    Search,
    Rename,
    Permission,
    Agent,
}

impl ActivityKind {
    pub fn label(self) -> &'static str {
        match self {
            ActivityKind::Created => "CREATE",
            ActivityKind::Modified => "WRITE",
            ActivityKind::Removed => "DELETE",
            ActivityKind::Read => "READ",
            ActivityKind::Search => "SEARCH",
            ActivityKind::Rename => "RENAME",
            ActivityKind::Permission => "PERM",
            ActivityKind::Agent => "AGENT",
        }
    }

    pub fn rgb(self) -> [u8; 3] {
        match self {
            ActivityKind::Created => [127, 227, 181],   // Luminous Mint
            ActivityKind::Modified => [251, 191, 36],   // Amber Gold
            ActivityKind::Removed => [251, 113, 133],   // Alert Coral
            ActivityKind::Read => [125, 211, 252],      // Ice Sky Cyan
            ActivityKind::Search => [34, 211, 238],     // Electric Radar Cyan
            ActivityKind::Rename => [56, 189, 248],     // Bright Sky
            ActivityKind::Permission => [249, 115, 22], // Vivid Orange
            ActivityKind::Agent => [192, 132, 252],     // Neon Violet
        }
    }

    pub fn is_write_like(self) -> bool {
        matches!(
            self,
            ActivityKind::Created
                | ActivityKind::Modified
                | ActivityKind::Removed
                | ActivityKind::Rename
                | ActivityKind::Permission
        )
    }
}

pub enum FsUpdate {
    Progress {
        item: String,
        is_dir: bool,
        folders_seen: u64,
        files_seen: u64,
    },
    Activity {
        path: PathBuf,
        kind: ActivityKind,
        source: String,
    },
    Tree(ScannedTree),
    Cancelled,
    Error(String),
}

pub struct LiveFsService {
    pub rx: Receiver<FsUpdate>,
    pub cmd_tx: Sender<WatcherCommand>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl LiveFsService {
    pub fn spawn(
        initial_root: Option<PathBuf>,
        initial_include_system: bool,
        initial_include_symlinks: bool,
        platform: Arc<dyn PlatformAdapter>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<FsUpdate>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<WatcherCommand>();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel_flag);

        thread::spawn(move || {
            let mut root_path: Option<PathBuf> = initial_root;
            let mut include_system = initial_include_system;
            let mut include_symlinks = initial_include_symlinks;
            let mut watch_paused = false;
            let mut custom_rules = load_custom_rules(&platform.config_dir());
            let mut generation: u64 = 1;

            let send_scan = |tx: &Sender<FsUpdate>,
                             root: &Path,
                             inc_sys: bool,
                             inc_sym: bool,
                             gen_id: u64,
                             rules: &HashMap<String, Category>,
                             plat: &Arc<dyn PlatformAdapter>|
             -> bool {
                cancel_worker.store(false, AtomicOrdering::Relaxed);
                match scan_directory_tree(
                    root,
                    inc_sys,
                    inc_sym,
                    gen_id,
                    rules,
                    plat,
                    Some(tx),
                    Some(&cancel_worker),
                ) {
                    Ok(tree) => tx.send(FsUpdate::Tree(tree)).is_ok(),
                    Err(err) if err == "__CANCELLED__" => tx.send(FsUpdate::Cancelled).is_ok(),
                    Err(err) => tx.send(FsUpdate::Error(err)).is_ok(),
                }
            };

            let make_watcher = |watch_root: &Path| {
                let (ev_tx, ev_rx) = mpsc::channel::<notify::Result<Event>>();
                let mut watcher: Option<RecommendedWatcher> =
                    notify::recommended_watcher(move |res| {
                        let _ = ev_tx.send(res);
                    })
                    .ok();
                if let Some(ref mut w) = watcher {
                    let _ = w.watch(watch_root, RecursiveMode::Recursive);
                }
                (watcher, ev_rx)
            };

            let (mut _watcher, mut ev_rx): (
                Option<RecommendedWatcher>,
                Option<Receiver<notify::Result<Event>>>,
            ) = if let Some(ref initial) = root_path {
                let _ = send_scan(
                    &tx,
                    initial,
                    include_system,
                    include_symlinks,
                    generation,
                    &custom_rules,
                    &platform,
                );
                let (w, rx_ev) = make_watcher(initial);
                (w, Some(rx_ev))
            } else {
                (None, None)
            };

            let skip_set: HashSet<&'static str> = SYSTEM_SKIP_DIRS.iter().copied().collect();
            let mut dirty_since: Option<Instant> = None;
            let debounce = Duration::from_millis(320);
            let mut last_activity_emit = Instant::now() - Duration::from_secs(1);

            // Tail optional `<config_dir>/agent-events.jsonl` so external AI harnesses/hooks
            // can stream live agent read/write/exec events straight into VEXPL's 3D pipes!
            let agent_events_file = platform.config_dir().join("agent-events.jsonl");
            let mut agent_events_offset: u64 = fs::metadata(&agent_events_file)
                .map(|m| m.len())
                .unwrap_or(0);
            let mut last_agent_poll = Instant::now();

            loop {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        WatcherCommand::Rescan {
                            include_system: inc_sys,
                            include_symlinks: inc_sym,
                        } => {
                            include_system = inc_sys;
                            include_symlinks = inc_sym;
                            if let Some(ref rp) = root_path {
                                generation += 1;
                                if !send_scan(
                                    &tx,
                                    rp,
                                    include_system,
                                    include_symlinks,
                                    generation,
                                    &custom_rules,
                                    &platform,
                                ) {
                                    return;
                                }
                            }
                            dirty_since = None;
                        }
                        WatcherCommand::SetRoot {
                            root_path: new_root,
                            include_system: inc_sys,
                            include_symlinks: inc_sym,
                        } => {
                            include_system = inc_sys;
                            include_symlinks = inc_sym;
                            if !new_root.exists() || !new_root.is_dir() {
                                let _ = tx.send(FsUpdate::Error(format!(
                                    "Folder not found: {}",
                                    new_root.display()
                                )));
                                continue;
                            }
                            let (new_w, new_ev_rx) = make_watcher(&new_root);
                            _watcher = new_w;
                            ev_rx = Some(new_ev_rx);
                            root_path = Some(new_root);
                            generation += 1;
                            if let Some(ref rp) = root_path {
                                if !send_scan(
                                    &tx,
                                    rp,
                                    include_system,
                                    include_symlinks,
                                    generation,
                                    &custom_rules,
                                    &platform,
                                ) {
                                    return;
                                }
                            }
                            dirty_since = None;
                        }
                        WatcherCommand::UpdateCustomRules {
                            rules,
                            include_system: inc_sys,
                            include_symlinks: inc_sym,
                        } => {
                            custom_rules = rules;
                            include_system = inc_sys;
                            include_symlinks = inc_sym;
                            if let Some(ref rp) = root_path {
                                generation += 1;
                                if !send_scan(
                                    &tx,
                                    rp,
                                    include_system,
                                    include_symlinks,
                                    generation,
                                    &custom_rules,
                                    &platform,
                                ) {
                                    return;
                                }
                            }
                            dirty_since = None;
                        }
                        WatcherCommand::SetWatchPaused(paused) => {
                            watch_paused = paused;
                            if paused {
                                dirty_since = None;
                            }
                        }
                    }
                }

                if let (Some(ref rp), Some(ref rx_ev)) = (root_path.as_ref(), ev_rx.as_ref()) {
                    while let Ok(ev_res) = rx_ev.try_recv() {
                        if watch_paused {
                            continue;
                        }
                        if let Ok(ev) = ev_res {
                            let kind_opt = match ev.kind {
                                EventKind::Create(_) => Some(ActivityKind::Created),
                                EventKind::Remove(_) => Some(ActivityKind::Removed),
                                EventKind::Modify(ModifyKind::Metadata(_)) => {
                                    Some(ActivityKind::Permission)
                                }
                                EventKind::Modify(ModifyKind::Name(_)) => {
                                    Some(ActivityKind::Rename)
                                }
                                EventKind::Modify(_) => Some(ActivityKind::Modified),
                                _ => None,
                            };
                            let Some(act_kind) = kind_opt else {
                                continue;
                            };
                            if !include_system && event_only_in_skipped(&ev, rp, &skip_set) {
                                continue;
                            }
                            // Emit live activity pulse immediately so glowing packets travel through the 3D pipes!
                            if last_activity_emit.elapsed() >= Duration::from_millis(65) {
                                if let Some(first_p) = ev.paths.first() {
                                    last_activity_emit = Instant::now();
                                    let _ = tx.send(FsUpdate::Activity {
                                        path: first_p.clone(),
                                        kind: act_kind,
                                        source: "Disk".to_string(),
                                    });
                                }
                            }
                            if dirty_since.is_none() {
                                dirty_since = Some(Instant::now());
                            }
                        }
                    }

                    if let Some(since) = dirty_since {
                        if since.elapsed() >= debounce {
                            dirty_since = None;
                            generation += 1;
                            if !send_scan(
                                &tx,
                                rp,
                                include_system,
                                include_symlinks,
                                generation,
                                &custom_rules,
                                &platform,
                            ) {
                                return;
                            }
                        }
                    }
                }

                // Poll external AI Agent Hook Event Bridge (`agent-events.jsonl`) every ~180ms
                if last_agent_poll.elapsed() >= Duration::from_millis(180) {
                    last_agent_poll = Instant::now();
                    if let Ok(meta) = fs::metadata(&agent_events_file) {
                        let len = meta.len();
                        if len < agent_events_offset {
                            agent_events_offset = 0;
                        }
                        if len > agent_events_offset {
                            if let Ok(mut f) = fs::File::open(&agent_events_file) {
                                use std::io::{Read, Seek, SeekFrom};
                                if f.seek(SeekFrom::Start(agent_events_offset)).is_ok() {
                                    let mut buf = String::new();
                                    if f.read_to_string(&mut buf).is_ok() {
                                        agent_events_offset = len;
                                        for line in buf.lines() {
                                            if let Some((agent, action, path)) =
                                                parse_agent_event_jsonl(line)
                                            {
                                                let _ = tx.send(FsUpdate::Activity {
                                                    path,
                                                    kind: ActivityKind::Agent,
                                                    source: format!("{agent}: {action}"),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                thread::sleep(Duration::from_millis(45));
            }
        });

        Self {
            rx,
            cmd_tx,
            cancel_flag,
        }
    }
}

fn event_only_in_skipped(ev: &Event, root: &Path, skip_set: &HashSet<&'static str>) -> bool {
    if ev.paths.is_empty() {
        return false;
    }
    ev.paths.iter().all(|p| {
        let rel = p.strip_prefix(root).unwrap_or(p);
        rel.components().any(|c| {
            c.as_os_str()
                .to_str()
                .map(|s| skip_set.contains(s))
                .unwrap_or(false)
        })
    })
}

fn pick_dominant(counts: &[u64; 10]) -> Option<Category> {
    let mut best_i = None;
    let mut best_v = 0u64;
    for (i, &v) in counts.iter().enumerate() {
        if v > best_v {
            best_v = v;
            best_i = Some(i);
        }
    }
    best_i.map(|i| ALL_CATEGORIES[i])
}

fn system_time_to_ms(st: Option<SystemTime>) -> i64 {
    st.and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path.to_path_buf()
    }
}

pub fn nat_cmp(a: &str, b: &str) -> Ordering {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let (mut i, mut j) = (0, 0);
    while i < ab.len() && j < bb.len() {
        let ca = ab[i];
        let cb = bb[j];
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let na: u128 = a[si..i].parse().unwrap_or(0);
            let nb: u128 = b[sj..j].parse().unwrap_or(0);
            if na != nb {
                return na.cmp(&nb);
            }
        } else {
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            if la != lb {
                return la.cmp(&lb);
            }
            i += 1;
            j += 1;
        }
    }
    ab.len().cmp(&bb.len())
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 || val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[idx])
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

pub fn format_number(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

pub fn format_date(ms: i64) -> String {
    if ms <= 0 {
        return "—".to_string();
    }
    DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.with_timezone(&Local).format("%b %d, %Y").to_string())
        .unwrap_or_else(|| "—".to_string())
}

pub fn format_datetime(ms: i64) -> String {
    if ms <= 0 {
        return "—".to_string();
    }
    DateTime::from_timestamp_millis(ms)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%b %d, %Y %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".to_string())
}

pub fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Parses a single line from `<config_dir>/agent-events.jsonl` (JSON or `agent|action|path`).
fn parse_agent_event_jsonl(line: &str) -> Option<(String, String, PathBuf)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        let extract = |key: &str| -> Option<String> {
            let needle = format!("\"{key}\"");
            let idx = trimmed.find(&needle)?;
            let rest = &trimmed[idx + needle.len()..];
            let colon = rest.find(':')?;
            let after = rest[colon + 1..].trim_start();
            let after_q = after.strip_prefix('"')?;
            let mut out = String::new();
            let mut chars = after_q.chars();
            while let Some(ch) = chars.next() {
                if ch == '\\' {
                    if let Some(esc) = chars.next() {
                        match esc {
                            'n' => out.push('\n'),
                            't' => out.push('\t'),
                            '"' => out.push('"'),
                            '\\' => out.push('\\'),
                            other => out.push(other),
                        }
                    }
                } else if ch == '"' {
                    return Some(out);
                } else {
                    out.push(ch);
                }
            }
            None
        };
        let path_str = extract("path")?;
        let agent = extract("agent").unwrap_or_else(|| "Agent".to_string());
        let action = extract("action").unwrap_or_else(|| "activity".to_string());
        return Some((agent, action, PathBuf::from(path_str)));
    }
    let mut parts = trimmed.splitn(3, '|');
    let agent = parts.next()?.trim().to_string();
    let action = parts.next()?.trim().to_string();
    let path_str = parts.next()?.trim();
    if path_str.is_empty() {
        None
    } else {
        Some((agent, action, PathBuf::from(path_str)))
    }
}
