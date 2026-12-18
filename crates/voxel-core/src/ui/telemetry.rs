use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_callouts_and_telemetry_console(
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    modal_open: bool,
    now: f64,
    pending_nav: &mut Option<NodeId>,
    pending_set_root: &mut Option<PathBuf>,
) -> bool {
    let mut pointer_in_telemetry = false;
    // Compute the unobstructed 3D viewport safe rectangle so floating 3D badges NEVER overlap panels or sidebars!
    let screen = ctx.screen_rect();
    let safe_left = screen.left() + if ui.drawer_open { ui.left_panel_width + 18.0 } else { 14.0 };
    let safe_right = screen.right() - if ui.right_panel_open { ui.right_panel_width + 18.0 } else { 14.0 };
    let safe_top = screen.top() + 86.0;
    let safe_bot = screen.bottom() - 68.0;

    /* ---------------- 6a. FLOATING 3D SEARCH HIT BADGES ABOVE MATCHING VOXELS ---------------- */
    if !state.projected_search_badges.is_empty() && !modal_open {
        let badges = state.projected_search_badges.clone();
        for (nid, cnt, sp, rgb) in badges {
            let pos = egui::pos2(sp.x - 32.0, sp.y - 24.0);
            if pos.x < safe_left || pos.x + 68.0 > safe_right || pos.y < safe_top || pos.y + 22.0 > safe_bot {
                continue;
            }
            egui::Area::new(egui::Id::new(("voxel_search_badge", nid)))
                .fixed_pos(pos)
                .order(egui::Order::Background)
                .show(ctx, |area| {
                    area.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    let resp = egui::Frame::NONE
                        .fill(c32(8, 22, 32, 232))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .stroke(egui::Stroke::new(
                            1.2_f32,
                            c32(rgb[0], rgb[1], rgb[2], 235),
                        ))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(area, |b| {
                            b.label(
                                egui::RichText::new(format!(
                                    "{cnt} hit{}",
                                    if cnt == 1 { "" } else { "s" }
                                ))
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(rgb[0], rgb[1], rgb[2], 255)),
                            );
                        });
                    if resp.response.interact(egui::Sense::click()).clicked() {
                        *pending_nav = Some(nid);
                    }
                });
        }
    }

    /* ---------------- 6b. FLOATING 3D VOXEL ACTIVITY CALLOUTS & OFF-SCREEN EDGE RADAR ---------------- */
    if !state.projected_callouts.is_empty() && !modal_open {
        let callouts = state.projected_callouts.clone();
        let mut stack_per_node: HashMap<NodeId, usize> = HashMap::new();
        let mut off_screen_items = Vec::new();

        for c in &callouts {
            if c.on_screen {
                let stack_idx = *stack_per_node.entry(c.node_id).or_insert(0);
                let pos = egui::pos2(
                    c.screen_pos.x - 86.0,
                    c.screen_pos.y - 34.0 - (stack_idx as f32) * 32.0,
                );
                // Keep callouts strictly inside the open 3D viewport safe area so they never overlap drawers!
                if pos.x < safe_left
                    || pos.x + 172.0 > safe_right
                    || pos.y < safe_top
                    || pos.y + 28.0 > safe_bot
                {
                    off_screen_items.push(c.clone());
                    continue;
                }
                *stack_per_node.entry(c.node_id).or_insert(0) += 1;
                let a = (c.alpha * 245.0).clamp(40.0, 245.0) as u8;
                let border_a = (c.alpha * 230.0).clamp(40.0, 230.0) as u8;
                egui::Area::new(egui::Id::new(("voxel_callout", c.node_id, stack_idx)))
                    .fixed_pos(pos)
                    .order(egui::Order::Background)
                    .show(ctx, |area| {
                        area.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                        let fill_col = if c.is_alert {
                            c32(45, 10, 14, a)
                        } else {
                            c32(8, 14, 24, a)
                        };
                        let resp = egui::Frame::NONE
                            .fill(fill_col)
                            .corner_radius(egui::CornerRadius::ZERO)
                            .stroke(egui::Stroke::new(
                                1.2_f32,
                                c32(c.rgb[0], c.rgb[1], c.rgb[2], border_a),
                            ))
                            .inner_margin(egui::Margin::symmetric(7, 4))
                            .show(area, |box_ui| {
                                box_ui.horizontal(|h| {
                                    h.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);
                                    h.label(
                                        egui::RichText::new(format!("[{}]", c.callsign))
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(c32(c.rgb[0], c.rgb[1], c.rgb[2], a)),
                                    );
                                    h.label(
                                        egui::RichText::new(&c.action_label)
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(c32(248, 250, 252, a)),
                                    );
                                    h.label(
                                        egui::RichText::new(truncate_str(&c.file_label, 22))
                                            .monospace()
                                            .size(9.5)
                                            .color(c32(203, 213, 225, a)),
                                    );
                                });
                            });
                        if resp.response.interact(egui::Sense::click()).clicked() {
                            *pending_nav = Some(c.node_id);
                        }
                    });
            } else {
                off_screen_items.push(c.clone());
            }
        }

        // Off-screen clickable edge radar pills (clean single-line pills, never squished!)
        if !off_screen_items.is_empty() || !state.out_of_root_events.is_empty() {
            let left_offset = if ui.drawer_open {
                ui.left_panel_width + 14.0
            } else {
                14.0
            };
            let out_of_root = state.out_of_root_events.clone();
            egui::Area::new(egui::Id::new("offscreen_activity_radar"))
                .anchor(egui::Align2::LEFT_TOP, [left_offset, 86.0])
                .order(egui::Order::Middle)
                .show(ctx, |area| {
                    area.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    area.spacing_mut().item_spacing = egui::vec2(0.0, 5.0);
                    for c in off_screen_items.iter().take(3) {
                        let btn = egui::Button::new(
                            egui::RichText::new(format!(
                                " [{}] {} {} ({}) → ",
                                c.callsign,
                                c.action_label,
                                truncate_str(&c.file_label, 22),
                                truncate_str(&c.node_name, 16)
                            ))
                            .monospace()
                            .size(10.0)
                            .color(c32(c.rgb[0], c.rgb[1], c.rgb[2], 255)),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .min_size(egui::vec2(0.0, 22.0))
                        .fill(if c.is_alert {
                            c32(50, 12, 16, 238)
                        } else {
                            c32(9, 15, 27, 236)
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            c32(c.rgb[0], c.rgb[1], c.rgb[2], 205),
                        ));
                        if area
                            .add(btn)
                            .on_hover_text("Off-screen activity — click to glide straight to this voxel")
                            .clicked()
                        {
                            *pending_nav = Some(c.node_id);
                        }
                    }
                    for o in out_of_root.iter().take(2) {
                        let btn = egui::Button::new(
                            egui::RichText::new(format!(
                                " [{}] {} {} (outside root) · Open → ",
                                o.callsign,
                                o.action_label,
                                truncate_str(&o.file_label, 22),
                            ))
                            .monospace()
                            .size(10.0)
                            .color(c32(o.rgb[0], o.rgb[1], o.rgb[2], 255)),
                        )
                        .wrap_mode(egui::TextWrapMode::Extend)
                        .min_size(egui::vec2(0.0, 22.0))
                        .fill(c32(16, 14, 30, 238))
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            c32(o.rgb[0], o.rgb[1], o.rgb[2], 205),
                        ));
                        if area
                            .add(btn)
                            .on_hover_text(format!(
                                "AI active outside current root: {} — click to open that folder as root",
                                o.folder_path.display()
                            ))
                            .clicked()
                        {
                            if o.folder_path.exists() && o.folder_path.is_dir() {
                                *pending_set_root = Some(o.folder_path.clone());
                            }
                        }
                    }
                });
        }
    } else if !state.out_of_root_events.is_empty() && !modal_open {
        let left_offset = if ui.drawer_open {
            ui.left_panel_width + 14.0
        } else {
            14.0
        };
        let out_of_root = state.out_of_root_events.clone();
        egui::Area::new(egui::Id::new("out_of_root_activity_radar"))
            .anchor(egui::Align2::LEFT_TOP, [left_offset, 86.0])
            .order(egui::Order::Middle)
            .show(ctx, |area| {
                area.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                area.spacing_mut().item_spacing = egui::vec2(0.0, 5.0);
                for o in out_of_root.iter().take(2) {
                    let btn = egui::Button::new(
                        egui::RichText::new(format!(
                            " [{}] {} {} (outside root) · Open → ",
                            o.callsign,
                            o.action_label,
                            truncate_str(&o.file_label, 22),
                        ))
                        .monospace()
                        .size(10.0)
                        .color(c32(o.rgb[0], o.rgb[1], o.rgb[2], 255)),
                    )
                    .wrap_mode(egui::TextWrapMode::Extend)
                    .min_size(egui::vec2(0.0, 22.0))
                    .fill(c32(16, 14, 30, 238))
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        c32(o.rgb[0], o.rgb[1], o.rgb[2], 205),
                    ));
                    if area
                        .add(btn)
                        .on_hover_text(format!(
                            "AI active outside current root: {} — click to open that folder as root",
                            o.folder_path.display()
                        ))
                        .clicked()
                    {
                        if o.folder_path.exists() && o.folder_path.is_dir() {
                            *pending_set_root = Some(o.folder_path.clone());
                        }
                    }
                }
            });
    }

    /* ---------------- 6c. VEXPL-OWNED LIVE TELEMETRY TERMINAL WIDGET ---------------- */
    if ui.show_telemetry_terminal {
        let left_x = if ui.drawer_open {
            ui.left_panel_width + 14.0
        } else {
            14.0
        };
        let term_resp = egui::Area::new(egui::Id::new("vexpl_live_telemetry_terminal"))
            .anchor(egui::Align2::LEFT_BOTTOM, [left_x, -58.0])
            .order(egui::Order::Middle)
            .show(ctx, |area| {
                egui::Frame::NONE
                    .fill(c32(7, 11, 20, 238))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 95)))
                    .inner_margin(egui::Margin::symmetric(9, 6))
                    .show(area, |box_ui| {
                        box_ui.set_width(530.0);
                        // Terminal Header + Live Counters + Controls
                        box_ui.horizontal(|h| {
                            h.label(
                                egui::RichText::new("■ VEXPL TELEMETRY")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(127, 227, 181, 255)),
                            );
                            let tc = &state.telemetry_counters;
                            h.label(
                                egui::RichText::new(format!(
                                    "+{} ~{} -{} ?{} P:{} [!]:{}",
                                    tc.created, tc.modified, tc.removed, tc.searches, tc.perms, tc.alerts
                                ))
                                .monospace()
                                .size(9.5)
                                .color(if tc.alerts > 0 {
                                    c32(251, 191, 36, 255)
                                } else {
                                    c32(148, 163, 184, 255)
                                }),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("×")
                                    .on_hover_text("Hide Telemetry Terminal (toggle via top bar '■ Log')")
                                    .clicked()
                                {
                                    ui.show_telemetry_terminal = false;
                                }
                                if r.small_button("⚙ Watchdog").clicked() {
                                    ui.show_watchdog_manager = true;
                                }
                                if r.small_button("Clear").clicked() {
                                    state.telemetry_lines.clear();
                                }
                                if r.small_button(if state.telemetry_paused { "Resume" } else { "Pause" }).clicked() {
                                    state.telemetry_paused = !state.telemetry_paused;
                                }
                            });
                        });

                        // Filter Strip
                        box_ui.horizontal_wrapped(|f| {
                            f.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                            for (idx, lbl) in [
                                (0u8, "All"),
                                (1, "Agents"),
                                (2, "Disk"),
                                (3, "Writes"),
                                (4, "Deletes"),
                                (5, "Perms"),
                                (6, "Alerts"),
                                (7, "Searches"),
                            ] {
                                f.selectable_value(&mut ui.telemetry_filter, idx, lbl);
                            }
                        });
                        box_ui.separator();

                        // Live Ground-Truth Event Stream
                        egui::ScrollArea::vertical()
                            .id_salt("vexpl_telemetry_lines_scroll")
                            .max_height(124.0)
                            .auto_shrink([false, false])
                            .show(box_ui, |sc| {
                                let lines: Vec<_> = state
                                    .telemetry_lines
                                    .iter()
                                    .filter(|e| match ui.telemetry_filter {
                                        1 => e.is_agent,
                                        2 => !e.is_agent && !e.is_alert,
                                        3 => matches!(
                                            e.kind,
                                            ActivityKind::Created
                                                | ActivityKind::Modified
                                                | ActivityKind::Rename
                                        ),
                                        4 => e.kind == ActivityKind::Removed,
                                        5 => e.kind == ActivityKind::Permission,
                                        6 => e.is_alert,
                                        7 => e.kind == ActivityKind::Search,
                                        _ => true,
                                    })
                                    .take(40)
                                    .cloned()
                                    .collect();

                                if lines.is_empty() {
                                    sc.label(
                                        egui::RichText::new(
                                            "Watching OS kernel events + AI Agent Bridge (CREATE · WRITE · DELETE · PERM · WATCHDOG)…",
                                        )
                                        .monospace()
                                        .size(9.5)
                                        .color(c32(100, 116, 139, 255)),
                                    );
                                } else {
                                    for entry in lines {
                                        let col = c32(
                                            entry.actor_rgb[0],
                                            entry.actor_rgb[1],
                                            entry.actor_rgb[2],
                                            255,
                                        );
                                        let kind_rgb = entry.kind.rgb();
                                        let kind_col = if entry.is_alert {
                                            col
                                        } else {
                                            c32(kind_rgb[0], kind_rgb[1], kind_rgb[2], 255)
                                        };
                                        sc.horizontal(|row| {
                                            row.spacing_mut().item_spacing = egui::vec2(5.0, 0.0);
                                            row.label(
                                                egui::RichText::new(&entry.time_str)
                                                    .monospace()
                                                    .size(9.3)
                                                    .color(c32(100, 116, 139, 255)),
                                            );
                                            row.label(
                                                egui::RichText::new(format!(
                                                    "[{}]",
                                                    entry.callsign
                                                ))
                                                .monospace()
                                                .strong()
                                                .size(9.3)
                                                .color(col),
                                            )
                                            .on_hover_text(&entry.actor);
                                            row.label(
                                                egui::RichText::new(if entry.is_alert {
                                                    &entry.detail
                                                } else {
                                                    entry.kind.label()
                                                })
                                                .monospace()
                                                .strong()
                                                .size(9.3)
                                                .color(kind_col),
                                            );
                                            row.label(
                                                egui::RichText::new(truncate_str(
                                                    &entry.file_label,
                                                    34,
                                                ))
                                                .monospace()
                                                .size(9.5)
                                                .color(if entry.is_alert {
                                                    c32(254, 226, 226, 255)
                                                } else {
                                                    c32(226, 232, 240, 255)
                                                }),
                                            )
                                            .on_hover_text(entry.full_path.to_string_lossy().as_ref());
                                            row.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |acts| {
                                                    if entry.full_path.is_file()
                                                        && acts
                                                            .small_button("Edit")
                                                            .on_hover_text("Open file inline")
                                                            .clicked()
                                                    {
                                                        if let Ok(txt) =
                                                            fs::read_to_string(&entry.full_path)
                                                        {
                                                            let same_file = ui
                                                                .editing_file_path
                                                                .as_ref()
                                                                .map_or(false, |p| {
                                                                    normalize_path_cmp(p)
                                                                        == normalize_path_cmp(
                                                                            &entry.full_path,
                                                                        )
                                                                });
                                                            if !same_file {
                                                                ui.sync_active_to_ide_tabs();
                                                                ui.editing_file_path =
                                                                    Some(entry.full_path.clone());
                                                                ui.editing_prev_content = txt.clone();
                                                                ui.editing_file_content = txt.clone();
                                                                ui.editing_file_dirty = false;
                                                                ui.editing_live_diff.clear();
                                                                ui.editing_diff_stats = (0, 0);
                                                                ui.editing_diff_source.clear();
                                                                ui.editing_external_changed = None;
                                                                ui.populate_best_diff_for_active(
                                                                    &entry.full_path,
                                                                    &txt,
                                                                    entry.kind == ActivityKind::Created,
                                                                );
                                                                ui.sync_active_to_ide_tabs();
                                                            }
                                                            ui.editing_last_agent_badge = Some((
                                                                format!(
                                                                    "[{}] {}",
                                                                    entry.callsign,
                                                                    entry.kind.label()
                                                                ),
                                                                entry.actor_rgb,
                                                                entry.time_str.clone(),
                                                                now,
                                                            ));
                                                            ui.show_ide_editor = true;
                                                        }
                                                    }
                                                    if let Some(nid) = entry.node_id {
                                                        if acts
                                                            .small_button("Go")
                                                            .on_hover_text("Glide camera to voxel")
                                                            .clicked()
                                                        {
                                                            *pending_nav = Some(nid);
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    }
                                }
                            });
                    });
            });
        if let Some(pos) = ctx.pointer_hover_pos() {
            if term_resp.response.rect.contains(pos) {
                pointer_in_telemetry = true;
            }
        }
    }

    pointer_in_telemetry
}
