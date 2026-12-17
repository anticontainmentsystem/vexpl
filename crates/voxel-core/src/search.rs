use crate::archives::read_zip_entries;
use crate::scanner::{Category, NodeId, ScannedTree, SYSTEM_SKIP_DIRS};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Maximum file size scanned during full-text content or symbol search (4 MB).
pub const MAX_CONTENT_SCAN_BYTES: u64 = 4 * 1024 * 1024;
/// Maximum results cap for safety.
pub const DEFAULT_MAX_RESULTS: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchMode {
    All,
    Names,
    Content,
    Symbols,
    Archives,
    Duplicates,
}

impl SearchMode {
    pub fn label(self) -> &'static str {
        match self {
            SearchMode::All => "All",
            SearchMode::Names => "Names",
            SearchMode::Content => "Content",
            SearchMode::Symbols => "Symbols",
            SearchMode::Archives => "Archives",
            SearchMode::Duplicates => "Duplicates",
        }
    }

    pub fn id_str(self) -> &'static str {
        match self {
            SearchMode::All => "all",
            SearchMode::Names => "names",
            SearchMode::Content => "content",
            SearchMode::Symbols => "symbols",
            SearchMode::Archives => "archives",
            SearchMode::Duplicates => "duplicates",
        }
    }

    pub fn from_str_loose(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "name" | "names" | "file" | "files" | "fuzzy" => SearchMode::Names,
            "content" | "text" | "grep" | "rg" | "body" => SearchMode::Content,
            "symbol" | "symbols" | "heading" | "headings" | "def" | "fn" => SearchMode::Symbols,
            "archive" | "archives" | "zip" => SearchMode::Archives,
            "dup" | "dups" | "duplicate" | "duplicates" => SearchMode::Duplicates,
            _ => SearchMode::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchSort {
    Relevance,
    SizeDesc,
    ModifiedDesc,
    NameAsc,
    HitsDesc,
}

impl SearchSort {
    pub fn label(self) -> &'static str {
        match self {
            SearchSort::Relevance => "Relevance",
            SearchSort::SizeDesc => "Largest",
            SearchSort::ModifiedDesc => "Newest",
            SearchSort::NameAsc => "Name A–Z",
            SearchSort::HitsDesc => "Most Hits",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchGroup {
    Folder,
    FileType,
    Flat,
}

impl SearchGroup {
    pub fn label(self) -> &'static str {
        match self {
            SearchGroup::Folder => "Folder",
            SearchGroup::FileType => "Type",
            SearchGroup::Flat => "Flat",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchHitKind {
    Folder,
    File,
    ContentLine,
    Symbol,
    ArchiveEntry,
    DuplicateGroup,
}

impl SearchHitKind {
    pub fn badge(self) -> &'static str {
        match self {
            SearchHitKind::Folder => "DIR",
            SearchHitKind::File => "FILE",
            SearchHitKind::ContentLine => "LINE",
            SearchHitKind::Symbol => "SYM",
            SearchHitKind::ArchiveEntry => "ZIP",
            SearchHitKind::DuplicateGroup => "DUP",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ParsedQuery {
    pub raw: String,
    pub terms: Vec<String>,
    pub excludes: Vec<String>,
    pub exts: Vec<String>,
    pub categories: Vec<Category>,
    pub min_bytes: Option<u64>,
    pub max_bytes: Option<u64>,
    pub modified_within_secs: Option<i64>,
    pub empty_only: bool,
    pub git_dirty_only: bool,
    pub agent_filter: Option<String>,
    pub secret_only: bool,
    pub focused_only: bool,
    pub symbol_hint: bool,
    pub heading_hint: bool,
}

impl ParsedQuery {
    pub fn has_any_constraint(&self) -> bool {
        !self.terms.is_empty()
            || !self.excludes.is_empty()
            || !self.exts.is_empty()
            || !self.categories.is_empty()
            || self.min_bytes.is_some()
            || self.max_bytes.is_some()
            || self.modified_within_secs.is_some()
            || self.empty_only
            || self.git_dirty_only
            || self.agent_filter.is_some()
            || self.secret_only
    }
}

#[derive(Debug, Clone)]
pub struct SearchRequest {
    pub query: String,
    pub mode: SearchMode,
    pub scope_node: Option<NodeId>,
    pub use_regex: bool,
    pub case_sensitive: bool,
    pub fuzzy: bool,
    pub include_ignored: bool,
    pub include_archives: bool,
    pub context_lines: usize,
    pub max_results: usize,
    pub agent_source: Option<String>,
}

impl Default for SearchRequest {
    fn default() -> Self {
        Self {
            query: String::new(),
            mode: SearchMode::All,
            scope_node: None,
            use_regex: false,
            case_sensitive: false,
            fuzzy: true,
            include_ignored: false,
            include_archives: true,
            context_lines: 0,
            max_results: DEFAULT_MAX_RESULTS,
            agent_source: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct SearchExternalContext {
    pub dirty_paths: HashSet<String>,
    pub agent_touched_paths: HashMap<String, Vec<String>>, // normalized path -> list of agent names/callsigns
    pub sensitive_patterns: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub kind: SearchHitKind,
    pub folder_id: NodeId,
    pub folder_rel: String,
    pub file_name: String,
    pub full_path: PathBuf,
    pub size: u64,
    pub mtime_ms: i64,
    pub category: Category,
    pub line_number: Option<usize>,
    pub snippet: String,
    pub context_before: Vec<String>,
    pub context_after: Vec<String>,
    pub score: i32,
    pub archive_inner: Option<String>,
    pub duplicate_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub query: String,
    pub mode: SearchMode,
    pub duration_ms: u64,
    pub cancelled: bool,
    pub truncated: bool,
    pub hits: Vec<SearchHit>,
    pub folder_hit_counts: HashMap<NodeId, usize>,
    pub files_scanned: usize,
}

impl Default for SearchMode {
    fn default() -> Self {
        SearchMode::All
    }
}

#[derive(Debug, Clone)]
pub struct AgentSearchRecord {
    pub agent: String,
    pub callsign: String,
    pub rgb: [u8; 3],
    pub query: String,
    pub mode: String,
    pub hit_count: usize,
    pub matched_folders: Vec<NodeId>,
    pub timestamp_sec: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSearch {
    pub label: String,
    pub query: String,
    pub mode: SearchMode,
}

pub fn default_saved_searches() -> Vec<SavedSearch> {
    vec![
        SavedSearch {
            label: "Large files (>50 MB)".to_string(),
            query: "size:>50mb".to_string(),
            mode: SearchMode::Names,
        },
        SavedSearch {
            label: "Modified today".to_string(),
            query: "modified:today".to_string(),
            mode: SearchMode::Names,
        },
        SavedSearch {
            label: "TODO / FIXME".to_string(),
            query: "TODO".to_string(),
            mode: SearchMode::Content,
        },
        SavedSearch {
            label: "Sensitive files".to_string(),
            query: "secret:".to_string(),
            mode: SearchMode::Names,
        },
        SavedSearch {
            label: "Duplicates in subtree".to_string(),
            query: String::new(),
            mode: SearchMode::Duplicates,
        },
    ]
}

pub fn load_saved_searches(config_dir: &Path) -> Vec<SavedSearch> {
    let p = config_dir.join("saved-searches.tsv");
    let Ok(text) = fs::read_to_string(p) else {
        return default_saved_searches();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let tr = line.trim();
        if tr.is_empty() || tr.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = tr.split('\t').collect();
        if parts.len() >= 3 {
            out.push(SavedSearch {
                label: parts[0].to_string(),
                mode: SearchMode::from_str_loose(parts[1]),
                query: parts[2].to_string(),
            });
        }
    }
    if out.is_empty() {
        default_saved_searches()
    } else {
        out
    }
}

pub fn save_saved_searches(config_dir: &Path, items: &[SavedSearch]) -> Result<(), String> {
    fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let mut out = String::from("# VEXPL Saved Searches (label<TAB>mode<TAB>query)\n");
    for s in items {
        let lbl = s.label.replace(['\t', '\n', '\r'], " ");
        let q = s.query.replace(['\t', '\n', '\r'], " ");
        out.push_str(&format!("{}\t{}\t{}\n", lbl, s.mode.id_str(), q));
    }
    fs::write(config_dir.join("saved-searches.tsv"), out).map_err(|e| e.to_string())
}

/* ============================================================================
   Query Parser (quoted phrases, ext:, type:, size:, modified:, git:, agent:, -exclude)
   ============================================================================ */

fn tokenize_query(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            in_quote = !in_quote;
            continue;
        }
        if !in_quote && c.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn parse_byte_size(s: &str) -> Option<u64> {
    let low = s.trim().to_ascii_lowercase();
    let (num_str, mult) = if let Some(v) = low.strip_suffix("gb").or_else(|| low.strip_suffix('g')) {
        (v, 1024_u64 * 1024 * 1024)
    } else if let Some(v) = low.strip_suffix("mb").or_else(|| low.strip_suffix('m')) {
        (v, 1024_u64 * 1024)
    } else if let Some(v) = low.strip_suffix("kb").or_else(|| low.strip_suffix('k')) {
        (v, 1024_u64)
    } else if let Some(v) = low.strip_suffix('b') {
        (v, 1_u64)
    } else {
        (low.as_str(), 1_u64)
    };
    let n: f64 = num_str.trim().parse().ok()?;
    if n < 0.0 {
        return None;
    }
    Some((n * mult as f64) as u64)
}

fn parse_duration_secs(s: &str) -> Option<i64> {
    let low = s.trim().trim_start_matches('<').to_ascii_lowercase();
    match low.as_str() {
        "today" | "1d" | "day" => return Some(86_400),
        "week" | "7d" => return Some(7 * 86_400),
        "month" | "30d" => return Some(30 * 86_400),
        "hour" | "1h" => return Some(3_600),
        _ => {}
    }
    if let Some(v) = low.strip_suffix('d') {
        return v.parse::<i64>().ok().map(|d| d.max(0) * 86_400);
    }
    if let Some(v) = low.strip_suffix('h') {
        return v.parse::<i64>().ok().map(|h| h.max(0) * 3_600);
    }
    if let Some(v) = low.strip_suffix('m') {
        return v.parse::<i64>().ok().map(|m| m.max(0) * 60);
    }
    None
}

fn parse_category_alias(s: &str) -> Option<Category> {
    if let Some(c) = Category::from_id_str(s) {
        return Some(c);
    }
    match s.trim().to_ascii_lowercase().as_str() {
        "img" | "image" | "photo" | "pic" => Some(Category::Images),
        "doc" | "markdown" | "md" | "text" => Some(Category::Docs),
        "model" | "ai" | "ml" | "gguf" => Some(Category::Models),
        "3d" | "cad" | "mesh" => Some(Category::Cad3d),
        "video" | "audio" | "sound" => Some(Category::Media),
        "bin" | "exe" | "lib" | "dll" => Some(Category::Binaries),
        "arch" | "archive" | "zip" => Some(Category::Archives),
        "cfg" | "config" | "json" | "yaml" => Some(Category::Data),
        _ => None,
    }
}

pub fn parse_query(raw: &str) -> ParsedQuery {
    let mut out = ParsedQuery {
        raw: raw.to_string(),
        ..Default::default()
    };
    for tok in tokenize_query(raw) {
        let low = tok.to_ascii_lowercase();
        if let Some(rest) = low.strip_prefix("ext:") {
            for e in rest.split(',') {
                let clean = e.trim().trim_start_matches('.').to_string();
                if !clean.is_empty() {
                    out.exts.push(clean);
                }
            }
        } else if let Some(rest) = low.strip_prefix("type:") {
            for t in rest.split(',') {
                if let Some(cat) = parse_category_alias(t) {
                    out.categories.push(cat);
                }
            }
        } else if let Some(rest) = low.strip_prefix("size:") {
            if let Some(v) = rest.strip_prefix(">=").or_else(|| rest.strip_prefix('>')) {
                out.min_bytes = parse_byte_size(v);
            } else if let Some(v) = rest.strip_prefix("<=").or_else(|| rest.strip_prefix('<')) {
                out.max_bytes = parse_byte_size(v);
            } else if let Some(v) = parse_byte_size(rest) {
                out.min_bytes = Some(v);
            }
        } else if let Some(rest) = low.strip_prefix("modified:").or_else(|| low.strip_prefix("mod:")) {
            out.modified_within_secs = parse_duration_secs(rest);
        } else if low == "empty:" || low == "is:empty" {
            out.empty_only = true;
        } else if low == "git:dirty" || low == "git:modified" || low == "is:dirty" {
            out.git_dirty_only = true;
        } else if low == "secret:" || low == "watchdog:" || low == "is:secret" {
            out.secret_only = true;
        } else if low == "in:focused" || low == "in:subtree" || low == "scope:focused" {
            out.focused_only = true;
        } else if low == "touched:agent" || low == "agent:*" {
            out.agent_filter = Some(String::new());
        } else if let Some(rest) = low.strip_prefix("agent:") {
            out.agent_filter = Some(rest.trim().to_string());
        } else if let Some(rest) = tok.strip_prefix('-').or_else(|| tok.strip_prefix('!')) {
            if !rest.is_empty() {
                out.excludes.push(rest.to_ascii_lowercase());
            }
        } else if let Some(rest) = tok.strip_prefix('@') {
            out.symbol_hint = true;
            if !rest.is_empty() {
                out.terms.push(rest.to_string());
            }
        } else if let Some(rest) = tok.strip_prefix('#') {
            out.heading_hint = true;
            if !rest.is_empty() {
                out.terms.push(rest.to_string());
            }
        } else if !tok.is_empty() {
            out.terms.push(tok);
        }
    }
    out
}

/* ============================================================================
   Fuzzy Matcher & Zero-Dependency Mini Regex Engine
   ============================================================================ */

pub fn fuzzy_score(haystack: &str, needle: &str, case_sensitive: bool) -> Option<i32> {
    if needle.is_empty() {
        return Some(10);
    }
    let (h, n): (String, String) = if case_sensitive {
        (haystack.to_string(), needle.to_string())
    } else {
        (haystack.to_ascii_lowercase(), needle.to_ascii_lowercase())
    };
    if h == n {
        return Some(1000);
    }
    if h.starts_with(&n) {
        return Some(750 - (h.len() as i32 - n.len() as i32).min(200));
    }
    if let Some(pos) = h.find(&n) {
        let boundary_bonus = if pos == 0
            || matches!(
                h.as_bytes().get(pos.saturating_sub(1)),
                Some(b'/' | b'\\' | b'_' | b'-' | b'.' | b' ')
            ) {
            120
        } else {
            0
        };
        return Some(500 + boundary_bonus - (pos as i32).min(200));
    }

    // Subsequence fuzzy scoring
    let h_chars: Vec<char> = h.chars().collect();
    let n_chars: Vec<char> = n.chars().collect();
    if n_chars.len() > h_chars.len() {
        return None;
    }
    let mut hi = 0usize;
    let mut score = 100i32;
    let mut prev_match: Option<usize> = None;
    for &nc in &n_chars {
        let mut found = None;
        while hi < h_chars.len() {
            if h_chars[hi] == nc {
                found = Some(hi);
                hi += 1;
                break;
            }
            hi += 1;
        }
        let pos = found?;
        if let Some(pm) = prev_match {
            if pos == pm + 1 {
                score += 24; // consecutive bonus
            } else {
                score -= ((pos - pm) as i32).min(12);
            }
        }
        if pos == 0
            || matches!(
                h_chars[pos - 1],
                '/' | '\\' | '_' | '-' | '.' | ' '
            )
        {
            score += 32;
        }
        prev_match = Some(pos);
    }
    Some(score.max(1))
}

#[derive(Debug, Clone)]
enum RxAtom {
    Any,
    Literal(char),
    Digit,
    Word,
    Space,
    Class { negated: bool, chars: Vec<(char, char)> },
}

#[derive(Debug, Clone)]
struct RxToken {
    atom: RxAtom,
    min: usize,
    max: Option<usize>,
}

#[derive(Debug, Clone)]
struct RxBranch {
    anchor_start: bool,
    anchor_end: bool,
    tokens: Vec<RxToken>,
}

#[derive(Debug, Clone)]
pub struct MiniRegex {
    case_sensitive: bool,
    branches: Vec<RxBranch>,
}

impl MiniRegex {
    pub fn compile(pattern: &str, case_sensitive: bool) -> Result<Self, String> {
        let mut branches = Vec::new();
        for part in split_top_level_pipes(pattern) {
            branches.push(compile_branch(&part, case_sensitive)?);
        }
        Ok(Self {
            case_sensitive,
            branches,
        })
    }

    pub fn is_match(&self, text: &str) -> bool {
        let chars: Vec<char> = if self.case_sensitive {
            text.chars().collect()
        } else {
            text.to_ascii_lowercase().chars().collect()
        };
        self.branches.iter().any(|b| match_branch(b, &chars))
    }
}

fn split_top_level_pipes(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_class = false;
    let mut esc = false;
    for c in s.chars() {
        if esc {
            cur.push(c);
            esc = false;
            continue;
        }
        if c == '\\' {
            cur.push(c);
            esc = true;
            continue;
        }
        if c == '[' {
            in_class = true;
            cur.push(c);
        } else if c == ']' {
            in_class = false;
            cur.push(c);
        } else if c == '|' && !in_class {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}

fn compile_branch(pat: &str, case_sensitive: bool) -> Result<RxBranch, String> {
    let mut s = pat;
    let anchor_start = if let Some(rest) = s.strip_prefix('^') {
        s = rest;
        true
    } else {
        false
    };
    let anchor_end = if let Some(rest) = s.strip_suffix('$') {
        if !rest.ends_with('\\') {
            s = rest;
            true
        } else {
            false
        }
    } else {
        false
    };

    let raw_chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    while i < raw_chars.len() {
        let c = raw_chars[i];
        let atom = if c == '\\' && i + 1 < raw_chars.len() {
            i += 1;
            match raw_chars[i] {
                'd' => RxAtom::Digit,
                'w' => RxAtom::Word,
                's' => RxAtom::Space,
                other => RxAtom::Literal(if case_sensitive {
                    other
                } else {
                    other.to_ascii_lowercase()
                }),
            }
        } else if c == '.' {
            RxAtom::Any
        } else if c == '[' {
            i += 1;
            let mut negated = false;
            if i < raw_chars.len() && raw_chars[i] == '^' {
                negated = true;
                i += 1;
            }
            let mut ranges = Vec::new();
            while i < raw_chars.len() && raw_chars[i] != ']' {
                let start = if case_sensitive {
                    raw_chars[i]
                } else {
                    raw_chars[i].to_ascii_lowercase()
                };
                if i + 2 < raw_chars.len() && raw_chars[i + 1] == '-' && raw_chars[i + 2] != ']' {
                    let end = if case_sensitive {
                        raw_chars[i + 2]
                    } else {
                        raw_chars[i + 2].to_ascii_lowercase()
                    };
                    ranges.push((start, end));
                    i += 3;
                } else {
                    ranges.push((start, start));
                    i += 1;
                }
            }
            RxAtom::Class {
                negated,
                chars: ranges,
            }
        } else {
            RxAtom::Literal(if case_sensitive {
                c
            } else {
                c.to_ascii_lowercase()
            })
        };
        i += 1;

        let (min, max) = if i < raw_chars.len() {
            match raw_chars[i] {
                '*' => {
                    i += 1;
                    (0, None)
                }
                '+' => {
                    i += 1;
                    (1, None)
                }
                '?' => {
                    i += 1;
                    (0, Some(1))
                }
                _ => (1, Some(1)),
            }
        } else {
            (1, Some(1))
        };
        tokens.push(RxToken { atom, min, max });
    }
    Ok(RxBranch {
        anchor_start,
        anchor_end,
        tokens,
    })
}

fn atom_matches(atom: &RxAtom, c: char) -> bool {
    match atom {
        RxAtom::Any => c != '\n',
        RxAtom::Literal(l) => c == *l,
        RxAtom::Digit => c.is_ascii_digit(),
        RxAtom::Word => c.is_ascii_alphanumeric() || c == '_',
        RxAtom::Space => c.is_whitespace(),
        RxAtom::Class { negated, chars } => {
            let hit = chars.iter().any(|&(a, b)| c >= a && c <= b);
            if *negated { !hit } else { hit }
        }
    }
}

fn match_branch(branch: &RxBranch, text: &[char]) -> bool {
    let mut steps = 0usize;
    if branch.anchor_start {
        return match_at(&branch.tokens, 0, text, 0, branch.anchor_end, &mut steps);
    }
    for start in 0..=text.len() {
        if match_at(&branch.tokens, 0, text, start, branch.anchor_end, &mut steps) {
            return true;
        }
        if steps > 12_000 {
            return false;
        }
    }
    false
}

fn match_at(
    tokens: &[RxToken],
    ti: usize,
    text: &[char],
    si: usize,
    anchor_end: bool,
    steps: &mut usize,
) -> bool {
    *steps += 1;
    if *steps > 12_000 {
        return false;
    }
    if ti == tokens.len() {
        return !anchor_end || si == text.len();
    }
    let tok = &tokens[ti];
    let mut max_rep = 0usize;
    while si + max_rep < text.len()
        && tok.max.map_or(true, |m| max_rep < m)
        && atom_matches(&tok.atom, text[si + max_rep])
    {
        max_rep += 1;
    }
    if max_rep < tok.min {
        return false;
    }
    for rep in (tok.min..=max_rep).rev() {
        if match_at(tokens, ti + 1, text, si + rep, anchor_end, steps) {
            return true;
        }
    }
    false
}

fn text_matches_term(
    haystack: &str,
    term: &str,
    use_regex: bool,
    case_sensitive: bool,
    fuzzy: bool,
    compiled_rx: Option<&MiniRegex>,
) -> Option<i32> {
    if term.is_empty() {
        return Some(10);
    }
    if use_regex {
        if let Some(rx) = compiled_rx {
            return if rx.is_match(haystack) {
                Some(450)
            } else {
                None
            };
        }
    }
    if fuzzy {
        return fuzzy_score(haystack, term, case_sensitive);
    }
    if case_sensitive {
        if haystack.contains(term) {
            Some(500)
        } else {
            None
        }
    } else if haystack
        .to_ascii_lowercase()
        .contains(&term.to_ascii_lowercase())
    {
        Some(500)
    } else {
        None
    }
}

/* ============================================================================
   Symbol & Heading Detection + Secret Pattern Helper
   ============================================================================ */

fn extract_symbol_or_heading(line: &str, ext: &str, headings_only: bool) -> Option<String> {
    let tr = line.trim();
    if tr.is_empty() || tr.len() > 220 {
        return None;
    }
    if ext == "md" || ext == "markdown" || ext == "mdx" {
        if tr.starts_with('#') && tr.chars().nth(1).map_or(false, |c| c == '#' || c == ' ') {
            return Some(tr.to_string());
        }
        return None;
    }
    if headings_only {
        return None;
    }
    match ext {
        "rs" => {
            let s = tr
                .strip_prefix("pub(crate) ")
                .or_else(|| tr.strip_prefix("pub(super) "))
                .or_else(|| tr.strip_prefix("pub "))
                .unwrap_or(tr);
            let s = s.strip_prefix("async ").unwrap_or(s);
            if s.starts_with("fn ")
                || s.starts_with("struct ")
                || s.starts_with("enum ")
                || s.starts_with("trait ")
                || s.starts_with("impl ")
                || s.starts_with("mod ")
                || s.starts_with("const ")
            {
                return Some(tr.to_string());
            }
        }
        "py" => {
            if tr.starts_with("def ")
                || tr.starts_with("async def ")
                || tr.starts_with("class ")
            {
                return Some(tr.to_string());
            }
        }
        "js" | "jsx" | "ts" | "tsx" | "mjs" => {
            let s = tr.strip_prefix("export ").unwrap_or(tr);
            let s = s.strip_prefix("default ").unwrap_or(s);
            let s = s.strip_prefix("async ").unwrap_or(s);
            if s.starts_with("function ")
                || s.starts_with("class ")
                || s.starts_with("interface ")
                || s.starts_with("type ")
                || s.starts_with("enum ")
                || (s.starts_with("const ") && (s.contains("=>") || s.contains("= function")))
            {
                return Some(tr.to_string());
            }
        }
        "go" => {
            if tr.starts_with("func ") || tr.starts_with("type ") {
                return Some(tr.to_string());
            }
        }
        "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt" => {
            if tr.starts_with("class ")
                || tr.starts_with("struct ")
                || tr.starts_with("interface ")
                || tr.starts_with("enum ")
                || tr.starts_with("public class ")
                || tr.starts_with("public interface ")
                || tr.starts_with("public static ")
            {
                return Some(tr.to_string());
            }
        }
        "sh" | "bash" | "ps1" => {
            if tr.starts_with("function ") || (tr.ends_with("() {") && !tr.starts_with('#')) {
                return Some(tr.to_string());
            }
        }
        _ => {}
    }
    None
}

fn matches_sensitive_name(name_lower: &str, patterns: &[String]) -> bool {
    if name_lower == ".env.example" || name_lower == ".env.sample" {
        return false;
    }
    let default_hits = name_lower == ".env"
        || name_lower.starts_with(".env.")
        || name_lower.ends_with(".pem")
        || name_lower.ends_with(".key")
        || name_lower.ends_with(".p12")
        || name_lower.ends_with(".pfx")
        || name_lower == "id_rsa"
        || name_lower == "id_ed25519"
        || name_lower == "secrets.json"
        || name_lower == "credentials.json"
        || name_lower == ".mcp.json";
    if default_hits {
        return true;
    }
    for pat in patterns {
        let pl = pat.trim().to_ascii_lowercase();
        if pl.is_empty() {
            continue;
        }
        if let Some(suf) = pl.strip_prefix('*') {
            if name_lower.ends_with(suf) {
                return true;
            }
        } else if let Some(pre) = pl.strip_suffix('*') {
            if name_lower.starts_with(pre) {
                return true;
            }
        } else if name_lower == pl {
            return true;
        }
    }
    false
}

fn norm_path_key(p: &Path) -> String {
    p.to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn is_subtree_member(tree: &ScannedTree, node_id: NodeId, scope: Option<NodeId>) -> bool {
    let Some(scope_id) = scope else {
        return true;
    };
    if node_id == scope_id {
        return true;
    }
    let mut cur = tree.nodes.get(node_id).and_then(|n| n.parent);
    while let Some(pid) = cur {
        if pid == scope_id {
            return true;
        }
        cur = tree.nodes.get(pid).and_then(|n| n.parent);
    }
    false
}

fn folder_is_system_skipped(rel_path: &str) -> bool {
    rel_path
        .split(['/', '\\'])
        .any(|seg| SYSTEM_SKIP_DIRS.iter().any(|s| seg.eq_ignore_ascii_case(s)))
}

fn path_excluded(rel_lower: &str, name_lower: &str, excludes: &[String]) -> bool {
    excludes.iter().any(|ex| {
        if let Some(suf) = ex.strip_prefix('*') {
            name_lower.ends_with(suf)
        } else {
            rel_lower.contains(ex) || name_lower.contains(ex)
        }
    })
}

fn file_mtime_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/* ============================================================================
   Exact Duplicate File Finder (Size -> 4KB Head/Tail Fingerprint -> Byte Compare)
   ============================================================================ */

fn head_tail_fingerprint(path: &Path, size: u64) -> Option<(u64, u64)> {
    let mut f = File::open(path).ok()?;
    let mut buf = [0u8; 4096];
    let n1 = f.read(&mut buf).ok()?;
    let h1 = fnv1a_64(&buf[..n1]);
    let h2 = if size > 4096 {
        let seek_pos = size.saturating_sub(4096);
        f.seek(SeekFrom::Start(seek_pos)).ok()?;
        let n2 = f.read(&mut buf).ok()?;
        fnv1a_64(&buf[..n2])
    } else {
        h1
    };
    Some((h1, h2))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn files_identical(a: &Path, b: &Path, cancel: &AtomicBool) -> bool {
    let (Ok(mut fa), Ok(mut fb)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let mut ba = [0u8; 16384];
    let mut bb = [0u8; 16384];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let (Ok(na), Ok(nb)) = (fa.read(&mut ba), fb.read(&mut bb)) else {
            return false;
        };
        if na != nb {
            return false;
        }
        if na == 0 {
            return true;
        }
        if ba[..na] != bb[..nb] {
            return false;
        }
    }
}

/* ============================================================================
   Main Unified Search Engine (Sync + Background Cancellable Runner)
   ============================================================================ */

pub fn run_search_sync(
    tree: &ScannedTree,
    req: &SearchRequest,
    ext_ctx: &SearchExternalContext,
    cancel: &AtomicBool,
) -> SearchResults {
    let t0 = Instant::now();
    let parsed = parse_query(&req.query);
    let effective_mode = if req.mode == SearchMode::All && (parsed.symbol_hint || parsed.heading_hint)
    {
        SearchMode::Symbols
    } else {
        req.mode
    };
    let max_results = req.max_results.clamp(1, 2000);
    let mut res = SearchResults {
        query: req.query.clone(),
        mode: effective_mode,
        ..Default::default()
    };

    if effective_mode != SearchMode::Duplicates && !parsed.has_any_constraint() {
        return res;
    }

    let scope = if parsed.focused_only {
        req.scope_node
    } else {
        req.scope_node
    };

    let compiled_terms: Vec<Option<MiniRegex>> = parsed
        .terms
        .iter()
        .map(|t| {
            if req.use_regex {
                MiniRegex::compile(t, req.case_sensitive).ok()
            } else {
                None
            }
        })
        .collect();

    let now_ms = now_epoch_ms();
    let mut hits: Vec<SearchHit> = Vec::new();
    let mut files_scanned = 0usize;

    // 1. DUPLICATE FILE FINDER MODE
    if effective_mode == SearchMode::Duplicates {
        let mut by_size: HashMap<u64, Vec<(NodeId, String, String, PathBuf, Category)>> =
            HashMap::new();
        for f in &tree.file_index {
            if cancel.load(Ordering::Relaxed) {
                res.cancelled = true;
                break;
            }
            if f.size == 0 || !is_subtree_member(tree, f.folder_id, scope) {
                continue;
            }
            if !req.include_ignored && folder_is_system_skipped(&f.folder_rel) {
                continue;
            }
            if path_excluded(&f.folder_rel.to_ascii_lowercase(), &f.name_lower, &parsed.excludes) {
                continue;
            }
            if !parsed.exts.is_empty() {
                let ext = Path::new(&f.name_lower)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("");
                if !parsed.exts.iter().any(|x| x == ext) {
                    continue;
                }
            }
            if !parsed.categories.is_empty() && !parsed.categories.contains(&f.category) {
                continue;
            }
            if let Some(min_b) = parsed.min_bytes {
                if f.size < min_b {
                    continue;
                }
            }
            if let Some(max_b) = parsed.max_bytes {
                if f.size > max_b {
                    continue;
                }
            }
            let full = tree.node(f.folder_id).full_path.join(&f.name);
            by_size
                .entry(f.size)
                .or_default()
                .push((f.folder_id, f.folder_rel.clone(), f.name.clone(), full, f.category));
        }

        // Largest duplicate groups first (most useful for cleanup!)
        let mut size_groups: Vec<(u64, Vec<(NodeId, String, String, PathBuf, Category)>)> = by_size
            .into_iter()
            .filter(|(_, v)| v.len() >= 2)
            .collect();
        size_groups.sort_by(|a, b| b.0.cmp(&a.0));

        for (size, candidates) in size_groups {
            if cancel.load(Ordering::Relaxed) {
                res.cancelled = true;
                break;
            }
            let mut by_fp: HashMap<(u64, u64), Vec<(NodeId, String, String, PathBuf, Category)>> =
                HashMap::new();
            for item in candidates {
                if cancel.load(Ordering::Relaxed) {
                    res.cancelled = true;
                    break;
                }
                files_scanned += 1;
                if let Some(fp) = head_tail_fingerprint(&item.3, size) {
                    by_fp.entry(fp).or_default().push(item);
                }
            }
            for (_, fp_group) in by_fp {
                if fp_group.len() < 2 {
                    continue;
                }
                // Verify exact byte equality into clusters
                let mut clusters: Vec<Vec<(NodeId, String, String, PathBuf, Category)>> = Vec::new();
                for item in fp_group {
                    let mut placed = false;
                    for cl in &mut clusters {
                        if files_identical(&cl[0].3, &item.3, cancel) {
                            cl.push(item.clone());
                            placed = true;
                            break;
                        }
                    }
                    if !placed {
                        clusters.push(vec![item]);
                    }
                }
                for cl in clusters {
                    if cl.len() < 2 {
                        continue;
                    }
                    let all_paths: Vec<PathBuf> = cl.iter().map(|c| c.3.clone()).collect();
                    let first = &cl[0];
                    let snippet = format!(
                        "{} identical copies ({} wasted)",
                        cl.len(),
                        crate::scanner::format_bytes(size * (cl.len() as u64 - 1))
                    );
                    hits.push(SearchHit {
                        kind: SearchHitKind::DuplicateGroup,
                        folder_id: first.0,
                        folder_rel: first.1.clone(),
                        file_name: first.2.clone(),
                        full_path: first.3.clone(),
                        size,
                        mtime_ms: file_mtime_ms(&first.3),
                        category: first.4,
                        line_number: None,
                        snippet,
                        context_before: Vec::new(),
                        context_after: Vec::new(),
                        score: (size.min(i32::MAX as u64)) as i32,
                        archive_inner: None,
                        duplicate_paths: all_paths,
                    });
                    if hits.len() >= max_results {
                        res.truncated = true;
                        break;
                    }
                }
                if hits.len() >= max_results {
                    break;
                }
            }
            if hits.len() >= max_results {
                break;
            }
        }
    }

    // 2. FOLDER & FILE NAME SEARCH (All / Names)
    if matches!(effective_mode, SearchMode::All | SearchMode::Names) {
        // Folders (only when no extension-only filter is set)
        if parsed.exts.is_empty() && !parsed.secret_only {
            for node in &tree.nodes {
                if cancel.load(Ordering::Relaxed) {
                    res.cancelled = true;
                    break;
                }
                if !is_subtree_member(tree, node.id, scope) {
                    continue;
                }
                if !req.include_ignored && folder_is_system_skipped(&node.rel_path) {
                    continue;
                }
                if path_excluded(&node.path_lower, &node.name_lower, &parsed.excludes) {
                    continue;
                }
                if parsed.empty_only && (node.total_file_count > 0 || !node.children.is_empty()) {
                    continue;
                }
                if let Some(min_b) = parsed.min_bytes {
                    if node.total_bytes < min_b {
                        continue;
                    }
                }
                if let Some(max_b) = parsed.max_bytes {
                    if node.total_bytes > max_b {
                        continue;
                    }
                }
                if let Some(within) = parsed.modified_within_secs {
                    if now_ms.saturating_sub(node.latest_mtime_ms) > within * 1000 {
                        continue;
                    }
                }
                if !parsed.categories.is_empty()
                    && !node
                        .dominant_category
                        .map_or(false, |c| parsed.categories.contains(&c))
                {
                    continue;
                }
                let node_key = norm_path_key(&node.full_path);
                if parsed.git_dirty_only
                    && !ext_ctx
                        .dirty_paths
                        .iter()
                        .any(|dp| dp == &node_key || dp.starts_with(&format!("{node_key}/")))
                {
                    continue;
                }
                if let Some(ref af) = parsed.agent_filter {
                    let hit_ag = ext_ctx.agent_touched_paths.iter().any(|(kp, ags)| {
                        (kp == &node_key || kp.starts_with(&format!("{node_key}/")))
                            && (af.is_empty()
                                || ags.iter().any(|a| a.to_ascii_lowercase().contains(af)))
                    });
                    if !hit_ag {
                        continue;
                    }
                }
                let mut total_score = 40i32;
                let mut matched_all = true;
                for (ti, term) in parsed.terms.iter().enumerate() {
                    let s1 = text_matches_term(
                        &node.name,
                        term,
                        req.use_regex,
                        req.case_sensitive,
                        req.fuzzy,
                        compiled_terms[ti].as_ref(),
                    );
                    let s2 = text_matches_term(
                        &node.rel_path,
                        term,
                        req.use_regex,
                        req.case_sensitive,
                        req.fuzzy,
                        compiled_terms[ti].as_ref(),
                    );
                    if let Some(best) = s1.map(|x| x + 60).into_iter().chain(s2).max() {
                        total_score += best;
                    } else {
                        matched_all = false;
                        break;
                    }
                }
                if matched_all {
                    hits.push(SearchHit {
                        kind: SearchHitKind::Folder,
                        folder_id: node.id,
                        folder_rel: node.rel_path.clone(),
                        file_name: String::new(),
                        full_path: node.full_path.clone(),
                        size: node.total_bytes,
                        mtime_ms: node.latest_mtime_ms,
                        category: node.dominant_category.unwrap_or(Category::Other),
                        line_number: None,
                        snippet: format!(
                            "{} files · {} subfolders",
                            node.total_file_count,
                            node.children.len()
                        ),
                        context_before: Vec::new(),
                        context_after: Vec::new(),
                        score: total_score + 20,
                        archive_inner: None,
                        duplicate_paths: Vec::new(),
                    });
                }
            }
        }

        // Indexed Files
        for f in &tree.file_index {
            if cancel.load(Ordering::Relaxed) {
                res.cancelled = true;
                break;
            }
            if !is_subtree_member(tree, f.folder_id, scope) {
                continue;
            }
            if !req.include_ignored && folder_is_system_skipped(&f.folder_rel) {
                continue;
            }
            if path_excluded(&f.folder_rel.to_ascii_lowercase(), &f.name_lower, &parsed.excludes) {
                continue;
            }
            if parsed.empty_only && f.size > 0 {
                continue;
            }
            if !parsed.exts.is_empty() {
                let ext = Path::new(&f.name_lower)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("");
                if !parsed.exts.iter().any(|x| x == ext) {
                    continue;
                }
            }
            if !parsed.categories.is_empty() && !parsed.categories.contains(&f.category) {
                continue;
            }
            if let Some(min_b) = parsed.min_bytes {
                if f.size < min_b {
                    continue;
                }
            }
            if let Some(max_b) = parsed.max_bytes {
                if f.size > max_b {
                    continue;
                }
            }
            if parsed.secret_only && !matches_sensitive_name(&f.name_lower, &ext_ctx.sensitive_patterns)
            {
                continue;
            }
            let full = tree.node(f.folder_id).full_path.join(&f.name);
            let fkey = norm_path_key(&full);
            if parsed.git_dirty_only && !ext_ctx.dirty_paths.contains(&fkey) {
                continue;
            }
            if let Some(ref af) = parsed.agent_filter {
                let hit_ag = ext_ctx.agent_touched_paths.get(&fkey).map_or(false, |ags| {
                    af.is_empty() || ags.iter().any(|a| a.to_ascii_lowercase().contains(af))
                });
                if !hit_ag {
                    continue;
                }
            }

            let mut total_score = 30i32;
            let mut matched_all = true;
            for (ti, term) in parsed.terms.iter().enumerate() {
                let rel_full = if f.folder_rel.is_empty() {
                    f.name.clone()
                } else {
                    format!("{}/{}", f.folder_rel, f.name)
                };
                let s1 = text_matches_term(
                    &f.name,
                    term,
                    req.use_regex,
                    req.case_sensitive,
                    req.fuzzy,
                    compiled_terms[ti].as_ref(),
                );
                let s2 = text_matches_term(
                    &rel_full,
                    term,
                    req.use_regex,
                    req.case_sensitive,
                    req.fuzzy,
                    compiled_terms[ti].as_ref(),
                );
                if let Some(best) = s1.map(|x| x + 50).into_iter().chain(s2).max() {
                    total_score += best;
                } else {
                    matched_all = false;
                    break;
                }
            }
            if !matched_all {
                continue;
            }

            let mtime = if parsed.modified_within_secs.is_some() {
                let mt = file_mtime_ms(&full);
                if let Some(within) = parsed.modified_within_secs {
                    if now_ms.saturating_sub(mt) > within * 1000 {
                        continue;
                    }
                }
                mt
            } else {
                tree.node(f.folder_id).latest_mtime_ms
            };

            hits.push(SearchHit {
                kind: SearchHitKind::File,
                folder_id: f.folder_id,
                folder_rel: f.folder_rel.clone(),
                file_name: f.name.clone(),
                full_path: full,
                size: f.size,
                mtime_ms: mtime,
                category: f.category,
                line_number: None,
                snippet: String::new(),
                context_before: Vec::new(),
                context_after: Vec::new(),
                score: total_score,
                archive_inner: None,
                duplicate_paths: Vec::new(),
            });
        }
    }

    // 3. ARCHIVE INNER-FILENAME SEARCH (.zip central directory)
    if (effective_mode == SearchMode::Archives
        || (effective_mode == SearchMode::All && req.include_archives))
        && !res.cancelled
    {
        for node in &tree.nodes {
            if cancel.load(Ordering::Relaxed) {
                res.cancelled = true;
                break;
            }
            if !node.is_archive || node.archive_format != "ZIP" {
                continue;
            }
            if !is_subtree_member(tree, node.id, scope) {
                continue;
            }
            let Some(entries) = read_zip_entries(&node.full_path) else {
                continue;
            };
            for ent in entries {
                if ent.is_dir {
                    continue;
                }
                let ent_low = ent.path.to_ascii_lowercase();
                if path_excluded(&node.path_lower, &ent_low, &parsed.excludes) {
                    continue;
                }
                if !parsed.exts.is_empty() {
                    let ext = Path::new(&ent_low)
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("");
                    if !parsed.exts.iter().any(|x| x == ext) {
                        continue;
                    }
                }
                let mut total_score = 25i32;
                let mut ok = true;
                for (ti, term) in parsed.terms.iter().enumerate() {
                    if let Some(sc) = text_matches_term(
                        &ent.path,
                        term,
                        req.use_regex,
                        req.case_sensitive,
                        req.fuzzy,
                        compiled_terms[ti].as_ref(),
                    ) {
                        total_score += sc;
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    hits.push(SearchHit {
                        kind: SearchHitKind::ArchiveEntry,
                        folder_id: node.id,
                        folder_rel: node.rel_path.clone(),
                        file_name: node.name.clone(),
                        full_path: node.full_path.clone(),
                        size: ent.uncompressed_size,
                        mtime_ms: node.mtime_ms,
                        category: Category::Archives,
                        line_number: None,
                        snippet: ent.path.clone(),
                        context_before: Vec::new(),
                        context_after: Vec::new(),
                        score: total_score,
                        archive_inner: Some(ent.path),
                        duplicate_paths: Vec::new(),
                    });
                    if hits.len() >= max_results * 2 {
                        break;
                    }
                }
            }
        }
    }

    // 4. PARALLEL FULL-TEXT CONTENT & SYMBOL SEARCH
    let want_content = matches!(effective_mode, SearchMode::Content)
        || (effective_mode == SearchMode::All && !parsed.terms.is_empty());
    let want_symbols = effective_mode == SearchMode::Symbols;

    if (want_content || want_symbols) && !res.cancelled {
        let mut candidates: Vec<(NodeId, String, String, PathBuf, u64, Category)> = Vec::new();
        for f in &tree.file_index {
            if f.size == 0 || f.size > MAX_CONTENT_SCAN_BYTES {
                continue;
            }
            if !is_subtree_member(tree, f.folder_id, scope) {
                continue;
            }
            if !req.include_ignored && folder_is_system_skipped(&f.folder_rel) {
                continue;
            }
            if path_excluded(&f.folder_rel.to_ascii_lowercase(), &f.name_lower, &parsed.excludes) {
                continue;
            }
            // Skip obvious binary categories unless explicitly filtered by ext:
            if parsed.exts.is_empty()
                && matches!(
                    f.category,
                    Category::Images
                        | Category::Media
                        | Category::Binaries
                        | Category::Archives
                        | Category::Models
                        | Category::Cad3d
                )
            {
                continue;
            }
            if !parsed.exts.is_empty() {
                let ext = Path::new(&f.name_lower)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("");
                if !parsed.exts.iter().any(|x| x == ext) {
                    continue;
                }
            }
            if !parsed.categories.is_empty() && !parsed.categories.contains(&f.category) {
                continue;
            }
            let full = tree.node(f.folder_id).full_path.join(&f.name);
            let fkey = norm_path_key(&full);
            if parsed.git_dirty_only && !ext_ctx.dirty_paths.contains(&fkey) {
                continue;
            }
            if let Some(ref af) = parsed.agent_filter {
                let hit_ag = ext_ctx.agent_touched_paths.get(&fkey).map_or(false, |ags| {
                    af.is_empty() || ags.iter().any(|a| a.to_ascii_lowercase().contains(af))
                });
                if !hit_ag {
                    continue;
                }
            }
            candidates.push((
                f.folder_id,
                f.folder_rel.clone(),
                f.name.clone(),
                full,
                f.size,
                f.category,
            ));
        }

        let num_workers = thread::available_parallelism()
            .map(|n| n.get().clamp(1, 4))
            .unwrap_or(2)
            .min(candidates.len().max(1));
        let chunk_size = (candidates.len() + num_workers - 1) / num_workers.max(1);
        let max_content_hits = if effective_mode == SearchMode::All {
            (max_results / 2).max(80)
        } else {
            max_results
        };
        let terms_ref = &parsed.terms;
        let rx_ref = &compiled_terms;
        let ctx_lines = req.context_lines.min(5);
        let headings_only = parsed.heading_hint && !parsed.symbol_hint;

        let worker_results: Vec<(Vec<SearchHit>, usize)> = thread::scope(|s| {
            let mut handles = Vec::new();
            for chunk in candidates.chunks(chunk_size.max(1)) {
                handles.push(s.spawn(move || {
                    let mut local_hits = Vec::new();
                    let mut scanned = 0usize;
                    let per_worker_cap = (max_content_hits / num_workers.max(1)).max(32);

                    for (fid, frel, fname, fpath, fsize, fcat) in chunk {
                        if cancel.load(Ordering::Relaxed) || local_hits.len() >= per_worker_cap {
                            break;
                        }
                        let Ok(bytes) = fs::read(fpath) else {
                            continue;
                        };
                        scanned += 1;
                        let probe_len = bytes.len().min(512);
                        if bytes[..probe_len].contains(&0) {
                            continue; // binary file
                        }
                        let text = String::from_utf8_lossy(&bytes);
                        let lines: Vec<&str> = text.lines().collect();
                        let ext = Path::new(fname)
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        let mut per_file_hits = 0usize;

                        for (li, line) in lines.iter().enumerate() {
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            if want_symbols {
                                let Some(sym) = extract_symbol_or_heading(line, &ext, headings_only)
                                else {
                                    continue;
                                };
                                let mut ok = true;
                                let mut score = 400i32;
                                for (ti, term) in terms_ref.iter().enumerate() {
                                    if let Some(sc) = text_matches_term(
                                        &sym,
                                        term,
                                        req.use_regex,
                                        req.case_sensitive,
                                        req.fuzzy,
                                        rx_ref[ti].as_ref(),
                                    ) {
                                        score += sc;
                                    } else {
                                        ok = false;
                                        break;
                                    }
                                }
                                if ok {
                                    local_hits.push(SearchHit {
                                        kind: SearchHitKind::Symbol,
                                        folder_id: *fid,
                                        folder_rel: frel.clone(),
                                        file_name: fname.clone(),
                                        full_path: fpath.clone(),
                                        size: *fsize,
                                        mtime_ms: 0,
                                        category: *fcat,
                                        line_number: Some(li + 1),
                                        snippet: sym.chars().take(180).collect(),
                                        context_before: Vec::new(),
                                        context_after: Vec::new(),
                                        score,
                                        archive_inner: None,
                                        duplicate_paths: Vec::new(),
                                    });
                                    per_file_hits += 1;
                                }
                            } else {
                                let mut ok = true;
                                for (ti, term) in terms_ref.iter().enumerate() {
                                    if text_matches_term(
                                        line,
                                        term,
                                        req.use_regex,
                                        req.case_sensitive,
                                        false, // exact/regex substring for line content (not subsequence fuzzy!)
                                        rx_ref[ti].as_ref(),
                                    )
                                    .is_none()
                                    {
                                        ok = false;
                                        break;
                                    }
                                }
                                if ok {
                                    let before: Vec<String> = if ctx_lines > 0 {
                                        let lo = li.saturating_sub(ctx_lines);
                                        lines[lo..li]
                                            .iter()
                                            .map(|l| l.chars().take(160).collect())
                                            .collect()
                                    } else {
                                        Vec::new()
                                    };
                                    let after: Vec<String> = if ctx_lines > 0 {
                                        let hi = (li + 1 + ctx_lines).min(lines.len());
                                        lines[(li + 1)..hi]
                                            .iter()
                                            .map(|l| l.chars().take(160).collect())
                                            .collect()
                                    } else {
                                        Vec::new()
                                    };
                                    local_hits.push(SearchHit {
                                        kind: SearchHitKind::ContentLine,
                                        folder_id: *fid,
                                        folder_rel: frel.clone(),
                                        file_name: fname.clone(),
                                        full_path: fpath.clone(),
                                        size: *fsize,
                                        mtime_ms: 0,
                                        category: *fcat,
                                        line_number: Some(li + 1),
                                        snippet: line.trim().chars().take(180).collect(),
                                        context_before: before,
                                        context_after: after,
                                        score: 320,
                                        archive_inner: None,
                                        duplicate_paths: Vec::new(),
                                    });
                                    per_file_hits += 1;
                                }
                            }
                            if per_file_hits >= 12 || local_hits.len() >= per_worker_cap {
                                break;
                            }
                        }
                    }
                    (local_hits, scanned)
                }));
            }
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        });

        for (mut lh, sc) in worker_results {
            files_scanned += sc;
            hits.append(&mut lh);
        }
    }

    if cancel.load(Ordering::Relaxed) {
        res.cancelled = true;
    }

    // Sort by relevance score desc, then path/line asc
    hits.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.folder_rel.cmp(&b.folder_rel))
            .then_with(|| a.file_name.cmp(&b.file_name))
            .then_with(|| a.line_number.cmp(&b.line_number))
    });

    if hits.len() > max_results {
        res.truncated = true;
        hits.truncate(max_results);
    }

    let mut folder_hit_counts: HashMap<NodeId, usize> = HashMap::new();
    for h in &hits {
        *folder_hit_counts.entry(h.folder_id).or_insert(0) += 1;
    }

    res.hits = hits;
    res.folder_hit_counts = folder_hit_counts;
    res.files_scanned = files_scanned;
    res.duration_ms = t0.elapsed().as_millis() as u64;
    res
}

pub fn spawn_background_search(
    tree: Arc<ScannedTree>,
    req: SearchRequest,
    ext_ctx: SearchExternalContext,
) -> (Receiver<SearchResults>, Arc<AtomicBool>) {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_bg = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let results = run_search_sync(&tree, &req, &ext_ctx, &cancel_bg);
        let _ = tx.send(results);
    });
    (rx, cancel)
}

/* ============================================================================
   Compact JSON Serializers for AI Agent Bridge (POST /search, GET /map)
   ============================================================================ */

fn json_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            _ => out.push(c),
        }
    }
    out
}

pub fn results_to_json(res: &SearchResults, limit: usize) -> String {
    let take_n = limit.clamp(1, 500).min(res.hits.len());
    let mut out = String::with_capacity(256 + take_n * 180);
    out.push_str(&format!(
        "{{\"query\":\"{}\",\"mode\":\"{}\",\"duration_ms\":{},\"files_scanned\":{},\"total_hits\":{},\"truncated\":{},\"folder_hits\":{},\"results\":[",
        json_esc(&res.query),
        res.mode.id_str(),
        res.duration_ms,
        res.files_scanned,
        res.hits.len(),
        if res.truncated { "true" } else { "false" },
        res.folder_hit_counts.len(),
    ));
    for (i, h) in res.hits.iter().take(take_n).enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"kind\":\"{}\",\"path\":\"{}\",\"folder\":\"{}\",\"file\":\"{}\",\"size\":{},\"category\":\"{}\"",
            h.kind.badge(),
            json_esc(&h.full_path.to_string_lossy()),
            json_esc(&h.folder_rel),
            json_esc(&h.file_name),
            h.size,
            h.category.id_str(),
        ));
        if let Some(ln) = h.line_number {
            out.push_str(&format!(",\"line\":{ln}"));
        }
        if !h.snippet.is_empty() {
            out.push_str(&format!(",\"snippet\":\"{}\"", json_esc(&h.snippet)));
        }
        if !h.context_before.is_empty() {
            out.push_str(",\"before\":[");
            for (bi, bl) in h.context_before.iter().enumerate() {
                if bi > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&json_esc(bl));
                out.push('"');
            }
            out.push(']');
        }
        if !h.context_after.is_empty() {
            out.push_str(",\"after\":[");
            for (ai, al) in h.context_after.iter().enumerate() {
                if ai > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&json_esc(al));
                out.push('"');
            }
            out.push(']');
        }
        if !h.duplicate_paths.is_empty() {
            out.push_str(",\"copies\":[");
            for (di, dp) in h.duplicate_paths.iter().enumerate() {
                if di > 0 {
                    out.push(',');
                }
                out.push('"');
                out.push_str(&json_esc(&dp.to_string_lossy()));
                out.push('"');
            }
            out.push(']');
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}

pub fn workspace_map_to_json(
    tree: &ScannedTree,
    scope: Option<NodeId>,
    max_folders: usize,
    dirty_paths: &HashSet<String>,
) -> String {
    let scope_id = scope.unwrap_or(tree.root_id).min(tree.nodes.len().saturating_sub(1));
    let scope_node = tree.node(scope_id);
    let mut folders: Vec<&crate::scanner::FolderNode> = tree
        .nodes
        .iter()
        .filter(|n| is_subtree_member(tree, n.id, Some(scope_id)))
        .collect();
    folders.sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| b.total_bytes.cmp(&a.total_bytes)));

    let mut agent_docs: Vec<String> = Vec::new();
    for f in &tree.file_index {
        if !is_subtree_member(tree, f.folder_id, Some(scope_id)) {
            continue;
        }
        if matches!(
            f.name_lower.as_str(),
            "agents.md"
                | "claude.md"
                | "gemini.md"
                | "skill.md"
                | "vexpl_connect.md"
                | ".cursorrules"
                | "readme.md"
        ) {
            let rel = if f.folder_rel.is_empty() {
                f.name.clone()
            } else {
                format!("{}/{}", f.folder_rel, f.name)
            };
            agent_docs.push(rel);
        }
    }
    agent_docs.sort();
    agent_docs.truncate(24);

    let take_n = max_folders.clamp(1, 200).min(folders.len());
    let mut out = format!(
        "{{\"root\":\"{}\",\"scope\":\"{}\",\"total_folders\":{},\"total_files\":{},\"total_bytes\":{},\"dirty_files\":{},\"agent_docs\":[",
        json_esc(&tree.root_path.to_string_lossy()),
        json_esc(&scope_node.full_path.to_string_lossy()),
        folders.len(),
        scope_node.total_file_count,
        scope_node.total_bytes,
        dirty_paths.len(),
    );
    for (i, d) in agent_docs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&json_esc(d));
        out.push('"');
    }
    out.push_str("],\"folders\":[");
    for (i, n) in folders.iter().take(take_n).enumerate() {
        if i > 0 {
            out.push(',');
        }
        let cat = n.dominant_category.map(|c| c.id_str()).unwrap_or("other");
        out.push_str(&format!(
            "{{\"rel\":\"{}\",\"name\":\"{}\",\"depth\":{},\"files\":{},\"bytes\":{},\"top_type\":\"{}\"}}",
            json_esc(&n.rel_path),
            json_esc(&n.name),
            n.depth,
            n.total_file_count,
            n.total_bytes,
            cat,
        ));
    }
    out.push_str("]}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classifier::ClassificationStats;
    use crate::scanner::{FolderNode, IndexedFile};

    #[test]
    fn query_parser_extracts_operators_and_quotes() {
        let q = parse_query(
            r#""factory reset" ext:rs,toml type:code size:>10kb modified:7d -target !*.lock git:dirty agent:cld @main"#,
        );
        assert_eq!(q.terms, vec!["factory reset", "main"]);
        assert_eq!(q.exts, vec!["rs", "toml"]);
        assert_eq!(q.categories, vec![Category::Code]);
        assert_eq!(q.min_bytes, Some(10 * 1024));
        assert_eq!(q.modified_within_secs, Some(7 * 86_400));
        assert_eq!(q.excludes, vec!["target", "*.lock"]);
        assert!(q.git_dirty_only);
        assert_eq!(q.agent_filter.as_deref(), Some("cld"));
        assert!(q.symbol_hint);
    }

    #[test]
    fn fuzzy_and_mini_regex_matching() {
        assert!(fuzzy_score("crates/voxel-core/src/ui/mod.rs", "modrs", false).is_some());
        assert!(fuzzy_score("README.md", "xyz", false).is_none());

        let rx = MiniRegex::compile(r"^fn\s+search_\w+\(", false).unwrap();
        assert!(rx.is_match("fn search_files(tree: &Tree)"));
        assert!(!rx.is_match("let search_files = 1;"));

        let alt = MiniRegex::compile(r"TODO|FIXME", true).unwrap();
        assert!(alt.is_match("// FIXME: check bounds"));
        assert!(!alt.is_match("// fixme: lowercase"));
    }

    #[test]
    fn content_symbol_and_duplicate_search_end_to_end() {
        let tmp = std::env::temp_dir().join(format!("vexpl_search_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("src")).unwrap();
        let f1 = tmp.join("src").join("alpha.rs");
        let f2 = tmp.join("src").join("copy.rs");
        let f3 = tmp.join("README.md");
        fs::write(&f1, "pub fn launch_rocket() {\n    // TODO: check fuel\n}\n").unwrap();
        fs::write(&f2, "pub fn launch_rocket() {\n    // TODO: check fuel\n}\n").unwrap();
        fs::write(&f3, "# VEXPL Guide\n## Search Engine\nDetails here.\n").unwrap();

        let sz1 = fs::metadata(&f1).unwrap().len();
        let sz3 = fs::metadata(&f3).unwrap().len();

        let make_node = |id: usize, rel: &str, name: &str, path: PathBuf, depth: usize, parent: Option<usize>| FolderNode {
            id,
            rel_path: rel.to_string(),
            name: name.to_string(),
            name_lower: name.to_ascii_lowercase(),
            path_lower: rel.to_ascii_lowercase(),
            full_path: path,
            depth,
            parent,
            sibling_index: 0,
            children: if id == 0 { vec![1] } else { vec![] },
            mtime_ms: now_epoch_ms(),
            birthtime_ms: 0,
            latest_mtime_ms: now_epoch_ms(),
            direct_file_count: 1,
            direct_bytes: sz1,
            direct_categories: [0; 10],
            direct_category_bytes: [0; 10],
            total_file_count: 3,
            total_bytes: sz1 * 2 + sz3,
            total_dir_count: 1,
            max_sub_depth: 1,
            total_categories: [0; 10],
            total_category_bytes: [0; 10],
            dominant_category: Some(Category::Code),
            dominant_direct_category: Some(Category::Code),
            dominant_by_bytes: Some(Category::Code),
            largest_direct_file: None,
            largest_subtree_file: None,
            top_direct_files: vec![],
            skipped_dirs: 0,
            total_skipped_dirs: 0,
            is_symlink_dir: false,
            symlink_broken: false,
            symlink_kind: "",
            symlink_target: None,
            direct_symlink_count: 0,
            total_symlink_count: 0,
            broken_symlink_count: 0,
            mount_badge: None,
            is_archive: false,
            archive_format: "",
            archive_compressed_bytes: 0,
            archive_uncompressed_bytes: 0,
        };

        let tree = ScannedTree {
            root_path: tmp.clone(),
            root_id: 0,
            nodes: vec![
                make_node(0, "", "root", tmp.clone(), 0, None),
                make_node(1, "src", "src", tmp.join("src"), 1, Some(0)),
            ],
            by_rel_path: HashMap::from([("".into(), 0), ("src".into(), 1)]),
            file_index: vec![
                IndexedFile {
                    name: "alpha.rs".into(),
                    name_lower: "alpha.rs".into(),
                    folder_id: 1,
                    folder_rel: "src".into(),
                    size: sz1,
                    category: Category::Code,
                },
                IndexedFile {
                    name: "copy.rs".into(),
                    name_lower: "copy.rs".into(),
                    folder_id: 1,
                    folder_rel: "src".into(),
                    size: sz1,
                    category: Category::Code,
                },
                IndexedFile {
                    name: "README.md".into(),
                    name_lower: "readme.md".into(),
                    folder_id: 0,
                    folder_rel: "".into(),
                    size: sz3,
                    category: Category::Docs,
                },
            ],
            scan_duration_ms: 1,
            include_system: false,
            include_symlinks: false,
            generation: 1,
            classification_stats: ClassificationStats::default(),
        };

        let cancel = AtomicBool::new(false);
        let ctx = SearchExternalContext::default();

        // Content search
        let c_res = run_search_sync(
            &tree,
            &SearchRequest {
                query: "TODO: check fuel".into(),
                mode: SearchMode::Content,
                ..Default::default()
            },
            &ctx,
            &cancel,
        );
        assert_eq!(c_res.hits.len(), 2);
        assert_eq!(c_res.hits[0].line_number, Some(2));

        // Symbol search
        let s_res = run_search_sync(
            &tree,
            &SearchRequest {
                query: "@launch_rocket".into(),
                mode: SearchMode::All,
                ..Default::default()
            },
            &ctx,
            &cancel,
        );
        assert_eq!(s_res.hits.len(), 2);
        assert_eq!(s_res.hits[0].kind, SearchHitKind::Symbol);

        // Heading search
        let h_res = run_search_sync(
            &tree,
            &SearchRequest {
                query: "#Search Engine".into(),
                mode: SearchMode::All,
                ..Default::default()
            },
            &ctx,
            &cancel,
        );
        assert_eq!(h_res.hits.len(), 1);
        assert_eq!(h_res.hits[0].line_number, Some(2));

        // Duplicate search
        let d_res = run_search_sync(
            &tree,
            &SearchRequest {
                query: String::new(),
                mode: SearchMode::Duplicates,
                ..Default::default()
            },
            &ctx,
            &cancel,
        );
        assert_eq!(d_res.hits.len(), 1);
        assert_eq!(d_res.hits[0].duplicate_paths.len(), 2);

        // Compact JSON output
        let json = results_to_json(&c_res, 10);
        assert!(json.contains("\"total_hits\":2"));
        assert!(json.contains("TODO: check fuel"));

        let map_json = workspace_map_to_json(&tree, None, 20, &HashSet::new());
        assert!(map_json.contains("\"agent_docs\":[\"README.md\"]"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
