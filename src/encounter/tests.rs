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
        let executable = dir.join("validate");
        fs::write(&executable,b"#!/bin/sh\ntest \"$1\" = --check-encounter && test -s \"assets/maps/$2.json\" && test -s \"assets/encounters/$2.json\"\n").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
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
    for (n, _) in ROOMS {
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
    fs::write(
        f.p.game.as_ref().unwrap(),
        b"#!/bin/sh\necho 'Blocked player spawn' >&2\nexit 1\n",
    )
    .unwrap();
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
    drop(guard);
    let second = f.p.save(&pair, "tower", Some(&first)).unwrap();
    assert!(matches!(
        f.p.save(&pair, "tower", Some(&first)),
        Err(SaveFailure::Conflict)
    ));
    assert_eq!(f.p.load("tower", true).unwrap().1, Some(second));
}
