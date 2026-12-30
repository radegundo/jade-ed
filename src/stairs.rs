//! A flight is the lower surface of a single, authored doorway. Preserve its
//! pick target, gate and end heights. No extra sectors or overlapping riser.
use crate::map::{LineDef, Map, Sector};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

#[derive(Clone, Copy)]
pub(crate) struct Flight {
    /// Ends of the landing, left-to-right when walking up.
    pub a: Vec2,
    pub b: Vec2,
    /// Horizontal displacement from the landing to the foot.
    pub run: Vec2,
    bottom: f32,
    top: f32,
}

fn finish(wall: &LineDef) -> bool {
    wall.front_side_def
        .textures
        .lower
        .as_ref()
        .and_then(Handle::path)
        .is_some_and(|p| {
            matches!(
                p.path().to_str(),
                Some("jade/flight_rail.png" | "jade/flight_matinee.png")
            )
        })
}

impl Flight {
    /// A doorway is stored in both rooms; emit its plan only on the low side.
    pub fn from_below(map: &Map, room: &Sector, wall: &LineDef) -> Option<Self> {
        Self::at(map, room, wall).filter(|flight| flight.bottom == room.floor_height)
    }

    /// The two closed sides in plan. Keep the low and high ends open.
    pub fn sides(self) -> [(Vec2, Vec2); 2] {
        [self.a, self.b].map(|p| (p, p + self.run))
    }

    /// Only the two stair finishes opt in. If the editor narrows the space,
    /// adds a blocker or moves a corner, keep a conventional vertical step.
    pub fn at(map: &Map, room: &Sector, wall: &LineDef) -> Option<Self> {
        let peer = wall.back_side_def.as_ref()?.facing;
        if !finish(wall) {
            return None;
        }
        let other = map.sectors.iter().find(|r| r.id == peer)?;
        let twin = other.walls.iter().find(|w| {
            w.start_idx == wall.end_idx
                && w.end_idx == wall.start_idx
                && w.back_side_def
                    .as_ref()
                    .is_some_and(|b| b.facing == room.id)
        })?;
        if !finish(twin) {
            return None;
        }
        let (low, high, edge) = if room.floor_height < other.floor_height {
            (room, other, wall)
        } else {
            (other, room, twin)
        };
        let bottom = low.floor_height;
        let top = high.floor_height;
        let rise = top - bottom;
        if !(3.0..=12.0).contains(&rise)
            || low.ceiling_height.min(high.ceiling_height) < top + 2.
            || bottom.abs().max(top.abs()) > 8192.
        {
            return None;
        }
        let v = &map.vertices;
        let mut a = *edge.start(v);
        let mut b = *edge.end(v);
        if !crate::surface::clockwise(&low.walls, v) {
            std::mem::swap(&mut a, &mut b);
        }
        let span = b - a;
        let width = span.length();
        if (span.x != 0. && span.y != 0.)
            || !(4.0..=48.).contains(&width)
            || a.abs().max(b.abs()).max_element() > 65536.
        {
            return None;
        }
        let across = span / width;
        let out = -across.perp();
        let depth = 2. * rise;
        // A conservative footprint test: another boundary may touch the two
        // jambs but must not cross the walk, nor form a coplanar side face.
        for w in &low.walls {
            if std::ptr::eq(w, edge) {
                continue;
            }
            if finish(w)
                && w.back_side_def
                    .as_ref()
                    .and_then(|b| map.sectors.iter().find(|r| r.id == b.facing))
                    .is_some_and(|r| r.floor_height > bottom)
            {
                return None;
            }
            let p = *w.start(v) - a;
            let q = *w.end(v) - a;
            let (x, y) = (p.dot(across), q.dot(across));
            if p.dot(out).max(q.dot(out)) <= 0.
                || p.dot(out).min(q.dot(out)) > depth + 1.
                || (x.max(y) <= 0. && x.min(y) < 0.)
                || (x.min(y) >= width && x.max(y) > width)
            {
                continue;
            }
            return None;
        }
        let run = out * depth;
        let lo = a.min(b).min(a + run).min(b + run) - Vec2::splat(0.75);
        let hi = a.max(b).max(a + run).max(b + run) + Vec2::splat(0.75);
        for o in &low.obstacles {
            if o.bottom >= top + 2. || o.top <= bottom {
                continue;
            }
            let (mut min, mut max) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
            for e in &o.edges {
                let p = *e.start(v);
                min = min.min(p);
                max = max.max(p);
            }
            if min.cmple(hi).all() && max.cmpge(lo).all() {
                return None;
            }
        }
        Some(Self {
            a,
            b,
            run,
            bottom,
            top,
        })
    }

    /// Horizontal treads, vertical faces and closed side cheeks, all in one
    /// indexed mesh. One fan per side follows the stair silhouette; no hidden
    /// box caps, stacked quads or duplicated side walls at the joints.
    pub fn mesh(self, preview: bool) -> Mesh {
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut uvs = Vec::new();
        let mut indices = Vec::new();
        let axes = |p: Vec3| {
            if preview {
                [p.x, p.z, p.y]
            } else {
                p.to_array()
            }
        };
        let mut face = |points: &[Vec3], tex: &[[f32; 2]]| {
            let base = positions.len() as u32;
            let n = (points[1] - points[0])
                .cross(points[2] - points[0])
                .normalize();
            for &p in points {
                positions.push(axes(p));
                normals.push(axes(n));
            }
            uvs.extend_from_slice(tex);
            for i in 2..points.len() as u32 {
                indices.extend(if preview {
                    [base, base + i, base + i - 1]
                } else {
                    [base, base + i - 1, base + i]
                });
            }
        };
        let count = ((self.top - self.bottom) * 2.).ceil() as usize;
        let point = |side: Vec2, i: usize, z: usize| {
            let distance = (count - i) as f32 / count as f32;
            let h = if z == count {
                self.top
            } else {
                self.bottom + (self.top - self.bottom) * (z as f32 / count as f32)
            };
            (side + self.run * distance).extend(h)
        };
        let (a, b) = (self.a, self.b);
        let strip = |v: f32, w: f32| {
            [
                [0., v / 512.],
                [1., v / 512.],
                [1., w / 512.],
                [0., w / 512.],
            ]
        };
        for i in 0..count {
            let j = i + 1;
            face(
                &[
                    point(a, i, i),
                    point(b, i, i),
                    point(b, i, j),
                    point(a, i, j),
                ],
                &strip(80., 24.),
            );
            face(
                &[
                    point(a, i, j),
                    point(b, i, j),
                    point(b, j, j),
                    point(a, j, j),
                ],
                &strip(215., 112.),
            );
            for side in [a, b] {
                let root = point(side, count, 0);
                for (p, q) in [
                    (point(side, i, i), point(side, i, j)),
                    (point(side, i, j), point(side, j, j)),
                ] {
                    let tri = if side == a {
                        [root, p, q]
                    } else {
                        [root, q, p]
                    };
                    let uv = tri.map(|p| {
                        [
                            p.truncate().distance(side) / self.run.length(),
                            (496. - 232. * (p.z - self.bottom) / (self.top - self.bottom)) / 512.,
                        ]
                    });
                    face(&tri, &uv);
                }
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
    }
}
