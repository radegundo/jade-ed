//! Nightfall station sheets share Jade-ed's validated map geometry and undo semantics.
mod ink;
mod model;
mod pigments;
mod plan;
mod store;
#[cfg(test)]
mod tests;
mod vent;

use crate::{
    map::Map,
    save::{History, current_geometry},
};
use bevy::prelude::*;
use bevy_egui::egui;
use model::{Gate, Kind, Mark, Sheet};
use store::{Pair, Preview, Project, Revision, SaveFailure};

pub(crate) fn closed(desk: Option<Res<Desk>>) -> bool {
    !desk.is_some_and(|s| s.visible)
}

pub(crate) fn poll_playtest(
    mut desk: ResMut<Desk>,
    mut window: Single<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    if let Some(message) = desk.preview.as_mut().and_then(Preview::finished) {
        desk.preview = None;
        desk.notice = message;
        window.focused = true;
    }
}

const HIGH_LINE_START: usize = 4;
const ROOMS: [(&str, &str); 7] = [
    ("nightfall", "Boiler Floor"),
    ("nf_gallery", "Gallery"),
    ("nf_platform", "Platform"),
    ("nf_siding", "Steam Siding"),
    ("nf_freight", "Freight Yard"),
    ("nf_spillway", "Spillway"),
    ("nf_viaduct", "Viaduct"),
];

struct Document {
    pair: Pair,
    stock: usize,
    palette: Option<ink::Draft>,
    history: History<Sheet>,
    origin: Option<Revision>,
    selected: Mark,
    drag: Option<(Mark, Vec2)>,
    navigation: plan::Navigation,
    snap: bool,
    clock: f32,
    placing_vent: bool,
    vent_preview: vent::CyclePreview,
    woken: usize,
}
impl Document {
    fn new(pair: Pair, origin: Option<Revision>) -> Self {
        Self {
            history: History::new(&pair.sheet),
            stock: pigments::stock(&pair.geometry),
            palette: None,
            pair,
            origin,
            selected: Mark::Spawn,
            drag: None,
            navigation: Default::default(),
            snap: true,
            clock: 0.,
            placing_vent: false,
            vent_preview: Default::default(),
            woken: 0,
        }
    }
    fn restore(&mut self, redo: bool) {
        if let Some(s) = if redo {
            self.history.redo()
        } else {
            self.history.undo()
        } {
            self.pair.sheet = s;
            self.placing_vent = false;
            self.vent_preview = Default::default();
            if self.pair.sheet.position(self.selected).is_none() {
                self.selected = Mark::Spawn
            }
        }
        self.woken = self.woken.min(self.pair.sheet.gates.len());
    }
}

#[derive(Resource)]
pub(crate) struct Desk {
    pub visible: bool,
    project: Project,
    sector_import: Option<Pair>,
    doc: Option<Document>,
    name: String,
    notice: String,
    save_failure: Option<SaveFailure>,
    focus_retry: bool,
    open_request: Option<(String, bool)>,
    preview: Option<Preview>,
}
impl Default for Desk {
    fn default() -> Self {
        let mut args = std::env::args().skip(1);
        let mut direct = false;
        let mut initial = None;
        while let Some(a) = args.next() {
            if a == "--encounters" {
                direct = true;
                initial = args.next();
                break;
            }
        }
        let mut s = Self {
            visible: direct,
            project: Project::default(),
            sector_import: None,
            doc: None,
            name: String::new(),
            notice: String::new(),
            save_failure: None,
            focus_retry: false,
            open_request: None,
            preview: None,
        };
        if direct {
            let n = initial.as_deref().unwrap_or("nightfall");
            s.load(n, s.project.prefers_saved(n));
        }
        s
    }
}
impl Desk {
    fn install(&mut self, pair: Pair, r: Option<Revision>) {
        self.name = r.as_ref().map(|r| r.name.to_owned()).unwrap_or_default();
        self.doc = Some(Document::new(pair, r));
        self.notice.clear();
        self.save_failure = None;
        self.open_request = None;
    }
    fn load(&mut self, name: &str, saved: bool) {
        if name == "@sector" {
            if let Some(pair) = self.sector_import.clone() {
                self.install(pair, None);
                self.notice = "Imported current sector geometry".into();
            }
            return;
        }
        match self.project.load(name, saved) {
            Ok((p, r)) => self.install(p, r),
            Err(e) => self.notice = e,
        }
    }
    pub fn open_from_editor(&mut self, map: &Map, server: &AssetServer, name: &str) {
        self.visible = true;
        match current_geometry(map, server) {
            Ok(geometry) => {
                let sheet = self
                    .project
                    .load(name, false)
                    .map(|(p, _)| p.sheet)
                    .unwrap_or_else(|_| Sheet::defaults());
                self.sector_import = Some(Pair { geometry, sheet });
                if self.doc.is_none() {
                    self.load("@sector", false);
                }
            }
            Err(e) => {
                self.sector_import = None;
                if self.doc.is_none() {
                    self.load("nightfall", false);
                }
                self.notice = format!("Current sector geometry: {e}");
            }
        }
    }
    fn request(&mut self, n: String, saved: bool) {
        if self
            .doc
            .as_ref()
            .is_some_and(|d| d.history.dirty(&d.pair.sheet))
        {
            self.open_request = Some((n, saved));
        } else {
            self.load(&n, saved)
        }
    }
    fn station_menu(&mut self, ui: &mut egui::Ui) {
        let mut choice = None;
        let height = (ui.ctx().content_rect().height() - 112.).clamp(72., 440.);
        ui.set_width(206.);
        egui::ScrollArea::vertical()
            .id_salt("station-library")
            .max_height(height)
            .show(ui, |ui| {
                if self.sector_import.is_some() {
                    if ui.button("Current sector geometry").clicked() {
                        choice = Some(("@sector".into(), false));
                    }
                    ui.separator();
                }
                ui.small("Nightfall");
                for (i, (name, title)) in ROOMS.into_iter().enumerate() {
                    if i == HIGH_LINE_START {
                        ui.separator();
                        ui.small("High Line");
                    }
                    if ui.button(title).clicked() {
                        choice = Some((name.into(), false));
                    }
                }
                let saves = self.project.saved();
                if !saves.is_empty() {
                    ui.separator();
                    ui.small("Saved pairs");
                }
                for name in saves {
                    if ui
                        .add(egui::Button::new(name.as_str()).truncate())
                        .on_hover_text(name.as_str())
                        .clicked()
                    {
                        choice = Some((name, true));
                    }
                }
            });
        if let Some((name, saved)) = choice {
            self.request(name, saved);
            ui.close();
        }
    }
    fn save_pair(&mut self) {
        let Some(d) = &mut self.doc else { return };
        match self.project.save(&d.pair, &self.name, d.origin.as_ref()) {
            Ok(r) => {
                self.notice = format!("Saved {} · revision {}", r.name, r.version);
                d.history.observe(&d.pair.sheet, false);
                d.history.mark_saved();
                d.origin = Some(r);
                self.save_failure = None;
            }
            Err(error) => {
                if let SaveFailure::Storage(detail) | SaveFailure::Validation(detail) = &error {
                    warn!("Encounter save failed: {detail}");
                }
                self.focus_retry = self.save_failure.is_none();
                self.save_failure = Some(error);
                self.notice.clear();
            }
        }
    }

    fn recovery_dialog(&mut self, ctx: &egui::Context) -> bool {
        let Some(error) = &self.save_failure else {
            return false;
        };
        let response = egui::Modal::new(egui::Id::new("recover-encounter-save")).show(ctx, |ui| {
            ui.set_width(350.);
            ui.heading("Couldn’t save pair");
            ui.label(error.advice());
            ui.add_space(4.);
            ui.label("Your draft is still open.");
            ui.small("Esc to keep editing · Ctrl+S to save from the draft");
            ui.horizontal(|ui| {
                let retry = ui.button("Retry save");
                if std::mem::take(&mut self.focus_retry) {
                    retry.request_focus();
                }
                (retry.clicked(), ui.button("Keep editing").clicked())
            })
            .inner
        });
        if response.inner.1 || response.should_close() {
            self.save_failure = None;
            false
        } else {
            response.inner.0
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let bounds = ctx.content_rect();
        if self.save_failure.is_none()
            && self.open_request.is_none()
            && let Some(d) = self.doc.as_mut()
            && d.palette.is_none()
            && !ctx.input(|i| i.pointer.any_down())
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F6))
        {
            d.palette = Some(ink::Draft::new(d.stock, d.pair.sheet.pigments));
        }
        let mut save_requested = self.save_failure.is_none()
            && self.open_request.is_none()
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key {
                key: egui::Key::S, pressed: true, repeat: false, modifiers, ..
            } if modifiers.command && !modifiers.shift && !modifiers.alt)
                })
            });
        egui::Window::new("Station workspace")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .movable(false)
            .fixed_rect(bounds)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(28, 38, 40))
                    .inner_margin(12),
            )
            .show(ctx, |ui| {
                ui.set_min_size(bounds.size() - egui::vec2(24., 24.));
                ui.visuals_mut().override_text_color = Some(egui::Color32::from_rgb(231, 231, 211));
                ui.horizontal(|ui| {
                    ui.heading("Encounter plan");
                    ui.separator();
                    ui.menu_button("Open station", |ui| self.station_menu(ui));
                    if ui.button("Sector editor").clicked() {
                        self.visible = false;
                    }
                    if let Some(doc) = self.doc.as_ref() {
                        ui.separator();
                        ui.label(format!(
                            "{}  /  {}",
                            doc.pair.sheet.title,
                            if doc.history.dirty(&doc.pair.sheet) {
                                "unsaved changes".into()
                            } else if let Some(r) = &doc.origin {
                                format!("revision {}", r.version)
                            } else {
                                "working copy".into()
                            }
                        ));
                    }
                });
                if let Some((n, saved)) = self.open_request.clone() {
                    ui.horizontal(|ui| {
                        ui.label(format!("Discard encounter edits and open {n}?"));
                        if ui.button("Discard and open").clicked() {
                            self.load(&n, saved)
                        }
                        if ui.button("Keep editing").clicked() {
                            self.open_request = None
                        }
                    });
                }
                ui.separator();
                let Some(d) = self.doc.as_mut() else {
                    ui.label(&self.notice);
                    return;
                };
                let dragging = ui.input(|i| i.pointer.primary_down());
                d.history
                    .observe(&d.pair.sheet, dragging || d.drag.is_some());
                ui.horizontal(|ui| {
                    ui.label("Pair name");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name)
                            .desired_width(140.)
                            .hint_text("new_station"),
                    );
                    save_requested |= ui
                        .button("Save pair")
                        .on_hover_text("Save pair (Ctrl+S)")
                        .clicked();
                    if ui.button("Check").clicked() {
                        self.notice = self
                            .project
                            .check(&d.pair)
                            .map(|_| "Nightfall validated geometry and encounter".into())
                            .unwrap_or_else(|e| e);
                    }
                    if ui
                        .add_enabled(self.preview.is_none(), egui::Button::new("Playtest"))
                        .on_hover_text(if d.stock >= HIGH_LINE_START {
                            "Play the three actors on this sheet. For eight crews per station, press F7 at the Jade Preview title."
                        } else {
                            "Check this draft and play it as a standalone encounter."
                        })
                        .clicked()
                    {
                        let name = d
                            .origin
                            .as_ref()
                            .map(|r| r.name.as_str())
                            .unwrap_or("preview");
                        match self.project.launch(&d.pair, name) {
                            Ok(c) => {
                                self.preview = Some(c);
                                self.notice = format!("Playing {name}");
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(d.history.can_undo(), egui::Button::new("Undo"))
                        .clicked()
                    {
                        d.restore(false)
                    }
                    if ui
                        .add_enabled(d.history.can_redo(), egui::Button::new("Redo"))
                        .clicked()
                    {
                        d.restore(true)
                    }
                    ui.checkbox(&mut d.snap, "Snap 0.5");
                });
                if !self.notice.is_empty() {
                    ui.label(&self.notice);
                }
                ui.separator();
                ui.horizontal_top(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("encounter-properties")
                        .max_width(255.)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(245.);
                                ui.spacing_mut().slider_width = 84.;
                                properties(ui, d);
                            });
                        });
                    ui.separator();
                    ui.vertical(|ui| plan::show(ui, d));
                });
                d.history.observe(&d.pair.sheet, dragging);
            });
        if let Some(d) = self.doc.as_mut().filter(|d| d.palette.is_some()) {
            ink::dialog(ctx, d);
            return;
        }
        if self.recovery_dialog(ctx) || save_requested {
            self.save_pair();
        }
    }
}
fn number(ui: &mut egui::Ui, label: &str, v: &mut f32, speed: f32) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(v).speed(speed).max_decimals(2));
    });
}
fn markers(ui: &mut egui::Ui, d: &mut Document) {
    let s = &mut d.pair.sheet;
    let mut lineup = s.lineup;
    ui.horizontal(|ui| {
        ui.strong("Markers");
        let mut enabled = lineup.is_some();
        if ui.checkbox(&mut enabled, "Preview machines").changed() {
            lineup = enabled.then_some(model::DEFAULT_LINEUP);
        }
    });
    if lineup.is_some() {
        ui.small("Requires Jade Preview. Turn off to restore patrols.");
    }
    for m in s.marks() {
        let text = match m {
            Mark::Spawn => "Player spawn".into(),
            Mark::Actor(i) => format!("{}   {}", i + 1, s.actors[i].id),
            Mark::Gate(i) => format!("Gate {}", i + 1),
            Mark::Exit => "Exit".into(),
            Mark::Vent => "Pressure vent".into(),
        };
        let clicked = if let (Mark::Actor(i), Some(ids)) = (m, &mut lineup) {
            ui.horizontal(|ui| {
                let button = egui::Button::selectable(d.selected == m, text.as_str()).truncate();
                let clicked = ui
                    .add_sized([92., 20.], button)
                    .on_hover_text(text)
                    .clicked();
                let old = ids[i];
                egui::ComboBox::from_id_salt(("machine", i))
                    .width(132.)
                    .selected_text(model::MACHINES[usize::from(old) - 1])
                    .show_ui(ui, |ui| {
                        for (id, name) in (1_u8..).zip(model::MACHINES) {
                            ui.selectable_value(&mut ids[i], id, format!("{id:02}  {name}"));
                        }
                    });
                clicked || ids[i] != old
            })
            .inner
        } else {
            ui.selectable_label(d.selected == m, text).clicked()
        };
        if clicked {
            d.selected = m;
            d.placing_vent = false;
        }
    }
    if s.lineup != lineup {
        s.set_lineup(lineup);
    }
}

fn properties(ui: &mut egui::Ui, d: &mut Document) {
    let s = &mut d.pair.sheet;
    let heading = ui.label(egui::RichText::new("Station").strong());
    let inks = s.pigments.unwrap_or(pigments::PRESETS[d.stock]);
    if ink::button(ui, heading.rect, inks) && d.palette.is_none() {
        d.palette = Some(ink::Draft::new(d.stock, s.pigments));
    }
    ui.horizontal(|ui| {
        ui.label("HUD title");
        ui.add(
            egui::TextEdit::singleline(&mut s.title)
                .desired_width(92.)
                .char_limit(8),
        );
    });
    number(ui, "Deadline (0 = off)", &mut s.deadline, 0.5);
    ui.separator();
    markers(ui, d);
    let s = &mut d.pair.sheet;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(s.gates.len() < 2, egui::Button::new("+ Gate"))
            .clicked()
        {
            let at = s.position(d.selected).unwrap_or(s.spawn) + Vec2::X * 4.;
            s.gates.push(Gate {
                x: at.x,
                from_y: at.y - 3.,
                to_y: at.y + 3.,
            });
            d.placing_vent = false;
            d.selected = Mark::Gate(s.gates.len() - 1);
        }
        if ui
            .add_enabled(s.exit.is_none(), egui::Button::new("+ Exit"))
            .clicked()
        {
            s.exit = Some(s.spawn + Vec2::X * 8.);
            d.placing_vent = false;
            d.selected = Mark::Exit;
        }
        if ui
            .add_enabled(
                matches!(d.selected, Mark::Gate(_) | Mark::Exit | Mark::Vent),
                egui::Button::new("Remove"),
            )
            .clicked()
        {
            d.placing_vent = false;
            s.remove(d.selected);
            d.selected = Mark::Spawn;
            d.woken = d.woken.min(s.gates.len());
        }
        let add_label = if d.placing_vent { "Cancel" } else { "+ Vent" };
        if ui
            .add_enabled(s.vent.is_none(), egui::Button::new(add_label))
            .clicked()
        {
            d.placing_vent = !d.placing_vent;
        }
    });
    if d.placing_vent {
        ui.small("Click the plan to place a pressure vent.");
    }
    ui.separator();
    let m = d.selected;
    ui.label(
        egui::RichText::new(match m {
            Mark::Actor(_) => "Actor",
            Mark::Spawn => "Player spawn",
            Mark::Gate(_) => "Gate",
            Mark::Exit => "Exit",
            Mark::Vent => "Pressure vent",
        })
        .strong(),
    );
    if let Some(mut at) = s.position(m) {
        let old = at;
        ui.horizontal(|ui| {
            ui.label("X");
            ui.add(egui::DragValue::new(&mut at.x).speed(0.25));
            ui.label("Y");
            ui.add(egui::DragValue::new(&mut at.y).speed(0.25));
        });
        if at != old {
            s.place(m, at);
        }
        match model::sector(&d.pair.geometry, at) {
            Some(r) => {
                ui.small(format!(
                    "Sector {}   ·   floor {:.1}   ·   ceiling {:.1}",
                    r.id, r.floor_height, r.ceiling_height
                ));
            }
            None => {
                ui.colored_label(plan::ALERT, "Outside the playable sectors");
            }
        }
    }
    match m {
        Mark::Vent => {
            if let Some(vent) = &mut s.vent {
                vent.controls(ui);
            }
        }
        Mark::Actor(i) => {
            let a = &mut s.actors[i];
            ui.horizontal(|ui| {
                ui.label("ID");
                ui.add(egui::TextEdit::singleline(&mut a.id).desired_width(130.));
            });
            ui.horizontal(|ui| {
                ui.label("Health");
                ui.add(egui::DragValue::new(&mut a.health).range(1..=3));
            });
            if s.lineup.is_none() {
                ui.horizontal(|ui| {
                    for (k, label) in [(Kind::Sentry, "Sentry"), (Kind::Flanker, "Flanker")] {
                        if ui.selectable_value(&mut a.kind, k, label).changed() {
                            a.lane = if k == Kind::Flanker { 3. } else { 0. };
                        }
                    }
                });
                if a.kind == Kind::Flanker {
                    ui.horizontal(|ui| {
                        ui.label("Lane ±Y");
                        ui.add(
                            egui::DragValue::new(&mut a.lane)
                                .speed(0.1)
                                .range(2.0..=10.0),
                        );
                    });
                }
            }
            ui.horizontal(|ui| {
                ui.label("First fire (s)");
                ui.add(
                    egui::DragValue::new(&mut a.first)
                        .speed(0.05)
                        .range(0.9..=20.)
                        .max_decimals(2),
                );
            });
            egui::ComboBox::from_label("Wake")
                .selected_text(
                    a.wake
                        .map(|j| format!("Gate {}", j + 1))
                        .unwrap_or("At start".into()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut a.wake, None, "At start");
                    for j in 0..s.gates.len() {
                        ui.selectable_value(&mut a.wake, Some(j), format!("Gate {}", j + 1));
                    }
                });
        }
        Mark::Gate(i) => {
            let g = &mut s.gates[i];
            number(ui, "From Y", &mut g.from_y, 0.25);
            number(ui, "To Y", &mut g.to_y, 0.25);
            let ends = [g.center() - Vec2::X, g.center() + Vec2::X].map(|p| {
                model::sector(&d.pair.geometry, p)
                    .map(|r| r.id.to_string())
                    .unwrap_or("outside".into())
            });
            ui.small(format!("Cross +X: sector {} → {}", ends[0], ends[1]));
            let linked = s
                .actors
                .iter()
                .filter(|a| a.wake == Some(i))
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            ui.small(if linked.is_empty() {
                "No linked actor".to_owned()
            } else {
                format!("Wakes {linked}")
            });
        }
        Mark::Exit => {
            if let Some(warning) = model::exit_warning(&d.pair.geometry, s) {
                ui.colored_label(plan::ALERT, warning);
            } else {
                ui.small("Clear the actors, then enter the blue ring.");
            }
        }
        Mark::Spawn => {
            if !model::clear_point(&d.pair.geometry, s.spawn) {
                ui.colored_label(plan::ALERT, "Blocked spawn clearance");
            }
            if s.lineup.is_none() {
                ui.small("Sight lines start at the player eye.");
            }
        }
    }
    ui.separator();
    ui.label(egui::RichText::new("Timing preview").strong());
    if let Some(vent) = s.vent.filter(|_| m == Mark::Vent) {
        d.vent_preview.show(ui, vent);
        return;
    }
    d.vent_preview = Default::default();
    if s.lineup.is_none() {
        ui.add(
            egui::Slider::new(&mut d.clock, 0.0..=23.)
                .suffix(" s")
                .text("Since wake"),
        );
    }
    if !s.gates.is_empty() {
        ui.add(egui::Slider::new(&mut d.woken, 0..=s.gates.len()).text("Gates crossed"));
    }
    if s.lineup.is_some() {
        ui.small("Use Playtest to see machine movement and attacks.");
    } else if let Mark::Actor(i) = d.selected {
        let first = d.pair.sheet.actors[i].first;
        ui.horizontal(|ui| {
            for (text, t) in [("Rest", 0.), ("Charge", first - 0.18), ("Fire", first)] {
                if ui.button(text).clicked() {
                    d.clock = t;
                }
            }
        });
        plan::pose_preview(ui, d, i);
    }
}
