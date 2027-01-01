use super::{
    Document,
    model::{self, Kind, Mark, Sheet},
    vent::{Phase, Vent},
};
use crate::save::{SaveLine, SaveMap};
use bevy::math::Vec2;
use bevy_egui::egui::{self, Align2, Color32 as C, FontId, Painter, Pos2, Rect, Shape, Stroke};

pub(super) const ALERT: C = C::from_rgb(249, 125, 108);
const SPAWN: C = C::from_rgb(134, 213, 187);
const GATE: C = C::from_rgb(249, 193, 111);
const FLOOR: C = C::from_rgb(52, 69, 69);
const WALL: C = C::from_rgb(155, 164, 151);
const DIM: C = C::from_rgb(137, 154, 149);
const EXIT: C = C::from_rgb(159, 190, 244);
struct View {
    center: Vec2,
    screen: Pos2,
    k: f32,
}
impl View {
    fn fit(vertices: &[Vec2], rect: Rect) -> Self {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = -min;
        for &v in vertices {
            min = min.min(v);
            max = max.max(v)
        }
        if !min.is_finite() {
            min = Vec2::ZERO;
            max = Vec2::ONE;
        }
        let size = (max - min).max(Vec2::ONE);
        let k =
            ((rect.width() - 110.).max(40.) / size.x).min((rect.height() - 105.).max(40.) / size.y);
        Self {
            center: (min + max) * 0.5,
            screen: rect.center(),
            k,
        }
    }
    fn plot(&self, point: Vec2) -> Pos2 {
        let d = (point - self.center) * self.k;
        self.screen + egui::vec2(d.x, -d.y)
    }
    fn world(&self, point: Pos2) -> Vec2 {
        let d = (point - self.screen) / self.k;
        self.center + Vec2::new(d.x, -d.y)
    }
}
fn line(p: &Painter, a: Pos2, b: Pos2, col: C, w: f32) {
    p.line_segment([a, b], Stroke::new(w, col));
}
fn dashed(p: &Painter, a: Pos2, b: Pos2, col: C) {
    let d = b - a;
    let n = (d.length() / 13.).ceil().clamp(1., 300.) as u32;
    for i in 0..n {
        line(
            p,
            a + d * (i as f32 / n as f32),
            a + d * ((i as f32 + 0.5) / n as f32),
            col,
            1.,
        );
    }
}
fn label(p: &Painter, at: Pos2, text: impl ToString, color: C) {
    p.text(
        at,
        Align2::LEFT_CENTER,
        text.to_string(),
        FontId::monospace(11.5),
        color,
    );
}
fn poly(p: &Painter, v: &View, map: &SaveMap, edges: &[SaveLine], color: C) {
    let points: Vec<_> = edges.iter().map(|e| map.vertices[e.start_idx]).collect();
    let triangles = crate::surface::triangulate_polygon(&points, true);
    let mut mesh = egui::Mesh::default();
    for pt in points {
        mesh.colored_vertex(v.plot(pt), color);
    }
    mesh.indices = triangles;
    p.add(Shape::mesh(mesh));
}
fn pick(s: &Sheet, v: &View, pos: Pos2) -> Option<Mark> {
    s.marks()
        .filter(|m| *m != Mark::Vent)
        .filter_map(|m| {
            let at = s.position(m)?;
            let dist = if let Mark::Gate(i) = m {
                let g = s.gates[i];
                let y = v
                    .world(pos)
                    .y
                    .clamp(g.from_y.min(g.to_y), g.from_y.max(g.to_y));
                v.plot(Vec2::new(g.x, y)).distance(pos)
            } else {
                v.plot(at).distance(pos)
            };
            (dist <= 13.).then_some((dist, m))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, m)| m)
        .or_else(|| {
            let rect = vent_rect(v, s.vent?);
            rect.expand(3.).contains(pos).then_some(Mark::Vent)
        })
}

fn snapped(at: Vec2, snap: bool) -> Vec2 {
    if snap { (at * 2.).round() * 0.5 } else { at }
}

fn vent_rect(v: &View, vent: Vent) -> Rect {
    let half = vent.half_size();
    Rect::from_two_pos(v.plot(vent.at - half), v.plot(vent.at + half))
}

fn draw_vent(p: &Painter, v: &View, vent: Vent, phase: Phase, selected: bool, placing: bool) {
    let rect = vent_rect(v, vent);
    let col = phase.color();
    let fill = if phase == Phase::Blast { 0.78 } else { 0.37 };
    p.rect_filled(rect, 0., col.gamma_multiply(fill));
    p.rect_stroke(rect, 0., Stroke::new(1.6, col), egui::StrokeKind::Inside);
    let axis = vent.axis();
    let across = axis.perp() * 1.15;
    for offset in [-2., -1., 0., 1., 2.] {
        let rib = vent.at + axis * offset;
        line(
            p,
            v.plot(rib - across),
            v.plot(rib + across),
            col.gamma_multiply(0.6),
            1.,
        );
    }
    if selected {
        let stroke = if phase == Phase::Warning {
            Stroke::new(3., col)
        } else {
            Stroke::new(1., C::WHITE)
        };
        p.rect_stroke(rect.expand(2.), 1., stroke, egui::StrokeKind::Outside);
    }
    let from = v.plot(vent.at - axis * 2.);
    let to = v.plot(vent.at + axis * 2.);
    p.arrow(from, to - from, Stroke::new(2., C::WHITE));
    let caption = if placing {
        "PLACE VENT"
    } else if selected {
        match phase {
            Phase::Warning => "VENT ! WARNING",
            Phase::Blast => "VENT * BLAST",
            Phase::Cooldown => "VENT / COOLDOWN",
            Phase::Idle => "VENT / IDLE",
        }
    } else {
        "VENT"
    };
    let galley = p.layout_no_wrap(caption.to_owned(), FontId::monospace(11.5), col);
    let clip = p.clip_rect();
    let x = rect.center().x - galley.size().x * 0.5;
    let x = x.clamp(
        clip.left(),
        (clip.right() - galley.size().x).max(clip.left()),
    );
    let y = (rect.top() - galley.size().y - 4.).max(clip.top());
    p.galley(egui::pos2(x, y), galley, col);
}

pub(super) fn show(ui: &mut egui::Ui, d: &mut Document) {
    let (response, p) = ui.allocate_painter(
        ui.available_size().max(egui::vec2(150., 180.)),
        egui::Sense::click_and_drag(),
    );
    let rect = response.rect;
    p.rect_filled(rect, 4., C::from_rgb(23, 32, 34));
    let map = &d.pair.geometry;
    let v = View::fit(&map.vertices, rect);
    let s = &mut d.pair.sheet;
    if d.placing_vent {
        if let Some(pos) = response.hover_pos() {
            response
                .clone()
                .on_hover_cursor(egui::CursorIcon::Crosshair);
            if response.clicked() {
                let at = snapped(v.world(pos), d.snap);
                s.add_vent(at);
                d.selected = Mark::Vent;
                d.placing_vent = false;
            }
        }
    } else if response.drag_started() {
        if let Some(pos) = ui.input(|i| i.pointer.press_origin())
            && let Some(m) = pick(s, &v, pos)
        {
            d.selected = m;
            d.drag = s.position(m).map(|pt| (m, pt - v.world(pos)));
        }
    } else if response.clicked()
        && let Some(m) = response
            .interact_pointer_pos()
            .and_then(|pos| pick(s, &v, pos))
    {
        d.selected = m;
    }
    if (response.dragged() || response.drag_stopped())
        && let Some((m, offset)) = d.drag
        && let Some(pos) = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.latest_pos()))
    {
        s.place(m, snapped(v.world(pos) + offset, d.snap));
    }
    if response.drag_stopped() {
        d.drag = None
    }
    if response.hovered()
        && !ui.ctx().text_edit_focused()
        && let Some(vent) = s.vent.as_mut().filter(|_| d.selected == Mark::Vent)
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::R))
    {
        vent.rotate();
    }
    for r in &map.sectors {
        poly(&p, &v, map, &r.walls, FLOOR);
        for o in &r.obstacles {
            poly(&p, &v, map, &o.edges, C::from_rgb(91, 90, 81));
        }
    }
    for r in &map.sectors {
        for e in &r.walls {
            let a = v.plot(map.vertices[e.start_idx]);
            let b = v.plot(map.vertices[e.end_idx]);
            if e.back.is_some() {
                dashed(&p, a, b, C::from_rgb(97, 143, 140));
            } else {
                line(&p, a, b, WALL, 1.6);
            }
        }
        for o in &r.obstacles {
            for e in &o.edges {
                line(
                    &p,
                    v.plot(map.vertices[e.start_idx]),
                    v.plot(map.vertices[e.end_idx]),
                    DIM,
                    1.,
                );
            }
        }
    }
    let spawn = v.plot(s.spawn);
    let eye = model::ground(map, s.spawn).unwrap_or_default() + 1.6;
    for (i, a) in s.actors.iter().enumerate() {
        let at = v.plot(a.at);
        if s.lineup.is_none() && a.lane > 0. {
            let l = Vec2::Y * a.lane;
            let q = v.plot(a.at - l);
            let t = v.plot(a.at + l);
            line(&p, q, t, ALERT, 2.);
            for k in [q, t] {
                line(
                    &p,
                    k - egui::vec2(4., 0.),
                    k + egui::vec2(4., 0.),
                    ALERT,
                    1.3,
                );
            }
        }
        if let Some(g) = a.wake.and_then(|k| s.gates.get(k)) {
            dashed(&p, v.plot(g.center()), at, GATE);
        }
        if let Some(ids) = s.lineup {
            let asleep = a.wake.is_some_and(|j| j >= d.woken);
            label(
                &p,
                at + egui::vec2(11., 14.),
                model::MACHINES[usize::from(ids[i]) - 1],
                if asleep { DIM } else { GATE },
            );
        } else if d.selected == Mark::Spawn || d.selected == Mark::Actor(i) {
            let height = if a.kind == Kind::Sentry { 1.8 } else { 1.3 };
            let z = model::ground(map, a.at).unwrap_or_default() + height;
            let block = model::sight(map, s.spawn.extend(eye), a.at.extend(z));
            let hit = block.map(|t| spawn + (at - spawn) * t);
            line(
                &p,
                spawn,
                hit.unwrap_or(at),
                SPAWN.gamma_multiply(0.58),
                1.2,
            );
            if let Some(h) = hit {
                dashed(&p, h, at, ALERT);
                p.circle_filled(h, 3., ALERT);
            }
            let asleep = a.wake.is_some_and(|j| j >= d.woken);
            let (phase, charge) = if asleep {
                ("DORMANT", 0.)
            } else if hit.is_some() {
                ("COVER", 0.)
            } else {
                model::actor_phase(a.first, d.clock)
            };
            if charge > 0. {
                p.circle_stroke(at, 9. + 5. * charge, Stroke::new(1. + charge, GATE));
            }
            if phase == "FIRE" {
                line(&p, at, spawn, GATE, 2.5);
            }
            label(
                &p,
                at + egui::vec2(10., 17.),
                phase,
                if phase == "FIRE" { GATE } else { DIM },
            );
        }
    }
    for (i, g) in s.gates.iter().enumerate() {
        let a = v.plot(Vec2::new(g.x, g.from_y));
        let b = v.plot(Vec2::new(g.x, g.to_y));
        let c = v.plot(g.center());
        let col = if i < d.woken { SPAWN } else { GATE };
        line(&p, a, b, col, 2.2);
        p.arrow(c, egui::vec2(16., 0.), Stroke::new(1.7, col));
        label(&p, b + egui::vec2(5., -9.), format!("G{}", i + 1), col);
    }
    if let Some(vent) = s.vent {
        let selected = d.selected == Mark::Vent;
        let phase = if selected {
            vent.phase(d.vent_preview.tick)
        } else {
            Phase::Idle
        };
        draw_vent(&p, &v, vent, phase, selected, false);
    } else if d.placing_vent
        && let Some(pos) = response.hover_pos()
    {
        let at = snapped(v.world(pos), d.snap);
        draw_vent(&p, &v, Vent::new(at), Phase::Idle, true, true);
    }
    for m in s.marks() {
        let pt = v.plot(s.position(m).unwrap());
        let (col, txt) = match m {
            Mark::Spawn => (SPAWN, "SPAWN"),
            Mark::Actor(i) => (ALERT, s.actors[i].id.as_str()),
            Mark::Gate(_) => (GATE, ""),
            Mark::Exit => (EXIT, "EXIT"),
            Mark::Vent => continue,
        };
        if m == d.selected {
            p.circle_stroke(pt, 11., Stroke::new(1.5, C::WHITE));
        }
        match m {
            Mark::Gate(_) | Mark::Vent => {}
            Mark::Spawn => {
                p.add(Shape::convex_polygon(
                    vec![
                        pt + egui::vec2(7., 0.),
                        pt + egui::vec2(-4., -5.),
                        pt + egui::vec2(-4., 5.),
                    ],
                    col,
                    Stroke::NONE,
                ));
            }
            Mark::Exit => {
                p.rect_filled(Rect::from_center_size(pt, egui::vec2(10., 10.)), 0., col);
            }
            Mark::Actor(_) => {
                p.circle_filled(pt, 5., col);
            }
        }
        if !txt.is_empty() {
            label(&p, pt + egui::vec2(11., -2.), txt, col);
        }
    }
    label(
        &p,
        rect.left_top() + egui::vec2(14., 18.),
        "PLAN   +X RIGHT   +Y UP",
        DIM,
    );
    if s.lineup.is_none()
        && map.sectors.iter().flat_map(|r| &r.walls).any(|e| {
            matches!(
                e.front.lower.as_deref(),
                Some("jade/flight_rail.png" | "jade/flight_matinee.png")
            )
        })
    {
        label(
            &p,
            rect.left_top() + egui::vec2(14., 38.),
            "Sight preview uses sector floors here. Playtest to inspect treads.",
            GATE,
        );
    }
    label(
        &p,
        rect.left_bottom() + egui::vec2(14., -18.),
        if d.placing_vent {
            "Click to place the vent"
        } else {
            "Drag a marker to move it"
        },
        DIM,
    );
}

/// A top-down rig diagram for a stationary authored pose. The charge curve
/// follows rig::windup and the kick uses rig::body's 190 ms recoil envelope.
pub(super) fn pose_preview(ui: &mut egui::Ui, d: &Document, index: usize) {
    let a = &d.pair.sheet.actors[index];
    let map = &d.pair.geometry;
    let spawn = d.pair.sheet.spawn;
    let eye = spawn.extend(model::ground(map, spawn).unwrap_or_default() + 1.6);
    let at = a.at.extend(
        model::ground(map, a.at).unwrap_or_default()
            + if a.kind == Kind::Sentry { 1.8 } else { 1.3 },
    );
    let (phase, amount) = if a.wake.is_some_and(|g| g >= d.woken) {
        ("DORMANT", 0.)
    } else if model::sight(map, eye, at).is_some() {
        ("COVER", 0.)
    } else {
        model::actor_phase(a.first, d.clock)
    };
    let charge = if phase == "CHARGE" { amount } else { 0. };
    let kick = if phase == "FIRE" { amount } else { 0. };
    let (res, p) = ui.allocate_painter(egui::vec2(235., 68.), egui::Sense::hover());
    let r = res.rect;
    p.rect_filled(r, 2., C::from_rgb(23, 32, 34));
    let c = r.left_center() + egui::vec2(71. - 9. * kick + 3. * charge, 0.);
    for sign in [-1., 1.] {
        for j in 0..3 {
            let j = j as f32;
            let start = c + egui::vec2(1. - 6. * j, sign * (3. + j));
            let end = start + egui::vec2(-13. - 2. * j, sign * (7. + j + 12. * charge - 5. * kick));
            line(
                &p,
                start,
                end,
                if phase == "DORMANT" { DIM } else { ALERT },
                2.4,
            );
        }
    }
    p.circle_filled(c, 7., ALERT);
    p.circle_filled(
        c + egui::vec2(8., 0.),
        4.,
        if charge > 0. { GATE } else { WALL },
    );
    if kick > 0.85 {
        line(
            &p,
            c + egui::vec2(14., 0.),
            c + egui::vec2(32., 0.),
            GATE,
            2.4,
        );
    }
    label(
        &p,
        r.left_center() + egui::vec2(124., -8.),
        phase,
        if phase == "FIRE" || phase == "CHARGE" {
            GATE
        } else {
            DIM
        },
    );
    label(
        &p,
        r.left_center() + egui::vec2(124., 10.),
        format!("frame {}", (d.clock * 60.).round() as u32),
        DIM,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asymmetric_xy_uses_uniform_scale_north_up_and_positive_x_right() {
        let points = [
            Vec2::new(34., 62.),
            Vec2::new(65., 43.),
            Vec2::new(107., 50.),
        ];
        let v = View::fit(
            &points,
            Rect::from_min_size(egui::pos2(14., 23.), egui::vec2(823., 426.)),
        );
        for &p in &points {
            assert!(v.world(v.plot(p)).distance(p) < 2e-5);
        }
        let px = v.plot(points[0] + Vec2::X) - v.plot(points[0]);
        let py = v.plot(points[0] + Vec2::Y) - v.plot(points[0]);
        assert!(px.x > 0. && py.y < 0.);
        assert_eq!(px.y, 0.);
        assert_eq!(py.x, 0.);
        assert!((px.x + py.y).abs() < 1e-4);
    }
    #[test]
    fn high_line_fits_both_small_and_wide_plans_and_keeps_each_marker_pickable() {
        use super::super::{HIGH_LINE_START, Project, ROOMS};
        let project = Project::default();
        for &(name, _) in &ROOMS[HIGH_LINE_START..] {
            let (pair, _) = project.load(name, false).unwrap();
            for size in [egui::vec2(416., 245.), egui::vec2(1280., 590.)] {
                let area = Rect::from_min_size(egui::pos2(288., 102.), size);
                let view = View::fit(&pair.geometry.vertices, area);
                for &point in &pair.geometry.vertices {
                    assert!(area.shrink(50.).contains(view.plot(point)), "{name}");
                }
                for mark in pair.sheet.marks() {
                    let at = pair.sheet.position(mark).unwrap();
                    let pointer = view.plot(at);
                    assert_eq!(pick(&pair.sheet, &view, pointer), Some(mark), "{name}");
                    assert!(view.world(pointer).distance(at) < 0.001);
                }
            }
        }
    }

    #[test]
    fn vent_picks_the_rotated_six_by_three_footprint_and_leaves_other_markers_selectable() {
        let mut s = Sheet::defaults();
        let at = Vec2::new(80., 30.);
        s.add_vent(at);
        let v = View {
            center: at,
            screen: egui::pos2(150., 120.),
            k: 20.,
        };
        for axis in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
            let vent = s.vent.unwrap();
            assert_eq!(vent.axis(), axis);
            let area = vent_rect(&v, vent);
            assert_eq!(area.center(), v.plot(at));
            let size = area.size();
            assert_eq!(size.x.max(size.y), 120.);
            assert_eq!(size.x.min(size.y), 60.);
            let corner = at + axis * 2.98 + axis.perp() * 1.48;
            assert_eq!(pick(&s, &v, v.plot(corner)), Some(Mark::Vent));
            assert_ne!(
                pick(&s, &v, v.plot(at + axis.perp() * 2.)),
                Some(Mark::Vent)
            );
            s.vent.as_mut().unwrap().rotate();
        }
        assert_eq!(s.vent.unwrap().quarter, 0);
        s.spawn = at;
        assert_eq!(pick(&s, &v, v.plot(at)), Some(Mark::Spawn));
    }
}
