use bevy::camera::ScalingMode;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use bevy_egui::{
    EguiContext, EguiContextSettings, EguiMultipassSchedule, EguiPrimaryContextPass,
    PrimaryEguiContext,
};

use crate::map::Map;
use crate::save::{SPAWN, SaveState, Target};
use crate::tools::{Selection, ToolState};

/// Single source of truth for which mode is active.
#[derive(Resource, Default, PartialEq, Eq, Clone, Copy, Debug)]
pub struct ModeState {
    pub mode: EditorMode,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
pub enum EditorMode {
    #[default]
    View3D,
    Edit2D,
}

/// Tag for the 2D orthographic camera.
#[derive(Component)]
pub struct Camera2D;

/// Tag for the 3D perspective camera.
#[derive(Component)]
pub struct Camera3D;

/// Tag for entities that should only be visible in 3D mode.
#[derive(Component)]
pub struct VisibleIn3D;

/// Tag for entities that should only be visible in 2D mode.
#[derive(Component)]
pub struct VisibleIn2D;

/// Target zoom scale for smooth 2D camera zoom (interpolated each frame).
#[derive(Component)]
pub struct Camera2DZoom {
    pub target_scale: f32,
}

pub struct ModePlugin;

impl Plugin for ModePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ModeState>()
            .add_systems(Startup, spawn_cameras)
            .add_systems(Update, toggle_mode)
            .add_systems(
                Update,
                control_2d_camera.run_if(in_mode(EditorMode::Edit2D)),
            )
            .add_systems(
                Update,
                center_2d_camera_on_map
                    .after(toggle_mode)
                    .after(control_2d_camera)
                    .run_if(in_mode(EditorMode::Edit2D)),
            );
    }
}

/// Run condition: only run when in the specified mode.
pub fn in_mode(mode: EditorMode) -> impl FnMut(Res<ModeState>) -> bool + Clone {
    move |state: Res<ModeState>| state.mode == mode
}

// ── Startup: spawn both cameras, 3D visible, 2D hidden ──────────

fn spawn_cameras(mut commands: Commands) {
    // 3D fly camera: transform derived from the FlyCamera state
    let fly = crate::viewport::FlyCamera::default();
    let mut transform = Transform::IDENTITY;
    transform.translation = fly.position;
    transform.rotation =
        Quat::from_axis_angle(Vec3::Y, fly.yaw) * Quat::from_axis_angle(Vec3::X, fly.pitch);
    commands.spawn((
        Camera3d::default(),
        Camera3D,
        Camera {
            is_active: true,
            ..default()
        },
        transform,
        fly,
        // egui renders only for cameras with an EguiContext, so give both
        // cameras one. The 3D camera starts as the primary (egui host).
        EguiContext::default(),
        PrimaryEguiContext,
    ));

    commands.spawn((
        Camera3d::default(),
        Camera2D,
        Camera {
            is_active: false,
            ..default()
        },
        Transform::from_xyz(5.0, 50.0, 5.0).looking_at(Vec3::new(5.0, 0.0, 5.0), Vec3::NEG_Z),
        Projection::Orthographic(OrthographicProjection {
            scale: 0.15,
            near: 0.1,
            far: 1000.0,
            viewport_origin: Vec2::new(0.5, 0.5),
            scaling_mode: ScalingMode::WindowSize,
            ..OrthographicProjection::default_3d()
        }),
        Camera2DZoom { target_scale: 0.15 },
        Visibility::Hidden,
        // egui renders only for cameras with an EguiContext, so both cameras
        // keep one permanently. Only the ACTIVE one carries PrimaryEguiContext
        // (the egui host) plus its multi-pass schedule.
        EguiContext::default(),
        // The app starts in 3D mode, so the (hidden) 2D camera must not capture
        // the pointer here. If it did, bevy_egui would report this camera as a
        // full-screen pointer hit that blocks the 3D height handles until the
        // first Tab. `toggle_mode` keeps this in sync afterwards.
        EguiContextSettings {
            capture_pointer_input: false,
            ..default()
        },
    ));
}

// ── Toggle system: Tab switches mode ─────────────────────────────

fn toggle_mode(
    state: Res<SaveState>,
    input: Option<Res<bevy_egui::input::EguiWantsInput>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut mode_state: ResMut<ModeState>,
    mut drag_state: ResMut<crate::picking::drag::DragState>,
    mut obstacle_drag: ResMut<crate::height_handles::ObstacleDrag>,
    mut cam2d: Query<(Entity, &mut Camera, &mut Visibility), With<Camera2D>>,
    mut cam3d: Query<(Entity, &mut Camera, &mut Visibility), (With<Camera3D>, Without<Camera2D>)>,
    mut egui_settings_2d: Query<&mut EguiContextSettings, With<Camera2D>>,
    mut egui_settings_3d: Query<&mut EguiContextSettings, (With<Camera3D>, Without<Camera2D>)>,
    mut vis2d: Query<
        &mut Visibility,
        (
            With<VisibleIn2D>,
            Without<VisibleIn3D>,
            Without<Camera2D>,
            Without<Camera3D>,
        ),
    >,
    mut vis3d: Query<
        &mut Visibility,
        (
            With<VisibleIn3D>,
            Without<VisibleIn2D>,
            Without<Camera2D>,
            Without<Camera3D>,
        ),
    >,
    dragged: Query<Entity, With<crate::picking::drag::BeingDragged>>,
    mut cursor: Query<&mut CursorOptions>,
) {
    // Inspector uses the same camera and egui handoff as Tab. Never
    // toggle away from 2D for a jump originating there.
    if state.locate.is_some() {
        if mode_state.mode == EditorMode::Edit2D {
            return;
        }
    } else if !keyboard.just_pressed(KeyCode::Tab) || !crate::ui::canvas_keys(input) {
        return;
    }

    // Always restore the cursor on mode switch so it can't get stuck
    // hidden/locked from a 3D look-drag when entering 2D mode.
    if let Ok(mut cursor) = cursor.single_mut() {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }

    mode_state.mode = match mode_state.mode {
        EditorMode::View3D => EditorMode::Edit2D,
        EditorMode::Edit2D => EditorMode::View3D,
    };

    let (show_2d, show_3d) = match mode_state.mode {
        EditorMode::Edit2D => (true, false),
        EditorMode::View3D => (false, true),
    };

    let mut cam2d_entity = None;
    let mut cam3d_entity = None;
    if let Ok((entity, mut camera, mut visibility)) = cam2d.single_mut() {
        cam2d_entity = Some(entity);
        camera.is_active = show_2d;
        *visibility = if show_2d {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Ok((entity, mut camera, mut visibility)) = cam3d.single_mut() {
        cam3d_entity = Some(entity);
        camera.is_active = show_3d;
        *visibility = if show_3d {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    // The inactive camera keeps its EguiContext permanently (moving it makes
    // bevy_egui's WindowToEguiContextMap stale and crashes
    // capture_pointer_input_system), but its egui frame never runs. If it were
    // allowed to capture pointer input, bevy_egui would report the (Pickable-
    // less) camera as a pointer hit that blocks the vertex handles below it.
    // Disable capture on the inactive camera, re-enable on the active one.
    if let Ok(mut settings) = egui_settings_2d.single_mut() {
        settings.capture_pointer_input = show_2d;
    }
    if let Ok(mut settings) = egui_settings_3d.single_mut() {
        settings.capture_pointer_input = show_3d;
    }

    // egui renders only for the primary context's camera, so the primary
    // marker plus its multi-pass schedule live on whichever camera is active.
    // BOTH cameras keep an EguiContext permanently: adding/removing it makes
    // bevy_egui's WindowToEguiContextMap stale for a frame, and
    // capture_pointer_input_system (PostUpdate) panics on the mismatch.
    // Commands apply atomically at the next sync point, so no frame sees two
    // primary contexts or two contexts with the same pass schedule.
    let (active, inactive) = match mode_state.mode {
        EditorMode::Edit2D => (cam2d_entity, cam3d_entity),
        EditorMode::View3D => (cam3d_entity, cam2d_entity),
    };
    if let (Some(active), Some(inactive)) = (active, inactive) {
        commands
            .entity(inactive)
            .remove::<(PrimaryEguiContext, EguiMultipassSchedule)>();
        commands.entity(active).insert((
            PrimaryEguiContext,
            EguiMultipassSchedule::new(EguiPrimaryContextPass),
        ));
    }

    for mut v in &mut vis2d {
        *v = if show_2d {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    for mut v in &mut vis3d {
        *v = if show_3d {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }

    // CRITICAL: Clear drag state to prevent cross-mode ghost dragging
    *drag_state = crate::picking::drag::DragState::default();
    *obstacle_drag = crate::height_handles::ObstacleDrag::default();

    // Abort any in-flight drag (e.g. Tab pressed mid-drag): drop the marker
    // so the handle stops being written to the map / stays tinted.
    for entity in &dragged {
        if let Ok(mut entity_cmds) = commands.get_entity(entity) {
            entity_cmds.remove::<crate::picking::drag::BeingDragged>();
        }
    }
}

// ── 2D camera controls (orthographic pan + smooth zoom) ──────────

// Shared by the camera and plan tools. Reserve the release frame too;
// a tool must never finish a pan as a click or an obstacle stamp.
pub(crate) fn plan_pan(
    mouse: &ButtonInput<MouseButton>,
    keys: &ButtonInput<KeyCode>,
    right_can_pan: bool,
) -> bool {
    mouse.pressed(MouseButton::Middle)
        || (right_can_pan && mouse.pressed(MouseButton::Right))
        || (keys.pressed(KeyCode::Space)
            && (mouse.pressed(MouseButton::Left) || mouse.just_released(MouseButton::Left)))
}

fn control_2d_camera(
    mut camera: Query<(&mut Transform, &mut Projection, &mut Camera2DZoom), With<Camera2D>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    picking: Option<Res<crate::picking::state::PickingState>>,
    time: Res<Time>,
    tool_state: Res<crate::tools::ToolState>,
    sector_draft: Res<crate::tools::SectorDraft>,
    wall_draft: Res<crate::tools::WallDraft>,
) {
    let Ok((mut transform, mut projection, mut zoom)) = camera.single_mut() else {
        return;
    };
    let Projection::Orthographic(ref mut ortho) = *projection else {
        return;
    };

    // Zoom: scroll adjusts the target, actual scale eases toward it
    if scroll.delta != Vec2::ZERO && !picking.is_some_and(|p| p.pointer_over_egui) {
        let factor = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y * 0.1,
            MouseScrollUnit::Pixel => scroll.delta.y * 0.002,
        };
        zoom.target_scale = (zoom.target_scale * (1.0 - factor)).clamp(0.02, 5.0);
    }
    let ease = 1.0 - (-12.0 * time.delta_secs()).exp();
    ortho.scale += (zoom.target_scale - ortho.scale) * ease;

    // Right-click pans only when it isn't claimed by a draw tool. Middle and
    // Space + left always pan.
    use crate::tools::EditorTool;
    let right_can_pan = tool_state.tool == EditorTool::Select
        || (tool_state.tool == EditorTool::DrawSector && sector_draft.points.is_empty())
        || (tool_state.tool == EditorTool::DrawWall && wall_draft.start.is_none());
    if plan_pan(&mouse, &keys, right_can_pan) && motion.delta != Vec2::ZERO {
        // 1 screen pixel = `ortho.scale` world units (ScalingMode::WindowSize),
        // so use scale directly for 1:1 grab feel (content follows the cursor).
        // Screen-right = world +X and screen-up = world -Z now that the 2D
        // camera is un-mirrored, so the camera moves opposite the cursor.
        transform.translation.x -= motion.delta.x * ortho.scale;
        transform.translation.z -= motion.delta.y * ortho.scale;
    }
}

// ── One-shot 2D camera centering on the map's bounding box ───────

fn center_2d_camera_on_map(
    mut camera: Query<(&mut Transform, &mut Projection, &mut Camera2DZoom), With<Camera2D>>,
    windows: Query<&Window>,
    map: Res<Map>,
    mut done: Local<bool>,
    mut state: ResMut<SaveState>,
    mut tools: ResMut<ToolState>,
) {
    if *done && state.locate.is_none() {
        return;
    }
    let Ok((mut transform, mut projection, mut zoom)) = camera.single_mut() else {
        return;
    };
    let Projection::Orthographic(ref mut ortho) = *projection else {
        return;
    };
    let (min, max) = if let Some(target) = state.locate.take() {
        let ids: Vec<_> = map.sectors.iter().map(|s| s.id).collect();
        let label = target.label(&ids);
        let Some((selection, min, max)) = locate(&map, target) else {
            tools.message = Some(format!(
                "{label}: no safe outline to frame. Check geometry or undo."
            ));
            return;
        };
        state.arrival = Some(selection);
        tools.message = Some(format!("Located {label} in 2D"));
        (min, max)
    } else {
        let Some(bounds) = bounds(map.vertices.iter().copied()) else {
            return;
        };
        bounds
    };
    let center = min * 0.5 + max * 0.5;
    let size = (max - min).max(Vec2::splat(12.));
    transform.translation.x = center.x;
    transform.translation.z = center.y;
    let viewport = windows
        .single()
        .map(|w| Vec2::new(w.width(), w.height()))
        .unwrap_or(Vec2::new(1920., 1080.))
        .max(Vec2::ONE);
    let scale = ((size / viewport).max_element() * 1.5).clamp(0.02, 5.);
    ortho.scale = scale;
    zoom.target_scale = scale;
    *done = true;
}

fn bounds(points: impl Iterator<Item = Vec2>) -> Option<(Vec2, Vec2)> {
    let (lo, hi) = points.filter(|v| v.is_finite()).fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p), hi.max(p)),
    );
    (hi - lo).is_finite().then_some((lo, hi))
}

// Never give the camera a NaN, or point an editable selection at a
// different wall/obstacle after a failed lookup.
fn locate(map: &Map, target: Target) -> Option<(Selection, Vec2, Vec2)> {
    let mut selection = Selection::default();
    let edges: &[crate::map::LineDef] = match target {
        Target::Spawn => return Some((selection, SPAWN, SPAWN)),
        Target::Vertex(_) => return None, // nonfinite; no physical location
        Target::Sector(i) => {
            selection.sector = Some(i);
            &map.sectors.get(i)?.walls
        }
        Target::Wall(i, w) => {
            let s = map.sectors.get(i)?;
            selection.wall = Some((s.id, w));
            std::slice::from_ref(s.walls.get(w)?)
        }
        Target::Obstacle(i, id) => {
            let s = map.sectors.get(i)?;
            selection.obstacle = Some((s.id, id));
            &s.obstacles.iter().find(|o| o.id == id)?.edges
        }
    };
    let mut points = Vec::with_capacity(edges.len() * 2);
    for edge in edges {
        for v in [edge.start_idx, edge.end_idx] {
            let p = *map.vertices.get(v)?;
            if !p.is_finite() {
                return None;
            }
            points.push(p);
        }
    }
    let (lo, hi) = bounds(points.into_iter())?;
    Some((selection, lo, hi))
}

#[test]
fn inspector_bounds_use_live_ids_and_decline_broken_geometry() {
    let mut map = Map {
        vertices: vec![Vec2::new(1., 4.), Vec2::new(7., 2.)],
        ..default()
    };
    let edge = crate::map::LineDef {
        end_idx: 1,
        ..default()
    };
    map.sectors.push(crate::map::Sector {
        id: 9,
        walls: vec![edge.clone()],
        obstacles: vec![crate::map::Obstacle {
            id: 42,
            edges: vec![edge],
            ..default()
        }],
        ..default()
    });
    let (sel, lo, hi) = locate(&map, Target::Wall(0, 0)).unwrap();
    assert_eq!(
        (sel.wall, lo, hi),
        (Some((9, 0)), Vec2::new(1., 2.), Vec2::new(7., 4.))
    );
    assert_eq!(
        locate(&map, Target::Obstacle(0, 42)).unwrap().0.obstacle,
        Some((9, 42))
    );
    assert!(locate(&map, Target::Obstacle(0, 0)).is_none());
    map.vertices[1].x = f32::NAN;
    assert!(locate(&map, Target::Wall(0, 0)).is_none());
    map.vertices.clear();
    assert!(locate(&map, Target::Sector(0)).is_none());
    assert!(locate(&map, Target::Sector(1)).is_none());
}
