use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_modals(
    ctx: &egui::Context,
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    ui: &mut UiState,
    state: &mut VoxelWorldState,
    hotkeys: &mut HotkeyStore,
    current_root_path: &Path,
    fs_cmd: &FsCommandSender,
    now: f64,
) -> Option<(PathBuf, bool)> {
    let mut chosen_root: Option<(PathBuf, bool)> = None;
    let cfg_dir = platform.0.config_dir();

    // Branded Animated Welcome Studio (sharp 90° VEXPL geometry + live 3D trio backdrop)
    if ui.show_onboarding {
        let has_tree = state.tree.is_some();
        // Keep 60fps animation alive while Welcome Studio is visible
        ctx.request_repaint();

        let t = now as f32;
        let pulse01 = 0.5 + 0.5 * (t * 2.4).sin();
        let cyan = c32(125, 211, 252, 255); // VEXPL Ice Sky Cyan #7DD3FC
        let mint = c32(127, 227, 181, 255); // VEXPL Luminous Mint #7FE3B5
        let ice_white = c32(239, 247, 255, 255);

        // When on first install (no tree yet), paint subtle animated brand hex-grid framing
        // & live 3D showcase telemetry on the left side of the viewport (non-interactive!)
        if !has_tree {
            let screen = ctx.screen_rect();
            let bg_painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::new("vexpl_onboarding_hex_bg"),
            ));
            // Subtle isometric hex/voxel lattice matching assets/brand/vexpl-banner.png
            let hex_r = 68.0_f32;
            let dx = hex_r * 1.732_050_8;
            let dy = hex_r * 1.5;
            let sweep_x = screen.left() + ((t * 0.14).fract()) * (screen.width() + 260.0) - 130.0;
            let cols = (screen.width() / dx).ceil() as i32 + 2;
            let rows = (screen.height() / dy).ceil() as i32 + 2;
            for row in 0..rows {
                for col in 0..cols {
                    let cx = screen.left() + col as f32 * dx + if row % 2 == 1 { dx * 0.5 } else { 0.0 };
                    let cy = screen.top() + row as f32 * dy;
                    let dist = (cx - sweep_x).abs();
                    let wave = (1.0 - (dist / 220.0).min(1.0)).powi(2);
                    let alpha = (18.0 + wave * 34.0) as u8;
                    let stroke_col = if wave > 0.35 {
                        c32(127, 227, 181, alpha)
                    } else {
                        c32(125, 211, 252, alpha)
                    };
                    let mut pts = [egui::Pos2::ZERO; 6];
                    for k in 0..6 {
                        let ang = (k as f32) * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_6;
                        pts[k] = egui::pos2(cx + hex_r * ang.cos(), cy + hex_r * ang.sin());
                    }
                    for k in 0..6 {
                        bg_painter.line_segment(
                            [pts[k], pts[(k + 1) % 6]],
                            egui::Stroke::new(1.0_f32, stroke_col),
                        );
                    }
                }
            }

            // Bottom-left outlined Rust & Bevy credit badge
            egui::Area::new(egui::Id::new("vexpl_hero_stage_credit"))
                .anchor(egui::Align2::LEFT_BOTTOM, [30.0, -24.0])
                .interactable(false)
                .order(egui::Order::Middle)
                .show(ctx, |area| {
                    egui::Frame::NONE
                        .fill(c32(8, 12, 20, 212))
                        .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 72)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(area, |hud| {
                            hud.horizontal(|h| {
                                let dot_a = (150.0 + pulse01 * 105.0) as u8;
                                h.label(
                                    egui::RichText::new("■")
                                        .monospace()
                                        .size(11.0)
                                        .color(c32(127, 227, 181, dot_a)),
                                );
                                h.label(
                                    egui::RichText::new("BUILT ON RUST & BEVY")
                                        .monospace()
                                        .strong()
                                        .size(11.0)
                                        .color(cyan),
                                );
                            });
                        });
                });
        }

        let mut keep_open = ui.show_onboarding;
        let anchor_align = if has_tree {
            egui::Align2::CENTER_CENTER
        } else {
            egui::Align2::RIGHT_CENTER
        };
        let anchor_offset = if has_tree { [0.0, 0.0] } else { [-42.0, 14.0] };

        let mut win = egui::Window::new("VEXPL // WORKSPACE INITIALIZER")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(anchor_align, anchor_offset)
            .frame(
                egui::Frame::NONE
                    .fill(c32(8, 12, 20, 242))
                    .stroke(egui::Stroke::new(1.2_f32, c32(125, 211, 252, 135)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::same(22)),
            );
        if has_tree {
            win = win.open(&mut keep_open);
        }

        let win_resp = win.show(ctx, |w| {
            w.set_width(510.0);

            // Top Brand Row: Official VEXPL Logo (icon + geometric wordmark) + live status badge
            w.horizontal(|top| {
                if let Some(ref logo_tex) = ui.vexpl_logo_tex {
                    let sz = logo_tex.size_vec2();
                    let h = 44.0_f32;
                    let w_img = (sz.x / sz.y.max(1.0)) * h;
                    top.add(
                        egui::Image::new((logo_tex.id(), egui::vec2(w_img, h)))
                            .maintain_aspect_ratio(true),
                    );
                } else {
                    top.label(
                        egui::RichText::new("VEXPL")
                            .monospace()
                            .strong()
                            .size(28.0)
                            .color(ice_white),
                    );
                }
                top.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |r| {
                    if has_tree {
                        if r.button("×").clicked() {
                            ui.show_onboarding = false;
                        }
                    }
                    let led_a = (140.0 + pulse01 * 115.0) as u8;
                    egui::Frame::NONE
                        .fill(c32(10, 18, 28, 230))
                        .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 130)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(r, |b| {
                            b.horizontal(|bh| {
                                bh.label(
                                    egui::RichText::new("■")
                                        .monospace()
                                        .size(9.0)
                                        .color(c32(127, 227, 181, led_a)),
                                );
                                bh.label(
                                    egui::RichText::new(format!(
                                        "{} · BETA",
                                        platform.0.os_name().to_ascii_uppercase()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.5)
                                    .color(mint),
                                );
                            });
                        });
                });
            });

            w.add_space(10.0);

            // Translucent optical glass pipe with glowing rings gliding smoothly through it (matches the 3D render!)
            let (pipe_box, _) =
                w.allocate_exact_size(egui::vec2(510.0, 18.0), egui::Sense::hover());
            let rp = w.painter();
            let cy = pipe_box.center().y;
            let tube_top = cy - 5.5;
            let tube_bot = cy + 5.5;
            let flange_w = 8.0_f32;
            let tube_left = pipe_box.left() + flange_w;
            let tube_right = pipe_box.right() - flange_w;
            let tube_rect = egui::Rect::from_min_max(
                egui::pos2(tube_left, tube_top),
                egui::pos2(tube_right, tube_bot),
            );

            // Glass tube interior tint & luminous centerline conduit filament
            rp.rect_filled(tube_rect, egui::CornerRadius::ZERO, c32(14, 34, 38, 170));
            rp.line_segment(
                [egui::pos2(tube_left, cy), egui::pos2(tube_right, cy)],
                egui::Stroke::new(1.5_f32, c32(127, 227, 181, 95)),
            );

            // Calmly gliding luminous rings moving inside the translucent glass pipe
            let inner_span = (tube_right - tube_left - 12.0).max(1.0);
            for i in 0..5 {
                let u = (t * 0.17 + i as f32 / 5.0).fract();
                let rx = tube_left + 6.0 + u * inner_span;
                // Smooth fade-in/fade-out at the docking flanges
                let edge_fade = (u * 8.0).min(1.0).min(((1.0 - u) * 8.0).min(1.0));
                let is_mint = i % 2 == 0;
                let base_r = if is_mint { 127 } else { 125 };
                let base_g = if is_mint { 227 } else { 211 };
                let base_b = if is_mint { 181 } else { 252 };

                // Soft bloom halo around the ring inside the glass
                let halo = egui::Rect::from_min_max(
                    egui::pos2((rx - 10.0).max(tube_left), tube_top + 1.0),
                    egui::pos2((rx + 10.0).min(tube_right), tube_bot - 1.0),
                );
                rp.rect_filled(
                    halo,
                    egui::CornerRadius::ZERO,
                    c32(base_r, base_g, base_b, (48.0 * edge_fade) as u8),
                );

                // Glowing 3D ring collar (outer luminous rim + bright white-mint specular core)
                let ring_outer = egui::Rect::from_min_max(
                    egui::pos2((rx - 3.5).max(tube_left), tube_top + 1.0),
                    egui::pos2((rx + 3.5).min(tube_right), tube_bot - 1.0),
                );
                rp.rect_stroke(
                    ring_outer,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(
                        1.4_f32,
                        c32(base_r, base_g, base_b, (230.0 * edge_fade) as u8),
                    ),
                    egui::StrokeKind::Inside,
                );
                let ring_core = egui::Rect::from_min_max(
                    egui::pos2((rx - 1.2).max(tube_left), tube_top + 2.0),
                    egui::pos2((rx + 1.2).min(tube_right), tube_bot - 2.0),
                );
                rp.rect_filled(
                    ring_core,
                    egui::CornerRadius::ZERO,
                    c32(236, 253, 250, (240.0 * edge_fade) as u8),
                );
            }

            // Glass outer walls + crisp upper specular reflection streak
            rp.line_segment(
                [egui::pos2(tube_left, tube_top), egui::pos2(tube_right, tube_top)],
                egui::Stroke::new(1.0_f32, c32(127, 227, 181, 165)),
            );
            rp.line_segment(
                [egui::pos2(tube_left, tube_bot), egui::pos2(tube_right, tube_bot)],
                egui::Stroke::new(1.0_f32, c32(125, 211, 252, 125)),
            );
            rp.line_segment(
                [
                    egui::pos2(tube_left + 2.0, tube_top + 2.2),
                    egui::pos2(tube_right - 2.0, tube_top + 2.2),
                ],
                egui::Stroke::new(1.0_f32, c32(239, 247, 255, 85)),
            );

            // Machined dark-chrome docking flanges + glowing mint gaskets at both pipe ends
            for is_left in [true, false] {
                let fx0 = if is_left {
                    pipe_box.left()
                } else {
                    pipe_box.right() - flange_w
                };
                let flange = egui::Rect::from_min_max(
                    egui::pos2(fx0, pipe_box.top() + 1.0),
                    egui::pos2(fx0 + flange_w, pipe_box.bottom() - 1.0),
                );
                rp.rect_filled(flange, egui::CornerRadius::ZERO, c32(24, 35, 52, 250));
                rp.rect_stroke(
                    flange,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(1.0_f32, c32(125, 211, 252, 115)),
                    egui::StrokeKind::Inside,
                );
                let gx = if is_left { fx0 + flange_w } else { fx0 - 2.0 };
                let gasket = egui::Rect::from_min_max(
                    egui::pos2(gx, tube_top - 1.0),
                    egui::pos2(gx + 2.0, tube_bot + 1.0),
                );
                rp.rect_filled(gasket, egui::CornerRadius::ZERO, mint);
            }

            w.add_space(10.0);
            w.label(
                egui::RichText::new(
                    "Choose a folder below to explore in 3D — every folder is a 6-sided voxel showing its files, stats, and subfolders live.",
                )
                .size(12.0)
                .color(c32(203, 218, 235, 255)),
            );
            w.add_space(10.0);

            // 6 True 1:1 Voxel Face Squares (78x78 sharp squares lined up like actual voxel faces!)
            let auto_face_idx = ((t / 1.8) as usize) % 6;
            let face_specs = [
                ("01", "FRONT", "Categories", "& archives", cyan),
                ("02", "BACK", "Stats, ops", "& delete", c32(251, 191, 36, 255)),
                ("03", "LEFT", "Create new", "& paste", c32(163, 230, 53, 255)),
                ("04", "RIGHT", "Open, edit", "& preview", ice_white),
                ("05", "TOP", "Subtree", "map above", mint),
                ("06", "BOTTOM", "Parent &", "storage", c32(192, 132, 252, 255)),
            ];
            let sq = 78.0_f32;
            w.horizontal(|row| {
                row.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);
                for (idx, (num, title, line1, line2, col)) in face_specs.iter().enumerate() {
                    let (rect, resp) =
                        row.allocate_exact_size(egui::vec2(sq, sq), egui::Sense::hover());
                    let lit = resp.hovered() || idx == auto_face_idx;
                    let p = row.painter();

                    // Sharp 1:1 obsidian voxel square face
                    p.rect_filled(
                        rect,
                        egui::CornerRadius::ZERO,
                        if lit {
                            c32(14, 24, 38, 244)
                        } else {
                            c32(10, 15, 25, 228)
                        },
                    );
                    // Subtle internal voxel crosshairs
                    p.line_segment(
                        [
                            egui::pos2(rect.center().x, rect.top() + 4.0),
                            egui::pos2(rect.center().x, rect.bottom() - 4.0),
                        ],
                        egui::Stroke::new(1.0_f32, c32(125, 211, 252, 14)),
                    );
                    p.line_segment(
                        [
                            egui::pos2(rect.left() + 4.0, rect.center().y),
                            egui::pos2(rect.right() - 4.0, rect.center().y),
                        ],
                        egui::Stroke::new(1.0_f32, c32(125, 211, 252, 14)),
                    );
                    // Crisp 2.5px top accent bar (matches 3D voxel face headers)
                    p.rect_filled(
                        egui::Rect::from_min_max(
                            rect.left_top(),
                            egui::pos2(rect.right(), rect.top() + 2.5),
                        ),
                        egui::CornerRadius::ZERO,
                        if lit {
                            *col
                        } else {
                            c32(col.r(), col.g(), col.b(), 125)
                        },
                    );
                    // Outer sharp 90° border
                    p.rect_stroke(
                        rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(
                            if lit { 1.3_f32 } else { 1.0_f32 },
                            if lit { *col } else { c32(125, 211, 252, 42) },
                        ),
                        egui::StrokeKind::Inside,
                    );

                    // Top-left face index number + top-right pip
                    p.text(
                        egui::pos2(rect.left() + 6.0, rect.top() + 7.0),
                        egui::Align2::LEFT_TOP,
                        *num,
                        egui::FontId::monospace(8.5),
                        c32(120, 140, 165, 230),
                    );
                    p.rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(rect.right() - 10.0, rect.top() + 8.5),
                            egui::vec2(4.0, 4.0),
                        ),
                        egui::CornerRadius::ZERO,
                        if lit { *col } else { c32(col.r(), col.g(), col.b(), 110) },
                    );

                    // Centered bold face title
                    p.text(
                        egui::pos2(rect.center().x, rect.top() + 29.0),
                        egui::Align2::CENTER_CENTER,
                        *title,
                        egui::FontId::monospace(10.5),
                        if lit { *col } else { c32(226, 238, 250, 255) },
                    );

                    // Crisp 2-line face role caption inside the square
                    p.text(
                        egui::pos2(rect.center().x, rect.top() + 48.0),
                        egui::Align2::CENTER_CENTER,
                        *line1,
                        egui::FontId::proportional(9.5),
                        c32(162, 180, 200, 255),
                    );
                    p.text(
                        egui::pos2(rect.center().x, rect.top() + 60.0),
                        egui::Align2::CENTER_CENTER,
                        *line2,
                        egui::FontId::proportional(9.5),
                        c32(138, 156, 178, 255),
                    );
                }
            });

            w.add_space(12.0);

            // 01 // SELECT WORKSPACE ROOT
            w.label(
                egui::RichText::new("01 // SELECT WORKSPACE ROOT FOLDER")
                    .monospace()
                    .strong()
                    .size(10.5)
                    .color(cyan),
            );
            w.add_space(6.0);

            let mut enter_pressed = false;
            w.horizontal(|row| {
                let resp = row.add(
                    egui::TextEdit::singleline(&mut ui.onboarding_path_input)
                        .desired_width(404.0)
                        .hint_text("Select or paste any folder path…"),
                );
                if resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enter_pressed = true;
                }
                let browse_btn = egui::Button::new(
                    egui::RichText::new("BROWSE…")
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(ice_white),
                )
                .fill(c32(14, 24, 38, 240))
                .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 130)))
                .corner_radius(egui::CornerRadius::ZERO);
                if row.add(browse_btn).clicked() {
                    let seed = {
                        let p = PathBuf::from(ui.onboarding_path_input.trim());
                        if p.exists() && p.is_dir() {
                            p
                        } else {
                            platform.0.default_root()
                        }
                    };
                    ui.browse_in_progress = true;
                    ui.browse_for_onboarding = true;
                    platform.0.spawn_folder_picker(seed, ui.browse_tx.clone());
                }
            });

            w.add_space(7.0);
            let presets = platform.0.quick_root_presets();
            if !presets.is_empty() {
                w.horizontal_wrapped(|q| {
                    q.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                    q.label(
                        egui::RichText::new("QUICK:")
                            .monospace()
                            .size(10.0)
                            .color(c32(128, 148, 172, 255)),
                    );
                    for (lbl, preset_path) in presets {
                        let selected = ui
                            .onboarding_path_input
                            .trim()
                            .eq_ignore_ascii_case(&preset_path.to_string_lossy());
                        let btn = egui::Button::new(
                            egui::RichText::new(lbl)
                                .monospace()
                                .size(10.5)
                                .color(if selected { mint } else { c32(214, 228, 244, 255) }),
                        )
                        .fill(if selected {
                            c32(14, 30, 38, 245)
                        } else {
                            c32(11, 17, 29, 220)
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if selected {
                                mint
                            } else {
                                c32(125, 211, 252, 55)
                            },
                        ))
                        .corner_radius(egui::CornerRadius::ZERO);
                        if q.add(btn).clicked() {
                            ui.onboarding_path_input =
                                preset_path.to_string_lossy().to_string();
                        }
                    }
                });
            }

            w.add_space(8.0);
            w.checkbox(
                &mut ui.onboarding_remember_root,
                "Remember this folder as my default VEXPL root on startup",
            );

            if ui.rustyfiles_exe.is_some() {
                w.add_space(6.0);
                egui::Frame::NONE
                    .fill(c32(10, 16, 26, 225))
                    .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 110)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(w, |st| {
                        st.set_width(488.0);
                        st.label(
                            egui::RichText::new(
                                "RUSTYFILES DETECTED · Optional Two-Way Sync and tools available",
                            )
                            .monospace()
                            .size(10.0)
                            .color(mint),
                        );
                    });
            }

            w.add_space(14.0);

            // Bold animated sharp-cornered primary CTA button
            let cta_stroke_a = (165.0 + pulse01 * 90.0) as u8;
            let cta_btn = egui::Button::new(
                egui::RichText::new("▸  INITIALIZE VOXEL WORKSPACE")
                    .monospace()
                    .strong()
                    .size(12.5)
                    .color(ice_white),
            )
            .min_size(egui::vec2(if has_tree { 390.0 } else { 510.0 }, 36.0))
            .fill(c32(14, 34, 46, 245))
            .stroke(egui::Stroke::new(1.5_f32, c32(127, 227, 181, cta_stroke_a)))
            .corner_radius(egui::CornerRadius::ZERO);

            w.horizontal(|btns| {
                if btns.add(cta_btn).clicked() || enter_pressed {
                    let trimmed = ui.onboarding_path_input.trim().trim_matches('"');
                    let pb = PathBuf::from(trimmed);
                    if pb.exists() && pb.is_dir() {
                        chosen_root = Some((pb.clone(), false));
                        if !platform.0.is_root_drive(&pb) {
                            ui.show_onboarding = false;
                        }
                    } else {
                        state.status_toast = Some((
                            format!("Folder does not exist: {trimmed}"),
                            now,
                            true,
                        ));
                    }
                }
                if has_tree {
                    let cancel_btn = egui::Button::new(
                        egui::RichText::new("CANCEL")
                            .monospace()
                            .size(11.5)
                            .color(c32(180, 198, 220, 255)),
                    )
                    .min_size(egui::vec2(110.0, 36.0))
                    .fill(c32(11, 17, 29, 235))
                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 65)))
                    .corner_radius(egui::CornerRadius::ZERO);
                    if btns.add(cancel_btn).clicked() {
                        ui.show_onboarding = false;
                    }
                }
            });
        });

        // Paint crisp glowing L-shaped voxel corner brackets on the Welcome Studio outer frame!
        if let Some(inner) = win_resp {
            let r = inner.response.rect;
            let p = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("vexpl_onboarding_brackets"),
            ));
            let b_len = 16.0_f32;
            let b_col = c32(127, 227, 181, (175.0 + pulse01 * 80.0) as u8);
            let st = egui::Stroke::new(2.0_f32, b_col);
            // Top-left
            p.line_segment([r.left_top(), egui::pos2(r.left() + b_len, r.top())], st);
            p.line_segment([r.left_top(), egui::pos2(r.left(), r.top() + b_len)], st);
            // Top-right
            p.line_segment([r.right_top(), egui::pos2(r.right() - b_len, r.top())], st);
            p.line_segment([r.right_top(), egui::pos2(r.right(), r.top() + b_len)], st);
            // Bottom-left
            p.line_segment([r.left_bottom(), egui::pos2(r.left() + b_len, r.bottom())], st);
            p.line_segment([r.left_bottom(), egui::pos2(r.left(), r.bottom() - b_len)], st);
            // Bottom-right
            p.line_segment([r.right_bottom(), egui::pos2(r.right() - b_len, r.bottom())], st);
            p.line_segment([r.right_bottom(), egui::pos2(r.right(), r.bottom() - b_len)], st);
        }

        if has_tree && !keep_open {
            ui.show_onboarding = false;
        }
    }

    // ⚙ Virtual Folders & MCP Mount Manager (Windows mcpmount/WinFsp + Linux FUSE/virtio-fs/MCPFS)
    if ui.show_virtual_folders_modal && platform.0.supports_virtual_folders() {
        let mut open = ui.show_virtual_folders_modal;
        let win_title = if cfg!(windows) {
            "⚙ MCP Mounts (Windows WinFsp / mcpmount)"
        } else {
            "⚙ Virtual Folders (FUSE / virtio-fs / MCPFS)"
        };
        egui::Window::new(win_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(590.0)
            .default_height(520.0)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                w.horizontal(|h| {
                    h.label(
                        egui::RichText::new(if cfg!(windows) {
                            "ACTIVE WINDOWS MCPMOUNT (WINFSP) VOLUMES"
                        } else {
                            "ACTIVE FUSE, MCPFS & VIRTIO-FS MOUNTS"
                        })
                        .monospace()
                        .size(10.5)
                        .strong()
                        .color(c32(52, 211, 153, 255)),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("↻ Refresh Mounts").clicked() {
                            ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                        }
                    });
                });
                w.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("vfs_mounts_scroll")
                    .max_height(155.0)
                    .show(w, |sc| {
                        if ui.vfs_mounts_cache.is_empty() {
                            sc.label(
                                egui::RichText::new(if cfg!(windows) {
                                    "No active mcpmount volumes yet. Mount an MCP server below to explore its tools/, resources/ & skills/ as 3D voxels."
                                } else {
                                    "No active FUSE or virtio-fs mounts detected in /proc/mounts."
                                })
                                .size(11.0)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            let mounts = ui.vfs_mounts_cache.clone();
                            for m in mounts {
                                egui::Frame::NONE
                                    .fill(c32(15, 23, 42, 175))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::symmetric(9, 6))
                                    .show(sc, |row| {
                                        row.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(format!("[{}]", m.badge))
                                                    .monospace()
                                                    .strong()
                                                    .size(10.5)
                                                    .color(if m.badge == "MCPFS" || m.badge == "MCPMOUNT" {
                                                        c32(125, 211, 252, 255)
                                                    } else if m.badge == "virtio-fs" {
                                                        c32(192, 132, 252, 255)
                                                    } else {
                                                        c32(52, 211, 153, 255)
                                                    }),
                                            );
                                            h.vertical(|v| {
                                                v.label(
                                                    egui::RichText::new(
                                                        m.mount_point.to_string_lossy().as_ref(),
                                                    )
                                                    .monospace()
                                                    .size(11.5),
                                                );
                                                v.label(
                                                    egui::RichText::new(format!(
                                                        "{} · source: {}",
                                                        m.fs_type, m.source
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(c32(100, 116, 139, 255)),
                                                );
                                            });
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("Unmount").clicked() {
                                                        match platform.0.unmount_virtual_folder(&m.mount_point) {
                                                            Ok(msg) => {
                                                                state.status_toast = Some((msg, now, false));
                                                                ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                                                                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                                                    include_system: state.include_system,
                                                                    include_symlinks: state.include_symlinks,
                                                                });
                                                            }
                                                            Err(err) => {
                                                                state.status_toast = Some((err, now, true));
                                                            }
                                                        }
                                                    }
                                                    if r.small_button("Open Root").clicked() {
                                                        chosen_root = Some((m.mount_point.clone(), false));
                                                        ui.show_virtual_folders_modal = false;
                                                    }
                                                },
                                            );
                                        });
                                    });
                                sc.add_space(3.0);
                            }
                        }
                    });

                w.add_space(8.0);
                w.separator();
                w.add_space(4.0);

                w.label(
                    egui::RichText::new(if cfg!(windows) {
                        "MOUNT AN MCP SERVER AS A WINDOWS DRIVE OR FOLDER (MCPMOUNT + WINFSP)"
                    } else {
                        "CREATE / MOUNT A VIRTUAL FOLDER"
                    })
                    .monospace()
                    .size(10.5)
                    .strong()
                    .color(c32(56, 189, 248, 255)),
                );
                w.add_space(4.0);
                if cfg!(windows) {
                    ui.vfs_mode = VirtualFolderMode::McpmountWinFsp;
                } else {
                    w.horizontal_wrapped(|modes| {
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::McpfsFuse, "MCPFS (FUSE)");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::McpfsVirtioFs, "MCPFS (virtio-fs)");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::FuseOverlay, "FUSE Merged Overlay");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::FuseBind, "FUSE Bind Mirror");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::VirtioFs, "virtio-fs Host Share");
                        modes.selectable_value(&mut ui.vfs_mode, VirtualFolderMode::SymlinkCollection, "Symlink Virtual Folder");
                    });
                    w.add_space(6.0);
                }

                w.horizontal(|r| {
                    r.label(if cfg!(windows) {
                        "Drive Letter or New Folder:"
                    } else {
                        "Virtual Folder / Mountpoint:"
                    });
                    r.add(
                        egui::TextEdit::singleline(&mut ui.vfs_mount_input)
                            .desired_width(300.0)
                            .hint_text(if cfg!(windows) {
                                "M:  (or C:\\path\\new-mcp-dir)"
                            } else {
                                "/tmp/mcpfs-openai-docs"
                            }),
                    );
                    if cfg!(windows) && r.small_button("Free Drive").clicked() {
                        ui.vfs_mount_input = pick_free_windows_drive_letter();
                    }
                });

                match ui.vfs_mode {
                    VirtualFolderMode::McpmountWinFsp => {
                        w.add_space(4.0);
                        w.horizontal(|r| {
                            r.label("Transport:");
                            r.selectable_value(&mut ui.vfs_mcp_is_remote, true, "Remote HTTP / SSE URL");
                            r.selectable_value(&mut ui.vfs_mcp_is_remote, false, "Local Stdio Command");
                        });
                        if ui.vfs_mcp_is_remote {
                            w.horizontal(|r| {
                                r.label("MCP Server URL:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_url_input)
                                        .desired_width(380.0)
                                        .hint_text("https://developers.openai.com/mcp"),
                                );
                            });
                        } else {
                            w.horizontal(|r| {
                                r.label("Server Name:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_server_name)
                                        .desired_width(180.0)
                                        .hint_text("e.g. filesystem"),
                                );
                            });
                            w.horizontal(|r| {
                                r.label("Command:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_cmd_input)
                                        .desired_width(380.0)
                                        .hint_text("e.g. npx  or  uvx  or  python"),
                                );
                            });
                            w.horizontal(|r| {
                                r.label("Arguments:");
                                r.add(
                                    egui::TextEdit::singleline(&mut ui.vfs_mcp_args_input)
                                        .desired_width(380.0)
                                        .hint_text("Space-separated args, e.g. -y @modelcontextprotocol/server-filesystem"),
                                );
                            });
                        }
                        w.add_space(4.0);
                        w.horizontal_wrapped(|q| {
                            q.label(
                                egui::RichText::new("Presets:")
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                            if q.small_button("Example HTTP MCP").clicked() {
                                ui.vfs_mcp_is_remote = true;
                                ui.vfs_mcp_server_name = "openai-docs".to_string();
                                ui.vfs_mcp_url_input =
                                    "https://developers.openai.com/mcp".to_string();
                                if ui.vfs_mount_input.trim().is_empty() {
                                    ui.vfs_mount_input = pick_free_windows_drive_letter();
                                }
                            }
                            for srv in ui.ai_snapshot.mcp_servers.iter().take(6).cloned().collect::<Vec<_>>() {
                                if q.small_button(&srv.name).clicked() {
                                    ui.vfs_mcp_server_name = srv.name.clone();
                                    ui.vfs_mcp_is_remote = srv.is_remote_url;
                                    if srv.is_remote_url {
                                        ui.vfs_mcp_url_input = srv.target.clone();
                                    } else {
                                        ui.vfs_mcp_cmd_input = srv.target.clone();
                                        ui.vfs_mcp_args_input = srv.args.join(" ");
                                    }
                                    if ui.vfs_mount_input.trim().is_empty() {
                                        ui.vfs_mount_input = pick_free_windows_drive_letter();
                                    }
                                }
                            }
                        });
                        w.label(
                            egui::RichText::new(
                                "Uses Xopoko/mcpmount + WinFsp 2.x to mount tools\\*.exe, resources\\ & skills\\ natively on Windows.",
                            )
                            .size(10.2)
                            .color(c32(125, 211, 252, 255)),
                        );
                    }
                    VirtualFolderMode::McpfsFuse => {
                        w.horizontal(|r| {
                            r.label("MCP Server URL:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_mcp_url_input)
                                    .desired_width(360.0)
                                    .hint_text("https://developers.openai.com/mcp"),
                            );
                        });
                        w.horizontal_wrapped(|q| {
                            q.label(
                                egui::RichText::new("Presets:")
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                            if q.small_button("Example HTTP MCP").clicked() {
                                ui.vfs_mcp_url_input =
                                    "https://developers.openai.com/mcp".to_string();
                                if ui.vfs_mount_input.trim().is_empty() {
                                    ui.vfs_mount_input = "/tmp/mcpfs-openai-docs".to_string();
                                }
                            }
                            for srv in ui
                                .ai_snapshot
                                .mcp_servers
                                .iter()
                                .filter(|s| s.is_remote_url)
                                .take(4)
                                .cloned()
                                .collect::<Vec<_>>()
                            {
                                if q.small_button(&srv.name).clicked() {
                                    ui.vfs_mcp_url_input = srv.target.clone();
                                    ui.vfs_mount_input = format!("/tmp/mcpfs-{}", srv.name);
                                }
                            }
                        });
                        w.label(
                            egui::RichText::new(
                                "Mounts a remote MCP server via OpenAI `mcpfs-fusefs` exposing tools/, resources/ & skills/ as live voxels.",
                            )
                            .size(10.5)
                            .color(c32(125, 211, 252, 255)),
                        );
                    }
                    VirtualFolderMode::McpfsVirtioFs => {
                        w.horizontal(|r| {
                            r.label("MCPFS virtio-fs Tag:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_tag_input)
                                    .desired_width(240.0)
                                    .hint_text("e.g. mcpfs"),
                            );
                        });
                        w.label(
                            egui::RichText::new(
                                "Mounts an OpenAI `mcpfs-virtiofs` host device into a Linux VM/sandbox using `mount -t virtiofs`.",
                            )
                            .size(10.5)
                            .color(c32(192, 132, 252, 255)),
                        );
                    }
                    VirtualFolderMode::FuseOverlay | VirtualFolderMode::SymlinkCollection => {
                        w.label(
                            egui::RichText::new("Source folders (comma-separated):")
                                .size(11.5)
                                .color(c32(148, 163, 184, 255)),
                        );
                        w.add(
                            egui::TextEdit::singleline(&mut ui.vfs_sources_input)
                                .desired_width(560.0)
                                .hint_text("/path/folderA, /path/folderB"),
                        );
                    }
                    VirtualFolderMode::FuseBind => {
                        w.horizontal(|r| {
                            r.label("Source Folder:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_sources_input)
                                    .desired_width(420.0)
                                    .hint_text("/path/to/source"),
                            );
                        });
                    }
                    VirtualFolderMode::VirtioFs => {
                        w.horizontal(|r| {
                            r.label("virtio-fs Tag:");
                            r.add(
                                egui::TextEdit::singleline(&mut ui.vfs_tag_input)
                                    .desired_width(240.0)
                                    .hint_text("e.g. shared_fs"),
                            );
                        });
                    }
                }

                w.add_space(8.0);
                if w.button("▸ Create & Mount Virtual Folder").clicked() {
                    let mount_pt = PathBuf::from(ui.vfs_mount_input.trim());
                    let sources: Vec<PathBuf> = ui
                        .vfs_sources_input
                        .split(',')
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from)
                        .collect();
                    let spec = match ui.vfs_mode {
                        VirtualFolderMode::McpmountWinFsp => VirtualFolderSpec::McpmountWinFsp {
                            mount_point: mount_pt.clone(),
                            server_name: ui.vfs_mcp_server_name.trim().to_string(),
                            server_target: if ui.vfs_mcp_is_remote {
                                ui.vfs_mcp_url_input.trim().to_string()
                            } else {
                                ui.vfs_mcp_cmd_input.trim().to_string()
                            },
                            server_args: if ui.vfs_mcp_is_remote {
                                Vec::new()
                            } else {
                                ui.vfs_mcp_args_input
                                    .split_whitespace()
                                    .map(|s| s.to_string())
                                    .collect()
                            },
                            is_remote_url: ui.vfs_mcp_is_remote,
                        },
                        VirtualFolderMode::McpfsFuse => VirtualFolderSpec::McpfsFuse {
                            mount_point: mount_pt.clone(),
                            server_url: ui.vfs_mcp_url_input.trim().to_string(),
                        },
                        VirtualFolderMode::McpfsVirtioFs => VirtualFolderSpec::McpfsVirtioFs {
                            mount_point: mount_pt.clone(),
                            tag: ui.vfs_tag_input.trim().to_string(),
                        },
                        VirtualFolderMode::FuseOverlay => VirtualFolderSpec::FuseOverlay {
                            mount_point: mount_pt.clone(),
                            sources,
                        },
                        VirtualFolderMode::FuseBind => VirtualFolderSpec::FuseBind {
                            mount_point: mount_pt.clone(),
                            source: sources.into_iter().next().unwrap_or_default(),
                        },
                        VirtualFolderMode::VirtioFs => VirtualFolderSpec::VirtioFs {
                            mount_point: mount_pt.clone(),
                            tag: ui.vfs_tag_input.trim().to_string(),
                        },
                        VirtualFolderMode::SymlinkCollection => VirtualFolderSpec::SymlinkCollection {
                            folder_path: mount_pt.clone(),
                            targets: sources,
                        },
                    };
                    match platform.0.create_virtual_folder(spec) {
                        Ok(msg) => {
                            state.status_toast = Some((msg, now, false));
                            ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                            let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                include_system: state.include_system,
                                include_symlinks: state.include_symlinks,
                            });
                        }
                        Err(err) => {
                            state.status_toast = Some((err, now, true));
                        }
                    }
                }
            });
        if !open {
            ui.show_virtual_folders_modal = false;
        }
    }

    // ■ Built-In AI Markdown Editor & Live Preview Modal
    if let Some(md_path) = ui.md_editor_path.clone() {
        let mut open = true;
        let fname = md_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Markdown".to_string());
        let title = if ui.md_editor_dirty {
            format!("■ Markdown Editor · {fname} *")
        } else {
            format!("■ Markdown Editor · {fname}")
        };
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(860.0)
            .default_height(560.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                w.horizontal_wrapped(|bar| {
                    bar.selectable_value(&mut ui.md_editor_view_mode, 0, "Split");
                    bar.selectable_value(&mut ui.md_editor_view_mode, 1, "Edit");
                    bar.selectable_value(&mut ui.md_editor_view_mode, 2, "Preview");
                    bar.separator();
                    let save_btn = egui::Button::new(
                        egui::RichText::new("✓ Save")
                            .strong()
                            .color(c32(248, 250, 252, 255)),
                    )
                    .fill(if ui.md_editor_dirty {
                        c32(127, 227, 181, 75)
                    } else {
                        c32(30, 41, 59, 185)
                    });
                    if bar.add(save_btn).clicked() {
                        match fs::write(&md_path, &ui.md_editor_content) {
                            Ok(_) => {
                                ui.md_editor_dirty = false;
                                ui.md_cache_folder.clear();
                                if let Some(parent) = md_path.parent() {
                                    state.record_activity(
                                        parent,
                                        ActivityKind::Modified,
                                        format!("Saved {fname}"),
                                    );
                                }
                                state.status_toast = Some((
                                    format!("Saved {}", md_path.display()),
                                    now,
                                    false,
                                ));
                            }
                            Err(e) => {
                                state.status_toast =
                                    Some((format!("Save failed: {e}"), now, true));
                            }
                        }
                    }
                    if let Some(app) = ui.ai_snapshot.markdown_apps.first().cloned() {
                        if bar.small_button(format!("▸ Open in {}", app.name)).clicked() {
                            if let Err(e) = launch_markdown_app(&app, &md_path) {
                                state.status_toast = Some((e, now, true));
                            }
                        }
                    }
                    if let Some(ide) = ui.ai_snapshot.ides.first().cloned() {
                        if bar.small_button(format!("▸ Open in {}", ide.name)).clicked() {
                            if let Err(e) = launch_ide_target(&ide, &md_path) {
                                state.status_toast = Some((e, now, true));
                            }
                        }
                    }
                    bar.label(
                        egui::RichText::new(truncate_str(&md_path.to_string_lossy(), 54))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });
                w.separator();

                let avail = w.available_size();
                let body_h = (avail.y - 8.0).max(240.0);
                let render_preview = |p_ui: &mut egui::Ui, content: &str| {
                    let mut in_code = false;
                    for raw_line in content.lines() {
                        let line = raw_line.trim_end();
                        if line.trim_start().starts_with("```") {
                            in_code = !in_code;
                            p_ui.separator();
                            continue;
                        }
                        if in_code {
                            p_ui.label(
                                egui::RichText::new(line)
                                    .monospace()
                                    .size(11.0)
                                    .color(c32(125, 211, 252, 255)),
                            );
                        } else if let Some(h1) = line.strip_prefix("# ") {
                            p_ui.add_space(4.0);
                            p_ui.label(
                                egui::RichText::new(h1)
                                    .strong()
                                    .size(18.0)
                                    .color(c32(248, 250, 252, 255)),
                            );
                            p_ui.separator();
                        } else if let Some(h2) = line.strip_prefix("## ") {
                            p_ui.add_space(4.0);
                            p_ui.label(
                                egui::RichText::new(h2)
                                    .strong()
                                    .size(14.5)
                                    .color(c32(127, 227, 181, 255)),
                            );
                        } else if let Some(h3) = line.strip_prefix("### ") {
                            p_ui.label(
                                egui::RichText::new(h3)
                                    .strong()
                                    .size(12.5)
                                    .color(c32(192, 132, 252, 255)),
                            );
                        } else if let Some(t) = line.trim_start().strip_prefix("- [ ] ") {
                            p_ui.label(
                                egui::RichText::new(format!("[ ] {t}"))
                                    .size(11.5)
                                    .color(c32(253, 230, 138, 255)),
                            );
                        } else if let Some(t) = line
                            .trim_start()
                            .strip_prefix("- [x] ")
                            .or_else(|| line.trim_start().strip_prefix("- [X] "))
                        {
                            p_ui.label(
                                egui::RichText::new(format!("[x] {t}"))
                                    .size(11.5)
                                    .color(c32(127, 227, 181, 255)),
                            );
                        } else if let Some(b) = line.trim_start().strip_prefix("- ") {
                            p_ui.label(
                                egui::RichText::new(format!("• {b}"))
                                    .size(11.5)
                                    .color(c32(226, 232, 240, 255)),
                            );
                        } else if let Some(q) = line.trim_start().strip_prefix("> ") {
                            p_ui.label(
                                egui::RichText::new(format!("│ {q}"))
                                    .italics()
                                    .size(11.2)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        } else if line.is_empty() {
                            p_ui.add_space(4.0);
                        } else {
                            p_ui.label(
                                egui::RichText::new(line)
                                    .size(11.5)
                                    .color(c32(226, 232, 240, 255)),
                            );
                        }
                    }
                };

                match ui.md_editor_view_mode {
                    1 => {
                        egui::ScrollArea::vertical()
                            .id_salt("md_editor_only_scroll")
                            .max_height(body_h)
                            .show(w, |sc| {
                                let resp = sc.add(
                                    egui::TextEdit::multiline(&mut ui.md_editor_content)
                                        .code_editor()
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(28),
                                );
                                if resp.changed() {
                                    ui.md_editor_dirty = true;
                                }
                            });
                    }
                    2 => {
                        egui::ScrollArea::vertical()
                            .id_salt("md_preview_only_scroll")
                            .max_height(body_h)
                            .show(w, |sc| {
                                render_preview(sc, &ui.md_editor_content);
                            });
                    }
                    _ => {
                        let col_w = ((avail.x - 22.0) * 0.5).max(200.0);
                        w.horizontal_top(|cols| {
                            cols.vertical(|left| {
                                left.set_width(col_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("md_split_edit_scroll")
                                    .max_height(body_h)
                                    .show(left, |sc| {
                                        let resp = sc.add(
                                            egui::TextEdit::multiline(&mut ui.md_editor_content)
                                                .code_editor()
                                                .desired_width(col_w - 14.0)
                                                .desired_rows(28),
                                        );
                                        if resp.changed() {
                                            ui.md_editor_dirty = true;
                                        }
                                    });
                            });
                            cols.separator();
                            cols.vertical(|right| {
                                right.set_width(col_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("md_split_preview_scroll")
                                    .max_height(body_h)
                                    .show(right, |sc| {
                                        render_preview(sc, &ui.md_editor_content);
                                    });
                            });
                        });
                    }
                }
            });
        if !open {
            ui.md_editor_path = None;
        }
    }

    // ■ Expandable Full IDE-Style Live Editor Window (Agent-Touched Sidebar + Live Reload + [Code | Live Diff])
    if ui.show_ide_editor {
        let mut open = ui.show_ide_editor;
        let mut dock_back = false;
        let cur_fname = ui
            .editing_file_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "No File Open".to_string());
        let dirty_mark = if ui.editing_file_dirty { " *" } else { "" };

        let screen_sz = ctx.screen_rect().size();
        let max_win_sz = egui::vec2((screen_sz.x - 48.0).max(680.0), (screen_sz.y - 68.0).max(420.0));
        let def_win_sz = egui::vec2(1040.0_f32.min(max_win_sz.x), 640.0_f32.min(max_win_sz.y));

        egui::Window::new(format!("■ VEXPL LIVE IDE · {cur_fname}{dirty_mark}"))
            .id(egui::Id::new("vexpl_full_ide_editor_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(def_win_sz)
            .min_size([640.0, 400.0])
            .max_size(max_win_sz)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.screen_rect().center())
            .show(ctx, |w| {
                // Top IDE Toolbar
                w.horizontal_wrapped(|bar| {
                    bar.checkbox(&mut ui.editor_follow_agent, "Follow Agent Edits")
                        .on_hover_text(
                            "Automatically switch to and live-reload files as AI agents edit/create/read them",
                        );
                    bar.checkbox(&mut ui.editor_highlight_changes, "Highlight Changes")
                        .on_hover_text(
                            "Highlight changed lines (+ emerald / ~ amber) right inside the Code viewer",
                        );
                    bar.separator();
                    if bar
                        .selectable_label(ui.editor_view_mode == 0, "■ Code")
                        .clicked()
                    {
                        ui.editor_view_mode = 0;
                    }
                    let diff_lbl = if ui.editing_diff_stats.0 > 0 || ui.editing_diff_stats.1 > 0 {
                        format!(
                            "⇄ Live Diff (+{} / -{})",
                            ui.editing_diff_stats.0, ui.editing_diff_stats.1
                        )
                    } else {
                        "⇄ Live Diff".to_string()
                    };
                    if bar
                        .selectable_label(ui.editor_view_mode == 1, diff_lbl)
                        .clicked()
                    {
                        ui.editor_view_mode = 1;
                        if ui.editing_live_diff.is_empty() {
                            if let Some(ep) = ui.editing_file_path.clone() {
                                let cur_txt = ui.editing_file_content.clone();
                                ui.populate_best_diff_for_active(&ep, &cur_txt, false);
                            }
                        }
                    }
                    if bar
                        .selectable_label(ui.editor_view_mode == 2, "Split")
                        .on_hover_text("Side-by-side Before / After live diff")
                        .clicked()
                    {
                        ui.editor_view_mode = 2;
                        if ui.editing_live_diff.is_empty() {
                            if let Some(ep) = ui.editing_file_path.clone() {
                                let cur_txt = ui.editing_file_content.clone();
                                ui.populate_best_diff_for_active(&ep, &cur_txt, false);
                            }
                        }
                    }
                    if let Some(pkind) = ui
                        .editing_file_path
                        .as_deref()
                        .and_then(super::previews::rich_preview_kind_for_path)
                    {
                        let p_lbl = match pkind {
                            super::previews::RichPreviewKind::Image => "Image",
                            super::previews::RichPreviewKind::CsvTable => "Table",
                            super::previews::RichPreviewKind::JsonTree => "Tree",
                        };
                        if bar
                            .selectable_label(ui.editor_view_mode == 3, p_lbl)
                            .on_hover_text("Rich interactive preview (Image / CSV Table / JSON Tree)")
                            .clicked()
                        {
                            ui.editor_view_mode = 3;
                        }
                    }
                    let lang_badge = CodeLang::from_path(ui.editing_file_path.as_deref()).badge();
                    bar.label(
                        egui::RichText::new(format!("[{lang_badge}]"))
                            .monospace()
                            .strong()
                            .size(9.5)
                            .color(c32(125, 211, 252, 220)),
                    );
                    if let Some((ref badge, rgb, ref tstr, _)) = ui.editing_last_agent_badge {
                        bar.separator();
                        bar.label(
                            egui::RichText::new(format!("● {badge} · {tstr}"))
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(rgb32(rgb)),
                        );
                    }
                    bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("Dock")
                            .on_hover_text("Dock back into the Left Side Panel")
                            .clicked()
                        {
                            dock_back = true;
                        }
                        if let Some(ref ep) = ui.editing_file_path.clone() {
                            if r.small_button("External")
                                .on_hover_text("Open in external IDE / editor")
                                .clicked()
                            {
                                if let Err(err) = platform.0.open_file_in_editor(ep) {
                                    state.status_toast = Some((err, now, true));
                                }
                            }
                            if r.small_button("↻ Reload")
                                .on_hover_text("Reload latest file contents from disk")
                                .clicked()
                            {
                                if let Ok(fresh) = fs::read_to_string(ep) {
                                    let (a, rem, dl) =
                                        compute_live_diff(&ui.editing_file_content, &fresh);
                                    let first_ln = dl.iter().find_map(|d| match d {
                                        LiveDiffLine::Added(ln, _)
                                        | LiveDiffLine::Removed(ln, _) => Some(*ln),
                                        LiveDiffLine::Context(_, _) => None,
                                    });
                                    ui.editing_prev_content =
                                        std::mem::replace(&mut ui.editing_file_content, fresh);
                                    ui.editing_diff_stats = (a, rem);
                                    ui.editing_live_diff = dl;
                                    ui.editing_focus_line = first_ln;
                                    ui.editing_scroll_to_line = first_ln;
                                    ui.editing_file_dirty = false;
                                    ui.editing_external_changed = None;
                                }
                            }
                            let ctrl_s = ctx.input(|i| {
                                i.modifiers.ctrl && i.key_pressed(egui::Key::S)
                            });
                            if r.button(
                                egui::RichText::new(if ui.editing_file_dirty {
                                    "Save * (Ctrl+S)"
                                } else {
                                    "Save (Ctrl+S)"
                                })
                                .strong()
                                .size(10.5),
                            )
                            .clicked()
                                || ctrl_s
                            {
                                match fs::write(ep, &ui.editing_file_content) {
                                    Ok(_) => {
                                        ui.editing_file_dirty = false;
                                        ui.editing_prev_content = ui.editing_file_content.clone();
                                        ui.editing_external_changed = None;
                                        state.status_toast = Some((
                                            format!("Saved {cur_fname}"),
                                            now,
                                            false,
                                        ));
                                        let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                                            include_system: state.include_system,
                                            include_symlinks: state.include_symlinks,
                                        });
                                    }
                                    Err(e) => {
                                        state.status_toast =
                                            Some((format!("Save failed: {e}"), now, true));
                                    }
                                }
                            }
                        }
                    });
                });

                // Ensure the active file is represented in the Multi-File Open Tab Strip
                ui.sync_active_to_ide_tabs();
                if !ui.ide_tabs.is_empty() {
                    let active_norm = ui
                        .editing_file_path
                        .as_ref()
                        .map(|p| normalize_path_cmp(p))
                        .unwrap_or_default();
                    let mut switch_to: Option<usize> = None;
                    let mut close_idx: Option<usize> = None;
                    egui::ScrollArea::horizontal()
                        .id_salt("ide_open_tabs_strip")
                        .show(w, |tabs_row| {
                            tabs_row.horizontal(|tr| {
                                tr.spacing_mut().item_spacing.x = 4.0;
                                for (idx, tab) in ui.ide_tabs.iter().enumerate() {
                                    let is_act = normalize_path_cmp(&tab.path) == active_norm;
                                    let fname = tab
                                        .path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| "file".to_string());
                                    let dirty_mark = if tab.dirty { " *" } else { "" };
                                    let border_col = if is_act {
                                        tab.last_agent_badge
                                            .as_ref()
                                            .map(|b| rgb32(b.1))
                                            .unwrap_or_else(|| c32(125, 211, 252, 235))
                                    } else {
                                        c32(51, 65, 85, 190)
                                    };
                                    egui::Frame::NONE
                                        .fill(if is_act {
                                            c32(15, 28, 48, 245)
                                        } else {
                                            c32(10, 16, 28, 210)
                                        })
                                        .stroke(egui::Stroke::new(1.0_f32, border_col))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(tr, |chip| {
                                            chip.horizontal(|ch| {
                                                ch.spacing_mut().item_spacing.x = 4.0;
                                                if let Some((_, rgb, _, _)) = tab.last_agent_badge {
                                                    ch.label(
                                                        egui::RichText::new("●")
                                                            .size(8.5)
                                                            .color(rgb32(rgb)),
                                                    );
                                                }
                                                let lbl = format!(
                                                    "{}{dirty_mark}",
                                                    truncate_str(&fname, 20)
                                                );
                                                if ch
                                                    .selectable_label(
                                                        is_act,
                                                        egui::RichText::new(lbl)
                                                            .monospace()
                                                            .size(10.0),
                                                    )
                                                    .clicked()
                                                {
                                                    switch_to = Some(idx);
                                                }
                                                if ch
                                                    .small_button(
                                                        egui::RichText::new("×")
                                                            .size(9.5)
                                                            .color(c32(148, 163, 184, 210)),
                                                    )
                                                    .clicked()
                                                {
                                                    close_idx = Some(idx);
                                                }
                                            });
                                        });
                                }
                            });
                        });
                    if let Some(i) = switch_to {
                        ui.switch_ide_tab(i);
                    }
                    if let Some(i) = close_idx {
                        ui.close_ide_tab(i);
                    }
                }

                if let Some(ref ep) = ui.editing_file_path {
                    w.horizontal(|path_row| {
                        path_row.label(
                            egui::RichText::new(format!(
                                "{}  ·  {} lines",
                                ep.display(),
                                ui.editing_file_content.lines().count()
                            ))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                        );
                        if let Some(ln) = ui.editing_focus_line {
                            if path_row
                                .small_button(
                                    egui::RichText::new(format!("↓ Jump to edited L{ln}"))
                                        .monospace()
                                        .size(9.5)
                                        .color(c32(127, 227, 181, 255)),
                                )
                                .clicked()
                            {
                                ui.editor_view_mode = 0;
                                ui.editing_scroll_to_line = Some(ln);
                            }
                        }
                        if !ui.editing_diff_source.is_empty()
                            && (ui.editing_diff_stats.0 > 0 || ui.editing_diff_stats.1 > 0)
                        {
                            path_row.label(
                                egui::RichText::new(format!(
                                    "Diff: {} (+{} / -{})",
                                    ui.editing_diff_source,
                                    ui.editing_diff_stats.0,
                                    ui.editing_diff_stats.1
                                ))
                                .monospace()
                                .size(9.3)
                                .color(c32(251, 191, 36, 235)),
                            );
                        }
                    });
                }

                if let Some((ref who, rgb)) = ui.editing_external_changed.clone() {
                    w.add_space(3.0);
                    egui::Frame::NONE
                        .fill(c32(55, 36, 12, 220))
                        .stroke(egui::Stroke::new(1.0_f32, rgb32(rgb)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .show(w, |warn| {
                            warn.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(format!(
                                        "[!] File updated on disk by {who} while you have unsaved edits."
                                    ))
                                    .size(10.5)
                                    .color(c32(254, 243, 199, 255)),
                                );
                                if let Some(ref ep) = ui.editing_file_path.clone() {
                                    if h.small_button("↻ Reload & View Diff").clicked() {
                                        if let Ok(fresh) = fs::read_to_string(ep) {
                                            let (a, rem, dl) =
                                                compute_live_diff(&ui.editing_file_content, &fresh);
                                            let first_ln = dl.iter().find_map(|d| match d {
                                                LiveDiffLine::Added(ln, _)
                                                | LiveDiffLine::Removed(ln, _) => Some(*ln),
                                                LiveDiffLine::Context(_, _) => None,
                                            });
                                            ui.editing_prev_content = std::mem::replace(
                                                &mut ui.editing_file_content,
                                                fresh,
                                            );
                                            ui.editing_diff_stats = (a, rem);
                                            ui.editing_live_diff = dl;
                                            ui.editing_focus_line = first_ln;
                                            ui.editing_scroll_to_line = first_ln;
                                            ui.editing_file_dirty = false;
                                            ui.editing_external_changed = None;
                                            ui.editor_view_mode = 1;
                                        }
                                    }
                                }
                                if h.small_button("Keep Mine").clicked() {
                                    ui.editing_external_changed = None;
                                }
                            });
                        });
                }

                w.separator();
                let avail_w = w.available_width().floor();
                let body_h = (w.available_height() - 16.0).max(200.0).floor();
                let sidebar_w = 220.0_f32.min((avail_w * 0.25).floor()).max(140.0);
                // Leave generous horizontal slack (36px) so inner columns NEVER trigger Window auto-growth!
                let main_w = (avail_w - sidebar_w - 36.0).max(240.0).floor();

                w.horizontal_top(|cols| {
                    // Left IDE Sidebar: Strictly Agent-Touched Files + Current Folder Files
                    cols.vertical(|sb| {
                        sb.set_width(sidebar_w);
                        sb.set_max_width(sidebar_w);
                        egui::ScrollArea::vertical()
                            .id_salt("ide_sidebar_scroll")
                            .max_height(body_h)
                            .auto_shrink([false, false])
                            .show(sb, |sc| {
                                sc.label(
                                    egui::RichText::new(format!(
                                        "AGENT-TOUCHED ({})",
                                        ui.agent_touched_files.len()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.6)
                                    .color(c32(192, 132, 252, 255)),
                                );
                                sc.add_space(3.0);
                                let mut pick_path: Option<(PathBuf, Option<(String, [u8; 3], String)>)> =
                                    None;
                                if ui.agent_touched_files.is_empty() {
                                    sc.label(
                                        egui::RichText::new(
                                            "No agent file edits yet — files touched by connected agents appear here automatically.",
                                        )
                                        .size(9.5)
                                        .color(c32(100, 116, 139, 255)),
                                    );
                                } else {
                                    for item in &ui.agent_touched_files {
                                        let is_sel = ui
                                            .editing_file_path
                                            .as_ref()
                                            .map_or(false, |p| {
                                                normalize_path_cmp(p)
                                                    == normalize_path_cmp(&item.path)
                                            });
                                        let lbl = egui::RichText::new(format!(
                                            "● [{}] {} · {}",
                                            item.callsign,
                                            truncate_str(&item.file_name, 16),
                                            item.action_label
                                        ))
                                        .monospace()
                                        .size(9.6)
                                        .color(if is_sel {
                                            c32(255, 255, 255, 255)
                                        } else {
                                            rgb32(item.rgb)
                                        });
                                        if sc
                                            .selectable_label(is_sel, lbl)
                                            .on_hover_text(format!(
                                                "{} ({})",
                                                item.path.display(),
                                                item.time_str
                                            ))
                                            .clicked()
                                        {
                                            pick_path = Some((
                                                item.path.clone(),
                                                Some((
                                                    format!("[{}] {}", item.callsign, item.action_label),
                                                    item.rgb,
                                                    item.time_str.clone(),
                                                )),
                                            ));
                                        }
                                    }
                                }

                                sc.add_space(8.0);
                                sc.separator();
                                sc.label(
                                    egui::RichText::new(format!(
                                        "■ FOLDER FILES ({})",
                                        ui.direct_files.len()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.6)
                                    .color(c32(56, 189, 248, 255)),
                                );
                                sc.add_space(3.0);
                                let active_dir_for_ide = state
                                    .tree
                                    .as_ref()
                                    .and_then(|t| t.nodes.get(state.active_id))
                                    .map(|n| n.full_path.clone())
                                    .unwrap_or_default();
                                for f in ui.direct_files.iter().take(40) {
                                    let fpath = active_dir_for_ide.join(&f.name);
                                    let is_sel = ui
                                        .editing_file_path
                                        .as_ref()
                                        .map_or(false, |p| {
                                            normalize_path_cmp(p) == normalize_path_cmp(&fpath)
                                        });
                                    let lbl = egui::RichText::new(truncate_str(&f.name, 26))
                                        .monospace()
                                        .size(9.8)
                                        .color(if is_sel {
                                            c32(248, 250, 252, 255)
                                        } else {
                                            c32(203, 213, 225, 255)
                                        });
                                    if sc.selectable_label(is_sel, lbl).clicked() {
                                        pick_path = Some((fpath, None));
                                    }
                                }

                                if let Some((pp, badge_opt)) = pick_path {
                                    ui.sync_active_to_ide_tabs();
                                    let pnorm = normalize_path_cmp(&pp);
                                    if let Some(existing_idx) = ui
                                        .ide_tabs
                                        .iter()
                                        .position(|t| normalize_path_cmp(&t.path) == pnorm)
                                    {
                                        ui.switch_ide_tab(existing_idx);
                                        if let Some((b, rgb, ts)) = badge_opt {
                                            ui.editing_last_agent_badge = Some((b, rgb, ts, now));
                                        }
                                    } else {
                                        match fs::read_to_string(&pp) {
                                            Ok(txt) => {
                                                let opened_p = pp.clone();
                                                ui.editing_file_path = Some(pp);
                                                ui.editing_prev_content = txt.clone();
                                                ui.editing_file_content = txt.clone();
                                                ui.editing_file_dirty = false;
                                                ui.editing_live_diff.clear();
                                                ui.editing_diff_stats = (0, 0);
                                                ui.editing_diff_source.clear();
                                                ui.editing_focus_line = None;
                                                ui.editing_scroll_to_line = None;
                                                ui.editing_external_changed = None;
                                                if let Some((b, rgb, ts)) = badge_opt {
                                                    ui.editing_last_agent_badge =
                                                        Some((b, rgb, ts, now));
                                                }
                                                ui.populate_best_diff_for_active(&opened_p, &txt, false);
                                                ui.sync_active_to_ide_tabs();
                                            }
                                            Err(e) => {
                                                state.status_toast = Some((
                                                    format!("Cannot open as text: {e}"),
                                                    now,
                                                    true,
                                                ));
                                            }
                                        }
                                    }
                                }
                            });
                    });

                    cols.separator();

                    // Right Main IDE Editor / Live Diff Surface
                    cols.vertical(|main| {
                        main.set_width(main_w);
                        main.set_max_width(main_w);
                        if ui.editing_file_path.is_none() {
                            main.add_space(24.0);
                            main.label(
                                egui::RichText::new(
                                    "Pick a file from the sidebar, or wait for an AI agent to edit a file while Follow Agent Edits is ON.",
                                )
                                .size(11.5)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else if ui.editor_view_mode == 1 {
                            egui::ScrollArea::both()
                                .id_salt("ide_main_diff_scroll")
                                .max_width(main_w)
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(main, |sc| {
                                    render_live_diff_lines(sc, &ui.editing_live_diff);
                                });
                        } else if ui.editor_view_mode == 2 {
                            egui::ScrollArea::both()
                                .id_salt("ide_main_split_diff_scroll")
                                .max_width(main_w)
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(main, |sc| {
                                    render_side_by_side_diff(sc, &ui.editing_live_diff, main_w - 8.0);
                                });
                        } else if ui.editor_view_mode == 3 {
                            if let Some(cur_path) = ui.editing_file_path.clone() {
                                match super::previews::rich_preview_kind_for_path(&cur_path) {
                                    Some(super::previews::RichPreviewKind::Image) => {
                                        super::previews::render_image_preview(
                                            main, ctx, ui, &cur_path,
                                        );
                                    }
                                    Some(super::previews::RichPreviewKind::CsvTable) => {
                                        let content = ui.editing_file_content.clone();
                                        super::previews::render_csv_table_preview(
                                            main, ui, &cur_path, &content,
                                        );
                                    }
                                    Some(super::previews::RichPreviewKind::JsonTree) => {
                                        let content = ui.editing_file_content.clone();
                                        super::previews::render_json_tree_preview(
                                            main, ui, &content,
                                        );
                                    }
                                    None => {
                                        ui.editor_view_mode = 0;
                                    }
                                }
                            }
                        } else {
                            let line_count = ui.editing_file_content.lines().count().max(1);
                            let diff_markers = changed_line_markers(&ui.editing_live_diff);
                            let mut gutter_job = egui::text::LayoutJob::default();
                            let gfid = egui::FontId::monospace(12.0);
                            for n in 1..=line_count {
                                let nl = if n < line_count { "\n" } else { "" };
                                if let Some(&mark) = diff_markers.get(&n) {
                                    let mcol = if mark == '+' {
                                        c32(52, 211, 153, 255)
                                    } else {
                                        c32(251, 191, 36, 255)
                                    };
                                    gutter_job.append(
                                        &format!("{n:>4} "),
                                        0.0,
                                        egui::TextFormat::simple(gfid.clone(), c32(148, 163, 184, 230)),
                                    );
                                    gutter_job.append(
                                        &format!("{mark}{nl}"),
                                        0.0,
                                        egui::TextFormat::simple(gfid.clone(), mcol),
                                    );
                                } else {
                                    gutter_job.append(
                                        &format!("{n:>4}  {nl}"),
                                        0.0,
                                        egui::TextFormat::simple(gfid.clone(), c32(100, 116, 139, 180)),
                                    );
                                }
                            }
                            let ide_lang = CodeLang::from_path(ui.editing_file_path.as_deref());
                            let hl_term = crate::search::parse_query(&ui.search_query)
                                .terms
                                .into_iter()
                                .next()
                                .unwrap_or_default();
                            let code_diff_hl = ui.editor_highlight_changes && !diff_markers.is_empty();
                            let mut ide_layouter =
                                |ui_ref: &egui::Ui, string: &str, wrap_width: f32| {
                                    let job = highlight_code_job_with_search_and_diff(
                                        string,
                                        ide_lang,
                                        12.0,
                                        wrap_width,
                                        &hl_term,
                                        if code_diff_hl { Some(&diff_markers) } else { None },
                                    );
                                    ui_ref.fonts(|f| f.layout_job(job))
                                };
                            let mut ide_scroll = egui::ScrollArea::both()
                                .id_salt("ide_main_code_scroll")
                                .max_width((main_w - 8.0).max(220.0))
                                .max_height(body_h)
                                .auto_shrink([false, false]);
                            if let Some(target_ln) = ui.editing_scroll_to_line.take() {
                                ide_scroll = ide_scroll.vertical_scroll_offset(
                                    (target_ln.saturating_sub(6) as f32) * 15.5,
                                );
                            }
                            ide_scroll.show(main, |sc| {
                                sc.horizontal_top(|ed_row| {
                                    ed_row.add(egui::Label::new(gutter_job).selectable(false));
                                    ed_row.separator();
                                    let resp = ed_row.add(
                                        egui::TextEdit::multiline(&mut ui.editing_file_content)
                                            .code_editor()
                                            .layouter(&mut ide_layouter)
                                            .desired_width((main_w - 98.0).max(160.0))
                                            .desired_rows(24),
                                    );
                                    if resp.changed() {
                                        ui.editing_file_dirty = true;
                                    }
                                });
                            });
                        }
                    });
                });
            });
        ui.show_ide_editor = open && !dock_back;
    }

    // ⚙ Opt-In Tree Snapshot Cache Manager (OFF by default · Tidy & User-Controlled)
    if ui.show_cache_manager {
        let mut open = ui.show_cache_manager;
        let cfg_dir = platform.0.config_dir();
        let default_cache_path = AppSettings::default_cache_dir(&cfg_dir);
        let active_cache_dir = ui.effective_cache_dir(&cfg_dir);
        let total_cache_bytes: u64 = ui.cache_entries.iter().map(|e| e.file_size_bytes).sum();
        let snapshot_count = ui.cache_entries.len();

        egui::Window::new("⚙ Cache Manager")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(600.0)
            .default_height(490.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                // Status header bar
                egui::Frame::NONE
                    .fill(c32(10, 16, 27, 232))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if ui.cache_enabled {
                            c32(127, 227, 181, 145)
                        } else {
                            c32(71, 85, 105, 130)
                        },
                    ))
                    .inner_margin(egui::Margin::same(10))
                    .show(w, |hdr| {
                        hdr.horizontal(|h| {
                            h.label(
                                egui::RichText::new(if ui.cache_enabled {
                                    "● CACHE: ON"
                                } else {
                                    "○ CACHE: OFF (DEFAULT)"
                                })
                                .monospace()
                                .strong()
                                .size(11.5)
                                .color(if ui.cache_enabled {
                                    c32(127, 227, 181, 255)
                                } else {
                                    c32(148, 163, 184, 255)
                                }),
                            );
                            h.label(
                                egui::RichText::new(format!(
                                    "· {} snapshot(s) · {} on disk",
                                    snapshot_count,
                                    format_bytes(total_cache_bytes)
                                ))
                                .monospace()
                                .size(10.5)
                                .color(c32(125, 211, 252, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("↻ Refresh").clicked() {
                                    ui.refresh_cache_entries(&cfg_dir);
                                }
                            });
                        });
                        hdr.add_space(4.0);
                        hdr.label(
                            egui::RichText::new(
                                "Cache is OFF by default so VEXPL leaves zero cache files on disk unless you opt in. When enabled, VEXPL saves compact .vexplcache snapshots for instant relaunch and refreshes live changes in the background.",
                            )
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });

                w.add_space(8.0);

                // First-enable / Change Location Confirmation Prompt
                if ui.cache_confirm_location {
                    egui::Frame::NONE
                        .fill(c32(12, 22, 36, 240))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 175)))
                        .inner_margin(egui::Margin::same(10))
                        .show(w, |box_ui| {
                            box_ui.label(
                                egui::RichText::new("CHOOSE & CONFIRM CACHE LOCATION")
                                    .monospace()
                                    .strong()
                                    .size(10.5)
                                    .color(c32(125, 211, 252, 255)),
                            );
                            box_ui.label(
                                egui::RichText::new(
                                    "Is this cache folder okay, or would you like to pick a different location? VEXPL only creates and deletes *.vexplcache files inside it.",
                                )
                                .size(10.8)
                                .color(c32(226, 232, 240, 255)),
                            );
                            box_ui.add_space(6.0);
                            box_ui.horizontal(|h| {
                                h.add(
                                    egui::TextEdit::singleline(&mut ui.cache_dir_input)
                                        .desired_width(370.0)
                                        .hint_text(default_cache_path.to_string_lossy().as_ref()),
                                );
                                if h.button("Browse…")
                                    .on_hover_text("Pick a custom cache folder using the native OS dialog")
                                    .clicked()
                                {
                                    let seed = PathBuf::from(ui.cache_dir_input.trim());
                                    let seed = if seed.exists() && seed.is_dir() {
                                        seed
                                    } else {
                                        cfg_dir.clone()
                                    };
                                    ui.browse_for_cache_dir = true;
                                    ui.browse_in_progress = true;
                                    platform.0.spawn_folder_picker(seed, ui.browse_tx.clone());
                                }
                                if h.small_button("Default")
                                    .on_hover_text(format!(
                                        "Reset to default: {}",
                                        default_cache_path.display()
                                    ))
                                    .clicked()
                                {
                                    ui.cache_dir_input =
                                        default_cache_path.to_string_lossy().to_string();
                                }
                            });
                            box_ui.add_space(8.0);
                            box_ui.horizontal(|h| {
                                let ok_btn = egui::Button::new(
                                    egui::RichText::new("✓ Use This Location & Enable Cache")
                                        .strong()
                                        .color(c32(248, 250, 252, 255)),
                                )
                                .fill(c32(127, 227, 181, 65))
                                .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 210)));
                                if h.add(ok_btn).clicked() {
                                    let trimmed = ui.cache_dir_input.trim();
                                    let chosen = if trimmed.is_empty() {
                                        default_cache_path.clone()
                                    } else {
                                        PathBuf::from(trimmed)
                                    };
                                    match fs::create_dir_all(&chosen) {
                                        Ok(_) => {
                                            ui.cache_enabled = true;
                                            ui.cache_dir = if chosen == default_cache_path {
                                                None
                                            } else {
                                                Some(chosen.clone())
                                            };
                                            ui.cache_confirm_location = false;
                                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                                            // Immediately snapshot the currently open tree if available
                                            if let Some(ref tree) = state.tree {
                                                let _ = save_tree_snapshot(&chosen, tree);
                                            }
                                            ui.refresh_cache_entries(&cfg_dir);
                                            state.status_toast = Some((
                                                format!("Cache enabled -> {}", chosen.display()),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((
                                                format!(
                                                    "Could not use folder {}: {e}",
                                                    chosen.display()
                                                ),
                                                now,
                                                true,
                                            ));
                                        }
                                    }
                                }
                                if h.button("Cancel").clicked() {
                                    ui.cache_confirm_location = false;
                                }
                            });
                        });
                } else {
                    // Normal ON/OFF Controls Strip
                    w.horizontal_wrapped(|h| {
                        if !ui.cache_enabled {
                            let enable_btn = egui::Button::new(
                                egui::RichText::new("▸ Enable Tree Snapshot Cache…")
                                    .strong()
                                    .color(c32(248, 250, 252, 255)),
                            )
                            .fill(c32(127, 227, 181, 58))
                            .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 195)));
                            if h.add(enable_btn).clicked() {
                                ui.cache_dir_input =
                                    active_cache_dir.to_string_lossy().to_string();
                                ui.cache_confirm_location = true;
                            }
                        } else {
                            if h.button("Turn Cache Off").clicked() {
                                ui.cache_enabled = false;
                                ui.persist_settings(&cfg_dir, Some(current_root_path));
                                state.status_toast = Some((
                                    "Tree snapshot cache turned OFF (existing snapshots can be cleared below)"
                                        .to_string(),
                                    now,
                                    false,
                                ));
                            }
                            if h.button("Change Location…").clicked() {
                                ui.cache_dir_input =
                                    active_cache_dir.to_string_lossy().to_string();
                                ui.cache_confirm_location = true;
                            }
                            if let Some(ref tree) = state.tree {
                                if h.button("▸ Save Current Root Now").clicked() {
                                    match save_tree_snapshot(&active_cache_dir, tree) {
                                        Ok(_) => {
                                            ui.refresh_cache_entries(&cfg_dir);
                                            state.status_toast = Some((
                                                format!(
                                                    "Saved snapshot for {}",
                                                    tree.root_path.display()
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                }
                            }
                        }
                        if active_cache_dir.exists()
                            && h.button("Open Cache Folder").clicked()
                        {
                            platform.0.open_in_file_manager(&active_cache_dir);
                        }
                    });

                    w.add_space(4.0);
                    w.label(
                        egui::RichText::new(format!(
                            "Location: {}",
                            active_cache_dir.display()
                        ))
                        .monospace()
                        .size(10.0)
                        .color(c32(148, 163, 184, 255)),
                    );

                    if ui.cache_enabled {
                        w.add_space(6.0);
                        w.horizontal_wrapped(|pol| {
                            pol.label(
                                egui::RichText::new("ON EXIT:")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(125, 211, 252, 255)),
                            );
                            for policy in [
                                CacheExitPolicy::Ask,
                                CacheExitPolicy::UpdateAndKeep,
                                CacheExitPolicy::LeaveAsIs,
                                CacheExitPolicy::ClearOnExit,
                            ] {
                                let sel = ui.cache_exit_policy == policy;
                                let btn = egui::Button::new(
                                    egui::RichText::new(policy.label())
                                        .size(10.2)
                                        .color(if sel {
                                            c32(248, 250, 252, 255)
                                        } else {
                                            c32(148, 163, 184, 255)
                                        }),
                                )
                                .fill(if sel {
                                    c32(125, 211, 252, 55)
                                } else {
                                    c32(15, 23, 42, 185)
                                })
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if sel {
                                        c32(125, 211, 252, 190)
                                    } else {
                                        c32(51, 65, 85, 130)
                                    },
                                ));
                                if pol.add(btn).clicked() {
                                    ui.cache_exit_policy = policy;
                                    ui.persist_settings(&cfg_dir, Some(current_root_path));
                                }
                            }
                        });
                    }
                }

                w.add_space(8.0);
                w.separator();
                w.add_space(6.0);

                // Stored Snapshots Header + Clear All Controls
                w.horizontal(|h| {
                    h.label(
                        egui::RichText::new("STORED SNAPSHOTS (.vexplcache)")
                            .monospace()
                            .strong()
                            .size(10.5)
                            .color(c32(125, 211, 252, 255)),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if snapshot_count > 0 {
                            if ui.cache_confirm_clear_all {
                                if r.small_button("Cancel").clicked() {
                                    ui.cache_confirm_clear_all = false;
                                }
                                let confirm_btn = egui::Button::new(
                                    egui::RichText::new(format!(
                                        "Confirm Clear All ({snapshot_count})"
                                    ))
                                    .strong()
                                    .color(c32(254, 226, 226, 255)),
                                )
                                .fill(c32(185, 28, 28, 185));
                                if r.add(confirm_btn).clicked() {
                                    match clear_all_cache(&active_cache_dir) {
                                        Ok((cnt, freed)) => {
                                            ui.cache_confirm_clear_all = false;
                                            ui.refresh_cache_entries(&cfg_dir);
                                            state.status_toast = Some((
                                                format!(
                                                    "Cleared {cnt} cache snapshot(s) · freed {}",
                                                    format_bytes(freed)
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            ui.cache_confirm_clear_all = false;
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                }
                            } else if r.small_button("× Clear All Cache").clicked() {
                                ui.cache_confirm_clear_all = true;
                            }
                        }
                    });
                });
                w.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt("cache_entries_scroll")
                    .max_height(210.0)
                    .show(w, |sc| {
                        if ui.cache_entries.is_empty() {
                            sc.label(
                                egui::RichText::new(
                                    "Clean — zero cache snapshots stored on disk.",
                                )
                                .monospace()
                                .size(10.5)
                                .color(c32(127, 227, 181, 255)),
                            );
                        } else {
                            let entries = ui.cache_entries.clone();
                            for item in entries {
                                egui::Frame::NONE
                                    .fill(c32(15, 23, 42, 185))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::symmetric(9, 6))
                                    .show(sc, |row| {
                                        row.horizontal(|h| {
                                            h.vertical(|v| {
                                                v.label(
                                                    egui::RichText::new(
                                                        item.root_path.to_string_lossy().as_ref(),
                                                    )
                                                    .monospace()
                                                    .strong()
                                                    .size(11.0)
                                                    .color(c32(248, 250, 252, 255)),
                                                );
                                                v.label(
                                                    egui::RichText::new(format!(
                                                        "{} folders · {} files · {} on disk · saved {}",
                                                        format_number(item.folder_count),
                                                        format_number(item.file_count),
                                                        format_bytes(item.file_size_bytes),
                                                        format_datetime(item.saved_at_ms)
                                                    ))
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                            });
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("× Delete")
                                                        .on_hover_text("Delete this cached snapshot file")
                                                        .clicked()
                                                    {
                                                        match delete_cache_entry(&item.file_path) {
                                                            Ok(freed) => {
                                                                ui.refresh_cache_entries(&cfg_dir);
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Deleted snapshot ({} freed)",
                                                                        format_bytes(freed)
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                state.status_toast =
                                                                    Some((e, now, true));
                                                            }
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    });
                                sc.add_space(3.0);
                            }
                        }
                    });
            });
        if !open {
            ui.show_cache_manager = false;
            ui.cache_confirm_location = false;
            ui.cache_confirm_clear_all = false;
        }
    }

    // ⚙ Cache On Exit Confirmation Modal (shown on close when Cache is ON and policy == Ask)
    if ui.show_exit_cache_prompt {
        let mut open = ui.show_exit_cache_prompt;
        let cfg_dir = platform.0.config_dir();
        let active_cache_dir = ui.effective_cache_dir(&cfg_dir);
        let total_cache_bytes: u64 = ui.cache_entries.iter().map(|e| e.file_size_bytes).sum();
        let snapshot_count = ui.cache_entries.len();

        egui::Window::new("⚙ Cache On Exit")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(470.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                w.label(
                    egui::RichText::new("Tree Snapshot Cache is currently ON.")
                        .strong()
                        .size(12.5)
                        .color(c32(127, 227, 181, 255)),
                );
                w.add_space(4.0);
                w.label(
                    egui::RichText::new(
                        "What should VEXPL do with your cached snapshots as you close?",
                    )
                    .size(11.5)
                    .color(c32(226, 232, 240, 255)),
                );
                w.add_space(5.0);
                w.label(
                    egui::RichText::new(format!(
                        "Folder: {}\nCurrent cache: {} snapshot(s) · {} on disk",
                        active_cache_dir.display(),
                        snapshot_count,
                        format_bytes(total_cache_bytes)
                    ))
                    .monospace()
                    .size(10.0)
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(8.0);
                w.checkbox(
                    &mut ui.exit_prompt_remember,
                    "Remember my choice on future exits (changeable anytime in Cache Manager)",
                );
                w.add_space(10.0);
                w.horizontal_wrapped(|h| {
                    let upd_btn = egui::Button::new(
                        egui::RichText::new("▸ Update & Keep")
                            .strong()
                            .color(c32(248, 250, 252, 255)),
                    )
                    .fill(c32(127, 227, 181, 65))
                    .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 210)));
                    if h.add(upd_btn)
                        .on_hover_text("Save latest scanned tree to cache for instant next launch, then exit")
                        .clicked()
                    {
                        if let Some(ref tree) = state.tree {
                            let _ = save_tree_snapshot(&active_cache_dir, tree);
                        }
                        if ui.exit_prompt_remember {
                            ui.cache_exit_policy = CacheExitPolicy::UpdateAndKeep;
                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                        }
                        ui.show_exit_cache_prompt = false;
                        ui.confirmed_exit_now = true;
                    }

                    if h.button("Leave As-Is")
                        .on_hover_text("Exit immediately without rewriting existing cache snapshots")
                        .clicked()
                    {
                        if ui.exit_prompt_remember {
                            ui.cache_exit_policy = CacheExitPolicy::LeaveAsIs;
                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                        }
                        ui.show_exit_cache_prompt = false;
                        ui.confirmed_exit_now = true;
                    }

                    let clr_btn = egui::Button::new(
                        egui::RichText::new("× Clear Cache & Exit")
                            .strong()
                            .color(c32(254, 226, 226, 255)),
                    )
                    .fill(c32(185, 28, 28, 175))
                    .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 180)));
                    if h.add(clr_btn)
                        .on_hover_text("Delete all *.vexplcache files cleanly, then exit")
                        .clicked()
                    {
                        let _ = clear_all_cache(&active_cache_dir);
                        if ui.exit_prompt_remember {
                            ui.cache_exit_policy = CacheExitPolicy::ClearOnExit;
                            ui.persist_settings(&cfg_dir, Some(current_root_path));
                        }
                        ui.show_exit_cache_prompt = false;
                        ui.confirmed_exit_now = true;
                    }

                    if h.button("Cancel").clicked() {
                        ui.show_exit_cache_prompt = false;
                    }
                });
            });
        if !open {
            ui.show_exit_cache_prompt = false;
        }
    }

    // Workspace Watchdog Manager & Live Machine Monitors Modal
    if ui.show_watchdog_manager {
        if (ui.machine_watchdogs.is_none()
            || (ui.watchdog_auto_refresh && (now - ui.watchdog_last_auto_scan) >= 5.0))
            && !ui.watchdog_scan_in_progress
        {
            ui.watchdog_last_auto_scan = now;
            ui.trigger_watchdog_scan(cfg_dir.clone(), current_root_path.to_path_buf());
        }
        let mut open = ui.show_watchdog_manager;
        let cfg_dir = platform.0.config_dir();
        let focused_folder = state
            .tree
            .as_ref()
            .and_then(|t| t.nodes.get(state.active_id))
            .map(|n| n.full_path.clone())
            .unwrap_or_else(|| current_root_path.to_path_buf());

        egui::Window::new("Watchdog Manager — Machine Monitors, Rules & Alerts")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(700.0)
            .default_height(590.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                let mut changed = false;
                let unack = state.watchdog.unacknowledged_count();

                // Master status bar
                egui::Frame::NONE
                    .fill(c32(10, 16, 27, 232))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if state.watchdog.config.enabled {
                            c32(127, 227, 181, 140)
                        } else {
                            c32(71, 85, 105, 130)
                        },
                    ))
                    .inner_margin(egui::Margin::same(10))
                    .show(w, |hdr| {
                        hdr.horizontal_wrapped(|h| {
                            let wd_on = state.watchdog.config.enabled;
                            if h.checkbox(
                                &mut state.watchdog.config.enabled,
                                egui::RichText::new(if wd_on {
                                    "WORKSPACE WATCHDOG ACTIVE"
                                } else {
                                    "WORKSPACE WATCHDOG PAUSED"
                                })
                                .monospace()
                                .strong()
                                .size(11.0)
                                .color(if wd_on {
                                    c32(127, 227, 181, 255)
                                } else {
                                    c32(148, 163, 184, 255)
                                }),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            h.label(
                                egui::RichText::new(format!(
                                    "· Root: {} · {} inspected · {} unread alert(s)",
                                    truncate_str(&current_root_path.to_string_lossy(), 28),
                                    state.watchdog.events_inspected,
                                    unack
                                ))
                                .monospace()
                                .size(9.6)
                                .color(c32(125, 211, 252, 255)),
                            );
                        });
                    });

                w.add_space(5.0);

                // Top Tab Switcher: Machine Watchdogs (Live) vs Workspace Rules & Alerts
                w.horizontal(|tabs| {
                    let machine_cnt = ui
                        .machine_watchdogs
                        .as_ref()
                        .map(|s| s.entries.len())
                        .unwrap_or(0);
                    if tabs
                        .selectable_label(
                            ui.watchdog_tab == 0,
                            egui::RichText::new(format!("Machine Watchdogs ({})", machine_cnt + 3))
                                .strong()
                                .size(10.5),
                        )
                        .clicked()
                    {
                        ui.watchdog_tab = 0;
                    }
                    let rules_lbl = if unack > 0 {
                        format!("Workspace Rules & Alerts ({unack} unread)")
                    } else {
                        "Workspace Rules & Alerts".to_string()
                    };
                    if tabs
                        .selectable_label(
                            ui.watchdog_tab == 1,
                            egui::RichText::new(rules_lbl).strong().size(10.5),
                        )
                        .clicked()
                    {
                        ui.watchdog_tab = 1;
                    }
                    tabs.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        let scan_lbl = if ui.watchdog_scan_in_progress {
                            "Scanning…"
                        } else {
                            "Rescan Machine"
                        };
                        if r.add_enabled(
                            !ui.watchdog_scan_in_progress,
                            egui::Button::new(egui::RichText::new(scan_lbl).size(10.0)),
                        )
                        .on_hover_text(
                            "Scan this machine for running file watchers, VEXPL bridges, installed hooks, mounts, ports, and background monitors",
                        )
                        .clicked()
                        {
                            ui.watchdog_last_auto_scan = now;
                            ui.trigger_watchdog_scan(
                                cfg_dir.clone(),
                                current_root_path.to_path_buf(),
                            );
                        }
                        r.checkbox(
                            &mut ui.watchdog_auto_refresh,
                            egui::RichText::new("Auto (5s)")
                                .monospace()
                                .size(9.4)
                                .color(c32(148, 163, 184, 255)),
                        )
                        .on_hover_text("Automatically refresh the Machine Watchdogs list every 5 seconds while open");
                    });
                });
                w.separator();

                egui::ScrollArea::vertical()
                    .id_salt("watchdog_mgr_scroll")
                    .max_height(460.0)
                    .show(w, |sc| {
                        if ui.watchdog_tab == 0 {
                            // ---- TAB 0: LIVE MACHINE WATCHDOGS & MONITORS ----
                            sc.label(
                                egui::RichText::new("BUILT-IN VEXPL WATCHDOGS (LIVE)")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(127, 227, 181, 255)),
                            );
                            sc.add_space(3.0);

                            // Card A: OS Kernel Directory Watcher
                            let kernel_engine = if cfg!(windows) {
                                "ReadDirectoryChangesW (Windows Kernel)"
                            } else {
                                "inotify (Linux Kernel)"
                            };
                            let (dir_cnt, file_cnt, scan_ms) = state
                                .tree
                                .as_ref()
                                .map(|t| {
                                    (
                                        t.root().total_dir_count + 1,
                                        t.root().total_file_count,
                                        t.scan_duration_ms,
                                    )
                                })
                                .unwrap_or((0, 0, 0));
                            egui::Frame::NONE
                                .fill(c32(12, 20, 34, 215))
                                .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 85)))
                                .inner_margin(egui::Margin::same(8))
                                .show(sc, |c| {
                                    c.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new("[KERNEL]")
                                                .monospace()
                                                .strong()
                                                .size(9.4)
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        h.label(
                                            egui::RichText::new(kernel_engine)
                                                .strong()
                                                .size(10.5)
                                                .color(c32(241, 245, 249, 255)),
                                        );
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button(if ui.live_watch_paused {
                                                    "Resume"
                                                } else {
                                                    "Pause"
                                                })
                                                .clicked()
                                                {
                                                    ui.live_watch_paused = !ui.live_watch_paused;
                                                    let _ = fs_cmd.0.send(
                                                        WatcherCommand::SetWatchPaused(
                                                            ui.live_watch_paused,
                                                        ),
                                                    );
                                                }
                                                r.label(
                                                    egui::RichText::new(if ui.live_watch_paused {
                                                        "PAUSED"
                                                    } else {
                                                        "ACTIVE"
                                                    })
                                                    .monospace()
                                                    .size(9.2)
                                                    .color(if ui.live_watch_paused {
                                                        c32(251, 191, 36, 255)
                                                    } else {
                                                        c32(127, 227, 181, 255)
                                                    }),
                                                );
                                            },
                                        );
                                    });
                                    c.label(
                                        egui::RichText::new(format!(
                                            "Watching {} ({} folders, {} files, last scan {}ms) · {} disk syncs received",
                                            current_root_path.display(),
                                            format_number(dir_cnt),
                                            format_number(file_cnt),
                                            scan_ms,
                                            state.hot_update_count
                                        ))
                                        .size(9.6)
                                        .color(c32(186, 204, 226, 255)),
                                    );
                                });
                            sc.add_space(4.0);

                            // Card B: Workspace Security Watchdog Engine
                            let hotspots = state.watchdog.active_write_hotspots(now);
                            egui::Frame::NONE
                                .fill(c32(12, 20, 34, 215))
                                .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 85)))
                                .inner_margin(egui::Margin::same(8))
                                .show(sc, |c| {
                                    c.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new("[GUARD]")
                                                .monospace()
                                                .strong()
                                                .size(9.4)
                                                .color(c32(127, 227, 181, 255)),
                                        );
                                        h.label(
                                            egui::RichText::new("Workspace Security Watchdog")
                                                .strong()
                                                .size(10.5)
                                                .color(c32(241, 245, 249, 255)),
                                        );
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("Configure Rules").clicked() {
                                                    ui.watchdog_tab = 1;
                                                }
                                                r.label(
                                                    egui::RichText::new(
                                                        if state.watchdog.config.enabled {
                                                            "ACTIVE"
                                                        } else {
                                                            "PAUSED"
                                                        },
                                                    )
                                                    .monospace()
                                                    .size(9.2)
                                                    .color(if state.watchdog.config.enabled {
                                                        c32(127, 227, 181, 255)
                                                    } else {
                                                        c32(148, 163, 184, 255)
                                                    }),
                                                );
                                            },
                                        );
                                    });
                                    c.label(
                                        egui::RichText::new(format!(
                                            "Monitors every folder from root outward · {} events inspected · {} sensitive rules · {} protected folders · {} alerts",
                                            state.watchdog.events_inspected,
                                            state.watchdog.config.sensitive_patterns.len(),
                                            state.watchdog.config.protected_folders.len(),
                                            state.watchdog.alerts.len()
                                        ))
                                        .size(9.6)
                                        .color(c32(186, 204, 226, 255)),
                                    );
                                    if let Some(ref last_s) = state.watchdog.last_inspected_summary {
                                        c.label(
                                            egui::RichText::new(format!("Last checked: {last_s}"))
                                                .monospace()
                                                .size(9.2)
                                                .color(c32(148, 163, 184, 255)),
                                        );
                                    }
                                    if !hotspots.is_empty() {
                                        let hs_text: Vec<String> = hotspots
                                            .iter()
                                            .take(3)
                                            .map(|(f, cnt)| {
                                                let tail = Path::new(f)
                                                    .file_name()
                                                    .and_then(|n| n.to_str())
                                                    .unwrap_or(f);
                                                format!("{tail} ({cnt}w)")
                                            })
                                            .collect();
                                        c.label(
                                            egui::RichText::new(format!(
                                                "Active write window: {}",
                                                hs_text.join(" · ")
                                            ))
                                            .monospace()
                                            .size(9.2)
                                            .color(c32(251, 191, 36, 255)),
                                        );
                                    }
                                });
                            sc.add_space(4.0);

                            // Card C: AI Agent Bridge & LAN Monitor
                            let lan_status = match agent_bridge.0.lan_port() {
                                Some(lp) => format!("LAN ON (0.0.0.0:{lp} · Bearer Auth)"),
                                None => "LAN OFF (loopback only)".to_string(),
                            };
                            egui::Frame::NONE
                                .fill(c32(12, 20, 34, 215))
                                .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 85)))
                                .inner_margin(egui::Margin::same(8))
                                .show(sc, |c| {
                                    c.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new("[BRIDGE]")
                                                .monospace()
                                                .strong()
                                                .size(9.4)
                                                .color(c32(192, 132, 252, 255)),
                                        );
                                        h.label(
                                            egui::RichText::new(format!(
                                                "AI Agent Bridge ({} · 127.0.0.1:{})",
                                                agent_bridge.0.machine_name, agent_bridge.0.port
                                            ))
                                            .strong()
                                            .size(10.5)
                                            .color(c32(241, 245, 249, 255)),
                                        );
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                r.label(
                                                    egui::RichText::new("LISTENING")
                                                        .monospace()
                                                        .size(9.2)
                                                        .color(c32(127, 227, 181, 255)),
                                                );
                                            },
                                        );
                                    });
                                    c.label(
                                        egui::RichText::new(format!(
                                            "{} registered agent(s) · {} · Onboarding gate: http://127.0.0.1:{}/onboarding",
                                            ui.registered_agents.len(),
                                            lan_status,
                                            agent_bridge.0.port
                                        ))
                                        .size(9.6)
                                        .color(c32(186, 204, 226, 255)),
                                    );
                                });

                            sc.add_space(10.0);
                            sc.separator();
                            sc.add_space(4.0);

                            // Detected Watchdogs & Monitors Across This Machine
                            sc.horizontal_wrapped(|h| {
                                h.label(
                                    egui::RichText::new("DETECTED WATCHDOGS & MONITORS ON THIS MACHINE")
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(c32(125, 211, 252, 255)),
                                );
                                if let Some(ref snap) = ui.machine_watchdogs {
                                    h.label(
                                        egui::RichText::new(format!(
                                            "· Scanned {} · {}",
                                            snap.scanned_at, snap.os_note
                                        ))
                                        .monospace()
                                        .size(9.0)
                                        .color(c32(148, 163, 184, 255)),
                                    );
                                }
                            });
                            sc.add_space(4.0);

                            // Category Filter Chips
                            sc.horizontal_wrapped(|f| {
                                for (idx, lbl) in [
                                    (0u8, "All"),
                                    (1, "VEXPL"),
                                    (2, "Hooks"),
                                    (3, "Watchers & Mounts"),
                                    (4, "AI Agents"),
                                    (5, "Ports"),
                                    (6, "System"),
                                ] {
                                    if f.selectable_label(ui.watchdog_cat_filter == idx, lbl).clicked() {
                                        ui.watchdog_cat_filter = idx;
                                        ui.watchdog_expanded_idx = None;
                                    }
                                }
                            });
                            sc.add_space(5.0);

                            if ui.watchdog_scan_in_progress && ui.machine_watchdogs.is_none() {
                                sc.label(
                                    egui::RichText::new("Scanning machine for active watchdogs, bridges, hooks, mounts, ports, and file monitors…")
                                        .size(10.2)
                                        .color(c32(125, 211, 252, 255)),
                                );
                            } else if let Some(snap) = ui.machine_watchdogs.clone() {
                                let mut shown = 0usize;
                                let mut open_edit_cfg: Option<PathBuf> = None;
                                for (idx, item) in snap.entries.iter().enumerate() {
                                    let matches_cat = match ui.watchdog_cat_filter {
                                        1 => item.category == "VEXPL",
                                        2 => item.category == "HOOK",
                                        3 => item.category == "WATCHER" || item.category == "MOUNT",
                                        4 => item.category == "AI AGENT",
                                        5 => item.category == "PORT",
                                        6 => item.category == "SYSTEM",
                                        _ => true,
                                    };
                                    if !matches_cat {
                                        continue;
                                    }
                                    shown += 1;
                                    let expanded = ui.watchdog_expanded_idx == Some(idx);
                                    egui::Frame::NONE
                                        .fill(c32(14, 22, 36, 210))
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            c32(item.rgb[0], item.rgb[1], item.rgb[2], 70),
                                        ))
                                        .inner_margin(egui::Margin::same(7))
                                        .show(sc, |card| {
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new(format!("[{}]", item.category))
                                                        .monospace()
                                                        .strong()
                                                        .size(9.0)
                                                        .color(rgb32(item.rgb)),
                                                );
                                                let title = match item.pid {
                                                    Some(p) => format!("{} (PID {p})", item.name),
                                                    None => item.name.clone(),
                                                };
                                                h.label(
                                                    egui::RichText::new(title)
                                                        .strong()
                                                        .size(10.2)
                                                        .color(c32(241, 245, 249, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button(if expanded {
                                                            "Hide"
                                                        } else {
                                                            "Details"
                                                        })
                                                        .clicked()
                                                        {
                                                            ui.watchdog_expanded_idx = if expanded {
                                                                None
                                                            } else {
                                                                Some(idx)
                                                            };
                                                        }
                                                        if let Some(ref cfgp) = item.config_path {
                                                            if r.small_button("Edit Config")
                                                                .on_hover_text(format!(
                                                                    "Open {} in VEXPL Code Editor",
                                                                    cfgp.display()
                                                                ))
                                                                .clicked()
                                                            {
                                                                open_edit_cfg = Some(cfgp.clone());
                                                            }
                                                        }
                                                        r.label(
                                                            egui::RichText::new(&item.status)
                                                                .monospace()
                                                                .size(8.8)
                                                                .color(rgb32(item.rgb)),
                                                        );
                                                    },
                                                );
                                            });
                                            card.label(
                                                egui::RichText::new(&item.summary)
                                                    .size(9.6)
                                                    .color(c32(186, 204, 226, 255)),
                                            );
                                            if expanded {
                                                card.add_space(3.0);
                                                egui::Frame::NONE
                                                    .fill(c32(8, 13, 24, 235))
                                                    .inner_margin(egui::Margin::same(6))
                                                    .show(card, |det| {
                                                        det.label(
                                                            egui::RichText::new(&item.details)
                                                                .monospace()
                                                                .size(9.0)
                                                                .color(c32(203, 213, 225, 255)),
                                                        );
                                                        det.horizontal(|dh| {
                                                            if dh.small_button("Copy Details").clicked() {
                                                                ctx.copy_text(format!(
                                                                    "[{}] {}\n{}\n{}",
                                                                    item.category,
                                                                    item.name,
                                                                    item.summary,
                                                                    item.details
                                                                ));
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Copied details for {} to clipboard",
                                                                        item.name
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            if let Some(ref cfgp) = item.config_path {
                                                                if dh.small_button("Open in Editor").clicked() {
                                                                    open_edit_cfg = Some(cfgp.clone());
                                                                }
                                                            }
                                                        });
                                                    });
                                            }
                                        });
                                    sc.add_space(3.0);
                                }
                                if let Some(cfgp) = open_edit_cfg {
                                    match fs::read_to_string(&cfgp) {
                                        Ok(content) => {
                                            ui.open_or_switch_ide_file(
                                                cfgp.clone(),
                                                content,
                                                None,
                                            );
                                            ui.editor_view_mode = 0;
                                            ui.show_ide_editor = true;
                                            ui.show_watchdog_manager = false;
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((
                                                format!("Could not read {}: {e}", cfgp.display()),
                                                now,
                                                true,
                                            ));
                                        }
                                    }
                                }
                                if shown == 0 {
                                    sc.label(
                                        egui::RichText::new("No watchdogs found in this filter category.")
                                            .size(10.0)
                                            .color(c32(148, 163, 184, 255)),
                                    );
                                }
                            }
                        } else {
                            // ---- TAB 1: WORKSPACE WATCHDOG RULES & ALERTS ----
                            sc.label(
                                egui::RichText::new("WORKSPACE DETECTION RULES")
                                    .monospace()
                                    .strong()
                                    .size(10.2)
                                    .color(c32(125, 211, 252, 255)),
                            );
                            sc.label(
                                egui::RichText::new(
                                    "Monitors your entire workspace from the open root folder through every subfolder.",
                                )
                                .size(9.6)
                                .color(c32(148, 163, 184, 255)),
                            );
                            sc.add_space(3.0);
                        if sc
                            .checkbox(
                                &mut state.watchdog.config.watch_sensitive_files,
                                "Sensitive File & Secret Watchdog (.env, *.pem, *.key, .mcp.json, .git/config)",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        if sc
                            .checkbox(
                                &mut state.watchdog.config.watch_permissions,
                                "Permission / Attribute / Metadata Change Watchdog (PERM)",
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        sc.horizontal(|h| {
                            if h.checkbox(
                                &mut state.watchdog.config.watch_collisions,
                                "Multi-Agent Write Collision Guard — window (secs):",
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            if h.add(
                                egui::DragValue::new(
                                    &mut state.watchdog.config.collision_window_secs,
                                )
                                .range(1.0..=60.0)
                                .speed(0.5),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                        });
                        sc.horizontal(|h| {
                            if h.checkbox(
                                &mut state.watchdog.config.watch_hotspots,
                                "Runaway Loop / Hotspot Detector — threshold writes:",
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            if h.add(
                                egui::DragValue::new(
                                    &mut state.watchdog.config.hotspot_writes_threshold,
                                )
                                .range(3..=200),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            h.label("in");
                            if h.add(
                                egui::DragValue::new(
                                    &mut state.watchdog.config.hotspot_window_secs,
                                )
                                .range(1.0..=60.0)
                                .speed(0.5),
                            )
                            .changed()
                            {
                                changed = true;
                            }
                            h.label("s");
                        });

                        sc.add_space(8.0);
                        sc.separator();
                        sc.add_space(6.0);

                        // 2. Protected Folders (Alert on ANY write/delete inside!)
                        sc.horizontal(|h| {
                            h.label(
                                egui::RichText::new("PROTECTED FOLDERS (ALERT ON ANY WRITE/DELETE)")
                                    .monospace()
                                    .strong()
                                    .size(10.0)
                                    .color(c32(248, 113, 113, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("+ Protect Focused Voxel").clicked() {
                                    if !state
                                        .watchdog
                                        .config
                                        .protected_folders
                                        .iter()
                                        .any(|p| p == &focused_folder)
                                    {
                                        state
                                            .watchdog
                                            .config
                                            .protected_folders
                                            .push(focused_folder.clone());
                                        changed = true;
                                    }
                                }
                            });
                        });
                        if state.watchdog.config.protected_folders.is_empty() {
                            sc.label(
                                egui::RichText::new(
                                    "None yet. Click '+ Protect Focused Voxel' to guard critical folders from accidental AI writes.",
                                )
                                .size(10.0)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            let mut rm_pf = None;
                            for (i, pf) in state
                                .watchdog
                                .config
                                .protected_folders
                                .iter()
                                .enumerate()
                            {
                                sc.horizontal(|h| {
                                    h.label(
                                        egui::RichText::new(format!("[PROTECTED] {}", pf.display()))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(254, 202, 202, 255)),
                                    );
                                    if h.small_button("×").clicked() {
                                        rm_pf = Some(i);
                                    }
                                });
                            }
                            if let Some(i) = rm_pf {
                                state.watchdog.config.protected_folders.remove(i);
                                changed = true;
                            }
                        }

                        sc.add_space(6.0);

                        // 3. Sensitive File Patterns + Muted Folders
                        sc.label(
                            egui::RichText::new("SENSITIVE FILE PATTERNS")
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(c32(251, 191, 36, 255)),
                        );
                        let mut rm_pat = None;
                        sc.horizontal_wrapped(|h| {
                            for (i, pat) in
                                state.watchdog.config.sensitive_patterns.iter().enumerate()
                            {
                                if h.small_button(format!("{pat}  ×")).clicked() {
                                    rm_pat = Some(i);
                                }
                            }
                        });
                        if let Some(i) = rm_pat {
                            state.watchdog.config.sensitive_patterns.remove(i);
                            changed = true;
                        }
                        sc.horizontal(|h| {
                            h.add(
                                egui::TextEdit::singleline(&mut ui.watchdog_new_pattern)
                                    .desired_width(220.0)
                                    .hint_text("e.g. *.crt  or  production.toml"),
                            );
                            if h.small_button("+ Add Pattern").clicked() {
                                let p = ui.watchdog_new_pattern.trim().to_string();
                                if !p.is_empty() {
                                    state.watchdog.config.sensitive_patterns.push(p);
                                    ui.watchdog_new_pattern.clear();
                                    changed = true;
                                }
                            }
                        });

                        sc.add_space(6.0);
                        sc.label(
                            egui::RichText::new("MUTED FOLDERS (IGNORED BY WATCHDOG)")
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(c32(148, 163, 184, 255)),
                        );
                        let mut rm_mut = None;
                        sc.horizontal_wrapped(|h| {
                            for (i, mf) in state.watchdog.config.muted_folders.iter().enumerate() {
                                if h.small_button(format!("{mf}  ×")).clicked() {
                                    rm_mut = Some(i);
                                }
                            }
                        });
                        if let Some(i) = rm_mut {
                            state.watchdog.config.muted_folders.remove(i);
                            changed = true;
                        }
                        sc.horizontal(|h| {
                            h.add(
                                egui::TextEdit::singleline(&mut ui.watchdog_new_muted)
                                    .desired_width(220.0)
                                    .hint_text("e.g. dist  or  .cache"),
                            );
                            if h.small_button("+ Mute Folder").clicked() {
                                let m = ui.watchdog_new_muted.trim().to_string();
                                if !m.is_empty() {
                                    state.watchdog.config.muted_folders.push(m);
                                    ui.watchdog_new_muted.clear();
                                    changed = true;
                                }
                            }
                        });

                        sc.add_space(8.0);
                        sc.separator();
                        sc.add_space(6.0);

                        // 4. Live Watchdog Alerts Inbox
                        sc.horizontal(|h| {
                            h.label(
                                egui::RichText::new(format!(
                                    "LIVE WATCHDOG ALERTS ({})",
                                    state.watchdog.alerts.len()
                                ))
                                .monospace()
                                .strong()
                                .size(10.2)
                                .color(c32(248, 113, 113, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if !state.watchdog.alerts.is_empty() {
                                    if r.small_button("Clear Alerts").clicked() {
                                        state.watchdog.alerts.clear();
                                    }
                                    if r.small_button("✓ Ack All").clicked() {
                                        state.watchdog.acknowledge_all();
                                    }
                                }
                            });
                        });
                        sc.add_space(4.0);
                        let alerts_list: Vec<_> =
                            state.watchdog.alerts.iter().take(30).cloned().collect();
                        if alerts_list.is_empty() {
                            sc.label(
                                egui::RichText::new("All clear — zero Watchdog alerts fired.")
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(127, 227, 181, 255)),
                            );
                        } else {
                            for al in alerts_list {
                                let [r, g, b] = al.kind.rgb();
                                egui::Frame::NONE
                                    .fill(c32(28, 12, 18, 210))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(r, g, b, 130)))
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .show(sc, |row| {
                                        row.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(format!(
                                                    "{} [{}]",
                                                    al.time_str,
                                                    al.kind.badge()
                                                ))
                                                .monospace()
                                                .strong()
                                                .size(9.5)
                                                .color(c32(r, g, b, 255)),
                                            );
                                            h.label(
                                                egui::RichText::new(&al.message)
                                                    .size(10.2)
                                                    .color(c32(248, 250, 252, 255)),
                                            );
                                            if let Some(nid) = al.node_id {
                                                h.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |act| {
                                                        if act.small_button("Go").clicked() {
                                                            state.navigate_to(nid);
                                                            ui.show_watchdog_manager = false;
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                    });
                                sc.add_space(3.0);
                            }
                        }
                        }
                    });

                if changed {
                    let _ = state.watchdog.config.save(&cfg_dir);
                }
            });
        if !open {
            ui.show_watchdog_manager = false;
        }
    }

    // ⚙ File Type Rules & Multi-Tier Classification Inspector Modal
    if ui.show_file_rules_modal {
        let mut open = ui.show_file_rules_modal;
        let mut rules_changed = false;

        egui::Window::new("⚙ File Type Rules & Auto-Classifier")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(560.0)
            .default_height(490.0)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                // Live 5-tier classification summary
                if let Some(ref tree) = state.tree {
                    let st = &tree.classification_stats;
                    egui::Frame::NONE
                        .fill(c32(15, 23, 42, 185))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::same(10))
                        .show(w, |box_ui| {
                            box_ui.label(
                                egui::RichText::new("5-TIER AUTOMATIC CLASSIFICATION BREAKDOWN")
                                    .monospace()
                                    .size(10.5)
                                    .strong()
                                    .color(c32(56, 189, 248, 255)),
                            );
                            box_ui.add_space(5.0);
                            box_ui.horizontal_wrapped(|r| {
                                r.spacing_mut().item_spacing = egui::vec2(12.0, 4.0);
                                for (lbl, val, col) in [
                                    ("Custom", st.by_custom, c32(251, 191, 36, 255)),
                                    ("Curated", st.by_curated, c32(56, 189, 248, 255)),
                                    ("MIME (1,000+)", st.by_mime, c32(52, 211, 153, 255)),
                                    ("OS Lookup", st.by_os_lookup, c32(192, 132, 252, 255)),
                                    ("Magic Bytes", st.by_magic_bytes, c32(45, 212, 191, 255)),
                                    ("Still Other", st.remaining_other, c32(148, 163, 184, 255)),
                                ] {
                                    r.label(
                                        egui::RichText::new(format!(
                                            "{lbl}: {}",
                                            format_number(val)
                                        ))
                                        .monospace()
                                        .size(11.0)
                                        .color(col),
                                    );
                                }
                            });
                        });
                }

                w.add_space(8.0);

                // Add a custom extension rule
                w.horizontal(|add| {
                    add.label(egui::RichText::new("Assign extension:").size(12.0));
                    add.add(
                        egui::TextEdit::singleline(&mut ui.new_rule_ext)
                            .desired_width(110.0)
                            .hint_text(".ext (e.g. .xyz)"),
                    );
                    egui::ComboBox::from_id_salt("new_rule_cat_combo")
                        .selected_text(ui.new_rule_cat.label())
                        .width(130.0)
                        .show_ui(add, |cb| {
                            for cat in ALL_CATEGORIES {
                                cb.selectable_value(&mut ui.new_rule_cat, cat, cat.label());
                            }
                        });
                    if add.button("+ Add Rule").clicked() {
                        let clean = ui
                            .new_rule_ext
                            .trim()
                            .trim_start_matches('.')
                            .to_ascii_lowercase();
                        if !clean.is_empty() {
                            ui.custom_ext_rules.insert(clean, ui.new_rule_cat);
                            ui.new_rule_ext.clear();
                            rules_changed = true;
                        }
                    }
                });

                w.add_space(6.0);
                w.separator();

                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(w, |sc| {
                        // Section A: User Custom Rules
                        sc.label(
                            egui::RichText::new(format!(
                                "YOUR CUSTOM RULES ({})",
                                ui.custom_ext_rules.len()
                            ))
                            .monospace()
                            .size(10.5)
                            .color(c32(251, 191, 36, 255)),
                        );
                        if ui.custom_ext_rules.is_empty() {
                            sc.label(
                                egui::RichText::new(
                                    "No custom overrides yet. Assign any extension above or from 'Still in Other' below.",
                                )
                                .size(11.0)
                                .color(c32(100, 116, 139, 255)),
                            );
                        } else {
                            let mut sorted: Vec<(String, Category)> = ui
                                .custom_ext_rules
                                .iter()
                                .map(|(k, v)| (k.clone(), *v))
                                .collect();
                            sorted.sort_by(|a, b| a.0.cmp(&b.0));
                            let mut to_remove: Option<String> = None;
                            for (ext, cat) in sorted {
                                sc.horizontal(|row| {
                                    row.label(
                                        egui::RichText::new(format!(".{ext}"))
                                            .monospace()
                                            .strong()
                                            .size(12.0),
                                    );
                                    row.label("→");
                                    row.label(
                                        egui::RichText::new(cat.label())
                                            .color(rgb32(cat.rgb()))
                                            .strong()
                                            .size(12.0),
                                    );
                                    row.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |r| {
                                            if r.small_button("Remove").clicked() {
                                                to_remove = Some(ext.clone());
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(rem) = to_remove {
                                ui.custom_ext_rules.remove(&rem);
                                rules_changed = true;
                            }
                        }

                        sc.add_space(10.0);
                        sc.separator();

                        // Section B: Unknown extensions still in `Other`
                        if let Some(ref tree) = state.tree {
                            let mut others: Vec<(&String, &u64)> = tree
                                .classification_stats
                                .other_extensions
                                .iter()
                                .collect();
                            others.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));

                            sc.label(
                                egui::RichText::new(format!(
                                    "EXTENSIONS STILL IN 'OTHER' ({} unique)",
                                    others.len()
                                ))
                                .monospace()
                                .size(10.5)
                                .color(c32(148, 163, 184, 255)),
                            );

                            if others.is_empty() {
                                sc.label(
                                    egui::RichText::new(
                                        "Every file in the current root was recognized automatically!",
                                    )
                                    .size(11.5)
                                    .color(c32(52, 211, 153, 255)),
                                );
                            } else {
                                for (ext_disp, cnt) in others.into_iter().take(60) {
                                    sc.horizontal(|row| {
                                        row.label(
                                            egui::RichText::new(format!("{ext_disp}"))
                                                .monospace()
                                                .size(11.5)
                                                .color(c32(226, 232, 240, 255)),
                                        );
                                        row.label(
                                            egui::RichText::new(format!(
                                                "({} files)",
                                                format_number(*cnt)
                                            ))
                                            .monospace()
                                            .size(10.5)
                                            .color(c32(100, 116, 139, 255)),
                                        );
                                        if ext_disp != "(none)" {
                                            row.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    let clean = ext_disp.trim_start_matches('.').to_string();
                                                    egui::ComboBox::from_id_salt(format!("assign_{clean}"))
                                                        .selected_text("Assign to…")
                                                        .width(118.0)
                                                        .show_ui(r, |cb| {
                                                            for cat in ALL_CATEGORIES {
                                                                if cat == Category::Other {
                                                                    continue;
                                                                }
                                                                if cb.selectable_label(false, cat.label()).clicked() {
                                                                    ui.custom_ext_rules.insert(clean.clone(), cat);
                                                                    rules_changed = true;
                                                                }
                                                            }
                                                        });
                                                },
                                            );
                                        }
                                    });
                                }
                            }
                        }
                    });

                w.separator();
                w.label(
                    egui::RichText::new(format!(
                        "Rules file: {}",
                        custom_rules_path(&cfg_dir).display()
                    ))
                    .monospace()
                    .size(10.0)
                    .color(c32(100, 116, 139, 255)),
                );
            });

        if rules_changed {
            let _ = save_custom_rules(&cfg_dir, &ui.custom_ext_rules);
            if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
            state.status_toast = Some(("Updated file type rules — rescanning…".into(), now, false));
            let _ = fs_cmd.0.send(WatcherCommand::UpdateCustomRules {
                rules: ui.custom_ext_rules.clone(),
                include_system: state.include_system,
                include_symlinks: state.include_symlinks,
            });
        }

        if !open {
            ui.show_file_rules_modal = false;
        }
    }

    // Hotkey Assigning Station Modal
    if ui.show_hotkey_station {
        let mut open = ui.show_hotkey_station;
        egui::Window::new("Hotkey Assigning Station")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(640.0)
            .default_height(520.0)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                w.horizontal(|top| {
                    top.add(
                        egui::TextEdit::singleline(&mut ui.hotkey_filter)
                            .desired_width(260.0)
                            .hint_text("Filter actions or assigned keys…"),
                    );
                    top.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.button("↺ Reset All Defaults").clicked() {
                            hotkeys.recording_action = None;
                            hotkeys.reset_all_to_defaults(true);
                            state.pan_mouse_button = crate::settings::PanMouseButton::Middle;
                            state.pan_hold_key = crate::settings::PanHoldKey::None;
                        }
                    });
                });

                w.add_space(6.0);
                // Mouse & Viewport Pan Assignment Card (Middle / Right / Both + optional Hold-Key)
                egui::Frame::NONE
                    .fill(c32(11, 18, 32, 230))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 95)))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(w, |pan_box| {
                        pan_box.horizontal_wrapped(|h| {
                            h.label(
                                egui::RichText::new("MOUSE PAN:")
                                    .monospace()
                                    .strong()
                                    .size(9.8)
                                    .color(c32(56, 189, 248, 255)),
                            );
                            for opt in [
                                crate::settings::PanMouseButton::Middle,
                                crate::settings::PanMouseButton::Right,
                                crate::settings::PanMouseButton::MiddleOrRight,
                            ] {
                                if h.selectable_label(state.pan_mouse_button == opt, opt.label())
                                    .clicked()
                                {
                                    state.pan_mouse_button = opt;
                                }
                            }
                        });
                        pan_box.add_space(3.0);
                        pan_box.horizontal_wrapped(|h| {
                            h.label(
                                egui::RichText::new("HOLD-KEY + LEFT-DRAG:")
                                    .monospace()
                                    .strong()
                                    .size(9.8)
                                    .color(c32(127, 227, 181, 255)),
                            );
                            for hk in [
                                crate::settings::PanHoldKey::None,
                                crate::settings::PanHoldKey::Space,
                                crate::settings::PanHoldKey::Alt,
                                crate::settings::PanHoldKey::Shift,
                            ] {
                                if h.selectable_label(state.pan_hold_key == hk, hk.label())
                                    .clicked()
                                {
                                    state.pan_hold_key = hk;
                                }
                            }
                        });
                        pan_box.add_space(2.0);
                        pan_box.label(
                            egui::RichText::new(format!(
                                "Current → Pan: {}  ·  3D Context Menu: {}  (auto-swaps when Right Mouse pans)",
                                state.pan_mouse_button.pan_short_label(),
                                state.pan_mouse_button.context_menu_short_label()
                            ))
                            .monospace()
                            .size(9.2)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });

                w.add_space(6.0);
                // Category filter bar
                w.horizontal_wrapped(|cats| {
                    if cats
                        .selectable_label(ui.hotkey_category.is_none(), "All")
                        .clicked()
                    {
                        ui.hotkey_category = None;
                    }
                    for cat in ALL_HOTKEY_CATEGORIES {
                        if cats
                            .selectable_label(ui.hotkey_category == Some(cat), cat.label())
                            .clicked()
                        {
                            ui.hotkey_category = Some(cat);
                        }
                    }
                });

                if let Some(rec) = hotkeys.recording_action {
                    w.add_space(5.0);
                    egui::Frame::NONE
                        .fill(c32(120, 53, 15, 160))
                        .stroke(egui::Stroke::new(1.0_f32, c32(245, 158, 11, 220)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(w, |banner| {
                            banner.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(format!(
                                        "● Listening for hotkey for '{}' — press any key combo (Ctrl / Alt / Shift + Key), or Esc to cancel",
                                        rec.label()
                                    ))
                                    .strong()
                                    .size(11.5)
                                    .color(c32(254, 243, 199, 255)),
                                );
                            });
                        });
                }

                w.add_space(6.0);
                w.separator();

                let q = ui.hotkey_filter.trim().to_ascii_lowercase();
                egui::ScrollArea::vertical()
                    .max_height(355.0)
                    .show(w, |sc| {
                        for action in ALL_ACTIONS {
                            if action.is_rustyfiles_only() && ui.rustyfiles_exe.is_none() {
                                continue;
                            }
                            if let Some(cat) = ui.hotkey_category {
                                if action.category() != cat {
                                    continue;
                                }
                            }
                            let cur_label = hotkeys.label_for(action);
                            if !q.is_empty()
                                && !action.label().to_ascii_lowercase().contains(&q)
                                && !action.category().label().to_ascii_lowercase().contains(&q)
                                && !cur_label.to_ascii_lowercase().contains(&q)
                            {
                                continue;
                            }

                            let is_recording = hotkeys.recording_action == Some(action);
                            let conflicts = hotkeys.conflicts_for(action);

                            egui::Frame::NONE
                                .fill(if is_recording {
                                    c32(69, 39, 12, 175)
                                } else {
                                    c32(15, 23, 42, 165)
                                })
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(sc, |row| {
                                    row.horizontal(|h| {
                                        // Category badge
                                        h.label(
                                            egui::RichText::new(format!(
                                                "[{}]",
                                                action.category().label()
                                            ))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(100, 116, 139, 255)),
                                        );

                                        // Action title + conflict warning if any
                                        h.vertical(|v| {
                                            v.label(
                                                egui::RichText::new(action.label())
                                                    .size(12.0)
                                                    .color(c32(241, 245, 249, 255)),
                                            );
                                            if !conflicts.is_empty() {
                                                let names = conflicts
                                                    .iter()
                                                    .map(|c| c.label())
                                                    .collect::<Vec<_>>()
                                                    .join(", ");
                                                v.label(
                                                    egui::RichText::new(format!(
                                                        "[!] Duplicate binding with: {names}"
                                                    ))
                                                    .size(10.0)
                                                    .color(c32(251, 191, 36, 255)),
                                                );
                                            }
                                        });

                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("↺")
                                                    .on_hover_text("Reset this hotkey to default")
                                                    .clicked()
                                                {
                                                    hotkeys.recording_action = None;
                                                    hotkeys.reset_one(action);
                                                }
                                                if r.small_button("Clear")
                                                    .on_hover_text("Unbind this action")
                                                    .clicked()
                                                {
                                                    hotkeys.recording_action = None;
                                                    hotkeys.set(action, None);
                                                }

                                                let key_text = if is_recording {
                                                    "Press key…".to_string()
                                                } else if cur_label.is_empty() {
                                                    "Unbound".to_string()
                                                } else {
                                                    cur_label.clone()
                                                };
                                                let bind_btn = egui::Button::new(
                                                    egui::RichText::new(key_text)
                                                        .monospace()
                                                        .strong()
                                                        .size(11.5)
                                                        .color(if is_recording {
                                                            c32(254, 243, 199, 255)
                                                        } else if cur_label.is_empty() {
                                                            c32(100, 116, 139, 255)
                                                        } else {
                                                            c32(56, 189, 248, 255)
                                                        }),
                                                )
                                                .min_size(egui::vec2(118.0, 22.0))
                                                .fill(if is_recording {
                                                    c32(245, 158, 11, 90)
                                                } else {
                                                    c32(15, 23, 42, 235)
                                                })
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    if is_recording {
                                                        c32(245, 158, 11, 230)
                                                    } else if !conflicts.is_empty() {
                                                        c32(245, 158, 11, 180)
                                                    } else {
                                                        c32(56, 189, 248, 110)
                                                    },
                                                ));
                                                if r.add(bind_btn)
                                                    .on_hover_text("Click then press any key combo to assign")
                                                    .clicked()
                                                {
                                                    hotkeys.recording_action = if is_recording {
                                                        None
                                                    } else {
                                                        Some(action)
                                                    };
                                                }
                                            },
                                        );
                                    });
                                });
                            sc.add_space(3.0);
                        }
                    });

                w.separator();
                w.horizontal(|foot| {
                    let info = if hotkeys.last_status.is_empty() {
                        format!("Config: {}", hotkeys.config_path.display())
                    } else {
                        hotkeys.last_status.clone()
                    };
                    foot.label(
                        egui::RichText::new(info)
                            .monospace()
                            .size(10.0)
                            .color(c32(100, 116, 139, 255)),
                    );
                });
            });
        if !open {
            hotkeys.recording_action = None;
            ui.show_hotkey_station = false;
        }
    }

    // Warning confirmation before scanning a root drive (C:\, D:\, etc.)
    if let Some(warn_path) = ui.pending_warn_root.clone() {
        let mut keep_open = true;
        egui::Window::new("[!] Warning: Scanning a Root Drive")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(c32(22, 16, 12, 246))
                    .stroke(egui::Stroke::new(1.5_f32, c32(245, 158, 11, 210))),
            )
            .show(ctx, |w| {
                w.set_width(450.0);
                w.label(
                    egui::RichText::new(format!(
                        "You selected the root drive: {}",
                        warn_path.display()
                    ))
                    .strong()
                    .size(13.5)
                    .color(c32(253, 224, 71, 255)),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(
                        "Recursively scanning and live-watching an entire drive can traverse hundreds of thousands of system folders and files. This may be very slow and use high CPU, disk, and memory.",
                    )
                    .size(12.0)
                    .color(c32(226, 232, 240, 255)),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(
                        "Tip: For fast, responsive exploration, choose a specific folder (such as Documents or a project directory) instead.",
                    )
                    .size(11.5)
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(12.0);
                w.horizontal(|btns| {
                    let cancel_btn = egui::Button::new(
                        egui::RichText::new("Cancel (Recommended)").strong(),
                    )
                    .fill(c32(11, 20, 32, 235))
                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 180)));
                    if btns.add(cancel_btn).clicked() {
                        ui.pending_warn_root = None;
                        if state.tree.is_none() {
                            ui.show_onboarding = true;
                        }
                    }

                    if btns.button("Pick a Subfolder Instead…").clicked() {
                        ui.pending_warn_root = None;
                        ui.browse_in_progress = true;
                        platform
                            .0
                            .spawn_folder_picker(warn_path.clone(), ui.browse_tx.clone());
                    }

                    let proceed_btn = egui::Button::new(
                        egui::RichText::new("[!] Scan Drive Anyway")
                            .color(c32(254, 226, 226, 255)),
                    )
                    .fill(c32(127, 29, 29, 175))
                    .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 200)));
                    if btns.add(proceed_btn).clicked() {
                        chosen_root = Some((warn_path.clone(), true));
                        ui.pending_warn_root = None;
                    }
                });
            });
        if !keep_open {
            ui.pending_warn_root = None;
        }
    }

    // Set Parent / Root Folder by Path Modal
    if ui.show_set_root_modal {
        let mut open = ui.show_set_root_modal;
        egui::Window::new("Set Parent / Root Folder")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::LEFT_TOP, [16.0, 82.0])
            .show(ctx, |w| {
                w.set_width(440.0);
                w.label(
                    egui::RichText::new(
                        "Enter any folder path on your PC to become the root voxel (watched live):",
                    )
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(6.0);
                let resp = w.add(
                    egui::TextEdit::singleline(&mut ui.set_root_input)
                        .desired_width(420.0)
                        .hint_text("Enter full folder path (e.g. Documents or Projects folder)"),
                );
                let enter_pressed =
                    resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter));

                w.add_space(6.0);
                w.horizontal_wrapped(|q| {
                    q.label(
                        egui::RichText::new("Quick:")
                            .size(11.0)
                            .color(c32(100, 116, 139, 255)),
                    );
                    for (lbl, preset_path) in platform.0.quick_root_presets() {
                        if q.small_button(lbl).clicked() {
                            ui.set_root_input = preset_path.to_string_lossy().to_string();
                        }
                    }
                    if let Some(ref tree) = state.tree {
                        let active = tree.node(state.active_id.min(tree.nodes.len() - 1));
                        if q.small_button("Current Voxel").clicked() {
                            ui.set_root_input = active.full_path.to_string_lossy().to_string();
                        }
                    }
                    if q.small_button("Browse…").clicked() {
                        ui.browse_in_progress = true;
                        platform
                            .0
                            .spawn_folder_picker(current_root_path.to_path_buf(), ui.browse_tx.clone());
                        ui.show_set_root_modal = false;
                    }
                });

                w.add_space(10.0);
                w.horizontal(|btns| {
                    if btns.button("Set Root Folder").clicked() || enter_pressed {
                        let trimmed = ui.set_root_input.trim().trim_matches('"');
                        let pb = PathBuf::from(trimmed);
                        if pb.exists() && pb.is_dir() {
                            chosen_root = Some((pb, false));
                            ui.show_set_root_modal = false;
                        } else {
                            state.status_toast = Some((
                                format!("Folder does not exist: {trimmed}"),
                                now,
                                true,
                            ));
                        }
                    }
                    if btns.button("Cancel").clicked() {
                        ui.show_set_root_modal = false;
                    }
                });
            });
        if !open {
            ui.show_set_root_modal = false;
        }
    }

    // Help -> Controls & Shortcuts Modal
    if ui.show_help_controls {
        let mut open = ui.show_help_controls;
        let mut close_help = false;
        egui::Window::new("VEXPL · Controls, Shortcuts & Features (F1)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, [-14.0, 82.0])
            .show(ctx, |w| {
                w.set_width(470.0);
                egui::ScrollArea::vertical()
                    .id_salt("help_controls_scroll")
                    .max_height(520.0)
                    .show(w, |sc| {
                        let sections: [(&str, [u8; 3], &[(&str, &str)]); 3] = [
                            (
                                "■ 3D VOXEL, PIPES & RIGHT WIDGETS",
                                [0x38, 0xbd, 0xf8],
                                &[
                                    ("Click any 90° Pipe / Neighbor", "Ride camera along pipe to that folder"),
                                    ("Click Violet Stub Below Root", "Step workspace root up to its OS parent (drive roots prompt first)"),
                                    ("Click Active Voxel / F", "Spin voxel 180° (Front ↔ Back Specs)"),
                                    ("1 / 2 / 3 / 4 / 5 / 6", "Snap to Front / Back / Top / Bottom / Left / Right"),
                                    ("Drag Active Voxel Face", "Turn cube in place to any of the 6 sides"),
                                    ("Hold Middle / Right / Key + Drag", "1:1 XY pan + Pan Minimap (configure Pan Mouse & Hold-Key in View or Ctrl+K)"),
                                    ("Right-Click (or Wheel if swapped)", "Open 3D Context Menu on active voxel, neighbor voxel, or background"),
                                    ("Mouse Wheel / 0", "Zoom straight in/out · Reset pan & zoom"),
                                    ("← / → / ↑ / ↓ / Home", "Siblings (A–Z) · Child ↑ · Parent ↓ · Root"),
                                    ("Alt+← / Alt+→", "Navigate back / forward in folder history"),
                                    ("Top Bar Workspace Tabs (+)", "Keep multiple workspaces open in the menu bar (right-click to change folder or close; middle-click to close)"),
                                    ("3D VIEW: Std / Git / Size / Heat", "Switch straight-on 3D face & clear glass-pipe modes: categories, Git circuits, aqua liquid tanks, or FLIR thermal"),
                                    ("Pin / Places (Top Bar)", "Pin favorite folders and switch recent workspaces in 1 click"),
                                    ("Drag ⋮⋮ or ↑ / ↓ on Right Cards", "Rearrange Right Panel widgets (Guide default top)"),
                                    ("View → Widget Library… (+ Library)", "Install optional widgets (Backdrop Grid/Wallpaper, Storage Meter, Quick-Run Scripts, Live Pulse, 3D Voxel Labyrinth) or build/import Widget API v2 cards"),
                                    ("Ctrl+Shift+B / M / L", "Toggle Right Panel · Pin Minimap · Toggle Guide"),
                                ],
                            ),
                            (
                                "AI ACTIVITY, VOXEL FACES & WATCHDOG",
                                [0x7f, 0xe3, 0xb5],
                                &[
                                    ("Alt+F · Follow AI Camera", "Ride pipes hop-by-hop to live AI & OS file edits"),
                                    ("Alt+S · Follow AI Searches", "Separate toggle (OFF by default) to track high-frequency AI searches"),
                                    ("Ctrl+Shift+F / F3 / Shift+F3", "Open Search Panel (names, content, symbols, archives, duplicates) & step hits in 3D"),
                                    ("Alt+T · Auto-Turn Voxel Face", "Spin voxel to Right (Edit/Read), Left (Create), Back (Delete)"),
                                    ("Glowing Side Panels & File Row", "Active side panel lights up + exact touched file highlights on the 3D cube"),
                                    ("Alt+L · Live Telemetry Console", "Open/hide VEXPL-owned activity log, live counters & 1-click Edit → Live IDE"),
                                    ("Live Agent IDE Window", "Syntax highlighting, multi-file tabs, auto-scroll to edited line, gutter diff markers & Split Diff"),
                                    ("Ctrl+Shift+W · Watchdog Manager", "Live machine watchdogs, ports & hook Edit Config (Auto 5s) + workspace rules & alerts"),
                                    ("Out-of-Root AI Radar Pill", "1-click jump when a connected AI edits outside your open root"),
                                ],
                            ),
                            (
                                "WORKSPACE TOOLS, MCP, VAULT & HOTKEYS",
                                [0xfb, 0xbf, 0x24],
                                &[
                                    ("Git Tab / git:<branch> Pill", "Stage/unstage, branches, Fetch/Pull/Push, Stashes, commit, log, 3D Git toggle & HEAD Split Diff"),
                                    ("Ctrl+` · Built-In Terminal (Term)", "Streaming shell synced to focused 3D voxel with quick-run chips (cargo, npm, pytest, go, git)"),
                                    ("Img / Tbl / Tree & Bulk File Ops", "Preview images, CSV/TSV tables & JSON trees inline; multi-select Copy, Cut, Paste Here, Zip & Delete"),
                                    ("Ctrl+Shift+A · AI & MCP Hub", "Agent Bridge (127.0.0.1:47821, GET /onboarding, bridge.json, opt-in Bearer LAN Bridge) + IDE launchers"),
                                    ("Ctrl+Shift+D · Markdown Studio", "AI Markdown scanner (AGENTS/CLAUDE/SKILL/docs) + Split Editor"),
                                    ("Ctrl+Alt+V · Secrets Vault", if cfg!(windows) { "Encrypted Git/.env/AI vault (Windows DPAPI) + .gitignore leak guard" } else { "Encrypted Git/.env/AI vault (OpenSSL AES-256) + .gitignore leak guard" }),
                                    ("Ctrl+Shift+V · MCP Mounts", if cfg!(windows) { "Mount MCP servers as Windows drives/folders (WinFsp + mcpmount)" } else { "Virtual folders & MCPFS mounts (FUSE / virtio-fs)" }),
                                    ("Ctrl+Alt+S · Cache Manager", "Opt-in snapshot cache (OFF by default) + Cache On Exit policy"),
                                    ("× Stop on SCANNING…", "Immediately cancel any active folder scan (25k-folder safety cap)"),
                                    ("Ctrl+Alt+Shift+Z · Rollback", "Revert to Last Good Settings (single-slot vexpl.conf.prev backup)"),
                                    ("Ctrl+Alt+Shift+Bksp · Reset", "Factory Reset VEXPL (keeps Encrypted Secrets Vault safe by default; CLI: --safe-mode / --revert-settings / --factory-reset)"),
                                    ("Ctrl+F / I / F5", "Search files & folders · Toggle Ops Panel · Rescan disk"),
                                    ("Ctrl+K · Hotkey Station", "Rebind all VEXPL keyboard shortcuts"),
                                ],
                            ),
                        ];

                        for (title, rgb, rows) in sections {
                            sc.label(
                                egui::RichText::new(title)
                                    .monospace()
                                    .strong()
                                    .size(10.5)
                                    .color(rgb32(rgb)),
                            );
                            sc.add_space(3.0);
                            egui::Grid::new(title)
                                .num_columns(2)
                                .spacing([12.0, 4.5])
                                .show(sc, |g| {
                                    for &(k, v) in rows {
                                        g.label(
                                            egui::RichText::new(k)
                                                .monospace()
                                                .strong()
                                                .size(10.5)
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        g.label(
                                            egui::RichText::new(v)
                                                .size(10.8)
                                                .color(c32(226, 232, 240, 255)),
                                        );
                                        g.end_row();
                                    }
                                });
                            sc.add_space(8.0);
                        }
                    });
                w.separator();
                w.horizontal(|h| {
                    if h.button("Open Hotkey Station (Ctrl+K)").clicked() {
                        ui.show_hotkey_station = true;
                        close_help = true;
                    }
                    h.label(
                        egui::RichText::new(format!(
                            "{} rebindable actions · Saved in hotkeys.conf",
                            ALL_ACTIONS.len()
                        ))
                            .monospace()
                            .size(9.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });
            });
        ui.show_help_controls = open && !close_help;
    }

    // Help -> About Modal
    if ui.show_about_modal {
        let mut open = ui.show_about_modal;
        egui::Window::new("About VEXPL")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |w| {
                w.set_width(410.0);
                if let Some(ref logo_tex) = ui.vexpl_logo_tex {
                    let sz = logo_tex.size_vec2();
                    let h = 34.0_f32;
                    let w_img = (sz.x / sz.y.max(1.0)) * h;
                    w.add(
                        egui::Image::new((logo_tex.id(), egui::vec2(w_img, h)))
                            .maintain_aspect_ratio(true),
                    );
                    w.add_space(6.0);
                }
                w.label(
                    egui::RichText::new(format!(
                        "VOXEL-BASED FILE EXPLORER · v{}",
                        env!("CARGO_PKG_VERSION").to_ascii_uppercase()
                    ))
                        .monospace()
                        .strong()
                        .size(11.0)
                        .color(c32(127, 227, 181, 255)),
                );
                w.add_space(4.0);
                w.label(if cfg!(windows) {
                    "6-sided 3D voxel file explorer and AI/agent workspace viewer: 90° pipe navigation, 3D Visual Views, unified 3D & content search, active face & file highlights, Watchdog rules, Telemetry Console, loopback Agent & Widget API v2 Bridge, Optional Widget Library, Windows MCP mounts (WinFsp / mcpmount), Markdown Studio, Encrypted Secrets Vault (DPAPI), and opt-in Cache Manager."
                } else {
                    "6-sided 3D voxel file explorer and AI/agent workspace viewer: 90° pipe navigation, 3D Visual Views, unified 3D & content search, active face & file highlights, Watchdog rules, Telemetry Console, loopback Agent & Widget API v2 Bridge, Optional Widget Library, Linux virtual folders & MCPFS (FUSE / virtio-fs), Markdown Studio, Encrypted Secrets Vault (OpenSSL AES-256), and opt-in Cache Manager."
                });
                w.add_space(8.0);
                w.label(
                    egui::RichText::new(format!(
                        "Platform: {}\nRoot: {}\nRegistered AI Agents: {}\nWatchdog: {} ({} alerts)\nFolder Syncs: {}\nEngine: Rust + Bevy 0.15 + egui + notify",
                        platform.0.os_name(),
                        current_root_path.display(),
                        ui.registered_agents.len(),
                        if state.watchdog.config.enabled { "ACTIVE" } else { "PAUSED" },
                        state.watchdog.alerts.len(),
                        state.hot_update_count
                    ))
                    .monospace()
                    .size(10.5)
                    .color(c32(148, 163, 184, 255)),
                );
                w.add_space(8.0);
                w.separator();
                w.add_space(4.0);
                if let Some(ref rf) = ui.rustyfiles_exe {
                    w.label(
                        egui::RichText::new(format!(
                            "RustyFiles Integration Active ({})",
                            rf.display()
                        ))
                        .monospace()
                        .size(10.5)
                        .color(c32(52, 211, 153, 255)),
                    );
                } else {
                    w.horizontal_wrapped(|r| {
                        r.label(
                            egui::RichText::new("MIT License · Source & releases:")
                                .size(10.5)
                                .color(c32(148, 163, 184, 255)),
                        );
                        r.hyperlink_to(
                            "github.com/anticontainmentsystem/vexpl",
                            "https://github.com/anticontainmentsystem/vexpl",
                        );
                    });
                }
            });
        ui.show_about_modal = open;
    }

    // [!] Factory Reset Confirmation Modal (Keeps Encrypted Secrets Vault SAFE by default!)
    if ui.show_factory_reset_modal {
        let mut open = true;
        let mut do_reset = false;
        let mut cancel_reset = false;
        egui::Window::new("[!] Factory Reset VEXPL")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([480.0, 260.0])
            .show(ctx, |w| {
                w.label(
                    egui::RichText::new("RESET VEXPL TO CLEAN FACTORY DEFAULTS")
                        .monospace()
                        .strong()
                        .size(11.5)
                        .color(c32(251, 113, 133, 255)),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(
                        "This clears saved settings (vexpl.conf & last-good backup), custom hotkeys, custom file rules, Watchdog rules, registered AI agents, and default cache snapshots, then returns to First-Run setup.",
                    )
                    .size(11.0)
                    .color(c32(226, 232, 240, 255)),
                );
                w.add_space(6.0);
                egui::Frame::NONE
                    .fill(c32(16, 44, 34, 210))
                    .stroke(egui::Stroke::new(1.0_f32, c32(52, 211, 153, 180)))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(w, |safe_box| {
                        safe_box.label(
                            egui::RichText::new(
                                "■ PROTECTED BY DEFAULT: Your Encrypted Secrets Vault (API keys & tokens) will NOT be deleted unless you explicitly check the box below.",
                            )
                            .size(10.5)
                            .color(c32(167, 243, 208, 255)),
                        );
                    });
                w.add_space(8.0);
                let wipe_col = if ui.factory_reset_wipe_vault {
                    c32(251, 113, 133, 255)
                } else {
                    c32(148, 163, 184, 235)
                };
                w.checkbox(
                    &mut ui.factory_reset_wipe_vault,
                    egui::RichText::new("Also permanently wipe Encrypted Secrets Vault (irreversible)")
                        .size(10.8)
                        .color(wipe_col),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(
                        "Tip: For emergency startup recovery, you can also launch with --revert-settings, --safe-mode, or --factory-reset.",
                    )
                    .monospace()
                    .size(9.5)
                    .color(c32(148, 163, 184, 215)),
                );
                w.add_space(10.0);
                w.horizontal(|h| {
                    if h.button(
                        egui::RichText::new(if ui.factory_reset_wipe_vault {
                            "[!] Reset Everything (Including Vault)"
                        } else {
                            "[!] Factory Reset (Keep Secrets Vault)"
                        })
                        .strong()
                        .color(c32(254, 202, 202, 255)),
                    )
                    .clicked()
                    {
                        do_reset = true;
                    }
                    if h.button("Cancel").clicked() {
                        cancel_reset = true;
                    }
                });
            });
        if do_reset {
            let wipe_vault = ui.factory_reset_wipe_vault;
            actions::perform_factory_reset_live(
                platform,
                agent_bridge,
                state,
                ui,
                hotkeys,
                wipe_vault,
                now,
            );
        } else if !open || cancel_reset {
            ui.show_factory_reset_modal = false;
            ui.factory_reset_wipe_vault = false;
        }
    }

    // [!] Emergency Startup Recovery Modal (Triggered automatically on prior startup crash/freeze or --safe-mode)
    if ui.show_startup_recovery_modal {
        let mut open = true;
        let has_prev = AppSettings::has_last_good_backup(&platform.0.config_dir());
        let mut action_revert = false;
        let mut action_factory = false;
        let mut action_continue = false;
        egui::Window::new("[!] VEXPL Emergency Startup Recovery")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([500.0, 220.0])
            .show(ctx, |w| {
                w.label(
                    egui::RichText::new("STARTUP RECOVERY OPTIONS")
                        .monospace()
                        .strong()
                        .size(11.5)
                        .color(c32(251, 191, 36, 255)),
                );
                w.add_space(6.0);
                w.label(
                    egui::RichText::new(&ui.startup_recovery_reason)
                        .size(11.0)
                        .color(c32(226, 232, 240, 255)),
                );
                w.add_space(10.0);
                w.horizontal_wrapped(|h| {
                    if h.add_enabled(
                        has_prev,
                        egui::Button::new(
                            egui::RichText::new("↺ Revert to Last Good Settings")
                                .strong()
                                .color(c32(125, 211, 252, 255)),
                        ),
                    )
                    .clicked()
                    {
                        action_revert = true;
                    }
                    if h.button(
                        egui::RichText::new("[!] Factory Reset (Keep Vault)")
                            .strong()
                            .color(c32(251, 113, 133, 255)),
                    )
                    .clicked()
                    {
                        action_factory = true;
                    }
                    if h.button("Continue Normally").clicked() {
                        action_continue = true;
                    }
                });
            });
        if action_revert {
            ui.show_startup_recovery_modal = false;
            actions::revert_settings_live(platform, agent_bridge, state, ui, fs_cmd, now);
        } else if action_factory {
            ui.show_startup_recovery_modal = false;
            ui.factory_reset_wipe_vault = false;
            ui.show_factory_reset_modal = true;
        } else if !open || action_continue {
            ui.show_startup_recovery_modal = false;
        }
    }

    // ■ VEXPL 3D VOXEL UPDATE CENTER (Windows Setup .exe + Linux .deb / .AppImage · SHA-256 Verified)
    if ui.show_update_modal {
        ctx.request_repaint();
        let mut open = true;
        let t = now as f32;
        let cyan = c32(125, 211, 252, 255);
        let mint = c32(127, 227, 181, 255);
        let gold = c32(251, 191, 36, 255);
        let cfg_dir = platform.0.config_dir();

        let mut trigger_check = false;
        let mut trigger_download = false;
        let mut launch_file: Option<PathBuf> = None;

        egui::Window::new("VEXPL Update Center")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(580.0)
            .max_width(580.0)
            .show(ctx, |w| {
                let inner_w = w.available_width().clamp(500.0, 564.0).floor();
                w.set_width(inner_w);
                w.set_max_width(inner_w);

                // 1. In-Theme 3D Voxel & Optical Glass Pipe Stage (matches Onboarding & 3D Viewport)
                let is_newer = ui.update_info.as_ref().is_some_and(|i| i.is_newer);
                let is_ahead = ui.update_info.as_ref().is_some_and(|i| {
                    crate::updater::parse_semver(crate::updater::CURRENT_VERSION)
                        > crate::updater::parse_semver(&i.version)
                });
                let latest_ver = ui
                    .update_info
                    .as_ref()
                    .map(|i| i.version.clone())
                    .unwrap_or_else(|| crate::updater::CURRENT_VERSION.to_string());

                let (stage_rect, stage_resp) = w.allocate_exact_size(
                    egui::vec2(inner_w, 168.0),
                    egui::Sense::click_and_drag(),
                );
                let orbit_id = egui::Id::new("vexpl_update_3d_orbit");
                let (mut user_yaw, mut user_pitch): (f32, f32) =
                    ctx.data_mut(|d| d.get_temp(orbit_id).unwrap_or((0.0_f32, 0.0_f32)));
                if stage_resp.dragged() {
                    let delta = stage_resp.drag_delta();
                    user_yaw += delta.x * 0.012;
                    user_pitch = (user_pitch + delta.y * 0.010).clamp(-0.55, 0.55);
                    ctx.data_mut(|d| d.insert_temp(orbit_id, (user_yaw, user_pitch)));
                } else if stage_resp.double_clicked() {
                    user_yaw = 0.0;
                    user_pitch = 0.0;
                    ctx.data_mut(|d| d.insert_temp(orbit_id, (0.0_f32, 0.0_f32)));
                }

                let p = w.painter_at(stage_rect);

                // Dark-studio 3D viewport backdrop + crisp border
                let stage_stroke = if ui.update_downloading {
                    mint
                } else if is_newer {
                    let pulse = 0.5 + 0.5 * (t * 3.0).sin();
                    c32(127, 227, 181, (150.0 + pulse * 95.0) as u8)
                } else {
                    c32(56, 189, 248, 135)
                };
                p.rect_filled(stage_rect, egui::CornerRadius::ZERO, c32(7, 11, 19, 250));
                p.rect_stroke(
                    stage_rect,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(1.2_f32, stage_stroke),
                    egui::StrokeKind::Inside,
                );

                // Subtle 3D perspective studio grid floor (matches VEXPL 3D scene floor)
                let horizon_y = stage_rect.top() + 86.0;
                let floor_bot = stage_rect.bottom() - 2.0;
                let cx = stage_rect.center().x;
                for row_i in 0..=4 {
                    let frac = (row_i as f32 / 4.0).powf(1.45);
                    let gy = horizon_y + (floor_bot - horizon_y) * frac;
                    let a = (14.0 + frac * 24.0) as u8;
                    p.line_segment(
                        [
                            egui::pos2(stage_rect.left() + 2.0, gy),
                            egui::pos2(stage_rect.right() - 2.0, gy),
                        ],
                        egui::Stroke::new(1.0_f32, c32(56, 189, 248, a)),
                    );
                }
                for col_i in -6..=6 {
                    let fc = col_i as f32;
                    let top_x = cx + fc * 26.0;
                    let bot_x = cx + fc * 68.0;
                    p.line_segment(
                        [egui::pos2(top_x, horizon_y), egui::pos2(bot_x, floor_bot)],
                        egui::Stroke::new(1.0_f32, c32(56, 189, 248, 22)),
                    );
                }

                // Top studio header inside the 3D stage (matches onboarding bar)
                p.text(
                    egui::pos2(stage_rect.left() + 12.0, stage_rect.top() + 15.0),
                    egui::Align2::LEFT_CENTER,
                    "VEXPL // RELEASE STAGE",
                    egui::FontId::monospace(10.0),
                    c32(148, 163, 184, 235),
                );
                let (status_txt, status_col) = if ui.update_downloading {
                    ("■ DOWNLOADING & VERIFYING", mint)
                } else if ui.update_checking {
                    ("■ CHECKING RELEASES…", cyan)
                } else if is_newer {
                    ("■ UPDATE AVAILABLE", mint)
                } else if is_ahead {
                    ("■ NEWER LOCAL BUILD", cyan)
                } else if ui.update_info.is_some() {
                    ("■ UP TO DATE", mint)
                } else {
                    ("■ GITHUB RELEASES", cyan)
                };
                p.text(
                    egui::pos2(stage_rect.right() - 12.0, stage_rect.top() + 15.0),
                    egui::Align2::RIGHT_CENTER,
                    status_txt,
                    egui::FontId::monospace(10.0),
                    status_col,
                );

                // Helper: Real 3D perspective-projected 6-sided VEXPL voxel cube
                let paint_3d_voxel = |center: egui::Pos2,
                                      half: f32,
                                      yaw: f32,
                                      pitch: f32,
                                      edge_rgb: (u8, u8, u8),
                                      fill_rgb: (u8, u8, u8),
                                      bright_boost: f32| {
                    let (sy, cy_a) = yaw.sin_cos();
                    let (sp, cp) = pitch.sin_cos();
                    let rot = |v: [f32; 3]| -> [f32; 3] {
                        let x1 = v[0] * cy_a + v[2] * sy;
                        let z1 = -v[0] * sy + v[2] * cy_a;
                        let y2 = v[1] * cp - z1 * sp;
                        let z2 = v[1] * sp + z1 * cp;
                        [x1, y2, z2]
                    };
                    let cam_d = 4.4_f32;
                    let proj = |v: [f32; 3]| -> egui::Pos2 {
                        let s = half * (cam_d / (cam_d - v[2]));
                        egui::pos2(center.x + v[0] * s, center.y - v[1] * s)
                    };

                    // Ground shadow plate on studio floor (cleanly beneath rotated corners)
                    let shadow_y = center.y + half * 1.56;
                    let shadow_w = half * 1.15;
                    let shadow_h = half * 0.22;
                    p.rect_filled(
                        egui::Rect::from_center_size(
                            egui::pos2(center.x, shadow_y),
                            egui::vec2(shadow_w * 2.0, shadow_h * 2.0),
                        ),
                        egui::CornerRadius::ZERO,
                        c32(2, 6, 12, 130),
                    );
                    p.rect_stroke(
                        egui::Rect::from_center_size(
                            egui::pos2(center.x, shadow_y),
                            egui::vec2(shadow_w * 2.0, shadow_h * 2.0),
                        ),
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(
                            1.0_f32,
                            c32(edge_rgb.0, edge_rgb.1, edge_rgb.2, (45.0 + bright_boost * 45.0) as u8),
                        ),
                        egui::StrokeKind::Inside,
                    );

                    let verts_raw: [[f32; 3]; 8] = [
                        [-1.0, -1.0, -1.0],
                        [1.0, -1.0, -1.0],
                        [1.0, 1.0, -1.0],
                        [-1.0, 1.0, -1.0],
                        [-1.0, -1.0, 1.0],
                        [1.0, -1.0, 1.0],
                        [1.0, 1.0, 1.0],
                        [-1.0, 1.0, 1.0],
                    ];
                    let vr: [[f32; 3]; 8] = std::array::from_fn(|i| rot(verts_raw[i]));
                    let vs: [egui::Pos2; 8] = std::array::from_fn(|i| proj(vr[i]));

                    // 6 faces: (indices in quad order, outward normal)
                    let faces: [([usize; 4], [f32; 3]); 6] = [
                        ([4, 5, 6, 7], [0.0, 0.0, 1.0]),   // Front (+Z)
                        ([1, 0, 3, 2], [0.0, 0.0, -1.0]),  // Back (-Z)
                        ([3, 2, 6, 7], [0.0, 1.0, 0.0]),   // Top (+Y)
                        ([0, 1, 5, 4], [0.0, -1.0, 0.0]),  // Bottom (-Y)
                        ([5, 1, 2, 6], [1.0, 0.0, 0.0]),   // Right (+X)
                        ([0, 4, 7, 3], [-1.0, 0.0, 0.0]),  // Left (-X)
                    ];
                    let light = [0.38_f32, 0.72_f32, 0.58_f32];

                    let mut visible: Vec<(f32, [usize; 4], f32)> = Vec::with_capacity(6);
                    for (idx, n_raw) in faces {
                        let n = rot(n_raw);
                        let fc = [
                            (vr[idx[0]][0] + vr[idx[1]][0] + vr[idx[2]][0] + vr[idx[3]][0]) * 0.25,
                            (vr[idx[0]][1] + vr[idx[1]][1] + vr[idx[2]][1] + vr[idx[3]][1]) * 0.25,
                            (vr[idx[0]][2] + vr[idx[1]][2] + vr[idx[2]][2] + vr[idx[3]][2]) * 0.25,
                        ];
                        // Perspective view ray from camera (0, 0, cam_d) to face center
                        let view_dot = fc[0] * n[0] + fc[1] * n[1] + (fc[2] - cam_d) * n[2];
                        if view_dot < 0.0 {
                            let ndotl = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2])
                                .clamp(0.0, 1.0);
                            visible.push((fc[2], idx, ndotl));
                        }
                    }
                    visible.sort_by(|a, b| a.0.total_cmp(&b.0));

                    for (_, idx, ndotl) in visible {
                        let pts = vec![vs[idx[0]], vs[idx[1]], vs[idx[2]], vs[idx[3]]];
                        let shade = 0.55 + ndotl * 0.75 + bright_boost * 0.22;
                        let fr = ((fill_rgb.0 as f32) * shade).clamp(0.0, 255.0) as u8;
                        let fg = ((fill_rgb.1 as f32) * shade).clamp(0.0, 255.0) as u8;
                        let fb = ((fill_rgb.2 as f32) * shade).clamp(0.0, 255.0) as u8;
                        let edge_a = (155.0 + ndotl * 75.0 + bright_boost * 25.0).min(255.0) as u8;
                        p.add(egui::Shape::convex_polygon(
                            pts,
                            c32(fr, fg, fb, 244),
                            egui::Stroke::new(
                                1.35_f32,
                                c32(edge_rgb.0, edge_rgb.1, edge_rgb.2, edge_a),
                            ),
                        ));

                        // Projected VEXPL face panel micro-bars (header strip + 2 file rows in 3D!)
                        let bilerp = |u: f32, v: f32| -> egui::Pos2 {
                            let p0 = vs[idx[0]];
                            let p1 = vs[idx[1]];
                            let p2 = vs[idx[2]];
                            let p3 = vs[idx[3]];
                            let bot_x = p0.x + (p1.x - p0.x) * u;
                            let bot_y = p0.y + (p1.y - p0.y) * u;
                            let top_x = p3.x + (p2.x - p3.x) * u;
                            let top_y = p3.y + (p2.y - p3.y) * u;
                            egui::pos2(bot_x + (top_x - bot_x) * v, bot_y + (top_y - bot_y) * v)
                        };
                        let line_col = c32(
                            edge_rgb.0,
                            edge_rgb.1,
                            edge_rgb.2,
                            (65.0 + ndotl * 65.0) as u8,
                        );
                        // Header rule near top of each face
                        p.line_segment(
                            [bilerp(0.14, 0.78), bilerp(0.86, 0.78)],
                            egui::Stroke::new(1.4_f32, line_col),
                        );
                        // Two miniature content rows
                        p.line_segment(
                            [bilerp(0.14, 0.54), bilerp(0.72, 0.54)],
                            egui::Stroke::new(
                                1.0_f32,
                                c32(edge_rgb.0, edge_rgb.1, edge_rgb.2, (42.0 + ndotl * 45.0) as u8),
                            ),
                        );
                        p.line_segment(
                            [bilerp(0.14, 0.34), bilerp(0.58, 0.34)],
                            egui::Stroke::new(
                                1.0_f32,
                                c32(edge_rgb.0, edge_rgb.1, edge_rgb.2, (36.0 + ndotl * 40.0) as u8),
                            ),
                        );
                    }
                };

                // Geometry for Left (Installed) & Right (Latest) 3D Voxels + Optical Glass Pipe
                let voxel_y = stage_rect.top() + 80.0;
                let voxel_dx = (inner_w * 0.27).clamp(132.0, 156.0);
                let left_pos = egui::pos2(cx - voxel_dx, voxel_y);
                let right_pos = egui::pos2(cx + voxel_dx, voxel_y);

                // Machined Optical Glass Pipe connecting the two 3D Voxels (same style as Onboarding!)
                let pipe_l = left_pos.x + 36.0;
                let pipe_r = right_pos.x - 36.0;
                let flange_w = 7.0_f32;
                let tube_l = pipe_l + flange_w;
                let tube_r = pipe_r - flange_w;
                let tube_top = voxel_y - 6.0;
                let tube_bot = voxel_y + 6.0;
                let tube_rect = egui::Rect::from_min_max(
                    egui::pos2(tube_l, tube_top),
                    egui::pos2(tube_r, tube_bot),
                );
                let pipe_active = is_newer || ui.update_downloading || ui.update_checking;
                p.rect_filled(tube_rect, egui::CornerRadius::ZERO, c32(12, 30, 38, 190));
                p.line_segment(
                    [egui::pos2(tube_l, voxel_y), egui::pos2(tube_r, voxel_y)],
                    egui::Stroke::new(
                        1.4_f32,
                        if pipe_active {
                            c32(127, 227, 181, 115)
                        } else {
                            c32(125, 211, 252, 75)
                        },
                    ),
                );

                // Gliding optical glass rings inside the pipe (faster during download/update)
                let ring_speed = if ui.update_downloading {
                    0.55_f32
                } else if is_newer {
                    0.30_f32
                } else {
                    0.16_f32
                };
                let inner_span = (tube_r - tube_l - 10.0).max(1.0);
                for i in 0..4 {
                    let u = (t * ring_speed + i as f32 / 4.0).fract();
                    let rx = tube_l + 5.0 + u * inner_span;
                    let fade = (u * 7.0).min(1.0).min(((1.0 - u) * 7.0).min(1.0));
                    let (rr, rg, rb) = if pipe_active && i % 2 == 0 {
                        (127, 227, 181)
                    } else {
                        (125, 211, 252)
                    };
                    let halo = egui::Rect::from_min_max(
                        egui::pos2((rx - 9.0).max(tube_l), tube_top + 1.0),
                        egui::pos2((rx + 9.0).min(tube_r), tube_bot - 1.0),
                    );
                    p.rect_filled(
                        halo,
                        egui::CornerRadius::ZERO,
                        c32(rr, rg, rb, (46.0 * fade) as u8),
                    );
                    let core = egui::Rect::from_min_max(
                        egui::pos2((rx - 1.5).max(tube_l), tube_top + 2.0),
                        egui::pos2((rx + 1.5).min(tube_r), tube_bot - 2.0),
                    );
                    p.rect_filled(
                        core,
                        egui::CornerRadius::ZERO,
                        c32(236, 253, 250, (230.0 * fade) as u8),
                    );
                }
                // Glass walls + upper specular highlight
                p.line_segment(
                    [egui::pos2(tube_l, tube_top), egui::pos2(tube_r, tube_top)],
                    egui::Stroke::new(1.0_f32, c32(127, 227, 181, 155)),
                );
                p.line_segment(
                    [egui::pos2(tube_l, tube_bot), egui::pos2(tube_r, tube_bot)],
                    egui::Stroke::new(1.0_f32, c32(125, 211, 252, 120)),
                );
                p.line_segment(
                    [
                        egui::pos2(tube_l + 2.0, tube_top + 2.2),
                        egui::pos2(tube_r - 2.0, tube_top + 2.2),
                    ],
                    egui::Stroke::new(1.0_f32, c32(239, 247, 255, 78)),
                );
                // Machined dark-chrome docking flanges + gaskets
                for is_left in [true, false] {
                    let fx0 = if is_left { pipe_l } else { pipe_r - flange_w };
                    let fl = egui::Rect::from_min_max(
                        egui::pos2(fx0, voxel_y - 9.0),
                        egui::pos2(fx0 + flange_w, voxel_y + 9.0),
                    );
                    p.rect_filled(fl, egui::CornerRadius::ZERO, c32(24, 35, 52, 250));
                    p.rect_stroke(
                        fl,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0_f32, c32(125, 211, 252, 120)),
                        egui::StrokeKind::Inside,
                    );
                    let gx = if is_left { fx0 + flange_w } else { fx0 - 2.0 };
                    p.rect_filled(
                        egui::Rect::from_min_max(
                            egui::pos2(gx, tube_top - 1.0),
                            egui::pos2(gx + 2.0, tube_bot + 1.0),
                        ),
                        egui::CornerRadius::ZERO,
                        if pipe_active { mint } else { cyan },
                    );
                }

                // Render the two live-rotating 3D 6-sided Voxels
                let spin_l = t * 0.42 + user_yaw;
                let spin_r = if ui.update_downloading || ui.update_checking {
                    t * 1.15 + user_yaw
                } else {
                    t * 0.55 + 0.65 + user_yaw
                };
                let pitch = 0.34 + 0.06 * (t * 0.7).sin() + user_pitch;
                let bob = (t * 1.4).sin() * 2.2;

                // Left 3D Voxel: Currently Installed Build
                paint_3d_voxel(
                    egui::pos2(left_pos.x, left_pos.y + bob),
                    24.0,
                    spin_l,
                    pitch,
                    (125, 211, 252),
                    (18, 30, 48),
                    0.0,
                );
                // Right 3D Voxel: Latest Release Build (mint-lit when update available)
                let (r_edge, r_fill, r_boost, r_half) = if is_newer || ui.update_downloading {
                    ((127, 227, 181), (16, 46, 40), 0.75, 27.5)
                } else {
                    ((125, 211, 252), (18, 36, 52), 0.15, 24.5)
                };
                paint_3d_voxel(
                    egui::pos2(right_pos.x, right_pos.y - bob),
                    r_half,
                    spin_r,
                    pitch,
                    r_edge,
                    r_fill,
                    r_boost,
                );

                // Crisp version plates anchored cleanly under each 3D Voxel
                let plate_y = stage_rect.bottom() - 22.0;
                let plate_w = 186.0_f32;
                let cur_plate = egui::Rect::from_center_size(
                    egui::pos2(left_pos.x, plate_y),
                    egui::vec2(plate_w, 24.0),
                );
                let new_plate = egui::Rect::from_center_size(
                    egui::pos2(right_pos.x, plate_y),
                    egui::vec2(plate_w, 24.0),
                );
                p.rect_filled(cur_plate, egui::CornerRadius::ZERO, c32(12, 19, 34, 240));
                p.rect_stroke(
                    cur_plate,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(1.0_f32, c32(100, 116, 139, 190)),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    cur_plate.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("INSTALLED  v{}", crate::updater::CURRENT_VERSION),
                    egui::FontId::monospace(10.0),
                    c32(203, 213, 225, 255),
                );

                p.rect_filled(
                    new_plate,
                    egui::CornerRadius::ZERO,
                    if is_newer {
                        c32(12, 42, 34, 245)
                    } else {
                        c32(12, 24, 38, 240)
                    },
                );
                p.rect_stroke(
                    new_plate,
                    egui::CornerRadius::ZERO,
                    egui::Stroke::new(1.2_f32, if is_newer { mint } else { cyan }),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    new_plate.center(),
                    egui::Align2::CENTER_CENTER,
                    if ui.update_checking {
                        "CHECKING…".to_string()
                    } else {
                        format!("LATEST  v{latest_ver}")
                    },
                    egui::FontId::monospace(10.2),
                    if is_newer { mint } else { cyan },
                );

                // Subtle center micro-hint on the studio floor
                p.text(
                    egui::pos2(cx, plate_y),
                    egui::Align2::CENTER_CENTER,
                    "DRAG TO ORBIT",
                    egui::FontId::monospace(8.5),
                    c32(100, 116, 139, 175),
                );

                w.add_space(8.0);

                // Activity bar when checking or downloading
                if ui.update_checking || ui.update_downloading {
                    let (bar_r, _) =
                        w.allocate_exact_size(egui::vec2(inner_w, 8.0), egui::Sense::hover());
                    let bp = w.painter_at(bar_r);
                    bp.rect_filled(bar_r, egui::CornerRadius::ZERO, c32(14, 26, 40, 235));
                    let beam_w = 120.0_f32;
                    let u = (t * 0.9) % 1.0;
                    let bx = bar_r.left() + (bar_r.width() + beam_w) * u - beam_w;
                    let seg = egui::Rect::from_min_max(
                        egui::pos2(bx.max(bar_r.left()), bar_r.top() + 2.0),
                        egui::pos2((bx + beam_w).min(bar_r.right()), bar_r.bottom() - 2.0),
                    );
                    if seg.width() > 1.0 {
                        bp.rect_filled(
                            seg,
                            egui::CornerRadius::ZERO,
                            if ui.update_downloading { mint } else { cyan },
                        );
                    }
                    w.label(
                        egui::RichText::new(if ui.update_downloading {
                            "Downloading installer and verifying SHA-256 checksum…"
                        } else {
                            "Checking GitHub Releases…"
                        })
                        .monospace()
                        .size(9.8)
                        .color(cyan),
                    );
                    w.add_space(4.0);
                }

                if let Some(ref err) = ui.update_error {
                    egui::Frame::NONE
                        .fill(c32(69, 10, 10, 220))
                        .stroke(egui::Stroke::new(1.0_f32, c32(251, 113, 133, 210)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(w, |eb| {
                            eb.label(
                                egui::RichText::new(format!("[!] {err}"))
                                    .size(10.2)
                                    .color(c32(254, 202, 202, 255)),
                            );
                        });
                    w.add_space(5.0);
                }

                // 2. Prominent Centered Primary Action CTA (right below 3D Stage — never clipped, never downgrades)
                if !ui.update_checking && !ui.update_downloading && ui.update_downloaded.is_none() {
                    if let Some(ref info) = ui.update_info.clone() {
                        if let Some(ref asset) = info.recommended_asset {
                            if !is_ahead {
                            let mb = (asset.size as f64) / (1024.0 * 1024.0);
                            let cta_lbl = if info.is_newer {
                                format!(
                                    "▸ DOWNLOAD & VERIFY v{}  ({} · {:.1} MB)",
                                    info.version, asset.name, mb
                                )
                            } else {
                                format!(
                                    "↓ Re-Download Verified Installer  ({} · {:.1} MB)",
                                    asset.name, mb
                                )
                            };
                            let cta = egui::Button::new(
                                egui::RichText::new(cta_lbl)
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(if info.is_newer {
                                        c32(8, 22, 18, 255)
                                    } else {
                                        cyan
                                    }),
                            )
                            .fill(if info.is_newer {
                                mint
                            } else {
                                c32(15, 28, 46, 235)
                            })
                            .stroke(egui::Stroke::new(
                                1.2_f32,
                                if info.is_newer { mint } else { cyan },
                            ))
                            .corner_radius(egui::CornerRadius::ZERO)
                            .min_size(egui::vec2(inner_w, 34.0));
                            if w.add(cta).clicked() {
                                trigger_download = true;
                            }
                            w.add_space(6.0);
                            }
                        } else if info.is_newer {
                            egui::Frame::NONE
                                .fill(c32(55, 36, 12, 220))
                                .stroke(egui::Stroke::new(1.0_f32, gold))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(w, |nb| {
                                    nb.set_width((inner_w - 22.0).max(240.0));
                                    nb.add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "Release v{} is live, and the package for your OS is still uploading — click ↻ Check Now in a moment or open GitHub.",
                                                info.version
                                            ))
                                            .size(10.2)
                                            .color(c32(254, 243, 199, 255)),
                                        )
                                        .wrap(),
                                    );
                                });
                            w.add_space(6.0);
                        }
                    }
                }

                // 3. Cryptographic SHA-256 Verified Download Card (when downloaded!)
                if let Some((ref dl_path, verified, ref sha_hex)) = ui.update_downloaded.clone() {
                    let fname = dl_path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let short_sha = if sha_hex.len() >= 16 {
                        format!("{}…{}", &sha_hex[..8], &sha_hex[sha_hex.len() - 8..])
                    } else {
                        sha_hex.clone()
                    };
                    egui::Frame::NONE
                        .fill(c32(12, 42, 34, 235))
                        .stroke(egui::Stroke::new(1.2_f32, mint))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(w, |vb| {
                            vb.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(if verified {
                                        "■ SHA-256 VERIFIED"
                                    } else {
                                        "■ DOWNLOAD READY"
                                    })
                                    .monospace()
                                    .strong()
                                    .size(10.5)
                                    .color(mint),
                                );
                                h.label(
                                    egui::RichText::new(format!("· {fname}  ({short_sha})"))
                                        .monospace()
                                        .size(9.6)
                                        .color(c32(203, 213, 225, 240)),
                                )
                                .on_hover_text(format!("Full SHA-256: {sha_hex}"));
                            });
                            vb.add_space(5.0);
                            vb.horizontal_wrapped(|act| {
                                let install_lbl = if cfg!(windows) {
                                    "▸ Launch Verified Setup & Upgrade Now"
                                } else if std::env::var_os("APPIMAGE").is_some() {
                                    "▸ Upgrade AppImage & Relaunch"
                                } else {
                                    "▸ Open Terminal to Install .deb"
                                };
                                if act
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(install_lbl)
                                                .strong()
                                                .size(10.8)
                                                .color(c32(10, 22, 18, 255)),
                                        )
                                        .fill(mint)
                                        .corner_radius(egui::CornerRadius::ZERO),
                                    )
                                    .clicked()
                                {
                                    launch_file = Some(dl_path.clone());
                                }
                                if !cfg!(windows) {
                                    if act.small_button("Copy apt command").clicked() {
                                        let cmd_txt = format!(
                                            "sudo apt install -y '{}'",
                                            dl_path.display()
                                        );
                                        ctx.copy_text(cmd_txt);
                                        state.status_toast = Some((
                                            "Copied apt install command to clipboard".to_string(),
                                            now,
                                            false,
                                        ));
                                    }
                                }
                            });
                        });
                    w.add_space(6.0);
                }

                // 3. Styled Release Notes Terminal Feed
                if let Some(ref info) = ui.update_info.clone() {
                    w.horizontal(|h| {
                        h.label(
                            egui::RichText::new(format!("RELEASE NOTES · {}", info.tag_name))
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(cyan),
                        );
                        if let Some(ref asset) = info.recommended_asset {
                            let mb = (asset.size as f64) / (1024.0 * 1024.0);
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                r.label(
                                    egui::RichText::new(format!(
                                        "{} ({:.1} MB)",
                                        asset.name, mb
                                    ))
                                    .monospace()
                                    .size(9.3)
                                    .color(c32(148, 163, 184, 240)),
                                );
                            });
                        }
                    });
                    w.add_space(3.0);
                    egui::Frame::NONE
                        .fill(c32(8, 13, 24, 235))
                        .stroke(egui::Stroke::new(1.0_f32, c32(51, 65, 85, 200)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::same(8))
                        .show(w, |box_ui| {
                            box_ui.set_width((inner_w - 18.0).max(240.0));
                            egui::ScrollArea::vertical()
                                .id_salt("update_notes_scroll")
                                .max_width((inner_w - 22.0).max(240.0))
                                .max_height(155.0)
                                .auto_shrink([false, false])
                                .show(box_ui, |sc| {
                                    sc.set_width((inner_w - 34.0).max(220.0));
                                    let notes = if info.notes.trim().is_empty() {
                                        "No release notes attached."
                                    } else {
                                        info.notes.as_str()
                                    };
                                    for line in notes.lines().take(120) {
                                        let tr = line.trim();
                                        if tr.is_empty() || tr == "---" {
                                            sc.add_space(3.0);
                                        } else if tr.starts_with('#') {
                                            let clean = tr
                                                .trim_start_matches('#')
                                                .trim()
                                                .replace('`', "")
                                                .replace("**", "");
                                            sc.add(
                                                egui::Label::new(
                                                    egui::RichText::new(clean)
                                                        .monospace()
                                                        .strong()
                                                        .size(10.5)
                                                        .color(cyan),
                                                )
                                                .wrap(),
                                            );
                                        } else if let Some(b) =
                                            tr.strip_prefix("- ").or_else(|| tr.strip_prefix("* "))
                                        {
                                            let clean_b = b.replace("**", "").replace('`', "");
                                            sc.add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!("• {clean_b}"))
                                                        .size(10.3)
                                                        .color(c32(226, 232, 240, 255)),
                                                )
                                                .wrap(),
                                            );
                                        } else {
                                            let clean_t = tr.replace("**", "").replace('`', "");
                                            sc.add(
                                                egui::Label::new(
                                                    egui::RichText::new(clean_t)
                                                        .size(10.2)
                                                        .color(c32(148, 163, 184, 245)),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    }
                                });
                        });
                }

                w.add_space(8.0);
                w.separator();
                w.add_space(4.0);

                // 4. Footer Controls: Auto-check toggle + Check Now + GitHub (clean horizontal layout, zero clipping!)
                w.horizontal(|foot| {
                    if foot
                        .checkbox(&mut ui.auto_check_updates, "Auto-check on startup")
                        .on_hover_text(
                            "Performs one lightweight read-only check against GitHub Releases after launch (saved in vexpl.conf)",
                        )
                        .changed()
                    {
                        ui.persist_full_state(&cfg_dir, state);
                    }
                    foot.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        let web_url = ui
                            .update_info
                            .as_ref()
                            .map(|i| i.html_url.clone())
                            .unwrap_or_else(|| crate::updater::RELEASES_WEB_URL.to_string());
                        if r.button("GitHub").clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(web_url));
                        }
                        if r.add_enabled(!ui.update_checking, egui::Button::new("↻ Check Now"))
                            .clicked()
                        {
                            trigger_check = true;
                        }
                    });
                });
            });

        if trigger_check {
            ui.update_downloaded = None;
            ui.trigger_update_check();
        }
        if trigger_download {
            ui.trigger_update_download(cfg_dir);
        }
        if let Some(path) = launch_file {
            match crate::updater::launch_downloaded_update(&path) {
                Ok((msg, should_exit)) => {
                    state.status_toast = Some((msg.clone(), now, false));
                    ui.push_notification(msg, false);
                    if should_exit {
                        ui.request_app_exit = true;
                    }
                }
                Err(err) => {
                    ui.update_error = Some(err);
                }
            }
        }
        ui.show_update_modal = open;
    }

    chosen_root
}

