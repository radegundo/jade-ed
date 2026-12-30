use bevy::math::Vec2;
use bevy_egui::egui;
use serde::{Deserialize, Deserializer, Serialize};
use std::ops::RangeInclusive;

const IDLE: RangeInclusive<u16> = 60..=600;
const WARNING: RangeInclusive<u16> = 72..=240;
const BLAST: RangeInclusive<u16> = 24..=120;
const COOLDOWN: RangeInclusive<u16> = 36..=360;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Vent {
    pub at: Vec2,
    pub quarter: u8,
    pub idle: u16,
    pub warning: u16,
    pub blast: u16,
    pub cooldown: u16,
}

// A missing field is a legacy sheet. An explicitly present field must be an object.
pub(super) fn read_present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vent>, D::Error> {
    Vent::deserialize(d).map(Some)
}

impl Vent {
    pub fn new(at: Vec2) -> Self {
        Self {
            at,
            quarter: 0,
            idle: 180,
            warning: 108,
            blast: 54,
            cooldown: 120,
        }
    }
    pub fn valid(self) -> bool {
        self.at.is_finite()
            && self.quarter < 4
            && IDLE.contains(&self.idle)
            && WARNING.contains(&self.warning)
            && BLAST.contains(&self.blast)
            && COOLDOWN.contains(&self.cooldown)
    }
    pub fn rotate(&mut self) {
        self.quarter = (self.quarter + 1) % 4;
    }
    pub fn axis(self) -> Vec2 {
        [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y][usize::from(self.quarter)]
    }
    pub fn half_size(self) -> Vec2 {
        let axis = self.axis();
        axis.abs() * 3. + axis.perp().abs() * 1.5
    }
    fn cycle(self) -> u16 {
        self.idle + self.warning + self.blast + self.cooldown
    }
    fn stages(self) -> [(Phase, u16); 4] {
        let blast_start = self.idle + self.warning;
        [
            (Phase::Idle, 0),
            (Phase::Warning, self.idle),
            (Phase::Blast, blast_start),
            (Phase::Cooldown, blast_start + self.blast),
        ]
    }
    pub fn phase(self, tick: u16) -> Phase {
        let tick = tick % self.cycle();
        self.stages()
            .into_iter()
            .rev()
            .find(|(_, start)| tick >= *start)
            .unwrap()
            .0
    }

    pub fn controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .button("Rotate 90°")
                .on_hover_text("R over the plan")
                .clicked()
            {
                self.rotate();
            }
            ui.label(["East +X", "North +Y", "West −X", "South −Y"][usize::from(self.quarter)]);
        });
        ui.small("Phase lengths · ticks at 120 Hz");
        egui::Grid::new("vent-phase-lengths")
            .num_columns(4)
            .spacing([6., 3.])
            .show(ui, |ui| {
                for (i, (name, value, range)) in [
                    ("Idle", &mut self.idle, IDLE),
                    ("Warning", &mut self.warning, WARNING),
                    ("Blast", &mut self.blast, BLAST),
                    ("Cooldown", &mut self.cooldown, COOLDOWN),
                ]
                .into_iter()
                .enumerate()
                {
                    ui.label(name);
                    ui.add(egui::DragValue::new(value).range(range));
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Idle,
    Warning,
    Blast,
    Cooldown,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Warning => "Warning",
            Self::Blast => "Blast",
            Self::Cooldown => "Cooldown",
        }
    }
    pub fn color(self) -> egui::Color32 {
        match self {
            Self::Idle => egui::Color32::from_rgb(157, 184, 180),
            Self::Warning => egui::Color32::from_rgb(255, 207, 89),
            Self::Blast => egui::Color32::from_rgb(255, 126, 93),
            Self::Cooldown => egui::Color32::from_rgb(152, 191, 225),
        }
    }
}

#[derive(Default)]
pub(super) struct CyclePreview {
    pub tick: u16,
    started: Option<f64>,
}

impl CyclePreview {
    pub fn show(&mut self, ui: &mut egui::Ui, vent: Vent) {
        let now = ui.input(|i| i.time);
        let cycle = vent.cycle();
        self.tick = self.tick.min(cycle - 1);
        if let Some(started) = self.started {
            self.tick = (((now - started).max(0.) * 120.) as u64 % u64::from(cycle)) as u16;
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        ui.horizontal(|ui| {
            if ui
                .button("First shot")
                .on_hover_text("Start the vent cycle at tick zero")
                .clicked()
            {
                self.started = Some(now);
                self.tick = 0;
            }
            if ui
                .add_enabled(self.started.is_some(), egui::Button::new("Pause"))
                .clicked()
            {
                self.started = None;
            }
            let phase = vent.phase(self.tick);
            ui.colored_label(phase.color(), egui::RichText::new(phase.name()).strong());
        });
        if ui
            .add(egui::Slider::new(&mut self.tick, 0..=cycle - 1).text("Tick"))
            .changed()
        {
            self.started = None;
        }
        ui.horizontal_wrapped(|ui| {
            for (phase, tick) in vent.stages() {
                if ui.small_button(phase.name()).clicked() {
                    self.started = None;
                    self.tick = tick;
                }
            }
        });
    }
}
