//! Vertex lighting for the Jade kit. Baked once at mesh creation: no per-frame
//! shadow maps or decals. World space in Jade is XY/Z, in the preview XZ/Y.
use crate::map::Sector;
use bevy::{
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
};
use std::collections::HashMap;

pub(crate) fn original(image: &Handle<Image>) -> bool {
    image.path().is_some_and(|p| p.path().starts_with("jade"))
}

pub(crate) fn air() -> DistanceFog {
    DistanceFog {
        color: Color::srgb(0.115, 0.175, 0.234),
        falloff: FogFalloff::ExponentialSquared { density: 0.0075 },
        ..default()
    }
}

struct Edge {
    start: Vec2,
    line: Vec2,
    inv: f32,
}
impl Edge {
    fn new(a: Vec2, b: Vec2) -> Self {
        let line = b - a;
        Self {
            start: a,
            line,
            inv: line.length_squared().max(0.00001).recip(),
        }
    }
    fn distance_squared(&self, point: Vec2) -> f32 {
        let d = point - self.start;
        (d - self.line * (d.dot(self.line) * self.inv).clamp(0., 1.)).length_squared()
    }
}

/// Heights at each wall endpoint. A full-height jamb and the shorter step
/// beside it must agree on their vertical segments *before* light sampling.
/// Key by position so independently drawn sectors can still meet exactly.
pub(crate) struct Jambs(HashMap<[u32; 2], Vec<f32>>);

impl Jambs {
    fn key(x: f32, y: f32) -> [u32; 2] {
        [x, y].map(|v| if v == 0. { 0 } else { v.to_bits() })
    }

    pub(crate) fn new(map: &crate::map::Map) -> Self {
        let mut cuts = HashMap::<_, Vec<_>>::new();
        for room in &map.sectors {
            for wall in &room.walls {
                let a = wall.start(&map.vertices);
                cuts.entry(Self::key(a.x, a.y))
                    .or_default()
                    .extend([room.floor_height, room.ceiling_height]);
            }
        }
        for zs in cuts.values_mut() {
            zs.sort_by(f32::total_cmp);
            zs.dedup();
        }
        Self(cuts)
    }

    /// Each half of a wall quad has one vertical edge. Fan from its opposite
    /// corner, preserving the original diagonal, winding and texture phase.
    fn conform(
        &self,
        up: usize,
        points: &mut Vec<[f32; 3]>,
        normals: &mut Vec<[f32; 3]>,
        uv: &mut Vec<[f32; 2]>,
        indices: &mut Vec<u32>,
    ) {
        let mut out = Vec::new();
        for tri in indices.as_chunks::<3>().0 {
            let mut ids = [tri[0], tri[1], tri[2]];
            let vertical = |i: u32, j: u32| {
                let (a, b) = (points[i as usize], points[j as usize]);
                a[0] == b[0] && a[3 - up] == b[3 - up] && a[up] != b[up]
            };
            let Some(k) = (0..3).find(|&k| vertical(ids[k], ids[(k + 1) % 3])) else {
                out.extend_from_slice(tri);
                continue;
            };
            ids.rotate_left(k);
            let [a, b, c] = ids;
            let (i, j) = (a as usize, b as usize);
            let mut pos = points[i];
            let (lo, hi) = (pos[up], points[j][up]);
            let mut last = a;
            if let Some(zs) = self.0.get(&Self::key(pos[0], pos[3 - up])) {
                for n in 0..zs.len() {
                    let z = zs[if hi > lo { n } else { zs.len() - 1 - n }];
                    if z <= lo.min(hi) || z >= lo.max(hi) {
                        continue;
                    }
                    let st =
                        Vec2::from_array(uv[i]).lerp(Vec2::from_array(uv[j]), (z - lo) / (hi - lo));
                    let next = points.len() as u32;
                    pos[up] = z;
                    points.push(pos);
                    normals.push(normals[i]);
                    uv.push(st.to_array());
                    out.extend([last, next, c]);
                    last = next;
                }
            }
            out.extend([last, b, c]);
        }
        *indices = out;
    }
}

pub(crate) struct LightField {
    preview: bool,
    floor: f32,
    height: f32,
    solids: Vec<Edge>,
    doors: Vec<Vec2>,
    pools: Vec<(Vec2, Vec3, f32)>,
}

// A lit aperture spills its colour onto the stone or metal around it.
fn lamp(tex: &Handle<Image>) -> Option<Vec3> {
    let name = tex.path()?.path().file_stem()?.to_str()?;
    if name.ends_with("_ember") {
        Some(Vec3::new(2.65, 0.73, 0.16))
    } else if name.ends_with("_mint") {
        Some(Vec3::new(0.24, 1.26, 1.32))
    } else if name.ends_with("_gold") {
        Some(Vec3::new(1.86, 1.05, 0.35))
    } else if name.ends_with("_blue") {
        Some(Vec3::new(0.28, 0.72, 1.84))
    } else {
        None
    }
}

impl LightField {
    pub(crate) fn new(room: &Sector, v: &[Vec2], preview: bool) -> Self {
        let floor = room.floor_height;
        let mut solids = Vec::new();
        let mut doors = Vec::new();
        let mut pools = Vec::new();
        for w in &room.walls {
            let (a, b) = (*w.start(v), *w.end(v));
            if w.back_side_def.is_some() {
                doors.push(a.midpoint(b));
                continue;
            }
            solids.push(Edge::new(a, b));
            if let Some(color) = w.front_side_def.textures.middle.as_ref().and_then(lamp) {
                let n = ((a.distance(b) / 12.).round() as usize).clamp(1, 8);
                for i in 0..n {
                    pools.push((a.lerp(b, (i as f32 + 0.5) / n as f32), color, 0.012));
                }
            }
        }
        for o in &room.obstacles {
            if o.bottom <= floor + 0.05 {
                solids.extend(o.edges.iter().map(|w| Edge::new(*w.start(v), *w.end(v))));
            }
            if !o.edges.is_empty()
                && let Some(color) = lamp(&o.side_texture).or_else(|| lamp(&o.bottom_texture))
            {
                let center =
                    o.edges.iter().map(|w| *w.start(v)).sum::<Vec2>() / o.edges.len() as f32;
                pools.push((
                    center,
                    color,
                    if o.bottom > floor + 2. { 0.009 } else { 0.036 },
                ));
            }
        }
        Self {
            preview,
            floor,
            height: (room.ceiling_height - floor).max(0.1),
            solids,
            doors,
            pools,
        }
    }

    fn color(&self, pos: [f32; 3], normal: [f32; 3]) -> [f32; 4] {
        let (p, z, up) = if self.preview {
            (Vec2::new(pos[0], pos[2]), pos[1], normal[1])
        } else {
            (Vec2::new(pos[0], pos[1]), pos[2], normal[2])
        };
        let z = z - self.floor;
        let mut light = Vec3::new(0.49, 0.60, 0.76);
        let mut portal = 0f32;
        for door in &self.doors {
            portal = portal.max((1. + p.distance_squared(*door) * 0.0105).recip());
        }
        light += Vec3::new(0.63, 0.66, 0.69) * portal;
        for &(center, col, falloff) in &self.pools {
            let glow = (1. + falloff * p.distance_squared(center)).recip();
            light += col * glow * glow;
        }
        if up > 0.5 && z.abs() < 0.01 {
            let mut d = 1000f32;
            for edge in &self.solids {
                d = d.min(edge.distance_squared(p));
            }
            let contact = 1. - 0.85 / (1. + 0.5 * d) - 0.115 / (1. + 0.035 * d);
            light *= contact.max(0.11);
        } else if up.abs() < 0.5 {
            let t = (z / self.height).clamp(0., 1.);
            let edge = (z.abs().min((self.height - z).abs()) * 0.72).min(1.);
            light *= (0.79 + 0.35 * normal[0].abs()) * (0.62 + 0.38 * edge) * (1.12 - 0.31 * t);
        } else if up < 0. {
            light *= 0.80;
        }
        light.min(Vec3::splat(3.2)).extend(1.).to_array()
    }

    /// Add lighting samples without changing mesh boundaries, UV scale or
    /// triangle facing. Each new vertex belongs to the original surface.
    pub(crate) fn bake(&self, mesh: Mesh, tex: Option<&Handle<Image>>) -> Mesh {
        self.bake_mesh(mesh, tex, None)
    }

    pub(crate) fn bake_wall(
        &self,
        mut mesh: Mesh,
        tex: Option<&Handle<Image>>,
        jambs: &Jambs,
    ) -> Mesh {
        crate::surface::frame_wall(&mut mesh, tex);
        self.bake_mesh(mesh, tex, Some(jambs))
    }

    fn bake_mesh(
        &self,
        mut mesh: Mesh,
        tex: Option<&Handle<Image>>,
        jambs: Option<&Jambs>,
    ) -> Mesh {
        if !tex.is_some_and(original)
            || self.solids.len() + self.pools.len() + self.doors.len() > 128
        {
            return mesh;
        }
        let (
            Some(VertexAttributeValues::Float32x3(mut points)),
            Some(VertexAttributeValues::Float32x3(mut normals)),
            Some(VertexAttributeValues::Float32x2(mut uv)),
            Some(Indices::U32(mut ids)),
        ) = (
            mesh.remove_attribute(Mesh::ATTRIBUTE_POSITION),
            mesh.remove_attribute(Mesh::ATTRIBUTE_NORMAL),
            mesh.remove_attribute(Mesh::ATTRIBUTE_UV_0),
            mesh.remove_indices(),
        )
        else {
            unreachable!("level surfaces are indexed triangles with position, normal and UV");
        };
        if let Some(jambs) = jambs {
            jambs.conform(
                if self.preview { 1 } else { 2 },
                &mut points,
                &mut normals,
                &mut uv,
                &mut ids,
            );
        }
        let mut mids = HashMap::new();
        let mut triangles = Vec::new();
        let mut stack = Vec::new();
        let base = points.len();
        'faces: for tri in ids.as_chunks::<3>().0 {
            stack.push([tri[0], tri[1], tri[2]]);
            while let Some(mut t) = stack.pop() {
                let p = t.map(|i| Vec3::from_array(points[i as usize]));
                let d = [
                    p[0].distance_squared(p[1]),
                    p[1].distance_squared(p[2]),
                    p[2].distance_squared(p[0]),
                ];
                let longest = if d[1] > d[0] && d[1] >= d[2] {
                    1
                } else if d[2] > d[0] {
                    2
                } else {
                    0
                };
                // Each side of a join must split the same segment at the same
                // midpoints. Different floor/wall limits create T-junctions and
                // let uncovered samples flash through the lit edge in motion.
                let limit = 1.85;
                if d[longest] <= limit * limit
                    || d[longest] > 512. * 512.
                    || !d[longest].is_finite()
                {
                    triangles.extend(t);
                    continue;
                }
                // Bound cost on large imported surfaces. Keep the entire
                // original face rather than half-refined edges on overflow.
                if mids.len() >= 32768 {
                    points.truncate(base);
                    normals.truncate(base);
                    uv.truncate(base);
                    triangles.clone_from(&ids);
                    break 'faces;
                }
                t.rotate_left(longest);
                let [a, b, c] = t;
                let m = *mids.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (i, j) = (a as usize, b as usize);
                    let pos = Vec3::from_array(points[i]).midpoint(Vec3::from_array(points[j]));
                    let st = Vec2::from_array(uv[i]).midpoint(Vec2::from_array(uv[j]));
                    points.push(pos.to_array());
                    normals.push(normals[i]);
                    uv.push(st.to_array());
                    points.len() as u32 - 1
                });
                stack.extend([[a, m, c], [m, b, c]]);
            }
        }
        let colors = points
            .iter()
            .zip(&normals)
            .map(|(&p, &n)| self.color(p, n))
            .collect::<Vec<_>>();
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, points);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        mesh.insert_indices(Indices::U32(triangles));
        mesh
    }
}
