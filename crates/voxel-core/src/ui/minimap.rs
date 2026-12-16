use super::*;

pub(super) fn render_pan_minimap(
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    active_name: &str,
    root_id: NodeId,
) {
    let screen = ctx.screen_rect();
    let map_w = 276.0_f32;
    let map_h = 192.0_f32;
    let win_w = map_w + 22.0; // includes frame margin
    let win_h = map_h + 102.0;
    let edge_pad = 14.0_f32;
    let snap_threshold = 42.0_f32;

    let min_x_screen = screen.left() + if ui.drawer_open { 408.0 } else { edge_pad };
    let max_x_screen = (screen.right() - edge_pad - win_w).max(min_x_screen);
    let min_y_screen = screen.top() + 82.0;
    let max_y_screen = (screen.bottom() - win_h - 14.0).max(min_y_screen);

    // Default spot: inline with the Right-side widgets column in the bottom-right corner
    let mut pos = ui
        .minimap_pos
        .unwrap_or_else(|| egui::pos2(max_x_screen, max_y_screen));

    if !ui.minimap_dragging {
        match ui.minimap_dock {
            MinimapDock::Left => pos.x = min_x_screen,
            MinimapDock::Right => pos.x = max_x_screen,
            MinimapDock::Floating => {}
        }
    }
    pos.x = pos.x.clamp(min_x_screen, max_x_screen);
    pos.y = pos.y.clamp(min_y_screen, max_y_screen);

    // Show magnetic snap edge guide rail while dragging near Left or Right edge
    if ui.minimap_dragging {
        let fg = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("minimap_snap_guide"),
        ));
        let near_left = (pos.x - min_x_screen).abs() <= snap_threshold;
        let near_right = (max_x_screen - pos.x).abs() <= snap_threshold;
        if near_left {
            let guide = egui::Rect::from_min_max(
                egui::pos2(min_x_screen - 8.0, min_y_screen),
                egui::pos2(min_x_screen - 3.0, screen.bottom() - 18.0),
            );
            fg.rect_filled(guide, egui::CornerRadius::ZERO, c32(56, 189, 248, 220));
        } else if near_right {
            let rx = max_x_screen + win_w + 4.0;
            let guide = egui::Rect::from_min_max(
                egui::pos2(rx, min_y_screen),
                egui::pos2(rx + 5.0, screen.bottom() - 18.0),
            );
            fg.rect_filled(guide, egui::CornerRadius::ZERO, c32(56, 189, 248, 220));
        }
    }

    let area_resp = egui::Area::new(egui::Id::new("pan_minimap_window"))
        .fixed_pos(pos)
        .order(egui::Order::Foreground)
        .show(ctx, |area| {
            egui::Frame::window(area.style())
                .fill(c32(9, 14, 28, 238))
                .stroke(egui::Stroke::new(
                    1.2_f32,
                    if ui.minimap_dragging || state.is_panning {
                        c32(56, 189, 248, 230)
                    } else {
                        c32(148, 163, 184, 90)
                    },
                ))
                .inner_margin(egui::Margin::same(10))
                .show(area, |box_ui| {
                    box_ui.set_width(map_w);

                    // Draggable header bar (drag to move minimap anywhere; snaps to left/right edges!)
                    let (hdr_rect, hdr_resp) = box_ui.allocate_exact_size(
                        egui::vec2(map_w, 22.0),
                        egui::Sense::drag(),
                    );
                    if hdr_resp.hovered() || hdr_resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    if hdr_resp.dragged() {
                        ui.minimap_dragging = true;
                        let d = hdr_resp.drag_delta();
                        pos.x = (pos.x + d.x).clamp(min_x_screen, max_x_screen);
                        pos.y = (pos.y + d.y).clamp(min_y_screen, max_y_screen);
                        ui.minimap_dock = MinimapDock::Floating;
                    } else if hdr_resp.drag_stopped() {
                        ui.minimap_dragging = false;
                        // Magnetic edge snapping when released near Left or Right edge
                        if (pos.x - min_x_screen).abs() <= snap_threshold {
                            pos.x = min_x_screen;
                            ui.minimap_dock = MinimapDock::Left;
                        } else if (max_x_screen - pos.x).abs() <= snap_threshold {
                            pos.x = max_x_screen;
                            ui.minimap_dock = MinimapDock::Right;
                        } else {
                            ui.minimap_dock = MinimapDock::Floating;
                        }
                    }

                    // Render header controls cleanly inside hdr_rect
                    let mut hdr_ui = box_ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(hdr_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    hdr_ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);

                    let dock_tag = match ui.minimap_dock {
                        MinimapDock::Left => "L",
                        MinimapDock::Right => "R",
                        MinimapDock::Floating => "•",
                    };
                    let status_dot = if state.is_panning {
                        egui::RichText::new("⋮⋮ ● PANNING").color(c32(56, 189, 248, 255))
                    } else {
                        egui::RichText::new(format!("⋮⋮ MAP [{dock_tag}]"))
                            .color(c32(203, 213, 225, 255))
                    };
                    hdr_ui
                        .label(status_dot.monospace().strong().size(10.5))
                        .on_hover_text("Drag header to move minimap (snaps to left/right edges)");

                    hdr_ui.label(
                        egui::RichText::new(format!(
                            "X {:+.1} Y {:+.1}",
                            state.camera_pan.x, state.camera_pan.y
                        ))
                        .monospace()
                        .size(10.0)
                        .color(c32(148, 163, 184, 255)),
                    );

                    hdr_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        let pin_btn = egui::Button::new(
                            egui::RichText::new(if ui.minimap_pinned { "📌" } else { "📍" })
                                .size(11.0),
                        )
                        .fill(if ui.minimap_pinned {
                            c32(56, 189, 248, 65)
                        } else {
                            c32(30, 41, 59, 160)
                        });
                        if r.add(pin_btn)
                            .on_hover_text("Pin/unpin Pan Minimap (M)")
                            .clicked()
                        {
                            ui.minimap_pinned = !ui.minimap_pinned;
                        }
                        let away_from_default = ui.minimap_dock != MinimapDock::Right
                            || (pos.y - max_y_screen).abs() > 8.0;
                        if away_from_default
                            && r.small_button("↩")
                                .on_hover_text("Return minimap to default bottom-right inline corner")
                                .clicked()
                        {
                            ui.minimap_dock = MinimapDock::Right;
                            pos = egui::pos2(max_x_screen, max_y_screen);
                        }
                    });

                    box_ui.add_space(4.0);
                    render_minimap_canvas_and_footer(
                        box_ui,
                        state,
                        active_name,
                        root_id,
                        map_w,
                        map_h,
                    );
                });
        });

    let _ = area_resp;
    ui.minimap_pos = Some(pos);
}

pub(super) fn render_minimap_canvas_and_footer(
    box_ui: &mut egui::Ui,
    state: &mut VoxelWorldState,
    active_name: &str,
    root_id: NodeId,
    map_w: f32,
    map_h: f32,
) {
                    // Compute world bounding box covering all visible voxels + current camera frustum
                    let fov_rad = 42.0_f32.to_radians();
                    let view_h = 2.0 * state.camera_z * (fov_rad * 0.5).tan();
                    let view_w = view_h * state.viewport_aspect;

                    let mut min_x = -8.0_f32;
                    let mut max_x = 8.0_f32;
                    let mut min_y = -6.0_f32;
                    let mut max_y = 6.0_f32;

                    for n in &state.minimap_nodes {
                        let hs = n.size * 0.5 + 1.5;
                        min_x = min_x.min(n.pos.x - hs);
                        max_x = max_x.max(n.pos.x + hs);
                        min_y = min_y.min(n.pos.y - hs);
                        max_y = max_y.max(n.pos.y + hs);
                    }
                    min_x = min_x.min(state.camera_pan.x - view_w * 0.55);
                    max_x = max_x.max(state.camera_pan.x + view_w * 0.55);
                    min_y = min_y.min(state.camera_pan.y - view_h * 0.55);
                    max_y = max_y.max(state.camera_pan.y + view_h * 0.55);

                    let span_x = (max_x - min_x).max(6.0);
                    let span_y = (max_y - min_y).max(6.0);
                    let center_x = (min_x + max_x) * 0.5;
                    let center_y = (min_y + max_y) * 0.5;

                    let (rect, resp) = box_ui.allocate_exact_size(
                        egui::vec2(map_w, map_h),
                        egui::Sense::click_and_drag(),
                    );
                    let painter = box_ui.painter_at(rect);

                    // Dark tactical map canvas background
                    painter.rect_filled(
                        rect,
                        egui::CornerRadius::ZERO,
                        c32(6, 10, 20, 255),
                    );
                    painter.rect_stroke(
                        rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0_f32, c32(51, 65, 85, 160)),
                        egui::StrokeKind::Inside,
                    );

                    // Uniform scale so aspect ratio is preserved cleanly
                    let pad = 12.0_f32;
                    let scale = ((rect.width() - pad * 2.0) / span_x)
                        .min((rect.height() - pad * 2.0) / span_y);

                    let world_to_map = |wx: f32, wy: f32| -> egui::Pos2 {
                        egui::pos2(
                            rect.center().x + (wx - center_x) * scale,
                            rect.center().y - (wy - center_y) * scale,
                        )
                    };
                    let map_to_world = |p: egui::Pos2| -> Vec2 {
                        Vec2::new(
                            center_x + (p.x - rect.center().x) / scale,
                            center_y - (p.y - rect.center().y) / scale,
                        )
                    };

                    // Subtle grid crosshairs through origin (focused voxel)
                    let origin_pt = world_to_map(0.0, 0.0);
                    painter.line_segment(
                        [
                            egui::pos2(rect.left() + 4.0, origin_pt.y),
                            egui::pos2(rect.right() - 4.0, origin_pt.y),
                        ],
                        egui::Stroke::new(1.0_f32, c32(30, 41, 59, 150)),
                    );
                    painter.line_segment(
                        [
                            egui::pos2(origin_pt.x, rect.top() + 4.0),
                            egui::pos2(origin_pt.x, rect.bottom() - 4.0),
                        ],
                        egui::Stroke::new(1.0_f32, c32(30, 41, 59, 150)),
                    );

                    // 1. Draw all 90° orthogonal pipes
                    for pipe in &state.minimap_pipes {
                        let p0 = world_to_map(pipe.start.x, pipe.start.y);
                        let p1 = world_to_map(pipe.end.x, pipe.end.y);
                        painter.line_segment(
                            [p0, p1],
                            egui::Stroke::new(
                                2.0_f32,
                                c32(pipe.rgb[0], pipe.rgb[1], pipe.rgb[2], 195),
                            ),
                        );
                    }

                    // 2. Draw all voxel nodes as info-rich mini voxel cubes (Name + Size + File Count)
                    let hover_pos = resp.hover_pos();
                    let mut hovered_node_label: Option<String> = None;
                    let mut double_clicked_node: Option<NodeId> = None;

                    // Compute nearest horizontal/vertical center spacing so cubes expand to a readable
                    // mini-card size without overlapping neighboring cubes!
                    let mut min_dx_px = 76.0_f32;
                    let mut min_dy_px = 52.0_f32;
                    for (i, a) in state.minimap_nodes.iter().enumerate() {
                        let pa = world_to_map(a.pos.x, a.pos.y);
                        for b in state.minimap_nodes.iter().skip(i + 1) {
                            let pb = world_to_map(b.pos.x, b.pos.y);
                            let dx = (pa.x - pb.x).abs();
                            let dy = (pa.y - pb.y).abs();
                            if dy < 16.0 && dx > 1.0 {
                                min_dx_px = min_dx_px.min(dx);
                            }
                            if dx < 28.0 && dy > 1.0 {
                                min_dy_px = min_dy_px.min(dy);
                            }
                        }
                    }
                    let max_tile_w = (min_dx_px - 4.0).clamp(14.0, 68.0);
                    let max_tile_h = (min_dy_px - 4.0).clamp(14.0, 44.0);

                    for n in &state.minimap_nodes {
                        let c = world_to_map(n.pos.x, n.pos.y);
                        let raw_side = (n.size * scale).max(12.0);
                        let target_w = if n.is_active { 62.0 } else { 54.0 };
                        let target_h = if n.is_active { 38.0 } else { 34.0 };
                        let tile_w = raw_side.max(target_w).min(max_tile_w);
                        let tile_h = raw_side.max(target_h).min(max_tile_h);
                        let nrect = egui::Rect::from_center_size(c, egui::vec2(tile_w, tile_h));

                        let is_hovered = hover_pos
                            .map(|hp| nrect.expand(3.0).contains(hp))
                            .unwrap_or(false);
                        if is_hovered {
                            hovered_node_label = Some(format!(
                                "{} · {}f · {} (2× click focus)",
                                truncate_str(&n.name, 14),
                                format_number(n.total_file_count),
                                format_bytes(n.total_bytes),
                            ));
                            if resp.double_clicked() && !n.is_active {
                                double_clicked_node = Some(n.node_id);
                            }
                        }

                        // Dark voxel cube interior + colored top accent strip + glowing border
                        let bg = if n.is_active {
                            c32(12, 42, 68, 245)
                        } else if is_hovered {
                            c32(22, 34, 58, 245)
                        } else {
                            c32(11, 18, 34, 240)
                        };
                        let accent_col = if n.is_active {
                            c32(56, 189, 248, 255)
                        } else {
                            c32(n.rgb[0], n.rgb[1], n.rgb[2], 235)
                        };
                        painter.rect_filled(nrect, egui::CornerRadius::ZERO, bg);
                        if tile_h >= 18.0 {
                            let cap = egui::Rect::from_min_max(
                                nrect.left_top(),
                                egui::pos2(nrect.right(), nrect.top() + 2.5),
                            );
                            painter.rect_filled(cap, egui::CornerRadius::ZERO, accent_col);
                        }
                        painter.rect_stroke(
                            nrect,
                            egui::CornerRadius::ZERO,
                            egui::Stroke::new(
                                if n.is_active || is_hovered { 1.5_f32 } else { 1.0_f32 },
                                if is_hovered {
                                    c32(248, 250, 252, 250)
                                } else {
                                    accent_col
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if n.is_active {
                            painter.rect_stroke(
                                nrect.expand(2.0),
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.2_f32, c32(248, 250, 252, 225)),
                                egui::StrokeKind::Outside,
                            );
                        }
                        // Live Activity Heat Radar + Multi-Agent Callsign Badges on Pan Minimap!
                        if let Some(&(heat, hrgb)) = state.node_heat.get(&n.node_id) {
                            let expand_px = 2.0 + (1.0 - heat) * 6.0;
                            let alpha = (heat * 240.0).clamp(30.0, 240.0) as u8;
                            painter.rect_stroke(
                                nrect.expand(expand_px),
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.6_f32, c32(hrgb[0], hrgb[1], hrgb[2], alpha)),
                                egui::StrokeKind::Outside,
                            );
                        }
                        let mut badge_x = nrect.right() - 2.0;
                        for (nid, callsign, argb, _rem) in state.active_agent_nodes.values() {
                            if *nid == n.node_id {
                                let brect = egui::Rect::from_min_max(
                                    egui::pos2(badge_x - 16.0, nrect.top() - 7.0),
                                    egui::pos2(badge_x, nrect.top() + 3.0),
                                );
                                painter.rect_filled(
                                    brect,
                                    egui::CornerRadius::ZERO,
                                    c32(argb[0], argb[1], argb[2], 240),
                                );
                                painter.text(
                                    brect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    callsign,
                                    egui::FontId::monospace(7.5),
                                    c32(8, 12, 20, 255),
                                );
                                badge_x -= 18.0;
                            }
                        }

                        // Render Name (with [ZIP] for compressed folders), Size, and File Count directly inside the voxel cube!
                        let clip_painter = painter.with_clip_rect(nrect.shrink(1.5));
                        let max_chars = ((tile_w - 4.0) / 4.8).floor().max(3.0) as usize;
                        let disp_cube_name = if n.is_archive {
                            format!("[ZIP]{}", n.name)
                        } else {
                            n.name.clone()
                        };
                        if tile_h >= 30.0 && tile_w >= 34.0 {
                            let name_txt = truncate_str(&disp_cube_name, max_chars);
                            let size_txt = format_bytes(n.total_bytes);
                            let files_txt = format!("{} files", format_number(n.total_file_count));
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.top() + 4.0),
                                egui::Align2::CENTER_TOP,
                                name_txt,
                                egui::FontId::proportional(8.5),
                                c32(248, 250, 252, 255),
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.center().y + 1.0),
                                egui::Align2::CENTER_CENTER,
                                size_txt,
                                egui::FontId::monospace(7.5),
                                accent_col,
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.bottom() - 2.0),
                                egui::Align2::CENTER_BOTTOM,
                                truncate_str(&files_txt, max_chars + 2),
                                egui::FontId::monospace(7.0),
                                c32(148, 163, 184, 255),
                            );
                        } else if tile_h >= 20.0 && tile_w >= 26.0 {
                            let name_txt = truncate_str(&disp_cube_name, max_chars);
                            let meta_txt = format!(
                                "{}·{}f",
                                format_bytes(n.total_bytes).replace(' ', ""),
                                format_number(n.total_file_count)
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.top() + 3.0),
                                egui::Align2::CENTER_TOP,
                                name_txt,
                                egui::FontId::proportional(7.5),
                                c32(248, 250, 252, 255),
                            );
                            clip_painter.text(
                                egui::pos2(nrect.center().x, nrect.bottom() - 2.0),
                                egui::Align2::CENTER_BOTTOM,
                                truncate_str(&meta_txt, max_chars + 2),
                                egui::FontId::monospace(6.8),
                                accent_col,
                            );
                        }
                    }

                    // 3. Draw live Camera Viewport Rectangle + center reticle
                    let cam_center = world_to_map(state.camera_pan.x, state.camera_pan.y);
                    let cam_rect = egui::Rect::from_center_size(
                        cam_center,
                        egui::vec2((view_w * scale).max(10.0), (view_h * scale).max(8.0)),
                    );
                    painter.rect_filled(
                        cam_rect,
                        egui::CornerRadius::ZERO,
                        c32(56, 189, 248, 28),
                    );
                    painter.rect_stroke(
                        cam_rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.6_f32, c32(56, 189, 248, 235)),
                        egui::StrokeKind::Inside,
                    );
                    painter.circle_filled(cam_center, 2.6, c32(248, 250, 252, 240));

                    // Click or drag anywhere inside the minimap to bring camera to that map region!
                    if let Some(nid) = double_clicked_node {
                        state.navigate_to(nid);
                    } else if resp.clicked() || resp.dragged() {
                        if let Some(p) = resp.interact_pointer_pos() {
                            let target_xy = map_to_world(p);
                            state.target_camera_pan.x = target_xy.x.clamp(-80.0, 80.0);
                            state.target_camera_pan.y = target_xy.y.clamp(-50.0, 50.0);
                            if resp.dragged() {
                                state.camera_pan = state.target_camera_pan;
                            }
                        }
                    }

                    box_ui.add_space(5.0);

                    // Hover readout / hint line
                    let hint_line = if let Some(detail) = hovered_node_label {
                        detail
                    } else {
                        "Click/drag map to move · Drag header to dock L/R".to_string()
                    };
                    box_ui.label(
                        egui::RichText::new(truncate_str(&hint_line, 44))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );

                    box_ui.add_space(5.0);

                    // Footer Controls: Snap to Focused Voxel + Snap to Root + Reset Zoom
                    box_ui.horizontal_wrapped(|foot| {
                        foot.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);

                        let snap_btn = egui::Button::new(
                            egui::RichText::new(format!(
                                "⌖ {}",
                                truncate_str(active_name, 11)
                            ))
                            .strong()
                            .size(11.0)
                            .color(c32(248, 250, 252, 255)),
                        )
                        .fill(c32(12, 22, 34, 225))
                        .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 210)));

                        if foot
                            .add(snap_btn)
                            .on_hover_text("Snap camera back onto the focused voxel node (0)")
                            .clicked()
                        {
                            state.target_camera_pan = Vec2::ZERO;
                        }

                        let at_root = state.active_id == root_id;
                        let root_btn = egui::Button::new(
                            egui::RichText::new("🏠 Root")
                                .strong()
                                .size(11.0)
                                .color(c32(243, 232, 255, 255)),
                        )
                        .fill(c32(12, 22, 34, 225))
                        .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 195)));

                        if foot
                            .add(root_btn)
                            .on_hover_text("Jump to the Root voxel node and snap camera to center (Home)")
                            .clicked()
                        {
                            if at_root {
                                state.target_camera_pan = Vec2::ZERO;
                            } else {
                                state.set_active_immediate(root_id);
                            }
                        }

                        foot.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                            if r.button("1:1")
                                .on_hover_text("Reset both pan and zoom to default (0)")
                                .clicked()
                            {
                                state.target_camera_pan = Vec2::ZERO;
                                state.target_camera_z = DEFAULT_CAMERA_Z;
                            }
                        });
                    });
}

