use super::*;
use crate::terminal_runner::TerminalLineKind;

pub(super) fn render_terminal_drawer_tab(
    panel: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    active_folder: &Path,
    workspace_root: &Path,
    now: f64,
) {
    ui.terminal.refresh_detected_commands(active_folder, workspace_root);
    let cwd = ui.terminal.effective_cwd(active_folder);

    // 1. Header card: Active working directory + Sync toggle + Stop/Copy/Clear
    egui::Frame::NONE
        .fill(c32(10, 18, 30, 225))
        .stroke(egui::Stroke::new(
            1.0_f32,
            if ui.terminal.is_running() {
                c32(52, 211, 153, 180)
            } else {
                c32(56, 189, 248, 95)
            },
        ))
        .inner_margin(egui::Margin::same(8))
        .show(panel, |hdr| {
            hdr.horizontal(|h| {
                h.label(
                    egui::RichText::new(if ui.terminal.is_running() {
                        "● RUNNING"
                    } else {
                        "SHELL"
                    })
                    .monospace()
                    .strong()
                    .size(9.8)
                    .color(if ui.terminal.is_running() {
                        c32(52, 211, 153, 255)
                    } else {
                        c32(56, 189, 248, 255)
                    }),
                );
                let cwd_short = truncate_str(&cwd.to_string_lossy(), 32);
                h.label(
                    egui::RichText::new(cwd_short)
                        .monospace()
                        .size(9.4)
                        .color(c32(203, 213, 225, 255)),
                )
                .on_hover_text(cwd.to_string_lossy().as_ref());

                h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                    if r.small_button("Clear")
                        .on_hover_text("Clear terminal output")
                        .clicked()
                    {
                        ui.terminal.clear();
                    }
                    if !ui.terminal.lines.is_empty()
                        && r.small_button("Copy")
                            .on_hover_text("Copy all terminal output to clipboard")
                            .clicked()
                    {
                        ctx.copy_text(ui.terminal.all_text());
                        state.status_toast =
                            Some(("Copied terminal output to clipboard".into(), now, false));
                    }
                    if ui.terminal.is_running() {
                        let stop_btn = egui::Button::new(
                            egui::RichText::new("× Stop")
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(254, 202, 202, 255)),
                        )
                        .fill(c32(127, 29, 29, 200))
                        .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 210)));
                        if r.add(stop_btn)
                            .on_hover_text("Terminate running command")
                            .clicked()
                        {
                            ui.terminal.stop_running();
                        }
                    }
                });
            });
            hdr.add_space(3.0);
            hdr.horizontal(|h| {
                h.checkbox(&mut ui.terminal.sync_cwd_to_voxel, "Follow Focused 3D Voxel");
                if !ui.terminal.sync_cwd_to_voxel
                    && h.small_button("Snap to Voxel").clicked()
                {
                    ui.terminal.sync_cwd_to_voxel = true;
                    ui.terminal.custom_cwd = None;
                }
            });
        });

    panel.add_space(5.0);

    // 2. Auto-detected Project Script Quick-Run Chips
    if !ui.terminal.detected_commands.is_empty() {
        panel.label(
            egui::RichText::new("QUICK RUN IN FOCUSED FOLDER")
                .monospace()
                .strong()
                .size(8.8)
                .color(c32(148, 163, 184, 230)),
        );
        panel.add_space(2.0);
        let cmds = ui.terminal.detected_commands.clone();
        let mut launch_cmd: Option<(String, PathBuf)> = None;
        panel.horizontal_wrapped(|row| {
            row.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for dc in &cmds {
                let target_cwd = dc.cwd.clone().unwrap_or_else(|| cwd.clone());
                let chip = egui::Button::new(
                    egui::RichText::new(format!("[{}] {}", dc.badge, dc.label))
                        .monospace()
                        .size(9.3)
                        .color(c32(dc.rgb[0], dc.rgb[1], dc.rgb[2], 255)),
                )
                .fill(c32(15, 23, 38, 220))
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    c32(dc.rgb[0], dc.rgb[1], dc.rgb[2], 105),
                ));
                if row
                    .add(chip)
                    .on_hover_text(format!("Run `{}` in {}", dc.command, target_cwd.display()))
                    .clicked()
                {
                    launch_cmd = Some((dc.command.clone(), target_cwd));
                }
            }
        });
        if let Some((c, dir)) = launch_cmd {
            ui.terminal.run_command(&c, &dir);
        }
        panel.add_space(5.0);
    }

    // 3. Command Input Bar (Enter to run, Up/Down for history)
    let mut submit_input = false;
    panel.horizontal(|row| {
        row.label(
            egui::RichText::new("$")
                .monospace()
                .strong()
                .size(11.5)
                .color(c32(127, 227, 181, 255)),
        );
        let edit_w = (row.available_width() - 56.0).max(120.0);
        let resp = row.add(
            egui::TextEdit::singleline(&mut ui.terminal.input)
                .desired_width(edit_w)
                .font(egui::TextStyle::Monospace)
                .hint_text(if cfg!(windows) {
                    "Run PowerShell command in focused folder…"
                } else {
                    "Run shell command in focused folder…"
                }),
        );
        if ui.request_focus_terminal {
            resp.request_focus();
            ui.request_focus_terminal = false;
        }
        if resp.has_focus() {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !ui.terminal.history.is_empty() {
                let next_idx = match ui.terminal.history_idx {
                    None => ui.terminal.history.len() - 1,
                    Some(0) => 0,
                    Some(k) => k - 1,
                };
                ui.terminal.history_idx = Some(next_idx);
                ui.terminal.input = ui.terminal.history[next_idx].clone();
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                if let Some(k) = ui.terminal.history_idx {
                    if k + 1 < ui.terminal.history.len() {
                        ui.terminal.history_idx = Some(k + 1);
                        ui.terminal.input = ui.terminal.history[k + 1].clone();
                    } else {
                        ui.terminal.history_idx = None;
                        ui.terminal.input.clear();
                    }
                }
            }
        }
        if resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            submit_input = true;
            resp.request_focus();
        }
        let run_btn = egui::Button::new(
            egui::RichText::new("Run")
                .monospace()
                .strong()
                .size(10.0)
                .color(c32(8, 18, 26, 255)),
        )
        .fill(c32(127, 227, 181, 240));
        if row.add(run_btn).clicked() {
            submit_input = true;
        }
    });
    if submit_input {
        let cmd = ui.terminal.input.trim().to_string();
        if !cmd.is_empty() {
            ui.terminal.input.clear();
            ui.terminal.run_command(&cmd, &cwd);
        }
    }

    panel.add_space(5.0);

    // 4. Streaming Monospace Output Viewport
    let avail_h = panel.available_height().max(180.0);
    egui::Frame::NONE
        .fill(c32(6, 10, 18, 245))
        .stroke(egui::Stroke::new(1.0_f32, c32(51, 65, 85, 165)))
        .inner_margin(egui::Margin::same(6))
        .show(panel, |out_frame| {
            let stick = ui.terminal.scroll_to_bottom;
            egui::ScrollArea::both()
                .id_salt("embedded_terminal_output")
                .max_height((avail_h - 14.0).max(160.0))
                .auto_shrink([false, false])
                .stick_to_bottom(stick)
                .show(out_frame, |sc| {
                    if ui.terminal.lines.is_empty() {
                        sc.label(
                            egui::RichText::new(
                                "Ready. Click any Quick Run button above or enter a command.\nWorking directory automatically tracks your focused 3D voxel.",
                            )
                            .monospace()
                            .size(9.8)
                            .color(c32(100, 116, 139, 255)),
                        );
                    } else {
                        for line in &ui.terminal.lines {
                            let col = match line.kind {
                                TerminalLineKind::Command => c32(127, 227, 181, 255),
                                TerminalLineKind::Stdout => c32(226, 232, 240, 255),
                                TerminalLineKind::Stderr => c32(252, 165, 165, 255),
                                TerminalLineKind::SystemOk => c32(52, 211, 153, 240),
                                TerminalLineKind::SystemErr => c32(248, 113, 113, 255),
                            };
                            sc.label(
                                egui::RichText::new(&line.text)
                                    .monospace()
                                    .size(9.8)
                                    .color(col),
                            );
                        }
                    }
                });
            ui.terminal.scroll_to_bottom = false;
        });
}
