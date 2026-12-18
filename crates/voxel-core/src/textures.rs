use crate::platform::PlatformAdapter;
use crate::scanner::{
    empty_accent_rgb, format_bytes, format_date, format_number, truncate_str, FolderNode, NodeId,
    ScannedTree, ALL_CATEGORIES,
};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use fontdue::{Font, FontSettings};
use std::collections::{HashMap, VecDeque};
use std::fs;
use tiny_skia::{
    Color as SkColor, FillRule, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, Pixmap,
    Point, RadialGradient, Rect, SpreadMode, Stroke, Transform as SkTransform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceKind {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    generation: u64,
    node_id: NodeId,
    face: FaceKind,
    active: bool,
    direct_only: bool,
    overlay_tag: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FaceOverlayStyle {
    Standard,
    Git {
        staged: usize,
        total: usize,
        sample_files: Vec<String>,
    },
    Size {
        fill_frac: f32,
        pct_of_root: f32,
    },
    Heat {
        temp: f32,
        ops: u32,
        age_label: String,
        flir_rgb: [u8; 3],
    },
}

pub struct FontPack {
    #[allow(dead_code)]
    pub sans: Font,
    pub sans_bold: Font,
    pub mono: Font,
    pub mono_bold: Font,
}

impl FontPack {
    pub fn load_from_candidates(
        sans_cands: &[&str],
        sans_bold_cands: &[&str],
        mono_cands: &[&str],
        mono_bold_cands: &[&str],
    ) -> Self {
        let load = |candidates: &[&str]| -> Option<Font> {
            for p in candidates {
                // Support %WINDIR% expansion for Windows installs not on C:\Windows
                let resolved = if let Some(rest) = p.strip_prefix(r"C:\Windows\") {
                    if let Ok(windir) = std::env::var("WINDIR") {
                        format!("{windir}\\{rest}")
                    } else {
                        (*p).to_string()
                    }
                } else {
                    (*p).to_string()
                };
                if let Ok(bytes) = fs::read(&resolved) {
                    if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                        return Some(font);
                    }
                }
            }
            None
        };

        // On Linux (Fedora/Arch/NixOS/Alpine/Zorin/etc.), ask fontconfig if hardcoded paths missed
        #[cfg(not(windows))]
        let fc_load = |pattern: &str| -> Option<Font> {
            let out = std::process::Command::new("fc-match")
                .args(["-f", "%{file}", pattern])
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if path.is_empty() {
                return None;
            }
            let bytes = fs::read(&path).ok()?;
            Font::from_bytes(bytes, FontSettings::default()).ok()
        };
        #[cfg(windows)]
        let fc_load = |_pattern: &str| -> Option<Font> { None };

        // Guaranteed zero-panic last-resort fallback using egui's already-embedded open-source fonts!
        let embedded_fallback = |want_mono: bool| -> Font {
            let defs = bevy_egui::egui::FontDefinitions::default();
            let preferred = if want_mono {
                "Hack"
            } else {
                "Ubuntu-Light"
            };
            let bytes = defs
                .font_data
                .get(preferred)
                .or_else(|| defs.font_data.values().next())
                .map(|d| d.font.as_ref())
                .expect("egui default embedded fonts unavailable");
            Font::from_bytes(bytes, FontSettings::default())
                .expect("embedded fallback font failed to parse")
        };

        let sans = load(sans_cands)
            .or_else(|| fc_load("sans-serif"))
            .or_else(|| load(mono_cands))
            .unwrap_or_else(|| embedded_fallback(false));

        let sans_bold = load(sans_bold_cands)
            .or_else(|| fc_load("sans-serif:bold"))
            .unwrap_or_else(|| sans.clone());
        let mono = load(mono_cands)
            .or_else(|| fc_load("monospace"))
            .unwrap_or_else(|| embedded_fallback(true));
        let mono_bold = load(mono_bold_cands)
            .or_else(|| fc_load("monospace:bold"))
            .unwrap_or_else(|| mono.clone());

        Self {
            sans,
            sans_bold,
            mono,
            mono_bold,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiveFileHighlight {
    pub file_name: String,
    pub rgb: [u8; 3],
    pub badge: String,
    pub face: FaceKind,
}

#[derive(Resource)]
pub struct VoxelTextureCache {
    fonts: FontPack,
    map: HashMap<CacheKey, Handle<Image>>,
    order: VecDeque<CacheKey>,
    max_entries: usize,
    pub active_file_highlights: HashMap<NodeId, LiveFileHighlight>,
    overlay_tag: u8,
    overlay_styles: HashMap<NodeId, FaceOverlayStyle>,
    dark_grid_image: Option<Handle<Image>>,
    dark_grid_material: Option<Handle<StandardMaterial>>,
}

impl VoxelTextureCache {
    pub fn from_platform(platform: &dyn PlatformAdapter) -> Self {
        let (s, sb, m, mb) = platform.font_candidates();
        Self {
            fonts: FontPack::load_from_candidates(s, sb, m, mb),
            map: HashMap::new(),
            order: VecDeque::new(),
            max_entries: 420,
            active_file_highlights: HashMap::new(),
            overlay_tag: 0,
            overlay_styles: HashMap::new(),
            dark_grid_image: None,
            dark_grid_material: None,
        }
    }

    pub fn current_overlay_tag(&self) -> u8 {
        self.overlay_tag
    }

    /// Permanent, pre-cached unlit dark architectural grid material for the bare voxel core.
    /// Never evicted — guarantees that even if a freshly rasterized face texture needs a frame
    /// to upload on GPU, the underlying voxel body shows VEXPL's dark blueprint grid instead of blank grey.
    pub fn get_dark_grid_material(
        &mut self,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        if let Some(ref mat) = self.dark_grid_material {
            return mat.clone();
        }
        let img = if let Some(ref h) = self.dark_grid_image {
            h.clone()
        } else {
            let size = 256u32;
            let mut pix = Pixmap::new(size, size).expect("dark grid fallback pixmap");
            draw_panel_frame(&mut pix, [56, 189, 248], false, Some([51, 65, 85]));
            let h = images.add(pixmap_to_bevy_image(&pix));
            self.dark_grid_image = Some(h.clone());
            h
        };
        let mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(img),
            unlit: true,
            ..default()
        });
        self.dark_grid_material = Some(mat.clone());
        mat
    }

    pub fn set_overlay_styles(
        &mut self,
        overlay_tag: u8,
        styles: HashMap<NodeId, FaceOverlayStyle>,
        _images: &mut Assets<Image>,
    ) {
        if self.overlay_tag == overlay_tag && self.overlay_styles == styles {
            return;
        }
        self.overlay_tag = overlay_tag;
        self.overlay_styles = styles;
        // Drop stale cache handles without manual `images.remove` so Bevy's strong refcounting
        // keeps GPU textures alive for any still-rendering entities until replaced (zero grey blink!).
        self.map.retain(|k, _| k.face != FaceKind::Front);
        self.order.retain(|k| k.face != FaceKind::Front);
    }
    pub fn clear(&mut self, _images: &mut Assets<Image>) {
        self.map.clear();
        self.order.clear();
    }

    pub fn set_file_highlight(
        &mut self,
        node_id: NodeId,
        highlight: LiveFileHighlight,
        _images: &mut Assets<Image>,
    ) {
        self.active_file_highlights.insert(node_id, highlight);
        self.map.retain(|k, _| k.node_id != node_id);
        self.order.retain(|k| k.node_id != node_id);
    }

    pub fn get_face_texture(
        &mut self,
        tree: &ScannedTree,
        node_id: NodeId,
        face: FaceKind,
        active: bool,
        direct_only: bool,
        images: &mut Assets<Image>,
    ) -> Handle<Image> {
        let key = CacheKey {
            generation: tree.generation,
            node_id,
            face,
            active,
            direct_only,
            overlay_tag: if face == FaceKind::Front {
                self.overlay_tag
            } else {
                0
            },
        };
        if let Some(h) = self.map.get(&key) {
            return h.clone();
        }

        // High-DPI for crisp readability on the fixed straight-ahead camera
        let size: u32 = if active {
            768
        } else if matches!(face, FaceKind::Front | FaceKind::Back) {
            512
        } else {
            320
        };

        let mut pix = Pixmap::new(size, size).expect("pixmap allocation");
        let node = tree.node(node_id);
        let accent = node.accent_rgb(direct_only);

        let hl = self.active_file_highlights.get(&node_id).cloned();

        match face {
            FaceKind::Front => {
                let style = self
                    .overlay_styles
                    .get(&node_id)
                    .cloned()
                    .unwrap_or(FaceOverlayStyle::Standard);
                match style {
                    FaceOverlayStyle::Standard => {
                        draw_front_face(&mut pix, &self.fonts, node, accent, active, direct_only);
                    }
                    FaceOverlayStyle::Size {
                        fill_frac,
                        pct_of_root,
                    } => {
                        draw_front_face_size(
                            &mut pix,
                            &self.fonts,
                            tree,
                            node,
                            fill_frac,
                            pct_of_root,
                            active,
                        );
                    }
                    FaceOverlayStyle::Git {
                        staged,
                        total,
                        sample_files,
                    } => {
                        draw_front_face_git(
                            &mut pix,
                            &self.fonts,
                            node,
                            staged,
                            total,
                            &sample_files,
                            active,
                        );
                    }
                    FaceOverlayStyle::Heat {
                        temp,
                        ops,
                        age_label,
                        flir_rgb,
                    } => {
                        draw_front_face_heat(
                            &mut pix,
                            &self.fonts,
                            node,
                            temp,
                            ops,
                            &age_label,
                            flir_rgb,
                            active,
                        );
                    }
                }
            }
            FaceKind::Back => {
                draw_back_face(&mut pix, &self.fonts, tree, node, accent, active, hl.as_ref());
            }
            FaceKind::Left => {
                draw_side_face(&mut pix, &self.fonts, tree, node, true, accent, active, hl.as_ref());
            }
            FaceKind::Right => {
                draw_side_face(&mut pix, &self.fonts, tree, node, false, accent, active, hl.as_ref());
            }
            FaceKind::Top => {
                draw_top_face(&mut pix, &self.fonts, tree, node, accent, active);
            }
            FaceKind::Bottom => {
                draw_bottom_face(&mut pix, &self.fonts, tree, node, accent, active);
            }
        }

        let image = pixmap_to_bevy_image(&pix);
        let handle = images.add(image);

        self.map.insert(key.clone(), handle.clone());
        self.order.push_back(key);
        while self.order.len() > self.max_entries {
            if let Some(old_key) = self.order.pop_front() {
                self.map.remove(&old_key);
            }
        }
        handle
    }

    /// Renders a crisp 90° nameplate for the violet Above-Root Parent stub beneath Root.
    pub fn render_above_root_stub_face(
        &self,
        parent_label: &str,
        parent_path: &str,
        images: &mut Assets<Image>,
    ) -> Handle<Image> {
        let w_u = 512u32;
        let h_u = 256u32;
        let w = w_u as f32;
        let h = h_u as f32;
        let mut pix = Pixmap::new(w_u, h_u).expect("stub pixmap");
        let violet = [192u8, 132, 252];

        fill_rrect(&mut pix, 0.0, 0.0, w, h, 0.0, rgba(16, 13, 32, 255));
        stroke_rrect(&mut pix, 6.0, 6.0, w - 12.0, h - 12.0, 0.0, 4.0, rgb_a(violet, 225));
        fill_rrect(&mut pix, 6.0, 6.0, w - 12.0, 44.0, 0.0, rgba(91, 45, 144, 150));

        draw_text(
            &mut pix,
            &self.fonts.mono_bold,
            24.0,
            "PARENT ABOVE ROOT",
            w * 0.5,
            16.0,
            Align::Center,
            [233, 213, 255],
            255,
        );
        draw_text(
            &mut pix,
            &self.fonts.sans_bold,
            52.0,
            &truncate_str(parent_label, 18),
            w * 0.5,
            82.0,
            Align::Center,
            [248, 250, 252],
            255,
        );
        draw_text(
            &mut pix,
            &self.fonts.mono,
            22.0,
            &truncate_str(parent_path, 34),
            w * 0.5,
            160.0,
            Align::Center,
            [196, 181, 253],
            225,
        );
        draw_text(
            &mut pix,
            &self.fonts.mono_bold,
            20.0,
            "Click to step up root",
            w * 0.5,
            204.0,
            Align::Center,
            [125, 211, 252],
            220,
        );

        images.add(pixmap_to_bevy_image(&pix))
    }

    /// Renders a razor-sharp transparent holographic code/file sheet for the hollow Welcome voxels.
    pub fn render_holo_card(
        &self,
        variant: usize,
        images: &mut Assets<Image>,
    ) -> Handle<Image> {
        let s = 256u32;
        let sf = s as f32;
        let mut pix = Pixmap::new(s, s).expect("pixmap");
        let cyan = [125u8, 211, 252];
        let mint = [127u8, 227, 181];
        let ice = [239u8, 247, 255];

        let pad = 16.0_f32;
        let w = sf - pad * 2.0;
        let h = sf - pad * 2.0;
        let accent = if variant % 2 == 0 { cyan } else { mint };

        // Subtle dark-glass holographic plate with sharp 90° wireframe border
        fill_rrect(&mut pix, pad, pad, w, h, 0.0, rgba(8, 16, 28, 135));
        stroke_rrect(&mut pix, pad, pad, w, h, 0.0, 2.0, rgb_a(accent, 210));
        fill_rrect(&mut pix, pad, pad, w, 4.0, 0.0, rgb_a(accent, 255));

        // Faint horizontal holographic scanlines
        for i in 1..14 {
            let ly = pad + 24.0 + i as f32 * 14.0;
            if ly < pad + h - 6.0 {
                draw_line(&mut pix, pad + 6.0, ly, pad + w - 6.0, ly, 1.0, rgb_a(cyan, 20));
            }
        }

        // Crisp file-header strip
        let (title, badge, lines): (&str, &str, [(&str, [u8; 3]); 6]) = match variant % 3 {
            0 => (
                "main.rs",
                "CODE",
                [
                    ("pub fn voxel() {", mint),
                    ("  let tree = scan();", ice),
                    ("  pipe.route(90);", cyan),
                    ("  emit(tree.nodes);", ice),
                    ("  watch::live();", mint),
                    ("}", cyan),
                ],
            ),
            1 => (
                "workspace/",
                "FILES",
                [
                    ("+- src/        42 KB", cyan),
                    ("+- assets/     18 MB", mint),
                    ("+- scene.rs    64 KB", ice),
                    ("+- pipes.rs    28 KB", ice),
                    ("+- Cargo.toml   1 KB", cyan),
                    ("`- README.md    4 KB", mint),
                ],
            ),
            _ => (
                "voxel.toml",
                "CFG",
                [
                    ("[voxel]", mint),
                    ("faces = 6", ice),
                    ("pipes = \"90deg\"", cyan),
                    ("watch = \"live\"", mint),
                    ("glass = true", ice),
                    ("theme = \"sharp\"", cyan),
                ],
            ),
        };

        // Tiny sharp file icon square + title + badge
        fill_rrect(&mut pix, pad + 12.0, pad + 15.0, 10.0, 12.0, 0.0, rgb_a(accent, 235));
        draw_text(
            &mut pix,
            &self.fonts.mono_bold,
            16.0,
            title,
            pad + 28.0,
            pad + 13.0,
            Align::Left,
            ice,
            255,
        );
        draw_text(
            &mut pix,
            &self.fonts.mono_bold,
            13.0,
            badge,
            pad + w - 12.0,
            pad + 15.0,
            Align::Right,
            accent,
            235,
        );
        draw_line(
            &mut pix,
            pad + 10.0,
            pad + 38.0,
            pad + w - 10.0,
            pad + 38.0,
            1.2,
            rgb_a(accent, 110),
        );

        // 6 razor-sharp monospaced code / file listing lines
        for (i, (line, col)) in lines.iter().enumerate() {
            let y = pad + 52.0 + i as f32 * 27.0;
            draw_text(
                &mut pix,
                &self.fonts.mono_bold,
                14.5,
                line,
                pad + 14.0,
                y,
                Align::Left,
                *col,
                245,
            );
        }

        images.add(pixmap_to_bevy_image(&pix))
    }
}

fn pixmap_to_bevy_image(pix: &Pixmap) -> Image {
    let w = pix.width();
    let h = pix.height();
    let src = pix.data();
    // Convert tiny-skia premultiplied RGBA into straight RGBA8
    let mut data = vec![0u8; src.len()];
    for i in (0..src.len()).step_by(4) {
        let a = src[i + 3];
        if a == 255 || a == 0 {
            data[i] = src[i];
            data[i + 1] = src[i + 1];
            data[i + 2] = src[i + 2];
            data[i + 3] = a;
        } else {
            let af = a as f32 / 255.0;
            data[i] = ((src[i] as f32 / af).min(255.0)) as u8;
            data[i + 1] = ((src[i + 1] as f32 / af).min(255.0)) as u8;
            data[i + 2] = ((src[i + 2] as f32 / af).min(255.0)) as u8;
            data[i + 3] = a;
        }
    }

    Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/* ---------------- Drawing Primitives ---------------- */

fn rgba(r: u8, g: u8, b: u8, a: u8) -> SkColor {
    SkColor::from_rgba8(r, g, b, a)
}

fn rgb_a(rgb: [u8; 3], a: u8) -> SkColor {
    SkColor::from_rgba8(rgb[0], rgb[1], rgb[2], a)
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, _r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    // Pure sharp 90° voxel geometry — no rounded corners
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, y + h);
    pb.line_to(x, y + h);
    pb.close();
    pb.finish()
}

fn fill_rrect(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: SkColor) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pix.fill_path(&path, &paint, FillRule::Winding, SkTransform::identity(), None);
    }
}

fn stroke_rrect(
    pix: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    color: SkColor,
) {
    if let Some(path) = rounded_rect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pix.stroke_path(&path, &paint, &stroke, SkTransform::identity(), None);
    }
}

fn fill_circle(pix: &mut Pixmap, cx: f32, cy: f32, radius: f32, color: SkColor) {
    if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pix.fill_path(&path, &paint, FillRule::Winding, SkTransform::identity(), None);
    }
}

fn draw_line(pix: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: SkColor) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_cap: LineCap::Butt,
            ..Stroke::default()
        };
        pix.stroke_path(&path, &paint, &stroke, SkTransform::identity(), None);
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

fn measure_text(font: &Font, px: f32, text: &str) -> f32 {
    let mut w = 0.0f32;
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        if let Some(p) = prev {
            if let Some(k) = font.horizontal_kern(p, ch, px) {
                w += k;
            }
        }
        let m = font.metrics(ch, px);
        w += m.advance_width;
        prev = Some(ch);
    }
    w
}

/// Blends crisp anti-aliased glyphs into the Pixmap using top-left Y (baseline offset automatically).
fn draw_text(
    pix: &mut Pixmap,
    font: &Font,
    px: f32,
    text: &str,
    x: f32,
    top_y: f32,
    align: Align,
    rgb: [u8; 3],
    alpha: u8,
) {
    let total_w = measure_text(font, px, text);
    let start_x = match align {
        Align::Left => x,
        Align::Center => x - total_w * 0.5,
        Align::Right => x - total_w,
    };

    let ascent = font
        .horizontal_line_metrics(px)
        .map(|m| m.ascent)
        .unwrap_or(px * 0.8);
    let baseline = top_y + ascent;

    let pw = pix.width() as i32;
    let ph = pix.height() as i32;
    let buf = pix.data_mut();

    let mut pen_x = start_x;
    let mut prev: Option<char> = None;
    let af_master = alpha as f32 / 255.0;

    for ch in text.chars() {
        if let Some(p) = prev {
            if let Some(k) = font.horizontal_kern(p, ch, px) {
                pen_x += k;
            }
        }
        let (metrics, bitmap) = font.rasterize(ch, px);
        let gx = (pen_x + metrics.xmin as f32).round() as i32;
        let gy = (baseline - metrics.height as f32 - metrics.ymin as f32).round() as i32;

        for row in 0..metrics.height {
            let py = gy + row as i32;
            if py < 0 || py >= ph {
                continue;
            }
            for col in 0..metrics.width {
                let px_i = gx + col as i32;
                if px_i < 0 || px_i >= pw {
                    continue;
                }
                let cov = bitmap[row * metrics.width + col];
                if cov == 0 {
                    continue;
                }
                let src_a = (cov as f32 / 255.0) * af_master;
                let inv_a = 1.0 - src_a;
                let idx = ((py * pw + px_i) * 4) as usize;

                // Pixmap stores premultiplied RGBA
                let sr = rgb[0] as f32 * src_a;
                let sg = rgb[1] as f32 * src_a;
                let sb = rgb[2] as f32 * src_a;

                buf[idx] = (sr + buf[idx] as f32 * inv_a).min(255.0) as u8;
                buf[idx + 1] = (sg + buf[idx + 1] as f32 * inv_a).min(255.0) as u8;
                buf[idx + 2] = (sb + buf[idx + 2] as f32 * inv_a).min(255.0) as u8;
                buf[idx + 3] = ((src_a * 255.0) + buf[idx + 3] as f32 * inv_a).min(255.0) as u8;
            }
        }

        pen_x += metrics.advance_width;
        prev = Some(ch);
    }
}

fn draw_panel_frame(pix: &mut Pixmap, accent: [u8; 3], active: bool, tint_override: Option<[u8; 3]>) {
    let s = pix.width() as f32;
    let glow = tint_override.unwrap_or(accent);

    // Background slate gradient
    let bg_top = if active {
        rgba(0x0f, 0x17, 0x2a, 255)
    } else {
        rgba(0x0b, 0x12, 0x22, 255)
    };
    let bg_bot = if active {
        rgba(0x09, 0x0e, 0x1c, 255)
    } else {
        rgba(0x07, 0x0b, 0x15, 255)
    };
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(s, s),
        vec![
            GradientStop::new(0.0, bg_top),
            GradientStop::new(1.0, bg_bot),
        ],
        SpreadMode::Pad,
        SkTransform::identity(),
    ) {
        let mut paint = Paint::default();
        paint.shader = shader;
        if let Some(rect) = Rect::from_xywh(0.0, 0.0, s, s) {
            pix.fill_rect(rect, &paint, SkTransform::identity(), None);
        }
    }

    // Subtle radial corner glow
    if let Some(shader) = RadialGradient::new(
        Point::from_xy(s * 0.15, s * 0.12),
        Point::from_xy(s * 0.15, s * 0.12),
        s * 0.65,
        vec![
            GradientStop::new(0.0, rgb_a(glow, if active { 56 } else { 32 })),
            GradientStop::new(1.0, rgba(0, 0, 0, 0)),
        ],
        SpreadMode::Pad,
        SkTransform::identity(),
    ) {
        let mut paint = Paint::default();
        paint.shader = shader;
        if let Some(rect) = Rect::from_xywh(0.0, 0.0, s, s) {
            pix.fill_rect(rect, &paint, SkTransform::identity(), None);
        }
    }

    // Subtle micro-grid lines
    let grid_col = rgba(148, 163, 184, 12);
    let step = s / 12.0;
    let lw = (s / 512.0).max(1.0);
    for i in 1..12 {
        let p = i as f32 * step;
        draw_line(pix, p, 0.0, p, s, lw, grid_col);
        draw_line(pix, 0.0, p, s, p, lw, grid_col);
    }

    // Outer architectural border
    let pad = s * 0.024;
    let border_w = (s * if active { 0.0075 } else { 0.0055 }).max(2.0);
    stroke_rrect(
        pix,
        pad,
        pad,
        s - pad * 2.0,
        s - pad * 2.0,
        s * 0.036,
        border_w,
        rgb_a(glow, if active { 185 } else { 95 }),
    );

    // Top accent bar
    fill_rrect(
        pix,
        pad + s * 0.04,
        pad - s * 0.002,
        s * 0.28,
        s * 0.011,
        s * 0.005,
        rgb_a(glow, 255),
    );
}

fn draw_eyebrow(pix: &mut Pixmap, fonts: &FontPack, left: &str, right: &str, accent: [u8; 3]) {
    let s = pix.width() as f32;
    let x = s * 0.065;
    let y = s * 0.072;
    let px = s * 0.027;
    draw_text(pix, &fonts.mono_bold, px, left, x, y, Align::Left, accent, 255);
    if !right.is_empty() {
        draw_text(
            pix,
            &fonts.mono_bold,
            px,
            right,
            s - x,
            y,
            Align::Right,
            [148, 163, 184],
            220,
        );
    }
}

/// Draws a crisp vector compressed-folder (zipper) icon using tiny_skia.
fn draw_archive_zipper_icon(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32) {
    let tab_w = w * 0.44;
    let tab_h = h * 0.22;
    let body_y = y + h * 0.14;
    let body_h = h - h * 0.14;
    // Folder tab & body in warm amber-gold
    fill_rrect(pix, x, y, tab_w, tab_h, w * 0.09, rgba(245, 158, 11, 235));
    fill_rrect(pix, x, body_y, w, body_h, w * 0.12, rgba(217, 119, 6, 230));
    stroke_rrect(
        pix,
        x,
        body_y,
        w,
        body_h,
        w * 0.12,
        (w * 0.045).max(1.2),
        rgba(253, 224, 71, 240),
    );
    // Vertical dark zipper track + alternating metallic teeth
    let zx = x + w * 0.5;
    let z_top = body_y + body_h * 0.08;
    let z_bot = body_y + body_h * 0.88;
    let track_w = (w * 0.16).max(2.0);
    fill_rrect(
        pix,
        zx - track_w * 0.5,
        z_top,
        track_w,
        z_bot - z_top,
        1.0,
        rgba(15, 23, 42, 235),
    );
    let tooth_w = (w * 0.11).max(1.6);
    let tooth_h = (body_h * 0.09).max(1.5);
    let mut ty = z_top + tooth_h * 0.4;
    let mut left_side = true;
    while ty + tooth_h < z_bot - body_h * 0.22 {
        let tx = if left_side {
            zx - tooth_w
        } else {
            zx
        };
        fill_rrect(pix, tx, ty, tooth_w, tooth_h, 0.8, rgba(248, 250, 252, 240));
        ty += tooth_h * 1.45;
        left_side = !left_side;
    }
    // Zipper slider pull tab at bottom
    let pull_w = (w * 0.24).max(3.0);
    let pull_h = (body_h * 0.20).max(3.0);
    fill_rrect(
        pix,
        zx - pull_w * 0.5,
        z_bot - pull_h,
        pull_w,
        pull_h,
        pull_w * 0.28,
        rgba(254, 243, 199, 255),
    );
}

/* ---------------- 1. FRONT FACE (+Z): Contents & File Categories ---------------- */

fn draw_front_face(
    pix: &mut Pixmap,
    fonts: &FontPack,
    node: &FolderNode,
    accent: [u8; 3],
    active: bool,
    direct_only: bool,
) {
    draw_panel_frame(pix, accent, active, None);
    let s = pix.width() as f32;
    let pad = s * 0.065;
    let bar_w = s - pad * 2.0;

    let counts = if direct_only {
        &node.direct_categories
    } else {
        &node.total_categories
    };
    let shown_files = if direct_only {
        node.direct_file_count
    } else {
        node.total_file_count
    };
    let shown_bytes = if direct_only {
        node.direct_bytes
    } else {
        node.total_bytes
    };

    let right_badge = if node.is_archive {
        format!("COMPRESSED [{}]", node.archive_format)
    } else if node.is_symlink_dir {
        if node.symlink_broken {
            "⚠ BROKEN LINK".to_string()
        } else {
            format!("↪ {}", node.symlink_kind.to_ascii_uppercase())
        }
    } else if let Some(ref mb) = node.mount_badge {
        format!("[{mb}] · DEPTH {}", node.depth)
    } else if direct_only {
        "DIRECT ONLY".to_string()
    } else {
        format!("DEPTH {}", node.depth)
    };
    let eyebrow_left = if node.is_archive {
        "FRONT · ARCHIVE CONTENTS"
    } else {
        "FRONT · CONTENTS"
    };
    draw_eyebrow(pix, fonts, eyebrow_left, &right_badge, accent);

    // Folder title (with crisp vector zipper icon when compressed folder!)
    let title_x = if node.is_archive {
        let iw = s * 0.072;
        let ih = s * 0.062;
        draw_archive_zipper_icon(pix, pad, s * 0.124, iw, ih);
        pad + iw + s * 0.022
    } else {
        pad
    };
    draw_text(
        pix,
        &fonts.sans_bold,
        s * 0.064,
        &truncate_str(&node.name, if node.is_archive { 15 } else { 18 }),
        title_x,
        s * 0.118,
        Align::Left,
        [248, 250, 252],
        255,
    );

    // 3 summary pills
    let pill_y = s * 0.212;
    let pill_h = s * 0.052;
    let pill_px = s * 0.025;
    let pills = if node.is_archive {
        let ratio = if node.archive_uncompressed_bytes > 0 {
            format!("{} raw", format_bytes(node.archive_uncompressed_bytes))
        } else {
            format!("{} archive", node.archive_format)
        };
        [
            format!("{} files", format_number(shown_files)),
            format!("{} zip", format_bytes(node.archive_compressed_bytes)),
            ratio,
        ]
    } else {
        [
            format!("{} files", format_number(shown_files)),
            format!("{} subfolders", format_number(node.children.len() as u64)),
            format_bytes(shown_bytes),
        ]
    };
    let mut px_cur = pad;
    for (i, label) in pills.iter().enumerate() {
        let tw = measure_text(&fonts.mono_bold, pill_px, label);
        let bw = tw + s * 0.034;
        fill_rrect(
            pix,
            px_cur,
            pill_y,
            bw,
            pill_h,
            s * 0.012,
            if i == 0 {
                rgb_a(accent, 58)
            } else {
                rgba(30, 41, 59, 218)
            },
        );
        stroke_rrect(
            pix,
            px_cur,
            pill_y,
            bw,
            pill_h,
            s * 0.012,
            (s * 0.0022).max(1.0),
            if i == 0 {
                rgb_a(accent, 145)
            } else {
                rgba(148, 163, 184, 58)
            },
        );
        draw_text(
            pix,
            &fonts.mono_bold,
            pill_px,
            label,
            px_cur + s * 0.017,
            pill_y + (pill_h - pill_px) * 0.42,
            Align::Left,
            if i == 0 { [248, 250, 252] } else { [203, 213, 225] },
            255,
        );
        px_cur += bw + s * 0.013;
    }

    // Active categories sorted descending
    let mut entries: Vec<_> = ALL_CATEGORIES
        .iter()
        .copied()
        .map(|cat| (cat, counts[cat.index()]))
        .filter(|(_, c)| *c > 0)
        .collect();
    entries.sort_by(|a, b| b.1.cmp(&a.1));

    // Stacked distribution bar
    let bar_y = s * 0.290;
    let bar_h = s * 0.030;
    fill_rrect(pix, pad, bar_y, bar_w, bar_h, s * 0.009, rgba(30, 41, 59, 230));
    if shown_files > 0 && !entries.is_empty() {
        let mut cx = pad;
        for &(cat, cnt) in &entries {
            let seg_w = ((cnt as f32 / shown_files as f32) * bar_w).max(s * 0.008);
            let draw_w = seg_w.min((pad + bar_w - cx).max(0.0));
            if draw_w > 0.5 {
                fill_rrect(pix, cx, bar_y, draw_w, bar_h, s * 0.006, rgb_a(cat.rgb(), 255));
                cx += draw_w;
            }
        }
    }

    // Category Breakdown rows (up to 6)
    let list_top = s * 0.348;
    let row_h = s * 0.072;

    if node.is_symlink_dir {
        fill_rrect(pix, pad, list_top, bar_w, s * 0.36, s * 0.022, rgba(15, 23, 42, 198));
        stroke_rrect(pix, pad, list_top, bar_w, s * 0.36, s * 0.022, 1.8, rgb_a(accent, 145));
        let heading = if node.symlink_broken {
            format!("⚠ Broken {} (target missing)", node.symlink_kind)
        } else {
            format!("↪ Linked Folder ({})", node.symlink_kind)
        };
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.036,
            &heading,
            s * 0.5,
            list_top + s * 0.095,
            Align::Center,
            accent,
            255,
        );
        let tgt = node
            .symlink_target
            .as_deref()
            .unwrap_or("(unknown target)");
        draw_text(
            pix,
            &fonts.mono,
            s * 0.024,
            &truncate_str(&format!("→ {tgt}"), 42),
            s * 0.5,
            list_top + s * 0.175,
            Align::Center,
            [226, 232, 240],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.021,
            "Not recursed automatically (prevents loops & double-counting)",
            s * 0.5,
            list_top + s * 0.245,
            Align::Center,
            [100, 116, 139],
            255,
        );
    } else if entries.is_empty() {
        fill_rrect(pix, pad, list_top, bar_w, s * 0.36, s * 0.022, rgba(15, 23, 42, 188));
        stroke_rrect(pix, pad, list_top, bar_w, s * 0.36, s * 0.022, 1.5, rgba(148, 163, 184, 42));
        let msg = if !node.children.is_empty() {
            "Folder holds subfolders only"
        } else {
            "Empty folder (0 files)"
        };
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.036,
            msg,
            s * 0.5,
            list_top + s * 0.125,
            Align::Center,
            [148, 163, 184],
            255,
        );
        let sub = if !node.children.is_empty() {
            format!(
                "Click TOP pipe (↑) for {} subfolder{}",
                node.children.len(),
                if node.children.len() == 1 { "" } else { "s" }
            )
        } else {
            "No files detected here".to_string()
        };
        draw_text(
            pix,
            &fonts.mono,
            s * 0.025,
            &sub,
            s * 0.5,
            list_top + s * 0.195,
            Align::Center,
            [100, 116, 139],
            255,
        );
    } else {
        let max_cnt = entries[0].1.max(1) as f32;
        for (idx, &(cat, cnt)) in entries.iter().take(6).enumerate() {
            let ry = list_top + idx as f32 * row_h;
            let rh = row_h - s * 0.011;
            fill_rrect(pix, pad, ry, bar_w, rh, s * 0.013, rgba(15, 23, 42, 165));

            let mid_y = ry + rh * 0.5;
            let dot_x = pad + s * 0.025;
            fill_circle(pix, dot_x, mid_y, s * 0.011, rgb_a(cat.rgb(), 255));

            draw_text(
                pix,
                &fonts.sans_bold,
                s * 0.030,
                cat.label(),
                dot_x + s * 0.025,
                mid_y - s * 0.016,
                Align::Left,
                [226, 232, 240],
                255,
            );

            // Proportional bar
            let mb_x = pad + bar_w * 0.43;
            let mb_w = bar_w * 0.33;
            let mb_h = s * 0.015;
            fill_rrect(
                pix,
                mb_x,
                mid_y - mb_h * 0.5,
                mb_w,
                mb_h,
                mb_h * 0.5,
                rgba(51, 65, 85, 170),
            );
            let fw = ((cnt as f32 / max_cnt) * mb_w).max(s * 0.014);
            fill_rrect(
                pix,
                mb_x,
                mid_y - mb_h * 0.5,
                fw,
                mb_h,
                mb_h * 0.5,
                rgb_a(cat.rgb(), 255),
            );

            let pct = ((cnt as f64 / shown_files.max(1) as f64) * 100.0).round() as u64;
            draw_text(
                pix,
                &fonts.mono_bold,
                s * 0.028,
                &format_number(cnt),
                s - pad - s * 0.082,
                mid_y - s * 0.014,
                Align::Right,
                [248, 250, 252],
                255,
            );
            draw_text(
                pix,
                &fonts.mono,
                s * 0.023,
                &format!("{pct}%"),
                s - pad - s * 0.014,
                mid_y - s * 0.012,
                Align::Right,
                [148, 163, 184],
                255,
            );
        }
    }

    // Bottom footer preview
    let foot_y = s * 0.812;
    let foot_h = s * 0.125;
    fill_rrect(pix, pad, foot_y, bar_w, foot_h, s * 0.018, rgba(15, 23, 42, 212));
    stroke_rrect(
        pix,
        pad,
        foot_y,
        bar_w,
        foot_h,
        s * 0.018,
        (s * 0.002).max(1.0),
        rgba(148, 163, 184, 48),
    );

    let foot_hdr = if active {
        format!(
            "DIRECT FILES ({}) · CLICK FRONT TO SPIN TO BACK SPECS",
            format_number(node.direct_file_count)
        )
    } else {
        format!("DIRECT FILES ({})", format_number(node.direct_file_count))
    };
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.020,
        &foot_hdr,
        pad + s * 0.022,
        foot_y + s * 0.018,
        Align::Left,
        [100, 116, 139],
        255,
    );

    let preview_line = if !node.top_direct_files.is_empty() {
        let joined = node
            .top_direct_files
            .iter()
            .take(3)
            .map(|f| truncate_str(&f.name, 16))
            .collect::<Vec<_>>()
            .join("  ·  ");
        truncate_str(&joined, 44)
    } else {
        format!(
            "{} files across {} subfolder{}",
            format_number(node.total_file_count),
            node.total_dir_count,
            if node.total_dir_count == 1 { "" } else { "s" }
        )
    };
    draw_text(
        pix,
        &fonts.mono,
        s * 0.025,
        &preview_line,
        pad + s * 0.022,
        foot_y + s * 0.062,
        Align::Left,
        [203, 213, 225],
        255,
    );
}

/* ---------------- 2. BACK FACE (-Z): Size & Folder Parameters ---------------- */

fn draw_back_face(
    pix: &mut Pixmap,
    fonts: &FontPack,
    tree: &ScannedTree,
    node: &FolderNode,
    accent: [u8; 3],
    active: bool,
    live_hl: Option<&LiveFileHighlight>,
) {
    let back_accent = [0xf5, 0x9e, 0x0b];
    let frame_accent = live_hl
        .filter(|h| h.face == FaceKind::Back)
        .map(|h| h.rgb)
        .unwrap_or(back_accent);
    draw_panel_frame(pix, accent, active, Some(frame_accent));
    let s = pix.width() as f32;
    let pad = s * 0.065;
    let full_w = s - pad * 2.0;

    let fname = truncate_str(&node.name, 16).to_uppercase();
    draw_eyebrow(
        pix,
        fonts,
        &format!("{fname} · BACK · SPECS"),
        if let Some(hl) = live_hl.filter(|h| h.face == FaceKind::Back) {
            &hl.badge
        } else if node.parent.is_some() {
            "SUBFOLDER"
        } else {
            "ROOT FOLDER"
        },
        frame_accent,
    );
    if let Some(hl) = live_hl.filter(|h| h.face == FaceKind::Back) {
        let by = s * 0.905;
        let bh = s * 0.056;
        fill_rrect(pix, pad, by, full_w, bh, 0.0, rgb_a(hl.rgb, 56));
        stroke_rrect(pix, pad, by, full_w, bh, 0.0, 2.0, rgb_a(hl.rgb, 240));
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.021,
            &format!("● {} · {}", hl.badge, truncate_str(&hl.file_name, 26)),
            pad + s * 0.020,
            by + s * 0.015,
            Align::Left,
            [248, 250, 252],
            255,
        );
    }

    // Hero size card
    let hero_y = s * 0.125;
    let hero_h = s * 0.21;
    fill_rrect(pix, pad, hero_y, full_w, hero_h, s * 0.022, rgba(15, 23, 42, 218));
    stroke_rrect(
        pix,
        pad,
        hero_y,
        full_w,
        hero_h,
        s * 0.022,
        (s * 0.003).max(1.5),
        rgb_a(back_accent, 115),
    );

    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.023,
        "TOTAL FOLDER SIZE",
        pad + s * 0.026,
        hero_y + s * 0.020,
        Align::Left,
        [251, 191, 36],
        255,
    );
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.084,
        &format_bytes(node.total_bytes),
        pad + s * 0.026,
        hero_y + s * 0.066,
        Align::Left,
        [248, 250, 252],
        255,
    );

    let root_bytes = tree.root().total_bytes.max(1);
    let parent_bytes = node
        .parent
        .map(|pid| tree.node(pid).total_bytes)
        .unwrap_or(root_bytes)
        .max(1);
    let share_root = (node.total_bytes as f64 / root_bytes as f64) * 100.0;
    let share_parent = (node.total_bytes as f64 / parent_bytes as f64) * 100.0;

    let rx = s - pad - s * 0.026;
    if node.is_archive {
        let uncomp = if node.archive_uncompressed_bytes > 0 {
            format_bytes(node.archive_uncompressed_bytes)
        } else {
            "Inspect in Left Ops".to_string()
        };
        let saved_str = if node.archive_uncompressed_bytes > node.archive_compressed_bytes
            && node.archive_uncompressed_bytes > 0
        {
            let pct = (1.0
                - (node.archive_compressed_bytes as f64 / node.archive_uncompressed_bytes as f64))
                * 100.0;
            format!("{pct:.0}% compressed")
        } else {
            format!("{} archive", node.archive_format)
        };
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.024,
            &format!("UNPACKED: {uncomp}"),
            rx,
            hero_y + s * 0.040,
            Align::Right,
            [148, 163, 184],
            255,
        );
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.024,
            &saved_str,
            rx,
            hero_y + s * 0.088,
            Align::Right,
            [251, 191, 36],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.024,
            &format!("{share_parent:.1}% of parent"),
            rx,
            hero_y + s * 0.136,
            Align::Right,
            [203, 213, 225],
            255,
        );
    } else {
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.024,
            &format!("DIRECT: {}", format_bytes(node.direct_bytes)),
            rx,
            hero_y + s * 0.040,
            Align::Right,
            [148, 163, 184],
            255,
        );
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.024,
            &format!("{share_parent:.1}% of parent"),
            rx,
            hero_y + s * 0.088,
            Align::Right,
            [251, 191, 36],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.024,
            &format!("{share_root:.1}% of root"),
            rx,
            hero_y + s * 0.136,
            Align::Right,
            [203, 213, 225],
            255,
        );
    }

    // 2x3 Parameter Cards
    let grid_y = s * 0.36;
    let gap = s * 0.022;
    let card_w = (full_w - gap) * 0.5;
    let card_h = s * 0.126;

    let largest = node
        .largest_subtree_file
        .as_ref()
        .or(node.largest_direct_file.as_ref());
    let heavy_label = node
        .dominant_by_bytes
        .map(|c| c.label().to_string())
        .unwrap_or_else(|| "Empty".to_string());
    let heavy_color = node
        .dominant_by_bytes
        .map(|c| c.rgb())
        .unwrap_or_else(empty_accent_rgb);
    let heavy_bytes = node
        .dominant_by_bytes
        .map(|c| node.total_category_bytes[c.index()])
        .unwrap_or(0);

    let params: [(&str, String, String, [u8; 3]); 6] = [
        (
            "FILES (TOTAL / DIRECT)",
            format_number(node.total_file_count),
            if node.total_symlink_count > 0 {
                format!(
                    "{} direct · {} link{}",
                    format_number(node.direct_file_count),
                    format_number(node.total_symlink_count),
                    if node.total_symlink_count == 1 { "" } else { "s" }
                )
            } else {
                format!("{} directly here", format_number(node.direct_file_count))
            },
            [241, 245, 249],
        ),
        (
            "SUBFOLDERS (DIRECT / ALL)",
            format!(
                "{} / {}",
                format_number(node.children.len() as u64),
                format_number(node.total_dir_count)
            ),
            format!("Max depth below: +{}", node.max_sub_depth),
            [241, 245, 249],
        ),
        (
            "LAST MODIFIED",
            format_date(node.latest_mtime_ms.max(node.mtime_ms)),
            format!("Dir stat: {}", format_date(node.mtime_ms)),
            [241, 245, 249],
        ),
        (
            "CREATED / DEPTH",
            format_date(node.birthtime_ms),
            format!(
                "Level {}{}",
                node.depth,
                if node.total_skipped_dirs > 0 {
                    format!(" · {} sys hidden", node.total_skipped_dirs)
                } else {
                    String::new()
                }
            ),
            [241, 245, 249],
        ),
        (
            "LARGEST FILE",
            largest
                .map(|l| format_bytes(l.size))
                .unwrap_or_else(|| "—".to_string()),
            largest
                .map(|l| truncate_str(&l.name, 20))
                .unwrap_or_else(|| "No files".to_string()),
            [241, 245, 249],
        ),
        (
            "HEAVIEST TYPE",
            heavy_label,
            format_bytes(heavy_bytes),
            heavy_color,
        ),
    ];

    for (idx, (label, val, sub, val_rgb)) in params.iter().enumerate() {
        let col = (idx % 2) as f32;
        let row = (idx / 2) as f32;
        let cx = pad + col * (card_w + gap);
        let cy = grid_y + row * (card_h + gap * 0.85);

        fill_rrect(pix, cx, cy, card_w, card_h, s * 0.016, rgba(15, 23, 42, 190));
        stroke_rrect(
            pix,
            cx,
            cy,
            card_w,
            card_h,
            s * 0.016,
            (s * 0.002).max(1.0),
            rgba(148, 163, 184, 44),
        );

        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.020,
            label,
            cx + s * 0.02,
            cy + s * 0.015,
            Align::Left,
            [100, 116, 139],
            255,
        );
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.035,
            &truncate_str(val, 18),
            cx + s * 0.02,
            cy + s * 0.045,
            Align::Left,
            *val_rgb,
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.021,
            &truncate_str(sub, 24),
            cx + s * 0.02,
            cy + s * 0.090,
            Align::Left,
            [148, 163, 184],
            255,
        );
    }

    // Bottom Path footer
    let path_y = s * 0.835;
    let path_h = s * 0.102;
    fill_rrect(pix, pad, path_y, full_w, path_h, s * 0.016, rgba(15, 23, 42, 224));
    stroke_rrect(pix, pad, path_y, full_w, path_h, s * 0.016, 1.5, rgba(148, 163, 184, 54));

    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.019,
        if active {
            if node.is_archive {
                "ARCHIVE OPS IN LEFT PANEL · EXTRACT · RENAME · COPY/CUT · DELETE"
            } else {
                "FOLDER OPS IN LEFT PANEL · RENAME · DELETE · COPY/CUT · PROPS"
            }
        } else {
            "FULL PATH"
        },
        pad + s * 0.022,
        path_y + s * 0.015,
        Align::Left,
        [251, 191, 36],
        255,
    );
    let path_str = node.full_path.to_string_lossy();
    let display_path = if path_str.chars().count() > 42 {
        let tail: String = path_str
            .chars()
            .rev()
            .take(41)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("…{tail}")
    } else {
        path_str.to_string()
    };
    draw_text(
        pix,
        &fonts.mono,
        s * 0.024,
        &display_path,
        pad + s * 0.022,
        path_y + s * 0.052,
        Align::Left,
        [226, 232, 240],
        255,
    );
}

/* ---------------- 3 & 4. LEFT (-X: Create & Prev Sibling) & RIGHT (+X: Open/Edit & Next Sibling) ---------------- */

fn draw_side_face(
    pix: &mut Pixmap,
    fonts: &FontPack,
    tree: &ScannedTree,
    node: &FolderNode,
    is_left: bool,
    accent: [u8; 3],
    active: bool,
    live_hl: Option<&LiveFileHighlight>,
) {
    let base_side_accent = if is_left {
        [0xa3, 0xe6, 0x35] // Electric lime for CREATE & PASTE (distinct from Top's luminous mint!)
    } else {
        [0xe2, 0xe8, 0xf0] // Crisp ice-platinum for OPEN & EDIT (VEXPL brand white, distinct from Violet/Cyan)
    };
    let face_match = live_hl.filter(|h| {
        (is_left && h.face == FaceKind::Left) || (!is_left && h.face == FaceKind::Right)
    });
    let side_accent = face_match.map(|h| h.rgb).unwrap_or(base_side_accent);
    draw_panel_frame(pix, accent, active, Some(side_accent));
    let s = pix.width() as f32;
    let pad = s * 0.065;
    let full_w = s - pad * 2.0;

    let siblings = tree.siblings(node.id);
    let idx = node.sibling_index;
    let neighbor_id = if is_left {
        idx.checked_sub(1).and_then(|i| siblings.get(i)).copied()
    } else {
        siblings.get(idx + 1).copied()
    };

    let fname = truncate_str(&node.name, 16).to_uppercase();
    let side_eyebrow = if is_left {
        format!("{fname} · LEFT · CREATE")
    } else {
        format!("{fname} · RIGHT · EDIT")
    };
    draw_eyebrow(
        pix,
        fonts,
        &side_eyebrow,
        &format!("SIB {} / {}", idx + 1, siblings.len()),
        side_accent,
    );

    if is_left {
        // ---- LEFT FACE: CREATE SIBLING FOLDERS & FILES ----
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.052,
            "Create New Items",
            pad,
            s * 0.118,
            Align::Left,
            [248, 250, 252],
            255,
        );
        let parent_name = node
            .parent
            .map(|pid| truncate_str(&tree.node(pid).name, 22))
            .unwrap_or_else(|| truncate_str(&node.name, 22));
        draw_text(
            pix,
            &fonts.mono,
            s * 0.022,
            &format!("Target dir: {}  ·  Parent: {}", truncate_str(&node.name, 16), parent_name),
            pad,
            s * 0.184,
            Align::Left,
            [148, 163, 184],
            255,
        );

        // 3 crisp Create Operation cards
        let cards: [(&str, &str, &str, [u8; 3]); 3] = [
            (
                "+ NEW SIBLING FOLDER",
                "Creates alongside this voxel (A-Z pipe)",
                "Ctrl+Shift+N",
                [0x38, 0xbd, 0xf8],
            ),
            (
                "+ NEW CHILD FOLDER",
                "Grows upward on the green top pipe",
                "Ctrl+Alt+N",
                [0x34, 0xd3, 0x99],
            ),
            (
                "+ NEW FILE & PASTE FOLDER",
                "Templates (.md/.json/.rs) or Paste Copied/Cut Folder",
                "Ctrl+N",
                [0xfb, 0xbf, 0x24],
            ),
        ];

        let mut cy = s * 0.232;
        let card_h = s * 0.128;
        let gap = s * 0.018;
        for (title, sub, hk, col) in cards {
            fill_rrect(pix, pad, cy, full_w, card_h, s * 0.018, rgba(15, 23, 42, 218));
            stroke_rrect(pix, pad, cy, full_w, card_h, s * 0.018, 1.6, rgb_a(col, 130));
            fill_rrect(
                pix,
                pad + s * 0.012,
                cy + s * 0.020,
                s * 0.012,
                card_h - s * 0.040,
                s * 0.006,
                rgb_a(col, 255),
            );
            draw_text(
                pix,
                &fonts.sans_bold,
                s * 0.031,
                title,
                pad + s * 0.038,
                cy + s * 0.020,
                Align::Left,
                [248, 250, 252],
                255,
            );
            draw_text(
                pix,
                &fonts.mono_bold,
                s * 0.021,
                hk,
                pad + full_w - s * 0.024,
                cy + s * 0.026,
                Align::Right,
                col,
                255,
            );
            draw_text(
                pix,
                &fonts.mono,
                s * 0.021,
                sub,
                pad + s * 0.038,
                cy + s * 0.074,
                Align::Left,
                [148, 163, 184],
                255,
            );
            cy += card_h + gap;
        }
        if let Some(hl) = live_hl.filter(|h| h.face == FaceKind::Left) {
            let by = s * 0.605;
            let bh = s * 0.062;
            fill_rrect(pix, pad, by, full_w, bh, 0.0, rgb_a(hl.rgb, 64));
            stroke_rrect(pix, pad, by, full_w, bh, 0.0, 2.2, rgb_a(hl.rgb, 245));
            draw_text(
                pix,
                &fonts.mono_bold,
                s * 0.022,
                &format!("● {} · {}", hl.badge, truncate_str(&hl.file_name, 24)),
                pad + s * 0.022,
                by + s * 0.017,
                Align::Left,
                [248, 250, 252],
                255,
            );
        }
    } else {
        // ---- RIGHT FACE: OPEN, EDIT & PREVIEW FILES ----
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.052,
            "Open & Edit Files",
            pad,
            s * 0.118,
            Align::Left,
            [248, 250, 252],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.022,
            &format!(
                "{} direct file{}  ·  {} total in subtree",
                format_number(node.direct_file_count),
                if node.direct_file_count == 1 { "" } else { "s" },
                format_number(node.total_file_count)
            ),
            pad,
            s * 0.184,
            Align::Left,
            [148, 163, 184],
            255,
        );

        // Quick Edit / Open capability pills (2x2 grid)
        let actions: [(&str, &str, [u8; 3]); 4] = [
            ("OPEN FILE", "System default app", [0x38, 0xbd, 0xf8]),
            ("INLINE EDIT", "Built-in / External editor", [0x81, 0x8c, 0xf8]),
            ("DIRECTLOOK", "Quick preview & compare", [0x34, 0xd3, 0x99]),
            ("CONVERT / RF", "RustyFiles & Archives", [0xfb, 0xbf, 0x24]),
        ];
        let grid_y = s * 0.232;
        let gap = s * 0.018;
        let col_w = (full_w - gap) * 0.5;
        let cell_h = s * 0.102;
        for (i, (ttl, sub, col)) in actions.iter().enumerate() {
            let cx = pad + (i % 2) as f32 * (col_w + gap);
            let cy = grid_y + (i / 2) as f32 * (cell_h + gap * 0.8);
            fill_rrect(pix, cx, cy, col_w, cell_h, s * 0.016, rgba(15, 23, 42, 216));
            stroke_rrect(pix, cx, cy, col_w, cell_h, s * 0.016, 1.5, rgb_a(*col, 130));
            draw_text(
                pix,
                &fonts.mono_bold,
                s * 0.025,
                ttl,
                cx + s * 0.022,
                cy + s * 0.018,
                Align::Left,
                *col,
                255,
            );
            draw_text(
                pix,
                &fonts.mono,
                s * 0.019,
                sub,
                cx + s * 0.022,
                cy + s * 0.058,
                Align::Left,
                [148, 163, 184],
                255,
            );
        }

        // Direct files preview box (illuminates the exact live-touched file in agent/action color!)
        let list_y = s * 0.468;
        let list_h = s * 0.194;
        fill_rrect(pix, pad, list_y, full_w, list_h, 0.0, rgba(15, 23, 42, 218));
        stroke_rrect(
            pix,
            pad,
            list_y,
            full_w,
            list_h,
            0.0,
            if live_hl.is_some() { 2.2 } else { 1.4 },
            if let Some(hl) = live_hl {
                rgb_a(hl.rgb, 230)
            } else {
                rgba(148, 163, 184, 52)
            },
        );
        let list_hdr = if let Some(hl) = live_hl {
            format!("● LIVE ACTIVE FILE · {}", hl.badge)
        } else {
            "READY TO OPEN / EDIT (LEFT OPS PANEL)".to_string()
        };
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.020,
            &list_hdr,
            pad + s * 0.022,
            list_y + s * 0.016,
            Align::Left,
            live_hl.map(|h| h.rgb).unwrap_or(side_accent),
            255,
        );
        if node.top_direct_files.is_empty() && live_hl.is_none() {
            draw_text(
                pix,
                &fonts.mono,
                s * 0.023,
                "No direct files here — snap Left to create",
                pad + s * 0.022,
                list_y + s * 0.082,
                Align::Left,
                [148, 163, 184],
                255,
            );
        } else {
            // Pin live-touched file to row 0 with a glowing bar, followed by up to 2 other top direct files
            let mut rows_drawn = 0usize;
            if let Some(hl) = live_hl {
                let fy = list_y + s * 0.050;
                let row_h = s * 0.042;
                fill_rrect(
                    pix,
                    pad + s * 0.014,
                    fy - s * 0.005,
                    full_w - s * 0.028,
                    row_h,
                    0.0,
                    rgb_a(hl.rgb, 72),
                );
                stroke_rrect(
                    pix,
                    pad + s * 0.014,
                    fy - s * 0.005,
                    full_w - s * 0.028,
                    row_h,
                    0.0,
                    2.0,
                    rgb_a(hl.rgb, 245),
                );
                fill_circle(
                    pix,
                    pad + s * 0.032,
                    fy + s * 0.015,
                    s * 0.009,
                    rgb_a(hl.rgb, 255),
                );
                draw_text(
                    pix,
                    &fonts.sans_bold,
                    s * 0.025,
                    &truncate_str(&hl.file_name, 20),
                    pad + s * 0.052,
                    fy + s * 0.002,
                    Align::Left,
                    [255, 255, 255],
                    255,
                );
                draw_text(
                    pix,
                    &fonts.mono_bold,
                    s * 0.019,
                    &truncate_str(&hl.badge, 12),
                    pad + full_w - s * 0.024,
                    fy + s * 0.005,
                    Align::Right,
                    hl.rgb,
                    255,
                );
                rows_drawn = 1;
            }
            for sf in node.top_direct_files.iter() {
                if rows_drawn >= 3 {
                    break;
                }
                if let Some(hl) = live_hl {
                    if sf.name.eq_ignore_ascii_case(&hl.file_name) {
                        continue;
                    }
                }
                let fy = list_y + s * 0.054 + rows_drawn as f32 * s * 0.042;
                fill_circle(pix, pad + s * 0.028, fy + s * 0.013, s * 0.007, rgb_a(sf.category.rgb(), 255));
                draw_text(
                    pix,
                    &fonts.sans_bold,
                    s * 0.024,
                    &truncate_str(&sf.name, 24),
                    pad + s * 0.048,
                    fy,
                    Align::Left,
                    [226, 232, 240],
                    255,
                );
                draw_text(
                    pix,
                    &fonts.mono,
                    s * 0.020,
                    &format_bytes(sf.size),
                    pad + full_w - s * 0.022,
                    fy + s * 0.003,
                    Align::Right,
                    [148, 163, 184],
                    255,
                );
                rows_drawn += 1;
            }
        }
    }

    // Bottom Neighbor Sibling strip (keeps A-Z spatial pipe orientation clear on both sides!)
    let strip_y = s * 0.684;
    let strip_h = s * 0.244;
    fill_rrect(pix, pad, strip_y, full_w, strip_h, s * 0.020, rgba(15, 23, 42, 212));
    stroke_rrect(
        pix,
        pad,
        strip_y,
        full_w,
        strip_h,
        s * 0.020,
        1.5,
        if neighbor_id.is_some() {
            rgb_a(side_accent, 110)
        } else {
            rgba(148, 163, 184, 48)
        },
    );

    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.020,
        if is_left {
            "← PREVIOUS SIBLING ALONG PIPE (A–Z)"
        } else {
            "NEXT SIBLING ALONG PIPE (A–Z) →"
        },
        pad + s * 0.024,
        strip_y + s * 0.020,
        Align::Left,
        [100, 116, 139],
        255,
    );

    if let Some(nid) = neighbor_id {
        let nb = tree.node(nid);
        let n_accent = nb.accent_rgb(false);
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.044,
            &truncate_str(&nb.name, 20),
            pad + s * 0.024,
            strip_y + s * 0.062,
            Align::Left,
            [248, 250, 252],
            255,
        );
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.023,
            &format!(
                "{} files · {} · {} sub",
                format_number(nb.total_file_count),
                format_bytes(nb.total_bytes),
                nb.children.len()
            ),
            pad + s * 0.024,
            strip_y + s * 0.128,
            Align::Left,
            n_accent,
            255,
        );
    } else {
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.036,
            if siblings.len() <= 1 {
                "No Sibling Folders Yet"
            } else if is_left {
                "First Folder (A–Z)"
            } else {
                "Last Folder (A–Z)"
            },
            pad + s * 0.024,
            strip_y + s * 0.072,
            Align::Left,
            [148, 163, 184],
            255,
        );
    }

    let names: Vec<String> = if is_left {
        siblings[idx.saturating_sub(4)..idx]
            .iter()
            .rev()
            .map(|&sid| truncate_str(&tree.node(sid).name, 13))
            .collect()
    } else {
        siblings[(idx + 1).min(siblings.len())..(idx + 5).min(siblings.len())]
            .iter()
            .map(|&sid| truncate_str(&tree.node(sid).name, 13))
            .collect()
    };
    let line = if names.is_empty() {
        "— Boundary reached —".to_string()
    } else {
        truncate_str(&names.join("  •  "), 42)
    };
    draw_text(
        pix,
        &fonts.mono,
        s * 0.021,
        &line,
        pad + s * 0.024,
        strip_y + s * 0.184,
        Align::Left,
        [148, 163, 184],
        255,
    );
}

/* ---------------- 5. TOP FACE (+Y): Rich Subtree & Hierarchy Map ---------------- */

fn draw_top_face(
    pix: &mut Pixmap,
    fonts: &FontPack,
    tree: &ScannedTree,
    node: &FolderNode,
    accent: [u8; 3],
    active: bool,
) {
    let top_accent = [0x34, 0xd3, 0x99];
    draw_panel_frame(pix, accent, active, Some(top_accent));
    let s = pix.width() as f32;
    let pad = s * 0.065;
    let full_w = s - pad * 2.0;

    let fname = truncate_str(&node.name, 16).to_uppercase();
    draw_eyebrow(
        pix,
        fonts,
        &format!("{fname} · TOP · SUBTREE"),
        &format!("DEPTH +{} · {} DIRS", node.max_sub_depth, format_number(node.total_dir_count)),
        top_accent,
    );

    // 3 Top Summary Metric Chips
    let chip_y = s * 0.112;
    let chip_h = s * 0.100;
    let gap = s * 0.016;
    let chip_w = (full_w - gap * 2.0) / 3.0;
    let chips = [
        ("DIRECT SUBS", format_number(node.children.len() as u64), top_accent),
        ("TOTAL TREE", format_number(node.total_dir_count), [0x38, 0xbd, 0xf8]),
        ("SUBTREE FILES", format_number(node.total_file_count), [0xfb, 0xbf, 0x24]),
    ];
    for (i, (lbl, val, col)) in chips.iter().enumerate() {
        let cx = pad + i as f32 * (chip_w + gap);
        fill_rrect(pix, cx, chip_y, chip_w, chip_h, s * 0.016, rgba(15, 23, 42, 212));
        stroke_rrect(pix, cx, chip_y, chip_w, chip_h, s * 0.016, 1.3, rgb_a(*col, 110));
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.018,
            lbl,
            cx + s * 0.018,
            chip_y + s * 0.016,
            Align::Left,
            [148, 163, 184],
            255,
        );
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.036,
            val,
            cx + s * 0.018,
            chip_y + s * 0.044,
            Align::Left,
            *col,
            255,
        );
    }

    if node.children.is_empty() {
        fill_rrect(pix, pad, s * 0.24, full_w, s * 0.67, s * 0.022, rgba(15, 23, 42, 198));
        stroke_rrect(pix, pad, s * 0.24, full_w, s * 0.67, s * 0.022, 1.4, rgba(148, 163, 184, 52));
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.046,
            "Leaf Folder (Depth +0)",
            s * 0.5,
            s * 0.48,
            Align::Center,
            [226, 232, 240],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.024,
            "No child folders inside — snap Left to create",
            s * 0.5,
            s * 0.56,
            Align::Center,
            [148, 163, 184],
            255,
        );
        return;
    }

    // Heaviest branch gauge bar
    let heaviest = node
        .children
        .iter()
        .copied()
        .max_by_key(|&cid| tree.node(cid).total_bytes);
    let bar_y = s * 0.230;
    let bar_h = s * 0.088;
    fill_rrect(pix, pad, bar_y, full_w, bar_h, s * 0.016, rgba(15, 23, 42, 212));
    if let Some(hid) = heaviest {
        let hnode = tree.node(hid);
        let pct = if node.total_bytes > 0 {
            ((hnode.total_bytes as f64 / node.total_bytes as f64) * 100.0).min(100.0)
        } else {
            0.0
        };
        let hc = hnode.accent_rgb(false);
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.019,
            &format!(
                "HEAVIEST BRANCH: {} ({:.0}% · {})",
                truncate_str(&hnode.name, 18),
                pct,
                format_bytes(hnode.total_bytes)
            ),
            pad + s * 0.020,
            bar_y + s * 0.014,
            Align::Left,
            hc,
            255,
        );
        let track_x = pad + s * 0.020;
        let track_y = bar_y + s * 0.052;
        let track_w = full_w - s * 0.040;
        let track_h = s * 0.018;
        fill_rrect(pix, track_x, track_y, track_w, track_h, track_h * 0.5, rgba(30, 41, 59, 255));
        let fill_w = (track_w * (pct as f32 / 100.0)).max(s * 0.016);
        fill_rrect(pix, track_x, track_y, fill_w, track_h, track_h * 0.5, rgb_a(hc, 235));
    }

    // Visual Multi-Level Directory Tree Panel
    let tree_y = s * 0.336;
    let tree_h = s * 0.596;
    fill_rrect(pix, pad, tree_y, full_w, tree_h, s * 0.020, rgba(9, 14, 28, 224));
    stroke_rrect(pix, pad, tree_y, full_w, tree_h, s * 0.020, 1.5, rgb_a(top_accent, 95));

    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.022,
        &format!("📁 {}/", truncate_str(&node.name, 26)),
        pad + s * 0.024,
        tree_y + s * 0.022,
        Align::Left,
        [248, 250, 252],
        255,
    );

    // Collect up to 11 visual tree lines (children + first 1-2 grandchildren of each)
    let mut rows: Vec<(String, String, [u8; 3], bool)> = Vec::new();
    let total_children = node.children.len();
    for (ci, &cid) in node.children.iter().enumerate() {
        if rows.len() >= 11 {
            break;
        }
        let ch = tree.node(cid);
        let is_last_child = ci + 1 == total_children;
        let branch = if is_last_child { "└─" } else { "├─" };
        let badge = if let Some(ref mb) = ch.mount_badge {
            format!(" [{mb}]")
        } else if ch.is_symlink_dir {
            " ↪".to_string()
        } else {
            String::new()
        };
        let label = format!("{branch} {}/{badge}", truncate_str(&ch.name, 19));
        let meta = format!(
            "{}d · {}f · {}",
            ch.children.len(),
            format_number(ch.total_file_count),
            format_bytes(ch.total_bytes)
        );
        rows.push((label, meta, ch.accent_rgb(false), true));

        // Add up to 1-2 grandchildren previews if room remains
        let max_gc = if total_children <= 4 { 2 } else { 1 };
        let trunk = if is_last_child { "   " } else { "│  " };
        for (gi, &gcid) in ch.children.iter().take(max_gc).enumerate() {
            if rows.len() >= 11 {
                break;
            }
            let gc = tree.node(gcid);
            let gc_last = gi + 1 == ch.children.len();
            let gc_branch = if gc_last { "└─" } else { "├─" };
            let extra = if gi + 1 == max_gc && ch.children.len() > max_gc {
                format!(" (+{})", ch.children.len() - max_gc)
            } else {
                String::new()
            };
            rows.push((
                format!("{trunk}{gc_branch} {}/{extra}", truncate_str(&gc.name, 16)),
                format!("{}f · {}", format_number(gc.total_file_count), format_bytes(gc.total_bytes)),
                [148, 163, 184],
                false,
            ));
        }
    }

    let line_step = s * 0.045;
    let mut ly = tree_y + s * 0.068;
    for (label, meta, col, is_primary) in rows {
        draw_text(
            pix,
            if is_primary { &fonts.mono_bold } else { &fonts.mono },
            if is_primary { s * 0.023 } else { s * 0.020 },
            &label,
            pad + s * 0.028,
            ly,
            Align::Left,
            if is_primary { [241, 245, 249] } else { [148, 163, 184] },
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.019,
            &meta,
            pad + full_w - s * 0.024,
            ly + s * 0.002,
            Align::Right,
            col,
            255,
        );
        ly += line_step;
    }

    if total_children > 6 {
        draw_text(
            pix,
            &fonts.mono,
            s * 0.019,
            &format!("… {} total direct subfolders (see Left Ops → Tree tab)", total_children),
            pad + s * 0.028,
            tree_y + tree_h - s * 0.036,
            Align::Left,
            [100, 116, 139],
            255,
        );
    }
}

/* ---------------- 6. BOTTOM FACE (-Y): Reutilized Parent, Anchor & Storage Hub ---------------- */

fn draw_bottom_face(
    pix: &mut Pixmap,
    fonts: &FontPack,
    tree: &ScannedTree,
    node: &FolderNode,
    accent: [u8; 3],
    active: bool,
) {
    let bot_accent = [0xc0, 0x84, 0xfc];
    draw_panel_frame(pix, accent, active, Some(bot_accent));
    let s = pix.width() as f32;
    let pad = s * 0.065;
    let full_w = s - pad * 2.0;

    let parent = node.parent.map(|pid| tree.node(pid));
    let root = tree.root();

    let fname = truncate_str(&node.name, 16).to_uppercase();
    draw_eyebrow(
        pix,
        fonts,
        &format!("{fname} · BOTTOM · ANCHOR"),
        &format!("DEPTH {} · {}", node.depth, if parent.is_some() { "SUBNODE" } else { "ROOT" }),
        bot_accent,
    );

    // 1. Parent Lineage & Ancestry Chain Card
    let card1_y = s * 0.112;
    let card1_h = s * 0.260;
    fill_rrect(pix, pad, card1_y, full_w, card1_h, s * 0.020, rgba(15, 23, 42, 218));
    stroke_rrect(
        pix,
        pad,
        card1_y,
        full_w,
        card1_h,
        s * 0.020,
        1.6,
        rgb_a(bot_accent, 135),
    );

    if let Some(p) = parent {
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.021,
            "↓ PARENT FOLDER BELOW",
            pad + s * 0.024,
            card1_y + s * 0.022,
            Align::Left,
            bot_accent,
            255,
        );
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.052,
            &truncate_str(&p.name, 19),
            pad + s * 0.024,
            card1_y + s * 0.062,
            Align::Left,
            [248, 250, 252],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.022,
            &format!(
                "Slot {} of {}  ·  Parent total: {}",
                node.sibling_index + 1,
                p.children.len(),
                format_bytes(p.total_bytes)
            ),
            pad + s * 0.024,
            card1_y + s * 0.136,
            Align::Left,
            [203, 213, 225],
            255,
        );
        let mut chain: Vec<String> = tree
            .ancestors(node.id)
            .into_iter()
            .rev()
            .map(|aid| truncate_str(&tree.node(aid).name, 12))
            .collect();
        if chain.len() > 4 {
            let tail = chain.split_off(chain.len() - 3);
            chain = vec!["…".to_string()];
            chain.extend(tail);
        }
        draw_text(
            pix,
            &fonts.mono,
            s * 0.020,
            &format!("Chain: {}", truncate_str(&chain.join(" › "), 38)),
            pad + s * 0.024,
            card1_y + s * 0.194,
            Align::Left,
            [148, 163, 184],
            255,
        );
    } else {
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.021,
            "⚓ WORKSPACE ROOT ANCHOR",
            pad + s * 0.024,
            card1_y + s * 0.022,
            Align::Left,
            bot_accent,
            255,
        );
        draw_text(
            pix,
            &fonts.sans_bold,
            s * 0.050,
            &truncate_str(&node.name, 19),
            pad + s * 0.024,
            card1_y + s * 0.066,
            Align::Left,
            [248, 250, 252],
            255,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.022,
            &truncate_str(&node.full_path.to_string_lossy(), 40),
            pad + s * 0.024,
            card1_y + s * 0.148,
            Align::Left,
            [148, 163, 184],
            255,
        );
    }

    // 2. Storage Footprint & Direct vs Subtree Gauge Card
    let card2_y = s * 0.394;
    let card2_h = s * 0.278;
    fill_rrect(pix, pad, card2_y, full_w, card2_h, s * 0.020, rgba(15, 23, 42, 214));
    stroke_rrect(pix, pad, card2_y, full_w, card2_h, s * 0.020, 1.4, rgba(148, 163, 184, 52));
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.020,
        "STORAGE FOOTPRINT & WEIGHT",
        pad + s * 0.024,
        card2_y + s * 0.020,
        Align::Left,
        [56, 189, 248],
        255,
    );

    let pct_parent = parent
        .filter(|p| p.total_bytes > 0)
        .map(|p| (node.total_bytes as f64 / p.total_bytes as f64 * 100.0).min(100.0))
        .unwrap_or(100.0);
    let pct_root = if root.total_bytes > 0 {
        (node.total_bytes as f64 / root.total_bytes as f64 * 100.0).min(100.0)
    } else {
        100.0
    };
    let pct_direct = if node.total_bytes > 0 {
        (node.direct_bytes as f64 / node.total_bytes as f64 * 100.0).min(100.0)
    } else {
        0.0
    };

    let gauges = [
        ("Share of Parent", pct_parent, [0xc0, 0x84, 0xfc]),
        ("Share of Root", pct_root, [0x38, 0xbd, 0xf8]),
        ("Direct vs Subtree", pct_direct, [0x34, 0xd3, 0x99]),
    ];
    let track_x = pad + s * 0.024;
    let track_w = full_w - s * 0.048;
    for (i, (label, pct, col)) in gauges.iter().enumerate() {
        let gy = card2_y + s * 0.062 + i as f32 * s * 0.068;
        draw_text(
            pix,
            &fonts.mono,
            s * 0.021,
            label,
            track_x,
            gy,
            Align::Left,
            [203, 213, 225],
            255,
        );
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.021,
            &format!("{pct:.1}%"),
            track_x + track_w,
            gy,
            Align::Right,
            *col,
            255,
        );
        let ty = gy + s * 0.032;
        let th = s * 0.016;
        fill_rrect(pix, track_x, ty, track_w, th, th * 0.5, rgba(30, 41, 59, 255));
        let fw = (track_w * (*pct as f32 / 100.0)).max(if *pct > 0.0 { s * 0.012 } else { 0.0 });
        if fw > 0.0 {
            fill_rrect(pix, track_x, ty, fw, th, th * 0.5, rgb_a(*col, 235));
        }
    }

    // 3. System Anchor & Operations Strip
    let card3_y = s * 0.694;
    let card3_h = s * 0.236;
    fill_rrect(pix, pad, card3_y, full_w, card3_h, s * 0.020, rgba(15, 23, 42, 214));
    stroke_rrect(pix, pad, card3_y, full_w, card3_h, s * 0.020, 1.4, rgba(148, 163, 184, 52));
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.020,
        "HEALTH, MOUNTS & ANCHOR TOOLS",
        pad + s * 0.024,
        card3_y + s * 0.020,
        Align::Left,
        [251, 191, 36],
        255,
    );

    let mount_str = node
        .mount_badge
        .as_deref()
        .unwrap_or("Native Local FS");
    let link_str = if node.total_symlink_count > 0 {
        format!("{} symlinks/junctions", format_number(node.total_symlink_count))
    } else {
        "No symlinks".to_string()
    };
    draw_text(
        pix,
        &fonts.sans_bold,
        s * 0.028,
        &format!("● Live Watch Active  ·  {mount_str}"),
        pad + s * 0.024,
        card3_y + s * 0.062,
        Align::Left,
        [52, 211, 153],
        255,
    );
    draw_text(
        pix,
        &fonts.mono,
        s * 0.022,
        &format!("Direct: {}  ·  Total: {}  ·  {link_str}", format_bytes(node.direct_bytes), format_bytes(node.total_bytes)),
        pad + s * 0.024,
        card3_y + s * 0.114,
        Align::Left,
        [203, 213, 225],
        255,
    );
    draw_text(
        pix,
        &fonts.mono,
        s * 0.020,
        "Left Ops → Tree & Anchor: Promote Root · Terminal · Rescan",
        pad + s * 0.024,
        card3_y + s * 0.172,
        Align::Left,
        [148, 163, 184],
        255,
    );
}

/* ---------------- Straight-On View Mode Face Renderers (Liquid Volume / Git Circuit / FLIR Thermal) ---------------- */

fn draw_front_face_size(
    pix: &mut Pixmap,
    fonts: &FontPack,
    tree: &ScannedTree,
    node: &FolderNode,
    fill_frac: f32,
    pct_of_root: f32,
    active: bool,
) {
    let s = pix.width() as f32;
    let aqua_bright = [165u8, 243, 252];

    // Crystal-clear hollow dark glass tank backdrop (empty air space above the liquid!)
    pix.fill(rgba(5, 10, 18, 255));
    let pad = s * 0.036;
    let tank_x = pad;
    let tank_y = pad;
    let tank_w = s - pad * 2.0;
    let tank_h = s - pad * 2.0;

    // Subtle glass vertical reflection streaks on the empty tank walls
    fill_rrect(pix, tank_x + s * 0.02, tank_y, s * 0.04, tank_h, 0.0, rgba(186, 230, 253, 12));
    fill_rrect(pix, tank_x + tank_w - s * 0.07, tank_y, s * 0.02, tank_h, 0.0, rgba(186, 230, 253, 10));

    // Vivid luminous aqua-blue LIQUID VOLUME filling from the bottom up to fill_frac!
    let clamped_fill = fill_frac.clamp(0.05, 0.94);
    let liq_h = tank_h * clamped_fill;
    let liq_top = tank_y + tank_h - liq_h;

    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, liq_top),
        Point::from_xy(0.0, tank_y + tank_h),
        vec![
            GradientStop::new(0.0, rgba(103, 232, 249, 235)),
            GradientStop::new(0.18, rgba(14, 185, 233, 225)),
            GradientStop::new(0.65, rgba(2, 118, 188, 235)),
            GradientStop::new(1.0, rgba(7, 64, 128, 250)),
        ],
        SpreadMode::Pad,
        SkTransform::identity(),
    ) {
        let mut paint = Paint::default();
        paint.shader = shader;
        if let Some(rect) = Rect::from_xywh(tank_x, liq_top, tank_w, liq_h) {
            pix.fill_rect(rect, &paint, SkTransform::identity(), None);
        }
    }

    // Subtle underwater caustic bubbles inside the liquid body
    let bubble_seeds: &[(f32, f32, f32)] = &[
        (0.18, 0.22, 0.014),
        (0.34, 0.62, 0.010),
        (0.58, 0.36, 0.016),
        (0.76, 0.74, 0.011),
        (0.84, 0.28, 0.009),
        (0.45, 0.80, 0.013),
    ];
    for &(bx_f, by_f, br_f) in bubble_seeds {
        let by = liq_top + liq_h * by_f;
        if by > liq_top + s * 0.03 && by < tank_y + tank_h - s * 0.03 {
            let bx = tank_x + tank_w * bx_f;
            fill_circle(pix, bx, by, s * br_f, rgba(224, 248, 255, 62));
        }
    }

    // Bright glowing wave crest meniscus at the liquid surface
    let mut pb = PathBuilder::new();
    let steps = 32usize;
    for i in 0..=steps {
        let u = i as f32 / steps as f32;
        let wx = tank_x + u * tank_w;
        let wy = liq_top + (u * std::f32::consts::TAU * 2.0).sin() * (s * 0.010);
        if i == 0 {
            pb.move_to(wx, wy);
        } else {
            pb.line_to(wx, wy);
        }
    }
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(rgba(224, 252, 255, 250));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: s * 0.009,
            ..Stroke::default()
        };
        pix.stroke_path(&path, &paint, &stroke, SkTransform::identity(), None);
    }

    // Calibrated tank graduation ticks on left & right walls (25% / 50% / 75%)
    for pct_mark in [0.25_f32, 0.50, 0.75] {
        let my = tank_y + tank_h * (1.0 - pct_mark);
        draw_line(
            pix,
            tank_x + tank_w - s * 0.065,
            my,
            tank_x + tank_w - s * 0.012,
            my,
            s * 0.004,
            rgba(224, 242, 254, 185),
        );
        draw_line(
            pix,
            tank_x + s * 0.012,
            my,
            tank_x + s * 0.045,
            my,
            s * 0.003,
            rgba(224, 242, 254, 130),
        );
    }

    // Outer glass container frame
    stroke_rrect(
        pix,
        tank_x,
        tank_y,
        tank_w,
        tank_h,
        0.0,
        if active { s * 0.010 } else { s * 0.006 },
        rgb_a(aqua_bright, if active { 235 } else { 145 }),
    );

    // Compact dark glass header pill at top (leaves the entire liquid volume unobstructed!)
    let x_pad = s * 0.068;
    let inner_w = s - x_pad * 2.0;
    fill_rrect(pix, x_pad - s * 0.01, s * 0.055, inner_w + s * 0.02, s * 0.175, 0.0, rgba(5, 11, 22, 185));
    draw_eyebrow(
        pix,
        fonts,
        "VOLUME TANK",
        &format!("{:.1}% OF ROOT", pct_of_root),
        aqua_bright,
    );
    draw_text(
        pix,
        &fonts.sans_bold,
        s * 0.064,
        &truncate_str(&node.name, 20),
        x_pad,
        s * 0.132,
        Align::Left,
        [248, 250, 252],
        255,
    );

    // Crisp center size readout with subtle dark halo so it stays razor-sharp over both empty glass & bright liquid
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.132,
        &format_bytes(node.total_bytes),
        s * 0.5 + 2.0,
        s * 0.345 + 2.0,
        Align::Center,
        [4, 10, 20],
        220,
    );
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.132,
        &format_bytes(node.total_bytes),
        s * 0.5,
        s * 0.345,
        Align::Center,
        [248, 252, 255],
        255,
    );
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.032,
        &format!(
            "{} files · {} folders",
            format_number(node.total_file_count),
            format_number(node.children.len() as u64)
        ),
        s * 0.5,
        s * 0.505,
        Align::Center,
        [224, 248, 255],
        245,
    );

    // Compact bottom subfolder readout strip
    let mut kids: Vec<(&str, u64)> = node
        .children
        .iter()
        .map(|&cid| {
            let cn = tree.node(cid);
            (cn.name.as_str(), cn.total_bytes)
        })
        .collect();
    kids.sort_by(|a, b| b.1.cmp(&a.1));
    if !kids.is_empty() {
        let strip_y = s * 0.65;
        fill_rrect(pix, x_pad - s * 0.01, strip_y, inner_w + s * 0.02, s * 0.265, 0.0, rgba(5, 11, 22, 160));
        for (idx, (cname, cbytes)) in kids.into_iter().take(3).enumerate() {
            let ry = strip_y + s * 0.024 + idx as f32 * (s * 0.078);
            draw_text(
                pix,
                &fonts.mono,
                s * 0.028,
                &truncate_str(cname, 18),
                x_pad + s * 0.01,
                ry,
                Align::Left,
                [241, 245, 249],
                250,
            );
            draw_text(
                pix,
                &fonts.mono_bold,
                s * 0.027,
                &format_bytes(cbytes),
                s - x_pad - s * 0.01,
                ry,
                Align::Right,
                aqua_bright,
                255,
            );
        }
    }
}

fn draw_front_face_git(
    pix: &mut Pixmap,
    fonts: &FontPack,
    node: &FolderNode,
    staged: usize,
    total: usize,
    sample_files: &[String],
    active: bool,
) {
    let s = pix.width() as f32;
    let dirty = total > 0;
    let accent = if !dirty {
        [71, 85, 105] // Quiet blueprint slate for clean folders
    } else if staged == total {
        [52, 211, 153] // Luminous emerald for staged-only
    } else {
        [251, 191, 36] // Vivid amber for modified/untracked
    };
    draw_panel_frame(pix, accent, active && dirty, Some(accent));

    // Soft full-face status wash on dirty/staged folders so they pop straight-on
    if dirty {
        let pad = s * 0.04;
        fill_rrect(
            pix,
            pad,
            pad,
            s - pad * 2.0,
            s - pad * 2.0,
            0.0,
            rgba(accent[0], accent[1], accent[2], 24),
        );
    }

    draw_eyebrow(
        pix,
        fonts,
        "GIT CHANGE CIRCUIT",
        if !dirty {
            "CLEAN"
        } else if staged == total {
            "STAGED"
        } else {
            "MODIFIED"
        },
        accent,
    );

    let pad = s * 0.068;
    let inner_w = s - pad * 2.0;
    draw_text(
        pix,
        &fonts.sans_bold,
        s * 0.068,
        &truncate_str(&node.name, 20),
        pad,
        s * 0.145,
        Align::Left,
        if dirty { [248, 250, 252] } else { [120, 136, 158] },
        255,
    );

    if dirty {
        let unstaged = total.saturating_sub(staged);
        let hero_y = s * 0.255;
        let hero_h = s * 0.245;
        fill_rrect(pix, pad, hero_y, inner_w, hero_h, 0.0, rgba(9, 14, 24, 195));
        stroke_rrect(pix, pad, hero_y, inner_w, hero_h, 0.0, s * 0.0045, rgb_a(accent, 235));
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.125,
            &format!("{total}"),
            s * 0.5,
            hero_y + s * 0.018,
            Align::Center,
            accent,
            255,
        );
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.030,
            &format!("STAGED: {staged}   ·   MODIFIED / NEW: {unstaged}"),
            s * 0.5,
            hero_y + s * 0.175,
            Align::Center,
            [241, 245, 249],
            245,
        );

        // Actual changed filenames right on the cube face
        let list_y = s * 0.55;
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.024,
            "CHANGED FILES IN THIS BRANCH",
            pad,
            list_y,
            Align::Left,
            [203, 213, 225],
            235,
        );
        for (idx, fname) in sample_files.iter().take(5).enumerate() {
            let ry = list_y + s * 0.048 + idx as f32 * (s * 0.062);
            draw_text(
                pix,
                &fonts.mono,
                s * 0.026,
                &format!("▸ {}", truncate_str(fname, 28)),
                pad,
                ry,
                Align::Left,
                accent,
                250,
            );
        }
    } else {
        let hero_y = s * 0.34;
        let hero_h = s * 0.26;
        fill_rrect(pix, pad, hero_y, inner_w, hero_h, 0.0, rgba(8, 13, 22, 190));
        stroke_rrect(pix, pad, hero_y, inner_w, hero_h, 0.0, s * 0.0025, rgba(71, 85, 105, 110));
        draw_text(
            pix,
            &fonts.mono_bold,
            s * 0.088,
            "CLEAN",
            s * 0.5,
            hero_y + s * 0.065,
            Align::Center,
            [100, 116, 139],
            205,
        );
        draw_text(
            pix,
            &fonts.mono,
            s * 0.026,
            "No uncommitted changes here",
            s * 0.5,
            hero_y + s * 0.185,
            Align::Center,
            [100, 116, 139],
            180,
        );
    }
}

fn draw_front_face_heat(
    pix: &mut Pixmap,
    fonts: &FontPack,
    node: &FolderNode,
    temp: f32,
    ops: u32,
    age_label: &str,
    flir_rgb: [u8; 3],
    active: bool,
) {
    let s = pix.width() as f32;
    let t = temp.clamp(0.0, 1.0);
    let pad = s * 0.036;
    let cx = s * 0.5;
    let cy = s * 0.52;

    // 1. Deep cold infrared base canvas
    pix.fill(rgba(6, 10, 32, 255));

    // 2. TRUE MULTI-COLOR FLIR INFRARED THERMAL FIELD (actual thermal camera color bands!)
    let stops = if t >= 0.72 {
        // Blazing Hotspot: Incandescent White-Yellow core -> Orange -> Hot Crimson-Magenta -> Purple -> Cold Indigo rim
        vec![
            GradientStop::new(0.00, rgba(255, 252, 210, 255)),
            GradientStop::new(0.18, rgba(253, 224, 71, 255)),
            GradientStop::new(0.38, rgba(249, 115, 22, 250)),
            GradientStop::new(0.60, rgba(220, 38, 108, 240)),
            GradientStop::new(0.80, rgba(109, 40, 217, 235)),
            GradientStop::new(1.00, rgba(23, 37, 115, 255)),
        ]
    } else if t >= 0.38 {
        // Warm Thermal Region: Thermal Orange-Pink core -> Hot Magenta -> Royal Purple -> Deep Infrared Blue rim
        vec![
            GradientStop::new(0.00, rgba(251, 146, 60, 245)),
            GradientStop::new(0.28, rgba(225, 29, 110, 240)),
            GradientStop::new(0.58, rgba(126, 34, 206, 235)),
            GradientStop::new(0.84, rgba(37, 62, 178, 240)),
            GradientStop::new(1.00, rgba(14, 24, 72, 255)),
        ]
    } else {
        // Cold / Frozen Region: Cool Cyan-Blue faint center -> Deep Navy Indigo -> Dark Midnight Cold
        vec![
            GradientStop::new(0.00, rgba(56, 118, 238, 215)),
            GradientStop::new(0.42, rgba(29, 64, 176, 220)),
            GradientStop::new(0.78, rgba(16, 28, 96, 240)),
            GradientStop::new(1.00, rgba(7, 12, 42, 255)),
        ]
    };

    if let Some(shader) = RadialGradient::new(
        Point::from_xy(cx, cy),
        Point::from_xy(cx, cy),
        s * (0.48 + t * 0.24),
        stops,
        SpreadMode::Pad,
        SkTransform::identity(),
    ) {
        let mut paint = Paint::default();
        paint.shader = shader;
        if let Some(rect) = Rect::from_xywh(pad, pad, s - pad * 2.0, s - pad * 2.0) {
            pix.fill_rect(rect, &paint, SkTransform::identity(), None);
        }
    }

    // Secondary organic thermal lobe offset slightly for authentic thermal-camera blob look
    if t >= 0.35 {
        let lx = s * (0.34 + ((node.id as f32 * 0.37).sin().abs()) * 0.32);
        let ly = s * (0.38 + ((node.id as f32 * 0.61).cos().abs()) * 0.26);
        let lobe_stops = if t >= 0.72 {
            vec![
                GradientStop::new(0.0, rgba(254, 249, 195, 165)),
                GradientStop::new(0.45, rgba(249, 115, 22, 105)),
                GradientStop::new(1.0, rgba(219, 39, 119, 0)),
            ]
        } else {
            vec![
                GradientStop::new(0.0, rgba(244, 114, 182, 130)),
                GradientStop::new(0.55, rgba(147, 51, 234, 70)),
                GradientStop::new(1.0, rgba(30, 58, 138, 0)),
            ]
        };
        if let Some(shader) = RadialGradient::new(
            Point::from_xy(lx, ly),
            Point::from_xy(lx, ly),
            s * 0.30,
            lobe_stops,
            SpreadMode::Pad,
            SkTransform::identity(),
        ) {
            let mut paint = Paint::default();
            paint.shader = shader;
            if let Some(rect) = Rect::from_xywh(pad, pad, s - pad * 2.0, s - pad * 2.0) {
                pix.fill_rect(rect, &paint, SkTransform::identity(), None);
            }
        }
    }

    // Crisp thermal isotherm contour rings (like a real FLIR topographic heat lens)
    for r_mult in [0.16_f32, 0.28, 0.40] {
        if let Some(circle) = PathBuilder::from_circle(cx, cy, s * r_mult) {
            let mut paint = Paint::default();
            paint.set_color(rgba(255, 255, 255, if t > 0.5 { 68 } else { 36 }));
            paint.anti_alias = true;
            let stroke = Stroke {
                width: s * 0.003,
                ..Stroke::default()
            };
            pix.stroke_path(&circle, &paint, &stroke, SkTransform::identity(), None);
        }
    }

    // Outer glowing thermal bezel
    stroke_rrect(
        pix,
        pad,
        pad,
        s - pad * 2.0,
        s - pad * 2.0,
        0.0,
        if active { s * 0.011 } else { s * 0.006 },
        rgb_a(flir_rgb, if active { 255 } else { 205 }),
    );

    let tier_label = if ops > 0 && t >= 0.85 {
        "WHITE-HOT"
    } else if t >= 0.72 {
        "HOT"
    } else if t >= 0.38 {
        "WARM"
    } else {
        "COLD"
    };

    // Slim top header bar (keeps the entire thermal blob center completely open and visible!)
    let x_pad = s * 0.068;
    let inner_w = s - x_pad * 2.0;
    fill_rrect(pix, x_pad - s * 0.01, s * 0.055, inner_w + s * 0.02, s * 0.172, 0.0, rgba(6, 8, 22, 165));
    draw_eyebrow(pix, fonts, "THERMAL FLIR", tier_label, [254, 249, 235]);
    draw_text(
        pix,
        &fonts.sans_bold,
        s * 0.064,
        &truncate_str(&node.name, 20),
        x_pad,
        s * 0.132,
        Align::Left,
        [248, 250, 252],
        255,
    );

    // Floating high-contrast text right over the thermal core (NO big black rectangle covering the heatmap!)
    // Use deep dark ink over bright hot yellow/white/orange centers, and crisp white over darker warm/cold centers.
    let hero_txt = if ops > 0 {
        format!("{ops} LIVE")
    } else {
        age_label.to_string()
    };
    let (fg_rgb, halo_rgb, halo_alpha, halo_off) = if t >= 0.38 {
        ([12u8, 10, 26], [255u8, 245, 200], 175u8, 1.8_f32)
    } else {
        ([255u8, 255, 255], [8u8, 6, 18], 235u8, 2.5_f32)
    };
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.118,
        &hero_txt,
        cx + halo_off,
        s * 0.43 + halo_off,
        Align::Center,
        halo_rgb,
        halo_alpha,
    );
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.118,
        &hero_txt,
        cx,
        s * 0.43,
        Align::Center,
        fg_rgb,
        255,
    );

    // Slim bottom telemetry strip
    fill_rrect(pix, x_pad - s * 0.01, s * 0.77, inner_w + s * 0.02, s * 0.145, 0.0, rgba(6, 8, 22, 170));
    draw_text(
        pix,
        &fonts.mono_bold,
        s * 0.029,
        &format!("Modified: {age_label}  ·  Live ops: {ops}"),
        cx,
        s * 0.798,
        Align::Center,
        [248, 250, 252],
        245,
    );
    draw_text(
        pix,
        &fonts.mono,
        s * 0.025,
        &format!(
            "{} files  ·  {}",
            format_number(node.total_file_count),
            format_bytes(node.total_bytes)
        ),
        cx,
        s * 0.855,
        Align::Center,
        [203, 213, 225],
        230,
    );
}
