use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
static ID: AtomicU64 = AtomicU64::new(0);

/// Storage semantics are exercised with an injectable validator. The X11 acceptance
/// pass exercises the same command with the actual production game binary.
struct Fixture {
    p: Project,
    dir: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "jade-ed-store-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        // A concurrent validator launch could inherit a newly written
        // script's writer and make the next exec fail with ETXTBSY.
        let executable = PathBuf::from("src/fixtures/check-encounter.sh");
        let p = Project {
            assets: std::env::current_dir().unwrap().join("assets"),
            library: dir.join("workshop"),
            game: Some(executable),
        };
        Self { p, dir }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}
#[test]
fn station_templates_load_with_the_distinct_course_and_test_maps_present() {
    let f = Fixture::new();
    assert_eq!(ROOMS.len(), 7);
    for (n, _) in ROOMS {
        assert!(!f.p.prefers_saved(n));
        let (pair, rev) = f.p.load(n, false).unwrap();
        assert!(rev.is_none());
        assert_eq!(pair.sheet.map, n);
        assert!(model::clear_point(&pair.geometry, pair.sheet.spawn));
    }
    for n in [
        "atrium",
        "foundry",
        "observatory",
        "sample",
        "station",
        "tidal",
        "cloister",
        "test",
    ] {
        assert!(f.p.assets.join(format!("maps/{n}.json")).is_file());
        assert!(f.p.load(n, false).is_err());
    }
}
#[test]
fn high_line_round_trips_three_actor_copies_and_preserves_originals() {
    let f = Fixture::new();
    for (i, (name, title, spawn, exit)) in [
        (
            "nf_freight",
            "FREIGHT",
            Vec2::new(100., 80.),
            Vec2::new(630., 128.),
        ),
        (
            "nf_spillway",
            "SPILLWAY",
            Vec2::new(100., 100.),
            Vec2::new(390., 550.),
        ),
        (
            "nf_viaduct",
            "VIADUCT",
            Vec2::new(100., 100.),
            Vec2::new(730., 190.),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let stock = HIGH_LINE_START + i;
        assert_eq!(ROOMS[stock].0, name);
        let (mut pair, _) = f.p.load(name, false).unwrap();
        let original = pair.sheet.clone();
        assert_eq!(original.version, 1);
        assert_eq!(original.title, title);
        assert_eq!(original.spawn, spawn);
        assert_eq!(original.exit, Some(exit));
        assert_eq!(model::exit_warning(&pair.geometry, &original), None);
        assert_eq!(original.actors.len(), 3);
        assert_eq!(pair.geometry.sectors.len(), 7);
        // A bad obstacle facing can be silently corrected by compact_ids,
        // losing the matching architecture and colours in a renamed copy.
        let raw: crate::save::SaveMap = serde_json::from_slice(
            &fs::read(f.p.assets.join(format!("maps/{name}.json"))).unwrap(),
        )
        .unwrap();
        let expected = serde_json::to_vec(&raw).unwrap();
        assert!(
            serde_json::to_vec(&pair.geometry).unwrap() == expected,
            "{name} changed on load"
        );
        for mark in original.marks() {
            assert!(
                model::clear_point(&pair.geometry, original.position(mark).unwrap()),
                "{name} {mark:?}"
            );
        }
        assert_eq!(pigments::stock(&pair.geometry), stock);
        pigments::validate(&pigments::PRESETS[stock]).unwrap();
        f.p.check(&pair).unwrap();
        assert!(matches!(
            f.p.save(&pair, name, None),
            Err(SaveFailure::Name)
        ));
        pair.sheet.actors[0].health -= 1;
        pair.sheet.set_lineup(Some([2, 5, 16]));
        let target = format!("custom_{name}");
        let rev = f.p.save(&pair, &target, None).unwrap();
        let (copy, saved) = f.p.load(&target, f.p.prefers_saved(&target)).unwrap();
        assert_eq!(saved, Some(rev));
        assert_eq!(copy.sheet.version, 4);
        pair.sheet.map = target;
        assert!(copy.sheet == pair.sheet);
        assert!(
            serde_json::to_vec(&copy.geometry).unwrap() == expected,
            "{name} changed on save"
        );
        assert_eq!(pigments::stock(&copy.geometry), stock);
        assert!(f.p.load(name, false).unwrap().0.sheet == original);
    }
}

#[test]
fn exit_hints_distinguish_blocked_floor_spawn_and_gate_spacing() {
    let f = Fixture::new();
    let (mut pair, _) = f.p.load("nf_freight", false).unwrap();
    let s = &mut pair.sheet;
    let exit = s.exit.unwrap();
    s.exit = Some(Vec2::ZERO);
    assert!(
        model::exit_warning(&pair.geometry, s)
            .unwrap()
            .contains("clear")
    );
    s.exit = Some(s.spawn);
    assert!(
        model::exit_warning(&pair.geometry, s)
            .unwrap()
            .contains("spawn")
    );
    s.exit = Some(exit);
    s.gates.push(Gate {
        x: exit.x - 2.5,
        from_y: exit.y - 3.,
        to_y: exit.y + 3.,
    });
    assert!(
        model::exit_warning(&pair.geometry, s)
            .unwrap()
            .contains("gate")
    );
    s.gates[0].x = exit.x - 3.;
    assert_eq!(model::exit_warning(&pair.geometry, s), None);
    s.exit = None;
    assert_eq!(model::exit_warning(&pair.geometry, s), None);
}

#[test]
fn older_workshop_names_open_the_saved_revision_and_play_as_standalone_pairs() {
    let f = Fixture::new();
    // Simulate an installation from before these templates shipped.
    let previous = Project {
        assets: f.dir.join("older/assets"),
        library: f.p.library.clone(),
        game: f.p.game.clone(),
    };
    for name in ["nf_siding", "nf_freight", "nf_spillway", "nf_viaduct"] {
        let (template, _) = f.p.load(name, false).unwrap();
        // Even an exact High Line copy must not activate fixed crews in Playtest.
        let rev = previous.save(&template, name, None).unwrap();
        assert!(f.p.prefers_saved(name));
        let (saved, origin) = f.p.load(name, f.p.prefers_saved(name)).unwrap();
        assert_eq!(origin, Some(rev));
        assert!(matches!(
            f.p.save(&saved, name, origin.as_ref()),
            Err(SaveFailure::Name)
        ));
        assert!(f.p.load(name, false).unwrap().1.is_none());
        let preview = f.p.launch(&saved, name).unwrap();
        let staged = fs::read_dir(&f.p.library)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with(".draft-"))
            .unwrap()
            .path();
        let alias = if name == "nf_siding" { name } else { "preview" };
        assert!(staged.join(format!("assets/maps/{alias}.json")).is_file());
        let data = fs::read(staged.join(format!("assets/encounters/{alias}.json"))).unwrap();
        let mut expected = saved.sheet.clone();
        expected.map = alias.into();
        assert!(serde_json::from_slice::<Sheet>(&data).unwrap() == expected);
        drop(preview);
        assert!(!staged.exists());
        let (unchanged, current) = f.p.load(name, true).unwrap();
        assert_eq!(current, origin);
        assert!(unchanged.sheet == template.sheet);
    }
}
#[test]
fn gate_deletion_keeps_indices_and_undo_restores_the_original_relationship() {
    let f = Fixture::new();
    let (pair, rev) = f.p.load("nf_platform", false).unwrap();
    let mut d = Document::new(pair, rev);
    let initial = d.pair.sheet.clone();
    assert_eq!(initial.gates.len(), 2);
    d.selected = Mark::Gate(1);
    d.pair.sheet.remove(Mark::Gate(0));
    for (a, b) in initial.actors.iter().zip(&d.pair.sheet.actors) {
        assert_eq!(b.wake, a.wake.and_then(|i| i.checked_sub(1)));
    }
    d.history.observe(&d.pair.sheet, false);
    d.restore(false);
    assert!(d.pair.sheet == initial);
    d.restore(true);
    assert_eq!(d.pair.sheet.gates.len(), 1);
    assert_eq!(d.selected, Mark::Spawn);
}
#[test]
fn marker_drag_coalesces_position_and_preserves_gate_span() {
    let f = Fixture::new();
    let (pair, r) = f.p.load("nf_gallery", false).unwrap();
    let mut d = Document::new(pair, r);
    let m = Mark::Gate(0);
    let start = d.pair.sheet.position(m).unwrap();
    let width = d.pair.sheet.gates[0].to_y - d.pair.sheet.gates[0].from_y;
    for i in 1..=16 {
        d.pair
            .sheet
            .place(m, start + Vec2::new(0.5, 0.25) * i as f32);
        assert!(!d.history.observe(&d.pair.sheet, true));
    }
    let g = d.pair.sheet.gates[0];
    assert_eq!(g.to_y - g.from_y, width);
    d.history.observe(&d.pair.sheet, false);
    d.restore(false);
    assert_eq!(d.pair.sheet.position(m), Some(start));
    assert!(!d.history.can_undo());
    d.restore(true);
    assert_eq!(d.pair.sheet.position(m), Some(g.center()));
}
#[test]
fn revisions_preserve_validated_pairs_and_reject_stale_writers() {
    let f = Fixture::new();
    let (mut p, _) = f.p.load("nf_gallery", false).unwrap();
    let first = f.p.save(&p, "signal_box", None).unwrap();
    let (one, r) = f.p.load("signal_box", true).unwrap();
    assert_eq!(one.sheet.map, "signal_box");
    assert_eq!(r, Some(first.clone()));
    let file =
        f.p.library
            .join("signal_box/v000001/assets/encounters/signal_box.json");
    let b = fs::read(&file).unwrap();
    p.sheet.actors[0].health -= 1;
    let second = f.p.save(&p, "signal_box", Some(&first)).unwrap();
    assert_eq!(second.version, 2);
    assert!(f.p.save(&p, "signal_box", Some(&first)).is_err());
    assert!(f.p.save(&p, "signal_box", None).is_err());
    assert_eq!(f.p.saved(), ["signal_box"]);
    assert_eq!(fs::read(file).unwrap(), b);
    assert_eq!(
        f.p.load("signal_box", true).unwrap().0.sheet.actors[0].health,
        2
    );
}
#[test]
fn failed_validations_leave_no_new_pair_and_keep_current_revision() {
    let mut f = Fixture::new();
    let (p, _) = f.p.load("nf_platform", false).unwrap();
    let first = f.p.save(&p, "reserve", None).unwrap();
    f.p.game = Some(PathBuf::from("src/fixtures/reject-spawn.sh"));
    assert!(matches!(
        f.p.save(&p, "reserve", Some(&first)),
        Err(SaveFailure::Validation(e)) if e.contains("Blocked player spawn")
    ));
    assert!(f.p.save(&p, "fresh", None).is_err());
    assert_eq!(f.p.saved(), ["reserve"]);
    assert!(!f.p.library.join("reserve/v000002").exists());
    assert_eq!(f.p.load("reserve", true).unwrap().1, Some(first));
    f.p.game = None;
    assert!(f.p.save(&p, "no_executable", None).is_err());
    assert!(fs::read_dir(&f.p.library).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".draft-")
    }));
}
#[test]
fn invalid_reserved_and_path_like_names_do_not_touch_assets() {
    let f = Fixture::new();
    let (p, _) = f.p.load("nf_gallery", false).unwrap();
    for n in [
        "",
        "../nf_gallery",
        "signal/box",
        "test",
        "station",
        "nf_platform",
        "nf_gallery",
        "nightfall",
        "observatory",
        "é",
    ] {
        assert!(f.p.save(&p, n, None).is_err())
    }
    assert!(!f.p.library.exists());
}
#[test]
fn finite_sight_hits_authored_cover_and_excludes_walls_behind_the_target() {
    let f = Fixture::new();
    let (p, _) = f.p.load("nf_gallery", false).unwrap();
    let g = &p.geometry;
    let at = p.sheet.spawn;
    let ground = model::ground(g, at).unwrap();
    let eye = at.extend(ground + 1.6);
    assert!(model::sight(g, eye, eye + Vec3::X).is_none());
    let o = &model::sector(g, at)
        .unwrap()
        .obstacles
        .iter()
        .find(|o| o.bottom <= eye.z && o.top >= eye.z)
        .unwrap();
    let center = o
        .edges
        .iter()
        .map(|w| g.vertices[w.start_idx])
        .sum::<Vec2>()
        / o.edges.len() as f32;
    assert!(!model::clear_point(g, center));
    assert!(matches!(model::sight(g,eye,center.extend(eye.z)),Some(t) if t>0. && t<1.));
}
#[test]
fn default_attack_timing_scrubs_before_warning_launch_and_repeat() {
    let first = 2.35;
    assert_eq!(model::actor_phase(first, 1.).0, "REST");
    assert_eq!(model::actor_phase(first, 1.9).0, "CHARGE");
    assert_eq!(model::actor_phase(first, first).0, "FIRE");
    assert_eq!(model::actor_phase(first, first + 0.20).0, "REST");
    assert_eq!(model::actor_phase(first, first + 2.151).0, "FIRE");
}

#[test]
fn readonly_library_and_abandoned_revision_leave_the_last_published_pair_intact() {
    let f = Fixture::new();
    let (p, _) = f.p.load("nf_gallery", false).unwrap();
    let first = f.p.save(&p, "signal", None).unwrap();
    let dest = f.p.library.join("signal");
    fs::create_dir(dest.join("v000002")).unwrap();
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o500)).unwrap();
    let read_only = f.p.save(&p, "signal", Some(&first));
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(read_only.is_err());
    assert_eq!(f.p.load("signal", true).unwrap().1, Some(first.clone()));
    let next = f.p.save(&p, "signal", Some(&first)).unwrap();
    assert_eq!(next.version, 3);
    assert!(dest.join("v000001/assets/maps/signal.json").is_file());
    assert!(dest.join("v000002").is_dir());
}
#[test]
fn three_boiler_sight_references_match_the_games_finite_and_cap_cases() {
    let f = Fixture::new();
    let (mut p, _) = f.p.load("nightfall", false).unwrap();
    let a = Vec2::new(52., 29.);
    let b = Vec2::new(63., 29.);
    assert!(model::sight(&p.geometry, a.extend(1.), b.extend(1.)).is_some());
    p.geometry.sectors[0].obstacles[0].top = 0.8;
    assert!(model::sight(&p.geometry, a.extend(1.), b.extend(1.)).is_none());
    let contact = model::sight(&p.geometry, a.extend(1.), b.extend(0.)).unwrap();
    assert!((contact - 4. / 11.).abs() < 1e-5);
    assert!(
        (model::sight(
            &p.geometry,
            Vec3::new(58., 29., 2.),
            Vec3::new(58., 29., 0.)
        )
        .unwrap()
            - 0.6)
            .abs()
            < 1e-5
    );
}

#[test]
fn retry_preserves_selection_draft_and_both_stored_revisions() {
    let f = Fixture::new();
    let (mut pair, _) = f.p.load("nf_gallery", false).unwrap();
    let name = "signal_box";
    let first = f.p.save(&pair, name, None).unwrap();
    pair.sheet.title = "RAIL".into();
    let second = f.p.save(&pair, name, Some(&first)).unwrap();
    let root = f.p.library.join(name);
    let read_files = || {
        ["v000001", "v000002"]
            .iter()
            .flat_map(|revision| {
                ["maps", "encounters"].map(|kind| {
                    fs::read(root.join(format!("{revision}/assets/{kind}/{name}.json"))).unwrap()
                })
            })
            .collect::<Vec<_>>()
    };
    let original_files = read_files();
    let mut desk = Desk {
        project: Project {
            library: f.p.library.clone(),
            assets: f.p.assets.clone(),
            game: f.p.game.clone(),
        },
        ..Desk::default()
    };
    desk.load(name, true);
    let d = desk.doc.as_mut().unwrap();
    d.selected = Mark::Gate(0);
    d.pair.sheet.title = "NEON".into();
    d.history.observe(&d.pair.sheet, false);
    let lock = f.p.library.join(".lock");
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    desk.save_pair();
    assert!(matches!(desk.save_failure, Some(SaveFailure::Lock)));
    assert!(lock.is_dir());
    let d = desk.doc.as_ref().unwrap();
    assert_eq!(d.selected, Mark::Gate(0));
    assert!(d.history.dirty(&d.pair.sheet) && d.history.can_undo());
    assert_eq!(d.origin, Some(second));
    assert_eq!(d.pair.sheet.title, "NEON");
    assert_eq!(read_files(), original_files);
    assert_eq!(fs::read_to_string(root.join("CURRENT")).unwrap(), "2\n");
    assert!(!root.join("v000003").exists());
    fs::remove_dir(&lock).unwrap();
    desk.save_pair();
    let d = desk.doc.as_ref().unwrap();
    assert!(desk.save_failure.is_none());
    assert_eq!(d.selected, Mark::Gate(0));
    assert!(!d.history.dirty(&d.pair.sheet) && d.history.can_undo());
    assert_eq!(read_files(), original_files);
    let (saved, revision) = f.p.load(name, true).unwrap();
    assert_eq!(saved.sheet.title, "NEON");
    assert_eq!(revision.unwrap().version, 3);
}
#[test]
fn busy_lock_is_retryable_and_stale_retry_cannot_overwrite_another_save() {
    let f = Fixture::new();
    let (pair, _) = f.p.load("nightfall", false).unwrap();
    let first = f.p.save(&pair, "tower", None).unwrap();
    let guard = fs::File::open(f.p.library.join(".lock")).unwrap();
    guard.lock().unwrap();
    assert!(matches!(
        f.p.save(&pair, "tower", Some(&first)),
        Err(SaveFailure::Busy)
    ));
    guard.unlock().unwrap();
    let second = f.p.save(&pair, "tower", Some(&first)).unwrap();
    assert!(matches!(
        f.p.save(&pair, "tower", Some(&first)),
        Err(SaveFailure::Conflict)
    ));
    assert_eq!(f.p.load("tower", true).unwrap().1, Some(second));
}

#[test]
fn vent_revisions_save_and_reopen_legacy_and_rotated_edits() {
    let f = Fixture::new();
    for (name, _) in ROOMS.into_iter().filter(|(name, _)| *name != "nf_siding") {
        let (mut pair, _) = f.p.load(name, false).unwrap();
        let original = serde_json::to_value(&pair.sheet).unwrap();
        assert_eq!(original["version"], 1);
        assert!(original.get("vent").is_none());
        let target = format!("custom_{name}");
        let at = pair.sheet.spawn + Vec2::new(8., 4.);
        pair.sheet.add_vent(at);
        let v = pair.sheet.vent.as_mut().unwrap();
        v.rotate();
        v.idle = 241;
        let first = f.p.save(&pair, &target, None).unwrap();
        let (mut opened, r) = f.p.load(&target, true).unwrap();
        assert_eq!(r, Some(first.clone()));
        let json = serde_json::to_value(&opened.sheet).unwrap();
        assert_eq!(json["version"], 2);
        assert_eq!(
            json["vent"],
            serde_json::json!({
                "at": at, "quarter": 1, "idle": 241, "warning": 108, "blast": 54, "cooldown": 120
            })
        );
        let previous =
            f.p.library
                .join(&target)
                .join("v000001/assets/encounters")
                .join(format!("{target}.json"));
        let first_bytes = fs::read(&previous).unwrap();
        opened.sheet.remove(Mark::Vent);
        let second = f.p.save(&opened, &target, Some(&first)).unwrap();
        let (restored, revision) = f.p.load(&target, true).unwrap();
        assert_eq!(revision, Some(second));
        let mut expected = original;
        expected["map"] = serde_json::json!(target);
        assert_eq!(serde_json::to_value(restored.sheet).unwrap(), expected);
        assert_eq!(fs::read(previous).unwrap(), first_bytes);
    }
}

#[test]
fn load_rejects_mismatched_versions_null_malformed_or_out_of_range_vents() {
    let f = Fixture::new();
    let (mut pair, _) = f.p.load("nf_platform", false).unwrap();
    let name = "vent_check";
    pair.sheet.add_vent(Vec2::new(60., 55.));
    f.p.save(&pair, name, None).unwrap();
    let path =
        f.p.library
            .join("vent_check/v000001/assets/encounters/vent_check.json");
    let valid: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let rejected = |v| {
        fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
        assert!(f.p.load(name, true).is_err());
    };
    let mut legacy = valid.clone();
    legacy["version"] = 1.into();
    rejected(legacy.clone());
    legacy["vent"] = serde_json::Value::Null;
    rejected(legacy);
    let mut missing = valid.clone();
    missing.as_object_mut().unwrap().remove("vent");
    rejected(missing);
    for (key, bad) in [
        ("quarter", 4),
        ("idle", 59),
        ("idle", 601),
        ("warning", 71),
        ("warning", 241),
        ("blast", 23),
        ("blast", 121),
        ("cooldown", 35),
        ("cooldown", 361),
        ("extra", 12),
    ] {
        let mut malformed = valid.clone();
        malformed["vent"][key] = bad.into();
        rejected(malformed);
    }
    let mut incomplete = valid;
    incomplete["vent"].as_object_mut().unwrap().remove("blast");
    rejected(incomplete);
}

#[test]
fn vent_add_drag_rotate_time_and_remove_are_separate_undo_steps() {
    let f = Fixture::new();
    let (pair, r) = f.p.load("nf_gallery", false).unwrap();
    let mut d = Document::new(pair, r);
    let mut steps = vec![d.pair.sheet.clone()];
    let at = Vec2::new(64., 54.);
    d.pair.sheet.add_vent(at);
    d.selected = Mark::Vent;
    d.pair.sheet.add_vent(at + Vec2::X);
    assert_eq!(d.pair.sheet.position(Mark::Vent), Some(at));
    assert_eq!(d.pair.sheet.marks().filter(|m| *m == Mark::Vent).count(), 1);
    let remember = |d: &mut Document, steps: &mut Vec<Sheet>| {
        assert!(d.history.observe(&d.pair.sheet, false));
        steps.push(d.pair.sheet.clone());
    };
    remember(&mut d, &mut steps);
    for n in 1..=4 {
        d.pair.sheet.place(Mark::Vent, at + Vec2::X * n as f32);
        assert!(!d.history.observe(&d.pair.sheet, true));
    }
    remember(&mut d, &mut steps);
    d.pair.sheet.vent.as_mut().unwrap().rotate();
    remember(&mut d, &mut steps);
    d.pair.sheet.vent.as_mut().unwrap().warning = 216;
    remember(&mut d, &mut steps);
    d.pair.sheet.remove(Mark::Vent);
    remember(&mut d, &mut steps);
    for expected in steps.iter().rev().skip(1) {
        d.restore(false);
        assert!(d.pair.sheet == *expected);
        assert!(d.pair.sheet.position(d.selected).is_some());
    }
    assert_eq!(d.selected, Mark::Spawn);
    for expected in steps.iter().skip(1) {
        d.restore(true);
        assert!(d.pair.sheet == *expected);
    }
}

#[test]
fn vent_warns_before_blast_on_the_exact_authored_ticks() {
    use vent::{Phase::*, Vent};
    let mut v = Vent::new(Vec2::ZERO);
    for (tick, expected) in [
        (0, Idle),
        (179, Idle),
        (180, Warning),
        (287, Warning),
        (288, Blast),
        (341, Blast),
        (342, Cooldown),
        (461, Cooldown),
        (462, Idle),
    ] {
        assert_eq!(v.phase(tick), expected);
    }
    v.idle = 600;
    v.warning = 72;
    v.blast = 120;
    v.cooldown = 36;
    for (tick, expected) in [
        (599, Idle),
        (600, Warning),
        (672, Blast),
        (792, Cooldown),
        (828, Idle),
    ] {
        assert_eq!(v.phase(tick), expected);
    }
}

#[test]
fn siding_template_keeps_its_train_and_rotated_vent_when_saved_as_a_new_pair() {
    let f = Fixture::new();
    let (mut pair, r) = f.p.load("nf_siding", false).unwrap();
    assert!(r.is_none());
    assert_eq!(pair.sheet.version, 2);
    let mut grate = pair.sheet.vent.unwrap();
    assert_eq!(grate.at, Vec2::new(77., 88.));
    assert_eq!(grate.quarter, 1);
    assert_eq!(
        (grate.idle, grate.warning, grate.blast, grate.cooldown),
        (180, 108, 54, 120)
    );
    assert!(matches!(
        f.p.save(&pair, "nf_siding", None),
        Err(SaveFailure::Name)
    ));
    grate.rotate();
    grate.warning = 96;
    pair.sheet.vent = Some(grate);
    let saved = f.p.save(&pair, "westspur", None).unwrap();
    let (copy, revision) = f.p.load("westspur", true).unwrap();
    assert_eq!(revision, Some(saved));
    assert_eq!(copy.sheet.vent, Some(grate));
    assert_eq!(copy.sheet.exit, pair.sheet.exit);
    let (still, _) = f.p.load("nf_siding", false).unwrap();
    assert_eq!(still.sheet.vent.unwrap().quarter, 1);
    assert_eq!(still.sheet.vent.unwrap().warning, 108);
}

#[test]
fn station_colours_match_renamed_geometry_and_keep_old_revisions_intact() {
    let f = Fixture::new();
    for (index, (name, _)) in ROOMS.into_iter().enumerate() {
        let (mut pair, _) = f.p.load(name, false).unwrap();
        let target = format!("ink_{name}");
        let legacy = pair.sheet.version;
        assert!(pair.sheet.pigments.is_none());
        let first = f.p.save(&pair, &target, None).unwrap();
        let original =
            f.p.library
                .join(&target)
                .join("v000001/assets/encounters")
                .join(format!("{target}.json"));
        let bytes = fs::read(&original).unwrap();
        assert!(
            !serde_json::from_slice::<serde_json::Value>(&bytes)
                .unwrap()
                .as_object()
                .unwrap()
                .contains_key("pigments")
        );
        let (reopened, _) = f.p.load(&target, true).unwrap();
        assert_eq!(pigments::stock(&reopened.geometry), index);
        assert_eq!(reopened.sheet.version, legacy);
        let mut inks = pigments::PRESETS[(index + 1) % pigments::PRESETS.len()];
        inks[7] = 0x92ecff;
        pair.sheet.set_pigments(Some(inks));
        let next = f.p.save(&pair, &target, Some(&first)).unwrap();
        let (mut custom, _) = f.p.load(&target, true).unwrap();
        assert_eq!(custom.sheet.version, 3);
        assert_eq!(custom.sheet.pigments, Some(inks));
        assert_eq!(custom.sheet.vent, pair.sheet.vent);
        custom.sheet.set_pigments(None);
        assert_eq!(custom.sheet.version, legacy);
        f.p.save(&custom, &target, Some(&next)).unwrap();
        assert!(f.p.load(&target, true).unwrap().0.sheet == reopened.sheet);
        assert_eq!(fs::read(original).unwrap(), bytes);
        custom.geometry.sectors[0].floor_texture = "another.png".into();
        assert_eq!(pigments::stock(&custom.geometry), index);
        custom.geometry.sectors[0].ceiling_height += 1.;
        assert_eq!(pigments::stock(&custom.geometry), 0);
    }
}

#[test]
fn station_colours_reject_partial_out_of_range_duplicate_and_flat_ramps() {
    let f = Fixture::new();
    let (mut pair, _) = f.p.load("nf_siding", false).unwrap();
    let name = "bad_print";
    pair.sheet.set_pigments(Some(pigments::PRESETS[1]));
    f.p.save(&pair, name, None).unwrap();
    let path =
        f.p.library
            .join("bad_print/v000001/assets/encounters/bad_print.json");
    let original: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let reject = |value| {
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(f.p.load(name, true).is_err());
    };
    for version in [0, 1, 2, 4] {
        let mut data = original.clone();
        data["version"] = version.into();
        reject(data);
    }
    let mut missing = original.clone();
    missing.as_object_mut().unwrap().remove("pigments");
    reject(missing);
    let mut vent = original.clone();
    vent["vent"]["warning"] = 0.into();
    reject(vent);
    use serde_json::json;
    for malformed in [
        json!(null),
        json!([0, 1, 2, 3, 4, 5, 6]),
        json!([0, 1, 2, 3, 4, 5, 6, 7, 8]),
        json!([-1, 1, 2, 3, 4, 5, 6, 7]),
        json!([0.1, 1, 2, 3, 4, 5, 6, 7]),
        json!([0, 1, 2, 3, 4, 5, 6, 16777216]),
        json!([0, 1, 2, 3, 4, 2, 5, 6]),
        json!([0, 1, 3, 2, 4, 5, 6, 7]),
        json!([0, 1, 2, 3, 4, 5, 7, 6]),
        // Different triplets with exactly equal integer luma.
        json!([0, 1, 2, 0x303030, 0x412661, 3, 4, 5]),
    ] {
        let mut data = original.clone();
        data["pigments"] = malformed;
        reject(data);
    }
    pair.sheet
        .set_pigments(Some([0, 1, 2, 3, 4, 5, 6, 0xffffff]));
    assert!(pair.sheet.valid_version());
    pair.sheet.version = 2;
    assert!(matches!(
        f.p.save(&pair, "invalid", None),
        Err(SaveFailure::Validation(_))
    ));
    assert!(f.p.check(&pair).is_err());
    assert!(f.p.launch(&pair, "invalid").is_err());
}

#[test]
fn machine_lineup_round_trips_by_slot_and_restores_classic_revisions() {
    let f = Fixture::new();
    for (room, colours, version) in [
        ("nf_gallery", false, 1),
        ("nf_siding", false, 2),
        ("nf_gallery", true, 3),
        ("nf_siding", true, 3),
    ] {
        let name = format!("{room}_{version}");
        let (mut pair, _) = f.p.load(room, false).unwrap();
        if colours {
            pair.sheet.set_pigments(Some(pigments::PRESETS[1]));
        }
        let first = f.p.save(&pair, &name, None).unwrap();
        let (pair, rev) = f.p.load(&name, true).unwrap();
        let mut d = Document::new(pair, rev);
        let original = d.pair.sheet.clone();
        let path =
            f.p.library
                .join(&name)
                .join("v000001/assets/encounters")
                .join(format!("{name}.json"));
        let bytes = fs::read(&path).unwrap();
        let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(data.get("lineup").is_none());
        assert_eq!(original.version, version);
        d.pair.sheet.set_lineup(Some(model::DEFAULT_LINEUP));
        assert!(d.history.observe(&d.pair.sheet, false));
        let ids = [16, 1, 16];
        d.pair.sheet.set_lineup(Some(ids));
        assert!(d.history.observe(&d.pair.sheet, false));
        d.restore(false);
        assert_eq!(d.pair.sheet.lineup, Some([1, 8, 9]));
        d.restore(false);
        assert!(d.pair.sheet == original);
        d.restore(true);
        d.restore(true);
        assert_eq!(d.pair.sheet.version, 4);
        let next = f.p.save(&d.pair, &name, Some(&first)).unwrap();
        let (mut custom, _) = f.p.load(&name, true).unwrap();
        assert!(custom.sheet == d.pair.sheet);
        assert_eq!(custom.sheet.lineup, Some(ids));
        custom.sheet.set_lineup(None);
        assert!(custom.sheet == original);
        f.p.save(&custom, &name, Some(&next)).unwrap();
        assert!(f.p.load(&name, true).unwrap().0.sheet == original);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

#[test]
fn machine_lineup_rejects_bad_slots_and_wrong_versions() {
    use serde_json::json;
    let f = Fixture::new();
    let (mut pair, _) = f.p.load("nf_siding", false).unwrap();
    pair.sheet.set_lineup(Some(model::DEFAULT_LINEUP));
    pair.sheet.set_pigments(Some(pigments::PRESETS[1]));
    f.p.save(&pair, "machines", None).unwrap();
    let path =
        f.p.library
            .join("machines/v000001/assets/encounters/machines.json");
    let original: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let reject = |data| {
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(f.p.load("machines", true).is_err());
    };
    for version in [0, 1, 2, 3, 5] {
        let mut data = original.clone();
        data["version"] = version.into();
        reject(data);
    }
    let mut missing = original.clone();
    missing.as_object_mut().unwrap().remove("lineup");
    reject(missing);
    for value in [
        json!(null),
        json!("189"),
        json!([]),
        json!([1, 8]),
        json!([1, 8, 9, 10]),
        json!([0, 8, 9]),
        json!([1, 17, 9]),
        json!([1, 8, -1]),
        json!([1, 8, 256]),
        json!([1, "8", 9]),
        json!([1, 8.5, 9]),
        json!([1, 8, null]),
    ] {
        let mut data = original.clone();
        data["lineup"] = value;
        reject(data);
    }
    pair.sheet.set_lineup(Some([1, 8, 17]));
    assert!(matches!(
        f.p.save(&pair, "bad", None),
        Err(SaveFailure::Validation(_))
    ));
    assert!(f.p.check(&pair).is_err());
    assert!(f.p.launch(&pair, "bad").is_err());
}

#[test]
fn custom_station_preserves_pigments_through_vent_changes_and_playtest_staging() {
    for lineup in [None, Some([4, 5, 6])] {
        check_custom_station(lineup);
    }
}

fn check_custom_station(lineup: Option<model::Lineup>) {
    let f = Fixture::new();
    let (mut pair, rev) = f.p.load("nf_gallery", false).unwrap();
    pair.sheet.set_lineup(lineup);
    let mut d = Document::new(pair, rev);
    let original = d.pair.sheet.clone();
    let inks = pigments::PRESETS[2];
    let mut states = vec![original];
    for step in 0..5 {
        let s = &mut d.pair.sheet;
        match step {
            0 => s.set_pigments(Some(inks)),
            1 => s.add_vent(Vec2::new(64., 54.)),
            2 => s.vent.as_mut().unwrap().rotate(),
            3 => s.remove(Mark::Vent),
            _ => s.set_pigments(None),
        }
        assert!(s.valid_version());
        assert_eq!(s.lineup, lineup);
        let classic = if step == 4 { 1 } else { 3 };
        assert_eq!(s.version, if lineup.is_some() { 4 } else { classic });
        assert!(d.history.observe(s, false));
        states.push(s.clone());
    }
    for previous in states.iter().rev().skip(1) {
        d.restore(false);
        assert!(d.pair.sheet == *previous);
    }
    assert!(!d.history.dirty(&d.pair.sheet));
    for next in states.iter().skip(1).take(3) {
        d.restore(true);
        assert!(d.pair.sheet == *next);
    }
    // The fixture only exercises staging. Actual gameplay uses the paired binary.
    let preview = f.p.launch(&d.pair, "custom").unwrap();
    let staged = fs::read_dir(&f.p.library)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let bytes = fs::read(staged.join("assets/encounters/custom.json")).unwrap();
    let mut expected = d.pair.sheet.clone();
    expected.map = "custom".into();
    assert!(serde_json::from_slice::<Sheet>(&bytes).unwrap() == expected);
    drop(preview);
    assert!(!staged.exists());
}

#[test]
fn station_colour_dialog_stages_keyboard_edits_until_apply_and_resets_to_stock() {
    use egui::{Event, Key, Modifiers};
    let f = Fixture::new();
    let mut desk = Desk::default();
    let (pair, rev) = f.p.load("nf_siding", false).unwrap();
    desk.install(pair, rev);
    let ctx = egui::Context::default();
    let frame = |desk: &mut Desk, events| {
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(740., 420.),
                )),
                events,
                ..default()
            },
            |ui| desk.show(ui.ctx()),
        );
    };
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let tap = |desk: &mut Desk, k| frame(desk, vec![key(k, Modifiers::NONE)]);
    let apply = |desk: &mut Desk| frame(desk, vec![key(Key::Enter, Modifiers::COMMAND)]);
    frame(&mut desk, vec![]);
    tap(&mut desk, Key::F6);
    tap(&mut desk, Key::F3);
    tap(&mut desk, Key::Escape);
    let d = desk.doc.as_ref().unwrap();
    assert!(d.palette.is_none() && !d.history.can_undo());
    for k in [Key::F6, Key::F2, Key::Num8, Key::F7] {
        tap(&mut desk, k);
    }
    let replace = |desk: &mut Desk, hex: &str| {
        frame(
            desk,
            vec![key(Key::A, Modifiers::COMMAND), Event::Text(hex.into())],
        )
    };
    replace(&mut desk, "000000");
    apply(&mut desk);
    let d = desk.doc.as_ref().unwrap();
    assert!(d.palette.is_some() && d.pair.sheet.pigments.is_none());
    tap(&mut desk, Key::F7);
    replace(&mut desk, "#92ecff");
    apply(&mut desk);
    let mut inks = pigments::PRESETS[1];
    inks[7] = 0x92ecff;
    let d = desk.doc.as_mut().unwrap();
    assert_eq!(d.pair.sheet.pigments, Some(inks));
    assert!(d.palette.is_none());
    d.restore(false);
    assert!(!d.history.can_undo());
    assert_eq!(d.pair.sheet.version, 2);
    d.restore(true);
    assert_eq!(d.pair.sheet.pigments, Some(inks));
    tap(&mut desk, Key::F6);
    tap(&mut desk, Key::F5);
    apply(&mut desk);
    let d = desk.doc.as_ref().unwrap();
    assert_eq!(d.pair.sheet.version, 2);
    assert!(!d.history.dirty(&d.pair.sheet));
    for (key, stock) in [(Key::F8, 4), (Key::F9, 5), (Key::F10, 6)] {
        tap(&mut desk, Key::F6);
        tap(&mut desk, key);
        apply(&mut desk);
        assert_eq!(
            desk.doc.as_ref().unwrap().pair.sheet.pigments,
            Some(pigments::PRESETS[stock])
        );
        tap(&mut desk, Key::F6);
        tap(&mut desk, Key::F5);
        apply(&mut desk);
        let restored = desk.doc.as_ref().unwrap();
        assert_eq!(restored.stock, 3);
        assert!(restored.pair.sheet.pigments.is_none());
        assert!(!restored.history.dirty(&restored.pair.sheet));
    }
}
