use bevy::camera::ScalingMode;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};
use bevy_egui::PrimaryEguiContext;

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

/// Map data and the top-down editor use (x, height, y). Jade uses +Y to
/// the left of +X; the matching Y-up fly view has +map Y pointing down -Z.
/// This is its own inverse, including for deltas and ray directions.
pub(crate) fn flip_depth(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, -p.z)
}

impl EditorMode {
    pub(crate) fn map_ray(self, ray: Ray3d) -> Ray3d {
        match self {
            Self::Edit2D => ray,
            Self::View3D => Ray3d::new(
                flip_depth(ray.origin),
                Dir3::new_unchecked(flip_depth(*ray.direction)),
            ),
        }
    }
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
            // Collect Tab after raw input, but before focus traversal and
            // before any Update system checks which canvas to draw.
            .add_systems(
                PreUpdate,
                toggle_mode
                    .run_if(crate::encounter::closed)
                    .after(bevy::input::InputSystems)
                    .after(bevy_egui::EguiPreUpdateSet::ProcessInput)
                    .before(bevy_egui::EguiPreUpdateSet::BeginPass),
            )
            .add_systems(
                Update,
                control_2d_camera.run_if(in_mode(EditorMode::Edit2D)),
            )
            .add_systems(
                Update,
                center_2d_camera_on_map
                    .after(control_2d_camera)
                    .run_if(in_mode(EditorMode::Edit2D)),
            );
    }
}

/// Run condition: only run when in the specified mode.
pub fn in_mode(
    mode: EditorMode,
) -> impl FnMut(Res<ModeState>, Option<Res<crate::encounter::Desk>>) -> bool + Clone {
    move |state: Res<ModeState>, desk| state.mode == mode && crate::encounter::closed(desk)
}

// ── Startup: spawn both cameras, 3D visible, 2D hidden ──────────

fn spawn_cameras(mut commands: Commands) {
    // 3D fly camera: transform derived from the FlyCamera state
    let fly = crate::viewport::FlyCamera::default();
    let transform = fly.view_transform();
    commands.spawn((
        Camera3d::default(),
        crate::lighting::air(),
        // On Iris Xe, indirect culling can drop entire rooms even with a
        // stationary view. Keep normal frustum checks, submit draws directly.
        bevy::render::view::NoIndirectDrawing,
        Camera3D,
        Camera {
            is_active: true,
            ..default()
        },
        transform,
        fly,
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
    ));

    // Keep windows, input and texture handles on one persistent surface.
    // Handing egui to a newly active scene camera left a blank UI pass on
    // every Tab. Draw after the world, without clearing it or picking meshes.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        bevy::camera::visibility::RenderLayers::none(),
        PrimaryEguiContext,
    ));
}

// ── Toggle system: Tab switches mode ─────────────────────────────

fn toggle_mode(
    state: Res<SaveState>,
    input: Option<Res<bevy_egui::input::EguiWantsInput>>,
    mut ui: Query<&mut bevy_egui::EguiInput, With<PrimaryEguiContext>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    mut commands: Commands,
    mut mode_state: ResMut<ModeState>,
    selection: Option<ResMut<Selection>>,
    mut drag_state: ResMut<crate::picking::drag::DragState>,
    mut obstacle_drag: ResMut<crate::height_handles::ObstacleDrag>,
    mut cam2d: Query<(&mut Camera, &mut Visibility), With<Camera2D>>,
    mut cam3d: Query<(&mut Camera, &mut Visibility), (With<Camera3D>, Without<Camera2D>)>,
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
    let canvas = crate::ui::canvas_keys(input, None);
    // On the canvas Tab changes views. Do not also advance focus to the
    // first widget, which would then swallow the return trip. A focused
    // text field keeps normal keyboard navigation, including Shift+Tab.
    if canvas && (keyboard.just_pressed(KeyCode::Tab) || keyboard.pressed(KeyCode::Tab)) {
        use bevy_egui::egui::{Event, Key};
        for mut raw in &mut ui {
            raw.0.events.retain(|e| {
                !matches!(
                    e,
                    Event::Key {
                        key: Key::Tab,
                        pressed: true,
                        ..
                    }
                )
            });
        }
    }

    // Inspector uses the same camera change as Tab. Never
    // toggle away from 2D for a jump originating there.
    if state.locate.is_some() {
        if mode_state.mode == EditorMode::Edit2D {
            return;
        }
    } else if !keyboard.just_pressed(KeyCode::Tab) || !canvas {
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

    // View changes invalidate a hit target from the outgoing camera. Clear it
    // in PreUpdate so edit systems in this frame cannot act on stale 3D hits
    // after Tab enters the plan view. Last still removes the selected tint.
    if let Some(mut selection) = selection {
        *selection = Selection::default();
    }

    let (show_2d, show_3d) = match mode_state.mode {
        EditorMode::Edit2D => (true, false),
        EditorMode::View3D => (false, true),
    };

    if let Ok((mut camera, mut visibility)) = cam2d.single_mut() {
        camera.is_active = show_2d;
        *visibility = if show_2d {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if let Ok((mut camera, mut visibility)) = cam3d.single_mut() {
        camera.is_active = show_3d;
        *visibility = if show_3d {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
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

// Frame the first plan, a newly opened document or a requested target once.

fn center_2d_camera_on_map(
    mut camera: Query<(&mut Transform, &mut Projection, &mut Camera2DZoom), With<Camera2D>>,
    windows: Query<&Window>,
    map: Res<Map>,
    mut done: Local<bool>,
    mut state: ResMut<SaveState>,
    mut tools: ResMut<ToolState>,
) {
    if *done && !state.fit_plan && state.locate.is_none() {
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
    // Keep room for the default inspector and material palette on either side.
    // On narrow windows leave a usable canvas even if the panels need collapsing.
    let canvas_width = (viewport.x - 2. * 410.).max(viewport.x * 0.35);
    let scale = ((size / viewport).max_element() * 1.5)
        .max(size.x / canvas_width)
        .clamp(0.02, 5.);
    ortho.scale = scale;
    zoom.target_scale = scale;
    state.fit_plan = false;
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

#[test]
fn opening_a_second_scene_fits_the_new_plan_once_and_keeps_user_panning() {
    use crate::save::{Action, SavePlugin};
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), SavePlugin))
        .init_asset::<Image>()
        .register_asset_loader(bevy::image::ImageLoader::new(
            bevy::image::CompressedImageFormats::empty(),
        ))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ToolState>()
        .init_resource::<ModeState>()
        .init_resource::<Map>()
        .add_systems(Update, center_2d_camera_on_map);
    let id = app
        .world_mut()
        .spawn((
            Camera2D,
            Camera2DZoom { target_scale: 0.15 },
            Transform::default(),
            Projection::Orthographic(OrthographicProjection::default_3d()),
        ))
        .id();
    app.update();
    for name in ["foundry", "cloister", "station"] {
        let mut state = app.world_mut().resource_mut::<SaveState>();
        state.map_name = name.into();
        state.pending = Some(Action::Load);
        app.update();
        crate::save::wait_for_open(&mut app);
        app.update();
        let map = app.world().resource::<Map>();
        let (lo, hi) = bounds(map.vertices.iter().copied()).unwrap();
        let t = app.world().get::<Transform>(id).unwrap().translation.xz();
        assert_eq!(t, (hi + lo) * 0.5, "cropped plan after switching to {name}");
        let scale = app.world().get::<Camera2DZoom>(id).unwrap().target_scale;
        assert!(((hi - lo) / scale).cmplt(Vec2::new(1920., 1080.)).all());
        let inset = (1920. - (hi.x - lo.x) / scale) * 0.5;
        assert!(
            inset >= 400.,
            "{name} overlaps the default Textures panel ({inset} px)"
        );
        app.world_mut()
            .get_mut::<Transform>(id)
            .unwrap()
            .translation
            .x += 8.;
        app.update();
        assert_eq!(
            app.world().get::<Transform>(id).unwrap().translation.x,
            t.x + 8.
        );
    }
}

#[test]
fn fly_preview_uses_direct_draws_for_complete_rooms() {
    // Indirect draws intermittently lost whole walls with a stationary
    // camera in Cloister, even though the view visibility set was constant.
    let mut app = App::new();
    app.add_systems(Startup, spawn_cameras);
    app.update();
    let world = app.world_mut();
    let (fly, draw) = world
        .query_filtered::<(&Camera, Option<&bevy::render::view::NoIndirectDrawing>), With<Camera3D>>()
        .single(world)
        .expect("one fly camera");
    assert!(fly.is_active);
    assert!(draw.is_some(), "avoid the unstable indirect preview path");
}

#[test]
fn changing_views_keeps_the_same_active_editor_surface() {
    // Panel layout, focus and resident textures must survive both switches.
    let mut app = App::new();
    app.init_resource::<ModeState>()
        .init_resource::<SaveState>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::picking::drag::DragState>()
        .init_resource::<crate::height_handles::ObstacleDrag>()
        .add_systems(Startup, spawn_cameras)
        .add_systems(Update, toggle_mode);
    app.update();
    let primary = |world: &mut World| {
        let (entity, camera) = world
            .query_filtered::<(Entity, &Camera), With<PrimaryEguiContext>>()
            .single(world)
            .expect("one editor surface");
        assert!(camera.is_active, "the UI must never be deactivated");
        entity
    };
    let first = primary(app.world_mut());
    for plan in [true, false, true, false] {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Tab);
        app.update();
        let world = app.world_mut();
        assert_eq!(
            world.resource::<ModeState>().mode == EditorMode::Edit2D,
            plan
        );
        let plan_view = world
            .query_filtered::<&Camera, With<Camera2D>>()
            .single(world)
            .unwrap();
        assert_eq!(plan_view.is_active, plan);
        let preview = world
            .query_filtered::<&Camera, With<Camera3D>>()
            .single(world)
            .unwrap();
        assert_eq!(preview.is_active, !plan);
        assert_eq!(
            primary(world),
            first,
            "Tab replaced the active editor surface"
        );
    }
}

#[test]
fn canvas_tab_is_not_an_extra_focus_step_in_the_palette() {
    use bevy_egui::{
        EguiContext, EguiInput, egui,
        input::{EguiWantsInput, write_egui_wants_input_system},
    };
    for editing in [true, false] {
        let mut app = App::new();
        app.init_resource::<ModeState>()
            .init_resource::<SaveState>()
            .init_resource::<EguiWantsInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::picking::drag::DragState>()
            .init_resource::<crate::height_handles::ObstacleDrag>()
            .add_systems(Startup, spawn_cameras)
            .add_systems(PreUpdate, write_egui_wants_input_system)
            .add_systems(Update, toggle_mode);
        app.update();
        let world = app.world_mut();
        let host = world
            .query_filtered::<Entity, With<PrimaryEguiContext>>()
            .single(world)
            .unwrap();
        let mut ctx = world.get_mut::<EguiContext>(host).unwrap();
        ctx.get_mut().begin_pass(default());
        if editing {
            ctx.get_mut()
                .memory_mut(|m| m.request_focus(egui::Id::new("map name")));
        }
        let text = egui::Event::Text("a".into());
        let tab = egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: Some(egui::Key::Tab),
            pressed: true,
            repeat: false,
            modifiers: default(),
        };
        let events = vec![text.clone(), tab];
        world.get_mut::<EguiInput>(host).unwrap().0.events = events.clone();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Tab);
        app.update();
        assert_eq!(
            app.world().resource::<ModeState>().mode == EditorMode::Edit2D,
            !editing
        );
        let remaining = &app.world().get::<EguiInput>(host).unwrap().0.events;
        assert_eq!(
            remaining,
            &if editing { events } else { vec![text] },
            "Tab must have a single owner"
        );
    }
}

#[test]
fn first_plan_frame_is_ready_before_geometry_and_handle_updates() {
    // Canvas systems are mode-gated in Update; evaluating a gate before
    // the camera switch used to leave a blank grid on the first frame.
    let mut app = App::new();
    app.init_resource::<SaveState>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<crate::picking::drag::DragState>()
        .init_resource::<crate::height_handles::ObstacleDrag>()
        .init_schedule(PreUpdate)
        .add_plugins(ModePlugin);
    let world = app.world_mut();
    world.run_schedule(Startup);
    for plan in [true, false] {
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Tab);
        world.run_schedule(PreUpdate);
        assert_eq!(
            world.resource::<ModeState>().mode == EditorMode::Edit2D,
            plan
        );
        assert_eq!(
            world
                .query_filtered::<&Camera, With<Camera2D>>()
                .single(world)
                .unwrap()
                .is_active,
            plan
        );
    }
}
