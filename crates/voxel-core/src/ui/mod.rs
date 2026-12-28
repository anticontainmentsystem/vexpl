mod actions;
mod git_panel;
mod live_diff;
mod minimap;
mod modals;
mod previews;
mod right_panel;
mod search_panel;
mod state;
mod syntax;
mod telemetry;
mod terminal_panel;
mod widget_library;

pub use state::*;
use actions::{apply_new_root, execute_action, render_toasts_and_notices, request_set_root};
use git_panel::render_git_drawer_tab;
use live_diff::{
    changed_line_markers, compute_live_diff, render_live_diff_lines, render_side_by_side_diff,
};
use minimap::{render_minimap_canvas_and_footer, render_pan_minimap};
use modals::render_modals;
use previews::{rich_preview_kind_for_path, RichPreviewKind};
use right_panel::render_right_widgets_panel;
use search_panel::{
    poll_background_search, render_search_drawer_tab, trigger_workspace_search,
};
use syntax::{highlight_code_job_with_search_and_diff, CodeLang};
use telemetry::render_callouts_and_telemetry_console;
use terminal_panel::render_terminal_drawer_tab;
use widget_library::{
    apply_overlay_mode_by_name, poll_widget_pickers,
    render_custom_widget_overlays_and_voxel_badges, render_installed_optional_and_custom_widgets,
    render_widget_library_modal,
};

use crate::agent_bridge::{
    bridge_info_file_path, detect_lan_ipv4, generate_lan_token, has_vexpl_agents_md_block,
    has_vexpl_connect_doc, install_harness_hook, install_universal_hook_script,
    install_vexpl_agents_md_block, is_harness_hook_installed, onboarding_prompt_text,
    remote_onboarding_prompt_text, remove_harness_hook, remove_vexpl_agents_md_block,
    save_registered_agents, universal_hook_one_liner, universal_hook_script_path,
    write_bridge_info_file, write_vexpl_connect_doc, AgentBridgeEvent, HarnessTarget,
    RegisteredAgent,
};
use crate::archives::{copy_dir_recursive, create_zip_from_files};
use crate::cache::{clear_all_cache, delete_cache_entry, load_tree_snapshot, save_tree_snapshot};
use crate::classifier::{custom_rules_path, save_custom_rules};
use crate::hotkeys::{
    Action, AppActionEvent, HotkeyStore, ALL_ACTIONS, ALL_HOTKEY_CATEGORIES,
};
use crate::integrations::{
    inspect_ai_model_file, inspect_git_repo, install_mcpmount_windows, launch_desktop_app,
    launch_ide_target, launch_markdown_app, pick_free_windows_drive_letter,
    scaffold_workspace_blueprint, scan_ai_ecosystem_blocking, scan_markdown_folder,
    MarkdownDocSummary, WorkspaceBlueprint, ALL_BLUEPRINTS,
};
use crate::vault::{
    audit_folder_secrets, encryption_backend_label, export_vault_to_dotenv,
    generate_dotenv_example, import_dotenv_into_vault, load_vault, now_epoch_ms, save_vault,
    shield_gitignore, vault_dir, SecretEntry, SecretGroup, ALL_SECRET_GROUPS,
};
use crate::platform::{PlatformHandle, TerminalKind, VirtualFolderSpec};
use crate::scanner::{
    format_bytes, format_datetime, format_number, list_direct_files, nat_cmp, truncate_str,
    ActivityKind, Category, DirectFileEntry, NodeId, WatcherCommand, ALL_CATEGORIES,
};
use crate::scene::{face_label, VoxelWorldState, DEFAULT_CAMERA_Z, MAX_CAMERA_Z, MIN_CAMERA_Z};
use crate::settings::{AppSettings, CacheExitPolicy, RightWidgetKind};
use crate::textures::{FaceKind, VoxelTextureCache};
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[allow(clippy::too_many_arguments)]
pub fn render_hud_system(
    mut contexts: EguiContexts,
    time: Res<Time>,
    platform: Res<PlatformHandle>,
    agent_bridge: Res<crate::AgentBridgeResource>,
    mut state: ResMut<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut hotkeys: ResMut<HotkeyStore>,
    mut action_events: EventReader<AppActionEvent>,
    mut tex_cache: ResMut<VoxelTextureCache>,
    mut images: ResMut<Assets<Image>>,
    fs_cmd: Res<FsCommandSender>,
    scan_cancel: Res<crate::ScanCancelHandle>,
) {
    let ctx = contexts.ctx_mut();
    let now = time.elapsed_secs_f64();
    if !ui.boot_sentinel_cleared && now >= 2.0 {
        AppSettings::clear_boot_sentinel(&platform.0.config_dir());
        ui.boot_sentinel_cleared = true;
    }
    // Quiet single background update check 4s after launch (when auto_check_updates is enabled)
    if ui.auto_check_updates && !ui.auto_update_check_done && now >= 4.0 {
        ui.auto_update_check_done = true;
        ui.trigger_update_check();
    }
    // Poll async GitHub Release update check & download channels
    let update_check_msg = ui
        .update_check_rx
        .lock()
        .ok()
        .and_then(|rx| rx.try_recv().ok());
    if let Some(res) = update_check_msg {
        ui.update_checking = false;
        match res {
            crate::updater::UpdateCheckResult::Ready(info) => {
                if info.is_newer {
                    let msg = format!(
                        "↑ New VEXPL update available: v{} (Help → Check for Updates…)",
                        info.version
                    );
                    ui.push_notification(msg, false);
                }
                ui.update_info = Some(info);
                ui.update_error = None;
            }
            crate::updater::UpdateCheckResult::Error(err) => {
                // Only surface error if user explicitly opened the Update Center
                if ui.show_update_modal {
                    ui.update_error = Some(err);
                }
            }
        }
    }
    let update_dl_msg = ui
        .update_dl_rx
        .lock()
        .ok()
        .and_then(|rx| rx.try_recv().ok());
    if let Some(res) = update_dl_msg {
        ui.update_downloading = false;
        match res {
            crate::updater::UpdateDownloadResult::Ready {
                file_path,
                sha256_verified,
                sha256_hex,
            } => {
                ui.update_downloaded = Some((file_path, sha256_verified, sha256_hex));
                ui.update_error = None;
            }
            crate::updater::UpdateDownloadResult::Error(err) => {
                ui.update_error = Some(err);
            }
        }
    }
    if !ui.style_applied {
        apply_studio_theme(ctx, if ui.match_rf_accent { ui.rf_accent_rgb } else { None });
        ui.style_applied = true;
    }
    ensure_brand_textures(ctx, &mut ui);

    // Live RustyFiles accent theme poll every 2.0s ("One look with RustyFiles")
    if ui.match_rf_accent && ui.rustyfiles_exe.is_some() && (now - ui.last_rf_theme_poll) > 2.0 {
        ui.last_rf_theme_poll = now;
        let fresh = platform.0.rustyfiles_accent_color();
        if fresh != ui.rf_accent_rgb {
            ui.rf_accent_rgb = fresh;
            apply_studio_theme(ctx, ui.rf_accent_rgb);
        }
    }

    // Process keyboard-triggered actions from HotkeyStore
    let triggered: Vec<Action> = action_events.read().map(|e| e.0).collect();
    for action in triggered {
        execute_action(
            action,
            &platform,
            &agent_bridge,
            &mut state,
            &mut ui,
            &mut tex_cache,
            &mut images,
            &fs_cmd,
            now,
        );
    }

    // Drain async worker notifications (e.g. rustyfiles convert)
    let mut async_msgs = Vec::new();
    if let Ok(rx) = ui.async_msg_rx.lock() {
        while let Ok(item) = rx.try_recv() {
            async_msgs.push(item);
        }
    }
    for (msg, is_err) in async_msgs {
        ui.push_notification(msg.clone(), is_err);
        state.status_toast = Some((msg, now, is_err));
    }

    // Drain background AI ecosystem scan snapshot
    let mut fresh_ai_snap = None;
    if let Ok(rx) = ui.ai_scan_rx.lock() {
        while let Ok(snap) = rx.try_recv() {
            fresh_ai_snap = Some(snap);
        }
    }
    if let Some(snap) = fresh_ai_snap {
        ui.ai_snapshot = snap;
        ui.ai_scan_in_progress = false;
        ui.mcpmount_installing = false;
    }

    // Drain background Git repo inspector result
    let mut fresh_git = None;
    if let Ok(rx) = ui.git_scan_rx.lock() {
        while let Ok(res) = rx.try_recv() {
            fresh_git = Some(res);
        }
    }
    if let Some((folder, info)) = fresh_git {
        if folder == ui.git_cache_folder {
            ui.git_info = info;
            state.sync_git_overlay(ui.git_info.as_ref());
        }
    }
    // Drain background Git remote operation (Fetch / Pull / Push)
    let mut remote_done: Option<(String, Result<String, String>)> = None;
    if let Ok(rx) = ui.git_remote_rx.lock() {
        while let Ok(res) = rx.try_recv() {
            remote_done = Some(res);
        }
    }
    if let Some((op_name, res)) = remote_done {
        ui.git_remote_busy = None;
        match res {
            Ok(msg) => {
                ui.push_notification(msg.clone(), false);
                state.status_toast = Some((msg, now, false));
                ui.git_cache_folder.clear();
                if op_name == "Pull" {
                    let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                        include_system: state.include_system,
                        include_symlinks: state.include_symlinks,
                    });
                }
            }
            Err(err) => {
                ui.push_notification(err.clone(), true);
                state.status_toast = Some((err, now, true));
            }
        }
    }
    // Poll Built-In Embedded Terminal streaming output
    ui.terminal.poll();
    poll_widget_pickers(&platform, &mut ui);
    if ui.terminal.is_running() {
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
    }
    // Ctrl+` toggles the Built-In Terminal drawer synced to the focused 3D voxel
    if !ctx.wants_keyboard_input()
        && ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Backtick))
    {
        if ui.drawer_open && ui.drawer_tab == DrawerTab::Terminal {
            ui.drawer_open = false;
        } else {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Terminal;
            ui.request_focus_terminal = true;
        }
    }
    // Keep 3D Size Heatmap normalized weights synced whenever the scanned tree changes
    if let Some(ref t) = state.tree {
        if state.node_size_norm.len() != t.nodes.len() {
            state.recompute_size_heatmap();
            if ui.git_info.is_some() {
                state.sync_git_overlay(ui.git_info.as_ref());
            }
        }
    }
    // Keep Git repo status fresh when entering a new repo or after explicit refresh
    // (avoid re-spawning `git status` on every single voxel click inside the same repo!)
    if let Some(ref t) = state.tree {
        if let Some(active_node) = t.nodes.get(state.active_id.min(t.nodes.len().saturating_sub(1))) {
            if ui.git_cache_folder != active_node.full_path {
                let same_repo = ui
                    .git_info
                    .as_ref()
                    .map(|g| active_node.full_path.starts_with(&g.repo_root))
                    .unwrap_or(false);
                ui.git_cache_folder = active_node.full_path.clone();
                if !same_repo {
                    ui.git_info = None;
                    let target_p = active_node.full_path.clone();
                    let tx = ui.git_scan_tx.clone();
                    std::thread::spawn(move || {
                        let info = inspect_git_repo(&target_p);
                        let _ = tx.send((target_p, info));
                    });
                }
            }
        }
    }

    // Drain live AI Agent Onboarding Bridge events (POST /register, /unregister, /event, /focus)
    let mut bridge_events = Vec::new();
    if let Ok(rx) = agent_bridge.0.rx.lock() {
        while let Ok(ev) = rx.try_recv() {
            bridge_events.push(ev);
        }
    }
    for ev in bridge_events {
        match ev {
            AgentBridgeEvent::Registered(agent) => {
                let name = agent.name.clone();
                if let Some(slot) = ui.registered_agents.iter_mut().find(|a| a.id == agent.id) {
                    *slot = agent;
                } else {
                    ui.registered_agents.push(agent);
                }
                state.fire_demo_pipe_pulses(ActivityKind::Agent);
                let msg = format!("AI Agent onboarded & connected: {name}");
                ui.push_notification(msg.clone(), false);
                state.status_toast = Some((msg, now, false));
            }
            AgentBridgeEvent::Unregistered(id) => {
                ui.registered_agents.retain(|a| a.id != id);
            }
            AgentBridgeEvent::Activity { path, kind, source } => {
                state.record_activity(&path, kind, source);
            }
            AgentBridgeEvent::Search {
                agent,
                query,
                mode,
                hit_count,
                matched_folders,
                primary_path,
            } => {
                state.record_agent_search(
                    agent,
                    query,
                    mode,
                    hit_count,
                    matched_folders,
                    primary_path,
                    now,
                );
            }
            AgentBridgeEvent::FocusPath(target_path) => {
                let target_norm = normalize_path_cmp(&target_path);
                let found_id = state.tree.as_ref().and_then(|t| {
                    t.nodes
                        .iter()
                        .find(|n| normalize_path_cmp(&n.full_path) == target_norm)
                        .map(|n| n.id)
                });
                if let Some(nid) = found_id {
                    state.navigate_to(nid);
                }
            }
            AgentBridgeEvent::WidgetRegister(def) => {
                let def = *def;
                let name = def.name.clone();
                ui.widgets.upsert_live_widget(def, &platform.0.config_dir());
                ui.right_panel_open = true;
                let msg = format!("Live custom widget registered: {name}");
                ui.push_notification(msg.clone(), false);
                state.status_toast = Some((msg, now, false));
            }
            AgentBridgeEvent::WidgetState {
                id,
                status_badge,
                rows,
                actions,
                overlay,
            } => {
                ui.widgets
                    .update_live_widget_state(&id, status_badge, rows, actions, overlay);
            }
            AgentBridgeEvent::WidgetRemove(id) => {
                let _ = ui.widgets.remove_custom_widget(&id, &platform.0.config_dir());
            }
            AgentBridgeEvent::HookToast { message, is_alert } => {
                ui.push_notification(message.clone(), is_alert);
                state.status_toast = Some((message, now, is_alert));
            }
            AgentBridgeEvent::HookSetView(mode) => {
                apply_overlay_mode_by_name(&mut state, &mode);
            }
            AgentBridgeEvent::HookSetBackdrop(patch) => {
                ui.widgets
                    .apply_backdrop_patch(&patch, &platform.0.config_dir());
            }
            AgentBridgeEvent::HookUpsertVoxelBadge(mut badge) => {
                if let Some(ttl) = badge.expires_at {
                    badge.expires_at = Some(now + ttl);
                }
                ui.widgets.upsert_voxel_badge(badge);
            }
            AgentBridgeEvent::HookRemoveVoxelBadge(id) => {
                ui.widgets.remove_voxel_badge(&id);
            }
            AgentBridgeEvent::AgentSettingsPatch(patch) => {
                let cfg_dir = platform.0.config_dir();
                if let Some(v) = patch.drawer_open {
                    ui.drawer_open = v;
                }
                if let Some(v) = patch.right_panel_open {
                    ui.right_panel_open = v;
                }
                if let Some(v) = patch.show_telemetry_terminal {
                    ui.show_telemetry_terminal = v;
                }
                if let Some(v) = patch.show_legend {
                    ui.show_legend = v;
                }
                if let Some(v) = patch.show_controls_widget {
                    ui.show_controls_widget = v;
                }
                if let Some(v) = patch.show_notifications {
                    ui.show_notifications = v;
                }
                if let Some(v) = patch.minimap_pinned {
                    ui.minimap_pinned = v;
                }
                if let Some(w) = patch.left_panel_width {
                    ui.left_panel_width = w.clamp(280.0, 560.0);
                }
                if let Some(w) = patch.right_panel_width {
                    ui.right_panel_width = w.clamp(268.0, 440.0);
                }
                if let Some(v) = patch.include_system {
                    state.include_system = v;
                }
                if let Some(v) = patch.include_symlinks {
                    state.include_symlinks = v;
                }
                if let Some(v) = patch.direct_only {
                    state.direct_only = v;
                }
                if let Some(v) = patch.editor_follow_agent {
                    ui.editor_follow_agent = v;
                }
                if let Some(v) = patch.editor_highlight_changes {
                    ui.editor_highlight_changes = v;
                }
                if let Some(v) = patch.match_rf_accent {
                    ui.match_rf_accent = v;
                }
                if let Some(v) = patch.prefer_rustyfiles_fm {
                    ui.prefer_rustyfiles_fm = v;
                }
                if let Some(v) = patch.auto_check_updates {
                    ui.auto_check_updates = v;
                }
                if let Some(ref s) = patch.pan_mouse_button {
                    state.pan_mouse_button = crate::settings::PanMouseButton::from_str(s);
                }
                if let Some(ref s) = patch.pan_hold_key {
                    state.pan_hold_key = crate::settings::PanHoldKey::from_str(s);
                }
                if let Some(v) = patch.follow_ai_camera {
                    state.follow_ai_camera = v;
                }
                if let Some(v) = patch.follow_ai_searches {
                    state.follow_ai_searches = v;
                }
                if let Some(v) = patch.auto_turn_face {
                    state.auto_turn_face = v;
                }
                if let Some(v) = patch.cache_enabled {
                    ui.cache_enabled = v;
                }
                if let Some(ref d) = patch.cache_dir {
                    ui.cache_dir = if d.trim().is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(d.trim()))
                    };
                }
                if let Some(ref pol) = patch.cache_exit_policy {
                    ui.cache_exit_policy = crate::settings::CacheExitPolicy::from_str(pol);
                }
                if let Some(ref ord) = patch.right_widget_order {
                    ui.right_widget_order =
                        crate::settings::RightWidgetKind::parse_order(&ord.join(","));
                }
                if let Some(ref pins) = patch.pinned_folders {
                    ui.pinned_folders = pins.iter().map(PathBuf::from).collect();
                }
                if let Some(ref tabs) = patch.workspace_tabs {
                    let valid: Vec<WorkspaceTab> = tabs
                        .iter()
                        .take(8)
                        .map(PathBuf::from)
                        .filter(|p| p.is_dir())
                        .map(WorkspaceTab::from_root)
                        .collect();
                    if !valid.is_empty() {
                        ui.workspace_tabs = valid;
                    }
                }
                if let Some(v) = patch.lan_bridge_enabled {
                    if v && ui.lan_bridge_token.trim().is_empty() {
                        ui.lan_bridge_token = generate_lan_token();
                    }
                    if agent_bridge
                        .0
                        .set_lan_bridge(v, &ui.lan_bridge_token)
                        .is_ok()
                    {
                        ui.lan_bridge_enabled = v;
                    }
                }
                if let Some(ref vm) = patch.view_mode {
                    apply_overlay_mode_by_name(&mut state, vm);
                }
                if let Some(ref dt) = patch.drawer_tab {
                    match dt.trim().to_ascii_lowercase().as_str() {
                        "files" => ui.drawer_tab = DrawerTab::Files,
                        "search" => ui.drawer_tab = DrawerTab::Search,
                        "git" => ui.drawer_tab = DrawerTab::Git,
                        "terminal" | "term" => ui.drawer_tab = DrawerTab::Terminal,
                        "create" => ui.drawer_tab = DrawerTab::Create,
                        "specs" => ui.drawer_tab = DrawerTab::Specs,
                        "ai" | "mcp" | "aihub" => ui.drawer_tab = DrawerTab::AiHub,
                        "rustyfiles" | "rf" => ui.drawer_tab = DrawerTab::RustyFiles,
                        "markdown" | "docs" => ui.drawer_tab = DrawerTab::Markdown,
                        _ => {}
                    }
                }
                if let Some(v) = patch.follow_rustyfiles {
                    ui.follow_rustyfiles = v;
                }
                if let Some(v) = patch.sync_vexpl_to_rf {
                    ui.sync_vexpl_to_rf = v;
                }
                if let Some(v) = patch.follow_rf_auto_root {
                    ui.follow_rf_auto_root = v;
                }
                if let Some(ref bp) = patch.backdrop {
                    ui.widgets.apply_backdrop_patch(bp, &cfg_dir);
                }
                if let Some(ref rp) = patch.root_path.as_ref().or(patch.saved_root.as_ref()) {
                    let pb = PathBuf::from(rp.trim());
                    if pb.is_dir() {
                        request_set_root(pb, &platform, &mut ui, &mut state, &fs_cmd, now);
                    }
                }
                ui.persist_full_state(&cfg_dir, &state);
                state.status_toast = Some((
                    "Agent updated VEXPL settings (Ctrl+Alt+Shift+Z to revert)".into(),
                    now,
                    false,
                ));
            }
            AgentBridgeEvent::AgentSettingsRevert => {
                actions::revert_settings_live(&platform, &agent_bridge, &mut state, &mut ui, &fs_cmd, now);
            }
            AgentBridgeEvent::AgentReloadWidgets { id, installed } => {
                let cfg_dir = platform.0.config_dir();
                ui.widgets.reload_disk_widgets(&cfg_dir);
                let msg = if installed {
                    format!("Agent installed external widget '{id}'")
                } else {
                    format!("Agent uninstalled external widget '{id}'")
                };
                ui.push_notification(msg.clone(), false);
                state.status_toast = Some((msg, now, false));
            }
            AgentBridgeEvent::AgentLibraryWidget { id, install } => {
                let cfg_dir = platform.0.config_dir();
                let kind_opt = match id.trim().to_ascii_lowercase().as_str() {
                    "backdrop_customizer" | "backdrop" => {
                        Some(crate::widgets::OptionalWidgetKind::BackdropCustomizer)
                    }
                    "storage_meter" | "storage" => {
                        Some(crate::widgets::OptionalWidgetKind::StorageMeter)
                    }
                    "quick_scripts" | "scripts" => {
                        Some(crate::widgets::OptionalWidgetKind::QuickScripts)
                    }
                    "session_pulse" | "pulse" => {
                        Some(crate::widgets::OptionalWidgetKind::SessionPulse)
                    }
                    _ => None,
                };
                if let Some(kind) = kind_opt {
                    if install {
                        ui.widgets.install_optional(kind, &cfg_dir);
                    } else {
                        ui.widgets.uninstall_optional(kind, &cfg_dir);
                    }
                    let msg = format!(
                        "Agent {} library widget '{}'",
                        if install { "installed" } else { "uninstalled" },
                        kind.id()
                    );
                    state.status_toast = Some((msg, now, false));
                }
            }
        }
    }

    // Poll background machine watchdogs scan
    let mut wd_snap: Option<crate::watchdog::MachineWatchdogSnapshot> = None;
    if let Ok(rx) = ui.watchdog_scan_rx.lock() {
        while let Ok(s) = rx.try_recv() {
            wd_snap = Some(s);
        }
    }
    if let Some(snap) = wd_snap {
        ui.machine_watchdogs = Some(snap);
        ui.watchdog_scan_in_progress = false;
    }

    // Poll background search engine so 3D voxel highlights & Search Panel update immediately
    poll_background_search(&mut state, &mut ui);

    // Keep live bridge GET /onboarding, GET /status, GET /map, POST /search, and bridge.json synced
    let mut bridge_file_snapshot: Option<crate::agent_bridge::SharedWorkspaceState> = None;
    if let Ok(mut shared) = agent_bridge.0.shared_state.lock() {
        let prev_root = shared.root_path.clone();
        let prev_active = shared.active_folder.clone();
        let prev_agent_count = shared.agent_count;
        shared.agent_count = ui.registered_agents.len();
        let cur_agent_names: Vec<String> = ui
            .registered_agents
            .iter()
            .map(|a| a.name.clone())
            .collect();
        if shared.registered_agent_names != cur_agent_names {
            shared.registered_agent_names = cur_agent_names;
        }
        shared.agent_full_control = ui.agent_full_control;
        shared.agent_widget_install = ui.agent_widget_install;
        shared.settings_json = build_full_settings_snapshot_json(&ui, &state);
        shared.active_node_id = state.active_id;
        shared.active_widgets = ui
            .widgets
            .custom_widgets
            .iter()
            .map(|w| (w.id.clone(), w.name.clone()))
            .collect();
        shared.widget_states = ui
            .widgets
            .custom_widgets
            .iter()
            .map(|w| (w.id.clone(), w.state_values.clone()))
            .collect();
        let next_view = match state.overlay_mode {
            crate::scene::VoxelOverlayMode::Standard => "standard",
            crate::scene::VoxelOverlayMode::Git => "git",
            crate::scene::VoxelOverlayMode::Size => "size",
            crate::scene::VoxelOverlayMode::Heat => "heat",
        };
        if !shared.overlay_mode_name.is_empty() && shared.overlay_mode_name != next_view {
            shared.event_seq = shared.event_seq.wrapping_add(1).max(1);
            let seq = shared.event_seq;
            shared.event_log.push((
                seq,
                "view_changed".to_string(),
                format!("{{\"mode\":\"{next_view}\"}}"),
            ));
        }
        shared.overlay_mode_name = next_view.to_string();
        shared.backdrop_mode_name = ui.widgets.backdrop.mode.as_str().to_string();
        shared.grid_visible = ui.widgets.backdrop.effective_grid_visible();
        shared.labyrinth_active = false;
        let tc = &state.telemetry_counters;
        let prev_tel_sum: u64 = shared.telemetry_counts.iter().sum();
        let cur_tel_sum = tc.created + tc.modified + tc.removed + tc.reads + tc.searches + tc.alerts;
        shared.telemetry_counts = [
            tc.created,
            tc.modified,
            tc.removed,
            tc.reads,
            tc.searches,
            tc.alerts,
        ];
        shared.watchdog_unack = state.watchdog.unacknowledged_count();
        shared.recent_telemetry = state
            .telemetry_lines
            .iter()
            .take(12)
            .map(|e| {
                (
                    format!("{:?}", e.kind),
                    e.callsign.clone(),
                    e.actor.clone(),
                    e.file_label.clone(),
                    e.is_alert,
                )
            })
            .collect();
        if cur_tel_sum > prev_tel_sum {
            if let Some(ev) = state.telemetry_lines.front() {
                shared.event_seq = shared.event_seq.wrapping_add(1).max(1);
                let seq = shared.event_seq;
                shared.event_log.push((
                    seq,
                    if ev.is_alert { "watchdog_alert" } else { "file_event" }.to_string(),
                    format!(
                        "{{\"kind\":\"{:?}\",\"callsign\":\"{}\",\"actor\":\"{}\",\"file\":\"{}\",\"is_alert\":{}}}",
                        ev.kind,
                        crate::agent_bridge::json_escape(&ev.callsign),
                        crate::agent_bridge::json_escape(&ev.actor),
                        crate::agent_bridge::json_escape(&ev.file_label),
                        ev.is_alert
                    ),
                ));
            }
        }
        if shared.event_log.len() > 120 {
            let drop_n = shared.event_log.len() - 120;
            shared.event_log.drain(0..drop_n);
        }
        if ui.search_pin_for_agents {
            shared.active_search_query = ui.search_query.trim().to_string();
            shared.pinned_hits = ui
                .search_results
                .hits
                .iter()
                .take(15)
                .map(|h| h.full_path.to_string_lossy().to_string())
                .collect();
        } else {
            shared.active_search_query.clear();
            shared.pinned_hits.clear();
        }
        if let Some(ref git) = ui.git_info {
            shared.git_branch = git.branch.clone();
            shared.git_head_commit = git
                .recent_commits
                .first()
                .map(|c| c.short_hash.clone())
                .unwrap_or_default();
            if shared.git_dirty_files != git.changed_files {
                shared.git_dirty_files = git.changed_files.clone();
                shared.dirty_paths = git
                    .changed_files
                    .iter()
                    .map(|rel| {
                        git.repo_root
                            .join(rel)
                            .to_string_lossy()
                            .replace('\\', "/")
                            .to_ascii_lowercase()
                    })
                    .collect();
            }
        } else {
            shared.git_branch.clear();
            shared.git_head_commit.clear();
            shared.git_dirty_files.clear();
            shared.dirty_paths.clear();
        }
        if let Some(ref t) = state.tree {
            shared.root_path = t.root_path.clone();
            if let Some(n) = t.nodes.get(state.active_id) {
                shared.active_folder = n.full_path.clone();
                shared.active_name = n.name.clone();
            }
            if shared.tree.is_none() || ui.bridge_synced_tree_gen != t.generation {
                shared.tree = Some(std::sync::Arc::new(t.clone()));
                ui.bridge_synced_tree_gen = t.generation;
            }
        }
        if shared.root_path != prev_root
            || shared.active_folder != prev_active
            || shared.agent_count != prev_agent_count
        {
            bridge_file_snapshot = Some(shared.clone());
        }
    }
    if let Some(ref snap) = bridge_file_snapshot {
        let _ = write_bridge_info_file(agent_bridge.0.port, &agent_bridge.0.config_dir, snap);
    }

    // Auto-record new status toasts & live folder syncs into the Right Notifications panel
    if let Some((ref msg, ts, is_err)) = state.status_toast {
        let already = ui
            .last_toast_recorded
            .as_ref()
            .map_or(false, |(m, t)| m == msg && (*t - ts).abs() < 0.001);
        if !already {
            ui.last_toast_recorded = Some((msg.clone(), ts));
            ui.push_notification(msg.clone(), is_err);
        }
    }
    if state.hot_update_count > ui.last_hot_update_recorded {
        ui.last_hot_update_recorded = state.hot_update_count;
        ui.push_notification(
            format!("Folder sync #{} refreshed from disk", state.hot_update_count),
            false,
        );
    }

    // Sync voxel face snaps with the Left Operations Panel!
    // Back face = Folder Ops & Properties · Left face = Create & Paste · Right face = Open & Edit files
    if let Some(snapped) = state.face_just_snapped.take() {
        match snapped {
            FaceKind::Back => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Specs;
            }
            FaceKind::Left => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Create;
            }
            FaceKind::Right => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Files;
            }
            FaceKind::Top | FaceKind::Bottom => {
                ui.drawer_open = true;
                ui.drawer_tab = DrawerTab::Specs;
            }
            _ => {}
        }
    }

    // Complete any pending follow target once the newly switched root finishes scanning
    if let Some(pending_path) = ui.pending_follow_target.clone() {
        if !state.is_scanning {
            if let Some(ref tree) = state.tree {
                let target_norm = normalize_path_cmp(&pending_path);
                if let Some(node) = tree
                    .nodes
                    .iter()
                    .find(|n| normalize_path_cmp(&n.full_path) == target_norm)
                {
                    let tid = node.id;
                    let tname = node.name.clone();
                    state.set_active_immediate(tid);
                    ui.pending_follow_target = None;
                    ui.push_notification(format!("Followed RustyFiles → {tname}"), false);
                }
            }
        }
    }

    // Refresh RustyFiles running state + two-way Color Tags (`tags.json`) every 2.5s and project onto 3D voxel badges
    if ui.rustyfiles_exe.is_some() && (now - ui.rf_tags_poll) > 2.5 {
        ui.rf_tags_poll = now;
        ui.rf_is_running = platform.0.is_rustyfiles_running();
        ui.rf_tags = platform.0.rustyfiles_tags();
        ui.widgets
            .voxel_badges
            .retain(|b| !b.id.starts_with("rf-tag-"));
        let mut new_rf_badges = Vec::new();
        if let Some(ref tree) = state.tree {
            for node in &tree.nodes {
                let tags = ui.rf_tags.tags_for_path(&node.full_path);
                if let Some(first) = tags.first() {
                    let label = if tags.len() > 1 {
                        format!("RF: {} +{}", first.name, tags.len() - 1)
                    } else {
                        format!("RF: {}", first.name)
                    };
                    new_rf_badges.push(crate::widgets::CustomVoxelBadge {
                        id: format!("rf-tag-{}", node.id),
                        path: node.full_path.to_string_lossy().to_string(),
                        label,
                        rgb: first.rgb,
                        expires_at: None,
                    });
                }
            }
        }
        for badge in new_rf_badges {
            ui.widgets.upsert_voxel_badge(badge);
        }
    }

    // Refresh RustyFiles live panes & tabs snapshot (read-only) when RustyFiles tab is open or Follow is active
    if ui.rustyfiles_exe.is_some()
        && ((ui.drawer_open && ui.drawer_tab == DrawerTab::RustyFiles) || ui.follow_rustyfiles)
        && (now - ui.rf_live_state_poll) > 0.85
    {
        ui.rf_live_state_poll = now;
        ui.rf_live_state = platform.0.rustyfiles_live_state();
    }

    // Live "Follow RustyFiles" camera sync (RustyFiles -> VEXPL, polls every 0.25s with anti-loop suppression)
    if ui.follow_rustyfiles
        && ui.rustyfiles_exe.is_some()
        && state.tree.is_some()
        && now >= ui.suppress_rf_pull_until
        && (now - ui.last_rf_poll_time) > 0.25
    {
        ui.last_rf_poll_time = now;
        let active_rf_opt = match ui.rf_pane_follow_mode {
            1 => ui
                .rf_live_state
                .left_pane
                .clone()
                .or_else(|| platform.0.rustyfiles_active_folder()),
            2 => ui
                .rf_live_state
                .right_pane
                .clone()
                .or_else(|| ui.rf_live_state.left_pane.clone())
                .or_else(|| platform.0.rustyfiles_active_folder()),
            _ => {
                if ui.rf_live_state.state_api_live {
                    if ui.rf_live_state.active_pane == 1 {
                        ui.rf_live_state
                            .right_pane
                            .clone()
                            .or_else(|| ui.rf_live_state.left_pane.clone())
                    } else {
                        ui.rf_live_state.left_pane.clone()
                    }
                    .or_else(|| platform.0.rustyfiles_active_folder())
                } else {
                    platform.0.rustyfiles_active_folder()
                }
            }
        };
        if let Some(active_rf_path) = active_rf_opt {
            let active_norm = normalize_path_cmp(&active_rf_path);
            let prev_norm = ui
                .last_rf_seen_path
                .as_ref()
                .map(|p| normalize_path_cmp(p));
            if prev_norm.as_deref() != Some(active_norm.as_str()) {
                ui.last_rf_seen_path = Some(active_rf_path.clone());
                // Record as already synced so VEXPL->RF direction won't echo it back!
                ui.last_vexpl_synced_path = Some(active_rf_path.clone());
                ui.pending_vexpl_push = None;
                ui.rf_recent_cache = platform.0.rustyfiles_recent_folders(16);

                let matched_id = state.tree.as_ref().and_then(|tree| {
                    tree.nodes
                        .iter()
                        .find(|n| normalize_path_cmp(&n.full_path) == active_norm)
                        .map(|n| (n.id, n.name.clone()))
                });

                if let Some((target_id, target_name)) = matched_id {
                    ui.pending_follow_target = None;
                    if state.active_id != target_id {
                        state.navigate_to(target_id);
                        ui.push_notification(
                            format!("Followed RustyFiles → {target_name}"),
                            false,
                        );
                    }
                } else if ui.follow_rf_auto_root && active_rf_path.is_dir() {
                    if platform.0.is_root_drive(&active_rf_path) {
                        ui.push_notification(
                            format!(
                                "RustyFiles at {} (skipped full-drive auto-scan)",
                                active_rf_path.display()
                            ),
                            false,
                        );
                    } else {
                        ui.pending_follow_target = Some(active_rf_path.clone());
                        apply_new_root(
                            active_rf_path.clone(),
                            &platform,
                            &mut ui,
                            &mut state,
                            &fs_cmd,
                            now,
                            false,
                        );
                        ui.push_notification(
                            format!(
                                "Switching root to follow RustyFiles → {}",
                                active_rf_path.display()
                            ),
                            false,
                        );
                    }
                } else {
                    ui.push_notification(
                        format!(
                            "RustyFiles outside current root: {}",
                            active_rf_path.display()
                        ),
                        false,
                    );
                }
            }
        }
    }

    // Reverse live sync: VEXPL -> RustyFiles (0.55s settle debounce after pipe travel completes!)
    if ui.sync_vexpl_to_rf
        && ui.rustyfiles_exe.is_some()
        && state.pipe_travel.is_none()
        && !state.is_scanning
    {
        if let Some(ref tree) = state.tree {
            let aid = state.active_id.min(tree.nodes.len().saturating_sub(1));
            let cur_node = tree.node(aid);
            let cur_path = cur_node.full_path.clone();
            let cur_norm = normalize_path_cmp(&cur_path);
            let synced_norm = ui
                .last_vexpl_synced_path
                .as_ref()
                .map(|p| normalize_path_cmp(p));

            if synced_norm.as_deref() != Some(cur_norm.as_str()) {
                let arm_needed = ui
                    .pending_vexpl_push
                    .as_ref()
                    .map_or(true, |(p, _)| normalize_path_cmp(p) != cur_norm);
                if arm_needed {
                    ui.pending_vexpl_push = Some((cur_path.clone(), now));
                }
            }

            if let Some((push_path, armed_at)) = ui.pending_vexpl_push.clone() {
                if (now - armed_at) >= 0.55 {
                    ui.pending_vexpl_push = None;
                    ui.last_vexpl_synced_path = Some(push_path.clone());
                    ui.last_rf_seen_path = Some(push_path.clone());
                    ui.suppress_rf_pull_until = now + 1.5;

                    if platform.0.is_rustyfiles_running() {
                        match platform.0.sync_folder_to_rustyfiles(&push_path) {
                            Ok(_) => {
                                let label = push_path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| push_path.to_string_lossy().to_string());
                                ui.push_notification(
                                    format!("Synced RustyFiles → {label}"),
                                    false,
                                );
                            }
                            Err(err) => {
                                ui.push_notification(err, true);
                            }
                        }
                    }
                }
            }
        }
    } else {
        ui.pending_vexpl_push = None;
    }

    // Check if background native OS folder browser returned a chosen folder
    let mut picked_root: Option<PathBuf> = None;
    if let Ok(rx) = ui.browse_rx.lock() {
        while let Ok(p) = rx.try_recv() {
            picked_root = Some(p);
        }
    }
    if let Some(new_root) = picked_root {
        ui.browse_in_progress = false;
        if new_root.as_os_str().is_empty() {
            // User cancelled OS folder picker — clear all pending browse flags cleanly
            ui.browse_for_onboarding = false;
            ui.browse_for_cache_dir = false;
            ui.browse_for_new_tab = false;
            ui.browse_for_tab_idx = None;
            ui.browse_for_widget_folder = false;
        } else if ui.browse_for_widget_folder {
            ui.browse_for_widget_folder = false;
            ui.widget_import_input = new_root.to_string_lossy().to_string();
            let cfg_dir = platform.0.config_dir();
            match crate::widgets::import_widget_from_path(&new_root, &cfg_dir) {
                Ok(def) => {
                    let perms = def.permission_summary();
                    let name = def.name.clone();
                    ui.widgets.reload_disk_widgets(&cfg_dir);
                    let _ = ui.widgets.save_library_state(&cfg_dir);
                    ui.right_panel_open = true;
                    ui.push_notification(format!("Imported widget '{}' ({perms})", name), false);
                }
                Err(err) => ui.push_notification(format!("Widget import failed: {err}"), true),
            }
        } else if ui.browse_for_cache_dir && ui.show_cache_manager {
            ui.browse_for_cache_dir = false;
            ui.cache_dir_input = new_root.to_string_lossy().to_string();
        } else if ui.browse_for_onboarding && ui.show_onboarding {
            ui.browse_for_onboarding = false;
            ui.onboarding_path_input = new_root.to_string_lossy().to_string();
        } else if let Some(target_idx) = ui.browse_for_tab_idx.take() {
            ui.browse_for_new_tab = false;
            if target_idx < ui.workspace_tabs.len() {
                ui.workspace_tabs[target_idx] = WorkspaceTab::from_root(new_root.clone());
                ui.active_workspace_tab = target_idx;
            }
            request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        } else if ui.browse_for_new_tab {
            ui.browse_for_new_tab = false;
            ui.snapshot_active_workspace_tab(&state);
            if let Some(idx) = ui
                .workspace_tabs
                .iter()
                .position(|t| t.root_path.as_os_str().eq_ignore_ascii_case(new_root.as_os_str()))
            {
                ui.active_workspace_tab = idx;
            } else {
                if ui.workspace_tabs.len() >= 8 {
                    ui.workspace_tabs.remove(0);
                }
                ui.workspace_tabs.push(WorkspaceTab::from_root(new_root.clone()));
                ui.active_workspace_tab = ui.workspace_tabs.len() - 1;
            }
            request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        } else {
            ui.browse_for_onboarding = false;
            ui.browse_for_cache_dir = false;
            ui.browse_for_new_tab = false;
            ui.browse_for_tab_idx = None;
            request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        }
    }

    // Drain live file events for the Inline / IDE Editor (tracks ONLY agent-touched files, plus live-reloads open files)
    while let Some(fev) = state.recent_agent_file_events.pop_front() {
        let ev_norm = normalize_path_cmp(&fev.path);
        if fev.is_agent && fev.path.is_file() {
            ui.agent_touched_files
                .retain(|f| normalize_path_cmp(&f.path) != ev_norm);
            ui.agent_touched_files.insert(
                0,
                AgentTouchedFile {
                    path: fev.path.clone(),
                    file_name: fev.file_name.clone(),
                    callsign: fev.callsign.clone(),
                    actor: fev.actor.clone(),
                    rgb: fev.rgb,
                    action_label: fev.action_label.clone(),
                    time_str: fev.time_str.clone(),
                },
            );
            ui.agent_touched_files.truncate(10);
        }

        // Silently snapshot pre-edit text on Read events so the next agent Edit immediately has a real Live Diff!
        let act_low = fev.action_label.to_ascii_lowercase();
        let is_read_ev = act_low.contains("read");
        let is_create_ev = act_low.contains("create");
        if is_read_ev && fev.path.is_file() {
            let meta_ok = fs::metadata(&fev.path)
                .map(|m| m.len() <= 512 * 1024)
                .unwrap_or(false);
            if meta_ok {
                if let Ok(read_txt) = fs::read_to_string(&fev.path) {
                    ui.record_file_baseline(&fev.path, &read_txt);
                }
            }
        }

        let is_currently_open = ui
            .editing_file_path
            .as_ref()
            .map_or(false, |p| normalize_path_cmp(p) == ev_norm);
        let panel_or_ide_visible =
            ui.show_ide_editor || ui.editing_file_path.is_some() || (ui.drawer_open && ui.drawer_tab == DrawerTab::Files);
        let should_follow_new = fev.is_agent
            && ui.editor_follow_agent
            && panel_or_ide_visible
            && !is_currently_open
            && !ui.editing_file_dirty;

        if (is_currently_open || should_follow_new) && fev.path.is_file() {
            let meta_ok = fs::metadata(&fev.path)
                .map(|m| m.len() <= 512 * 1024)
                .unwrap_or(false);
            if meta_ok {
                if let Ok(fresh_text) = fs::read_to_string(&fev.path) {
                    let badge = format!("[{}] {}", fev.callsign, fev.action_label);
                    if is_currently_open && ui.editing_file_dirty {
                        if fresh_text != ui.editing_file_content {
                            ui.editing_external_changed = Some((badge, fev.rgb));
                        }
                    } else if is_currently_open {
                        if fresh_text != ui.editing_file_content {
                            let (add_n, rem_n, dlines) =
                                compute_live_diff(&ui.editing_file_content, &fresh_text);
                            let first_ln = dlines.iter().find_map(|dl| match dl {
                                LiveDiffLine::Added(ln, _) | LiveDiffLine::Removed(ln, _) => {
                                    Some(*ln)
                                }
                                LiveDiffLine::Context(_, _) => None,
                            });
                            let old_text =
                                std::mem::replace(&mut ui.editing_file_content, fresh_text.clone());
                            ui.record_file_baseline(&fev.path, &old_text);
                            ui.editing_prev_content = old_text;
                            ui.editing_diff_stats = (add_n, rem_n);
                            ui.editing_live_diff = dlines;
                            ui.editing_diff_source = "vs Previous Edit".to_string();
                            ui.editing_focus_line = first_ln;
                            ui.editing_scroll_to_line = first_ln;
                            ui.editing_external_changed = None;
                            ui.editing_last_agent_badge =
                                Some((badge, fev.rgb, fev.time_str.clone(), now));
                            ui.sync_active_to_ide_tabs();
                        } else if fev.is_agent {
                            ui.editing_last_agent_badge =
                                Some((badge, fev.rgb, fev.time_str.clone(), now));
                        }
                    } else if should_follow_new {
                        ui.sync_active_to_ide_tabs();
                        ui.editing_file_path = Some(fev.path.clone());
                        ui.editing_prev_content = fresh_text.clone();
                        ui.editing_file_content = fresh_text.clone();
                        ui.editing_file_dirty = false;
                        ui.editing_live_diff.clear();
                        ui.editing_diff_stats = (0, 0);
                        ui.editing_diff_source.clear();
                        ui.editing_focus_line = None;
                        ui.editing_scroll_to_line = None;
                        ui.editing_external_changed = None;
                        ui.editing_last_agent_badge =
                            Some((badge, fev.rgb, fev.time_str.clone(), now));
                        // Immediately compute diff against prior baseline, prior tab, or Git HEAD!
                        ui.populate_best_diff_for_active(&fev.path, &fresh_text, is_create_ev);
                        ui.sync_active_to_ide_tabs();
                    }
                }
            }
        }
    }

    // Track whether egui owns pointer/keyboard.
    let modal_open = ui.show_onboarding
        || ui.show_set_root_modal
        || ui.pending_warn_root.is_some()
        || ui.show_hotkey_station
        || ui.show_file_rules_modal
        || ui.show_virtual_folders_modal
        || ui.show_cache_manager
        || ui.show_exit_cache_prompt
        || ui.show_watchdog_manager
        || ui.show_ide_editor
        || ui.md_editor_path.is_some()
        || ui.show_help_controls
        || ui.show_about_modal
        || ui.show_factory_reset_modal
        || ui.show_startup_recovery_modal
        || ui.show_update_modal
        || ui.show_widget_library;
    state.ui_wants_pointer = ctx.is_pointer_over_area() || ctx.wants_pointer_input();
    state.ui_blocks_pan = modal_open || ctx.wants_pointer_input() || ctx.is_using_pointer();
    state.ui_wants_keyboard = ctx.wants_keyboard_input();

    let tree_opt = state.tree.clone();
    let current_root_path = tree_opt
        .as_ref()
        .map(|t| t.root_path.clone())
        .unwrap_or_else(|| platform.0.default_root());
    let current_focus_path = tree_opt
        .as_ref()
        .and_then(|t| t.nodes.get(state.active_id))
        .map(|n| n.full_path.clone())
        .unwrap_or_else(|| current_root_path.clone());

    let mut pending_nav: Option<NodeId> = None;
    let mut pending_jump_instant: Option<NodeId> = None;
    let mut pending_flip = false;
    let mut pending_set_root: Option<PathBuf> = None;
    let mut pending_actions: Vec<Action> = Vec::new();
    let mut tab_switch_idx: Option<usize> = None;
    let mut tab_close_idx: Option<usize> = None;
    let mut tab_close_others_idx: Option<usize> = None;
    let mut tab_retarget_browse: Option<(usize, PathBuf)> = None;
    let mut tab_retarget_path: Option<(usize, PathBuf)> = None;
    let mut open_in_new_tab_path: Option<PathBuf> = None;
    if ui.workspace_tabs.is_empty() {
        if let Some(ref t) = tree_opt {
            ui.ensure_workspace_tab_for_root(&t.root_path);
        }
    }

    let hk_btn = |label: &str, action: Action, hotkeys: &HotkeyStore| -> egui::Button<'_> {
        let sc = hotkeys.label_for(action);
        if sc.is_empty() {
            egui::Button::new(label)
        } else {
            egui::Button::new(label).shortcut_text(sc)
        }
    };

    /* ---------------- 0. TOP IDE MENU BAR (File, Edit, Selection, View, Go, Terminal, Help) ---------------- */
    egui::TopBottomPanel::top("ide_menu_bar")
        .frame(
            egui::Frame::NONE
                .fill(c32(7, 11, 19, 248))
                .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 42)))
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ctx, |panel| {
            egui::menu::bar(panel, |mb| {
                mb.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
                if let Some(ref icon_tex) = ui.vexpl_icon_tex {
                    mb.add(
                        egui::Image::new((icon_tex.id(), egui::vec2(18.0, 18.0)))
                            .maintain_aspect_ratio(true),
                    );
                }
                mb.label(
                    egui::RichText::new("VEXPL")
                        .monospace()
                        .strong()
                        .size(12.0)
                        .color(c32(239, 247, 255, 255)),
                );
                mb.separator();

                // ---- FILE ----
                mb.menu_button("File", |m| {
                    m.set_min_width(300.0);
                    if m.add(hk_btn("New File…", Action::NewFile, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::NewFile);
                        m.close_menu();
                    }
                    if m.add(hk_btn("New Sibling Folder…", Action::NewSiblingFolder, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::NewSiblingFolder);
                        m.close_menu();
                    }
                    if m.add(hk_btn("New Child Folder…", Action::NewChildFolder, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::NewChildFolder);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("Set Root Folder (Browse)…", Action::SetRootBrowse, &hotkeys))
                        .on_hover_text("Open folder picker to set any folder as workspace root")
                        .clicked()
                    {
                        pending_actions.push(Action::SetRootBrowse);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Set Root Folder by Path…", Action::SetRootByPath, &hotkeys))
                        .on_hover_text("Type or paste any folder path")
                        .clicked()
                    {
                        pending_actions.push(Action::SetRootByPath);
                        m.close_menu();
                    }
                    if let Some(ref tree) = tree_opt {
                        let active = tree.node(state.active_id.min(tree.nodes.len() - 1));
                        let can_promote = active.parent.is_some();
                        let label = format!("Make '{}' the Root", truncate_str(&active.name, 20));
                        let sc = hotkeys.label_for(Action::PromoteCurrentToRoot);
                        let btn = if sc.is_empty() {
                            egui::Button::new(label)
                        } else {
                            egui::Button::new(label).shortcut_text(sc)
                        };
                        if m.add_enabled(can_promote, btn).clicked() {
                            pending_actions.push(Action::PromoteCurrentToRoot);
                            m.close_menu();
                        }
                    }

                    m.menu_button("Recent Root Folders", |sub| {
                        let recents = ui.recent_roots.clone();
                        if recents.is_empty() {
                            sub.label("No recent folders");
                        } else {
                            for r in recents {
                                if sub.button(r.to_string_lossy().as_ref()).clicked() {
                                    pending_set_root = Some(r);
                                    sub.close_menu();
                                }
                            }
                        }
                    });

                    m.separator();

                    if platform.0.supports_virtual_folders() {
                        let vfs_menu_lbl = if cfg!(windows) {
                            "MCP Mounts (WinFsp / mcpmount)…"
                        } else {
                            "Virtual Folders & MCPFS…"
                        };
                        if m.add(hk_btn(vfs_menu_lbl, Action::OpenVirtualFolders, &hotkeys))
                            .clicked()
                        {
                            pending_actions.push(Action::OpenVirtualFolders);
                            m.close_menu();
                        }
                    }

                    let cache_menu_lbl = if ui.cache_enabled {
                        "Tree Snapshot Cache… [ON]"
                    } else {
                        "Tree Snapshot Cache… [OFF]"
                    };
                    if m.add(hk_btn(cache_menu_lbl, Action::OpenCacheManager, &hotkeys))
                        .on_hover_text("Opt-in tree snapshot cache (off by default)")
                        .clicked()
                    {
                        pending_actions.push(Action::OpenCacheManager);
                        m.close_menu();
                    }

                    if m.add(hk_btn("Rescan Root Folder", Action::RescanDisk, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::RescanDisk);
                        m.close_menu();
                    }

                    m.separator();

                    if ui.rustyfiles_exe.is_some() {
                        if m.add(hk_btn(
                            "Open Folder in RustyFiles",
                            Action::OpenInExplorer,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInExplorer);
                            m.close_menu();
                        }
                        if m.add(hk_btn(
                            "Open Folder in System Explorer",
                            Action::OpenInSystemManager,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInSystemManager);
                            m.close_menu();
                        }
                        let addon_lbl = if ui.rustyfiles_addon_installed {
                            "[x] RustyFiles Integration (Refresh)"
                        } else {
                            "Integrate with RustyFiles"
                        };
                        if m.button(addon_lbl)
                            .on_hover_text("Registers VEXPL in RustyFiles Dock and context menu")
                            .clicked()
                        {
                            match platform.0.install_as_rustyfiles_addon() {
                                Ok(msg) => {
                                    ui.rustyfiles_addon_installed =
                                        platform.0.is_installed_as_rustyfiles_addon();
                                    ui.context_menu_registered =
                                        platform.0.is_context_menu_registered();
                                    ui.push_notification(msg.clone(), false);
                                    ui.persistent_notice = Some((msg, false));
                                }
                                Err(err) => {
                                    ui.push_notification(err.clone(), true);
                                    ui.persistent_notice = Some((err, true));
                                }
                            }
                            m.close_menu();
                        }
                    } else {
                        let fm_lbl = if cfg!(windows) {
                            "Open Folder in Windows Explorer"
                        } else {
                            "Open Folder in File Manager"
                        };
                        if m.add(hk_btn(fm_lbl, Action::OpenInExplorer, &hotkeys))
                            .clicked()
                        {
                            pending_actions.push(Action::OpenInExplorer);
                            m.close_menu();
                        }
                    }

                    if platform.0.supports_context_menu_integration() {
                        let ctx_lbl = if ui.context_menu_registered {
                            "[x] 'Open in VEXPL' Context Menu (Remove)"
                        } else {
                            "Register 'Open in VEXPL' Context Menu"
                        };
                        if m.button(ctx_lbl)
                            .on_hover_text("Adds right-click 'Open in VEXPL' in Windows Explorer (no admin needed)")
                            .clicked()
                        {
                            let res = if ui.context_menu_registered {
                                platform.0.unregister_context_menu()
                            } else {
                                platform.0.register_context_menu()
                            };
                            match res {
                                Ok(msg) => {
                                    ui.context_menu_registered =
                                        platform.0.is_context_menu_registered();
                                    ui.push_notification(msg.clone(), false);
                                    ui.persistent_notice = Some((msg, false));
                                }
                                Err(err) => {
                                    ui.push_notification(err.clone(), true);
                                    ui.persistent_notice = Some((err, true));
                                }
                            }
                            m.close_menu();
                        }
                    }

                    m.separator();
                    if m.add(egui::Button::new("Exit").shortcut_text("Alt+F4")).clicked() {
                        ui.request_app_exit = true;
                        m.close_menu();
                    }
                });

                // ---- EDIT ----
                mb.menu_button("Edit", |m| {
                    m.set_min_width(275.0);
                    if m.add(hk_btn("Copy Folder Path", Action::CopyFolderPath, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CopyFolderPath);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Copy Folder Name", Action::CopyFolderName, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CopyFolderName);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Copy Folder Summary", Action::CopyFolderSummary, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CopyFolderSummary);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("Quick Find…", Action::FocusSearch, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::FocusSearch);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Open Search Panel", Action::OpenSearchPanel, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenSearchPanel);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Next Search Hit", Action::NextSearchHit, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::NextSearchHit);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Previous Search Hit", Action::PrevSearchHit, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::PrevSearchHit);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Clear Search & Filters", Action::ClearFilters, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::ClearFilters);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("Keyboard Shortcuts…", Action::OpenHotkeyStation, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenHotkeyStation);
                        m.close_menu();
                    }
                    if m.button("File Type Rules…")
                        .on_hover_text("View classification stats and assign custom categories to extensions")
                        .clicked()
                    {
                        ui.show_file_rules_modal = true;
                        m.close_menu();
                    }
                });

                // ---- SELECTION ----
                mb.menu_button("Selection", |m| {
                    m.set_min_width(275.0);
                    if m.add(hk_btn("Flip Active Voxel (Front <-> Back)", Action::FlipFrontBack, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::FlipFrontBack);
                        m.close_menu();
                    }
                    m.menu_button("Snap Active Voxel to Face", |sub| {
                        sub.set_min_width(235.0);
                        for (lbl, act) in [
                            ("Front (Contents)", Action::SnapFaceFront),
                            ("Back (Size & Specs)", Action::SnapFaceBack),
                            ("Top (Subtree Map)", Action::SnapFaceTop),
                            ("Bottom (Anchor & Parent)", Action::SnapFaceBottom),
                            ("Left (Create Siblings & Files)", Action::SnapFaceLeft),
                            ("Right (Open & Edit Files)", Action::SnapFaceRight),
                        ] {
                            if sub.add(hk_btn(lbl, act, &hotkeys)).clicked() {
                                pending_actions.push(act);
                                sub.close_menu();
                            }
                        }
                    });
                    m.separator();
                    if m.add(hk_btn("Inspect Folder Specs & Tree", Action::InspectSpecsTab, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::InspectSpecsTab);
                        m.close_menu();
                    }
                    m.menu_button("Filter Files by Category", |sub| {
                        if sub
                            .selectable_label(ui.selected_category.is_none(), "All Categories")
                            .clicked()
                        {
                            ui.selected_category = None;
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::Files;
                            sub.close_menu();
                        }
                        for cat in ALL_CATEGORIES {
                            if sub
                                .selectable_label(ui.selected_category == Some(cat), cat.label())
                                .clicked()
                            {
                                ui.selected_category = Some(cat);
                                ui.drawer_open = true;
                                ui.drawer_tab = DrawerTab::Files;
                                sub.close_menu();
                            }
                        }
                    });
                });

                // ---- VIEW ----
                mb.menu_button("View", |m| {
                    m.set_min_width(295.0);
                    if m.add(hk_btn(
                        if state.direct_only {
                            "Front Mode: Direct Only (Switch to Subtree)"
                        } else {
                            "Front Mode: Subtree Totals (Switch to Direct)"
                        },
                        Action::ToggleSubtreeDirect,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleSubtreeDirect);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn(
                        if state.include_system {
                            "[x] System Folders (.git, target, .venv)"
                        } else {
                            "[ ] System Folders (.git, target, .venv)"
                        },
                        Action::ToggleSystemDirs,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleSystemDirs);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.include_symlinks {
                            "[x] Symlinks & Linked Folders"
                        } else {
                            "[ ] Symlinks & Linked Folders"
                        },
                        Action::ToggleSymlinks,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleSymlinks);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn(
                        if ui.drawer_open {
                            "[x] Left Operations Panel"
                        } else {
                            "[ ] Left Operations Panel"
                        },
                        Action::ToggleFilesDrawer,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleFilesDrawer);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.right_panel_open {
                            "[x] Right Widgets Panel"
                        } else {
                            "[ ] Right Widgets Panel"
                        },
                        Action::ToggleRightWidgetsPanel,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleRightWidgetsPanel);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.minimap_pinned {
                            "[x] Pan Minimap"
                        } else {
                            "[ ] Pan Minimap"
                        },
                        Action::ToggleMinimapPin,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleMinimapPin);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.show_legend {
                            "[x] 6-Sided Voxel Guide"
                        } else {
                            "[ ] 6-Sided Voxel Guide"
                        },
                        Action::ToggleLegend,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleLegend);
                        m.close_menu();
                    }
                    if m.button(if ui.show_controls_widget {
                        "[x] Live Controls Widget"
                    } else {
                        "[ ] Live Controls Widget"
                    })
                    .clicked()
                    {
                        ui.show_controls_widget = !ui.show_controls_widget;
                        if ui.show_controls_widget {
                            ui.right_panel_open = true;
                        }
                        m.close_menu();
                    }
                    if m.button(if ui.show_notifications {
                        "[x] Alerts & Notifications Widget"
                    } else {
                        "[ ] Alerts & Notifications Widget"
                    })
                    .clicked()
                    {
                        ui.show_notifications = !ui.show_notifications;
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if ui.show_telemetry_terminal {
                            "[x] Telemetry Console"
                        } else {
                            "[ ] Telemetry Console"
                        },
                        Action::ToggleTelemetryConsole,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleTelemetryConsole);
                        m.close_menu();
                    }
                    if m.button("Reset Right Widget Order").clicked() {
                        ui.right_widget_order = RightWidgetKind::default_order();
                        let cur_root = state.tree.as_ref().map(|t| t.root_path.clone());
                        ui.persist_settings(&platform.0.config_dir(), cur_root.as_deref());
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn(
                        if state.follow_ai_camera {
                            "[x] Follow AI Camera"
                        } else {
                            "[ ] Follow AI Camera"
                        },
                        Action::ToggleFollowAiCamera,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleFollowAiCamera);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.follow_ai_searches {
                            "[x] Follow AI Searches"
                        } else {
                            "[ ] Follow AI Searches"
                        },
                        Action::ToggleFollowAiSearches,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleFollowAiSearches);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        if state.auto_turn_face {
                            "[x] Auto-Turn Voxel Face on Activity"
                        } else {
                            "[ ] Auto-Turn Voxel Face on Activity"
                        },
                        Action::ToggleAutoTurnFace,
                        &hotkeys,
                    ))
                    .clicked()
                    {
                        pending_actions.push(Action::ToggleAutoTurnFace);
                        m.close_menu();
                    }
                    m.separator();
                    if m.add(hk_btn("AI Agents & MCP Hub", Action::OpenAiMcpTab, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenAiMcpTab);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Markdown Studio", Action::OpenMarkdownStudio, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenMarkdownStudio);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Encrypted Secrets Vault", Action::OpenSecretsVault, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenSecretsVault);
                        m.close_menu();
                    }
                    let unack_wd = state.watchdog.unacknowledged_count();
                    let wd_menu_lbl = if unack_wd > 0 {
                        format!("Watchdog Manager… [{unack_wd} ALERT]")
                    } else if state.watchdog.config.enabled {
                        "Watchdog Manager… [ON]".to_string()
                    } else {
                        "Watchdog Manager… [OFF]".to_string()
                    };
                    if m.add(hk_btn(&wd_menu_lbl, Action::OpenWatchdogManager, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenWatchdogManager);
                        m.close_menu();
                    }
                    if m.button(format!(
                        "Widget Library & Custom Widgets… ({})",
                        ui.widgets.total_installed_count()
                    ))
                    .clicked()
                    {
                        ui.show_widget_library = true;
                        m.close_menu();
                    }
                    m.separator();
                    m.menu_button("Viewport Pan & Mouse…", |pm| {
                        pm.set_min_width(280.0);
                        pm.label(
                            egui::RichText::new("PAN MOUSE BUTTON")
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(56, 189, 248, 255)),
                        );
                        for opt in [
                            crate::settings::PanMouseButton::Middle,
                            crate::settings::PanMouseButton::Right,
                            crate::settings::PanMouseButton::MiddleOrRight,
                        ] {
                            let active = state.pan_mouse_button == opt;
                            if pm.selectable_label(active, opt.label()).clicked() {
                                state.pan_mouse_button = opt;
                                state.viewport_context_menu = None;
                                state.status_toast = Some((
                                    format!(
                                        "Pan: {} · 3D Menu: {}",
                                        opt.pan_short_label(),
                                        opt.context_menu_short_label()
                                    ),
                                    now,
                                    false,
                                ));
                                pm.close_menu();
                            }
                        }
                        pm.separator();
                        pm.label(
                            egui::RichText::new("HOLD-KEY + LEFT-DRAG PAN (OPTIONAL)")
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(127, 227, 181, 255)),
                        );
                        for hk in [
                            crate::settings::PanHoldKey::None,
                            crate::settings::PanHoldKey::Space,
                            crate::settings::PanHoldKey::Alt,
                            crate::settings::PanHoldKey::Shift,
                        ] {
                            let active = state.pan_hold_key == hk;
                            if pm.selectable_label(active, hk.label()).clicked() {
                                state.pan_hold_key = hk;
                                state.status_toast = Some((
                                    format!("Pan hold-key: {}", hk.label()),
                                    now,
                                    false,
                                ));
                                pm.close_menu();
                            }
                        }
                        pm.separator();
                        pm.label(
                            egui::RichText::new(format!(
                                "Active → Pan: {} · Menu: {}",
                                state.pan_mouse_button.pan_short_label(),
                                state.pan_mouse_button.context_menu_short_label()
                            ))
                            .monospace()
                            .size(9.2)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });
                    m.separator();
                    if m.add(hk_btn("Zoom In", Action::ZoomIn, &hotkeys)).clicked() {
                        pending_actions.push(Action::ZoomIn);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Zoom Out", Action::ZoomOut, &hotkeys)).clicked() {
                        pending_actions.push(Action::ZoomOut);
                        m.close_menu();
                    }
                    if m.add(hk_btn("Center & Reset Zoom", Action::CenterResetView, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::CenterResetView);
                        m.close_menu();
                    }
                });

                // ---- GO ----
                mb.menu_button("Go", |m| {
                    m.set_min_width(270.0);
                    if let Some(ref tree) = tree_opt {
                        let active_id = state.active_id.min(tree.nodes.len() - 1);
                        let active = tree.node(active_id);
                        let sibs = tree.siblings(active_id);
                        let prev_sib = active
                            .sibling_index
                            .checked_sub(1)
                            .and_then(|i| sibs.get(i))
                            .copied();
                        let next_sib = sibs.get(active.sibling_index + 1).copied();
                        let first_child = active.children.first().copied();

                        if m.add_enabled(
                            !state.history_back.is_empty(),
                            hk_btn("Back in History", Action::GoBack, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoBack);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            !state.history_forward.is_empty(),
                            hk_btn("Forward in History", Action::GoForward, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoForward);
                            m.close_menu();
                        }
                        m.separator();
                        if m.add(hk_btn("Root Folder", Action::GoRoot, &hotkeys))
                            .clicked()
                        {
                            pending_actions.push(Action::GoRoot);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            active.parent.is_some(),
                            hk_btn("Parent Below", Action::GoParent, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoParent);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            first_child.is_some(),
                            hk_btn("Enter First Child Above", Action::GoFirstChild, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoFirstChild);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            prev_sib.is_some(),
                            hk_btn("Previous Sibling (A–Z)", Action::GoPrevSibling, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoPrevSibling);
                            m.close_menu();
                        }
                        if m.add_enabled(
                            next_sib.is_some(),
                            hk_btn("Next Sibling (A–Z)", Action::GoNextSibling, &hotkeys),
                        )
                        .clicked()
                        {
                            pending_actions.push(Action::GoNextSibling);
                            m.close_menu();
                        }

                        if !active.children.is_empty() {
                            m.separator();
                            m.menu_button(
                                format!("Child Folders Above ({})", active.children.len()),
                                |sub| {
                                    egui::ScrollArea::vertical().max_height(300.0).show(
                                        sub,
                                        |sc| {
                                            for &cid in &active.children {
                                                if sc.button(&tree.node(cid).name).clicked() {
                                                    pending_nav = Some(cid);
                                                    sc.close_menu();
                                                }
                                            }
                                        },
                                    );
                                },
                            );
                        }
                        m.separator();
                        let cur_pinned = ui.is_folder_pinned(&active.full_path);
                        if m.button(if cur_pinned {
                            "Unpin Current Folder"
                        } else {
                            "Pin Current Folder"
                        })
                        .clicked()
                        {
                            let pinned_now = ui.toggle_pinned_folder(&active.full_path);
                            let cdir = platform.0.config_dir();
                            ui.persist_full_state(&cdir, &state);
                            state.status_toast = Some((
                                if pinned_now {
                                    format!("Pinned {}", active.name)
                                } else {
                                    format!("Unpinned {}", active.name)
                                },
                                now,
                                false,
                            ));
                            m.close_menu();
                        }
                        let pinned_snapshot = ui.pinned_folders.clone();
                        if !pinned_snapshot.is_empty() {
                            m.menu_button(
                                format!("Pinned Folders ({})", pinned_snapshot.len()),
                                |sub| {
                                    for p in &pinned_snapshot {
                                        let name = p
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .filter(|s| !s.is_empty())
                                            .map(|s| s.to_string())
                                            .unwrap_or_else(|| p.to_string_lossy().to_string());
                                        if sub
                                            .button(&name)
                                            .on_hover_text(p.to_string_lossy())
                                            .clicked()
                                        {
                                            if let Some(nid) = tree
                                                .nodes
                                                .iter()
                                                .find(|n| {
                                                    n.full_path
                                                        .as_os_str()
                                                        .eq_ignore_ascii_case(p.as_os_str())
                                                })
                                                .map(|n| n.id)
                                            {
                                                pending_nav = Some(nid);
                                            } else {
                                                pending_set_root = Some(p.clone());
                                            }
                                            sub.close_menu();
                                        }
                                    }
                                },
                            );
                        }
                        if sibs.len() > 1 {
                            m.menu_button(
                                format!("Directory Siblings A–Z ({})", sibs.len()),
                                |sub| {
                                    egui::ScrollArea::vertical().max_height(300.0).show(
                                        sub,
                                        |sc| {
                                            for &sid in &sibs {
                                                let is_cur = sid == active_id;
                                                if sc
                                                    .selectable_label(is_cur, &tree.node(sid).name)
                                                    .clicked()
                                                    && !is_cur
                                                {
                                                    pending_nav = Some(sid);
                                                    sc.close_menu();
                                                }
                                            }
                                        },
                                    );
                                },
                            );
                        }
                        if ui.rustyfiles_exe.is_some() {
                            m.separator();
                            let two_way = ui.follow_rustyfiles && ui.sync_vexpl_to_rf;
                            if m.add(hk_btn(
                                if two_way {
                                    "[x] Two-Way Sync (VEXPL <-> RustyFiles)"
                                } else if ui.follow_rustyfiles {
                                    "[-] Follow RustyFiles (Click for Off)"
                                } else {
                                    "[ ] Two-Way Sync (VEXPL <-> RustyFiles)"
                                },
                                Action::ToggleFollowRustyFiles,
                                &hotkeys,
                            ))
                            .clicked()
                            {
                                pending_actions.push(Action::ToggleFollowRustyFiles);
                                m.close_menu();
                            }
                            if m.button(if ui.sync_vexpl_to_rf {
                                "[x] Sync VEXPL -> RustyFiles"
                            } else {
                                "[ ] Sync VEXPL -> RustyFiles"
                            })
                            .clicked()
                            {
                                ui.sync_vexpl_to_rf = !ui.sync_vexpl_to_rf;
                                ui.last_vexpl_synced_path = Some(active.full_path.clone());
                                ui.pending_vexpl_push = None;
                                state.status_toast = Some((
                                    if ui.sync_vexpl_to_rf {
                                        "Sync VEXPL -> RustyFiles enabled".to_string()
                                    } else {
                                        "Sync VEXPL -> RustyFiles paused".to_string()
                                    },
                                    now,
                                    false,
                                ));
                                m.close_menu();
                            }
                            m.menu_button("Recent in RustyFiles", |sub| {
                                sub.set_min_width(300.0);
                                let recents = ui.rf_recent_cache.clone();
                                if recents.is_empty() {
                                    sub.label("No RustyFiles folder history yet");
                                } else {
                                    egui::ScrollArea::vertical().max_height(300.0).show(sub, |sc| {
                                        for item in recents {
                                            let p_str = item.path.to_string_lossy().to_string();
                                            let lower = p_str.to_ascii_lowercase();
                                            let in_tree = tree
                                                .nodes
                                                .iter()
                                                .find(|n| {
                                                    n.full_path
                                                        .to_string_lossy()
                                                        .to_ascii_lowercase()
                                                        == lower
                                                })
                                                .map(|n| n.id);
                                            let label = if in_tree.is_some() {
                                                format!("[in tree] {}", truncate_str(&p_str, 34))
                                            } else {
                                                truncate_str(&p_str, 40)
                                            };
                                            if sc.button(label).on_hover_text(&p_str).clicked() {
                                                if let Some(nid) = in_tree {
                                                    pending_jump_instant = Some(nid);
                                                } else if item.path.is_dir() {
                                                    pending_set_root = Some(item.path.clone());
                                                } else {
                                                    let _ = platform.0.open_in_rustyfiles(&item.path);
                                                }
                                                sc.close_menu();
                                            }
                                        }
                                    });
                                }
                            });
                        }
                    }
                });

                // ---- TERMINAL ----
                let (t_primary, t_secondary, t_modern) = platform.0.terminal_labels();
                mb.menu_button("Terminal", |m| {
                    m.set_min_width(320.0);
                    if m.add(
                        egui::Button::new("Built-In Terminal & Command Runner")
                            .shortcut_text("Ctrl+`"),
                    )
                    .clicked()
                    {
                        ui.drawer_open = true;
                        ui.drawer_tab = DrawerTab::Terminal;
                        ui.request_focus_terminal = true;
                        m.close_menu();
                    }
                    m.separator();
                    let lbl1 = format!("Open {t_primary} (Current Folder)");
                    let lbl2 = format!("Open {t_secondary} (Current Folder)");
                    let lbl3 = format!("Open {t_modern} (Current Folder)");
                    let lbl1a = format!("[ADMIN] {t_primary} (Current)");
                    let lbl2a = format!("[ADMIN] {t_secondary} (Current)");
                    let lbl3a = format!("[ADMIN] {t_modern} (Current)");
                    let lblr = format!("Open {t_primary} (Root Folder)");
                    let lblra = format!("[ADMIN] {t_primary} (Root)");

                    if m.add(hk_btn(&lbl1, Action::OpenPowerShell, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShell);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl2, Action::OpenCmd, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenCmd);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl3, Action::OpenWindowsTerminal, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenWindowsTerminal);
                        m.close_menu();
                    }
                    if ui.inalterm_exe.is_some() {
                        if m.add(hk_btn(
                            "Open Inalterm (RustyFiles)",
                            Action::OpenInalterm,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInalterm);
                            m.close_menu();
                        }
                    }
                    m.separator();
                    if m.add(hk_btn(&lbl1a, Action::OpenPowerShellAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShellAdmin);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl2a, Action::OpenCmdAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenCmdAdmin);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lbl3a, Action::OpenWindowsTerminalAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenWindowsTerminalAdmin);
                        m.close_menu();
                    }
                    if ui.inalterm_exe.is_some() {
                        if m.add(hk_btn(
                            "[ADMIN] Inalterm (RustyFiles)",
                            Action::OpenInaltermAdmin,
                            &hotkeys,
                        ))
                        .clicked()
                        {
                            pending_actions.push(Action::OpenInaltermAdmin);
                            m.close_menu();
                        }
                    }
                    m.separator();
                    if m.add(hk_btn(&lblr, Action::OpenPowerShellRoot, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShellRoot);
                        m.close_menu();
                    }
                    if m.add(hk_btn(&lblra, Action::OpenPowerShellRootAdmin, &hotkeys)).clicked() {
                        pending_actions.push(Action::OpenPowerShellRootAdmin);
                        m.close_menu();
                    }
                    m.separator();
                    let detected_ides = ui.ai_snapshot.ides.clone();
                    m.menu_button("Open Focused Folder in IDE", |sub| {
                        sub.set_min_width(230.0);
                        if detected_ides.is_empty() {
                            sub.label(
                                egui::RichText::new("No installed IDEs detected in PATH")
                                    .size(11.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            for ide in &detected_ides {
                                if sub.button(ide.name).clicked() {
                                    match launch_ide_target(ide, &current_focus_path) {
                                        Ok(_) => {
                                            state.record_activity(
                                                &current_focus_path,
                                                ActivityKind::Agent,
                                                format!("Opened in {}", ide.name),
                                            );
                                            state.status_toast = Some((
                                                format!("Opened folder in {}", ide.name),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                    sub.close_menu();
                                }
                            }
                        }
                    });
                    let reg_launchers: Vec<(String, String)> = ui
                        .registered_agents
                        .iter()
                        .filter(|a| !a.command.trim().is_empty())
                        .map(|a| (a.name.clone(), a.command.clone()))
                        .collect();
                    let detected_harnesses = ui.ai_snapshot.harnesses.clone();
                    m.menu_button("Launch Agent in Focused Folder", |sub| {
                        sub.set_min_width(250.0);
                        if reg_launchers.is_empty() && detected_harnesses.is_empty() {
                            sub.label(
                                egui::RichText::new(
                                    "No registered agents or agent CLIs detected.",
                                )
                                .size(11.0)
                                .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            for (name, cmd) in &reg_launchers {
                                if sub.button(format!("{name} ({cmd})")).clicked() {
                                    match platform
                                        .0
                                        .open_terminal_with_command(&current_focus_path, cmd)
                                    {
                                        Ok(_) => {
                                            state.record_activity(
                                                &current_focus_path,
                                                ActivityKind::Agent,
                                                format!("Launched {name}"),
                                            );
                                            state.status_toast = Some((
                                                format!(
                                                    "Launched {name} in {}",
                                                    current_focus_path.display()
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => state.status_toast = Some((e, now, true)),
                                    }
                                    sub.close_menu();
                                }
                            }
                            for h in &detected_harnesses {
                                if reg_launchers
                                    .iter()
                                    .any(|(_, c)| c.eq_ignore_ascii_case(h.command_name))
                                {
                                    continue;
                                }
                                if sub
                                    .button(format!("{} ({})", h.name, h.command_name))
                                    .on_hover_text(h.tagline)
                                    .clicked()
                                {
                                    match platform.0.open_terminal_with_command(
                                        &current_focus_path,
                                        h.command_name,
                                    ) {
                                        Ok(_) => {
                                            state.record_activity(
                                                &current_focus_path,
                                                ActivityKind::Agent,
                                                format!("Launched {}", h.name),
                                            );
                                            state.status_toast = Some((
                                                format!(
                                                    "Launched {} in {}",
                                                    h.name,
                                                    current_focus_path.display()
                                                ),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => {
                                            state.status_toast = Some((e, now, true));
                                        }
                                    }
                                    sub.close_menu();
                                }
                            }
                        }
                    });
                    if !ui.ai_snapshot.markdown_apps.is_empty() {
                        let md_apps = ui.ai_snapshot.markdown_apps.clone();
                        m.menu_button("Open in Markdown App", |sub| {
                            sub.set_min_width(210.0);
                            for app in &md_apps {
                                if sub.button(app.name).clicked() {
                                    match launch_markdown_app(app, &current_focus_path) {
                                        Ok(_) => {
                                            state.status_toast = Some((
                                                format!("Opened in {}", app.name),
                                                now,
                                                false,
                                            ));
                                        }
                                        Err(e) => state.status_toast = Some((e, now, true)),
                                    }
                                    sub.close_menu();
                                }
                            }
                        });
                    }
                });

                // ---- HELP ----
                mb.menu_button("Help", |m| {
                    m.set_min_width(270.0);
                    if m.add(hk_btn("Controls & Shortcuts", Action::OpenHelpControls, &hotkeys))
                        .clicked()
                    {
                        pending_actions.push(Action::OpenHelpControls);
                        m.close_menu();
                    }
                    if m.button("Welcome / Choose Root Folder…").clicked() {
                        ui.onboarding_path_input = current_root_path.to_string_lossy().to_string();
                        ui.show_onboarding = true;
                        m.close_menu();
                    }
                    m.separator();
                    let has_prev_help = AppSettings::has_last_good_backup(&platform.0.config_dir());
                    if m.add_enabled(
                        has_prev_help,
                        hk_btn(
                            "Revert to Last Good Settings",
                            Action::RevertLastGoodSettings,
                            &hotkeys,
                        ),
                    )
                    .on_hover_text("Restores the previous saved settings file (vexpl.conf.prev)")
                    .clicked()
                    {
                        pending_actions.push(Action::RevertLastGoodSettings);
                        m.close_menu();
                    }
                    if m.add(hk_btn(
                        "Factory Reset VEXPL…",
                        Action::FactoryResetVexpl,
                        &hotkeys,
                    ))
                    .on_hover_text("Resets VEXPL settings to defaults (keeps Encrypted Secrets Vault safe by default)")
                    .clicked()
                    {
                        pending_actions.push(Action::FactoryResetVexpl);
                        m.close_menu();
                    }
                    m.separator();
                    if m.button("Check for Updates…").clicked() {
                        ui.show_update_modal = true;
                        ui.trigger_update_check();
                        m.close_menu();
                    }
                    if m.button("About VEXPL").clicked() {
                        ui.show_about_modal = true;
                        m.close_menu();
                    }
                });

                // Subtle animated glowing pill right beside Help ONLY when a newer GitHub Release exists!
                if let Some(ref info) = ui.update_info {
                    if info.is_newer {
                        ctx.request_repaint();
                        let pulse = 0.5 + 0.5 * ((now as f32) * 3.8).sin();
                        let border_a = (150.0 + pulse * 105.0) as u8;
                        let btn = egui::Button::new(
                            egui::RichText::new(format!("↑ UPDATE v{}", info.version))
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(c32(127, 227, 181, 255)),
                        )
                        .fill(c32(14, 46, 38, 225))
                        .stroke(egui::Stroke::new(1.2_f32, c32(127, 227, 181, border_a)))
                        .corner_radius(egui::CornerRadius::ZERO);
                        if mb
                            .add(btn)
                            .on_hover_text(format!(
                                "New VEXPL release v{} available! Click to view changelog & install.",
                                info.version
                            ))
                            .clicked()
                        {
                            ui.show_update_modal = true;
                        }
                    }
                }

                // Inline Workspace Tabs + 3D View Overlay + Git pill folded right into the existing Menu Bar (zero extra top bar!)
                if let Some(ref cur_tree) = tree_opt {
                    mb.separator();
                    let tab_count = ui.workspace_tabs.len();
                    let tabs_snap: Vec<(String, PathBuf, bool)> = ui
                        .workspace_tabs
                        .iter()
                        .map(|t| (t.label.clone(), t.root_path.clone(), t.tree.is_some()))
                        .collect();
                    for (i, (lbl, root_p, has_cache)) in tabs_snap.iter().enumerate() {
                        let is_active = i == ui.active_workspace_tab;
                        egui::Frame::NONE
                            .fill(if is_active {
                                c32(56, 189, 248, 38)
                            } else {
                                c32(15, 23, 42, 155)
                            })
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                if is_active {
                                    c32(56, 189, 248, 155)
                                } else {
                                    c32(51, 65, 85, 105)
                                },
                            ))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(mb, |chip| {
                                chip.horizontal(|ch| {
                                    ch.spacing_mut().item_spacing = egui::vec2(4.0, 0.0);
                                    let tip = if *has_cache && !is_active {
                                        format!(
                                            "{}\nClick: switch (cached) · Right-click: change folder / close",
                                            root_p.display()
                                        )
                                    } else {
                                        format!(
                                            "{}\nRight-click: change tab folder or close",
                                            root_p.display()
                                        )
                                    };
                                    let tab_resp = ch
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(truncate_str(lbl, 20))
                                                    .monospace()
                                                    .size(9.6)
                                                    .color(if is_active {
                                                        c32(248, 250, 252, 255)
                                                    } else {
                                                        c32(148, 163, 184, 255)
                                                    }),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text(tip);
                                    if tab_resp.clicked() && !is_active {
                                        tab_switch_idx = Some(i);
                                    }
                                    if tab_resp.middle_clicked() && tab_count > 1 {
                                        tab_close_idx = Some(i);
                                    }
                                    tab_resp.context_menu(|cm| {
                                        if cm.button("Change Tab Folder (Browse)…").clicked() {
                                            tab_retarget_browse = Some((i, root_p.clone()));
                                            cm.close_menu();
                                        }
                                        if cm.button("Change Tab Folder by Path…").clicked() {
                                            tab_retarget_path = Some((i, root_p.clone()));
                                            cm.close_menu();
                                        }
                                        if tab_count > 1 {
                                            cm.separator();
                                            if cm.button("Close Tab").clicked() {
                                                tab_close_idx = Some(i);
                                                cm.close_menu();
                                            }
                                            if cm.button("Close Other Tabs").clicked() {
                                                tab_close_others_idx = Some(i);
                                                cm.close_menu();
                                            }
                                        }
                                    });
                                    if tab_count > 1 {
                                        let close_btn = ch
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new("×")
                                                        .strong()
                                                        .size(10.5)
                                                        .color(c32(203, 213, 225, 225)),
                                                )
                                                .min_size(egui::vec2(14.0, 14.0))
                                                .frame(false),
                                            )
                                            .on_hover_text("Close this workspace tab");
                                        if close_btn.clicked() {
                                            tab_close_idx = Some(i);
                                        }
                                    }
                                });
                            });
                    }

                    mb.menu_button(
                        egui::RichText::new("+")
                            .monospace()
                            .strong()
                            .size(10.5)
                            .color(c32(127, 227, 181, 255)),
                        |nm| {
                            nm.set_min_width(240.0);
                            if nm.button("Browse Folder in New Tab…").clicked() {
                                if !ui.browse_in_progress {
                                    ui.browse_in_progress = true;
                                    ui.browse_for_new_tab = true;
                                    ui.browse_for_onboarding = false;
                                    ui.browse_for_cache_dir = false;
                                    platform.0.spawn_folder_picker(
                                        cur_tree.root_path.clone(),
                                        ui.browse_tx.clone(),
                                    );
                                }
                                nm.close_menu();
                            }
                            let pinned = ui.pinned_folders.clone();
                            if !pinned.is_empty() {
                                nm.separator();
                                nm.label(
                                    egui::RichText::new("PINNED FOLDERS")
                                        .monospace()
                                        .size(8.8)
                                        .color(c32(251, 191, 36, 255)),
                                );
                                for p in pinned.iter().take(6) {
                                    let name = p
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .filter(|s| !s.is_empty())
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| p.to_string_lossy().to_string());
                                    if nm
                                        .button(truncate_str(&name, 30))
                                        .on_hover_text(p.to_string_lossy())
                                        .clicked()
                                    {
                                        open_in_new_tab_path = Some(p.clone());
                                        nm.close_menu();
                                    }
                                }
                            }
                            let recents = ui.recent_roots.clone();
                            if !recents.is_empty() {
                                nm.separator();
                                nm.label(
                                    egui::RichText::new("RECENT WORKSPACES")
                                        .monospace()
                                        .size(8.8)
                                        .color(c32(56, 189, 248, 255)),
                                );
                                for r in recents.iter().take(6) {
                                    let name = r
                                        .file_name()
                                        .and_then(|s| s.to_str())
                                        .filter(|s| !s.is_empty())
                                        .map(|s| s.to_string())
                                        .unwrap_or_else(|| r.to_string_lossy().to_string());
                                    if nm
                                        .button(truncate_str(&name, 30))
                                        .on_hover_text(r.to_string_lossy())
                                        .clicked()
                                    {
                                        open_in_new_tab_path = Some(r.clone());
                                        nm.close_menu();
                                    }
                                }
                            }
                        },
                    );

                    // Right-aligned Git pill + sleek 3D Overlay switcher right inside the Menu Bar
                    mb.with_layout(egui::Layout::right_to_left(egui::Align::Center), |rr| {
                        rr.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                        if let Some(ref g) = ui.git_info {
                            let dirty = g.status_entries.len();
                            let sync_tag = if g.has_upstream && (g.ahead > 0 || g.behind > 0) {
                                format!(" ↑{}↓{}", g.ahead, g.behind)
                            } else {
                                String::new()
                            };
                            let git_lbl = if dirty > 0 {
                                format!("git:{} ({dirty}){sync_tag}", truncate_str(&g.branch, 16))
                            } else {
                                format!("git:{}{sync_tag}", truncate_str(&g.branch, 16))
                            };
                            if rr
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(git_lbl)
                                            .monospace()
                                            .size(9.4)
                                            .color(if dirty > 0 {
                                                c32(251, 191, 36, 255)
                                            } else {
                                                c32(127, 227, 181, 255)
                                            }),
                                    )
                                    .fill(c32(15, 23, 42, 185)),
                                )
                                .on_hover_text("Open Git & Branches panel (stage, diff vs HEAD, fetch/pull/push, stash, commit)")
                                .clicked()
                            {
                                ui.drawer_open = true;
                                ui.drawer_tab = DrawerTab::Git;
                            }
                        }

                        let modes = [
                            crate::scene::VoxelOverlayMode::Heat,
                            crate::scene::VoxelOverlayMode::Size,
                            crate::scene::VoxelOverlayMode::Git,
                            crate::scene::VoxelOverlayMode::Standard,
                        ];
                        for mode in modes {
                            let active = state.overlay_mode == mode;
                            let rgb = mode.accent_rgb();
                            let btn = egui::Button::new(
                                egui::RichText::new(mode.short_label())
                                    .monospace()
                                    .strong()
                                    .size(9.0)
                                    .color(if active {
                                        c32(rgb[0], rgb[1], rgb[2], 255)
                                    } else {
                                        c32(148, 163, 184, 210)
                                    }),
                            )
                            .fill(if active {
                                c32((rgb[0] / 6).max(12), (rgb[1] / 6).max(18), (rgb[2] / 6).max(26), 235)
                            } else {
                                c32(12, 19, 32, 155)
                            })
                            .stroke(egui::Stroke::new(
                                1.0_f32,
                                if active {
                                    c32(rgb[0], rgb[1], rgb[2], 200)
                                } else {
                                    c32(51, 65, 85, 85)
                                },
                            ));
                            if rr.add(btn).on_hover_text(mode.title()).clicked() {
                                state.set_overlay_mode(mode);
                                if mode == crate::scene::VoxelOverlayMode::Git {
                                    state.sync_git_overlay(ui.git_info.as_ref());
                                }
                            }
                        }
                        rr.label(
                            egui::RichText::new("3D VIEW")
                                .monospace()
                                .size(8.6)
                                .color(c32(100, 116, 139, 255)),
                        );
                    });
                }
            });
        });

    let Some(tree) = tree_opt else {
        if state.is_scanning {
            ctx.request_repaint();
            let t = now as f32;
            let cyan = c32(125, 211, 252, 255);
            let mint = c32(127, 227, 181, 255);
            let scan_label = ui
                .recent_roots
                .first()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| current_root_path.to_string_lossy().to_string());

            // Sleek sharp-cornered live scanning telemetry feed at bottom-center so the swooshing 3D Hero Trio owns center stage!
            egui::Area::new(egui::Id::new("loading_banner"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -28.0])
                .interactable(true)
                .order(egui::Order::Foreground)
                .show(ctx, |ui_area| {
                    egui::Frame::NONE
                        .fill(c32(8, 12, 20, 240))
                        .stroke(egui::Stroke::new(1.2_f32, c32(125, 211, 252, 145)))
                        .corner_radius(egui::CornerRadius::ZERO)
                        .inner_margin(egui::Margin::symmetric(18, 12))
                        .show(ui_area, |ui_card| {
                            ui_card.set_width(520.0);
                            ui_card.horizontal(|h| {
                                let led_a = (150.0 + (0.5 + 0.5 * (t * 5.0).sin()) * 105.0) as u8;
                                h.label(
                                    egui::RichText::new("■")
                                        .monospace()
                                        .size(11.0)
                                        .color(c32(127, 227, 181, led_a)),
                                );
                                h.label(
                                    egui::RichText::new("SCANNING WORKSPACE")
                                        .monospace()
                                        .strong()
                                        .size(11.5)
                                        .color(cyan),
                                );
                                h.label(
                                    egui::RichText::new(format!(
                                        "· {}",
                                        truncate_str(&scan_label, 30)
                                    ))
                                    .monospace()
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 235)),
                                );
                                h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                    if r.small_button(
                                        egui::RichText::new("× Cancel")
                                            .monospace()
                                            .strong()
                                            .size(9.5)
                                            .color(c32(251, 113, 133, 255)),
                                    )
                                    .on_hover_text("Stop this workspace scan immediately")
                                    .clicked()
                                    {
                                        scan_cancel
                                            .0
                                            .store(true, std::sync::atomic::Ordering::Relaxed);
                                        ui.show_onboarding = true;
                                    }
                                    r.label(
                                        egui::RichText::new(format!(
                                            "{} folders · {} files",
                                            format_number(state.scan_folders_seen),
                                            format_number(state.scan_files_seen)
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(10.5)
                                        .color(mint),
                                    );
                                });
                            });
                            ui_card.add_space(7.0);
                            // Mini glowing optical glass ring-pipe progress bar
                            let (bar_rect, _) = ui_card
                                .allocate_exact_size(egui::vec2(520.0, 10.0), egui::Sense::hover());
                            let p = ui_card.painter();
                            p.rect_filled(bar_rect, egui::CornerRadius::ZERO, c32(14, 32, 38, 185));
                            p.line_segment(
                                [
                                    egui::pos2(bar_rect.left(), bar_rect.center().y),
                                    egui::pos2(bar_rect.right(), bar_rect.center().y),
                                ],
                                egui::Stroke::new(1.2_f32, c32(127, 227, 181, 105)),
                            );
                            for i in 0..5 {
                                let u = (t * 0.55 + i as f32 / 5.0).fract();
                                let rx = bar_rect.left() + 6.0 + u * (bar_rect.width() - 12.0);
                                let col = if i % 2 == 0 { mint } else { cyan };
                                let ring = egui::Rect::from_center_size(
                                    egui::pos2(rx, bar_rect.center().y),
                                    egui::vec2(10.0, 6.0),
                                );
                                p.rect_filled(ring, egui::CornerRadius::ZERO, col);
                            }
                            p.rect_stroke(
                                bar_rect,
                                egui::CornerRadius::ZERO,
                                egui::Stroke::new(1.0_f32, c32(127, 227, 181, 165)),
                                egui::StrokeKind::Inside,
                            );

                            // Live item-by-item scan stream (shows each folder & file as it's scanned!)
                            ui_card.add_space(7.0);
                            egui::Frame::NONE
                                .fill(c32(6, 10, 17, 235))
                                .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 48)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui_card, |feed| {
                                    feed.set_width(500.0);
                                    let count = state.scan_recent_items.len();
                                    if count == 0 {
                                        feed.label(
                                            egui::RichText::new("▸ Indexing root directory…")
                                                .monospace()
                                                .size(10.5)
                                                .color(c32(203, 218, 235, 240)),
                                        );
                                    } else {
                                        let start = count.saturating_sub(4);
                                        for (i, (item, is_dir)) in
                                            state.scan_recent_items.iter().enumerate().skip(start)
                                        {
                                            let is_latest = i + 1 == count;
                                            let text = if is_latest {
                                                format!("▸ {}", truncate_str(item, 58))
                                            } else {
                                                format!("  {}", truncate_str(item, 58))
                                            };
                                            let col = if is_latest {
                                                if *is_dir { mint } else { c32(239, 247, 255, 255) }
                                            } else {
                                                c32(130, 148, 172, 185)
                                            };
                                            feed.label(
                                                egui::RichText::new(text)
                                                    .monospace()
                                                    .size(if is_latest { 10.5 } else { 9.5 })
                                                    .color(col),
                                            );
                                        }
                                    }
                                });
                        });
                });
        }
        // Still allow applying Set Root or menu actions while loading or during onboarding
        for act in pending_actions {
            execute_action(
                act,
                &platform,
                &agent_bridge,
                &mut state,
                &mut ui,
                &mut tex_cache,
                &mut images,
                &fs_cmd,
                now,
            );
        }
        if let Some(new_root) = pending_set_root {
            request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        }
        if let Some((new_root, confirmed)) = render_modals(
            ctx,
            &platform,
            &agent_bridge,
            &mut ui,
            &mut state,
            &mut hotkeys,
            &current_root_path,
            &fs_cmd,
            now,
        ) {
            if confirmed {
                apply_new_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now, true);
            } else {
                request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
            }
        }
        // Render any status toast or persistent notice even before a tree is loaded
        render_toasts_and_notices(ctx, &mut state, &mut ui, now);
        return;
    };

    let active_id = state.active_id.min(tree.nodes.len().saturating_sub(1));
    let active_node = tree.node(active_id);

    // Refresh direct files cache whenever folder or tree generation changes while drawer open
    if ui.drawer_open
        && (ui.cached_files_folder != active_node.rel_path || ui.cached_files_gen != tree.generation)
    {
        ui.direct_files = list_direct_files(
            &active_node.full_path,
            state.include_symlinks,
            &ui.custom_ext_rules,
            &platform.0,
        );
        ui.cached_files_folder = active_node.rel_path.clone();
        ui.cached_files_gen = tree.generation;
    }

    /* ---------------- 1. TOP TOOLBAR (Breadcrumbs, Live Badge, Search, Quick Actions) ---------------- */
    egui::TopBottomPanel::top("top_hud_bar")
        .frame(
            egui::Frame::NONE
                .fill(c32(9, 14, 24, 226))
                .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 48)))
                .inner_margin(egui::Margin::symmetric(12, 7)),
        )
        .show(ctx, |bar| {
            bar.horizontal_wrapped(|row| {
                row.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);

                // Interactive Watcher Status Badge (`● ACTIVE` / `● UPDATED` / `|| PAUSED` / `SCANNING…`)
                // Hover shows live watcher diagnostics; click opens live watcher options!
                let recently_updated = !ui.live_watch_paused
                    && state
                        .last_hot_update_time
                        .map(|t| (now - t) < 2.5)
                        .unwrap_or(false);
                if state.is_scanning {
                    row.spinner();
                    if row
                        .small_button(
                            egui::RichText::new("× Stop")
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(251, 113, 133, 255)),
                        )
                        .on_hover_text("Cancel the active folder scan immediately")
                        .clicked()
                    {
                        scan_cancel
                            .0
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                let (badge_text, badge_color) = if state.is_scanning {
                    ("SCANNING…", c32(56, 189, 248, 255))
                } else if ui.live_watch_paused {
                    ("|| PAUSED", c32(251, 191, 36, 255))
                } else if recently_updated {
                    ("● UPDATED", c32(52, 211, 153, 255))
                } else {
                    ("● ACTIVE", c32(34, 197, 94, 235))
                };
                let watcher_engine = if platform.0.os_name() == "Windows" {
                    "ReadDirectoryChangesW (Windows)"
                } else {
                    "inotify (Linux)"
                };
                let last_upd_str = state
                    .last_hot_update_time
                    .map(|t| format!("{:.0}s ago", (now - t).max(0.0)))
                    .unwrap_or_else(|| "None yet".to_string());
                let badge_resp = row.menu_button(
                    egui::RichText::new(badge_text)
                        .monospace()
                        .size(11.0)
                        .strong()
                        .color(badge_color),
                    |m| {
                        m.set_min_width(240.0);
                        m.label(
                            egui::RichText::new(if ui.live_watch_paused {
                                "FILESYSTEM WATCHER · PAUSED"
                            } else {
                                "FILESYSTEM WATCHER · ACTIVE"
                            })
                            .monospace()
                            .size(10.0)
                            .strong()
                            .color(badge_color),
                        );
                        m.separator();
                        let pause_lbl = if ui.live_watch_paused {
                            "▶ Resume Live Watch"
                        } else {
                            "|| Pause Live Watch"
                        };
                        if m.button(pause_lbl).clicked() {
                            ui.live_watch_paused = !ui.live_watch_paused;
                            let _ = fs_cmd
                                .0
                                .send(WatcherCommand::SetWatchPaused(ui.live_watch_paused));
                            state.status_toast = Some((
                                if ui.live_watch_paused {
                                    "Paused automatic folder watching".to_string()
                                } else {
                                    "Resumed automatic folder watching".to_string()
                                },
                                now,
                                false,
                            ));
                            m.close_menu();
                        }
                        if m.add(hk_btn("↻ Rescan Disk Now", Action::RescanDisk, &hotkeys))
                            .clicked()
                        {
                            pending_actions.push(Action::RescanDisk);
                            m.close_menu();
                        }
                        if ui.rustyfiles_exe.is_some() {
                            let two_way = ui.follow_rustyfiles && ui.sync_vexpl_to_rf;
                            if m.button(if two_way {
                                "[x] Two-Way RustyFiles Sync (⇄)"
                            } else if ui.follow_rustyfiles || ui.sync_vexpl_to_rf {
                                "[-] RustyFiles Sync Active"
                            } else {
                                "[ ] Two-Way RustyFiles Sync (⇄)"
                            })
                            .clicked()
                            {
                                pending_actions.push(Action::ToggleFollowRustyFiles);
                                m.close_menu();
                            }
                        }
                        m.separator();
                        if m.button(if state.include_system {
                            "[x] Watch System Folders (.git, target…)"
                        } else {
                            "[ ] Watch System Folders (.git, target…)"
                        })
                        .clicked()
                        {
                            pending_actions.push(Action::ToggleSystemDirs);
                            m.close_menu();
                        }
                        if m.button(if state.include_symlinks {
                            "[x] Watch Symlinks & Junctions"
                        } else {
                            "[ ] Watch Symlinks & Junctions"
                        })
                        .clicked()
                        {
                            pending_actions.push(Action::ToggleSymlinks);
                            m.close_menu();
                        }
                        m.separator();
                        if m.button(if state.watchdog.config.enabled {
                            "⚙ Watchdog Manager… [ON]"
                        } else {
                            "⚙ Watchdog Manager… [OFF]"
                        })
                        .clicked()
                        {
                            ui.show_watchdog_manager = true;
                            m.close_menu();
                        }
                        if m.button(if ui.cache_enabled {
                            "⚙ Cache Manager… [ON]"
                        } else {
                            "⚙ Cache Manager… [OFF]"
                        })
                        .clicked()
                        {
                            let cfg_dir = platform.0.config_dir();
                            ui.cache_dir_input = ui
                                .effective_cache_dir(&cfg_dir)
                                .to_string_lossy()
                                .to_string();
                            ui.refresh_cache_entries(&cfg_dir);
                            ui.cache_confirm_clear_all = false;
                            ui.show_cache_manager = true;
                            m.close_menu();
                        }
                        if m.button("■ Clear Notifications").clicked() {
                            ui.notifications.clear();
                            m.close_menu();
                        }
                    },
                );
                badge_resp.response.on_hover_ui(|tip| {
                    tip.label(
                        egui::RichText::new(if ui.live_watch_paused {
                            "|| Live Watcher Paused"
                        } else {
                            "● Live Watcher Active"
                        })
                        .strong()
                        .color(badge_color),
                    );
                    tip.label(
                        egui::RichText::new(format!(
                            "Engine: {watcher_engine}\nRoot: {}\nLast scan: {}ms · Disk syncs: {} (last: {last_upd_str})",
                            tree.root_path.display(),
                            tree.scan_duration_ms,
                            state.hot_update_count
                        ))
                        .monospace()
                        .size(10.5)
                        .color(c32(203, 213, 225, 255)),
                    );
                    tip.label(
                        egui::RichText::new("Click for pause/resume, rescan & watch options")
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                    );
                });

                row.label(
                    egui::RichText::new(format!(
                        "{} folders · {} files · {} ({}ms)",
                        format_number(tree.root().total_dir_count + 1),
                        format_number(tree.root().total_file_count),
                        format_bytes(tree.root().total_bytes),
                        tree.scan_duration_ms
                    ))
                    .monospace()
                    .size(11.0)
                    .color(c32(148, 163, 184, 255)),
                );

                if let Some(ref mb) = active_node.mount_badge {
                    row.label(
                        egui::RichText::new(format!("[{mb}]"))
                            .monospace()
                            .strong()
                            .size(11.0)
                            .color(c32(52, 211, 153, 255)),
                    );
                }

                row.separator();

                // Clickable Breadcrumbs
                let mut chain = tree.ancestors(active_id);
                chain.reverse();
                chain.push(active_id);
                for (i, cid) in chain.iter().copied().enumerate() {
                    if i > 0 {
                        row.label(
                            egui::RichText::new("›")
                                .color(c32(100, 116, 139, 255))
                                .size(13.0),
                        );
                    }
                    let cn = tree.node(cid);
                    let is_cur = cid == active_id;
                    let label = if i == 0 {
                        format!("{}{}", cn.name, std::path::MAIN_SEPARATOR)
                    } else {
                        cn.name.clone()
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(label)
                            .monospace()
                            .size(12.0)
                            .color(if is_cur {
                                c32(248, 250, 252, 255)
                            } else {
                                c32(148, 163, 184, 255)
                            }),
                    )
                    .fill(if is_cur {
                        c32(56, 189, 248, 52)
                    } else {
                        egui::Color32::TRANSPARENT
                    });
                    if row.add(btn).clicked() && !is_cur {
                        pending_nav = Some(cid);
                    }
                }

                // Quick Pin toggle + Places (Pinned Folders & Recent Workspaces) dropdown
                let is_cur_pinned = ui.is_folder_pinned(&active_node.full_path);
                let pin_btn = egui::Button::new(
                    egui::RichText::new(if is_cur_pinned { "Pinned" } else { "Pin" })
                        .monospace()
                        .size(10.0)
                        .color(if is_cur_pinned {
                            c32(251, 191, 36, 255)
                        } else {
                            c32(148, 163, 184, 255)
                        }),
                )
                .fill(if is_cur_pinned {
                    c32(251, 191, 36, 36)
                } else {
                    c32(30, 41, 59, 145)
                });
                if row
                    .add(pin_btn)
                    .on_hover_text(if is_cur_pinned {
                        "Remove current folder from Pinned Folders"
                    } else {
                        "Pin current folder to Places for 1-click access"
                    })
                    .clicked()
                {
                    let now_pinned = ui.toggle_pinned_folder(&active_node.full_path);
                    let cdir = platform.0.config_dir();
                    ui.persist_full_state(&cdir, &state);
                    state.status_toast = Some((
                        if now_pinned {
                            format!("Pinned {}", active_node.name)
                        } else {
                            format!("Unpinned {}", active_node.name)
                        },
                        now,
                        false,
                    ));
                }

                let places_count = ui.pinned_folders.len() + ui.recent_roots.len();
                let places_lbl = if ui.pinned_folders.is_empty() {
                    "Places".to_string()
                } else {
                    format!("Places ({})", ui.pinned_folders.len())
                };
                row.menu_button(
                    egui::RichText::new(places_lbl)
                        .monospace()
                        .size(10.5)
                        .color(c32(186, 230, 253, 255)),
                    |pm| {
                        pm.set_min_width(250.0);
                        pm.label(
                            egui::RichText::new("PINNED FOLDERS")
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(251, 191, 36, 255)),
                        );
                        let pinned_list = ui.pinned_folders.clone();
                        if pinned_list.is_empty() {
                            pm.label(
                                egui::RichText::new("Click Pin next to any folder path.")
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            let mut unpin_path: Option<PathBuf> = None;
                            for p in &pinned_list {
                                let label = p
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| p.to_string_lossy().to_string());
                                pm.horizontal(|r| {
                                    if r.selectable_label(
                                        p.as_os_str()
                                            .eq_ignore_ascii_case(active_node.full_path.as_os_str()),
                                        truncate_str(&label, 28),
                                    )
                                    .on_hover_text(p.to_string_lossy())
                                    .clicked()
                                    {
                                        if let Some(nid) = tree
                                            .nodes
                                            .iter()
                                            .find(|n| {
                                                n.full_path
                                                    .as_os_str()
                                                    .eq_ignore_ascii_case(p.as_os_str())
                                            })
                                            .map(|n| n.id)
                                        {
                                            pending_nav = Some(nid);
                                        } else {
                                            pending_set_root = Some(p.clone());
                                        }
                                        r.close_menu();
                                    }
                                    r.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |rr| {
                                            if rr
                                                .small_button("×")
                                                .on_hover_text("Unpin")
                                                .clicked()
                                            {
                                                unpin_path = Some(p.clone());
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(up) = unpin_path {
                                ui.toggle_pinned_folder(&up);
                                let cdir = platform.0.config_dir();
                                ui.persist_full_state(&cdir, &state);
                            }
                        }

                        pm.separator();
                        pm.label(
                            egui::RichText::new("RECENT WORKSPACES")
                                .monospace()
                                .strong()
                                .size(9.5)
                                .color(c32(56, 189, 248, 255)),
                        );
                        let recents = ui.recent_roots.clone();
                        if recents.is_empty() {
                            pm.label(
                                egui::RichText::new("No recent workspaces yet.")
                                    .size(10.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        } else {
                            for rpath in recents.iter().take(8) {
                                let rlbl = rpath
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .filter(|s| !s.is_empty())
                                    .map(|s| s.to_string())
                                    .unwrap_or_else(|| rpath.to_string_lossy().to_string());
                                let is_cur_root = rpath
                                    .as_os_str()
                                    .eq_ignore_ascii_case(tree.root_path.as_os_str());
                                if pm
                                    .selectable_label(is_cur_root, truncate_str(&rlbl, 32))
                                    .on_hover_text(rpath.to_string_lossy())
                                    .clicked()
                                {
                                    if !is_cur_root {
                                        pending_set_root = Some(rpath.clone());
                                    }
                                    pm.close_menu();
                                }
                            }
                        }
                        if places_count > 0 {
                            pm.separator();
                            if pm.small_button("Choose Another Root Folder…").clicked() {
                                pending_actions.push(Action::SetRootByPath);
                                pm.close_menu();
                            }
                        }
                    },
                );

                // Right-aligned controls
                row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |right| {
                    if right
                        .button("↻")
                        .on_hover_text("Force rescan root folder from disk (F5)")
                        .clicked()
                    {
                        if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
                        let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                            include_system: state.include_system,
                            include_symlinks: state.include_symlinks,
                        });
                    }

                    if ui.rustyfiles_exe.is_some() {
                        let rf_sync_on = ui.follow_rustyfiles || ui.sync_vexpl_to_rf;
                        let rf_lbl = match (ui.follow_rustyfiles, ui.sync_vexpl_to_rf) {
                            (true, true) => "RF: ⇄",
                            (true, false) => "RF: ←",
                            (false, true) => "RF: →",
                            (false, false) => if ui.rf_is_running { "RF ●" } else { "RF ○" },
                        };
                        let rf_fill = if rf_sync_on {
                            c32(52, 211, 153, 85)
                        } else if ui.rf_is_running {
                            c32(16, 185, 129, 44)
                        } else {
                            c32(30, 41, 59, 195)
                        };
                        let rf_btn = egui::Button::new(
                            egui::RichText::new(rf_lbl).strong().color(if rf_sync_on || ui.rf_is_running {
                                c32(167, 243, 208, 255)
                            } else {
                                c32(203, 213, 225, 255)
                            }),
                        )
                        .fill(rf_fill);
                        let rf_resp = right
                            .add(rf_btn)
                            .on_hover_text("Left-click: Open RustyFiles Hub (Live Panes, Two-Way Color Tags, Tab Import, Default FM)\nRight-click: Toggle Two-Way Live Sync (VEXPL ↔ RustyFiles)");
                        if rf_resp.secondary_clicked() {
                            let next = !(ui.follow_rustyfiles && ui.sync_vexpl_to_rf);
                            ui.follow_rustyfiles = next;
                            ui.sync_vexpl_to_rf = next;
                            if next {
                                ui.last_rf_seen_path = None;
                                ui.last_rf_poll_time = -10.0;
                            }
                            state.status_toast = Some((
                                if next {
                                    "Two-Way Sync enabled (VEXPL ↔ RustyFiles)".into()
                                } else {
                                    "Two-Way RustyFiles sync paused".into()
                                },
                                now,
                                false,
                            ));
                        } else if rf_resp.clicked() {
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::RustyFiles;
                            ui.rf_is_running = platform.0.is_rustyfiles_running();
                            ui.rf_live_state = platform.0.rustyfiles_live_state();
                            ui.rf_tags = platform.0.rustyfiles_tags();
                            ui.rf_recent_cache = platform.0.rustyfiles_recent_folders(16);
                            ui.rf_dialog_folders = platform.0.rustyfiles_dialog_folders();
                            ui.rf_ferry_peers = platform.0.rustyfiles_ferry_peers();
                            ui.rf_accent_rgb = platform.0.rustyfiles_accent_color();
                            ui.rustyfiles_addon_installed =
                                platform.0.is_installed_as_rustyfiles_addon();
                        }
                    }

                    let ai_live_cnt = ui
                        .registered_agents
                        .iter()
                        .filter(|a| a.connected_live)
                        .count();
                    let ai_label = if ai_live_cnt > 0 {
                        format!("AI ({ai_live_cnt})")
                    } else {
                        "AI".to_string()
                    };
                    let ai_btn = egui::Button::new(
                        egui::RichText::new(ai_label)
                            .strong()
                            .color(c32(233, 213, 255, 255)),
                    )
                    .fill(if ui.drawer_open
                        && matches!(
                            ui.drawer_tab,
                            DrawerTab::AiHub | DrawerTab::Markdown | DrawerTab::Vault
                        )
                    {
                        c32(192, 132, 252, 78)
                    } else {
                        c32(192, 132, 252, 30)
                    })
                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 160)));
                    if right
                        .add(ai_btn)
                        .on_hover_text("Open Left Ops → AI & MCP, Markdown Scanner & Secrets Vault")
                        .clicked()
                    {
                        if ui.drawer_open && ui.drawer_tab == DrawerTab::AiHub {
                            ui.drawer_open = false;
                        } else {
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::AiHub;
                        }
                    }

                    let files_btn = egui::Button::new(format!(
                        "Ops & Files ({})",
                        format_number(active_node.direct_file_count)
                    ))
                    .fill(if ui.drawer_open && ui.drawer_tab == DrawerTab::Files {
                        c32(56, 189, 248, 60)
                    } else {
                        c32(30, 41, 59, 195)
                    });
                    if right
                        .add(files_btn)
                        .on_hover_text("Toggle Left Operations & Files Panel (I)")
                        .clicked()
                    {
                        if ui.drawer_open && ui.drawer_tab == DrawerTab::Files {
                            ui.drawer_open = false;
                        } else {
                            ui.drawer_open = true;
                            ui.drawer_tab = DrawerTab::Files;
                        }
                    }

                    // Search box (press Enter for full Search Panel + 3D voxel highlights)
                    let search_resp = right.add(
                        egui::TextEdit::singleline(&mut ui.search_query)
                            .desired_width(195.0)
                            .hint_text("Search… (Ctrl+F · Enter=Full)"),
                    );
                    if ui.request_focus_search {
                        search_resp.request_focus();
                        ui.request_focus_search = false;
                    }
                    if search_resp.lost_focus() && ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                        ui.drawer_open = true;
                        ui.drawer_tab = DrawerTab::Search;
                        trigger_workspace_search(&mut state, &mut ui, &tree, true);
                    }
                });
            });
        });

    /* ---------------- 1b. SEARCH DROPDOWN OVERLAY ---------------- */
    if !ui.search_query.trim().is_empty() && !(ui.drawer_open && ui.drawer_tab == DrawerTab::Search)
    {
        let (folder_hits, file_hits) = tree.search(&ui.search_query);
        egui::Area::new(egui::Id::new("search_results_popup"))
            .anchor(egui::Align2::RIGHT_TOP, [-16.0, 78.0])
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                egui::Frame::window(area.style())
                    .fill(c32(9, 14, 28, 246))
                    .show(area, |box_ui| {
                        box_ui.set_width(360.0);
                        box_ui.horizontal(|h| {
                            h.label(
                                egui::RichText::new("QUICK SEARCH")
                                    .monospace()
                                    .size(10.5)
                                    .color(c32(100, 116, 139, 255)),
                            );
                            h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                                if r.small_button("×").clicked() {
                                    ui.search_query.clear();
                                    state.clear_search_highlights();
                                }
                                if r.small_button("▸ Full Search & Content")
                                    .on_hover_text("Open persistent Search Panel (content, symbols, filters, 3D highlights)")
                                    .clicked()
                                {
                                    ui.drawer_open = true;
                                    ui.drawer_tab = DrawerTab::Search;
                                    trigger_workspace_search(&mut state, &mut ui, &tree, true);
                                }
                            });
                        });
                        box_ui.separator();

                        egui::ScrollArea::vertical()
                            .max_height(360.0)
                            .show(box_ui, |sc| {
                                if folder_hits.is_empty() && file_hits.is_empty() {
                                    sc.label(
                                        egui::RichText::new("No matching folders or files.")
                                            .color(c32(148, 163, 184, 255)),
                                    );
                                }

                                if !folder_hits.is_empty() {
                                    sc.label(
                                        egui::RichText::new(format!(
                                            "FOLDERS ({})",
                                            folder_hits.len()
                                        ))
                                        .monospace()
                                        .size(10.0)
                                        .color(c32(56, 189, 248, 255)),
                                    );
                                    for fid in folder_hits {
                                        let n = tree.node(fid);
                                        let label = format!(
                                            "{}   ({})",
                                            truncate_str(&n.name, 24),
                                            format_bytes(n.total_bytes)
                                        );
                                        if sc.selectable_label(false, label).clicked() {
                                            pending_jump_instant = Some(fid);
                                            ui.search_query.clear();
                                        }
                                    }
                                    sc.add_space(6.0);
                                }

                                if !file_hits.is_empty() {
                                    sc.label(
                                        egui::RichText::new(format!("FILES ({})", file_hits.len()))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(251, 191, 36, 255)),
                                    );
                                    for fi in file_hits {
                                        let label = format!(
                                            "• {}  [{}]  {}",
                                            truncate_str(&fi.name, 22),
                                            fi.category.short(),
                                            format_bytes(fi.size)
                                        );
                                        if sc
                                            .selectable_label(false, label)
                                            .on_hover_text(&fi.folder_rel)
                                            .clicked()
                                        {
                                            pending_jump_instant = Some(fi.folder_id);
                                            ui.drawer_open = true;
                                            ui.drawer_tab = DrawerTab::Files;
                                            ui.highlight_file = Some(fi.name.clone());
                                            ui.search_query.clear();
                                        }
                                    }
                                }
                            });
                    });
            });
    }

    /* ---------------- 2. UNIFIED RIGHT SIDE PANEL (Guides, Notifications & Inline Minimap) ---------------- */
    let is_panned_away =
        state.camera_pan.length() > 0.12 || state.target_camera_pan.length() > 0.12;
    let show_minimap = state.is_panning || is_panned_away || ui.minimap_pinned || ui.minimap_dragging;
    let minimap_inline_right =
        ui.right_panel_open && show_minimap && ui.minimap_dock == MinimapDock::Right && !ui.minimap_dragging;

    let pointer_in_right_drawer = render_right_widgets_panel(
        ctx,
        &platform,
        &agent_bridge,
        &mut state,
        &mut ui,
        &mut tex_cache,
        &mut images,
        &fs_cmd,
        &tree,
        active_node,
        minimap_inline_right,
        now,
    );
    /* ---------------- 3. COLLAPSIBLE LEFT OPERATIONS PANEL (Files & Edit, Create, Tree & Anchor, RustyFiles) ---------------- */
    let mut trigger_rescan = false;
    let mut pointer_in_left_drawer = false;
    if ui.drawer_open {
        let side_resp = egui::SidePanel::left("operations_drawer")
            .resizable(true)
            .default_width(ui.left_panel_width.clamp(280.0, 560.0))
            .min_width(320.0)
            .max_width(580.0)
            .frame(
                egui::Frame::NONE
                    .fill(c32(9, 14, 24, 236))
                    .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 56)))
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |panel| {
                // Header
                panel.horizontal(|h| {
                    h.vertical(|v| {
                        v.label(
                            egui::RichText::new(&active_node.name)
                                .strong()
                                .size(15.5)
                                .color(c32(248, 250, 252, 255)),
                        );
                        v.label(
                            egui::RichText::new(truncate_str(
                                &active_node.full_path.to_string_lossy(),
                                44,
                            ))
                            .monospace()
                            .size(10.5)
                            .color(c32(148, 163, 184, 255)),
                        );
                    });
                    h.with_layout(egui::Layout::right_to_left(egui::Align::Center), |r| {
                        if r.button("×").on_hover_text("Close operations panel (I)").clicked() {
                            ui.drawer_open = false;
                        }
                        if ui.rustyfiles_exe.is_some() {
                            if r.button("RF")
                                .on_hover_text("Open folder in RustyFiles (Ctrl+E)")
                                .clicked()
                            {
                                if let Err(err) =
                                    platform.0.open_in_rustyfiles(&active_node.full_path)
                                {
                                    state.status_toast = Some((err, now, true));
                                }
                            }
                        }
                        if r.button("Open")
                            .on_hover_text(if ui.prefer_rustyfiles_fm && ui.rustyfiles_exe.is_some() {
                                "Open folder in RustyFiles (Default FM)"
                            } else {
                                "Open folder in system file manager"
                            })
                            .clicked()
                        {
                            if ui.prefer_rustyfiles_fm && ui.rustyfiles_exe.is_some() {
                                if platform.0.open_in_rustyfiles(&active_node.full_path).is_err() {
                                    platform.0.open_in_file_manager(&active_node.full_path);
                                }
                            } else {
                                platform.0.open_in_file_manager(&active_node.full_path);
                            }
                        }
                        if r.button("⚙")
                            .on_hover_text("File Type Rules & Unknown Extensions")
                            .clicked()
                        {
                            ui.show_file_rules_modal = true;
                        }
                    });
                });

                panel.add_space(6.0);
                // Operations Tabs
                panel.horizontal_wrapped(|tabs| {
                    if tabs
                        .selectable_label(
                            ui.drawer_tab == DrawerTab::Files,
                            format!("■ Files ({})", format_number(ui.direct_files.len() as u64)),
                        )
                        .on_hover_text("Right Face: Open, Edit, Preview, Model Inspect & Manage Files")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Files;
                    }
                    let search_tab_lbl = if !ui.search_results.hits.is_empty() {
                        format!("Search ({})", ui.search_results.hits.len())
                    } else {
                        "Search".to_string()
                    };
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Search, search_tab_lbl)
                        .on_hover_text("Persistent Search Panel: names, file content, symbols, archives, duplicates, filters & recent AI agent searches (Ctrl+Shift+F)")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Search;
                    }
                    let git_tab_lbl = match ui.git_info.as_ref() {
                        Some(g) if !g.status_entries.is_empty() => {
                            format!("Git ({})", g.status_entries.len())
                        }
                        _ => "Git".to_string(),
                    };
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Git, git_tab_lbl)
                        .on_hover_text("Git & Branches: stage/unstage files, Split Diff vs HEAD, fetch/pull/push, stash & commit")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Git;
                    }
                    let term_lbl = if ui.terminal.is_running() {
                        "● Term"
                    } else {
                        "Term"
                    };
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Terminal, term_lbl)
                        .on_hover_text("Built-In Terminal & Project Command Runner synced to focused 3D voxel (Ctrl+`)")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Terminal;
                        ui.request_focus_terminal = true;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Create, "+ Create")
                        .on_hover_text("Left Face: Create Folders/Files & Workspace/Vault/Env Scaffolder")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Create;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Specs, "⚙ Folder & Tree")
                        .on_hover_text("Back/Top/Bottom Faces: Git, Rename, Delete, Properties, Copy/Cut & Subtree")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Specs;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::AiHub, "AI & MCP")
                        .on_hover_text("Self-Service AI Agent Onboarding Bridge, Live 3D Pipe Activity & MCP Mounts (WinFsp / FUSE)")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::AiHub;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Markdown, "■ Markdown")
                        .on_hover_text("AI Markdown Scanner, Viewer & Editor (AGENTS.md, CLAUDE.md, SKILL.md, Prompts & Docs)")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Markdown;
                    }
                    if tabs
                        .selectable_label(ui.drawer_tab == DrawerTab::Vault, "■ Secrets Vault")
                        .on_hover_text("Encrypted Secrets Vault for Git, .env, AI API Keys, MCP Tokens & .gitignore Leak Guard")
                        .clicked()
                    {
                        ui.drawer_tab = DrawerTab::Vault;
                    }
                    if ui.rustyfiles_exe.is_some() {
                        if tabs
                            .selectable_label(ui.drawer_tab == DrawerTab::RustyFiles, "RustyFiles")
                            .on_hover_text("Two-Way Sync, Accent Theme Sync, Ecosystem Tools, DirectLook, Ferry & Dock Pin")
                            .clicked()
                        {
                            ui.drawer_tab = DrawerTab::RustyFiles;
                            ui.rf_recent_cache = platform.0.rustyfiles_recent_folders(16);
                            ui.rf_dialog_folders = platform.0.rustyfiles_dialog_folders();
                            ui.rf_ferry_peers = platform.0.rustyfiles_ferry_peers();
                            ui.rf_accent_rgb = platform.0.rustyfiles_accent_color();
                            ui.rustyfiles_addon_installed =
                                platform.0.is_installed_as_rustyfiles_addon();
                        }
                    }
                });
                panel.separator();

                match ui.drawer_tab {
                    DrawerTab::Git => {
                        render_git_drawer_tab(
                            panel,
                            ctx,
                            &mut state,
                            &mut ui,
                            &tree,
                            &active_node.full_path,
                            now,
                            &mut pending_nav,
                            &mut trigger_rescan,
                        );
                    }
                    DrawerTab::Terminal => {
                        render_terminal_drawer_tab(
                            panel,
                            ctx,
                            &mut state,
                            &mut ui,
                            &active_node.full_path,
                            &tree.root_path,
                            now,
                        );
                    }
                    DrawerTab::Search => {
                        let cfg_dir = platform.0.config_dir();
                        render_search_drawer_tab(
                            panel,
                            ctx,
                            &mut state,
                            &mut ui,
                            &tree,
                            &cfg_dir,
                            now,
                        );
                    }
                    DrawerTab::Files => {
                        let has_rf = ui.rustyfiles_exe.is_some();
                        let has_dl = ui.directlook_exe.is_some();
                        let full_panel_w = panel.available_width();

                        // [ZIP] Compressed Folder Banner & Archive Options (when focused on an archive voxel!)
                        if active_node.is_archive {
                            let arch_path = active_node.full_path.clone();
                            let parent_dir = arch_path.parent().map(|p| p.to_path_buf());
                            let stem = arch_path
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| "extracted".to_string());
                            egui::Frame::NONE
                                .fill(c32(10, 16, 27, 238))
                                .stroke(egui::Stroke::new(1.2_f32, c32(245, 158, 11, 190)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(9))
                                .show(panel, |ac| {
                                    ac.set_width((full_panel_w - 20.0).max(180.0));
                                    ac.label(
                                        egui::RichText::new(format!(
                                            "[ZIP] COMPRESSED FOLDER [{}] · {} zip / {} unpacked",
                                            active_node.archive_format,
                                            format_bytes(active_node.archive_compressed_bytes),
                                            if active_node.archive_uncompressed_bytes > 0 {
                                                format_bytes(active_node.archive_uncompressed_bytes)
                                            } else {
                                                "—".to_string()
                                            }
                                        ))
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(c32(251, 191, 36, 255)),
                                    );
                                    ac.add_space(5.0);
                                    ac.horizontal_wrapped(|btns| {
                                        if has_rf
                                            && btns
                                                .button("Browse & Edit in RustyFiles")
                                                .on_hover_text("Open this archive directly as a live editable folder in RustyFiles")
                                                .clicked()
                                        {
                                            if let Err(err) = platform.0.open_in_rustyfiles(&arch_path) {
                                                state.status_toast = Some((err, now, true));
                                            }
                                        }
                                        if let Some(ref pdir) = parent_dir {
                                            if btns
                                                .button(format!("Extract → {}/", truncate_str(&stem, 14)))
                                                .on_hover_text("Extract contents into a new subfolder right beside this archive")
                                                .clicked()
                                            {
                                                let dest = pdir.join(&stem);
                                                platform.0.extract_archive(
                                                    &arch_path,
                                                    &dest,
                                                    ui.async_msg_tx.clone(),
                                                );
                                                state.status_toast = Some((
                                                    format!("Extracting '{}' → {}/…", active_node.name, stem),
                                                    now,
                                                    false,
                                                ));
                                            }
                                            if btns
                                                .button("Extract Here")
                                                .on_hover_text("Extract directly into the parent folder")
                                                .clicked()
                                            {
                                                platform.0.extract_archive(
                                                    &arch_path,
                                                    pdir,
                                                    ui.async_msg_tx.clone(),
                                                );
                                                state.status_toast = Some((
                                                    format!("Extracting '{}' into parent…", active_node.name),
                                                    now,
                                                    false,
                                                ));
                                            }
                                        }
                                        if has_rf && btns.button("↻ Convert…").clicked() {
                                            ui.convert_target_file = Some(arch_path.clone());
                                            ui.convert_format_input = if active_node.archive_format == "ZIP" {
                                                "7z".to_string()
                                            } else {
                                                "zip".to_string()
                                            };
                                        }
                                    });
                                });
                            panel.add_space(6.0);
                        }

                        // Built-in Inline Quick Editor (when editing a file!)
                        // Agent-Touched Files Strip (shows ONLY files AI agents are actively working on!)
                        if !ui.agent_touched_files.is_empty() {
                            let strip_w = (full_panel_w - 28.0).max(180.0);
                            egui::Frame::NONE
                                .fill(c32(9, 15, 27, 224))
                                .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 115)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(panel, |af| {
                                    af.set_width(strip_w);
                                    af.set_max_width(strip_w);
                                    af.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new(format!(
                                                "AGENT FILES ({})",
                                                ui.agent_touched_files.len()
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(9.4)
                                            .color(c32(192, 132, 252, 255)),
                                        );
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("IDE")
                                                    .on_hover_text("Open Full Live IDE Editor Window")
                                                    .clicked()
                                                {
                                                    if ui.editing_file_path.is_none() {
                                                        if let Some(first) = ui.agent_touched_files.first() {
                                                            if let Ok(txt) = fs::read_to_string(&first.path) {
                                                                ui.editing_file_path = Some(first.path.clone());
                                                                ui.editing_prev_content = txt.clone();
                                                                ui.editing_file_content = txt;
                                                                ui.editing_file_dirty = false;
                                                            }
                                                        }
                                                    }
                                                    ui.show_ide_editor = true;
                                                }
                                                r.checkbox(&mut ui.editor_follow_agent, "Live")
                                                    .on_hover_text("Auto-load & live-update files as AI agents touch them");
                                            },
                                        );
                                    });
                                    af.add_space(2.0);
                                    let mut open_agent_file: Option<AgentTouchedFile> = None;
                                    af.horizontal_wrapped(|r| {
                                        r.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
                                        for item in ui.agent_touched_files.iter().take(6) {
                                            let active_sel = ui
                                                .editing_file_path
                                                .as_ref()
                                                .map_or(false, |p| {
                                                    normalize_path_cmp(p) == normalize_path_cmp(&item.path)
                                                });
                                            let lbl = egui::RichText::new(format!(
                                                "● [{}] {}",
                                                item.callsign,
                                                truncate_str(&item.file_name, 14)
                                            ))
                                            .monospace()
                                            .size(9.4)
                                            .color(if active_sel {
                                                c32(255, 255, 255, 255)
                                            } else {
                                                rgb32(item.rgb)
                                            });
                                            if r.selectable_label(active_sel, lbl)
                                                .on_hover_text(format!(
                                                    "[{}] {} · {} ({})",
                                                    item.callsign,
                                                    item.action_label,
                                                    item.path.display(),
                                                    item.time_str
                                                ))
                                                .clicked()
                                            {
                                                open_agent_file = Some(item.clone());
                                            }
                                        }
                                    });
                                    if let Some(af_item) = open_agent_file {
                                        if let Ok(txt) = fs::read_to_string(&af_item.path) {
                                            ui.sync_active_to_ide_tabs();
                                            ui.editing_file_path = Some(af_item.path.clone());
                                            ui.editing_prev_content = txt.clone();
                                            ui.editing_file_content = txt.clone();
                                            ui.editing_file_dirty = false;
                                            ui.editing_live_diff.clear();
                                            ui.editing_diff_stats = (0, 0);
                                            ui.editing_diff_source.clear();
                                            ui.editing_external_changed = None;
                                            ui.editing_last_agent_badge = Some((
                                                format!("[{}] {}", af_item.callsign, af_item.action_label),
                                                af_item.rgb,
                                                af_item.time_str,
                                                now,
                                            ));
                                            ui.populate_best_diff_for_active(
                                                &af_item.path,
                                                &txt,
                                                af_item.action_label.eq_ignore_ascii_case("created"),
                                            );
                                            ui.sync_active_to_ide_tabs();
                                        }
                                    }
                                });
                            panel.add_space(6.0);
                        }

                        // Inline live code editor (when docked in Left Panel — click IDE to expand to full IDE window!)
                        if !ui.show_ide_editor {
                        if let Some(edit_path) = ui.editing_file_path.clone() {
                            let fname = edit_path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| edit_path.to_string_lossy().to_string());
                            let ed_w = (full_panel_w - 28.0).max(180.0);
                            let live_flash = ui
                                .editing_last_agent_badge
                                .as_ref()
                                .map_or(false, |(_, _, _, ts)| (now - *ts) < 4.0);
                            let ed_stroke_col = if live_flash {
                                ui.editing_last_agent_badge
                                    .as_ref()
                                    .map(|(_, rgb, _, _)| c32(rgb[0], rgb[1], rgb[2], 235))
                                    .unwrap_or_else(|| c32(127, 227, 181, 220))
                            } else {
                                c32(129, 140, 248, 175)
                            };
                            egui::Frame::NONE
                                .fill(c32(8, 13, 25, 235))
                                .stroke(egui::Stroke::new(1.2_f32, ed_stroke_col))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(8))
                                .show(panel, |ed| {
                                    ed.set_width(ed_w);
                                    ed.set_max_width(ed_w);
                                    ed.horizontal(|h| {
                                        let dirty = if ui.editing_file_dirty { " *" } else { "" };
                                        let short_fn = truncate_str(&fname, 15);
                                        h.label(
                                            egui::RichText::new(format!("■ {short_fn}{dirty}"))
                                                .monospace()
                                                .strong()
                                                .size(10.4)
                                                .color(c32(165, 180, 252, 255)),
                                        )
                                        .on_hover_text(edit_path.display().to_string());
                                        h.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |r| {
                                                if r.small_button("×").on_hover_text("Close editor").clicked() {
                                                    ui.editing_file_path = None;
                                                    ui.editing_file_content.clear();
                                                    ui.editing_file_dirty = false;
                                                    ui.editing_external_changed = None;
                                                }
                                                if r.small_button("IDE")
                                                    .on_hover_text("Expand into large IDE-style live editor window")
                                                    .clicked()
                                                {
                                                    ui.show_ide_editor = true;
                                                }
                                                if r.small_button("Ext")
                                                    .on_hover_text("Open in external editor")
                                                    .clicked()
                                                {
                                                    if let Err(err) =
                                                        platform.0.open_file_in_editor(&edit_path)
                                                    {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                                if r.small_button("Save").clicked() {
                                                    match fs::write(&edit_path, &ui.editing_file_content) {
                                                        Ok(_) => {
                                                            ui.editing_file_dirty = false;
                                                            ui.editing_prev_content =
                                                                ui.editing_file_content.clone();
                                                            ui.editing_external_changed = None;
                                                            state.status_toast = Some((
                                                                format!("Saved {fname}"),
                                                                now,
                                                                false,
                                                            ));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((
                                                                format!("Save failed: {e}"),
                                                                now,
                                                                true,
                                                            ));
                                                        }
                                                    }
                                                }
                                            },
                                        );
                                    });
                                    // Live status & [Code | Diff] bar
                                    ed.horizontal_wrapped(|bar| {
                                        if bar
                                            .selectable_label(ui.editor_view_mode == 0, "Code")
                                            .clicked()
                                        {
                                            ui.editor_view_mode = 0;
                                        }
                                        let diff_lbl = if ui.editing_diff_stats.0 > 0
                                            || ui.editing_diff_stats.1 > 0
                                        {
                                            format!(
                                                "Diff (+{} -{})",
                                                ui.editing_diff_stats.0, ui.editing_diff_stats.1
                                            )
                                        } else {
                                            "Diff".to_string()
                                        };
                                        if bar
                                            .selectable_label(ui.editor_view_mode == 1, diff_lbl)
                                            .clicked()
                                        {
                                            ui.editor_view_mode = 1;
                                            if ui.editing_live_diff.is_empty() {
                                                let cur_txt = ui.editing_file_content.clone();
                                                ui.populate_best_diff_for_active(&edit_path, &cur_txt, false);
                                            }
                                        }
                                        bar.checkbox(&mut ui.editor_highlight_changes, "HL")
                                            .on_hover_text("Highlight changed lines (+ emerald / ~ amber) in the code viewer");
                                        if let Some(ln) = ui.editing_focus_line {
                                            if bar
                                                .small_button(
                                                    egui::RichText::new(format!("↓ L{ln}"))
                                                        .monospace()
                                                        .size(9.0)
                                                        .color(c32(127, 227, 181, 255)),
                                                )
                                                .on_hover_text(format!(
                                                    "Scroll directly to edited line {ln}"
                                                ))
                                                .clicked()
                                            {
                                                ui.editor_view_mode = 0;
                                                ui.editing_scroll_to_line = Some(ln);
                                            }
                                        }
                                        if let Some((ref badge, rgb, ref tstr, _)) =
                                            ui.editing_last_agent_badge
                                        {
                                            bar.label(
                                                egui::RichText::new(format!("● {badge} {tstr}"))
                                                    .monospace()
                                                    .size(9.0)
                                                    .color(rgb32(rgb)),
                                            );
                                        }
                                    });
                                    if let Some((ref who, rgb)) = ui.editing_external_changed.clone() {
                                        ed.horizontal_wrapped(|warn| {
                                            warn.label(
                                                egui::RichText::new(format!("[!] Updated by {who}"))
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(rgb32(rgb)),
                                            );
                                            if warn.small_button("↻ Reload").clicked() {
                                                if let Ok(fresh) = fs::read_to_string(&edit_path) {
                                                    let (a, r, dl) = compute_live_diff(
                                                        &ui.editing_file_content,
                                                        &fresh,
                                                    );
                                                    let first_ln = dl.iter().find_map(|d| match d {
                                                        LiveDiffLine::Added(ln, _)
                                                        | LiveDiffLine::Removed(ln, _) => Some(*ln),
                                                        LiveDiffLine::Context(_, _) => None,
                                                    });
                                                    ui.editing_prev_content =
                                                        std::mem::replace(&mut ui.editing_file_content, fresh);
                                                    ui.editing_diff_stats = (a, r);
                                                    ui.editing_live_diff = dl;
                                                    ui.editing_focus_line = first_ln;
                                                    ui.editing_scroll_to_line = first_ln;
                                                    ui.editing_file_dirty = false;
                                                    ui.editing_external_changed = None;
                                                }
                                            }
                                        });
                                    }
                                    ed.add_space(3.0);
                                    if ui.editor_view_mode == 1 {
                                        egui::ScrollArea::both()
                                            .id_salt("inline_file_diff_scroll")
                                            .max_width(ed_w - 4.0)
                                            .max_height(190.0)
                                            .auto_shrink([false, false])
                                            .show(ed, |sc| {
                                                render_live_diff_lines(sc, &ui.editing_live_diff);
                                            });
                                    } else {
                                        let mut inline_scroll = egui::ScrollArea::both()
                                            .id_salt("inline_file_editor_scroll")
                                            .max_width(ed_w - 4.0)
                                            .max_height(190.0)
                                            .auto_shrink([false, false]);
                                        if let Some(target_ln) = ui.editing_scroll_to_line.take() {
                                            inline_scroll = inline_scroll.vertical_scroll_offset(
                                                (target_ln.saturating_sub(4) as f32) * 14.5,
                                            );
                                        }
                                        let inline_lang = CodeLang::from_path(Some(&edit_path));
                                        let hl_term = crate::search::parse_query(&ui.search_query)
                                            .terms
                                            .into_iter()
                                            .next()
                                            .unwrap_or_default();
                                        let inline_diff_markers = if ui.editor_highlight_changes {
                                            changed_line_markers(&ui.editing_live_diff)
                                        } else {
                                            std::collections::HashMap::new()
                                        };
                                        let mut inline_layouter =
                                            |ui_ref: &egui::Ui, string: &str, wrap_width: f32| {
                                                let dm = if inline_diff_markers.is_empty() {
                                                    None
                                                } else {
                                                    Some(&inline_diff_markers)
                                                };
                                                let job = highlight_code_job_with_search_and_diff(
                                                    string,
                                                    inline_lang,
                                                    11.5,
                                                    wrap_width,
                                                    &hl_term,
                                                    dm,
                                                );
                                                ui_ref.fonts(|f| f.layout_job(job))
                                            };
                                        inline_scroll.show(ed, |sc| {
                                            let resp = sc.add(
                                                egui::TextEdit::multiline(
                                                    &mut ui.editing_file_content,
                                                )
                                                .code_editor()
                                                .layouter(&mut inline_layouter)
                                                .desired_width((ed_w - 18.0).max(140.0))
                                                .desired_rows(10),
                                            );
                                            if resp.changed() {
                                                ui.editing_file_dirty = true;
                                            }
                                        });
                                    }
                                });
                            panel.add_space(6.0);
                        }
                        }

                        // Inline RustyFiles Convert bar (when triggered on a file)
                        if let Some(conv_path) = ui.convert_target_file.clone() {
                            let cname = conv_path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            egui::Frame::NONE
                                .fill(c32(15, 23, 42, 235))
                                .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 180)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(8))
                                .show(panel, |cb| {
                                    cb.set_width((full_panel_w - 18.0).max(180.0));
                                    cb.horizontal(|h| {
                                        h.label(
                                            egui::RichText::new(format!("↻ Convert {cname} →"))
                                                .strong()
                                                .size(11.0)
                                                .color(c32(251, 191, 36, 255)),
                                        );
                                        h.add(
                                            egui::TextEdit::singleline(&mut ui.convert_format_input)
                                                .desired_width(64.0)
                                                .hint_text("png / pdf"),
                                        );
                                        if h.small_button("Run").clicked() {
                                            let fmt = ui.convert_format_input.trim().to_string();
                                            if !fmt.is_empty() {
                                                platform.0.convert_with_rustyfiles(
                                                    &[conv_path.clone()],
                                                    &fmt,
                                                    ui.async_msg_tx.clone(),
                                                );
                                                state.status_toast = Some((
                                                    format!("Converting {cname} → .{fmt} via RustyFiles…"),
                                                    now,
                                                    false,
                                                ));
                                                ui.convert_target_file = None;
                                            }
                                        }
                                        if h.small_button("×").clicked() {
                                            ui.convert_target_file = None;
                                        }
                                    });
                                    cb.horizontal_wrapped(|p| {
                                        for quick in ["png", "jpg", "webp", "pdf", "mp3", "mp4", "zip", "json", "csv"] {
                                            if p.small_button(format!(".{quick}")).clicked() {
                                                ui.convert_format_input = quick.to_string();
                                            }
                                        }
                                    });
                                });
                            panel.add_space(5.0);
                        }

                        // Bulk File Clipboard Banner (Paste / Move copied files into ANY focused 3D voxel!)
                        if !ui.bulk_file_clipboard.is_empty() {
                            let clip_count = ui.bulk_file_clipboard.len();
                            let is_move = ui.bulk_clipboard_is_move;
                            egui::Frame::NONE
                                .fill(c32(12, 26, 22, 225))
                                .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 175)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(panel, |cb| {
                                    cb.set_width((full_panel_w - 18.0).max(180.0));
                                    cb.horizontal_wrapped(|h| {
                                        h.label(
                                            egui::RichText::new(format!(
                                                "{} {} file{}",
                                                if is_move { "Cut" } else { "Copied" },
                                                clip_count,
                                                if clip_count == 1 { "" } else { "s" }
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(10.0)
                                            .color(c32(127, 227, 181, 255)),
                                        );
                                        let paste_lbl = if is_move { "Move Here" } else { "Paste Here" };
                                        if h.small_button(paste_lbl).clicked() {
                                            let items = ui.bulk_file_clipboard.clone();
                                            let mut ok_n = 0usize;
                                            let mut errs = 0usize;
                                            for src in &items {
                                                let Some(fname) = src.file_name() else { continue };
                                                let mut dst = active_node.full_path.join(fname);
                                                if dst == *src {
                                                    if is_move {
                                                        continue;
                                                    }
                                                    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
                                                    let ext = src.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
                                                    dst = active_node.full_path.join(format!("{stem}_copy{ext}"));
                                                }
                                                let res = if is_move {
                                                    fs::rename(src, &dst).or_else(|_| {
                                                        fs::copy(src, &dst).and_then(|_| fs::remove_file(src))
                                                    })
                                                } else {
                                                    fs::copy(src, &dst).map(|_| ())
                                                };
                                                if res.is_ok() {
                                                    ok_n += 1;
                                                } else {
                                                    errs += 1;
                                                }
                                            }
                                            if is_move {
                                                ui.bulk_file_clipboard.clear();
                                            }
                                            let verb = if is_move { "Moved" } else { "Pasted" };
                                            let msg = if errs == 0 {
                                                format!("{verb} {ok_n} file(s) into {}", active_node.name)
                                            } else {
                                                format!("{verb} {ok_n} file(s) ({errs} failed)")
                                            };
                                            state.status_toast = Some((msg, now, errs > 0));
                                            trigger_rescan = true;
                                        }
                                        if h.small_button("×").clicked() {
                                            ui.bulk_file_clipboard.clear();
                                        }
                                    });
                                });
                            panel.add_space(4.0);
                        }

                        // Multi-select batch action bar (Copy / Cut / Zip / Delete + DirectLook / Convert)
                        if !ui.selected_files.is_empty() {
                            let sel_paths: Vec<PathBuf> = ui
                                .selected_files
                                .iter()
                                .map(|n| active_node.full_path.join(n))
                                .collect();
                            egui::Frame::NONE
                                .fill(c32(11, 20, 32, 225))
                                .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 175)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .show(panel, |bar| {
                                    bar.set_width((full_panel_w - 18.0).max(180.0));
                                    bar.horizontal_wrapped(|h| {
                                        h.label(
                                            egui::RichText::new(format!(
                                                "{} selected",
                                                sel_paths.len()
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(10.5)
                                            .color(c32(56, 189, 248, 255)),
                                        );
                                        if h.small_button("Copy")
                                            .on_hover_text("Copy selected files to paste into any 3D voxel")
                                            .clicked()
                                        {
                                            ui.bulk_file_clipboard = sel_paths.clone();
                                            ui.bulk_clipboard_is_move = false;
                                            state.status_toast = Some((
                                                format!("Copied {} file(s) — navigate to any voxel & click Paste Here", sel_paths.len()),
                                                now,
                                                false,
                                            ));
                                        }
                                        if h.small_button("Cut")
                                            .on_hover_text("Cut selected files to move into another 3D voxel")
                                            .clicked()
                                        {
                                            ui.bulk_file_clipboard = sel_paths.clone();
                                            ui.bulk_clipboard_is_move = true;
                                            state.status_toast = Some((
                                                format!("Cut {} file(s) — navigate to target voxel & click Move Here", sel_paths.len()),
                                                now,
                                                false,
                                            ));
                                        }
                                        if h.small_button("Zip")
                                            .on_hover_text("Create a .zip archive from selected files in this folder")
                                            .clicked()
                                        {
                                            let ts = chrono::Local::now().format("%H%M%S");
                                            let zip_name = format!("bundle_{ts}.zip");
                                            let zip_path = active_node.full_path.join(&zip_name);
                                            match create_zip_from_files(&zip_path, &sel_paths) {
                                                Ok(n) => {
                                                    ui.selected_files.clear();
                                                    state.status_toast = Some((
                                                        format!("Created {zip_name} ({n} files)"),
                                                        now,
                                                        false,
                                                    ));
                                                    trigger_rescan = true;
                                                }
                                                Err(e) => state.status_toast = Some((e, now, true)),
                                            }
                                        }
                                        if !ui.confirm_bulk_delete {
                                            if h.small_button("Delete")
                                                .on_hover_text("Delete all selected files (asks confirmation)")
                                                .clicked()
                                            {
                                                ui.confirm_bulk_delete = true;
                                            }
                                        } else {
                                            let del_btn = egui::Button::new(
                                                egui::RichText::new(format!("Confirm Delete ({})", sel_paths.len()))
                                                    .color(c32(254, 202, 202, 255)),
                                            )
                                            .small()
                                            .fill(c32(127, 29, 29, 220));
                                            if h.add(del_btn).clicked() {
                                                let mut ok_n = 0usize;
                                                for p in &sel_paths {
                                                    if fs::remove_file(p).is_ok() {
                                                        ok_n += 1;
                                                    }
                                                }
                                                ui.selected_files.clear();
                                                ui.confirm_bulk_delete = false;
                                                state.status_toast = Some((
                                                    format!("Deleted {ok_n} file(s)"),
                                                    now,
                                                    false,
                                                ));
                                                trigger_rescan = true;
                                            }
                                            if h.small_button("Cancel").clicked() {
                                                ui.confirm_bulk_delete = false;
                                            }
                                        }
                                        if has_dl {
                                            let dl_lbl = if sel_paths.len() == 2 {
                                                "▸ Compare in DirectLook"
                                            } else {
                                                "▸ DirectLook (Space)"
                                            };
                                            if h.small_button(dl_lbl).clicked() {
                                                if let Err(err) =
                                                    platform.0.preview_in_directlook(&sel_paths)
                                                {
                                                    state.status_toast = Some((err, now, true));
                                                }
                                            }
                                        }
                                        if has_rf && h.small_button("↻ Convert…").clicked() {
                                            if let Some(first) = sel_paths.first() {
                                                ui.convert_target_file = Some(first.clone());
                                            }
                                        }
                                        if h.small_button("Clear").clicked() {
                                            ui.selected_files.clear();
                                            ui.confirm_bulk_delete = false;
                                        }
                                    });
                                });
                            panel.add_space(5.0);
                        }

                        // Inline Delete Confirmation bar
                        if let Some(del_path) = ui.confirm_delete_file.clone() {
                            let dname = del_path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            egui::Frame::NONE
                                .fill(c32(69, 10, 10, 220))
                                .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 210)))
                                .corner_radius(egui::CornerRadius::ZERO)
                                .inner_margin(egui::Margin::same(8))
                                .show(panel, |cf| {
                                    cf.set_width((full_panel_w - 18.0).max(180.0));
                                    cf.horizontal_wrapped(|h| {
                                        h.label(
                                            egui::RichText::new(format!("Delete '{dname}'?"))
                                                .strong()
                                                .color(c32(254, 202, 202, 255)),
                                        );
                                        if h.small_button("× Confirm Delete").clicked() {
                                            match fs::remove_file(&del_path) {
                                                Ok(_) => {
                                                    if ui.editing_file_path.as_ref() == Some(&del_path) {
                                                        ui.editing_file_path = None;
                                                    }
                                                    ui.selected_files.retain(|n| n != &dname);
                                                    state.status_toast = Some((
                                                        format!("Deleted {dname}"),
                                                        now,
                                                        false,
                                                    ));
                                                    trigger_rescan = true;
                                                }
                                                Err(e) => {
                                                    state.status_toast = Some((
                                                        format!("Delete failed: {e}"),
                                                        now,
                                                        true,
                                                    ));
                                                }
                                            }
                                            ui.confirm_delete_file = None;
                                        }
                                        if h.small_button("Cancel").clicked() {
                                            ui.confirm_delete_file = None;
                                        }
                                    });
                                });
                            panel.add_space(5.0);
                        }

                        let mut counts = [0u64; 10];
                        for f in &ui.direct_files {
                            counts[f.category.index()] += 1;
                        }
                        panel.horizontal_wrapped(|chips| {
                            if chips
                                .selectable_label(
                                    ui.selected_category.is_none(),
                                    format!("All ({})", ui.direct_files.len()),
                                )
                                .clicked()
                            {
                                ui.selected_category = None;
                            }
                            for cat in ALL_CATEGORIES {
                                let c = counts[cat.index()];
                                if c == 0 {
                                    continue;
                                }
                                let active = ui.selected_category == Some(cat);
                                let text = egui::RichText::new(format!("● {} ({c})", cat.short()))
                                    .size(11.0)
                                    .color(if active {
                                        c32(248, 250, 252, 255)
                                    } else {
                                        rgb32(cat.rgb())
                                    });
                                if chips.selectable_label(active, text).clicked() {
                                    ui.selected_category = Some(cat);
                                }
                            }
                        });

                        panel.add_space(4.0);
                        panel.horizontal(|ctl| {
                            let filter_w = (full_panel_w - 168.0).max(110.0);
                            ctl.add(
                                egui::TextEdit::singleline(&mut ui.file_filter)
                                    .desired_width(filter_w)
                                    .hint_text("Filter direct files…"),
                            );
                            egui::ComboBox::from_id_salt("file_sort_combo")
                                .selected_text(match ui.file_sort {
                                    FileSort::Name => "Name (A–Z)",
                                    FileSort::Size => "Largest",
                                    FileSort::Modified => "Recent",
                                })
                                .width(100.0)
                                .show_ui(ctl, |cb| {
                                    cb.selectable_value(&mut ui.file_sort, FileSort::Name, "Name (A–Z)");
                                    cb.selectable_value(&mut ui.file_sort, FileSort::Size, "Largest First");
                                    cb.selectable_value(
                                        &mut ui.file_sort,
                                        FileSort::Modified,
                                        "Recently Modified",
                                    );
                                });
                            if ctl
                                .small_button("+ File")
                                .on_hover_text("Switch to Create tab (Left Face)")
                                .clicked()
                            {
                                ui.drawer_tab = DrawerTab::Create;
                            }
                        });
                        panel.add_space(4.0);

                        let q = ui.file_filter.trim().to_ascii_lowercase();
                        let mut filtered: Vec<DirectFileEntry> = ui
                            .direct_files
                            .iter()
                            .filter(|f| {
                                ui.selected_category
                                    .map_or(true, |cat| f.category == cat)
                            })
                            .filter(|f| q.is_empty() || f.name.to_ascii_lowercase().contains(&q))
                            .cloned()
                            .collect();

                        match ui.file_sort {
                            FileSort::Name => filtered.sort_by(|a, b| nat_cmp(&a.name, &b.name)),
                            FileSort::Size => filtered.sort_by(|a, b| {
                                b.size.cmp(&a.size).then_with(|| nat_cmp(&a.name, &b.name))
                            }),
                            FileSort::Modified => {
                                filtered.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms))
                            }
                        }

                        egui::ScrollArea::vertical()
                            .id_salt("left_files_list_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let row_inner_w = (sc.available_width() - 20.0).max(180.0);
                                if filtered.is_empty() {
                                    sc.add_space(14.0);
                                    let msg = if ui.direct_files.is_empty()
                                        && !active_node.children.is_empty()
                                    {
                                        format!(
                                            "No direct files in {}.\n{} subfolders sit above along the green 90° pipe ({} total files).",
                                            active_node.name,
                                            active_node.children.len(),
                                            format_number(active_node.total_file_count)
                                        )
                                    } else {
                                        "No matching direct files in this folder.".to_string()
                                    };
                                    sc.label(egui::RichText::new(msg).color(c32(148, 163, 184, 255)));
                                } else {
                                    for f in filtered.into_iter().take(400) {
                                        let is_sel = ui.selected_files.iter().any(|s| s == &f.name);
                                        let is_hl = ui
                                            .highlight_file
                                            .as_deref()
                                            .map_or(false, |h| h == f.name);
                                        let full_file = active_node.full_path.join(&f.name);
                                        egui::Frame::NONE
                                            .fill(if is_sel || is_hl {
                                                c32(56, 189, 248, 45)
                                            } else {
                                                c32(15, 23, 42, 172)
                                            })
                                            .corner_radius(egui::CornerRadius::ZERO)
                                            .inner_margin(egui::Margin::symmetric(8, 5))
                                            .show(sc, |row_ui| {
                                                row_ui.set_width(row_inner_w);
                                                row_ui.horizontal(|r| {
                                                    let mut checked = is_sel;
                                                    if r.checkbox(&mut checked, "").changed() {
                                                        if checked {
                                                            ui.selected_files.push(f.name.clone());
                                                        } else {
                                                            ui.selected_files.retain(|s| s != &f.name);
                                                        }
                                                    }
                                                    r.label(
                                                        egui::RichText::new("●")
                                                            .color(rgb32(f.category.rgb()))
                                                            .size(9.5),
                                                    );
                                                    r.vertical(|v| {
                                                        let disp_name = if f.is_symlink {
                                                            format!("↪ {}", truncate_str(&f.name, 22))
                                                        } else {
                                                            truncate_str(&f.name, 24)
                                                        };
                                                        let name_col = if f.symlink_broken {
                                                            c32(248, 113, 113, 255)
                                                        } else if f.is_symlink {
                                                            c32(103, 232, 249, 255)
                                                        } else {
                                                            c32(241, 245, 249, 255)
                                                        };
                                                        let tip = if let Some(ref tgt) = f.symlink_target {
                                                            format!("{}\n{} → {}\nClick to open", f.name, f.symlink_kind, tgt)
                                                        } else {
                                                            format!("{}\nClick to open with default app", f.name)
                                                        };
                                                        if v.link(
                                                            egui::RichText::new(disp_name)
                                                                .size(12.0)
                                                                .color(name_col),
                                                        )
                                                        .on_hover_text(tip)
                                                        .clicked()
                                                        {
                                                            if let Err(err) =
                                                                platform.0.open_file_default(&full_file)
                                                            {
                                                                state.status_toast =
                                                                    Some((err, now, true));
                                                            }
                                                        }

                                                        let sub_text = format!(
                                                            "{} · {} · {}",
                                                            f.category.short(),
                                                            f.ext,
                                                            format_bytes(f.size)
                                                        );
                                                        v.label(
                                                            egui::RichText::new(sub_text)
                                                                .monospace()
                                                                .size(9.5)
                                                                .color(c32(100, 116, 139, 255)),
                                                        );

                                                        // Pure-Rust AI Model Header Inspector (.gguf / .safetensors / .onnx / .pt)
                                                        if matches!(
                                                            f.ext.as_str(),
                                                            ".gguf"
                                                                | ".safetensors"
                                                                | ".onnx"
                                                                | ".pt"
                                                                | ".pth"
                                                                | ".ckpt"
                                                        ) {
                                                            let info_opt = ui
                                                                .model_inspect_cache
                                                                .entry(full_file.clone())
                                                                .or_insert_with(|| {
                                                                    inspect_ai_model_file(&full_file)
                                                                })
                                                                .clone();
                                                            if let Some(mi) = info_opt {
                                                                v.label(
                                                                    egui::RichText::new(format!(
                                                                        "[{}] {}",
                                                                        mi.format, mi.summary
                                                                    ))
                                                                    .monospace()
                                                                    .size(9.5)
                                                                    .color(c32(125, 211, 252, 255)),
                                                                );
                                                            }
                                                        }
                                                    });

                                                    r.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |acts| {
                                                            acts.spacing_mut().item_spacing =
                                                                egui::vec2(3.0, 2.0);
                                                            if acts
                                                                .small_button("×")
                                                                .on_hover_text("Delete file")
                                                                .clicked()
                                                            {
                                                                ui.confirm_delete_file =
                                                                    Some(full_file.clone());
                                                            }
                                                            // MCPFS (Linux) & mcpmount (Windows) tools/* 1-click runner
                                                            let is_mcp_mount = matches!(
                                                                active_node.mount_badge.as_deref(),
                                                                Some("MCPFS") | Some("MCPMOUNT")
                                                            );
                                                            let is_mcpfs_tool = platform
                                                                .0
                                                                .supports_virtual_folders()
                                                                && (is_mcp_mount
                                                                    || active_node
                                                                        .name
                                                                        .eq_ignore_ascii_case("tools"));
                                                            if is_mcpfs_tool
                                                                && acts
                                                                    .small_button("▶")
                                                                    .on_hover_text(
                                                                        "Run MCP tool (--help) in terminal",
                                                                    )
                                                                    .clicked()
                                                            {
                                                                let cmd = if cfg!(windows) {
                                                                    let esc = full_file
                                                                        .to_string_lossy()
                                                                        .replace('\'', "''");
                                                                    format!(
                                                                        "& '{esc}' --help\nWrite-Host ''\nWrite-Host 'Tool ready: {esc}' -ForegroundColor Cyan"
                                                                    )
                                                                } else {
                                                                    format!(
                                                                        "'{}' --help; echo ''; echo 'MCPFS tool path: {}'",
                                                                        full_file.display(),
                                                                        full_file.display()
                                                                    )
                                                                };
                                                                match platform
                                                                    .0
                                                                    .open_terminal_with_command(
                                                                        &active_node.full_path,
                                                                        &cmd,
                                                                    ) {
                                                                    Ok(_) => {
                                                                        state.record_activity(
                                                                            &active_node.full_path,
                                                                            ActivityKind::Agent,
                                                                            format!(
                                                                                "MCP tool {}",
                                                                                f.name
                                                                            ),
                                                                        );
                                                                        state.status_toast = Some((
                                                                            format!(
                                                                                "Opened MCP tool '{}' in terminal",
                                                                                f.name
                                                                            ),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                    }
                                                                    Err(err) => {
                                                                        state.status_toast =
                                                                            Some((err, now, true));
                                                                    }
                                                                }
                                                            }
                                                            if acts
                                                                .small_button("^")
                                                                .on_hover_text(if has_rf {
                                                                    "Reveal in RustyFiles"
                                                                } else {
                                                                    "Reveal in system file manager"
                                                                })
                                                                .clicked()
                                                            {
                                                                if has_rf {
                                                                    if let Err(err) = platform
                                                                        .0
                                                                        .reveal_file_in_rustyfiles(
                                                                            &full_file,
                                                                        )
                                                                    {
                                                                        state.status_toast =
                                                                            Some((err, now, true));
                                                                    }
                                                                } else {
                                                                    platform
                                                                        .0
                                                                        .reveal_file_in_file_manager(
                                                                            &full_file,
                                                                        );
                                                                }
                                                            }
                                                            let is_rf_archive = has_rf
                                                                && matches!(
                                                                    f.ext.as_str(),
                                                                    ".zip"
                                                                        | ".7z"
                                                                        | ".rar"
                                                                        | ".tar"
                                                                        | ".iso"
                                                                );
                                                            if is_rf_archive
                                                                && acts
                                                                    .small_button("[ZIP]")
                                                                    .on_hover_text(
                                                                        "Browse archive as folder in RustyFiles",
                                                                    )
                                                                    .clicked()
                                                            {
                                                                if let Err(err) = platform
                                                                    .0
                                                                    .open_in_rustyfiles(&full_file)
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                            if let Some(pkind) = rich_preview_kind_for_path(&full_file) {
                                                                let vlbl = match pkind {
                                                                    RichPreviewKind::Image => "Img",
                                                                    RichPreviewKind::CsvTable => "Tbl",
                                                                    RichPreviewKind::JsonTree => "Tree",
                                                                };
                                                                if acts
                                                                    .small_button(vlbl)
                                                                    .on_hover_text("Open rich interactive preview (Image / CSV Table / JSON Tree)")
                                                                    .clicked()
                                                                {
                                                                    let txt = if pkind == RichPreviewKind::Image {
                                                                        String::new()
                                                                    } else {
                                                                        fs::read_to_string(&full_file).unwrap_or_default()
                                                                    };
                                                                    ui.open_or_switch_ide_file(full_file.clone(), txt, None);
                                                                    ui.editor_view_mode = 3;
                                                                    ui.show_ide_editor = true;
                                                                }
                                                            }
                                                            if has_rf
                                                                && acts
                                                                    .small_button("↻")
                                                                    .on_hover_text("Convert via RustyFiles CLI")
                                                                    .clicked()
                                                            {
                                                                ui.convert_target_file =
                                                                    Some(full_file.clone());
                                                            }
                                                            if has_dl
                                                                && acts
                                                                    .small_button("▸")
                                                                    .on_hover_text("Quick preview in DirectLook")
                                                                    .clicked()
                                                            {
                                                                if let Err(err) = platform
                                                                    .0
                                                                    .preview_in_directlook(&[
                                                                        full_file.clone(),
                                                                    ])
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                            if acts
                                                                .small_button("Edit")
                                                                .on_hover_text("Edit inline (text/code) or external editor")
                                                                .clicked()
                                                            {
                                                                if f.size <= 512 * 1024 {
                                                                    if let Ok(text) =
                                                                        fs::read_to_string(&full_file)
                                                                    {
                                                                        ui.editing_file_path =
                                                                            Some(full_file.clone());
                                                                        ui.editing_file_content = text;
                                                                        ui.editing_file_dirty = false;
                                                                    } else if let Err(err) = platform
                                                                        .0
                                                                        .open_file_in_editor(&full_file)
                                                                    {
                                                                        state.status_toast =
                                                                            Some((err, now, true));
                                                                    }
                                                                } else if let Err(err) = platform
                                                                    .0
                                                                    .open_file_in_editor(&full_file)
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                        },
                                                    );
                                                });

                                                // Compact rename/duplicate micro-row when selected
                                                if is_sel {
                                                    row_ui.add_space(3.0);
                                                    row_ui.horizontal(|sub| {
                                                        if ui.renaming_file.as_deref()
                                                            == Some(f.name.as_str())
                                                        {
                                                            sub.add(
                                                                egui::TextEdit::singleline(
                                                                    &mut ui.rename_input,
                                                                )
                                                                .desired_width(180.0),
                                                            );
                                                            if sub.small_button("Apply").clicked() {
                                                                let nn = ui.rename_input.trim().to_string();
                                                                if !nn.is_empty() && nn != f.name {
                                                                    let dst = active_node.full_path.join(&nn);
                                                                    match fs::rename(&full_file, &dst) {
                                                                        Ok(_) => {
                                                                            state.status_toast = Some((
                                                                                format!("Renamed {} → {nn}", f.name),
                                                                                now,
                                                                                false,
                                                                            ));
                                                                            ui.renaming_file = None;
                                                                            ui.selected_files.retain(|s| s != &f.name);
                                                                            trigger_rescan = true;
                                                                        }
                                                                        Err(e) => {
                                                                            state.status_toast = Some((
                                                                                format!("Rename failed: {e}"),
                                                                                now,
                                                                                true,
                                                                            ));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if sub.small_button("×").clicked() {
                                                                ui.renaming_file = None;
                                                            }
                                                        } else {
                                                            if sub.small_button("Rename").clicked() {
                                                                ui.renaming_file = Some(f.name.clone());
                                                                ui.rename_input = f.name.clone();
                                                            }
                                                            if sub.small_button("Duplicate").clicked() {
                                                                let stem = full_file
                                                                    .file_stem()
                                                                    .map(|s| s.to_string_lossy().to_string())
                                                                    .unwrap_or_else(|| f.name.clone());
                                                                let ext = full_file
                                                                    .extension()
                                                                    .map(|e| format!(".{}", e.to_string_lossy()))
                                                                    .unwrap_or_default();
                                                                let copy_name = format!("{stem}_copy{ext}");
                                                                let dst = active_node.full_path.join(&copy_name);
                                                                match fs::copy(&full_file, &dst) {
                                                                    Ok(_) => {
                                                                        state.status_toast = Some((
                                                                            format!("Duplicated → {copy_name}"),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                        trigger_rescan = true;
                                                                    }
                                                                    Err(e) => {
                                                                        state.status_toast = Some((
                                                                            format!("Duplicate failed: {e}"),
                                                                            now,
                                                                            true,
                                                                        ));
                                                                    }
                                                                }
                                                            }
                                                            if sub.small_button("Open App").clicked() {
                                                                if let Err(err) =
                                                                    platform.0.open_file_default(&full_file)
                                                                {
                                                                    state.status_toast =
                                                                        Some((err, now, true));
                                                                }
                                                            }
                                                            if let Some(ide) = ui.ai_snapshot.ides.first().cloned() {
                                                                if sub
                                                                    .small_button("IDE")
                                                                    .on_hover_text(format!("Open in {}", ide.name))
                                                                    .clicked()
                                                                {
                                                                    match launch_ide_target(&ide, &full_file) {
                                                                        Ok(_) => {
                                                                            state.record_activity(
                                                                                &active_node.full_path,
                                                                                ActivityKind::Agent,
                                                                                format!("{} -> {}", ide.name, f.name),
                                                                            );
                                                                        }
                                                                        Err(err) => {
                                                                            state.status_toast =
                                                                                Some((err, now, true));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if matches!(f.ext.as_str(), ".md" | ".mdx" | ".markdown") {
                                                                if let Some(md_app) = ui.ai_snapshot.markdown_apps.first().cloned() {
                                                                    if sub
                                                                        .small_button("MD")
                                                                        .on_hover_text(format!("Open in {}", md_app.name))
                                                                        .clicked()
                                                                    {
                                                                        if let Err(err) = launch_markdown_app(&md_app, &full_file) {
                                                                            state.status_toast = Some((err, now, true));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                        sc.add_space(3.0);
                                    }
                                }
                            });
                    }
                    DrawerTab::Create => {
                        egui::ScrollArea::vertical()
                            .id_salt("left_create_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);
                                let input_w = (card_inner_w - 118.0).max(120.0);
                                sc.label(
                                    egui::RichText::new("LEFT FACE (-X) · CREATE & PASTE FOLDERS / FILES")
                                        .monospace()
                                        .size(10.5)
                                        .strong()
                                        .color(c32(52, 211, 153, 255)),
                                );
                                sc.add_space(6.0);

                                let parent_dir = active_node.full_path.parent().map(|p| p.to_path_buf());

                                // 0. PASTE COPIED / CUT FOLDER CARD
                                if let Some(clip) = ui.folder_clipboard.clone() {
                                    let is_cut = clip.op == FolderClipboardOp::Cut;
                                    let badge = if is_cut { "CUT / MOVE" } else { "COPY" };
                                    egui::Frame::NONE
                                        .fill(c32(11, 20, 32, 235))
                                        .stroke(egui::Stroke::new(
                                            1.3_f32,
                                            if is_cut {
                                                c32(251, 191, 36, 200)
                                            } else {
                                                c32(52, 211, 153, 200)
                                            },
                                        ))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .inner_margin(egui::Margin::same(10))
                                        .show(sc, |card| {
                                            card.set_width(card_inner_w);
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "Paste {} [{badge}]",
                                                        if clip.is_archive { "Archive" } else { "Folder" }
                                                    ))
                                                    .strong()
                                                    .size(12.5)
                                                    .color(if is_cut {
                                                        c32(251, 191, 36, 255)
                                                    } else {
                                                        c32(52, 211, 153, 255)
                                                    }),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("Clear").clicked() {
                                                            ui.folder_clipboard = None;
                                                        }
                                                    },
                                                );
                                            });
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Source: {} ({})",
                                                    clip.name,
                                                    truncate_str(&clip.path.to_string_lossy(), 36)
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c32(203, 213, 225, 255)),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal(|h| {
                                                if parent_dir.is_some() {
                                                    h.selectable_value(
                                                        &mut ui.paste_folder_in_parent,
                                                        true,
                                                        "Paste as Sibling",
                                                    );
                                                }
                                                if !active_node.is_archive {
                                                    h.selectable_value(
                                                        &mut ui.paste_folder_in_parent,
                                                        false,
                                                        format!("Inside '{}'", truncate_str(&active_node.name, 14)),
                                                    );
                                                }
                                            });
                                            card.add_space(5.0);
                                            let paste_label = if is_cut {
                                                "▸ Paste & Move Here"
                                            } else {
                                                "Paste Folder Here"
                                            };
                                            if card.button(paste_label).clicked() {
                                                let target_parent = if ui.paste_folder_in_parent || active_node.is_archive {
                                                    parent_dir
                                                        .clone()
                                                        .unwrap_or_else(|| active_node.full_path.clone())
                                                } else {
                                                    active_node.full_path.clone()
                                                };
                                                let mut dst = target_parent.join(&clip.name);
                                                if !is_cut && dst.exists() {
                                                    let stem = Path::new(&clip.name)
                                                        .file_stem()
                                                        .map(|s| s.to_string_lossy().to_string())
                                                        .unwrap_or_else(|| clip.name.clone());
                                                    let ext = if clip.is_archive {
                                                        Path::new(&clip.name)
                                                            .extension()
                                                            .map(|e| format!(".{}", e.to_string_lossy()))
                                                            .unwrap_or_default()
                                                    } else {
                                                        String::new()
                                                    };
                                                    let mut n = 1u32;
                                                    loop {
                                                        let cand = target_parent.join(if n == 1 {
                                                            format!("{stem}_copy{ext}")
                                                        } else {
                                                            format!("{stem}_copy{n}{ext}")
                                                        });
                                                        if !cand.exists() {
                                                            dst = cand;
                                                            break;
                                                        }
                                                        n += 1;
                                                    }
                                                }
                                                let res = if is_cut {
                                                    fs::rename(&clip.path, &dst).or_else(|_| {
                                                        copy_dir_recursive(&clip.path, &dst)?;
                                                        if clip.path.is_file() {
                                                            fs::remove_file(&clip.path)
                                                                .map_err(|e| format!("Cleanup failed: {e}"))
                                                        } else {
                                                            fs::remove_dir_all(&clip.path)
                                                                .map_err(|e| format!("Cleanup failed: {e}"))
                                                        }
                                                    })
                                                    .map(|_| format!("Moved '{}' → {}", clip.name, dst.display()))
                                                } else {
                                                    copy_dir_recursive(&clip.path, &dst).map(|cnt| {
                                                        format!(
                                                            "Pasted '{}' ({} files) → {}",
                                                            clip.name,
                                                            cnt,
                                                            dst.display()
                                                        )
                                                    })
                                                };
                                                match res {
                                                    Ok(msg) => {
                                                        if is_cut {
                                                            ui.folder_clipboard = None;
                                                        }
                                                        state.status_toast = Some((msg, now, false));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                        });
                                    sc.add_space(8.0);
                                }

                                // 1. Create New Sibling Folder
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("New Sibling Folder (A–Z Pipe)")
                                                .strong()
                                                .size(12.5)
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        if let Some(ref pdir) = parent_dir {
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Creates alongside '{}' inside {}",
                                                    active_node.name,
                                                    truncate_str(&pdir.to_string_lossy(), 36)
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal(|h| {
                                                let r = h.add(
                                                    egui::TextEdit::singleline(
                                                        &mut ui.new_sibling_folder_name,
                                                    )
                                                    .desired_width(input_w)
                                                    .hint_text("sibling-folder-name"),
                                                );
                                                let enter = r.lost_focus()
                                                    && h.input(|i| i.key_pressed(egui::Key::Enter));
                                                if h.button("+ Create Sibling").clicked() || enter {
                                                    let nm = ui.new_sibling_folder_name.trim().to_string();
                                                    if !nm.is_empty() {
                                                        let dst = pdir.join(&nm);
                                                        match fs::create_dir_all(&dst) {
                                                            Ok(_) => {
                                                                ui.new_sibling_folder_name.clear();
                                                                state.status_toast = Some((
                                                                    format!("Created sibling folder '{nm}'"),
                                                                    now,
                                                                    false,
                                                                ));
                                                                trigger_rescan = true;
                                                            }
                                                            Err(e) => {
                                                                state.status_toast = Some((
                                                                    format!("Create sibling failed: {e}"),
                                                                    now,
                                                                    true,
                                                                ));
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                        } else {
                                            card.label(
                                                egui::RichText::new(
                                                    "Current voxel is at a filesystem drive root (no parent directory).",
                                                )
                                                .size(11.0)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                        }
                                    });

                                sc.add_space(8.0);

                                // 2. Create New Child Folder
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(52, 211, 153, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("New Child Folder (Top Pipe ↑)")
                                                .strong()
                                                .size(12.5)
                                                .color(c32(52, 211, 153, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(format!(
                                                "Grows above '{}' along the green 90° pipe",
                                                active_node.name
                                            ))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal(|h| {
                                            let r = h.add(
                                                egui::TextEdit::singleline(
                                                    &mut ui.new_child_folder_name,
                                                )
                                                .desired_width(input_w)
                                                .hint_text("new-subfolder"),
                                            );
                                            let enter = r.lost_focus()
                                                && h.input(|i| i.key_pressed(egui::Key::Enter));
                                            if h.button("+ Create Child").clicked() || enter {
                                                let nm = ui.new_child_folder_name.trim().to_string();
                                                if !nm.is_empty() {
                                                    let dst = active_node.full_path.join(&nm);
                                                    match fs::create_dir_all(&dst) {
                                                        Ok(_) => {
                                                            ui.new_child_folder_name.clear();
                                                            state.status_toast = Some((
                                                                format!("Created child folder '{nm}'"),
                                                                now,
                                                                false,
                                                            ));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((
                                                                format!("Create folder failed: {e}"),
                                                                now,
                                                                true,
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // 3. Create New File + Templates
                                const FILE_TEMPLATES: [(&str, &str, &str); 9] = [
                                    ("Blank", ".txt", ""),
                                    ("Markdown", ".md", "# Notes\n\n"),
                                    ("JSON", ".json", "{\n  \"name\": \"\"\n}\n"),
                                    ("TOML", ".toml", "[config]\nenabled = true\n"),
                                    ("Rust", ".rs", "fn main() {\n    println!(\"Hello from VEXPL!\");\n}\n"),
                                    ("Python", ".py", "def main():\n    print(\"Hello from VEXPL!\")\n\nif __name__ == \"__main__\":\n    main()\n"),
                                    ("PowerShell", ".ps1", "# PowerShell script\nWrite-Host \"Hello from VEXPL\"\n"),
                                    ("Bash", ".sh", "#!/usr/bin/env bash\nset -euo pipefail\necho \"Hello from VEXPL\"\n"),
                                    ("HTML", ".html", "<!doctype html>\n<html>\n<head><meta charset=\"utf-8\"><title>VEXPL</title></head>\n<body></body>\n</html>\n"),
                                ];

                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(251, 191, 36, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("New File & Starter Templates")
                                                .strong()
                                                .size(12.5)
                                                .color(c32(251, 191, 36, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal(|h| {
                                            h.selectable_value(
                                                &mut ui.new_file_in_parent,
                                                false,
                                                format!("Inside '{}'", truncate_str(&active_node.name, 14)),
                                            );
                                            if let Some(ref pdir) = parent_dir {
                                                let pname = pdir
                                                    .file_name()
                                                    .map(|n| n.to_string_lossy().to_string())
                                                    .unwrap_or_else(|| "Parent".to_string());
                                                h.selectable_value(
                                                    &mut ui.new_file_in_parent,
                                                    true,
                                                    format!("Sibling in '{}'", truncate_str(&pname, 14)),
                                                );
                                            }
                                        });
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|tpl| {
                                            for (idx, (lbl, ext, _)) in FILE_TEMPLATES.iter().enumerate() {
                                                if tpl
                                                    .selectable_label(
                                                        ui.new_file_template_idx == idx,
                                                        format!("{lbl} ({ext})"),
                                                    )
                                                    .clicked()
                                                {
                                                    ui.new_file_template_idx = idx;
                                                }
                                            }
                                        });
                                        card.add_space(6.0);
                                        let (_, default_ext, default_body) =
                                            FILE_TEMPLATES[ui.new_file_template_idx.min(FILE_TEMPLATES.len() - 1)];
                                        card.horizontal(|h| {
                                            let r = h.add(
                                                egui::TextEdit::singleline(&mut ui.new_file_name)
                                                    .desired_width(input_w)
                                                    .hint_text(format!("filename{default_ext}")),
                                            );
                                            let enter = r.lost_focus()
                                                && h.input(|i| i.key_pressed(egui::Key::Enter));
                                            if h.button("+ Create File").clicked() || enter {
                                                let raw = ui.new_file_name.trim().to_string();
                                                if !raw.is_empty() {
                                                    let final_name = if raw.contains('.') {
                                                        raw
                                                    } else {
                                                        format!("{raw}{default_ext}")
                                                    };
                                                    let base_dir = if ui.new_file_in_parent {
                                                        parent_dir
                                                            .clone()
                                                            .unwrap_or_else(|| active_node.full_path.clone())
                                                    } else {
                                                        active_node.full_path.clone()
                                                    };
                                                    let dst = base_dir.join(&final_name);
                                                    match fs::write(&dst, default_body) {
                                                        Ok(_) => {
                                                            ui.new_file_name.clear();
                                                            state.status_toast = Some((
                                                                format!("Created file '{final_name}'"),
                                                                now,
                                                                false,
                                                            ));
                                                            if ui.new_file_open_after {
                                                                ui.editing_file_path = Some(dst);
                                                                ui.editing_file_content =
                                                                    default_body.to_string();
                                                                ui.editing_file_dirty = false;
                                                                ui.drawer_tab = DrawerTab::Files;
                                                            }
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((
                                                                format!("Create file failed: {e}"),
                                                                now,
                                                                true,
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                        card.checkbox(
                                            &mut ui.new_file_open_after,
                                            "Open in inline editor immediately after creating",
                                        );
                                    });

                                sc.add_space(10.0);

                                // 4. Workspace, Vault, MCP & Environment Scaffolder
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 115)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("⚙ WORKSPACE, VAULT & ENVIRONMENT SETUP")
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(192, 132, 252, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Turn the current voxel (or a new child folder) into an MCP workspace, Obsidian/Logseq vault, Markdown hub, Python/AI env, Rust/Node project, or Local AI studio.",
                                            )
                                            .size(10.5)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(6.0);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("Subfolder:")
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                            h.add(
                                                egui::TextEdit::singleline(&mut ui.scaffold_new_subdir)
                                                    .desired_width((card_inner_w - 86.0).max(120.0))
                                                    .hint_text("(optional — blank = current voxel)"),
                                            );
                                        });
                                        card.add_space(6.0);
                                        card.horizontal_wrapped(|w| {
                                            for bp in ALL_BLUEPRINTS {
                                                let sel = ui.selected_blueprint == bp;
                                                let btn = egui::Button::new(
                                                    egui::RichText::new(bp.label())
                                                        .size(10.5)
                                                        .color(if sel {
                                                            c32(248, 250, 252, 255)
                                                        } else {
                                                            c32(148, 163, 184, 255)
                                                        }),
                                                )
                                                .fill(if sel {
                                                    c32(192, 132, 252, 62)
                                                } else {
                                                    c32(15, 23, 42, 190)
                                                })
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    if sel {
                                                        c32(192, 132, 252, 200)
                                                    } else {
                                                        c32(51, 65, 85, 130)
                                                    },
                                                ));
                                                if w.add(btn).clicked() {
                                                    ui.selected_blueprint = bp;
                                                }
                                            }
                                        });
                                        card.add_space(5.0);
                                        card.label(
                                            egui::RichText::new(ui.selected_blueprint.summary())
                                                .monospace()
                                                .size(9.8)
                                                .color(c32(127, 227, 181, 255)),
                                        );
                                        card.add_space(6.0);
                                        let sub = ui.scaffold_new_subdir.trim().to_string();
                                        let target_dir = if sub.is_empty() {
                                            active_node.full_path.clone()
                                        } else {
                                            active_node.full_path.join(&sub)
                                        };
                                        card.horizontal_wrapped(|h| {
                                            let run_btn = egui::Button::new(
                                                egui::RichText::new("▸ Set Up Blueprint")
                                                    .strong()
                                                    .color(c32(248, 250, 252, 255)),
                                            )
                                            .fill(c32(192, 132, 252, 65))
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(192, 132, 252, 210),
                                            ));
                                            if h.add(run_btn).clicked() {
                                                match scaffold_workspace_blueprint(
                                                    &target_dir,
                                                    ui.selected_blueprint,
                                                ) {
                                                    Ok(msg) => {
                                                        state.record_activity(
                                                            &target_dir,
                                                            ActivityKind::Created,
                                                            format!("Setup {}", ui.selected_blueprint.label()),
                                                        );
                                                        state.status_toast = Some((msg, now, false));
                                                        ui.scaffold_new_subdir.clear();
                                                        ui.md_cache_folder.clear();
                                                        ui.git_cache_folder.clear();
                                                        trigger_rescan = true;
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if let Some(setup_cmd) =
                                                ui.selected_blueprint.setup_shell_command()
                                            {
                                                if h.button(format!("▸ Run: {setup_cmd}"))
                                                    .on_hover_text(
                                                        "Open a terminal in the target folder and run environment initialization",
                                                    )
                                                    .clicked()
                                                {
                                                    let _ = fs::create_dir_all(&target_dir);
                                                    match platform
                                                        .0
                                                        .open_terminal_with_command(&target_dir, setup_cmd)
                                                    {
                                                        Ok(_) => {
                                                            state.record_activity(
                                                                &target_dir,
                                                                ActivityKind::Agent,
                                                                format!("Env cmd: {setup_cmd}"),
                                                            );
                                                            state.status_toast = Some((
                                                                format!("Running `{setup_cmd}` in terminal"),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                        Err(err) => {
                                                            state.status_toast =
                                                                Some((err, now, true));
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    });
                            });
                    }
                    DrawerTab::Specs => {
                        // Refresh cached folder rename buffer & OS attributes whenever active folder changes
                        if ui.rename_folder_for_path != active_node.full_path {
                            ui.rename_folder_for_path = active_node.full_path.clone();
                            ui.rename_folder_input = active_node.name.clone();
                        }
                        if ui.folder_props_cache_path != active_node.full_path {
                            ui.folder_props_cache_path = active_node.full_path.clone();
                            ui.folder_props = platform.0.get_folder_properties(&active_node.full_path);
                        }

                        egui::ScrollArea::vertical()
                            .id_salt("left_tree_anchor_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);
                                let rename_w = (card_inner_w - 96.0).max(120.0);

                                // 6-Face Quick Snap Strip (always pinned at top of Folder & Tree tab)
                                sc.label(
                                    egui::RichText::new("SNAP ACTIVE VOXEL TO FACE (REORDERS PANELS BELOW)")
                                        .monospace()
                                        .size(9.5)
                                        .strong()
                                        .color(c32(56, 189, 248, 255)),
                                );
                                sc.horizontal_wrapped(|w| {
                                    for (fk, lbl) in [
                                        (FaceKind::Front, "Front"),
                                        (FaceKind::Back, "Back"),
                                        (FaceKind::Left, "Left (Create)"),
                                        (FaceKind::Right, "Right (Edit)"),
                                        (FaceKind::Top, "Top (Tree)"),
                                        (FaceKind::Bottom, "Bottom (Anchor)"),
                                    ] {
                                        if w.selectable_label(state.active_face == fk, lbl).clicked() {
                                            state.snap_to_face(fk, 0.28);
                                        }
                                    }
                                });
                                sc.add_space(6.0);

                                // Git Repository & Dev Cockpit Card
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 85)))
                                    .inner_margin(egui::Margin::same(9))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        if let Some(ref gi) = ui.git_info.clone() {
                                            card.horizontal_wrapped(|h| {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "■ GIT · {}",
                                                        gi.branch
                                                    ))
                                                    .monospace()
                                                    .strong()
                                                    .size(10.5)
                                                    .color(c32(127, 227, 181, 255)),
                                                );
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "~{} mod · +{} untracked",
                                                        gi.modified_count, gi.untracked_count
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(if gi.modified_count + gi.untracked_count > 0 {
                                                        c32(251, 191, 36, 255)
                                                    } else {
                                                        c32(148, 163, 184, 255)
                                                    }),
                                                );
                                            });
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                if let Some(ide) = ui.ai_snapshot.ides.first().cloned() {
                                                    if h.small_button(format!("▸ {}", ide.name)).clicked() {
                                                        match launch_ide_target(&ide, &active_node.full_path) {
                                                            Ok(_) => {
                                                                state.record_activity(
                                                                    &active_node.full_path,
                                                                    ActivityKind::Agent,
                                                                    format!("Opened in {}", ide.name),
                                                                );
                                                            }
                                                            Err(e) => state.status_toast = Some((e, now, true)),
                                                        }
                                                    }
                                                }
                                                if let Some(agent) = ui.ai_snapshot.harnesses.first().cloned() {
                                                    if h.small_button(format!("{}", agent.name)).clicked() {
                                                        match platform.0.open_terminal_with_command(
                                                            &active_node.full_path,
                                                            agent.command_name,
                                                        ) {
                                                            Ok(_) => {
                                                                state.record_activity(
                                                                    &active_node.full_path,
                                                                    ActivityKind::Agent,
                                                                    format!("Launched {}", agent.name),
                                                                );
                                                            }
                                                            Err(e) => state.status_toast = Some((e, now, true)),
                                                        }
                                                    }
                                                }
                                                if h.small_button("↻").on_hover_text("Refresh git status").clicked() {
                                                    ui.git_cache_folder.clear();
                                                }
                                            });
                                        } else {
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("■ GIT · Not a repository")
                                                        .monospace()
                                                        .size(10.0)
                                                        .color(c32(148, 163, 184, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("+ git init").clicked() {
                                                            match scaffold_workspace_blueprint(
                                                                &active_node.full_path,
                                                                WorkspaceBlueprint::GitInit,
                                                            ) {
                                                                Ok(msg) => {
                                                                    state.record_activity(
                                                                        &active_node.full_path,
                                                                        ActivityKind::Created,
                                                                        "git init".to_string(),
                                                                    );
                                                                    state.status_toast = Some((msg, now, false));
                                                                    ui.git_cache_folder.clear();
                                                                    trigger_rescan = true;
                                                                }
                                                                Err(e) => state.status_toast = Some((e, now, true)),
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });
                                sc.add_space(8.0);

                                // Dynamically reorder Back, Top, and Bottom panels based on the active face being viewed!
                                let face_order: [FaceKind; 3] = match state.active_face {
                                    FaceKind::Top => [FaceKind::Top, FaceKind::Back, FaceKind::Bottom],
                                    FaceKind::Bottom => [FaceKind::Bottom, FaceKind::Back, FaceKind::Top],
                                    _ => [FaceKind::Back, FaceKind::Top, FaceKind::Bottom],
                                };

                                for section in face_order {
                                    let is_viewing = state.active_face == section;
                                    match section {
                                        FaceKind::Back => {
                                            // BACK FACE (-Z): FOLDER / COMPRESSED FOLDER OPERATIONS, PROPERTIES & SPECS
                                            let is_root_node = active_node.parent.is_none();
                                            let kind_word = if active_node.is_archive {
                                                "Compressed Folder"
                                            } else {
                                                "Folder"
                                            };
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, if is_viewing { 232 } else { 200 }))
                                                .stroke(egui::Stroke::new(
                                                    if is_viewing { 1.6_f32 } else { 1.0_f32 },
                                                    c32(251, 191, 36, if is_viewing { 225 } else { 125 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    let hdr = if is_viewing {
                                                        format!(
                                                            "● VIEWING · BACK FACE (-Z) · {} OPS",
                                                            kind_word.to_ascii_uppercase()
                                                        )
                                                    } else {
                                                        format!(
                                                            "BACK FACE (-Z) · {} OPERATIONS",
                                                            kind_word.to_ascii_uppercase()
                                                        )
                                                    };
                                                    card.label(
                                                        egui::RichText::new(hdr)
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(251, 191, 36, 255)),
                                                    );
                                                    card.add_space(5.0);

                                                    // Rename Folder / Archive
                                                    card.horizontal(|h| {
                                                        h.add_enabled(
                                                            !is_root_node,
                                                            egui::TextEdit::singleline(&mut ui.rename_folder_input)
                                                                .desired_width(rename_w)
                                                                .hint_text("Folder name…"),
                                                        );
                                                        if h.add_enabled(
                                                            !is_root_node,
                                                            egui::Button::new("Rename"),
                                                        )
                                                        .on_hover_text(if is_root_node {
                                                            "Cannot rename the workspace root while open"
                                                        } else {
                                                            "Rename this folder or archive on disk"
                                                        })
                                                        .clicked()
                                                        {
                                                            let nn = ui.rename_folder_input.trim().to_string();
                                                            if !nn.is_empty() && nn != active_node.name {
                                                                if let Some(pdir) = active_node.full_path.parent() {
                                                                    let dst = pdir.join(&nn);
                                                                    match fs::rename(&active_node.full_path, &dst) {
                                                                        Ok(_) => {
                                                                            state.status_toast = Some((
                                                                                format!("Renamed '{}' → '{nn}'", active_node.name),
                                                                                now,
                                                                                false,
                                                                            ));
                                                                            if let Some(pid) = active_node.parent {
                                                                                pending_jump_instant = Some(pid);
                                                                            }
                                                                            trigger_rescan = true;
                                                                        }
                                                                        Err(e) => {
                                                                            state.status_toast = Some((
                                                                                format!("Rename failed: {e}"),
                                                                                now,
                                                                                true,
                                                                            ));
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });

                                                    card.add_space(6.0);
                                                    card.horizontal_wrapped(|btns| {
                                                        if btns
                                                            .add_enabled(!is_root_node, egui::Button::new("Copy"))
                                                            .on_hover_text("Copy folder — switch to Left Face / Create tab to Paste")
                                                            .clicked()
                                                        {
                                                            ui.folder_clipboard = Some(FolderClipboard {
                                                                path: active_node.full_path.clone(),
                                                                name: active_node.name.clone(),
                                                                op: FolderClipboardOp::Copy,
                                                                is_archive: active_node.is_archive,
                                                            });
                                                            state.status_toast = Some((
                                                                format!(
                                                                    "Copied '{}' — open Left Face / Create to Paste",
                                                                    active_node.name
                                                                ),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                        if btns
                                                            .add_enabled(!is_root_node, egui::Button::new("▸ Cut"))
                                                            .on_hover_text("Cut folder — switch to Left Face / Create tab to Move")
                                                            .clicked()
                                                        {
                                                            ui.folder_clipboard = Some(FolderClipboard {
                                                                path: active_node.full_path.clone(),
                                                                name: active_node.name.clone(),
                                                                op: FolderClipboardOp::Cut,
                                                                is_archive: active_node.is_archive,
                                                            });
                                                            state.status_toast = Some((
                                                                format!(
                                                                    "Cut '{}' — open Left Face / Create to Paste/Move",
                                                                    active_node.name
                                                                ),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                        if active_node.is_archive {
                                                            if ui.rustyfiles_exe.is_some()
                                                                && btns.button("Open in RustyFiles").clicked()
                                                            {
                                                                let _ = platform.0.open_in_rustyfiles(&active_node.full_path);
                                                            }
                                                            if let Some(pdir) = active_node.full_path.parent() {
                                                                let stem = active_node
                                                                    .full_path
                                                                    .file_stem()
                                                                    .map(|s| s.to_string_lossy().to_string())
                                                                    .unwrap_or_else(|| "extracted".to_string());
                                                                if btns.button("Extract Here").clicked() {
                                                                    platform.0.extract_archive(
                                                                        &active_node.full_path,
                                                                        &pdir.join(&stem),
                                                                        ui.async_msg_tx.clone(),
                                                                    );
                                                                    state.status_toast = Some((
                                                                        format!("Extracting '{}' → {stem}/…", active_node.name),
                                                                        now,
                                                                        false,
                                                                    ));
                                                                }
                                                            }
                                                        } else if !is_root_node {
                                                            if btns
                                                                .button("[ZIP] Compress .zip")
                                                                .on_hover_text("Create a compressed .zip folder right beside this folder")
                                                                .clicked()
                                                            {
                                                                if let Some(pdir) = active_node.full_path.parent() {
                                                                    let zip_dst = pdir.join(format!("{}.zip", active_node.name));
                                                                    platform.0.compress_folder_to_zip(
                                                                        &active_node.full_path,
                                                                        &zip_dst,
                                                                        ui.async_msg_tx.clone(),
                                                                    );
                                                                    state.status_toast = Some((
                                                                        format!("Compressing '{}' → {}.zip…", active_node.name, active_node.name),
                                                                        now,
                                                                        false,
                                                                    ));
                                                                }
                                                            }
                                                        }
                                                        let del_btn = egui::Button::new(
                                                            egui::RichText::new("× Delete…")
                                                                .color(c32(254, 202, 202, 255)),
                                                        )
                                                        .fill(c32(127, 29, 29, 145))
                                                        .stroke(egui::Stroke::new(1.0_f32, c32(248, 113, 113, 180)));
                                                        if btns
                                                            .add_enabled(!is_root_node, del_btn)
                                                            .on_hover_text("Delete folder/archive (requires confirmation)")
                                                            .clicked()
                                                        {
                                                            ui.confirm_delete_folder =
                                                                Some(active_node.full_path.clone());
                                                        }
                                                    });

                                                    // [!] Red Permanent Delete Warning Confirmation
                                                    if ui.confirm_delete_folder.as_ref()
                                                        == Some(&active_node.full_path)
                                                    {
                                                        card.add_space(6.0);
                                                        egui::Frame::NONE
                                                            .fill(c32(69, 10, 10, 235))
                                                            .stroke(egui::Stroke::new(1.4_f32, c32(248, 113, 113, 230)))
                                                            .corner_radius(egui::CornerRadius::ZERO)
                                                            .inner_margin(egui::Margin::same(8))
                                                            .show(card, |warn| {
                                                                warn.set_width((card_inner_w - 18.0).max(160.0));
                                                                warn.label(
                                                                    egui::RichText::new(format!(
                                                                        "[!] PERMANENT DELETE WARNING: '{}'",
                                                                        active_node.name
                                                                    ))
                                                                    .strong()
                                                                    .size(11.5)
                                                                    .color(c32(254, 202, 202, 255)),
                                                                );
                                                                warn.label(
                                                                    egui::RichText::new(format!(
                                                                        "{} files · {} subfolders · {}\nThis permanently removes it from disk (not Recycle Bin).",
                                                                        format_number(active_node.total_file_count),
                                                                        active_node.total_dir_count,
                                                                        format_bytes(active_node.total_bytes)
                                                                    ))
                                                                    .monospace()
                                                                    .size(10.0)
                                                                    .color(c32(252, 165, 165, 255)),
                                                                );
                                                                warn.add_space(4.0);
                                                                warn.horizontal(|h| {
                                                                    let confirm_btn = egui::Button::new(
                                                                        egui::RichText::new("× Confirm Permanent Delete")
                                                                            .strong()
                                                                            .color(c32(255, 255, 255, 255)),
                                                                    )
                                                                    .fill(c32(185, 28, 28, 240));
                                                                    if h.add(confirm_btn).clicked() {
                                                                        let res = if active_node.is_archive {
                                                                            fs::remove_file(&active_node.full_path)
                                                                        } else {
                                                                            fs::remove_dir_all(&active_node.full_path)
                                                                        };
                                                                        match res {
                                                                            Ok(_) => {
                                                                                state.status_toast = Some((
                                                                                    format!("Deleted '{}'", active_node.name),
                                                                                    now,
                                                                                    false,
                                                                                ));
                                                                                if let Some(pid) = active_node.parent {
                                                                                    pending_jump_instant = Some(pid);
                                                                                }
                                                                                trigger_rescan = true;
                                                                            }
                                                                            Err(e) => {
                                                                                state.status_toast = Some((
                                                                                    format!("Delete failed: {e}"),
                                                                                    now,
                                                                                    true,
                                                                                ));
                                                                            }
                                                                        }
                                                                        ui.confirm_delete_folder = None;
                                                                    }
                                                                    if h.button("Cancel").clicked() {
                                                                        ui.confirm_delete_folder = None;
                                                                    }
                                                                });
                                                            });
                                                    }

                                                    card.add_space(6.0);
                                                    card.separator();
                                                    card.add_space(4.0);
                                                    card.label(
                                                        egui::RichText::new("⚙ PROPERTIES & ATTRIBUTES")
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(56, 189, 248, 255)),
                                                    );
                                                    card.horizontal_wrapped(|props| {
                                                        props.checkbox(&mut ui.folder_props.read_only, "Read-Only");
                                                        if platform.0.os_name() == "Windows" {
                                                            props.checkbox(&mut ui.folder_props.hidden, "Hidden");
                                                            props.checkbox(&mut ui.folder_props.system, "System");
                                                            props.checkbox(&mut ui.folder_props.archive_attr, "Archive");
                                                        }
                                                    });
                                                    if card.small_button("Apply Properties").clicked() {
                                                        match platform.0.set_folder_properties(
                                                            &active_node.full_path,
                                                            ui.folder_props,
                                                        ) {
                                                            Ok(msg) => {
                                                                ui.folder_props = platform
                                                                    .0
                                                                    .get_folder_properties(&active_node.full_path);
                                                                state.status_toast = Some((msg, now, false));
                                                            }
                                                            Err(err) => {
                                                                state.status_toast = Some((err, now, true));
                                                            }
                                                        }
                                                    }
                                                });

                                            sc.add_space(6.0);

                                            // BACK FACE: Size & Specs Card (paired directly beneath Back Ops)
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, 188))
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    c32(251, 191, 36, if is_viewing { 145 } else { 70 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    card.label(
                                                        egui::RichText::new("BACK FACE (-Z) · SIZE & SPECS")
                                                            .monospace()
                                                            .size(10.0)
                                                            .strong()
                                                            .color(c32(251, 191, 36, 255)),
                                                    );
                                                    card.add_space(4.0);
                                                    let largest = active_node
                                                        .largest_subtree_file
                                                        .as_ref()
                                                        .or(active_node.largest_direct_file.as_ref())
                                                        .map(|l| {
                                                            format!(
                                                                "{} ({})",
                                                                truncate_str(&l.name, 16),
                                                                format_bytes(l.size)
                                                            )
                                                        })
                                                        .unwrap_or_else(|| "—".to_string());
                                                    let kvs = [
                                                        ("Total Size", format_bytes(active_node.total_bytes)),
                                                        ("Direct Size", format_bytes(active_node.direct_bytes)),
                                                        ("Total Files", format_number(active_node.total_file_count)),
                                                        ("Direct Files", format_number(active_node.direct_file_count)),
                                                        (
                                                            "Subfolders",
                                                            format!(
                                                                "{} direct / {} total",
                                                                active_node.children.len(),
                                                                active_node.total_dir_count
                                                            ),
                                                        ),
                                                        (
                                                            "Last Modified",
                                                            format_datetime(
                                                                active_node.latest_mtime_ms.max(active_node.mtime_ms),
                                                            ),
                                                        ),
                                                        ("Created", format_datetime(active_node.birthtime_ms)),
                                                        ("Largest File", largest),
                                                    ];
                                                    egui::Grid::new("specs_kv_grid")
                                                        .num_columns(2)
                                                        .spacing([12.0, 4.0])
                                                        .show(card, |g| {
                                                            for (k, v) in kvs {
                                                                g.label(
                                                                    egui::RichText::new(k)
                                                                        .size(11.5)
                                                                        .color(c32(148, 163, 184, 255)),
                                                                );
                                                                g.label(
                                                                    egui::RichText::new(v)
                                                                        .monospace()
                                                                        .size(11.5)
                                                                        .strong()
                                                                        .color(c32(241, 245, 249, 255)),
                                                                );
                                                                g.end_row();
                                                            }
                                                        });
                                                });
                                        }
                                        FaceKind::Top => {
                                            // TOP FACE (+Y): Deep Interactive Subtree Hierarchy
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, if is_viewing { 232 } else { 195 }))
                                                .stroke(egui::Stroke::new(
                                                    if is_viewing { 1.6_f32 } else { 1.0_f32 },
                                                    c32(52, 211, 153, if is_viewing { 225 } else { 110 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    let prefix = if is_viewing { "● VIEWING · " } else { "" };
                                                    card.label(
                                                        egui::RichText::new(format!(
                                                            "{prefix}TOP (+Y) · SUBTREE TREE ({} direct · {} total · depth +{})",
                                                            active_node.children.len(),
                                                            format_number(active_node.total_dir_count),
                                                            active_node.max_sub_depth
                                                        ))
                                                        .monospace()
                                                        .size(10.0)
                                                        .strong()
                                                        .color(c32(52, 211, 153, 255)),
                                                    );
                                                    card.add_space(4.0);
                                                    if active_node.children.is_empty() {
                                                        card.label(
                                                            egui::RichText::new("Leaf folder — no subfolders inside.")
                                                                .size(11.0)
                                                                .color(c32(100, 116, 139, 255)),
                                                        );
                                                    } else {
                                                        for (ci, &cid) in active_node.children.iter().take(40).enumerate() {
                                                            let ch = tree.node(cid);
                                                            let branch = if ci + 1 == active_node.children.len() {
                                                                "└─"
                                                            } else {
                                                                "├─"
                                                            };
                                                            let icon = if ch.is_archive { "[ZIP]" } else { "" };
                                                            card.horizontal(|r| {
                                                                if r.button(format!("{branch} {icon} {}", ch.name))
                                                                    .clicked()
                                                                {
                                                                    pending_nav = Some(cid);
                                                                }
                                                                r.with_layout(
                                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                                    |m| {
                                                                        m.label(
                                                                            egui::RichText::new(format!(
                                                                                "{}d · {}f · {}",
                                                                                ch.children.len(),
                                                                                format_number(ch.total_file_count),
                                                                                format_bytes(ch.total_bytes)
                                                                            ))
                                                                            .monospace()
                                                                            .size(10.0)
                                                                            .color(c32(148, 163, 184, 255)),
                                                                        );
                                                                    },
                                                                );
                                                            });
                                                            for &gcid in ch.children.iter().take(2) {
                                                                let gc = tree.node(gcid);
                                                                card.horizontal(|gr| {
                                                                    gr.add_space(18.0);
                                                                    if gr
                                                                        .small_button(format!("└─ {}", gc.name))
                                                                        .clicked()
                                                                    {
                                                                        pending_jump_instant = Some(gcid);
                                                                    }
                                                                    gr.label(
                                                                        egui::RichText::new(format_bytes(gc.total_bytes))
                                                                            .monospace()
                                                                            .size(9.5)
                                                                            .color(c32(100, 116, 139, 255)),
                                                                    );
                                                                });
                                                            }
                                                        }
                                                    }
                                                });
                                        }
                                        FaceKind::Bottom => {
                                            // BOTTOM FACE (-Y): Parent Lineage, Storage Weight & Anchor Utilities
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, if is_viewing { 232 } else { 195 }))
                                                .stroke(egui::Stroke::new(
                                                    if is_viewing { 1.6_f32 } else { 1.0_f32 },
                                                    c32(192, 132, 252, if is_viewing { 225 } else { 115 }),
                                                ))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(10))
                                                .show(sc, |card| {
                                                    card.set_width(card_inner_w);
                                                    let ancs = tree.ancestors(active_id);
                                                    let prefix = if is_viewing { "● VIEWING · " } else { "" };
                                                    card.label(
                                                        egui::RichText::new(format!(
                                                            "{prefix}BOTTOM (-Y) · ANCHOR, PARENT & STORAGE ({} levels above root)",
                                                            ancs.len()
                                                        ))
                                                        .monospace()
                                                        .size(10.0)
                                                        .strong()
                                                        .color(c32(192, 132, 252, 255)),
                                                    );
                                                    card.add_space(4.0);
                                                    card.horizontal_wrapped(|w| {
                                                        if ancs.is_empty() {
                                                            w.label(
                                                                egui::RichText::new("At workspace root")
                                                                    .size(11.0)
                                                                    .color(c32(192, 132, 252, 255)),
                                                            );
                                                        } else {
                                                            for &aid in &ancs {
                                                                if w.button(format!("↓ {}", tree.node(aid).name))
                                                                    .clicked()
                                                                {
                                                                    pending_nav = Some(aid);
                                                                }
                                                            }
                                                        }
                                                    });
                                                    card.add_space(6.0);
                                                    card.horizontal_wrapped(|tools| {
                                                        if tools
                                                            .add_enabled(
                                                                active_node.parent.is_some(),
                                                                egui::Button::new("Promote to Root"),
                                                            )
                                                            .clicked()
                                                        {
                                                            pending_actions.push(Action::PromoteCurrentToRoot);
                                                        }
                                                        if tools.button("Open Terminal").clicked() {
                                                            pending_actions.push(Action::OpenPowerShell);
                                                        }
                                                        if tools.button("↻ Rescan").clicked() {
                                                            pending_actions.push(Action::RescanDisk);
                                                        }
                                                    });
                                                });
                                        }
                                        _ => {}
                                    }
                                    sc.add_space(8.0);
                                }
                            });
                    }
                    DrawerTab::RustyFiles => {
                        egui::ScrollArea::vertical()
                            .id_salt("left_rustyfiles_hub_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);
                                sc.label(
                                    egui::RichText::new("RUSTYFILES COMPANION HUB (OPTIONAL INTEGRATION)")
                                        .monospace()
                                        .size(10.0)
                                        .strong()
                                        .color(c32(52, 211, 153, 255)),
                                );
                                sc.add_space(6.0);

                                // 0. Live Dual Panes & Open Tabs (Read-Only State Reader)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 130)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ RUSTYFILES LIVE PANES & TABS")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(56, 189, 248, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻")
                                                        .on_hover_text("Refresh RustyFiles live panes & tabs")
                                                        .clicked()
                                                    {
                                                        ui.rf_live_state =
                                                            platform.0.rustyfiles_live_state();
                                                        ui.rf_live_state_poll = now;
                                                    }
                                                    let (badge, col) = if ui.rf_live_state.state_api_live {
                                                        ("● STATE API LIVE", c32(52, 211, 153, 255))
                                                    } else {
                                                        ("○ SESSION FILE", c32(148, 163, 184, 255))
                                                    };
                                                    r.label(
                                                        egui::RichText::new(badge)
                                                            .monospace()
                                                            .size(9.0)
                                                            .color(col),
                                                    );
                                                },
                                            );
                                        });
                                        card.add_space(4.0);

                                        let mut jump_rf_path: Option<PathBuf> = None;
                                        let left_p = ui.rf_live_state.left_pane.clone();
                                        let right_p = ui.rf_live_state.right_pane.clone();
                                        let active_pane = ui.rf_live_state.active_pane;

                                        if left_p.is_none() && right_p.is_none() {
                                            card.label(
                                                egui::RichText::new(
                                                    "Open a folder in RustyFiles to see its live panes & tabs here (read-only).",
                                                )
                                                .size(10.0)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                        } else {
                                            for (tag, pane_idx, path_opt) in [
                                                ("[L]", 0u8, left_p),
                                                ("[R]", 1u8, right_p),
                                            ] {
                                                if let Some(p) = path_opt {
                                                    let is_act = active_pane == pane_idx;
                                                    let disp = truncate_str(
                                                        &p.to_string_lossy(),
                                                        34,
                                                    );
                                                    card.horizontal(|r| {
                                                        r.label(
                                                            egui::RichText::new(tag)
                                                                .monospace()
                                                                .strong()
                                                                .size(10.0)
                                                                .color(if is_act {
                                                                    c32(52, 211, 153, 255)
                                                                } else {
                                                                    c32(56, 189, 248, 255)
                                                                }),
                                                        );
                                                        if r.button(
                                                            egui::RichText::new(disp)
                                                                .monospace()
                                                                .size(10.0),
                                                        )
                                                        .on_hover_text(format!(
                                                            "Jump VEXPL to {}",
                                                            p.display()
                                                        ))
                                                        .clicked()
                                                        {
                                                            jump_rf_path = Some(p.clone());
                                                        }
                                                        if is_act {
                                                            r.label(
                                                                egui::RichText::new("●")
                                                                    .size(9.0)
                                                                    .color(c32(52, 211, 153, 255)),
                                                            );
                                                        }
                                                    });
                                                }
                                            }
                                        }

                                        card.add_space(3.0);
                                        card.horizontal_wrapped(|h| {
                                            h.label(
                                                egui::RichText::new("Follow:")
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                            for (mode, lbl) in [
                                                (0u8, "Active Pane"),
                                                (1u8, "Left Only"),
                                                (2u8, "Right Only"),
                                            ] {
                                                if h.selectable_label(
                                                    ui.rf_pane_follow_mode == mode,
                                                    egui::RichText::new(lbl).size(10.0),
                                                )
                                                .clicked()
                                                {
                                                    ui.rf_pane_follow_mode = mode;
                                                    ui.last_rf_seen_path = None;
                                                    ui.last_rf_poll_time = -10.0;
                                                }
                                            }
                                        });

                                        if !ui.rf_live_state.tabs.is_empty() {
                                            card.add_space(3.0);
                                            card.horizontal_wrapped(|h| {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "Tabs ({}):",
                                                        ui.rf_live_state.tabs.len()
                                                    ))
                                                    .monospace()
                                                    .size(9.5)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                                for tab_p in ui.rf_live_state.tabs.iter().take(6) {
                                                    let tname = tab_p
                                                        .file_name()
                                                        .map(|n| n.to_string_lossy().to_string())
                                                        .unwrap_or_else(|| {
                                                            tab_p.to_string_lossy().to_string()
                                                        });
                                                    if h.small_button(truncate_str(&tname, 16))
                                                        .on_hover_text(format!(
                                                            "Jump VEXPL to tab: {}",
                                                            tab_p.display()
                                                        ))
                                                        .clicked()
                                                    {
                                                        jump_rf_path = Some(tab_p.clone());
                                                    }
                                                }
                                                if h.small_button("⇄ Import Tabs to VEXPL")
                                                    .on_hover_text("Open all RustyFiles tabs as VEXPL Multi-Workspace Tabs (up to 8)")
                                                    .clicked()
                                                {
                                                    let rf_tabs_clone = ui.rf_live_state.tabs.clone();
                                                    let mut added = 0usize;
                                                    for tab_p in &rf_tabs_clone {
                                                        if ui.workspace_tabs.len() >= 8 {
                                                            break;
                                                        }
                                                        if tab_p.is_dir()
                                                            && !ui.workspace_tabs.iter().any(|w| {
                                                                normalize_path_cmp(&w.root_path)
                                                                    == normalize_path_cmp(tab_p)
                                                            })
                                                        {
                                                            ui.workspace_tabs.push(
                                                                WorkspaceTab::from_root(tab_p.clone()),
                                                            );
                                                            added += 1;
                                                        }
                                                    }
                                                    ui.persist_full_state(&platform.0.config_dir(), &state);
                                                    state.status_toast = Some((
                                                        if added > 0 {
                                                            format!("Imported {added} RustyFiles tab(s) into VEXPL workspace tabs")
                                                        } else {
                                                            "All RustyFiles tabs are already open in VEXPL (or 8-tab limit reached)".into()
                                                        },
                                                        now,
                                                        false,
                                                    ));
                                                }
                                            });
                                        }

                                        if !ui.rf_live_state.state_api_live {
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                if h.small_button("▸ Enable State API in RustyFiles")
                                                    .on_hover_text("Sets state_api = true in %APPDATA%\\RustyFiles\\settings.toml (with .bak backup) for instant live dual-pane & tab sync")
                                                    .clicked()
                                                {
                                                    match platform.0.enable_rustyfiles_state_api() {
                                                        Ok(msg) => {
                                                            ui.rf_live_state =
                                                                platform.0.rustyfiles_live_state();
                                                            state.status_toast =
                                                                Some((msg, now, false));
                                                        }
                                                        Err(err) => {
                                                            state.status_toast =
                                                                Some((err, now, true));
                                                        }
                                                    }
                                                }
                                                h.label(
                                                    egui::RichText::new("Enables live dual-pane & tab sync")
                                                        .size(9.2)
                                                        .color(c32(148, 163, 184, 210)),
                                                );
                                            });
                                        }

                                        if let Some(jp) = jump_rf_path {
                                            let jp_norm = normalize_path_cmp(&jp);
                                            if let Some(nid) = tree
                                                .nodes
                                                .iter()
                                                .find(|n| normalize_path_cmp(&n.full_path) == jp_norm)
                                                .map(|n| n.id)
                                            {
                                                state.navigate_along_tree(nid);
                                            } else {
                                                pending_set_root = Some(jp);
                                            }
                                        }
                                    });
                                sc.add_space(8.0);

                                // 1. Two-Way Live Directory Sync (VEXPL <-> RustyFiles) & Theme Sync
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(52, 211, 153, 130)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        let two_way_active =
                                            ui.follow_rustyfiles && ui.sync_vexpl_to_rf;
                                        card.horizontal_wrapped(|h| {
                                            let tw_btn = egui::Button::new(
                                                egui::RichText::new(if two_way_active {
                                                    "⇄ Two-Way Sync: ON"
                                                } else {
                                                    "⇄ Enable Two-Way Sync"
                                                })
                                                .strong()
                                                .size(11.5)
                                                .color(if two_way_active {
                                                    c32(236, 253, 245, 255)
                                                } else {
                                                    c32(226, 232, 240, 255)
                                                }),
                                            )
                                            .fill(if two_way_active {
                                                c32(16, 185, 129, 130)
                                            } else {
                                                c32(30, 41, 59, 210)
                                            })
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(52, 211, 153, 180),
                                            ));
                                            if h.add(tw_btn)
                                                .on_hover_text("Keep VEXPL and RustyFiles synchronized in both directions (note: VEXPL → RustyFiles opens a new tab in RustyFiles until RustyFiles adds same-tab navigation)")
                                                .clicked()
                                            {
                                                let next = !two_way_active;
                                                ui.follow_rustyfiles = next;
                                                ui.sync_vexpl_to_rf = next;
                                                if next {
                                                    ui.last_rf_seen_path = None;
                                                    ui.last_rf_poll_time = -10.0;
                                                    ui.last_vexpl_synced_path =
                                                        Some(active_node.full_path.clone());
                                                    ui.pending_vexpl_push = None;
                                                }
                                                let msg = if next {
                                                    "Two-Way Sync enabled (VEXPL ↔ RustyFiles)"
                                                } else {
                                                    "Two-Way Sync paused"
                                                };
                                                state.status_toast =
                                                    Some((msg.to_string(), now, false));
                                            }
                                            if h.small_button("Sync Now")
                                                .on_hover_text("Immediately pull RustyFiles's active tab into VEXPL")
                                                .clicked()
                                            {
                                                ui.follow_rustyfiles = true;
                                                ui.last_rf_seen_path = None;
                                                ui.last_rf_poll_time = -10.0;
                                            }
                                        });
                                        card.add_space(4.0);
                                        if card
                                            .checkbox(
                                                &mut ui.follow_rustyfiles,
                                                "← Follow RustyFiles (RustyFiles → VEXPL)",
                                            )
                                            .changed()
                                        {
                                            if ui.follow_rustyfiles {
                                                ui.last_rf_seen_path = None;
                                                ui.last_rf_poll_time = -10.0;
                                            }
                                            let msg = if ui.follow_rustyfiles {
                                                "Follow RustyFiles enabled"
                                            } else {
                                                "Follow RustyFiles paused"
                                            };
                                            state.status_toast =
                                                Some((msg.to_string(), now, false));
                                        }
                                        if card
                                            .checkbox(
                                                &mut ui.sync_vexpl_to_rf,
                                                "→ Sync VEXPL to RustyFiles (opens a new tab)",
                                            )
                                            .on_hover_text("Sends focused VEXPL folder to RustyFiles after a brief settle pause. RustyFiles currently opens external folder jumps in a new tab (upstream feature request #2622).")
                                            .changed()
                                        {
                                            ui.last_vexpl_synced_path =
                                                Some(active_node.full_path.clone());
                                            ui.pending_vexpl_push = None;
                                            let msg = if ui.sync_vexpl_to_rf {
                                                "Sync VEXPL → RustyFiles enabled (opens new tab per jump)"
                                            } else {
                                                "Sync VEXPL → RustyFiles paused"
                                            };
                                            state.status_toast =
                                                Some((msg.to_string(), now, false));
                                        }
                                        card.label(
                                            egui::RichText::new(
                                                "   Note: RustyFiles opens each pushed folder in a new tab (waiting on RustyFiles same-tab API).",
                                            )
                                            .size(9.5)
                                            .color(c32(148, 163, 184, 220)),
                                        );
                                        card.checkbox(
                                            &mut ui.follow_rf_auto_root,
                                            "Temp-switch view when RustyFiles leaves root (never overwrites saved root)",
                                        );
                                        if card
                                            .checkbox(
                                                &mut ui.prefer_rustyfiles_fm,
                                                "Use RustyFiles as Default File Manager (replaces Explorer across VEXPL)",
                                            )
                                            .changed()
                                        {
                                            ui.persist_full_state(&platform.0.config_dir(), &state);
                                            state.status_toast = Some((
                                                if ui.prefer_rustyfiles_fm {
                                                    "VEXPL now routes 'Open in File Manager' directly to RustyFiles".into()
                                                } else {
                                                    "Restored OS File Explorer for 'Open in File Manager'".into()
                                                },
                                                now,
                                                false,
                                            ));
                                        }
                                        card.separator();
                                        // Two-Way RustyFiles Color Tags (tags.json <-> 3D Voxel Badges)
                                        if !ui.rf_tags.defs.is_empty() {
                                            card.label(
                                                egui::RichText::new("● TWO-WAY RUSTYFILES COLOR TAGS (FOCUSED VOXEL)")
                                                    .monospace()
                                                    .size(9.5)
                                                    .strong()
                                                    .color(c32(251, 191, 36, 255)),
                                            );
                                            card.add_space(3.0);
                                            let defs_clone = ui.rf_tags.defs.clone();
                                            card.horizontal_wrapped(|row| {
                                                for def in &defs_clone {
                                                    let has = ui.rf_tags.has_tag(&active_node.full_path, def.id);
                                                    let col = rgb32(def.rgb);
                                                    let btn = egui::Button::new(
                                                        egui::RichText::new(format!(
                                                            "{} {}",
                                                            if has { "●" } else { "○" },
                                                            def.name
                                                        ))
                                                        .size(10.0)
                                                        .color(if has { c32(255, 255, 255, 255) } else { col }),
                                                    )
                                                    .fill(if has {
                                                        c32(def.rgb[0], def.rgb[1], def.rgb[2], 120)
                                                    } else {
                                                        c32(18, 26, 42, 220)
                                                    })
                                                    .stroke(egui::Stroke::new(1.0_f32, col));
                                                    if row.add(btn).clicked() {
                                                        match platform.0.set_rustyfiles_tag(
                                                            &active_node.full_path,
                                                            def.id,
                                                            !has,
                                                        ) {
                                                            Ok(msg) => {
                                                                ui.rf_tags = platform.0.rustyfiles_tags();
                                                                ui.rf_tags_poll = -10.0;
                                                                state.status_toast =
                                                                    Some((msg, now, false));
                                                            }
                                                            Err(err) => {
                                                                state.status_toast =
                                                                    Some((err, now, true));
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                            card.separator();
                                        }
                                        card.horizontal(|h| {
                                            if h.checkbox(
                                                &mut ui.match_rf_accent,
                                                "▸ Match RustyFiles Accent Color",
                                            )
                                            .changed()
                                            {
                                                ui.rf_accent_rgb =
                                                    platform.0.rustyfiles_accent_color();
                                                apply_studio_theme(
                                                    ctx,
                                                    if ui.match_rf_accent {
                                                        ui.rf_accent_rgb
                                                    } else {
                                                        None
                                                    },
                                                );
                                                let msg = if ui.match_rf_accent {
                                                    "▸ Matched VEXPL accent color to RustyFiles"
                                                } else {
                                                    "Restored default VEXPL cyan accent"
                                                };
                                                state.status_toast =
                                                    Some((msg.to_string(), now, false));
                                            }
                                            if let Some(rgb) = ui.rf_accent_rgb {
                                                h.label(
                                                    egui::RichText::new(format!(
                                                        "● #{:02X}{:02X}{:02X}",
                                                        rgb[0], rgb[1], rgb[2]
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(rgb32(rgb)),
                                                );
                                            }
                                        });
                                        if let Some(ref lp) = ui.last_rf_seen_path {
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "RustyFiles active tab: {}",
                                                    truncate_str(&lp.to_string_lossy(), 40)
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .color(c32(56, 189, 248, 255)),
                                            );
                                        }
                                        card.label(
                                            egui::RichText::new(format!(
                                                "VEXPL focused voxel:  {}",
                                                truncate_str(
                                                    &active_node.full_path.to_string_lossy(),
                                                    40
                                                )
                                            ))
                                            .monospace()
                                            .size(10.0)
                                            .color(c32(52, 211, 153, 255)),
                                        );
                                    });

                                sc.add_space(8.0);

                                // 1b. RustyFiles Ecosystem Tools (Snip & OCR, HyperDownload, HyperTask, Inalterm)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(129, 140, 248, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("⚙ RUSTYFILES ECOSYSTEM TOOLS")
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(165, 180, 252, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|btns| {
                                            if btns
                                                .button("Open in RustyFiles")
                                                .on_hover_text("Open focused voxel folder in RustyFiles")
                                                .clicked()
                                            {
                                                if let Err(err) = platform
                                                    .0
                                                    .open_in_rustyfiles(&active_node.full_path)
                                                {
                                                    state.status_toast = Some((err, now, true));
                                                }
                                            }
                                            if btns
                                                .button("▸ Snip & OCR")
                                                .on_hover_text("Launch RustyFiles screen capture & OCR tool (`rustyfiles --snip`)")
                                                .clicked()
                                            {
                                                match platform.0.launch_rustyfiles_snip() {
                                                    Ok(_) => {
                                                        state.status_toast = Some((
                                                            "Launched RustyFiles Snip & OCR".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if ui.hyperdownload_exe.is_some()
                                                && btns
                                                    .button("↓ HyperDownload")
                                                    .on_hover_text("Launch RustyFiles HyperDownload add-on")
                                                    .clicked()
                                            {
                                                match platform.0.launch_hyperdownload() {
                                                    Ok(_) => {
                                                        state.status_toast = Some((
                                                            "Launched HyperDownload".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if ui.hypertask_exe.is_some()
                                                && btns
                                                    .button("■ HyperTask")
                                                    .on_hover_text("Launch RustyFiles HyperTask system monitor add-on")
                                                    .clicked()
                                            {
                                                match platform.0.launch_hypertask() {
                                                    Ok(_) => {
                                                        state.status_toast = Some((
                                                            "Launched HyperTask".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                            if ui.inalterm_exe.is_some() {
                                                if btns.button("Inalterm").clicked() {
                                                    pending_actions.push(Action::OpenInalterm);
                                                }
                                                if btns.button("[ADMIN] Inalterm Admin").clicked() {
                                                    pending_actions.push(Action::OpenInaltermAdmin);
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // 2. Two-Way Add-on Installation (VEXPL as an Add-on to RustyFiles!)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("■ RUSTYFILES DOCK, MENU & LAUNCHER")
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(56, 189, 248, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Pins VEXPL to RustyFiles's Dock (dock-pins.json), registers right-click 'Open in VEXPL', and enables typing `vexpl .` in RustyFiles's address bar. (Note: RustyFiles's Settings › Add-ons list only shows add-ons published in gelenmedya/rustyfiles/addons.json.)",
                                            )
                                            .size(10.5)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(5.0);
                                        card.horizontal_wrapped(|h| {
                                            let lbl = if ui.rustyfiles_addon_installed {
                                                "↻ Refresh RustyFiles Integration"
                                            } else {
                                                "■ Integrate into RustyFiles"
                                            };
                                            if h.button(lbl).clicked() {
                                                match platform.0.install_as_rustyfiles_addon() {
                                                    Ok(msg) => {
                                                        ui.rustyfiles_addon_installed =
                                                            platform.0.is_installed_as_rustyfiles_addon();
                                                        ui.context_menu_registered =
                                                            platform.0.is_context_menu_registered();
                                                        ui.push_notification(msg.clone(), false);
                                                        ui.persistent_notice = Some((msg, false));
                                                    }
                                                    Err(err) => {
                                                        ui.push_notification(err.clone(), true);
                                                        ui.persistent_notice = Some((err, true));
                                                    }
                                                }
                                            }
                                            if ui.rustyfiles_addon_installed
                                                && h.button("Remove Integration").clicked()
                                            {
                                                match platform.0.uninstall_rustyfiles_addon() {
                                                    Ok(msg) => {
                                                        ui.rustyfiles_addon_installed =
                                                            platform.0.is_installed_as_rustyfiles_addon();
                                                        ui.push_notification(msg.clone(), false);
                                                        ui.persistent_notice = Some((msg, false));
                                                    }
                                                    Err(err) => {
                                                        ui.push_notification(err.clone(), true);
                                                        ui.persistent_notice = Some((err, true));
                                                    }
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // 3. Ferry LAN Paired Peers
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 120)))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(format!(
                                                    "▸ FERRY LAN PEERS ({})",
                                                    ui.rf_ferry_peers.len()
                                                ))
                                                .monospace()
                                                .size(10.0)
                                                .strong()
                                                .color(c32(192, 132, 252, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻").clicked() {
                                                        ui.rf_ferry_peers =
                                                            platform.0.rustyfiles_ferry_peers();
                                                    }
                                                },
                                            );
                                        });
                                        if ui.rf_ferry_peers.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "No paired Ferry LAN machines found in AppData\\Roaming\\rustyfiles\\ferry.",
                                                )
                                                .size(10.5)
                                                .color(c32(148, 163, 184, 255)),
                                            );
                                        } else {
                                            let peers = ui.rf_ferry_peers.clone();
                                            for peer in peers {
                                                card.horizontal(|r| {
                                                    r.label(
                                                        egui::RichText::new(format!("{}", peer.name))
                                                            .strong()
                                                            .size(11.5),
                                                    );
                                                    r.label(
                                                        egui::RichText::new(truncate_str(
                                                            &peer.fingerprint,
                                                            12,
                                                        ))
                                                        .monospace()
                                                        .size(9.5)
                                                        .color(c32(100, 116, 139, 255)),
                                                    );
                                                    r.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |b| {
                                                            if b.small_button("Send Folder ^")
                                                                .on_hover_text(
                                                                    "Open current folder in RustyFiles to send via Ferry",
                                                                )
                                                                .clicked()
                                                            {
                                                                let _ = platform.0.open_in_rustyfiles(
                                                                    &active_node.full_path,
                                                                );
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Opened '{}' in RustyFiles for Ferry → {}",
                                                                        active_node.name, peer.name
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // 3b. RustyFiles App Dialog Folders & Aliases
                                if !ui.rf_dialog_folders.is_empty() {
                                    egui::Frame::NONE
                                        .fill(c32(10, 16, 27, 224))
                                        .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 95)))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .inner_margin(egui::Margin::same(10))
                                        .show(sc, |card| {
                                            card.set_width(card_inner_w);
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("APP FOLDERS & ALIASES")
                                                        .monospace()
                                                        .size(10.0)
                                                        .strong()
                                                        .color(c32(56, 189, 248, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("↻").clicked() {
                                                            ui.rf_dialog_folders = platform
                                                                .0
                                                                .rustyfiles_dialog_folders();
                                                        }
                                                    },
                                                );
                                            });
                                            card.add_space(4.0);
                                            let dfolders = ui.rf_dialog_folders.clone();
                                            for (app_label, path) in dfolders {
                                                let p_str = path.to_string_lossy().to_string();
                                                let lower = p_str.to_ascii_lowercase();
                                                let in_tree = tree
                                                    .nodes
                                                    .iter()
                                                    .find(|n| {
                                                        n.full_path
                                                            .to_string_lossy()
                                                            .to_ascii_lowercase()
                                                            == lower
                                                    })
                                                    .map(|n| n.id);
                                                card.horizontal(|r| {
                                                    if r.button(format!(
                                                        "{}: {}",
                                                        truncate_str(&app_label, 14),
                                                        truncate_str(&p_str, 24)
                                                    ))
                                                    .on_hover_text(&p_str)
                                                    .clicked()
                                                    {
                                                        if let Some(nid) = in_tree {
                                                            pending_jump_instant = Some(nid);
                                                        } else if path.is_dir() {
                                                            pending_set_root = Some(path.clone());
                                                        }
                                                    }
                                                });
                                            }
                                        });
                                    sc.add_space(8.0);
                                }

                                // 4. Recent in RustyFiles Jump List
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("▸ RECENT IN RUSTYFILES")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(251, 191, 36, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻").clicked() {
                                                        ui.rf_recent_cache =
                                                            platform.0.rustyfiles_recent_folders(16);
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);
                                        let recents = ui.rf_recent_cache.clone();
                                        if recents.is_empty() {
                                            card.label(
                                                egui::RichText::new("No folder history found yet.")
                                                    .size(10.5)
                                                    .color(c32(148, 163, 184, 255)),
                                            );
                                        } else {
                                            for item in recents {
                                                let p_str = item.path.to_string_lossy().to_string();
                                                let lower = p_str.to_ascii_lowercase();
                                                let in_tree = tree
                                                    .nodes
                                                    .iter()
                                                    .find(|n| {
                                                        n.full_path
                                                            .to_string_lossy()
                                                            .to_ascii_lowercase()
                                                            == lower
                                                    })
                                                    .map(|n| n.id);
                                                card.horizontal(|r| {
                                                    if r.button(truncate_str(&p_str, 34))
                                                    .on_hover_text(&p_str)
                                                    .clicked()
                                                    {
                                                        if let Some(nid) = in_tree {
                                                            pending_jump_instant = Some(nid);
                                                        } else if item.path.is_dir() {
                                                            pending_set_root = Some(item.path.clone());
                                                        } else {
                                                            let _ =
                                                                platform.0.open_in_rustyfiles(&item.path);
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                    });
                            });
                    }
                    DrawerTab::AiHub => {
                        let cfg_dir = platform.0.config_dir();
                        let bridge_port = agent_bridge.0.port;
                        egui::ScrollArea::vertical()
                            .id_salt("left_ai_hub_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);

                                // CARD 1: Clear 2-Path AI Agent Onboarding & Bridge
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(192, 132, 252, 135)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("AI AGENT BRIDGE")
                                                    .monospace()
                                                    .size(10.2)
                                                    .strong()
                                                    .color(c32(192, 132, 252, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    r.label(
                                                        egui::RichText::new(format!(
                                                            "{} · 127.0.0.1:{bridge_port}",
                                                            agent_bridge.0.machine_name
                                                        ))
                                                        .monospace()
                                                        .size(9.1)
                                                        .color(c32(127, 227, 181, 255)),
                                                    )
                                                    .on_hover_text(format!(
                                                        "Live onboarding gate: http://127.0.0.1:{bridge_port}/onboarding\nDiscovery file: {}\nExecutable: {}",
                                                        bridge_info_file_path(&cfg_dir).display(),
                                                        agent_bridge.0.install_exe.display()
                                                    ));
                                                },
                                            );
                                        });
                                        card.label(
                                            egui::RichText::new(
                                                "Connect AI tools to watch file edits in 3D and share VEXPL's workspace map & search.",
                                            )
                                            .size(9.4)
                                            .color(c32(148, 163, 184, 245)),
                                        );
                                        card.add_space(4.0);
                                        let target_scope_dir = if ui.hook_scope_root {
                                            tree.root_path.clone()
                                        } else {
                                            active_node.full_path.clone()
                                        };
                                        let bridge_snap = agent_bridge
                                            .0
                                            .shared_state
                                            .lock()
                                            .map(|g| g.clone())
                                            .unwrap_or_default();

                                        card.separator();
                                        // ---- PATH 1: QUICK CONNECT (CHAT PROMPT & AUTO-DISCOVER DOCS) ----
                                        card.label(
                                            egui::RichText::new("1 · QUICK CONNECT (ANY AI CHAT)")
                                                .monospace()
                                                .strong()
                                                .size(9.6)
                                                .color(c32(192, 132, 252, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Fastest setup — paste into any AI chat; it discovers this machine, registers, and wires hooks.",
                                            )
                                            .size(9.3)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(4.0);
                                        let copy_btn = egui::Button::new(
                                            egui::RichText::new("▸ Copy Onboarding Prompt")
                                                .strong()
                                                .size(10.4)
                                                .color(c32(248, 250, 252, 255)),
                                        )
                                        .min_size(egui::vec2((card_inner_w - 6.0).max(160.0), 25.0))
                                        .fill(c32(192, 132, 252, 68))
                                        .stroke(egui::Stroke::new(
                                            1.1_f32,
                                            c32(192, 132, 252, 215),
                                        ));
                                        if card
                                            .add(copy_btn)
                                            .on_hover_text(
                                                "Copies a machine-aware prompt (machine name, install path, active workspace, /onboarding gate & hook instructions)",
                                            )
                                            .clicked()
                                        {
                                            let _ = install_universal_hook_script(
                                                &cfg_dir,
                                                bridge_port,
                                                ui.hook_opts,
                                            );
                                            let _ = write_bridge_info_file(
                                                bridge_port,
                                                &cfg_dir,
                                                &bridge_snap,
                                            );
                                            ctx.copy_text(onboarding_prompt_text(
                                                bridge_port,
                                                &cfg_dir,
                                                &bridge_snap,
                                            ));
                                            state.status_toast = Some((
                                                format!(
                                                    "Copied onboarding prompt for {} — paste into any AI chat",
                                                    agent_bridge.0.machine_name
                                                ),
                                                now,
                                                false,
                                            ));
                                        }

                                        card.add_space(5.0);
                                        // Workspace Auto-Discover files (with clear scope right alongside)
                                        card.horizontal_wrapped(|h| {
                                            h.label(
                                                egui::RichText::new("Auto-discover in:")
                                                    .monospace()
                                                    .size(9.1)
                                                    .color(c32(148, 163, 184, 240)),
                                            );
                                            if h.selectable_label(ui.hook_scope_root, "Root")
                                                .on_hover_text("Write AGENTS.md / VEXPL_CONNECT.md / project hooks in Workspace Root")
                                                .clicked()
                                            {
                                                ui.hook_scope_root = true;
                                            }
                                            if h.selectable_label(!ui.hook_scope_root, "Focused Voxel")
                                                .on_hover_text("Write AGENTS.md / VEXPL_CONNECT.md / project hooks in the focused folder")
                                                .clicked()
                                            {
                                                ui.hook_scope_root = false;
                                            }
                                        });
                                        let agents_md_installed =
                                            has_vexpl_agents_md_block(&target_scope_dir);
                                        let connect_md_installed =
                                            has_vexpl_connect_doc(&target_scope_dir);
                                        card.horizontal_wrapped(|h| {
                                            if agents_md_installed {
                                                h.label(
                                                    egui::RichText::new("✓ AGENTS.md")
                                                        .monospace()
                                                        .size(9.3)
                                                        .color(c32(52, 211, 153, 255)),
                                                );
                                                if h.small_button("Update")
                                                    .on_hover_text("Refresh VEXPL block inside AGENTS.md")
                                                    .clicked()
                                                {
                                                    match install_vexpl_agents_md_block(
                                                        &target_scope_dir,
                                                        bridge_port,
                                                        &cfg_dir,
                                                    ) {
                                                        Ok(p) => {
                                                            state.status_toast = Some((
                                                                format!("Updated {}", p.display()),
                                                                now,
                                                                false,
                                                            ));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((e, now, true))
                                                        }
                                                    }
                                                }
                                                if h.small_button("×")
                                                    .on_hover_text("Remove VEXPL block from AGENTS.md (preserves your other content)")
                                                    .clicked()
                                                {
                                                    match remove_vexpl_agents_md_block(
                                                        &target_scope_dir,
                                                    ) {
                                                        Ok(msg) => {
                                                            state.status_toast =
                                                                Some((msg, now, false));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast = Some((e, now, true))
                                                        }
                                                    }
                                                }
                                            } else if h
                                                .small_button("+ AGENTS.md")
                                                .on_hover_text(
                                                    "Adds a marked VEXPL section to AGENTS.md so future agent sessions connect automatically",
                                                )
                                                .clicked()
                                            {
                                                match install_vexpl_agents_md_block(
                                                    &target_scope_dir,
                                                    bridge_port,
                                                    &cfg_dir,
                                                ) {
                                                    Ok(p) => {
                                                        state.record_activity(
                                                            &p,
                                                            ActivityKind::Modified,
                                                            "Added VEXPL block to AGENTS.md"
                                                                .to_string(),
                                                        );
                                                        state.status_toast = Some((
                                                            format!("Added VEXPL block to {}", p.display()),
                                                            now,
                                                            false,
                                                        ));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true))
                                                    }
                                                }
                                            }
                                            h.separator();
                                            let conn_lbl = if connect_md_installed {
                                                "✓ VEXPL_CONNECT.md"
                                            } else {
                                                "+ VEXPL_CONNECT.md"
                                            };
                                            if h.small_button(conn_lbl)
                                                .on_hover_text(
                                                    "Write or refresh standalone VEXPL_CONNECT.md in this folder (alternative if you don't use AGENTS.md)",
                                                )
                                                .clicked()
                                            {
                                                match write_vexpl_connect_doc(
                                                    &target_scope_dir,
                                                    bridge_port,
                                                    &cfg_dir,
                                                    &bridge_snap,
                                                ) {
                                                    Ok(p) => {
                                                        state.record_activity(
                                                            &p,
                                                            ActivityKind::Created,
                                                            "Created VEXPL_CONNECT.md".to_string(),
                                                        );
                                                        state.status_toast = Some((
                                                            format!("Wrote {}", p.display()),
                                                            now,
                                                            false,
                                                        ));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => state.status_toast = Some((e, now, true)),
                                                }
                                            }
                                        });

                                        egui::CollapsingHeader::new(
                                            egui::RichText::new("Advanced / Manual Setup")
                                                .monospace()
                                                .size(9.0)
                                                .color(c32(148, 163, 184, 225)),
                                        )
                                        .id_salt("vexpl_onboarding_advanced")
                                        .default_open(ui.show_manual_agent_form)
                                        .show(card, |adv| {
                                            adv.horizontal_wrapped(|h| {
                                                if h.small_button("Copy Gate URL")
                                                    .on_hover_text(format!(
                                                        "Copy http://127.0.0.1:{bridge_port}/onboarding — live self-onboarding guide served by VEXPL"
                                                    ))
                                                    .clicked()
                                                {
                                                    ctx.copy_text(format!(
                                                        "http://127.0.0.1:{bridge_port}/onboarding"
                                                    ));
                                                    state.status_toast = Some((
                                                        format!(
                                                            "Copied http://127.0.0.1:{bridge_port}/onboarding"
                                                        ),
                                                        now,
                                                        false,
                                                    ));
                                                }
                                                if h.small_button(if ui.show_manual_agent_form {
                                                    "× Close Manual Form"
                                                } else {
                                                    "+ Register Agent Manually"
                                                })
                                                .clicked()
                                                {
                                                    ui.show_manual_agent_form =
                                                        !ui.show_manual_agent_form;
                                                }
                                            });
                                        });

                                        card.add_space(4.0);
                                        card.separator();

                                        // ---- PATH 2: AUTOMATIC HARNESS HOOKS ----
                                        card.label(
                                            egui::RichText::new(
                                                "2 · AUTOMATIC HOOKS (STREAM TOOL CALLS)",
                                            )
                                            .monospace()
                                            .strong()
                                            .size(9.6)
                                            .color(c32(127, 227, 181, 255)),
                                        );
                                        card.label(
                                            egui::RichText::new(
                                                "Streams reads, edits & searches automatically on every tool call (OS watcher also tracks disk edits).",
                                            )
                                            .size(9.3)
                                            .color(c32(148, 163, 184, 255)),
                                        );
                                        card.add_space(3.0);
                                        let mut hook_opts_changed = false;
                                        card.horizontal_wrapped(|h| {
                                            h.label(
                                                egui::RichText::new("Stream:")
                                                    .monospace()
                                                    .size(9.1)
                                                    .color(c32(148, 163, 184, 235)),
                                            );
                                            hook_opts_changed |=
                                                h.checkbox(&mut ui.hook_opts.stream_reads, "Reads").changed();
                                            hook_opts_changed |= h
                                                .checkbox(
                                                    &mut ui.hook_opts.stream_writes,
                                                    "Writes/Deletes",
                                                )
                                                .changed();
                                            hook_opts_changed |= h
                                                .checkbox(
                                                    &mut ui.hook_opts.extract_shell_paths,
                                                    "Shell Paths",
                                                )
                                                .changed();
                                        });
                                        if hook_opts_changed {
                                            match install_universal_hook_script(
                                                &cfg_dir,
                                                bridge_port,
                                                ui.hook_opts,
                                            ) {
                                                Ok(_) => {
                                                    state.status_toast = Some((
                                                        "Updated universal hook script with new stream filters".into(),
                                                        now,
                                                        false,
                                                    ));
                                                }
                                                Err(e) => state.status_toast = Some((e, now, true)),
                                            }
                                        }
                                        let script_exists =
                                            universal_hook_script_path(&cfg_dir).is_file();
                                        card.horizontal_wrapped(|h| {
                                            h.label(
                                                egui::RichText::new(if script_exists {
                                                    "✓ Hook script ready"
                                                } else {
                                                    "Hook script not installed yet"
                                                })
                                                .monospace()
                                                .size(9.1)
                                                .color(if script_exists {
                                                    c32(52, 211, 153, 240)
                                                } else {
                                                    c32(251, 191, 36, 240)
                                                }),
                                            );
                                            if h.small_button("Copy 1-Line Command")
                                                .on_hover_text(
                                                    "Ensures vexpl-notify is installed and copies the 1-line hook command to clipboard",
                                                )
                                                .clicked()
                                            {
                                                let _ = install_universal_hook_script(
                                                    &cfg_dir,
                                                    bridge_port,
                                                    ui.hook_opts,
                                                );
                                                ctx.copy_text(universal_hook_one_liner(&cfg_dir));
                                                state.status_toast = Some((
                                                    "Copied 1-line hook command to clipboard".into(),
                                                    now,
                                                    false,
                                                ));
                                            }
                                        });
                                        card.add_space(4.0);
                                        // Show harness hook rows for tools the user has installed, detected, or registered
                                        let harness_relevant = |target: HarnessTarget| -> bool {
                                            let needles: &[&str] = match target {
                                                HarnessTarget::Antigravity => &["antigravity", "agy"],
                                                HarnessTarget::Codex => &["codex"],
                                                HarnessTarget::ClaudeCode => &["claude"],
                                                HarnessTarget::Cursor => &["cursor"],
                                                HarnessTarget::Hermes => &["hermes"],
                                            };
                                            ui.registered_agents.iter().any(|a| {
                                                let low = a.name.to_ascii_lowercase();
                                                needles.iter().any(|n| low.contains(n))
                                            }) || ui.ai_snapshot.ides.iter().any(|ide| {
                                                let low = ide.name.to_ascii_lowercase();
                                                needles.iter().any(|n| low.contains(n))
                                            }) || ui.ai_snapshot.harnesses.iter().any(|ch| {
                                                let low = ch.name.to_ascii_lowercase();
                                                needles.iter().any(|n| low.contains(n))
                                            })
                                        };
                                        let all_targets = [
                                            HarnessTarget::Antigravity,
                                            HarnessTarget::Codex,
                                            HarnessTarget::ClaudeCode,
                                            HarnessTarget::Cursor,
                                            HarnessTarget::Hermes,
                                        ];
                                        let visible_targets: Vec<HarnessTarget> = all_targets
                                            .iter()
                                            .copied()
                                            .filter(|&ht| {
                                                is_harness_hook_installed(&target_scope_dir, ht)
                                                    || harness_relevant(ht)
                                            })
                                            .collect();
                                        let other_targets: Vec<HarnessTarget> = all_targets
                                            .iter()
                                            .copied()
                                            .filter(|ht| !visible_targets.contains(ht))
                                            .collect();

                                        if !visible_targets.is_empty() {
                                            card.label(
                                                egui::RichText::new("DETECTED HARNESS HOOKS")
                                                    .monospace()
                                                    .size(8.8)
                                                    .color(c32(148, 163, 184, 215)),
                                            );
                                            for harness in &visible_targets {
                                                let harness = *harness;
                                                let installed = is_harness_hook_installed(
                                                    &target_scope_dir,
                                                    harness,
                                                );
                                                let cfg_file = harness.config_path(&target_scope_dir);
                                                card.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(if installed {
                                                            "[ON]"
                                                        } else {
                                                            "[OFF]"
                                                        })
                                                        .monospace()
                                                        .strong()
                                                        .size(9.0)
                                                        .color(if installed {
                                                            c32(52, 211, 153, 255)
                                                        } else {
                                                            c32(100, 116, 139, 255)
                                                        }),
                                                    );
                                                    h.label(
                                                        egui::RichText::new(harness.label())
                                                            .strong()
                                                            .size(10.0)
                                                            .color(c32(226, 232, 240, 255)),
                                                    );
                                                    h.label(
                                                        egui::RichText::new(harness.rel_config_path())
                                                            .monospace()
                                                            .size(9.0)
                                                            .color(c32(148, 163, 184, 235)),
                                                    );
                                                    h.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |r| {
                                                            if installed {
                                                                if r.small_button("×")
                                                                    .on_hover_text(
                                                                        "Remove VEXPL hook (restores backup if original settings existed)",
                                                                    )
                                                                    .clicked()
                                                                {
                                                                    match remove_harness_hook(
                                                                        &target_scope_dir,
                                                                        harness,
                                                                    ) {
                                                                        Ok(msg) => {
                                                                            state.status_toast = Some((
                                                                                msg, now, false,
                                                                            ));
                                                                            trigger_rescan = true;
                                                                        }
                                                                        Err(e) => {
                                                                            state.status_toast = Some((
                                                                                e, now, true,
                                                                            ));
                                                                        }
                                                                    }
                                                                }
                                                                if cfg_file.is_file()
                                                                    && r.small_button("Edit")
                                                                        .on_hover_text(format!(
                                                                            "Open {} in VEXPL's Code Editor",
                                                                            cfg_file.display()
                                                                        ))
                                                                        .clicked()
                                                                {
                                                                    if let Ok(txt) =
                                                                        fs::read_to_string(&cfg_file)
                                                                    {
                                                                        ui.open_or_switch_ide_file(
                                                                            cfg_file.clone(),
                                                                            txt,
                                                                            None,
                                                                        );
                                                                        ui.show_ide_editor = true;
                                                                    }
                                                                }
                                                            } else if r
                                                                .small_button("+ Install")
                                                                .on_hover_text(format!(
                                                                    "Install VEXPL hook into {}",
                                                                    harness.rel_config_path()
                                                                ))
                                                                .clicked()
                                                            {
                                                                match install_harness_hook(
                                                                    &target_scope_dir,
                                                                    &cfg_dir,
                                                                    bridge_port,
                                                                    ui.hook_opts,
                                                                    harness,
                                                                ) {
                                                                    Ok(p) => {
                                                                        state.status_toast = Some((
                                                                            format!(
                                                                                "Installed {}",
                                                                                p.display()
                                                                            ),
                                                                            now,
                                                                            false,
                                                                        ));
                                                                        trigger_rescan = true;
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
                                            }
                                        }
                                        if !other_targets.is_empty() {
                                            card.menu_button("+ Other Harness Template…", |sub| {
                                                for harness in &other_targets {
                                                    let harness = *harness;
                                                    if sub
                                                        .button(format!(
                                                            "{} ({})",
                                                            harness.label(),
                                                            harness.rel_config_path()
                                                        ))
                                                        .clicked()
                                                    {
                                                        match install_harness_hook(
                                                            &target_scope_dir,
                                                            &cfg_dir,
                                                            bridge_port,
                                                            ui.hook_opts,
                                                            harness,
                                                        ) {
                                                            Ok(p) => {
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Installed {}",
                                                                        p.display()
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                                trigger_rescan = true;
                                                            }
                                                            Err(e) => {
                                                                state.status_toast =
                                                                    Some((e, now, true));
                                                            }
                                                        }
                                                        sub.close_menu();
                                                    }
                                                }
                                            });
                                        }

                                        card.separator();
                                        // ---- OPT-IN AGENT PERMISSIONS (FULL SETTINGS & EXTERNAL WIDGETS) ----
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("AGENT PERMISSIONS (OPT-IN)")
                                                    .monospace()
                                                    .size(9.4)
                                                    .strong()
                                                    .color(if ui.agent_full_control || ui.agent_widget_install {
                                                        c32(251, 191, 36, 255)
                                                    } else {
                                                        c32(148, 163, 184, 255)
                                                    }),
                                            );
                                            if ui.agent_full_control || ui.agent_widget_install {
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("Revoke All").clicked() {
                                                            ui.agent_full_control = false;
                                                            ui.agent_widget_install = false;
                                                            ui.persist_full_state(&cfg_dir, &state);
                                                            state.status_toast = Some((
                                                                "Revoked agent settings & widget install permissions".into(),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                    },
                                                );
                                            }
                                        });
                                        if card
                                            .checkbox(
                                                &mut ui.agent_full_control,
                                                egui::RichText::new("Grant Full Control of All VEXPL Settings (POST /v1/settings)")
                                                    .size(9.5),
                                            )
                                            .on_hover_text("Allows connected AI agents to read and modify ALL VEXPL settings (panels, 3D views, backdrop, navigation, editor, RustyFiles, tabs, pins, cache). Secrets Vault stays off-limits; Ctrl+Alt+Shift+Z reverts.")
                                            .changed()
                                        {
                                            ui.persist_full_state(&cfg_dir, &state);
                                            state.status_toast = Some((
                                                if ui.agent_full_control {
                                                    "Granted agents full VEXPL settings control (POST /v1/settings)".into()
                                                } else {
                                                    "Revoked agent settings control".into()
                                                },
                                                now,
                                                false,
                                            ));
                                        }
                                        if card
                                            .checkbox(
                                                &mut ui.agent_widget_install,
                                                egui::RichText::new("Allow Agents to Design & Install External Widgets (POST /v1/widgets/install)")
                                                    .size(9.5),
                                            )
                                            .on_hover_text("Allows connected AI agents to create, install, update, and uninstall persistent external widgets inside VEXPL's widgets folder and manage optional library widgets.")
                                            .changed()
                                        {
                                            ui.persist_full_state(&cfg_dir, &state);
                                            state.status_toast = Some((
                                                if ui.agent_widget_install {
                                                    "Granted agents external widget authoring & install permission".into()
                                                } else {
                                                    "Revoked agent widget install permission".into()
                                                },
                                                now,
                                                false,
                                            ));
                                        }

                                        card.separator();
                                        // ---- OPT-IN AUTHENTICATED LAN BRIDGE (MULTI-MACHINE) ----
                                        card.horizontal(|h| {
                                            let mut lan_on = ui.lan_bridge_enabled;
                                            if h.checkbox(
                                                &mut lan_on,
                                                egui::RichText::new("LAN Bridge (Multi-Machine · Bearer Auth)")
                                                    .monospace()
                                                    .size(9.4)
                                                    .color(if ui.lan_bridge_enabled {
                                                        c32(56, 189, 248, 255)
                                                    } else {
                                                        c32(148, 163, 184, 255)
                                                    }),
                                            )
                                            .on_hover_text(
                                                "Off by default (loopback 127.0.0.1 only). Enable to let agents on another machine on your LAN connect using a required Authorization: Bearer token.",
                                            )
                                            .changed()
                                            {
                                                if lan_on && ui.lan_bridge_token.trim().is_empty() {
                                                    ui.lan_bridge_token = generate_lan_token();
                                                }
                                                match agent_bridge
                                                    .0
                                                    .set_lan_bridge(lan_on, &ui.lan_bridge_token)
                                                {
                                                    Ok(Some(lp)) => {
                                                        ui.lan_bridge_enabled = true;
                                                        ui.persist_full_state(&cfg_dir, &state);
                                                        state.status_toast = Some((
                                                            format!(
                                                                "LAN Bridge active on 0.0.0.0:{lp} (Bearer token required)"
                                                            ),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Ok(None) => {
                                                        ui.lan_bridge_enabled = false;
                                                        ui.persist_full_state(&cfg_dir, &state);
                                                        state.status_toast = Some((
                                                            "LAN Bridge stopped (loopback 127.0.0.1 only)".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(err) => {
                                                        ui.lan_bridge_enabled = false;
                                                        state.status_toast = Some((err, now, true));
                                                    }
                                                }
                                            }
                                        });
                                        if ui.lan_bridge_enabled {
                                            if let Some(lan_port) = agent_bridge.0.lan_port() {
                                                let lan_ip = detect_lan_ipv4();
                                                let masked = if ui.show_lan_token_plain {
                                                    ui.lan_bridge_token.clone()
                                                } else if ui.lan_bridge_token.len() > 6 {
                                                    format!(
                                                        "{}••••••••{}",
                                                        &ui.lan_bridge_token[..4],
                                                        &ui.lan_bridge_token
                                                            [ui.lan_bridge_token.len() - 4..]
                                                    )
                                                } else {
                                                    "••••••••".to_string()
                                                };
                                                card.label(
                                                    egui::RichText::new(format!(
                                                        "LAN: http://{lan_ip}:{lan_port}   Token: {masked}"
                                                    ))
                                                    .monospace()
                                                    .size(9.2)
                                                    .color(c32(125, 211, 252, 255)),
                                                );
                                                card.horizontal_wrapped(|h| {
                                                    if h.small_button("Copy Remote Prompt")
                                                        .on_hover_text(
                                                            "Copy LAN onboarding prompt (includes Bearer auth header) for an agent on another machine",
                                                        )
                                                        .clicked()
                                                    {
                                                        ctx.copy_text(remote_onboarding_prompt_text(
                                                            &lan_ip,
                                                            lan_port,
                                                            &ui.lan_bridge_token,
                                                            &bridge_snap,
                                                        ));
                                                        state.status_toast = Some((
                                                            format!(
                                                                "Copied LAN prompt for http://{lan_ip}:{lan_port} to clipboard"
                                                            ),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    if h.small_button("Copy Token").clicked() {
                                                        ctx.copy_text(ui.lan_bridge_token.clone());
                                                        state.status_toast = Some((
                                                            "Copied LAN Bearer token to clipboard".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    if h.small_button(if ui.show_lan_token_plain {
                                                        "Hide"
                                                    } else {
                                                        "Show"
                                                    })
                                                    .clicked()
                                                    {
                                                        ui.show_lan_token_plain =
                                                            !ui.show_lan_token_plain;
                                                    }
                                                    if h.small_button("Rotate Token")
                                                        .on_hover_text(
                                                            "Generate a new Bearer token immediately (invalidates the old token)",
                                                        )
                                                        .clicked()
                                                    {
                                                        ui.lan_bridge_token = generate_lan_token();
                                                        let _ = agent_bridge.0.set_lan_bridge(
                                                            true,
                                                            &ui.lan_bridge_token,
                                                        );
                                                        ui.persist_full_state(&cfg_dir, &state);
                                                        state.status_toast = Some((
                                                            "Rotated LAN Bearer token".into(),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                });
                                            }
                                        }

                                        if ui.show_manual_agent_form {
                                            card.add_space(6.0);
                                            egui::Frame::NONE
                                                .fill(c32(15, 23, 42, 195))
                                                .corner_radius(egui::CornerRadius::ZERO)
                                                .inner_margin(egui::Margin::same(8))
                                                .show(card, |f| {
                                                    f.horizontal(|r| {
                                                        r.label("Name:");
                                                        r.add(
                                                            egui::TextEdit::singleline(
                                                                &mut ui.manual_agent_name,
                                                            )
                                                            .desired_width(140.0)
                                                            .hint_text("e.g. Claude Code"),
                                                        );
                                                    });
                                                    f.horizontal(|r| {
                                                        r.label("Cmd:");
                                                        r.add(
                                                            egui::TextEdit::singleline(
                                                                &mut ui.manual_agent_cmd,
                                                            )
                                                            .desired_width(180.0)
                                                            .hint_text("e.g. claude  (or codex / gemini)"),
                                                        );
                                                    });
                                                    f.horizontal(|r| {
                                                        r.label("Role:");
                                                        r.add(
                                                            egui::TextEdit::singleline(
                                                                &mut ui.manual_agent_desc,
                                                            )
                                                            .desired_width(180.0)
                                                            .hint_text("Optional tagline"),
                                                        );
                                                    });
                                                    f.add_space(4.0);
                                                    if f.small_button("✓ Save Registered Agent")
                                                        .clicked()
                                                    {
                                                        let name = ui.manual_agent_name.trim().to_string();
                                                        if !name.is_empty() {
                                                            let id: String = name
                                                                .to_ascii_lowercase()
                                                                .chars()
                                                                .map(|c| {
                                                                    if c.is_ascii_alphanumeric() {
                                                                        c
                                                                    } else {
                                                                        '-'
                                                                    }
                                                                })
                                                                .collect();
                                                            let agent = RegisteredAgent {
                                                                id: id.clone(),
                                                                name: name.clone(),
                                                                kind: ui.manual_agent_kind.clone(),
                                                                command: ui.manual_agent_cmd.trim().to_string(),
                                                                description: ui.manual_agent_desc.trim().to_string(),
                                                                last_seen_ms: now_epoch_ms(),
                                                                connected_live: false,
                                                            };
                                                            if let Some(slot) = ui
                                                                .registered_agents
                                                                .iter_mut()
                                                                .find(|a| a.id == id)
                                                            {
                                                                *slot = agent;
                                                            } else {
                                                                ui.registered_agents.push(agent);
                                                            }
                                                            let _ = save_registered_agents(
                                                                &cfg_dir,
                                                                &ui.registered_agents,
                                                            );
                                                            ui.manual_agent_name.clear();
                                                            ui.manual_agent_cmd.clear();
                                                            ui.manual_agent_desc.clear();
                                                            ui.show_manual_agent_form = false;
                                                            state.status_toast = Some((
                                                                format!("Registered agent '{name}'"),
                                                                now,
                                                                false,
                                                            ));
                                                        }
                                                    }
                                                });
                                        }

                                        card.add_space(6.0);
                                        card.separator();
                                        let agents_list = ui.registered_agents.clone();
                                        card.label(
                                            egui::RichText::new(format!(
                                                "CONNECTED AGENTS ({})",
                                                agents_list.len()
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(9.0)
                                            .color(c32(125, 211, 252, 235)),
                                        );
                                        if agents_list.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "No AI agents connected yet. Copy the Onboarding Prompt above and paste it into any AI chat.",
                                                )
                                                .size(9.4)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            let mut remove_id: Option<String> = None;
                                            let ides_snap = ui.ai_snapshot.ides.clone();
                                            let harnesses_snap = ui.ai_snapshot.harnesses.clone();
                                            let apps_snap = ui.ai_snapshot.ai_apps.clone();
                                            for ag in &agents_list {
                                                let (ag_rgb, ag_cs, _) =
                                                    crate::scene::agent_identity_color_and_callsign(
                                                        &ag.name,
                                                    );
                                                let ag_low = ag.name.to_ascii_lowercase();
                                                // Resolve launcher across explicit command -> detected IDE -> detected CLI harness -> detected AI app!
                                                let matched_ide = ides_snap.iter().find(|ide| {
                                                    let il = ide.name.to_ascii_lowercase();
                                                    il.contains(&ag_low)
                                                        || ag_low.contains(ide.id)
                                                        || (ag_low.contains("antigravity") && ide.id == "antigravity")
                                                });
                                                let matched_cli = harnesses_snap.iter().find(|ch| {
                                                    let cl = ch.name.to_ascii_lowercase();
                                                    cl.contains(&ag_low)
                                                        || ag_low.contains(ch.id)
                                                        || ag_low.contains(ch.command_name)
                                                });
                                                let matched_app = apps_snap.iter().find(|app| {
                                                    let al = app.name.to_ascii_lowercase();
                                                    al.contains(&ag_low) || ag_low.contains(app.id)
                                                });
                                                let has_launcher = !ag.command.trim().is_empty()
                                                    || matched_ide.is_some()
                                                    || matched_cli.is_some()
                                                    || matched_app.is_some();

                                                card.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(format!("[{ag_cs}]"))
                                                            .monospace()
                                                            .strong()
                                                            .size(9.5)
                                                            .color(rgb32(ag_rgb)),
                                                    );
                                                    h.label(
                                                        egui::RichText::new(truncate_str(
                                                            &ag.name, 16,
                                                        ))
                                                        .strong()
                                                        .size(10.4)
                                                        .color(c32(248, 250, 252, 255)),
                                                    )
                                                    .on_hover_text(format!(
                                                        "{}{}",
                                                        ag.description,
                                                        if ag.command.trim().is_empty() {
                                                            String::new()
                                                        } else {
                                                            format!(" · cmd: {}", ag.command)
                                                        }
                                                    ));
                                                    h.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |r| {
                                                            if r.small_button("×")
                                                                .on_hover_text("Unregister agent")
                                                                .clicked()
                                                            {
                                                                remove_id = Some(ag.id.clone());
                                                            }
                                                            if has_launcher
                                                                && r.small_button("▸ Launch")
                                                                    .on_hover_text(format!(
                                                                        "Launch {} in {}",
                                                                        ag.name, active_node.name
                                                                    ))
                                                                    .clicked()
                                                            {
                                                                let res = if !ag.command.trim().is_empty() {
                                                                    platform.0.open_terminal_with_command(
                                                                        &active_node.full_path,
                                                                        &ag.command,
                                                                    )
                                                                } else if let Some(ide) = matched_ide {
                                                                    launch_ide_target(
                                                                        ide,
                                                                        &active_node.full_path,
                                                                    )
                                                                } else if let Some(cli) = matched_cli {
                                                                    platform.0.open_terminal_with_command(
                                                                        &active_node.full_path,
                                                                        cli.command_name,
                                                                    )
                                                                } else if let Some(app) = matched_app {
                                                                    launch_desktop_app(app)
                                                                } else {
                                                                    Ok(())
                                                                };
                                                                match res {
                                                                    Ok(_) => {
                                                                        state.record_activity(
                                                                            &active_node.full_path,
                                                                            ActivityKind::Agent,
                                                                            format!(
                                                                                "Launched {}",
                                                                                ag.name
                                                                            ),
                                                                        );
                                                                        state.status_toast = Some((
                                                                            format!(
                                                                                "Launched {} in {}",
                                                                                ag.name,
                                                                                active_node.name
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
                                            }
                                            if let Some(rid) = remove_id {
                                                ui.registered_agents.retain(|a| a.id != rid);
                                                let _ = save_registered_agents(
                                                    &cfg_dir,
                                                    &ui.registered_agents,
                                                );
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 2: Live 3D Pipe Activity Log
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 228))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(127, 227, 181, 100)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ LIVE 3D PIPE ACTIVITY")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(127, 227, 181, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("Pulse")
                                                        .on_hover_text("Fire live HDR data orbs through the 3D glass pipes now")
                                                        .clicked()
                                                    {
                                                        state.fire_demo_pipe_pulses(ActivityKind::Agent);
                                                        state.record_activity(
                                                            &active_node.full_path,
                                                            ActivityKind::Agent,
                                                            "Live pipe pulse test".to_string(),
                                                        );
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);
                                        let recent_acts: Vec<_> =
                                            state.activity_log.iter().take(7).cloned().collect();
                                        if recent_acts.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "Disk writes & agent /event calls animate live orbs inside the 90° pipes.",
                                                )
                                                .monospace()
                                                .size(9.5)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            for entry in recent_acts {
                                                let [r, g, b] = entry.kind.rgb();
                                                let col = c32(r, g, b, 255);
                                                let lbl = format!(
                                                    "{} [{}] {} · {}",
                                                    entry.time_str,
                                                    entry.kind.label(),
                                                    truncate_str(&entry.source, 14),
                                                    truncate_str(&entry.label, 20)
                                                );
                                                if card
                                                    .add(
                                                        egui::Button::new(
                                                            egui::RichText::new(lbl)
                                                                .monospace()
                                                                .size(9.8)
                                                                .color(col),
                                                        )
                                                        .fill(c32(15, 23, 42, 160)),
                                                    )
                                                    .on_hover_text("Click to jump directly to this touched voxel")
                                                    .clicked()
                                                {
                                                    if let Some(nid) = entry.node_id {
                                                        pending_jump_instant = Some(nid);
                                                    }
                                                }
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 3: MCP Servers & Real OS Filesystem Mounting (Windows mcpmount/WinFsp OR Linux mcpfs FUSE/virtio-fs)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 228))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(56, 189, 248, 115)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new(if cfg!(windows) {
                                                    "■ MCP MOUNTS (WINDOWS WINFSP / MCPMOUNT)"
                                                } else {
                                                    "■ MCP MOUNTS (LINUX MCPFS FUSE / VIRTIO-FS)"
                                                })
                                                .monospace()
                                                .size(9.8)
                                                .strong()
                                                .color(c32(56, 189, 248, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻")
                                                        .on_hover_text("Re-check WinFsp / mcpmount / MCP configs")
                                                        .clicked()
                                                    {
                                                        ui.trigger_ai_rescan(cfg_dir.clone());
                                                        ui.vfs_mounts_cache =
                                                            platform.0.list_virtual_mounts();
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);

                                        if cfg!(windows) {
                                            let winfsp_ok = ui.ai_snapshot.winfsp_installed;
                                            let mcpm_ok = ui.ai_snapshot.mcpmount_bin.is_some();
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "WinFsp 2.x: {}  ·  mcpmount.exe: {}",
                                                    if winfsp_ok { "ready" } else { "not installed" },
                                                    if mcpm_ok {
                                                        "ready"
                                                    } else if ui.mcpmount_installing {
                                                        "downloading…"
                                                    } else {
                                                        "not installed"
                                                    }
                                                ))
                                                .monospace()
                                                .size(9.6)
                                                .color(if winfsp_ok && mcpm_ok {
                                                    c32(127, 227, 181, 255)
                                                } else {
                                                    c32(251, 191, 36, 255)
                                                }),
                                            );
                                            card.add_space(4.0);
                                            card.horizontal_wrapped(|h| {
                                                if !winfsp_ok {
                                                    if h.small_button("▸ Install WinFsp (winget)")
                                                        .on_hover_text(
                                                            "Opens terminal to install WinFsp 2.x (required by mcpmount on Windows)",
                                                        )
                                                        .clicked()
                                                    {
                                                        let _ = platform
                                                            .0
                                                            .open_terminal_with_command(
                                                                &active_node.full_path,
                                                                "winget install --id WinFsp.WinFsp -e",
                                                            );
                                                    }
                                                }
                                                if !mcpm_ok && !ui.mcpmount_installing {
                                                    if h.small_button("▸ Download mcpmount")
                                                        .on_hover_text(
                                                            "Downloads official Xopoko/mcpmount v0.3.2 (mcpmount.exe + mcpfs.exe) into VEXPL's tools folder",
                                                        )
                                                        .clicked()
                                                    {
                                                        ui.mcpmount_installing = true;
                                                        let tx_msg = ui.async_msg_tx.clone();
                                                        let tx_ai = ui.ai_scan_tx.clone();
                                                        let cfg_dl = cfg_dir.clone();
                                                        std::thread::spawn(move || {
                                                            match install_mcpmount_windows(&cfg_dl) {
                                                                Ok(exe) => {
                                                                    let _ = tx_msg.send((
                                                                        format!(
                                                                            "Installed mcpmount -> {}",
                                                                            exe.display()
                                                                        ),
                                                                        false,
                                                                    ));
                                                                }
                                                                Err(err) => {
                                                                    let _ = tx_msg.send((err, true));
                                                                }
                                                            }
                                                            let snap =
                                                                scan_ai_ecosystem_blocking(&cfg_dl);
                                                            let _ = tx_ai.send(snap);
                                                        });
                                                    }
                                                }
                                                if h.small_button("▸ Mount MCP Server…").clicked() {
                                                    ui.vfs_mode = VirtualFolderMode::McpmountWinFsp;
                                                    if ui.vfs_mount_input.trim().is_empty() {
                                                        ui.vfs_mount_input =
                                                            pick_free_windows_drive_letter();
                                                    }
                                                    ui.vfs_mounts_cache =
                                                        platform.0.list_virtual_mounts();
                                                    ui.show_virtual_folders_modal = true;
                                                }
                                            });
                                        } else {
                                            let fuse_ok = ui.ai_snapshot.mcpfs_fuse_bin.is_some();
                                            let virt_ok = ui.ai_snapshot.mcpfs_virtio_bin.is_some();
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Linux MCPFS binaries: fuse={} · virtio-fs={}",
                                                    if fuse_ok { "ready" } else { "not in PATH" },
                                                    if virt_ok { "ready" } else { "not in PATH" }
                                                ))
                                                .monospace()
                                                .size(9.5)
                                                .color(if fuse_ok || virt_ok {
                                                    c32(127, 227, 181, 255)
                                                } else {
                                                    c32(148, 163, 184, 255)
                                                }),
                                            );
                                            card.add_space(4.0);
                                            if card
                                                .button("▸ Mount OpenAI MCPFS (FUSE / virtio-fs)…")
                                                .clicked()
                                            {
                                                ui.vfs_mode = VirtualFolderMode::McpfsFuse;
                                                if ui.vfs_mcp_url_input.trim().is_empty() {
                                                    ui.vfs_mcp_url_input =
                                                        "https://developers.openai.com/mcp"
                                                            .to_string();
                                                }
                                                if ui.vfs_mount_input.trim().is_empty() {
                                                    ui.vfs_mount_input =
                                                        "/tmp/mcpfs-openai-docs".to_string();
                                                }
                                                ui.vfs_mounts_cache =
                                                    platform.0.list_virtual_mounts();
                                                ui.show_virtual_folders_modal = true;
                                            }
                                        }

                                        card.add_space(5.0);
                                        let servers = ui.ai_snapshot.mcp_servers.clone();
                                        if servers.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "No local MCP server configs discovered yet.",
                                                )
                                                .size(9.8)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            for srv in servers.iter().take(12) {
                                                card.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(format!(
                                                            "[{}]",
                                                            srv.source_tool
                                                        ))
                                                        .monospace()
                                                        .size(9.2)
                                                        .color(c32(125, 211, 252, 255)),
                                                    );
                                                    let tip = if srv.args.is_empty() {
                                                        srv.target.clone()
                                                    } else {
                                                        format!(
                                                            "{} {}",
                                                            srv.target,
                                                            srv.args.join(" ")
                                                        )
                                                    };
                                                    h.label(
                                                        egui::RichText::new(truncate_str(
                                                            &srv.name, 15,
                                                        ))
                                                        .strong()
                                                        .size(10.2)
                                                        .color(c32(248, 250, 252, 255)),
                                                    )
                                                    .on_hover_text(tip);
                                                    let can_mount =
                                                        cfg!(windows) || srv.is_remote_url;
                                                    if can_mount {
                                                        h.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |r| {
                                                                if r.small_button("Mount").clicked()
                                                                {
                                                                    if cfg!(windows) {
                                                                        ui.vfs_mode =
                                                                            VirtualFolderMode::McpmountWinFsp;
                                                                        ui.vfs_mount_input =
                                                                            pick_free_windows_drive_letter();
                                                                        ui.vfs_mcp_server_name =
                                                                            srv.name.clone();
                                                                        ui.vfs_mcp_is_remote =
                                                                            srv.is_remote_url;
                                                                        if srv.is_remote_url {
                                                                            ui.vfs_mcp_url_input =
                                                                                srv.target.clone();
                                                                        } else {
                                                                            ui.vfs_mcp_cmd_input =
                                                                                srv.target.clone();
                                                                            ui.vfs_mcp_args_input =
                                                                                srv.args.join(" ");
                                                                        }
                                                                    } else {
                                                                        ui.vfs_mode =
                                                                            VirtualFolderMode::McpfsFuse;
                                                                        ui.vfs_mcp_url_input =
                                                                            srv.target.clone();
                                                                        ui.vfs_mount_input = format!(
                                                                            "/tmp/mcpfs-{}",
                                                                            srv.name
                                                                        );
                                                                    }
                                                                    ui.vfs_mounts_cache = platform
                                                                        .0
                                                                        .list_virtual_mounts();
                                                                    ui.show_virtual_folders_modal =
                                                                        true;
                                                                }
                                                            },
                                                        );
                                                    }
                                                });
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 4: Universal App, IDE, CLI Harness & Local AI Launcher
                                let ides = ui.ai_snapshot.ides.clone();
                                let harnesses = ui.ai_snapshot.harnesses.clone();
                                let ai_apps = ui.ai_snapshot.ai_apps.clone();
                                let online_runtimes: Vec<_> = ui
                                    .ai_snapshot
                                    .runtimes
                                    .iter()
                                    .filter(|rt| rt.online)
                                    .cloned()
                                    .collect();
                                if !ides.is_empty()
                                    || !harnesses.is_empty()
                                    || !ai_apps.is_empty()
                                    || !online_runtimes.is_empty()
                                {
                                    egui::Frame::NONE
                                        .fill(c32(10, 16, 27, 224))
                                        .corner_radius(egui::CornerRadius::ZERO)
                                        .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 95)))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(sc, |card| {
                                            card.set_width(card_inner_w);
                                            card.horizontal(|h| {
                                                h.label(
                                                    egui::RichText::new("■ LAUNCH IN THIS VOXEL")
                                                        .monospace()
                                                        .size(9.8)
                                                        .strong()
                                                        .color(c32(125, 211, 252, 255)),
                                                );
                                                h.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |r| {
                                                        if r.small_button("↻")
                                                            .on_hover_text("Rescan installed IDEs, CLI harnesses, and AI apps")
                                                            .clicked()
                                                        {
                                                            ui.trigger_ai_rescan(cfg_dir.clone());
                                                        }
                                                    },
                                                );
                                            });
                                            if !ides.is_empty() {
                                                card.add_space(4.0);
                                                card.label(
                                                    egui::RichText::new("IDEs")
                                                        .monospace()
                                                        .size(8.8)
                                                        .color(c32(148, 163, 184, 220)),
                                                );
                                                card.horizontal_wrapped(|w| {
                                                    for ide in &ides {
                                                        if w.small_button(format!("▸ {}", ide.name))
                                                            .on_hover_text(format!(
                                                                "Open {} in {} ({})",
                                                                active_node.name,
                                                                ide.name,
                                                                ide.executable.display()
                                                            ))
                                                            .clicked()
                                                        {
                                                            match launch_ide_target(
                                                                ide,
                                                                &active_node.full_path,
                                                            ) {
                                                                Ok(_) => {
                                                                    state.record_activity(
                                                                        &active_node.full_path,
                                                                        ActivityKind::Agent,
                                                                        format!(
                                                                            "Opened in {}",
                                                                            ide.name
                                                                        ),
                                                                    );
                                                                    state.status_toast = Some((
                                                                        format!(
                                                                            "Opened {} in {}",
                                                                            active_node.name,
                                                                            ide.name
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
                                                    }
                                                });
                                            }
                                            if !harnesses.is_empty() {
                                                card.add_space(5.0);
                                                card.label(
                                                    egui::RichText::new("CLI AGENT HARNESSES")
                                                        .monospace()
                                                        .size(8.8)
                                                        .color(c32(127, 227, 181, 220)),
                                                );
                                                card.horizontal_wrapped(|w| {
                                                    for ch in &harnesses {
                                                        if w.small_button(format!("▸ {}", ch.name))
                                                            .on_hover_text(format!(
                                                                "Launch `{}` in {} ({})",
                                                                ch.command_name,
                                                                active_node.name,
                                                                ch.tagline
                                                            ))
                                                            .clicked()
                                                        {
                                                            match platform
                                                                .0
                                                                .open_terminal_with_command(
                                                                    &active_node.full_path,
                                                                    ch.command_name,
                                                                ) {
                                                                Ok(_) => {
                                                                    state.record_activity(
                                                                        &active_node.full_path,
                                                                        ActivityKind::Agent,
                                                                        format!(
                                                                            "Launched {}",
                                                                            ch.name
                                                                        ),
                                                                    );
                                                                    state.status_toast = Some((
                                                                        format!(
                                                                            "Launched {} in {}",
                                                                            ch.name,
                                                                            active_node.name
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
                                                    }
                                                });
                                            }
                                            if !ai_apps.is_empty() || !online_runtimes.is_empty() {
                                                card.add_space(5.0);
                                                card.label(
                                                    egui::RichText::new("AI APPS & LOCAL RUNTIMES")
                                                        .monospace()
                                                        .size(8.8)
                                                        .color(c32(192, 132, 252, 220)),
                                                );
                                                card.horizontal_wrapped(|w| {
                                                    for app in &ai_apps {
                                                        let is_on = online_runtimes.iter().any(|rt| {
                                                            rt.name.eq_ignore_ascii_case(app.name)
                                                        });
                                                        let lbl = if is_on {
                                                            format!("▸ {} ●", app.name)
                                                        } else {
                                                            format!("▸ {}", app.name)
                                                        };
                                                        if w.small_button(lbl)
                                                            .on_hover_text(format!(
                                                                "Launch {} ({})",
                                                                app.name,
                                                                app.executable.display()
                                                            ))
                                                            .clicked()
                                                        {
                                                            let res = if app.is_terminal_editor {
                                                                platform.0.open_terminal_with_command(
                                                                    &active_node.full_path,
                                                                    app.id,
                                                                )
                                                            } else {
                                                                launch_desktop_app(app)
                                                            };
                                                            match res {
                                                                Ok(_) => {
                                                                    state.status_toast = Some((
                                                                        format!("Launched {}", app.name),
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
                                                    }
                                                    for rt in &online_runtimes {
                                                        if ai_apps.iter().any(|a| {
                                                            a.name.eq_ignore_ascii_case(rt.name)
                                                        }) {
                                                            continue;
                                                        }
                                                        if w.small_button(format!("▸ {} ●", rt.name))
                                                            .on_hover_text(format!(
                                                                "{} ({})",
                                                                rt.detail, rt.endpoint
                                                            ))
                                                            .clicked()
                                                        {
                                                            ctx.open_url(egui::OpenUrl::new_tab(
                                                                rt.endpoint,
                                                            ));
                                                        }
                                                    }
                                                });
                                            }
                                        });
                                }
                            });
                    }
                    DrawerTab::Markdown => {
                        let scan_target = if ui.md_scope_entire_root {
                            tree.root_path.clone()
                        } else {
                            active_node.full_path.clone()
                        };
                        if ui.md_cache_folder != scan_target {
                            ui.md_cache_folder = scan_target.clone();
                            ui.md_docs = scan_markdown_folder(&scan_target);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("left_markdown_hub_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);

                                // Header + Scope + Quick AI Markdown Creators
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(163, 230, 53, 120)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ AI MARKDOWN SCANNER & EDITOR")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(163, 230, 53, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻ Rescan").clicked() {
                                                        ui.md_docs =
                                                            scan_markdown_folder(&scan_target);
                                                    }
                                                },
                                            );
                                        });
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|h| {
                                            if h.selectable_label(
                                                ui.md_scope_entire_root,
                                                "Entire Workspace",
                                            )
                                            .clicked()
                                            {
                                                ui.md_scope_entire_root = true;
                                                ui.md_cache_folder.clear();
                                            }
                                            if h.selectable_label(
                                                !ui.md_scope_entire_root,
                                                "This Voxel Only",
                                            )
                                            .clicked()
                                            {
                                                ui.md_scope_entire_root = false;
                                                ui.md_cache_folder.clear();
                                            }
                                            h.separator();
                                            if h.selectable_label(
                                                !ui.md_filter_ai_only,
                                                format!("All ({})", ui.md_docs.len()),
                                            )
                                            .clicked()
                                            {
                                                ui.md_filter_ai_only = false;
                                            }
                                            let ai_cnt = ui
                                                .md_docs
                                                .iter()
                                                .filter(|d| d.role.is_ai_context())
                                                .count();
                                            if h.selectable_label(
                                                ui.md_filter_ai_only,
                                                format!("AI Context ({ai_cnt})"),
                                            )
                                            .on_hover_text(
                                                "AGENTS.md, CLAUDE.md, GEMINI.md, SKILL.md, .cursorrules & prompts/",
                                            )
                                            .clicked()
                                            {
                                                ui.md_filter_ai_only = true;
                                            }
                                        });
                                        card.add_space(5.0);
                                        card.add(
                                            egui::TextEdit::singleline(&mut ui.md_search_query)
                                                .desired_width(card_inner_w - 8.0)
                                                .hint_text("Filter by filename, heading, or #tag…"),
                                        );
                                        card.add_space(5.0);
                                        card.horizontal_wrapped(|h| {
                                            for (fname, template) in [
                                                (
                                                    "AGENTS.md",
                                                    "# Agent Instructions\n\n## Project Rules\n- \n\n## Build & Verify\n- \n",
                                                ),
                                                (
                                                    "CLAUDE.md",
                                                    "# Claude Context\n\nSee `AGENTS.md` for shared rules.\n",
                                                ),
                                                (
                                                    "GEMINI.md",
                                                    "# Gemini Context\n\nSee `AGENTS.md` for shared rules.\n",
                                                ),
                                                (
                                                    "SKILL.md",
                                                    "---\nname: new-skill\ndescription: Describe when an agent should load this skill.\n---\n\n# Instructions\n\n1. \n",
                                                ),
                                            ] {
                                                if h.small_button(format!("+ {fname}"))
                                                    .on_hover_text(format!(
                                                        "Create/open {fname} in {} and launch built-in Markdown editor",
                                                        active_node.name
                                                    ))
                                                    .clicked()
                                                {
                                                    let p = active_node.full_path.join(fname);
                                                    if !p.exists() {
                                                        let _ = fs::write(&p, template);
                                                        state.record_activity(
                                                            &active_node.full_path,
                                                            ActivityKind::Created,
                                                            format!("Created {fname}"),
                                                        );
                                                        trigger_rescan = true;
                                                        ui.md_cache_folder.clear();
                                                    }
                                                    if let Ok(txt) = fs::read_to_string(&p) {
                                                        ui.md_editor_path = Some(p);
                                                        ui.md_editor_content = txt;
                                                        ui.md_editor_dirty = false;
                                                    }
                                                }
                                            }
                                            if h.small_button("↻ INDEX.md").clicked() {
                                                match scaffold_workspace_blueprint(
                                                    &active_node.full_path,
                                                    WorkspaceBlueprint::MarkdownDocs,
                                                ) {
                                                    Ok(msg) => {
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                        ui.md_cache_folder.clear();
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                        });
                                    });

                                sc.add_space(6.0);

                                let q = ui.md_search_query.trim().to_ascii_lowercase();
                                let filtered: Vec<MarkdownDocSummary> = ui
                                    .md_docs
                                    .iter()
                                    .filter(|d| !ui.md_filter_ai_only || d.role.is_ai_context())
                                    .filter(|d| {
                                        q.is_empty()
                                            || d.rel_name.to_ascii_lowercase().contains(&q)
                                            || d.title.to_ascii_lowercase().contains(&q)
                                            || d.tags
                                                .iter()
                                                .any(|t| t.to_ascii_lowercase().contains(&q))
                                    })
                                    .cloned()
                                    .collect();

                                if filtered.is_empty() {
                                    sc.label(
                                        egui::RichText::new(
                                            "No Markdown files matched. Try 'Entire Workspace' or click + AGENTS.md above.",
                                        )
                                        .monospace()
                                        .size(10.0)
                                        .color(c32(148, 163, 184, 255)),
                                    );
                                } else {
                                    for doc in filtered {
                                        let [r, g, b] = doc.role.rgb();
                                        egui::Frame::NONE
                                            .fill(c32(12, 19, 32, 224))
                                            .corner_radius(egui::CornerRadius::ZERO)
                                            .stroke(egui::Stroke::new(
                                                1.0_f32,
                                                c32(r, g, b, 85),
                                            ))
                                            .inner_margin(egui::Margin::symmetric(8, 6))
                                            .show(sc, |row| {
                                                row.set_width(card_inner_w);
                                                row.horizontal(|h| {
                                                    h.label(
                                                        egui::RichText::new(format!(
                                                            "[{}]",
                                                            doc.role.badge()
                                                        ))
                                                        .monospace()
                                                        .strong()
                                                        .size(9.3)
                                                        .color(c32(r, g, b, 255)),
                                                    );
                                                    if h.link(
                                                        egui::RichText::new(truncate_str(
                                                            &doc.rel_name,
                                                            32,
                                                        ))
                                                        .monospace()
                                                        .strong()
                                                        .size(10.5)
                                                        .color(c32(248, 250, 252, 255)),
                                                    )
                                                    .on_hover_text(format!(
                                                        "Open '{}' in built-in Markdown Editor & Preview",
                                                        doc.rel_name
                                                    ))
                                                    .clicked()
                                                    {
                                                        if let Ok(txt) =
                                                            fs::read_to_string(&doc.path)
                                                        {
                                                            ui.md_editor_path =
                                                                Some(doc.path.clone());
                                                            ui.md_editor_content = txt;
                                                            ui.md_editor_dirty = false;
                                                        }
                                                    }
                                                });
                                                row.label(
                                                    egui::RichText::new(format!(
                                                        "{} · {}w · {}/{} tasks {}",
                                                        truncate_str(&doc.title, 26),
                                                        doc.words,
                                                        doc.tasks_done,
                                                        doc.tasks_open + doc.tasks_done,
                                                        doc.tags.join(" ")
                                                    ))
                                                    .monospace()
                                                    .size(9.3)
                                                    .color(c32(148, 163, 184, 255)),
                                                );
                                            });
                                        sc.add_space(4.0);
                                    }
                                }
                            });
                    }
                    DrawerTab::Vault => {
                        let cfg_dir = platform.0.config_dir();
                        if !ui.vault_loaded {
                            ui.vault_loaded = true;
                            match load_vault(&cfg_dir) {
                                Ok(entries) => {
                                    ui.vault_entries = entries;
                                    ui.vault_error = None;
                                }
                                Err(e) => {
                                    ui.vault_error = Some(e);
                                }
                            }
                        }
                        if ui.vault_audit_folder != active_node.full_path {
                            ui.vault_audit_folder = active_node.full_path.clone();
                            ui.vault_audit = audit_folder_secrets(&active_node.full_path);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("left_secrets_vault_scroll")
                            .auto_shrink([false, false])
                            .show(panel, |sc| {
                                let card_inner_w = (sc.available_width() - 24.0).max(180.0);

                                // CARD 1: Encrypted Vault Status + Folder .env / .gitignore Safety Audit
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 232))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(245, 158, 11, 130)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal(|h| {
                                            h.label(
                                                egui::RichText::new("■ SECRETS VAULT (GIT · .ENV · AI)")
                                                    .monospace()
                                                    .size(10.0)
                                                    .strong()
                                                    .color(c32(251, 191, 36, 255)),
                                            );
                                            h.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |r| {
                                                    if r.small_button("↻").clicked() {
                                                        ui.vault_loaded = false;
                                                        ui.vault_audit_folder.clear();
                                                    }
                                                },
                                            );
                                        });
                                        card.label(
                                            egui::RichText::new(format!(
                                                "Encryption: {}",
                                                encryption_backend_label()
                                            ))
                                            .monospace()
                                            .size(9.3)
                                            .color(c32(127, 227, 181, 255)),
                                        );
                                        if let Some(ref verr) = ui.vault_error {
                                            card.label(
                                                egui::RichText::new(verr)
                                                    .size(9.8)
                                                    .color(c32(248, 113, 113, 255)),
                                            );
                                        }
                                        card.add_space(5.0);
                                        let aud = ui.vault_audit.clone();
                                        let unshielded =
                                            aud.has_dotenv && !aud.dotenv_ignored_by_git;
                                        card.label(
                                            egui::RichText::new(format!(
                                                "Folder '{}': .env={} ({} keys) · .gitignore={}",
                                                truncate_str(&active_node.name, 16),
                                                if aud.has_dotenv { "present" } else { "none" },
                                                aud.dotenv_key_count,
                                                if aud.dotenv_ignored_by_git {
                                                    "SHIELDED"
                                                } else if aud.has_dotenv {
                                                    "UNPROTECTED!"
                                                } else {
                                                    "not configured"
                                                }
                                            ))
                                            .monospace()
                                            .size(9.5)
                                            .color(if unshielded {
                                                c32(248, 113, 113, 255)
                                            } else if aud.dotenv_ignored_by_git {
                                                c32(127, 227, 181, 255)
                                            } else {
                                                c32(148, 163, 184, 255)
                                            }),
                                        );
                                        if !aud.sensitive_files.is_empty() {
                                            card.label(
                                                egui::RichText::new(format!(
                                                    "Sensitive files: {}",
                                                    aud.sensitive_files.join(", ")
                                                ))
                                                .monospace()
                                                .size(9.3)
                                                .color(c32(251, 191, 36, 255)),
                                            );
                                        }
                                        card.add_space(5.0);
                                        card.horizontal_wrapped(|h| {
                                            if !aud.dotenv_ignored_by_git {
                                                let sh_btn = egui::Button::new(
                                                    egui::RichText::new(
                                                        "▸ Shield .env in .gitignore",
                                                    )
                                                    .strong()
                                                    .size(10.0)
                                                    .color(c32(248, 250, 252, 255)),
                                                )
                                                .fill(c32(245, 158, 11, 75))
                                                .stroke(egui::Stroke::new(
                                                    1.0_f32,
                                                    c32(251, 191, 36, 200),
                                                ));
                                                if h.add(sh_btn).clicked() {
                                                    match shield_gitignore(&active_node.full_path) {
                                                        Ok(msg) => {
                                                            ui.vault_audit_folder.clear();
                                                            state.status_toast =
                                                                Some((msg, now, false));
                                                            trigger_rescan = true;
                                                        }
                                                        Err(e) => {
                                                            state.status_toast =
                                                                Some((e, now, true));
                                                        }
                                                    }
                                                }
                                            }
                                            if aud.has_dotenv
                                                && h.small_button("▸ Import .env").clicked()
                                            {
                                                match import_dotenv_into_vault(
                                                    &active_node.full_path,
                                                    &mut ui.vault_entries,
                                                ) {
                                                    Ok(cnt) => {
                                                        match save_vault(
                                                            &cfg_dir,
                                                            &ui.vault_entries,
                                                        ) {
                                                            Ok(_) => {
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Imported & encrypted {cnt} key(s) from .env"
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
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                            let export_owned: Vec<SecretEntry> = {
                                                let checked: Vec<SecretEntry> = ui
                                                    .vault_entries
                                                    .iter()
                                                    .filter(|e| {
                                                        ui.vault_selected_keys.contains(&e.key)
                                                    })
                                                    .cloned()
                                                    .collect();
                                                if checked.is_empty() {
                                                    ui.vault_entries.clone()
                                                } else {
                                                    checked
                                                }
                                            };
                                            let export_set: Vec<&SecretEntry> =
                                                export_owned.iter().collect();
                                            if !export_set.is_empty()
                                                && h.small_button(if ui
                                                    .vault_selected_keys
                                                    .is_empty()
                                                {
                                                    "▸ Export All -> .env"
                                                } else {
                                                    "▸ Export Checked -> .env"
                                                })
                                                .on_hover_text(
                                                    "Writes selected secrets to .env AND automatically shields .env in .gitignore",
                                                )
                                                .clicked()
                                            {
                                                match export_vault_to_dotenv(
                                                    &active_node.full_path,
                                                    &export_set,
                                                    true,
                                                ) {
                                                    Ok(msg) => {
                                                        ui.vault_audit_folder.clear();
                                                        state.record_activity(
                                                            &active_node.full_path,
                                                            ActivityKind::Created,
                                                            "Exported .env from Vault".to_string(),
                                                        );
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                            if h.small_button("▸ .env.example")
                                                .on_hover_text(
                                                    "Writes key names only (zero values) to .env.example — safe to commit to Git",
                                                )
                                                .clicked()
                                            {
                                                match generate_dotenv_example(
                                                    &active_node.full_path,
                                                    &export_set,
                                                ) {
                                                    Ok(msg) => {
                                                        ui.vault_audit_folder.clear();
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                        trigger_rescan = true;
                                                    }
                                                    Err(e) => {
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                            if vault_dir(&cfg_dir).exists()
                                                && h.small_button("Vault Dir").clicked()
                                            {
                                                platform.0.open_in_file_manager(&vault_dir(&cfg_dir));
                                            }
                                        });
                                    });

                                sc.add_space(8.0);

                                // CARD 2: Add / Update Encrypted Secret
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 228))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(125, 211, 252, 95)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.label(
                                            egui::RichText::new("+ ADD / UPDATE ENCRYPTED SECRET")
                                                .monospace()
                                                .size(9.8)
                                                .strong()
                                                .color(c32(125, 211, 252, 255)),
                                        );
                                        card.add_space(4.0);
                                        card.horizontal_wrapped(|p| {
                                            for (preset_k, grp) in [
                                                ("OPENAI_API_KEY", SecretGroup::AiApiKeys),
                                                ("ANTHROPIC_API_KEY", SecretGroup::AiApiKeys),
                                                ("GEMINI_API_KEY", SecretGroup::AiApiKeys),
                                                ("GITHUB_TOKEN", SecretGroup::GitAndSsh),
                                                ("HF_TOKEN", SecretGroup::AiApiKeys),
                                            ] {
                                                if p.small_button(preset_k).clicked() {
                                                    ui.vault_new_key = preset_k.to_string();
                                                    ui.vault_new_group = grp;
                                                }
                                            }
                                        });
                                        card.add_space(4.0);
                                        card.horizontal(|r| {
                                            r.label("Key:");
                                            r.add(
                                                egui::TextEdit::singleline(&mut ui.vault_new_key)
                                                    .desired_width((card_inner_w - 50.0).max(120.0))
                                                    .hint_text("OPENAI_API_KEY"),
                                            );
                                        });
                                        card.horizontal(|r| {
                                            r.label("Val:");
                                            let hide_val = !ui.vault_new_value_visible;
                                            r.add(
                                                egui::TextEdit::singleline(&mut ui.vault_new_value)
                                                    .password(hide_val)
                                                    .desired_width((card_inner_w - 92.0).max(100.0))
                                                    .hint_text("Secret token / key"),
                                            );
                                            if r.small_button(if ui.vault_new_value_visible {
                                                "Hide"
                                            } else {
                                                "Show"
                                            })
                                            .clicked()
                                            {
                                                ui.vault_new_value_visible =
                                                    !ui.vault_new_value_visible;
                                            }
                                        });
                                        card.horizontal_wrapped(|r| {
                                            for g in ALL_SECRET_GROUPS {
                                                r.selectable_value(
                                                    &mut ui.vault_new_group,
                                                    g,
                                                    g.label(),
                                                );
                                            }
                                        });
                                        card.add_space(4.0);
                                        if card.button("✓ Save to Encrypted Vault").clicked() {
                                            let key = ui.vault_new_key.trim().to_string();
                                            let val = ui.vault_new_value.trim().to_string();
                                            if key.is_empty() || val.is_empty() {
                                                state.status_toast = Some((
                                                    "Enter both a Key name and Secret value."
                                                        .to_string(),
                                                    now,
                                                    true,
                                                ));
                                            } else {
                                                let ts = now_epoch_ms();
                                                let new_grp = ui.vault_new_group;
                                                let new_note = ui.vault_new_note.trim().to_string();
                                                if let Some(ex) = ui
                                                    .vault_entries
                                                    .iter_mut()
                                                    .find(|e| e.key == key)
                                                {
                                                    ex.value = val;
                                                    ex.group = new_grp;
                                                    ex.note = new_note;
                                                    ex.updated_ms = ts;
                                                } else {
                                                    ui.vault_entries.push(SecretEntry {
                                                        key: key.clone(),
                                                        value: val,
                                                        group: new_grp,
                                                        note: new_note,
                                                        updated_ms: ts,
                                                    });
                                                    ui.vault_entries
                                                        .sort_by(|a, b| a.key.cmp(&b.key));
                                                }
                                                match save_vault(&cfg_dir, &ui.vault_entries) {
                                                    Ok(_) => {
                                                        ui.vault_new_key.clear();
                                                        ui.vault_new_value.clear();
                                                        ui.vault_new_note.clear();
                                                        ui.vault_error = None;
                                                        state.status_toast = Some((
                                                            format!(
                                                                "Encrypted & stored secret '{key}'"
                                                            ),
                                                            now,
                                                            false,
                                                        ));
                                                    }
                                                    Err(e) => {
                                                        ui.vault_error = Some(e.clone());
                                                        state.status_toast = Some((e, now, true));
                                                    }
                                                }
                                            }
                                        }
                                    });

                                sc.add_space(8.0);

                                // CARD 3: Stored Secrets List (Masked by default)
                                egui::Frame::NONE
                                    .fill(c32(10, 16, 27, 224))
                                    .corner_radius(egui::CornerRadius::ZERO)
                                    .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 70)))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(sc, |card| {
                                        card.set_width(card_inner_w);
                                        card.horizontal_wrapped(|h| {
                                            if h.selectable_label(
                                                ui.vault_filter_group.is_none(),
                                                format!("All ({})", ui.vault_entries.len()),
                                            )
                                            .clicked()
                                            {
                                                ui.vault_filter_group = None;
                                            }
                                            for g in ALL_SECRET_GROUPS {
                                                if h.selectable_label(
                                                    ui.vault_filter_group == Some(g),
                                                    g.label(),
                                                )
                                                .clicked()
                                                {
                                                    ui.vault_filter_group = Some(g);
                                                }
                                            }
                                        });
                                        card.add_space(4.0);
                                        let list = ui.vault_entries.clone();
                                        let mut delete_key: Option<String> = None;
                                        if list.is_empty() {
                                            card.label(
                                                egui::RichText::new(
                                                    "Vault is empty. Add an AI/Git/MCP key above or click 'Import .env'.",
                                                )
                                                .monospace()
                                                .size(9.5)
                                                .color(c32(100, 116, 139, 255)),
                                            );
                                        } else {
                                            for item in list {
                                                if let Some(fg) = ui.vault_filter_group {
                                                    if item.group != fg {
                                                        continue;
                                                    }
                                                }
                                                let mut checked =
                                                    ui.vault_selected_keys.contains(&item.key);
                                                let revealed =
                                                    ui.vault_revealed_keys.contains(&item.key);
                                                card.horizontal(|h| {
                                                    if h.checkbox(&mut checked, "").changed() {
                                                        if checked {
                                                            ui.vault_selected_keys
                                                                .push(item.key.clone());
                                                        } else {
                                                            ui.vault_selected_keys
                                                                .retain(|k| k != &item.key);
                                                        }
                                                    }
                                                    h.vertical(|v| {
                                                        v.label(
                                                            egui::RichText::new(&item.key)
                                                                .monospace()
                                                                .strong()
                                                                .size(10.2)
                                                                .color(c32(253, 230, 138, 255)),
                                                        );
                                                        v.label(
                                                            egui::RichText::new(if revealed {
                                                                item.value.clone()
                                                            } else {
                                                                item.masked_value()
                                                            })
                                                            .monospace()
                                                            .size(9.3)
                                                            .color(c32(148, 163, 184, 255)),
                                                        );
                                                    });
                                                    h.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |r| {
                                                            if r.small_button("×")
                                                                .on_hover_text("Delete secret")
                                                                .clicked()
                                                            {
                                                                delete_key = Some(item.key.clone());
                                                            }
                                                            if r.small_button("Copy")
                                                                .on_hover_text("Copy secret value")
                                                                .clicked()
                                                            {
                                                                ctx.copy_text(item.value.clone());
                                                                state.status_toast = Some((
                                                                    format!(
                                                                        "Copied '{}' to clipboard",
                                                                        item.key
                                                                    ),
                                                                    now,
                                                                    false,
                                                                ));
                                                            }
                                                            if r.small_button(if revealed {
                                                                "Hide"
                                                            } else {
                                                                "Show"
                                                            })
                                                            .clicked()
                                                            {
                                                                if revealed {
                                                                    ui.vault_revealed_keys
                                                                        .retain(|k| k != &item.key);
                                                                } else {
                                                                    ui.vault_revealed_keys
                                                                        .push(item.key.clone());
                                                                }
                                                            }
                                                        },
                                                    );
                                                });
                                                card.separator();
                                            }
                                            if let Some(dk) = delete_key {
                                                ui.vault_entries.retain(|e| e.key != dk);
                                                ui.vault_selected_keys.retain(|k| k != &dk);
                                                ui.vault_revealed_keys.retain(|k| k != &dk);
                                                let _ = save_vault(&cfg_dir, &ui.vault_entries);
                                                state.status_toast = Some((
                                                    format!("Removed secret '{dk}' from Vault"),
                                                    now,
                                                    false,
                                                ));
                                            }
                                        }
                                    });
                            });
                    }
                }
            });
        let lw = side_resp.response.rect.width().round();
        if lw >= 280.0 && lw <= 580.0 && (lw - ui.left_panel_width).abs() >= 2.0 {
            ui.left_panel_width = lw;
        }
        if let Some(pos) = ctx.pointer_hover_pos() {
            if side_resp.response.rect.contains(pos) {
                pointer_in_left_drawer = true;
            }
        }
    }
    if trigger_rescan {
        if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.is_scanning = true;
        let _ = fs_cmd.0.send(WatcherCommand::Rescan {
            include_system: state.include_system,
            include_symlinks: state.include_symlinks,
        });
    }

    /* ---------------- 4. BOTTOM FLOATING PIPE-NAV & FLIP DOCK ---------------- */
    let sibs = tree.siblings(active_id);
    let my_idx = active_node.sibling_index;
    let prev_sib = my_idx.checked_sub(1).and_then(|i| sibs.get(i)).copied();
    let next_sib = sibs.get(my_idx + 1).copied();
    let first_child = active_node.children.first().copied();
    let parent_id = active_node.parent;

    egui::Area::new(egui::Id::new("bottom_pipe_dock"))
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -14.0])
        .show(ctx, |area| {
            egui::Frame::window(area.style())
                .fill(c32(9, 14, 24, 232))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(area, |dock| {
                    dock.horizontal(|h| {
                        h.spacing_mut().item_spacing = egui::vec2(7.0, 4.0);

                        let left_label = prev_sib
                            .map(|id| format!("← {}", truncate_str(&tree.node(id).name, 14)))
                            .unwrap_or_else(|| "← Start (A–Z)".to_string());
                        if h.add_enabled(prev_sib.is_some(), egui::Button::new(left_label))
                            .on_hover_text("Follow Left pipe (← / A)")
                            .clicked()
                        {
                            pending_nav = prev_sib;
                        }

                        let up_label = first_child
                            .map(|id| {
                                if active_node.children.len() > 1 {
                                    format!(
                                        "↑ {} (+{})",
                                        truncate_str(&tree.node(id).name, 11),
                                        active_node.children.len() - 1
                                    )
                                } else {
                                    format!("↑ {}", truncate_str(&tree.node(id).name, 14))
                                }
                            })
                            .unwrap_or_else(|| "↑ No Subfolders".to_string());
                        if h.add_enabled(first_child.is_some(), egui::Button::new(up_label))
                            .on_hover_text("Follow Top 90° pipe into folder (↑ / W / Enter)")
                            .clicked()
                        {
                            pending_nav = first_child;
                        }

                        let down_label = parent_id
                            .map(|id| format!("↓ {}", truncate_str(&tree.node(id).name, 14)))
                            .unwrap_or_else(|| "↓ At Root".to_string());
                        if h.add_enabled(parent_id.is_some(), egui::Button::new(down_label))
                            .on_hover_text("Follow Bottom pipe back to parent (↓ / S / Backspace)")
                            .clicked()
                        {
                            pending_nav = parent_id;
                        }

                        let right_label = next_sib
                            .map(|id| format!("{} →", truncate_str(&tree.node(id).name, 14)))
                            .unwrap_or_else(|| "End (A–Z) →".to_string());
                        if h.add_enabled(next_sib.is_some(), egui::Button::new(right_label))
                            .on_hover_text("Follow Right pipe (→ / D)")
                            .clicked()
                        {
                            pending_nav = next_sib;
                        }

                        h.separator();

                        let flip_text = match state.active_face {
                            FaceKind::Front => "↻ Flip to Back (Specs)".to_string(),
                            FaceKind::Back => "↻ Back: Specs → Front".to_string(),
                            other => format!("↻ {} → Front", face_label(other)),
                        };
                        let flip_btn = egui::Button::new(
                            egui::RichText::new(flip_text)
                                .strong()
                                .color(c32(254, 243, 199, 255)),
                        )
                        .fill(if state.active_face != FaceKind::Front {
                            c32(245, 158, 11, 80)
                        } else {
                            c32(245, 158, 11, 42)
                        })
                        .stroke(egui::Stroke::new(1.0_f32, c32(245, 158, 11, 165)));
                        if h.add(flip_btn)
                            .on_hover_text(
                                "Click active voxel (or F) to flip Front ↔ Back · Hold & drag UP to view Bottom",
                            )
                            .clicked()
                        {
                            pending_flip = true;
                        }

                        h.separator();

                        if h.button("−").on_hover_text("Zoom out (Scroll down)").clicked() {
                            state.target_camera_z = (state.target_camera_z + 2.2).min(MAX_CAMERA_Z);
                        }
                        if h.button("Center")
                            .on_hover_text(
                                "Reset pan & zoom to active voxel (0) · Hold mouse wheel to pan",
                            )
                            .clicked()
                        {
                            state.target_camera_z = DEFAULT_CAMERA_Z;
                            state.target_camera_pan = Vec2::ZERO;
                        }
                        if h.button("+").on_hover_text("Zoom in (Scroll up)").clicked() {
                            state.target_camera_z = (state.target_camera_z - 2.2).max(MIN_CAMERA_Z);
                        }
                    });
                });
        });

    /* ---------------- 5. STATUS TOAST & PERSISTENT DISMISSIBLE NOTICE BANNER ---------------- */
    render_toasts_and_notices(ctx, &mut state, &mut ui, now);

    /* ---------------- 5b. FLOATING / LEFT-DOCKED PAN MINIMAP (when undocked from Right Panel) ---------------- */
    if show_minimap && !minimap_inline_right {
        render_pan_minimap(ctx, &mut state, &mut ui, active_node.name.as_str(), tree.root_id);
    }

    /* ---------------- 6. FLOATING HOVER TOOLTIP ---------------- */
    if state.viewport_context_menu.is_none() {
        if let Some(ref hover) = state.hover {
            let pos = egui::pos2(hover.screen_pos.x + 18.0, hover.screen_pos.y + 18.0);
            egui::Area::new(egui::Id::new("scene_hover_tooltip"))
                .fixed_pos(pos)
                .interactable(false)
                .order(egui::Order::Tooltip)
                .show(ctx, |area| {
                    egui::Frame::window(area.style())
                        .fill(c32(9, 14, 28, 242))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(area, |tt| {
                            tt.label(
                                egui::RichText::new(&hover.title)
                                    .strong()
                                    .size(13.0)
                                    .color(c32(248, 250, 252, 255)),
                            );
                            tt.label(
                                egui::RichText::new(&hover.meta)
                                    .monospace()
                                    .size(11.0)
                                    .color(c32(56, 189, 248, 255)),
                            );
                            tt.label(
                                egui::RichText::new(&hover.hint)
                                    .size(11.0)
                                    .color(c32(148, 163, 184, 255)),
                            );
                        });
                });
        }
    }

    /* ---------------- 6a. 3D VIEWPORT CONTEXT MENU (VOXEL / NEIGHBOR / BACKGROUND) ---------------- */
    if let Some(ctx_menu) = state.viewport_context_menu.clone() {
        let mut close_ctx = false;
        let screen = ctx.screen_rect();
        let menu_w = 248.0_f32;
        let est_h = 340.0_f32;
        let pos = egui::pos2(
            ctx_menu
                .screen_pos
                .x
                .clamp(screen.left() + 8.0, (screen.right() - menu_w - 8.0).max(8.0)),
            ctx_menu
                .screen_pos
                .y
                .clamp(screen.top() + 36.0, (screen.bottom() - est_h - 8.0).max(36.0)),
        );
        let menu_resp = egui::Area::new(egui::Id::new("vexpl_3d_viewport_context_menu"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                egui::Frame::NONE
                    .fill(c32(8, 13, 24, 250))
                    .corner_radius(egui::CornerRadius::ZERO)
                    .stroke(egui::Stroke::new(1.2_f32, c32(56, 189, 248, 190)))
                    .inner_margin(egui::Margin::symmetric(8, 7))
                    .show(area, |m| {
                        m.set_width(menu_w);
                        m.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);

                        let node_opt = match ctx_menu.target {
                            crate::scene::ViewportContextTarget::ActiveVoxel(nid)
                            | crate::scene::ViewportContextTarget::NeighborVoxel(nid) => {
                                tree.nodes.get(nid).cloned()
                            }
                            crate::scene::ViewportContextTarget::Background => None,
                        };

                        match (ctx_menu.target, node_opt) {
                            (
                                crate::scene::ViewportContextTarget::ActiveVoxel(nid),
                                Some(node),
                            )
                            | (
                                crate::scene::ViewportContextTarget::NeighborVoxel(nid),
                                Some(node),
                            ) => {
                                let is_active_vox = matches!(
                                    ctx_menu.target,
                                    crate::scene::ViewportContextTarget::ActiveVoxel(_)
                                );
                                m.label(
                                    egui::RichText::new(truncate_str(&node.name, 26))
                                        .strong()
                                        .size(12.0)
                                        .color(c32(248, 250, 252, 255)),
                                );
                                m.label(
                                    egui::RichText::new(format!(
                                        "{} · {} files · {} folders",
                                        format_bytes(node.total_bytes),
                                        format_number(node.total_file_count),
                                        node.children.len()
                                    ))
                                    .monospace()
                                    .size(9.5)
                                    .color(c32(56, 189, 248, 255)),
                                );
                                m.separator();

                                if is_active_vox {
                                    // Quick 6-face snap bar right inside the active voxel context menu
                                    m.label(
                                        egui::RichText::new("JUMP TO FACE")
                                            .monospace()
                                            .size(8.8)
                                            .color(c32(148, 163, 184, 230)),
                                    );
                                    m.horizontal_wrapped(|fr| {
                                        fr.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
                                        for (fk, lbl) in [
                                            (FaceKind::Front, "1 Front"),
                                            (FaceKind::Back, "2 Back"),
                                            (FaceKind::Top, "3 Top"),
                                            (FaceKind::Bottom, "4 Bot"),
                                            (FaceKind::Left, "5 Left"),
                                            (FaceKind::Right, "6 Right"),
                                        ] {
                                            if fr
                                                .selectable_label(state.active_face == fk, lbl)
                                                .clicked()
                                            {
                                                state.snap_to_face(fk, 0.28);
                                                close_ctx = true;
                                            }
                                        }
                                    });
                                    m.separator();
                                } else if m.button("▸ Navigate to Voxel").clicked() {
                                    pending_nav = Some(nid);
                                    close_ctx = true;
                                }

                                if m.button("Open in Built-In Terminal (Term)").clicked() {
                                    if !is_active_vox {
                                        pending_nav = Some(nid);
                                    }
                                    ui.drawer_open = true;
                                    ui.drawer_tab = DrawerTab::Terminal;
                                    ui.request_focus_terminal = true;
                                    close_ctx = true;
                                }
                                if let Some(first_ide) = ui.ai_snapshot.ides.first().cloned() {
                                    if m.button(format!("Open in {}", first_ide.name)).clicked() {
                                        let _ = launch_ide_target(&first_ide, &node.full_path);
                                        close_ctx = true;
                                    }
                                }
                                if ui.prefer_rustyfiles_fm && ui.rustyfiles_exe.is_some() {
                                    if m.button("Open in RustyFiles").clicked() {
                                        if platform.0.open_in_rustyfiles(&node.full_path).is_err() {
                                            let _ = platform.0.open_in_file_manager(&node.full_path);
                                        }
                                        close_ctx = true;
                                    }
                                } else if m.button("Open in OS File Manager").clicked() {
                                    let _ = platform.0.open_in_file_manager(&node.full_path);
                                    close_ctx = true;
                                }
                                if ui.rustyfiles_exe.is_some() && !ui.rf_tags.defs.is_empty() {
                                    let defs_clone = ui.rf_tags.defs.clone();
                                    m.menu_button("RustyFiles Color Tags", |sub| {
                                        for def in &defs_clone {
                                            let has = ui.rf_tags.has_tag(&node.full_path, def.id);
                                            let lbl = egui::RichText::new(format!(
                                                "{} {}",
                                                if has { "●" } else { "○" },
                                                def.name
                                            ))
                                            .color(rgb32(def.rgb));
                                            if sub.button(lbl).clicked() {
                                                match platform.0.set_rustyfiles_tag(
                                                    &node.full_path,
                                                    def.id,
                                                    !has,
                                                ) {
                                                    Ok(msg) => {
                                                        ui.rf_tags = platform.0.rustyfiles_tags();
                                                        ui.rf_tags_poll = -10.0;
                                                        state.status_toast =
                                                            Some((msg, now, false));
                                                    }
                                                    Err(err) => {
                                                        state.status_toast =
                                                            Some((err, now, true));
                                                    }
                                                }
                                                close_ctx = true;
                                            }
                                        }
                                    });
                                }
                                if m.button("Copy Full Path").clicked() {
                                    ctx.copy_text(node.full_path.to_string_lossy().to_string());
                                    state.status_toast =
                                        Some(("Copied folder path".into(), now, false));
                                    close_ctx = true;
                                }

                                m.separator();
                                if is_active_vox {
                                    if m.button("New File…").clicked() {
                                        pending_actions.push(Action::NewFile);
                                        close_ctx = true;
                                    }
                                    if m.button("New Child Folder…").clicked() {
                                        pending_actions.push(Action::NewChildFolder);
                                        close_ctx = true;
                                    }
                                }

                                let is_pinned = ui.is_folder_pinned(&node.full_path);
                                if m.button(if is_pinned {
                                    "Unpin from Places"
                                } else {
                                    "Pin to Places"
                                })
                                .clicked()
                                {
                                    let added = ui.toggle_pinned_folder(&node.full_path);
                                    ui.persist_full_state(&platform.0.config_dir(), &state);
                                    state.status_toast = Some((
                                        if added {
                                            format!("Pinned '{}'", node.name)
                                        } else {
                                            format!("Unpinned '{}'", node.name)
                                        },
                                        now,
                                        false,
                                    ));
                                    close_ctx = true;
                                }
                                if m.button("Open in New Workspace Tab").clicked() {
                                    open_in_new_tab_path = Some(node.full_path.clone());
                                    close_ctx = true;
                                }
                                if node.parent.is_some() && m.button("Make Workspace Root").clicked()
                                {
                                    pending_set_root = Some(node.full_path.clone());
                                    close_ctx = true;
                                }

                                m.separator();
                                let folder_str = node.full_path.to_string_lossy().to_string();
                                let is_prot = state.watchdog.config.is_folder_protected(&node.full_path);
                                if m.button(if is_prot {
                                    "Remove Watchdog Protection"
                                } else {
                                    "Protect Folder in Watchdog"
                                })
                                .clicked()
                                {
                                    if is_prot {
                                        let norm = folder_str.replace('\\', "/").to_ascii_lowercase();
                                        state.watchdog.config.protected_folders.retain(|p| {
                                            p.to_string_lossy().replace('\\', "/").to_ascii_lowercase() != norm
                                        });
                                    } else {
                                        state.watchdog.config.protected_folders.push(node.full_path.clone());
                                    }
                                    let _ = state.watchdog.config.save(&platform.0.config_dir());
                                    state.status_toast = Some((
                                        if is_prot {
                                            format!("Unprotected '{}'", node.name)
                                        } else {
                                            format!("Protected '{}' in Watchdog", node.name)
                                        },
                                        now,
                                        false,
                                    ));
                                    close_ctx = true;
                                }
                                if is_active_vox && node.parent.is_some() {
                                    if m.button("↓ Step Down to Parent").clicked() {
                                        pending_actions.push(Action::GoParent);
                                        close_ctx = true;
                                    }
                                }
                            }
                            _ => {
                                // Empty 3D Background context menu
                                m.label(
                                    egui::RichText::new("3D VIEWPORT")
                                        .monospace()
                                        .strong()
                                        .size(10.0)
                                        .color(c32(56, 189, 248, 255)),
                                );
                                m.separator();
                                if m.add_enabled(
                                    !state.history_back.is_empty(),
                                    egui::Button::new("← Back in History"),
                                )
                                .clicked()
                                {
                                    pending_actions.push(Action::GoBack);
                                    close_ctx = true;
                                }
                                let has_parent = tree
                                    .nodes
                                    .get(state.active_id)
                                    .and_then(|n| n.parent)
                                    .is_some();
                                if m.add_enabled(
                                    has_parent,
                                    egui::Button::new("↓ Step Down to Parent"),
                                )
                                .clicked()
                                {
                                    pending_actions.push(Action::GoParent);
                                    close_ctx = true;
                                }
                                if m.button("Jump to Workspace Root").clicked() {
                                    pending_actions.push(Action::GoRoot);
                                    close_ctx = true;
                                }
                                if m.button("Center & Reset Pan / Zoom (0)").clicked() {
                                    pending_actions.push(Action::CenterResetView);
                                    close_ctx = true;
                                }
                                m.separator();
                                m.label(
                                    egui::RichText::new("3D VIEW MODE")
                                        .monospace()
                                        .size(8.8)
                                        .color(c32(148, 163, 184, 230)),
                                );
                                m.horizontal(|vr| {
                                    vr.spacing_mut().item_spacing = egui::vec2(3.0, 2.0);
                                    for (mode, lbl) in [
                                        (crate::scene::VoxelOverlayMode::Standard, "Std"),
                                        (crate::scene::VoxelOverlayMode::Git, "Git"),
                                        (crate::scene::VoxelOverlayMode::Size, "Size"),
                                        (crate::scene::VoxelOverlayMode::Heat, "Heat"),
                                    ] {
                                        if vr
                                            .selectable_label(state.overlay_mode == mode, lbl)
                                            .clicked()
                                        {
                                            state.set_overlay_mode(mode);
                                            close_ctx = true;
                                        }
                                    }
                                });
                                m.separator();
                                if m.button("↻ Rescan Disk (F5)").clicked() {
                                    pending_actions.push(Action::RescanDisk);
                                    close_ctx = true;
                                }
                                let swap_lbl = match state.pan_mouse_button {
                                    crate::settings::PanMouseButton::Right => {
                                        "Swap Pan → Middle Mouse"
                                    }
                                    _ => "Swap Pan → Right Mouse",
                                };
                                if m.button(swap_lbl).clicked() {
                                    state.pan_mouse_button = match state.pan_mouse_button {
                                        crate::settings::PanMouseButton::Right => {
                                            crate::settings::PanMouseButton::Middle
                                        }
                                        _ => crate::settings::PanMouseButton::Right,
                                    };
                                    state.status_toast = Some((
                                        format!(
                                            "Pan: {} · 3D Menu: {}",
                                            state.pan_mouse_button.pan_short_label(),
                                            state.pan_mouse_button.context_menu_short_label()
                                        ),
                                        now,
                                        false,
                                    ));
                                    close_ctx = true;
                                }
                            }
                        }
                    });
            });
        // Close menu if user clicks anywhere outside the menu rect
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .map_or(false, |p| !menu_resp.response.rect.contains(p))
        });
        if close_ctx || clicked_outside {
            state.viewport_context_menu = None;
        }
    }

    if render_callouts_and_telemetry_console(
        ctx,
        &mut state,
        &mut ui,
        modal_open,
        now,
        &mut pending_nav,
        &mut pending_set_root,
    ) {
        pointer_in_left_drawer = true;
    }
    /* ---------------- 7. MODALS (Set Root by Path, Drive Warning, Hotkey Station, Virtual Folders, Help, About) ---------------- */
    if let Some((new_root, confirmed)) = render_modals(
        ctx,
        &platform,
        &agent_bridge,
        &mut ui,
        &mut state,
        &mut hotkeys,
        &current_root_path,
        &fs_cmd,
        now,
    ) {
        if confirmed {
            apply_new_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now, true);
        } else {
            pending_set_root = Some(new_root);
        }
    }
    // Sync custom 3D voxel badges for scene projection
    state.active_custom_voxel_badges.clear();
    for b in &ui.widgets.voxel_badges {
        let p = PathBuf::from(&b.path);
        let norm = normalize_path_cmp(&p);
        if let Some(nid) = tree
            .nodes
            .iter()
            .find(|n| normalize_path_cmp(&n.full_path) == norm)
            .map(|n| n.id)
        {
            state
                .active_custom_voxel_badges
                .push((nid, b.id.clone(), b.label.clone(), b.rgb));
        }
    }
    render_widget_library_modal(ctx, &platform, &agent_bridge, &mut ui);
    render_custom_widget_overlays_and_voxel_badges(
        ctx,
        &platform,
        &agent_bridge,
        &state,
        &mut ui,
        &tree,
        active_node,
        now,
    );

    // Apply deferred actions cleanly
    for act in pending_actions {
        execute_action(
            act,
            &platform,
            &agent_bridge,
            &mut state,
            &mut ui,
            &mut tex_cache,
            &mut images,
            &fs_cmd,
            now,
        );
    }
    if let Some(above_parent) = state.pending_above_root_jump.take() {
        pending_set_root = Some(above_parent);
    }
    if let Some(new_root) = pending_set_root {
        request_set_root(new_root, &platform, &mut ui, &mut state, &fs_cmd, now);
    }
    // Debounced auto-save for Workspace Layout (panel open states, widget visibility, panel widths)
    let cur_layout = ui.current_layout_with_world(&state);
    if cur_layout != ui.last_persisted_layout {
        if let Some(since) = ui.layout_dirty_since {
            if (now - since) >= 0.9 && !ctx.input(|i| i.pointer.any_down()) {
                ui.last_persisted_layout = cur_layout;
                ui.layout_dirty_since = None;
                ui.persist_full_state(&platform.0.config_dir(), &state);
            }
        } else {
            ui.layout_dirty_since = Some(now);
        }
    } else {
        ui.layout_dirty_since = None;
    }
    if pending_flip {
        state.trigger_flip();
    }
    if let Some(id) = pending_nav {
        state.navigate_to(id);
    }
    if let Some(id) = pending_jump_instant {
        state.set_active_immediate(id);
    }

    // Apply Multi-Workspace Tab actions (instant cached switching, opening new tabs, closing tabs)
    if let Some(new_tab_root) = open_in_new_tab_path {
        ui.snapshot_active_workspace_tab(&state);
        if let Some(existing_idx) = ui.workspace_tabs.iter().position(|t| {
            t.root_path
                .as_os_str()
                .eq_ignore_ascii_case(new_tab_root.as_os_str())
        }) {
            tab_switch_idx = Some(existing_idx);
        } else {
            if ui.workspace_tabs.len() >= 8 {
                ui.workspace_tabs.remove(0);
            }
            ui.workspace_tabs
                .push(WorkspaceTab::from_root(new_tab_root.clone()));
            ui.active_workspace_tab = ui.workspace_tabs.len() - 1;
            request_set_root(new_tab_root, &platform, &mut ui, &mut state, &fs_cmd, now);
        }
    }
    if let Some((idx, cur_p)) = tab_retarget_browse {
        if !ui.browse_in_progress {
            ui.browse_in_progress = true;
            ui.browse_for_tab_idx = Some(idx);
            ui.browse_for_new_tab = false;
            ui.browse_for_onboarding = false;
            ui.browse_for_cache_dir = false;
            platform.0.spawn_folder_picker(cur_p, ui.browse_tx.clone());
        }
    }
    if let Some((idx, cur_p)) = tab_retarget_path {
        if idx < ui.workspace_tabs.len() {
            ui.active_workspace_tab = idx;
        }
        ui.set_root_input = cur_p.to_string_lossy().to_string();
        ui.show_set_root_modal = true;
    }
    if let Some(keep_idx) = tab_close_others_idx {
        if keep_idx < ui.workspace_tabs.len() {
            let kept = ui.workspace_tabs[keep_idx].clone();
            let was_active = keep_idx == ui.active_workspace_tab;
            ui.workspace_tabs = vec![kept];
            ui.active_workspace_tab = 0;
            if !was_active {
                tab_switch_idx = Some(0);
            }
            let cdir = platform.0.config_dir();
            ui.persist_full_state(&cdir, &state);
        }
    }
    if let Some(close_idx) = tab_close_idx {
        if close_idx < ui.workspace_tabs.len() && ui.workspace_tabs.len() > 1 {
            let closing_active = close_idx == ui.active_workspace_tab;
            ui.workspace_tabs.remove(close_idx);
            if closing_active {
                let next_idx = close_idx.min(ui.workspace_tabs.len() - 1);
                tab_switch_idx = Some(next_idx);
            } else if close_idx < ui.active_workspace_tab {
                ui.active_workspace_tab -= 1;
            }
            let cdir = platform.0.config_dir();
            ui.persist_full_state(&cdir, &state);
        }
    }
    if let Some(switch_idx) = tab_switch_idx {
        if switch_idx < ui.workspace_tabs.len() {
            ui.snapshot_active_workspace_tab(&state);
            ui.active_workspace_tab = switch_idx;
            let (target_root, cached_tree, saved_id, saved_rel) = {
                let t = &ui.workspace_tabs[switch_idx];
                (
                    t.root_path.clone(),
                    t.tree.clone(),
                    t.active_id,
                    t.active_rel_path.clone(),
                )
            };
            if let Some(arc_tree) = cached_tree {
                let cloned = (*arc_tree).clone();
                let clamped_id = saved_id.min(cloned.nodes.len().saturating_sub(1));
                state.tree = Some(cloned);
                state.active_id = clamped_id;
                state.active_rel_path = saved_rel;
                state.needs_rebuild = true;
                state.clear_search_highlights();
                ui.git_cache_folder.clear();
                ui.git_folder_commits_cache.0.clear();
                ui.cached_files_folder.clear();
                let _ = fs_cmd.0.send(WatcherCommand::SetRoot {
                    root_path: target_root.clone(),
                    include_system: state.include_system,
                    include_symlinks: state.include_symlinks,
                });
                let cdir = platform.0.config_dir();
                ui.persist_full_state(&cdir, &state);
                state.status_toast = Some((
                    format!("Switched workspace tab: {}", target_root.display()),
                    now,
                    false,
                ));
            } else {
                request_set_root(target_root, &platform, &mut ui, &mut state, &fs_cmd, now);
            }
        }
    }

    // Re-sample pointer ownership AFTER all panels, side drawers, widgets, and modals have laid out
    // so wheel scrolling and clicks over any UI panel never bleed through into the 3D scene!
    state.ui_wants_pointer = pointer_in_left_drawer
        || pointer_in_right_drawer
        || ctx.is_pointer_over_area()
        || ctx.wants_pointer_input()
        || ctx.is_using_pointer();
    state.ui_blocks_pan = modal_open
        || pointer_in_left_drawer
        || pointer_in_right_drawer
        || ctx.wants_pointer_input()
        || ctx.is_using_pointer();
    state.ui_wants_keyboard = ctx.wants_keyboard_input();
}

fn json_esc_ui(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_str_arr(items: &[String]) -> String {
    let inner: Vec<String> = items
        .iter()
        .map(|s| format!("\"{}\"", json_esc_ui(s)))
        .collect();
    format!("[{}]", inner.join(","))
}

fn build_full_settings_snapshot_json(ui: &UiState, state: &VoxelWorldState) -> String {
    let root_s = state
        .tree
        .as_ref()
        .map(|t| t.root_path.to_string_lossy().to_string())
        .unwrap_or_default();
    let pins: Vec<String> = ui
        .pinned_folders
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    let tabs: Vec<String> = ui
        .workspace_tabs
        .iter()
        .map(|t| t.root_path.to_string_lossy().to_string())
        .collect();
    let rwo: Vec<String> = ui
        .right_widget_order
        .iter()
        .map(|k| k.as_str().to_string())
        .collect();
    let cache_dir_s = ui
        .cache_dir
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let bd = &ui.widgets.backdrop;
    let wp_s = bd
        .wallpaper_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let drawer_tab_s = match ui.drawer_tab {
        DrawerTab::Files => "files",
        DrawerTab::Search => "search",
        DrawerTab::Git => "git",
        DrawerTab::Terminal => "terminal",
        DrawerTab::Create => "create",
        DrawerTab::Specs => "specs",
        DrawerTab::AiHub => "ai",
        DrawerTab::RustyFiles => "rustyfiles",
        DrawerTab::Markdown => "markdown",
        DrawerTab::Vault => "vault",
    };

    format!(
        "{{\"permissions\":{{\"agent_full_control\":{},\"agent_widget_install\":{}}},\"root_path\":\"{}\",\"pinned_folders\":{},\"workspace_tabs\":{},\"cache_enabled\":{},\"cache_dir\":\"{}\",\"cache_exit_policy\":\"{}\",\"right_widget_order\":{},\"follow_ai_camera\":{},\"follow_ai_searches\":{},\"auto_turn_face\":{},\"lan_bridge_enabled\":{},\"drawer_open\":{},\"drawer_tab\":\"{}\",\"right_panel_open\":{},\"show_telemetry_terminal\":{},\"show_legend\":{},\"show_controls_widget\":{},\"show_notifications\":{},\"minimap_pinned\":{},\"left_panel_width\":{:.0},\"right_panel_width\":{:.0},\"include_system\":{},\"include_symlinks\":{},\"direct_only\":{},\"editor_follow_agent\":{},\"editor_highlight_changes\":{},\"match_rf_accent\":{},\"prefer_rustyfiles_fm\":{},\"auto_check_updates\":{},\"pan_mouse_button\":\"{}\",\"pan_hold_key\":\"{}\",\"view_mode\":\"{}\",\"follow_rustyfiles\":{},\"sync_vexpl_to_rf\":{},\"follow_rf_auto_root\":{},\"backdrop\":{{\"mode\":\"{}\",\"grid_visible\":{},\"grid_color\":\"#{:02x}{:02x}{:02x}\",\"grid_opacity\":{:.3},\"grid_spacing\":{:.3},\"grid_thickness\":{:.4},\"bg_color\":\"#{:02x}{:02x}{:02x}\",\"wallpaper_path\":\"{}\",\"wallpaper_fit\":\"{}\",\"wallpaper_dim\":{:.3},\"wallpaper_grid_overlay\":{},\"wallpaper_parallax\":{}}}}}",
        ui.agent_full_control,
        ui.agent_widget_install,
        json_esc_ui(&root_s),
        json_str_arr(&pins),
        json_str_arr(&tabs),
        ui.cache_enabled,
        json_esc_ui(&cache_dir_s),
        ui.cache_exit_policy.as_str(),
        json_str_arr(&rwo),
        state.follow_ai_camera,
        state.follow_ai_searches,
        state.auto_turn_face,
        ui.lan_bridge_enabled,
        ui.drawer_open,
        drawer_tab_s,
        ui.right_panel_open,
        ui.show_telemetry_terminal,
        ui.show_legend,
        ui.show_controls_widget,
        ui.show_notifications,
        ui.minimap_pinned,
        ui.left_panel_width,
        ui.right_panel_width,
        state.include_system,
        state.include_symlinks,
        state.direct_only,
        ui.editor_follow_agent,
        ui.editor_highlight_changes,
        ui.match_rf_accent,
        ui.prefer_rustyfiles_fm,
        ui.auto_check_updates,
        state.pan_mouse_button.as_str(),
        state.pan_hold_key.as_str(),
        state.overlay_mode.short_label().to_ascii_lowercase(),
        ui.follow_rustyfiles,
        ui.sync_vexpl_to_rf,
        ui.follow_rf_auto_root,
        bd.mode.as_str(),
        bd.grid_visible,
        bd.grid_color[0],
        bd.grid_color[1],
        bd.grid_color[2],
        bd.grid_opacity,
        bd.grid_spacing,
        bd.grid_thickness,
        bd.bg_color[0],
        bd.bg_color[1],
        bd.bg_color[2],
        json_esc_ui(&wp_s),
        bd.wallpaper_fit.as_str(),
        bd.wallpaper_dim,
        bd.wallpaper_grid_overlay,
        bd.wallpaper_parallax,
    )
}


