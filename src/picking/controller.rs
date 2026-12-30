use super::state::{PickingState, snap_to_grid};
use crate::mode::{Camera2D, Camera3D, EditorMode, ModeState};
use bevy::{picking::pointer::PointerInteraction, prelude::*};
use bevy_egui::EguiContexts;

/// Compute all picking data once per frame.
pub fn update_picking_state(
    mut state: ResMut<PickingState>,
    windows: Query<&Window>,
    mode: Res<ModeState>,
    cameras_2d: Query<(&Camera, &GlobalTransform), With<Camera2D>>,
    cameras_3d: Query<(&Camera, &GlobalTransform), With<Camera3D>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    interactions: Query<&PointerInteraction>,
    mut egui: EguiContexts,
    mut last_cursor: Local<Vec2>,
) {
    let Ok(window) = windows.single() else {
        return;
    };

    let (camera, camera_transform) = match mode.mode {
        EditorMode::Edit2D => match cameras_2d.single() {
            Ok(c) => c,
            Err(_) => return,
        },
        EditorMode::View3D => match cameras_3d.single() {
            Ok(c) => c,
            Err(_) => return,
        },
    };

    // Cursor position
    let cursor_pos = window.cursor_position().unwrap_or(*last_cursor);
    state.cursor_pos_prev = *last_cursor;
    state.cursor_pos = cursor_pos;
    *last_cursor = cursor_pos;

    // Mouse button states
    state.just_pressed = mouse_buttons.just_pressed(MouseButton::Left);
    state.just_released = mouse_buttons.just_released(MouseButton::Left);
    state.is_pressed = mouse_buttons.pressed(MouseButton::Left);

    // Modifier keys
    state.shift_held =
        keyboard.pressed(KeyCode::ShiftLeft) || keyboard.pressed(KeyCode::ShiftRight);
    state.ctrl_held =
        keyboard.pressed(KeyCode::ControlLeft) || keyboard.pressed(KeyCode::ControlRight);
    state.alt_held = keyboard.pressed(KeyCode::AltLeft) || keyboard.pressed(KeyCode::AltRight);

    // Clicks/hovers over egui must never leak through to the ground plane or
    // the pickable entities behind the windows: zero everything the tools act
    // on so a click on a UI button can't also place a vertex / select a wall.
    let over_egui = egui
        .ctx_mut()
        .map(|ctx| ctx.is_pointer_over_egui())
        .unwrap_or(false);
    state.pointer_over_egui = over_egui;

    // TEMP DEBUG: report the raw pipeline state on left-click.
    if state.just_released {
        let nearest = interactions
            .iter()
            .next()
            .and_then(|i| i.get_nearest_hit().map(|(e, _)| *e));
        let ray_ok = camera
            .viewport_to_world(camera_transform, cursor_pos)
            .is_ok();
        eprintln!(
            "[update_picking_state] click: over_egui={over_egui} camera_ray_ok={ray_ok} \
             pointer_interaction_nearest={nearest:?} cursor={cursor_pos:?} mode={:?}",
            mode.mode,
        );
    }
    if over_egui {
        state.just_pressed = false;
        state.just_released = false;
        state.is_pressed = false;
        state.camera_ray = None;
        state.ground_hit = None;
        state.ground_hit_snapped = None;
        state.hovered_entity = None;
        state.mesh_hit_point = None;
        state.mesh_hit_normal = None;
        return;
    }

    // Camera ray
    let ray = match camera.viewport_to_world(camera_transform, cursor_pos) {
        Ok(r) => mode.mode.map_ray(r),
        Err(_) => {
            return;
        }
    };
    state.camera_ray = Some(ray);

    // Ground plane intersection (y = 0)
    state.ground_hit = if ray.direction.y.abs() > 0.001 {
        let t = -ray.origin.y / ray.direction.y;
        if t > 0.0 {
            let hit = ray.origin + ray.direction * t;
            Some(hit)
        } else {
            None
        }
    } else {
        None
    };

    // Snapped ground hit
    state.ground_hit_snapped = state.ground_hit.map(|h| snap_to_grid(h, 1.0));

    // Mesh picking results from MeshPickingPlugin
    state.hovered_entity = None;
    state.mesh_hit_point = None;
    state.mesh_hit_normal = None;

    for interaction in &interactions {
        if let Some((entity, _)) = interaction.get_nearest_hit() {
            state.hovered_entity = Some(*entity);
        }
    }
}
