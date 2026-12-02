// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/bullet-impacts.md on synthetic bullets, surfaces and
//! draws.

use super::*;
use crate::particles::random::Generator;
use crate::weapons::Bullet;
use volya_engine_formats::ltx;

/// The shipped values of 1.1.
fn settings() -> ImpactSettings {
    ImpactSettings {
        energy_factor: 0.8,
        energy_limit: 0.5,
        explode_particles: vec!["e0".into(), "e1".into(), "e2".into()],
    }
}

/// A shot along +x at `start` m/s flying at `speed`.
fn bullet(start: f32, speed: f32, k_pierce: f32) -> FlyingBullet {
    let made = Bullet {
        origin: [0.0; 3],
        direction: [1.0, 0.0, 0.0],
        speed: start,
        power: 0.45,
        impulse: 100.0,
        distance: 1000.0,
        hit_type: FIRE_WOUND,
        k_pierce,
        k_ap: 0.0,
        air_resistance: 0.4,
        wm_size: 0.05,
        tracer: false,
        tracer_color: 0,
        explosive: false,
        ricochets: true,
        hit: true,
        holder: 0,
        weapon: 20,
        aimed: false,
        material: super::BULLET_MATERIAL,
    };
    let mut b = FlyingBullet::new(made, 0);
    b.speed = speed;
    b
}

/// Draws from a list, counted.
struct Draws {
    values: Vec<u32>,
    taken: usize,
}

impl Draws {
    fn new(values: &[u32]) -> Self {
        Self {
            values: values.to_vec(),
            taken: 0,
        }
    }

    fn next(&mut self) -> u32 {
        let k = self.values[self.taken];
        self.taken += 1;
        k
    }
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn angle(a: Vec3, b: Vec3) -> f32 {
    (dot(a, b) / (dot(a, a) * dot(b, b)).sqrt())
        .clamp(-1.0, 1.0)
        .acos()
}

/// *k* = 12055 gives *y* ≈ 1 in the normal deviate, accepted by any
/// second draw.
const Y_ONE: u32 = 12055;

#[test]
fn settings_are_read_from_the_bullet_manager() {
    let system = ltx::parse(
        b"[bullet_manager]\ncollision_energy_min = 0.80\ncollision_energy_max = 0.5\n\
          explode_particles = e0,e1,e2\n",
    )
    .unwrap();
    assert_eq!(ImpactSettings::read(&system).unwrap(), settings());
    let missing = ltx::parse(b"[bullet_manager]\ncollision_energy_min = 0.8\n").unwrap();
    assert!(ImpactSettings::read(&missing).is_err());
}

#[test]
fn a_triangles_normal_follows_its_stored_order() {
    let n = triangle_normal([[0.0; 3], [2.0, 0.0, 0.0], [2.0, 3.0, 0.0]]);
    assert_eq!(n, [0.0, 0.0, 1.0]);
    let n = triangle_normal([[0.0; 3], [2.0, 3.0, 0.0], [2.0, 0.0, 0.0]]);
    assert_eq!(n, [0.0, 0.0, -1.0]);
    // Degenerate: kept as is.
    assert_eq!(triangle_normal([[1.0; 3]; 3]), [0.0; 3]);
}

#[test]
fn an_objects_normal_points_from_the_elements_centre() {
    let d = [1.0, 0.0, 0.0];
    let n = element_normal([1.0, 2.0, 0.0], Some([1.0, 0.0, 0.0]), d);
    assert_eq!(n, [0.0, 1.0, 0.0]);
    // At the centre, or no element: −d.
    assert_eq!(
        element_normal([1.0; 3], Some([1.0; 3]), d),
        [-1.0, 0.0, 0.0]
    );
    assert_eq!(element_normal([1.0; 3], None, d), [-1.0, 0.0, 0.0]);
}

#[test]
fn factor_0_of_1_leaves_the_bullet_unchanged_without_draws() {
    // 7, X3: 0.45 at a start speed of 900 m/s, reached at 700 m/s.
    let mut b = bullet(900.0, 700.0, 1.0);
    let before = b.clone();
    let mut draws = Draws::new(&[]);
    let r = respond(
        &mut b,
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        1.0,
        &settings(),
        &mut || draws.next(),
        &mut || unreachable!(),
    );
    assert_eq!(b, before);
    assert!(close(r.power, 0.35, 1e-6), "{r:?}");
    assert_eq!((r.impulse, r.normal), (0.0, [-1.0, 0.0, 0.0]));
}

#[test]
fn a_head_on_bullet_below_piercing_stops() {
    let mut b = bullet(900.0, 450.0, 1.0);
    let mut draws = Draws::new(&[Y_ONE, 0, 100, 0]);
    let r = respond(
        &mut b,
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        0.5,
        &settings(),
        &mut || draws.next(),
        &mut || 0,
    );
    // 2.9: the cone's two draws and φ, the test's one.
    assert_eq!(draws.taken, 4);
    assert_eq!(b.speed, 0.0);
    assert!(!b.ricochet);
    // 2.6: impulse × r.
    assert!(close(r.impulse, 50.0, 1e-4));
    assert!(close(r.power, 0.225, 1e-6));
}

#[test]
fn piercing_follows_k_pierce_times_factor_0_times_the_speed_ratio() {
    // 7, X1: 1.75 pierces 0.7 while speed / start speed ≥ 0.816.
    let pierces = |speed: f32| {
        let mut b = bullet(1000.0, speed, 1.75);
        let mut draws = Draws::new(&[Y_ONE, 0, 100, 0, 0, 0, 0]);
        let r = respond(
            &mut b,
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            0.7,
            &settings(),
            &mut || draws.next(),
            &mut || 0,
        );
        (b, r, draws.taken)
    };
    let (b, r, taken) = pierces(820.0);
    // 2.9: three more draws.
    assert_eq!(taken, 7);
    assert!(close(b.speed, 574.0, 1e-3));
    // 2.5: q = 0.3, impulse × q × r.
    assert!(close(r.impulse, 100.0 * 0.3 * 0.82, 1e-3), "{r:?}");
    assert!(close(b.position[0], 1e-5, 1e-9));
    // k₃ = 0: not deviated.
    assert_eq!(b.direction, [1.0, 0.0, 0.0]);
    let (b, _, taken) = pierces(810.0);
    assert_eq!((b.speed, taken), (0.0, 4));
}

#[test]
fn a_grazing_bullet_ricochets_with_the_limited_energy() {
    let d = unit([1.0, -0.2, 0.0]);
    let point = [5.0, 0.0, 0.0];
    let n = [0.0, 1.0, 0.0];
    let run = |ricochets: bool| {
        let mut b = bullet(900.0, 900.0, 1.0);
        b.direction = d;
        b.made.ricochets = ricochets;
        let mut draws = Draws::new(&[Y_ONE, 0, 100, 0]);
        let r = respond(
            &mut b,
            point,
            n,
            0.1,
            &settings(),
            &mut || draws.next(),
            &mut || 1,
        );
        (b, r, draws.taken)
    };
    let (b, r, taken) = run(true);
    assert_eq!(taken, 4);
    assert!(b.ricochet);
    assert_eq!(b.position, point);
    // e = 1 − 0.196 × 0.8 is above `collision_energy_max`: 0.5.
    assert!(close(b.speed, 0.9 * 900.0 * 0.5, 1e-3), "{b:?}");
    assert!(close(r.impulse, 0.55 * 100.0, 1e-3), "{r:?}");
    // Within 10° of the reflection (0.98, 0.196, 0).
    let reflected = unit([1.0, 0.2, 0.0]);
    assert!(angle(b.direction, reflected) <= CONE + 1e-5);
    assert!(close(dot(b.direction, b.direction), 1.0, 1e-5));
    // Not allowed to ricochet: P = 0.1 stops it, after the same draws.
    let (b, _, taken) = run(false);
    assert_eq!((b.speed, b.ricochet, taken), (0.0, false, 4));
}

#[test]
fn the_cone_turns_within_its_half_angle() {
    let mut g = Generator::new(12345);
    let mut crt = Generator::new(1);
    let r = unit([0.3, -0.5, 0.8]);
    let mut widest = 0.0f32;
    for _ in 0..2000 {
        let t = cone(r, CONE, &mut || g.next_k(), &mut || crt.next_k());
        assert!(close(dot(t, t), 1.0, 1e-5));
        widest = widest.max(angle(r, t));
    }
    assert!(widest <= CONE + 1e-4, "{widest}");
    assert!(widest > CONE * 0.9, "{widest}");
    // A zero angle draws only φ and keeps the direction.
    let mut draws = Draws::new(&[7]);
    assert_eq!(cone(r, 0.0, &mut || draws.next(), &mut || 0), r);
    assert_eq!(draws.taken, 1);
}

#[test]
fn the_cones_basis_and_sign() {
    // 2.7 step 4 with |x| ≥ |y|: u = (−z, 0, x) / √(z² + x²).
    let r = [1.0, 0.0, 0.0];
    assert_eq!(basis(r), [0.0, 0.0, 1.0]);
    // v = u × R = (0, 1, 0); φ = 0 turns along v by tan a, its sign from
    // `rand`'s lowest bit.
    let up = cone(
        r,
        CONE,
        &mut Draws::new(&[Y_ONE, 0, 0]).next_fn(),
        &mut || 1,
    );
    let down = cone(
        r,
        CONE,
        &mut Draws::new(&[Y_ONE, 0, 0]).next_fn(),
        &mut || 0,
    );
    assert!(up[1] > 0.0 && down[1] < 0.0 && close(up[1], -down[1], 1e-7));
    assert!(close(up[2], 0.0, 1e-6));
}

impl Draws {
    fn next_fn(mut self) -> impl FnMut() -> u32 {
        move || self.next()
    }
}

#[test]
fn the_deviation_stays_within_its_angle() {
    let mut g = Generator::new(99);
    let d = unit([0.2, 0.9, -0.4]);
    let b = DEVIATION;
    let mut widest = 0.0f32;
    for _ in 0..2000 {
        let t = deviate(d, b, &mut || g.next_k());
        assert!(close(dot(t, t), 1.0, 1e-5));
        widest = widest.max(angle(d, t));
    }
    assert!(widest <= b + 1e-4 && widest > b * 0.5, "{widest}");
    // **w** = (cos φ s, sin φ s, z): k₁ = 0 gives (0, 0, 1).
    let t = deviate(
        [1.0, 0.0, 0.0],
        b,
        &mut Draws::new(&[0, 0, 32767]).next_fn(),
    );
    assert!(close(t[2] / t[0], b.tan(), 1e-6), "{t:?}");
}

#[test]
fn the_effects_placement() {
    let m = placement([0.0, 2.0, 0.0], [1.0, 2.0, 3.0]);
    assert_eq!(
        m,
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [1.0, 2.0, 3.0, 1.0],
        ]
    );
}

fn contact(struck: Struck, explosive: bool) -> Contact {
    let mut b = bullet(900.0, 900.0, 1.0);
    b.made.explosive = explosive;
    b.position = [1.0, 0.0, 0.0];
    Contact {
        point: [3.0, 0.0, 0.0],
        distance: 2.0,
        struck,
        material: 4,
        centre: None,
        bullet: b,
        response: Response {
            normal: [-1.0, 0.0, 0.0],
            power: 0.3,
            impulse: 40.0,
        },
    }
}

fn names() -> Vec<String> {
    vec!["p0".into(), "p1".into()]
}

fn pair(names: &[String]) -> Pair<'_> {
    Pair {
        index: 9,
        lists: PairLists {
            marks: 2,
            sounds: 3,
            particles: 2,
        },
        particles: names,
    }
}

#[test]
fn a_triangle_contact_marks_sounds_and_shows_in_that_order() {
    let names = names();
    let mut draws = Draws::new(&[5, 7, 9, 4]);
    let c = contact(Struck::Triangle(11), true);
    let e = effects(&c, Some(pair(&names)), false, &settings(), &mut || {
        draws.next()
    });
    assert_eq!(draws.taken, 4);
    assert_eq!(
        e.mark,
        Some(Mark::Triangle {
            pair: 9,
            item: 1,
            triangle: 11,
            point: [3.0, 0.0, 0.0],
            size: 0.05,
        })
    );
    assert_eq!(
        e.sound,
        Some(Sound {
            pair: 9,
            item: 1,
            point: [3.0, 0.0, 0.0],
            holder: 0,
        })
    );
    // 4.6: placed along the record's normal.
    let p = e.particles.unwrap();
    assert_eq!(p.name, "p1");
    assert_eq!(p.placement[2], [-1.0, 0.0, 0.0, 0.0]);
    assert_eq!(p.placement[3], [3.0, 0.0, 0.0, 1.0]);
    // 4.7: 4 mod 3.
    assert_eq!(e.explosion.unwrap().name, "e1");
}

#[test]
fn an_object_contact_marks_short_of_the_point_and_shows_against_the_bullet() {
    let names = names();
    let mut draws = Draws::new(&[0, 0, 0]);
    let c = contact(Struck::Object { id: 5, bone: 2 }, true);
    // A dynamic material: no explosion.
    let e = effects(&c, Some(pair(&names)), true, &settings(), &mut || {
        draws.next()
    });
    assert_eq!(draws.taken, 3);
    let Some(Mark::Object {
        id,
        point,
        direction,
        ..
    }) = e.mark
    else {
        panic!("{e:?}");
    };
    assert_eq!(id, 5);
    assert!(close(point[0], 2.99, 1e-6));
    assert_eq!(direction, [1.0, 0.0, 0.0]);
    assert_eq!(e.particles.unwrap().placement[2], [-1.0, 0.0, 0.0, 0.0]);
    assert_eq!(e.explosion, None);
}

#[test]
fn without_a_pair_only_the_explosion_is_made() {
    let mut draws = Draws::new(&[2]);
    let c = contact(Struck::Triangle(0), true);
    let e = effects(&c, None, false, &settings(), &mut || draws.next());
    assert_eq!((e.mark, e.sound, e.particles), (None, None, None));
    assert_eq!(e.explosion.unwrap().name, "e2");
    // Empty lists draw nothing.
    let empty = Pair {
        index: 0,
        lists: PairLists::default(),
        particles: &[],
    };
    let mut draws = Draws::new(&[]);
    let c = contact(Struck::Triangle(0), false);
    let e = effects(&c, Some(empty), false, &settings(), &mut || draws.next());
    assert_eq!(e, Effects::default());
}

#[test]
fn an_object_contact_makes_a_hit_with_the_record() {
    assert_eq!(hit(&contact(Struck::Triangle(0), false)), None);
    let mut c = contact(Struck::Object { id: 5, bone: 2 }, false);
    c.bullet.made.k_ap = 0.3;
    c.bullet.made.aimed = true;
    assert_eq!(
        hit(&c),
        Some(Hit {
            target: 5,
            power: 0.3,
            direction: [1.0, 0.0, 0.0],
            hitter: 0,
            weapon: 20,
            bone: 2,
            point: [3.0, 0.0, 0.0],
            impulse: 40.0,
            hit_type: FIRE_WOUND,
            armour_piercing: 0.3,
            aimed: true,
        })
    );
    // Armour piercing goes with type 8 only.
    c.bullet.made.hit_type = 3;
    assert_eq!(hit(&c).unwrap().armour_piercing, 0.0);
    // No hit flag, no hit.
    c.bullet.made.hit = false;
    assert_eq!(hit(&c), None);
}
