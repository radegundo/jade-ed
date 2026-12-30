use crate::map::Map;
use crate::mode::{EditorMode, ModeState};
use bevy::{asset::AssetEventSystems, prelude::*};

pub struct MapGizmosPlugin;

impl Plugin for MapGizmosPlugin {
    fn build(&self, app: &mut App) {
        // Keep a resident line asset and update it before asset events are
        // extracted. Immediate gizmos can miss part of the first plan frame
        // while their pipeline and line buffers are being prepared.
        app.add_systems(PostUpdate, sync_plan.before(AssetEventSystems));
    }
}

#[derive(Component)]
struct PlanInk;

fn sync_plan(
    mut commands: Commands,
    mode: Res<ModeState>,
    map: Res<Map>,
    mut assets: ResMut<Assets<GizmoAsset>>,
    plan: Query<(Entity, &Gizmo), With<PlanInk>>,
) {
    if mode.mode != EditorMode::Edit2D {
        for (entity, _) in &plan {
            commands.entity(entity).despawn();
        }
        return;
    }
    if let Ok((_, ink)) = plan.single() {
        if map.is_changed()
            && let Some(mut lines) = assets.get_mut(&ink.handle)
        {
            *lines = plan_lines(&map);
        }
    } else {
        commands.spawn((
            PlanInk,
            Gizmo {
                handle: assets.add(plan_lines(&map)),
                ..default()
            },
        ));
    }
}

/// Build the complete plan on entry and whenever the document changes.
fn plan_lines(map: &Map) -> GizmoAsset {
    let mut gizmos = GizmoAsset::default();
    let spawn = crate::save::SPAWN;
    let center = Vec3::new(spawn.x, 0.05, spawn.y);
    for axis in [Vec3::X, Vec3::Z] {
        gizmos.line(
            center - axis * 2.0,
            center + axis * 2.0,
            Color::srgb(1.0, 0.72, 0.05),
        );
    }
    // Walls: solid = gray, portal (has back side) = blue
    for sector in &map.sectors {
        for wall in &sector.walls {
            let start = *wall.start(&map.vertices);
            let end = *wall.end(&map.vertices);
            let color = if wall.back_side_def.is_some() {
                Color::srgb(0.2, 0.6, 1.0)
            } else {
                Color::srgb(0.5, 0.5, 0.5)
            };
            // Slightly above ground to avoid z-fighting with the grid
            gizmos.line(
                Vec3::new(start.x, 0.01, start.y),
                Vec3::new(end.x, 0.01, end.y),
                color,
            );
            if let Some(f) = crate::stairs::Flight::from_below(map, sector, wall) {
                // Show the walkable run in plan without adding editable vertices.
                let mark = |p: Vec2| Vec3::new(p.x, 0.035, p.y);
                let rail = Color::srgb(0.25, 0.87, 0.95);
                for (a, b) in f.sides() {
                    gizmos.line(mark(a), mark(b), rail);
                }
                for step in [0.35, 0.55, 0.75, 0.95] {
                    let offset = f.run * step;
                    gizmos.line(
                        mark(f.a + offset),
                        mark(f.b + offset),
                        Color::srgb(0.16, 0.54, 0.63),
                    );
                }
                let middle = (f.a + f.b) * 0.5;
                for side in [f.a, f.b] {
                    gizmos.line(
                        mark(middle + f.run * 0.08),
                        mark(middle.lerp(side, 0.24) + f.run * 0.25),
                        rail,
                    );
                }
            }
        }
        // Keep high beams visually subordinate to floor-level obstructions.
        for obstacle in &sector.obstacles {
            let suspended = obstacle.bottom >= sector.floor_height + crate::save::EYE;
            for edge in &obstacle.edges {
                let a = *edge.start(&map.vertices);
                let b = *edge.end(&map.vertices);
                let p = |t| {
                    let v = a.lerp(b, t);
                    Vec3::new(v.x, if suspended { 0.012 } else { 0.018 }, v.y)
                };
                if suspended {
                    let n = (a.distance(b) / 3.).ceil().clamp(1., 40.);
                    for i in 0..n as usize {
                        gizmos.line(
                            p(i as f32 / n),
                            p((i as f32 + 0.6) / n),
                            Color::srgb(0.32, 0.48, 0.62),
                        );
                    }
                } else {
                    gizmos.line(p(0.), p(1.), Color::srgb(0.96, 0.70, 0.36));
                }
            }
        }
    }

    // Vertex crosses (backup markers under the handle spheres)
    for pos in &map.vertices {
        let color = Color::srgb(0.2, 1.0, 0.3);
        let s = 0.3;
        let p = Vec3::new(pos.x, 0.02, pos.y);
        gizmos.line(p + Vec3::new(-s, 0.0, -s), p + Vec3::new(s, 0.0, s), color);
        gizmos.line(p + Vec3::new(-s, 0.0, s), p + Vec3::new(s, 0.0, -s), color);
    }
    gizmos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_plan_submission_contains_full_sample_guide() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<GizmoAsset>()
            .init_gizmo_group::<DefaultGizmoConfigGroup>()
            .init_resource::<ModeState>()
            .add_plugins(MapGizmosPlugin);
        let map = crate::save::load_map_from_file(
            "assets/maps/sample.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        app.insert_resource(map);
        app.update();
        let mut events = app
            .world()
            .resource::<Messages<AssetEvent<GizmoAsset>>>()
            .get_cursor_current();
        for _ in 0..2 {
            app.world_mut().resource_mut::<ModeState>().mode = EditorMode::Edit2D;
            app.update();
            let world = app.world_mut();
            let assets = world.resource::<Assets<GizmoAsset>>();
            let submitted = events
                .read(world.resource::<Messages<AssetEvent<GizmoAsset>>>())
                .any(|ev| {
                    let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = ev else {
                        return false;
                    };
                    assets.get(*id).is_some_and(|ink| {
                        let points = &ink.buffer().list_positions;
                        [0.012, 0.018, 0.035]
                            .iter()
                            .all(|h| points.iter().any(|p| p.y == *h))
                    })
                });
            assert!(
                submitted,
                "first plan extraction misses an obstacle or stair guide"
            );
            app.update();
            let world = app.world_mut();
            assert_eq!(world.query::<&Gizmo>().iter(world).count(), 1);
            app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
            app.update();
            let world = app.world_mut();
            assert_eq!(
                world.query::<&Gizmo>().iter(world).count(),
                0,
                "the plan overlay must leave the preview view"
            );
        }
    }
}
