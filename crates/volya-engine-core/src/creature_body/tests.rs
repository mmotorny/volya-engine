// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The body of a creature on synthetic worlds, against the numbers of
//! character-bodies.md (1.2, 3, 7).

use super::*;
use crate::collision::test_world::Builder;
use volya_engine_formats::ltx;

const STALKER: &[u8] = b"[stalker]\n\
ph_box0_center = 0.0, 0.9, 0.0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.40, 0.6, 0.40\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
material = creatures\\human\n\
[boar]\n\
ph_box0_center = 0.0, 0.6, 0.0\nph_box0_size = 0.55, 0.6, 0.55\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.55, 0.6, 0.55\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 250\n\
actor_restrictor = medium_monster\nph_collision_damage_factor = 0.5\n\
material = creatures\\hoof\n\
[hard]\n\
ph_box0_center = 0, 0, 0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0, 0, 0\nph_box1_size = 0.35, 0.9, 0.35\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
ph_collision_damage_factor = 1.5\nmaterial = creatures\\human\n\
[no_mass]\n\
ph_box0_center = 0, 0, 0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0, 0, 0\nph_box1_size = 0.35, 0.9, 0.35\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nmaterial = creatures\\human\n\
[no_material]\n\
ph_box0_center = 0, 0, 0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0, 0, 0\nph_box1_size = 0.35, 0.9, 0.35\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n";

fn read(name: &str) -> io::Result<CreatureConfig> {
    let config = ltx::parse(STALKER).unwrap();
    CreatureConfig::read(config.section(name).unwrap())
}

fn stalker() -> CreatureConfig {
    read("stalker").unwrap()
}

fn body_at(position: Vec3) -> CreatureBody {
    CreatureBody::new(&stalker(), 0, position)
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
    centres: Vec<Vec3>,
}

impl Around {
    fn new(near: bool, joins_from: Option<u32>) -> Self {
        Self {
            near,
            joins_from,
            tests: 0,
            asked: Vec::new(),
            centres: Vec::new(),
        }
    }
}

impl Surroundings for Around {
    fn any_near(&mut self, centre: Vec3, radius: f32) -> bool {
        self.asked.push((centre, radius));
        self.near
    }

    fn joins(&mut self, step: WorldStep) -> bool {
        self.tests += 1;
        self.centres.push(step.centre);
        self.joins_from.is_some_and(|n| self.tests >= n)
    }
}

/// The world's steps of a frame of `dt` while the body is active
/// ([`CreatureBody::world_step`]), whole steps of `h`.
fn steps(body: &mut CreatureBody, world: &CollisionWorld, dt: f32) {
    for _ in 0..(dt / STEP).round() as u32 {
        body.world_step(world);
    }
}

/// A frame of `dt`: the walk, then the world's steps; the walk's position.
fn walk(
    body: &mut CreatureBody,
    movement: &mut CreatureMovement,
    world: &CollisionWorld,
    around: &mut Around,
    s: Stride,
    aim: Option<&mut Aim>,
    dt: f32,
) -> Vec3 {
    let p = body.walk(movement, around, s, aim, dt);
    steps(body, world, dt);
    p
}

/// A frame of `dt` of a standing creature: its drive, then the world's
/// steps; its position after them when it drove.
fn stand(
    body: &mut CreatureBody,
    movement: &mut CreatureMovement,
    world: &CollisionWorld,
    aim: Option<&mut Aim>,
    dt: f32,
) -> Option<Vec3> {
    body.stand(movement, aim)?;
    steps(body, world, dt);
    Some(body.position())
}

/// A stride from `centre` to `target` at `velocity`, speed `speed`.
fn stride(centre: Vec3, target: Vec3, velocity: Vec3, speed: f32) -> Stride {
    Stride {
        centre,
        target,
        velocity,
        speed,
    }
}

fn path(points: &[Vec3]) -> Aim {
    Aim {
        points: points.to_vec(),
        current: 0,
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
    assert_eq!(s.material, "creatures\\human");
    // 1.2: r from box 0.
    assert!((s.shapes().r - 0.35).abs() < 1e-6);
    let boar = read("boar").unwrap();
    assert_eq!(boar.spacing, Some(SPACING_MEDIUM_MONSTER));
    assert_eq!((boar.mass, boar.crash.damage_factor), (250.0, 0.5));
    assert!((boar.shapes().r - 0.55).abs() < 1e-6);
    assert!(read("hard").is_err(), "a damage factor above 1 is fatal");
    assert!(read("no_mass").is_err());
    assert!(read("no_material").is_err(), "material is required");
}

#[test]
fn finds_its_material_without_regard_to_case() {
    let names = ["default", "Creatures\\Hoof", "creatures\\HUMAN"];
    assert_eq!(stalker().material_index(names).unwrap(), 2);
    assert_eq!(read("boar").unwrap().material_index(names).unwrap(), 1);
    assert!(stalker().material_index(["default"]).is_err());
    let body = CreatureBody::new(&stalker(), 2, [0.0; 3]);
    assert_eq!(body.material(), 2);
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
fn the_shapes_follow_the_stalker_box() {
    // 7: bottom sphere 0 … 0.7 m, torso 0.204898 … 1.401633 m, head
    // sphere centre 1.45 m above the feet (the body centre 0.35 m above
    // them).
    let s = stalker().shapes();
    assert_eq!(s.r, 0.35);
    let (torso_at, torso_half) = s.torso();
    assert!((0.35 + torso_at - torso_half - 0.204_898).abs() < 1e-5);
    assert!((0.35 + torso_at + torso_half - 1.401_633).abs() < 1e-5);
    assert!((0.35 + s.h - 1.45).abs() < 1e-5);
}

#[test]
fn the_spacing_follows_the_section_and_the_kind() {
    // 1.1, 1.2: stalkers 0 with the setting off, monsters 3 unless
    // `actor_restrictor` sets it; the body radius r.
    let s = stalker().spacing(true);
    assert_eq!(
        (s.kind, s.requested, s.radius, s.setting),
        (0, 0, 0.35, false)
    );
    assert_eq!(stalker().spacing(false).kind, 3);
    let boar = read("boar").unwrap().spacing(false);
    assert_eq!((boar.kind, boar.radius, boar.setting), (2, 0.55, true));
}

#[test]
fn nothing_near_places_it_and_switches_the_body_off() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    assert!(body.active(), "switched on when made (2.1)");
    let mut around = Around::new(false, None);
    let centre = [0.01, 0.0, 0.0];
    let target = [0.03, 0.0, 0.0];
    let s = stride(centre, target, [1.8, 0.0, 0.0], 1.8);
    let p = walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        None,
        1.0 / 60.0,
    );
    assert_eq!(p, target);
    assert!(!body.active() && movement.placed);
    // 3.2 item 3: about the query centre; active: 2.5 m; then switched
    // off: 2 m.
    assert_eq!(around.asked[0], (centre, ACTIVE_GATHER_RADIUS));
    let s = stride(target, target, [0.0; 3], 1.8);
    walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        None,
        1.0 / 60.0,
    );
    assert_eq!(around.asked[1].1, GATHER_RADIUS);
}

#[test]
fn a_successful_try_moves_it_and_switches_the_body_off() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    let mut around = Around::new(true, None);
    let target = [0.03, 0.0, 0.0];
    let s = stride([0.0; 3], target, [1.8, 0.0, 0.0], 1.8);
    let p = walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        None,
        1.0 / 60.0,
    );
    assert!(close(p, target, 1e-6), "{p:?}");
    assert!(!body.active() && movement.placed);
    // The test at once and one sub-move's.
    assert_eq!(around.tests, 2);
    // The velocity set before the try is restored (3.3).
    assert!(close(body.velocity(), [1.8, 0.0, 0.0], 1e-6));
}

#[test]
fn a_try_passes_through_the_level() {
    // 3.3: no pass with the level, gravity off, none of the common step:
    // the sub-moves go through a wall and leave it where the walk leads.
    let mut b = Builder::default();
    b.floor([-50.0, 50.0], [-50.0, 50.0], 0.0, true);
    b.wall_x(1.0, [0.0, 3.0], [-50.0, 50.0], true);
    let world = b.world();
    let mut body = body_at([0.0, 0.5, 0.0]);
    let mut movement = CreatureMovement::default();
    let mut around = Around::new(true, None);
    let target = [2.0, 0.5, 0.0];
    let s = stride([0.0, 0.5, 0.0], target, [1.8, 0.0, 0.0], 1.8);
    let p = walk(&mut body, &mut movement, &world, &mut around, s, None, 0.02);
    assert!(close(p, target, 1e-5), "{p:?}");
    assert!(movement.placed && !body.active());
    // 2 m in sub-moves of r = 0.35: five, then 0.25 m; a joining test at
    // once and before each.
    assert_eq!(around.tests, 7);
    let feet = |c: Vec3| c[0];
    assert!((feet(around.centres[2]) - 0.35).abs() < 1e-5);
}

#[test]
fn a_joined_try_drives_it_along_the_path() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    let mut around = Around::new(true, Some(2));
    let mut aim = path(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
    let dt = 0.02;
    let mut p = [0.0; 3];
    for _ in 0..50 {
        let target = [p[0] + 1.8 * dt, 0.0, 0.0];
        let s = stride(p, target, [1.8, 0.0, 0.0], 1.8);
        walk(
            &mut body,
            &mut movement,
            &world,
            &mut around,
            s,
            Some(&mut aim),
            dt,
        );
        p = body.position();
        assert!(body.active() && !movement.placed);
    }
    // 1 s at 25 m/s² up to 1.8 m/s: about 1.8 − 0.065 m, along +x.
    let v = body.velocity();
    assert!((v[0] - 1.8).abs() < 0.01 && v[2].abs() < 1e-4, "{v:?}");
    assert!(p[0] > 1.6 && p[0] < 1.8 && p[2].abs() < 1e-3, "{p:?}");
    assert!(p[1].abs() < 0.02, "on the floor: {p:?}");
    // The search keeps the travel point on the path and its index.
    assert_eq!((aim.current, movement.index), (0, 0));
    let travel = movement.travel.unwrap();
    assert!(travel[2].abs() < 1e-6 && travel[0] > 1.0);
}

#[test]
fn placed_the_drive_aims_from_the_feet_at_the_last_point() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    let mut around = Around::new(true, Some(1));
    let mut aim = Aim {
        points: vec![[0.0, 0.0, -5.0], [3.0, 0.0, 0.0], [0.0, 0.0, 5.0]],
        current: 2,
    };
    let s = stride([0.0; 3], [0.0, 0.0, 0.1], [0.0, 0.0, 1.0], 1.0);
    walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        Some(&mut aim),
        0.02,
    );
    // 3.4: placed (as made): toward the last point from the feet; the
    // feet kept as the travel point and the current point as the index.
    assert!(close(body.acceleration, [0.0, 0.0, 1.0], 1e-6));
    assert_eq!((movement.travel, movement.index), (Some([0.0; 3]), 2));
    assert!(!movement.placed);
}

#[test]
fn placed_the_drive_aims_along_the_current_segment() {
    let world = floor();
    let mut body = body_at([5.0, 0.0, 5.0]);
    let mut movement = CreatureMovement::default();
    let mut aim = path(&[[0.0, 0.0, 0.0], [3.0, 1.0, 4.0]]);
    stand(&mut body, &mut movement, &world, Some(&mut aim), 0.02);
    assert!(close(body.acceleration, [0.6, 0.0, 0.8], 1e-6));
    assert_eq!(body.speed_limit, 0.0, "standing: speed 0");
}

#[test]
fn not_placed_a_path_of_one_point_gives_no_direction() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement {
        placed: false,
        ..CreatureMovement::default()
    };
    let mut around = Around::new(true, Some(1));
    let mut aim = path(&[[4.0, 0.0, 0.0]]);
    let s = stride([0.0; 3], [0.02, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0);
    walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        Some(&mut aim),
        0.02,
    );
    assert_eq!((body.acceleration, body.speed_limit), ([0.0; 3], 0.0));
    assert_eq!(movement.travel, Some([4.0, 0.0, 0.0]));
}

#[test]
fn without_path_points_no_direction() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    let mut aim = path(&[]);
    stand(&mut body, &mut movement, &world, Some(&mut aim), 0.02);
    assert_eq!((body.acceleration, body.speed_limit), ([0.0; 3], 0.0));
}

#[test]
fn the_search_finds_the_foot_on_the_nearest_segment() {
    let points = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]];
    // Beside the first segment.
    let t = travel_point([1.0, 0.0, 0.5], &points, 0, 10.0);
    assert_eq!(
        (t.point, t.index, t.kind, t.direction),
        ([1.0, 0.0, 0.0], 0, TravelKind::Segment, [1.0, 0.0, 0.0])
    );
    // Beside the second, nearer than the first's end.
    let t = travel_point([3.5, 0.0, 3.0], &points, 0, 10.0);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([4.0, 0.0, 3.0], 1, TravelKind::Segment)
    );
    // Outside the corner, beyond the first and before the second: the
    // corner point.
    let t = travel_point([5.0, 0.0, -1.0], &points, 0, 10.0);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([4.0, 0.0, 0.0], 1, TravelKind::Point)
    );
}

#[test]
fn the_search_from_a_kept_index_looks_back_downward() {
    let points = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [8.0, 0.0, 0.0],
        [12.0, 0.0, 0.0],
    ];
    // Kept index 3 (the last point): upward examines nothing and falls
    // back; downward finds the foot on segment 1 – 2.
    let t = travel_point([5.0, 0.0, 1.0], &points, 3, 100.0);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([5.0, 0.0, 0.0], 1, TravelKind::Segment)
    );
}

#[test]
fn the_search_beyond_the_reach_searches_the_whole_path() {
    let points = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [8.0, 0.0, 0.0]];
    // From index 1 within a reach of 0.5: the upward search stops at point
    // 1, 1.41 m away, past the reach; the whole path finds the foot on
    // segment 0, 1 m away, and point 1 again, which isn't nearer.
    let t = travel_point([3.0, 0.0, 1.0], &points, 1, 0.5);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([3.0, 0.0, 0.0], 0, TravelKind::Segment)
    );
    // Kept index past the path: always the whole path.
    let t = travel_point([6.0, 0.0, -1.0], &points, 7, 100.0);
    assert_eq!((t.point, t.index), ([6.0, 0.0, 0.0], 1));
}

#[test]
fn the_search_past_the_end_falls_back_to_the_last_point() {
    let points = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0]];
    let t = travel_point([6.0, 0.0, 0.0], &points, 0, 100.0);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([4.0, 0.0, 0.0], 1, TravelKind::Point)
    );
    assert_eq!(t.direction, [1.0, 0.0, 0.0], "the last segment examined");
}

#[test]
fn a_fallback_sets_the_best_distance() {
    let points = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [8.0, 0.0, 0.0],
        [12.0, 0.0, 0.0],
    ];
    // Kept index 3: upward examines nothing and falls back to point 3,
    // 14 m away; downward, before every segment, finds no candidate and
    // ends at point 1, but its fallback doesn't occur; 14 m is within the
    // reach, so the whole path isn't searched.
    let q = [-2.0, 0.0, 0.0];
    let t = travel_point(q, &points, 3, 100.0);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([12.0, 0.0, 0.0], 3, TravelKind::Point)
    );
    // Beyond the reach: the whole path finds point 0, 2 m away.
    let t = travel_point(q, &points, 3, 10.0);
    assert_eq!((t.point, t.index), ([0.0; 3], 0));
}

#[test]
fn a_downward_candidate_must_be_nearer_than_the_upward_fallback() {
    // Kept index 2, the last point: upward falls back to point 2, 1 m
    // from q; downward's foot on segment 1 – 2 is that same point, not
    // nearer, so it isn't taken.
    let points = [[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [4.0, 0.0, 4.0]];
    let q = [4.0, 0.0, 5.0];
    let t = travel_point(q, &points, 2, 100.0);
    assert_eq!(
        (t.point, t.index, t.kind),
        ([4.0, 0.0, 4.0], 2, TravelKind::Point)
    );
}

#[test]
fn the_first_drive_keeps_the_feet_unless_it_has_no_path_points() {
    let world = floor();
    // Made "placed", the kept travel point unset: the first drive takes
    // the "placed" branch.
    let mut body = body_at([1.0, 0.0, 1.0]);
    let feet = body.position();
    let mut movement = CreatureMovement::default();
    assert!(movement.placed && movement.travel.is_none());
    let mut aim = path(&[[0.0; 3], [8.0, 0.0, 0.0]]);
    stand(&mut body, &mut movement, &world, Some(&mut aim), 0.02);
    assert_eq!(movement.travel, Some(feet));
    assert!(!movement.placed);
    // A first drive without path points clears "placed" and leaves the
    // point unset; the next drive's search then covers the whole path
    // (our choice for the unestablished reach).
    let mut body = body_at([5.0, 0.0, 1.0]);
    let mut movement = CreatureMovement::default();
    stand(&mut body, &mut movement, &world, Some(&mut path(&[])), 0.02);
    assert!(!movement.placed && movement.travel.is_none());
    let mut aim = Aim {
        points: vec![[0.0; 3], [4.0, 0.0, 0.0], [8.0, 0.0, 0.0]],
        current: 0,
    };
    stand(&mut body, &mut movement, &world, Some(&mut aim), 0.02);
    let travel = movement.travel.unwrap();
    assert_eq!((aim.current, movement.index), (1, 1));
    assert!(
        (travel[0] - 5.0).abs() < 0.05 && travel[2].abs() < 1e-6,
        "{travel:?}"
    );
}

#[test]
fn the_direction_by_kind() {
    let points = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]];
    let r = 0.35;
    // Inside a segment, 1 m off it (L > r): T + 0.5·ŵ.
    let q = [1.0, 0.0, 1.0];
    let t = travel_point(q, &points, 0, 10.0);
    let d = direction_by_kind(q, &t, &points, r);
    let expected = normalize([1.0, 0.0, -0.5]).unwrap();
    assert!(close(d, expected, 1e-6), "{d:?}");
    // On the path (L < 1e-5): the tangent.
    let t = travel_point([1.0, 0.0, 0.0], &points, 0, 10.0);
    let d = direction_by_kind([1.0, 0.0, 0.0], &t, &points, r);
    assert!(close(d, [1.0, 0.0, 0.0], 1e-6));
    // At the last point: toward it.
    let q = [4.0, 0.0, 6.0];
    let t = travel_point(q, &points, 0, 10.0);
    assert_eq!((t.index, t.kind), (2, TravelKind::Point));
    let d = direction_by_kind(q, &t, &points, r);
    assert!(close(d, [0.0, 0.0, -1.0], 1e-6), "{d:?}");
    // At a corner: m = (ŵ.z, 0, −ŵ.x) turned toward T, plus κ·ŵ.
    let q = [5.0, 0.0, -1.0];
    let t = travel_point(q, &points, 0, 10.0);
    let w = normalize([-1.0, 0.0, 1.0]).unwrap();
    let mut m = normalize([w[2], 0.0, -w[0]]).unwrap();
    if dot(m, [0.0, 0.0, 1.0]) < 0.0 {
        m = scale(m, -1.0);
    }
    let expected = normalize(add(m, scale(w, 0.5))).unwrap();
    let d = direction_by_kind(q, &t, &points, r);
    assert!(close(d, expected, 1e-6), "{d:?} {expected:?}");
    // Near (L ≤ r): κ = 0.5·L.
    let q = [1.0, 0.0, 0.2];
    let t = travel_point(q, &points, 0, 10.0);
    let d = direction_by_kind(q, &t, &points, r);
    let expected = normalize([1.0, 0.0, -0.1]).unwrap();
    assert!(close(d, expected, 1e-6), "{d:?}");
}

#[test]
fn a_vertical_segment_takes_the_next_one_as_tangent() {
    let points = [[0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 2.0, 3.0]];
    let travel = TravelPoint {
        point: [0.0, 1.0, 0.0],
        index: 0,
        kind: TravelKind::Segment,
        direction: [0.0, 1.0, 0.0],
    };
    let d = direction_by_kind([0.0, 1.0, 0.0], &travel, &points, 0.35);
    assert!(close(d, [0.0, 0.0, 1.0], 1e-6), "{d:?}");
}

#[test]
fn not_placed_the_drive_follows_the_search_and_sets_the_current_point() {
    let world = floor();
    let mut body = body_at([5.0, 0.0, 1.0]);
    let mut movement = CreatureMovement {
        placed: false,
        travel: Some([5.0, 0.0, 0.0]),
        index: 0,
        push: None,
    };
    let mut around = Around::new(true, Some(1));
    let mut aim = path(&[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [8.0, 0.0, 0.0]]);
    let s = stride([5.0, 0.0, 1.0], [5.03, 0.0, 1.0], [1.5, 0.0, 0.0], 1.5);
    walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        Some(&mut aim),
        0.02,
    );
    // The foot (5, 0, 0) on segment 1: the current point 1; the direction
    // x̂ + 0.5·(−ẑ), made unit.
    assert_eq!((aim.current, movement.index), (1, 1));
    assert_eq!(movement.travel, Some([5.0, 0.0, 0.0]));
    let expected = normalize([1.0, 0.0, -0.5]).unwrap();
    assert!(close(body.acceleration, expected, 1e-6));
    assert_eq!(body.speed_limit, 1.5);
}

#[test]
fn a_standing_creature_moves_only_with_an_active_body() {
    let world = floor();
    // Made above the floor, switched on: its standing drive lets it fall.
    let mut body = body_at([0.0, 0.5, 0.0]);
    let mut movement = CreatureMovement::default();
    let mut p = None;
    for _ in 0..60 {
        p = stand(&mut body, &mut movement, &world, None, 0.02);
    }
    let p = p.unwrap();
    assert!(
        p[1].abs() < 0.02 && close(p, [0.0, p[1], 0.0], 1e-4),
        "{p:?}"
    );
    // Placed and switched off: no drive.
    let mut around = Around::new(false, None);
    let s = stride(p, [0.1, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0);
    walk(&mut body, &mut movement, &world, &mut around, s, None, 0.02);
    assert_eq!(stand(&mut body, &mut movement, &world, None, 0.02), None);
}

#[test]
fn standing_on_a_path_holds_it_in_place() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    let mut around = Around::new(true, Some(1));
    let mut aim = path(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]);
    for _ in 0..20 {
        let p = body.position();
        let s = stride(p, add(p, [0.04, 0.0, 0.0]), [2.0, 0.0, 0.0], 2.0);
        walk(
            &mut body,
            &mut movement,
            &world,
            &mut around,
            s,
            Some(&mut aim),
            0.02,
        );
    }
    assert!(body.velocity()[0] > 1.0);
    // Not "placed": direction 0 (the search still runs); the floor's
    // friction stops it.
    let start = body.position();
    for _ in 0..50 {
        stand(&mut body, &mut movement, &world, Some(&mut aim), 0.02);
        assert_eq!(body.acceleration, [0.0; 3]);
    }
    assert!(length(body.velocity()) < 0.01, "{:?}", body.velocity());
    assert!(body.position()[0] > start[0]);
}

#[test]
fn stop_zeroes_the_velocity() {
    let mut body = body_at([0.0; 3]);
    body.body.set_velocity([1.0, 0.0, 0.0]);
    body.stop();
    assert_eq!(body.velocity(), [0.0; 3]);
}

#[test]
fn a_pending_push_widens_the_query_and_steers_the_drive() {
    let world = floor();
    let mut body = body_at([0.0; 3]);
    let mut movement = CreatureMovement::default();
    let mut around = Around::new(false, None);
    let s = stride([0.0; 3], [0.0; 3], [0.0; 3], 0.0);
    walk(&mut body, &mut movement, &world, &mut around, s, None, 0.02);
    assert!(!body.active() && movement.placed);
    movement.push = Some([0.0, 0.0, 20.0]);
    let mut around = Around::new(true, None);
    let mut aim = path(&[[0.0; 3], [10.0, 0.0, 0.0]]);
    let s = stride([0.0; 3], [0.02, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0);
    walk(
        &mut body,
        &mut movement,
        &world,
        &mut around,
        s,
        Some(&mut aim),
        0.02,
    );
    assert_eq!(around.asked[0].1, ACTIVE_GATHER_RADIUS);
    // 3.5: the speed 0.1 × |10·1·x̂ + 20·ẑ| and that vector's direction.
    assert!(!movement.placed, "a push makes a successful try drive");
    assert_eq!(movement.push, None);
    let s = (10.0f32 * 10.0 + 20.0 * 20.0).sqrt();
    assert!((body.speed_limit - 0.1 * s).abs() < 1e-5);
    assert!(close(body.acceleration, [10.0 / s, 0.0, 20.0 / s], 1e-6));
}
