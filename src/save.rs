//! Save / load maps as JSON files under `assets/maps/<name>.json`.
//!
//! The editor writes the map with `serde_json`; the renderer (jade) reads the
//! exact same format from its own copy of these `Save*` structs. The two files
//! must stay in sync — the JSON is the shared contract between the projects.
//!
//! A map is addressed by **name**, which becomes the file name. The current
//! name lives in [`SaveState`]; saving/loading is triggered from the egui
//! toolbar or the keyboard shortcuts (Alt+S / Ctrl+L).

use bevy::math::Vec2;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::map::*;
use crate::textures::load_repeat;

//------------------------------MAP SAVE PLUGIN----------------------

mod inspector;
mod validation;
pub(crate) use inspector::{EYE, Kind, Target};
use inspector::{Report, inspect};
pub(crate) use validation::SPAWN;
mod history;
use crate::height_handles::ObstacleDrag;
use crate::picking::{
    drag::{BeingDragged, DragState},
    visuals::Selected,
};
use crate::tools::{ObstacleStamp, SectorDraft, Selection, ToolState, WallDraft};
pub(crate) use history::History;
pub struct SavePlugin;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveState>();
        app.add_systems(PostStartup, initialize);
        app.add_systems(Update, shortcuts.run_if(crate::ui::canvas_keys));
        // Include changes made by egui as well as Update and release-time snapping.
        app.add_systems(Last, (settle_document, reset_interaction).chain());
    }
}

//-------------------------------SAVE STATE---------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Undo,
    Redo,
    Save,
    Load,
    DiscardAndLoad,
    Overwrite,
}

#[derive(Resource, Default)]
pub struct SaveState {
    pub map_name: String,
    pub pending: Option<Action>,
    pub confirm: Option<String>,
    pub overwrite: Option<String>,
    current_path: Option<String>,
    opening: Option<Opening>,
    history: Option<History<Map>>,
    reset: bool,
    pub report: Report,
    pub locate: Option<Target>,
    pub(crate) fit_plan: bool,
    pub arrival: Option<Selection>,
}

impl SaveState {
    pub fn dirty(&self, map: &Map) -> bool {
        self.history.as_ref().is_some_and(|h| h.dirty(map))
    }
    pub fn can_undo(&self) -> bool {
        self.history.as_ref().is_some_and(History::can_undo)
    }
    pub fn can_redo(&self) -> bool {
        self.history.as_ref().is_some_and(History::can_redo)
    }
}

//------------------------------FILES / PATHS-------------------------

/// Folder (relative to the crate root) that saved maps live in.
pub const MAPS_DIR: &str = "assets/maps";

/// Sanitize a map name into a safe file name and build its `.json` path.
/// Only `[A-Za-z0-9_-]` survives; an empty name falls back to `"unnamed"`.
pub fn map_path(name: &str) -> String {
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let file = if clean.is_empty() { "unnamed" } else { &clean };
    format!("{MAPS_DIR}/{file}.json")
}

//------------------------------DISK MODEL---------------------------

/// Current save-format version. Raise it when the `Save*` structs change and
/// bump `SAVE_VERSION` so old/new files fail loudly instead of misreading.
pub const SAVE_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone)]
pub struct SaveMap {
    /// `#[serde(default)]` lets files saved before versioning load as v0.
    #[serde(default)]
    pub version: u32,
    pub vertices: Vec<Vec2>,
    pub sectors: Vec<SaveSector>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SaveSector {
    pub walls: Vec<SaveLine>,
    pub obstacles: Vec<SaveObstacle>,
    pub floor_height: f32,
    pub ceiling_height: f32,
    pub floor_texture: String, // e.g. "floor_texture.png"
    pub ceiling_texture: String,
    pub id: usize,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SaveLine {
    pub start_idx: usize,
    pub end_idx: usize,
    pub front: SaveSide,
    pub back: Option<SaveSide>, // Some => this line is a portal
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SaveSide {
    pub upper: Option<String>,
    pub middle: Option<String>,
    pub lower: Option<String>,
    pub facing: usize, // the sector id this side belongs to
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SaveObstacle {
    pub id: usize,
    pub edges: Vec<SaveLine>,
    pub bottom: f32,
    pub top: f32,
    pub side_texture: String,
    pub top_texture: String,
    pub bottom_texture: String,
}

//----------------------RUNTIME MAP <-> DISK MODEL--------------------

/// Resolve a texture handle back to the path it was loaded from. Falls back to
/// the default wall texture if the handle isn't backed by a loaded file.
fn texture_path(server: &AssetServer, handle: &Handle<Image>) -> String {
    server
        .get_path(handle.id())
        .map(|p| p.to_string())
        .unwrap_or_else(|| "texture.png".to_string())
}

/// Editor `Map` → disk model (handles become path strings).
fn to_save(map: &Map, server: &AssetServer) -> SaveMap {
    SaveMap {
        version: SAVE_VERSION,
        vertices: map.vertices.clone(),
        sectors: map
            .sectors
            .iter()
            .map(|s| SaveSector {
                walls: s.walls.iter().map(|w| line_to_save(w, server)).collect(),
                obstacles: s
                    .obstacles
                    .iter()
                    .map(|o| obstacle_to_save(o, server))
                    .collect(),
                floor_height: s.floor_height,
                ceiling_height: s.ceiling_height,
                floor_texture: texture_path(server, &s.floor_texture),
                ceiling_texture: texture_path(server, &s.ceiling_texture),
                id: s.id,
            })
            .collect(),
    }
}

/// The encounter workspace imports the same validated wire format as the sector editor.
pub(crate) fn checked_geometry(mut save: SaveMap) -> Result<SaveMap, String> {
    if save.version > SAVE_VERSION {
        return Err(format!("Unsupported geometry version {}", save.version));
    }
    save.compact_ids()?;
    save.validate()?;
    Ok(save)
}
pub(crate) fn current_geometry(map: &Map, server: &AssetServer) -> Result<SaveMap, String> {
    checked_geometry(to_save(map, server))
}

fn line_to_save(w: &LineDef, server: &AssetServer) -> SaveLine {
    SaveLine {
        start_idx: w.start_idx,
        end_idx: w.end_idx,
        front: side_to_save(&w.front_side_def, server),
        back: w.back_side_def.as_ref().map(|s| side_to_save(s, server)),
    }
}

fn side_to_save(s: &SideDef, server: &AssetServer) -> SaveSide {
    SaveSide {
        upper: s.textures.upper.as_ref().map(|h| texture_path(server, h)),
        middle: s.textures.middle.as_ref().map(|h| texture_path(server, h)),
        lower: s.textures.lower.as_ref().map(|h| texture_path(server, h)),
        facing: s.facing,
    }
}

fn obstacle_to_save(o: &Obstacle, server: &AssetServer) -> SaveObstacle {
    SaveObstacle {
        id: o.id,
        edges: o.edges.iter().map(|w| line_to_save(w, server)).collect(),
        bottom: o.bottom,
        top: o.top,
        side_texture: texture_path(server, &o.side_texture),
        top_texture: texture_path(server, &o.top_texture),
        bottom_texture: texture_path(server, &o.bottom_texture),
    }
}

/// Disk model → editor `Map` (path strings become handles). `server.load`
/// deduplicates by path, so shared textures stay shared after loading.
fn from_save(save: SaveMap, server: &AssetServer) -> Map {
    let vertices = save.vertices;
    let sectors = save
        .sectors
        .into_iter()
        .map(|s| Sector {
            walls: s
                .walls
                .into_iter()
                .enumerate()
                .map(|(i, w)| line_from_save(w, WallId::new(s.id, i), server))
                .collect(),
            obstacles: s
                .obstacles
                .into_iter()
                .map(|o| obstacle_from_save(o, s.id, server))
                .collect(),
            floor_height: s.floor_height,
            ceiling_height: s.ceiling_height,
            floor_texture: load_repeat(server, &s.floor_texture),
            ceiling_texture: load_repeat(server, &s.ceiling_texture),
            id: s.id,
        })
        .collect();

    Map { vertices, sectors }
}

fn line_from_save(w: SaveLine, id: WallId, server: &AssetServer) -> LineDef {
    let side = |s: SaveSide| {
        SideDef::new(
            SideDefTextures {
                upper: s.upper.map(|t| load_repeat(server, &t)),
                middle: s.middle.map(|t| load_repeat(server, &t)),
                lower: s.lower.map(|t| load_repeat(server, &t)),
            },
            s.facing,
        )
    };

    LineDef {
        start_idx: w.start_idx,
        end_idx: w.end_idx,
        front_side_def: side(w.front),
        back_side_def: w.back.map(side),
        id,
    }
}

fn obstacle_from_save(o: SaveObstacle, sector_id: usize, server: &AssetServer) -> Obstacle {
    let edges = o
        .edges
        .into_iter()
        .enumerate()
        .map(|(i, w)| line_from_save(w, WallId::new(sector_id, i), server))
        .collect();

    Obstacle {
        id: o.id,
        edges,
        bottom: o.bottom,
        top: o.top,
        side_texture: load_repeat(server, &o.side_texture),
        top_texture: load_repeat(server, &o.top_texture),
        bottom_texture: load_repeat(server, &o.bottom_texture),
    }
}

//------------------------------FILE I/O------------------------------

/// Serialize `map` and write it to `path`, creating `assets/maps/` if needed.
pub fn save_map_to_file(map: &Map, server: &AssetServer, path: &str) -> Result<(), String> {
    std::fs::create_dir_all(MAPS_DIR).map_err(|e| e.to_string())?;
    let mut save = to_save(map, server);
    save.compact_ids()?;
    save.validate()?;
    let json = serde_json::to_string_pretty(&save).map_err(|e| e.to_string())?;
    // Publish only a complete file; never truncate the last good save in place.
    use std::{fs, io::Write, path::Path};
    let temp = Path::new(path).with_extension(format!("json.{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = file
        .write_all(json.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    result.and_then(|_| fs::rename(&temp, path)).map_err(|e| {
        let _ = fs::remove_file(temp);
        e.to_string()
    })
}

/// Read `path`, parse it, and build a `Map`. Errors (missing file, bad JSON,
/// unsupported version) are returned as `Err(String)`.
pub fn load_map_from_file(path: &str, server: &AssetServer) -> Result<Map, String> {
    let json = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut save: SaveMap = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if save.version > SAVE_VERSION {
        return Err(format!(
            "map format v{} is newer than this editor supports (v{})",
            save.version, SAVE_VERSION
        ));
    }
    save.compact_ids()?;
    save.validate()?;
    Ok(from_save(save, server))
}

#[cfg(test)]
pub(crate) fn wait_for_open(app: &mut App) {
    let start = std::time::Instant::now();
    while app.world().resource::<SaveState>().opening.is_some() {
        app.update();
        assert!(
            start.elapsed().as_secs() < 10,
            "loading textures did not finish"
        );
        std::thread::yield_now();
    }
}

//------------------------------SYSTEMS-------------------------------

fn initialize(server: Res<AssetServer>, map: Res<Map>, mut state: ResMut<SaveState>) {
    state.report = inspect(to_save(&map, &server));
    state.history = Some(History::new(&map));
}

fn shortcuts(keys: Res<ButtonInput<KeyCode>>, mut state: ResMut<SaveState>) {
    use KeyCode::*;
    let ctrl = keys.any_pressed([ControlLeft, ControlRight, SuperLeft, SuperRight]);
    let shift = keys.any_pressed([ShiftLeft, ShiftRight]);
    let action = if ctrl && keys.just_pressed(KeyZ) {
        if shift { Action::Redo } else { Action::Undo }
    } else if ctrl && keys.just_pressed(KeyY) {
        Action::Redo
    } else if ctrl && keys.just_pressed(KeyL) {
        Action::Load
    } else if (ctrl || keys.any_pressed([AltLeft, AltRight])) && keys.just_pressed(KeyS) {
        Action::Save
    } else {
        return;
    };
    state.pending = Some(action);
}

/// Hold the next document separately while its textures are in flight. Leaving
/// the old document live keeps the view, picking targets and undo history in sync.
struct Opening {
    name: String,
    map: Map,
    textures: bevy::platform::collections::HashSet<AssetId<Image>>,
}

impl Opening {
    fn new(name: String, map: Map) -> Self {
        let mut textures = bevy::platform::collections::HashSet::default();
        for room in &map.sectors {
            textures.extend([room.floor_texture.id(), room.ceiling_texture.id()]);
            for prop in &room.obstacles {
                textures.extend([
                    prop.side_texture.id(),
                    prop.top_texture.id(),
                    prop.bottom_texture.id(),
                ]);
            }
            for edge in room
                .walls
                .iter()
                .chain(room.obstacles.iter().flat_map(|o| &o.edges))
            {
                for side in std::iter::once(&edge.front_side_def).chain(&edge.back_side_def) {
                    let t = &side.textures;
                    textures.extend(
                        [&t.upper, &t.middle, &t.lower]
                            .into_iter()
                            .flatten()
                            .map(Handle::id),
                    );
                }
            }
        }
        Self {
            name,
            map,
            textures,
        }
    }

    /// The editor must still open older maps whose optional texture pack is
    /// unavailable, so their author can repair them. Report missing materials.
    fn settled(&self, server: &AssetServer) -> Option<usize> {
        let mut missing = 0;
        for &id in &self.textures {
            match server.load_state(id) {
                bevy::asset::LoadState::Loaded => (),
                bevy::asset::LoadState::Failed(_) => missing += 1,
                _ => return None,
            }
        }
        Some(missing)
    }
}

fn settle_document(
    mut preview: Query<
        (&mut crate::viewport::FlyCamera, &mut Transform),
        With<crate::mode::Camera3D>,
    >,
    mut map: ResMut<Map>,
    server: Res<AssetServer>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut tools: ResMut<ToolState>,
    mut state: ResMut<SaveState>,
) {
    let state = &mut *state;
    let Some(history) = state.history.as_mut() else {
        return;
    };
    let held = mouse.pressed(MouseButton::Left);
    let edited = history.observe(&map, held);
    if edited {
        state.locate = None;
        state.arrival = None;
        state.confirm = None;
        state.overwrite = None;
        state.report = inspect(to_save(&map, &server));
    }
    if held {
        return;
    }
    if let Some(opening) = &state.opening {
        // A later operation, new name or edit invalidates even a confirmed
        // discard. Never replace work done after the confirmation.
        if edited || state.pending.is_some() || opening.name != state.map_name {
            state.opening = None;
            tools.message = Some("Open cancelled".into());
        } else {
            // Last runs after texture filtering. The next Update can replace
            // the entire preview at once instead of leaving holes as PNGs arrive.
            let Some(missing) = opening.settled(&server) else {
                return;
            };
            let next = state.opening.take().unwrap().map;
            let path = map_path(&state.map_name);
            state.current_path = Some(path.clone());
            *history = History::new(&next);
            *map = next;
            state.reset = true;
            state.fit_plan = true;
            state.report = inspect(to_save(&map, &server));
            // A scene can be entirely outside the last document's view. Use
            // the validated play start, leaving drafts and undo/redo alone.
            if state
                .report
                .issues
                .iter()
                .all(|issue| issue.kind == Kind::Review)
                && let Some(i) = state.report.rooms.iter().position(|room| room.spawn)
                && let Ok((mut fly, mut view)) = preview.single_mut()
            {
                let eye = map.sectors[i].floor_height + inspector::EYE;
                fly.position = Vec3::new(SPAWN.x, eye, SPAWN.y);
                fly.yaw = -std::f32::consts::FRAC_PI_2;
                fly.pitch = 0.10;
                *view = fly.view_transform();
            }
            state.locate = None;
            state.arrival = None;
            tools.message = Some(if missing == 0 {
                format!("Loaded {path}")
            } else {
                format!("Loaded {path} · {missing} missing texture(s)")
            });
            return;
        }
    }
    let Some(action) = state.pending.take() else {
        return;
    };
    state.locate = None;
    state.arrival = None;
    let path = map_path(&state.map_name);
    let confirmed = state.confirm.take().as_ref() == Some(&path);
    let replace = state.overwrite.take().as_ref() == Some(&path);
    match action {
        Action::Undo | Action::Redo => {
            let undo = action == Action::Undo;
            let restored = if undo { history.undo() } else { history.redo() };
            if let Some(snapshot) = restored {
                *map = snapshot;
                state.reset = true;
                state.report = inspect(to_save(&map, &server));
                tools.message = Some(if undo { "Undone" } else { "Redone" }.into());
            }
        }
        Action::Overwrite if !replace => {}
        Action::Save
            if state.current_path.as_ref() != Some(&path)
                && std::fs::symlink_metadata(&path).is_ok() =>
        {
            state.overwrite = Some(path);
        }
        Action::Save | Action::Overwrite => match save_map_to_file(&map, &server, &path) {
            Ok(()) => {
                state.current_path = Some(path.clone());
                history.mark_saved();
                tools.message = Some(format!("Saved {path}"));
            }
            Err(e) => tools.message = Some(format!("Failed to save map: {e}")),
        },
        Action::Load | Action::DiscardAndLoad => {
            if history.dirty(&map) && !(confirmed && action == Action::DiscardAndLoad) {
                state.confirm = Some(path);
                return;
            }
            match load_map_from_file(&path, &server) {
                Ok(next) => {
                    tools.message = Some(format!("Opening {path}…"));
                    state.opening = Some(Opening::new(state.map_name.clone(), next));
                }
                Err(e) => tools.message = Some(format!("Failed to load map: {e}")),
            }
        }
    }
}

fn reset_interaction(
    mut commands: Commands,
    mut state: ResMut<SaveState>,
    tools: Res<ToolState>,
    mode: Res<crate::mode::ModeState>,
    mut previous: Local<Option<(crate::tools::EditorTool, crate::mode::EditorMode)>>,
    selected: Query<Entity, With<Selected>>,
    dragged: Query<Entity, With<BeingDragged>>,
    walls: Query<(Entity, &crate::tools::WallHandle)>,
    obstacles: Query<(Entity, &crate::tools::ObstacleHandle)>,
) {
    let now = (tools.tool, mode.mode);
    let changed = previous.replace(now).is_some_and(|old| old != now);
    if !std::mem::take(&mut state.reset) && !changed && state.arrival.is_none() {
        return;
    }

    commands.insert_resource(SectorDraft::default());
    commands.insert_resource(WallDraft::default());
    commands.insert_resource(ObstacleStamp::default());
    commands.insert_resource(DragState::default());
    commands.insert_resource(ObstacleDrag::default());
    for e in &selected {
        commands.entity(e).remove::<Selected>();
    }
    // Install *after* the cross-mode reset; otherwise first jumps from
    // the 3D camera lose their highlight in Last.
    let mut selection = state.arrival.take().unwrap_or_default();
    if let Some(key) = selection.wall {
        selection.entity = walls
            .iter()
            .find(|(_, h)| (h.sector_id, h.wall_index) == key)
            .map(|(e, _)| e);
    } else if let Some(key) = selection.obstacle {
        selection.entity = obstacles
            .iter()
            .find(|(_, h)| (h.sector_id, h.obstacle_id) == key)
            .map(|(e, _)| e);
    }
    if let Some(e) = selection.entity {
        commands.entity(e).insert(Selected);
    }
    commands.insert_resource(selection);
    for e in &dragged {
        commands.entity(e).remove::<BeingDragged>();
    }
}

#[cfg(test)]
mod tests;
