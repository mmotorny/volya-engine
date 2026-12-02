// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use volya_engine_formats::bone_physics::{JointType, ShapeType};
use volya_engine_formats::ltx;

use super::*;
use crate::physics::shell::tests::{bone, door, header, materials, physics};
use crate::physics::shell::{self, BoneState};

fn close(a: f32, b: f32, eps: f32) {
    assert!((a - b).abs() < eps, "{a} vs {b}");
}

fn material(impact: f32, flags: u32) -> GameMaterial {
    GameMaterial {
        flags,
        factors: [0.0, impact, 0.0, 0.0],
        ..GameMaterial::default()
    }
}

fn config(text: &str) -> Config {
    ltx::parse(text.as_bytes()).unwrap()
}

const SYSTEM: &str = "[physics]\nobject_damage_factor = 1.2\n\
    [collision_damage]\nbonce_damage_factor_for_objects = 1\n";

#[test]
fn constants_square_the_object_damage_factor() {
    // Section 1, [K1].
    let c = CollisionConstants::read(&config(SYSTEM)).unwrap();
    close(c.object_damage_factor_squared, 1.44, 1e-6);
    assert_eq!(c.bonce_damage_factor_for_objects, 1.0);
}

fn creature(extra: &str) -> Config {
    let mut text = String::from("[c]\n");
    for k in RAGDOLL_KEYS {
        text.push_str(&format!("{k} = 0.5\n"));
    }
    text.push_str(extra);
    config(&text)
}

#[test]
fn a_creature_with_ragdoll_values_gives_its_bonce_factor() {
    // 4.3, item 2: its own `bonce_damage_factor`, else [collision_damage]'s.
    let c = CollisionConstants::read(&config(SYSTEM)).unwrap();
    let plain = creature("");
    assert_eq!(c.creature_bonce(plain.section("c").unwrap()), Some(1.0));
    let own = creature("bonce_damage_factor = 3\n");
    assert_eq!(c.creature_bonce(own.section("c").unwrap()), Some(3.0));
    let none = config("[c]\nph_mass = 80\n");
    assert_eq!(c.creature_bonce(none.section("c").unwrap()), None);
}

#[test]
fn crash_values() {
    // Section 1, [C2]: both speeds required, the factor 1 when absent,
    // above 1 fatal.
    let c = config("[a]\nph_crash_speed_min = 14\nph_crash_speed_max = 30\n");
    let v = CrashValues::read(c.section("a").unwrap()).unwrap();
    assert_eq!(
        (v.speed_min, v.speed_max, v.damage_factor),
        (14.0, 30.0, 1.0)
    );
    let c = config(
        "[a]\nph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_collision_damage_factor = 0.1\n",
    );
    let v = CrashValues::read(c.section("a").unwrap()).unwrap();
    close(v.energy_factor(), 0.01, 1e-7);
    let c = config(
        "[a]\nph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_collision_damage_factor = 1.5\n",
    );
    let e = CrashValues::read(c.section("a").unwrap()).unwrap_err();
    assert_eq!(e.to_string(), "ph_collision_damage_factor >1.");
    let c = config("[a]\nph_crash_speed_min = 10\n");
    assert!(CrashValues::read(c.section("a").unwrap()).is_err());
}

#[test]
fn damage_fraction_above_the_least_crash_speed() {
    // 5.2, item 1.
    let v = CrashValues {
        speed_min: 10.0,
        speed_max: 30.0,
        damage_factor: 0.1,
    };
    assert_eq!(v.damage_fraction(10.0), 0.0);
    close(v.damage_fraction(20.0), 0.5, 1e-6);
}

fn motion(mass: f32, vy: f32) -> BodyMotion {
    BodyMotion {
        mass,
        velocity: [0.0, vy, 0.0],
    }
}

#[test]
fn collision_energy_of_two_bodies() {
    // 4.1: equal to ½·m₁·m₂·(b − a)² / (m₁ + m₂) while they approach.
    let n = [0.0, 1.0, 0.0];
    let (p, q) = (motion(10.0, -2.0), motion(30.0, 3.0));
    let e = collision_energy(n, Some(p), Some(q));
    close(e, 0.5 * 10.0 * 30.0 * 25.0 / 40.0, 1e-3);
    // Separating along n: 0.
    assert_eq!(collision_energy(n, Some(q), Some(p)), 0.0);
}

#[test]
fn collision_energy_of_one_body() {
    // 4.1: only the first: ½·m₁·max(−a, 0)²; only the second: ½·m₂·max(b, 0)².
    let n = [0.0, 1.0, 0.0];
    assert_eq!(collision_energy(n, Some(motion(2.0, -3.0)), None), 9.0);
    assert_eq!(collision_energy(n, Some(motion(2.0, 3.0)), None), 0.0);
    assert_eq!(collision_energy(n, None, Some(motion(2.0, 3.0))), 9.0);
    assert_eq!(collision_energy(n, None, Some(motion(2.0, -3.0))), 0.0);
}

#[test]
fn the_wooden_box_lands() {
    // Section 7: 50 kg at 10 m/s onto the level (level first, the box
    // second; the library normal from the box towards the level: down).
    let n = [0.0, -1.0, 0.0];
    let e = collision_energy(n, None, Some(motion(50.0, -10.0)));
    assert_eq!(e, 2_500.0);
    let own = material(1.0, 0);
    let asphalt = material(1.0, 0);
    let side = |m| OtherSide {
        material: m,
        bonce: None,
    };
    let power = received_power(&own, side(&asphalt), e, 0.004).unwrap();
    close(power, 5.0, 1e-5);
    // Onto earth (0.8): P = 1,111, power 4.44: none.
    let earth = material(0.8, 0);
    assert_eq!(received_power(&own, side(&earth), e, 0.004), None);
}

#[test]
fn the_wood_fence() {
    // Section 7: factor 5 reaches power 5 when m·v² = 4 against a material
    // of equal impact factor.
    let e = collision_energy([0.0, -1.0, 0.0], None, Some(motion(1.0, -2.0)));
    let m = material(1.0, 0);
    let side = OtherSide {
        material: &m,
        bonce: None,
    };
    close(received_power(&m, side, e, 5.0).unwrap(), 5.0, 1e-6);
}

#[test]
fn received_power_rules() {
    // 4.3: pass-through on either side, or factors summing to 0: nothing;
    // a creature's bonce factor replaces the other material's.
    let own = material(1.0, 0);
    let passing = material(1.0, PASS_THROUGH);
    let player = material(0.0, 0);
    let side = |m, bonce| OtherSide { material: m, bonce };
    assert_eq!(received_power(&passing, side(&own, None), 1e6, 1.0), None);
    assert_eq!(received_power(&own, side(&passing, None), 1e6, 1.0), None);
    let zero = material(0.0, 0);
    assert_eq!(received_power(&zero, side(&player, None), 1e6, 1.0), None);
    assert_eq!(received_power(&own, side(&player, None), 1e6, 1.0), None);
    close(
        received_power(&own, side(&player, Some(1.0)), 20.0, 1.0).unwrap(),
        10.0,
        1e-6,
    );
}

#[test]
fn the_hit_fields() {
    // 4.4.
    let h = CollisionHit::new(
        6.0,
        2,
        [0.0, 1.0, 0.0],
        [1.0, 2.0, 3.0],
        [1.0, 1.0, 1.0],
        None,
    );
    assert_eq!(h.kind, HitType::STRIKE);
    assert_eq!(h.position, [0.0, 1.0, 2.0]);
    assert_eq!(h.weapon, NO_OBJECT);
    assert_eq!((h.impulse, h.armour_piercing), (0.0, 0.0));
    let h = CollisionHit::new(6.0, 2, [0.0; 3], [0.0; 3], [0.0; 3], Some(17));
    assert_eq!(h.weapon, 17);
}

#[test]
fn impact_by_energy_carries_the_object_damage_factor() {
    // Section 6 (pbc 5.1 corrected): a 10 kg body at 10 m/s into the
    // resting player: W = 664.4, the speed 4.076 × factor.
    let n_speed = impact_by_energy(1.0, 1.44, (80.0, 0.0), (10.0, 10.0), 1.0);
    close(n_speed, 4.076, 0.001);
    close(0.5 * 80.0 * n_speed * n_speed, 664.4, 0.1);
    // With the other body at rest D plays no part: 3 m/s into 10 kg is
    // 1.0 × factor (pbc 5.1).
    close(
        impact_by_energy(1.0, 1.44, (80.0, 3.0), (10.0, 0.0), 2.0),
        2.0,
        1e-5,
    );
    // W ≤ 0: 0.
    assert_eq!(
        impact_by_energy(1.0, 1.0, (80.0, 1.0), (10.0, 1.0), 1.0),
        0.0
    );
}

#[test]
fn other_creatures_hits() {
    // 5.2, item 2.
    let c = CrashValues {
        speed_min: 10.0,
        speed_max: 30.0,
        damage_factor: 0.1,
    };
    let at = ([0.0, 1.0, 0.0], -1.0, [1.0, 2.0, 3.0]);
    let h = creature_hit(&c, 20.0, true, false, at).unwrap();
    assert_eq!((h.power, h.kind), (0.5, HitType::STRIKE));
    assert_eq!(h.direction, [0.0, -1.0, 0.0]);
    assert_eq!(h.position, [1.0, 2.0, 3.0]);
    assert_eq!(
        creature_hit(&c, 20.0, true, true, at).unwrap().kind,
        HitType::RADIATION
    );
    assert_eq!(creature_hit(&c, 20.0, false, false, at), None);
    assert_eq!(creature_hit(&c, 10.0, true, true, at), None);
}

#[test]
fn receiver_set_up() {
    // 4.2: a factor per named bone; none without the section.
    let m = door();
    assert_eq!(Receiver::read(&m, &config("[collide]\n")), Ok(None));
    let r = Receiver::read(&m, &config("[collision_damage]\nLEAF = 0.004\n"));
    assert_eq!(r.unwrap().unwrap().factors, vec![(1, 0.004)]);
    let r = Receiver::read(&m, &config("[collision_damage]\nhandle = 1\n"));
    assert_eq!(r, Err(Fatal("Wrong bone name")));
    let r = Receiver::read(&m, &config("[collision_damage]\nleaf = 1\nLeaf = 2\n"));
    assert_eq!(r, Err(Fatal("duplicate bone!")));
}

#[test]
fn the_first_geometry_of_a_named_bone_carries_the_callback() {
    // 4.2: the elements in order, each element's geometries in order; a
    // bone without geometry gets none.
    let model = ShellModel {
        header: header(10),
        bones: vec![
            bone(
                "root",
                None,
                [0.0; 3],
                physics(ShapeType::Box, JointType::Rigid, 1.0),
            ),
            bone(
                "a",
                Some(0),
                [1.0, 0.0, 0.0],
                physics(ShapeType::Sphere, JointType::Rigid, 1.0),
            ),
            bone(
                "b",
                Some(0),
                [0.0, 1.0, 0.0],
                physics(ShapeType::None, JointType::Rigid, 1.0),
            ),
        ],
        user_data: None,
    };
    let (shell, _) = shell::from_bones(&model, BoneState::default(), &materials()).unwrap();
    let bones: Vec<Option<usize>> = (shell.elements.iter())
        .flat_map(|e| e.geometries.iter().map(|g| g.bone))
        .collect();
    assert_eq!(bones, vec![Some(0), Some(1)]);
    let r = Receiver {
        factors: vec![(1, 2.0), (2, 3.0)],
    };
    assert_eq!(r.geometries(&shell), vec![None, Some((1, 2.0))]);
}
