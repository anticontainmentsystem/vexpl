use super::*;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RichPreviewKind {
    Image,
    CsvTable,
    JsonTree,
}

pub fn rich_preview_kind_for_path(path: &Path) -> Option<RichPreviewKind> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())?;
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" => Some(RichPreviewKind::Image),
        "csv" | "tsv" => Some(RichPreviewKind::CsvTable),
        "json" => Some(RichPreviewKind::JsonTree),
        _ => None,
    }
}

/* ---------------- 1. IMAGE PREVIEW ---------------- */

pub struct CachedImagePreview {
    pub path: PathBuf,
    pub texture: egui::TextureHandle,
    pub width: u32,
    pub height: u32,
    pub file_bytes: u64,
}

pub fn render_image_preview(
    ui_area: &mut egui::Ui,
    ctx: &egui::Context,
    ui: &mut UiState,
    path: &Path,
) {
    let need_load = ui
        .image_preview_cache
        .as_ref()
        .map(|c| c.path != path)
        .unwrap_or(true);
    if need_load {
        ui.image_preview_error = None;
        match load_image_texture(ctx, path) {
            Ok(cached) => ui.image_preview_cache = Some(cached),
            Err(err) => {
                ui.image_preview_cache = None;
                ui.image_preview_error = Some(err);
            }
        }
    }

    if let Some(ref err) = ui.image_preview_error {
        ui_area.add_space(16.0);
        ui_area.label(
            egui::RichText::new(format!("Could not preview image: {err}"))
                .color(c32(248, 113, 113, 255)),
        );
        return;
    }

    let Some(ref cached) = ui.image_preview_cache else {
        return;
    };

    // Toolbar: Dimensions, File Size, Zoom Controls
    ui_area.horizontal(|bar| {
        bar.label(
            egui::RichText::new(format!(
                "{} × {} px · {}",
                cached.width,
                cached.height,
                format_bytes(cached.file_bytes)
            ))
            .monospace()
            .strong()
            .size(10.0)
            .color(c32(127, 227, 181, 255)),
        );
        bar.separator();
        for (lbl, z) in [("Fit", 0.0_f32), ("50%", 0.5), ("100%", 1.0), ("200%", 2.0)] {
            if bar
                .selectable_label((ui.image_preview_zoom - z).abs() < 0.01, lbl)
                .clicked()
            {
                ui.image_preview_zoom = z;
            }
        }
    });
    ui_area.add_space(6.0);

    let avail = ui_area.available_size();
    let img_w = cached.width.max(1) as f32;
    let img_h = cached.height.max(1) as f32;
    let disp_size = if ui.image_preview_zoom <= 0.01 {
        let max_w = (avail.x - 24.0).max(120.0);
        let max_h = (avail.y - 24.0).max(120.0);
        let scale = (max_w / img_w).min(max_h / img_h).min(1.0);
        egui::vec2(img_w * scale, img_h * scale)
    } else {
        egui::vec2(img_w * ui.image_preview_zoom, img_h * ui.image_preview_zoom)
    };

    egui::ScrollArea::both()
        .id_salt("ide_image_preview_scroll")
        .auto_shrink([false, false])
        .show(ui_area, |sc| {
            let (rect, _) = sc.allocate_exact_size(disp_size, egui::Sense::hover());
            let p = sc.painter();
            // Subtle dark checkerboard backdrop for alpha transparency inspection
            let tile = 12.0_f32;
            let cols = (rect.width() / tile).ceil() as i32;
            let rows = (rect.height() / tile).ceil() as i32;
            for r in 0..rows.min(180) {
                for c in 0..cols.min(180) {
                    let dark = (r + c) % 2 == 0;
                    let tr = egui::Rect::from_min_max(
                        egui::pos2(rect.left() + c as f32 * tile, rect.top() + r as f32 * tile),
                        egui::pos2(
                            (rect.left() + (c + 1) as f32 * tile).min(rect.right()),
                            (rect.top() + (r + 1) as f32 * tile).min(rect.bottom()),
                        ),
                    );
                    p.rect_filled(
                        tr,
                        egui::CornerRadius::ZERO,
                        if dark {
                            c32(16, 22, 34, 255)
                        } else {
                            c32(24, 33, 49, 255)
                        },
                    );
                }
            }
            p.image(
                cached.texture.id(),
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
            p.rect_stroke(
                rect,
                egui::CornerRadius::ZERO,
                egui::Stroke::new(1.0_f32, c32(125, 211, 252, 120)),
                egui::StrokeKind::Outside,
            );
        });
}

fn load_image_texture(ctx: &egui::Context, path: &Path) -> Result<CachedImagePreview, String> {
    let meta = fs::metadata(path).map_err(|e| format!("{e}"))?;
    if meta.len() > 25 * 1024 * 1024 {
        return Err("Image larger than 25 MB preview limit".to_string());
    }
    let dyn_img = image::open(path).map_err(|e| format!("decode failed: {e}"))?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    let tex = ctx.load_texture(
        format!("vexpl_img_preview_{}", path.display()),
        color_img,
        egui::TextureOptions::LINEAR,
    );
    Ok(CachedImagePreview {
        path: path.to_path_buf(),
        texture: tex,
        width: w,
        height: h,
        file_bytes: meta.len(),
    })
}

/* ---------------- 2. CSV / TSV TABLE PREVIEW ---------------- */

pub fn parse_delimited_table(text: &str, delim: char, max_rows: usize) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut cur_row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' && field.is_empty() {
            in_quotes = true;
        } else if c == delim {
            cur_row.push(std::mem::take(&mut field));
        } else if c == '\n' {
            cur_row.push(std::mem::take(&mut field));
            if !(cur_row.len() == 1 && cur_row[0].is_empty()) {
                rows.push(std::mem::take(&mut cur_row));
                if rows.len() >= max_rows {
                    break;
                }
            } else {
                cur_row.clear();
            }
        } else if c != '\r' {
            field.push(c);
        }
    }
    if (!field.is_empty() || !cur_row.is_empty()) && rows.len() < max_rows {
        cur_row.push(field);
        rows.push(cur_row);
    }
    rows
}

pub fn render_csv_table_preview(
    ui_area: &mut egui::Ui,
    ui: &mut UiState,
    path: &Path,
    content: &str,
) {
    let delim = if path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("tsv"))
        .unwrap_or(false)
    {
        '\t'
    } else {
        ','
    };
    let rows = parse_delimited_table(content, delim, 500);
    if rows.is_empty() {
        ui_area.label(
            egui::RichText::new("Empty table file.").color(c32(148, 163, 184, 255)),
        );
        return;
    }
    let col_count = rows.iter().map(|r| r.len()).max().unwrap_or(1);
    let data_rows = rows.len().saturating_sub(1);

    ui_area.horizontal(|bar| {
        bar.label(
            egui::RichText::new(format!("{data_rows} rows × {col_count} cols"))
                .monospace()
                .strong()
                .size(10.0)
                .color(c32(127, 227, 181, 255)),
        );
        bar.separator();
        bar.add(
            egui::TextEdit::singleline(&mut ui.preview_filter)
                .desired_width(200.0)
                .hint_text("Filter table rows…"),
        );
        if !ui.preview_filter.is_empty() && bar.small_button("×").clicked() {
            ui.preview_filter.clear();
        }
    });
    ui_area.add_space(5.0);

    let filter_low = ui.preview_filter.trim().to_ascii_lowercase();
    egui::ScrollArea::both()
        .id_salt("ide_csv_table_scroll")
        .auto_shrink([false, false])
        .show(ui_area, |sc| {
            egui::Grid::new("vexpl_csv_grid")
                .striped(true)
                .spacing([12.0, 4.0])
                .min_col_width(60.0)
                .show(sc, |g| {
                    // Header row
                    g.label(
                        egui::RichText::new("#")
                            .monospace()
                            .strong()
                            .size(9.5)
                            .color(c32(100, 116, 139, 255)),
                    );
                    for c in 0..col_count {
                        let hdr = rows[0].get(c).map(|s| s.as_str()).unwrap_or("");
                        g.label(
                            egui::RichText::new(truncate_str(hdr, 32))
                                .monospace()
                                .strong()
                                .size(10.2)
                                .color(c32(56, 189, 248, 255)),
                        );
                    }
                    g.end_row();

                    for (r_idx, row) in rows.iter().skip(1).enumerate() {
                        if !filter_low.is_empty()
                            && !row
                                .iter()
                                .any(|cell| cell.to_ascii_lowercase().contains(&filter_low))
                        {
                            continue;
                        }
                        g.label(
                            egui::RichText::new(format!("{}", r_idx + 1))
                                .monospace()
                                .size(9.2)
                                .color(c32(100, 116, 139, 255)),
                        );
                        for c in 0..col_count {
                            let val = row.get(c).map(|s| s.as_str()).unwrap_or("");
                            g.label(
                                egui::RichText::new(truncate_str(val, 48))
                                    .monospace()
                                    .size(9.8)
                                    .color(c32(226, 232, 240, 255)),
                            )
                            .on_hover_text(val);
                        }
                        g.end_row();
                    }
                });
        });
}

/* ---------------- 3. STRUCTURED JSON TREE INSPECTOR ---------------- */

#[derive(Debug, Clone, PartialEq)]
pub enum JsonVal {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<JsonVal>),
    Object(Vec<(String, JsonVal)>),
}

pub fn parse_json_value(src: &str) -> Result<JsonVal, String> {
    let mut p = JsonParser {
        bytes: src.as_bytes(),
        pos: 0,
    };
    let v = p.parse_val(0)?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(format!("Trailing characters at byte {}", p.pos));
    }
    Ok(v)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 64 {
            return Err("JSON nesting too deep".to_string());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_obj(depth + 1),
            Some(b'[') => self.parse_arr(depth + 1),
            Some(b'"') => self.parse_str().map(JsonVal::Str),
            Some(b't') if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                Ok(JsonVal::Bool(true))
            }
            Some(b'f') if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                Ok(JsonVal::Bool(false))
            }
            Some(b'n') if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(JsonVal::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.parse_num(),
            _ => Err(format!("Unexpected token at byte {}", self.pos)),
        }
    }

    fn parse_str(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(format!("Expected '\"' at byte {}", self.pos));
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err("Unterminated escape".to_string());
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' if self.pos + 4 <= self.bytes.len() => {
                        let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .unwrap_or("003F");
                        self.pos += 4;
                        if let Ok(code) = u32::from_str_radix(hex, 16) {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                    }
                    other => out.push(other as char),
                }
            } else if b < 0x80 {
                out.push(b as char);
            } else {
                // Multi-byte UTF-8 sequence
                let start = self.pos - 1;
                while self.pos < self.bytes.len() && (self.bytes[self.pos] & 0xC0) == 0x80 {
                    self.pos += 1;
                }
                if let Ok(s) = std::str::from_utf8(&self.bytes[start..self.pos]) {
                    out.push_str(s);
                }
            }
        }
        Err("Unterminated string".to_string())
    }

    fn parse_num(&mut self) -> Result<JsonVal, String> {
        let start = self.pos;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9' => self.pos += 1,
                _ => break,
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap_or("0");
        Ok(JsonVal::Number(s.to_string()))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1; // '{'
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(pairs));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("Expected ':' at byte {}", self.pos));
            }
            self.pos += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(pairs));
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

fn json_matches_filter(key: Option<&str>, val: &JsonVal, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if let Some(k) = key {
        if k.to_ascii_lowercase().contains(needle) {
            return true;
        }
    }
    match val {
        JsonVal::Str(s) => s.to_ascii_lowercase().contains(needle),
        JsonVal::Number(n) => n.to_ascii_lowercase().contains(needle),
        JsonVal::Bool(b) => b.to_string().contains(needle),
        JsonVal::Null => "null".contains(needle),
        JsonVal::Array(arr) => arr.iter().any(|v| json_matches_filter(None, v, needle)),
        JsonVal::Object(pairs) => pairs
            .iter()
            .any(|(k, v)| json_matches_filter(Some(k), v, needle)),
    }
}

pub fn render_json_tree_preview(ui_area: &mut egui::Ui, ui: &mut UiState, content: &str) {
    ui_area.horizontal(|bar| {
        bar.label(
            egui::RichText::new("JSON TREE")
                .monospace()
                .strong()
                .size(10.0)
                .color(c32(192, 132, 252, 255)),
        );
        bar.separator();
        bar.add(
            egui::TextEdit::singleline(&mut ui.preview_filter)
                .desired_width(220.0)
                .hint_text("Filter keys or values…"),
        );
        if !ui.preview_filter.is_empty() && bar.small_button("×").clicked() {
            ui.preview_filter.clear();
        }
    });
    ui_area.add_space(5.0);

    match parse_json_value(content) {
        Err(err) => {
            ui_area.label(
                egui::RichText::new(format!("Invalid JSON: {err}"))
                    .monospace()
                    .color(c32(248, 113, 113, 255)),
            );
        }
        Ok(root) => {
            let filter_low = ui.preview_filter.trim().to_ascii_lowercase();
            egui::ScrollArea::both()
                .id_salt("ide_json_tree_scroll")
                .auto_shrink([false, false])
                .show(ui_area, |sc| {
                    render_json_node(sc, "root", &root, "root", &filter_low, true);
                });
        }
    }
}

fn render_json_node(
    ui: &mut egui::Ui,
    label: &str,
    val: &JsonVal,
    id_path: &str,
    filter: &str,
    default_open: bool,
) {
    if !json_matches_filter(Some(label), val, filter) {
        return;
    }
    match val {
        JsonVal::Object(pairs) => {
            let hdr = egui::RichText::new(format!("{label} {{{} keys}}", pairs.len()))
                .monospace()
                .strong()
                .size(10.2)
                .color(c32(125, 211, 252, 255));
            egui::CollapsingHeader::new(hdr)
                .id_salt(id_path)
                .default_open(default_open || !filter.is_empty())
                .show(ui, |body| {
                    for (i, (k, v)) in pairs.iter().enumerate() {
                        render_json_node(body, k, v, &format!("{id_path}.{i}.{k}"), filter, false);
                    }
                });
        }
        JsonVal::Array(items) => {
            let hdr = egui::RichText::new(format!("{label} [{} items]", items.len()))
                .monospace()
                .strong()
                .size(10.2)
                .color(c32(192, 132, 252, 255));
            egui::CollapsingHeader::new(hdr)
                .id_salt(id_path)
                .default_open(default_open || !filter.is_empty())
                .show(ui, |body| {
                    for (i, v) in items.iter().take(250).enumerate() {
                        render_json_node(
                            body,
                            &format!("[{i}]"),
                            v,
                            &format!("{id_path}[{i}]"),
                            filter,
                            false,
                        );
                    }
                    if items.len() > 250 {
                        body.label(
                            egui::RichText::new(format!("… {} more items", items.len() - 250))
                                .monospace()
                                .size(9.5)
                                .color(c32(148, 163, 184, 255)),
                        );
                    }
                });
        }
        _ => {
            ui.horizontal(|row| {
                row.label(
                    egui::RichText::new(format!("{label}:"))
                        .monospace()
                        .size(10.0)
                        .color(c32(148, 163, 184, 255)),
                );
                let (txt, col) = match val {
                    JsonVal::Str(s) => (
                        format!("\"{}\"", truncate_str(s, 90)),
                        c32(127, 227, 181, 255),
                    ),
                    JsonVal::Number(n) => (n.clone(), c32(251, 191, 36, 255)),
                    JsonVal::Bool(b) => (b.to_string(), c32(192, 132, 252, 255)),
                    JsonVal::Null => ("null".to_string(), c32(148, 163, 184, 210)),
                    _ => unreachable!(),
                };
                row.label(egui::RichText::new(txt).monospace().size(10.0).color(col));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_and_json_preview_parsers() {
        let csv = "name,role,notes\n\"Ada, L.\",eng,\"likes \"\"Rust\"\"\"\nBob,ops,fast\n";
        let rows = parse_delimited_table(csv, ',', 100);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1][0], "Ada, L.");
        assert_eq!(rows[1][2], "likes \"Rust\"");

        let json = r#"{"app":"VEXPL","version":7,"ok":true,"tags":["3d","git"]}"#;
        let parsed = parse_json_value(json).expect("valid json");
        assert!(json_matches_filter(None, &parsed, "vexpl"));
        assert!(json_matches_filter(None, &parsed, "git"));
        assert!(!json_matches_filter(None, &parsed, "nonexistent"));
    }
}
