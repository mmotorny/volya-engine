// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use volya_engine_formats::ltx;

const SYSTEM: &str = "[stalker]\nvision_free_section = stalker_vision_free\n\
vision_danger_section = stalker_vision_danger\neye_fov = 110\neye_range = 80\n\
[stalker_vision_free]\nmin_view_distance = 0.4\nmax_view_distance = 0.8\n\
visibility_threshold = 150\nalways_visible_distance = 0.1\ntime_quant = 0.005\n\
decrease_value = 0.1\nvelocity_factor = 0.5\nluminocity_factor = 0.5\n\
transparency_threshold = 0.4\n\
[stalker_vision_danger]\nmin_view_distance = 0.7\nmax_view_distance = 1.0\n\
visibility_threshold = 120\nalways_visible_distance = 0.2\ntime_quant = 0.001\n\
decrease_value = 0.01\nvelocity_factor = 0.5\nluminocity_factor = 0.5\n\
transparency_threshold = 0.4\n\
[dog]\neye_fov = 110\neye_range = 60\nmin_view_distance = 0.4\n\
max_view_distance = 1.0\nvisibility_threshold = 100\nalways_visible_distance = 0.2\n\
time_quant = 0.001\ndecrease_value = 0.01\nvelocity_factor = 0.5\n\
luminocity_factor = 0.5\ntransparency_threshold = 0.25\nfar_plane_factor = 2\n\
[actor]\nmin_view_distance = 1\nmax_view_distance = 1\nvisibility_threshold = 1\n\
always_visible_distance = 1\ntime_quant = 0.005\ndecrease_value = 0.1\n\
velocity_factor = 0.5\nluminocity_factor = 0.5\ntransparency_threshold = 0.4\n\
still_visible_time = 5000\n\
[broken]\neye_fov = 110\n";

fn system() -> Config {
    ltx::parse(SYSTEM.as_bytes()).expect("parses")
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// 1.1, 2.2: a stalker's two sets from its sections, the eye's values and
/// the factors' defaults; a monster's one set from its own section.
#[test]
fn creatures_read_their_sets() {
    let s = system();
    let p = VisionParams::read(&s, "stalker", true).expect("reads");
    assert_eq!(p.free.threshold, 150.0);
    assert_eq!(p.danger.map(|d| d.threshold), Some(120.0));
    assert_eq!((p.eye_fov, p.eye_range), (110.0, 80.0));
    assert_eq!((p.far_plane_factor, p.fog_density_factor), (1.0, 0.05));
    assert_eq!(p.in_force(true).threshold, 120.0);
    assert_eq!(p.in_force(false).threshold, 150.0);
    let m = VisionParams::read(&s, "dog", false).expect("reads");
    assert_eq!(m.free.transparency, 0.25);
    assert_eq!(m.danger, None);
    assert_eq!(m.in_force(true).threshold, 100.0, "always the free set");
    assert_eq!(m.far_plane_factor, 2.0);
    let a = VisionSet::read(&s, "actor").expect("reads");
    assert_eq!(a.still, 5000);
    assert_eq!(p.free.still, 0, "absent: 0");
    let e = VisionParams::read(&s, "broken", false).unwrap_err();
    assert_eq!(e, "Can't find variable min_view_distance in [broken]");
}

/// Section 10's worked example: the effective range, the reaches and the
/// times to the thresholds.
#[test]
fn the_worked_example() {
    let s = system();
    let p = VisionParams::read(&s, "stalker", true).expect("reads");
    let (r, _) = p.effective(80.0, 110.0, None, 350.0, 0.9);
    assert!(close(r / 80.0, 0.956938, 1e-6), "{r}");
    let fov = 110f32.to_radians();
    let danger = p.in_force(true);
    let free = p.in_force(false);
    assert!(close(reach(danger, r, fov, 0.0), 76.555, 1e-3));
    assert!(close(reach(free, r, fov, 0.0), 61.244, 1e-3));
    let mut m = VisualMemory::new();
    let o = Sighted {
        object: 7,
        distance: 20.0,
        angle: 0.0,
        light: 1.0,
        destroying: false,
    };
    // 740.68 per second: 0.1 s gives 74.07, below 120; the next passes.
    assert!(!m.test(danger, (r, fov), &o, &[], 0.1, 1000));
    assert!(
        close(m.not_yet[0].value, 74.068, 1e-2),
        "{}",
        m.not_yet[0].value
    );
    assert!(m.test(danger, (r, fov), &o, &[], 0.1, 1100));
    assert!(close(m.not_yet[0].value, 120.001, 1e-4), "capped");
    // Free set: 134.91 per second.
    let mut m = VisualMemory::new();
    m.test(free, (r, fov), &o, &[], 1.0, 1000);
    assert!(close(m.not_yet[0].value, 134.91, 1e-2));
    // At light 0.5 the increment halves.
    let mut m = VisualMemory::new();
    let dim = Sighted { light: 0.5, ..o };
    m.test(free, (r, fov), &dim, &[], 1.0, 1000);
    assert!(close(m.not_yet[0].value, 67.455, 1e-2));
}

/// 3.2: a far plane nearer than the eye's range and a held item's factors.
#[test]
fn the_effective_pair() {
    let s = system();
    let p = VisionParams::read(&s, "stalker", true).expect("reads");
    let (r, fov) = p.effective(80.0, 110.0, Some((2.15, 0.3)), 40.0, 0.0);
    assert!(close(r, 80.0 * 2.15 * 0.5, 1e-4), "{r}");
    assert!(close(fov, 33.0, 1e-4));
}

/// 5.3: beyond reach a record decays by the decrease per update and is
/// kept at 0; an object without a record fails; one being destroyed fails.
#[test]
fn beyond_reach_decays() {
    let set = VisionSet {
        min: 0.5,
        max: 1.0,
        threshold: 100.0,
        always: 0.2,
        quant: 0.001,
        decrease: 30.0,
        velocity: 0.5,
        luminosity: 0.5,
        transparency: 0.25,
        still: 0,
    };
    let mut m = VisualMemory::new();
    let far = Sighted {
        object: 3,
        distance: 100.0,
        angle: 0.0,
        light: 1.0,
        destroying: false,
    };
    assert!(!m.test(&set, (50.0, 1.0), &far, &[], 0.1, 10));
    assert!(m.not_yet.is_empty());
    m.not_yet.push(NotYet {
        object: 3,
        value: 100.0,
        time: 5,
        stamp: 0,
    });
    assert!(!m.test(&set, (50.0, 1.0), &far, &[], 0.1, 10));
    assert_eq!((m.not_yet[0].value, m.not_yet[0].time), (70.0, 10));
    m.not_yet[0].value = 20.0;
    m.test(&set, (50.0, 1.0), &far, &[], 0.1, 20);
    assert_eq!((m.not_yet[0].value, m.not_yet[0].time), (0.0, 10));
    let gone = Sighted {
        destroying: true,
        distance: 1.0,
        ..far
    };
    assert!(!m.test(&set, (50.0, 1.0), &gone, &[], 0.1, 30));
    // Within the always-visible distance the increment is the threshold.
    let near = Sighted {
        distance: 0.0,
        ..far
    };
    assert!(m.test(&set, (0.1, 1.0), &near, &[], 0.0, 40));
}

/// 5.4: the speed of the last two history records, 0 when nothing is new.
#[test]
fn speed_as_seen() {
    let h = [([0.0, 0.0, 0.0], 1000), ([3.0, 0.0, 4.0], 2000)];
    assert_eq!(seen_speed(&h, None), (5.0, Some(1000)));
    assert_eq!(seen_speed(&h, Some(1000)), (0.0, Some(1000)));
    assert_eq!(seen_speed(&h[..1], None), (0.0, None));
}

/// 5.2: the visible bit cleared after `still`, a passing object recorded
/// with the bit, a not-yet record not changed now reset to 0; the vision
/// flag off does nothing.
#[test]
fn the_update() {
    let set = VisionSet {
        min: 1.0,
        max: 1.0,
        threshold: 1.0,
        always: 1.0,
        quant: 0.005,
        decrease: 0.1,
        velocity: 0.5,
        luminosity: 0.5,
        transparency: 0.4,
        still: 0,
    };
    let mut m = VisualMemory::new();
    let mut g = GroupMemory::default();
    let o = Sighted {
        object: 9,
        distance: 0.5,
        angle: 0.0,
        light: 1.0,
        destroying: false,
    };
    let place = Place {
        vertex: 4,
        position: [1.0, 2.0, 3.0],
    };
    let sight = [(o, &[][..], place, Place::NONE)];
    update(
        &mut m,
        &mut g,
        0b10,
        32,
        &set,
        (10.0, 1.0),
        &sight,
        0.1,
        100,
    );
    assert_eq!(g.seen.len(), 1);
    assert_eq!((g.seen[0].visible, g.seen[0].record.squad), (0b10, 0b10));
    assert_eq!(g.seen[0].record.object_place, place);
    assert!(g.seen_now(9, 0b10));
    assert!(!g.seen_now(9, 0b01));
    update(&mut m, &mut g, 0b10, 32, &set, (10.0, 1.0), &[], 0.1, 200);
    assert!(
        !g.seen_now(9, 0b10),
        "still 0: cleared when not updated now"
    );
    assert_eq!(m.not_yet[0].value, 0.0);
    m.enabled = false;
    update(
        &mut m,
        &mut g,
        0b10,
        32,
        &set,
        (10.0, 1.0),
        &sight,
        0.1,
        300,
    );
    assert!(!g.seen_now(9, 0b10));
    assert_eq!(m.updated_at, 200);
}

/// 4.5: one clear trace puts an object in sight, one blocked takes it out;
/// 4.6: the transparencies multiply until at most τ.
#[test]
fn traces() {
    let v = traced_value(NEW_SIGHT_VALUE, true, 0.05);
    assert!(in_sight(v));
    assert_eq!(v, 1.0);
    assert!(!in_sight(traced_value(v, false, 0.05)));
    assert!(!in_sight(NEW_SIGHT_VALUE));
    assert!(close(transparency([0.7, 0.7], 0.4), 0.49, 1e-6));
    assert_eq!(transparency([0.0, 0.7], 0.4), 0.0);
    assert_eq!(transparency([], 0.4), 1.0);
    let mut x = 0;
    let p = point_offset(&mut x);
    let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    assert!(close(len, 0.7, 1e-5));
    assert_ne!(x, 0);
}
