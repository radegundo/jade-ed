//! Analyze a settled export, never the map being dragged. Compact indices are
//! positions in the live Vec; only names and selection handles use live IDs.
use super::*;

pub(crate) const EYE: f32 = 1.6;

fn eye_fits(floor: f32, ceiling: f32) -> bool {
    // Match the actual f32 eye position, not a rounded subtraction.
    let eye = floor + EYE;
    floor < eye && eye < ceiling
}

// Test the closed segment, not the infinite line or the half-open polygon.
// Promote before translating so an adjacent f32 position isn't snapped onto it.
fn on_spawn(doc: &SaveMap, wall: &SaveLine) -> bool {
    let a = doc.vertices[wall.start_idx].as_dvec2() - SPAWN.as_dvec2();
    let b = doc.vertices[wall.end_idx].as_dvec2() - SPAWN.as_dvec2();
    a.perp_dot(b) == 0.0 && a.dot(b) <= 0.0
}

// Match Jade's player-sector test exactly. Computing the X intersection in
// f32 can round an edge just beside the spawn onto it and flip the result.
fn spawn_inside(points: &[Vec2]) -> bool {
    let point = SPAWN.as_dvec2();
    let mut inside = false;
    for i in 0..points.len() {
        let a = points[i].as_dvec2();
        let b = points[(i + 1) % points.len()].as_dvec2();
        if (a.y > point.y) == (b.y > point.y) {
            continue;
        }
        let side = (b - a).perp_dot(point - a);
        if (b.y > a.y && side > 0.0) || (b.y < a.y && side < 0.0) {
            inside = !inside;
        }
    }
    inside
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Target {
    Sector(usize),
    Wall(usize, usize),
    Obstacle(usize, usize),
    Vertex(usize),
    Spawn,
}

impl Target {
    pub fn label(self, ids: &[usize]) -> String {
        let id = |i| ids.get(i).copied().unwrap_or(i);
        match self {
            Self::Sector(i) => format!("Sector {}", id(i)),
            Self::Wall(i, w) => format!("Sector {} · wall {w}", id(i)),
            Self::Obstacle(i, o) => format!("Sector {} · obstacle {o}", id(i)),
            Self::Vertex(v) => format!("Vertex {v}"),
            Self::Spawn => "Spawn (50, 50)".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Save,
    Play,
    Review,
}

pub(crate) struct Issue {
    pub kind: Kind,
    pub text: String,
    pub target: Target,
}

pub(crate) struct Link {
    pub wall: usize,
    pub to: usize,
    pub gap: f32,
    passable: bool,
}

impl Link {
    pub fn open(&self) -> bool {
        self.passable
    }
}

#[derive(Default)]
pub(crate) struct Room {
    pub id: usize,
    pub group: Option<usize>,
    pub links: Vec<Link>,
    pub spawn: bool,
}

#[derive(Default)]
pub(crate) struct Report {
    pub rooms: Vec<Room>,
    pub pairs: usize,
    pub groups: usize,
    pub issues: Vec<Issue>,
}

pub(super) fn inspect(mut doc: SaveMap) -> Report {
    let ids: Vec<_> = doc.sectors.iter().map(|s| s.id).collect();
    let mut report = Report {
        rooms: ids.iter().map(|&id| Room { id, ..default() }).collect(),
        ..default()
    };
    if let Err(f) = doc.compact_ids().and_then(|()| doc.validate()) {
        report.issues.push(Issue {
            kind: Kind::Save,
            target: f.target,
            text: format!("Save blocked · {}: {}", f.target.label(&ids), f.detail),
        });
        return report;
    }
    let contains = |edges: &[SaveLine]| {
        let points: Vec<_> = edges.iter().map(|e| doc.vertices[e.start_idx]).collect();
        spawn_inside(&points)
    };
    let mut neighbors = vec![vec![]; ids.len()];
    let mut reviews = Vec::new();
    let mut spawn = None;
    let mut blocked_spawn = false;
    for s in &doc.sectors {
        let i = s.id;
        let id = ids[i];
        if !eye_fits(s.floor_height, s.ceiling_height) {
            report.issues.push(Issue {
                kind: Kind::Play,
                target: Target::Sector(i),
                text: format!("Sector {id}: no eye clearance. Keep floor + 1.6 strictly inside."),
            });
        }
        if contains(&s.walls) {
            // Jade's find_player_sector picks the first match. Its parser
            // checks obstacles in *every* containing sector.
            if spawn.is_none() {
                spawn = Some(i);
                report.rooms[i].spawn = true;
            } else {
                reviews.push(Issue {
                    kind: Kind::Review,
                    target: Target::Sector(i),
                    text: format!("Sector {id} also contains spawn. Jade uses the first match."),
                });
            }
            for o in &s.obstacles {
                if o.bottom < s.floor_height + EYE && o.top > s.floor_height && contains(&o.edges) {
                    report.issues.push(Issue {
                        kind: Kind::Play,
                        target: Target::Obstacle(i, o.id),
                        text: format!("Sector {id}: move obstacle {} clear of spawn.", o.id),
                    });
                }
            }
        }
        for (wall, w) in s.walls.iter().enumerate() {
            let Some(back) = &w.back else {
                blocked_spawn |= on_spawn(&doc, w);
                continue;
            };
            let j = back.facing;
            let other = &doc.sectors[j];
            let floor = s.floor_height.max(other.floor_height);
            let ceiling = s.ceiling_height.min(other.ceiling_height);
            let link = Link {
                wall,
                to: ids[j],
                gap: ceiling - floor,
                passable: eye_fits(floor, ceiling),
            };
            if link.open() {
                neighbors[i].push(j);
            }
            if i < j {
                report.pairs += 1;
                if !link.open() {
                    blocked_spawn |= on_spawn(&doc, w);
                    reviews.push(Issue {
                        kind: Kind::Review,
                        target: Target::Wall(i, wall),
                        text: format!(
                            "Sector {id} → {} · wall {wall}: opening {}. No eye clearance.",
                            link.to, link.gap
                        ),
                    });
                }
            }
            report.rooms[i].links.push(link);
        }
    }
    if blocked_spawn {
        report.issues.push(Issue {
            kind: Kind::Play,
            target: Target::Spawn,
            text: "Move the solid wall or closed portal off the gold spawn cross.".into(),
        });
    } else if spawn.is_none() {
        report.issues.push(Issue {
            kind: Kind::Play,
            target: Target::Spawn,
            text: "Draw a sector around spawn (50, 50), the gold cross in 2D.".into(),
        });
    }
    // Visit spawn first. Without a starting point, show components but
    // don't arbitrarily call the first component reachable.
    for seed in spawn.into_iter().chain(0..ids.len()) {
        if report.rooms[seed].group.is_some() {
            continue;
        }
        report.groups += 1;
        let mut frontier = vec![seed];
        let mut count = 0;
        while let Some(i) = frontier.pop() {
            if report.rooms[i].group.is_some() {
                continue;
            }
            report.rooms[i].group = Some(report.groups);
            count += 1;
            frontier.extend(neighbors[i].iter().copied());
        }
        if spawn.is_some() && report.groups > 1 {
            reviews.push(Issue {kind:Kind::Review,target:Target::Sector(seed),
                text:format!("Island {} · {count} sector(s) from sector {}. No open portal route from spawn.",report.groups,ids[seed])});
        }
    }
    report.issues.extend(reviews);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_containment_matches_the_players_double_precision_ray_test() {
        // The left edge crosses y=50 just to the right of x=50 after the
        // original f32 vertices are promoted. An f32 intersection calculation
        // rounds it to the spawn and incorrectly treats the spawn as inside.
        let seam = [
            Vec2::new(49.9, 49.0),
            Vec2::new(55.0, 49.0),
            Vec2::new(55.0, 52.0),
            Vec2::new(50.2, 52.0),
        ];
        assert!(!spawn_inside(&seam));

        let containing = [
            Vec2::new(48.0, 48.0),
            Vec2::new(52.0, 48.0),
            Vec2::new(52.0, 52.0),
            Vec2::new(48.0, 52.0),
        ];
        assert!(spawn_inside(&containing));
    }
}
