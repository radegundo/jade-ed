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
