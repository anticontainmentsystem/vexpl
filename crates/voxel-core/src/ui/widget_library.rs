use super::*;
use crate::labyrinth::{
    Cell as LabCell, LabyrinthPaceMode, CAPACITOR_STEPS, LAB_H, LAB_W, MAX_AMMO,
};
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

fn build_widget_tpl_ctx<'a>(
    state: &VoxelWorldState,
    ui: &'a UiState,
    tree: &'a crate::scanner::ScannedTree,
    active_node: &'a crate::scanner::FolderNode,
    total_size_buf: &'a mut String,
) -> WidgetTemplateContext<'a> {
    *total_size_buf = crate::labyrinth::format_short_bytes(tree.root().total_bytes);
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
                        egui::RichText::new(format!("■ {}", kind.name().to_ascii_uppercase()))
                            .monospace()
                            .size(10.0)
                            .strong()
                            .color(accent),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("×")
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
                    OptionalWidgetKind::VoxelLabyrinth => {
                        render_voxel_labyrinth_card(
                            ctx,
                            card,
                            state,
                            ui,
                            tree,
                            &cfg_dir,
                            now_secs,
                        );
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
                        egui::RichText::new(format!("■ {}", def.name.to_ascii_uppercase()))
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
                        if r.small_button("×")
                            .on_hover_text("Hide widget card")
                            .clicked()
                        {
                            hide_custom_id = Some(def.id.clone());
                        }
                        if def.overlay.is_some() {
                            let ov_vis = def.overlay.as_ref().map(|o| o.visible).unwrap_or(false);
                            if r.small_button(if ov_vis { "HUD ●" } else { "HUD ○" })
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
                                        egui::RichText::new("▸ Script")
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
                                        .small_button(format!("▸ {label}"))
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

    // 2. Custom Floating Viewport Overlays (`widget.overlay` — hidden while 3D Labyrinth owns the viewport!)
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
                            format!("⋮⋮ {}", ov.title.to_ascii_uppercase())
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
                            if r.small_button("×").clicked() {
                                hide_overlay_ids.push(def.id.clone());
                            }
                            if ov.movable && ov.custom_pos.is_some() && r.small_button("↺").clicked() {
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
                if r.small_button("Browse Image…").clicked() {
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
                        .hint_text("Path to wallpaper image…"),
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
                            egui::RichText::new(format!("✓ {} — Optimal landscape ratio", v.ratio_summary()))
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
                                                if r.small_button("×")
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
                "{} · {} folders · {} files",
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
                        egui::RichText::new(format!("▸ [{scope_tag}] {lbl}"))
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
                        .small_button("×")
                        .on_hover_text("Remove pinned command")
                        .clicked()
                    {
                        remove_pinned_idx = Some(idx);
                    }
                });
            });
        }
    }

    // 2. Auto-Detected Ecosystem & Folder Scripts (cached per folder — zero per-frame disk scans!)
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
        ("● NOTICE", c32(251, 191, 36, 255))
    } else if active_pulses > 0 || !state.active_agent_nodes.is_empty() {
        ("● ACTIVE", c32(127, 227, 181, 255))
    } else {
        ("● READY", c32(56, 189, 248, 255))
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
                egui::RichText::new(format!("{:.1}/min · {} ev", ev_per_min, total_events))
                    .monospace()
                    .size(9.2)
                    .color(c32(148, 163, 184, 255)),
            );
        });
    });

    card.add_space(4.0);

    // 2. Real 24-Slot Live Telemetry Activity Sparkline (sharp 90° bars colored by event kind)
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
        .on_hover_text(format!("Created: {} · Modified: {}", c.created, c.modified));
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
                    format!("{} (active now — click to jump to voxel)", ag.name)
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
            .on_hover_text(format!("{} · {} · {}", latest.time_str, latest.actor, latest.full_path.display()));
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
                gtxt.push_str(&format!(" ↑{}↓{}", gi.ahead, gi.behind));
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

/* ============================================================================
   NINETENTWO'S VOXEL LABYRINTH (Optional Library Mini-Game)
   Copper-on-dark 90-degree voxel maze driven live by VEXPL AI activity
   ============================================================================ */

fn current_agent_roster(ui: &UiState) -> Vec<(String, String, [u8; 3])> {
    ui.registered_agents
        .iter()
        .map(|a| {
            let (rgb, cs, _) = crate::scene::agent_identity_color_and_callsign(&a.name);
            (cs, a.name.clone(), rgb)
        })
        .collect()
}

/// Syncs live VEXPL workspace context (sector name, Git branch/dirty/commits, 3D VIEW mode),
/// telemetry events (AI / disk -> Sentinel moves + overhead glass pipe pulse orbs), and user
/// workspace navigation -> Containment Capacitor charge (strictly one-way: VEXPL -> Game).
pub(super) fn sync_labyrinth_live_events(
    platform: &PlatformHandle,
    state: &VoxelWorldState,
    ui: &mut UiState,
    now_secs: f64,
) {
    if !ui
        .widgets
        .is_optional_installed(OptionalWidgetKind::VoxelLabyrinth)
    {
        return;
    }
    let cfg_dir = platform.0.config_dir();

    // 0. Mirror live VEXPL workspace sectors, real files, active 3D VIEW mode, Git & Watchdog (strictly read-only!)
    ui.labyrinth.vexpl_overlay_tag = match state.overlay_mode {
        crate::scene::VoxelOverlayMode::Standard => "Std",
        crate::scene::VoxelOverlayMode::Git => "Git",
        crate::scene::VoxelOverlayMode::Size => "Size",
        crate::scene::VoxelOverlayMode::Heat => "Heat",
    }
    .to_string();
    ui.labyrinth.vexpl_watchdog_alerts = state.telemetry_counters.alerts;
    if let Some(ref gi) = ui.git_info {
        ui.labyrinth.vexpl_git_branch = gi.branch.clone();
        ui.labyrinth.vexpl_git_dirty = gi.changed_files.len();
        if let Some(head) = gi.recent_commits.first() {
            if !ui.labyrinth.last_seen_git_commit_hash.is_empty()
                && ui.labyrinth.last_seen_git_commit_hash != head.short_hash
            {
                ui.labyrinth.on_real_git_commit(&head.short_hash);
            }
            ui.labyrinth.last_seen_git_commit_hash = head.short_hash.clone();
        }
    } else {
        ui.labyrinth.vexpl_git_branch.clear();
        ui.labyrinth.vexpl_git_dirty = 0;
    }

    if let Some(ref tree) = state.tree {
        let root_node = tree.root();
        let active_node = tree.nodes.get(state.active_id).unwrap_or(root_node);
        ui.labyrinth.vexpl_sector_label = if active_node.name == root_node.name {
            root_node.name.clone()
        } else {
            format!("{}/{}", root_node.name, active_node.name)
        };

        // Build 4 real VEXPL Workspace Sectors (quadrants NW, NE, SW, SE) from real subfolders
        let mut child_ids = active_node.children.clone();
        if child_ids.is_empty() {
            child_ids = root_node.children.clone();
        }
        let dirty_paths: Vec<String> = ui
            .git_info
            .as_ref()
            .map(|g| {
                g.changed_files
                    .iter()
                    .map(|p| p.replace('\\', "/").to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        let mut max_mtime = 0_i64;
        for &cid in &child_ids {
            if let Some(cn) = tree.nodes.get(cid) {
                if cn.latest_mtime_ms > max_mtime {
                    max_mtime = cn.latest_mtime_ms;
                }
            }
        }
        let classify_folder_biome =
            |name_lower: &str, bytes: u64, cat: Option<crate::scanner::Category>| -> crate::labyrinth::FolderBiome {
                use crate::labyrinth::FolderBiome;
                use crate::scanner::Category;
                if matches!(
                    name_lower,
                    "target" | "node_modules" | "dist" | "build" | ".cache" | "out" | "bin" | "obj"
                ) || bytes >= 500 * 1024 * 1024
                {
                    FolderBiome::Bloat
                } else if name_lower.starts_with('.')
                    || matches!(name_lower, "config" | "configs" | "scripts" | "ci" | "installer")
                {
                    FolderBiome::Config
                } else if matches!(name_lower, "docs" | "doc" | "documentation" | "notes")
                    || cat == Some(Category::Docs)
                {
                    FolderBiome::Docs
                } else if matches!(
                    cat,
                    Some(
                        Category::Images
                            | Category::Media
                            | Category::Models
                            | Category::Cad3d
                            | Category::Archives
                    )
                ) || matches!(name_lower, "assets" | "media" | "images" | "brand")
                {
                    FolderBiome::Media
                } else {
                    FolderBiome::Code
                }
            };

        let mut scored_sectors: Vec<(usize, usize, i64, u64, String, u64, crate::labyrinth::FolderBiome, usize, u64)> =
            Vec::new();
        for &cid in &child_ids {
            if let Some(cn) = tree.nodes.get(cid) {
                let rel_low = cn.rel_path.replace('\\', "/").to_ascii_lowercase();
                let git_cnt = if rel_low.is_empty() {
                    0
                } else {
                    dirty_paths
                        .iter()
                        .filter(|p| p.starts_with(&rel_low) || p.contains(&format!("/{rel_low}/")))
                        .count()
                };
                let biome = classify_folder_biome(
                    &cn.name_lower,
                    cn.total_bytes,
                    cn.dominant_category.or(cn.dominant_by_bytes),
                );
                scored_sectors.push((
                    cid,
                    git_cnt,
                    cn.latest_mtime_ms,
                    cn.total_bytes,
                    cn.name.clone(),
                    cn.total_file_count,
                    biome,
                    cn.max_sub_depth,
                    cn.direct_file_count,
                ));
            }
        }
        scored_sectors.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| b.2.cmp(&a.2))
        });
        let mut sectors: Vec<crate::labyrinth::WorkspaceSector> = Vec::new();
        for (q, (_, git_cnt, mtime, bytes, name, fcnt, biome, depth, direct_f)) in
            scored_sectors.into_iter().take(4).enumerate()
        {
            sectors.push(crate::labyrinth::WorkspaceSector {
                quadrant: q,
                name,
                file_count: fcnt,
                total_bytes: bytes,
                git_dirty: git_cnt,
                is_hot: max_mtime > 0 && mtime >= max_mtime - 600_000,
                biome,
                max_sub_depth: depth,
                direct_files: direct_f,
            });
        }
        if sectors.is_empty() {
            sectors.push(crate::labyrinth::WorkspaceSector {
                quadrant: 0,
                name: active_node.name.clone(),
                file_count: active_node.total_file_count,
                total_bytes: active_node.total_bytes,
                git_dirty: ui.labyrinth.vexpl_git_dirty,
                is_hot: true,
                biome: classify_folder_biome(
                    &active_node.name_lower,
                    active_node.total_bytes,
                    active_node.dominant_category,
                ),
                max_sub_depth: active_node.max_sub_depth,
                direct_files: active_node.direct_file_count,
            });
        }

        // Scan REAL Live VEXPL Workspace Annoyances -> Distinct Enemies!
        let mut annoyances: Vec<crate::labyrinth::WorkspaceAnnoyance> = Vec::new();
        use crate::labyrinth::{format_short_bytes, AnnoyanceKind, WorkspaceAnnoyance};

        // 1. [DIRTY] Uncommitted Git Drift (real uncommitted files!)
        if let Some(ref gi) = ui.git_info {
            if !gi.changed_files.is_empty() {
                let sample = gi.changed_files[0]
                    .replace('\\', "/")
                    .rsplit('/')
                    .next()
                    .unwrap_or("changes")
                    .to_string();
                annoyances.push(WorkspaceAnnoyance {
                    kind: AnnoyanceKind::DirtyDrift,
                    callsign: "DIRTY".to_string(),
                    name: "Uncommitted Drift".to_string(),
                    detail: format!("{sample} ({} dirty)", gi.changed_files.len()),
                    rgb: [251, 191, 36],
                });
            }
        }

        // 2. [BLOAT] Storage Hog (real heaviest build/cache folder or oversized folder!)
        if let Some(hog) = tree
            .nodes
            .iter()
            .filter(|n| n.id != tree.root_id && n.total_bytes >= 10 * 1024 * 1024)
            .max_by_key(|n| {
                let is_cache = matches!(
                    n.name_lower.as_str(),
                    "target" | "node_modules" | "dist" | "build" | ".cache"
                );
                (is_cache, n.total_bytes)
            })
        {
            annoyances.push(WorkspaceAnnoyance {
                kind: AnnoyanceKind::BloatHog,
                callsign: "BLOAT".to_string(),
                name: "Storage Hog".to_string(),
                detail: format!("{}/ ({})", hog.name, format_short_bytes(hog.total_bytes)),
                rgb: [249, 115, 22],
            });
        }

        // 3. [WD] Watchdog Alert / Collision / Delete Spike
        if let Some(ev) = state
            .telemetry_lines
            .iter()
            .find(|e| e.is_alert || e.kind == ActivityKind::Removed)
        {
            let short_f: String = ev.file_label.chars().take(20).collect();
            annoyances.push(WorkspaceAnnoyance {
                kind: AnnoyanceKind::WatchdogCollide,
                callsign: "WD".to_string(),
                name: "Watchdog Alert".to_string(),
                detail: short_f,
                rgb: [248, 113, 113],
            });
        }

        // 4. [AGY]/[CDX] Live AI Thrash / Active Agent
        if let Some(ag) = ui.registered_agents.first() {
            let (rgb, cs, _) = crate::scene::agent_identity_color_and_callsign(&ag.name);
            let last_f = state
                .telemetry_lines
                .iter()
                .find(|e| e.callsign == cs)
                .map(|e| e.file_label.chars().take(20).collect::<String>())
                .unwrap_or_else(|| "live agent".to_string());
            annoyances.push(WorkspaceAnnoyance {
                kind: AnnoyanceKind::AiThrash,
                callsign: cs,
                name: ag.name.clone(),
                detail: last_f,
                rgb,
            });
        }

        // 5. [DUP] Real Duplicate Files (identical filename + non-zero size across folders)
        {
            let mut seen_dup: std::collections::HashMap<(&str, u64), usize> =
                std::collections::HashMap::new();
            let mut found_dup: Option<(String, u64)> = None;
            for f in tree.file_index.iter().take(400) {
                if f.size == 0 {
                    continue;
                }
                let entry = seen_dup.entry((f.name_lower.as_str(), f.size)).or_insert(0);
                *entry += 1;
                if *entry == 2 {
                    found_dup = Some((f.name.clone(), f.size));
                    break;
                }
            }
            if let Some((dname, dsz)) = found_dup {
                annoyances.push(WorkspaceAnnoyance {
                    kind: AnnoyanceKind::DuplicateClone,
                    callsign: "DUP".to_string(),
                    name: "Duplicate Clone".to_string(),
                    detail: format!("{dname} ({})", format_short_bytes(dsz)),
                    rgb: [167, 139, 250],
                });
            }
        }

        // 6. [JUNK] Real Temp / Lock / Log / Backup Clutter
        if let Some(junk) = tree.file_index.iter().take(400).find(|f| {
            f.name_lower.ends_with(".tmp")
                || f.name_lower.ends_with(".bak")
                || f.name_lower.ends_with(".log")
                || f.name_lower.ends_with(".lock")
                || f.name_lower.ends_with(".old")
                || f.name_lower.ends_with('~')
        }) {
            annoyances.push(WorkspaceAnnoyance {
                kind: AnnoyanceKind::StaleJunk,
                callsign: "JUNK".to_string(),
                name: "Temp Clutter".to_string(),
                detail: junk.name.clone(),
                rgb: [234, 179, 8],
            });
        }

        // 7. [LINK] Skipped / Restricted / Deep Link Phantom
        if let Some(sk) = tree
            .nodes
            .iter()
            .find(|n| n.skipped_dirs > 0 || n.max_sub_depth >= 5)
        {
            annoyances.push(WorkspaceAnnoyance {
                kind: AnnoyanceKind::BrokenSymlink,
                callsign: "LINK".to_string(),
                name: "Link Phantom".to_string(),
                detail: format!("{}/ (phases walls)", sk.name),
                rgb: [244, 114, 182],
            });
        }

        // Gather real VEXPL workspace files for 3D File Shards (Git dirty -> Recent telemetry -> Active top files -> Tree index)
        let mut files: Vec<(String, String, u64, String, [u8; 3])> = Vec::new();
        let mut seen_names: std::collections::HashSet<String> = std::collections::HashSet::new();

        if let Some(ref gi) = ui.git_info {
            for rel in gi.changed_files.iter().take(6) {
                let norm = rel.replace('\\', "/");
                let fname = norm.rsplit('/').next().unwrap_or(&norm).to_string();
                if fname.is_empty() || !seen_names.insert(fname.to_ascii_lowercase()) {
                    continue;
                }
                let folder = norm
                    .rsplit_once('/')
                    .map(|(d, _)| d.to_string())
                    .unwrap_or_else(|| root_node.name.clone());
                let size_b = tree
                    .file_index
                    .iter()
                    .find(|f| f.name.eq_ignore_ascii_case(&fname))
                    .map(|f| f.size)
                    .unwrap_or(0);
                files.push((fname, folder, size_b, "GIT DIRTY".to_string(), [251, 191, 36]));
            }
        }
        for ev in state.telemetry_lines.iter().take(5) {
            let fname = ev
                .file_label
                .replace('\\', "/")
                .rsplit('/')
                .next()
                .unwrap_or(&ev.file_label)
                .trim()
                .to_string();
            if fname.is_empty() || !seen_names.insert(fname.to_ascii_lowercase()) {
                continue;
            }
            let size_b = tree
                .file_index
                .iter()
                .find(|f| f.name.eq_ignore_ascii_case(&fname))
                .map(|f| f.size)
                .unwrap_or(0);
            files.push((
                fname,
                active_node.name.clone(),
                size_b,
                "HOT".to_string(),
                [244, 114, 182],
            ));
        }
        for fp in active_node.top_direct_files.iter().take(6) {
            if !seen_names.insert(fp.name.to_ascii_lowercase()) {
                continue;
            }
            let (tag, rgb) = if fp.size >= 64 * 1024 {
                ("LARGE".to_string(), [56, 189, 248])
            } else {
                ("FILE".to_string(), [251, 191, 36])
            };
            files.push((fp.name.clone(), active_node.name.clone(), fp.size, tag, rgb));
        }
        if files.len() < 8 {
            for idx_f in tree.file_index.iter().take(24) {
                if files.len() >= 10 {
                    break;
                }
                if !seen_names.insert(idx_f.name.to_ascii_lowercase()) {
                    continue;
                }
                let (tag, rgb) = if idx_f.size >= 64 * 1024 {
                    ("LARGE".to_string(), [56, 189, 248])
                } else {
                    ("FILE".to_string(), [251, 191, 36])
                };
                files.push((
                    idx_f.name.clone(),
                    idx_f.folder_rel.clone(),
                    idx_f.size,
                    tag,
                    rgb,
                ));
            }
        }
        ui.labyrinth.update_workspace_mirror(sectors, files, annoyances);
    }

    // 1. User voxel navigation charges the Containment Capacitor (finite earned ammo!)
    if ui.labyrinth.last_seen_active_id.is_none() {
        ui.labyrinth.last_seen_active_id = Some(state.active_id);
    } else if ui.labyrinth.last_seen_active_id != Some(state.active_id) {
        ui.labyrinth.last_seen_active_id = Some(state.active_id);
        ui.labyrinth.record_user_workspace_action();
    }

    // 2. Live VEXPL AI / Disk telemetry events drive enemy Sentinels + overhead glass pipe pulses!
    let c = &state.telemetry_counters;
    let total = c.created + c.modified + c.removed + c.reads + c.searches + c.perms + c.alerts;
    if ui.labyrinth.last_seen_telemetry_total == 0 {
        ui.labyrinth.last_seen_telemetry_total = total;
        return;
    }
    if total > ui.labyrinth.last_seen_telemetry_total {
        let delta = (total - ui.labyrinth.last_seen_telemetry_total).min(3) as usize;
        ui.labyrinth.last_seen_telemetry_total = total;
        for i in (0..delta).rev() {
            if let Some(ev) = state.telemetry_lines.get(i) {
                ui.labyrinth.on_live_vexpl_event(
                    ev.kind,
                    &ev.callsign,
                    &ev.actor,
                    &ev.file_label,
                    ev.actor_rgb,
                    ev.is_alert,
                    now_secs,
                    &cfg_dir,
                );
            }
        }
    }
}

/// Draws the signature NINETENTWO tall rectangular-frame + vertical-stem + crossbar glyph
/// constructed out of beveled 3D burnished copper voxels.
fn paint_ninetentwo_voxel_glyph(
    painter: &egui::Painter,
    rect: egui::Rect,
    armed: bool,
    now_secs: f64,
) {
    // Subtle VEXPL aura behind the copper voxel glyph (Cyan normally, pulsing Violet when Breach armed)
    let pulse = ((now_secs * 4.5).sin() * 0.5 + 0.5) as f32;
    let aura_col = if armed {
        c32(192, 132, 252, (95.0 + pulse * 85.0) as u8)
    } else {
        c32(56, 189, 248, (55.0 + pulse * 35.0) as u8)
    };
    painter.rect_filled(rect.shrink(1.0), 0.0, c32(aura_col.r(), aura_col.g(), aura_col.b(), 30));
    painter.rect_stroke(
        rect.shrink(0.5),
        0.0,
        egui::Stroke::new(if armed { 1.5_f32 } else { 1.0_f32 }, aura_col),
        egui::StrokeKind::Inside,
    );

    // Preserve the exact tall architectural proportions of the NINETENTWO symbol
    let h = (rect.height() - 3.0).max(10.0);
    let w = (h * 0.56).min(rect.width() - 3.0).max(7.0);
    let cx = rect.center().x;
    let top = rect.center().y - h * 0.5;
    let left = cx - w * 0.5;
    let right = cx + w * 0.5;
    let t = (w * 0.24).clamp(1.6, 5.5); // Copper voxel bar thickness

    let head_bottom = top + h * 0.44;
    let stem_left = cx - t * 0.5;
    let stem_right = cx + t * 0.5;
    let cross_top = top + h * 0.67;
    let cross_bottom = (cross_top + t).min(top + h - t * 0.8);
    let bottom = top + h;

    let parts = [
        // Top hollow rectangular frame (4 crisp 90° copper voxel bars)
        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, top + t)),
        egui::Rect::from_min_max(egui::pos2(left, head_bottom - t), egui::pos2(right, head_bottom)),
        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(left + t, head_bottom)),
        egui::Rect::from_min_max(egui::pos2(right - t, top), egui::pos2(right, head_bottom)),
        // Vertical central stem down to bottom
        egui::Rect::from_min_max(egui::pos2(stem_left, head_bottom - 0.5), egui::pos2(stem_right, bottom)),
        // Horizontal lower crossbar matching full top width
        egui::Rect::from_min_max(egui::pos2(left, cross_top), egui::pos2(right, cross_bottom)),
    ];

    let depth = (t * 0.45).clamp(1.0, 2.5);
    let copper_shadow = c32(94, 46, 16, 255);
    let copper_body = c32(214, 138, 84, 255);
    let copper_hi = c32(246, 200, 164, 255);

    // 1. 3D Voxel extrusion drop shadow
    for r in &parts {
        painter.rect_filled(r.translate(egui::vec2(depth, depth)), 0.0, copper_shadow);
    }
    // 2. Burnished copper main voxel faces
    for r in &parts {
        painter.rect_filled(*r, 0.0, copper_body);
    }
    // 3. Top-left metallic specular voxel bevels
    let bevel = (t * 0.32).clamp(0.8, 1.8);
    for r in &parts {
        painter.rect_filled(
            egui::Rect::from_min_max(r.min, egui::pos2(r.max.x, (r.min.y + bevel).min(r.max.y))),
            0.0,
            copper_hi,
        );
        painter.rect_filled(
            egui::Rect::from_min_max(r.min, egui::pos2((r.min.x + bevel).min(r.max.x), r.max.y)),
            0.0,
            c32(236, 178, 136, 230),
        );
    }
}

fn paint_labyrinth_mini_radar(
    painter: &egui::Painter,
    rect: egui::Rect,
    lab: &crate::labyrinth::LabyrinthState,
    now_secs: f64,
) {
    painter.rect_filled(rect, 0.0, c32(6, 10, 18, 232));
    let cw = rect.width() / LAB_W as f32;
    let ch = rect.height() / LAB_H as f32;
    let pulse = ((now_secs * 4.2).sin() * 0.5 + 0.5) as f32;

    for gy in 0..LAB_H {
        for gx in 0..LAB_W {
            let r = egui::Rect::from_min_size(
                egui::pos2(rect.left() + gx as f32 * cw, rect.top() + gy as f32 * ch),
                egui::vec2(cw, ch),
            );
            match lab.cell(gx, gy) {
                LabCell::Floor => {}
                LabCell::CopperWall => {
                    let is_border = gx == 0 || gy == 0 || gx + 1 == LAB_W || gy + 1 == LAB_H;
                    painter.rect_filled(
                        r.shrink(0.3),
                        0.0,
                        if is_border {
                            c32(118, 62, 28, 225)
                        } else {
                            c32(178, 100, 48, 235)
                        },
                    );
                }
                LabCell::AmberBarrier { .. } => {
                    painter.rect_filled(r.shrink(0.4), 0.0, c32(251, 191, 36, 235));
                }
                LabCell::Exit => {
                    painter.rect_filled(
                        r.shrink(0.3),
                        0.0,
                        c32(127, 227, 181, (165.0 + pulse * 90.0) as u8),
                    );
                }
            }
        }
    }

    // Faint quadrant sector dividers on Tactical Radar matching VEXPL workspace quadrants
    let mid_x = rect.left() + (LAB_W as f32 * 0.5) * cw;
    let mid_y = rect.top() + (LAB_H as f32 * 0.5) * ch;
    let div_stroke = egui::Stroke::new(0.8_f32, c32(56, 189, 248, 55));
    painter.line_segment([egui::pos2(mid_x, rect.top()), egui::pos2(mid_x, rect.bottom())], div_stroke);
    painter.line_segment([egui::pos2(rect.left(), mid_y), egui::pos2(rect.right(), mid_y)], div_stroke);

    // Real VEXPL File Shards (color-coded by Git Dirty / Hot / Large / File)
    for sh in &lab.shards {
        let r = egui::Rect::from_min_size(
            egui::pos2(rect.left() + sh.x as f32 * cw, rect.top() + sh.y as f32 * ch),
            egui::vec2(cw, ch),
        );
        painter.rect_filled(r.shrink(cw * 0.22), 0.0, rgb32(sh.rgb));
    }

    // AI Sentinels in their real agent colors
    for s in &lab.sentinels {
        let r = egui::Rect::from_min_size(
            egui::pos2(rect.left() + s.x as f32 * cw, rect.top() + s.y as f32 * ch),
            egui::vec2(cw, ch),
        );
        let col = if s.stunned_turns > 0 {
            c32(192, 132, 252, 255)
        } else {
            rgb32(s.rgb)
        };
        painter.rect_filled(r.shrink(0.8), 0.0, col);
    }

    // Player dot (bright Cyan / Copper core)
    let pr = egui::Rect::from_min_size(
        egui::pos2(
            rect.left() + lab.player_x as f32 * cw,
            rect.top() + lab.player_y as f32 * ch,
        ),
        egui::vec2(cw, ch),
    );
    painter.rect_filled(
        pr.shrink(0.4),
        0.0,
        if lab.breach_armed {
            c32(216, 180, 254, 255)
        } else {
            c32(56, 189, 248, 255)
        },
    );

    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0_f32, c32(214, 138, 84, 175)),
        egui::StrokeKind::Inside,
    );
}

/// Right Panel Command Deck for launching and monitoring NINETENTWO's 3D Third-Person Voxel Labyrinth.
fn render_voxel_labyrinth_card(
    ctx: &egui::Context,
    card: &mut egui::Ui,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tree: &crate::scanner::ScannedTree,
    cfg_dir: &Path,
    now_secs: f64,
) {
    let in_3d = ui.labyrinth.active_3d_mode;

    // 1. Primary 3D Adventure Launch / Exit Button
    let launch_lbl = if in_3d {
        "← EXIT 3D LABYRINTH (Esc)"
    } else {
        "▸ ENTER 3D LABYRINTH"
    };
    let launch_btn = egui::Button::new(
        egui::RichText::new(launch_lbl)
            .monospace()
            .strong()
            .size(11.0)
            .color(if in_3d {
                c32(248, 250, 252, 255)
            } else {
                c32(254, 232, 210, 255)
            }),
    )
    .min_size(egui::vec2(card.available_width().max(140.0), 28.0))
    .fill(if in_3d {
        c32(18, 48, 68, 235)
    } else {
        c32(94, 48, 18, 235)
    })
    .stroke(egui::Stroke::new(
        1.2_f32,
        if in_3d {
            c32(56, 189, 248, 220)
        } else {
            c32(228, 154, 98, 230)
        },
    ));
    if card
        .add(launch_btn)
        .on_hover_text(
            "Launch the full 3D third-person metallic copper labyrinth directly inside VEXPL's 3D viewport (your file workspace stays preserved and restores instantly on Esc).",
        )
        .clicked()
    {
        ui.labyrinth.active_3d_mode = !ui.labyrinth.active_3d_mode;
        state.labyrinth_3d_active = ui.labyrinth.active_3d_mode;
    }

    card.add_space(5.0);

    // 2. Live Stats & Ammo
    card.horizontal(|h| {
        h.label(
            egui::RichText::new(format!("FL {:02}", ui.labyrinth.floor))
                .monospace()
                .strong()
                .size(10.0)
                .color(c32(214, 138, 84, 255)),
        );
        h.label(
            egui::RichText::new(format!("SCORE {}", ui.labyrinth.score))
                .monospace()
                .size(9.5)
                .color(c32(127, 227, 181, 255)),
        );
        h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
            if r.small_button("↻ New")
                .on_hover_text("Generate a fresh random 19x15 3D copper labyrinth from Floor 01")
                .clicked()
            {
                let roster = current_agent_roster(ui);
                let salt = (now_secs * 10000.0) as u64 ^ (ui.labyrinth.moves as u64).wrapping_mul(31);
                let ws = tree.root().name.clone();
                ui.labyrinth.start_new_run(&ws, salt, &roster);
            }
            if r.small_button("? Guide")
                .on_hover_text("Show How to Play instructions inside 3D Labyrinth (H)")
                .clicked()
            {
                ui.labyrinth.active_3d_mode = true;
                state.labyrinth_3d_active = true;
                ui.labyrinth.show_help = true;
            }
            r.label(
                egui::RichText::new(format!("BEST FL {:02}", ui.labyrinth.best_floor))
                    .monospace()
                    .size(9.0)
                    .color(c32(148, 163, 184, 255)),
            );
        });
    });

    card.horizontal_wrapped(|h| {
        h.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
        for mode in [
            LabyrinthPaceMode::Hybrid,
            LabyrinthPaceMode::LiveAiOnly,
            LabyrinthPaceMode::SoloTurnBased,
        ] {
            let active = ui.labyrinth.pace_mode == mode;
            if h.selectable_label(active, egui::RichText::new(mode.label()).monospace().size(9.2))
                .clicked()
                && !active
            {
                ui.labyrinth.pace_mode = mode;
                ui.labyrinth.save(cfg_dir);
            }
        }
        h.add_space(4.0);
        let mut pips = String::from("AMMO ");
        for i in 0..MAX_AMMO {
            pips.push(if i < ui.labyrinth.ammo { '■' } else { '□' });
        }
        h.label(
            egui::RichText::new(pips)
                .monospace()
                .strong()
                .size(9.4)
                .color(if ui.labyrinth.ammo > 0 {
                    c32(251, 191, 36, 255)
                } else {
                    c32(100, 116, 139, 255)
                }),
        )
        .on_hover_text(format!(
            "Earned Breach Ammo ({}/{MAX_AMMO}) · Capacitor {}/{CAPACITOR_STEPS}",
            ui.labyrinth.ammo, ui.labyrinth.capacitor
        ));
    });

    card.add_space(4.0);
    card.label(
        egui::RichText::new(&ui.labyrinth.status_line)
            .monospace()
            .size(9.2)
            .color(if ui.labyrinth.game_over {
                c32(248, 113, 113, 255)
            } else {
                c32(180, 195, 215, 255)
            }),
    );
    card.label(
        egui::RichText::new("WASD/Arrows: Move · Shift+WASD or Z/X: Turn · Drag: Orbit · Space/R-Click: Breach · Esc: Exit")
            .size(9.0)
            .color(c32(120, 140, 168, 255)),
    );

    // 3. Dedicated Non-Game NINETENTWO Signature & Link Footer
    card.add_space(5.0);
    card.separator();
    card.horizontal(|h| {
        let (emblem_rect, _) = h.allocate_exact_size(egui::vec2(13.0, 18.0), egui::Sense::hover());
        paint_ninetentwo_voxel_glyph(h.painter(), emblem_rect, false, now_secs);
        h.label(
            egui::RichText::new("NINETENTWO")
                .monospace()
                .strong()
                .size(9.5)
                .color(c32(214, 138, 84, 255)),
        );
        h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
            if r.add(
                egui::Button::new(
                    egui::RichText::new("anticontainmentsystem.com")
                        .monospace()
                        .size(9.2)
                        .color(c32(56, 189, 248, 255)),
                )
                .frame(false),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Open https://anticontainmentsystem.com in your browser")
            .clicked()
            {
                ctx.open_url(egui::OpenUrl::new_tab("https://anticontainmentsystem.com"));
                state.status_toast = Some((
                    "Opened anticontainmentsystem.com".to_string(),
                    now_secs,
                    false,
                ));
            }
        });
    });
}

/// Floating 3D Adventure HUD strip + Tactical Corner Radar rendered cleanly over the 3D viewport
/// while NINETENTWO's 3D Third-Person Voxel Labyrinth is active.
pub(super) fn render_labyrinth_3d_hud_overlay(
    ctx: &egui::Context,
    platform: &PlatformHandle,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tree: &crate::scanner::ScannedTree,
    now_secs: f64,
) {
    if !ui.labyrinth.active_3d_mode
        || !ui
            .widgets
            .is_optional_installed(OptionalWidgetKind::VoxelLabyrinth)
    {
        return;
    }
    let cfg_dir = platform.0.config_dir();

    // 0. Live 3D-Projected VEXPL World Tags (Barriers with exact wait steps, Real File Shards,
    //    AI Sentinels with touched filenames/stuns, Workspace Folder Sectors & Exit!)
    //    Painted on a non-interactive layer so mouse orbit/clicks pass straight through!
    {
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("labyrinth_3d_world_labels"),
        ));
        for lbl in &ui.labyrinth.projected_labels {
            let [r, g, b] = lbl.rgb;
            let accent = c32(r, g, b, 245);
            let is_sector = lbl.kind == crate::labyrinth::ProjectedLabKind::Sector;
            let is_barrier = lbl.kind == crate::labyrinth::ProjectedLabKind::Barrier;
            let title_size = if is_barrier { 10.5 } else if is_sector { 9.2 } else { 9.6 };
            let sub_size = if is_barrier { 8.8 } else { 8.4 };

            let title_galley = painter.layout_no_wrap(
                truncate_str(&lbl.title, 26),
                egui::FontId::monospace(title_size),
                if is_barrier {
                    c32(254, 243, 199, 255)
                } else {
                    accent
                },
            );
            let sub_galley = if lbl.subtitle.is_empty() {
                None
            } else {
                Some(painter.layout_no_wrap(
                    truncate_str(&lbl.subtitle, 28),
                    egui::FontId::monospace(sub_size),
                    c32(203, 213, 225, if is_sector { 195 } else { 235 }),
                ))
            };
            let w = title_galley
                .size()
                .x
                .max(sub_galley.as_ref().map(|g| g.size().x).unwrap_or(0.0))
                + 10.0;
            let h = title_galley.size().y
                + sub_galley.as_ref().map(|g| g.size().y + 1.0).unwrap_or(0.0)
                + 6.0;
            let center = egui::pos2(lbl.screen_pos[0], lbl.screen_pos[1]);
            let box_rect = egui::Rect::from_center_size(center, egui::vec2(w, h));

            let bg_alpha = if is_sector { 155 } else if is_barrier { 235 } else { 205 };
            let fill = if is_barrier {
                c32(48, 28, 6, bg_alpha)
            } else {
                c32(8, 13, 24, bg_alpha)
            };
            painter.rect_filled(box_rect, 0.0, fill);
            painter.rect_stroke(
                box_rect,
                0.0,
                egui::Stroke::new(
                    if is_barrier { 1.3_f32 } else { 0.9_f32 },
                    c32(r, g, b, if is_sector { 125 } else { 210 }),
                ),
                egui::StrokeKind::Inside,
            );
            let t_pos = egui::pos2(
                box_rect.center().x - title_galley.size().x * 0.5,
                box_rect.top() + 3.0,
            );
            let t_h = title_galley.size().y;
            painter.galley(t_pos, title_galley, accent);
            if let Some(sg) = sub_galley {
                let s_pos = egui::pos2(
                    box_rect.center().x - sg.size().x * 0.5,
                    box_rect.top() + 4.0 + t_h,
                );
                painter.galley(s_pos, sg, c32(203, 213, 225, 235));
            }
        }
    }

    // 1. Sleek Compact Top-Center 3D Adventure HUD Bar (strictly centered inside the open 3D viewport!)
    let left_inset = if ui.drawer_open {
        ui.left_panel_width
    } else {
        0.0
    };
    let right_inset = if ui.right_panel_open {
        ui.right_panel_width
    } else {
        0.0
    };
    let vp_center_offset_x = (left_inset - right_inset) * 0.5;
    let open_vp_w = (ctx.screen_rect().width() - left_inset - right_inset - 32.0).max(420.0);

    egui::Area::new(egui::Id::new("labyrinth_3d_top_hud"))
        .anchor(egui::Align2::CENTER_TOP, [vp_center_offset_x, 74.0])
        .order(egui::Order::Foreground)
        .show(ctx, |area| {
            egui::Frame::NONE
                .fill(c32(8, 13, 24, 232))
                .stroke(egui::Stroke::new(1.2_f32, c32(214, 138, 84, 195)))
                .corner_radius(egui::CornerRadius::ZERO)
                .inner_margin(egui::Margin::symmetric(9, 5))
                .show(area, |hud| {
                    hud.set_max_width(open_vp_w.min(620.0));
                    hud.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);
                    hud.horizontal(|h| {
                        let (em_rect, _) =
                            h.allocate_exact_size(egui::vec2(12.0, 17.0), egui::Sense::hover());
                        paint_ninetentwo_voxel_glyph(
                            h.painter(),
                            em_rect,
                            ui.labyrinth.breach_armed,
                            now_secs,
                        );
                        h.label(
                            egui::RichText::new("LABYRINTH")
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(c32(236, 170, 118, 255)),
                        )
                        .on_hover_text("NINETENTWO's Voxel Labyrinth");
                        h.separator();
                        h.label(
                            egui::RichText::new(format!("FL {:02}", ui.labyrinth.floor))
                                .monospace()
                                .strong()
                                .size(9.8)
                                .color(c32(56, 189, 248, 255)),
                        );
                        h.label(
                            egui::RichText::new(format!("{}", ui.labyrinth.score))
                                .monospace()
                                .size(9.5)
                                .color(c32(127, 227, 181, 255)),
                        )
                        .on_hover_text("Score");
                        if ui.labyrinth.combo >= 2 {
                            h.label(
                                egui::RichText::new(format!("x{}", ui.labyrinth.combo.min(4)))
                                    .monospace()
                                    .strong()
                                    .size(9.2)
                                    .color(c32(244, 114, 182, 255)),
                            )
                            .on_hover_text("Active Annoyance Purge Combo Multiplier");
                        }
                        if ui.labyrinth.shield_active {
                            h.label(
                                egui::RichText::new("AEGIS")
                                    .monospace()
                                    .strong()
                                    .size(9.0)
                                    .color(c32(236, 170, 118, 255)),
                            )
                            .on_hover_text("Copper Aegis Shield active (earned from VEXPL Git commit) — deflects 1 Sentinel hit");
                        }
                        h.separator();
                        let mut pips = String::new();
                        for i in 0..MAX_AMMO {
                            pips.push(if i < ui.labyrinth.ammo { '■' } else { '□' });
                        }
                        h.label(
                            egui::RichText::new(pips)
                                .monospace()
                                .strong()
                                .size(9.8)
                                .color(if ui.labyrinth.ammo > 0 {
                                    c32(251, 191, 36, 255)
                                } else {
                                    c32(100, 116, 139, 255)
                                }),
                        )
                        .on_hover_text(format!("Breach Ammo ({}/{MAX_AMMO})", ui.labyrinth.ammo));
                        let can_b = ui.labyrinth.ammo > 0 && !ui.labyrinth.game_over;
                        let armed = ui.labyrinth.breach_armed;
                        if h.add_enabled(
                            can_b,
                            egui::Button::new(
                                egui::RichText::new(if armed { "ARMED" } else { "BREACH" })
                                    .monospace()
                                    .strong()
                                    .size(9.0)
                                    .color(c32(248, 250, 252, 255)),
                            )
                            .small()
                            .fill(if armed {
                                c32(108, 42, 168, 240)
                            } else {
                                c32(34, 24, 62, 225)
                            })
                            .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 200))),
                        )
                        .on_hover_text("Fire Breach / EMP (Space or Right-Click)")
                        .clicked()
                        {
                            let facing = ui.labyrinth.facing;
                            if !ui.labyrinth.fire_breach(facing, now_secs) {
                                ui.labyrinth.breach_armed = !ui.labyrinth.breach_armed;
                            }
                        }
                        if h.add_enabled(
                            !ui.labyrinth.game_over,
                            egui::Button::new(
                                egui::RichText::new("WAIT [F]")
                                    .monospace()
                                    .strong()
                                    .size(9.0)
                                    .color(c32(254, 243, 199, 255)),
                            )
                            .small()
                            .fill(c32(48, 34, 14, 225))
                            .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 175))),
                        )
                        .on_hover_text("Wait 1 step in place (F) — ticks Amber Barrier countdowns & Sentinel stuns")
                        .clicked()
                        {
                            ui.labyrinth.wait_step(&cfg_dir);
                        }
                        if let Some((bcnt, min_t)) = ui.labyrinth.barrier_summary() {
                            let s = if min_t == 1 { "" } else { "s" };
                            h.label(
                                egui::RichText::new(format!("B:{bcnt} ({min_t}t)"))
                                    .monospace()
                                    .strong()
                                    .size(9.0)
                                    .color(c32(251, 191, 36, 255)),
                            )
                            .on_hover_text(format!(
                                "{bcnt} AI Barrier(s) active — nearest clears in {min_t} step{s} (press F to wait or Space to Breach)"
                            ));
                        }
                        h.separator();
                        if h.small_button(if ui.labyrinth.show_vexpl_dock { "VEXPL ●" } else { "VEXPL ○" })
                            .on_hover_text("Toggle Live VEXPL Link panel")
                            .clicked()
                        {
                            ui.labyrinth.show_vexpl_dock = !ui.labyrinth.show_vexpl_dock;
                        }
                        if h.small_button("?")
                            .on_hover_text("Toggle How to Play instructions (H)")
                            .clicked()
                        {
                            ui.labyrinth.show_help = !ui.labyrinth.show_help;
                        }
                        if h.small_button("↻")
                            .on_hover_text("New Labyrinth Run")
                            .clicked()
                        {
                            let roster = current_agent_roster(ui);
                            let salt = (now_secs * 10000.0) as u64
                                ^ (ui.labyrinth.moves as u64).wrapping_mul(31);
                            let ws = tree.root().name.clone();
                            ui.labyrinth.start_new_run(&ws, salt, &roster);
                        }
                        if h.add(
                            egui::Button::new(
                                egui::RichText::new("← Esc")
                                    .monospace()
                                    .size(9.0)
                                    .color(c32(226, 232, 240, 255)),
                            )
                            .small()
                            .fill(c32(24, 38, 58, 230))
                            .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 160))),
                        )
                        .on_hover_text("Exit back to VEXPL (Esc)")
                        .clicked()
                        {
                            ui.labyrinth.active_3d_mode = false;
                            state.labyrinth_3d_active = false;
                        }
                    });
                    hud.add_space(2.0);
                    hud.horizontal(|h| {
                        // Live VEXPL Context Feed (Workspace, Current Folder Zone, Active 3D VIEW, Git)
                        if let Some(sec) = ui
                            .labyrinth
                            .sector_at(ui.labyrinth.player_x, ui.labyrinth.player_y)
                        {
                            let [br, bg, bb] = sec.biome.rgb();
                            h.label(
                                egui::RichText::new(format!(
                                    "{}/ [{}·{}]",
                                    truncate_str(&sec.name, 12),
                                    sec.biome.tag(),
                                    sec.biome.perk_short()
                                ))
                                .monospace()
                                .strong()
                                .size(8.8)
                                .color(c32(br, bg, bb, 250)),
                            )
                            .on_hover_text(format!(
                                "Real VEXPL Folder Biome: {} ({})",
                                sec.biome.tag(),
                                sec.biome.perk_short()
                            ));
                        } else if !ui.labyrinth.vexpl_sector_label.is_empty() {
                            h.label(
                                egui::RichText::new(format!(
                                    "SECTOR:{}",
                                    truncate_str(&ui.labyrinth.vexpl_sector_label, 16)
                                ))
                                .monospace()
                                .size(8.8)
                                .color(c32(56, 189, 248, 235)),
                            );
                        }
                        h.label(
                            egui::RichText::new(format!("VIEW:{}", ui.labyrinth.vexpl_overlay_tag))
                                .monospace()
                                .size(8.8)
                                .color(c32(192, 132, 252, 235)),
                        );
                        if !ui.labyrinth.vexpl_git_branch.is_empty() {
                            h.label(
                                egui::RichText::new(format!(
                                    "git:{}({})",
                                    truncate_str(&ui.labyrinth.vexpl_git_branch, 10),
                                    ui.labyrinth.vexpl_git_dirty
                                ))
                                .monospace()
                                .size(8.8)
                                .color(if ui.labyrinth.vexpl_git_dirty > 0 {
                                    c32(251, 191, 36, 235)
                                } else {
                                    c32(127, 227, 181, 235)
                                }),
                            );
                        }
                        h.separator();
                        h.label(
                            egui::RichText::new(truncate_str(&ui.labyrinth.status_line, 44))
                                .monospace()
                                .size(8.8)
                                .color(if ui.labyrinth.game_over {
                                    c32(248, 113, 113, 255)
                                } else if ui.labyrinth.breach_armed {
                                    c32(216, 180, 254, 255)
                                } else {
                                    c32(203, 213, 225, 255)
                                }),
                        );
                    });
                });
        });

    // 2. Bottom-Left Tactical Radar (anchored cleanly ABOVE the bottom control strip; freely draggable!)
    let radar_x = if ui.drawer_open {
        ui.left_panel_width + 16.0
    } else {
        16.0
    };
    let screen = ctx.screen_rect();
    let mut radar_area =
        egui::Area::new(egui::Id::new("labyrinth_3d_corner_radar")).order(egui::Order::Foreground);
    if let Some([rx, ry]) = ui.labyrinth.radar_pos {
        let clamped_x = rx.clamp(
            screen.left() + 8.0,
            (screen.right() - 190.0).max(screen.left() + 8.0),
        );
        let clamped_y = ry.clamp(
            screen.top() + 56.0,
            (screen.bottom() - 170.0).max(screen.top() + 56.0),
        );
        ui.labyrinth.radar_pos = Some([clamped_x, clamped_y]);
        radar_area = radar_area.fixed_pos(egui::pos2(clamped_x, clamped_y));
    } else {
        radar_area = radar_area.anchor(egui::Align2::LEFT_BOTTOM, [radar_x, -50.0]);
    }
    let mut radar_drag_delta = egui::Vec2::ZERO;
    let mut reset_radar_pos = false;
    let area_resp = radar_area.show(ctx, |area| {
        egui::Frame::NONE
            .fill(c32(8, 13, 24, 232))
            .stroke(egui::Stroke::new(1.0_f32, c32(214, 138, 84, 180)))
            .corner_radius(egui::CornerRadius::ZERO)
            .inner_margin(egui::Margin::same(6))
            .show(area, |box_ui| {
                box_ui.horizontal(|h| {
                    let drag_lbl = h.add(
                        egui::Label::new(
                            egui::RichText::new("⋮⋮ TACTICAL RADAR")
                                .monospace()
                                .strong()
                                .size(8.8)
                                .color(c32(214, 138, 84, 255)),
                        )
                        .sense(egui::Sense::drag()),
                    );
                    if drag_lbl.hovered() || drag_lbl.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if drag_lbl.dragged() {
                        radar_drag_delta += drag_lbl.drag_delta();
                    }
                    drag_lbl.on_hover_text("Drag anywhere to reposition Tactical Radar");
                    h.label(
                        egui::RichText::new(format!("· {}", ui.labyrinth.pace_mode.label()))
                            .monospace()
                            .size(8.6)
                            .color(c32(148, 163, 184, 255)),
                    );
                    if ui.labyrinth.radar_pos.is_some()
                        && h.small_button("↺")
                            .on_hover_text("Snap Tactical Radar back to bottom-left")
                            .clicked()
                    {
                        reset_radar_pos = true;
                    }
                });
                box_ui.add_space(3.0);
                let (rrect, map_resp) =
                    box_ui.allocate_exact_size(egui::vec2(171.0, 135.0), egui::Sense::drag());
                if map_resp.hovered() || map_resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
                if map_resp.dragged() {
                    radar_drag_delta += map_resp.drag_delta();
                }
                paint_labyrinth_mini_radar(box_ui.painter(), rrect, &ui.labyrinth, now_secs);
            });
    });
    if reset_radar_pos {
        ui.labyrinth.radar_pos = None;
    } else if radar_drag_delta != egui::Vec2::ZERO {
        let cur = area_resp.response.rect.min;
        let nx = (cur.x + radar_drag_delta.x).clamp(
            screen.left() + 8.0,
            (screen.right() - 190.0).max(screen.left() + 8.0),
        );
        let ny = (cur.y + radar_drag_delta.y).clamp(
            screen.top() + 56.0,
            (screen.bottom() - 170.0).max(screen.top() + 56.0),
        );
        ui.labyrinth.radar_pos = Some([nx, ny]);
    }

    // 2a. Live VEXPL Link Telemetry & Workspace Mirror Dock (Top-Right, strictly read-only!)
    if ui.labyrinth.show_vexpl_dock {
        let right_off_x = if ui.right_panel_open {
            -(ui.right_panel_width + 16.0)
        } else {
            -16.0
        };
        egui::Area::new(egui::Id::new("labyrinth_3d_vexpl_link_dock"))
            .anchor(egui::Align2::RIGHT_TOP, [right_off_x, 142.0])
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                egui::Frame::NONE
                    .fill(c32(8, 13, 24, 228))
                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 165)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::same(8))
                    .show(area, |dock| {
                        dock.set_width(246.0);
                        dock.horizontal(|h| {
                            h.label(
                                egui::RichText::new("LIVE VEXPL LINK")
                                    .monospace()
                                    .strong()
                                    .size(9.4)
                                    .color(c32(56, 189, 248, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("×").clicked() {
                                    ui.labyrinth.show_vexpl_dock = false;
                                }
                                r.label(
                                    egui::RichText::new(format!("VIEW:{}", ui.labyrinth.vexpl_overlay_tag))
                                        .monospace()
                                        .size(8.8)
                                        .color(c32(192, 132, 252, 240)),
                                );
                            });
                        });
                        dock.separator();

                        // Workspace & Current Quadrant Zone
                        if !ui.labyrinth.vexpl_sector_label.is_empty() {
                            dock.label(
                                egui::RichText::new(format!(
                                    "WS: {}",
                                    truncate_str(&ui.labyrinth.vexpl_sector_label, 30)
                                ))
                                .monospace()
                                .size(8.8)
                                .color(c32(215, 224, 238, 255)),
                            );
                        }
                        if let Some(sec) = ui
                            .labyrinth
                            .sector_at(ui.labyrinth.player_x, ui.labyrinth.player_y)
                        {
                            let [br, bg, bb] = sec.biome.rgb();
                            dock.label(
                                egui::RichText::new(format!(
                                    "IN: {}/ ({}f · {})",
                                    truncate_str(&sec.name, 15),
                                    sec.file_count,
                                    crate::labyrinth::format_short_bytes(sec.total_bytes),
                                ))
                                .monospace()
                                .size(8.6)
                                .color(c32(br, bg, bb, 250)),
                            );
                            dock.label(
                                egui::RichText::new(format!(
                                    "BIOME: {} · {}",
                                    sec.biome.tag(),
                                    sec.biome.perk_short()
                                ))
                                .monospace()
                                .strong()
                                .size(8.4)
                                .color(c32(br, bg, bb, 235)),
                            );
                        }

                        // Real Live Workspace Annoyances currently haunting this floor!
                        if !ui.labyrinth.sentinels.is_empty() {
                            dock.add_space(3.0);
                            dock.label(
                                egui::RichText::new(format!(
                                    "WORKSPACE ANNOYANCES ({})",
                                    ui.labyrinth.sentinels.len()
                                ))
                                .monospace()
                                .strong()
                                .size(8.3)
                                .color(c32(248, 113, 113, 240)),
                            );
                            for s in ui.labyrinth.sentinels.iter().take(4) {
                                dock.horizontal(|row| {
                                    row.spacing_mut().item_spacing.x = 4.0;
                                    row.label(
                                        egui::RichText::new(format!("[{}]", s.callsign))
                                            .monospace()
                                            .strong()
                                            .size(8.2)
                                            .color(rgb32(s.rgb)),
                                    );
                                    let detail = if s.stunned_turns > 0 {
                                        format!("STUNNED {}t (hit to purge!)", s.stunned_turns)
                                    } else {
                                        truncate_str(&s.last_file, 22)
                                    };
                                    row.label(
                                        egui::RichText::new(detail)
                                            .monospace()
                                            .size(8.2)
                                            .color(c32(203, 213, 225, 235)),
                                    );
                                });
                            }
                        }

                        // Live Active 3D VIEW Gameplay Effect
                        let rule_txt = match ui.labyrinth.vexpl_overlay_tag.as_str() {
                            "Git" => "GIT RULE: Dirty file shards +25 · Commit = Aegis",
                            "Heat" => "HEAT RULE: Hot file shards +25 · Thermal seams",
                            "Size" => "SIZE RULE: Heavy file shards +25 · Cyan pipes",
                            _ => "STD RULE: Real files = Shards · AI edits = Barriers",
                        };
                        dock.label(
                            egui::RichText::new(rule_txt)
                                .monospace()
                                .size(8.3)
                                .color(c32(148, 163, 184, 240)),
                        );

                        // Active Barriers Countdown Summary
                        if let Some((bcnt, min_t)) = ui.labyrinth.barrier_summary() {
                            let s = if min_t == 1 { "" } else { "s" };
                            dock.add_space(3.0);
                            dock.label(
                                egui::RichText::new(format!(
                                    "WAIT: {bcnt} barrier{} · clears in {min_t} step{s} (F)",
                                    if bcnt == 1 { "" } else { "s" }
                                ))
                                .monospace()
                                .strong()
                                .size(8.8)
                                .color(c32(251, 191, 36, 255)),
                            );
                        }

                        if ui.labyrinth.vexpl_watchdog_alerts > 0 {
                            dock.label(
                                egui::RichText::new(format!(
                                    "WATCHDOG ALERTS: {}",
                                    ui.labyrinth.vexpl_watchdog_alerts
                                ))
                                .monospace()
                                .size(8.5)
                                .color(c32(251, 191, 36, 235)),
                            );
                        }

                        dock.add_space(4.0);
                        dock.separator();
                        dock.label(
                            egui::RichText::new("LIVE VEXPL -> LABYRINTH FEED")
                                .monospace()
                                .strong()
                                .size(8.4)
                                .color(c32(214, 138, 84, 245)),
                        );
                        if ui.labyrinth.vexpl_feed.is_empty() {
                            let agents_str = if ui.registered_agents.is_empty() {
                                "Watching disk & Git events".to_string()
                            } else {
                                let names: Vec<String> = ui
                                    .registered_agents
                                    .iter()
                                    .take(3)
                                    .map(|a| a.name.clone())
                                    .collect();
                                format!("Linked: {}", names.join(", "))
                            };
                            dock.label(
                                egui::RichText::new(truncate_str(&agents_str, 34))
                                    .monospace()
                                    .size(8.3)
                                    .color(c32(148, 163, 184, 225)),
                            );
                        } else {
                            for item in ui.labyrinth.vexpl_feed.iter().take(5) {
                                dock.horizontal(|row| {
                                    row.spacing_mut().item_spacing.x = 4.0;
                                    row.label(
                                        egui::RichText::new(format!("[{}]", item.tag))
                                            .monospace()
                                            .strong()
                                            .size(8.3)
                                            .color(rgb32(item.rgb)),
                                    );
                                    row.label(
                                        egui::RichText::new(truncate_str(&item.text, 27))
                                            .monospace()
                                            .size(8.3)
                                            .color(c32(203, 213, 225, 240)),
                                    );
                                });
                            }
                        }
                    });
            });
    }

    // 2b. Compact Single-Line Bottom Control Strip (centered inside the open 3D viewport, always on top!)
    egui::Area::new(egui::Id::new("labyrinth_3d_bottom_controls"))
        .anchor(egui::Align2::CENTER_BOTTOM, [vp_center_offset_x, -12.0])
        .order(egui::Order::Foreground)
        .show(ctx, |area| {
            egui::Frame::NONE
                .fill(c32(8, 13, 24, 232))
                .stroke(egui::Stroke::new(1.0_f32, c32(214, 138, 84, 145)))
                .corner_radius(egui::CornerRadius::ZERO)
                .inner_margin(egui::Margin::symmetric(9, 5))
                .show(area, |bar| {
                    bar.set_max_width(open_vp_w);
                    bar.label(
                        egui::RichText::new(
                            "WASD: Move · Shift+WASD / Z X: Turn · F: Wait · Drag/QE: Orbit · Space: Breach · H: Guide · Esc: Exit",
                        )
                        .monospace()
                        .size(8.8)
                        .color(c32(205, 218, 236, 250)),
                    );
                });
        });

    // 2c. How to Play Instructions Overlay (Order::Tooltip -> strictly ABOVE all other modal windows!)
    if ui.labyrinth.show_help && !ui.labyrinth.game_over {
        egui::Area::new(egui::Id::new("labyrinth_3d_help_guide"))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 12.0])
            .order(egui::Order::Tooltip)
            .show(ctx, |area| {
                egui::Frame::NONE
                    .fill(c32(9, 14, 24, 248))
                    .stroke(egui::Stroke::new(1.4_f32, c32(214, 138, 84, 225)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::same(16))
                    .show(area, |g| {
                        g.set_width(510.0);
                        g.horizontal(|h| {
                            let (er, _) =
                                h.allocate_exact_size(egui::vec2(14.0, 20.0), egui::Sense::hover());
                            paint_ninetentwo_voxel_glyph(h.painter(), er, false, now_secs);
                            h.label(
                                egui::RichText::new("HOW TO PLAY — NINETENTWO'S VOXEL LABYRINTH")
                                    .monospace()
                                    .strong()
                                    .size(12.0)
                                    .color(c32(236, 170, 118, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("×").clicked() {
                                    ui.labyrinth.show_help = false;
                                    ui.labyrinth.save(&cfg_dir);
                                }
                            });
                        });
                        g.add_space(6.0);
                        g.label(
                            egui::RichText::new(
                                "Navigate your copper character through the procedural 3D labyrinth to the glowing Emerald Voxel Portal while evading AI Sentinels driven by live VEXPL activity.",
                            )
                            .size(10.8)
                            .color(c32(215, 224, 238, 255)),
                        );
                        g.add_space(8.0);
                        g.separator();
                        g.add_space(6.0);

                        g.label(
                            egui::RichText::new("CONTROLS")
                                .monospace()
                                .strong()
                                .size(9.8)
                                .color(c32(56, 189, 248, 255)),
                        );
                        g.add_space(3.0);
                        for (k, desc) in [
                            ("W A S D  /  Arrows", "Move down corridors (tap or hold, relative to camera)"),
                            ("Shift+WASD  /  Z X", "Turn character in place without moving (aim Breach)"),
                            ("F  (or WAIT button)", "Wait 1 step in place — ticks down Amber Barrier steps"),
                            ("Mouse Drag  /  Q E", "Orbit 3rd-person camera around your character (yaw & pitch)"),
                            ("Mouse Scroll  /  R", "Zoom camera in & out  ·  R resets camera angle"),
                            ("Space  /  Right-Click", "Fire Breach / EMP (uses 1 earned Ammo charge)"),
                            ("H  /  Esc", "Toggle this Guide  ·  Exit back to VEXPL file explorer"),
                        ] {
                            g.horizontal(|r| {
                                r.label(
                                    egui::RichText::new(format!("{k:<22}"))
                                        .monospace()
                                        .strong()
                                        .size(9.6)
                                        .color(c32(248, 250, 252, 255)),
                                );
                                r.label(
                                    egui::RichText::new(desc)
                                        .size(10.0)
                                        .color(c32(180, 195, 215, 255)),
                                );
                            });
                        }

                        g.add_space(8.0);
                        g.label(
                            egui::RichText::new("WORLD OBJECTS & EARNED AMMO")
                                .monospace()
                                .strong()
                                .size(9.8)
                                .color(c32(251, 191, 36, 255)),
                        );
                        g.add_space(3.0);
                        for (col, title, desc) in [
                            (
                                c32(251, 191, 36, 255),
                                "Spinning Amber Cubes (Shards)",
                                "Walk over them to earn +1 Breach Ammo (max 5). Navigating folders in VEXPL also charges ammo.",
                            ),
                            (
                                c32(214, 138, 84, 255),
                                "Live VEXPL Workspace Annoyance Enemies",
                                "Hollow copper Sentinels embody real workspace issues ([DIRTY] Drift, [BLOAT] 2-HP Storage Hog, [ALERT] Watchdog, [AI] Thrash, [DUP] Mirror Clone, [LINK] Wall-Phasing Phantom, [JUNK] 1-hit Clutter). EMP hits stun & knock back; hitting a stunned enemy PURGES it for x2-x4 Combo!",
                            ),
                            (
                                c32(245, 158, 11, 255),
                                "Tall Amber Barriers & Interior Walls",
                                "AI edits & Dirty Drift drop glowing Amber Barriers (auto-decay in 5 steps — press F to Wait, or 2x faster in DOCS biome). Use 1 Breach charge to shatter barriers or melt shortcuts through interior copper walls.",
                            ),
                            (
                                c32(127, 227, 181, 255),
                                "Folder Biomes & Emerald Voxel Portal",
                                "Your real VEXPL subfolders become 4 live biomes (CODE: +1 EMP range · DOCS: 2x barrier decay · CONFIG: fast capacitor · VAULT: 2x score · BLOAT: cleanup bounty). Reach the Emerald Portal for +1 Ammo and the next floor.",
                            ),
                            (
                                c32(56, 189, 248, 255),
                                "Overhead Glass Pipes & VEXPL Sync",
                                "VEXPL's active 3D VIEW (Std/Git/Size/Heat) colors the pipes; live AI events fire pulse orbs overhead. Real Git commits grant a 1-hit Copper Aegis Shield.",
                            ),
                        ] {
                            g.horizontal_wrapped(|r| {
                                r.label(egui::RichText::new("■").color(col).size(10.0));
                                r.label(egui::RichText::new(title).strong().size(10.0).color(col));
                                r.label(
                                    egui::RichText::new(format!("— {desc}"))
                                        .size(9.8)
                                        .color(c32(190, 204, 222, 255)),
                                );
                            });
                            g.add_space(2.0);
                        }

                        g.add_space(10.0);
                        g.horizontal(|h| {
                            if h.add(
                                egui::Button::new(
                                    egui::RichText::new("▸ Start Playing")
                                        .monospace()
                                        .strong()
                                        .size(11.0)
                                        .color(c32(254, 236, 218, 255)),
                                )
                                .min_size(egui::vec2(160.0, 28.0))
                                .fill(c32(94, 48, 18, 240))
                                .stroke(egui::Stroke::new(1.2_f32, c32(236, 170, 118, 240))),
                            )
                            .clicked()
                            {
                                ui.labyrinth.show_help = false;
                                ui.labyrinth.save(&cfg_dir);
                            }
                            h.label(
                                egui::RichText::new("Press H or click '? Guide' anytime to reopen")
                                    .size(9.5)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        });
                    });
            });
    }

    // 3. Clean Centered Game-Over Banner over 3D Viewport (above other modals)
    if ui.labyrinth.game_over {
        egui::Area::new(egui::Id::new("labyrinth_3d_gameover"))
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Tooltip)
            .show(ctx, |area| {
                egui::Frame::NONE
                    .fill(c32(10, 14, 24, 246))
                    .stroke(egui::Stroke::new(1.5_f32, c32(214, 138, 84, 235)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::same(18))
                    .show(area, |go| {
                        go.vertical_centered(|v| {
                            v.label(
                                egui::RichText::new("CONTAINED")
                                    .monospace()
                                    .strong()
                                    .size(20.0)
                                    .color(c32(248, 113, 113, 255)),
                            );
                            v.add_space(4.0);
                            v.label(
                                egui::RichText::new(format!(
                                    "FLOOR {:02} · SCORE {} · BEST FLOOR {:02}",
                                    ui.labyrinth.floor, ui.labyrinth.score, ui.labyrinth.best_floor
                                ))
                                .monospace()
                                .size(11.5)
                                .color(c32(226, 232, 240, 255)),
                            );
                            v.add_space(10.0);
                            v.horizontal(|h| {
                                if h.add(
                                    egui::Button::new("▸ Play Again (New 3D Labyrinth)")
                                        .fill(c32(94, 48, 18, 240))
                                        .stroke(egui::Stroke::new(1.2_f32, c32(236, 170, 118, 240))),
                                )
                                .clicked()
                                {
                                    let roster = current_agent_roster(ui);
                                    let salt = (now_secs * 10000.0) as u64
                                        ^ (ui.labyrinth.score as u64).wrapping_mul(17);
                                    let ws = tree.root().name.clone();
                                    ui.labyrinth.start_new_run(&ws, salt, &roster);
                                }
                                if h.button("← Exit to VEXPL").clicked() {
                                    ui.labyrinth.active_3d_mode = false;
                                    state.labyrinth_3d_active = false;
                                    ui.labyrinth.save(&cfg_dir);
                                }
                            });
                        });
                    });
            });
    }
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
                if t.selectable_label(ui.widget_library_tab == 0, "■ Optional Library")
                    .clicked()
                {
                    ui.widget_library_tab = 0;
                }
                if t.selectable_label(
                    ui.widget_library_tab == 1,
                    format!("■ Installed ({})", ui.widgets.total_installed_count()),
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
                    if r.small_button("↻ Reload")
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
                        egui::RichText::new(format!("■ {}", kind.name()))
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
                            egui::RichText::new("✓ Installed")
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
                            egui::RichText::new(format!("· {} · {}", def.author, src_tag))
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
                egui::RichText::new("1 · CREATE CUSTOM WIDGET TEMPLATE")
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(56, 189, 248, 255)),
            );
            card.label(
                egui::RichText::new(
                    "Generates a pre-styled widget folder (widget.toml, README.md, and live-push examples) matching VEXPL's 90° HUD so you can customize or share it.",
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
                            format!("Created starter widget '{}' — edit widget.toml & click Reload!", name),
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
                egui::RichText::new("2 · IMPORT COMMUNITY WIDGET (FOLDER OR .ZIP / .VEXPLWIDGET)")
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(127, 227, 181, 255)),
            );
            card.add_space(6.0);
            card.horizontal(|r| {
                if r.small_button("Browse Folder…").clicked() {
                    ui.browse_for_widget_folder = true;
                    ui.browse_in_progress = true;
                    platform
                        .0
                        .spawn_folder_picker(widgets_root_dir(cfg_dir), ui.browse_tx.clone());
                }
                if r.small_button("Browse .zip / .vexplwidget…").clicked() {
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
                        .hint_text("Path to widget folder or .zip archive…"),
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
                egui::RichText::new("3 · INTERNAL WIDGET BRIDGE API (LIVE DATA FROM ANY LANGUAGE)")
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
