//! Stage the entire print in a modal. One Apply is one undo step.
use super::{
    Document, HIGH_LINE_START, ROOMS,
    pigments::{self, Inks, PRESETS},
    plan::ALERT,
};
use bevy_egui::egui::{self, Button, Color32 as C, Key, Modifiers, Rect, RichText, Ui, vec2};

fn colour(rgb: u32) -> C {
    let [_, r, g, b] = rgb.to_be_bytes();
    C::from_rgb(r, g, b)
}

// Use the empty part of the Station label without advancing the inspector.
pub(super) fn button(ui: &mut Ui, heading: Rect, inks: Inks) -> bool {
    let rect = Rect::from_min_size(
        heading.right_top() + vec2(10., 0.),
        vec2(90., heading.height()),
    );
    let response = ui.place(rect, Button::new("Colours  F6").small());
    for (i, c) in inks.into_iter().enumerate() {
        let start =
            rect.right_center() + vec2(8. + i as f32 * 9. + if i >= 5 { 3. } else { 0. }, -6.);
        ui.painter()
            .rect_filled(Rect::from_min_size(start, vec2(8., 12.)), 1., colour(c));
    }
    response
        .on_hover_text("Edit the eight colours of this station")
        .clicked()
}

pub(super) struct Draft {
    inks: Inks,
    custom: bool,
    slot: usize,
    hex: String,
}

impl Draft {
    pub fn new(stock: usize, custom: Option<Inks>) -> Self {
        let inks = custom.unwrap_or(PRESETS[stock]);
        Self {
            inks,
            custom: custom.is_some(),
            slot: 0,
            hex: format!("{:06X}", inks[0]),
        }
    }

    fn select(&mut self, slot: usize) {
        self.slot = slot;
        self.hex = format!("{:06X}", self.inks[slot]);
    }

    fn preset(&mut self, index: usize, custom: bool) {
        self.inks = PRESETS[index];
        self.custom = custom;
        self.select(self.slot);
    }

    fn read_hex(&self) -> Option<u32> {
        let digits = self.hex.trim();
        let digits = digits.strip_prefix('#').unwrap_or(digits);
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok()
    }

    fn controls(&mut self, ui: &mut Ui, stock: usize) -> Action {
        ui.heading("Station colours");
        ui.small("Architecture only    ·    1–5  Masonry    /    6–8  Reflected light");
        ui.add_space(5.);
        proof(ui, self.inks);
        ui.add_space(5.);
        const SHORTCUTS: [(Key, &str); ROOMS.len()] = [
            (Key::F1, "F1  Boiler"),
            (Key::F2, "F2  Gallery"),
            (Key::F3, "F3  Platform"),
            (Key::F4, "F4  Siding"),
            (Key::F8, "F8  Freight Yard"),
            (Key::F9, "F9  Spillway"),
            (Key::F10, "F10  Viaduct"),
        ];
        for row in [0..HIGH_LINE_START, HIGH_LINE_START..ROOMS.len()] {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                for i in row {
                    let (key, label) = SHORTCUTS[i];
                    let active = self.custom && self.inks == PRESETS[i];
                    if ui.selectable_label(active, label).clicked()
                        || ui.input_mut(|input| input.consume_key(Modifiers::NONE, key))
                    {
                        self.preset(i, true);
                    }
                }
            });
        }
        self.swatches(ui);
        ui.add_space(4.);
        self.channels(ui);
        let valid = self
            .read_hex()
            .ok_or_else(|| "Use six hex digits or switch swatches to revert.".to_owned())
            .and_then(|_| pigments::validate(&self.inks));
        if let Err(message) = &valid {
            ui.colored_label(ALERT, message);
        } else if self.custom {
            ui.label("Custom colours  ·  Apply, then save or playtest.");
        } else {
            ui.label(format!("Stock  ·  {}", ROOMS[stock].1));
        }
        ui.separator();
        let apply = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        ui.horizontal_wrapped(|ui| {
            let commit = ui
                .add_enabled(valid.is_ok(), Button::new("Apply  Ctrl+Enter"))
                .clicked();
            if valid.is_ok() && (commit || apply) {
                return Action::Apply(self.custom.then_some(self.inks));
            }
            if ui.button("Cancel  Esc").clicked() {
                return Action::Cancel;
            }
            if ui.button("Reset to stock  F5").clicked()
                || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5))
            {
                self.preset(stock, false);
            }
            Action::Edit
        })
        .inner
    }

    fn swatches(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let width = ((ui.available_width() - 30.) / 8.).floor();
            let keys = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
            ];
            for (i, key) in keys.into_iter().enumerate() {
                if i == 5 {
                    ui.add_space(8.);
                }
                let bg = colour(self.inks[i]);
                let fg = if bg.intensity() > 0.48 {
                    C::BLACK
                } else {
                    C::WHITE
                };
                let button = Button::new(RichText::new((i + 1).to_string()).strong().color(fg))
                    .min_size(vec2(width, 38.))
                    .fill(bg)
                    .stroke(if self.slot == i {
                        egui::Stroke::new(2., C::from_rgb(255, 213, 135))
                    } else {
                        egui::Stroke::NONE
                    });
                let chip = ui.add(button);
                if chip.hovered() || chip.has_focus() {
                    ui.painter().rect_stroke(
                        chip.rect.shrink(4.),
                        2.,
                        (1., fg),
                        egui::StrokeKind::Inside,
                    );
                }
                if chip
                    .on_hover_text(format!("#{:06X}", self.inks[i]))
                    .clicked()
                    || (!ui.ctx().text_edit_focused()
                        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)))
                {
                    self.select(i);
                }
            }
        });
    }

    fn channels(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.;
            ui.label(format!("{}   Hex  F7", self.slot + 1));
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.hex)
                    .id_salt(("station-ink", self.slot))
                    .font(egui::TextStyle::Monospace)
                    .desired_width(68.)
                    .hint_text("RRGGBB"),
            );
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F7)) {
                field.request_focus();
            }
            if field.changed()
                && let Some(value) = self.read_hex()
                && value != self.inks[self.slot]
            {
                self.inks[self.slot] = value;
                self.custom = true;
            }
            let mut rgb = self.inks[self.slot].to_be_bytes();
            for (label, component) in ["R", "G", "B"].into_iter().zip(&mut rgb[1..]) {
                ui.label(label);
                ui.add(egui::DragValue::new(component).range(0..=255));
            }
            let value = u32::from_be_bytes(rgb);
            if value != self.inks[self.slot] {
                self.inks[self.slot] = value;
                self.custom = true;
                self.select(self.slot);
            }
        });
    }
}

// A tiny platform print gives immediate feedback on both ramps together.
fn proof(ui: &mut Ui, inks: Inks) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), egui::Sense::hover());
    let p = ui.painter();
    let at = |x: i32, y: i32| r.min + vec2(x as f32 * r.width() / 120., y as f32 * 3.);
    let fill = |x, y, w, h, i: usize| {
        p.rect_filled(
            Rect::from_min_max(at(x, y), at(x + w, y + h)),
            0.,
            colour(inks[i]),
        );
    };
    fill(0, 0, 120, 20, 1);
    fill(0, 4, 120, 11, 2);
    fill(0, 12, 120, 3, 1);
    for x in (4..120).step_by(20) {
        fill(x, 6, 12, 6, 5);
        fill(x + 1, 7, 10, 4, 6);
        fill(x + 1, 7, 10, 1, 7);
        fill(x + 5, 6, 1, 6, 1);
        fill(x - 4, 3, 2, 12, 0);
        fill(x - 2, 4, 1, 11, 3);
    }
    fill(0, 2, 120, 2, 0);
    fill(0, 15, 120, 1, 4);
    fill(0, 16, 120, 4, 0);
    fill(0, 18, 120, 1, 3);
}

enum Action {
    Edit,
    Cancel,
    Apply(Option<Inks>),
}

pub(super) fn dialog(ctx: &egui::Context, d: &mut Document) {
    let Some(draft) = &mut d.palette else { return };
    let bounds = ctx.content_rect();
    let response = egui::Modal::new(egui::Id::new("station-colours"))
        .frame(
            egui::Frame::new()
                .inner_margin(14)
                .fill(C::from_rgb(28, 38, 40))
                .corner_radius(6),
        )
        .show(ctx, |ui| {
            ui.set_width((bounds.width() - 48.).clamp(240., 410.));
            ui.visuals_mut().override_text_color = Some(C::from_rgb(231, 231, 211));
            egui::ScrollArea::vertical()
                .max_height((bounds.height() - 48.).max(80.))
                .show(ui, |ui| draft.controls(ui, d.stock))
                .inner
        });
    if response.should_close() {
        d.palette = None;
    } else {
        match response.inner {
            Action::Edit => {}
            Action::Cancel => d.palette = None,
            Action::Apply(inks) => {
                d.pair.sheet.set_pigments(inks);
                d.history.observe(&d.pair.sheet, false);
                d.palette = None;
            }
        }
    }
}
