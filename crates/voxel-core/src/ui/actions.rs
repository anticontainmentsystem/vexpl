use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn execute_action(
    action: Action,
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    tex_cache: &mut VoxelTextureCache,
    images: &mut Assets<Image>,
    fs_cmd: &FsCommandSender,
    now: f64,
) {
    let current_root = state
        .tree
        .as_ref()
        .map(|t| t.root_path.clone())
        .unwrap_or_else(|| platform.0.default_root());

    let active_info = state.tree.as_ref().map(|tree| {
        let aid = state.active_id.min(tree.nodes.len() - 1);
        (aid, tree.node(aid).clone(), tree.root_id, tree.siblings(aid))
    });

    match action {
        // ---- GO ----
        Action::GoRoot => {
            if let Some((_, _, root_id, _)) = active_info {
                state.set_active_immediate(root_id);
            }
        }
        Action::GoParent => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, _)) = active_info {
                    if let Some(pid) = node.parent {
                        state.navigate_to(pid);
                    }
                }
            }
        }
        Action::GoFirstChild => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, _)) = active_info {
                    if let Some(&cid) = node.children.first() {
                        state.navigate_to(cid);
                    }
                }
            }
        }
        Action::GoPrevSibling => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, sibs)) = active_info {
                    if let Some(&prev) = node.sibling_index.checked_sub(1).and_then(|i| sibs.get(i))
                    {
                        state.navigate_to(prev);
                    }
                }
            }
        }
        Action::GoNextSibling => {
            if state.pipe_travel.is_none() {
                if let Some((_, node, _, sibs)) = active_info {
                    if let Some(&next) = sibs.get(node.sibling_index + 1) {
                        state.navigate_to(next);
                    }
                }
            }
        }
        Action::GoBack => state.go_history_back(),
        Action::GoForward => state.go_history_forward(),

        // ---- VOXEL & FACES ----
        Action::FlipFrontBack => state.trigger_flip(),
        Action::SnapFaceFront => state.snap_to_face(FaceKind::Front, 0.28),
        Action::SnapFaceBack => state.snap_to_face(FaceKind::Back, 0.28),
        Action::SnapFaceTop => state.snap_to_face(FaceKind::Top, 0.28),
        Action::SnapFaceBottom => state.snap_to_face(FaceKind::Bottom, 0.28),
        Action::SnapFaceLeft => state.snap_to_face(FaceKind::Left, 0.28),
        Action::SnapFaceRight => state.snap_to_face(FaceKind::Right, 0.28),

        // ---- FILE ----
        Action::NewFile => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Create;
            ui.new_file_in_parent = false;
            state.snap_to_face(FaceKind::Left, 0.24);
        }
        Action::NewSiblingFolder => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Create;
            state.snap_to_face(FaceKind::Left, 0.24);
        }
        Action::NewChildFolder => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Create;
            state.snap_to_face(FaceKind::Left, 0.24);
        }
        Action::PreviewDirectLook => {
            if let Some((_, node, _, _)) = active_info {
                let paths: Vec<PathBuf> = if !ui.selected_files.is_empty() {
                    ui.selected_files
                        .iter()
                        .take(2)
                        .map(|n| node.full_path.join(n))
                        .collect()
                } else if let Some(first) = ui.direct_files.first() {
                    vec![node.full_path.join(&first.name)]
                } else {
                    Vec::new()
                };
                if !paths.is_empty() {
                    if let Err(err) = platform.0.preview_in_directlook(&paths) {
                        state.status_toast = Some((err, now, true));
                    }
                } else {
                    state.status_toast = Some((
                        "Select a file in the Left Files panel to preview with DirectLook".into(),
                        now,
                        false,
                    ));
                }
            }
        }
        Action::ToggleFollowRustyFiles => {
            if ui.rustyfiles_exe.is_some() {
                let next = !(ui.follow_rustyfiles && ui.sync_vexpl_to_rf);
                ui.follow_rustyfiles = next;
                ui.sync_vexpl_to_rf = next;
                if next {
                    ui.last_rf_seen_path = None;
                    ui.last_rf_poll_time = -10.0;
                    if let Some((_, ref node, _, _)) = active_info {
                        ui.last_vexpl_synced_path = Some(node.full_path.clone());
                    }
                    ui.pending_vexpl_push = None;
                }
                let msg = if next {
                    "Two-Way Sync enabled (VEXPL ↔ RustyFiles)"
                } else {
                    "Two-Way RustyFiles sync paused"
                };
                state.status_toast = Some((msg.into(), now, false));
            } else {
                state.status_toast = Some((
                    "Install optional RustyFiles to enable Two-Way Live Sync".into(),
                    now,
                    false,
                ));
            }
        }
        Action::SetRootBrowse => {
            ui.browse_in_progress = true;
            platform.0.spawn_folder_picker(current_root, ui.browse_tx.clone());
        }
        Action::SetRootByPath => {
            ui.set_root_input = current_root.to_string_lossy().to_string();
            ui.show_set_root_modal = true;
        }
        Action::PromoteCurrentToRoot => {
            if let Some((_, node, _, _)) = active_info {
                if node.parent.is_some() {
                    request_set_root(node.full_path, platform, ui, state, fs_cmd, now);
                }
            }
        }
        Action::OpenInExplorer => {
            let path = active_info
                .map(|(_, n, _, _)| n.full_path)
                .unwrap_or(current_root);
            if ui.rustyfiles_exe.is_some() {
                match platform.0.open_in_rustyfiles(&path) {
                    Ok(_) => {
                        state.status_toast = Some((
                            format!("Opened in RustyFiles: {}", path.display()),
                            now,
                            false,
                        ));
                    }
                    Err(_) => {
                        platform.0.open_in_file_manager(&path);
                    }
                }
            } else {
                platform.0.open_in_file_manager(&path);
            }
        }
        Action::OpenInSystemManager => {
            let path = active_info
                .map(|(_, n, _, _)| n.full_path)
                .unwrap_or(current_root);
            if ui.prefer_rustyfiles_fm && ui.rustyfiles_exe.is_some() {
                if platform.0.open_in_rustyfiles(&path).is_err() {
                    platform.0.open_in_file_manager(&path);
                }
            } else {
                platform.0.open_in_file_manager(&path);
            }
        }
        Action::RescanDisk => {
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
        Action::OpenVirtualFolders => {
            if platform.0.supports_virtual_folders() {
                ui.vfs_mounts_cache = platform.0.list_virtual_mounts();
                ui.show_virtual_folders_modal = !ui.show_virtual_folders_modal;
            } else {
                state.status_toast = Some((
                    "Virtual folders / MCP mounts are not supported on this platform".into(),
                    now,
                    false,
                ));
            }
        }

        // ---- EDIT ----
        Action::FocusSearch => {
            ui.request_focus_search = true;
        }
        Action::OpenSearchPanel => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Search;
            ui.request_focus_search_panel = true;
        }
        Action::NextSearchHit => {
            super::search_panel::step_search_hit(state, ui, true, now);
        }
        Action::PrevSearchHit => {
            super::search_panel::step_search_hit(state, ui, false, now);
        }
        Action::CopyFolderPath => {
            if let Some((_, node, _, _)) = active_info {
                let p = node.full_path.to_string_lossy().to_string();
                platform.0.copy_to_clipboard(&p);
                state.status_toast = Some((format!("Copied path: {p}"), now, false));
            }
        }
        Action::CopyFolderName => {
            if let Some((_, node, _, _)) = active_info {
                platform.0.copy_to_clipboard(&node.name);
                state.status_toast = Some((format!("Copied name: {}", node.name), now, false));
            }
        }
        Action::CopyFolderSummary => {
            if let Some((_, node, _, _)) = active_info {
                let summary = format!(
                    "{} | Path: {} | Total Size: {} (Direct: {}) | Files: {} ({} direct) | Subfolders: {} ({} total)",
                    node.name,
                    node.full_path.display(),
                    format_bytes(node.total_bytes),
                    format_bytes(node.direct_bytes),
                    format_number(node.total_file_count),
                    format_number(node.direct_file_count),
                    node.children.len(),
                    node.total_dir_count
                );
                platform.0.copy_to_clipboard(&summary);
                state.status_toast = Some(("Copied folder specs summary".into(), now, false));
            }
        }
        Action::ClearFilters => {
            ui.search_query.clear();
            ui.search_results = crate::search::SearchResults::default();
            ui.search_last_executed_key.clear();
            state.clear_search_highlights();
            ui.file_filter.clear();
            ui.selected_category = None;
            ui.highlight_file = None;
            state.status_toast = Some(("Cleared search & file filters".into(), now, false));
        }

        // ---- VIEW ----
        Action::ToggleFilesDrawer => {
            ui.drawer_open = !ui.drawer_open;
        }
        Action::InspectSpecsTab => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Specs;
        }
        Action::ToggleSubtreeDirect => {
            state.direct_only = !state.direct_only;
            tex_cache.clear(images);
            state.needs_rebuild = true;
        }
        Action::ToggleSystemDirs => {
            state.include_system = !state.include_system;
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
        Action::ToggleSymlinks => {
            state.include_symlinks = !state.include_symlinks;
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
        Action::ToggleMinimapPin => {
            ui.minimap_pinned = !ui.minimap_pinned;
        }
        Action::ToggleLegend => {
            ui.show_legend = !ui.show_legend;
        }
        Action::ZoomIn => {
            state.target_camera_z = (state.target_camera_z - 2.2).max(MIN_CAMERA_Z);
        }
        Action::ZoomOut => {
            state.target_camera_z = (state.target_camera_z + 2.2).min(MAX_CAMERA_Z);
        }
        Action::CenterResetView => {
            state.target_camera_z = DEFAULT_CAMERA_Z;
            state.target_camera_pan = Vec2::ZERO;
        }

        // ---- TERMINAL ----
        Action::OpenPowerShell => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Primary, false);
            state.status_toast = Some((format!("Opened terminal in {}", dir.display()), now, false));
        }
        Action::OpenPowerShellAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Primary, true);
            state.status_toast = Some((format!("Launching Admin terminal in {}", dir.display()), now, false));
        }
        Action::OpenCmd => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Secondary, false);
            state.status_toast = Some((format!("Opened shell in {}", dir.display()), now, false));
        }
        Action::OpenCmdAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Secondary, true);
            state.status_toast = Some((format!("Launching Admin shell in {}", dir.display()), now, false));
        }
        Action::OpenWindowsTerminal => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Modern, false);
            state.status_toast = Some((format!("Opened terminal in {}", dir.display()), now, false));
        }
        Action::OpenWindowsTerminalAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            platform.0.open_terminal(&dir, TerminalKind::Modern, true);
            state.status_toast = Some((format!("Launching Admin terminal in {}", dir.display()), now, false));
        }
        Action::OpenInalterm => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            match platform.0.open_inalterm(&dir, false) {
                Ok(_) => {
                    state.status_toast =
                        Some((format!("Opened Inalterm in {}", dir.display()), now, false));
                }
                Err(err) => state.status_toast = Some((err, now, true)),
            }
        }
        Action::OpenInaltermAdmin => {
            let dir = active_info.map(|(_, n, _, _)| n.full_path).unwrap_or(current_root);
            match platform.0.open_inalterm(&dir, true) {
                Ok(_) => {
                    state.status_toast = Some((
                        format!("Launching Admin Inalterm in {}", dir.display()),
                        now,
                        false,
                    ));
                }
                Err(err) => state.status_toast = Some((err, now, true)),
            }
        }
        Action::OpenPowerShellRoot => {
            platform.0.open_terminal(&current_root, TerminalKind::Primary, false);
            state.status_toast = Some((format!("Opened terminal in {}", current_root.display()), now, false));
        }
        Action::OpenPowerShellRootAdmin => {
            platform.0.open_terminal(&current_root, TerminalKind::Primary, true);
            state.status_toast = Some((format!("Launching Admin terminal in {}", current_root.display()), now, false));
        }

        // ---- AI, WATCHDOG & TOOLS ----
        Action::ToggleFollowAiCamera => {
            state.follow_ai_camera = !state.follow_ai_camera;
            ui.persist_live_toggles(
                &platform.0.config_dir(),
                state.follow_ai_camera,
                state.follow_ai_searches,
                state.auto_turn_face,
            );
            state.status_toast = Some((
                if state.follow_ai_camera {
                    "Follow AI Camera: ON (rides pipes to live activity)".into()
                } else {
                    "Follow AI Camera: OFF".into()
                },
                now,
                false,
            ));
        }
        Action::ToggleFollowAiSearches => {
            state.follow_ai_searches = !state.follow_ai_searches;
            ui.persist_live_toggles(
                &platform.0.config_dir(),
                state.follow_ai_camera,
                state.follow_ai_searches,
                state.auto_turn_face,
            );
            state.status_toast = Some((
                if state.follow_ai_searches {
                    "Follow AI Searches: ON (camera tracks agent searches)".into()
                } else {
                    "Follow AI Searches: OFF (highlights only, camera steady)".into()
                },
                now,
                false,
            ));
        }
        Action::ToggleAutoTurnFace => {
            state.auto_turn_face = !state.auto_turn_face;
            ui.persist_live_toggles(
                &platform.0.config_dir(),
                state.follow_ai_camera,
                state.follow_ai_searches,
                state.auto_turn_face,
            );
            state.status_toast = Some((
                if state.auto_turn_face {
                    "↻ Auto-Turn Voxel Face: ON".into()
                } else {
                    "↻ Auto-Turn Voxel Face: OFF".into()
                },
                now,
                false,
            ));
        }
        Action::ToggleTelemetryConsole => {
            ui.show_telemetry_terminal = !ui.show_telemetry_terminal;
        }
        Action::OpenWatchdogManager => {
            ui.show_watchdog_manager = !ui.show_watchdog_manager;
        }
        Action::OpenCacheManager => {
            if ui.show_cache_manager {
                ui.show_cache_manager = false;
            } else {
                let cfg_dir = platform.0.config_dir();
                ui.cache_dir_input = ui
                    .effective_cache_dir(&cfg_dir)
                    .to_string_lossy()
                    .to_string();
                ui.refresh_cache_entries(&cfg_dir);
                ui.cache_confirm_clear_all = false;
                ui.show_cache_manager = true;
            }
        }
        Action::OpenAiMcpTab => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::AiHub;
        }
        Action::OpenMarkdownStudio => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Markdown;
        }
        Action::OpenSecretsVault => {
            ui.drawer_open = true;
            ui.drawer_tab = DrawerTab::Vault;
        }
        Action::ToggleRightWidgetsPanel => {
            ui.right_panel_open = !ui.right_panel_open;
        }
        Action::RevertLastGoodSettings => {
            revert_settings_live(platform, agent_bridge, state, ui, fs_cmd, now);
        }
        Action::FactoryResetVexpl => {
            ui.factory_reset_wipe_vault = false;
            ui.show_factory_reset_modal = true;
        }

        // ---- HELP ----
        Action::OpenHotkeyStation => {
            ui.show_hotkey_station = !ui.show_hotkey_station;
        }
        Action::OpenHelpControls => {
            ui.show_help_controls = !ui.show_help_controls;
        }
    }
}

/// Restores the single-slot previous settings (`vexpl.conf.prev`) and applies them live in-app.
pub(super) fn revert_settings_live(
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    fs_cmd: &FsCommandSender,
    now: f64,
) {
    let cfg_dir = platform.0.config_dir();
    match AppSettings::revert_to_last_good(&cfg_dir) {
        Ok(restored) => {
            let scan_changed = state.include_system != restored.layout.include_system
                || state.include_symlinks != restored.layout.include_symlinks;
            state.follow_ai_camera = restored.follow_ai_camera;
            state.follow_ai_searches = restored.follow_ai_searches;
            state.auto_turn_face = restored.auto_turn_face;
            state.include_system = restored.layout.include_system;
            state.include_symlinks = restored.layout.include_symlinks;
            state.pan_mouse_button = restored.layout.pan_mouse_button;
            state.pan_hold_key = restored.layout.pan_hold_key;
            if state.direct_only != restored.layout.direct_only {
                state.direct_only = restored.layout.direct_only;
                state.needs_rebuild = true;
            }

            ui.drawer_open = restored.layout.drawer_open;
            ui.right_panel_open = restored.layout.right_panel_open;
            ui.show_telemetry_terminal = restored.layout.show_telemetry_terminal;
            ui.show_legend = restored.layout.show_legend;
            ui.show_controls_widget = restored.layout.show_controls_widget;
            ui.show_notifications = restored.layout.show_notifications;
            ui.minimap_pinned = restored.layout.minimap_pinned;
            ui.left_panel_width = restored.layout.left_panel_width;
            ui.right_panel_width = restored.layout.right_panel_width;
            ui.editor_follow_agent = restored.layout.editor_follow_agent;
            ui.editor_highlight_changes = restored.layout.editor_highlight_changes;
            ui.auto_check_updates = restored.layout.auto_check_updates;
            if ui.match_rf_accent != restored.layout.match_rf_accent {
                ui.match_rf_accent = restored.layout.match_rf_accent;
                ui.style_applied = false;
            }
            ui.right_widget_order = restored.right_widget_order;
            ui.recent_roots = restored.recent_roots;
            ui.pinned_folders = restored.pinned_folders;
            ui.workspace_tabs = restored
                .workspace_tabs
                .into_iter()
                .take(8)
                .map(WorkspaceTab::from_root)
                .collect();
            ui.active_workspace_tab = 0;
            ui.lan_bridge_enabled = restored.lan_bridge_enabled;
            ui.lan_bridge_token = restored.lan_bridge_token;
            // Sync live LAN TCP listener immediately to match reverted settings!
            if ui.lan_bridge_enabled && !ui.lan_bridge_token.trim().is_empty() {
                if let Err(err) = agent_bridge
                    .0
                    .set_lan_bridge(true, &ui.lan_bridge_token)
                {
                    ui.lan_bridge_enabled = false;
                    ui.push_notification(format!("LAN bridge restore warning: {err}"), true);
                }
            } else {
                let _ = agent_bridge.0.set_lan_bridge(false, "");
            }
            ui.cache_enabled = restored.cache_enabled;
            ui.cache_dir = restored.cache_dir;
            ui.cache_exit_policy = restored.cache_exit_policy;

            // Also reload reverted backdrop & optional widget library state live (preserving LiveApi widgets)
            let live_api_widgets: Vec<_> = ui
                .widgets
                .custom_widgets
                .iter()
                .filter(|w| matches!(w.source, crate::widgets::CustomWidgetSource::LiveApi))
                .cloned()
                .collect();
            let prev_rev = ui.widgets.backdrop.revision;
            ui.widgets = crate::widgets::WidgetRegistry::load_all(&cfg_dir);
            ui.widgets.backdrop.revision = prev_rev.wrapping_add(1).max(1);
            for lw in live_api_widgets {
                ui.widgets.upsert_live_widget(lw, &cfg_dir);
            }
            ui.widget_wallpaper_input = ui
                .widgets
                .backdrop
                .wallpaper_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();

            ui.last_persisted_layout = ui.current_layout_with_world(state);
            ui.layout_dirty_since = None;

            if scan_changed {
                state.is_scanning = true;
                let _ = fs_cmd.0.send(WatcherCommand::Rescan {
                    include_system: state.include_system,
                    include_symlinks: state.include_symlinks,
                });
            }
            let msg = "↺ Reverted to Last Good Settings (vexpl.conf.prev)".to_string();
            ui.push_notification(msg.clone(), false);
            state.status_toast = Some((msg, now, false));
        }
        Err(err) => {
            state.status_toast = Some((err, now, true));
        }
    }
}

/// Executes Factory Reset cleanly on disk + resets live in-memory state back to clean defaults.
pub(super) fn perform_factory_reset_live(
    platform: &PlatformHandle,
    agent_bridge: &crate::AgentBridgeResource,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    hotkeys: &mut HotkeyStore,
    also_wipe_vault: bool,
    now: f64,
) {
    let cfg_dir = platform.0.config_dir();
    match AppSettings::factory_reset(&cfg_dir, also_wipe_vault) {
        Ok(msg) => {
            let def = AppSettings::default();
            state.follow_ai_camera = def.follow_ai_camera;
            state.follow_ai_searches = def.follow_ai_searches;
            state.auto_turn_face = def.auto_turn_face;
            state.include_system = def.layout.include_system;
            state.include_symlinks = def.layout.include_symlinks;
            state.direct_only = def.layout.direct_only;
            state.pan_mouse_button = def.layout.pan_mouse_button;
            state.pan_hold_key = def.layout.pan_hold_key;
            state.watchdog = crate::watchdog::WatchdogEngine::default();
            state.tree = None;
            state.is_scanning = false;
            state.needs_rebuild = true;

            hotkeys.reset_all_to_defaults(false);

            ui.drawer_open = def.layout.drawer_open;
            ui.right_panel_open = def.layout.right_panel_open;
            ui.show_telemetry_terminal = def.layout.show_telemetry_terminal;
            ui.show_legend = def.layout.show_legend;
            ui.show_controls_widget = def.layout.show_controls_widget;
            ui.show_notifications = def.layout.show_notifications;
            ui.minimap_pinned = def.layout.minimap_pinned;
            ui.left_panel_width = def.layout.left_panel_width;
            ui.right_panel_width = def.layout.right_panel_width;
            ui.editor_highlight_changes = def.layout.editor_highlight_changes;
            ui.editor_follow_agent = def.layout.editor_follow_agent;
            ui.auto_check_updates = def.layout.auto_check_updates;
            ui.match_rf_accent = def.layout.match_rf_accent;
            ui.style_applied = false;
            ui.right_widget_order = def.right_widget_order;
            ui.cache_enabled = false;
            ui.cache_dir = None;
            ui.cache_exit_policy = CacheExitPolicy::Ask;
            ui.recent_roots.clear();
            ui.pinned_folders.clear();
            ui.workspace_tabs.clear();
            ui.active_workspace_tab = 0;
            ui.lan_bridge_enabled = false;
            ui.lan_bridge_token.clear();
            let _ = agent_bridge.0.set_lan_bridge(false, "");
            ui.registered_agents.clear();
            ui.custom_ext_rules.clear();
            ui.widgets.installed_optional.clear();
            ui.widgets.hidden_optional.clear();
            ui.widgets.custom_widgets.clear();
            ui.widgets.voxel_badges.clear();
            ui.widgets.pinned_commands.clear();
            ui.widgets.backdrop.reset_to_default();
            ui.widgets.wallpaper_validation = None;
            ui.widget_wallpaper_input.clear();
            state.active_custom_voxel_badges.clear();
            state.projected_custom_badges.clear();
            if also_wipe_vault {
                ui.vault_entries.clear();
            }
            ui.show_factory_reset_modal = false;
            ui.show_startup_recovery_modal = false;
            ui.factory_reset_wipe_vault = false;
            ui.show_onboarding = true;
            ui.onboarding_path_input = platform.0.default_root().to_string_lossy().to_string();
            ui.last_persisted_layout = ui.current_layout_with_world(state);
            ui.layout_dirty_since = None;
            ui.persistent_notice = Some((msg.clone(), false));
            state.status_toast = Some((msg, now, false));
        }
        Err(err) => {
            state.status_toast = Some((err, now, true));
        }
    }
}

pub(super) fn render_toasts_and_notices(
    ctx: &egui::Context,
    state: &mut VoxelWorldState,
    ui: &mut UiState,
    now: f64,
) {
    let mut y_offset = 82.0_f32;

    // Persistent dismissible notice banner (e.g. RustyFiles integration / context menu result)
    if let Some((msg, is_err)) = ui.persistent_notice.clone() {
        let mut dismissed = false;
        egui::Area::new(egui::Id::new("persistent_notice_banner"))
            .anchor(egui::Align2::CENTER_TOP, [0.0, y_offset])
            .interactable(true)
            .order(egui::Order::Foreground)
            .show(ctx, |area| {
                egui::Frame::window(area.style())
                    .fill(if is_err {
                        c32(69, 10, 10, 246)
                    } else {
                        c32(10, 28, 44, 246)
                    })
                    .stroke(egui::Stroke::new(
                        1.4_f32,
                        if is_err {
                            c32(248, 113, 113, 220)
                        } else {
                            c32(52, 211, 153, 210)
                        },
                    ))
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(area, |box_ui| {
                        box_ui.set_max_width(600.0);
                        box_ui.horizontal(|h| {
                            h.label(
                                egui::RichText::new(if is_err { "[!]" } else { "OK" })
                                    .size(14.0),
                            );
                            h.add(
                                egui::Label::new(
                                    egui::RichText::new(&msg)
                                        .size(12.0)
                                        .color(c32(241, 245, 249, 255)),
                                )
                                .wrap(),
                            );
                            h.add_space(10.0);
                            let dismiss_btn = egui::Button::new(
                                egui::RichText::new("× Dismiss")
                                    .strong()
                                    .size(11.0)
                                    .color(c32(248, 250, 252, 255)),
                            )
                            .fill(c32(11, 17, 29, 235))
                            .stroke(egui::Stroke::new(1.0_f32, c32(148, 163, 184, 150)));
                            if h.add(dismiss_btn).clicked() {
                                dismissed = true;
                            }
                        });
                    });
            });
        if dismissed {
            ui.persistent_notice = None;
        }
        y_offset += 64.0;
    }

    // Transient status toast banner (with optional × quick dismiss)
    if let Some((msg, ts, is_err)) = state.status_toast.clone() {
        if now - ts < 3.6 {
            let mut dismiss_toast = false;
            egui::Area::new(egui::Id::new("status_toast"))
                .anchor(egui::Align2::CENTER_TOP, [0.0, y_offset])
                .interactable(true)
                .order(egui::Order::Foreground)
                .show(ctx, |area| {
                    egui::Frame::window(area.style())
                        .fill(if is_err {
                            c32(69, 10, 10, 235)
                        } else {
                            c32(12, 24, 44, 235)
                        })
                        .stroke(egui::Stroke::new(
                            1.0_f32,
                            if is_err {
                                c32(248, 113, 113, 180)
                            } else {
                                c32(56, 189, 248, 150)
                            },
                        ))
                        .inner_margin(egui::Margin::symmetric(14, 7))
                        .show(area, |box_ui| {
                            box_ui.horizontal(|h| {
                                h.label(
                                    egui::RichText::new(msg)
                                        .size(12.0)
                                        .color(c32(241, 245, 249, 255)),
                                );
                                if h.small_button("×").clicked() {
                                    dismiss_toast = true;
                                }
                            });
                        });
                });
            if dismiss_toast {
                state.status_toast = None;
            }
        } else {
            state.status_toast = None;
        }
    }
}

pub(super) fn request_set_root(
    new_root: PathBuf,
    platform: &PlatformHandle,
    ui: &mut UiState,
    state: &mut VoxelWorldState,
    fs_cmd: &FsCommandSender,
    now: f64,
) {
    if state.is_scanning {
        state.status_toast = Some((
            "Already loading a root folder — wait for the current scan to finish…".to_string(),
            now,
            false,
        ));
        return;
    }
    if platform.0.is_root_drive(&new_root) {
        ui.pending_warn_root = Some(new_root);
        return;
    }
    apply_new_root(new_root, platform, ui, state, fs_cmd, now, true);
}

pub(super) fn apply_new_root(
    new_root: PathBuf,
    platform: &PlatformHandle,
    ui: &mut UiState,
    state: &mut VoxelWorldState,
    fs_cmd: &FsCommandSender,
    now: f64,
    persist_as_default: bool,
) {
    ui.record_recent_root(&new_root);
    ui.ensure_workspace_tab_for_root(&new_root);
    ui.show_onboarding = false;
    let cfg_dir = platform.0.config_dir();
    if persist_as_default && ui.onboarding_remember_root {
        let cfg = AppSettings {
            saved_root: Some(new_root.clone()),
            recent_roots: ui.recent_roots.clone(),
            pinned_folders: ui.pinned_folders.clone(),
            workspace_tabs: ui
                .workspace_tabs
                .iter()
                .take(8)
                .map(|t| t.root_path.clone())
                .collect(),
            cache_enabled: ui.cache_enabled,
            cache_dir: ui.cache_dir.clone(),
            cache_exit_policy: ui.cache_exit_policy,
            right_widget_order: ui.right_widget_order.clone(),
            follow_ai_camera: state.follow_ai_camera,
            follow_ai_searches: state.follow_ai_searches,
            auto_turn_face: state.auto_turn_face,
            lan_bridge_enabled: ui.lan_bridge_enabled,
            lan_bridge_token: ui.lan_bridge_token.clone(),
            agent_full_control: ui.agent_full_control,
            agent_widget_install: ui.agent_widget_install,
            layout: ui.current_layout_settings(),
        };
        let _ = cfg.save(&cfg_dir);
    }
    // If the user explicitly enabled tree snapshot cache, hydrate immediately while syncing fresh changes in the background
    let mut loaded_from_cache = false;
    if ui.cache_enabled {
        let cdir = ui.effective_cache_dir(&cfg_dir);
        if let Some(cached) = load_tree_snapshot(
            &cdir,
            &new_root,
            state.include_system,
            state.include_symlinks,
        ) {
            state.active_id = cached.root_id;
            state.active_rel_path = String::new();
            state.tree = Some(cached);
            state.needs_rebuild = true;
            loaded_from_cache = true;
        }
    }
    if state.tree.is_none() {
        state.first_scan_started_at = Some(now);
        state.onboarding_swoosh = 0.0;
    }
    state.scan_recent_items.clear();
    state.scan_folders_seen = 0;
    state.scan_files_seen = 0;
    state.scan_replay_cursor = 0;
    state.is_scanning = true;
    state.status_toast = Some((
        if loaded_from_cache {
            format!("Loaded cached snapshot for {} · syncing live…", new_root.display())
        } else {
            format!("Loading root folder {}…", new_root.display())
        },
        now,
        false,
    ));
    let _ = fs_cmd.0.send(WatcherCommand::SetRoot {
        root_path: new_root,
        include_system: state.include_system,
        include_symlinks: state.include_symlinks,
    });
}

