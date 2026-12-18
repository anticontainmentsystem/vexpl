pub mod agent_bridge;
pub mod archives;
pub mod cache;
pub mod classifier;
pub mod hotkeys;
pub mod integrations;
pub mod labyrinth;
pub mod labyrinth_3d;
pub mod platform;
pub mod scanner;
pub mod scene;
pub mod search;
pub mod settings;
pub mod terminal_runner;
pub mod textures;
pub mod ui;
pub mod updater;
pub mod vault;
pub mod watchdog;
pub mod widgets;

use bevy::app::AppExit;
use bevy::core_pipeline::bloom::Bloom;
use bevy::core_pipeline::core_3d::ScreenSpaceTransmissionQuality;
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowCloseRequested};
use bevy::winit::WinitWindows;
use bevy_egui::{EguiContexts, EguiPlugin};
use hotkeys::{AppActionEvent, HotkeyStore};
use platform::{PlatformAdapter, PlatformHandle};
use scanner::{FsUpdate, LiveFsService};
use scene::{
    animate_live_pipe_flow_system, animate_voxel_and_pipe_travel_system, onboarding_hero_system,
    pointer_pick_and_click_system, rebuild_voxel_scene_system, MainCamera, VoxelWorldState,
    DEFAULT_CAMERA_Z, MAX_CAMERA_Z, MIN_CAMERA_Z,
};
use settings::{AppSettings, CacheExitPolicy};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use textures::{FaceKind, VoxelTextureCache};
use ui::{render_hud_system, FsCommandSender, UiState};

#[derive(Resource, Default)]
struct InitialWindowLayoutState {
    frames_waited: u8,
    first_applied: bool,
    done: bool,
}

#[derive(Resource)]
pub struct AgentBridgeResource(pub agent_bridge::AgentBridgeHandle);

#[derive(Resource, Clone)]
pub struct ScanCancelHandle(pub Arc<std::sync::atomic::AtomicBool>);

#[derive(Resource)]
struct FsUpdateReceiver(Mutex<Receiver<FsUpdate>>);

#[derive(Component)]
pub(crate) struct BackdropGridLine {
    is_horizontal: bool,
    index: i32,
}

#[derive(Component)]
pub(crate) struct BackdropWallpaperQuad;

#[derive(Resource, Default)]
struct BackdropSceneState {
    applied_revision: u64,
    grid_mat: Option<Handle<StandardMaterial>>,
    wallpaper_entity: Option<Entity>,
    wallpaper_mat: Option<Handle<StandardMaterial>>,
    wallpaper_dims: Option<(u32, u32)>,
    loaded_wallpaper_path: Option<PathBuf>,
    loaded_wallpaper_revision: u64,
    last_wallpaper_error: Option<String>,
}

#[derive(Default)]
struct CliBootOptions {
    cwd: Option<PathBuf>,
    factory_reset: bool,
    revert_settings: bool,
    safe_mode: bool,
}

fn parse_cli_boot(args: impl IntoIterator<Item = String>) -> CliBootOptions {
    let mut opts = CliBootOptions::default();
    let mut it = args.into_iter().peekable();
    while let Some(a) = it.next() {
        if !a.starts_with("--") {
            if opts.cwd.is_none() && !a.trim().is_empty() {
                opts.cwd = Some(PathBuf::from(a));
            }
            continue;
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a, None),
        };
        match name.as_str() {
            "--cwd" => {
                if let Some(v) = inline
                    .or_else(|| it.next_if(|v| !v.starts_with("--")))
                    .filter(|v| !v.trim().is_empty())
                {
                    opts.cwd = Some(PathBuf::from(v));
                }
            }
            "--factory-reset" | "--reset" => opts.factory_reset = true,
            "--revert-settings" | "--last-good" => opts.revert_settings = true,
            "--safe-mode" | "--recovery" => opts.safe_mode = true,
            "--lang" | "--theme" => {
                if inline.is_none() {
                    let _ = it.next_if(|v| !v.starts_with("--"));
                }
            }
            _ => {}
        }
    }
    opts.cwd = opts.cwd.filter(|p| p.exists() && p.is_dir());
    opts
}

pub fn run_app(platform: Arc<dyn PlatformAdapter>) {
    let cfg_dir = platform.config_dir();

    // Install a universal crash logger so any unexpected panic on any user's PC writes `<config_dir>/crash.log`
    {
        let crash_dir = cfg_dir.clone();
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = std::fs::create_dir_all(&crash_dir);
            let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let report = format!(
                "[{ts}] VEXPL v{} panic: {info}\n",
                env!("CARGO_PKG_VERSION")
            );
            let _ = std::fs::write(crash_dir.join("crash.log"), report);
            prev_hook(info);
        }));
    }

    let cli = parse_cli_boot(std::env::args().skip(1));

    // Emergency pre-boot CLI recovery flags (run before Bevy/GPU init so even broken config/crashes recover!)
    let mut boot_notice: Option<String> = None;
    if cli.factory_reset {
        let msg = AppSettings::factory_reset(&cfg_dir, false)
            .unwrap_or_else(|e| format!("Factory reset note: {e}"));
        boot_notice = Some(msg);
    } else if cli.revert_settings {
        match AppSettings::revert_to_last_good(&cfg_dir) {
            Ok(_) => {
                boot_notice = Some("Restored Last Good Settings (vexpl.conf.prev).".to_string())
            }
            Err(e) => boot_notice = Some(e),
        }
    }

    let previous_boot_crashed = AppSettings::check_and_mark_booting(&cfg_dir);
    let app_settings = if cli.safe_mode {
        AppSettings::default()
    } else {
        AppSettings::load(&cfg_dir)
    };
    let initial_root = cli.cwd.or_else(|| app_settings.saved_root.clone());
    let needs_onboarding = initial_root.is_none();

    let tex_cache = VoxelTextureCache::from_platform(platform.as_ref());
    let mut ui_state = UiState::from_platform(
        platform.as_ref(),
        needs_onboarding,
        app_settings.recent_roots.clone(),
        app_settings.pinned_folders.clone(),
        app_settings.workspace_tabs.clone(),
        app_settings.lan_bridge_enabled,
        app_settings.lan_bridge_token.clone(),
        app_settings.cache_enabled,
        app_settings.cache_dir.clone(),
        app_settings.cache_exit_policy,
        app_settings.right_widget_order.clone(),
        app_settings.layout.clone(),
    );
    if cli.safe_mode {
        ui_state.show_startup_recovery_modal = true;
        ui_state.startup_recovery_reason =
            "Launched in --safe-mode with clean default settings (your saved config & Secrets Vault are untouched)."
                .to_string();
    } else if previous_boot_crashed && !cli.factory_reset && !cli.revert_settings {
        ui_state.show_startup_recovery_modal = true;
        ui_state.startup_recovery_reason =
            "The previous VEXPL startup did not complete cleanly. You can revert to your Last Good Settings, run a Vault-safe Factory Reset, or continue normally."
                .to_string();
    }
    if let Some(msg) = boot_notice {
        ui_state.persistent_notice = Some((msg, false));
    }

    let hotkey_store = HotkeyStore::from_config_dir(&cfg_dir);
    let agent_bridge = agent_bridge::spawn_agent_bridge(platform.os_name(), cfg_dir.clone());
    if app_settings.lan_bridge_enabled && !app_settings.lan_bridge_token.trim().is_empty() {
        let _ = agent_bridge.set_lan_bridge(true, &app_settings.lan_bridge_token);
    }

    let live_fs = LiveFsService::spawn(
        initial_root.clone(),
        app_settings.layout.include_system,
        app_settings.layout.include_symlinks,
        platform.clone(),
    );

    let mut world_state = VoxelWorldState::default();
    world_state.watchdog = watchdog::WatchdogEngine::load(&cfg_dir);
    world_state.follow_ai_camera = app_settings.follow_ai_camera;
    world_state.follow_ai_searches = app_settings.follow_ai_searches;
    world_state.auto_turn_face = app_settings.auto_turn_face;
    world_state.include_system = app_settings.layout.include_system;
    world_state.include_symlinks = app_settings.layout.include_symlinks;
    world_state.direct_only = app_settings.layout.direct_only;
    world_state.pan_mouse_button = app_settings.layout.pan_mouse_button;
    world_state.pan_hold_key = app_settings.layout.pan_hold_key;
    world_state.is_scanning = initial_root.is_some();
    if app_settings.cache_enabled {
        if let Some(ref root) = initial_root {
            let cdir = app_settings.effective_cache_dir(&cfg_dir);
            if let Some(cached) = cache::load_tree_snapshot(
                &cdir,
                root,
                app_settings.layout.include_system,
                app_settings.layout.include_symlinks,
            ) {
                world_state.active_id = cached.root_id;
                world_state.tree = Some(cached);
                world_state.needs_rebuild = true;
            }
        }
    }

    let title = match &initial_root {
        Some(rp) => format!("VEXPL · {}", rp.display()),
        None => "VEXPL · Welcome".to_string(),
    };

    // Start cleanly at 1280x720 on all native Windows & Linux desktops (safe even on 1366x768 laptops!).
    // Under WSLg specifically, start at 1596x890 @ 1.0x so it matches Windows 1280x720 @ 1.25x without swapchain churn.
    let is_wsl = cfg!(target_os = "linux") && std::env::var_os("WSL_DISTRO_NAME").is_some();
    let initial_res: (f32, f32) = if is_wsl {
        (1596.0, 890.0)
    } else {
        (1280.0, 720.0)
    };

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.031, 0.047, 0.078)))
        .insert_resource(AmbientLight {
            color: Color::srgb(0.84, 0.90, 1.0),
            brightness: 550.0,
        })
        .insert_resource(PlatformHandle(platform))
        .insert_resource(AgentBridgeResource(agent_bridge))
        .insert_resource(FsUpdateReceiver(Mutex::new(live_fs.rx)))
        .insert_resource(FsCommandSender(live_fs.cmd_tx))
        .insert_resource(ScanCancelHandle(live_fs.cancel_flag))
        .insert_resource(world_state)
        .insert_resource(tex_cache)
        .insert_resource(ui_state)
        .insert_resource(hotkey_store)
        .init_resource::<InitialWindowLayoutState>()
        .init_resource::<BackdropSceneState>()
        .init_resource::<labyrinth_3d::Labyrinth3dRuntime>()
        .add_event::<AppActionEvent>()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title,
                resolution: initial_res.into(),
                position: WindowPosition::Centered(MonitorSelection::Primary),
                present_mode: bevy::window::PresentMode::AutoVsync,
                window_theme: Some(bevy::window::WindowTheme::Dark),
                ..default()
            }),
            close_when_requested: false,
            ..default()
        }))
        .add_plugins(EguiPlugin)
        .add_systems(Startup, (setup_window_icon, setup_camera_and_studio))
        .add_systems(
            Update,
            (
                apply_initial_window_layout_system,
                handle_window_close_requests_system,
                poll_hot_updates_system,
                keyboard_and_zoom_system,
                pointer_pick_and_click_system,
                animate_voxel_and_pipe_travel_system,
                animate_live_pipe_flow_system,
                onboarding_hero_system,
                rebuild_voxel_scene_system,
                render_hud_system,
                sync_backdrop_studio_system,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                labyrinth_3d::labyrinth_3d_animate_wall_holos_system,
                labyrinth_3d::labyrinth_3d_sync_and_input_system,
                labyrinth_3d::labyrinth_3d_animate_and_camera_system,
            )
                .chain()
                .after(sync_backdrop_studio_system),
        )
        .run();
}

/// Sets the native window & taskbar icon using the embedded approved VEXPL 64x64 PNG icon.
fn setup_window_icon(
    windows: NonSend<WinitWindows>,
    primary_q: Query<Entity, With<PrimaryWindow>>,
) {
    const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/vexpl-64.png");
    let Ok(pixmap) = tiny_skia::Pixmap::decode_png(ICON_PNG) else {
        return;
    };
    let w = pixmap.width();
    let h = pixmap.height();
    let src = pixmap.data();
    // Convert tiny-skia premultiplied RGBA to straight RGBA8 for winit
    let mut rgba = vec![0u8; src.len()];
    for i in (0..src.len()).step_by(4) {
        let a = src[i + 3];
        if a == 255 || a == 0 {
            rgba[i] = src[i];
            rgba[i + 1] = src[i + 1];
            rgba[i + 2] = src[i + 2];
            rgba[i + 3] = a;
        } else {
            let af = a as f32 / 255.0;
            rgba[i] = ((src[i] as f32 / af).min(255.0)) as u8;
            rgba[i + 1] = ((src[i + 1] as f32 / af).min(255.0)) as u8;
            rgba[i + 2] = ((src[i + 2] as f32 / af).min(255.0)) as u8;
            rgba[i + 3] = a;
        }
    }
    let Ok(icon) = winit::window::Icon::from_rgba(rgba, w, h) else {
        return;
    };
    if let Ok(entity) = primary_q.get_single() {
        if let Some(winit_win) = windows.get_window(entity) {
            winit_win.set_window_icon(Some(icon));
        }
    }
}

/// Applies consistent monitor-proportional physical sizing (~83% x 80%) and centers the primary
/// window cleanly once the OS/X11/Wayland compositor has mapped the window (works on both Windows & Linux).
fn apply_initial_window_layout_system(
    time: Res<Time>,
    mut layout_state: ResMut<InitialWindowLayoutState>,
    windows: NonSend<WinitWindows>,
    mut primary_q: Query<(Entity, &mut Window), With<PrimaryWindow>>,
) {
    if layout_state.done {
        return;
    }
    // Wait 3 frames for initial map, then on Linux/WSLg re-apply once at 0.45s in case
    // the XWayland/Weston compositor cascaded the window after initial MapNotify.
    if !layout_state.first_applied {
        if layout_state.frames_waited < 3 {
            layout_state.frames_waited += 1;
            return;
        }
    } else if time.elapsed_secs() < 0.45 {
        return;
    }
    let Ok((entity, mut win)) = primary_q.get_single_mut() else {
        return;
    };
    let Some(winit_win) = windows.get_window(entity) else {
        return;
    };
    if !layout_state.first_applied {
        layout_state.first_applied = true;
        if !cfg!(target_os = "linux") {
            layout_state.done = true;
        }
    } else {
        layout_state.done = true;
    }

    // Fallback to matching available_monitors() when primary_monitor() is None (e.g. Linux XWayland/WSLg)
    let outer_pos = winit_win.outer_position().ok();
    let mon = winit_win
        .current_monitor()
        .or_else(|| winit_win.primary_monitor())
        .or_else(|| {
            let all: Vec<_> = winit_win.available_monitors().collect();
            if let Some(op) = outer_pos {
                if let Some(m) = all.iter().find(|m| {
                    let mp = m.position();
                    let ms = m.size();
                    op.x >= mp.x
                        && op.x < mp.x + ms.width as i32
                        && op.y >= mp.y
                        && op.y < mp.y + ms.height as i32
                }) {
                    return Some(m.clone());
                }
            }
            all.into_iter().next()
        });
    let Some(mon) = mon else {
        return;
    };

    let scale = mon.scale_factor().max(0.5);
    let mon_phys = mon.size();
    let mon_pos = mon.position();
    let max_w = (mon_phys.width as f64 * 0.90) as u32;
    let max_h = (mon_phys.height as f64 * 0.84) as u32;

    let cur = winit_win.inner_size();
    let mut final_w = cur.width;
    let mut final_h = cur.height;

    // Only clamp downward if the initial window exceeds the usable monitor area (avoids XWayland Vulkan swapchain crash)
    if cur.width > max_w || cur.height > max_h {
        final_w = cur.width.min(max_w);
        final_h = cur.height.min(max_h);
        win.resolution
            .set((final_w as f32) / (scale as f32), (final_h as f32) / (scale as f32));
    }

    let outer_w = final_w + (16.0 * scale) as u32;
    let outer_h = final_h + (40.0 * scale) as u32;
    let taskbar_pad = (48.0 * scale) as u32;
    let usable_h = mon_phys.height.saturating_sub(taskbar_pad);
    let x = mon_pos.x + (mon_phys.width.saturating_sub(outer_w) / 2) as i32;
    let y = mon_pos.y + (usable_h.saturating_sub(outer_h) / 2) as i32;

    info!(
        "Centering window {}x{} (was {:?}) on monitor {}x{}+{}+{} (scale={:.2}) -> ({}, {})",
        final_w, final_h, outer_pos, mon_phys.width, mon_phys.height, mon_pos.x, mon_pos.y, scale, x, y
    );
    winit_win.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

/// Intercepts OS window close (`X` / `Alt+F4`) and `File -> Exit` so that when opt-in caching
/// is enabled, VEXPL honors the user's `CacheExitPolicy` (Ask, Update & Keep, Leave As-Is, or Clear).
fn handle_window_close_requests_system(
    mut close_events: EventReader<WindowCloseRequested>,
    platform: Res<PlatformHandle>,
    state: Res<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut exit_writer: EventWriter<AppExit>,
) {
    if ui.confirmed_exit_now {
        ui.confirmed_exit_now = false;
        let cfg_dir = platform.0.config_dir();
        ui.persist_full_state(&cfg_dir, &state);
        AppSettings::clear_boot_sentinel(&cfg_dir);
        exit_writer.send(AppExit::Success);
        return;
    }
    let os_close = close_events.read().next().is_some();
    let menu_close = ui.request_app_exit;
    ui.request_app_exit = false;
    if !os_close && !menu_close {
        return;
    }

    let cfg_dir = platform.0.config_dir();
    ui.persist_full_state(&cfg_dir, &state);
    AppSettings::clear_boot_sentinel(&cfg_dir);

    if !ui.cache_enabled {
        exit_writer.send(AppExit::Success);
        return;
    }

    let cache_dir = ui.effective_cache_dir(&cfg_dir);
    match ui.cache_exit_policy {
        CacheExitPolicy::Ask => {
            ui.refresh_cache_entries(&cfg_dir);
            ui.exit_prompt_remember = false;
            ui.show_exit_cache_prompt = true;
        }
        CacheExitPolicy::UpdateAndKeep => {
            if let Some(ref tree) = state.tree {
                let _ = cache::save_tree_snapshot(&cache_dir, tree);
            }
            exit_writer.send(AppExit::Success);
        }
        CacheExitPolicy::LeaveAsIs => {
            exit_writer.send(AppExit::Success);
        }
        CacheExitPolicy::ClearOnExit => {
            let _ = cache::clear_all_cache(&cache_dir);
            exit_writer.send(AppExit::Success);
        }
    }
}

fn setup_camera_and_studio(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut tex_cache: ResMut<VoxelTextureCache>,
    mut backdrop_state: ResMut<BackdropSceneState>,
) {
    // Pre-warm the permanent dark architectural grid bare-voxel core material on frame 0
    // so even during single-frame GPU texture uploads, no voxel ever blinks solid grey.
    let _ = tex_cache.get_dark_grid_material(&mut images, &mut materials);
    commands.spawn((
        MainCamera,
        Camera {
            hdr: true,
            ..default()
        },
        Camera3d {
            screen_space_specular_transmission_steps: 2,
            screen_space_specular_transmission_quality: ScreenSpaceTransmissionQuality::High,
            ..default()
        },
        Bloom {
            intensity: 0.18,
            low_frequency_boost: 0.45,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 42.0_f32.to_radians(),
            near: 0.1,
            far: 200.0,
            ..default()
        }),
        Transform::from_xyz(0.0, 0.0, DEFAULT_CAMERA_Z),
    ));

    // Multi-angle studio lights so transmissive glass pipes & 90° elbows catch crisp reflection streaks
    commands.spawn((
        DirectionalLight {
            illuminance: 6800.0,
            color: Color::srgb(0.98, 0.99, 1.0),
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(7.0, 12.0, 15.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 3600.0,
            color: Color::srgb(0.55, 0.85, 1.0),
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-11.0, -7.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 2400.0,
            color: Color::srgb(0.88, 0.72, 1.0),
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(-6.0, 14.0, 6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Subtle deep architectural backdrop grid lines on z = -4.5 (dynamically customizable via Backdrop Studio)
    let grid_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.16, 0.23, 0.36, 0.25),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    backdrop_state.grid_mat = Some(grid_mat.clone());
    let h_line = meshes.add(Cuboid::new(180.0, 0.018, 0.01));
    let v_line = meshes.add(Cuboid::new(0.018, 120.0, 0.01));
    for i in -24..=24 {
        commands.spawn((
            BackdropGridLine {
                is_horizontal: true,
                index: i,
            },
            Mesh3d(h_line.clone()),
            MeshMaterial3d(grid_mat.clone()),
            Transform::from_xyz(0.0, i as f32 * 1.8, -4.5),
            Visibility::Inherited,
        ));
    }
    for i in -36..=36 {
        commands.spawn((
            BackdropGridLine {
                is_horizontal: false,
                index: i,
            },
            Mesh3d(v_line.clone()),
            MeshMaterial3d(grid_mat.clone()),
            Transform::from_xyz(i as f32 * 1.8, 0.0, -4.5),
            Visibility::Inherited,
        ));
    }

    // Hidden backdrop wallpaper quad (activated live when Background Grid & Wallpaper Customizer enters Wallpaper mode)
    let wp_mesh = meshes.add(Rectangle::new(1.0, 1.0));
    let wp_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.58, 0.58, 0.58),
        unlit: true,
        alpha_mode: AlphaMode::Opaque,
        cull_mode: None,
        ..default()
    });
    let wp_ent = commands
        .spawn((
            BackdropWallpaperQuad,
            Mesh3d(wp_mesh),
            MeshMaterial3d(wp_mat.clone()),
            Transform::from_xyz(0.0, 0.0, -110.0),
            Visibility::Hidden,
        ))
        .id();
    backdrop_state.wallpaper_entity = Some(wp_ent);
    backdrop_state.wallpaper_mat = Some(wp_mat);
    backdrop_state.applied_revision = 0;
}

fn load_wallpaper_texture(path: &Path) -> Result<(Image, u32, u32), String> {
    let dyn_img = image::open(path).map_err(|e| format!("Failed to decode image: {e}"))?;
    let (ow, oh) = (dyn_img.width(), dyn_img.height());
    // Cap huge textures to 3840px wide to keep GPU upload snappy and VRAM modest
    let rgba = if ow > 3840 || oh > 2160 {
        dyn_img
            .resize(3840, 2160, image::imageops::FilterType::Triangle)
            .to_rgba8()
    } else {
        dyn_img.to_rgba8()
    };
    let (w, h) = rgba.dimensions();
    let img = Image::new(
        bevy::render::render_resource::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        rgba.into_raw(),
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::render::render_asset::RenderAssetUsages::default(),
    );
    Ok((img, ow, oh))
}

#[allow(clippy::too_many_arguments)]
fn sync_backdrop_studio_system(
    mut ui: ResMut<UiState>,
    state: Res<VoxelWorldState>,
    mut clear_color: ResMut<ClearColor>,
    mut backdrop_state: ResMut<BackdropSceneState>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cam_q: Query<(&Transform, &Projection), With<MainCamera>>,
    mut grid_q: Query<
        (&BackdropGridLine, &mut Transform, &mut Visibility),
        (Without<MainCamera>, Without<BackdropWallpaperQuad>),
    >,
    mut wp_q: Query<
        (&mut Transform, &mut Visibility),
        (With<BackdropWallpaperQuad>, Without<MainCamera>, Without<BackdropGridLine>),
    >,
) {
    if state.labyrinth_3d_active {
        return;
    }
    let cfg = ui.widgets.backdrop.clone();
    let needs_apply = backdrop_state.applied_revision != cfg.revision;

    if needs_apply {
        backdrop_state.applied_revision = cfg.revision;

        // 1. Update background ClearColor
        clear_color.0 = Color::srgb(
            cfg.bg_color[0] as f32 / 255.0,
            cfg.bg_color[1] as f32 / 255.0,
            cfg.bg_color[2] as f32 / 255.0,
        );

        // 2. Update architectural grid color, opacity, spacing, thickness & visibility
        if let Some(ref gmat_h) = backdrop_state.grid_mat {
            if let Some(mat) = materials.get_mut(gmat_h) {
                mat.base_color = Color::srgba(
                    cfg.grid_color[0] as f32 / 255.0,
                    cfg.grid_color[1] as f32 / 255.0,
                    cfg.grid_color[2] as f32 / 255.0,
                    cfg.grid_opacity.clamp(0.02, 1.0),
                );
            }
        }
        let show_grid = cfg.effective_grid_visible();
        let spacing = cfg.grid_spacing.clamp(0.8, 4.0);
        let thick_scale = (cfg.grid_thickness / 0.018).clamp(0.4, 3.5);
        for (line, mut tf, mut vis) in &mut grid_q {
            *vis = if show_grid {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if line.is_horizontal {
                tf.translation.y = line.index as f32 * spacing;
                tf.scale = Vec3::new(1.0, thick_scale, 1.0);
            } else {
                tf.translation.x = line.index as f32 * spacing;
                tf.scale = Vec3::new(thick_scale, 1.0, 1.0);
            }
        }

        // 3. Load or clear wallpaper texture when path/revision changes
        if cfg.mode == crate::widgets::BackdropMode::Wallpaper {
            if backdrop_state.loaded_wallpaper_path != cfg.wallpaper_path
                || (backdrop_state.wallpaper_dims.is_none()
                    && backdrop_state.loaded_wallpaper_revision != cfg.revision)
            {
                backdrop_state.loaded_wallpaper_path = cfg.wallpaper_path.clone();
                backdrop_state.loaded_wallpaper_revision = cfg.revision;
                backdrop_state.last_wallpaper_error = None;
                backdrop_state.wallpaper_dims = None;
                if let Some(ref wp_path) = cfg.wallpaper_path {
                    match load_wallpaper_texture(wp_path) {
                        Ok((img, w, h)) => {
                            let tex_handle = images.add(img);
                            if let Some(ref wp_mat_h) = backdrop_state.wallpaper_mat {
                                if let Some(mat) = materials.get_mut(wp_mat_h) {
                                    mat.base_color_texture = Some(tex_handle);
                                }
                            }
                            backdrop_state.wallpaper_dims = Some((w, h));
                        }
                        Err(err) => {
                            ui.widgets.wallpaper_validation = Some(Err(err.clone()));
                            backdrop_state.last_wallpaper_error = Some(err);
                            if let Some(ref wp_mat_h) = backdrop_state.wallpaper_mat {
                                if let Some(mat) = materials.get_mut(wp_mat_h) {
                                    mat.base_color_texture = None;
                                }
                            }
                        }
                    }
                } else if let Some(ref wp_mat_h) = backdrop_state.wallpaper_mat {
                    if let Some(mat) = materials.get_mut(wp_mat_h) {
                        mat.base_color_texture = None;
                    }
                }
            }
            if let Some(ref wp_mat_h) = backdrop_state.wallpaper_mat {
                if let Some(mat) = materials.get_mut(wp_mat_h) {
                    let brightness = (1.0 - cfg.wallpaper_dim.clamp(0.0, 0.85)).clamp(0.15, 1.0);
                    mat.base_color = Color::srgb(brightness, brightness, brightness);
                }
            }
        }
    }

    // 4. Keep Wallpaper quad framed seamlessly behind MainCamera (tracks window aspect, zoom, and optional subtle parallax)
    if let Ok((mut wp_tf, mut wp_vis)) = wp_q.get_single_mut() {
        let wallpaper_active = cfg.mode == crate::widgets::BackdropMode::Wallpaper
            && backdrop_state.wallpaper_dims.is_some();
        if !wallpaper_active {
            *wp_vis = Visibility::Hidden;
            return;
        }
        *wp_vis = Visibility::Inherited;

        let Ok((cam_tf, cam_proj)) = cam_q.get_single() else {
            return;
        };
        let (win_w, win_h) = windows
            .get_single()
            .map(|w| (w.width().max(1.0), w.height().max(1.0)))
            .unwrap_or((1280.0, 720.0));
        let view_aspect = win_w / win_h;
        let fov = match cam_proj {
            Projection::Perspective(p) => p.fov,
            _ => 42.0_f32.to_radians(),
        };
        let dist = 120.0_f32;
        let frustum_h = 2.0 * dist * (fov * 0.5).tan();
        let frustum_w = frustum_h * view_aspect;
        let (iw, ih) = backdrop_state.wallpaper_dims.unwrap_or((16, 9));
        let img_aspect = (iw as f32) / (ih.max(1) as f32);

        let (mut qw, mut qh) = match cfg.wallpaper_fit {
            crate::widgets::WallpaperFit::Fill => (frustum_w, frustum_h),
            crate::widgets::WallpaperFit::Cover => {
                if img_aspect > view_aspect {
                    (frustum_h * img_aspect, frustum_h)
                } else {
                    (frustum_w, frustum_w / img_aspect)
                }
            }
            crate::widgets::WallpaperFit::Contain => {
                if img_aspect > view_aspect {
                    (frustum_w, frustum_w / img_aspect)
                } else {
                    (frustum_h * img_aspect, frustum_h)
                }
            }
        };

        let (px, py) = if cfg.wallpaper_parallax && cfg.wallpaper_fit == crate::widgets::WallpaperFit::Cover {
            qw *= 1.08;
            qh *= 1.08;
            let max_dx = qw * 0.036;
            let max_dy = qh * 0.036;
            (
                (-cam_tf.translation.x * 0.14).clamp(-max_dx, max_dx),
                (-cam_tf.translation.y * 0.14).clamp(-max_dy, max_dy),
            )
        } else {
            (0.0, 0.0)
        };

        wp_tf.translation = Vec3::new(
            cam_tf.translation.x + px,
            cam_tf.translation.y + py,
            cam_tf.translation.z - dist,
        );
        wp_tf.scale = Vec3::new(qw, qh, 1.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn poll_hot_updates_system(
    time: Res<Time>,
    platform: Res<PlatformHandle>,
    rx_res: Res<FsUpdateReceiver>,
    mut state: ResMut<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut tex_cache: ResMut<VoxelTextureCache>,
    mut images: ResMut<Assets<Image>>,
    mut windows: Query<&mut Window>,
) {
    let now = time.elapsed_secs_f64();
    let mut latest_terminal: Option<FsUpdate> = None;
    if let Ok(guard) = rx_res.0.lock() {
        while let Ok(ev) = guard.try_recv() {
            match ev {
                FsUpdate::Progress {
                    item,
                    is_dir,
                    folders_seen,
                    files_seen,
                } => {
                    state.scan_folders_seen = folders_seen;
                    state.scan_files_seen = files_seen;
                    if state.scan_recent_items.back().map(|(s, _)| s.as_str())
                        != Some(item.as_str())
                    {
                        state.scan_recent_items.push_back((item, is_dir));
                        while state.scan_recent_items.len() > 6 {
                            state.scan_recent_items.pop_front();
                        }
                    }
                }
                FsUpdate::Activity { path, kind, source } => {
                    state.record_activity(&path, kind, source);
                }
                other => {
                    latest_terminal = Some(other);
                }
            }
        }
    }

    // Let the first-time onboarding 3D Hero Trio finish its silky ~0.95s swoosh to center before swapping in the real tree,
    // while streaming real discovered folders/files from the tree if the scan finished faster than the swoosh!
    let new_tree = if let Some(update) = latest_terminal {
        match update {
            FsUpdate::Tree(t) => {
                if state.tree.is_none() {
                    if let Some(started) = state.first_scan_started_at {
                        if (now - started) < 0.95 {
                            state.scan_folders_seen = t.nodes.len() as u64;
                            state.scan_files_seen = t.root().total_file_count;
                            state.deferred_first_tree = Some(t);
                            return;
                        }
                    }
                }
                t
            }
            FsUpdate::Cancelled => {
                state.is_scanning = false;
                state.first_scan_started_at = None;
                state.deferred_first_tree = None;
                state.scan_recent_items.clear();
                state.status_toast = Some(("Scan cancelled".to_string(), now, false));
                return;
            }
            FsUpdate::Error(msg) => {
                state.is_scanning = false;
                state.first_scan_started_at = None;
                state.deferred_first_tree = None;
                state.status_toast = Some((msg, now, true));
                return;
            }
            FsUpdate::Progress { .. } | FsUpdate::Activity { .. } => return,
        }
    } else if state.tree.is_none() && state.deferred_first_tree.is_some() {
        let ready = state
            .first_scan_started_at
            .map_or(true, |started| (now - started) >= 0.95);
        if ready {
            state.deferred_first_tree.take().unwrap()
        } else {
            // Stream real scanned entries smoothly during the brief swoosh hold
            let idx = state.scan_replay_cursor;
            state.scan_replay_cursor += 1;
            let next_entry = state.deferred_first_tree.as_ref().and_then(|dt| {
                let total_f = dt.file_index.len();
                let total_d = dt.nodes.len();
                if total_f > 0 && idx % 2 == 1 {
                    let f = &dt.file_index[(idx / 2) % total_f];
                    let label = if f.folder_rel.is_empty() {
                        f.name.clone()
                    } else {
                        format!("{}/{}", f.folder_rel, f.name)
                    };
                    Some((label, false))
                } else if total_d > 0 {
                    let n = &dt.nodes[(idx / 2) % total_d];
                    let label = if n.rel_path.is_empty() {
                        format!("{}/", n.name)
                    } else {
                        format!("{}/", n.rel_path)
                    };
                    Some((label, true))
                } else {
                    None
                }
            });
            if let Some((label, is_dir)) = next_entry {
                if state.scan_recent_items.back().map(|(s, _)| s.as_str()) != Some(label.as_str())
                {
                    state.scan_recent_items.push_back((label, is_dir));
                    while state.scan_recent_items.len() > 6 {
                        state.scan_recent_items.pop_front();
                    }
                }
            }
            return;
        }
    } else {
        return;
    };

    state.is_scanning = false;
    state.first_scan_started_at = None;
    state.scan_recent_items.clear();
    state.scan_replay_cursor = 0;

    let prev_root = state.tree.as_ref().map(|t| t.root_path.clone());
    let root_changed = prev_root
        .as_ref()
        .map(|p| !p.as_os_str().eq_ignore_ascii_case(new_tree.root_path.as_os_str()))
        .unwrap_or(false);
    let was_initialized = state.tree.is_some();

    if let Ok(mut win) = windows.get_single_mut() {
        win.title = format!("VEXPL · {}", new_tree.root_path.display());
    }
    ui.record_recent_root(&new_tree.root_path);

    if root_changed {
        state.active_id = new_tree.root_id;
        state.active_rel_path = String::new();
        state.active_face = FaceKind::Front;
        state.active_flipped = false;
        state.voxel_rotation = Quat::IDENTITY;
        state.rot_anim = None;
        state.voxel_drag = None;
        state.pipe_travel = None;
        state.camera_pan = Vec2::ZERO;
        state.target_camera_pan = Vec2::ZERO;
        state.history_back.clear();
        state.history_forward.clear();
        state.status_toast = Some((
            format!("Root set to {}", new_tree.root_path.display()),
            now,
            false,
        ));
    } else {
        let mut target_rel = state.active_rel_path.clone();
        let new_active_id = loop {
            if let Some(&id) = new_tree.by_rel_path.get(&target_rel) {
                break id;
            }
            if let Some(pos) = target_rel.rfind('/') {
                target_rel.truncate(pos);
            } else {
                break new_tree.root_id;
            }
        };
        state.active_id = new_active_id;
        state.active_rel_path = new_tree.node(new_active_id).rel_path.clone();
    }

    if ui.cache_enabled {
        let tree_for_cache = new_tree.clone();
        let cache_dir = ui.effective_cache_dir(&platform.0.config_dir());
        std::thread::spawn(move || {
            let _ = crate::cache::save_tree_snapshot(&cache_dir, &tree_for_cache);
        });
    }

    state.tree = Some(new_tree);
    tex_cache.clear(&mut images);
    state.needs_rebuild = true;

    if was_initialized && !root_changed {
        state.hot_update_count += 1;
        state.last_hot_update_time = Some(now);
    }
}

#[allow(clippy::too_many_arguments)]
fn keyboard_and_zoom_system(
    mut contexts: EguiContexts,
    windows: Query<&Window>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut motion_ev: EventReader<MouseMotion>,
    mut wheel_ev: EventReader<MouseWheel>,
    mut state: ResMut<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut hotkeys: ResMut<HotkeyStore>,
    mut action_writer: EventWriter<AppActionEvent>,
) {
    let Some(egui_ctx) = contexts.try_ctx_mut() else {
        return;
    };
    if state.labyrinth_3d_active {
        // Consume wheel/motion events cleanly while 3D Labyrinth owns the viewport
        for _ in motion_ev.read() {}
        for _ in wheel_ev.read() {}
        return;
    }
    let pointer_over_ui = state.ui_wants_pointer
        || egui_ctx.is_pointer_over_area()
        || egui_ctx.wants_pointer_input()
        || egui_ctx.is_using_pointer();

    let mut raw_motion = Vec2::ZERO;
    for ev in motion_ev.read() {
        raw_motion += ev.delta;
    }

    let allow_hold_key = !state.ui_wants_keyboard && hotkeys.recording_action.is_none();
    let hold_key_pressed = allow_hold_key
        && match state.pan_hold_key {
            settings::PanHoldKey::None => false,
            settings::PanHoldKey::Space => keys.pressed(KeyCode::Space),
            settings::PanHoldKey::Alt => {
                keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight)
            }
            settings::PanHoldKey::Shift => {
                keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight)
            }
        };
    state.pan_hold_key_down = hold_key_pressed;

    if let Ok(window) = windows.get_single() {
        let win_h = window.height().max(1.0);
        state.viewport_aspect = (window.width() / win_h).clamp(0.4, 4.0);

        // In MiddleOrRight mode, track right-mouse press origin so <5px release opens context menu while >=5px drag pans!
        let cur_cursor = window.cursor_position();
        let mut rmb_drag_pan = false;
        if state.pan_mouse_button == settings::PanMouseButton::MiddleOrRight {
            if mouse_buttons.just_pressed(MouseButton::Right)
                && !state.ui_blocks_pan
                && !pointer_over_ui
                && state.pipe_travel.is_none()
            {
                state.pending_rmb_press = cur_cursor;
            }
            if mouse_buttons.pressed(MouseButton::Right) {
                if let (Some(start), Some(cur)) = (state.pending_rmb_press, cur_cursor) {
                    if start.distance(cur) >= 5.0 {
                        rmb_drag_pan = true;
                        state.pending_rmb_press = None;
                    }
                } else if state.is_panning {
                    rmb_drag_pan = true;
                }
            } else if !mouse_buttons.just_released(MouseButton::Right) {
                state.pending_rmb_press = None;
            }
        } else {
            state.pending_rmb_press = None;
        }

        let mouse_pan_down = match state.pan_mouse_button {
            settings::PanMouseButton::Middle => mouse_buttons.pressed(MouseButton::Middle),
            settings::PanMouseButton::Right => mouse_buttons.pressed(MouseButton::Right),
            settings::PanMouseButton::MiddleOrRight => {
                mouse_buttons.pressed(MouseButton::Middle) || rmb_drag_pan
            }
        };
        let key_pan_down = hold_key_pressed && mouse_buttons.pressed(MouseButton::Left);
        let pan_active_input = mouse_pan_down || key_pan_down;
        let mut started_pan_this_frame = false;

        if pan_active_input
            && !state.is_panning
            && !state.ui_blocks_pan
            && !pointer_over_ui
            && state.pipe_travel.is_none()
        {
            state.is_panning = true;
            state.last_pan_cursor = cur_cursor;
            state.viewport_context_menu = None;
            started_pan_this_frame = true;
        }
        if !pan_active_input || state.pipe_travel.is_some() {
            state.is_panning = false;
            state.last_pan_cursor = None;
        }
        if state.is_panning && !started_pan_this_frame {
            let cur_pos = cur_cursor;
            // Always prefer exact 1:1 logical OS cursor position deltas (immune to high-DPI raw mouse spikes!)
            let logical_delta = if let (Some(cur), Some(prev)) = (cur_pos, state.last_pan_cursor) {
                cur - prev
            } else if raw_motion.length_squared() > 0.0001 {
                let sf = window.scale_factor().max(0.5);
                raw_motion / sf
            } else {
                Vec2::ZERO
            };
            state.last_pan_cursor = cur_pos;

            // Clamp extreme single-frame spikes so no OS/focus glitch can ever teleport the camera away
            let clamped_delta = logical_delta.clamp(Vec2::splat(-180.0), Vec2::splat(180.0));
            if clamped_delta.length_squared() > 0.0001 {
                let fov_rad = 42.0_f32.to_radians();
                let world_h = 2.0 * state.camera_z * (fov_rad * 0.5).tan();
                let units_per_px = world_h / win_h;
                state.target_camera_pan.x =
                    (state.target_camera_pan.x - clamped_delta.x * units_per_px).clamp(-48.0, 48.0);
                state.target_camera_pan.y =
                    (state.target_camera_pan.y + clamped_delta.y * units_per_px).clamp(-32.0, 32.0);
                state.camera_pan = state.target_camera_pan;
            }
        }
    }

    if !pointer_over_ui {
        for ev in wheel_ev.read() {
            let delta = ev.y * 0.95;
            state.target_camera_z =
                (state.target_camera_z - delta).clamp(MIN_CAMERA_Z, MAX_CAMERA_Z);
        }
    } else {
        wheel_ev.clear();
    }

    if hotkeys.recording_action.is_some() {
        let _ = hotkeys.try_capture_recording(&keys);
        return;
    }

    if keys.just_pressed(KeyCode::Escape) {
        if state.viewport_context_menu.is_some() {
            state.viewport_context_menu = None;
        } else if ui.pending_warn_root.is_some() {
            ui.pending_warn_root = None;
        } else if ui.show_exit_cache_prompt {
            ui.show_exit_cache_prompt = false;
        } else if ui.show_factory_reset_modal {
            ui.show_factory_reset_modal = false;
            ui.factory_reset_wipe_vault = false;
        } else if ui.show_update_modal {
            ui.show_update_modal = false;
        } else if ui.show_widget_library {
            ui.show_widget_library = false;
        } else if ui.show_cache_manager {
            ui.show_cache_manager = false;
        } else if ui.show_watchdog_manager {
            ui.show_watchdog_manager = false;
        } else if ui.show_ide_editor {
            ui.show_ide_editor = false;
        } else if ui.show_virtual_folders_modal {
            ui.show_virtual_folders_modal = false;
        } else if ui.show_hotkey_station {
            ui.show_hotkey_station = false;
        } else if ui.show_file_rules_modal {
            ui.show_file_rules_modal = false;
        } else if ui.show_set_root_modal {
            ui.show_set_root_modal = false;
        } else if ui.show_help_controls {
            ui.show_help_controls = false;
        } else if ui.show_about_modal {
            ui.show_about_modal = false;
        } else if !ui.search_query.is_empty() {
            ui.search_query.clear();
        } else if ui.drawer_open {
            ui.drawer_open = false;
        }
        return;
    }

    for action in hotkeys.triggered_actions(&keys, state.ui_wants_keyboard) {
        action_writer.send(AppActionEvent(action));
    }
}
