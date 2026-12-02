// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/bullet-flight.md on synthetic bullets, meshes and objects.

use super::*;
use crate::collision::{Cform, CformTriangle, GameMaterial};
use crate::weapons::firing::FIRE_WOUND;
use volya_engine_formats::ltx;

/// The shipped values of section 1.3.
const SETTINGS: FlightSettings = FlightSettings {
    time_step: 33,
    gravity: 9.81,
    air_resistance: 0.4,
    min_speed: 3.0,
    hit_probability_max_dist: 10.0,
};

const PLAYER: u16 = 0;
const STALKER: u16 = 7;
const WEAPON: u16 = 20;

fn bullet(speed: f32, distance: f32) -> Bullet {
    Bullet {
        origin: [0.0, 0.0, 0.0],
        direction: [1.0, 0.0, 0.0],
        speed,
        power: 0.5,
        impulse: 50.0,
        distance,
        hit_type: FIRE_WOUND,
        k_pierce: 1.0,
        k_ap: 0.0,
        air_resistance: 0.4,
        wm_size: 0.05,
        tracer: false,
        tracer_color: 0,
        explosive: false,
        ricochets: true,
        hit: true,
        holder: PLAYER,
        weapon: WEAPON,
        aimed: false,
        material: crate::weapons::impacts::BULLET_MATERIAL,
    }
}

/// An object of the test world: its target and its elements as spheres
/// (centre, radius, bone, material).
#[derive(Clone)]
struct Object {
    target: Target,
    spheres: Vec<([f32; 3], f32, u16, u32)>,
}

/// A synthetic world: an optional mesh, objects, the pre-test's values and
/// an impact response that stops the bullet at a contact with material
/// `stop`, sets the ricochet mark at `ricochet`, and otherwise leaves it.
#[derive(Default)]
struct World {
    level: Option<CollisionWorld>,
    objects: Vec<Object>,
    factor: f32,
    weapon: Option<f32>,
    player: f32,
    stop: Option<u32>,
    ricochet: Option<u32>,
    responses: usize,
}

fn enters(o: Vec3, d: Vec3, c: [f32; 3], r: f32) -> Option<f32> {
    let to = sub(c, o);
    if dot(to, to) <= r * r {
        return None;
    }
    let along = dot(to, d);
    let disc = along * along - (dot(to, to) - r * r);
    (disc >= 0.0 && along >= 0.0).then(|| along - disc.sqrt())
}

impl FlightWorld for World {
    fn level(&self) -> Option<&CollisionWorld> {
        self.level.as_ref()
    }

    fn targets(&self, _: Vec3, _: Vec3, _: f32, out: &mut Vec<Target>) {
        out.extend(self.objects.iter().map(|o| o.target));
    }

    fn elements(&self, target: &Target, o: Vec3, d: Vec3, s: f32, out: &mut Vec<ElementHit>) {
        for &(c, r, bone, material) in &self.objects[target.key].spheres {
            if let Some(t) = enters(o, d, c, r).filter(|&t| t <= s) {
                out.push(ElementHit {
                    distance: t,
                    bone,
                    centre: c,
                    material,
                });
            }
        }
    }

    fn holder_factor(&self, _: u16) -> f32 {
        self.factor
    }

    fn weapon_hit_probability(&self, _: u16) -> Option<f32> {
        self.weapon
    }

    fn player_hit_probability(&self) -> f32 {
        self.player
    }

    fn respond(&mut self, contact: &Contact, bullet: &mut FlyingBullet) -> Response {
        self.responses += 1;
        if Some(contact.material) == self.stop {
            bullet.speed = 0.0;
        }
        if Some(contact.material) == self.ricochet {
            bullet.ricochet = true;
            bullet.position = contact.point;
            bullet.direction = [-1.0, 0.0, 0.0];
        }
        Response {
            power: self.responses as f32,
            ..Response::default()
        }
    }
}

/// Steps `b` alone until it ends: the bullet before each step.
fn fly(b: Bullet, world: &mut World) -> Vec<FlyingBullet> {
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(b, 0);
    let random = Shared::default();
    let mut before = Vec::new();
    // From frame 2 on, one full step a frame (2.2 step 2).
    for frame in 2.. {
        f.hand_over();
        let Some(b) = f.bullets().first() else {
            break;
        };
        before.push(b.clone());
        // One step a frame.
        f.update(33, frame, world, &random);
        assert!(frame < 1000);
    }
    before
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn settings_are_read_from_the_bullet_manager() {
    let system = ltx::parse(
        b"[bullet_manager]\ntime_step = 33\ngravity_const = 9.81\nair_resistance_k = 0.4\n\
          min_bullet_speed = 3.0\nhit_probability_max_dist = 10\n",
    )
    .unwrap();
    assert_eq!(FlightSettings::read(&system).unwrap(), SETTINGS);
    assert_eq!(SETTINGS.dt(), 0.033);
    let missing = ltx::parse(b"[bullet_manager]\ntime_step = 33\n").unwrap();
    assert!(FlightSettings::read(&missing).is_err());
}

#[test]
fn a_new_bullet_starts_from_what_was_handed() {
    let mut b = bullet(900.0, 1000.0);
    b.direction = [0.0, 3.0, 4.0];
    b.aimed = true;
    let f = FlyingBullet::new(b.clone(), 12);
    assert_eq!(f.direction, [0.0, 0.6, 0.8]);
    assert_eq!((f.position, f.speed, f.flown), (b.origin, 900.0, 0.0));
    assert_eq!((f.fired_frame, f.greatest()), (12, 1000.0));
    assert!(!f.ricochet && !f.stepped && !f.ended && f.made.aimed);
}

/// Section 8's `wpn_ak74` with `ammo_5.45x39_fmj`.
#[test]
fn an_ak74_bullet_flies_45_steps() {
    let steps = fly(bullet(900.0, 1000.0), &mut World::default());
    assert_eq!(steps.len(), 45);
    let first = &steps[1];
    assert!(close(first.position[0], 29.7, 1e-3), "{first:?}");
    assert!(close(first.speed, 888.12, 0.01), "{first:?}");
    assert!(close(steps[44].speed, 501.68, 0.01), "{:?}", steps[44]);
}

#[test]
fn the_last_step_ends_at_the_greatest_distance() {
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(900.0, 1000.0), 0);
    let random = Shared::default();
    let mut world = World::default();
    for frame in 2..=45 {
        f.update(33, frame, &mut world, &random);
    }
    // The 45th step.
    f.update(33, 46, &mut world, &random);
    let b = &f.bullets()[0];
    assert!(b.ended);
    assert!(b.flown >= 1000.0);
    assert!(close(b.position[0], 999.945, 2e-3), "{b:?}");
    assert!(close(b.position[1], -8.550, 2e-3), "{b:?}");
    f.hand_over();
    assert!(f.bullets().is_empty());
}

#[test]
fn a_pistol_bullet_and_buckshot_pellets() {
    // `wpn_pm`: the sixth step ends it 0.115 m below the line.
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(300.0, 50.0), 0);
    let (random, mut world) = (Shared::default(), World::default());
    for frame in 2..=6 {
        f.update(33, frame, &mut world, &random);
        assert!(!f.bullets()[0].ended, "frame {frame}");
    }
    f.update(33, 7, &mut world, &random);
    let b = &f.bullets()[0];
    assert!(b.ended && close(b.flown, 50.0, 1e-3), "{b:?}");
    assert!(close(b.position[1], -0.115, 1e-3), "{b:?}");
    // `wpn_bm16` with `ammo_12x70_buck`: 0.75 × 50 = 37.5 m, four steps.
    assert_eq!(fly(bullet(340.0, 37.5), &mut World::default()).len(), 4);
}

#[test]
fn steps_follow_the_global_timer() {
    // Section 2.2's example: 16 ms frames give n = 0, 0, 1, 0, 1.
    let mut f = BulletFlight::new(SETTINGS);
    let random = Shared::default();
    let mut world = World::default();
    f.fire(bullet(10.0, 1000.0), 0);
    let mut flown = Vec::new();
    for frame in 1..=5 {
        f.update(16, frame, &mut world, &random);
        flown.push(f.bullets()[0].flown);
    }
    let steps: Vec<_> = flown
        .iter()
        .map(|&d| (d / (10.0 * 0.033 * 0.98)).floor() as u32)
        .collect();
    assert_eq!(steps, [0, 0, 1, 1, 2]);
}

#[test]
fn a_new_bullet_steps_once_in_its_frame_and_that_step_is_taken_back() {
    let random = Shared::default();
    let mut world = World::default();
    let count = |f: &BulletFlight| (f.bullets()[0].flown / 0.32).round() as u32;
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(10.0, 1000.0), 5);
    // In its frame: one step, whatever the frame time.
    f.update(0, 5, &mut world, &random);
    assert_eq!(count(&f), 1);
    assert!(f.bullets()[0].stepped);
    // The next frame: n = 3, one taken back.
    f.update(99, 6, &mut world, &random);
    assert_eq!(count(&f), 3);
    // Then the full n.
    f.update(99, 7, &mut world, &random);
    assert_eq!(count(&f), 6);
    // When the next frame's n is 0 nothing is taken back.
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(10.0, 1000.0), 5);
    f.update(10, 5, &mut world, &random);
    f.update(10, 6, &mut world, &random);
    assert_eq!(count(&f), 1);
    f.update(66, 7, &mut world, &random);
    assert_eq!(count(&f), 3);
}

/// A mesh of walls across +x at each of `walls` (x, material id), facing
/// −x, in a box from −100 to 100 (y from −10).
fn walls(walls: &[(f32, u32)], factors: &[(u32, f32)]) -> CollisionWorld {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for &(x, m) in walls {
        let base = vertices.len() as u32;
        // The diagonal passes off the x axis.
        vertices.extend([
            [x, -5.0, 5.0],
            [x, 7.0, 5.0],
            [x, 7.0, -5.0],
            [x, -5.0, -5.0],
        ]);
        for v in [[0, 1, 2], [0, 2, 3]] {
            triangles.push(CformTriangle {
                vertices: v.map(|k| base + k),
                attributes: m,
            });
        }
    }
    let materials = (0..4)
        .map(|id| GameMaterial {
            id,
            factors: [
                factors.iter().find(|f| f.0 == id).map_or(0.0, |f| f.1),
                1.0,
                0.0,
                0.0,
            ],
            ..GameMaterial::default()
        })
        .collect();
    let cform = Cform {
        bbox_min: [-100.0, -10.0, -100.0],
        bbox_max: [100.0, 10.0, 100.0],
        vertices,
        triangles,
    };
    CollisionWorld::new(cform, materials).unwrap()
}

#[test]
fn level_contacts_are_recorded_and_the_bullet_moves_to_the_last() {
    let mut world = World {
        level: Some(walls(&[(1.0, 1), (2.0, 3), (50.0, 1)], &[])),
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    let random = Shared::default();
    f.update(0, 0, &mut world, &random);
    // 3.3: up to the last contact, the wall at x = 2.
    let b = f.bullets()[0].clone();
    assert!(
        close(b.position[0], 2.0, 1e-5) && close(b.flown, 2.0, 1e-5),
        "{b:?}"
    );
    assert_eq!(world.responses, 2);
    // Recorded nearest first, handed over at the next hand-over.
    let contacts = f.hand_over();
    assert_eq!(contacts.len(), 2);
    let c = &contacts[0];
    assert_eq!(c.struck, Struck::Triangle(1));
    assert_eq!((c.material, contacts[1].material), (1, 3));
    assert!(close(c.point[0], 1.0, 1e-5));
    assert!(close(contacts[1].point[0], 2.0, 1e-5));
    assert_eq!(c.bullet.position, [0.0; 3]);
    assert!(f.hand_over().is_empty());
}

#[test]
fn an_ignored_last_contact_moves_the_whole_step() {
    // 5.2: the wall at x = 2 has factor 0 = 1.
    let mut world = World {
        level: Some(walls(&[(1.0, 1), (2.0, 2)], &[(2, 1.0)])),
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    f.update(0, 0, &mut world, &Shared::default());
    assert!(close(f.bullets()[0].flown, 3.3, 1e-4));
    assert_eq!(f.hand_over().len(), 1);
    assert_eq!(world.responses, 1);
}

#[test]
fn a_stopped_bullet_takes_no_further_contact_and_ends() {
    let mut world = World {
        level: Some(walls(&[(1.0, 3), (2.0, 1)], &[])),
        stop: Some(3),
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    f.update(0, 0, &mut world, &Shared::default());
    assert_eq!(world.responses, 1);
    assert!(f.bullets()[0].ended);
    assert_eq!(f.hand_over().len(), 1);
    assert!(f.bullets().is_empty());
}

#[test]
fn a_ricochet_ends_the_step_where_the_response_left_the_bullet() {
    let mut world = World {
        level: Some(walls(&[(1.0, 3), (2.0, 1)], &[])),
        ricochet: Some(3),
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    f.update(0, 0, &mut world, &Shared::default());
    let b = &f.bullets()[0];
    assert_eq!(world.responses, 1);
    assert!(b.ricochet && b.stepped && !b.ended);
    assert_eq!(b.position, [1.0, 0.0, 0.0]);
    assert_eq!(b.direction, [-1.0, 0.0, 0.0]);
    // No growth, no air resistance or gravity.
    assert_eq!((b.flown, b.speed), (0.0, 100.0));
}

#[test]
fn the_level_box_ends_bullets_except_above_it() {
    let level = || Some(walls(&[(90.0, 1)], &[]));
    let mut down = bullet(100.0, 1000.0);
    down.origin = [0.0, -9.0, 0.0];
    down.direction = [0.0, -1.0, 0.0];
    let mut up = down.clone();
    up.origin = [0.0, 9.0, 0.0];
    up.direction = [0.0, 1.0, 0.0];
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(down, 0);
    f.fire(up, 0);
    let mut world = World {
        level: level(),
        ..World::default()
    };
    f.update(0, 0, &mut world, &Shared::default());
    assert!(f.bullets()[0].ended);
    assert!(!f.bullets()[1].ended);
}

#[test]
fn a_bullet_below_the_least_speed_ends() {
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(3.01, 1000.0), 0);
    f.update(0, 0, &mut World::default(), &Shared::default());
    assert!(f.bullets()[0].ended);
}

fn object(id: u16, key: usize, living: Option<Living>, x: f32) -> Object {
    Object {
        target: Target {
            id,
            key,
            living: living.map(|l| (l, [x, 0.0, 0.0, 1.0])),
        },
        spheres: vec![([x, 0.0, 0.0], 0.3, 4, 2)],
    }
}

#[test]
fn objects_make_contacts_at_their_elements() {
    let mut world = World {
        objects: vec![object(30, 0, None, 2.0)],
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    f.update(0, 0, &mut world, &Shared::default());
    let contacts = f.hand_over();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].struck, Struck::Object { id: 30, bone: 4 });
    assert_eq!(contacts[0].material, 2);
    assert!(close(contacts[0].point[0], 1.7, 1e-5));
    assert!(close(f.bullets()[0].flown, 1.7, 1e-5));
    // What the impact response needs and returned is kept.
    assert!(close(contacts[0].distance, 1.7, 1e-5));
    assert_eq!(contacts[0].centre, Some([2.0, 0.0, 0.0]));
    assert_eq!(contacts[0].response.power, 1.0);
}

#[test]
fn the_shooter_is_passed_within_three_metres() {
    let mut world = World {
        objects: vec![object(PLAYER, 0, Some(Living::Player), 2.0)],
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    let random = Shared::default();
    f.update(0, 0, &mut world, &random);
    assert!(f.hand_over().is_empty());
    // Beyond 3 m its own bullet tests it as any object, with no whine.
    let mut late = bullet(100.0, 1000.0);
    late.origin = [-1.0, 0.0, 0.0];
    let mut b = FlyingBullet::new(late, 0);
    b.flown = 3.0;
    f.bullets = vec![b];
    f.update(0, 0, &mut world, &random);
    assert_eq!(f.hand_over().len(), 1);
    assert!(f.take_whines().is_empty());
}

#[test]
fn a_living_stalker_requests_a_whine_and_passes() {
    let mut world = World {
        objects: vec![object(STALKER, 0, Some(Living::Stalker), 2.0)],
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    let random = Shared::default();
    f.update(0, 0, &mut world, &random);
    assert_eq!(random.get().state, 1, "no draw");
    let whines = f.take_whines();
    assert_eq!(whines.len(), 1);
    assert!(close(whines[0].point[0], 1.0, 1e-5));
    assert_eq!((whines[0].holder, whines[0].hit_type), (PLAYER, FIRE_WOUND));
    assert_eq!(f.hand_over().len(), 1);
    // A sphere the line misses: skipped, no whine.
    world.objects[0].target.living = Some((Living::Stalker, [2.0, 3.0, 0.0, 1.0]));
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    f.update(0, 0, &mut world, &random);
    assert!(f.take_whines().is_empty());
    assert!(f.hand_over().is_empty());
}

#[test]
fn the_sphere_distance() {
    let o = [0.0; 3];
    let d = [1.0, 0.0, 0.0];
    assert_eq!(sphere_distance(o, d, [5.0, 0.0, 0.0, 1.0], 10.0), Some(4.0));
    // At most s.
    assert_eq!(sphere_distance(o, d, [5.0, 0.0, 0.0, 1.0], 3.0), Some(3.0));
    // From inside: where it leaves.
    assert_eq!(sphere_distance(o, d, [0.5, 0.0, 0.0, 1.0], 10.0), Some(1.5));
    // Behind, or missed.
    assert_eq!(sphere_distance(o, d, [-5.0, 0.0, 0.0, 1.0], 10.0), None);
    assert_eq!(sphere_distance(o, d, [5.0, 2.0, 0.0, 1.0], 10.0), None);
}

/// A stalker's bullet (holder 7) at the player, with the generator at
/// `state`.
fn at_player(weapon: Option<f32>, flown: f32, state: u32) -> (usize, usize) {
    let mut world = World {
        objects: vec![object(PLAYER, 0, Some(Living::Player), 6.0)],
        factor: 1.0,
        weapon,
        player: 0.5,
        ..World::default()
    };
    let mut b = bullet(1000.0, 1000.0);
    b.holder = STALKER;
    let mut fb = FlyingBullet::new(b, 0);
    fb.flown = flown;
    let mut f = BulletFlight::new(SETTINGS);
    f.bullets = vec![fb];
    f.update(0, 0, &mut world, &Shared::new(state));
    (f.hand_over().len(), f.take_whines().len())
}

/// The state whose next draw is `g`.
fn drawing(g: u32) -> u32 {
    (0..=u32::MAX)
        .find(|&s| {
            let n = s.wrapping_mul(214_013).wrapping_add(2_531_011);
            (n >> 16) & 0x7FFF == g
        })
        .unwrap()
}

#[test]
fn the_player_is_reached_by_the_hit_probability() {
    // Section 4.4's example: d = 5 at flown 0, p = 0.2: threshold 0.6.
    let low = drawing((0.59 * 32767.0) as u32);
    let high = drawing((0.61 * 32767.0) as u32);
    assert_eq!(at_player(Some(0.2), 0.0, low), (1, 0));
    assert_eq!(at_player(Some(0.2), 0.0, high), (0, 1));
    // From 10 m on the threshold is p.
    let below = drawing((0.19 * 32767.0) as u32);
    let above = drawing((0.21 * 32767.0) as u32);
    assert_eq!(at_player(Some(0.2), 10.0, below), (1, 0));
    assert_eq!(at_player(Some(0.2), 10.0, above), (0, 1));
    // No weapon: the player's hit probability, k = 1.
    let (b, a) = (
        drawing((0.49 * 32767.0) as u32),
        drawing((0.51 * 32767.0) as u32),
    );
    assert_eq!(at_player(None, 0.0, b), (1, 0));
    assert_eq!(at_player(None, 0.0, a), (0, 1));
}

#[test]
fn a_player_whose_elements_the_ray_misses_is_skipped_with_a_whine() {
    let mut world = World {
        objects: vec![object(PLAYER, 0, Some(Living::Player), 6.0)],
        factor: 1.0,
        weapon: Some(1.0),
        ..World::default()
    };
    world.objects[0].spheres[0].0[1] = 0.5;
    let mut b = bullet(1000.0, 1000.0);
    b.holder = STALKER;
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(b, 0);
    f.update(0, 0, &mut world, &Shared::default());
    assert_eq!((f.hand_over().len(), f.take_whines().len()), (0, 1));
}

#[test]
fn clearing_discards_bullets_and_contacts() {
    let mut world = World {
        level: Some(walls(&[(1.0, 1)], &[])),
        ..World::default()
    };
    let mut f = BulletFlight::new(SETTINGS);
    f.fire(bullet(100.0, 1000.0), 0);
    f.update(0, 0, &mut world, &Shared::default());
    f.clear();
    assert!(f.bullets().is_empty());
    assert!(f.hand_over().is_empty());
}

#[test]
fn a_weapon_reads_its_hit_probabilities() {
    let system = ltx::parse(
        b"[w]\nhit_probability_gd_novice = 0.2\nhit_probability_gd_veteran = 0.4\n[k]\n",
    )
    .unwrap();
    // 4.4, values: each 1 when absent.
    assert_eq!(
        weapon_hit_probabilities(&system, "w").unwrap(),
        [0.2, 1.0, 0.4, 1.0]
    );
    assert_eq!(weapon_hit_probabilities(&system, "k").unwrap(), [1.0; 4]);
    assert!(weapon_hit_probabilities(&system, "none").is_err());
}
