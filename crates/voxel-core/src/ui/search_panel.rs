use super::*;
use crate::scanner::ScannedTree;
use crate::search::{
    save_saved_searches, SavedSearch, SearchExternalContext, SearchGroup, SearchHit, SearchHitKind,
    SearchMode, SearchRequest, SearchResults, SearchSort, spawn_background_search,
};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering as AtomicOrdering;
use std::sync::{Arc, Mutex};

/// Builds external context (Git dirty files, session agent-touched files, Watchdog patterns)
/// so filters like `git:dirty`, `agent:CLD`, and `secret:` work seamlessly in the UI search engine.
pub(super) fn build_search_ext_context(
    state: &VoxelWorldState,
    ui: &UiState,
) -> SearchExternalContext {
    let mut dirty_paths = HashSet::new();
    if let Some(ref git) = ui.git_info {
        for rel in &git.changed_files {
            let full = git.repo_root.join(rel);
            dirty_paths.insert(
                full.to_string_lossy()
                    .replace('\\', "/")
                    .to_ascii_lowercase(),
            );
        }
    }

    let mut agent_touched_paths: HashMap<String, Vec<String>> = HashMap::new();
    for tf in &ui.agent_touched_files {
        let key = tf
            .path
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        let entry = agent_touched_paths.entry(key).or_default();
        if !entry.contains(&tf.callsign) {
            entry.push(tf.callsign.clone());
        }
        if !entry.contains(&tf.actor) {
            entry.push(tf.actor.clone());
        }
    }

    SearchExternalContext {
        dirty_paths,
        agent_touched_paths,
        sensitive_patterns: state.watchdog.config.sensitive_patterns.clone(),
    }
}

/// Cancels any previous background search and launches a fresh search on the current tree.
pub(super) fn trigger_workspace_search(
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tree: &ScannedTree,
    record_history: bool,
) {
    if let Some(ref flag) = ui.search_cancel_flag {
        flag.store(true, AtomicOrdering::Relaxed);
    }
    let q_trim = ui.search_query.trim().to_string();
    if q_trim.is_empty() && ui.search_mode != SearchMode::Duplicates {
        ui.search_in_progress = false;
        ui.search_rx = None;
        ui.search_cancel_flag = None;
        ui.search_results = SearchResults::default();
        ui.search_selected_hit = 0;
        ui.search_last_executed_key.clear();
        state.clear_search_highlights();
        return;
    }

    if record_history && !q_trim.is_empty() {
        ui.search_history.retain(|h| h != &q_trim);
        ui.search_history.insert(0, q_trim.clone());
        ui.search_history.truncate(20);
        ui.search_history_cursor = None;
    }

    let scope_node = if ui.search_scope_focused {
        Some(state.active_id)
    } else {
        None
    };
    let req = SearchRequest {
        query: q_trim.clone(),
        mode: ui.search_mode,
        scope_node,
        use_regex: ui.search_regex,
        case_sensitive: ui.search_case_sensitive,
        fuzzy: ui.search_fuzzy,
        include_ignored: ui.search_include_ignored,
        include_archives: ui.search_include_archives,
        context_lines: 0,
        max_results: 300,
        agent_source: None,
    };
    let ext_ctx = build_search_ext_context(state, ui);
    let tree_arc = Arc::new(tree.clone());
    let (rx, cancel) = spawn_background_search(tree_arc, req, ext_ctx);
    ui.search_rx = Some(Mutex::new(rx));
    ui.search_cancel_flag = Some(cancel);
    ui.search_in_progress = true;
    ui.search_selected_hit = 0;
    ui.search_last_executed_key = current_search_key(ui, state.active_id);
}

pub(super) fn current_search_key(ui: &UiState, active_id: NodeId) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}",
        ui.search_query.trim(),
        ui.search_mode.id_str(),
        if ui.search_scope_focused { active_id } else { usize::MAX },
        ui.search_regex,
        ui.search_case_sensitive,
        ui.search_fuzzy,
        ui.search_include_ignored,
        ui.search_include_archives,
    )
}

/// Polls background search completion every frame and pushes 3D voxel highlights when results arrive.
pub(super) fn poll_background_search(state: &mut VoxelWorldState, ui: &mut UiState) {
    let finished = ui
        .search_rx
        .as_ref()
        .and_then(|m| m.lock().ok().and_then(|rx| rx.try_recv().ok()));
    if let Some(res) = finished {
        ui.search_in_progress = false;
        ui.search_rx = None;
        ui.search_cancel_flag = None;
        if !res.cancelled {
            let folder_counts = res.folder_hit_counts.clone();
            ui.search_results = res;
            ui.search_selected_hit = 0;
            if folder_counts.is_empty() {
                state.clear_search_highlights();
            } else {
                state.apply_search_highlights(folder_counts, [34, 211, 238]);
            }
        }
    }
}

/// Steps 3D focus directly to the next or previous search hit (`F3` / `Shift+F3`), riding 90° pipes.
pub(super) fn step_search_hit(
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    forward: bool,
    now: f64,
) {
    let total = ui.search_results.hits.len();
    if total == 0 {
        state.status_toast = Some(("No active search results to step through".to_string(), now, false));
        return;
    }
    if forward {
        ui.search_selected_hit = (ui.search_selected_hit + 1) % total;
    } else {
        ui.search_selected_hit = if ui.search_selected_hit == 0 {
            total - 1
        } else {
            ui.search_selected_hit - 1
        };
    }
    if let Some(hit) = ui.search_results.hits.get(ui.search_selected_hit).cloned() {
        focus_search_hit(state, ui, &hit, false, now);
    }
}

pub(super) fn focus_search_hit(
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    hit: &SearchHit,
    open_in_ide: bool,
    now: f64,
) {
    if hit.folder_id != state.active_id {
        state.navigate_along_tree(hit.folder_id);
    }
    if !hit.file_name.is_empty() {
        ui.highlight_file = Some(hit.file_name.clone());
        state.pending_file_highlights.push((
            hit.folder_id,
            crate::textures::LiveFileHighlight {
                file_name: hit.file_name.clone(),
                rgb: [34, 211, 238],
                badge: format!("[{}]", hit.kind.badge()),
                face: FaceKind::Right,
            },
        ));
    }
    if hit.kind == SearchHitKind::ArchiveEntry {
        ui.drawer_open = true;
        ui.drawer_tab = DrawerTab::Files;
    }
    if open_in_ide && hit.full_path.is_file() {
        if let Ok(content) = fs::read_to_string(&hit.full_path) {
            ui.open_or_switch_ide_file(
                hit.full_path.clone(),
                content,
                hit.line_number,
            );
            ui.show_ide_editor = true;
            ui.editor_view_mode = 0;
        } else {
            state.status_toast = Some((
                format!("Cannot open {} as UTF-8 text", hit.file_name),
                now,
                true,
            ));
        }
    }
}

fn sorted_hits(hits: &[SearchHit], sort: SearchSort, folder_counts: &HashMap<NodeId, usize>) -> Vec<(usize, SearchHit)> {
    let mut indexed: Vec<(usize, SearchHit)> = hits.iter().cloned().enumerate().collect();
    match sort {
        SearchSort::Relevance => {} // already sorted by relevance
        SearchSort::SizeDesc => {
            indexed.sort_by(|a, b| b.1.size.cmp(&a.1.size).then_with(|| a.1.file_name.cmp(&b.1.file_name)));
        }
        SearchSort::ModifiedDesc => {
            indexed.sort_by(|a, b| b.1.mtime_ms.cmp(&a.1.mtime_ms));
        }
        SearchSort::NameAsc => {
            indexed.sort_by(|a, b| {
                let na = if a.1.file_name.is_empty() { &a.1.folder_rel } else { &a.1.file_name };
                let nb = if b.1.file_name.is_empty() { &b.1.folder_rel } else { &b.1.file_name };
                na.to_ascii_lowercase().cmp(&nb.to_ascii_lowercase())
            });
        }
        SearchSort::HitsDesc => {
            indexed.sort_by(|a, b| {
                let ca = folder_counts.get(&a.1.folder_id).copied().unwrap_or(0);
                let cb = folder_counts.get(&b.1.folder_id).copied().unwrap_or(0);
                cb.cmp(&ca).then_with(|| b.1.score.cmp(&a.1.score))
            });
        }
    }
    indexed
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_search_drawer_tab(
    panel: &mut egui::Ui,
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tree: &ScannedTree,
    config_dir: &Path,
    now: f64,
) {
    let cyan = c32(34, 211, 238, 255);
    let mint = c32(127, 227, 181, 255);
    let amber = c32(251, 191, 36, 255);
    let muted = c32(148, 163, 184, 255);

    let mut run_now = false;
    let mut record_hist = false;

    // 1. Search Input + Run / Stop / Save
    panel.horizontal(|h| {
        let edit_w = (h.available_width() - 96.0).max(120.0);
        let resp = h.add(
            egui::TextEdit::singleline(&mut ui.search_query)
                .desired_width(edit_w)
                .hint_text("Search names, content, @sym, #hd, ext:rs, size:>10mb…"),
        );
        if ui.request_focus_search_panel {
            resp.request_focus();
            ui.request_focus_search_panel = false;
        }
        if resp.has_focus() && !ui.search_history.is_empty() {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                let next_idx = match ui.search_history_cursor {
                    None => 0,
                    Some(c) => (c + 1).min(ui.search_history.len().saturating_sub(1)),
                };
                ui.search_history_cursor = Some(next_idx);
                ui.search_query = ui.search_history[next_idx].clone();
                run_now = true;
            } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                if let Some(c) = ui.search_history_cursor {
                    if c == 0 {
                        ui.search_history_cursor = None;
                        ui.search_query.clear();
                    } else {
                        ui.search_history_cursor = Some(c - 1);
                        ui.search_query = ui.search_history[c - 1].clone();
                        run_now = true;
                    }
                }
            }
        }
        if resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            run_now = true;
            record_hist = true;
        }

        if ui.search_in_progress {
            if h.add(
                egui::Button::new(
                    egui::RichText::new("× Stop")
                        .monospace()
                        .size(10.0)
                        .color(c32(251, 113, 133, 255)),
                )
                .fill(c32(69, 10, 10, 220))
                .corner_radius(egui::CornerRadius::ZERO),
            )
            .clicked()
            {
                if let Some(ref flag) = ui.search_cancel_flag {
                    flag.store(true, AtomicOrdering::Relaxed);
                }
                ui.search_in_progress = false;
            }
        } else if h
            .add(
                egui::Button::new(
                    egui::RichText::new("▸ Go")
                        .monospace()
                        .strong()
                        .size(10.0)
                        .color(c32(8, 18, 24, 255)),
                )
                .fill(cyan)
                .corner_radius(egui::CornerRadius::ZERO),
            )
            .on_hover_text("Run search (Enter)")
            .clicked()
        {
            run_now = true;
            record_hist = true;
        }
        if h.small_button("×")
            .on_hover_text("Clear search and 3D highlights")
            .clicked()
        {
            ui.search_query.clear();
            ui.search_results = SearchResults::default();
            ui.search_last_executed_key.clear();
            state.clear_search_highlights();
        }
    });

    // 2. Mode Pills
    panel.add_space(4.0);
    panel.horizontal_wrapped(|m| {
        m.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
        for mode in [
            SearchMode::All,
            SearchMode::Names,
            SearchMode::Content,
            SearchMode::Symbols,
            SearchMode::Archives,
            SearchMode::Duplicates,
        ] {
            if m.selectable_label(ui.search_mode == mode, mode.label())
                .clicked()
            {
                ui.search_mode = mode;
                run_now = true;
            }
        }
    });

    // 3. Filter Toggles & Syntax Help
    panel.horizontal_wrapped(|f| {
        f.spacing_mut().item_spacing = egui::vec2(5.0, 3.0);
        if f.selectable_label(ui.search_scope_focused, "Subtree")
            .on_hover_text("Limit search to the currently focused voxel folder and its children")
            .clicked()
        {
            ui.search_scope_focused = !ui.search_scope_focused;
            run_now = true;
        }
        if f.selectable_label(ui.search_regex, ".*")
            .on_hover_text("Regular expression mode (^ $ . * + ? [a-z] \\d \\w |)")
            .clicked()
        {
            ui.search_regex = !ui.search_regex;
            run_now = true;
        }
        if f.selectable_label(ui.search_case_sensitive, "Aa")
            .on_hover_text("Case-sensitive matching")
            .clicked()
        {
            ui.search_case_sensitive = !ui.search_case_sensitive;
            run_now = true;
        }
        if f.selectable_label(ui.search_fuzzy, "Fuzzy")
            .on_hover_text("Fuzzy subsequence matching on filenames & symbols (e.g. modrs -> ui/mod.rs)")
            .clicked()
        {
            ui.search_fuzzy = !ui.search_fuzzy;
            run_now = true;
        }
        if f.selectable_label(ui.search_include_ignored, "Ignored")
            .on_hover_text("Include system/build folders (.git, target, node_modules, .venv)")
            .clicked()
        {
            ui.search_include_ignored = !ui.search_include_ignored;
            run_now = true;
        }
        if f.selectable_label(ui.search_pin_for_agents, "Share w/ AI")
            .on_hover_text("Expose active search query & top hits in GET /status for connected AI agents")
            .clicked()
        {
            ui.search_pin_for_agents = !ui.search_pin_for_agents;
        }
        f.label(
            egui::RichText::new("?")
                .monospace()
                .strong()
                .color(cyan),
        )
        .on_hover_text(
            "Inline query operators:\n\
             ext:rs,toml        Filter by extension\n\
             type:code,model    Filter by VEXPL category\n\
             size:>50mb / <10kb File/folder size\n\
             modified:today/7d  Recently modified\n\
             empty:             Empty files/folders\n\
             git:dirty          Uncommitted Git files\n\
             agent:CLD          Files touched by an agent\n\
             secret:            Sensitive patterns (.env, *.key)\n\
             -target !*.lock    Exclude paths/patterns\n\
             @symbol  #heading  Jump to symbols or headings",
        );
    });

    // Debounce live typing (~120ms) so fast keystrokes in large workspaces don't churn background threads
    let cur_key = current_search_key(ui, state.active_id);
    if run_now {
        ui.search_debounce_at = None;
        ui.search_pending_key = cur_key;
        trigger_workspace_search(state, ui, tree, record_hist);
    } else if ui.search_mode != SearchMode::Duplicates {
        if cur_key != ui.search_last_executed_key {
            if cur_key != ui.search_pending_key {
                ui.search_pending_key = cur_key;
                ui.search_debounce_at = Some(now + 0.12);
            }
            if let Some(due) = ui.search_debounce_at {
                if now >= due {
                    ui.search_debounce_at = None;
                    trigger_workspace_search(state, ui, tree, false);
                } else {
                    ctx.request_repaint();
                }
            }
        }
    }

    // 4. Recent AI Agent Searches Strip (1-click load agent's query into your view!)
    if !state.recent_agent_searches.is_empty() {
        panel.add_space(4.0);
        egui::Frame::NONE
            .fill(c32(10, 18, 30, 225))
            .stroke(egui::Stroke::new(1.0_f32, c32(51, 65, 85, 190)))
            .corner_radius(egui::CornerRadius::ZERO)
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(panel, |box_ui| {
                box_ui.horizontal(|h| {
                    h.label(
                        egui::RichText::new("RECENT AI AGENT SEARCHES")
                            .monospace()
                            .strong()
                            .size(9.2)
                            .color(mint),
                    );
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.small_button("Clr").clicked() {
                            state.recent_agent_searches.clear();
                        }
                    });
                });
                let records: Vec<_> = state.recent_agent_searches.iter().take(4).cloned().collect();
                for rec in records {
                    let lbl = format!(
                        "[{}] \"{}\" · {} hits",
                        rec.callsign,
                        truncate_str(&rec.query, 24),
                        rec.hit_count
                    );
                    if box_ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(lbl)
                                    .monospace()
                                    .size(9.5)
                                    .color(c32(rec.rgb[0], rec.rgb[1], rec.rgb[2], 255)),
                            )
                            .fill(c32(14, 24, 38, 220))
                            .corner_radius(egui::CornerRadius::ZERO),
                        )
                        .on_hover_text(format!(
                            "Click to load {}'s search ({}) into your Search Panel & 3D view",
                            rec.agent, rec.mode
                        ))
                        .clicked()
                    {
                        ui.search_query = rec.query.clone();
                        ui.search_mode = SearchMode::from_str_loose(&rec.mode);
                        ui.search_scope_focused = false;
                        trigger_workspace_search(state, ui, tree, false);
                    }
                }
            });
    }

    // 5. Saved / Pinned Searches Bar
    panel.add_space(4.0);
    panel.horizontal_wrapped(|sb| {
        sb.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
        if !ui.search_query.trim().is_empty()
            && sb
                .small_button("+ Save")
                .on_hover_text("Pin current query to saved searches")
                .clicked()
        {
            let q = ui.search_query.trim().to_string();
            let entry = SavedSearch {
                label: truncate_str(&q, 18),
                query: q,
                mode: ui.search_mode,
            };
            if !ui.saved_searches.contains(&entry) {
                ui.saved_searches.push(entry);
                let _ = save_saved_searches(config_dir, &ui.saved_searches);
            }
        }
        let mut remove_idx: Option<usize> = None;
        let saved_clone = ui.saved_searches.clone();
        for (idx, sv) in saved_clone.iter().enumerate() {
            let chip = sb
                .small_button(&sv.label)
                .on_hover_text(format!(
                    "Mode: {} · Query: {} (Right-click to remove)",
                    sv.mode.label(),
                    if sv.query.is_empty() { "(none)" } else { &sv.query }
                ));
            if chip.clicked() {
                ui.search_query = sv.query.clone();
                ui.search_mode = sv.mode;
                trigger_workspace_search(state, ui, tree, false);
            } else if chip.secondary_clicked() {
                remove_idx = Some(idx);
            }
        }
        if let Some(ri) = remove_idx {
            ui.saved_searches.remove(ri);
            let _ = save_saved_searches(config_dir, &ui.saved_searches);
        }
    });

    panel.separator();

    // 6. Status Summary + F3 Stepper + Group/Sort + Bulk Actions
    let hit_total = ui.search_results.hits.len();
    let folder_total = ui.search_results.folder_hit_counts.len();
    panel.horizontal_wrapped(|bar| {
        bar.spacing_mut().item_spacing = egui::vec2(5.0, 2.0);
        let status_txt = if ui.search_in_progress {
            "Searching…".to_string()
        } else if hit_total > 0 {
            format!(
                "{}{} hits · {} folders · {} ms",
                hit_total,
                if ui.search_results.truncated { "+" } else { "" },
                folder_total,
                ui.search_results.duration_ms
            )
        } else if !ui.search_query.trim().is_empty() {
            format!("0 hits ({} ms)", ui.search_results.duration_ms)
        } else {
            "Type a query or pick a saved search".to_string()
        };
        bar.label(
            egui::RichText::new(status_txt)
                .monospace()
                .size(9.8)
                .color(if hit_total > 0 { cyan } else { muted }),
        );
        if hit_total > 0 {
            if bar.small_button("◀").on_hover_text("Previous hit (Shift+F3)").clicked() {
                step_search_hit(state, ui, false, now);
            }
            if bar.small_button("▶").on_hover_text("Next hit (F3)").clicked() {
                step_search_hit(state, ui, true, now);
            }
            if bar
                .small_button("Open IDE")
                .on_hover_text("Open up to 6 matched files in IDE tabs")
                .clicked()
            {
                let mut opened = 0usize;
                let mut seen: HashSet<PathBuf> = HashSet::new();
                for h in ui.search_results.hits.clone() {
                    if opened >= 6 {
                        break;
                    }
                    if h.full_path.is_file() && seen.insert(h.full_path.clone()) {
                        if let Ok(content) = fs::read_to_string(&h.full_path) {
                            ui.open_or_switch_ide_file(
                                h.full_path.clone(),
                                content,
                                h.line_number,
                            );
                            opened += 1;
                        }
                    }
                }
                if opened > 0 {
                    ui.show_ide_editor = true;
                    ui.editor_view_mode = 0;
                    state.status_toast = Some((format!("Opened {opened} files in IDE tabs"), now, false));
                }
            }
            if bar
                .small_button("Copy Paths")
                .on_hover_text("Copy all matched paths to clipboard")
                .clicked()
            {
                let mut seen: HashSet<PathBuf> = HashSet::new();
                let mut lines = Vec::new();
                for h in &ui.search_results.hits {
                    if seen.insert(h.full_path.clone()) {
                        lines.push(h.full_path.to_string_lossy().to_string());
                    }
                }
                ctx.copy_text(lines.join("\n"));
                state.status_toast = Some((
                    format!("Copied {} paths to clipboard", lines.len()),
                    now,
                    false,
                ));
            }
        }
    });

    if hit_total > 0 {
        panel.horizontal_wrapped(|gs| {
            gs.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
            gs.label(egui::RichText::new("Group:").monospace().size(9.2).color(muted));
            for g in [SearchGroup::Folder, SearchGroup::FileType, SearchGroup::Flat] {
                gs.selectable_value(&mut ui.search_group, g, g.label());
            }
            gs.label(egui::RichText::new("Sort:").monospace().size(9.2).color(muted));
            for s in [
                SearchSort::Relevance,
                SearchSort::SizeDesc,
                SearchSort::ModifiedDesc,
                SearchSort::NameAsc,
                SearchSort::HitsDesc,
            ] {
                gs.selectable_value(&mut ui.search_sort, s, s.label());
            }
        });
    }
    panel.add_space(4.0);

    // 7. Scrollable Results Feed
    let ordered = sorted_hits(
        &ui.search_results.hits,
        ui.search_sort,
        &ui.search_results.folder_hit_counts,
    );
    let mut clicked_hit: Option<(usize, SearchHit, bool)> = None;
    let mut jump_folder: Option<NodeId> = None;

    egui::ScrollArea::vertical()
        .id_salt("vexpl_search_panel_results")
        .auto_shrink([false, false])
        .show(panel, |sc| {
            if ordered.is_empty() {
                if !ui.search_in_progress {
                    sc.label(
                        egui::RichText::new(
                            "Matching voxels & connecting pipes light up in 3D when results are active.\nUse F3 / Shift+F3 to ride between hits.",
                        )
                        .size(10.5)
                        .color(muted),
                    );
                }
                return;
            }

            let draw_hit_row = |ui_row: &mut egui::Ui,
                                orig_idx: usize,
                                h: &SearchHit,
                                selected: bool,
                                out_click: &mut Option<(usize, SearchHit, bool)>| {
                let badge_col = match h.kind {
                    SearchHitKind::Folder => cyan,
                    SearchHitKind::File => amber,
                    SearchHitKind::ContentLine => mint,
                    SearchHitKind::Symbol => c32(192, 132, 252, 255),
                    SearchHitKind::ArchiveEntry => c32(245, 158, 11, 255),
                    SearchHitKind::DuplicateGroup => c32(251, 113, 133, 255),
                };
                egui::Frame::NONE
                    .fill(if selected {
                        c32(16, 42, 58, 235)
                    } else {
                        c32(10, 16, 28, 210)
                    })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if selected {
                            cyan
                        } else {
                            c32(30, 41, 59, 175)
                        },
                    ))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui_row, |box_ui| {
                        box_ui.horizontal(|r| {
                            r.label(
                                egui::RichText::new(h.kind.badge())
                                    .monospace()
                                    .strong()
                                    .size(9.0)
                                    .color(badge_col),
                            );
                            let main_lbl = if h.file_name.is_empty() {
                                if h.folder_rel.is_empty() {
                                    tree.root().name.clone()
                                } else {
                                    h.folder_rel.clone()
                                }
                            } else if let Some(ln) = h.line_number {
                                format!("{}:{}", h.file_name, ln)
                            } else {
                                h.file_name.clone()
                            };
                            if r.selectable_label(selected, truncate_str(&main_lbl, 28))
                                .on_hover_text(h.full_path.display().to_string())
                                .clicked()
                            {
                                *out_click = Some((orig_idx, h.clone(), false));
                            }
                            r.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rt| {
                                if h.full_path.is_file()
                                    && rt
                                        .small_button("Edit")
                                        .on_hover_text("Open in IDE scrolled to exact line")
                                        .clicked()
                                {
                                    *out_click = Some((orig_idx, h.clone(), true));
                                }
                                rt.label(
                                    egui::RichText::new(format_bytes(h.size))
                                        .monospace()
                                        .size(9.0)
                                        .color(muted),
                                );
                            });
                        });
                        if !h.snippet.is_empty() {
                            box_ui.label(
                                egui::RichText::new(truncate_str(&h.snippet, 62))
                                    .monospace()
                                    .size(9.2)
                                    .color(c32(203, 213, 225, 240)),
                            );
                        }
                        if h.kind == SearchHitKind::DuplicateGroup {
                            for dp in h.duplicate_paths.iter().take(4) {
                                box_ui.label(
                                    egui::RichText::new(format!("  • {}", dp.display()))
                                        .monospace()
                                        .size(8.8)
                                        .color(muted),
                                );
                            }
                        }
                    });
                ui_row.add_space(3.0);
            };

            match ui.search_group {
                SearchGroup::Flat => {
                    for (orig_idx, h) in &ordered {
                        draw_hit_row(
                            sc,
                            *orig_idx,
                            h,
                            *orig_idx == ui.search_selected_hit,
                            &mut clicked_hit,
                        );
                    }
                }
                SearchGroup::Folder => {
                    let mut groups: BTreeMap<String, (NodeId, Vec<(usize, SearchHit)>)> =
                        BTreeMap::new();
                    for (orig_idx, h) in ordered {
                        let key = if h.folder_rel.is_empty() {
                            tree.root().name.clone()
                        } else {
                            h.folder_rel.clone()
                        };
                        groups
                            .entry(key)
                            .or_insert_with(|| (h.folder_id, Vec::new()))
                            .1
                            .push((orig_idx, h));
                    }
                    for (folder_lbl, (fid, items)) in groups {
                        sc.horizontal(|fh| {
                            if fh
                                .selectable_label(
                                    fid == state.active_id,
                                    egui::RichText::new(format!(
                                        "■ {} ({})",
                                        truncate_str(&folder_lbl, 34),
                                        items.len()
                                    ))
                                    .monospace()
                                    .strong()
                                    .size(9.8)
                                    .color(cyan),
                                )
                                .on_hover_text("Jump 3D camera to this folder voxel")
                                .clicked()
                            {
                                jump_folder = Some(fid);
                            }
                        });
                        for (orig_idx, h) in &items {
                            draw_hit_row(
                                sc,
                                *orig_idx,
                                h,
                                *orig_idx == ui.search_selected_hit,
                                &mut clicked_hit,
                            );
                        }
                        sc.add_space(4.0);
                    }
                }
                SearchGroup::FileType => {
                    let mut groups: BTreeMap<&'static str, Vec<(usize, SearchHit)>> =
                        BTreeMap::new();
                    for (orig_idx, h) in ordered {
                        groups
                            .entry(h.category.label())
                            .or_default()
                            .push((orig_idx, h));
                    }
                    for (cat_lbl, items) in groups {
                        sc.label(
                            egui::RichText::new(format!("{} ({})", cat_lbl, items.len()))
                                .monospace()
                                .strong()
                                .size(9.8)
                                .color(amber),
                        );
                        for (orig_idx, h) in &items {
                            draw_hit_row(
                                sc,
                                *orig_idx,
                                h,
                                *orig_idx == ui.search_selected_hit,
                                &mut clicked_hit,
                            );
                        }
                        sc.add_space(4.0);
                    }
                }
            }
        });

    if let Some(fid) = jump_folder {
        state.navigate_along_tree(fid);
    }
    if let Some((orig_idx, hit, open_ide)) = clicked_hit {
        ui.search_selected_hit = orig_idx;
        focus_search_hit(state, ui, &hit, open_ide, now);
    }
}
