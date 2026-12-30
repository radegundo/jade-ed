//! Surface rules shared by the game and 3D preview. Map space is XY in both.
use crate::map::{LineDef, Map, Sector};
use bevy::prelude::*;

/// Reorder a render-only edge from screen left to right. In Z-up game
/// coordinates the viewer sees increasing U along an edge when standing
/// on its right. Never change authored vertex IDs or portal ownership.
pub(crate) fn facing(edge: &LineDef, viewer_on_left: bool) -> LineDef {
    let mut face = edge.clone();
    if viewer_on_left {
        std::mem::swap(&mut face.start_idx, &mut face.end_idx);
    }
    face
}

pub(crate) fn clockwise(edges: &[LineDef], vertices: &[Vec2]) -> bool {
    edges
        .iter()
        .map(|w| {
            w.start(vertices)
                .as_dvec2()
                .perp_dot(w.end(vertices).as_dvec2())
        })
        .sum::<f64>()
        < 0.
}

/// A partition has two different finishes on one plane. Render each into its
/// own room, never both at once. Compare geometry, not vertex IDs: rooms may
/// have separately authored vertices or a split edge at a T junction.
/// Free-standing walls and the sole shared portal step stay two-sided.
pub(crate) fn partition(map: &Map, room: &Sector, wall: &LineDef) -> bool {
    if wall.back_side_def.is_some() {
        return false;
    }
    let a = wall.start(&map.vertices).as_dvec2();
    let edge = wall.end(&map.vertices).as_dvec2() - a;
    map.sectors.iter().any(|other| {
        other.id != room.id
            && room.floor_height < other.ceiling_height
            && other.floor_height < room.ceiling_height
            && other
                .walls
                .iter()
                .filter(|w| w.back_side_def.is_none())
                .any(|w| {
                    let c = w.start(&map.vertices).as_dvec2() - a;
                    if edge.perp_dot(c) != 0. {
                        return false;
                    }
                    let d = w.end(&map.vertices).as_dvec2() - a;
                    if edge.perp_dot(d) != 0. {
                        return false;
                    }
                    let (lo, hi) = (c.dot(edge), d.dot(edge));
                    lo.min(hi).max(0.) < lo.max(hi).min(edge.length_squared())
                        && ((hi < lo)
                            == (clockwise(&room.walls, &map.vertices)
                                == clockwise(&other.walls, &map.vertices)))
                })
    })
}
/// Ear clipping with an inclusive point check. Keep collinear portal endpoints:
/// joining across one can otherwise produce a T-junction at the floor seam.
/// `ccw` is in 2D map coordinates (+Z in Jade, -Y in Jade-ed).
pub(crate) fn triangulate_polygon(points: &[Vec2], ccw: bool) -> Vec<u32> {
    let mut ring: Vec<usize> = (0..points.len()).collect();
    let mut out = Vec::with_capacity(points.len().saturating_sub(2) * 3);
    let v = |i: usize| points[i].as_dvec2();
    let sum = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .map(|(&i, &j)| v(i).perp_dot(v(j)))
        .sum::<f64>();
    if sum < 0. {
        ring.reverse();
    }
    while ring.len() > 2 {
        let n = ring.len();
        let mut ear = None;
        for k in 0..n {
            let (i, j, l) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
            let (a, b, c) = (v(i), v(j), v(l));
            if (b - a).perp_dot(c - a) <= 0. {
                continue;
            }
            if ring.iter().any(|&p| {
                p != i
                    && p != j
                    && p != l
                    && (b - a).perp_dot(v(p) - a) >= 0.
                    && (c - b).perp_dot(v(p) - b) >= 0.
                    && (a - c).perp_dot(v(p) - c) >= 0.
            }) {
                continue;
            }
            let order = if ccw { [i, j, l] } else { [l, j, i] };
            out.extend(order.map(|id| id as u32));
            ear = Some(k);
            break;
        }
        let Some(k) = ear else { break };
        ring.remove(k);
    }
    out
}
/// Floors and ceilings keep their registration across differently sized rooms.
pub(crate) fn plane_uv(p: Vec2) -> [f32; 2] {
    (p / 16.).to_array()
}

/// Finish on a whole panel at each jamb. V grows down from the top of a wall.
pub(crate) fn wall_uv(a: Vec2, b: Vec2, lo: f32, hi: f32) -> [[f32; 2]; 4] {
    let tiles = |length: f32| (length / 12.).round().max(1.);
    let u = tiles(a.distance(b));
    let v = tiles(hi - lo);
    [[0., v], [u, v], [u, 0.], [0., 0.]]
}

/// A `jade/panel_...` image is one authored illustration, not wallpaper.
/// Apply this to the four corners before subdividing a wall for lighting.
/// Other materials, including custom texture packs, keep their tile count.
pub(crate) fn frame_wall(mesh: &mut Mesh, image: Option<&Handle<Image>>) {
    let Some(path) = image.and_then(Handle::path) else {
        return;
    };
    let path = path.path();
    if path.parent() == Some(std::path::Path::new("jade"))
        && path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("panel_"))
        && let Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) =
            mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
        && uv.len() == 4
    {
        uv.copy_from_slice(&[[0., 1.], [1., 1.], [1., 0.], [0., 0.]]);
    }
}

/// Generate filtered copies of the original PNGs when they load, before render
/// extraction. Restrict this to the Jade kit: never touch icons or user packs.
pub(crate) fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        filter_materials.after(bevy::asset::AssetEventSystems),
    );
}

fn filter_materials(
    mut changes: MessageReader<AssetEvent<Image>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in changes.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        if server
            .get_path(id)
            .is_some_and(|p| p.path().starts_with("jade"))
            && let Some(image) = images.get_mut_untracked(id)
        {
            mip_chain(image);
        }
    }
}

/// The kit uses opaque, square sRGB images. Average in linear light so lit
/// windows and tiny highlights keep their energy when viewed at a distance.
fn mip_chain(image: &mut Image) {
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::TextureFormat;
    let mut width = image.width() as usize;
    if !(2..=2048).contains(&width)
        || !width.is_power_of_two()
        || width != image.height() as usize
        || image.texture_descriptor.mip_level_count != 1
        || image.texture_descriptor.format != TextureFormat::Rgba8UnormSrgb
    {
        return;
    }
    let Some(data) = image.data.as_mut() else {
        return;
    };
    if data.len() != width * width * 4 || data.as_chunks::<4>().0.iter().any(|p| p[3] != 255) {
        return;
    }
    let mut sample = ImageSamplerDescriptor::linear();
    sample.address_mode_u = ImageAddressMode::Repeat;
    sample.address_mode_v = ImageAddressMode::Repeat;
    sample.set_anisotropic_filter(4);
    image.sampler = ImageSampler::Descriptor(sample);
    let linear: [u32; 256] = std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        let v = if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        };
        (v * 4095.).round() as u32
    });
    let srgb: [u8; 4096] = std::array::from_fn(|i| {
        let v = i as f32 / 4095.;
        let x = if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        };
        (x * 255.).round() as u8
    });
    data.reserve(data.len() / 3);
    let mut start = 0;
    while width > 1 {
        let stride = width * 4;
        for y in (0..width).step_by(2) {
            for x in (0..width).step_by(2) {
                let a = start + y * stride + x * 4;
                for c in a..a + 3 {
                    let sum = linear[data[c] as usize]
                        + linear[data[c + 4] as usize]
                        + linear[data[c + stride] as usize]
                        + linear[data[c + stride + 4] as usize];
                    data.push(srgb[((sum + 2) / 4) as usize]);
                }
                data.push(255);
            }
        }
        start += stride * width;
        width /= 2;
        image.texture_descriptor.mip_level_count += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::image::{CompressedImageFormats, ImageAddressMode, ImageLoader, ImageSampler};

    #[test]
    fn original_materials_have_filtered_distance_levels() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::empty()));
        install(&mut app);
        let image = app
            .world()
            .resource::<AssetServer>()
            .load::<Image>("jade/lagoon.png");
        let start = std::time::Instant::now();
        loop {
            app.update();
            if let Some(img) = app.world().resource::<Assets<Image>>().get(&image) {
                assert_eq!(img.width(), 256);
                assert_eq!(
                    img.texture_descriptor.mip_level_count, 9,
                    "the far surface still aliases"
                );
                let pixels = (0..9).map(|i| (256usize >> i).pow(2)).sum::<usize>();
                assert_eq!(img.data.as_ref().unwrap().len(), 4 * pixels);
                let ImageSampler::Descriptor(sampler) = &img.sampler else {
                    panic!("sampler absent")
                };
                assert_eq!(sampler.address_mode_u, ImageAddressMode::Repeat);
                assert_eq!(sampler.address_mode_v, ImageAddressMode::Repeat);
                break;
            }
            assert!(start.elapsed().as_secs() < 10, "bundled PNG did not load");
            std::thread::yield_now();
        }
    }
}
