use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_right_widgets_panel(
    ctx: &egui::Context,
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tex_cache: &mut VoxelTextureCache,
    images: &mut Assets<Image>,
    fs_cmd: &FsCommandSender,
    tree: &crate::scanner::ScannedTree,
    active_node: &crate::scanner::FolderNode,
    minimap_inline_right: bool,
    now_secs: f64,
) -> bool {
    let mut pointer_in_right_drawer = false;
    if ui.right_panel_open {
        let right_resp = egui::SidePanel::right("widgets_dock_panel")
            .resizable(true)
            .default_width(ui.right_panel_width.clamp(268.0, 440.0))
            .min_width(268.0)
            .max_width(440.0)
            .frame(
                egui::Frame::NONE
                    .fill(c32(9, 14, 24, 236))
                    .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 56)))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |panel| {
                let panel_w = panel.available_width().floor();
                // Keep all right cards strictly narrower than panel_w - (margin 20 + stroke 3 + slack)
                // so SidePanel never receives a growth feedback request!
                let right_card_w = (panel_w - 30.0).max(160.0);
                let sc_card_w = right_card_w;
                let map_card_w = right_card_w;

                // Matching studio header bar
                panel.horizontal(|h| {
                    h.vertical(|v| {
                        v.label(
                            egui::RichText::new("Guides & Widgets")
                                .strong()
                                .size(14.5)
                                .color(c32(248, 250, 252, 255)),
                        );
                        v.label(
                            egui::RichText::new(format!("Face: {}", face_label(state.active_face)))
                                .monospace()
                                .size(10.0)
                                .color(c32(56, 189, 248, 255)),
                        );
                    });
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.button("×")
                            .on_hover_text("Collapse Right Widgets Panel")
                            .clicked()
                        {
                            ui.right_panel_open = false;
                        }
                        if r.add(
                            egui::Button::new("+ Library")
                                .small()
                                .fill(c32(14, 34, 52, 220))
                                .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 150))),
                        )
                        .on_hover_text("Browse optional widgets, Background Grid & Wallpaper Customizer, or create/import custom widgets")
                        .clicked()
                        {
                            ui.show_widget_library = true;
                        }
                        if ui.right_widget_order != RightWidgetKind::default_order()
                            && r.small_button("↺")
                                .on_hover_text("Reset widget order (Guide at top)")
                                .clicked()
                        {
                            ui.right_widget_order = RightWidgetKind::default_order();
                            ui.persist_settings(&platform.0.config_dir(), Some(&tree.root_path));
                        }
                    });
                });

                panel.add_space(6.0);
                // Compact widget visibility toggles (Guide first — matching default top widget!)
                panel.horizontal_wrapped(|t| {
                    if t.selectable_label(ui.show_legend, "■ Guide").clicked() {
                        ui.show_legend = !ui.show_legend;
                    }
                    if t.selectable_label(ui.show_controls_widget, "⚙ Controls").clicked() {
                        ui.show_controls_widget = !ui.show_controls_widget;
                    }
                    if t.selectable_label(
                        ui.show_notifications,
                        format!("■ Alerts ({})", ui.notifications.len()),
                    )
                    .clicked()
                    {
                        ui.show_notifications = !ui.show_notifications;
                    }
                    if t.selectable_label(ui.minimap_pinned, "Map").clicked() {
                        ui.minimap_pinned = !ui.minimap_pinned;
                        if ui.minimap_pinned {
                            ui.minimap_dock = MinimapDock::Right;
                        }
                    }
                });
                panel.separator();

                let panel_left_x = panel.min_rect().left();
                let visible_widgets: Vec<RightWidgetKind> = ui
                    .right_widget_order
                    .iter()
                    .copied()
                    .filter(|k| match k {
                        RightWidgetKind::Guide => ui.show_legend,
                        RightWidgetKind::Controls => ui.show_controls_widget,
                        RightWidgetKind::Notifications => ui.show_notifications,
                        RightWidgetKind::Minimap => minimap_inline_right,
                    })
                    .collect();

                let mut move_req: Option<(RightWidgetKind, isize)> = None;
                let mut widget_rects: Vec<(RightWidgetKind, egui::Rect)> = Vec::new();
                let mut order_changed = false;

                egui::ScrollArea::vertical()
                    .id_salt("right_widgets_scroll")
                    .auto_shrink([false, false])
                    .show(panel, |sc| {
                        sc.set_max_width(panel_w - 10.0);

                        for (vis_idx, &kind) in visible_widgets.iter().enumerate() {
                            let can_up = vis_idx > 0;
                            let can_down = vis_idx + 1 < visible_widgets.len();
                            let is_dragged = ui.dragging_right_widget == Some(kind);

                            let border_col = if is_dragged {
                                c32(127, 227, 181, 240)
                            } else {
                                match kind {
                                    RightWidgetKind::Guide => c32(56, 189, 248, 120),
                                    RightWidgetKind::Controls => c32(127, 227, 181, 120),
                                    RightWidgetKind::Notifications => c32(251, 191, 36, 120),
                                    RightWidgetKind::Minimap => {
                                        if state.is_panning {
                                            c32(56, 189, 248, 225)
                                        } else {
                                            c32(56, 189, 248, 115)
                                        }
                                    }
                                }
                            };
                            let fill_col = match kind {
                                RightWidgetKind::Minimap => c32(15, 23, 42, 222),
                                _ => c32(10, 16, 27, 224),
                            };

                            let frame_resp = egui::Frame::NONE
                                .fill(fill_col)
                                .stroke(egui::Stroke::new(if is_dragged { 1.6_f32 } else { 1.0_f32 }, border_col))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(10))
                                .show(sc, |card| {
                                    card.set_width(sc_card_w);
                                    card.set_max_width(sc_card_w);

                                    match kind {
                                        RightWidgetKind::Guide => {
                                            card.horizontal(|h| {
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new("⋮⋮ ■ 6-SIDED VOXEL GUIDE")
                                                                .monospace()
                                                                .size(10.0)
                                                                .strong()
                                                                .color(c32(56, 189, 248, 255)),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag vertically to reorder widget");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Hide Guide (L)")
                                                            .clicked()
                                                        {
                                                            ui.show_legend = false;
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            let rows: [(FaceKind, [u8; 3], &str, &str); 6] = [
                                                (FaceKind::Front, [0x38, 0xbd, 0xf8], "Front", "File categories (click spin)"),
                                                (FaceKind::Back, [0xf5, 0x9e, 0x0b], "Back", "Folder ops, props & specs"),
                                                (FaceKind::Left, [0xa3, 0xe6, 0x35], "Left ←", "Create & paste folders/files"),
                                                (FaceKind::Right, [0xe2, 0xe8, 0xf0], "Right →", "Open, edit & preview files"),
                                                (FaceKind::Top, [0x34, 0xd3, 0x99], "Top ↑", "Deep subtree hierarchy"),
                                                (FaceKind::Bottom, [0xc0, 0x84, 0xfc], "Bottom ↓", "Parent, anchor & storage"),
                                            ];
                                            for (fk, rgb, key, desc) in rows {
                                                let is_active = state.active_face == fk;
                                                card.horizontal_wrapped(|r| {
                                                    r.label(
                                                        egui::RichText::new("●")
                                                            .color(rgb32(rgb))
                                                            .size(9.5),
                                                    );
                                                    let lbl = egui::RichText::new(key)
                                                        .strong()
                                                        .size(11.0)
                                                        .color(if is_active {
                                                            c32(248, 250, 252, 255)
                                                        } else {
                                                            rgb32(rgb)
                                                        });
                                                    if r.selectable_label(is_active, lbl)
                                                        .on_hover_text("Click to snap voxel to this face")
                                                        .clicked()
                                                    {
                                                        state.snap_to_face(fk, 0.28);
                                                    }
                                                    r.label(
                                                        egui::RichText::new(desc)
                                                            .size(10.5)
                                                            .color(c32(148, 163, 184, 255)),
                                                    );
                                                });
                                            }
                                            card.add_space(4.0);
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Pan: {}{} · 3D Menu: {}",
                                                    state.pan_mouse_button.pan_short_label(),
                                                    if state.pan_hold_key != crate::settings::PanHoldKey::None {
                                                        format!(" / {}", state.pan_hold_key.label())
                                                    } else {
                                                        String::new()
                                                    },
                                                    state.pan_mouse_button.context_menu_short_label()
                                                ))
                                                .monospace()
                                                .size(9.0)
                                                .color(c32(148, 163, 184, 240)),
                                            );
                                            card.separator();
                                            card.label(
                                                egui::RichText::new("LIVE GLOW & AGENT COLORS")
                                                    .monospace()
                                                    .strong()
                                                    .size(9.2)
                                                    .color(c32(127, 227, 181, 255)),
                                            );
                                            card.horizontal_wrapped(|r| {
                                                r.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                                                for (col, lbl) in [
                                                    (ActivityKind::Created.rgb(), "Create"),
                                                    (ActivityKind::Modified.rgb(), "Write"),
                                                    (ActivityKind::Read.rgb(), "Read"),
                                                    (ActivityKind::Search.rgb(), "Search"),
                                                    (ActivityKind::Removed.rgb(), "Delete"),
                                                    (ActivityKind::Permission.rgb(), "Perm"),
                                                    ([0xef, 0x44, 0x44], "Alert"),
                                                ] {
                                                    r.label(
                                                        egui::RichText::new(format!("■ {lbl}"))
                                                            .monospace()
                                                            .size(9.2)
                                                            .color(rgb32(col)),
                                                    );
                                                }
                                            });
                                            if !ui.registered_agents.is_empty() {
                                                card.horizontal_wrapped(|r| {
                                                    r.spacing_mut().item_spacing = egui::vec2(7.0, 2.0);
                                                    for ag in ui.registered_agents.iter().take(6) {
                                                        let (argb, cs, _) =
                                                            crate::scene::agent_identity_color_and_callsign(
                                                                &ag.name,
                                                            );
                                                        r.label(
                                                            egui::RichText::new(format!(
                                                                "■ [{cs}] {}",
                                                                truncate_str(&ag.name, 14)
                                                            ))
                                                            .monospace()
                                                            .strong()
                                                            .size(9.3)
                                                            .color(rgb32(argb)),
                                                        );
                                                    }
                                                });
                                            }
                                        }
                                        RightWidgetKind::Controls => {
                                            card.horizontal(|h| {
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new("⋮⋮ ⚙ LIVE CONTROLS")
                                                                .monospace()
                                                                .size(10.0)
                                                                .strong()
                                                                .color(c32(127, 227, 181, 255)),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag vertically to reorder widget");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Hide Live Controls Widget")
                                                            .clicked()
                                                        {
                                                            ui.show_controls_widget = false;
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            if card
                                                .checkbox(&mut state.follow_ai_camera, "Follow AI Camera")
                                                .on_hover_text("Follow AI file edits, creates, deletes, and reads across folders")
                                                .changed()
                                            {
                                                ui.persist_live_toggles(
                                                    &platform.0.config_dir(),
                                                    state.follow_ai_camera,
                                                    state.follow_ai_searches,
                                                    state.auto_turn_face,
                                                );
                                            }
                                            if card
                                                .checkbox(
                                                    &mut state.follow_ai_searches,
                                                    "Follow AI Searches",
                                                )
                                                .on_hover_text("Off by default — agent searches happen frequently. When off, searches still highlight voxels & pipes without moving the camera.")
                                                .changed()
                                            {
                                                ui.persist_live_toggles(
                                                    &platform.0.config_dir(),
                                                    state.follow_ai_camera,
                                                    state.follow_ai_searches,
                                                    state.auto_turn_face,
                                                );
                                            }
                                            if card
                                                .checkbox(
                                                    &mut state.auto_turn_face,
                                                    "↻ Auto-Turn Voxel Face",
                                                )
                                                .changed()
                                            {
                                                ui.persist_live_toggles(
                                                    &platform.0.config_dir(),
                                                    state.follow_ai_camera,
                                                    state.follow_ai_searches,
                                                    state.auto_turn_face,
                                                );
                                            }
                                            card.checkbox(
                                                &mut ui.show_telemetry_terminal,
                                                "■ Live Telemetry Console",
                                            );
                                            card.separator();
                                            if card
                                                .checkbox(&mut state.include_symlinks, "↪ Symlinks & Links")
                                                .changed()
                                            {
                                                state.is_scanning = true;
                                                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                                    include_system: state.include_system,
                                                    include_symlinks: state.include_symlinks,
                                                });
                                            }
                                            if card
                                                .checkbox(&mut state.include_system, "System Folders (.git…)")
                                                .changed()
                                            {
                                                state.is_scanning = true;
                                                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                                    include_system: state.include_system,
                                                    include_symlinks: state.include_symlinks,
                                                });
                                            }
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("Front:")
                                                        .monospace()
                                                        .size(9.8)
                                                        .color(c32(148, 163, 184, 255)),
                                                );
                                                if h.selectable_label(!state.direct_only, "Subtree")
                                                    .clicked()
                                                    && state.direct_only
                                                {
                                                    state.direct_only = false;
                                                    tex_cache.clear(images);
                                                    state.needs_rebuild = true;
                                                }
                                                if h.selectable_label(state.direct_only, "Direct")
                                                    .clicked()
                                                    && !state.direct_only
                                                {
                                                    state.direct_only = true;
                                                    tex_cache.clear(images);
                                                    state.needs_rebuild = true;
                                                }
                                            });
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                let unack = state.watchdog.unacknowledged_count();
                                                let wd_lbl = if unack > 0 {
                                                    format!("⚙ Watchdog ({unack})")
                                                } else {
                                                    "⚙ Watchdog".to_string()
                                                };
                                                let wd_btn = egui::Button::new(
                                                    egui::RichText::new(wd_lbl)
                                                        .size(10.0)
                                                        .color(if unack > 0 {
                                                            c32(254, 240, 199, 255)
                                                        } else {
                                                            c32(226, 232, 240, 255)
                                                        }),
                                                )
                                                .fill(if unack > 0 {
                                                    c32(92, 58, 12, 175)
                                                } else {
                                                    c32(15, 23, 42, 195)
                                                })
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    if unack > 0 {
                                                        c32(251, 191, 36, 185)
                                                    } else {
                                                        c32(148, 163, 184, 55)
                                                    },
                                                ));
                                                if h.add(wd_btn)
                                                    .on_hover_text(if unack > 0 {
                                                        "Unacknowledged Watchdog notices — click to review or clear"
                                                    } else {
                                                        "Open Watchdog Manager (Ctrl+Shift+W)"
                                                    })
                                                    .clicked()
                                                {
                                                    ui.show_watchdog_manager = true;
                                                }
                                                let cache_lbl = if ui.cache_enabled {
                                                    "⚙ Cache [ON]"
                                                } else {
                                                    "⚙ Cache [OFF]"
                                                };
                                                if h.small_button(cache_lbl).clicked() {
                                                    let cfg_dir = platform.0.config_dir();
                                                    ui.cache_dir_input = ui
                                                        .effective_cache_dir(&cfg_dir)
                                                        .to_string_lossy()
                                                        .to_string();
                                                    ui.refresh_cache_entries(&cfg_dir);
                                                    ui.cache_confirm_clear_all = false;
                                                    ui.show_cache_manager = true;
                                                }
                                            });
                                        }
                                        RightWidgetKind::Notifications => {
                                            card.horizontal(|h| {
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            egui::RichText::new(format!(
                                                                "⋮⋮ ■ ALERTS ({})",
                                                                ui.notifications.len()
                                                            ))
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(251, 191, 36, 255)),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag vertically to reorder widget");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Hide notifications")
                                                            .clicked()
                                                        {
                                                            ui.show_notifications = false;
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                        if !ui.notifications.is_empty()
                                                            && r.small_button("Clr")
                                                                .on_hover_text("Clear notifications")
                                                                .clicked()
                                                        {
                                                            ui.notifications.clear();
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            if ui.notifications.is_empty() {
                                                card.label(
                                                    egui::RichText::new("No recent activity.")
                                                        .size(10.5)
                                                        .color(c32(100, 116, 139, 255)),
                                                );
                                            } else {
                                                for item in ui.notifications.iter().take(10) {
                                                    card.horizontal_wrapped(|r| {
                                                        r.label(
                                                            egui::RichText::new(&item.time_str)
                                                                .monospace()
                                                                .size(9.5)
                                                                .color(c32(100, 116, 139, 255)),
                                                        );
                                                        r.label(
                                                            egui::RichText::new(&item.message)
                                                                .size(10.5)
                                                                .color(if item.is_err {
                                                                    c32(248, 113, 113, 255)
                                                                } else {
                                                                    c32(226, 232, 240, 255)
                                                                }),
                                                        );
                                                    });
                                                }
                                            }
                                        }
                                        RightWidgetKind::Minimap => {
                                            card.horizontal(|h| {
                                                let status_dot = if state.is_panning {
                                                    egui::RichText::new("⋮⋮ ● PANNING")
                                                        .color(c32(56, 189, 248, 255))
                                                } else {
                                                    egui::RichText::new("⋮⋮ PAN MAP")
                                                        .color(c32(56, 189, 248, 255))
                                                };
                                                let grip = h
                                                    .add(
                                                        egui::Label::new(
                                                            status_dot.monospace().strong().size(10.0),
                                                        )
                                                        .sense(egui::Sense::drag()),
                                                    )
                                                    .on_hover_text("Drag up/down to reorder, or drag left outside panel to float/undock");
                                                if grip.hovered() {
                                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                                }
                                                if grip.drag_started() {
                                                    ui.dragging_right_widget = Some(kind);
                                                }
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "X{:+.0} Y{:+.0}",
                                                        state.camera_pan.x, state.camera_pan.y
                                                    ))
                                                    .monospace()
                                                    .size(9.2)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("×")
                                                            .on_hover_text("Unpin Pan Minimap (M)")
                                                            .clicked()
                                                        {
                                                            ui.minimap_pinned = false;
                                                        }
                                                        if r.small_button("Float")
                                                            .on_hover_text("Float / undock Pan Minimap")
                                                            .clicked()
                                                        {
                                                            ui.minimap_dock = MinimapDock::Floating;
                                                            if ui.minimap_pos.is_none() {
                                                                ui.minimap_pos = Some(egui::pos2(
                                                                    (panel_left_x - map_card_w - 24.0).max(24.0),
                                                                    120.0,
                                                                ));
                                                            }
                                                        }
                                                        if r.add_enabled(can_down, egui::Button::new("↓").small())
                                                            .on_hover_text("Move widget down")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, 1));
                                                        }
                                                        if r.add_enabled(can_up, egui::Button::new("↑").small())
                                                            .on_hover_text("Move widget up")
                                                            .clicked()
                                                        {
                                                            move_req = Some((kind, -1));
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            render_minimap_canvas_and_footer(
                                                card,
                                                state,
                                                active_node.name.as_str(),
                                                tree.root_id,
                                                map_card_w,
                                                148.0,
                                            );
                                        }
                                    }
                                });

                            widget_rects.push((kind, frame_resp.response.rect));
                            sc.add_space(8.0);
                        }

                        // Installed optional library widgets (e.g. Background Grid & Wallpaper) + custom/API widgets
                        render_installed_optional_and_custom_widgets(
                            ctx,
                            sc,
                            sc_card_w,
                            platform,
                            agent_bridge,
                            state,
                            ui,
                            tree,
                            active_node,
                            now_secs,
                        );
                    });

                // Apply explicit ↑ / ↓ widget reorder button clicks (skipping hidden widgets)
                if let Some((kind, dir)) = move_req {
                    if let Some(vis_pos) = visible_widgets.iter().position(|&k| k == kind) {
                        let target_vis = if dir < 0 {
                            vis_pos.checked_sub(1)
                        } else if vis_pos + 1 < visible_widgets.len() {
                            Some(vis_pos + 1)
                        } else {
                            None
                        };
                        if let Some(t_vis) = target_vis {
                            let other = visible_widgets[t_vis];
                            if let (Some(a), Some(b)) = (
                                ui.right_widget_order.iter().position(|&k| k == kind),
                                ui.right_widget_order.iter().position(|&k| k == other),
                            ) {
                                ui.right_widget_order.swap(a, b);
                                order_changed = true;
                            }
                        }
                    }
                }

                // Live tactile vertical drag-and-drop reordering (plus horizontal undock for Minimap)
                if let Some(dragged) = ui.dragging_right_widget {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(ptr) = ctx.pointer_interact_pos() {
                        if dragged == RightWidgetKind::Minimap && ptr.x < panel_left_x - 18.0 {
                            ui.minimap_dock = MinimapDock::Floating;
                            ui.minimap_dragging = true;
                            ui.minimap_pos = Some(egui::pos2(ptr.x - map_card_w * 0.5, ptr.y - 12.0));
                            ui.dragging_right_widget = None;
                        } else if let Some(drag_pos) =
                            ui.right_widget_order.iter().position(|&k| k == dragged)
                        {
                            for &(other_kind, rect) in &widget_rects {
                                if other_kind == dragged {
                                    continue;
                                }
                                if let Some(other_pos) =
                                    ui.right_widget_order.iter().position(|&k| k == other_kind)
                                {
                                    let mid_y = rect.center().y;
                                    let crossed_up = drag_pos > other_pos && ptr.y < mid_y;
                                    let crossed_down = drag_pos < other_pos && ptr.y > mid_y;
                                    if crossed_up || crossed_down {
                                        let item = ui.right_widget_order.remove(drag_pos);
                                        ui.right_widget_order.insert(other_pos, item);
                                        order_changed = true;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if !ctx.input(|i| i.pointer.any_down()) {
                        ui.dragging_right_widget = None;
                        order_changed = true;
                    }
                }

                if order_changed {
                    ui.persist_settings(&platform.0.config_dir(), Some(&tree.root_path));
                }
            });
        let rw = right_resp.response.rect.width().round();
        if rw >= 260.0 && rw <= 460.0 && (rw - ui.right_panel_width).abs() >= 2.0 {
            ui.right_panel_width = rw;
        }
        if let Some(pos) = ctx.pointer_hover_pos() {
            if right_resp.response.rect.contains(pos) {
                pointer_in_right_drawer = true;
            }
        }
    } else {
        // Sleek compact re-open pill when the Right Widgets Panel is collapsed
        egui::Area::new(egui::Id::new("reopen_right_widgets_pill"))
            .anchor(egui::Align2::RIGHT_TOP, [-12.0, 82.0])
            .show(ctx, |area| {
                if area
                    .add(
                        egui::Button::new("Widgets")
                            .fill(c32(9, 14, 24, 228))
                            .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 140))),
                    )
                    .on_hover_text("Open Right Guides, Notifications & Minimap Panel")
                    .clicked()
                {
                    ui.right_panel_open = true;
                }
            });
    }

    pointer_in_right_drawer
}
