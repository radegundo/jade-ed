use crate::map::{Map, Sector};
use crate::mode::{EditorMode, ModeState, VisibleIn3D};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use std::collections::HashMap;
type Materials = HashMap<(Handle<Image>, bool), Handle<StandardMaterial>>;

#[derive(Component)]
struct MapPreviewMesh;

/// Pickable marker on a 3D preview wall quad, for wall selection in View3D.
#[derive(Component)]
pub struct PickableWall {
    pub sector_id: usize,
    pub wall_index: usize,
}

pub struct MapPreviewPlugin;

impl Plugin for MapPreviewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, update_3d_preview);
    }
}

/// Regenerate 3D preview meshes whenever the map or mode changes.
/// Strategy A (full regeneration): despawn everything and respawn.
fn update_3d_preview(
    mut commands: Commands,
    map: Res<Map>,
    mode: Res<ModeState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    existing: Query<Entity, With<MapPreviewMesh>>,
    mut material_cache: Local<Materials>,
) {
    let visible = mode.mode == EditorMode::View3D;

    if !map.is_changed() && !mode.is_changed() {
        return;
    }

    // Clear old previews
    for e in &existing {
        commands.entity(e).despawn();
    }

    if !visible {
        return;
    }

    let jambs = crate::lighting::Jambs::new(&map);
    for sector in &map.sectors {
        let light = crate::lighting::LightField::new(sector, &map.vertices, true);
        let (buckets, walls) = build_sector_meshes(sector, &map);
        for (image, mesh_data) in buckets {
            if mesh_data.positions.is_empty() {
                continue;
            }
            let mat = material_for_image(&mut materials, &mut material_cache, &image, false);
            commands.spawn((
                MapPreviewMesh,
                VisibleIn3D,
                // Previews are not interactive; without this they'd be pickable by
                // default and could race with the despawn/respawn cycle below.
                Pickable::IGNORE,
                Mesh3d(meshes.add(present(light.bake(mesh_data.into_mesh(), Some(&image))))),
                MeshMaterial3d(mat),
            ));
        }
        // Walls are individually pickable so they can be selected in 3D; each
        // wall (and each texture region of a portal step) is its own entity.
        for wall in walls {
            if wall.mesh.positions.is_empty() {
                continue;
            }
            let mat = material_for_image(
                &mut materials,
                &mut material_cache,
                &wall.image,
                wall.partition,
            );
            let mut entity = commands.spawn((
                MapPreviewMesh,
                PickableWall {
                    sector_id: wall.sector_id,
                    wall_index: wall.wall_index,
                },
                VisibleIn3D,
                Pickable::default(),
                Mesh3d(
                    meshes.add(present(
                        light.bake_wall(
                            wall.flight
                                .map_or_else(|| wall.mesh.into_mesh(), |f| f.mesh(true)),
                            Some(&wall.image),
                            &jambs,
                        ),
                    )),
                ),
                MeshMaterial3d(mat),
            ));
            // A partition's other side has its own material and selectable entity.
            if !wall.partition {
                entity.insert(RayCastBackfaces);
            }
        }
    }
}

/// The bake operates in editor map coordinates (x, height, y). Convert only
/// the final mesh so the preview is a rotation of the game, not a reflection.
/// Reverse winding together with the Z axis, including on pickable partitions.
fn present(mut mesh: Mesh) -> Mesh {
    for id in [Mesh::ATTRIBUTE_POSITION, Mesh::ATTRIBUTE_NORMAL] {
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(values)) = mesh.attribute_mut(id)
        else {
            unreachable!("preview meshes carry positions and normals")
        };
        for v in values {
            v[2] = -v[2];
        }
    }
    mesh.invert_winding()
        .expect("preview uses indexed triangle lists");
    mesh
}

/// One texture may be used for a two-sided step and a one-sided partition.
fn material_for_image(
    materials: &mut Assets<StandardMaterial>,
    cache: &mut Materials,
    image: &Handle<Image>,
    partition: bool,
) -> Handle<StandardMaterial> {
    let key = (image.clone(), partition);
    if let Some(h) = cache.get(&key) {
        return h.clone();
    }
    let h = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(image.clone()),
        perceptual_roughness: 0.9,
        unlit: crate::lighting::original(image),
        cull_mode: partition.then_some(bevy::render::render_resource::Face::Back),
        ..default()
    });
    cache.insert(key, h.clone());
    h
}

// ── Mesh building ────────────────────────────────────────────────

#[derive(Default)]
struct MeshData {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshData {
    /// Triangulate the actual outline. Mapping XY to XZ reverses the normal.
    fn add_polygon(&mut self, points: &[Vec2], y: f32, normal: Vec3) {
        if points.len() < 3 {
            return;
        }
        let base = self.positions.len() as u32;
        for p in points {
            self.positions.push([p.x, y, p.y]);
            self.normals.push(normal.to_array());
            self.uvs.push(crate::surface::plane_uv(*p));
        }
        self.indices.extend(
            crate::surface::triangulate_polygon(points, normal.y < 0.)
                .into_iter()
                .map(|idx| base + idx),
        );
    }

    /// Quad from (a, y0) to (b, y1), front face toward `normal`.
    fn add_wall_quad(&mut self, a: Vec2, b: Vec2, y0: f32, y1: f32, normal: Vec3) {
        let base = self.positions.len() as u32;
        self.positions.push([a.x, y0, a.y]);
        self.positions.push([b.x, y0, b.y]);
        self.positions.push([b.x, y1, b.y]);
        self.positions.push([a.x, y1, a.y]);
        for _ in 0..4 {
            self.normals.push(normal.to_array());
        }
        self.uvs.extend(crate::surface::wall_uv(a, b, y0, y1));
        self.indices
            .extend([base, base + 2, base + 1, base, base + 3, base + 2]);
    }

    /// Convert accumulated data into a triangle-list mesh.
    fn into_mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

/// Get-or-insert the mesh bucket for a texture.
fn bucket<'a>(
    buckets: &'a mut HashMap<Handle<Image>, MeshData>,
    tex: &Handle<Image>,
) -> &'a mut MeshData {
    buckets.entry(tex.clone()).or_default()
}

/// An edge in screen order has the visible half-plane on its right.
fn face_normal(a: Vec2, b: Vec2) -> Vec3 {
    let d = b - a;
    Vec3::new(d.y, 0., -d.x).normalize_or_zero()
}

/// A pickable wall quad for 3D selection: one mesh per texture region.
#[derive(Default)]
struct WallPreview {
    partition: bool,
    sector_id: usize,
    wall_index: usize,
    image: Handle<Image>,
    mesh: MeshData,
    flight: Option<crate::stairs::Flight>,
}

/// Batch the planes and prisms by texture. Each wall has one pickable mesh;
/// including it in the batch too would draw a second quad at identical depth.
fn build_sector_meshes(
    sector: &Sector,
    map: &Map,
) -> (HashMap<Handle<Image>, MeshData>, Vec<WallPreview>) {
    let mut buckets: HashMap<Handle<Image>, MeshData> = HashMap::new();
    let mut walls: Vec<WallPreview> = Vec::new();

    let inside_left = !crate::surface::clockwise(&sector.walls, &map.vertices);
    let add_wall = |walls: &mut Vec<WallPreview>,
                    windex: usize,
                    toward_room: bool,
                    y0: f32,
                    y1: f32,
                    tex: &Handle<Image>| {
        let wall = &sector.walls[windex];
        let partition = crate::surface::partition(map, sector, wall);
        let edge = crate::surface::facing(wall, inside_left == toward_room);
        let (a, b) = (*edge.start(&map.vertices), *edge.end(&map.vertices));
        let normal = face_normal(a, b);
        let mut mesh = MeshData::default();
        mesh.add_wall_quad(a, b, y0, y1, normal);
        walls.push(WallPreview {
            partition,
            sector_id: sector.id,
            wall_index: windex,
            image: tex.clone(),
            flight: if y0 == sector.floor_height || y1 == sector.floor_height {
                crate::stairs::Flight::at(map, sector, wall)
            } else {
                None
            },
            mesh,
        });
    };

    // Sector edges form a loop, which may contain re-entrant corners.
    let outline: Vec<Vec2> = sector
        .walls
        .iter()
        .map(|w| *w.start(&map.vertices))
        .collect();

    bucket(&mut buckets, &sector.floor_texture).add_polygon(&outline, sector.floor_height, Vec3::Y);
    bucket(&mut buckets, &sector.ceiling_texture).add_polygon(
        &outline,
        sector.ceiling_height,
        Vec3::NEG_Y,
    );

    // Wall quads. Portals are only built by the owner sector (the one with the
    // lower id) and only as the floor/ceiling step regions, so the shared wall
    // is rendered exactly once and the doorway stays open.
    for (windex, wall) in sector.walls.iter().enumerate() {
        if let Some(back) = &wall.back_side_def {
            if sector.id >= back.facing {
                continue;
            }
            let Some(back_sector) = map.sectors.iter().find(|s| s.id == back.facing) else {
                continue;
            };

            let floor_lo = sector.floor_height.min(back_sector.floor_height);
            let floor_hi = sector.floor_height.max(back_sector.floor_height);
            if floor_hi - floor_lo > 0.001
                && let Some(tex) = wall.front_side_def.textures.lower.as_ref()
            {
                add_wall(
                    &mut walls,
                    windex,
                    sector.floor_height < back_sector.floor_height,
                    floor_lo,
                    floor_hi,
                    tex,
                );
            }

            let ceil_lo = sector.ceiling_height.min(back_sector.ceiling_height);
            let ceil_hi = sector.ceiling_height.max(back_sector.ceiling_height);
            if ceil_hi - ceil_lo > 0.001
                && let Some(tex) = wall.front_side_def.textures.upper.as_ref()
            {
                add_wall(
                    &mut walls,
                    windex,
                    sector.ceiling_height > back_sector.ceiling_height,
                    ceil_lo,
                    ceil_hi,
                    tex,
                );
            }
        } else if let Some(tex) = wall.front_side_def.textures.middle.as_ref() {
            add_wall(
                &mut walls,
                windex,
                true,
                sector.floor_height,
                sector.ceiling_height,
                tex,
            );
        }
    }

    // Obstacles: prisms between bottom..top
    for obs in &sector.obstacles {
        let pts: Vec<Vec2> = obs.edges.iter().map(|e| *e.start(&map.vertices)).collect();
        if obs.top < sector.ceiling_height {
            bucket(&mut buckets, &obs.top_texture).add_polygon(&pts, obs.top, Vec3::Y);
        }
        if obs.bottom > sector.floor_height {
            bucket(&mut buckets, &obs.bottom_texture).add_polygon(&pts, obs.bottom, Vec3::NEG_Y);
        }
        let outside_left = crate::surface::clockwise(&obs.edges, &map.vertices);
        for edge in &obs.edges {
            let edge = crate::surface::facing(edge, outside_left);
            let a = *edge.start(&map.vertices);
            let b = *edge.end(&map.vertices);
            bucket(&mut buckets, &obs.side_texture).add_wall_quad(
                a,
                b,
                obs.bottom,
                obs.top,
                face_normal(a, b),
            );
        }
    }

    (buckets, walls)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::MapAssets;
    use crate::mode::ModeState;
    use bevy::app::{App, Update};

    fn map_assets() -> MapAssets {
        MapAssets {
            wall: Handle::default(),
            floor: Handle::default(),
            ceiling: Handle::default(),
            obstacle_side: Handle::default(),
            obstacle_top: Handle::default(),
            obstacle_bottom: Handle::default(),
        }
    }

    fn preview_count(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&MapPreviewMesh>().iter(world).count()
    }

    #[test]
    fn preview_rebuilds_when_texture_changes() {
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>();
        app.init_resource::<Assets<StandardMaterial>>();
        app.init_resource::<Assets<Image>>();
        app.insert_resource(Map::default());
        app.insert_resource(ModeState::default());
        app.add_systems(Update, update_3d_preview);

        // One sector in 3D mode.
        {
            let assets = map_assets();
            let mut map = app.world_mut().resource_mut::<Map>();
            map.add_sector_from_polygon(
                &[
                    Vec2::new(0.0, 0.0),
                    Vec2::new(10.0, 0.0),
                    Vec2::new(10.0, 10.0),
                    Vec2::new(0.0, 10.0),
                ],
                &assets,
            )
            .unwrap();
            app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
        }

        app.update();
        let first = preview_count(&mut app);
        assert!(first > 0, "preview should spawn in 3D mode");

        // Repaint the floor with a brand-new texture handle.
        let new_tex = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            images.add(Image::default())
        };
        app.world_mut().resource_mut::<Map>().sectors[0].floor_texture = new_tex.clone();
        app.update();

        // A fresh texture creates one extra bucket (floor vs. default walls),
        // but the rebuild must REPLACE entities instead of piling them up.
        let after = preview_count(&mut app);
        assert!(after > first, "new floor bucket should be added");
        app.update();
        app.update();
        assert_eq!(
            preview_count(&mut app),
            after,
            "no-op frames must not rebuild/accumulate previews"
        );

        // Some spawned material must now reference the new floor texture.
        let world = app.world_mut();
        let mut q = world.query::<&MeshMaterial3d<StandardMaterial>>();
        let handles: Vec<Handle<StandardMaterial>> = q.iter(world).map(|h| h.0.clone()).collect();
        let materials = world.resource::<Assets<StandardMaterial>>();
        let found = handles.iter().any(|h| {
            materials
                .get(h)
                .is_some_and(|m| m.base_color_texture.as_ref() == Some(&new_tex))
        });
        assert!(found, "a preview material must use the new texture");
    }

    #[test]
    fn preview_refreshes_after_2d_paint_switch_to_3d() {
        // The now-supported workflow: paint in 2D (preview is absent), then Tab
        // to 3D — the respawned preview must use the newly painted texture.
        let mut app = App::new();
        app.init_resource::<Assets<Mesh>>();
        app.init_resource::<Assets<StandardMaterial>>();
        app.init_resource::<Assets<Image>>();
        app.insert_resource(Map::default());
        app.insert_resource(ModeState::default());
        app.add_systems(Update, update_3d_preview);

        let new_tex = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        {
            let mut map = app.world_mut().resource_mut::<Map>();
            let assets = map_assets();
            map.add_sector_from_polygon(
                &[
                    Vec2::new(0.0, 0.0),
                    Vec2::new(10.0, 0.0),
                    Vec2::new(10.0, 10.0),
                    Vec2::new(0.0, 10.0),
                ],
                &assets,
            )
            .unwrap();
            map.sectors[0].floor_texture = new_tex.clone();
        }

        app.world_mut().resource_mut::<ModeState>().mode = EditorMode::Edit2D;
        app.update();
        assert_eq!(preview_count(&mut app), 0, "no preview in 2D mode");

        app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
        app.update();
        assert!(preview_count(&mut app) > 0, "preview respawns in 3D mode");

        let world = app.world_mut();
        let mut q = world.query::<&MeshMaterial3d<StandardMaterial>>();
        let handles: Vec<Handle<StandardMaterial>> = q.iter(world).map(|h| h.0.clone()).collect();
        let materials = world.resource::<Assets<StandardMaterial>>();
        assert!(
            handles.iter().any(|h| {
                materials
                    .get(h)
                    .is_some_and(|m| m.base_color_texture.as_ref() == Some(&new_tex))
            }),
            "respawned preview must use the texture painted in 2D"
        );
    }

    #[test]
    fn shared_walls_are_drawn_once_and_pick_the_visible_side() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<ModeState>()
            .add_systems(Update, update_3d_preview);
        let map = crate::save::load_map_from_file(
            "assets/maps/atrium.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        let sector = &map.sectors[0];
        let (buckets, walls) = build_sector_meshes(sector, &map);
        let mut count = 0;
        // Interior of the jamb beside a portal: floor/ceiling buckets never own wall geometry.
        for mesh in buckets.values().chain(walls.iter().map(|w| &w.mesh)) {
            for tri in mesh.indices.as_chunks::<3>().0 {
                if tri.iter().all(|&i| {
                    let p = mesh.positions[i as usize];
                    p[2] == 30. && p[0] >= 17.
                }) {
                    count += 1;
                }
            }
        }
        assert_eq!(count, 2, "one solid jamb, no duplicate pick mesh");
        app.insert_resource(map);
        app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
        app.update();
        let w = app.world_mut();
        let mut paired = 0;
        let mut query = w.query::<(
            &PickableWall,
            &MeshMaterial3d<StandardMaterial>,
            Option<&RayCastBackfaces>,
        )>();
        for (wall, mat, backfaces) in query.iter(w) {
            let map = w.resource::<Map>();
            let edge = &map.sectors[wall.sector_id].walls[wall.wall_index];
            let (a, b) = (*edge.start(&map.vertices), *edge.end(&map.vertices));
            let mat = w
                .resource::<Assets<StandardMaterial>>()
                .get(&mat.0)
                .unwrap();
            if edge.back_side_def.is_some() {
                assert!(backfaces.is_some() && mat.cull_mode.is_none());
            } else if a.y == 30. && b.y == 30. && a.x.min(b.x) < 20. && a.x.max(b.x) > 20. {
                assert_eq!(
                    mat.cull_mode,
                    Some(bevy::render::render_resource::Face::Back)
                );
                assert!(backfaces.is_none(), "cannot pick an occluded facing");
                paired += 1;
            }
        }
        assert_eq!(paired, 2);
    }
    #[test]
    fn sunken_cloister_floor_leaves_the_notch_open() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let map = crate::save::load_map_from_file(
            "assets/maps/cloister.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        let sector = &map.sectors[6];
        let pts: Vec<_> = sector
            .walls
            .iter()
            .map(|w| *w.start(&map.vertices))
            .collect();
        let mut data = MeshData::default();
        data.add_polygon(&pts, sector.floor_height, Vec3::Y);
        let mut area = 0.;
        let probe = Vec2::new(110., 228.);
        for ix in data.indices.as_chunks::<3>().0 {
            let get = |i: usize| {
                let p = data.positions[ix[i] as usize];
                Vec2::new(p[0], p[2])
            };
            let (a, b, c) = (get(0), get(1), get(2));
            let signs = [
                (b - a).perp_dot(probe - a),
                (c - b).perp_dot(probe - b),
                (a - c).perp_dot(probe - c),
            ];
            assert!(
                signs.iter().any(|&v| v < 0.) && signs.iter().any(|&v| v > 0.),
                "floor covers open notch"
            );
            area += (b - a).perp_dot(c - a).abs();
        }
        let actual = pts
            .iter()
            .zip(pts.iter().cycle().skip(1))
            .map(|(a, b)| a.perp_dot(*b))
            .sum::<f32>()
            .abs();
        assert_eq!(area, actual, "no gaps or overlapping triangles");
    }
    #[test]
    fn full_height_piers_do_not_paint_a_second_floor_or_ceiling() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let map = crate::save::load_map_from_file(
            "assets/maps/atrium.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        let sector = &map.sectors[4];
        let (buckets, _) = build_sector_meshes(sector, &map);
        for h in [sector.floor_height, sector.ceiling_height] {
            let mut area = 0.;
            for mesh in buckets.values() {
                let get = |i: u32| Vec3::from_array(mesh.positions[i as usize]);
                for t in mesh.indices.as_chunks::<3>().0 {
                    let (a, b, c) = (get(t[0]), get(t[1]), get(t[2]));
                    if a.y == h && b.y == h && c.y == h {
                        area += (b - a).cross(c - a).length() * 0.5;
                    }
                }
            }
            assert_eq!(area, 40. * 40., "overlapping cap at z={h}");
        }
    }
    #[test]
    fn walls_stay_upright_and_planes_keep_one_world_scale() {
        let a = Vec2::new(-16., 16.);
        let b = Vec2::new(8., 16.);
        let mut data = MeshData::default();
        data.add_wall_quad(a, b, 0., 12., Vec3::Z);
        assert_eq!(
            &data.uvs,
            &[[0., 1.], [2., 1.], [2., 0.], [0., 0.]],
            "bottom is V=1 and a 24-unit wall gets two panels"
        );
        data.add_polygon(&[a, b, Vec2::new(0., 32.)], 0., Vec3::Y);
        assert_eq!(
            &data.uvs[4..],
            &[[-1., 1.], [0.5, 1.], [0., 2.]],
            "16 units per floor tile"
        );
    }

    #[test]
    fn original_kit_preview_uses_the_same_shading_as_the_game() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<ModeState>()
            .add_systems(Update, update_3d_preview);
        let map = crate::save::load_map_from_file(
            "assets/maps/atrium.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        app.insert_resource(map);
        app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
        app.update();
        let w = app.world_mut();
        let mut count = 0;
        let mut q = w.query::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>();
        for (mesh, mat) in q.iter(w) {
            let material = w
                .resource::<Assets<StandardMaterial>>()
                .get(&mat.0)
                .unwrap();
            assert!(
                material.unlit,
                "preview directional light would relight the baked material"
            );
            let mesh = w.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
            assert!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).is_some());
            count += 1;
        }
        assert!(count > 20);
    }

    #[test]
    fn lit_floor_and_ceiling_share_each_sample_on_the_atrium_jamb() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let map = crate::save::load_map_from_file(
            "assets/maps/atrium.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        let room = &map.sectors[0];
        let light = crate::lighting::LightField::new(room, &map.vertices, true);

        let (mut buckets, walls) = build_sector_meshes(room, &map);
        let w = walls.into_iter().find(|w| w.wall_index == 4).unwrap();
        let wall = light.bake(w.mesh.into_mesh(), Some(&w.image));
        for (h, image) in [
            (room.floor_height, &room.floor_texture),
            (room.ceiling_height, &room.ceiling_texture),
        ] {
            let plane = light.bake(buckets.remove(image).unwrap().into_mesh(), Some(image));

            // Missing midpoints here let individual MSAA samples leak the background.
            let join = |mesh: &Mesh| {
                let mut xs: Vec<_> = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap()
                    .iter()
                    .filter(|p| p[1] == h && p[2] == 30. && p[0] >= 17. && p[0] <= 30.)
                    .map(|p| p[0])
                    .collect();
                xs.sort_by(f32::total_cmp);
                xs.dedup();
                xs
            };
            let border = join(&plane);
            assert!(border.len() > 2);
            assert_eq!(join(&wall), border, "nonconforming shared edge at {h}");
        }
    }

    #[test]
    fn foundry_riser_meets_both_lit_jambs_without_a_t_junction() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<ModeState>()
            .add_systems(Update, update_3d_preview);
        let map = crate::save::load_map_from_file(
            "assets/maps/foundry.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        app.insert_resource(map);
        app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
        app.update();
        let w = app.world_mut();
        let mut query = w.query::<&Mesh3d>();
        let meshes = w.resource::<Assets<Mesh>>();
        // The sill, lintel and two wall finishes share one line. The corners
        // of the steps must be vertices on the long wall, not just lie on it.
        let mut sides = Vec::new();
        for id in query.iter(w) {
            let mesh = meshes.get(&id.0).unwrap();
            let mut heights: Vec<_> = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()
                .iter()
                // Map (92, 83) in the final Y-up preview.
                .filter(|p| p[0] == 92. && p[2] == -83.)
                .map(|p| p[1])
                .collect();
            heights.sort_by(f32::total_cmp);
            heights.dedup();
            if heights.len() > 1 {
                sides.push(heights);
            }
        }
        assert_eq!(sides.len(), 4);
        for line in &sides {
            for other in &sides {
                for z in other {
                    if *z > line[0] && z < line.last().unwrap() {
                        assert!(line.contains(z), "missing height {z} on jamb {line:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn east_wall_faces_the_same_way_as_in_play() {
        use bevy::mesh::VertexAttributeValues::Float32x2;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_resource::<ModeState>()
            .add_systems(Update, update_3d_preview);
        let map = crate::save::load_map_from_file(
            "assets/maps/foundry.json",
            app.world().resource::<AssetServer>(),
        )
        .unwrap();
        app.insert_resource(map);
        app.world_mut().resource_mut::<ModeState>().mode = EditorMode::View3D;
        app.update();
        let w = app.world_mut();
        let (_, id) = w
            .query::<(&PickableWall, &Mesh3d)>()
            .iter(w)
            .find(|(k, _)| k.sector_id == 0 && k.wall_index == 1)
            .unwrap();
        let mesh = w.resource::<Assets<Mesh>>().get(&id.0).unwrap();
        let p = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else {
            panic!("missing UVs")
        };
        // Turning Z-up into Y-up must be a rotation: +map Y becomes -world Z.
        assert!(
            p.iter()
                .all(|v| v[0] == 64. && (-45. ..=-36.).contains(&v[2])),
            "reflected preview {:?}",
            p[0]
        );
        let u = |y: f32| uv[p.iter().position(|v| v[2] == -y && v[1] == 0.).unwrap()][0];
        assert!(u(45.) < u(36.), "mirrored artwork");
        let mut tri = mesh
            .indices()
            .unwrap()
            .iter()
            .map(|i| Vec3::from_array(p[i]));
        let a = tri.next().unwrap();
        assert!(
            (tri.next().unwrap() - a).cross(tri.next().unwrap() - a).x < 0.,
            "backface hidden from own room"
        );
    }

    #[test]
    fn pickable_landing_has_the_same_steps_as_the_game() {
        for (name, owner, x, dir, rise) in [
            ("station", 0, 100., -1., 7.),
            ("sample", 0, 100., -1., 10.),
            ("sample", 1, 140., 1., 10.),
        ] {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default()))
                .init_asset::<Image>()
                .init_asset::<Mesh>()
                .init_asset::<StandardMaterial>()
                .init_resource::<ModeState>()
                .add_systems(Update, update_3d_preview);
            let map = crate::save::load_map_from_file(
                &format!("assets/maps/{name}.json"),
                app.world().resource::<AssetServer>(),
            )
            .unwrap();
            let index = map.sectors[owner]
                .walls
                .iter()
                .position(|w| w.back_side_def.is_some() && w.start(&map.vertices).x == x)
                .unwrap();
            app.insert_resource(map);
            app.update();
            let w = app.world_mut();
            let mut query = w.query::<(&PickableWall, &Mesh3d)>();
            let ids: Vec<_> = query
                .iter(w)
                .filter(|(p, _)| p.sector_id == owner && p.wall_index == index)
                .collect();
            assert_eq!(ids.len(), 1, "no duplicate plane or invisible pick proxy");
            let mesh = w.resource::<Assets<Mesh>>().get(&ids[0].1.0).unwrap();
            let points = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            assert!(
                points
                    .iter()
                    .any(|p| (p[0] - x) * dir >= 2. * rise && p[2] == -40.),
                "no stairs at {name} {x}"
            );
            let normals = mesh
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .unwrap()
                .as_float3()
                .unwrap();
            for i in 1..=(rise * 2.) as usize {
                assert!(
                    points
                        .iter()
                        .zip(normals)
                        .any(|(p, n)| n[1] > 0.99 && p[1] == i as f32 * 0.5)
                );
            }
        }
    }
}
