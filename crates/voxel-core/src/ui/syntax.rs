use super::c32;
use bevy_egui::egui;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CodeLang {
    Rust,
    Python,
    JsTs,
    Json,
    Config,
    Markdown,
    Shell,
    Plain,
}

impl CodeLang {
    pub fn from_path(path: Option<&Path>) -> Self {
        let Some(p) = path else {
            return CodeLang::Plain;
        };
        let fname = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if fname == ".env" || fname.starts_with(".env.") || fname == "dockerfile" {
            return CodeLang::Config;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" => CodeLang::Rust,
            "py" | "pyi" => CodeLang::Python,
            "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => CodeLang::JsTs,
            "json" | "jsonc" => CodeLang::Json,
            "toml" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "env" => CodeLang::Config,
            "md" | "mdx" | "markdown" => CodeLang::Markdown,
            "sh" | "bash" | "zsh" | "ps1" | "psm1" | "bat" | "cmd" => CodeLang::Shell,
            _ => CodeLang::Plain,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            CodeLang::Rust => "RUST",
            CodeLang::Python => "PYTHON",
            CodeLang::JsTs => "JS/TS",
            CodeLang::Json => "JSON",
            CodeLang::Config => "CONF",
            CodeLang::Markdown => "MD",
            CodeLang::Shell => "SHELL",
            CodeLang::Plain => "TEXT",
        }
    }
}

fn is_keyword(lang: CodeLang, w: &str) -> bool {
    match lang {
        CodeLang::Rust => matches!(
            w,
            "as" | "async" | "await" | "break" | "const" | "continue" | "crate" | "dyn"
                | "else" | "enum" | "extern" | "false" | "fn" | "for" | "if" | "impl"
                | "in" | "let" | "loop" | "match" | "mod" | "move" | "mut" | "pub"
                | "ref" | "return" | "self" | "Self" | "static" | "struct" | "super"
                | "trait" | "true" | "type" | "unsafe" | "use" | "where" | "while"
        ),
        CodeLang::Python => matches!(
            w,
            "False" | "None" | "True" | "and" | "as" | "assert" | "async" | "await"
                | "break" | "class" | "continue" | "def" | "del" | "elif" | "else"
                | "except" | "finally" | "for" | "from" | "global" | "if" | "import"
                | "in" | "is" | "lambda" | "nonlocal" | "not" | "or" | "pass"
                | "raise" | "return" | "try" | "while" | "with" | "yield"
        ),
        CodeLang::JsTs => matches!(
            w,
            "async" | "await" | "break" | "case" | "catch" | "class" | "const" | "continue"
                | "default" | "delete" | "do" | "else" | "enum" | "export" | "extends"
                | "false" | "finally" | "for" | "from" | "function" | "if" | "implements"
                | "import" | "in" | "instanceof" | "interface" | "let" | "new" | "null"
                | "of" | "private" | "protected" | "public" | "readonly" | "return"
                | "static" | "super" | "switch" | "this" | "throw" | "true" | "try"
                | "type" | "typeof" | "undefined" | "var" | "void" | "while" | "yield"
        ),
        CodeLang::Shell => matches!(
            w,
            "if" | "then" | "else" | "elif" | "fi" | "for" | "in" | "do" | "done"
                | "while" | "case" | "esac" | "function" | "return" | "export" | "local"
                | "param" | "foreach" | "try" | "catch" | "finally" | "exit" | "true" | "false"
        ),
        CodeLang::Json | CodeLang::Config => matches!(w, "true" | "false" | "null"),
        _ => false,
    }
}

fn is_type_or_builtin(lang: CodeLang, w: &str) -> bool {
    match lang {
        CodeLang::Rust => {
            matches!(
                w,
                "bool" | "char" | "str" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize"
                    | "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "f32" | "f64"
                    | "Option" | "Result" | "Some" | "None" | "Ok" | "Err" | "String"
                    | "Vec" | "Path" | "PathBuf" | "HashMap" | "Arc" | "Mutex" | "Box"
            ) || w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        }
        CodeLang::Python => matches!(
            w,
            "int" | "float" | "str" | "bool" | "list" | "dict" | "set" | "tuple"
                | "print" | "len" | "range" | "open" | "Path" | "Exception" | "self"
        ),
        CodeLang::JsTs => {
            matches!(
                w,
                "string" | "number" | "boolean" | "any" | "unknown" | "never" | "Promise"
                    | "Array" | "Record" | "Map" | "Set" | "Error" | "console" | "JSON"
            ) || w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        }
        _ => false,
    }
}

/// Builds a syntax-highlighted `egui::text::LayoutJob` matching VEXPL's dark studio palette,
/// optionally highlighting case-insensitive matches of `search_term` and full-line backgrounds
/// for live changed lines (`'+'` added in emerald, `'~'` modified in amber).
pub(super) fn highlight_code_job_with_search_and_diff(
    text: &str,
    lang: CodeLang,
    font_size: f32,
    wrap_width: f32,
    search_term: &str,
    diff_markers: Option<&std::collections::HashMap<usize, char>>,
) -> egui::text::LayoutJob {
    let mut job = highlight_code_job(text, lang, font_size, wrap_width);

    // 1. Apply full-line background highlighter washes for changed lines (+ emerald / ~ amber)
    if let Some(markers) = diff_markers {
        if !markers.is_empty() && job.text.len() <= 240_000 {
            let add_bg = c32(16, 118, 82, 108);
            let mod_bg = c32(168, 106, 18, 118);
            let mut line_ranges: Vec<(usize, usize, egui::Color32)> = Vec::new();
            let mut line_no = 1usize;
            let mut line_start = 0usize;
            for (idx, b) in job.text.bytes().enumerate() {
                if b == b'\n' {
                    if let Some(&mark) = markers.get(&line_no) {
                        let bg = if mark == '+' { add_bg } else { mod_bg };
                        line_ranges.push((line_start, idx + 1, bg));
                    }
                    line_no += 1;
                    line_start = idx + 1;
                }
            }
            if line_start < job.text.len() {
                if let Some(&mark) = markers.get(&line_no) {
                    let bg = if mark == '+' { add_bg } else { mod_bg };
                    line_ranges.push((line_start, job.text.len(), bg));
                }
            }
            if !line_ranges.is_empty() {
                let mut diff_sections = Vec::with_capacity(job.sections.len() + line_ranges.len());
                let mut lr_idx = 0usize;
                for sec in job.sections.drain(..) {
                    let mut cur = sec.byte_range.start;
                    let sec_end = sec.byte_range.end;
                    while lr_idx < line_ranges.len() && line_ranges[lr_idx].1 <= cur {
                        lr_idx += 1;
                    }
                    let mut scan = lr_idx;
                    while scan < line_ranges.len() {
                        let (ls, le, bg) = line_ranges[scan];
                        if ls >= sec_end {
                            break;
                        }
                        let ov_s = ls.max(cur);
                        let ov_e = le.min(sec_end);
                        if ov_s > cur {
                            let mut pre = sec.clone();
                            pre.byte_range = cur..ov_s;
                            diff_sections.push(pre);
                        }
                        if ov_e > ov_s {
                            let mut mid = sec.clone();
                            mid.byte_range = ov_s..ov_e;
                            mid.format.background = bg;
                            diff_sections.push(mid);
                            cur = ov_e;
                        }
                        if le <= sec_end {
                            scan += 1;
                        } else {
                            break;
                        }
                    }
                    if cur < sec_end {
                        let mut tail = sec;
                        tail.byte_range = cur..sec_end;
                        diff_sections.push(tail);
                    }
                }
                job.sections = diff_sections;
            }
        }
    }

    let needle = search_term.trim();
    if needle.len() < 2 || text.len() > 180_000 {
        return job;
    }
    let needle_low = needle.to_ascii_lowercase();
    let text_low = job.text.to_ascii_lowercase();
    if text_low.len() != job.text.len() {
        return job; // safety guard if Unicode case folding changed byte length
    }
    let mut match_ranges: Vec<(usize, usize)> = Vec::new();
    let mut pos = 0usize;
    while let Some(off) = text_low[pos..].find(&needle_low) {
        let start = pos + off;
        let end = start + needle_low.len();
        match_ranges.push((start, end));
        pos = end;
        if match_ranges.len() >= 400 {
            break;
        }
    }
    if match_ranges.is_empty() {
        return job;
    }
    let hl_bg = c32(34, 211, 238, 72);
    let hl_fg = c32(248, 250, 252, 255);
    let mut new_sections = Vec::with_capacity(job.sections.len() + match_ranges.len() * 2);
    for sec in job.sections.drain(..) {
        let mut cur = sec.byte_range.start;
        let sec_end = sec.byte_range.end;
        for &(ms, me) in &match_ranges {
            if me <= cur {
                continue;
            }
            if ms >= sec_end {
                break;
            }
            let ov_s = ms.max(cur);
            let ov_e = me.min(sec_end);
            if ov_s > cur {
                let mut pre = sec.clone();
                pre.byte_range = cur..ov_s;
                new_sections.push(pre);
            }
            let mut mid = sec.clone();
            mid.byte_range = ov_s..ov_e;
            mid.format.background = hl_bg;
            mid.format.color = hl_fg;
            new_sections.push(mid);
            cur = ov_e;
        }
        if cur < sec_end {
            let mut tail = sec;
            tail.byte_range = cur..sec_end;
            new_sections.push(tail);
        }
    }
    job.sections = new_sections;
    job
}

/// Builds a syntax-highlighted `egui::text::LayoutJob` matching VEXPL's dark studio palette.
pub(super) fn highlight_code_job(
    text: &str,
    lang: CodeLang,
    font_size: f32,
    wrap_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    let fid = egui::FontId::monospace(font_size);
    let col_plain = c32(226, 232, 240, 255);
    let col_kw = c32(192, 132, 252, 255);      // Violet
    let col_type = c32(125, 211, 252, 255);    // Sky Cyan
    let col_str = c32(127, 227, 181, 255);     // Luminous Mint
    let col_num = c32(251, 191, 36, 255);      // Warm Amber
    let col_comment = c32(100, 116, 139, 255); // Muted Slate
    let col_attr = c32(251, 113, 133, 255);    // Rose

    let fmt = |color: egui::Color32| egui::TextFormat::simple(fid.clone(), color);

    // Cap full token highlighting on huge files (> 180 KB) for 60 FPS responsiveness
    if lang == CodeLang::Plain || text.len() > 180_000 {
        job.append(text, 0.0, fmt(col_plain));
        return job;
    }

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    while i < len {
        // Line-based quick rules for Markdown & Config
        if lang == CodeLang::Markdown {
            let line_end = text[i..].find('\n').map(|o| i + o + 1).unwrap_or(len);
            let line = &text[i..line_end];
            let trimmed = line.trim_start();
            let col = if trimmed.starts_with('#') {
                col_type
            } else if trimmed.starts_with("```") {
                col_attr
            } else if trimmed.starts_with('>') {
                col_comment
            } else if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
                col_str
            } else {
                col_plain
            };
            job.append(line, 0.0, fmt(col));
            i = line_end;
            continue;
        }

        if lang == CodeLang::Config {
            let line_end = text[i..].find('\n').map(|o| i + o + 1).unwrap_or(len);
            let line = &text[i..line_end];
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') || trimmed.starts_with(';') {
                job.append(line, 0.0, fmt(col_comment));
            } else if trimmed.starts_with('[') {
                job.append(line, 0.0, fmt(col_kw));
            } else if let Some(eq_idx) = line.find('=').or_else(|| line.find(':')) {
                job.append(&line[..eq_idx], 0.0, fmt(col_type));
                job.append(&line[eq_idx..eq_idx + 1], 0.0, fmt(col_attr));
                job.append(&line[eq_idx + 1..], 0.0, fmt(col_str));
            } else {
                job.append(line, 0.0, fmt(col_plain));
            }
            i = line_end;
            continue;
        }

        let b = bytes[i];

        // Line comments: `//` (Rust, JsTs, Json) or `#` (Python, Shell)
        if ((lang == CodeLang::Rust || lang == CodeLang::JsTs || lang == CodeLang::Json)
            && b == b'/'
            && i + 1 < len
            && bytes[i + 1] == b'/')
            || ((lang == CodeLang::Python || lang == CodeLang::Shell) && b == b'#')
        {
            let end = text[i..].find('\n').map(|o| i + o).unwrap_or(len);
            job.append(&text[i..end], 0.0, fmt(col_comment));
            i = end;
            continue;
        }

        // Block comments `/* ... */`
        if (lang == CodeLang::Rust || lang == CodeLang::JsTs)
            && b == b'/'
            && i + 1 < len
            && bytes[i + 1] == b'*'
        {
            let end = text[i + 2..]
                .find("*/")
                .map(|o| i + 2 + o + 2)
                .unwrap_or(len);
            job.append(&text[i..end], 0.0, fmt(col_comment));
            i = end;
            continue;
        }

        // Rust attributes `#[...]` / `#![...]`
        if lang == CodeLang::Rust && b == b'#' && i + 1 < len && (bytes[i + 1] == b'[' || bytes[i + 1] == b'!') {
            let end = text[i..].find(']').map(|o| i + o + 1).unwrap_or(len);
            job.append(&text[i..end], 0.0, fmt(col_attr));
            i = end;
            continue;
        }

        // Strings `"..."` or `'...'` (for non-Rust single quotes, or Rust char literals)
        if b == b'"' || (b == b'\'' && lang != CodeLang::Rust) || (b == b'`' && lang == CodeLang::JsTs) {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                if bytes[i] == b'\n' && quote != b'`' {
                    break;
                }
                i += 1;
            }
            // JSON keys (`"key":`) get Sky Cyan; string values get Luminous Mint
            let is_json_key = lang == CodeLang::Json
                && text[i..].trim_start().starts_with(':');
            job.append(
                &text[start..i],
                0.0,
                fmt(if is_json_key { col_type } else { col_str }),
            );
            continue;
        }

        // Shell/PowerShell `$VAR`
        if lang == CodeLang::Shell && b == b'$' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            job.append(&text[start..i], 0.0, fmt(col_type));
            continue;
        }

        // Numbers
        if b.is_ascii_digit() {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            job.append(&text[start..i], 0.0, fmt(col_num));
            continue;
        }

        // Identifiers / Keywords / Types / Rust macros
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            if lang == CodeLang::Rust && i < len && bytes[i] == b'!' {
                i += 1;
                job.append(&text[start..i], 0.0, fmt(col_attr));
            } else if is_keyword(lang, word) {
                job.append(word, 0.0, fmt(col_kw));
            } else if is_type_or_builtin(lang, word) {
                job.append(word, 0.0, fmt(col_type));
            } else {
                job.append(word, 0.0, fmt(col_plain));
            }
            continue;
        }

        // Advance by full UTF-8 character for punctuation/whitespace
        let ch_len = text[i..].chars().next().map_or(1, |c| c.len_utf8());
        job.append(&text[i..i + ch_len], 0.0, fmt(col_plain));
        i += ch_len;
    }

    job
}
