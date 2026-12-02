// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The body of a creature on synthetic worlds, against the numbers of
//! character-bodies.md (1.2, 3, 7).

use super::*;
use crate::collision::test_world::Builder;
use crate::stalker_movement::Aim;
use volya_engine_formats::ltx;

const STALKER: &[u8] = b"[stalker]\n\
ph_box0_center = 0.0, 0.9, 0.0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.40, 0.6, 0.40\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
[boar]\n\
ph_box0_center = 0.0, 0.6, 0.0\nph_box0_size = 0.55, 0.6, 0.55\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.55, 0.6, 0.55\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 250\n\
actor_restrictor = medium_monster\nph_collision_damage_factor = 0.5\n\
[hard]\n\
ph_box0_center = 0, 0, 0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0, 0, 0\nph_box1_size = 0.35, 0.9, 0.35\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
ph_collision_damage_factor = 1.5\n\
[no_mass]\n\
ph_box0_center = 0, 0, 0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0, 0, 0\nph_box1_size = 0.35, 0.9, 0.35\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\n";

fn read(name: &str) -> io::Result<CreatureConfig> {
    let config = ltx::parse(STALKER).unwrap();
    CreatureConfig::read(config.section(name).unwrap())
}

fn stalker() -> CreatureConfig {
    read("stalker").unwrap()
}

fn floor() -> CollisionWorld {
    let mut b = Builder::default();
    b.floor([-50.0, 50.0], [-50.0, 50.0], 0.0, true);
    b.world()
}

/// Answers the queries as set; counts the joining tests, joining from the
/// `joins_from`th on.
struct Around {
    near: bool,
    joins_from: Option<u32>,
    tests: u32,
    asked: Vec<(Vec3, f32)>,
}

impl Around {
    fn new(near: bool, joins_from: Option<u32>) -> Self {
        Self {
            near,
            joins_from,
            tests: 0,
            asked: Vec::new(),
        }
    }
}

impl Surroundings for Around {
    fn any_near(&mut self, centre: Vec3, radius: f32) -> bool {
        self.asked.push((centre, radius));
        self.near
    }

    fn joins(&mut self, _: Vec3, _: Shapes) -> bool {
        self.tests += 1;
        self.joins_from.is_some_and(|n| self.tests >= n)
    }
}

fn stride(target: Vec3, velocity: Vec3, speed: f32) -> Stride {
    Stride {
        target,
        velocity,
        speed,
    }
}

fn close(a: Vec3, b: Vec3, e: f32) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= e)
}

#[test]
fn reads_the_configuration() {
    let s = stalker();
    assert_eq!(s.boxes[0], ([0.0, 0.9, 0.0], [0.35, 0.9, 0.35]));
    assert_eq!(s.boxes[1].1, [0.40, 0.6, 0.40]);
    assert_eq!(
        (s.mass, s.spacing, s.crash.damage_factor),
        (80.0, None, 1.0)
    );
    // 1.2: r from box 0.
    assert!((s.shapes().r - 0.35).abs() < 1e-6);
    let boar = read("boar").unwrap();
    assert_eq!(boar.spacing, Some(SPACING_MEDIUM_MONSTER));
    assert_eq!((boar.mass, boar.crash.damage_factor), (250.0, 0.5));
    assert!((boar.shapes().r - 0.55).abs() < 1e-6);
    assert!(read("hard").is_err(), "a damage factor above 1 is fatal");
    assert!(read("no_mass").is_err());
}

#[test]
fn splits_the_try_into_sub_moves() {
    // 7: 0.03 m with r = 0.35: one sub-move of 0.03 m.
    let m = sub_moves(0.03, 0.35);
    assert_eq!(m.count, 0);
    assert!((m.last - 0.03).abs() < 1e-7);
    // 7: 6 m: 15 of 0.4 m and a last one of 0 m.
    let m = sub_moves(6.0, 0.35);
    assert_eq!(m.count, 15);
    assert!((m.length - 0.4).abs() < 1e-6 && m.last.abs() < 1e-5);
    // Below the limit: sub-moves of r and the rest.
    let m = sub_moves(1.0, 0.35);
    assert_eq!(m.count, 2);
    assert!((m.length - 0.35).abs() < 1e-7 && (m.last - 0.3).abs() < 1e-6);
}

#[test]
fn joining_shapes_follow_the_stalker_box() {
    // 7: bottom sphere 0 … 0.7 m, torso 0.204898 … 1.401633 m, head
    // sphere centre 1.45 m above the feet.
    let s = stalker().shapes();
    let [bottom, torso, head] = joining_shapes([0.0, 0.35, 0.0], s);
    assert_eq!(
        bottom,
        Shape::Sphere {
            centre: [0.0, 0.35, 0.0],
            radius: 0.35
        }
    );
    let Shape::Cylinder { centre, height, .. } = torso else {
        panic!("{torso:?}");
    };
    assert!((centre[1] - 0.5 * height - 0.204_898).abs() < 1e-5);
    assert!((centre[1] + 0.5 * height - 1.401_633).abs() < 1e-5);
    let Shape::Sphere { centre, .. } = head else {
        panic!("{head:?}");
    };
    assert!((centre[1] - 1.45).abs() < 1e-5);
}

#[test]
fn nothing_near_places_it_and_switches_the_body_off() {
    let world = floor();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    assert!(body.active(), "switched on when made (2.1)");
    let mut around = Around::new(false, None);
    let target = [0.03, 0.0, 0.0];
    let p = body.walk(
        &world,
        &mut around,
        stride(target, [1.8, 0.0, 0.0], 1.8),
        None,
        1.0 / 60.0,
    );
    assert_eq!(p, target);
    assert!(!body.active() && body.placed());
    // Active: 2.5 m; then switched off: 2 m.
    assert_eq!(around.asked[0], (target, ACTIVE_GATHER_RADIUS));
    body.walk(
        &world,
        &mut around,
        stride(target, [0.0; 3], 1.8),
        None,
        1.0 / 60.0,
    );
    assert_eq!(around.asked[1].1, GATHER_RADIUS);
}

#[test]
fn a_successful_try_moves_it_and_switches_the_body_off() {
    let world = floor();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    let mut around = Around::new(true, None);
    let target = [0.03, 0.0, 0.0];
    let p = body.walk(
        &world,
        &mut around,
        stride(target, [1.8, 0.0, 0.0], 1.8),
        None,
        1.0 / 60.0,
    );
    assert!(close(p, target, 1e-3), "{p:?}");
    assert!(!body.active() && body.placed());
    // The test at once and one sub-move's.
    assert_eq!(around.tests, 2);
    // The velocity set before the try is restored (3.3).
    assert!(close(body.velocity(), [1.8, 0.0, 0.0], 1e-6));
}

#[test]
fn the_level_stops_a_try_without_failing_it() {
    let mut b = Builder::default();
    b.floor([-50.0, 50.0], [-50.0, 50.0], 0.0, true);
    b.wall_x(1.0, [0.0, 3.0], [-50.0, 50.0], true);
    let world = b.world();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    let mut around = Around::new(true, None);
    let p = body.walk(
        &world,
        &mut around,
        stride([2.0, 0.0, 0.0], [1.8, 0.0, 0.0], 1.8),
        None,
        0.02,
    );
    assert!(p[0] < 1.0 - 0.3, "held by the wall: {p:?}");
    assert!(body.placed() && !body.active());
}

#[test]
fn a_joined_try_drives_it_along_the_path() {
    let world = floor();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    let mut around = Around::new(true, Some(2));
    let aim = Aim {
        current: [0.0, 0.0, 0.0],
        next: Some([10.0, 0.0, 0.0]),
        points: 2,
    };
    let dt = 0.02;
    let mut p = [0.0; 3];
    for _ in 0..50 {
        let target = [p[0] + 1.8 * dt, 0.0, 0.0];
        p = body.walk(
            &world,
            &mut around,
            stride(target, [1.8, 0.0, 0.0], 1.8),
            Some(aim),
            dt,
        );
        assert!(body.active() && !body.placed());
    }
    // 1 s at 25 m/s² up to 1.8 m/s: about 1.8 − 0.065 m, along +x.
    let v = body.velocity();
    assert!((v[0] - 1.8).abs() < 0.01 && v[2].abs() < 1e-4, "{v:?}");
    assert!(p[0] > 1.6 && p[0] < 1.8 && p[2].abs() < 1e-3, "{p:?}");
    assert!(p[1].abs() < 0.02, "on the floor: {p:?}");
}

#[test]
fn the_drive_aims_from_the_feet_at_the_last_point() {
    let world = floor();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    let mut around = Around::new(true, Some(1));
    let aim = Aim {
        current: [0.0, 0.0, 5.0],
        next: None,
        points: 3,
    };
    for _ in 0..30 {
        body.walk(
            &world,
            &mut around,
            stride([0.0, 0.0, 0.1], [0.0, 0.0, 1.0], 1.0),
            Some(aim),
            0.02,
        );
    }
    let v = body.velocity();
    assert!((v[2] - 1.0).abs() < 0.01 && v[0].abs() < 1e-4, "{v:?}");
}

#[test]
fn a_standing_creature_moves_only_with_an_active_body() {
    let world = floor();
    // Made above the floor, switched on: its standing drive lets it fall.
    let mut body = CreatureBody::new(&stalker(), [0.0, 0.5, 0.0]);
    let mut p = None;
    for _ in 0..60 {
        p = body.stand(&world, None, 0.02);
    }
    let p = p.unwrap();
    assert!(
        p[1].abs() < 0.02 && close(p, [0.0, p[1], 0.0], 1e-4),
        "{p:?}"
    );
    // Placed and switched off: no drive.
    let mut around = Around::new(false, None);
    body.walk(
        &world,
        &mut around,
        stride([0.1, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0),
        None,
        0.02,
    );
    assert_eq!(body.stand(&world, None, 0.02), None);
}

#[test]
fn standing_on_a_path_holds_it_in_place() {
    let world = floor();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    let mut around = Around::new(true, Some(1));
    let aim = Aim {
        current: [0.0, 0.0, 0.0],
        next: Some([10.0, 0.0, 0.0]),
        points: 2,
    };
    for _ in 0..20 {
        body.walk(
            &world,
            &mut around,
            stride([0.04, 0.0, 0.0], [2.0, 0.0, 0.0], 2.0),
            Some(aim),
            0.02,
        );
    }
    assert!(body.velocity()[0] > 1.0);
    // Not "placed": direction 0 on a path of two points; the floor's
    // friction stops it.
    let start = body.position();
    for _ in 0..50 {
        body.stand(&world, Some(aim), 0.02);
    }
    assert!(length(body.velocity()) < 0.01, "{:?}", body.velocity());
    assert!(body.position()[0] > start[0]);
}

#[test]
fn stop_zeroes_the_velocity() {
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    body.body.set_velocity([1.0, 0.0, 0.0]);
    body.stop();
    assert_eq!(body.velocity(), [0.0; 3]);
}

#[test]
fn a_pending_push_widens_the_query_and_steers_the_drive() {
    let world = floor();
    let mut body = CreatureBody::new(&stalker(), [0.0; 3]);
    let mut around = Around::new(false, None);
    body.walk(
        &world,
        &mut around,
        stride([0.0; 3], [0.0; 3], 0.0),
        None,
        0.02,
    );
    assert!(!body.active());
    body.push([0.0, 0.0, 20.0]);
    let mut around = Around::new(true, None);
    let aim = Aim {
        current: [0.0; 3],
        next: Some([10.0, 0.0, 0.0]),
        points: 2,
    };
    body.walk(
        &world,
        &mut around,
        stride([0.02, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0),
        Some(aim),
        0.02,
    );
    assert_eq!(around.asked[0].1, ACTIVE_GATHER_RADIUS);
    // 3.5: the speed 0.1 × |10·1·x̂ + 20·ẑ| and that vector's direction.
    assert!(!body.placed(), "a push makes a successful try drive");
    let s = (10.0f32 * 10.0 + 20.0 * 20.0).sqrt();
    assert!((body.speed_limit - 0.1 * s).abs() < 1e-5);
    assert!(close(body.acceleration, [10.0 / s, 0.0, 20.0 / s], 1e-6));
}
