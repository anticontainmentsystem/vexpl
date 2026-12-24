use super::*;
use crate::widgets::{
    create_custom_widget_template, expand_widget_vars, expand_widget_vars_full, format_rgb_hex,
    import_widget_from_path, spawn_file_picker_async, validate_wallpaper_image, widgets_root_dir,
    BackdropHookPatch, BackdropMode, CanvasShape, CustomWidgetSource, OptionalWidgetKind,
    WallpaperFit, WidgetAction, WidgetOverlayAnchor, WidgetRow, WidgetTemplateContext,
    ALL_OPTIONAL_WIDGETS, MIN_RECOMMENDED_WALLPAPER_HEIGHT, MIN_RECOMMENDED_WALLPAPER_RATIO,
    MIN_RECOMMENDED_WALLPAPER_WIDTH,
};

const TEMPLATE_ACCENTS: &[(&str, [u8; 3])] = &[
    ("Cyan", [56, 189, 248]),
    ("Emerald", [127, 227, 181]),
    ("Amber", [251, 191, 36]),
    ("Violet", [192, 132, 252]),
    ("Coral", [248, 113, 113]),
    ("Slate", [148, 163, 184]),
];

const GRID_PRESETS: &[(&str, [u8; 3], f32, [u8; 3])] = &[
    ("Studio", [41, 59, 92], 0.25, [8, 12, 20]),
    ("Cyan CAD", [56, 189, 248], 0.30, [6, 13, 24]),
    ("Emerald", [52, 211, 153], 0.24, [6, 15, 16]),
    ("Amber", [245, 158, 11], 0.22, [16, 12, 8]),
];

/// Polls async file pickers for wallpaper selection and widget `.zip` import.
pub(super) fn poll_widget_pickers(platform: &PlatformHandle, ui: &mut UiState) {
    let cfg_dir = platform.0.config_dir();

    if let Some(wp_path) = ui
        .wallpaper_picker_rx
        .lock()
        .ok()
        .and_then(|rx| rx.try_recv().ok())
    {
        apply_wallpaper_path(ui, &cfg_dir, wp_path);
    }

    if let Some(import_path) = ui
        .widget_picker_rx
        .lock()
        .ok()
        .and_then(|rx| rx.try_recv().ok())
    {
        ui.widget_import_input = import_path.to_string_lossy().to_string();
        match import_widget_from_path(&import_path, &cfg_dir) {
            Ok(def) => {
                let perms = def.permission_summary();
                let name = def.name.clone();
                ui.widgets.upsert_live_widget(def, &cfg_dir);
                ui.widgets.reload_disk_widgets(&cfg_dir);
                let _ = ui.widgets.save_library_state(&cfg_dir);
                ui.right_panel_open = true;
                ui.push_notification(format!("Installed widget '{}' ({perms})", name), false);
            }
            Err(err) => {
                ui.push_notification(format!("Widget import failed: {err}"), true);
            }
        }
    }
}

pub(super) fn apply_wallpaper_path(ui: &mut UiState, cfg_dir: &Path, path: PathBuf) {
    ui.widget_wallpaper_input = path.to_string_lossy().to_string();
    let val = validate_wallpaper_image(&path);
    match &val {
        Ok(v) => {
            ui.widgets.backdrop.wallpaper_path = Some(path);
            ui.widgets.backdrop.mode = BackdropMode::Wallpaper;
            ui.widgets.backdrop.wallpaper_warning_dismissed = false;
            ui.widgets.backdrop.bump();
            let _ = ui.widgets.backdrop.save(cfg_dir);
            if v.is_ideal() {
                ui.push_notification(
                    format!("Wallpaper applied: {}", v.ratio_summary()),
                    false,
                );
            } else {
                ui.push_notification(
                    format!(
                        "Wallpaper applied with ratio/size warning: {}",
                        v.ratio_summary()
                    ),
                    false,
                );
            }
        }
        Err(err) => {
            ui.push_notification(format!("Wallpaper error: {err}"), true);
        }
    }
    ui.widgets.wallpaper_validation = Some(val);
}

fn format_short_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn build_widget_tpl_ctx<'a>(
    state: &VoxelWorldState,
    ui: &'a UiState,
    tree: &'a crate::scanner::ScannedTree,
    active_node: &'a crate::scanner::FolderNode,
    total_size_buf: &'a mut String,
) -> WidgetTemplateContext<'a> {
    *total_size_buf = format_short_bytes(tree.root().total_bytes);
    let view = match state.overlay_mode {
        crate::scene::VoxelOverlayMode::Standard => "standard",
        crate::scene::VoxelOverlayMode::Git => "git",
        crate::scene::VoxelOverlayMode::Size => "size",
        crate::scene::VoxelOverlayMode::Heat => "heat",
    };
    let (branch, git_dirty) = ui
        .git_info
        .as_ref()
        .map(|g| (g.branch.as_str(), g.changed_files.len()))
        .unwrap_or(("-", 0));
    WidgetTemplateContext {
        root: &tree.root_path,
        folder: &active_node.full_path,
        folder_name: &active_node.name,
        branch,
        git_dirty,
        view,
        agents: ui.registered_agents.len(),
        alerts: state.telemetry_counters.alerts,
        total_files: tree.root().total_file_count,
        total_size: total_size_buf.as_str(),
    }
}

/// Renders all Widget API v2 row primitives (display, sparkline, badges, 2D vector canvas, and
/// interactive persisted controls), returning any `(control_key, new_value_string)` edits.
fn render_widget_rows_v2(
    box_ui: &mut egui::Ui,
    widget_id: &str,
    rows: &[WidgetRow],
    accent: egui::Color32,
    tpl_ctx: &WidgetTemplateContext<'_>,
    state_values: &std::collections::HashMap<String, String>,
) -> Vec<(String, String)> {
    let mut changed_controls: Vec<(String, String)> = Vec::new();
    for (row_idx, row) in rows.iter().enumerate() {
        match row {
            WidgetRow::KeyValue {
                label,
                value,
                color_rgb,
            } => {
                let val_exp = expand_widget_vars_full(value, tpl_ctx, state_values);
                box_ui.horizontal_wrapped(|r| {
                    r.label(
                        egui::RichText::new(format!("{label}:"))
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                    r.label(
                        egui::RichText::new(val_exp)
                            .monospace()
                            .size(10.5)
                            .strong()
                            .color(
                                color_rgb
                                    .map(rgb32)
                                    .unwrap_or_else(|| c32(226, 232, 240, 255)),
                            ),
                    );
                });
            }
            WidgetRow::Progress {
                label,
                percent,
                detail,
                color_rgb,
            } => {
                let det_exp = expand_widget_vars_full(detail, tpl_ctx, state_values);
                box_ui.horizontal(|r| {
                    r.label(
                        egui::RichText::new(label)
                            .size(10.5)
                            .color(c32(203, 213, 225, 255)),
                    );
                    if !det_exp.is_empty() {
                        r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                            rr.label(
                                egui::RichText::new(det_exp)
                                    .monospace()
                                    .size(9.5)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        });
                    }
                });
                let frac = (*percent / 100.0).clamp(0.0, 1.0);
                let bar_col = color_rgb.map(rgb32).unwrap_or(accent);
                let (rect, _) = box_ui.allocate_exact_size(
                    egui::vec2(box_ui.available_width().max(80.0), 6.0),
                    egui::Sense::hover(),
                );
                box_ui
                    .painter()
                    .rect_filled(rect, 0.0, c32(22, 33, 52, 255));
                let fill_rect = egui::Rect::from_min_size(
                    rect.min,
                    egui::vec2(rect.width() * frac, rect.height()),
                );
                box_ui.painter().rect_filled(fill_rect, 0.0, bar_col);
                box_ui.add_space(3.0);
            }
            WidgetRow::Text { text, muted } => {
                let txt_exp = expand_widget_vars_full(text, tpl_ctx, state_values);
                box_ui.label(
                    egui::RichText::new(txt_exp).size(10.0).color(if *muted {
                        c32(120, 140, 168, 255)
                    } else {
                        c32(226, 232, 240, 255)
                    }),
                );
            }
            WidgetRow::Sparkline {
                label,
                values,
                color_rgb,
                detail,
            } => {
                let det_exp = expand_widget_vars_full(detail, tpl_ctx, state_values);
                if !label.is_empty() || !det_exp.is_empty() {
                    box_ui.horizontal(|r| {
                        if !label.is_empty() {
                            r.label(
                                egui::RichText::new(label)
                                    .size(10.0)
                                    .color(c32(180, 195, 215, 255)),
                            );
                        }
                        if !det_exp.is_empty() {
                            r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                                rr.label(
                                    egui::RichText::new(det_exp)
                                        .monospace()
                                        .size(9.2)
                                        .color(c32(148, 163, 184, 255)),
                                );
                            });
                        }
                    });
                }
                let col = color_rgb.map(rgb32).unwrap_or(accent);
                let (rect, _) = box_ui.allocate_exact_size(
                    egui::vec2(box_ui.available_width().max(80.0), 26.0),
                    egui::Sense::hover(),
                );
                let p = box_ui.painter();
                p.rect_filled(rect, 0.0, c32(7, 11, 20, 235));
                p.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.0_f32, c32(148, 163, 184, 48)),
                    egui::StrokeKind::Inside,
                );
                if !values.is_empty() {
                    let max_v = values
                        .iter()
                        .copied()
                        .fold(1.0_f32, |a, b| a.max(b.abs()));
                    let n = values.len();
                    let slot_w = (rect.width() - 6.0) / n as f32;
                    let base_y = rect.bottom() - 3.0;
                    let max_h = (rect.height() - 6.0).max(4.0);
                    for (i, &val) in values.iter().enumerate() {
                        let frac = (val.max(0.0) / max_v).clamp(0.05, 1.0);
                        let x0 = rect.left() + 3.0 + i as f32 * slot_w;
                        let x1 = (x0 + slot_w - 1.5).max(x0 + 1.0);
                        let bh = (max_h * frac).max(2.0);
                        p.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(x0, base_y - bh),
                                egui::pos2(x1, base_y),
                            ),
                            0.0,
                            col,
                        );
                    }
                }
                box_ui.add_space(3.0);
            }
            WidgetRow::Badges { label, items } => {
                box_ui.horizontal_wrapped(|r| {
                    r.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                    if !label.is_empty() {
                        r.label(
                            egui::RichText::new(format!("{label}:"))
                                .size(9.5)
                                .color(c32(148, 163, 184, 255)),
                        );
                    }
                    for (txt, rgb) in items {
                        let exp = expand_widget_vars_full(txt, tpl_ctx, state_values);
                        let [cr, cg, cb] = *rgb;
                        egui::Frame::NONE
                            .fill(c32(cr / 5, cg / 5, cb / 5, 220))
                            .stroke(egui::Stroke::new(1.0_f32, c32(cr, cg, cb, 190)))
                            .corner_radius(egui::CornerRadius::ZERO)
                            .inner_margin(egui::Margin::symmetric(5, 1))
                            .show(r, |b| {
                                b.label(
                                    egui::RichText::new(exp)
                                        .monospace()
                                        .strong()
                                        .size(9.0)
                                        .color(rgb32(*rgb)),
                                );
                            });
                    }
                });
                box_ui.add_space(2.0);
            }
            WidgetRow::Canvas {
                width,
                height,
                bg_rgb,
                shapes,
            } => {
                let avail_w = box_ui.available_width().max(80.0);
                let draw_w = width.min(avail_w).max(60.0);
                let sx = draw_w / width.max(1.0);
                let draw_h = (*height * sx).clamp(36.0, 320.0);
                let sy = draw_h / height.max(1.0);
                let (rect, _) =
                    box_ui.allocate_exact_size(egui::vec2(draw_w, draw_h), egui::Sense::hover());
                let p = box_ui.painter_at(rect);
                p.rect_filled(rect, 0.0, rgb32(*bg_rgb));
                p.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.0_f32, c32(148, 163, 184, 65)),
                    egui::StrokeKind::Inside,
                );
                let ox = rect.left();
                let oy = rect.top();
                for sh in shapes {
                    match sh {
                        CanvasShape::Rect {
                            x,
                            y,
                            w,
                            h,
                            color_rgb,
                            alpha,
                            filled,
                        } => {
                            let r = egui::Rect::from_min_size(
                                egui::pos2(ox + x * sx, oy + y * sy),
                                egui::vec2(w * sx, h * sy),
                            );
                            let c = c32(color_rgb[0], color_rgb[1], color_rgb[2], *alpha);
                            if *filled {
                                p.rect_filled(r, 0.0, c);
                            } else {
                                p.rect_stroke(r, 0.0, egui::Stroke::new(1.0_f32, c), egui::StrokeKind::Inside);
                            }
                        }
                        CanvasShape::Line {
                            x1,
                            y1,
                            x2,
                            y2,
                            color_rgb,
                            width: lw,
                        } => {
                            p.line_segment(
                                [
                                    egui::pos2(ox + x1 * sx, oy + y1 * sy),
                                    egui::pos2(ox + x2 * sx, oy + y2 * sy),
                                ],
                                egui::Stroke::new(*lw, rgb32(*color_rgb)),
                            );
                        }
                        CanvasShape::Circle {
                            x,
                            y,
                            r,
                            color_rgb,
                            alpha,
                            filled,
                        } => {
                            let ctr = egui::pos2(ox + x * sx, oy + y * sy);
                            let rad = r * sx.min(sy);
                            let c = c32(color_rgb[0], color_rgb[1], color_rgb[2], *alpha);
                            if *filled {
                                p.circle_filled(ctr, rad, c);
                            } else {
                                p.circle_stroke(ctr, rad, egui::Stroke::new(1.2_f32, c));
                            }
                        }
                        CanvasShape::Text {
                            x,
                            y,
                            text,
                            color_rgb,
                            size,
                        } => {
                            let exp = expand_widget_vars_full(text, tpl_ctx, state_values);
                            p.text(
                                egui::pos2(ox + x * sx, oy + y * sy),
                                egui::Align2::LEFT_TOP,
                                exp,
                                egui::FontId::monospace(*size),
                                rgb32(*color_rgb),
                            );
                        }
                    }
                }
                box_ui.add_space(3.0);
            }
            WidgetRow::Toggle { key, label, value } => {
                let mut v = state_values
                    .get(key)
                    .map(|s| s == "true" || s == "1")
                    .unwrap_or(*value);
                if box_ui.checkbox(&mut v, label).changed() {
                    changed_controls.push((key.clone(), if v { "true" } else { "false" }.to_string()));
                }
            }
            WidgetRow::Slider {
                key,
                label,
                value,
                min,
                max,
                step,
                unit,
            } => {
                let mut v = state_values
                    .get(key)
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(*value)
                    .clamp(*min, *max);
                box_ui.horizontal(|r| {
                    r.label(
                        egui::RichText::new(label)
                            .size(10.0)
                            .color(c32(180, 195, 215, 255)),
                    );
                    let resp = r.add(
                        egui::Slider::new(&mut v, *min..=*max)
                            .step_by(*step as f64)
                            .suffix(unit),
                    );
                    if resp.changed() {
                        let fmt = if (*step - step.round()).abs() < 0.001 {
                            format!("{:.0}", v)
                        } else {
                            format!("{:.2}", v)
                        };
                        changed_controls.push((key.clone(), fmt));
                    }
                });
            }
            WidgetRow::Select {
                key,
                label,
                value,
                options,
            } => {
                let cur = state_values
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| value.clone());
                box_ui.horizontal(|r| {
                    r.label(
                        egui::RichText::new(label)
                            .size(10.0)
                            .color(c32(180, 195, 215, 255)),
                    );
                    egui::ComboBox::from_id_salt((widget_id, "sel", key, row_idx))
                        .selected_text(&cur)
                        .show_ui(r, |cb| {
                            for opt in options {
                                if cb.selectable_label(&cur == opt, opt).clicked() {
                                    changed_controls.push((key.clone(), opt.clone()));
                                }
                            }
                        });
                });
            }
            WidgetRow::Input {
                key,
                label,
                value,
                placeholder,
            } => {
                let mut cur = state_values
                    .get(key)
                    .cloned()
                    .unwrap_or_else(|| value.clone());
                box_ui.horizontal(|r| {
                    if !label.is_empty() {
                        r.label(
                            egui::RichText::new(label)
                                .size(10.0)
                                .color(c32(180, 195, 215, 255)),
                        );
                    }
                    let resp = r.add(
                        egui::TextEdit::singleline(&mut cur)
                            .hint_text(placeholder)
                            .desired_width(120.0),
                    );
                    if resp.changed() {
                        changed_controls.push((key.clone(), cur));
                    }
                });
            }
            WidgetRow::Color { key, label, rgb } => {
                let cur_rgb = state_values
                    .get(key)
                    .and_then(|s| crate::widgets::parse_rgb_hex_or_csv(s))
                    .unwrap_or(*rgb);
                let mut srgb = [cur_rgb[0], cur_rgb[1], cur_rgb[2]];
                box_ui.horizontal(|r| {
                    r.label(
                        egui::RichText::new(label)
                            .size(10.0)
                            .color(c32(180, 195, 215, 255)),
                    );
                    if r.color_edit_button_srgb(&mut srgb).changed() {
                        changed_controls.push((key.clone(), format_rgb_hex(srgb)));
                    }
                });
            }
        }
    }
    changed_controls
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_installed_optional_and_custom_widgets(
    ctx: &egui::Context,
    sc: &mut egui::Ui,
    card_w: f32,
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tree: &crate::scanner::ScannedTree,
    active_node: &crate::scanner::FolderNode,
    now_secs: f64,
) {
    let cfg_dir = platform.0.config_dir();

    // 1. Installed Optional Built-In Widgets
    let opt_list: Vec<OptionalWidgetKind> = ui
        .widgets
        .installed_optional
        .iter()
        .copied()
        .filter(|k| !ui.widgets.hidden_optional.contains(k))
        .collect();

    let mut hide_opt: Option<OptionalWidgetKind> = None;
    let mut uninstall_opt: Option<OptionalWidgetKind> = None;

    for kind in opt_list {
        let accent = rgb32(kind.accent_rgb());
        let border = c32(kind.accent_rgb()[0], kind.accent_rgb()[1], kind.accent_rgb()[2], 125);
        egui::Frame::NONE
            .fill(c32(10, 16, 27, 224))
            .stroke(egui::Stroke::new(1.0_f32, border))
            .corner_radius(egui::CornerRadius::ZERO)
            .inner_margin(egui::Margin::same(10))
            .show(sc, |card| {
                card.set_width(card_w);
                card.set_max_width(card_w);

                card.horizontal(|h| {
                    h.label(
                        egui::RichText::new(format!("â–  {}", kind.name().to_ascii_uppercase()))
                            .monospace()
                            .size(10.0)
                            .strong()
                            .color(accent),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("Ã—")
                            .on_hover_text("Hide widget card (stays installed in Widget Library)")
                            .clicked()
                        {
                            hide_opt = Some(kind);
                        }
                        if r.small_button("Remove")
                            .on_hover_text("Uninstall this optional widget")
                            .clicked()
                        {
                            uninstall_opt = Some(kind);
                        }
                    });
                });
                card.add_space(5.0);

                match kind {
                    OptionalWidgetKind::BackdropCustomizer => {
                        render_backdrop_customizer_body(card, platform, ui, &cfg_dir);
                    }
                    OptionalWidgetKind::StorageMeter => {
                        render_storage_meter_body(card, state, tree, active_node);
                    }
                    OptionalWidgetKind::QuickScripts => {
                        render_quick_scripts_body(card, ui, tree, active_node, &cfg_dir);
                    }
                    OptionalWidgetKind::SessionPulse => {
                        render_session_pulse_body(card, state, ui, active_node, now_secs);
                    }
                }
            });
        sc.add_space(8.0);
    }

    if let Some(k) = hide_opt {
        ui.widgets.hidden_optional.insert(k);
        let _ = ui.widgets.save_library_state(&cfg_dir);
    }
    if let Some(k) = uninstall_opt {
        ui.widgets.uninstall_optional(k, &cfg_dir);
        ui.push_notification(format!("Uninstalled optional widget: {}", k.name()), false);
    }

    // 2. Installed Custom Disk Widgets & Live Bridge API Widgets
    let custom_snapshot: Vec<crate::widgets::CustomWidgetDef> = ui
        .widgets
        .custom_widgets
        .iter()
        .filter(|w| w.visible)
        .cloned()
        .collect();

    let mut hide_custom_id: Option<String> = None;
    let mut remove_custom_id: Option<String> = None;
    let mut edit_manifest_path: Option<PathBuf> = None;
    let mut run_cmd: Option<(String, PathBuf)> = None;
    let mut focus_target: Option<String> = None;
    let mut copy_payload: Option<(String, String)> = None;
    let mut open_url: Option<String> = None;
    let mut set_overlay_mode: Option<String> = None;
    let mut apply_backdrop: Option<BackdropHookPatch> = None;
    let mut fire_toast: Option<(String, bool)> = None;
    let mut emit_events: Vec<(String, String, String)> = Vec::new();
    let mut control_edits: Vec<(String, String, String)> = Vec::new();
    let mut toggle_overlay_id: Option<String> = None;
    let mut total_size_buf = String::new();
    let tpl_ctx = build_widget_tpl_ctx(state, ui, tree, active_node, &mut total_size_buf);
    let bridge_port = agent_bridge.0.port;

    for def in custom_snapshot {
        let [ar, ag, ab] = def.accent_rgb;
        let accent = rgb32(def.accent_rgb);
        egui::Frame::NONE
            .fill(c32(10, 16, 27, 224))
            .stroke(egui::Stroke::new(1.0_f32, c32(ar, ag, ab, 130)))
            .corner_radius(egui::CornerRadius::ZERO)
            .inner_margin(egui::Margin::same(10))
            .show(sc, |card| {
                card.set_width(card_w);
                card.set_max_width(card_w);

                card.horizontal(|h| {
                    h.label(
                        egui::RichText::new(format!("â–  {}", def.name.to_ascii_uppercase()))
                            .monospace()
                            .size(10.0)
                            .strong()
                            .color(accent),
                    );
                    if let Some(ref badge) = def.status_badge {
                        h.label(
                            egui::RichText::new(format!("[{badge}]"))
                                .monospace()
                                .size(9.5)
                                .color(c32(127, 227, 181, 255)),
                        );
                    }
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("Ã—")
                            .on_hover_text("Hide widget card")
                            .clicked()
                        {
                            hide_custom_id = Some(def.id.clone());
                        }
                        if def.overlay.is_some() {
                            let ov_vis = def.overlay.as_ref().map(|o| o.visible).unwrap_or(false);
                            if r.small_button(if ov_vis { "HUD â—" } else { "HUD â—‹" })
                                .on_hover_text("Toggle this widget's floating 3D viewport overlay")
                                .clicked()
                            {
                                toggle_overlay_id = Some(def.id.clone());
                            }
                        }
                        if matches!(def.source, CustomWidgetSource::LiveApi) {
                            if r.small_button("Remove")
                                .on_hover_text("Remove live API widget")
                                .clicked()
                            {
                                remove_custom_id = Some(def.id.clone());
                            }
                        } else if let CustomWidgetSource::Disk(ref dir) = def.source {
                            if r.small_button("Edit")
                                .on_hover_text("Edit widget.toml in VEXPL Code Editor")
                                .clicked()
                            {
                                edit_manifest_path = Some(dir.join("widget.toml"));
                            }
                        }
                    });
                });

                if !def.description.is_empty() && def.rows.is_empty() {
                    card.label(
                        egui::RichText::new(&def.description)
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                }
                card.add_space(4.0);

                for (k, v) in render_widget_rows_v2(
                    card,
                    &def.id,
                    &def.rows,
                    accent,
                    &tpl_ctx,
                    &def.state_values,
                ) {
                    control_edits.push((def.id.clone(), k, v));
                }

                if !def.actions.is_empty() || def.script.is_some() {
                    card.add_space(5.0);
                    card.horizontal_wrapped(|act_row| {
                        // Opt-in companion script launcher (NEVER auto-run without user click!)
                        if let (Some(ref script_rel), CustomWidgetSource::Disk(ref dir)) =
                            (&def.script, &def.source)
                        {
                            let script_path = dir.join(script_rel);
                            if act_row
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("â–¸ Script")
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(c32(127, 227, 181, 255)),
                                    )
                                    .small()
                                    .fill(c32(16, 44, 34, 220))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 165))),
                                )
                                .on_hover_text(format!(
                                    "Launch companion script '{}' in Built-In Terminal (VEXPL_BRIDGE_URL=http://127.0.0.1:{bridge_port})",
                                    script_path.display()
                                ))
                                .clicked()
                            {
                                // Enforce strict containment inside the widget's own folder (blocks absolute, `..`, and symlink escapes)
                                let rel_p = Path::new(script_rel);
                                let rel_unsafe = rel_p.is_absolute()
                                    || rel_p.components().any(|c| {
                                        matches!(
                                            c,
                                            std::path::Component::ParentDir
                                                | std::path::Component::RootDir
                                                | std::path::Component::Prefix(_)
                                        )
                                    });
                                let resolved = if rel_unsafe {
                                    Err("Blocked script path outside widget directory.".to_string())
                                } else {
                                    match (fs::canonicalize(dir), fs::canonicalize(&script_path)) {
                                        (Ok(can_dir), Ok(can_script)) if can_script.starts_with(&can_dir) && can_script.is_file() => {
                                            Ok(can_script)
                                        }
                                        (Ok(_), Ok(_)) => Err("Blocked script symlink escaping widget folder.".to_string()),
                                        _ => Err(format!("Companion script not found: {}", script_path.display())),
                                    }
                                };
                                match resolved {
                                    Err(err) => {
                                        fire_toast = Some((err, true));
                                    }
                                    Ok(safe_script) => {
                                        let ext = safe_script
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .unwrap_or("")
                                            .to_ascii_lowercase();
                                        let safe_id = crate::widgets::sanitize_widget_id(&def.id);
                                        let q_script = crate::terminal_runner::quote_shell_arg(
                                            &safe_script.to_string_lossy(),
                                        );
                                        let runner_res: Result<String, String> = match ext.as_str() {
                                            "py" => Ok(if cfg!(windows) {
                                                format!(
                                                    "$env:VEXPL_BRIDGE_URL='http://127.0.0.1:{bridge_port}'; $env:VEXPL_WIDGET_ID='{safe_id}'; python {q_script}"
                                                )
                                            } else {
                                                format!(
                                                    "VEXPL_BRIDGE_URL='http://127.0.0.1:{bridge_port}' VEXPL_WIDGET_ID='{safe_id}' python3 {q_script}"
                                                )
                                            }),
                                            "ps1" => {
                                                if cfg!(windows) {
                                                    Ok(format!(
                                                        "$env:VEXPL_BRIDGE_URL='http://127.0.0.1:{bridge_port}'; $env:VEXPL_WIDGET_ID='{safe_id}'; & {q_script}"
                                                    ))
                                                } else {
                                                    Err("PowerShell (.ps1) companion scripts require Windows (or provide a .py/.sh script).".to_string())
                                                }
                                            }
                                            "sh" => {
                                                if cfg!(windows) {
                                                    Err("POSIX shell (.sh) companion scripts require Linux/macOS (or provide a .py/.ps1 script).".to_string())
                                                } else {
                                                    Ok(format!(
                                                        "VEXPL_BRIDGE_URL='http://127.0.0.1:{bridge_port}' VEXPL_WIDGET_ID='{safe_id}' sh {q_script}"
                                                    ))
                                                }
                                            }
                                            "js" | "mjs" => Ok(if cfg!(windows) {
                                                format!(
                                                    "$env:VEXPL_BRIDGE_URL='http://127.0.0.1:{bridge_port}'; $env:VEXPL_WIDGET_ID='{safe_id}'; node {q_script}"
                                                )
                                            } else {
                                                format!(
                                                    "VEXPL_BRIDGE_URL='http://127.0.0.1:{bridge_port}' VEXPL_WIDGET_ID='{safe_id}' node {q_script}"
                                                )
                                            }),
                                            _ => Err(format!(
                                                "Unsupported companion script extension '.{ext}' (allowed: .py, .ps1, .sh, .js, .mjs)."
                                            )),
                                        };
                                        match runner_res {
                                            Ok(runner) => run_cmd = Some((runner, dir.clone())),
                                            Err(err) => fire_toast = Some((err, true)),
                                        }
                                    }
                                }
                            }
                        }

                        for act in &def.actions {
                            match act {
                                WidgetAction::RunCommand { label, command } => {
                                    let exp =
                                        expand_widget_vars_full(command, &tpl_ctx, &def.state_values);
                                    if act_row
                                        .small_button(format!("â–¸ {label}"))
                                        .on_hover_text(format!("Run in Built-In Terminal: {exp}"))
                                        .clicked()
                                    {
                                        run_cmd = Some((exp, active_node.full_path.clone()));
                                    }
                                }
                                WidgetAction::FocusPath { label, path } => {
                                    let exp =
                                        expand_widget_vars_full(path, &tpl_ctx, &def.state_values);
                                    if act_row
                                        .small_button(format!("Go: {label}"))
                                        .on_hover_text(format!("Focus 3D voxel: {exp}"))
                                        .clicked()
                                    {
                                        focus_target = Some(exp);
                                    }
                                }
                                WidgetAction::OpenUrl { label, url } => {
                                    if act_row
                                        .small_button(label)
                                        .on_hover_text(url)
                                        .clicked()
                                    {
                                        open_url = Some(url.clone());
                                    }
                                }
                                WidgetAction::CopyText { label, text } => {
                                    let exp =
                                        expand_widget_vars_full(text, &tpl_ctx, &def.state_values);
                                    if act_row.small_button(label).clicked() {
                                        copy_payload = Some((label.clone(), exp));
                                    }
                                }
                                WidgetAction::SetOverlay { label, mode } => {
                                    let exp =
                                        expand_widget_vars_full(mode, &tpl_ctx, &def.state_values);
                                    if act_row
                                        .small_button(label)
                                        .on_hover_text(format!("Switch VEXPL 3D VIEW -> {exp}"))
                                        .clicked()
                                    {
                                        set_overlay_mode = Some(exp);
                                    }
                                }
                                WidgetAction::SetBackdrop { label, patch } => {
                                    if act_row
                                        .small_button(label)
                                        .on_hover_text("Apply 3D Backdrop settings")
                                        .clicked()
                                    {
                                        apply_backdrop = Some(patch.clone());
                                    }
                                }
                                WidgetAction::Toast {
                                    label,
                                    message,
                                    is_alert,
                                } => {
                                    let exp =
                                        expand_widget_vars_full(message, &tpl_ctx, &def.state_values);
                                    if act_row.small_button(label).clicked() {
                                        fire_toast = Some((exp, *is_alert));
                                    }
                                }
                                WidgetAction::EmitEvent {
                                    label,
                                    event_name,
                                    payload,
                                } => {
                                    let exp =
                                        expand_widget_vars_full(payload, &tpl_ctx, &def.state_values);
                                    if act_row.small_button(label).clicked() {
                                        emit_events.push((def.id.clone(), event_name.clone(), exp));
                                    }
                                }
                            }
                        }
                    });
                }
            });
        sc.add_space(8.0);
    }

    for (wid, key, val) in control_edits {
        ui.widgets.set_widget_control_value(&wid, &key, val.clone(), &cfg_dir);
        let payload = format!(
            "{{\"widget_id\":\"{}\",\"kind\":\"control\",\"key\":\"{}\",\"value\":\"{}\"}}",
            crate::agent_bridge::json_escape(&wid),
            crate::agent_bridge::json_escape(&key),
            crate::agent_bridge::json_escape(&val),
        );
        agent_bridge.0.push_live_event("widget_interaction", payload);
    }
    for (wid, ev_name, payload_txt) in emit_events {
        let payload = format!(
            "{{\"widget_id\":\"{}\",\"kind\":\"action\",\"event\":\"{}\",\"payload\":\"{}\"}}",
            crate::agent_bridge::json_escape(&wid),
            crate::agent_bridge::json_escape(&ev_name),
            crate::agent_bridge::json_escape(&payload_txt),
        );
        agent_bridge.0.push_live_event("widget_interaction", payload);
    }
    if let Some(oid) = toggle_overlay_id {
        if let Some(w) = ui.widgets.custom_widgets.iter_mut().find(|w| w.id == oid) {
            if let Some(ref mut ov) = w.overlay {
                ov.visible = !ov.visible;
            }
        }
    }
    if let Some(mode) = set_overlay_mode {
        apply_overlay_mode_by_name(state, &mode);
    }
    if let Some(patch) = apply_backdrop {
        ui.widgets.apply_backdrop_patch(&patch, &cfg_dir);
    }
    if let Some((msg, is_alert)) = fire_toast {
        ui.push_notification(msg.clone(), is_alert);
        state.status_toast = Some((msg, now_secs, is_alert));
    }
    if let Some(id) = hide_custom_id {
        if let Some(w) = ui.widgets.custom_widgets.iter_mut().find(|w| w.id == id) {
            w.visible = false;
        }
        let _ = ui.widgets.save_library_state(&cfg_dir);
    }
    if let Some(id) = remove_custom_id {
        let _ = ui.widgets.remove_custom_widget(&id, &cfg_dir);
    }
    if let Some(mp) = edit_manifest_path {
        match fs::read_to_string(&mp) {
            Ok(content) => {
                ui.open_or_switch_ide_file(mp, content, None);
                ui.show_ide_editor = true;
            }
            Err(err) => ui.push_notification(format!("Could not open widget.toml: {err}"), true),
        }
    }
    if let Some((cmd, cwd)) = run_cmd {
        ui.drawer_open = true;
        ui.drawer_tab = DrawerTab::Terminal;
        ui.terminal.run_command(&cmd, &cwd);
    }
    if let Some(fp) = focus_target {
        let p = PathBuf::from(&fp);
        let target_norm = normalize_path_cmp(&p);
        let found = tree
            .nodes
            .iter()
            .find(|n| normalize_path_cmp(&n.full_path) == target_norm)
            .map(|n| n.id);
        if let Some(nid) = found {
            state.navigate_to(nid);
        } else {
            ui.push_notification(format!("Folder not inside active workspace: {fp}"), true);
        }
    }
    if let Some((lbl, txt)) = copy_payload {
        platform.0.copy_to_clipboard(&txt);
        ctx.copy_text(txt);
        ui.push_notification(format!("Copied ({lbl})"), false);
    }
    if let Some(url) = open_url {
        let trimmed = url.trim();
        let low = trimmed.to_ascii_lowercase();
        if low.starts_with("https://") || low.starts_with("http://") {
            ctx.open_url(egui::OpenUrl::new_tab(trimmed));
        } else {
            let msg = format!("Blocked non-HTTP(S) URL scheme in widget action: {trimmed}");
            ui.push_notification(msg.clone(), true);
            state.status_toast = Some((msg, now_secs, true));
        }
    }
}

pub(super) fn apply_overlay_mode_by_name(state: &mut VoxelWorldState, mode: &str) {
    let target = match mode.trim().to_ascii_lowercase().as_str() {
        "git" | "dirty" => crate::scene::VoxelOverlayMode::Git,
        "size" | "storage" => crate::scene::VoxelOverlayMode::Size,
        "heat" | "thermal" | "activity" => crate::scene::VoxelOverlayMode::Heat,
        _ => crate::scene::VoxelOverlayMode::Standard,
    };
    state.set_overlay_mode(target);
}

/// Renders custom floating viewport overlays (`widget.overlay`) and custom 3D voxel badges
/// (`POST /v1/hooks/voxel-badge`) for Widget API v2.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_custom_widget_overlays_and_voxel_badges(
    ctx: &egui::Context,
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    state: &VoxelWorldState,
    ui: &mut UiState,
    tree: &crate::scanner::ScannedTree,
    active_node: &crate::scanner::FolderNode,
    now_secs: f64,
) {
    // 1. Custom 3D Voxel Badges projected above their target folder voxels in VEXPL 3D mode
    if !state.projected_custom_badges.is_empty() && !state.labyrinth_3d_active {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("vexpl_custom_voxel_badges"),
        ));
        for (_bid, label, sp, rgb) in &state.projected_custom_badges {
            let [r, g, b] = *rgb;
            let gal = painter.layout_no_wrap(
                truncate_str(label, 28),
                egui::FontId::monospace(9.8),
                rgb32(*rgb),
            );
            let rect = egui::Rect::from_center_size(
                egui::pos2(sp.x, sp.y),
                egui::vec2(gal.size().x + 10.0, gal.size().y + 6.0),
            );
            painter.rect_filled(rect, 0.0, c32(8, 13, 24, 224));
            painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(1.1_f32, c32(r, g, b, 215)),
                egui::StrokeKind::Inside,
            );
            painter.galley(
                egui::pos2(rect.left() + 5.0, rect.top() + 3.0),
                gal,
                rgb32(*rgb),
            );
        }
    }

    // Expire TTL-based voxel badges cleanly
    ui.widgets
        .voxel_badges
        .retain(|b| b.expires_at.map(|exp| exp > now_secs).unwrap_or(true));

    // 2. Custom Floating Viewport Overlays (`widget.overlay` â€” hidden while 3D Labyrinth owns the viewport!)
    if state.labyrinth_3d_active {
        return;
    }
    let overlay_widgets: Vec<crate::widgets::CustomWidgetDef> = ui
        .widgets
        .custom_widgets
        .iter()
        .filter(|w| w.visible && w.overlay.as_ref().map(|o| o.visible).unwrap_or(false))
        .cloned()
        .collect();
    if overlay_widgets.is_empty() {
        return;
    }

    let cfg_dir = platform.0.config_dir();
    let screen = ctx.screen_rect();
    let left_in = if ui.drawer_open { ui.left_panel_width + 16.0 } else { 16.0 };
    let right_in = if ui.right_panel_open { ui.right_panel_width + 16.0 } else { 16.0 };
    let mut total_size_buf = String::new();
    let tpl_ctx = build_widget_tpl_ctx(state, ui, tree, active_node, &mut total_size_buf);
    let mut control_edits: Vec<(String, String, String)> = Vec::new();
    let mut overlay_pos_updates: Vec<(String, Option<[f32; 2]>)> = Vec::new();
    let mut hide_overlay_ids: Vec<String> = Vec::new();

    for (idx, def) in overlay_widgets.iter().enumerate() {
        let Some(ref ov) = def.overlay else {
            continue;
        };
        let [ar, ag, ab] = def.accent_rgb;
        let accent = rgb32(def.accent_rgb);
        let mut area = egui::Area::new(egui::Id::new(("vexpl_custom_widget_overlay", &def.id)))
            .order(egui::Order::Foreground);
        if let Some([cx, cy]) = ov.custom_pos {
            let x = cx.clamp(screen.left() + 8.0, (screen.right() - 120.0).max(screen.left() + 8.0));
            let y = cy.clamp(screen.top() + 56.0, (screen.bottom() - 80.0).max(screen.top() + 56.0));
            area = area.fixed_pos(egui::pos2(x, y));
        } else {
            let stagger = (idx as f32) * 28.0;
            let (align, off) = match ov.anchor {
                WidgetOverlayAnchor::TopLeft => (egui::Align2::LEFT_TOP, [left_in, 80.0 + stagger]),
                WidgetOverlayAnchor::TopRight => (egui::Align2::RIGHT_TOP, [-right_in, 80.0 + stagger]),
                WidgetOverlayAnchor::BottomLeft => (egui::Align2::LEFT_BOTTOM, [left_in, -(56.0 + stagger)]),
                WidgetOverlayAnchor::BottomRight => (egui::Align2::RIGHT_BOTTOM, [-right_in, -(56.0 + stagger)]),
                WidgetOverlayAnchor::CenterTop => (egui::Align2::CENTER_TOP, [0.0, 80.0 + stagger]),
                WidgetOverlayAnchor::CenterBottom => (egui::Align2::CENTER_BOTTOM, [0.0, -(56.0 + stagger)]),
            };
            area = area.anchor(align, off);
        }

        let mut drag_delta = egui::Vec2::ZERO;
        let mut reset_pos = false;
        let resp = area.show(ctx, |a| {
            egui::Frame::NONE
                .fill(c32(8, 13, 24, 232))
                .stroke(egui::Stroke::new(1.1_f32, c32(ar, ag, ab, 185)))
                .corner_radius(egui::CornerRadius::ZERO)
                .inner_margin(egui::Margin::same(8))
                .show(a, |box_ui| {
                    box_ui.set_width(ov.width);
                    box_ui.horizontal(|h| {
                        let title_txt = if ov.movable {
                            format!("â‹®â‹® {}", ov.title.to_ascii_uppercase())
                        } else {
                            ov.title.to_ascii_uppercase()
                        };
                        let lbl = h.add(
                            egui::Label::new(
                                egui::RichText::new(title_txt)
                                    .monospace()
                                    .strong()
                                    .size(9.2)
                                    .color(accent),
                            )
                            .sense(if ov.movable {
                                egui::Sense::drag()
                            } else {
                                egui::Sense::hover()
                            }),
                        );
                        if ov.movable {
                            if lbl.hovered() || lbl.dragged() {
                                ctx.set_cursor_icon(egui::CursorIcon::Grab);
                            }
                            if lbl.dragged() {
                                drag_delta += lbl.drag_delta();
                            }
                        }
                        h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                            if r.small_button("Ã—").clicked() {
                                hide_overlay_ids.push(def.id.clone());
                            }
                            if ov.movable && ov.custom_pos.is_some() && r.small_button("â†º").clicked() {
                                reset_pos = true;
                            }
                        });
                    });
                    box_ui.add_space(3.0);
                    for (k, v) in render_widget_rows_v2(
                        box_ui,
                        &def.id,
                        &ov.rows,
                        accent,
                        &tpl_ctx,
                        &def.state_values,
                    ) {
                        control_edits.push((def.id.clone(), k, v));
                    }
                });
        });

        if reset_pos {
            overlay_pos_updates.push((def.id.clone(), None));
        } else if ov.movable && drag_delta != egui::Vec2::ZERO {
            let cur = resp.response.rect.min;
            overlay_pos_updates.push((def.id.clone(), Some([cur.x + drag_delta.x, cur.y + drag_delta.y])));
        }
    }

    for (wid, pos_opt) in overlay_pos_updates {
        if let Some(w) = ui.widgets.custom_widgets.iter_mut().find(|w| w.id == wid) {
            if let Some(ref mut ov) = w.overlay {
                ov.custom_pos = pos_opt;
            }
        }
    }
    for wid in hide_overlay_ids {
        if let Some(w) = ui.widgets.custom_widgets.iter_mut().find(|w| w.id == wid) {
            if let Some(ref mut ov) = w.overlay {
                ov.visible = false;
            }
        }
    }
    for (wid, key, val) in control_edits {
        ui.widgets.set_widget_control_value(&wid, &key, val.clone(), &cfg_dir);
        let payload = format!(
            "{{\"widget_id\":\"{}\",\"kind\":\"control\",\"key\":\"{}\",\"value\":\"{}\"}}",
            crate::agent_bridge::json_escape(&wid),
            crate::agent_bridge::json_escape(&key),
            crate::agent_bridge::json_escape(&val),
        );
        agent_bridge.0.push_live_event("widget_interaction", payload);
    }
}

fn render_backdrop_customizer_body(
    card: &mut egui::Ui,
    platform: &PlatformHandle,
    ui: &mut UiState,
    cfg_dir: &Path,
) {
    let mut changed = false;

    // Mode switcher: Grid | Wallpaper | Solid
    card.horizontal(|r| {
        for mode in [BackdropMode::Grid, BackdropMode::Wallpaper, BackdropMode::Solid] {
            let active = ui.widgets.backdrop.mode == mode;
            if r.selectable_label(active, mode.label()).clicked() && !active {
                ui.widgets.backdrop.mode = mode;
                changed = true;
            }
        }
    });
    card.add_space(4.0);

    match ui.widgets.backdrop.mode {
        BackdropMode::Grid => {
            // Presets
            card.horizontal_wrapped(|r| {
                r.label(
                    egui::RichText::new("Preset:")
                        .size(10.0)
                        .color(c32(148, 163, 184, 255)),
                );
                for &(name, gcol, op, bg) in GRID_PRESETS {
                    if r.small_button(name).clicked() {
                        ui.widgets.backdrop.grid_visible = true;
                        ui.widgets.backdrop.grid_color = gcol;
                        ui.widgets.backdrop.grid_opacity = op;
                        ui.widgets.backdrop.bg_color = bg;
                        changed = true;
                    }
                }
            });
            card.add_space(3.0);

            if card
                .checkbox(&mut ui.widgets.backdrop.grid_visible, "Show Architectural Grid")
                .changed()
            {
                changed = true;
            }

            card.horizontal(|r| {
                r.label(egui::RichText::new("Grid:").size(10.5).color(c32(180, 195, 215, 255)));
                if r.color_edit_button_srgb(&mut ui.widgets.backdrop.grid_color)
                    .changed()
                {
                    changed = true;
                }
                r.add_space(8.0);
                r.label(egui::RichText::new("Backdrop:").size(10.5).color(c32(180, 195, 215, 255)));
                if r.color_edit_button_srgb(&mut ui.widgets.backdrop.bg_color)
                    .changed()
                {
                    changed = true;
                }
            });

            if card
                .add(
                    egui::Slider::new(&mut ui.widgets.backdrop.grid_opacity, 0.04..=0.85)
                        .text("Opacity")
                        .fixed_decimals(2),
                )
                .changed()
            {
                changed = true;
            }
            if card
                .add(
                    egui::Slider::new(&mut ui.widgets.backdrop.grid_spacing, 0.9..=3.6)
                        .text("Spacing")
                        .fixed_decimals(2),
                )
                .changed()
            {
                changed = true;
            }
            if card
                .add(
                    egui::Slider::new(&mut ui.widgets.backdrop.grid_thickness, 0.008..=0.048)
                        .text("Line Width")
                        .fixed_decimals(3),
                )
                .changed()
            {
                changed = true;
            }
        }
        BackdropMode::Wallpaper => {
            card.label(
                egui::RichText::new(format!(
                    "Recommended: landscape >= {:.2}:1, min {}x{} (.png / .jpg / .webp)",
                    MIN_RECOMMENDED_WALLPAPER_RATIO,
                    MIN_RECOMMENDED_WALLPAPER_WIDTH,
                    MIN_RECOMMENDED_WALLPAPER_HEIGHT
                ))
                .size(9.5)
                .color(c32(148, 163, 184, 255)),
            );
            card.add_space(4.0);
            card.horizontal(|r| {
                if r.small_button("Browse Imageâ€¦").clicked() {
                    let init_dir = ui
                        .widgets
                        .backdrop
                        .wallpaper_path
                        .as_ref()
                        .and_then(|p| p.parent().map(|pp| pp.to_path_buf()))
                        .or_else(|| Some(platform.0.default_root()));
                    spawn_file_picker_async(
                        "Select VEXPL Wallpaper Image",
                        "Images",
                        &["png", "jpg", "jpeg", "webp", "bmp"],
                        init_dir,
                        ui.wallpaper_picker_tx.clone(),
                    );
                }
                if ui.widgets.backdrop.wallpaper_path.is_some() && r.small_button("Clear").clicked() {
                    ui.widgets.backdrop.wallpaper_path = None;
                    ui.widgets.backdrop.wallpaper_warning_dismissed = false;
                    ui.widget_wallpaper_input.clear();
                    ui.widgets.wallpaper_validation = None;
                    changed = true;
                }
            });
            card.add_space(3.0);
            card.horizontal(|r| {
                let resp = r.add(
                    egui::TextEdit::singleline(&mut ui.widget_wallpaper_input)
                        .desired_width((r.available_width() - 56.0).max(90.0))
                        .hint_text("Path to wallpaper imageâ€¦"),
                );
                let apply_enter = resp.lost_focus() && r.input(|i| i.key_pressed(egui::Key::Enter));
                if r.small_button("Apply").clicked() || apply_enter {
                    let trimmed = ui.widget_wallpaper_input.trim().trim_matches('"').to_string();
                    if !trimmed.is_empty() {
                        apply_wallpaper_path(ui, cfg_dir, PathBuf::from(trimmed));
                    }
                }
            });

            if let Some(ref val_res) = ui.widgets.wallpaper_validation {
                card.add_space(4.0);
                match val_res {
                    Ok(v) if v.is_ideal() => {
                        card.label(
                            egui::RichText::new(format!("âœ“ {} â€” Optimal landscape ratio", v.ratio_summary()))
                                .monospace()
                                .size(9.5)
                                .color(c32(127, 227, 181, 255)),
                        );
                    }
                    Ok(v) => {
                        if ui.widgets.backdrop.wallpaper_warning_dismissed {
                            let tip = v.warnings.join("\n");
                            card.label(
                                egui::RichText::new(v.ratio_summary())
                                    .monospace()
                                    .size(9.5)
                                    .color(c32(148, 163, 184, 255)),
                            )
                            .on_hover_text(tip);
                        } else {
                            let mut dismiss_clicked = false;
                            egui::Frame::NONE
                                .fill(c32(48, 32, 10, 180))
                                .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 160)))
                                .inner_margin(egui::Margin::same(6))
                                .show(card, |w| {
                                    w.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new(format!("! {}", v.ratio_summary()))
                                                .monospace()
                                                .size(9.5)
                                                .strong()
                                                .color(c32(251, 191, 36, 255)),
                                        );
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("Ã—")
                                                    .on_hover_text("Dismiss warning for this wallpaper")
                                                    .clicked()
                                                {
                                                    dismiss_clicked = true;
                                                }
                                            },
                                        );
                                    });
                                    for warn in &v.warnings {
                                        w.label(
                                            egui::RichText::new(warn)
                                                .size(9.5)
                                                .color(c32(254, 240, 199, 255)),
                                        );
                                    }
                                });
                            if dismiss_clicked {
                                ui.widgets.backdrop.wallpaper_warning_dismissed = true;
                                let _ = ui.widgets.backdrop.save(cfg_dir);
                            }
                        }
                    }
                    Err(err) => {
                        card.label(
                            egui::RichText::new(format!("! {err}"))
                                .size(9.5)
                                .color(c32(248, 113, 113, 255)),
                        );
                    }
                }
            }

            card.add_space(4.0);
            card.horizontal_wrapped(|r| {
                r.label(egui::RichText::new("Fit:").size(10.0).color(c32(148, 163, 184, 255)));
                for fit in [WallpaperFit::Cover, WallpaperFit::Contain, WallpaperFit::Fill] {
                    let short = match fit {
                        WallpaperFit::Cover => "Cover",
                        WallpaperFit::Contain => "Contain",
                        WallpaperFit::Fill => "Fill",
                    };
                    if r.selectable_label(ui.widgets.backdrop.wallpaper_fit == fit, short)
                        .on_hover_text(fit.label())
                        .clicked()
                    {
                        ui.widgets.backdrop.wallpaper_fit = fit;
                        changed = true;
                    }
                }
            });

            if card
                .add(
                    egui::Slider::new(&mut ui.widgets.backdrop.wallpaper_dim, 0.0..=0.85)
                        .text("Dim")
                        .fixed_decimals(2),
                )
                .on_hover_text("Darkens the wallpaper so 3D voxels and glass pipes stay crisp")
                .changed()
            {
                changed = true;
            }
            if card
                .checkbox(
                    &mut ui.widgets.backdrop.wallpaper_grid_overlay,
                    "Layer Grid Over Wallpaper",
                )
                .changed()
            {
                changed = true;
            }
            if ui.widgets.backdrop.wallpaper_fit == WallpaperFit::Cover
                && card
                    .checkbox(
                        &mut ui.widgets.backdrop.wallpaper_parallax,
                        "Subtle Pan Parallax",
                    )
                    .changed()
            {
                changed = true;
            }
        }
        BackdropMode::Solid => {
            card.horizontal(|r| {
                r.label(
                    egui::RichText::new("Backdrop Color:")
                        .size(10.5)
                        .color(c32(180, 195, 215, 255)),
                );
                if r.color_edit_button_srgb(&mut ui.widgets.backdrop.bg_color)
                    .changed()
                {
                    changed = true;
                }
            });
            card.add_space(3.0);
            card.horizontal_wrapped(|r| {
                for &(name, rgb) in &[
                    ("Studio", [8, 12, 20]),
                    ("Obsidian", [12, 12, 16]),
                    ("Deep Slate", [15, 23, 36]),
                    ("Void", [3, 4, 7]),
                ] {
                    if r.small_button(name).clicked() {
                        ui.widgets.backdrop.bg_color = rgb;
                        changed = true;
                    }
                }
            });
        }
    }

    card.add_space(4.0);
    card.horizontal(|r| {
        if r.small_button("Reset Default")
            .on_hover_text("Restore VEXPL's default dark architectural grid")
            .clicked()
        {
            ui.widgets.backdrop.reset_to_default();
            ui.widget_wallpaper_input.clear();
            ui.widgets.wallpaper_validation = None;
            let _ = ui.widgets.backdrop.save(cfg_dir);
        }
        r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
            rr.label(
                egui::RichText::new(format_rgb_hex(ui.widgets.backdrop.bg_color))
                    .monospace()
                    .size(9.5)
                    .color(c32(100, 116, 139, 255)),
            );
        });
    });

    if changed {
        ui.widgets.backdrop.bump();
        let _ = ui.widgets.backdrop.save(cfg_dir);
    }
}

fn render_storage_meter_body(
    card: &mut egui::Ui,
    state: &mut VoxelWorldState,
    tree: &crate::scanner::ScannedTree,
    active_node: &crate::scanner::FolderNode,
) {
    let root = tree.root();
    let total_bytes = root.total_bytes.max(1);
    let active_pct = (active_node.total_bytes as f64 / total_bytes as f64 * 100.0).clamp(0.0, 100.0);

    card.horizontal(|r| {
        r.label(
            egui::RichText::new(format!(
                "{} Â· {} folders Â· {} files",
                format_bytes(root.total_bytes),
                format_number(tree.nodes.len() as u64),
                format_number(root.total_file_count)
            ))
            .monospace()
            .size(9.5)
            .color(c32(148, 163, 184, 255)),
        );
    });
    card.add_space(4.0);
    card.horizontal(|r| {
        r.label(
            egui::RichText::new(format!("Focused: {}", truncate_str(&active_node.name, 18)))
                .size(10.5)
                .color(c32(226, 232, 240, 255)),
        );
        r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
            rr.label(
                egui::RichText::new(format!("{} ({:.1}%)", format_bytes(active_node.total_bytes), active_pct))
                    .monospace()
                    .size(9.5)
                    .color(c32(127, 227, 181, 255)),
            );
        });
    });
    let (rect, _) = card.allocate_exact_size(
        egui::vec2(card.available_width().max(80.0), 6.0),
        egui::Sense::hover(),
    );
    card.painter().rect_filled(rect, 0.0, c32(22, 33, 52, 255));
    let fill = egui::Rect::from_min_size(
        rect.min,
        egui::vec2(rect.width() * (active_pct as f32 / 100.0), rect.height()),
    );
    card.painter().rect_filled(fill, 0.0, c32(127, 227, 181, 255));

    // Top 4 largest children of focused voxel (or root if leaf)
    let source_children = if !active_node.children.is_empty() {
        &active_node.children
    } else {
        &root.children
    };
    let mut ranked: Vec<(NodeId, &str, u64)> = source_children
        .iter()
        .filter_map(|&cid| tree.nodes.get(cid).map(|n| (cid, n.name.as_str(), n.total_bytes)))
        .collect();
    ranked.sort_by(|a, b| b.2.cmp(&a.2));
    if !ranked.is_empty() {
        card.add_space(5.0);
        for (cid, cname, bytes) in ranked.into_iter().take(4) {
            card.horizontal(|r| {
                if r.small_button("Go").clicked() {
                    state.navigate_to(cid);
                }
                r.label(
                    egui::RichText::new(truncate_str(cname, 16))
                        .size(10.0)
                        .color(c32(203, 213, 225, 255)),
                );
                r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                    rr.label(
                        egui::RichText::new(format_bytes(bytes))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });
            });
        }
    }
}

fn render_quick_scripts_body(
    card: &mut egui::Ui,
    ui: &mut UiState,
    tree: &crate::scanner::ScannedTree,
    active_node: &crate::scanner::FolderNode,
    cfg_dir: &Path,
) {
    // 1. User-Pinned Custom Commands (Global or Scoped to this Workspace)
    let root_norm = normalize_path_cmp(&tree.root_path);
    let visible_pinned: Vec<(usize, String, String, bool)> = ui
        .widgets
        .pinned_commands
        .iter()
        .enumerate()
        .filter(|(_, p)| match &p.scope_root {
            None => true,
            Some(sr) => normalize_path_cmp(sr) == root_norm,
        })
        .map(|(idx, p)| (idx, p.label.clone(), p.command.clone(), p.scope_root.is_some()))
        .collect();

    card.horizontal(|h| {
        h.label(
            egui::RichText::new("PINNED & DETECTED COMMANDS")
                .monospace()
                .size(9.0)
                .color(c32(148, 163, 184, 255)),
        );
        h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
            let add_lbl = if ui.show_quick_cmd_form { "Close" } else { "+ Add" };
            if r.small_button(add_lbl)
                .on_hover_text("Pin a custom command (supports {root}, {folder}, {name})")
                .clicked()
            {
                ui.show_quick_cmd_form = !ui.show_quick_cmd_form;
            }
        });
    });

    if ui.show_quick_cmd_form {
        card.add_space(3.0);
        egui::Frame::NONE
            .fill(c32(14, 22, 36, 235))
            .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 120)))
            .inner_margin(egui::Margin::same(6))
            .show(card, |f| {
                let form_w = f.available_width().max(120.0);
                f.horizontal(|r| {
                    r.add(
                        egui::TextEdit::singleline(&mut ui.quick_cmd_label_input)
                            .desired_width(form_w)
                            .hint_text("Label (e.g. Dev Server)"),
                    );
                });
                f.add_space(3.0);
                let resp = f.add(
                    egui::TextEdit::singleline(&mut ui.quick_cmd_input)
                        .desired_width(form_w)
                        .hint_text("Command (e.g. docker ps, {folder})"),
                );
                let enter = resp.lost_focus() && f.input(|i| i.key_pressed(egui::Key::Enter));
                f.add_space(3.0);
                f.horizontal(|r| {
                    r.checkbox(&mut ui.quick_cmd_workspace_only, "This workspace only");
                    r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                        if (rr.small_button("Save").clicked() || enter)
                            && !ui.quick_cmd_input.trim().is_empty()
                        {
                            let scope = if ui.quick_cmd_workspace_only {
                                Some(tree.root_path.clone())
                            } else {
                                None
                            };
                            let lbl = ui.quick_cmd_label_input.clone();
                            let cmd = ui.quick_cmd_input.clone();
                            ui.widgets.add_pinned_command(lbl, cmd, scope, cfg_dir);
                            ui.quick_cmd_label_input.clear();
                            ui.quick_cmd_input.clear();
                            ui.show_quick_cmd_form = false;
                        }
                    });
                });
            });
    }

    let mut remove_pinned_idx: Option<usize> = None;
    let mut run_req: Option<(String, PathBuf)> = None;

    if !visible_pinned.is_empty() {
        card.add_space(4.0);
        for (idx, lbl, raw_cmd, is_ws) in visible_pinned {
            let expanded = expand_widget_vars(
                &raw_cmd,
                &tree.root_path,
                &active_node.full_path,
                &active_node.name,
            );
            let scope_tag = if is_ws { "WS" } else { "ALL" };
            card.horizontal(|r| {
                if r.add(
                    egui::Button::new(
                        egui::RichText::new(format!("â–¸ [{scope_tag}] {lbl}"))
                            .monospace()
                            .size(9.5)
                            .color(c32(251, 191, 36, 255)),
                    )
                    .small()
                    .fill(c32(30, 26, 14, 210))
                    .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 120))),
                )
                .on_hover_text(format!("Run `{expanded}` in {}", active_node.full_path.display()))
                .clicked()
                {
                    run_req = Some((expanded, active_node.full_path.clone()));
                }
                r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                    if rr
                        .small_button("Ã—")
                        .on_hover_text("Remove pinned command")
                        .clicked()
                    {
                        remove_pinned_idx = Some(idx);
                    }
                });
            });
        }
    }

    // 2. Auto-Detected Ecosystem & Folder Scripts (cached per folder â€” zero per-frame disk scans!)
    ui.terminal
        .refresh_detected_commands(&active_node.full_path, &tree.root_path);
    let scripts = ui.terminal.detected_commands.clone();
    if !scripts.is_empty() {
        card.add_space(4.0);
        card.horizontal_wrapped(|r| {
            r.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for item in scripts.into_iter().take(10) {
                let target_cwd = item.cwd.unwrap_or_else(|| active_node.full_path.clone());
                let cmd = item.command;
                let btn = egui::Button::new(
                    egui::RichText::new(format!("[{}] {}", item.badge, item.label))
                        .monospace()
                        .size(9.2)
                        .color(rgb32(item.rgb)),
                )
                .small()
                .fill(c32(15, 23, 38, 220))
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    c32(item.rgb[0], item.rgb[1], item.rgb[2], 105),
                ));
                if r.add(btn)
                    .on_hover_text(format!("Run `{cmd}`\nFolder: {}", target_cwd.display()))
                    .clicked()
                {
                    run_req = Some((cmd, target_cwd));
                }
            }
        });
    }

    if let Some(idx) = remove_pinned_idx {
        ui.widgets.remove_pinned_command(idx, cfg_dir);
    }
    if let Some((cmd, cwd)) = run_req {
        ui.drawer_open = true;
        ui.drawer_tab = DrawerTab::Terminal;
        ui.terminal.run_command(&cmd, &cwd);
    }
}

fn render_session_pulse_body(
    card: &mut egui::Ui,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    active_node: &crate::scanner::FolderNode,
    now_secs: f64,
) {
    let total_secs = now_secs.max(0.0) as u64;
    let mins = (total_secs / 60) % 60;
    let hrs = total_secs / 3600;
    let secs = total_secs % 60;
    let uptime = if hrs > 0 {
        format!("{hrs:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    };

    let c = &state.telemetry_counters;
    let total_events = c.created + c.modified + c.removed + c.reads + c.searches + c.perms;
    let writes = c.created + c.modified;
    let active_pulses = state.active_callouts.len() + state.active_agent_nodes.len();
    let has_alerts = c.alerts > 0;

    // 1. Live Heartbeat Header + Uptime + Rate
    let (status_txt, status_col) = if has_alerts {
        ("â— NOTICE", c32(251, 191, 36, 255))
    } else if active_pulses > 0 || !state.active_agent_nodes.is_empty() {
        ("â— ACTIVE", c32(127, 227, 181, 255))
    } else {
        ("â— READY", c32(56, 189, 248, 255))
    };
    let ev_per_min = if now_secs >= 10.0 {
        (total_events as f64 / (now_secs / 60.0)).min(999.9)
    } else {
        total_events as f64
    };

    card.horizontal(|r| {
        r.label(
            egui::RichText::new(status_txt)
                .monospace()
                .strong()
                .size(9.8)
                .color(status_col),
        );
        r.label(
            egui::RichText::new(format!("up {uptime}"))
                .monospace()
                .size(9.5)
                .color(c32(203, 213, 225, 255)),
        );
        r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
            rr.label(
                egui::RichText::new(format!("{:.1}/min Â· {} ev", ev_per_min, total_events))
                    .monospace()
                    .size(9.2)
                    .color(c32(148, 163, 184, 255)),
            );
        });
    });

    card.add_space(4.0);

    // 2. Real 24-Slot Live Telemetry Activity Sparkline (sharp 90Â° bars colored by event kind)
    let bar_w = card.available_width().max(120.0);
    let (rect, _) = card.allocate_exact_size(egui::vec2(bar_w, 24.0), egui::Sense::hover());
    let painter = card.painter();
    painter.rect_filled(rect, 0.0, c32(7, 12, 22, 235));
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0_f32, c32(56, 189, 248, 55)),
        egui::StrokeKind::Inside,
    );

    let slots = 24usize;
    let slot_w = (rect.width() - 6.0) / slots as f32;
    let baseline_y = rect.bottom() - 3.0;
    let max_bar_h = (rect.height() - 6.0).max(4.0);
    let recent_count = state.telemetry_lines.len().min(slots);

    for i in 0..slots {
        let x0 = rect.left() + 3.0 + i as f32 * slot_w;
        let x1 = (x0 + slot_w - 1.5).max(x0 + 1.0);
        // Rightmost slot is newest telemetry event
        let dist_from_right = slots - 1 - i;
        if dist_from_right < recent_count {
            if let Some(ev) = state.telemetry_lines.get(dist_from_right) {
                let (h_frac, col) = if ev.is_alert {
                    (1.0_f32, c32(248, 113, 113, 245))
                } else {
                    match ev.kind {
                        ActivityKind::Created => (0.85, c32(52, 211, 153, 235)),
                        ActivityKind::Modified => (0.92, c32(251, 191, 36, 235)),
                        ActivityKind::Removed => (0.95, c32(248, 113, 113, 235)),
                        ActivityKind::Search => (0.72, c32(192, 132, 252, 235)),
                        ActivityKind::Read => (0.55, c32(56, 189, 248, 220)),
                        ActivityKind::Rename | ActivityKind::Permission => {
                            (0.75, c32(244, 114, 182, 235))
                        }
                        ActivityKind::Agent => (0.82, rgb32(ev.actor_rgb)),
                    }
                };
                let bh = (max_bar_h * h_frac).max(3.0);
                let bar = egui::Rect::from_min_max(
                    egui::pos2(x0, baseline_y - bh),
                    egui::pos2(x1, baseline_y),
                );
                painter.rect_filled(bar, 0.0, col);
                continue;
            }
        }
        // Subtle idle heartbeat tick
        let wave = ((now_secs * 2.2 + i as f64 * 0.45).sin() * 0.5 + 0.5) as f32;
        let idle_h = 2.0 + wave * 2.5;
        let bar = egui::Rect::from_min_max(
            egui::pos2(x0, baseline_y - idle_h),
            egui::pos2(x1, baseline_y),
        );
        painter.rect_filled(bar, 0.0, c32(30, 48, 74, 160));
    }

    card.add_space(4.0);

    // 3. Structured Activity Counter Strip
    card.horizontal_wrapped(|r| {
        r.spacing_mut().item_spacing = egui::vec2(7.0, 2.0);
        r.label(
            egui::RichText::new(format!("W:{writes}"))
                .monospace()
                .size(9.5)
                .color(c32(251, 191, 36, 255)),
        )
        .on_hover_text(format!("Created: {} Â· Modified: {}", c.created, c.modified));
        r.label(
            egui::RichText::new(format!("R:{}", c.reads))
                .monospace()
                .size(9.5)
                .color(c32(56, 189, 248, 255)),
        )
        .on_hover_text("Read events");
        r.label(
            egui::RichText::new(format!("S:{}", c.searches))
                .monospace()
                .size(9.5)
                .color(c32(192, 132, 252, 255)),
        )
        .on_hover_text("AI & workspace search events");
        r.label(
            egui::RichText::new(format!("D:{}", c.removed))
                .monospace()
                .size(9.5)
                .color(c32(248, 113, 113, 255)),
        )
        .on_hover_text("Deleted items");
        if c.alerts > 0 {
            if r.add(
                egui::Button::new(
                    egui::RichText::new(format!("WD:{}", c.alerts))
                        .monospace()
                        .strong()
                        .size(9.2)
                        .color(c32(254, 240, 199, 255)),
                )
                .small()
                .fill(c32(92, 58, 12, 185))
                .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 190))),
            )
            .on_hover_text("Open Watchdog Manager")
            .clicked()
            {
                ui.show_watchdog_manager = true;
            }
        }
    });

    // 4. Connected & Active Agent Callsign Badges (click an active agent to jump to its voxel!)
    if !ui.registered_agents.is_empty() || !state.active_agent_nodes.is_empty() {
        card.add_space(3.0);
        let mut jump_node: Option<NodeId> = None;
        card.horizontal_wrapped(|r| {
            r.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
            r.label(
                egui::RichText::new("Agents:")
                    .size(9.5)
                    .color(c32(148, 163, 184, 255)),
            );
            for ag in ui.registered_agents.iter().take(6) {
                let (rgb, cs, _) = crate::scene::agent_identity_color_and_callsign(&ag.name);
                let live_node = state
                    .active_agent_nodes
                    .values()
                    .find(|(_, live_cs, _, _)| live_cs == &cs)
                    .map(|(nid, _, _, _)| *nid);
                let is_hot = live_node.is_some();
                let btn = egui::Button::new(
                    egui::RichText::new(format!("[{cs}]"))
                        .monospace()
                        .strong()
                        .size(9.0)
                        .color(rgb32(rgb)),
                )
                .small()
                .fill(if is_hot {
                    c32(rgb[0] / 4, rgb[1] / 4, rgb[2] / 4, 230)
                } else {
                    c32(15, 23, 38, 210)
                })
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    c32(rgb[0], rgb[1], rgb[2], if is_hot { 220 } else { 95 }),
                ));
                let tip = if is_hot {
                    format!("{} (active now â€” click to jump to voxel)", ag.name)
                } else {
                    format!("{} (connected)", ag.name)
                };
                if r.add(btn).on_hover_text(tip).clicked() {
                    if let Some(nid) = live_node {
                        jump_node = Some(nid);
                    } else {
                        ui.drawer_open = true;
                        ui.drawer_tab = DrawerTab::AiHub;
                    }
                }
            }
        });
        if let Some(nid) = jump_node {
            state.navigate_to(nid);
        }
    }

    // 5. Latest Event Ticker with 1-Click Go
    if let Some(latest) = state.telemetry_lines.front().cloned() {
        card.add_space(4.0);
        card.horizontal(|r| {
            r.label(
                egui::RichText::new(format!("[{}]", latest.callsign))
                    .monospace()
                    .strong()
                    .size(9.2)
                    .color(rgb32(latest.actor_rgb)),
            );
            r.label(
                egui::RichText::new(truncate_str(&latest.file_label, 20))
                    .monospace()
                    .size(9.2)
                    .color(c32(226, 232, 240, 255)),
            )
            .on_hover_text(format!("{} Â· {} Â· {}", latest.time_str, latest.actor, latest.full_path.display()));
            r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                if let Some(nid) = latest.node_id {
                    if rr.small_button("Go").on_hover_text("Jump to last active voxel").clicked() {
                        state.navigate_to(nid);
                    }
                }
            });
        });
    }

    // 6. Compact Workspace / Git / Console Footer
    card.add_space(4.0);
    card.horizontal(|r| {
        if let Some(ref gi) = ui.git_info {
            let dirty = gi.changed_files.len();
            let mut gtxt = format!("git:{}", truncate_str(&gi.branch, 12));
            if gi.ahead > 0 || gi.behind > 0 {
                gtxt.push_str(&format!(" â†‘{}â†“{}", gi.ahead, gi.behind));
            }
            if dirty > 0 {
                gtxt.push_str(&format!(" ({dirty})"));
            }
            if r.selectable_label(
                false,
                egui::RichText::new(gtxt)
                    .monospace()
                    .size(9.2)
                    .color(if dirty == 0 {
                        c32(127, 227, 181, 255)
                    } else {
                        c32(251, 191, 36, 255)
                    }),
            )
            .on_hover_text("Open Git & Branch panel")
            .clicked()
            {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Git;
            }
        } else {
            r.label(
                egui::RichText::new(format!("Depth L{}", active_node.depth))
                    .monospace()
                    .size(9.2)
                    .color(c32(148, 163, 184, 255)),
            );
        }
        r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
            if rr
                .small_button("Console")
                .on_hover_text("Toggle Live Telemetry Console (Alt+L)")
                .clicked()
            {
                ui.show_telemetry_terminal = !ui.show_telemetry_terminal;
            }
        });
    });
}

/// Modal manager for VEXPL's Widget Library, Installed Widgets, Starter Template Generator,
/// Folder/ZIP Importer, and Local HTTP Widget Bridge API.
pub(super) fn render_widget_library_modal(
    ctx: &egui::Context,
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    ui: &mut UiState,
) {
    if !ui.show_widget_library {
        return;
    }
    let cfg_dir = platform.0.config_dir();
    let bridge_port = agent_bridge.0.port;
    let mut open = ui.show_widget_library;

    egui::Window::new("Widget Library & Custom Widgets")
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(660.0)
        .default_height(520.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            egui::Frame::NONE
                .fill(c32(10, 16, 27, 250))
                .stroke(egui::Stroke::new(1.2_f32, c32(56, 189, 248, 165)))
                .corner_radius(egui::CornerRadius::ZERO)
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |w| {
            w.label(
                egui::RichText::new(
                    "Install optional built-in widgets, import community widget folders or .zip/.vexplwidget packs, or scaffold a custom widget template.",
                )
                .size(11.0)
                .color(c32(160, 178, 200, 255)),
            );
            w.add_space(8.0);

            // Tabs
            w.horizontal(|t| {
                if t.selectable_label(ui.widget_library_tab == 0, "â–  Optional Library")
                    .clicked()
                {
                    ui.widget_library_tab = 0;
                }
                if t.selectable_label(
                    ui.widget_library_tab == 1,
                    format!("â–  Installed ({})", ui.widgets.total_installed_count()),
                )
                .clicked()
                {
                    ui.widget_library_tab = 1;
                }
                if t.selectable_label(ui.widget_library_tab == 2, "+ Create & Import")
                    .clicked()
                {
                    ui.widget_library_tab = 2;
                }
                t.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                    if r.small_button("â†» Reload")
                        .on_hover_text("Reload widget.toml files from disk")
                        .clicked()
                    {
                        ui.widgets.reload_disk_widgets(&cfg_dir);
                        ui.push_notification("Reloaded custom widgets from disk", false);
                    }
                    if r.small_button("Widgets Folder")
                        .on_hover_text("Open <config_dir>/widgets in OS file manager")
                        .clicked()
                    {
                        let dir = widgets_root_dir(&cfg_dir);
                        let _ = fs::create_dir_all(&dir);
                        platform.0.open_in_file_manager(&dir);
                    }
                });
            });
            w.separator();

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(w, |sc| match ui.widget_library_tab {
                    0 => render_library_catalog_tab(sc, ui, &cfg_dir),
                    1 => render_installed_widgets_tab(sc, platform, ui, &cfg_dir),
                    _ => render_create_and_import_tab(ctx, sc, platform, ui, &cfg_dir, bridge_port),
                });
        });

    ui.show_widget_library = open;
}

fn render_library_catalog_tab(sc: &mut egui::Ui, ui: &mut UiState, cfg_dir: &Path) {
    sc.label(
        egui::RichText::new("Optional widgets are off by default so VEXPL stays clean. Install any card you want and remove it anytime.")
            .size(10.5)
            .color(c32(148, 163, 184, 255)),
    );
    sc.add_space(8.0);

    for &kind in ALL_OPTIONAL_WIDGETS {
        let installed = ui.widgets.is_optional_installed(kind);
        let [ar, ag, ab] = kind.accent_rgb();
        egui::Frame::NONE
            .fill(c32(14, 22, 36, 235))
            .stroke(egui::Stroke::new(
                1.0_f32,
                if installed {
                    c32(ar, ag, ab, 175)
                } else {
                    c32(148, 163, 184, 55)
                },
            ))
            .corner_radius(egui::CornerRadius::ZERO)
            .inner_margin(egui::Margin::same(10))
            .show(sc, |card| {
                card.horizontal(|h| {
                    h.label(
                        egui::RichText::new(format!("â–  {}", kind.name()))
                            .strong()
                            .size(12.5)
                            .color(rgb32(kind.accent_rgb())),
                    );
                    h.label(
                        egui::RichText::new(format!("[{}]", kind.category()))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                    if installed {
                        h.label(
                            egui::RichText::new("âœ“ Installed")
                                .monospace()
                                .size(9.5)
                                .color(c32(127, 227, 181, 255)),
                        );
                    }
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if installed {
                            if r.button("Uninstall").clicked() {
                                ui.widgets.uninstall_optional(kind, cfg_dir);
                                ui.push_notification(
                                    format!("Removed optional widget: {}", kind.name()),
                                    false,
                                );
                            }
                        } else if r
                            .add(
                                egui::Button::new("+ Install")
                                    .fill(c32(ar / 4, ag / 4, ab / 4, 220))
                                    .stroke(egui::Stroke::new(1.0_f32, rgb32(kind.accent_rgb()))),
                            )
                            .clicked()
                        {
                            ui.widgets.install_optional(kind, cfg_dir);
                            ui.right_panel_open = true;
                            ui.push_notification(
                                format!("Installed '{}' in Right Widgets Panel", kind.name()),
                                false,
                            );
                        }
                    });
                });
                card.add_space(4.0);
                card.label(
                    egui::RichText::new(kind.description())
                        .size(10.5)
                        .color(c32(203, 213, 225, 255)),
                );
            });
        sc.add_space(8.0);
    }
}

fn render_installed_widgets_tab(
    sc: &mut egui::Ui,
    platform: &PlatformHandle,
    ui: &mut UiState,
    cfg_dir: &Path,
) {
    if ui.widgets.total_installed_count() == 0 {
        sc.add_space(12.0);
        sc.label(
            egui::RichText::new("No optional or custom widgets installed yet.")
                .size(11.5)
                .color(c32(148, 163, 184, 255)),
        );
        sc.label(
            egui::RichText::new("Browse 'Optional Library' to add Background Grid & Wallpaper, or open '+ Create & Import' to make your own.")
                .size(10.5)
                .color(c32(120, 140, 168, 255)),
        );
        return;
    }

    let opt_installed = ui.widgets.installed_optional.clone();
    if !opt_installed.is_empty() {
        sc.label(
            egui::RichText::new("OPTIONAL LIBRARY WIDGETS")
                .monospace()
                .size(10.0)
                .color(c32(56, 189, 248, 255)),
        );
        sc.add_space(4.0);
        for kind in opt_installed {
            let visible = !ui.widgets.hidden_optional.contains(&kind);
            egui::Frame::NONE
                .fill(c32(14, 22, 36, 220))
                .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 55)))
                .inner_margin(egui::Margin::same(8))
                .show(sc, |card| {
                    card.horizontal(|h| {
                        h.label(
                            egui::RichText::new(kind.name())
                                .strong()
                                .size(11.5)
                                .color(rgb32(kind.accent_rgb())),
                        );
                        h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                            if r.small_button("Uninstall").clicked() {
                                ui.widgets.uninstall_optional(kind, cfg_dir);
                                ui.push_notification(
                                    format!("Uninstalled {}", kind.name()),
                                    false,
                                );
                            }
                            let vis_lbl = if visible { "Hide" } else { "Show" };
                            if r.small_button(vis_lbl).clicked() {
                                if visible {
                                    ui.widgets.hidden_optional.insert(kind);
                                } else {
                                    ui.widgets.hidden_optional.remove(&kind);
                                    ui.right_panel_open = true;
                                }
                                let _ = ui.widgets.save_library_state(cfg_dir);
                            }
                        });
                    });
                });
            sc.add_space(6.0);
        }
    }

    let custom_list = ui.widgets.custom_widgets.clone();
    if !custom_list.is_empty() {
        sc.add_space(6.0);
        sc.label(
            egui::RichText::new("CUSTOM & LIVE BRIDGE WIDGETS")
                .monospace()
                .size(10.0)
                .color(c32(127, 227, 181, 255)),
        );
        sc.add_space(4.0);
        for def in custom_list {
            egui::Frame::NONE
                .fill(c32(14, 22, 36, 220))
                .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 55)))
                .inner_margin(egui::Margin::same(8))
                .show(sc, |card| {
                    card.horizontal(|h| {
                        h.label(
                            egui::RichText::new(format!("{} v{}", def.name, def.version))
                                .strong()
                                .size(11.5)
                                .color(rgb32(def.accent_rgb)),
                        );
                        let src_tag = match def.source {
                            CustomWidgetSource::Disk(_) => "Disk (widget.toml)",
                            CustomWidgetSource::LiveApi => "Live HTTP API",
                        };
                        h.label(
                            egui::RichText::new(format!("Â· {} Â· {}", def.author, src_tag))
                                .monospace()
                                .size(9.5)
                                .color(c32(148, 163, 184, 255)),
                        );
                        h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                            if r.small_button("Uninstall").clicked() {
                                match ui.widgets.remove_custom_widget(&def.id, cfg_dir) {
                                    Ok(()) => ui.push_notification(
                                        format!("Removed custom widget '{}'", def.name),
                                        false,
                                    ),
                                    Err(err) => ui.push_notification(err, true),
                                }
                            }
                            let vis_lbl = if def.visible { "Hide" } else { "Show" };
                            if r.small_button(vis_lbl).clicked() {
                                if let Some(w) =
                                    ui.widgets.custom_widgets.iter_mut().find(|w| w.id == def.id)
                                {
                                    w.visible = !w.visible;
                                    if w.visible {
                                        ui.right_panel_open = true;
                                    }
                                }
                                let _ = ui.widgets.save_library_state(cfg_dir);
                            }
                            if let CustomWidgetSource::Disk(ref dir) = def.source {
                                if r.small_button("Edit").clicked() {
                                    let mp = dir.join("widget.toml");
                                    match fs::read_to_string(&mp) {
                                        Ok(content) => {
                                            ui.open_or_switch_ide_file(mp, content, None);
                                            ui.show_ide_editor = true;
                                        }
                                        Err(err) => ui.push_notification(
                                            format!("Could not open widget.toml: {err}"),
                                            true,
                                        ),
                                    }
                                }
                                if r.small_button("Folder").clicked() {
                                    platform.0.open_in_file_manager(dir);
                                }
                            }
                        });
                    });
                    card.label(
                        egui::RichText::new(format!("Permissions: {}", def.permission_summary()))
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });
            sc.add_space(6.0);
        }
    }
}

fn render_create_and_import_tab(
    ctx: &egui::Context,
    sc: &mut egui::Ui,
    platform: &PlatformHandle,
    ui: &mut UiState,
    cfg_dir: &Path,
    bridge_port: u16,
) {
    // Section 1: Create Starter Custom Widget Template
    egui::Frame::NONE
        .fill(c32(14, 22, 36, 235))
        .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 110)))
        .corner_radius(egui::CornerRadius::ZERO)
        .inner_margin(egui::Margin::same(10))
        .show(sc, |card| {
            card.label(
                egui::RichText::new("1 Â· CREATE CUSTOM WIDGET TEMPLATE")
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(56, 189, 248, 255)),
            );
            card.label(
                egui::RichText::new(
                    "Generates a pre-styled widget folder (widget.toml, README.md, and live-push examples) matching VEXPL's 90Â° HUD so you can customize or share it.",
                )
                .size(10.0)
                .color(c32(160, 178, 200, 255)),
            );
            card.add_space(6.0);
            card.horizontal(|r| {
                r.label("Name:");
                r.add(
                    egui::TextEdit::singleline(&mut ui.widget_tpl_name)
                        .desired_width(200.0)
                        .hint_text("e.g. Build Health"),
                );
                r.label("Author:");
                r.add(
                    egui::TextEdit::singleline(&mut ui.widget_tpl_author)
                        .desired_width(140.0)
                        .hint_text("Your name"),
                );
            });
            card.add_space(4.0);
            card.horizontal_wrapped(|r| {
                r.label("Accent:");
                for (idx, &(label, rgb)) in TEMPLATE_ACCENTS.iter().enumerate() {
                    let sel = ui.widget_tpl_accent_idx == idx;
                    if r.selectable_label(sel, egui::RichText::new(label).color(rgb32(rgb)))
                        .clicked()
                    {
                        ui.widget_tpl_accent_idx = idx;
                    }
                }
            });
            card.add_space(6.0);
            if card
                .add(
                    egui::Button::new("+ Create Starter Widget & Edit widget.toml")
                        .fill(c32(14, 48, 68, 230))
                        .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 200))),
                )
                .clicked()
            {
                let accent = TEMPLATE_ACCENTS
                    .get(ui.widget_tpl_accent_idx)
                    .map(|x| x.1)
                    .unwrap_or([56, 189, 248]);
                match create_custom_widget_template(
                    cfg_dir,
                    &ui.widget_tpl_name,
                    &ui.widget_tpl_author,
                    accent,
                    bridge_port,
                ) {
                    Ok((def, manifest_path)) => {
                        let name = def.name.clone();
                        ui.widgets.reload_disk_widgets(cfg_dir);
                        let _ = ui.widgets.save_library_state(cfg_dir);
                        ui.right_panel_open = true;
                        if let Ok(content) = fs::read_to_string(&manifest_path) {
                            ui.open_or_switch_ide_file(manifest_path, content, None);
                            ui.show_ide_editor = true;
                        }
                        ui.push_notification(
                            format!("Created starter widget '{}' â€” edit widget.toml & click Reload!", name),
                            false,
                        );
                    }
                    Err(err) => ui.push_notification(err, true),
                }
            }
        });

    sc.add_space(10.0);

    // Section 2: Import Community Widget
    egui::Frame::NONE
        .fill(c32(14, 22, 36, 235))
        .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 110)))
        .corner_radius(egui::CornerRadius::ZERO)
        .inner_margin(egui::Margin::same(10))
        .show(sc, |card| {
            card.label(
                egui::RichText::new("2 Â· IMPORT COMMUNITY WIDGET (FOLDER OR .ZIP / .VEXPLWIDGET)")
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(127, 227, 181, 255)),
            );
            card.add_space(6.0);
            card.horizontal(|r| {
                if r.small_button("Browse Folderâ€¦").clicked() {
                    ui.browse_for_widget_folder = true;
                    ui.browse_in_progress = true;
                    platform
                        .0
                        .spawn_folder_picker(widgets_root_dir(cfg_dir), ui.browse_tx.clone());
                }
                if r.small_button("Browse .zip / .vexplwidgetâ€¦").clicked() {
                    spawn_file_picker_async(
                        "Import VEXPL Custom Widget Archive",
                        "VEXPL Widget Archive",
                        &["zip", "vexplwidget"],
                        Some(platform.0.default_root()),
                        ui.widget_picker_tx.clone(),
                    );
                }
            });
            card.add_space(4.0);
            card.horizontal(|r| {
                r.add(
                    egui::TextEdit::singleline(&mut ui.widget_import_input)
                        .desired_width((r.available_width() - 96.0).max(160.0))
                        .hint_text("Path to widget folder or .zip archiveâ€¦"),
                );
                if r.button("Import").clicked() {
                    let trimmed = ui.widget_import_input.trim().trim_matches('"').to_string();
                    if !trimmed.is_empty() {
                        match import_widget_from_path(Path::new(&trimmed), cfg_dir) {
                            Ok(def) => {
                                let perms = def.permission_summary();
                                let name = def.name.clone();
                                ui.widgets.reload_disk_widgets(cfg_dir);
                                let _ = ui.widgets.save_library_state(cfg_dir);
                                ui.right_panel_open = true;
                                ui.push_notification(
                                    format!("Imported widget '{}' ({perms})", name),
                                    false,
                                );
                            }
                            Err(err) => ui.push_notification(err, true),
                        }
                    }
                }
            });
        });

    sc.add_space(10.0);

    // Section 3: Local HTTP Widget API
    egui::Frame::NONE
        .fill(c32(14, 22, 36, 235))
        .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 110)))
        .corner_radius(egui::CornerRadius::ZERO)
        .inner_margin(egui::Margin::same(10))
        .show(sc, |card| {
            card.label(
                egui::RichText::new("3 Â· INTERNAL WIDGET BRIDGE API (LIVE DATA FROM ANY LANGUAGE)")
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(192, 132, 252, 255)),
            );
            card.label(
                egui::RichText::new(format!(
                    "Push live cards, metrics, progress bars, and action buttons into VEXPL's Right Panel over localhost port {bridge_port}:"
                ))
                .size(10.0)
                .color(c32(160, 178, 200, 255)),
            );
            card.add_space(4.0);
            card.label(
                egui::RichText::new(format!(
                    "GET    http://127.0.0.1:{bridge_port}/v1/context          (full workspace/git/telemetry/view JSON)\n\
                     GET    http://127.0.0.1:{bridge_port}/v1/events?since=0   (incremental event log)\n\
                     GET    http://127.0.0.1:{bridge_port}/v1/stream           (live Server-Sent Events)\n\
                     POST   http://127.0.0.1:{bridge_port}/widgets/register    (cards, controls, sparklines, canvas)\n\
                     GET    http://127.0.0.1:{bridge_port}/widgets/<id>/state  (read persisted user controls)\n\
                     POST   http://127.0.0.1:{bridge_port}/widgets/<id>/state  (push live rows/actions/overlay)\n\
                     POST   http://127.0.0.1:{bridge_port}/widgets/<id>/overlay (floating viewport HUD)\n\
                     POST   http://127.0.0.1:{bridge_port}/v1/hooks/toast|view|backdrop|voxel-badge\n\
                     DELETE http://127.0.0.1:{bridge_port}/widgets/<id>        (or /overlay, /v1/hooks/voxel-badge/<id>)"
                ))
                .monospace()
                .size(9.5)
                .color(c32(226, 232, 240, 255)),
            );
            card.add_space(6.0);
            let curl_snippet = format!(
                "curl -s -X POST http://127.0.0.1:{bridge_port}/widgets/register -H 'Content-Type: application/json' -d '{{\"id\":\"my-monitor\",\"name\":\"My Monitor\",\"author\":\"Me\",\"accent\":\"#7fe3b5\",\"status_badge\":\"LIVE\",\"rows\":[{{\"kind\":\"kv\",\"label\":\"Status\",\"value\":\"Online\",\"color\":\"#7fe3b5\"}},{{\"kind\":\"progress\",\"label\":\"Load\",\"percent\":42,\"detail\":\"42%\"}}]}}'"
            );
            let ps_snippet = format!(
                "Invoke-RestMethod -Method Post -Uri 'http://127.0.0.1:{bridge_port}/widgets/register' -ContentType 'application/json' -Body '{{\"id\":\"my-monitor\",\"name\":\"My Monitor\",\"author\":\"Me\",\"accent\":\"#7fe3b5\",\"status_badge\":\"LIVE\",\"rows\":[{{\"kind\":\"kv\",\"label\":\"Status\",\"value\":\"Online\",\"color\":\"#7fe3b5\"}},{{\"kind\":\"progress\",\"label\":\"Load\",\"percent\":42,\"detail\":\"42%\"}}]}}'"
            );
            card.horizontal(|r| {
                if r.small_button("Copy PowerShell Example").clicked() {
                    platform.0.copy_to_clipboard(&ps_snippet);
                    ctx.copy_text(ps_snippet);
                    ui.push_notification("Copied PowerShell Widget API example", false);
                }
                if r.small_button("Copy cURL Example").clicked() {
                    platform.0.copy_to_clipboard(&curl_snippet);
                    ctx.copy_text(curl_snippet);
                    ui.push_notification("Copied cURL Widget API example", false);
                }
            });
        });
}
