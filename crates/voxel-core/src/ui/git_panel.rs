use super::*;
use crate::integrations::{
    git_checkout_branch, git_commit_staged, git_create_branch, git_fetch, git_file_head_content,
    git_folder_commits, git_pull, git_push, git_stage_all, git_stage_file, git_stash_drop,
    git_stash_pop, git_stash_push, git_unstage_all, git_unstage_file, inspect_git_repo,
};
use crate::scanner::{NodeId, ScannedTree};

pub(super) fn render_git_drawer_tab(
    panel: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tree: &ScannedTree,
    active_folder: &Path,
    now: f64,
    pending_nav: &mut Option<NodeId>,
    trigger_rescan: &mut bool,
) {
    let Some(git) = ui.git_info.clone() else {
        panel.add_space(10.0);
        panel.label(
            egui::RichText::new("No Git repository detected for this folder.")
                .size(11.0)
                .color(c32(148, 163, 184, 255)),
        );
        panel.label(
            egui::RichText::new("Navigate into a folder inside a Git repository to view status, branches, diffs, and commits.")
                .size(9.8)
                .color(c32(100, 116, 139, 255)),
        );
        return;
    };

    let mut refresh_git = false;

    // 1. Header: Branch, counters & Refresh
    egui::Frame::NONE
        .fill(c32(12, 20, 34, 215))
        .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 90)))
        .inner_margin(egui::Margin::same(8))
        .show(panel, |hdr| {
            hdr.horizontal(|h| {
                h.label(
                    egui::RichText::new(format!("BRANCH: {}", git.branch))
                        .monospace()
                        .strong()
                        .size(10.6)
                        .color(c32(127, 227, 181, 255)),
                );
                if git.has_upstream {
                    let sync_txt = format!("↑{} ↓{}", git.ahead, git.behind);
                    let sync_col = if git.ahead > 0 || git.behind > 0 {
                        c32(251, 191, 36, 255)
                    } else {
                        c32(100, 116, 139, 255)
                    };
                    h.label(
                        egui::RichText::new(sync_txt)
                            .monospace()
                            .strong()
                            .size(9.4)
                            .color(sync_col),
                    )
                    .on_hover_text("Commits ahead / behind upstream tracking branch");
                }
                h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                    if r.small_button("Refresh")
                        .on_hover_text("Re-read git status, branches, and recent commits")
                        .clicked()
                    {
                        refresh_git = true;
                    }
                });
            });
            hdr.add_space(3.0);
            hdr.horizontal_wrapped(|h| {
                h.label(
                    egui::RichText::new(format!("Staged: {}", git.staged_count))
                        .monospace()
                        .size(9.4)
                        .color(if git.staged_count > 0 {
                            c32(52, 211, 153, 255)
                        } else {
                            c32(148, 163, 184, 255)
                        }),
                );
                h.label(
                    egui::RichText::new(format!("· Modified: {}", git.modified_count))
                        .monospace()
                        .size(9.4)
                        .color(if git.modified_count > 0 {
                            c32(251, 191, 36, 255)
                        } else {
                            c32(148, 163, 184, 255)
                        }),
                );
                h.label(
                    egui::RichText::new(format!("· Untracked: {}", git.untracked_count))
                        .monospace()
                        .size(9.4)
                        .color(if git.untracked_count > 0 {
                            c32(56, 189, 248, 255)
                        } else {
                            c32(148, 163, 184, 255)
                        }),
                );
            });
            hdr.add_space(4.0);
            // Branch switcher & new branch creation
            hdr.horizontal_wrapped(|h| {
                if !git.local_branches.is_empty() {
                    h.menu_button("Switch Branch…", |bm| {
                        for b in &git.local_branches {
                            let is_cur = b == &git.branch;
                            if bm.selectable_label(is_cur, b).clicked() {
                                if !is_cur {
                                    match git_checkout_branch(&git.repo_root, b) {
                                        Ok(msg) => {
                                            state.status_toast = Some((msg, now, false));
                                            refresh_git = true;
                                            *trigger_rescan = true;
                                        }
                                        Err(e) => state.status_toast = Some((e, now, true)),
                                    }
                                }
                                bm.close_menu();
                            }
                        }
                    });
                }
                h.add(
                    egui::TextEdit::singleline(&mut ui.git_new_branch_input)
                        .desired_width(126.0)
                        .hint_text("new-branch-name"),
                );
                if h.small_button("+ Branch")
                    .on_hover_text("Create and switch to a new Git branch")
                    .clicked()
                {
                    let name = ui.git_new_branch_input.trim().to_string();
                    match git_create_branch(&git.repo_root, &name) {
                        Ok(msg) => {
                            ui.git_new_branch_input.clear();
                            state.status_toast = Some((msg, now, false));
                            refresh_git = true;
                        }
                        Err(e) => state.status_toast = Some((e, now, true)),
                    }
                }
            });
            hdr.add_space(4.0);
            // Remote sync (Fetch / Pull / Push) + 3D Git Overlay quick toggle
            hdr.horizontal_wrapped(|h| {
                let busy = ui.git_remote_busy.is_some();
                if h.add_enabled(!busy, egui::Button::new("Fetch").small())
                    .on_hover_text("Fetch all remotes & prune stale tracking branches (background)")
                    .clicked()
                {
                    ui.git_remote_busy = Some("Fetching…".into());
                    let root = git.repo_root.clone();
                    let tx = ui.git_remote_tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(("Fetch".into(), git_fetch(&root)));
                    });
                }
                let pull_lbl = if git.behind > 0 {
                    format!("Pull ↓{}", git.behind)
                } else {
                    "Pull".to_string()
                };
                if h.add_enabled(!busy, egui::Button::new(pull_lbl).small())
                    .on_hover_text("Fast-forward pull from upstream (git pull --ff-only)")
                    .clicked()
                {
                    ui.git_remote_busy = Some("Pulling…".into());
                    let root = git.repo_root.clone();
                    let tx = ui.git_remote_tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(("Pull".into(), git_pull(&root)));
                    });
                }
                let push_lbl = if git.ahead > 0 {
                    format!("Push ↑{}", git.ahead)
                } else {
                    "Push".to_string()
                };
                if h.add_enabled(!busy, egui::Button::new(push_lbl).small())
                    .on_hover_text("Push current branch to remote")
                    .clicked()
                {
                    ui.git_remote_busy = Some("Pushing…".into());
                    let root = git.repo_root.clone();
                    let tx = ui.git_remote_tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(("Push".into(), git_push(&root)));
                    });
                }
                let git_3d_on = state.overlay_mode == crate::scene::VoxelOverlayMode::Git;
                let ov_btn = egui::Button::new(
                    egui::RichText::new(if git_3d_on { "3D Git: ON" } else { "3D Git" })
                        .monospace()
                        .size(9.2)
                        .color(if git_3d_on {
                            c32(251, 191, 36, 255)
                        } else {
                            c32(203, 213, 225, 255)
                        }),
                )
                .small()
                .fill(if git_3d_on {
                    c32(55, 38, 12, 225)
                } else {
                    c32(18, 28, 46, 200)
                });
                if h.add(ov_btn)
                    .on_hover_text("Highlight dirty & staged folders directly on 3D voxels and Pan Minimap")
                    .clicked()
                {
                    state.set_overlay_mode(if git_3d_on {
                        crate::scene::VoxelOverlayMode::Standard
                    } else {
                        crate::scene::VoxelOverlayMode::Git
                    });
                }
                if let Some(ref bmsg) = ui.git_remote_busy {
                    h.label(
                        egui::RichText::new(bmsg)
                            .monospace()
                            .size(9.2)
                            .color(c32(56, 189, 248, 255)),
                    );
                }
            });
        });

    panel.add_space(6.0);

    // 2. Scope toggle (Repo vs Focused Folder) + Bulk Stage/Unstage
    let active_rel_prefix = active_folder
        .strip_prefix(&git.repo_root)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/").trim_matches('/').to_string())
        .unwrap_or_default();

    panel.horizontal_wrapped(|h| {
        h.label(
            egui::RichText::new("Scope:")
                .monospace()
                .size(9.4)
                .color(c32(148, 163, 184, 255)),
        );
        if h.selectable_label(!ui.git_scope_focused, "Whole Repo").clicked() {
            ui.git_scope_focused = false;
        }
        if h.selectable_label(ui.git_scope_focused, "Focused Folder").clicked() {
            ui.git_scope_focused = true;
        }
        if !git.status_entries.is_empty() {
            if h.small_button("Stage All").clicked() {
                match git_stage_all(&git.repo_root) {
                    Ok(msg) => {
                        state.status_toast = Some((msg, now, false));
                        refresh_git = true;
                    }
                    Err(e) => state.status_toast = Some((e, now, true)),
                }
            }
            if git.staged_count > 0 && h.small_button("Unstage All").clicked() {
                match git_unstage_all(&git.repo_root) {
                    Ok(msg) => {
                        state.status_toast = Some((msg, now, false));
                        refresh_git = true;
                    }
                    Err(e) => state.status_toast = Some((e, now, true)),
                }
            }
        }
    });

    panel.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("git_drawer_scroll")
        .auto_shrink([false, false])
        .show(panel, |sc| {
            // 3. Changed Files List
            let filtered_entries: Vec<&crate::integrations::GitStatusEntry> = git
                .status_entries
                .iter()
                .filter(|e| {
                    if !ui.git_scope_focused || active_rel_prefix.is_empty() {
                        return true;
                    }
                    let rp = e.rel_path.replace('\\', "/");
                    rp == active_rel_prefix || rp.starts_with(&format!("{active_rel_prefix}/"))
                })
                .collect();

            sc.label(
                egui::RichText::new(format!("CHANGED FILES ({})", filtered_entries.len()))
                    .monospace()
                    .strong()
                    .size(9.6)
                    .color(c32(125, 211, 252, 255)),
            );
            sc.add_space(3.0);

            if filtered_entries.is_empty() {
                sc.label(
                    egui::RichText::new("Working tree clean in this scope.")
                        .size(10.0)
                        .color(c32(127, 227, 181, 220)),
                );
            } else {
                for entry in &filtered_entries {
                    let full_path = git.repo_root.join(&entry.rel_path);
                    let (badge, badge_col) = if entry.untracked {
                        ("NEW", c32(56, 189, 248, 255))
                    } else if entry.staged && entry.unstaged {
                        ("STG+M", c32(251, 191, 36, 255))
                    } else if entry.staged {
                        ("STAGED", c32(52, 211, 153, 255))
                    } else {
                        ("MOD", c32(251, 191, 36, 255))
                    };
                    egui::Frame::NONE
                        .fill(c32(14, 22, 36, 195))
                        .stroke(egui::Stroke::new(1.0_f32, c32(51, 65, 85, 110)))
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(sc, |row| {
                            row.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(format!("[{badge}]"))
                                        .monospace()
                                        .strong()
                                        .size(8.8)
                                        .color(badge_col),
                                );
                                let fname = Path::new(&entry.rel_path)
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(&entry.rel_path);
                                h.label(
                                    egui::RichText::new(truncate_str(fname, 24))
                                        .strong()
                                        .size(10.0)
                                        .color(c32(241, 245, 249, 255)),
                                )
                                .on_hover_text(&entry.rel_path);
                                h.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |r| {
                                        // Stage / Unstage toggle
                                        if entry.staged && !entry.unstaged {
                                            if r.small_button("Unstage").clicked() {
                                                match git_unstage_file(&git.repo_root, &entry.rel_path) {
                                                    Ok(msg) => {
                                                        state.status_toast = Some((msg, now, false));
                                                        refresh_git = true;
                                                    }
                                                    Err(e) => state.status_toast = Some((e, now, true)),
                                                }
                                            }
                                        } else if r.small_button("Stage").clicked() {
                                            match git_stage_file(&git.repo_root, &entry.rel_path) {
                                                Ok(msg) => {
                                                    state.status_toast = Some((msg, now, false));
                                                    refresh_git = true;
                                                }
                                                Err(e) => state.status_toast = Some((e, now, true)),
                                            }
                                        }

                                        // Open HEAD vs working tree in Split Diff
                                        if full_path.is_file()
                                            && r.small_button("Diff")
                                                .on_hover_text("Open HEAD vs working copy in VEXPL Split Diff")
                                                .clicked()
                                        {
                                            if let Ok(cur_txt) = fs::read_to_string(&full_path) {
                                                let head_txt =
                                                    git_file_head_content(&git.repo_root, &entry.rel_path);
                                                let (added, removed, diff_lines) =
                                                    compute_live_diff(&head_txt, &cur_txt);
                                                ui.open_or_switch_ide_file(
                                                    full_path.clone(),
                                                    cur_txt,
                                                    None,
                                                );
                                                ui.editing_prev_content = head_txt;
                                                ui.editing_live_diff = diff_lines;
                                                ui.editing_diff_stats = (added, removed);
                                                ui.editing_diff_source = "vs Git HEAD".to_string();
                                                ui.editing_last_agent_badge = Some((
                                                    format!("GIT DIFF ({})", git.branch),
                                                    [127, 227, 181],
                                                    "HEAD".to_string(),
                                                    now,
                                                ));
                                                ui.sync_active_to_ide_tabs();
                                                ui.editor_view_mode = 2;
                                                ui.show_ide_editor = true;
                                            }
                                        }

                                        // Open in Code Editor
                                        if full_path.is_file()
                                            && r.small_button("Edit").clicked()
                                        {
                                            if let Ok(cur_txt) = fs::read_to_string(&full_path) {
                                                ui.open_or_switch_ide_file(
                                                    full_path.clone(),
                                                    cur_txt,
                                                    None,
                                                );
                                                ui.editor_view_mode = 0;
                                                ui.show_ide_editor = true;
                                            }
                                        }

                                        // Fly 3D camera to file's parent folder
                                        if let Some(parent) = full_path.parent() {
                                            if let Some(nid) = tree
                                                .nodes
                                                .iter()
                                                .find(|n| {
                                                    n.full_path
                                                        .as_os_str()
                                                        .eq_ignore_ascii_case(parent.as_os_str())
                                                })
                                                .map(|n| n.id)
                                            {
                                                if r.small_button("Go").clicked() {
                                                    *pending_nav = Some(nid);
                                                }
                                            }
                                        }
                                    },
                                );
                            });
                            if entry.rel_path.contains('/') || entry.rel_path.contains('\\') {
                                row.label(
                                    egui::RichText::new(truncate_str(&entry.rel_path, 48))
                                        .monospace()
                                        .size(8.6)
                                        .color(c32(148, 163, 184, 220)),
                                );
                            }
                        });
                    sc.add_space(2.0);
                }
            }

            sc.add_space(8.0);
            sc.separator();
            sc.add_space(4.0);

            // 4. Quick Commit Box
            sc.label(
                egui::RichText::new("COMMIT STAGED CHANGES")
                    .monospace()
                    .strong()
                    .size(9.6)
                    .color(c32(127, 227, 181, 255)),
            );
            sc.add_space(3.0);
            sc.add(
                egui::TextEdit::multiline(&mut ui.git_commit_msg)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("Commit message…"),
            );
            sc.add_space(3.0);
            sc.horizontal(|h| {
                let can_commit = git.staged_count > 0 && !ui.git_commit_msg.trim().is_empty();
                let lbl = format!("Commit ({} staged)", git.staged_count);
                if h.add_enabled(can_commit, egui::Button::new(lbl)).clicked() {
                    let msg_txt = ui.git_commit_msg.trim().to_string();
                    match git_commit_staged(&git.repo_root, &msg_txt) {
                        Ok(ok_msg) => {
                            ui.git_commit_msg.clear();
                            ui.push_notification(ok_msg.clone(), false);
                            state.status_toast = Some((ok_msg, now, false));
                            refresh_git = true;
                        }
                        Err(e) => state.status_toast = Some((e, now, true)),
                    }
                }
                if git.staged_count == 0 {
                    h.label(
                        egui::RichText::new("Stage at least 1 file first")
                            .size(9.2)
                            .color(c32(148, 163, 184, 210)),
                    );
                }
            });

            sc.add_space(8.0);
            sc.separator();
            sc.add_space(4.0);

            // 4b. Stashes (Save / Pop / Drop)
            sc.label(
                egui::RichText::new(format!("STASHES ({})", git.stashes.len()))
                    .monospace()
                    .strong()
                    .size(9.6)
                    .color(c32(56, 189, 248, 255)),
            );
            sc.add_space(3.0);
            sc.horizontal(|h| {
                h.add(
                    egui::TextEdit::singleline(&mut ui.git_stash_msg)
                        .desired_width((h.available_width() - 108.0).max(90.0))
                        .hint_text("Optional stash note…"),
                );
                if h.small_button("+ Stash")
                    .on_hover_text("Stash modified & untracked files (git stash push -u)")
                    .clicked()
                {
                    let note = ui.git_stash_msg.clone();
                    match git_stash_push(&git.repo_root, &note) {
                        Ok(msg) => {
                            ui.git_stash_msg.clear();
                            state.status_toast = Some((msg, now, false));
                            refresh_git = true;
                            *trigger_rescan = true;
                        }
                        Err(e) => state.status_toast = Some((e, now, true)),
                    }
                }
                if !git.stashes.is_empty() && h.small_button("Pop").clicked() {
                    match git_stash_pop(&git.repo_root, None) {
                        Ok(msg) => {
                            state.status_toast = Some((msg, now, false));
                            refresh_git = true;
                            *trigger_rescan = true;
                        }
                        Err(e) => state.status_toast = Some((e, now, true)),
                    }
                }
            });
            for st in &git.stashes {
                sc.add_space(2.0);
                egui::Frame::NONE
                    .fill(c32(12, 19, 32, 180))
                    .inner_margin(egui::Margin::symmetric(6, 3))
                    .show(sc, |row| {
                        row.horizontal(|h| {
                            h.label(
                                egui::RichText::new(&st.ref_name)
                                    .monospace()
                                    .strong()
                                    .size(8.8)
                                    .color(c32(56, 189, 248, 255)),
                            );
                            h.label(
                                egui::RichText::new(truncate_str(&st.summary, 30))
                                    .size(9.3)
                                    .color(c32(226, 232, 240, 255)),
                            )
                            .on_hover_text(&st.summary);
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("Drop").clicked() {
                                    match git_stash_drop(&git.repo_root, &st.ref_name) {
                                        Ok(msg) => {
                                            state.status_toast = Some((msg, now, false));
                                            refresh_git = true;
                                        }
                                        Err(e) => state.status_toast = Some((e, now, true)),
                                    }
                                }
                                if r.small_button("Pop").clicked() {
                                    match git_stash_pop(&git.repo_root, Some(&st.ref_name)) {
                                        Ok(msg) => {
                                            state.status_toast = Some((msg, now, false));
                                            refresh_git = true;
                                            *trigger_rescan = true;
                                        }
                                        Err(e) => state.status_toast = Some((e, now, true)),
                                    }
                                }
                            });
                        });
                    });
            }

            sc.add_space(8.0);
            sc.separator();
            sc.add_space(4.0);

            // 5. Recent Commits (Whole Repo or Focused Folder)
            let commits = if ui.git_scope_focused && !active_rel_prefix.is_empty() {
                if ui.git_folder_commits_cache.0 != active_folder {
                    let list = git_folder_commits(&git.repo_root, Some(&active_rel_prefix), 12);
                    ui.git_folder_commits_cache = (active_folder.to_path_buf(), list);
                }
                ui.git_folder_commits_cache.1.clone()
            } else {
                git.recent_commits.clone()
            };
            sc.label(
                egui::RichText::new(format!(
                    "RECENT COMMITS ({}{})",
                    commits.len(),
                    if ui.git_scope_focused && !active_rel_prefix.is_empty() {
                        " · focused folder"
                    } else {
                        ""
                    }
                ))
                .monospace()
                .strong()
                .size(9.6)
                .color(c32(192, 132, 252, 255)),
            );
            sc.add_space(3.0);
            if commits.is_empty() {
                sc.label(
                    egui::RichText::new("No commits found for this scope.")
                        .size(9.8)
                        .color(c32(148, 163, 184, 255)),
                );
            } else {
                for c in &commits {
                    egui::Frame::NONE
                        .fill(c32(12, 19, 32, 185))
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(sc, |row| {
                            row.horizontal(|h| {
                                if h.small_button(&c.short_hash)
                                    .on_hover_text("Copy commit hash to clipboard")
                                    .clicked()
                                {
                                    ctx.copy_text(c.short_hash.clone());
                                    state.status_toast = Some((
                                        format!("Copied commit {} to clipboard", c.short_hash),
                                        now,
                                        false,
                                    ));
                                }
                                h.label(
                                    egui::RichText::new(&c.author)
                                        .size(9.2)
                                        .color(c32(125, 211, 252, 255)),
                                );
                                h.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |r| {
                                        r.label(
                                            egui::RichText::new(&c.relative_time)
                                                .monospace()
                                                .size(8.8)
                                                .color(c32(148, 163, 184, 220)),
                                        );
                                    },
                                );
                            });
                            row.label(
                                egui::RichText::new(truncate_str(&c.subject, 54))
                                    .size(9.8)
                                    .color(c32(226, 232, 240, 255)),
                            )
                            .on_hover_text(&c.subject);
                        });
                    sc.add_space(2.0);
                }
            }
        });

    if refresh_git {
        ui.git_folder_commits_cache.0.clear();
        let dir = active_folder.to_path_buf();
        let tx = ui.git_scan_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send((dir.clone(), inspect_git_repo(&dir)));
        });
    }
}
