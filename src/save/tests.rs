use super::*;
use std::fs;
fn server() -> AssetServer {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>();
    app.world().resource::<AssetServer>().clone()
}
fn example() -> SaveMap {
    serde_json::from_str(include_str!("../../assets/maps/test.json")).unwrap()
}
fn check_load(case: &str, change: impl FnOnce(&mut SaveMap)) {
    let server = server();
    let mut doc = example();
    change(&mut doc);
    let path = std::env::temp_dir().join(format!("jade-ed-{}-{case}.json", std::process::id()));
    fs::File::create_new(&path).unwrap();
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let result = load_map_from_file(path.to_str().unwrap(), &server);
    fs::remove_file(path).unwrap();
    assert!(result.is_err(), "accepted {case}");
}
#[test]
fn bad_vertex() {
    check_load("vertex", |m| {
        m.sectors[0].walls[0].end_idx = m.vertices.len()
    });
}
#[test]
fn unsafe_asset() {
    check_load("asset", |m| {
        m.sectors[0].floor_texture = "../other.png".into()
    });
}
#[test]
fn broken_portal() {
    check_load("portal", |m| {
        m.sectors[0]
            .walls
            .iter_mut()
            .find(|w| w.back.is_some())
            .unwrap()
            .back = None
    });
}
#[test]
fn open_loop_preserves_prior_save() {
    let server = server();
    let mut map = from_save(example(), &server);
    let path = std::env::temp_dir().join(format!("jade-ed-{}-loop.json", std::process::id()));
    fs::File::create_new(&path).unwrap();
    let name = path.to_str().unwrap();
    save_map_to_file(&map, &server, name).unwrap();
    let before = fs::read(name).unwrap();
    map.remove_vertex(0);
    let result = save_map_to_file(&map, &server, name);
    let after = fs::read(name).unwrap();
    fs::remove_file(name).unwrap();
    assert!(result.is_err());
    assert!(before == after);
}
#[test]
fn compact_portal_ids() {
    let server = server();
    let mut map = from_save(example(), &server);
    let mut isolated = map.sectors[1].clone();
    isolated.id = 2;
    for w in &mut isolated.walls {
        w.back_side_def = None;
    }
    map.sectors.insert(0, isolated);
    // Start with a dense map, then delete sector zero.
    for (i, s) in map.sectors.iter_mut().enumerate() {
        s.id = i;
        for w in &mut s.walls {
            w.front_side_def.facing = i;
            if let Some(b) = &mut w.back_side_def {
                b.facing += 1;
            }
        }
    }
    map.remove_sector(0);
    let path = std::env::temp_dir().join(format!("jade-ed-{}-compact.json", std::process::id()));
    fs::File::create_new(&path).unwrap();
    save_map_to_file(&map, &server, path.to_str().unwrap()).unwrap();
    let doc: SaveMap = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    fs::remove_file(path).unwrap();
    assert_eq!(doc.sectors.len(), 2);
    for (i, s) in doc.sectors.iter().enumerate() {
        assert_eq!(s.id, i);
        assert_eq!(
            s.walls.iter().find_map(|w| w.back.as_ref()).unwrap().facing,
            1 - i
        );
    }
    assert_eq!(map.sectors[0].id, 1);
}
#[test]
fn duplicate_sector() {
    check_load("duplicate", |m| m.sectors[1].id = 0);
}
#[test]
fn bad_obstacle() {
    check_load("obstacle", |m| {
        m.sectors[0].obstacles[0].edges[0].start_idx = usize::MAX
    });
}
#[test]
fn newer_version() {
    check_load("future", |m| m.version = SAVE_VERSION + 1);
}

#[test]
fn jade_checks_distinguish_draft_structure_and_clearance() {
    let mut doc = example();
    assert!(inspect(doc.clone()).issues.is_empty());
    doc.sectors[0].ceiling_height = 1.6;
    assert!(doc.validate().is_ok());
    assert!(inspect(doc.clone()).issues[0].text.contains("clearance"));
    doc.sectors[0].ceiling_height = 1.61;
    // The room now passes Jade, but its neighbor starts at floor 10.
    assert!(
        inspect(doc.clone())
            .issues
            .iter()
            .all(|i| i.kind == Kind::Review)
    );
    for v in &mut doc.vertices {
        v.x += 200.0;
    }
    assert!(
        inspect(doc.clone()).issues[0]
            .text
            .contains("Draw a sector")
    );
    doc.sectors[0].walls[0].start_idx = usize::MAX;
    assert!(inspect(doc).issues[0].text.contains("Save blocked"));
}

#[test]
fn spawn_checks_obstacle_vertical_overlap() {
    let mut doc = example();
    for edge in &doc.sectors[0].obstacles[0].edges {
        doc.vertices[edge.start_idx] += Vec2::splat(5.0);
    }
    assert!(
        inspect(doc.clone()).issues[0]
            .text
            .contains("move obstacle")
    );
    doc.sectors[0].obstacles[0].bottom = 1.6;
    assert!(inspect(doc).issues.is_empty());
}

fn editor_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), SavePlugin))
        .init_asset::<Image>()
        .register_asset_loader(bevy::image::ImageLoader::new(
            bevy::image::CompressedImageFormats::empty(),
        ))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ToolState>()
        .init_resource::<crate::mode::ModeState>()
        .init_resource::<Map>();
    app
}

fn editor() -> App {
    let mut app = editor_app();
    app.update();
    app
}

fn request(app: &mut App, action: Action) {
    app.world_mut().resource_mut::<SaveState>().pending = Some(action);
    app.update();
    wait_for_open(app);
}

#[test]
fn load_requires_current_confirmation_and_failed_io_keeps_undo() {
    let mut app = editor();
    app.world_mut()
        .resource_mut::<Map>()
        .vertices
        .push(Vec2::ONE);
    app.world_mut().resource_mut::<SaveState>().map_name = "test".into();
    request(&mut app, Action::Load);
    request(&mut app, Action::Load);
    assert_eq!(
        app.world().resource::<SaveState>().confirm,
        Some(map_path("test"))
    );
    app.world_mut().resource_mut::<SaveState>().map_name = "missing_test_document_61666b05".into();
    request(&mut app, Action::DiscardAndLoad);
    assert!(app.world().resource::<SaveState>().confirm.is_some());
    request(&mut app, Action::DiscardAndLoad);
    assert!(
        app.world()
            .resource::<ToolState>()
            .message
            .as_ref()
            .unwrap()
            .contains("Failed")
    );
    assert!(app.world().resource::<SaveState>().can_undo());
    assert_eq!(app.world().resource::<Map>().vertices, vec![Vec2::ONE]);
    app.world_mut().resource_mut::<SaveState>().map_name = "test".into();
    request(&mut app, Action::Load);
    request(&mut app, Action::DiscardAndLoad);
    let state = app.world().resource::<SaveState>();
    let map = app.world().resource::<Map>();
    assert!(!state.dirty(map) && !state.can_undo() && !state.can_redo());
    assert_eq!(map.vertices, example().vertices);
}

#[test]
fn shortcut_undo_clears_draft_selection_and_drag() {
    let mut app = editor();
    app.world_mut().resource_mut::<Map>().vertices.push(Vec2::X);
    app.update();
    let world = app.world_mut();
    let e = world
        .spawn((
            Selected,
            BeingDragged {
                grab_offset: Vec3::ZERO,
                start_position: Vec3::ZERO,
            },
        ))
        .id();
    world.insert_resource(Selection {
        entity: Some(e),
        ..default()
    });
    world.insert_resource(SectorDraft {
        points: vec![Vec2::ONE],
    });
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    keys.press(KeyCode::ControlRight);
    keys.press(KeyCode::KeyZ);
    app.update();
    let world = app.world_mut();
    assert!(world.resource::<Map>().vertices.is_empty());
    assert!(world.resource::<Selection>().entity.is_none());
    assert!(world.resource::<SectorDraft>().points.is_empty());
    assert!(world.get::<Selected>(e).is_none() && world.get::<BeingDragged>(e).is_none());
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::ShiftLeft);
    app.update();
    assert_eq!(app.world().resource::<Map>().vertices, vec![Vec2::X]);
}

#[test]
fn undo_recovers_open_outline_and_one_drag_restores_texture_and_height() {
    let mut app = editor();
    app.world_mut().resource_mut::<SaveState>().map_name = "test".into();
    request(&mut app, Action::Load);
    let original = app.world().resource::<Map>().clone();
    app.world_mut().resource_mut::<Map>().remove_vertex(0);
    app.update();
    assert!(
        app.world().resource::<SaveState>().report.issues[0]
            .text
            .contains("Save blocked")
    );
    request(&mut app, Action::Undo);
    assert!(app.world().resource::<Map>() == &original);
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    for height in 1..5 {
        let mut map = app.world_mut().resource_mut::<Map>();
        map.sectors[0].floor_height = height as f32;
        map.sectors[0].floor_texture = Handle::default();
        app.update();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    app.update();
    assert!(!app.world().resource::<SaveState>().can_redo());
    request(&mut app, Action::Undo);
    assert!(app.world().resource::<Map>() == &original);
    assert!(!app.world().resource::<SaveState>().dirty(&original));
    request(&mut app, Action::Redo);
    assert_eq!(app.world().resource::<Map>().sectors[0].floor_height, 4.0);
}

#[test]
fn collection_round_trip_preserves_geometry_and_materials() {
    for (name, count) in [
        ("atrium", 9),
        ("foundry", 8),
        ("tidal", 10),
        ("observatory", 8),
        ("cloister", 10),
        ("station", 2),
        ("sample", 3),
    ] {
        let source = map_path(name);
        let server = server();
        let map = load_map_from_file(&source, &server).unwrap();
        let path = std::env::temp_dir().join(format!("jade-ed-{}-atrium.json", std::process::id()));
        fs::File::create_new(&path).unwrap();
        save_map_to_file(&map, &server, path.to_str().unwrap()).unwrap();
        let restored = load_map_from_file(path.to_str().unwrap(), &server).unwrap();
        fs::remove_file(path).unwrap();
        let original: SaveMap = serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
        let actual = to_save(&restored, &server);
        assert_eq!(actual.sectors.len(), count);
        assert!(inspect(to_save(&restored, &server)).issues.is_empty());
        assert_eq!(
            serde_json::to_value(original).unwrap(),
            serde_json::to_value(actual).unwrap()
        );
    }
}

#[test]
fn protect_alternate_target_after_cancel_or_load_error() {
    for cancel in [true, false] {
        let mut app = editor();
        app.world_mut().resource_mut::<SaveState>().map_name = "test".into();
        request(&mut app, Action::Load);
        app.world_mut().resource_mut::<Map>().sectors[0].floor_height = 1.;
        let name = format!("save_guard_{}_{}", std::process::id(), cancel);
        let path = map_path(&name);
        let before = if cancel {
            fs::read(map_path("atrium")).unwrap()
        } else {
            {
                let mut newer = example();
                newer.version = SAVE_VERSION + 1;
                serde_json::to_vec(&newer).unwrap()
            }
        };
        fs::File::create_new(&path).unwrap();
        fs::write(&path, &before).unwrap();
        app.world_mut().resource_mut::<SaveState>().map_name = name;
        request(&mut app, Action::Load);
        if cancel {
            app.world_mut().resource_mut::<SaveState>().confirm = None;
        } else {
            request(&mut app, Action::DiscardAndLoad);
        }
        request(&mut app, Action::Save);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyS);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        let protected = fs::read(&path).unwrap() == before;
        assert_eq!(
            app.world().resource::<SaveState>().overwrite.as_ref(),
            Some(&path)
        );
        app.world_mut().resource_mut::<Map>().sectors[0].floor_height = 2.;
        request(&mut app, Action::Overwrite);
        assert!(fs::read(&path).unwrap() == before);
        request(&mut app, Action::Save);
        request(&mut app, Action::Overwrite);
        let result: SaveMap = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(result.sectors[0].floor_height, 2.);
        fs::remove_file(&path).unwrap();
        assert!(protected, "overwrote a different map");
    }
}

#[test]
fn inspector_samples_count_pairs_and_not_directions() {
    for (name, rooms, pairs) in [
        ("test", 2, 1),
        ("atrium", 9, 12),
        ("foundry", 8, 7),
        ("tidal", 10, 9),
        ("observatory", 8, 10),
        ("cloister", 10, 10),
        ("station", 2, 1),
        ("sample", 3, 2),
    ] {
        let doc = serde_json::from_slice(&fs::read(map_path(name)).unwrap()).unwrap();
        let report = inspect(doc);
        assert!(report.issues.is_empty(), "{name}");
        assert_eq!(
            (report.rooms.len(), report.pairs, report.groups),
            (rooms, pairs, 1)
        );
        assert!(report.rooms.iter().all(|r| r.group == Some(1)));
    }
}

#[test]
fn inspector_distinguishes_closed_opening_from_runtime_failure() {
    let mut doc = example();
    doc.sectors[1].floor_height = 0.;
    doc.sectors[1].ceiling_height = 5.;
    doc.sectors[0].floor_height = -4.;
    doc.sectors[0].ceiling_height = 1.6;
    let report = inspect(doc.clone());
    assert_eq!((report.groups, report.pairs), (2, 1));
    assert_eq!(report.issues.len(), 2);
    assert!(report.issues.iter().all(|i| i.kind == Kind::Review));
    assert!(
        report
            .issues
            .iter()
            .any(|i| matches!(i.target, Target::Wall(0, _)))
    );
    assert!(report.issues.iter().any(|i| i.target == Target::Sector(1)));
    doc.sectors[0].ceiling_height = 1.61;
    assert!(inspect(doc.clone()).issues.is_empty());
    doc.sectors[0].floor_height = 0.;
    doc.sectors[0].ceiling_height = 1.6;
    assert!(doc.validate().is_ok());
    assert!(
        inspect(doc)
            .issues
            .iter()
            .any(|i| i.kind == Kind::Play && i.target == Target::Sector(0))
    );
}

#[test]
fn inspector_sparse_ids_and_broken_return_have_live_targets() {
    let mut doc = example();
    for s in &mut doc.sectors {
        s.id += 7;
        for b in s.walls.iter_mut().filter_map(|w| w.back.as_mut()) {
            b.facing += 7;
        }
    }
    let report = inspect(doc.clone());
    assert_eq!(report.rooms[0].links[0].to, 8);
    let edge = doc.sectors[0]
        .walls
        .iter()
        .position(|w| w.back.is_some())
        .unwrap();
    for w in &mut doc.sectors[1].walls {
        w.back = None;
    }
    let report = inspect(doc);
    assert_eq!(report.issues[0].kind, Kind::Save);
    assert_eq!(report.issues[0].target, Target::Wall(0, edge));
    assert!(report.issues[0].text.contains("Sector 7"));
    assert_eq!(report.groups, 0);
}

#[test]
fn inspector_disconnected_pair_is_one_island_and_no_spawn_is_not_an_island() {
    let mut doc: SaveMap = serde_json::from_slice(&fs::read(map_path("foundry")).unwrap()).unwrap();
    for (a, b) in [(5, 6), (6, 5)] {
        for w in &mut doc.sectors[a].walls {
            if w.back.as_ref().is_some_and(|s| s.facing == b) {
                w.back = None;
            }
        }
    }
    let report = inspect(doc.clone());
    assert_eq!(report.groups, 2);
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].target, Target::Sector(6));
    for v in &mut doc.vertices {
        v.x += 10000.;
    }
    let report = inspect(doc);
    assert_eq!(report.issues.len(), 1);
    assert_eq!(report.issues[0].target, Target::Spawn);
    assert_eq!(report.issues[0].kind, Kind::Play);
}

#[test]
fn inspector_jump_switches_camera_without_document_edit_or_lost_selection() {
    use crate::mode::{Camera2D, EditorMode, ModePlugin, ModeState};
    use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
    let mut app = editor_app();
    app.init_resource::<AccumulatedMouseMotion>()
        .init_resource::<AccumulatedMouseScroll>()
        .init_resource::<SectorDraft>()
        .init_resource::<WallDraft>()
        .init_resource::<DragState>()
        .init_resource::<ObstacleDrag>()
        .init_resource::<Selection>();
    app.add_plugins(ModePlugin);
    app.update();
    let world = app.world_mut();
    let entity = world
        .query_filtered::<Entity, With<Camera2D>>()
        .single(world)
        .unwrap();
    app.world_mut().resource_mut::<SaveState>().map_name = "test".into();
    request(&mut app, Action::Load);
    let original = app.world().resource::<Map>().clone();
    app.world_mut().resource_mut::<SaveState>().locate = Some(Target::Sector(1));
    app.update();
    assert_eq!(app.world().resource::<ModeState>().mode, EditorMode::Edit2D);
    assert_eq!(app.world().resource::<Selection>().sector, Some(1));
    let t = app.world().get::<Transform>(entity).unwrap();
    assert_eq!(t.translation.xz(), Vec2::new(120., 50.));
    app.world_mut().resource_mut::<SaveState>().locate = Some(Target::Spawn);
    app.update();
    let world = app.world();
    assert_eq!(
        world.get::<Transform>(entity).unwrap().translation.xz(),
        SPAWN
    );
    assert_eq!(world.resource::<Selection>().sector, None);
    assert!(*world.resource::<Map>() == original);
    assert!(!world.resource::<SaveState>().can_undo());
    assert!(!world.resource::<SaveState>().dirty(&original));
}

#[test]
fn inspector_egui_pointer_routes_issues_sectors_and_portals_only_in_select() {
    use bevy_egui::egui::{self, Event, PointerButton};
    let mut doc = example();
    doc.sectors[0].ceiling_height = 1.6;
    let edge = doc.sectors[0]
        .walls
        .iter()
        .position(|w| w.back.is_some())
        .unwrap();
    let mut state = SaveState {
        report: inspect(doc),
        ..default()
    };
    for (select, label, expected) in [
        (true, "Jade check", Some(Target::Sector(0))),
        (true, "Sector 1 · G", Some(Target::Sector(1))),
        (true, "→ 1", Some(Target::Wall(0, edge))),
        (false, "Jade check", None),
    ] {
        let ctx = egui::Context::default();
        let mut frame = |events| {
            ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520., 600.),
                    )),
                    ..default()
                },
                |ui| crate::ui::inspector(ui, &mut state, select),
            )
        };
        frame(vec![]);
        let output = frame(vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::epaint::Shape::Text(t) if t.galley.text().starts_with(label) => {
                    Some(t.pos + egui::vec2(6., 6.))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("No inspector label {label}"));
        for pressed in [true, false] {
            frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: default(),
                },
            ]);
        }
        assert_eq!(state.locate.take(), expected, "{label}");
        assert!(state.pending.is_none());
    }
}

#[test]
fn inspector_follows_undo_redo_and_rejects_stale_request() {
    let mut app = editor();
    app.world_mut().resource_mut::<SaveState>().map_name = "test".into();
    request(&mut app, Action::Load);
    app.world_mut().resource_mut::<SaveState>().locate = Some(Target::Sector(1));
    app.world_mut().resource_mut::<Map>().sectors[0].ceiling_height = 1.;
    app.update();
    let state = app.world().resource::<SaveState>();
    assert!(state.locate.is_none());
    assert_eq!(state.report.issues[0].kind, Kind::Play);
    request(&mut app, Action::Undo);
    assert!(app.world().resource::<SaveState>().report.issues.is_empty());
    request(&mut app, Action::Redo);
    assert_eq!(
        app.world().resource::<SaveState>().report.issues[0].kind,
        Kind::Play
    );
}

#[test]
fn loaded_scenes_open_at_the_playable_eye_not_outside_the_map() {
    use crate::{mode::Camera3D, viewport::FlyCamera};
    let mut app = editor();
    let entity = app
        .world_mut()
        .spawn((Camera3D, FlyCamera::default(), Transform::default()))
        .id();
    for name in [
        "foundry",
        "atrium",
        "tidal",
        "station",
        "sample",
        "observatory",
        "cloister",
    ] {
        let mut fly = app.world_mut().get_mut::<FlyCamera>(entity).unwrap();
        fly.position = Vec3::new(20., 14., 55.);
        fly.yaw = 0.4;
        fly.speed = 33.;
        app.world_mut().resource_mut::<SaveState>().map_name = name.into();
        request(&mut app, Action::Load);
        let state = app.world().resource::<SaveState>();
        assert_eq!(state.current_path, Some(map_path(name)));
        let map = app.world().resource::<Map>();
        let sector = &map.sectors[find_player_sector(SPAWN, map).unwrap()];
        let eye = sector.floor_height + 1.6;
        let fly = app.world().get::<FlyCamera>(entity).unwrap();
        let view = app.world().get::<Transform>(entity).unwrap();
        assert_eq!(
            fly.position,
            Vec3::new(50., eye, 50.),
            "wrong preview in {name}"
        );
        assert_eq!(view.translation, Vec3::new(50., eye, -50.));
        assert!(view.forward().dot(Vec3::X) > 0.98 && view.forward().y >= 0.);
        assert_eq!(fly.speed, 33.);
    }
}

#[test]
fn cancelled_or_failed_load_keeps_the_working_camera() {
    use crate::{mode::Camera3D, viewport::FlyCamera};
    let mut app = editor();
    let fly = FlyCamera {
        position: Vec3::new(5., 6., 7.),
        yaw: 0.38,
        ..default()
    };
    let pose = fly.view_transform();
    let entity = app.world_mut().spawn((Camera3D, fly, pose)).id();
    app.world_mut()
        .resource_mut::<Map>()
        .vertices
        .push(Vec2::ONE);
    app.world_mut().resource_mut::<SaveState>().map_name = "foundry".into();
    request(&mut app, Action::Load);
    assert!(app.world().resource::<SaveState>().confirm.is_some());
    assert_eq!(app.world().get::<Transform>(entity), Some(&pose));
    app.world_mut().resource_mut::<SaveState>().map_name = "missing_test_document_61666b05".into();
    request(&mut app, Action::Load);
    request(&mut app, Action::DiscardAndLoad);
    assert!(
        app.world()
            .resource::<ToolState>()
            .message
            .as_deref()
            .unwrap()
            .contains("Failed")
    );
    assert_eq!(app.world().get::<Transform>(entity), Some(&pose));
    assert_eq!(
        app.world()
            .get::<FlyCamera>(entity)
            .unwrap()
            .view_transform(),
        pose
    );
}

#[test]
fn cold_open_never_exposes_unloaded_preview_or_clears_the_previous_document() {
    let mut app = editor();
    let before = app.world().resource::<Map>().clone();
    app.world_mut().resource_mut::<SaveState>().map_name = "sample".into();
    app.world_mut().resource_mut::<SaveState>().pending = Some(Action::Load);
    app.update();
    assert!(
        *app.world().resource::<Map>() == before,
        "cold selection replaced the scene before image loading"
    );
    assert!(app.world().resource::<SaveState>().current_path.is_none());
    let start = std::time::Instant::now();
    loop {
        app.update();
        let map = app.world().resource::<Map>();
        if *map != before {
            let server = app.world().resource::<AssetServer>();
            let images = app.world().resource::<Assets<Image>>();
            let doc = to_save(map, server);
            let paths = serde_json::to_string(&doc).unwrap();
            let mut used = std::collections::BTreeSet::new();
            for path in paths.split('"').filter(|s| s.ends_with(".png")) {
                let image = server
                    .get_handle::<Image>(path.to_string())
                    .expect("material path stays registered");
                assert!(
                    images.contains(&image),
                    "missing image on the first frame: {path}"
                );
                used.insert(path);
            }
            assert!(used.len() > 10);
            assert_eq!(
                app.world().resource::<SaveState>().current_path,
                Some(map_path("sample"))
            );
            break;
        }
        assert!(start.elapsed().as_secs() < 10, "cold open did not finish");
        std::thread::yield_now();
    }
}

#[test]
fn edit_while_a_file_opens_prevents_late_replacement() {
    let mut app = editor();
    let first = vec![Vec2::Y];
    app.world_mut().resource_mut::<Map>().vertices = first.clone();
    app.world_mut().resource_mut::<SaveState>().map_name = "foundry".into();
    request(&mut app, Action::Load);
    assert!(app.world().resource::<SaveState>().confirm.is_some());
    app.world_mut().resource_mut::<SaveState>().pending = Some(Action::DiscardAndLoad);
    app.update();
    app.world_mut().resource_mut::<Map>().vertices.push(Vec2::X);
    app.update();
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Map>().vertices.len(),
        2,
        "a late document replaced a fresh edit"
    );
    assert!(app.world().resource::<SaveState>().current_path.is_none());
    request(&mut app, Action::Undo);
    assert_eq!(app.world().resource::<Map>().vertices, first);
}
