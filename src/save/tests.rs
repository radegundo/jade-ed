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
    assert!(validation::diagnostics(doc.clone()).is_empty());
    doc.sectors[0].ceiling_height = 1.6;
    assert!(doc.validate().is_ok());
    assert!(validation::diagnostics(doc.clone())[0].contains("clearance"));
    doc.sectors[0].ceiling_height = 1.61;
    assert!(validation::diagnostics(doc.clone()).is_empty());
    for v in &mut doc.vertices {
        v.x += 200.0;
    }
    assert!(validation::diagnostics(doc.clone())[0].contains("Draw a sector"));
    doc.sectors[0].walls[0].start_idx = usize::MAX;
    assert!(validation::diagnostics(doc)[0].contains("Save blocked"));
}

#[test]
fn spawn_checks_obstacle_vertical_overlap() {
    let mut doc = example();
    for edge in &doc.sectors[0].obstacles[0].edges {
        doc.vertices[edge.start_idx] += Vec2::splat(5.0);
    }
    assert!(validation::diagnostics(doc.clone())[0].contains("move obstacle"));
    doc.sectors[0].obstacles[0].bottom = 1.6;
    assert!(validation::diagnostics(doc).is_empty());
}

fn editor() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), SavePlugin))
        .init_asset::<Image>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<ToolState>()
        .init_resource::<crate::mode::ModeState>()
        .init_resource::<Map>();
    app.update();
    app
}

fn request(app: &mut App, action: Action) {
    app.world_mut().resource_mut::<SaveState>().pending = Some(action);
    app.update();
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
    assert!(app.world().resource::<SaveState>().warnings[0].contains("Save blocked"));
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
    for (name, count) in [("atrium", 9), ("foundry", 8), ("tidal", 10)] {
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
        assert!(validation::diagnostics(to_save(&restored, &server)).is_empty());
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
