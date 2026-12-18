use crate::labyrinth::{
    format_short_bytes, AnnoyanceKind, Cell as LabCell, Direction as LabDir, ProjectedLabKind,
    ProjectedLabLabel, BARRIER_TTL_TURNS, LAB_H, LAB_W,
};
use crate::platform::PlatformHandle;
use crate::scene::{MainCamera, SceneRootEntity, VoxelOverlayMode, VoxelWorldState, DEFAULT_CAMERA_Z};
use crate::textures::VoxelTextureCache;
use crate::ui::UiState;
use crate::{BackdropGridLine, BackdropWallpaperQuad};
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::EguiContexts;
use std::f32::consts::FRAC_PI_2;

pub const CELL_SIZE: f32 = 2.4;

#[derive(Component)]
pub struct Labyrinth3dEntity;

#[derive(Component)]
pub struct LabyrinthTileEntity;

#[derive(Component)]
pub struct LabyrinthPlayer3d {
    pub current_pos: Vec3,
    pub current_yaw: f32,
}

#[derive(Component)]
pub struct LabyrinthPlayerLight;

#[derive(Component)]
pub struct LabyrinthSentinel3d {
    pub index: usize,
    pub current_pos: Vec3,
}

#[derive(Component)]
pub struct LabyrinthShard3d {
    pub base_y: f32,
    pub phase: f32,
}

#[derive(Component)]
pub struct LabyrinthExitCore3d;

#[derive(Component)]
pub struct LabyrinthFxParticle {
    pub velocity: Vec3,
    pub spin: Vec3,
    pub age: f32,
    pub max_age: f32,
}

#[derive(Component)]
pub struct LabyrinthPipePulseOrb {
    pub start: Vec3,
    pub end: Vec3,
    pub age: f32,
    pub duration: f32,
}

#[derive(Component)]
pub struct LabyrinthWallHolo {
    pub base_y: f32,
    pub travel_h: f32,
    pub phase: f32,
    pub speed: f32,
    pub material: Handle<StandardMaterial>,
    pub tint: LinearRgba,
}

#[derive(Component)]
pub struct LabyrinthWallSpark {
    pub origin: Vec3,
    pub drift: Vec2,
    pub phase: f32,
    pub speed: f32,
    pub rise_h: f32,
    pub base_size: f32,
}

#[derive(Resource, Default)]
pub struct Labyrinth3dRuntime {
    pub spawned: bool,
    pub applied_revision: u64,
    pub applied_blast_at: f64,
    pub applied_pipe_pulse_at: f64,
    pub applied_overlay: Option<VoxelOverlayMode>,
    pub holo_texs: Vec<Handle<Image>>,
    pub cam_pos: Vec3,
    pub cam_look: Vec3,
    pub cam_initialized: bool,
    pub saved_vexpl_cam_tf: Option<Transform>,
    pub orbit_dragging: bool,
    pub orbit_prev_cursor: Option<Vec2>,
    pub orbit_drag_pixels: f32,
    pub move_hold_timer: f32,
}

/// Ensures the 3 Welcome-Screen holographic code/file textures are cached and smoothly animates
/// every upward-phasing holographic sheet & rising spark inside the hollow copper labyrinth walls.
pub fn labyrinth_3d_animate_wall_holos_system(
    time: Res<Time>,
    tex_cache: Res<VoxelTextureCache>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut rt: ResMut<Labyrinth3dRuntime>,
    ui: Res<UiState>,
    mut holo_q: Query<(&LabyrinthWallHolo, &mut Transform), Without<LabyrinthWallSpark>>,
    mut spark_q: Query<(&LabyrinthWallSpark, &mut Transform), Without<LabyrinthWallHolo>>,
) {
    if rt.holo_texs.is_empty() {
        rt.holo_texs = vec![
            tex_cache.render_holo_card(0, &mut images),
            tex_cache.render_holo_card(1, &mut images),
            tex_cache.render_holo_card(2, &mut images),
        ];
    }
    if !ui.labyrinth.active_3d_mode {
        return;
    }
    let t = time.elapsed_secs();

    for (holo, mut tf) in &mut holo_q {
        let u = (t * holo.speed + holo.phase).fract();
        tf.translation.y = holo.base_y + (u - 0.5) * holo.travel_h;
        let alpha = if u < 0.24 {
            let p = u / 0.24;
            p * p * (3.0 - 2.0 * p)
        } else if u > 0.72 {
            let p = (u - 0.72) / 0.28;
            let f = (1.0 - p).max(0.0);
            f * f * (3.0 - 2.0 * f)
        } else {
            1.0
        };
        if let Some(mat) = materials.get_mut(&holo.material) {
            mat.base_color = Color::srgba(1.0, 1.0, 1.0, alpha * 0.92);
            mat.emissive = holo.tint * (alpha * 0.85);
        }
        let sc = 0.90 + 0.10 * alpha;
        tf.scale = Vec3::splat(sc);
    }

    for (sp, mut tf) in &mut spark_q {
        let u = (t * sp.speed + sp.phase).fract();
        let ease = 1.0 - (1.0 - u).powi(2);
        let sway = (t * 1.8 + sp.phase * 9.0).sin() * 0.04 * u;
        tf.translation = Vec3::new(
            sp.origin.x + sp.drift.x * ease + sway,
            sp.origin.y + sp.rise_h * u,
            sp.origin.z + sp.drift.y * ease,
        );
        tf.rotation = Quat::from_euler(EulerRot::XYZ, t * 1.4, t * 1.7 + sp.phase * 3.0, 0.0);
        let env = if u < 0.18 {
            u / 0.18
        } else {
            ((1.0 - u) / 0.82).powf(1.5)
        };
        tf.scale = Vec3::splat((sp.base_size * env).max(0.001));
    }
}

pub fn grid_to_world(gx: usize, gy: usize) -> Vec3 {
    let half_w = (LAB_W as f32 - 1.0) * 0.5;
    let half_h = (LAB_H as f32 - 1.0) * 0.5;
    Vec3::new(
        (gx as f32 - half_w) * CELL_SIZE,
        0.0,
        (gy as f32 - half_h) * CELL_SIZE,
    )
}

fn dir_to_yaw(dir: LabDir) -> f32 {
    match dir {
        LabDir::Up => 0.0,               // -Z
        LabDir::Down => std::f32::consts::PI, // +Z
        LabDir::Left => FRAC_PI_2,       // -X
        LabDir::Right => -FRAC_PI_2,     // +X
    }
}

/// Converts a camera-relative WASD/Arrow press into the nearest cardinal maze direction
/// based on the user's current 3rd-person orbit yaw!
fn camera_relative_dir(local_dx: f32, local_dz: f32, cam_yaw: f32) -> LabDir {
    let sin_y = cam_yaw.sin();
    let cos_y = cam_yaw.cos();
    // Forward vector along camera view on XZ plane is (-sin_y, -cos_y)
    // Right vector is (cos_y, -sin_y)
    let wx = local_dx * cos_y + (-local_dz) * (-sin_y);
    let wz = local_dx * (-sin_y) + (-local_dz) * (-cos_y);
    if wx.abs() >= wz.abs() {
        if wx > 0.0 {
            LabDir::Right
        } else {
            LabDir::Left
        }
    } else if wz > 0.0 {
        LabDir::Down
    } else {
        LabDir::Up
    }
}

fn spawn_labyrinth_tiles(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lab: &crate::labyrinth::LabyrinthState,
    overlay_mode: VoxelOverlayMode,
    holo_texs: &[Handle<Image>],
) {
    let wall_h = 2.55;
    let deep_wall_h = 3.05;
    let outer_h = 3.35;

    let wall_mesh = meshes.add(Cuboid::new(CELL_SIZE * 0.96, wall_h, CELL_SIZE * 0.96));
    let deep_wall_mesh = meshes.add(Cuboid::new(CELL_SIZE * 0.96, deep_wall_h, CELL_SIZE * 0.96));
    let outer_mesh = meshes.add(Cuboid::new(CELL_SIZE * 0.98, outer_h, CELL_SIZE * 0.98));
    let plinth_mesh = meshes.add(Cuboid::new(CELL_SIZE * 1.0, 0.26, CELL_SIZE * 1.0));
    let cap_mesh = meshes.add(Cuboid::new(CELL_SIZE * 0.99, 0.14, CELL_SIZE * 0.99));
    let seam_mesh = meshes.add(Cuboid::new(CELL_SIZE * 0.985, 0.09, CELL_SIZE * 0.985));
    // Hollow Welcome-Screen style copper wall frame meshes (4 corner pillars + tinted glass core + holo card!)
    let corner_pillar_std = meshes.add(Cuboid::new(0.28, wall_h, 0.28));
    let corner_pillar_deep = meshes.add(Cuboid::new(0.28, deep_wall_h, 0.28));
    let hollow_glass_std = meshes.add(Cuboid::new(CELL_SIZE * 0.74, wall_h - 0.34, CELL_SIZE * 0.74));
    let hollow_glass_deep = meshes.add(Cuboid::new(CELL_SIZE * 0.74, deep_wall_h - 0.34, CELL_SIZE * 0.74));
    let holo_quad = meshes.add(Rectangle::new(1.54, 1.54));
    let spark_mesh = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let floor_biome_strip = meshes.add(Cuboid::new(CELL_SIZE * 0.86, 0.024, CELL_SIZE * 0.86));

    let barrier_mesh = meshes.add(Cuboid::new(CELL_SIZE * 0.92, 2.25, CELL_SIZE * 0.92));
    let barrier_slat = meshes.add(Cuboid::new(CELL_SIZE * 0.95, 0.10, CELL_SIZE * 0.95));

    let shard_mesh = meshes.add(Cuboid::new(0.56, 0.56, 0.56));
    let shard_ring = meshes.add(Cuboid::new(0.76, 0.09, 0.76));

    // Real PBR Metallic Burnished Copper Materials
    let copper_wall_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.84, 0.46, 0.22),
        metallic: 0.90,
        perceptual_roughness: 0.24,
        ..default()
    });
    let copper_outer_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.56, 0.28, 0.13),
        metallic: 0.88,
        perceptual_roughness: 0.30,
        ..default()
    });
    let copper_plinth_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.26, 0.12, 0.06),
        metallic: 0.82,
        perceptual_roughness: 0.42,
        ..default()
    });
    let copper_cap_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.96, 0.68, 0.45),
        metallic: 0.94,
        perceptual_roughness: 0.18,
        ..default()
    });
    // Wall seam glow shifts subtly to match VEXPL's live 3D VIEW mode!
    let (seam_col, seam_em) = match overlay_mode {
        VoxelOverlayMode::Heat => (
            Color::srgb(1.0, 0.42, 0.72),
            LinearRgba::new(1.35, 0.36, 0.78, 1.0),
        ),
        VoxelOverlayMode::Size => (
            Color::srgb(0.20, 0.88, 0.95),
            LinearRgba::new(0.24, 1.05, 1.25, 1.0),
        ),
        VoxelOverlayMode::Git => {
            if lab.vexpl_git_dirty > 0 {
                (
                    Color::srgb(0.98, 0.72, 0.18),
                    LinearRgba::new(1.15, 0.68, 0.12, 1.0),
                )
            } else {
                (
                    Color::srgb(0.32, 0.90, 0.66),
                    LinearRgba::new(0.28, 1.05, 0.68, 1.0),
                )
            }
        }
        VoxelOverlayMode::Standard => (
            Color::srgb(0.95, 0.54, 0.24),
            LinearRgba::new(0.72, 0.30, 0.09, 1.0),
        ),
    };
    let copper_seam_mat = materials.add(StandardMaterial {
        base_color: seam_col,
        emissive: seam_em,
        unlit: false,
        ..default()
    });

    // Translucent HDR Amber AI Barrier
    let barrier_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.98, 0.66, 0.12, 0.48),
        emissive: LinearRgba::new(1.35, 0.72, 0.08, 1.0),
        alpha_mode: AlphaMode::Blend,
        metallic: 0.2,
        perceptual_roughness: 0.15,
        ..default()
    });
    let barrier_slat_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.85, 0.32),
        emissive: LinearRgba::new(2.2, 1.35, 0.20, 1.0),
        ..default()
    });

    // Spinning HDR Amber Ammo Shards
    let shard_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.99, 0.76, 0.18),
        emissive: LinearRgba::new(2.4, 1.45, 0.18, 1.0),
        metallic: 0.65,
        perceptual_roughness: 0.16,
        ..default()
    });

    // Emerald Exit Portal Materials
    let exit_frame_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.90, 0.68),
        emissive: LinearRgba::new(0.45, 1.95, 1.25, 1.0),
        metallic: 0.7,
        perceptual_roughness: 0.18,
        ..default()
    });
    let exit_core_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.65, 1.0, 0.85),
        emissive: LinearRgba::new(0.9, 3.2, 2.0, 1.0),
        ..default()
    });

    // Shared translucent dark-void chamber glass inside hollow holographic copper walls
    let hollow_void_glass_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.03, 0.06, 0.11, 0.44),
        alpha_mode: AlphaMode::Blend,
        metallic: 0.25,
        perceptual_roughness: 0.12,
        ..default()
    });

    // Pre-build 4 quadrant biome accent materials (seam + subtle floor tint + spark) from real VEXPL folders!
    let mut quad_biome_rgb = [[56u8, 189, 248]; 4];
    let mut quad_deep = [false; 4];
    for q in 0..4usize {
        if let Some(sec) = lab.sectors.iter().find(|s| s.quadrant == q) {
            quad_biome_rgb[q] = if sec.is_hot && overlay_mode == VoxelOverlayMode::Heat {
                [244, 114, 182]
            } else {
                sec.biome.rgb()
            };
            quad_deep[q] = sec.max_sub_depth >= 3;
        }
    }
    let quad_seam_mats: Vec<Handle<StandardMaterial>> = quad_biome_rgb
        .iter()
        .map(|&[r, g, b]| {
            let (fr, fg, fb) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            materials.add(StandardMaterial {
                base_color: Color::srgb(fr, fg, fb),
                emissive: LinearRgba::new(fr * 1.45, fg * 1.45, fb * 1.45, 1.0),
                ..default()
            })
        })
        .collect();
    let quad_floor_mats: Vec<Handle<StandardMaterial>> = quad_biome_rgb
        .iter()
        .map(|&[r, g, b]| {
            let (fr, fg, fb) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            materials.add(StandardMaterial {
                base_color: Color::srgba(fr * 0.28, fg * 0.28, fb * 0.28, 0.22),
                emissive: LinearRgba::new(fr * 0.10, fg * 0.10, fb * 0.10, 1.0),
                alpha_mode: AlphaMode::Blend,
                ..default()
            })
        })
        .collect();
    let quad_spark_mats: Vec<Handle<StandardMaterial>> = quad_biome_rgb
        .iter()
        .map(|&[r, g, b]| {
            let (fr, fg, fb) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            materials.add(StandardMaterial {
                base_color: Color::srgb(fr, fg, fb),
                emissive: LinearRgba::new(fr * 3.0, fg * 3.0, fb * 3.0, 1.0),
                ..default()
            })
        })
        .collect();

    for gy in 0..LAB_H {
        for gx in 0..LAB_W {
            let wp = grid_to_world(gx, gy);
            let q = crate::labyrinth::LabyrinthState::quadrant_of(gx, gy);
            match lab.cell(gx, gy) {
                LabCell::Floor => {
                    // Subtle biome-tinted floor tiles so crossing between real VEXPL folder zones feels unmistakable!
                    if (gx + gy) % 2 == 0 {
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(floor_biome_strip.clone()),
                            MeshMaterial3d(quad_floor_mats[q].clone()),
                            Transform::from_xyz(wp.x, 0.012, wp.z),
                        ));
                    }
                }
                LabCell::CopperWall => {
                    let is_outer = gx == 0 || gy == 0 || gx + 1 == LAB_W || gy + 1 == LAB_H;
                    let is_deep = !is_outer && quad_deep[q];
                    let h = if is_outer {
                        outer_h
                    } else if is_deep {
                        deep_wall_h
                    } else {
                        wall_h
                    };
                    let is_holo_window = !is_outer && ((gx + gy) % 2 == 0) && !holo_texs.is_empty();

                    // Base copper plinth & top cap on every wall
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        Mesh3d(plinth_mesh.clone()),
                        MeshMaterial3d(copper_plinth_mat.clone()),
                        Transform::from_xyz(wp.x, 0.13, wp.z),
                    ));
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        Mesh3d(cap_mesh.clone()),
                        MeshMaterial3d(copper_cap_mat.clone()),
                        Transform::from_xyz(wp.x, h + 0.07, wp.z),
                    ));

                    if is_holo_window {
                        // Hollow Burnished Copper Voxel Frame showing live VEXPL Welcome-Screen Holographic Code Cards!
                        let p_mesh = if is_deep {
                            corner_pillar_deep.clone()
                        } else {
                            corner_pillar_std.clone()
                        };
                        let off = CELL_SIZE * 0.42;
                        for &dx in &[-off, off] {
                            for &dz in &[-off, off] {
                                commands.spawn((
                                    Labyrinth3dEntity,
                                    LabyrinthTileEntity,
                                    Mesh3d(p_mesh.clone()),
                                    MeshMaterial3d(copper_wall_mat.clone()),
                                    Transform::from_xyz(wp.x + dx, h * 0.5, wp.z + dz),
                                ));
                            }
                        }
                        // Dark translucent glass core + biome seam bezel
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(if is_deep {
                                hollow_glass_deep.clone()
                            } else {
                                hollow_glass_std.clone()
                            }),
                            MeshMaterial3d(hollow_void_glass_mat.clone()),
                            Transform::from_xyz(wp.x, h * 0.5, wp.z),
                        ));
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(seam_mesh.clone()),
                            MeshMaterial3d(quad_seam_mats[q].clone()),
                            Transform::from_xyz(wp.x, 0.28, wp.z),
                        ));
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(seam_mesh.clone()),
                            MeshMaterial3d(quad_seam_mats[q].clone()),
                            Transform::from_xyz(wp.x, h - 0.04, wp.z),
                        ));

                        // Upward-phasing Welcome-Screen Holographic Code/File Card inside the copper wall
                        // (two orthogonal planes so it's razor-sharp from EVERY camera orbit angle!)
                        let [br, bg, bb] = quad_biome_rgb[q];
                        let tint = LinearRgba::new(
                            br as f32 / 255.0,
                            bg as f32 / 255.0,
                            bb as f32 / 255.0,
                            1.0,
                        );
                        let tex = holo_texs[(gx * 3 + gy * 5) % holo_texs.len()].clone();
                        let holo_mat = materials.add(StandardMaterial {
                            base_color: Color::srgba(1.0, 1.0, 1.0, 0.0),
                            base_color_texture: Some(tex),
                            emissive: tint * 0.75,
                            alpha_mode: AlphaMode::Blend,
                            unlit: true,
                            cull_mode: None,
                            ..default()
                        });
                        let seed_phase = ((gx * 19 + gy * 37) % 100) as f32 / 100.0;
                        for rot_y in [0.0_f32, FRAC_PI_2] {
                            commands.spawn((
                                Labyrinth3dEntity,
                                LabyrinthTileEntity,
                                LabyrinthWallHolo {
                                    base_y: h * 0.52,
                                    travel_h: 0.78,
                                    phase: seed_phase,
                                    speed: 0.18,
                                    material: holo_mat.clone(),
                                    tint,
                                },
                                Mesh3d(holo_quad.clone()),
                                MeshMaterial3d(holo_mat.clone()),
                                Transform::from_xyz(wp.x, h * 0.52, wp.z)
                                    .with_rotation(Quat::from_rotation_y(rot_y)),
                            ));
                        }

                        // 2 delicate rising luminous voxel sparks lifting off the top of the wall hologram
                        for si in 0..2usize {
                            let sp_phase = (seed_phase + si as f32 * 0.5).fract();
                            let ox = if si == 0 { -0.35 } else { 0.35 };
                            let oz = if si == 0 { 0.25 } else { -0.25 };
                            commands.spawn((
                                Labyrinth3dEntity,
                                LabyrinthTileEntity,
                                LabyrinthWallSpark {
                                    origin: Vec3::new(wp.x + ox, h * 0.62, wp.z + oz),
                                    drift: Vec2::new(ox * 0.4, oz * 0.4),
                                    phase: sp_phase,
                                    speed: 0.30,
                                    rise_h: 0.85,
                                    base_size: 0.055,
                                },
                                Mesh3d(spark_mesh.clone()),
                                MeshMaterial3d(quad_spark_mats[q].clone()),
                                Transform::from_xyz(wp.x + ox, h * 0.62, wp.z + oz)
                                    .with_scale(Vec3::splat(0.01)),
                            ));
                        }
                    } else {
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(if is_outer {
                                outer_mesh.clone()
                            } else if is_deep {
                                deep_wall_mesh.clone()
                            } else {
                                wall_mesh.clone()
                            }),
                            MeshMaterial3d(if is_outer {
                                copper_outer_mat.clone()
                            } else {
                                copper_wall_mat.clone()
                            }),
                            Transform::from_xyz(wp.x, h * 0.5, wp.z),
                        ));
                        if !is_outer {
                            commands.spawn((
                                Labyrinth3dEntity,
                                LabyrinthTileEntity,
                                Mesh3d(seam_mesh.clone()),
                                MeshMaterial3d(if overlay_mode == VoxelOverlayMode::Standard {
                                    quad_seam_mats[q].clone()
                                } else {
                                    copper_seam_mat.clone()
                                }),
                                Transform::from_xyz(wp.x, h * 0.52, wp.z),
                            ));
                        }
                    }
                }
                LabCell::AmberBarrier { ttl } => {
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        Mesh3d(barrier_mesh.clone()),
                        MeshMaterial3d(barrier_mat.clone()),
                        Transform::from_xyz(wp.x, 1.15, wp.z),
                    ));
                    for sy in [0.45_f32, 1.15, 1.85] {
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(barrier_slat.clone()),
                            MeshMaterial3d(barrier_slat_mat.clone()),
                            Transform::from_xyz(wp.x, sy, wp.z),
                        ));
                    }
                    // Physical 3D step-countdown gauge along the top of the barrier (1..=BARRIER_TTL_TURNS)
                    let pip_mesh = meshes.add(Cuboid::new(0.18, 0.24, 0.28));
                    let pip_dim_mat = materials.add(StandardMaterial {
                        base_color: Color::srgb(0.16, 0.12, 0.08),
                        metallic: 0.5,
                        perceptual_roughness: 0.6,
                        ..default()
                    });
                    let total_pips = BARRIER_TTL_TURNS as usize;
                    let step_x = 0.24_f32;
                    let start_x = wp.x - (total_pips as f32 - 1.0) * 0.5 * step_x;
                    for p in 0..total_pips {
                        let lit = p < (ttl as usize);
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(pip_mesh.clone()),
                            MeshMaterial3d(if lit {
                                barrier_slat_mat.clone()
                            } else {
                                pip_dim_mat.clone()
                            }),
                            Transform::from_xyz(start_x + p as f32 * step_x, 2.48, wp.z),
                        ));
                    }
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        PointLight {
                            color: Color::srgb(1.0, 0.72, 0.18),
                            intensity: 24000.0,
                            range: 6.5,
                            shadows_enabled: false,
                            ..default()
                        },
                        Transform::from_xyz(wp.x, 1.3, wp.z),
                    ));
                }
                LabCell::Exit => {
                    // Towering Copper & Emerald Archway containing a spinning 6-sided VEXPL Voxel Cube!
                    let pillar_m = meshes.add(Cuboid::new(0.30, 3.25, 0.30));
                    let lintel_m = meshes.add(Cuboid::new(2.08, 0.30, 0.36));
                    let core_m = meshes.add(Cuboid::new(0.84, 0.84, 0.84));
                    let edge_x = meshes.add(Cuboid::new(0.94, 0.075, 0.075));
                    let edge_y = meshes.add(Cuboid::new(0.075, 0.94, 0.075));
                    let edge_z = meshes.add(Cuboid::new(0.075, 0.075, 0.94));
                    let pad_m = meshes.add(Cuboid::new(2.1, 0.08, 2.1));
                    let dark_voxel_mat = materials.add(StandardMaterial {
                        base_color: Color::srgb(0.04, 0.10, 0.12),
                        metallic: 0.65,
                        perceptual_roughness: 0.22,
                        ..default()
                    });
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        Mesh3d(pad_m),
                        MeshMaterial3d(exit_frame_mat.clone()),
                        Transform::from_xyz(wp.x, 0.04, wp.z),
                    ));
                    for dx in [-0.88_f32, 0.88] {
                        commands.spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            Mesh3d(pillar_m.clone()),
                            MeshMaterial3d(copper_wall_mat.clone()),
                            Transform::from_xyz(wp.x + dx, 1.62, wp.z),
                        ));
                    }
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        Mesh3d(lintel_m),
                        MeshMaterial3d(copper_cap_mat.clone()),
                        Transform::from_xyz(wp.x, 3.25, wp.z),
                    ));
                    // Spinning 6-sided VEXPL Voxel Cube Exit Beacon
                    commands
                        .spawn((
                            Labyrinth3dEntity,
                            LabyrinthTileEntity,
                            LabyrinthExitCore3d,
                            Transform::from_xyz(wp.x, 1.62, wp.z),
                            Visibility::Inherited,
                        ))
                        .with_children(|p| {
                            p.spawn((
                                Mesh3d(core_m),
                                MeshMaterial3d(dark_voxel_mat),
                                Transform::IDENTITY,
                            ));
                            let e = 0.44_f32;
                            for &sy in &[-e, e] {
                                for &sz in &[-e, e] {
                                    p.spawn((
                                        Mesh3d(edge_x.clone()),
                                        MeshMaterial3d(exit_core_mat.clone()),
                                        Transform::from_xyz(0.0, sy, sz),
                                    ));
                                }
                                for &sx in &[-e, e] {
                                    p.spawn((
                                        Mesh3d(edge_z.clone()),
                                        MeshMaterial3d(exit_core_mat.clone()),
                                        Transform::from_xyz(sx, sy, 0.0),
                                    ));
                                }
                            }
                            for &sx in &[-e, e] {
                                for &sz in &[-e, e] {
                                    p.spawn((
                                        Mesh3d(edge_y.clone()),
                                        MeshMaterial3d(exit_core_mat.clone()),
                                        Transform::from_xyz(sx, 0.0, sz),
                                    ));
                                }
                            }
                        });
                    commands.spawn((
                        Labyrinth3dEntity,
                        LabyrinthTileEntity,
                        PointLight {
                            color: Color::srgb(0.45, 0.98, 0.74),
                            intensity: 88000.0,
                            range: 14.5,
                            shadows_enabled: false,
                            ..default()
                        },
                        Transform::from_xyz(wp.x, 2.2, wp.z),
                    ));
                }
            }
        }
    }

    // Spawn Spinning 3D VEXPL File Shards (Real workspace files -> Ammo Pickups!)
    for (idx, sh) in lab.shards.iter().enumerate() {
        let wp = grid_to_world(sh.x, sh.y);
        let [sr, sg, sb] = sh.rgb;
        let (fr, fg, fb) = (sr as f32 / 255.0, sg as f32 / 255.0, sb as f32 / 255.0);
        let custom_shard_mat = if sh.tag == "SHARD" {
            shard_mat.clone()
        } else {
            materials.add(StandardMaterial {
                base_color: Color::srgb(fr, fg, fb),
                emissive: LinearRgba::new(fr * 2.4, fg * 2.4, fb * 2.4, 1.0),
                metallic: 0.65,
                perceptual_roughness: 0.16,
                ..default()
            })
        };
        commands
            .spawn((
                Labyrinth3dEntity,
                LabyrinthTileEntity,
                LabyrinthShard3d {
                    base_y: 1.05,
                    phase: idx as f32 * 1.4,
                },
                Mesh3d(shard_mesh.clone()),
                MeshMaterial3d(custom_shard_mat.clone()),
                Transform::from_xyz(wp.x, 1.05, wp.z),
            ))
            .with_children(|p| {
                p.spawn((
                    Mesh3d(shard_ring.clone()),
                    MeshMaterial3d(custom_shard_mat),
                    Transform::IDENTITY,
                ));
                p.spawn((
                    PointLight {
                        color: Color::srgb(fr, fg, fb),
                        intensity: 28000.0,
                        range: 7.5,
                        shadows_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.4, 0.0),
                ));
            });
    }

    // Spawn 3D Hollow-Copper-Frame AI Sentinel Enemies (thick copper outer square + top connector tab
    // + pitch-black hollow void + floating centered copper-rimmed inner voxel core glowing in agent color!)
    let frame_outer = 1.62_f32;
    let frame_t = 0.28_f32;
    let frame_d = 0.34_f32;
    let inner_span = frame_outer - frame_t * 2.0; // 1.06

    let horiz_bar = meshes.add(Cuboid::new(frame_outer, frame_t, frame_d));
    let vert_bar = meshes.add(Cuboid::new(frame_t, inner_span, frame_d));
    let void_plate = meshes.add(Cuboid::new(inner_span - 0.02, inner_span - 0.02, 0.08));
    let inner_core_mesh = meshes.add(Cuboid::new(0.42, 0.42, 0.42));
    let inner_rim_x = meshes.add(Cuboid::new(0.48, 0.055, 0.48));
    let inner_rim_y = meshes.add(Cuboid::new(0.055, 0.48, 0.48));

    let sentinel_copper_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.58, 0.36),
        metallic: 0.93,
        perceptual_roughness: 0.19,
        emissive: LinearRgba::new(0.14, 0.06, 0.02, 1.0),
        ..default()
    });
    let sentinel_copper_hi = materials.add(StandardMaterial {
        base_color: Color::srgb(0.98, 0.74, 0.54),
        metallic: 0.96,
        perceptual_roughness: 0.14,
        ..default()
    });
    let pitch_black_void_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.008, 0.010, 0.015),
        unlit: true,
        ..default()
    });

    for (idx, s) in lab.sentinels.iter().enumerate() {
        let wp = grid_to_world(s.x, s.y);
        let [r, g, b] = s.rgb;
        let fr = r as f32 / 255.0;
        let fg = g as f32 / 255.0;
        let fb = b as f32 / 255.0;
        let agent_core_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(
                (fr * 0.55 + 0.40).min(1.0),
                (fg * 0.55 + 0.26).min(1.0),
                (fb * 0.55 + 0.16).min(1.0),
            ),
            metallic: 0.72,
            perceptual_roughness: 0.18,
            emissive: LinearRgba::new(fr * 2.1, fg * 2.1, fb * 2.1, 1.0),
            ..default()
        });
        let start_pos = Vec3::new(wp.x, 1.18, wp.z);
        let half_edge = (frame_outer - frame_t) * 0.5;
        let enemy_scale = match s.kind {
            AnnoyanceKind::BloatHog => 1.24,
            AnnoyanceKind::StaleJunk => 0.88,
            _ => 1.0,
        };
        commands
            .spawn((
                Labyrinth3dEntity,
                LabyrinthTileEntity,
                LabyrinthSentinel3d {
                    index: idx,
                    current_pos: start_pos,
                },
                Transform::from_translation(start_pos).with_scale(Vec3::splat(enemy_scale)),
                Visibility::Inherited,
            ))
            .with_children(|p| {
                // Thick 90-degree Burnished Copper Outer Hollow Square Frame
                p.spawn((
                    Mesh3d(horiz_bar.clone()),
                    MeshMaterial3d(sentinel_copper_mat.clone()),
                    Transform::from_xyz(0.0, half_edge, 0.0),
                ));
                p.spawn((
                    Mesh3d(horiz_bar.clone()),
                    MeshMaterial3d(sentinel_copper_mat.clone()),
                    Transform::from_xyz(0.0, -half_edge, 0.0),
                ));
                p.spawn((
                    Mesh3d(vert_bar.clone()),
                    MeshMaterial3d(sentinel_copper_mat.clone()),
                    Transform::from_xyz(-half_edge, 0.0, 0.0),
                ));
                p.spawn((
                    Mesh3d(vert_bar.clone()),
                    MeshMaterial3d(sentinel_copper_mat.clone()),
                    Transform::from_xyz(half_edge, 0.0, 0.0),
                ));
                // Pitch-black recessed void backing so the hollow square contrast reads razor-sharp
                p.spawn((
                    Mesh3d(void_plate.clone()),
                    MeshMaterial3d(pitch_black_void_mat.clone()),
                    Transform::IDENTITY,
                ));
                // Centered Floating Copper-Rimmed Inner Voxel Core Cube (glowing in agent's VEXPL color!)
                p.spawn((
                    Mesh3d(inner_core_mesh.clone()),
                    MeshMaterial3d(agent_core_mat),
                    Transform::IDENTITY,
                ));
                for &ry in &[-0.22_f32, 0.22] {
                    p.spawn((
                        Mesh3d(inner_rim_x.clone()),
                        MeshMaterial3d(sentinel_copper_hi.clone()),
                        Transform::from_xyz(0.0, ry, 0.0),
                    ));
                }
                for &rx in &[-0.22_f32, 0.22] {
                    p.spawn((
                        Mesh3d(inner_rim_y.clone()),
                        MeshMaterial3d(sentinel_copper_hi.clone()),
                        Transform::from_xyz(rx, 0.0, 0.0),
                    ));
                }
                p.spawn((
                    PointLight {
                        color: Color::srgb(fr, fg, fb),
                        intensity: 58000.0,
                        range: 11.5,
                        shadows_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(0.0, 0.2, 0.45),
                ));
            });
    }

    // Authentic VEXPL Optical Refractive Glass Pipe Network (100% physically connected via 90° glass
    // elbows, vertical risers, and machined copper docking flanges straight into the copper walls & Exit Portal!)
    let pipe_y = 4.25_f32;
    let outer_r = 0.175_f32;
    let inner_r = 0.068_f32;
    let wall_dock_y = outer_h + 0.08;

    let (base_col, core_em) = match overlay_mode {
        VoxelOverlayMode::Git if lab.vexpl_git_dirty > 0 => (
            Color::srgb(0.98, 0.72, 0.18),
            LinearRgba::new(1.85, 1.05, 0.16, 1.0),
        ),
        VoxelOverlayMode::Git => (
            Color::srgb(0.28, 0.92, 0.68),
            LinearRgba::new(0.40, 1.85, 1.15, 1.0),
        ),
        VoxelOverlayMode::Size => (
            Color::srgb(0.14, 0.88, 0.98),
            LinearRgba::new(0.22, 1.95, 2.35, 1.0),
        ),
        VoxelOverlayMode::Heat => (
            Color::srgb(1.0, 0.42, 0.68),
            LinearRgba::new(2.25, 0.55, 1.15, 1.0),
        ),
        VoxelOverlayMode::Standard => (
            Color::srgb(0.32, 0.80, 1.0),
            LinearRgba::new(0.45, 1.45, 2.15, 1.0),
        ),
    };
    let lin = LinearRgba::from(base_col);
    let glass_pipe_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.86, 0.95, 1.0, 0.28),
        emissive: lin * 0.24,
        specular_transmission: 0.88,
        ior: 1.50,
        thickness: 0.36,
        attenuation_color: base_col,
        attenuation_distance: 0.78,
        perceptual_roughness: 0.04,
        metallic: 0.0,
        reflectance: 0.96,
        clearcoat: 1.0,
        ..default()
    });
    let pipe_core_mat = materials.add(StandardMaterial {
        base_color: base_col,
        emissive: core_em,
        perceptual_roughness: 0.12,
        ..default()
    });
    let flange_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.92, 0.60, 0.38),
        metallic: 0.94,
        perceptual_roughness: 0.18,
        ..default()
    });

    let joint_glass_mesh = meshes.add(Sphere::new(outer_r * 1.02).mesh().uv(24, 16));
    let joint_core_mesh = meshes.add(Sphere::new(inner_r * 1.08).mesh().uv(16, 12));
    let flange_mesh = meshes.add(Cylinder::new(outer_r * 1.44, 0.14).mesh().resolution(24));

    let spawn_pipe_seg = |commands: &mut Commands,
                          meshes: &mut Assets<Mesh>,
                          a: Vec3,
                          b: Vec3,
                          flange_a: bool,
                          flange_b: bool| {
        let delta = b - a;
        let len = delta.length();
        if len < 0.02 {
            return;
        }
        let dir = delta / len;
        let mid = (a + b) * 0.5;
        let rot = Quat::from_rotation_arc(Vec3::Y, dir);
        let outer_m = meshes.add(Cylinder::new(outer_r, len).mesh().resolution(24));
        let inner_m = meshes.add(Cylinder::new(inner_r, len).mesh().resolution(14));
        commands.spawn((
            Labyrinth3dEntity,
            LabyrinthTileEntity,
            Mesh3d(inner_m),
            MeshMaterial3d(pipe_core_mat.clone()),
            Transform::from_translation(mid).with_rotation(rot),
        ));
        commands.spawn((
            Labyrinth3dEntity,
            LabyrinthTileEntity,
            Mesh3d(outer_m),
            MeshMaterial3d(glass_pipe_mat.clone()),
            Transform::from_translation(mid).with_rotation(rot),
        ));
        if flange_a {
            commands.spawn((
                Labyrinth3dEntity,
                LabyrinthTileEntity,
                Mesh3d(flange_mesh.clone()),
                MeshMaterial3d(flange_mat.clone()),
                Transform::from_translation(a + dir * 0.08).with_rotation(rot),
            ));
        }
        if flange_b {
            commands.spawn((
                Labyrinth3dEntity,
                LabyrinthTileEntity,
                Mesh3d(flange_mesh.clone()),
                MeshMaterial3d(flange_mat.clone()),
                Transform::from_translation(b - dir * 0.08).with_rotation(rot),
            ));
        }
    };

    let spawn_glass_joint = |commands: &mut Commands, pos: Vec3| {
        commands.spawn((
            Labyrinth3dEntity,
            LabyrinthTileEntity,
            Mesh3d(joint_core_mesh.clone()),
            MeshMaterial3d(pipe_core_mat.clone()),
            Transform::from_translation(pos),
        ));
        commands.spawn((
            Labyrinth3dEntity,
            LabyrinthTileEntity,
            Mesh3d(joint_glass_mesh.clone()),
            MeshMaterial3d(glass_pipe_mat.clone()),
            Transform::from_translation(pos),
        ));
    };

    let west_x = grid_to_world(0, 0).x;
    let east_x = grid_to_world(LAB_W - 1, 0).x;
    let north_z = grid_to_world(0, 0).z;
    let south_z = grid_to_world(0, LAB_H - 1).z;

    let z_rows = [3usize, 7, 11];
    let x_cols = [4usize, 9, 14];

    // 3 East-West refractive glass trunks, each dropping 90° into the West & East copper walls with flanges
    for &gy in &z_rows {
        let wz = grid_to_world(0, gy).z;
        let p_w = Vec3::new(west_x, pipe_y, wz);
        let p_e = Vec3::new(east_x, pipe_y, wz);
        spawn_pipe_seg(commands, meshes, p_w, p_e, false, false);
        spawn_glass_joint(commands, p_w);
        spawn_glass_joint(commands, p_e);
        // Vertical risers bolted cleanly into West & East outer copper fortress walls
        spawn_pipe_seg(
            commands,
            meshes,
            p_w,
            Vec3::new(west_x, wall_dock_y, wz),
            false,
            true,
        );
        spawn_pipe_seg(
            commands,
            meshes,
            p_e,
            Vec3::new(east_x, wall_dock_y, wz),
            false,
            true,
        );
    }

    // 3 North-South refractive glass trunks, each dropping 90° into the North & South copper walls with flanges
    for &gx in &x_cols {
        let wx = grid_to_world(gx, 0).x;
        let p_n = Vec3::new(wx, pipe_y, north_z);
        let p_s = Vec3::new(wx, pipe_y, south_z);
        spawn_pipe_seg(commands, meshes, p_n, p_s, false, false);
        spawn_glass_joint(commands, p_n);
        spawn_glass_joint(commands, p_s);
        spawn_pipe_seg(
            commands,
            meshes,
            p_n,
            Vec3::new(wx, wall_dock_y, north_z),
            false,
            true,
        );
        spawn_pipe_seg(
            commands,
            meshes,
            p_s,
            Vec3::new(wx, wall_dock_y, south_z),
            false,
            true,
        );
    }

    // Seamless glass sphere junctions + copper accent rings at every interior 4-way intersection
    for &gx in &x_cols {
        for &gy in &z_rows {
            let wp = grid_to_world(gx, gy);
            let jp = Vec3::new(wp.x, pipe_y, wp.z);
            spawn_glass_joint(commands, jp);
            commands.spawn((
                Labyrinth3dEntity,
                LabyrinthTileEntity,
                Mesh3d(flange_mesh.clone()),
                MeshMaterial3d(flange_mat.clone()),
                Transform::from_translation(jp),
            ));
        }
    }

    // Dedicated connected optical feeder pipe dropping directly into the Emerald Exit Portal archway!
    let exit_wp = grid_to_world(LAB_W - 2, LAB_H - 2);
    let hub_wp = grid_to_world(14, 11);
    let p_hub = Vec3::new(hub_wp.x, pipe_y, hub_wp.z);
    let p_turn = Vec3::new(exit_wp.x, pipe_y, hub_wp.z);
    let p_above_exit = Vec3::new(exit_wp.x, pipe_y, exit_wp.z);
    let p_exit_dock = Vec3::new(exit_wp.x, 3.30, exit_wp.z);
    spawn_pipe_seg(commands, meshes, p_hub, p_turn, false, false);
    spawn_glass_joint(commands, p_turn);
    spawn_pipe_seg(commands, meshes, p_turn, p_above_exit, false, false);
    spawn_glass_joint(commands, p_above_exit);
    spawn_pipe_seg(commands, meshes, p_above_exit, p_exit_dock, false, true);
}

/// Spawns the static obsidian floor, architectural floor grid, and the 3D PBR Metallic Copper
/// NINETENTWO Voxel Player Character.
fn spawn_labyrinth_arena_and_player(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lab: &crate::labyrinth::LabyrinthState,
) {
    let floor_w = LAB_W as f32 * CELL_SIZE + 8.0;
    let floor_h = LAB_H as f32 * CELL_SIZE + 8.0;
    let floor_mesh = meshes.add(Cuboid::new(floor_w, 0.24, floor_h));
    let floor_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.032, 0.048, 0.082),
        metallic: 0.42,
        perceptual_roughness: 0.28,
        ..default()
    });
    commands.spawn((
        Labyrinth3dEntity,
        Mesh3d(floor_mesh),
        MeshMaterial3d(floor_mat),
        Transform::from_xyz(0.0, -0.12, 0.0),
    ));

    // Recessed architectural floor grid lines matching VEXPL
    let grid_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.22, 0.48, 0.68, 0.42),
        emissive: LinearRgba::new(0.08, 0.22, 0.36, 1.0),
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let gx_line = meshes.add(Cuboid::new(LAB_W as f32 * CELL_SIZE, 0.02, 0.045));
    let gz_line = meshes.add(Cuboid::new(0.045, 0.02, LAB_H as f32 * CELL_SIZE));
    let half_w = LAB_W as f32 * CELL_SIZE * 0.5;
    let half_h = LAB_H as f32 * CELL_SIZE * 0.5;
    for i in 0..=LAB_H {
        let z = -half_h + i as f32 * CELL_SIZE;
        commands.spawn((
            Labyrinth3dEntity,
            Mesh3d(gx_line.clone()),
            MeshMaterial3d(grid_mat.clone()),
            Transform::from_xyz(0.0, 0.015, z),
        ));
    }
    for i in 0..=LAB_W {
        let x = -half_w + i as f32 * CELL_SIZE;
        commands.spawn((
            Labyrinth3dEntity,
            Mesh3d(gz_line.clone()),
            MeshMaterial3d(grid_mat.clone()),
            Transform::from_xyz(x, 0.015, 0.0),
        ));
    }

    // Overhead warm-studio directional fill light for rich metallic copper highlights
    commands.spawn((
        Labyrinth3dEntity,
        DirectionalLight {
            illuminance: 4200.0,
            color: Color::srgb(1.0, 0.86, 0.72),
            shadows_enabled: false,
            ..default()
        },
        Transform::from_xyz(14.0, 26.0, 18.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // YOUR 3D VOXEL NINETENTWO CHARACTER (Exact tall hollow-rectangle + stem + crossbar in 3D PBR Metallic Copper!)
    let player_copper_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.94, 0.62, 0.39),
        metallic: 0.94,
        perceptual_roughness: 0.16,
        emissive: LinearRgba::new(0.24, 0.11, 0.04, 1.0),
        ..default()
    });
    let player_trim_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.24, 0.82, 1.0),
        emissive: LinearRgba::new(0.45, 1.85, 2.5, 1.0),
        ..default()
    });

    let wp = grid_to_world(lab.player_x, lab.player_y);
    let start_pos = Vec3::new(wp.x, 0.0, wp.z);
    let bar_t = 0.22_f32;
    let bar_d = 0.32_f32;
    let glyph_w = 1.04_f32;

    commands
        .spawn((
            Labyrinth3dEntity,
            LabyrinthPlayer3d {
                current_pos: start_pos,
                current_yaw: dir_to_yaw(lab.facing),
            },
            Transform::from_translation(start_pos),
            Visibility::Inherited,
        ))
        .with_children(|p| {
            // Top hollow rectangular frame (y = 1.24 .. 2.18)
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(glyph_w, bar_t, bar_d))),
                MeshMaterial3d(player_copper_mat.clone()),
                Transform::from_xyz(0.0, 2.07, 0.0),
            ));
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(glyph_w, bar_t, bar_d))),
                MeshMaterial3d(player_copper_mat.clone()),
                Transform::from_xyz(0.0, 1.35, 0.0),
            ));
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(bar_t, 0.94, bar_d))),
                MeshMaterial3d(player_copper_mat.clone()),
                Transform::from_xyz(-(glyph_w * 0.5 - bar_t * 0.5), 1.71, 0.0),
            ));
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(bar_t, 0.94, bar_d))),
                MeshMaterial3d(player_copper_mat.clone()),
                Transform::from_xyz(glyph_w * 0.5 - bar_t * 0.5, 1.71, 0.0),
            ));
            // Central vertical stem extending from bottom of hollow rectangle down to y = 0.16
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(bar_t, 1.18, bar_d))),
                MeshMaterial3d(player_copper_mat.clone()),
                Transform::from_xyz(0.0, 0.75, 0.0),
            ));
            // Horizontal lower crossbar matching full width (y = 0.62)
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(glyph_w, bar_t, bar_d))),
                MeshMaterial3d(player_copper_mat.clone()),
                Transform::from_xyz(0.0, 0.62, 0.0),
            ));
            // Crisp cyan VEXPL hover base frame at feet
            let ring_s = 1.18_f32;
            let ring_t = 0.055_f32;
            let r_x = meshes.add(Cuboid::new(ring_s, ring_t, ring_t));
            let r_z = meshes.add(Cuboid::new(ring_t, ring_t, ring_s));
            for &sz in &[-ring_s * 0.5, ring_s * 0.5] {
                p.spawn((
                    Mesh3d(r_x.clone()),
                    MeshMaterial3d(player_trim_mat.clone()),
                    Transform::from_xyz(0.0, 0.08, sz),
                ));
            }
            for &sx in &[-ring_s * 0.5, ring_s * 0.5] {
                p.spawn((
                    Mesh3d(r_z.clone()),
                    MeshMaterial3d(player_trim_mat.clone()),
                    Transform::from_xyz(sx, 0.08, 0.0),
                ));
            }
            // Crisp 90-degree forward voxel aim indicator (-Z is facing forward)
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.36, 0.065, 0.14))),
                MeshMaterial3d(player_trim_mat.clone()),
                Transform::from_xyz(0.0, 0.085, -(ring_s * 0.5 + 0.10)),
            ));
            p.spawn((
                Mesh3d(meshes.add(Cuboid::new(0.16, 0.065, 0.16))),
                MeshMaterial3d(player_trim_mat.clone()),
                Transform::from_xyz(0.0, 0.085, -(ring_s * 0.5 + 0.25)),
            ));
            // Dynamic 3D PointLight carried by your character (Cyan normally, Violet when Breach armed!)
            p.spawn((
                LabyrinthPlayerLight,
                PointLight {
                    color: Color::srgb(0.35, 0.85, 1.0),
                    intensity: 72000.0,
                    range: 14.0,
                    shadows_enabled: false,
                    ..default()
                },
                Transform::from_xyz(0.0, 1.55, 0.35),
            ));
        });
}

fn spawn_breach_fx(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lab: &crate::labyrinth::LabyrinthState,
) {
    let beam_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.58, 1.0),
        emissive: LinearRgba::new(3.2, 1.4, 4.5, 1.0),
        ..default()
    });
    let beam_mesh = meshes.add(Cuboid::new(0.42, 0.42, 0.42));
    for &(bx, by) in &lab.last_blast_cells {
        let wp = grid_to_world(bx, by);
        commands.spawn((
            Labyrinth3dEntity,
            LabyrinthFxParticle {
                velocity: Vec3::new(0.0, 0.8, 0.0),
                spin: Vec3::new(5.0, 7.0, 4.0),
                age: 0.0,
                max_age: 0.35,
            },
            Mesh3d(beam_mesh.clone()),
            MeshMaterial3d(beam_mat.clone()),
            Transform::from_xyz(wp.x, 1.25, wp.z),
        ));
    }

    if let Some((sx, sy, was_copper)) = lab.last_blast_shattered {
        let wp = grid_to_world(sx, sy);
        let shard_mat = if was_copper {
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.92, 0.56, 0.28),
                metallic: 0.9,
                perceptual_roughness: 0.22,
                emissive: LinearRgba::new(0.85, 0.35, 0.12, 1.0),
                ..default()
            })
        } else {
            materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.78, 0.20),
                emissive: LinearRgba::new(2.5, 1.4, 0.2, 1.0),
                ..default()
            })
        };
        let chunk = meshes.add(Cuboid::new(0.36, 0.36, 0.36));
        for k in 0..10 {
            let ang = (k as f32 / 10.0) * std::f32::consts::TAU;
            let spd = 2.6 + (k % 3) as f32 * 1.1;
            let vx = ang.cos() * spd;
            let vz = ang.sin() * spd;
            let vy = 3.2 + (k % 4) as f32 * 0.9;
            commands.spawn((
                Labyrinth3dEntity,
                LabyrinthFxParticle {
                    velocity: Vec3::new(vx, vy, vz),
                    spin: Vec3::new(6.0, -5.0, 4.5),
                    age: 0.0,
                    max_age: 0.62,
                },
                Mesh3d(chunk.clone()),
                MeshMaterial3d(shard_mat.clone()),
                Transform::from_xyz(wp.x, 1.2, wp.z),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn labyrinth_3d_sync_and_input_system(
    mut commands: Commands,
    mut contexts: EguiContexts,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut wheel_ev: EventReader<MouseWheel>,
    windows: Query<&Window, With<PrimaryWindow>>,
    platform: Res<PlatformHandle>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut state: ResMut<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut rt: ResMut<Labyrinth3dRuntime>,
    mut clear_color: ResMut<ClearColor>,
    mut cam_q: Query<&mut Transform, With<MainCamera>>,
    mut vexpl_q: Query<
        &mut Visibility,
        (
            Or<(
                With<SceneRootEntity>,
                With<BackdropGridLine>,
                With<BackdropWallpaperQuad>,
            )>,
            Without<Labyrinth3dEntity>,
        ),
    >,
) {
    let dt = time.delta_secs().min(0.08);
    let now = time.elapsed_secs_f64();

    if ui.labyrinth.active_3d_mode
        && !ui
            .widgets
            .is_optional_installed(crate::widgets::OptionalWidgetKind::VoxelLabyrinth)
    {
        ui.labyrinth.active_3d_mode = false;
    }
    state.labyrinth_3d_active = ui.labyrinth.active_3d_mode;

    if !ui.labyrinth.active_3d_mode {
        if rt.spawned {
            for mut vis in &mut vexpl_q {
                *vis = Visibility::Inherited;
            }
            if let Ok(mut cam_tf) = cam_q.get_single_mut() {
                if let Some(saved) = rt.saved_vexpl_cam_tf.take() {
                    *cam_tf = saved;
                } else {
                    *cam_tf = Transform::from_xyz(0.0, 0.0, DEFAULT_CAMERA_Z);
                }
            }
            ui.widgets.backdrop.bump();
            state.needs_rebuild = true;
            rt.cam_initialized = false;
            rt.orbit_dragging = false;
            rt.orbit_prev_cursor = None;
        }
        return;
    }

    if !rt.spawned {
        for mut vis in &mut vexpl_q {
            *vis = Visibility::Hidden;
        }
        if let Ok(cam_tf) = cam_q.get_single() {
            rt.saved_vexpl_cam_tf = Some(*cam_tf);
        }
        clear_color.0 = Color::srgb(0.020, 0.030, 0.054);
        spawn_labyrinth_arena_and_player(&mut commands, &mut meshes, &mut materials, &ui.labyrinth);
        spawn_labyrinth_tiles(
            &mut commands,
            &mut meshes,
            &mut materials,
            &ui.labyrinth,
            state.overlay_mode,
            &rt.holo_texs,
        );
        rt.spawned = true;
        rt.applied_revision = ui.labyrinth.scene_revision;
        rt.applied_blast_at = ui.labyrinth.last_blast_at;
        rt.applied_pipe_pulse_at = ui
            .labyrinth
            .last_pipe_pulse
            .map(|(t, _, _, _)| t)
            .unwrap_or(0.0);
        rt.applied_overlay = Some(state.overlay_mode);
        rt.cam_initialized = false;
        rt.orbit_dragging = false;
        rt.orbit_prev_cursor = None;
        rt.move_hold_timer = 0.0;
    }

    if ui.labyrinth.last_blast_at > rt.applied_blast_at {
        rt.applied_blast_at = ui.labyrinth.last_blast_at;
        spawn_breach_fx(&mut commands, &mut meshes, &mut materials, &ui.labyrinth);
    }

    // Spawn a live glowing VEXPL Pipe Pulse Orb overhead (+ Sentinel Scan beam on Read/Search!)
    if let Some((pt, rgb, is_scan, s_idx)) = ui.labyrinth.last_pipe_pulse {
        if pt > rt.applied_pipe_pulse_at {
            rt.applied_pipe_pulse_at = pt;
            let [r, g, b] = rgb;
            let (fr, fg, fb) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            let orb_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(fr, fg, fb),
                emissive: LinearRgba::new(fr * 3.8, fg * 3.8, fb * 3.8, 1.0),
                ..default()
            });
            let orb_mesh = meshes.add(Sphere::new(0.12).mesh().uv(16, 12));
            let target_wp = ui
                .labyrinth
                .sentinels
                .get(s_idx)
                .map(|s| grid_to_world(s.x, s.y))
                .unwrap_or(Vec3::ZERO);
            // Snap pulse orb strictly inside the nearest actual overhead optical glass pipe row!
            let pipe_z_opts = [
                grid_to_world(0, 3).z,
                grid_to_world(0, 7).z,
                grid_to_world(0, 11).z,
            ];
            let pipe_z = pipe_z_opts
                .into_iter()
                .min_by(|a, b| (a - target_wp.z).abs().total_cmp(&(b - target_wp.z).abs()))
                .unwrap_or(0.0);
            let west_x = grid_to_world(0, 0).x;
            let east_x = grid_to_world(LAB_W - 1, 0).x;
            let start_p = Vec3::new(west_x, 4.25, pipe_z);
            let end_p = Vec3::new(east_x, 4.25, pipe_z);
            commands
                .spawn((
                    Labyrinth3dEntity,
                    LabyrinthPipePulseOrb {
                        start: start_p,
                        end: end_p,
                        age: 0.0,
                        duration: 0.85,
                    },
                    Mesh3d(orb_mesh),
                    MeshMaterial3d(orb_mat.clone()),
                    Transform::from_translation(start_p),
                ))
                .with_children(|p| {
                    p.spawn((
                        PointLight {
                            color: Color::srgb(fr, fg, fb),
                            intensity: 48000.0,
                            range: 9.0,
                            shadows_enabled: false,
                            ..default()
                        },
                        Transform::IDENTITY,
                    ));
                });

            if is_scan {
                let p_wp = grid_to_world(ui.labyrinth.player_x, ui.labyrinth.player_y);
                let delta = p_wp - target_wp;
                let dir_v = delta.normalize_or_zero();
                let beam_len = delta.length().clamp(1.5, 9.0);
                let mid = target_wp + dir_v * (beam_len * 0.5);
                let yaw = dir_v.x.atan2(dir_v.z);
                commands.spawn((
                    Labyrinth3dEntity,
                    LabyrinthFxParticle {
                        velocity: Vec3::ZERO,
                        spin: Vec3::ZERO,
                        age: 0.0,
                        max_age: 0.42,
                    },
                    Mesh3d(meshes.add(Cuboid::new(0.14, 0.14, beam_len))),
                    MeshMaterial3d(orb_mat),
                    Transform::from_xyz(mid.x, 1.22, mid.z).with_rotation(Quat::from_rotation_y(yaw)),
                ));
            }
        }
    }

    let Some(egui_ctx) = contexts.try_ctx_mut() else {
        return;
    };
    let wants_kb = egui_ctx.wants_keyboard_input();
    let pointer_over_ui = state.ui_wants_pointer
        || egui_ctx.is_pointer_over_area()
        || egui_ctx.wants_pointer_input();
    let other_modal_open = ui.show_onboarding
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

    // 1. Mouse Controls: Drag to orbit yaw/pitch, Scroll to zoom, Quick Right-Click to Breach
    let mut wheel_delta = 0.0_f32;
    for ev in wheel_ev.read() {
        wheel_delta += ev.y;
    }
    if !pointer_over_ui && wheel_delta.abs() > 0.001 {
        ui.labyrinth.camera_dist = (ui.labyrinth.camera_dist - wheel_delta * 0.75).clamp(4.8, 15.0);
    }

    let any_drag_just_pressed = mouse_buttons.just_pressed(MouseButton::Left)
        || mouse_buttons.just_pressed(MouseButton::Right)
        || mouse_buttons.just_pressed(MouseButton::Middle);
    let any_drag_pressed = mouse_buttons.pressed(MouseButton::Left)
        || mouse_buttons.pressed(MouseButton::Right)
        || mouse_buttons.pressed(MouseButton::Middle);
    let cursor_now = windows.get_single().ok().and_then(|w| w.cursor_position());

    if any_drag_just_pressed && !pointer_over_ui {
        egui_ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        rt.orbit_dragging = true;
        rt.orbit_prev_cursor = cursor_now;
        rt.orbit_drag_pixels = 0.0;
    }
    if rt.orbit_dragging && any_drag_pressed {
        if let (Some(prev), Some(cur)) = (rt.orbit_prev_cursor, cursor_now) {
            let delta = cur - prev;
            if delta.length() < 220.0 {
                rt.orbit_drag_pixels += delta.length();
                ui.labyrinth.camera_yaw -= delta.x * 0.0068;
                ui.labyrinth.camera_pitch =
                    (ui.labyrinth.camera_pitch + delta.y * 0.0052).clamp(0.28, 1.08);
            }
        }
        rt.orbit_prev_cursor = cursor_now;
    }
    let mut trigger_breach_fire = false;
    if rt.orbit_dragging && !any_drag_pressed {
        let was_quick_click = rt.orbit_drag_pixels < 5.0;
        let right_released = mouse_buttons.just_released(MouseButton::Right);
        let left_released = mouse_buttons.just_released(MouseButton::Left);
        if was_quick_click
            && !pointer_over_ui
            && (right_released || (left_released && ui.labyrinth.breach_armed))
        {
            trigger_breach_fire = true;
        }
        rt.orbit_dragging = false;
        rt.orbit_prev_cursor = None;
    }

    // 2. Keyboard Controls (W/A/S/D or Arrows, Q/E orbit, R reset cam, Space Breach, Esc Exit)
    if !wants_kb && !other_modal_open {
        if keys.just_pressed(KeyCode::Escape) {
            if ui.labyrinth.show_help {
                ui.labyrinth.show_help = false;
                ui.labyrinth.save(&platform.0.config_dir());
            } else {
                ui.labyrinth.active_3d_mode = false;
                state.labyrinth_3d_active = false;
            }
            return;
        }
        if keys.just_pressed(KeyCode::KeyH) && !ui.labyrinth.game_over {
            ui.labyrinth.show_help = !ui.labyrinth.show_help;
            if !ui.labyrinth.show_help {
                ui.labyrinth.save(&platform.0.config_dir());
            }
        }
        if ui.labyrinth.show_help {
            return;
        }
        if keys.pressed(KeyCode::KeyQ) {
            ui.labyrinth.camera_yaw += 1.9 * dt;
        }
        if keys.pressed(KeyCode::KeyE) {
            ui.labyrinth.camera_yaw -= 1.9 * dt;
        }
        if keys.just_pressed(KeyCode::KeyR) {
            ui.labyrinth.camera_yaw = 0.0;
            ui.labyrinth.camera_pitch = 0.64;
            ui.labyrinth.camera_dist = 9.6;
        }
        if keys.just_pressed(KeyCode::Space) {
            trigger_breach_fire = true;
        }
        // Wait 1 full step in place (F) to tick Amber Barrier decay & Sentinel stuns cleanly
        if keys.just_pressed(KeyCode::KeyF) && !ui.labyrinth.game_over {
            let cfg_dir = platform.0.config_dir();
            ui.labyrinth.wait_step(&cfg_dir);
        }
        // Rotate character 90 degrees left/right in place without moving (Z/X or ,/.)
        if !ui.labyrinth.game_over {
            if keys.just_pressed(KeyCode::KeyZ) || keys.just_pressed(KeyCode::Comma) {
                ui.labyrinth.facing = ui.labyrinth.facing.turn_left();
                ui.labyrinth.status_line = format!("Facing {}", ui.labyrinth.facing.short());
            } else if keys.just_pressed(KeyCode::KeyX) || keys.just_pressed(KeyCode::Period) {
                ui.labyrinth.facing = ui.labyrinth.facing.turn_right();
                ui.labyrinth.status_line = format!("Facing {}", ui.labyrinth.facing.short());
            }
        }

        let turn_in_place = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);

        let just_move = if keys.just_pressed(KeyCode::KeyW) || keys.just_pressed(KeyCode::ArrowUp) {
            Some((0.0_f32, -1.0_f32))
        } else if keys.just_pressed(KeyCode::KeyS) || keys.just_pressed(KeyCode::ArrowDown) {
            Some((0.0, 1.0))
        } else if keys.just_pressed(KeyCode::KeyA) || keys.just_pressed(KeyCode::ArrowLeft) {
            Some((-1.0, 0.0))
        } else if keys.just_pressed(KeyCode::KeyD) || keys.just_pressed(KeyCode::ArrowRight) {
            Some((1.0, 0.0))
        } else {
            None
        };

        let held_move = if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
            Some((0.0_f32, -1.0_f32))
        } else if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
            Some((0.0, 1.0))
        } else if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
            Some((-1.0, 0.0))
        } else if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
            Some((1.0, 0.0))
        } else {
            None
        };

        let mut move_input: Option<(f32, f32)> = None;
        if turn_in_place {
            if let Some((lx, lz)) = just_move.or(held_move) {
                if !ui.labyrinth.game_over {
                    let dir = camera_relative_dir(lx, lz, ui.labyrinth.camera_yaw);
                    if ui.labyrinth.facing != dir {
                        ui.labyrinth.facing = dir;
                        ui.labyrinth.status_line = format!("Facing {}", dir.short());
                    }
                }
            }
            rt.move_hold_timer = 0.0;
        } else if let Some(m) = just_move {
            move_input = Some(m);
            rt.move_hold_timer = 0.24;
        } else if let Some(m) = held_move {
            rt.move_hold_timer -= dt;
            if rt.move_hold_timer <= 0.0 {
                move_input = Some(m);
                rt.move_hold_timer = 0.145;
            }
        } else {
            rt.move_hold_timer = 0.0;
        }

        let cfg_dir = platform.0.config_dir();
        if let Some((lx, lz)) = move_input {
            let dir = camera_relative_dir(lx, lz, ui.labyrinth.camera_yaw);
            let roster: Vec<(String, String, [u8; 3])> = ui
                .registered_agents
                .iter()
                .map(|a| {
                    let (rgb, cs, _) = crate::scene::agent_identity_color_and_callsign(&a.name);
                    (cs, a.name.clone(), rgb)
                })
                .collect();
            ui.labyrinth.step_or_breach(dir, now, &roster, &cfg_dir);
        }
    }

    if trigger_breach_fire {
        if ui.labyrinth.ammo > 0 {
            let facing = ui.labyrinth.facing;
            ui.labyrinth.fire_breach(facing, now);
        } else {
            ui.labyrinth.status_line =
                "No ammo — collect glowing 3D File Shards to earn Breach charges!".to_string();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn labyrinth_3d_animate_and_camera_system(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    state: Res<VoxelWorldState>,
    mut ui: ResMut<UiState>,
    mut rt: ResMut<Labyrinth3dRuntime>,
    lab_ents_q: Query<(Entity, Option<&LabyrinthTileEntity>), With<Labyrinth3dEntity>>,
    mut cam_q: Query<(&Camera, &mut Transform), With<MainCamera>>,
    mut player_q: Query<
        (&mut LabyrinthPlayer3d, &mut Transform),
        (
            Without<MainCamera>,
            Without<LabyrinthSentinel3d>,
            Without<LabyrinthShard3d>,
            Without<LabyrinthExitCore3d>,
            Without<LabyrinthFxParticle>,
            Without<LabyrinthPipePulseOrb>,
        ),
    >,
    mut player_light_q: Query<&mut PointLight, With<LabyrinthPlayerLight>>,
    mut sentinel_q: Query<
        (&mut LabyrinthSentinel3d, &mut Transform),
        (
            Without<MainCamera>,
            Without<LabyrinthPlayer3d>,
            Without<LabyrinthShard3d>,
            Without<LabyrinthExitCore3d>,
            Without<LabyrinthFxParticle>,
            Without<LabyrinthPipePulseOrb>,
        ),
    >,
    mut shard_q: Query<
        (&LabyrinthShard3d, &mut Transform),
        (
            Without<MainCamera>,
            Without<LabyrinthPlayer3d>,
            Without<LabyrinthSentinel3d>,
            Without<LabyrinthExitCore3d>,
            Without<LabyrinthFxParticle>,
            Without<LabyrinthPipePulseOrb>,
        ),
    >,
    mut exit_q: Query<
        &mut Transform,
        (
            With<LabyrinthExitCore3d>,
            Without<MainCamera>,
            Without<LabyrinthPlayer3d>,
            Without<LabyrinthSentinel3d>,
            Without<LabyrinthShard3d>,
            Without<LabyrinthFxParticle>,
            Without<LabyrinthPipePulseOrb>,
        ),
    >,
    mut fx_q: Query<
        (Entity, &mut LabyrinthFxParticle, &mut Transform),
        (
            Without<MainCamera>,
            Without<LabyrinthPlayer3d>,
            Without<LabyrinthSentinel3d>,
            Without<LabyrinthShard3d>,
            Without<LabyrinthExitCore3d>,
            Without<LabyrinthPipePulseOrb>,
        ),
    >,
    mut orb_q: Query<
        (Entity, &mut LabyrinthPipePulseOrb, &mut Transform),
        (
            Without<MainCamera>,
            Without<LabyrinthPlayer3d>,
            Without<LabyrinthSentinel3d>,
            Without<LabyrinthShard3d>,
            Without<LabyrinthExitCore3d>,
            Without<LabyrinthFxParticle>,
        ),
    >,
) {
    // Despawn entire 3D labyrinth cleanly when user exits back to VEXPL
    if !ui.labyrinth.active_3d_mode {
        if rt.spawned {
            for (e, _) in &lab_ents_q {
                commands.entity(e).despawn_recursive();
            }
            rt.spawned = false;
        }
        return;
    }

    // Rebuild dynamic tiles when maze changes OR when VEXPL's 3D VIEW mode changes!
    if rt.spawned
        && (rt.applied_revision != ui.labyrinth.scene_revision
            || rt.applied_overlay != Some(state.overlay_mode))
    {
        for (e, tile_opt) in &lab_ents_q {
            if tile_opt.is_some() {
                commands.entity(e).despawn_recursive();
            }
        }
        spawn_labyrinth_tiles(
            &mut commands,
            &mut meshes,
            &mut materials,
            &ui.labyrinth,
            state.overlay_mode,
            &rt.holo_texs,
        );
        rt.applied_revision = ui.labyrinth.scene_revision;
        rt.applied_overlay = Some(state.overlay_mode);
    }

    let dt = time.delta_secs().min(0.08);
    let now = time.elapsed_secs_f64();

    // Animate 3D NINETENTWO Player Character
    let target_player_world = grid_to_world(ui.labyrinth.player_x, ui.labyrinth.player_y);
    let mut focus_player_pos = target_player_world;
    if let Ok((mut pstate, mut ptf)) = player_q.get_single_mut() {
        let lerp_t = (dt * 12.0).min(1.0);
        pstate.current_pos = pstate.current_pos.lerp(target_player_world, lerp_t);
        let target_yaw = dir_to_yaw(ui.labyrinth.facing);
        let mut diff = target_yaw - pstate.current_yaw;
        while diff > std::f32::consts::PI {
            diff -= std::f32::consts::TAU;
        }
        while diff < -std::f32::consts::PI {
            diff += std::f32::consts::TAU;
        }
        pstate.current_yaw += diff * (dt * 14.0).min(1.0);
        let bob = ((now * 3.2).sin() as f32) * 0.08 + 0.10;
        ptf.translation = Vec3::new(pstate.current_pos.x, bob, pstate.current_pos.z);
        ptf.rotation = Quat::from_rotation_y(pstate.current_yaw);
        focus_player_pos = pstate.current_pos;
    }

    if let Ok(mut pl) = player_light_q.get_single_mut() {
        if ui.labyrinth.breach_armed {
            let pulse = ((now * 8.0).sin() as f32) * 0.5 + 0.5;
            pl.color = Color::srgb(0.78, 0.48, 1.0);
            pl.intensity = 72000.0 + pulse * 45000.0;
        } else {
            pl.color = Color::srgb(0.32, 0.86, 1.0);
            pl.intensity = 74000.0;
        }
    }

    // Animate 3D Hollow-Copper-Frame AI Sentinels (face smoothly toward player as they hunt!)
    for (mut s3d, mut stf) in &mut sentinel_q {
        if let Some(s) = ui.labyrinth.sentinels.get(s3d.index) {
            let tw = grid_to_world(s.x, s.y);
            let target = Vec3::new(
                tw.x,
                1.18 + ((now * 3.2 + s3d.index as f64).sin() as f32) * 0.12,
                tw.z,
            );
            s3d.current_pos = s3d.current_pos.lerp(target, (dt * 9.5).min(1.0));
            stf.translation = s3d.current_pos;
            if s.stunned_turns > 0 {
                stf.rotation = Quat::from_euler(
                    EulerRot::YXZ,
                    (now * 9.0) as f32,
                    0.35,
                    ((now * 24.0).sin() as f32) * 0.25,
                );
            } else {
                let to_player = focus_player_pos - s3d.current_pos;
                let face_yaw = to_player.x.atan2(to_player.z);
                stf.rotation = Quat::from_rotation_y(face_yaw);
            }
        }
    }

    // Animate Overhead VEXPL Glass Pipe Pulse Orbs racing across the ceiling conduits!
    for (ent, mut orb, mut tf) in &mut orb_q {
        orb.age += dt;
        let t = (orb.age / orb.duration).clamp(0.0, 1.0);
        if t >= 1.0 {
            commands.entity(ent).despawn_recursive();
            continue;
        }
        tf.translation = orb.start.lerp(orb.end, t);
        tf.rotate_y(8.0 * dt);
        tf.rotate_x(5.0 * dt);
    }

    // Animate Spinning 3D Amber Shards
    for (sh, mut tf) in &mut shard_q {
        tf.translation.y = sh.base_y + ((now * 3.4 + sh.phase as f64).sin() as f32) * 0.18;
        tf.rotation = Quat::from_euler(
            EulerRot::YXZ,
            (now * 2.2 + sh.phase as f64) as f32,
            0.55,
            0.35,
        );
    }

    // Animate Rotating 3D Emerald Exit Portal Core
    for mut etf in &mut exit_q {
        etf.translation.y = 1.6 + ((now * 2.8).sin() as f32) * 0.16;
        etf.rotation = Quat::from_euler(EulerRot::YXZ, (now * 1.9) as f32, (now * 1.3) as f32, 0.0);
    }

    // Animate & Despawn 3D EMP Beam + Shattering Copper/Amber Debris Voxels
    for (ent, mut fx, mut tf) in &mut fx_q {
        fx.age += dt;
        if fx.age >= fx.max_age {
            commands.entity(ent).despawn_recursive();
            continue;
        }
        fx.velocity.y -= 11.5 * dt;
        tf.translation += fx.velocity * dt;
        if tf.translation.y < 0.18 {
            tf.translation.y = 0.18;
            fx.velocity.y = fx.velocity.y.abs() * 0.35;
        }
        tf.rotate_x(fx.spin.x * dt);
        tf.rotate_y(fx.spin.y * dt);
        let scale = (1.0 - fx.age / fx.max_age).clamp(0.05, 1.0);
        tf.scale = Vec3::splat(scale);
    }

    // Smooth 3rd-Person Over-the-Shoulder Chase Camera (Yaw Orbit, Pitch & Scroll Zoom)
    // + Live 3D-to-2D Projection of VEXPL Sectors, Real File Shards, Sentinels & Barrier Step Timers!
    ui.labyrinth.projected_labels.clear();
    if let Ok((camera, mut cam_tf)) = cam_q.get_single_mut() {
        let yaw = ui.labyrinth.camera_yaw;
        let pitch = ui.labyrinth.camera_pitch.clamp(0.28, 1.08);
        let dist = ui.labyrinth.camera_dist.clamp(4.8, 15.0);
        let horiz = dist * pitch.cos();
        let height = dist * pitch.sin() + 1.25;
        let offset = Vec3::new(yaw.sin() * horiz, height, yaw.cos() * horiz);
        let look_ahead = Vec3::new(-yaw.sin() * 1.4, 1.15, -yaw.cos() * 1.4);
        let desired_pos = focus_player_pos + offset;
        let desired_look = focus_player_pos + look_ahead;
        if !rt.cam_initialized {
            rt.cam_pos = desired_pos;
            rt.cam_look = desired_look;
            rt.cam_initialized = true;
        } else {
            let cam_lerp = (dt * 8.5).min(1.0);
            rt.cam_pos = rt.cam_pos.lerp(desired_pos, cam_lerp);
            rt.cam_look = rt.cam_look.lerp(desired_look, cam_lerp);
        }
        *cam_tf = Transform::from_translation(rt.cam_pos).looking_at(rt.cam_look, Vec3::Y);

        let cam_gtf = GlobalTransform::from(*cam_tf);
        let vp_size = camera
            .logical_viewport_size()
            .unwrap_or(Vec2::new(1280.0, 720.0));
        let left_inset = if ui.drawer_open {
            ui.left_panel_width + 24.0
        } else {
            28.0
        };
        let right_inset = if ui.right_panel_open {
            ui.right_panel_width + 24.0
        } else {
            28.0
        };
        let mut labels: Vec<ProjectedLabLabel> = Vec::new();
        let project_pt = |world_pt: Vec3| -> Option<[f32; 2]> {
            let sp = camera.world_to_viewport(&cam_gtf, world_pt).ok()?;
            if sp.x >= left_inset
                && sp.x <= vp_size.x - right_inset
                && sp.y >= 115.0
                && sp.y <= vp_size.y - 54.0
            {
                Some([sp.x, sp.y])
            } else {
                None
            }
        };

        // 1. Real VEXPL Workspace Folder Sectors (4 quadrants)
        let sector_anchors: [(usize, usize); 4] = [(4, 3), (14, 3), (4, 11), (14, 11)];
        for sec in &ui.labyrinth.sectors {
            if let Some(&(ax, ay)) = sector_anchors.get(sec.quadrant) {
                let wp = grid_to_world(ax, ay) + Vec3::new(0.0, 3.65, 0.0);
                if let Some(sp) = project_pt(wp) {
                    let mut sub = format!(
                        "{} · {} · {}",
                        sec.biome.tag(),
                        sec.biome.perk_short(),
                        format_short_bytes(sec.total_bytes)
                    );
                    if sec.git_dirty > 0 {
                        sub.push_str(&format!(" · {} git", sec.git_dirty));
                    }
                    let rgb = if sec.is_hot && state.overlay_mode == VoxelOverlayMode::Heat {
                        [244, 114, 182]
                    } else {
                        sec.biome.rgb()
                    };
                    labels.push(ProjectedLabLabel {
                        kind: ProjectedLabKind::Sector,
                        screen_pos: sp,
                        title: format!("DIR {}/", sec.name),
                        subtitle: sub,
                        rgb,
                    });
                }
            }
        }

        // 2. Active Amber AI Barriers with EXACT Remaining Wait Steps!
        for gy in 0..LAB_H {
            for gx in 0..LAB_W {
                if let LabCell::AmberBarrier { ttl } = ui.labyrinth.cell(gx, gy) {
                    let wp = grid_to_world(gx, gy) + Vec3::new(0.0, 2.95, 0.0);
                    if let Some(sp) = project_pt(wp) {
                        let s = if ttl == 1 { "" } else { "S" };
                        let sub = ui
                            .labyrinth
                            .barrier_sources
                            .get(&(gx, gy))
                            .cloned()
                            .unwrap_or_else(|| "Space=Breach · F=Wait".to_string());
                        labels.push(ProjectedLabLabel {
                            kind: ProjectedLabKind::Barrier,
                            screen_pos: sp,
                            title: format!("BARRIER · {ttl} STEP{s}"),
                            subtitle: sub,
                            rgb: [251, 191, 36],
                        });
                    }
                }
            }
        }

        // 3. Real VEXPL Workspace File Shards
        for sh in &ui.labyrinth.shards {
            let wp = grid_to_world(sh.x, sh.y) + Vec3::new(0.0, 2.15, 0.0);
            if let Some(sp) = project_pt(wp) {
                let sz = format_short_bytes(sh.size_bytes);
                let sub = if sh.tag == "SHARD" {
                    format!("{sz} · +1 AMMO")
                } else {
                    format!("{sz} · {} · +1 AMMO", sh.tag)
                };
                labels.push(ProjectedLabLabel {
                    kind: ProjectedLabKind::FileShard,
                    screen_pos: sp,
                    title: sh.file_name.clone(),
                    subtitle: sub,
                    rgb: sh.rgb,
                });
            }
        }

        // 4. Live AI Sentinels (Agent Callsign + Touched File or Exact Stun Steps!)
        for (i, s) in ui.labyrinth.sentinels.iter().enumerate() {
            let pos_w = sentinel_q
                .iter()
                .find(|(s3, _)| s3.index == i)
                .map(|(s3, _)| s3.current_pos)
                .unwrap_or_else(|| grid_to_world(s.x, s.y));
            let wp = Vec3::new(pos_w.x, 2.55, pos_w.z);
            if let Some(sp) = project_pt(wp) {
                let (sub, rgb) = if s.stunned_turns > 0 {
                    let st = s.stunned_turns;
                    let pl = if st == 1 { "" } else { "S" };
                    (format!("STUNNED · {st} STEP{pl} · HIT TO PURGE"), [192, 132, 252])
                } else if !s.last_file.is_empty() {
                    (s.last_file.clone(), s.rgb)
                } else {
                    (s.kind.role_hint().to_string(), s.rgb)
                };
                let title = if s.max_hp > 1 {
                    format!("[{} · {}/{} HP]", s.callsign, s.hp, s.max_hp)
                } else {
                    format!("[{}] {}", s.callsign, s.actor_name)
                };
                labels.push(ProjectedLabLabel {
                    kind: ProjectedLabKind::Sentinel,
                    screen_pos: sp,
                    title,
                    subtitle: sub,
                    rgb,
                });
            }
        }

        // 5. Emerald Exit Portal
        let exit_wp = grid_to_world(LAB_W - 2, LAB_H - 2) + Vec3::new(0.0, 3.65, 0.0);
        if let Some(sp) = project_pt(exit_wp) {
            labels.push(ProjectedLabLabel {
                kind: ProjectedLabKind::Exit,
                screen_pos: sp,
                title: format!("EXIT -> FLOOR {:02}", ui.labyrinth.floor + 1),
                subtitle: "+1 AMMO".to_string(),
                rgb: [127, 227, 181],
            });
        }

        ui.labyrinth.projected_labels = labels;
    }
}
