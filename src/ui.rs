use crate::map::{Map, SideDefTextures};
use crate::mode::{EditorMode, ModeState};
use crate::save::{Action, Kind, MAPS_DIR, SaveState, Target, map_path};
use crate::textures::{ORIGINALS, TextureCatalog, ThumbnailCache, load_repeat};
use crate::tools::{EditorTool, Selection, ToolState};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, egui};

pub struct UiPlugin;

pub fn canvas_keys(
    input: Option<Res<bevy_egui::input::EguiWantsInput>>,
    desk: Option<Res<crate::encounter::Desk>>,
) -> bool {
    !desk.is_some_and(|d| d.visible) && !input.is_some_and(|i| i.wants_any_keyboard_input())
}

const SCENES: [(&str, &str, egui::Color32); 7] = [
    (
        "atrium",
        "Atrium · Glass garden",
        egui::Color32::from_rgb(132, 163, 125),
    ),
    (
        "foundry",
        "Foundry · Furnace zigzag",
        egui::Color32::from_rgb(175, 142, 99),
    ),
    (
        "tidal",
        "Tidal · Forked docks",
        egui::Color32::from_rgb(132, 167, 174),
    ),
    (
        "station",
        "Station · Platform 07",
        egui::Color32::from_rgb(181, 154, 121),
    ),
    (
        "sample",
        "Sample · Midnight Matinee",
        egui::Color32::from_rgb(175, 137, 139),
    ),
    (
        "observatory",
        "Observatory · The Hanging Sun",
        egui::Color32::from_rgb(194, 174, 126),
    ),
    (
        "cloister",
        "Sunken Cloister",
        egui::Color32::from_rgb(148, 166, 119),
    ),
];

const ARCADE_NAVY: egui::Color32 = egui::Color32::from_rgb(32, 44, 46);
const ARCADE_CREAM: egui::Color32 = egui::Color32::from_rgb(224, 216, 190);
const ARCADE_MOSS: egui::Color32 = egui::Color32::from_rgb(143, 160, 119);
const ARCADE_IVORY: egui::Color32 = egui::Color32::from_rgb(244, 238, 216);
const ARCADE_GOLD: egui::Color32 = egui::Color32::from_rgb(146, 132, 93);
// Two utility symbols followed by one tile per scene, in catalogue order.
// Keep the menu art out of the paintable material collection.
fn map_symbols(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("jade-map-symbols");
    ctx.data_mut(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
            let atlas = Image::from_buffer(
                include_bytes!("map-symbols.png"),
                ImageType::Extension("png"),
                CompressedImageFormats::empty(),
                true,
                ImageSampler::nearest(),
                default(),
            )
            .expect("built-in map symbols");
            let size = [atlas.width() as usize, atlas.height() as usize];
            let image =
                egui::ColorImage::from_rgba_unmultiplied(size, atlas.data.as_deref().unwrap());
            let handle = ctx.load_texture("map-symbols", image, egui::TextureOptions::NEAREST);
            ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        })
}

fn arcade_item(
    ui: &mut egui::Ui,
    atlas: &egui::TextureHandle,
    index: usize,
    title: &str,
    accent: egui::Color32,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title)
    });
    let active = response.hovered() || response.has_focus();
    let painter = ui.painter();
    let (base, edge, text) = if active {
        (ARCADE_MOSS, ARCADE_IVORY, ARCADE_NAVY)
    } else {
        (
            egui::Color32::from_rgb(39, 53, 55),
            egui::Color32::from_rgb(82, 94, 81),
            ARCADE_CREAM,
        )
    };
    painter.rect_filled(rect, 0., edge);
    painter.rect_filled(rect.shrink(1.), 0., base);
    if active {
        let px = 2.0;
        let x = rect.left() + 2.0;
        let y = rect.center().y - 3.0;
        for (dx, dy) in [(2., 0.), (0., 2.), (2., 2.), (4., 2.), (2., 4.)] {
            painter.rect_filled(
                egui::Rect::from_min_size(egui::pos2(x + dx, y + dy), egui::vec2(px, px)),
                0.,
                ARCADE_IVORY,
            );
        }
    } else {
        let stripe = egui::Rect::from_min_size(rect.min, egui::vec2(3., rect.height()));
        painter.rect_filled(stripe, 0., accent);
    }
    let u = 1. / (SCENES.len() + 2) as f32;
    let uv = egui::Rect::from_min_max(
        egui::pos2(index as f32 * u, 0.),
        egui::pos2((index + 1) as f32 * u, 1.),
    );
    let icon = egui::Rect::from_min_size(rect.min + egui::vec2(7., 2.), egui::vec2(32., 32.));
    painter.image(atlas.id(), icon, uv, egui::Color32::WHITE);
    let font = egui::FontId::proportional(14.);
    let label = painter.layout(title.to_owned(), font, text, f32::INFINITY);
    let pos = egui::pos2(rect.left() + 46., rect.center().y - label.size().y / 2.);
    let overflow = pos.x + label.size().x > rect.right() - 6.;
    painter
        .with_clip_rect(rect.shrink(4.))
        .galley(pos, label, text);
    if active {
        ui.output_mut(|output| output.cursor_icon = egui::CursorIcon::PointingHand);
    }
    if overflow {
        response.on_hover_text(title)
    } else {
        response
    }
}

fn choose_map(ui: &mut egui::Ui, state: &mut SaveState, name: &str) {
    name.clone_into(&mut state.map_name);
    state.confirm = None;
    state.overwrite = None;
    state.pending = Some(Action::Load);
    ui.close();
}

fn map_menu(ui: &mut egui::Ui, state: &mut SaveState) {
    ui.menu_button(egui::RichText::new("Open map").strong(), |ui| {
        let atlas = map_symbols(ui.ctx());
        ui.set_min_width(300.0);
        ui.set_max_width(306.0);
        egui::Frame::new()
            .fill(ARCADE_NAVY)
            .stroke(egui::Stroke::new(1.0, ARCADE_GOLD))
            .inner_margin(egui::Margin::same(7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("OPEN MAP")
                            .color(ARCADE_CREAM)
                            .strong()
                            .monospace(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("JADE-ED")
                                .color(ARCADE_MOSS)
                                .small()
                                .monospace(),
                        );
                    });
                });
                ui.add_space(3.0);
                ui.label(
                    egui::RichText::new("JADE ORIGINALS")
                        .color(ARCADE_MOSS)
                        .small()
                        .monospace(),
                );
                ui.add_space(3.0);
                for (i, (name, title, color)) in SCENES.iter().enumerate() {
                    if arcade_item(ui, &atlas, i + 2, title, *color).clicked() {
                        choose_map(ui, state, name);
                    }
                }
                ui.add_space(4.0);
                ui.separator();
                ui.label(
                    egui::RichText::new("LEGACY / PRACTICE")
                        .color(ARCADE_MOSS)
                        .small()
                        .monospace(),
                );
                if arcade_item(ui, &atlas, 0, "Test · Legacy practice map", ARCADE_MOSS).clicked()
                {
                    choose_map(ui, state, "test");
                }
                ui.add_space(4.0);
                ui.separator();
                ui.label(
                    egui::RichText::new("SAVED MAPS")
                        .color(ARCADE_MOSS)
                        .small()
                        .monospace(),
                );
                let Ok(entries) = std::fs::read_dir(MAPS_DIR) else {
                    ui.label(egui::RichText::new("Map folder unavailable").color(ARCADE_CREAM));
                    return;
                };
                let mut names = Vec::new();
                for entry in entries.flatten() {
                    let path = entry.path();
                    if let Some(name) = path.file_stem().and_then(|s| s.to_str())
                        && name != "test"
                        && !SCENES.iter().any(|scene| scene.0 == name)
                        && path == std::path::Path::new(&map_path(name))
                        && path.is_file()
                    {
                        names.push(name.to_owned());
                    }
                }
                names.sort();
                if names.is_empty() {
                    ui.label(
                        egui::RichText::new("No other maps yet")
                            .color(ARCADE_CREAM)
                            .weak(),
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(144.0)
                    .show(ui, |ui| {
                        for name in names {
                            if arcade_item(ui, &atlas, 1, &name, ARCADE_MOSS).clicked() {
                                choose_map(ui, state, &name);
                            }
                        }
                    });
            });
    });
}

fn height_field(ui: &mut egui::Ui, label: &str, value: &mut f32) -> egui::Response {
    ui.label(label);
    let response = ui.add(
        egui::DragValue::new(value)
            .speed(0.25)
            .update_while_editing(false),
    );
    // egui checks focus loss again next frame. Don't let a cancelled draft commit then.
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.remove::<String>(response.id));
    }
    response
}

fn edit_heights(ui: &mut egui::Ui, labels: [&str; 2], low: f32, high: f32) -> Option<(f32, f32)> {
    let mut bounds = (low, high);
    ui.horizontal_wrapped(|ui| {
        height_field(ui, labels[0], &mut bounds.0);
        height_field(ui, labels[1], &mut bounds.1);
    });
    valid_change((low, high), bounds)
}

fn valid_change(old: (f32, f32), new: (f32, f32)) -> Option<(f32, f32)> {
    (new != old && new.0.is_finite() && new.1.is_finite() && new.0 < new.1).then_some(new)
}

fn document_bar(ui: &mut egui::Ui, state: &mut SaveState, map: &Map, select: bool) {
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(state.can_undo(), egui::Button::new("Undo"))
            .on_hover_text("Ctrl+Z")
            .clicked()
        {
            state.pending = Some(Action::Undo);
        }
        if ui
            .add_enabled(state.can_redo(), egui::Button::new("Redo"))
            .on_hover_text("Ctrl+Shift+Z / Ctrl+Y")
            .clicked()
        {
            state.pending = Some(Action::Redo);
        }
        if state.dirty(map) {
            ui.colored_label(egui::Color32::GOLD, "Unsaved changes");
        } else {
            ui.label("No changes");
        }
        ui.small(format!(
            "{} sectors · {} vertices",
            map.sectors.len(),
            map.vertices.len()
        ));
    });
    ui.horizontal_wrapped(|ui| {
        map_menu(ui, state);
        ui.label("Map name:");
        if ui
            .add(
                egui::TextEdit::singleline(&mut state.map_name)
                    .hint_text("unnamed")
                    .desired_width(120.0),
            )
            .changed()
        {
            state.confirm = None;
            state.overwrite = None;
        }
        if ui.button("Save").on_hover_text("Ctrl+S / Alt+S").clicked() {
            state.pending = Some(Action::Save);
        }
        if ui.button("Load").on_hover_text("Ctrl+L").clicked() {
            state.pending = Some(Action::Load);
        }
    });
    ui.small(map_path(&state.map_name));
    if let Some(path) = &state.confirm {
        ui.colored_label(
            egui::Color32::GOLD,
            format!("Discard edits and history to load {path}?"),
        );
        ui.horizontal(|ui| {
            if ui.button("Keep editing").clicked() {
                state.confirm = None;
            }
            if ui.button("Discard and load").clicked() {
                state.pending = Some(Action::DiscardAndLoad);
            }
        });
    }
    if let Some(path) = &state.overwrite {
        ui.separator();
        ui.colored_label(egui::Color32::GOLD, "Replace existing file?");
        ui.label(path.as_str());
        ui.horizontal_wrapped(|ui| {
            if ui.button("Cancel").clicked() {
                state.overwrite = None;
            }
            if ui.button("Replace").clicked() {
                state.pending = Some(Action::Overwrite);
            }
        });
        ui.separator();
    }
    inspector(ui, state, select);
    ui.separator();
}

pub(super) fn inspector(ui: &mut egui::Ui, state: &mut SaveState, select: bool) {
    use egui::{Color32, RichText};
    let report = &state.report;
    let summary = match report.issues.first().map(|i| i.kind) {
        Some(Kind::Save) => ("Save blocked · graph paused", Color32::LIGHT_RED),
        Some(Kind::Play) => ("Playtest warning · draft can save", Color32::GOLD),
        Some(Kind::Review) => ("Review routes · optional", Color32::LIGHT_BLUE),
        None => ("No geometry or spawn flags", Color32::LIGHT_GREEN),
    };
    let mut jump = None;
    egui::CollapsingHeader::new(
        RichText::new(format!("Map inspector · {}", summary.0)).color(summary.1),
    )
    .id_salt("map-inspector")
    .default_open(true)
    .show(ui, |ui| {
        if report.groups > 0 {
            ui.label(format!(
                "{} portal pairs · {} groups by opening height",
                report.pairs, report.groups
            ));
        }
        ui.small(if select {
            "Click to frame in 2D · routes ignore obstacles"
        } else {
            "Finish drawing and choose Select to locate"
        });
        egui::ScrollArea::vertical()
            .id_salt("map-rows")
            .max_height(172.)
            .show(ui, |ui| {
                ui.add_enabled_ui(select, |ui| {
                    for issue in &report.issues {
                        let (tag, color) = match issue.kind {
                            Kind::Save => ("Error", Color32::LIGHT_RED),
                            Kind::Play => ("Jade check", Color32::GOLD),
                            Kind::Review => ("Review", Color32::LIGHT_BLUE),
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("{tag} · {}", issue.text)).color(color),
                                )
                                .wrap(),
                            )
                            .clicked()
                        {
                            jump = Some(issue.target);
                        }
                    }
                    for (i, room) in report.rooms.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            let spawn = if room.spawn { " · spawn" } else { "" };
                            let group = room.group.map(|n| format!(" · G{n}")).unwrap_or_default();
                            if ui
                                .button(format!("Sector {}{group}{spawn}", room.id))
                                .clicked()
                            {
                                jump = Some(Target::Sector(i));
                            }
                            if room.group.is_some() && room.links.is_empty() {
                                ui.small("No portals");
                            }
                            for link in &room.links {
                                let color = if link.open() {
                                    Color32::LIGHT_BLUE
                                } else {
                                    Color32::GOLD
                                };
                                let status = if link.open() { "" } else { " closed" };
                                if ui
                                    .small_button(
                                        RichText::new(format!("→ {}{status}", link.to))
                                            .color(color),
                                    )
                                    .on_hover_text(format!(
                                        "Wall {} · overlap {} · higher floor + 1.6 must lie strictly inside",
                                        link.wall, link.gap
                                    ))
                                    .clicked()
                                {
                                    jump = Some(Target::Wall(i, link.wall));
                                }
                            }
                        });
                    }
                });
            });
    });
    if jump.is_some() {
        state.locate = jump;
    }
    ui.collapsing("Playtest checklist", |ui| {
        ui.small("1 · Clear Jade checks. Review routes and textures.");
        ui.small("2 · Save first. From the editor root, with trusted sibling Jade:");
        let path = map_path(&state.map_name);
        let name = path
            .trim_start_matches("assets/maps/")
            .trim_end_matches(".json");
        ui.monospace(format!("sh tools/playtest.sh {name} --check"));
        ui.monospace(format!("sh tools/playtest.sh {name}"));
        ui.small("3 · Walk both directions. Check spawn, openings and obstacles.");
    });
}

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((EguiPlugin::default(),));
        // The UI overlay owns the single primary context in both modes.
        app.world_mut()
            .resource_mut::<EguiGlobalSettings>()
            .auto_create_primary_context = false;
        app.init_resource::<crate::encounter::Desk>();
        app.add_systems(EguiPrimaryContextPass, editor_ui);
        app.add_systems(Update, crate::encounter::poll_playtest);
    }
}

//------------------------------TEXTURE BROWSER STATE------------------

/// One paintable surface on a selected sector / wall / obstacle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SurfaceSlot {
    Floor,
    Ceiling,
    WallUpper,
    WallMiddle,
    WallLower,
    ObstacleSide,
    ObstacleTop,
    ObstacleBottom,
}

fn slot_label(slot: SurfaceSlot) -> &'static str {
    match slot {
        SurfaceSlot::Floor => "Floor",
        SurfaceSlot::Ceiling => "Ceiling",
        SurfaceSlot::WallUpper => "Wall upper",
        SurfaceSlot::WallMiddle => "Wall middle",
        SurfaceSlot::WallLower => "Wall lower",
        SurfaceSlot::ObstacleSide => "Obstacle side",
        SurfaceSlot::ObstacleTop => "Obstacle top",
        SurfaceSlot::ObstacleBottom => "Obstacle bottom",
    }
}

/// Persistent browser state (category, filter, active paint target).
#[derive(Default)]
struct TextureBrowserState {
    category: Option<String>,
    filter: String,
    active_slot: Option<SurfaceSlot>,
}

const THUMB_SIZE: f32 = 72.0;

type WallKey = (usize, usize); // sector position, wall position

// Resolve both records before painting either. A room pair can have several
// doors. The lower live ID owns the visible material in the preview.
fn wall_targets(map: &Map, selection: &Selection) -> Option<(WallKey, Option<WallKey>)> {
    let (sid, wi) = selection.wall?;
    let si = map.sectors.iter().position(|s| s.id == sid)?;
    let selected = (si, wi);
    let wall = map.sectors[si].walls.get(wi)?;
    let Some(back) = &wall.back_side_def else {
        return Some((selected, None));
    };
    if back.facing == sid {
        return None;
    }
    let other = map.sectors.iter().position(|s| s.id == back.facing)?;
    let mut peers = map.sectors[other]
        .walls
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r.start_idx == wall.end_idx
                && r.end_idx == wall.start_idx
                && r.back_side_def.as_ref().is_some_and(|b| b.facing == sid)
        });
    let peer = (other, peers.next()?.0);
    if peers.next().is_some() {
        return None;
    }
    Some(if sid < back.facing {
        (selected, Some(peer))
    } else {
        (peer, Some(selected))
    })
}

/// Which slots the current selection offers.
fn available_slots(selection: &Selection, map: &Map) -> Vec<SurfaceSlot> {
    let mut slots = Vec::new();
    if let Some(si) = selection.sector
        && si < map.sectors.len()
    {
        slots.push(SurfaceSlot::Floor);
        slots.push(SurfaceSlot::Ceiling);
    }
    if let Some((_, peer)) = wall_targets(map, selection) {
        if peer.is_some() {
            slots.push(SurfaceSlot::WallUpper);
            slots.push(SurfaceSlot::WallLower);
        } else {
            slots.push(SurfaceSlot::WallMiddle);
        }
    }
    if let Some((sid, oid)) = selection.obstacle
        && let Some(si) = map.sectors.iter().position(|s| s.id == sid)
        && map.sectors[si].obstacles.iter().any(|o| o.id == oid)
    {
        slots.push(SurfaceSlot::ObstacleSide);
        slots.push(SurfaceSlot::ObstacleTop);
        slots.push(SurfaceSlot::ObstacleBottom);
    }
    slots
}

/// The texture currently assigned to a slot, if its selection is still valid.
fn slot_handle<'a>(
    map: &'a Map,
    selection: &Selection,
    slot: SurfaceSlot,
) -> Option<&'a Handle<Image>> {
    match slot {
        SurfaceSlot::Floor | SurfaceSlot::Ceiling => {
            let s = selection.sector.and_then(|si| map.sectors.get(si))?;
            Some(match slot {
                SurfaceSlot::Floor => &s.floor_texture,
                _ => &s.ceiling_texture,
            })
        }
        SurfaceSlot::WallUpper | SurfaceSlot::WallMiddle | SurfaceSlot::WallLower => {
            let ((si, wid), _) = wall_targets(map, selection)?;
            let wall = map.sectors.get(si)?.walls.get(wid)?;
            match slot {
                SurfaceSlot::WallUpper => wall.front_side_def.textures.upper.as_ref(),
                SurfaceSlot::WallMiddle => wall.front_side_def.textures.middle.as_ref(),
                SurfaceSlot::WallLower => wall.front_side_def.textures.lower.as_ref(),
                _ => unreachable!(),
            }
        }
        SurfaceSlot::ObstacleSide | SurfaceSlot::ObstacleTop | SurfaceSlot::ObstacleBottom => {
            let (sid, oid) = selection.obstacle?;
            let si = map.sectors.iter().position(|s| s.id == sid)?;
            let obs = map
                .sectors
                .get(si)?
                .obstacles
                .iter()
                .find(|o| o.id == oid)?;
            Some(match slot {
                SurfaceSlot::ObstacleSide => &obs.side_texture,
                SurfaceSlot::ObstacleTop => &obs.top_texture,
                SurfaceSlot::ObstacleBottom => &obs.bottom_texture,
                _ => unreachable!(),
            })
        }
    }
}

/// Assign a texture to a slot. Portal walls get both sides mirrored so the
/// preview and the far side stay consistent.
fn apply_slot_texture(
    map: &mut Map,
    selection: &Selection,
    slot: SurfaceSlot,
    handle: Handle<Image>,
) {
    match slot {
        SurfaceSlot::Floor => {
            if let Some(si) = selection.sector
                && si < map.sectors.len()
            {
                map.sectors[si].floor_texture = handle;
            }
        }
        SurfaceSlot::Ceiling => {
            if let Some(si) = selection.sector
                && si < map.sectors.len()
            {
                map.sectors[si].ceiling_texture = handle;
            }
        }
        SurfaceSlot::WallUpper | SurfaceSlot::WallMiddle | SurfaceSlot::WallLower => {
            let Some((owner, peer)) = wall_targets(map, selection) else {
                return;
            };
            for (si, wid) in std::iter::once(owner).chain(peer) {
                let wall = &mut map.sectors[si].walls[wid];
                set_wall_slot(slot, &mut wall.front_side_def.textures, &handle);
                if let Some(back) = &mut wall.back_side_def {
                    set_wall_slot(slot, &mut back.textures, &handle);
                }
            }
        }
        SurfaceSlot::ObstacleSide | SurfaceSlot::ObstacleTop | SurfaceSlot::ObstacleBottom => {
            if let Some((sid, oid)) = selection.obstacle
                && let Some(si) = map.sectors.iter().position(|s| s.id == sid)
                && let Some(oi) = map.sectors[si].obstacles.iter().position(|o| o.id == oid)
            {
                let obs = &mut map.sectors[si].obstacles[oi];
                match slot {
                    SurfaceSlot::ObstacleSide => obs.side_texture = handle,
                    SurfaceSlot::ObstacleTop => obs.top_texture = handle,
                    SurfaceSlot::ObstacleBottom => obs.bottom_texture = handle,
                    _ => unreachable!(),
                }
            }
        }
    }
}

fn set_wall_slot(slot: SurfaceSlot, textures: &mut SideDefTextures, handle: &Handle<Image>) {
    match slot {
        SurfaceSlot::WallUpper => textures.upper = Some(handle.clone()),
        SurfaceSlot::WallMiddle => textures.middle = Some(handle.clone()),
        SurfaceSlot::WallLower => textures.lower = Some(handle.clone()),
        _ => {}
    }
}

fn handle_path(server: &AssetServer, handle: &Handle<Image>) -> String {
    server
        .get_path(handle.id())
        .map(|p| p.to_string())
        .unwrap_or_else(|| "unloaded".to_string())
}

fn filter_matches(path: &str, filter_lower: &str) -> bool {
    if filter_lower.is_empty() {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    name.contains(filter_lower)
}

//------------------------------EDITOR UI-------------------------------

fn editor_ui(
    mut contexts: EguiContexts,
    mode: Res<ModeState>,
    mut tool_state: ResMut<ToolState>,
    mut map: ResMut<Map>,
    selection: Res<Selection>,
    mut save_state: ResMut<SaveState>,
    asset_server: Res<AssetServer>,
    images: Res<Assets<Image>>,
    catalog: Res<TextureCatalog>,
    mut thumb_cache: ResMut<ThumbnailCache>,
    mut browser: Local<TextureBrowserState>,
    mut desk: ResMut<crate::encounter::Desk>,
    missing: Res<crate::textures::MissingPhotos>,
) {
    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };

    if desk.visible {
        desk.show(ctx);
        return;
    }
    egui::Window::new("Jade-ed").show(ctx, |ui| {
        // The non-scrolling window grows with its contents, but egui starts
        // with last frame's clip height. Paint new inspector rows immediately
        // when a longer report moves the tool controls down.
        let mut clip = ui.clip_rect();
        clip.max.y = ui.ctx().content_rect().bottom();
        ui.set_clip_rect(clip);

        document_bar(ui,&mut save_state,&map,tool_state.tool==EditorTool::Select);
        let mode_label = match mode.mode {
            EditorMode::View3D => "3D View (Tab for 2D)",
            EditorMode::Edit2D => "2D Edit (Tab for 3D)",
        };
        ui.horizontal(|ui| {
            ui.label(mode_label);
            if ui.button("Encounter plan").clicked() {
                desk.open_from_editor(&map, &asset_server, &save_state.map_name);
            }
        });
        if !missing.current.is_empty(){
            ui.collapsing(format!("Missing legacy photos ({})",missing.current.len()),|ui|{
                ui.small("Amber checks mark these missing files. Their paths are kept on save.");
                for name in &missing.current{ui.monospace(name);}
            });
        }
        ui.separator();

        ui.horizontal_wrapped(|ui| {
            ui.label("Tool:");
            ui.radio_value(&mut tool_state.tool, EditorTool::Select, "Select");
            ui.radio_value(&mut tool_state.tool, EditorTool::DrawSector, "Draw Sector");
            ui.radio_value(&mut tool_state.tool, EditorTool::DrawWall, "Draw Wall");
            ui.radio_value(&mut tool_state.tool, EditorTool::PlaceObstacle, "Obstacle");
        });

        let hint = match tool_state.tool {
            EditorTool::Select if mode.mode == EditorMode::View3D => "RMB to look · WASD to fly · Q/E down/up",
            EditorTool::Select =>
                "Click to select · drag to move\n[ ] lower surface · Shift + [ ] upper surface",
            EditorTool::DrawSector =>
                "Click corners once · Right-click/Enter closes · Esc cancels",
            EditorTool::DrawWall => "Click start then end · Right-click/Esc to cancel",
            EditorTool::PlaceObstacle => "Drag a rectangle inside a sector",
        };
        ui.label(hint);
        if mode.mode == EditorMode::Edit2D {
            ui.small("Pan: middle drag or hold Space before left drag");
        }

        if
            mode.mode == EditorMode::View3D &&
            matches!(
                tool_state.tool,
                EditorTool::DrawSector | EditorTool::DrawWall | EditorTool::PlaceObstacle
            )
        {
            ui.colored_label(egui::Color32::YELLOW, "Press Tab to switch to 2D mode to draw");
        }

        ui.separator();
        if let Some(idx) = selection.sector && idx < map.sectors.len() {
            let id = map.sectors[idx].id;
            ui.label(format!("Sector {id} heights"));
            let s = &map.sectors[idx];
            if let Some(bounds) = ui.push_id(("s", id), |ui| {
                edit_heights(ui, ["Floor:", "Ceiling:"], s.floor_height, s.ceiling_height)
            }).inner {
                let target = &mut map.sectors[idx];
                (target.floor_height, target.ceiling_height) = bounds;
            }
        }
        if
            let Some((sid, oid)) = selection.obstacle &&
            let Some(si) = map.sectors.iter().position(|s| s.id == sid) &&
            let Some(oi) = map.sectors[si].obstacles.iter().position(|o| o.id == oid)
        {
            ui.label(format!("Obstacle {oid} heights"));
            let o = &map.sectors[si].obstacles[oi];
            if let Some(bounds) = ui.push_id(("o", sid, oid), |ui| {
                edit_heights(ui, ["Bottom:", "Top:"], o.bottom, o.top)
            }).inner {
                let target = &mut map.sectors[si].obstacles[oi];
                (target.bottom, target.top) = bounds;
            }
        }
        if
            let Some((sid, wid)) = selection.wall &&
            let Some(si) = map.sectors.iter().position(|s| s.id == sid) &&
            wid < map.sectors[si].walls.len()
        {
            let is_portal = map.sectors[si].walls[wid].back_side_def.is_some();
            ui.label(format!(
                "Wall {wid} in sector {sid}{}",
                if is_portal { " (portal)" } else { "" }
            ));
            for slot in [
                SurfaceSlot::WallUpper,
                SurfaceSlot::WallMiddle,
                SurfaceSlot::WallLower,
            ] {
                let short = slot_handle(&map, &selection, slot)
                    .map(|h| {
                        let p = handle_path(&asset_server, h);
                        p.rsplit('/').next().unwrap_or(&p).to_string()
                    })
                    .unwrap_or_else(|| "—".to_string());
                ui.label(format!("  {}: {short}", slot_label(slot)));
            }
        }
        if mode.mode == EditorMode::View3D {
            ui.colored_label(
                egui::Color32::GRAY,
                "In 3D, click a sector/obstacle/wall to select it, then drag the green/blue height handles (or the obstacle body) or paint it from the Textures window."
            );
        }

        if let Some(message) = &tool_state.message {
            ui.colored_label(egui::Color32::LIGHT_BLUE, message);
        }

    });

    texture_browser_ui(
        ctx,
        &mut map,
        &selection,
        &mut tool_state,
        &asset_server,
        &images,
        &catalog,
        &mut thumb_cache,
        &mut browser,
    );
}

//------------------------------TEXTURE WINDOW--------------------------

fn texture_browser_ui(
    ctx: &egui::Context,
    map: &mut ResMut<Map>,
    selection: &Selection,
    tool_state: &mut ToolState,
    asset_server: &AssetServer,
    images: &Assets<Image>,
    catalog: &TextureCatalog,
    thumb_cache: &mut ThumbnailCache,
    browser: &mut TextureBrowserState,
) {
    egui::Window::new("Textures")
        .default_pos(egui::pos2(
            (ctx.content_rect().right() - 390.0).max(0.0),
            16.0,
        ))
        .default_width(360.0)
        .show(ctx, |ui| {
            let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::Pos2::new(1.0, 1.0));

            // ── Paint target slots ──────────────────────────────
            let slots = available_slots(selection, map);
            if slots.is_empty() {
                browser.active_slot = None;
                if selection.wall.is_some() {
                    ui.label("No safe wall target. Check the return portal or undo.");
                } else {
                    ui.label("Select a sector, wall or obstacle to paint it.");
                }
            } else {
                if browser
                    .active_slot
                    .map(|s| !slots.contains(&s))
                    .unwrap_or(true)
                {
                    browser.active_slot = slots.first().copied();
                }
                ui.label("Paint target:");
                for slot in slots {
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut browser.active_slot, Some(slot), slot_label(slot));
                        if let Some(handle) = slot_handle(map, selection, slot) {
                            let path = handle_path(asset_server, handle);
                            if let Some(id) = thumb_cache.ensure(ui, asset_server, images, &path) {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::Vec2::splat(22.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                            }
                            let short = path.rsplit('/').next().unwrap_or(&path);
                            ui.label(egui::RichText::new(short).small().monospace());
                        }
                    });
                }
            }
            ui.separator();

            // ── Browser controls ────────────────────────────────
            if let Some(originals) = catalog.category_paths(ORIGINALS)
                && ui
                    .selectable_label(
                        browser.category.as_deref() == Some(ORIGINALS),
                        egui::RichText::new(format!("{ORIGINALS} · {} materials", originals.len()))
                            .strong(),
                    )
                    .clicked()
            {
                browser.category = Some(ORIGINALS.into());
                browser.filter.clear();
            }
            egui::ComboBox::from_id_salt("tex_category")
                .selected_text(
                    browser
                        .category
                        .clone()
                        .unwrap_or_else(|| "All".to_string()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut browser.category, None, "All");
                    for cat in &catalog.categories {
                        ui.selectable_value(&mut browser.category, Some(cat.clone()), cat);
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Filter:");
                ui.add(
                    egui::TextEdit::singleline(&mut browser.filter)
                        .hint_text("e.g. WAL")
                        .desired_width(140.0),
                );
            });

            let filter_lower = browser.filter.trim().to_lowercase();
            let paths: Vec<&String> = match &browser.category {
                Some(cat) => catalog
                    .category_paths(cat)
                    .map(|ps| {
                        ps.iter()
                            .filter(|p| filter_matches(p, &filter_lower))
                            .collect()
                    })
                    .unwrap_or_default(),
                None => catalog
                    .categories
                    .iter()
                    .flat_map(|c| catalog.category_paths(c).unwrap())
                    .filter(|p| filter_matches(p, &filter_lower))
                    .collect(),
            };
            if paths.is_empty() {
                ui.label("No textures match.");
                return;
            }

            // ── Virtualized thumbnail grid ──────────────────────
            let spacing_x = ui.spacing().item_spacing.x;
            let per_row = ((ui.available_width() + spacing_x) / (THUMB_SIZE + spacing_x))
                .floor()
                .max(1.0) as usize;
            let total_rows = paths.len().div_ceil(per_row);
            let mut pending: Option<String> = None;
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, THUMB_SIZE, total_rows, |ui, range| {
                    for row in range {
                        let start = row * per_row;
                        let end = (start + per_row).min(paths.len());
                        ui.horizontal(|ui| {
                            for path in &paths[start..end] {
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::Vec2::splat(THUMB_SIZE),
                                    egui::Sense::click(),
                                );
                                if let Some(id) = thumb_cache.ensure(ui, asset_server, images, path)
                                {
                                    ui.painter().image(id, rect, uv, egui::Color32::WHITE);
                                } else {
                                    ui.painter().rect_filled(
                                        rect,
                                        4.0,
                                        egui::Color32::from_gray(35),
                                    );
                                }
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        ui.is_enabled(),
                                        path.as_str(),
                                    )
                                });
                                response.clone().on_hover_text(path.as_str());
                                if response.clicked() {
                                    pending = Some(path.to_string());
                                }
                            }
                        });
                    }
                });

            // ── Apply the picked texture to the active slot ──────
            if let Some(path) = pending {
                if let Some(slot) = browser.active_slot {
                    let handle = load_repeat(asset_server, &path);
                    apply_slot_texture(map, selection, slot, handle);
                    tool_state.message = Some(format!("Painted {} on {}", path, slot_label(slot)));
                } else {
                    tool_state.message =
                        Some("Select a sector, wall or obstacle first".to_string());
                }
            }

            // Evict stale thumbnails now that every visible cell has been drawn.
            thumb_cache.end_frame();
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::MapAssets;

    #[test]
    fn original_scenes_are_named_once_and_keep_the_legacy_test_separate() {
        let mut keys: Vec<_> = SCENES.iter().map(|s| s.0).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "atrium",
                "cloister",
                "foundry",
                "observatory",
                "sample",
                "station",
                "tidal"
            ]
        );
        assert!(std::path::Path::new(&map_path("test")).is_file());
        for name in keys {
            assert!(
                std::path::Path::new(&map_path(name)).is_file(),
                "missing editor scene {name}"
            );
        }
    }

    #[test]
    fn height_edits_preserve_the_other_bound_and_reject_invalid_pairs() {
        let old = (10.0, 20.0);
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(valid_change(old, (value, 20.0)), None);
            assert_eq!(valid_change(old, (10.0, value)), None);
        }
        for pair in [old, (10.0, 2.0), (10.0, 10.0), (25.0, 20.0), (20.0, 20.0)] {
            assert_eq!(valid_change(old, pair), None);
        }
        for pair in [(10.0, 25.0), (15.0, 20.0)] {
            assert_eq!(valid_change(old, pair), Some(pair));
        }
    }

    #[test]
    fn typing_ceiling_commits_once_on_enter_or_blur_and_never_on_escape() {
        use egui::{Event, Key, PointerButton, Pos2, RawInput};
        for finish in [Some(Key::Enter), None, Some(Key::Escape)] {
            let ctx = egui::Context::default();
            let mut pos = Pos2::ZERO;
            let mut bounds = (10.0, 20.0);
            let mut changes = Vec::new();
            for frame in 0..10 {
                let events = match frame {
                    1 | 2 => vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: frame == 1,
                            modifiers: default(),
                        },
                    ],
                    4 => vec![Event::Text("2".into())],
                    5 => vec![Event::Text("5".into())],
                    6 => match finish {
                        Some(key) => vec![Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: default(),
                        }],
                        None => vec![Event::PointerButton {
                            pos: egui::pos2(200.0, 200.0),
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: default(),
                        }],
                    },
                    7 if finish.is_none() => vec![Event::PointerButton {
                        pos: egui::pos2(200.0, 200.0),
                        button: PointerButton::Primary,
                        pressed: false,
                        modifiers: default(),
                    }],
                    _ => vec![],
                };
                let _ = ctx.run_ui(
                    RawInput {
                        events,
                        ..default()
                    },
                    |ui| {
                        let mut high = bounds.1;
                        pos = height_field(ui, "Ceiling:", &mut high).rect.center();
                        if let Some(pair) = valid_change(bounds, (bounds.0, high)) {
                            bounds = pair;
                            changes.push(pair);
                        }
                    },
                );
                if frame < 6 {
                    assert_eq!(bounds, (10.0, 20.0));
                }
            }
            if finish == Some(Key::Escape) {
                assert!(changes.is_empty());
            } else {
                assert_eq!(changes, [(10.0, 25.0)]);
            }
        }
    }

    fn assets() -> MapAssets {
        MapAssets {
            wall: Handle::default(),
            floor: Handle::default(),
            ceiling: Handle::default(),
            obstacle_side: Handle::default(),
            obstacle_top: Handle::default(),
            obstacle_bottom: Handle::default(),
        }
    }

    #[test]
    fn apply_wall_texture_updates_the_selected_wall() {
        let mut map = Map::default();
        map.add_sector_from_polygon(
            &[
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 10.0),
                Vec2::new(0.0, 10.0),
            ],
            &assets(),
        )
        .unwrap();

        let new_tex = Handle::default();
        let sid = map.sectors[0].id;
        apply_slot_texture(
            &mut map,
            &Selection {
                wall: Some((sid, 2)),
                ..default()
            },
            SurfaceSlot::WallMiddle,
            new_tex.clone(),
        );

        let wall = &map.sectors[0].walls[2];
        assert_eq!(wall.front_side_def.textures.middle.as_ref(), Some(&new_tex));
    }

    #[test]
    fn apply_wall_texture_mirrors_to_portal_back_side() {
        // Two adjacent sectors share an edge, forming a portal on the lower-id
        // sector's wall. Painting the front must mirror onto the owning wall's
        // back_side_def so both sides of the shared wall stay consistent.
        let mut map = Map::default();
        map.add_sector_from_polygon(
            &[
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 10.0),
                Vec2::new(0.0, 10.0),
            ],
            &assets(),
        )
        .unwrap();
        map.add_sector_from_polygon(
            &[
                Vec2::new(10.0, 0.0),
                Vec2::new(20.0, 0.0),
                Vec2::new(20.0, 10.0),
                Vec2::new(10.0, 10.0),
            ],
            &assets(),
        )
        .unwrap();

        // The shared edge is a portal on the lower-id sector's wall.
        let mut portal = None;
        for sector in &map.sectors {
            for (wi, wall) in sector.walls.iter().enumerate() {
                if wall.back_side_def.is_some() {
                    portal = Some((sector.id, wi));
                }
            }
        }
        let (sid, wi) = portal.expect("adjacent sectors must share a portal");
        let si = map.sectors.iter().position(|s| s.id == sid).unwrap();

        let new_tex = Handle::default();
        apply_slot_texture(
            &mut map,
            &Selection {
                wall: Some((sid, wi)),
                ..default()
            },
            SurfaceSlot::WallMiddle,
            new_tex.clone(),
        );

        let wall = &map.sectors[si].walls[wi];
        assert_eq!(wall.front_side_def.textures.middle.as_ref(), Some(&new_tex));
        assert_eq!(
            wall.back_side_def
                .as_ref()
                .unwrap()
                .textures
                .middle
                .as_ref(),
            Some(&new_tex)
        );
    }
}
