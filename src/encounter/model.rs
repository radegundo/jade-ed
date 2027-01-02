use super::pigments::{self, Inks};
use super::vent::{self, Vent};
use crate::save::{SaveLine, SaveMap};
use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize};

// Machine IDs match Nightfall Preview's Hunt roster, starting at 1.
pub(super) const MACHINES: [&str; 16] = [
    "STILT",
    "SPUR",
    "TOLL",
    "SHEARS",
    "WICK",
    "NEEDLE",
    "SHROUD",
    "CHIME",
    "SURVEYOR",
    "WELDER",
    "SWITCHMAN",
    "PILE DRIVER",
    "TENDER",
    "LATTICE",
    "MAGPIE",
    "TURNTABLE",
];
pub(super) type Lineup = [u8; 3];
pub(super) const DEFAULT_LINEUP: Lineup = [1, 8, 9];

fn valid_lineup(ids: Lineup) -> bool {
    ids.into_iter()
        .all(|id| (1..=MACHINES.len()).contains(&usize::from(id)))
}

// Missing means classic patrols. An explicit null is a broken roster.
fn read_lineup<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Lineup>, D::Error> {
    let ids = Lineup::deserialize(d)?;
    if !valid_lineup(ids) {
        return Err(serde::de::Error::custom("Machine IDs must be 1 through 16"));
    }
    Ok(Some(ids))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    Sentry,
    Flanker,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Actor {
    pub id: String,
    pub at: Vec2,
    pub health: u8,
    pub kind: Kind,
    pub lane: f32,
    pub wake: Option<usize>,
    pub first: f32,
}
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Gate {
    pub x: f32,
    pub from_y: f32,
    pub to_y: f32,
}
impl Gate {
    pub fn center(self) -> Vec2 {
        Vec2::new(self.x, (self.from_y + self.to_y) * 0.5)
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sheet {
    pub version: u8,
    pub map: String,
    pub title: String,
    pub spawn: Vec2,
    pub actors: [Actor; 3],
    pub gates: Vec<Gate>,
    pub exit: Option<Vec2>,
    pub deadline: f32,
    #[serde(
        default,
        deserialize_with = "vent::read_present",
        skip_serializing_if = "Option::is_none"
    )]
    pub vent: Option<Vent>,
    #[serde(
        default,
        deserialize_with = "pigments::read_present",
        skip_serializing_if = "Option::is_none"
    )]
    pub pigments: Option<Inks>,
    #[serde(
        default,
        deserialize_with = "read_lineup",
        skip_serializing_if = "Option::is_none"
    )]
    pub lineup: Option<Lineup>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    Spawn,
    Actor(usize),
    Gate(usize),
    Exit,
    Vent,
}
impl Sheet {
    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        std::iter::once(Mark::Spawn)
            .chain((0..self.actors.len()).map(Mark::Actor))
            .chain((0..self.gates.len()).map(Mark::Gate))
            .chain(self.exit.map(|_| Mark::Exit))
            .chain(self.vent.map(|_| Mark::Vent))
    }
    pub fn position(&self, which: Mark) -> Option<Vec2> {
        match which {
            Mark::Spawn => Some(self.spawn),
            Mark::Actor(i) => self.actors.get(i).map(|a| a.at),
            Mark::Gate(i) => self.gates.get(i).map(|g| g.center()),
            Mark::Exit => self.exit,
            Mark::Vent => self.vent.map(|v| v.at),
        }
    }
    pub fn place(&mut self, which: Mark, at: Vec2) {
        if !at.is_finite() {
            return;
        }
        match which {
            Mark::Spawn => self.spawn = at,
            Mark::Actor(i) => {
                if let Some(a) = self.actors.get_mut(i) {
                    a.at = at
                }
            }
            Mark::Gate(i) => {
                if let Some(g) = self.gates.get_mut(i) {
                    let half = (g.to_y - g.from_y) * 0.5;
                    g.x = at.x;
                    g.from_y = at.y - half;
                    g.to_y = at.y + half
                }
            }
            Mark::Exit => self.exit = Some(at),
            Mark::Vent => {
                if let Some(vent) = &mut self.vent {
                    vent.at = at;
                }
            }
        }
    }
    pub fn add_vent(&mut self, at: Vec2) {
        if self.vent.is_none() && at.is_finite() {
            self.vent = Some(Vent::new(at));
            self.version = self.required_version();
        }
    }
    fn required_version(&self) -> u8 {
        if self.lineup.is_some() {
            4
        } else if self.pigments.is_some() {
            3
        } else if self.vent.is_some() {
            2
        } else {
            1
        }
    }
    pub fn set_pigments(&mut self, pigments: Option<Inks>) {
        self.pigments = pigments;
        self.version = self.required_version();
    }
    pub fn set_lineup(&mut self, lineup: Option<Lineup>) {
        self.lineup = lineup;
        self.version = self.required_version();
    }
    pub fn valid_version(&self) -> bool {
        self.version == self.required_version()
            && self.lineup.is_none_or(valid_lineup)
            && self.vent.is_none_or(Vent::valid)
            && self
                .pigments
                .as_ref()
                .is_none_or(|p| pigments::validate(p).is_ok())
    }
    pub fn remove(&mut self, m: Mark) {
        match m {
            Mark::Exit => self.exit = None,
            Mark::Vent => {
                self.vent = None;
                self.version = self.required_version();
            }
            Mark::Gate(i) if i < self.gates.len() => {
                self.gates.remove(i);
                for a in &mut self.actors {
                    a.wake = match a.wake {
                        Some(k) if k == i => None,
                        Some(k) if k > i => Some(k - 1),
                        other => other,
                    };
                }
            }
            _ => {}
        }
    }
    pub fn defaults() -> Self {
        serde_json::from_str(include_str!("../../assets/encounters/nightfall.json"))
            .expect("Boiler template")
    }
}
pub(super) fn inside(p: Vec2, walls: &[SaveLine], v: &[Vec2]) -> bool {
    let p = p.as_dvec2();
    let mut odd = false;
    for w in walls {
        let a = v[w.start_idx].as_dvec2();
        let b = v[w.end_idx].as_dvec2();
        if (a.y > p.y) != (b.y > p.y) {
            let side = (b - a).perp_dot(p - a);
            odd ^= if b.y > a.y { side > 0. } else { side < 0. };
        }
    }
    odd
}
pub(super) fn sector(map: &SaveMap, p: Vec2) -> Option<&crate::save::SaveSector> {
    map.sectors
        .iter()
        .find(|r| inside(p, &r.walls, &map.vertices))
}
pub(super) fn ground(map: &SaveMap, p: Vec2) -> Option<f32> {
    sector(map, p).map(|r| r.floor_height)
}
pub(super) fn clear_point(map: &SaveMap, p: Vec2) -> bool {
    clearance(map, p, 0.68)
}

// Keep the plan's local placement hints aligned with episode::Sheet::validate.
// Check still asks the game to test portal connectivity and all other rules.
pub(super) fn exit_warning(map: &SaveMap, sheet: &Sheet) -> Option<&'static str> {
    let exit = sheet.exit?;
    if !clearance(map, exit, 1.) {
        Some("Leave more than one unit clear around the exit.")
    } else if exit.distance(sheet.spawn) < 6. {
        Some("Move the exit at least six units from spawn.")
    } else if sheet.gates.last().is_some_and(|g| exit.x < g.x + 3.) {
        Some("Move the exit at least three units beyond the last gate on X.")
    } else {
        None
    }
}

fn clearance(map: &SaveMap, p: Vec2, radius: f32) -> bool {
    let Some(s) = sector(map, p) else {
        return false;
    };
    let eye = s.floor_height + 1.6;
    let away = |w: &SaveLine| {
        let a = map.vertices[w.start_idx];
        let edge = map.vertices[w.end_idx] - a;
        let t = (edge.dot(p - a) / edge.length_squared().max(1e-8)).clamp(0., 1.);
        p.distance(a + t * edge) > radius
    };
    s.floor_height < eye
        && eye < s.ceiling_height
        && !s.obstacles.iter().any(|o| {
            o.bottom < s.floor_height + 2.
                && o.top > s.floor_height
                && (inside(p, &o.edges, &map.vertices) || o.edges.iter().any(|w| !away(w)))
        })
        && s.walls.iter().all(|w| {
            away(w)
                || w.back
                    .as_ref()
                    .and_then(|b| map.sectors.get(b.facing))
                    .is_some_and(|q| {
                        let floor = q.floor_height.max(s.floor_height);
                        let eye = floor + 1.6;
                        eye > floor && eye < q.ceiling_height.min(s.ceiling_height)
                    })
        })
}
fn edge(start: Vec2, delta: Vec2, w: &SaveLine, vertices: &[Vec2]) -> Option<f32> {
    let a = vertices[w.start_idx];
    let e = vertices[w.end_idx] - a;
    let det = delta.perp_dot(e);
    if det == 0. {
        return None;
    }
    let t = (a - start).perp_dot(e) / det;
    let u = (a - start).perp_dot(delta) / det;
    ((0.0..=1.).contains(&t) && (0.0..=1.).contains(&u)).then_some(t)
}
/// Finite eye-to-centre sight against authored sector, obstacle and portal planes.
pub(super) fn sight(map: &SaveMap, from: Vec3, to: Vec3) -> Option<f32> {
    let Some(s) = sector(map, from.xy()) else {
        return Some(0.);
    };
    if from.z < s.floor_height
        || from.z > s.ceiling_height
        || s.obstacles.iter().any(|o| {
            (o.bottom..=o.top).contains(&from.z) && inside(from.xy(), &o.edges, &map.vertices)
        })
    {
        return Some(0.);
    }
    let d = to - from;
    let mut best = f32::INFINITY;
    for r in &map.sectors {
        for (z, walls) in [(r.floor_height, &r.walls), (r.ceiling_height, &r.walls)]
            .into_iter()
            .chain(
                r.obstacles
                    .iter()
                    .flat_map(|o| [(o.bottom, &o.edges), (o.top, &o.edges)]),
            )
        {
            if d.z != 0. {
                let t = (z - from.z) / d.z;
                if (0.0..=1.).contains(&t) && inside((from + d * t).xy(), walls, &map.vertices) {
                    best = best.min(t);
                }
            }
        }
        for w in &r.walls {
            if let Some(t) = edge(from.xy(), d.xy(), w, &map.vertices) {
                let z = from.z + t * d.z;
                let open = w
                    .back
                    .as_ref()
                    .and_then(|b| map.sectors.get(b.facing))
                    .is_some_and(|p| {
                        z > p.floor_height.max(r.floor_height)
                            && z < p.ceiling_height.min(r.ceiling_height)
                    });
                if !open {
                    best = best.min(t)
                }
            }
        }
        for o in &r.obstacles {
            for w in &o.edges {
                if let Some(t) = edge(from.xy(), d.xy(), w, &map.vertices)
                    && (o.bottom..=o.top).contains(&(from.z + t * d.z))
                {
                    best = best.min(t)
                }
            }
        }
    }
    best.is_finite().then_some(best)
}
fn ease(t: f32) -> f32 {
    let u = t.clamp(0., 1.);
    u * u * (3. - 2. * u)
}
pub(super) fn actor_phase(first: f32, time: f32) -> (&'static str, f32) {
    let period = 2.15;
    let since = if time < first {
        time - first
    } else {
        (time - first) % period
    };
    if (0.0..0.19).contains(&since) {
        ("FIRE", 1. - ease(since / 0.19))
    } else {
        let until = if since < 0. { -since } else { period - since };
        if until <= 0.60 {
            ("CHARGE", ease((0.6 - until) / 0.44))
        } else {
            ("REST", 0.)
        }
    }
}
