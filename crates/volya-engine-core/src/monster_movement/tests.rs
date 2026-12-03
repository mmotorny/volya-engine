// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::sync::Arc;

use super::*;
use crate::motion_playback::{Motions, STOP_AT_END};
use crate::simulation::level_graph::{Accessibility, LevelGraph};
use crate::stalker_movement::detail_path::{self, Build, PathPoint};
use volya_engine_formats::level_ai::{LevelAi, LevelAiHeader, LevelAiLinks, NO_LINK};
use volya_engine_formats::model::Mat4;
use volya_engine_formats::skeletal_motions::{
    Motion, MotionDefinition, MotionParams, Partition, Track,
};

const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// A synthetic section with a dog-like set of keys.
const SECTION: &str = "[m_test]
Velocity_Stand = 0, 2, 2, 1, 1
Velocity_WalkFwdNormal = 1.45, 3, 3, 0.2, 1.5
Velocity_RunFwdNormal = 6.3, 2.6, 2.6, 0.21, 1
Velocity_WalkFwdDamaged = 1.3, 1, 1, 0.2, 1
Velocity_RunFwdDamaged = 4.5, 1, 1, 0.18, 1
Velocity_Steal = 1.5, 3, 3, 1, 1
Velocity_Drag = 0.6, 3, 3, 1, 1
Accel_Calm = 2.5
Accel_Aggressive = 14.5
";

fn config(kind: Kind) -> MonsterConfig {
    let system = volya_engine_formats::ltx::parse(SECTION.as_bytes()).unwrap();
    MonsterConfig::read(&system, "m_test", kind).unwrap()
}

fn track() -> Track {
    Track {
        rotations: Box::new([[0, 0, 0, 32767]]),
        translations: Box::default(),
        size: [0.0; 3],
        base: [0.0; 3],
    }
}

/// A model of one bone and a partition `default`, with the named cycles
/// (name, speed, flags), each 30 keys long on every partition.
fn model(cycles: &[(&str, f32, u16)]) -> AnimatedModel {
    let definitions = (cycles.iter())
        .enumerate()
        .map(|(i, &(name, speed, flags))| MotionDefinition {
            name: name.into(),
            flags,
            bone_or_partition: ALL_PARTITIONS,
            motion_index: i as u16,
            speed,
            power: 1.0,
            accrue: 2.0,
            falloff: 2.0,
        })
        .collect();
    let motions = (cycles.iter())
        .map(|_| Motion {
            keys: 30,
            tracks: vec![track()],
        })
        .collect();
    let params = MotionParams {
        version: 3,
        partitions: vec![Partition {
            name: "default".into(),
            bones: vec![("root".into(), 0)],
        }],
        definitions,
    };
    AnimatedModel::new(Arc::new(Motions::new(
        &["root"],
        &[None],
        &[IDENTITY],
        vec![(params, motions)],
    )))
}

/// A model with one variant of every role of `kind`'s table, at speed 1
/// (walking 1.0, running 1.6 as the worked example's dog).
fn full_model(kind: Kind, extra: &[(&str, f32, u16)]) -> AnimatedModel {
    let mut names: Vec<(String, f32, u16)> = Vec::new();
    for r in kind.table().roles {
        let name = format!("{}0", r.prefix);
        if names.iter().any(|(n, _, _)| *n == name) {
            continue;
        }
        let speed = if r.prefix == "stand_run_" { 1.6 } else { 1.0 };
        names.push((name, speed, 0));
    }
    names.extend(extra.iter().map(|&(n, s, f)| (n.to_owned(), s, f)));
    let refs: Vec<(&str, f32, u16)> = names.iter().map(|(n, s, f)| (n.as_str(), *s, *f)).collect();
    model(&refs)
}

fn clock(ms: u32) -> Clock {
    Clock {
        time_global: ms,
        frame: ms,
    }
}

fn at(position: [f32; 3]) -> FrameAt {
    FrameAt {
        position,
        level_vertex: 0,
        enabled: true,
        body: true,
    }
}

struct Flat;

impl super::Ground for Flat {
    fn plane_height(&self, _: u32, _: f32, _: f32) -> Option<f32> {
        Some(0.0)
    }
}

/// A ground rising 1 m per metre along x.
struct Slope;

impl super::Ground for Slope {
    fn plane_height(&self, _: u32, x: f32, _: f32) -> Option<f32> {
        Some(x)
    }
}

fn played_name(m: &MonsterMovement, model: &AnimatedModel) -> Option<String> {
    let (id, _) = m.playback?;
    let p = model.playback(id)?;
    Some(model.motions().definition(p.motion).name.clone())
}

#[test]
fn a_velocity_value_is_read_item_by_item() {
    // 1.1: the flesh's `Velocity_Stand`, a comma missing.
    let e = VelocityEntry::parse(0x10, "0, 1.79, 1.79 1, 1");
    assert_eq!(
        (
            e.speed,
            e.body_turn_rate,
            e.path_turn_rate,
            e.min_factor,
            e.max_factor
        ),
        (0.0, 1.79, 1.79, 1.0, 0.0)
    );
    let missing = VelocityEntry::missing(0x80);
    assert_eq!(
        (missing.speed, missing.min_factor, missing.max_factor),
        (0.0, 1.0, 1.0)
    );
}

#[test]
fn a_section_gives_nine_entries_and_its_accelerations() {
    let c = config(Kind::Dog);
    let codes: Vec<u32> = c.velocities.entries.iter().map(|e| e.code).collect();
    assert_eq!(
        codes,
        [0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x100, 0x400]
    );
    // A missing key: speed 0, factors 1.
    let attack = c.velocities.entry(0x400).unwrap();
    assert_eq!((attack.speed, attack.min_factor), (0.0, 1.0));
    assert_eq!(c.velocities.table.entries().len(), 9);
    let walk = c.velocities.table.entry(0x08).unwrap();
    assert_eq!(
        (walk.speed, walk.path_turn_rate, walk.body_turn_rate),
        (1.45, 3.0, 3.0)
    );
    assert_eq!((c.velocities.calm, c.velocities.aggressive), (2.5, 14.5));
}

#[test]
fn a_missing_required_key_is_fatal() {
    let system = volya_engine_formats::ltx::parse(b"[m]\nAccel_Calm = 1\n").unwrap();
    let e = MonsterConfig::read(&system, "m", Kind::Dog).unwrap_err();
    assert_eq!(e, "Can't find variable Accel_Aggressive in [m]");
    // 2.3: the chimera's upper walk is read without a presence test.
    let system = volya_engine_formats::ltx::parse(SECTION.as_bytes()).unwrap();
    let e = MonsterConfig::read(&system, "m_test", Kind::Chimera).unwrap_err();
    assert_eq!(e, "Can't find variable Velocity_Walk_Upper in [m_test]");
}

#[test]
fn the_masks_by_action() {
    let m = |kind, action, damaged, forced, force| {
        velocity_masks(kind, action, damaged, forced, force).map(|m| (m.wanted, m.allowed))
    };
    assert_eq!(m(Kind::Dog, WALK, false, false, false), Some((0x18, 0x08)));
    assert_eq!(m(Kind::Dog, WALK, true, false, false), Some((0x30, 0x20)));
    assert_eq!(m(Kind::Dog, RUN, false, false, false), Some((0x1C, 0x04)));
    assert_eq!(m(Kind::Dog, RUN, true, false, false), Some((0x70, 0x40)));
    assert_eq!(
        m(Kind::Dog, DRAG, false, false, false),
        Some((0x110, 0x100))
    );
    assert_eq!(m(Kind::Dog, STEAL, true, false, false), Some((0x90, 0x80)));
    assert_eq!(
        m(Kind::Dog, WALK_BACKWARD, false, false, false),
        Some((0, 0))
    );
    assert_eq!(m(Kind::Dog, SIT_IDLE, false, false, false), None);
    assert_eq!(m(Kind::Dog, RUN, false, true, false), Some((0x210, 0x200)));
    assert_eq!(m(Kind::Dog, RUN, false, false, true), Some((0x04, 0x04)));
    // The giant walks for both and has no forced-velocity rule.
    assert_eq!(m(Kind::Giant, RUN, false, true, false), Some((0x18, 0x08)));
    assert_eq!(m(Kind::Giant, RUN, true, false, true), Some((0x20, 0x20)));
}

#[test]
fn the_scripts_actions() {
    let moves: Vec<_> = (0..6).map(action_of_move).collect();
    assert_eq!(moves, [Some(3), Some(4), Some(5), Some(9), None, Some(11)]);
    let anims: Vec<_> = (0..9).map(action_of_animation).collect();
    assert_eq!(
        anims,
        [
            Some(0),
            Some(1),
            Some(2),
            Some(6),
            Some(7),
            Some(8),
            Some(10),
            Some(12),
            None
        ]
    );
}

#[test]
fn every_role_named_is_below_62_and_set_but_role_16() {
    let kinds = [
        Kind::Dog,
        Kind::PseudoDog,
        Kind::Boar,
        Kind::Flesh,
        Kind::Bloodsucker,
        Kind::Burer,
        Kind::Cat,
        Kind::Chimera,
        Kind::Controller,
        Kind::Giant,
        Kind::Fracture,
        Kind::Poltergeist,
        Kind::Snork,
        Kind::Tushkano,
        Kind::Zombie,
    ];
    for kind in kinds {
        let t = kind.table();
        assert!(t.roles.iter().all(|r| r.role < 62));
        for &a in &t.actions {
            assert!(a == 16 || t.role(a).is_some(), "{kind:?} {a}");
        }
        for &(a, b, _) in t.replacements {
            assert!(t.role(a).is_some() && t.role(b).is_some(), "{kind:?}");
        }
        for chain in t.chains {
            assert!(chain.iter().all(|&r| t.role(r).is_some()), "{kind:?}");
        }
    }
    assert_eq!(Kind::of_class_id("SM_DOG_F"), Some(Kind::PseudoDog));
    assert_eq!(Kind::of_class_id("AI_RAT"), None);
}

#[test]
fn variants_are_counted_and_a_role_without_one_is_fatal() {
    let names = ["stand_idle_0", "stand_idle_1", "stand_idle_3"];
    let has = |n: &str| names.contains(&n);
    let e = variant_counts(&DOG_ROLES, "m_dog", has).unwrap_err();
    assert_eq!(
        e.log().unwrap(),
        "Error! No animation: stand_turn_ls_ for monster m_dog"
    );
    assert_eq!(e.expression(), Some("count != 0"));
    let only_idle = KindTable {
        roles: &DOG_ROLES.roles[..1],
        ..DOG_ROLES
    };
    assert_eq!(variant_counts(&only_idle, "m", has).unwrap(), [2]);
}

static DOG_ROLES: KindTable = KindTable {
    roles: tables::DOG.roles,
    actions: tables::DOG.actions,
    replacements: tables::DOG.replacements,
    chains: tables::DOG.chains,
    transitions: tables::DOG.transitions,
};

#[test]
fn transitions_by_role_and_position() {
    let dog = Kind::Dog.table();
    // 5.4's example: standing to lying at once, sitting to lying via 12.
    assert!(transition_roles(dog, 0, 4).is_empty());
    assert_eq!(transition_roles(dog, 3, 4), [12]);
    assert_eq!(transition_roles(dog, 0, 3), [7]);
    // A chained entry restarts the scan from its via role.
    assert_eq!(transition_roles(Kind::Boar.table(), 0, 27), [8, 6]);
    assert_eq!(transition_roles(Kind::Boar.table(), 0, 4), [8]);
}

/// A monster whose model is given and whose first choice is made.
fn idle(kind: Kind, model: &mut AnimatedModel) -> (MonsterConfig, MonsterMovement) {
    let c = config(kind);
    let mut m = MonsterMovement::default();
    m.spawn(0.0);
    let mut draw = || 0;
    m.motions(&c, &at([0.0; 3]), model, &[], clock(0), &mut draw)
        .unwrap();
    (c, m)
}

#[test]
fn an_idle_monster_plays_its_idle_role_on_the_default_partition() {
    let mut model = full_model(Kind::Dog, &[("stand_idle_1", 1.0, 0)]);
    let c = config(Kind::Dog);
    let mut m = MonsterMovement::default();
    m.spawn(0.0);
    let mut draws = vec![5];
    let mut draw = || draws.pop().unwrap();
    m.motions(&c, &at([0.0; 3]), &mut model, &[], clock(0), &mut draw)
        .unwrap();
    // 10.1: variant 5 mod 2.
    assert_eq!(played_name(&m, &model).as_deref(), Some("stand_idle_1"));
    assert_eq!(m.played, Some(0));
    let p = model.partition_playbacks(0).count();
    assert_eq!(p, 1);
}

#[test]
fn a_turn_in_place_plays_the_turn_roles() {
    let mut model = full_model(Kind::Dog, &[]);
    let (c, mut m) = idle(Kind::Dog, &mut model);
    m.body.target_heading = 1.0;
    let mut draw = || 0;
    m.motions(&c, &at([0.0; 3]), &mut model, &[], clock(10), &mut draw)
        .unwrap();
    assert_eq!(m.played, Some(TURN_RIGHT));
    m.body.target_heading = -1.0;
    m.motions(&c, &at([0.0; 3]), &mut model, &[], clock(20), &mut draw)
        .unwrap();
    assert_eq!(played_name(&m, &model).as_deref(), Some("stand_turn_ls_0"));
    // Velocity_Stand's body turn rate, 2 rad/s: 0.2 rad in 100 ms.
    m.step(&c, 100, &at([0.0; 3]), &Flat);
    assert!((m.body.heading + 0.2).abs() < 1e-6);
}

#[test]
fn a_damaged_monster_walks_with_its_damaged_role() {
    let c = config(Kind::Dog);
    let mut m = MonsterMovement::default();
    let b = Behaviour {
        action: WALK,
        damaged_threshold: 0.5,
        ..Behaviour::default()
    };
    let mut level = Level::new();
    m.update(&c, &b, 0.4, 0, situation([0.0; 3]), &mut level);
    assert!(m.damaged);
    let mut model = full_model(Kind::Dog, &[]);
    let mut draw = || 0;
    m.motions(&c, &at([0.0; 3]), &mut model, &[], clock(0), &mut draw)
        .unwrap();
    assert_eq!(m.played, Some(42));
}

#[test]
fn a_run_look_flag_runs_with_its_role() {
    let c = config(Kind::Dog);
    let mut m = MonsterMovement::default();
    let b = Behaviour {
        action: RUN,
        run_look: Some(Flag::RunLookRight),
        ..Behaviour::default()
    };
    let mut level = Level::new();
    m.update(&c, &b, 1.0, 0, situation([0.0; 3]), &mut level);
    m.speed = 5.0;
    let mut model = full_model(Kind::Dog, &[]);
    let mut draw = || 0;
    m.motions(&c, &at([0.0; 3]), &mut model, &[], clock(0), &mut draw)
        .unwrap();
    assert_eq!(m.played, Some(21));
    // The flags are cleared at the next update.
    m.update(
        &c,
        &Behaviour {
            action: RUN,
            ..Behaviour::default()
        },
        1.0,
        0,
        situation([0.0; 3]),
        &mut level,
    );
    assert_eq!(m.run_look, None);
}

#[test]
fn a_role_the_kind_does_not_set_is_fatal() {
    let mut model = full_model(Kind::PseudoDog, &[]);
    let (c, mut m) = idle(Kind::PseudoDog, &mut model);
    m.action = WALK_BACKWARD;
    let mut draw = || 0;
    let e = m
        .motions(&c, &at([0.0; 3]), &mut model, &[], clock(10), &mut draw)
        .unwrap_err();
    assert_eq!(e, MonsterFatal::UnsetRole(16));
}

#[test]
fn a_transition_plays_first_and_the_new_role_after_it() {
    let mut model = full_model(Kind::Dog, &[]);
    // `stand_sit_down_0` stops at its end and notifies.
    let mut model2 = {
        let _ = &mut model;
        let mut cycles: Vec<(String, f32, u16)> = Vec::new();
        for r in Kind::Dog.table().roles {
            let name = format!("{}0", r.prefix);
            if !cycles.iter().any(|(n, _, _)| *n == name) {
                let flags = if r.role == 7 { STOP_AT_END } else { 0 };
                cycles.push((name, 1.0, flags));
            }
        }
        let refs: Vec<(&str, f32, u16)> = cycles
            .iter()
            .map(|(n, s, f)| (n.as_str(), *s, *f))
            .collect();
        self::model(&refs)
    };
    let (c, mut m) = idle(Kind::Dog, &mut model2);
    m.action = SIT_IDLE;
    let mut draw = || 0;
    m.motions(&c, &at([0.0; 3]), &mut model2, &[], clock(10), &mut draw)
        .unwrap();
    assert_eq!(
        played_name(&m, &model2).as_deref(),
        Some("stand_sit_down_0")
    );
    // Held while it plays.
    m.motions(&c, &at([0.0; 3]), &mut model2, &[], clock(20), &mut draw)
        .unwrap();
    assert_eq!(m.played, Some(7));
    // Its end: the new role.
    let mut ms = 20;
    let mut notified = Vec::new();
    while notified.is_empty() && ms < 5000 {
        ms += 30;
        model2.update_tracks(clock(ms));
        notified = model2.take_notifications();
    }
    m.motions(
        &c,
        &at([0.0; 3]),
        &mut model2,
        &notified,
        clock(ms),
        &mut draw,
    )
    .unwrap();
    assert_eq!(played_name(&m, &model2).as_deref(), Some("sit_idle_0"));
}

#[test]
fn the_speed_chain_of_the_worked_example() {
    // 13.1: walk [0.29, 2.175], run [1.323, 6.3].
    let mut model = full_model(Kind::Dog, &[]);
    let (c, mut m) = idle(Kind::Dog, &mut model);
    let chained = |m: &MonsterMovement, model: &AnimatedModel, role, s| {
        let mut m = m.clone();
        m.speed = s;
        m.chained(&c, model, role).unwrap()
    };
    let (r, p) = chained(&m, &model, 15, 1.45);
    assert_eq!(r, 15);
    assert!((p - 0.999_465_94).abs() < 1e-5);
    let (r, p) = chained(&m, &model, 19, 1.0);
    assert_eq!(r, 15);
    assert!((p - 0.6893).abs() < 1e-4);
    let (r, p) = chained(&m, &model, 19, 1.5);
    assert_eq!(r, 19);
    assert!((p - 0.8807).abs() < 1e-4);
    let (r, p) = chained(&m, &model, 19, 6.3);
    assert_eq!(r, 19);
    assert!((p - 1.5991).abs() < 1e-4);
    // Walking keeps walking until the speed leaves walk's range.
    assert_eq!(chained(&m, &model, 15, 2.0).0, 15);
    assert_eq!(chained(&m, &model, 15, 3.0).0, 19);
    m.speed = 0.0;
}

#[test]
fn the_speed_ramp() {
    let c = config(Kind::Dog);
    let mut m = MonsterMovement {
        speed: 1.0,
        ..MonsterMovement::default()
    };
    m.ramp(6.3, Some(14.5), 0.02);
    assert!((m.speed - 1.29).abs() < 1e-6);
    // Slowing is not limited at the target.
    m.speed = 1.0;
    m.ramp(0.9, Some(14.5), 0.02);
    assert!((m.speed - 0.71).abs() < 1e-6);
    m.ramp(0.0, None, 0.02);
    assert_eq!(m.speed, 0.0);
    m.ramp(1.45, None, 0.02);
    assert_eq!(m.speed, 1.45);
    // Acceleration switched on picks the type's.
    m.acceleration_on = true;
    m.acceleration = Acceleration::Aggressive;
    assert_eq!(m.acceleration_to(&c, 6.3), Some(14.5));
    assert_eq!(m.acceleration_to(&c, 0.0), None);
}

#[test]
fn a_speed_change_past_one_and_a_half_is_told() {
    let mut m = MonsterMovement {
        speed: 2.0,
        ..MonsterMovement::default()
    };
    m.speed_changed(1.0);
    assert_eq!(m.take_events(), vec![Event::SpeedChanged]);
    m.speed = 1.4;
    m.speed_changed(1.0);
    assert!(m.take_events().is_empty());
    m.speed = 0.6;
    m.speed_changed(1.0);
    assert_eq!(m.take_events(), vec![Event::SpeedChanged]);
}

#[test]
fn facing_a_position() {
    let mut m = MonsterMovement::default();
    m.spawn(0.0);
    let face = Face {
        position: [1.0, 0.0, 1.0],
        interval: 800,
        offset: 0.2618,
    };
    // 0.785 to the right: the offset added.
    m.face(face, [0.0; 3], 1000);
    assert!((m.body.target_heading - (std::f32::consts::FRAC_PI_4 + 0.2618)).abs() < 1e-6);
    // Too soon: ignored.
    m.face(
        Face {
            position: [-1.0, 0.0, 1.0],
            ..face
        },
        [0.0; 3],
        1500,
    );
    assert!((m.body.target_heading - (std::f32::consts::FRAC_PI_4 + 0.2618)).abs() < 1e-6);
    // To the left, the offset subtracted, brought into [0, 2π).
    m.face(
        Face {
            position: [-1.0, 0.0, 1.0],
            ..face
        },
        [0.0; 3],
        1800,
    );
    let expected = (-std::f32::consts::FRAC_PI_4 - 0.2618).rem_euclid(TAU);
    assert!((m.body.target_heading - expected).abs() < 1e-5);
}

#[test]
fn the_body_pitches_with_the_ground_and_the_world_rotation() {
    let mut model = full_model(Kind::Dog, &[]);
    let (c, mut m) = idle(Kind::Dog, &mut model);
    m.spawn(std::f32::consts::FRAC_PI_2);
    m.step(&c, 100, &at([0.0; 3]), &Slope);
    // Facing +x up a 45° slope: the target pitch −π/4 (up), the pitch
    // speed limited to 5π/6.
    assert!((m.body.target_pitch + std::f32::consts::FRAC_PI_4).abs() < 1e-5);
    assert!((m.body.pitch + 5.0 * FRAC_PI_6 * 0.1).abs() < 1e-5);
    let r = m.rotation();
    let f = r[2];
    assert!((f[0] - m.body.pitch.cos()).abs() < 1e-5 && f[2].abs() < 1e-5);
    // The bloodsucker keeps its pitch.
    let b = config(Kind::Bloodsucker);
    let mut m = MonsterMovement::default();
    m.spawn(std::f32::consts::FRAC_PI_2);
    m.step(&b, 100, &at([0.0; 3]), &Slope);
    assert_eq!(m.body.pitch, 0.0);
}

const C: f32 = 0.7;
const ROWS: u32 = 30;

/// A full 30 × 30 grid at height 0, vertex column · rows + row.
struct Level {
    ai: LevelAi,
    links: LevelAiLinks,
    accessibility: Accessibility,
}

impl Level {
    fn new() -> Self {
        let n = ROWS;
        let header = LevelAiHeader {
            vertex_count: n * n,
            cell_size: C,
            height_range: 10.0,
            box_min: [0.0; 3],
            box_max: [C * (n - 1) as f32, 10.0, C * (n - 1) as f32],
            identifier: [0; 16],
        };
        let vertices: Vec<(u32, u16)> = (0..n * n).map(|k| (k, 0)).collect();
        let links: Vec<([u32; 4], [u8; 4])> = (0..n * n)
            .map(|k| {
                let (c, r) = (k / n, k % n);
                let l = [
                    if c > 0 { k - n } else { NO_LINK },
                    if r + 1 < n { k + 1 } else { NO_LINK },
                    if c + 1 < n { k + n } else { NO_LINK },
                    if r > 0 { k - 1 } else { NO_LINK },
                ];
                (l, [0; 4])
            })
            .collect();
        Level {
            ai: LevelAi::new(header, &vertices),
            links: LevelAiLinks::new(&links),
            accessibility: Accessibility::default(),
        }
    }
}

impl Paths for Level {
    fn level_vertex_of(&mut self, p: [f32; 3]) -> Option<u32> {
        let packed = self.ai.packed_at(p)?;
        (0..self.ai.len() as u32).find(|&k| self.ai.packed(k) == Some(packed))
    }

    fn vertex_position(&mut self, vertex: u32) -> Option<[f32; 3]> {
        self.ai.position(vertex)
    }

    fn accessible_destination(&mut self, vertex: u32, end: [f32; 3]) -> Option<(u32, [f32; 3])> {
        Some((vertex, end))
    }

    /// Along the row, then the column.
    fn level_path(&mut self, start: u32, goal: u32) -> Option<Vec<u32>> {
        let (mut c, mut r) = (start / ROWS, start % ROWS);
        let (gc, gr) = (goal / ROWS, goal % ROWS);
        let mut path = vec![start];
        while r != gr {
            r = if r < gr { r + 1 } else { r - 1 };
            path.push(c * ROWS + r);
        }
        while c != gc {
            c = if c < gc { c + 1 } else { c - 1 };
            path.push(c * ROWS + r);
        }
        Some(path)
    }

    fn detail_path(&mut self, b: &Build) -> Option<Vec<PathPoint>> {
        let ground = detail_path::Ground {
            graph: LevelGraph {
                ai: &self.ai,
                links: &self.links,
                accessibility: &self.accessibility,
            },
            order: None,
        };
        detail_path::build(&ground, b)
    }

    fn log(&mut self, _: String) {}
}

fn situation(position: [f32; 3]) -> Situation {
    let level_vertex = Level::new().level_vertex_of(position).unwrap_or(0);
    Situation {
        position,
        level_vertex,
        enabled: true,
        outdated: false,
        extrapolate_length: 0.0,
    }
}

#[test]
fn a_monster_walks_its_path_and_plays_its_walk() {
    let c = config(Kind::Dog);
    let mut model = full_model(Kind::Dog, &[]);
    let mut m = MonsterMovement::default();
    m.spawn(0.0);
    let mut level = Level::new();
    let start = [C, 0.0, C];
    let end = [C, 0.0, 15.0 * C];
    let b = Behaviour {
        action: WALK,
        target: Some(Target {
            position: end,
            vertex: None,
            direction: None,
        }),
        ..Behaviour::default()
    };
    let mut p = start;
    let mut draw = || 0;
    let mut walked = false;
    for frame in 0..400u32 {
        if frame % 10 == 0 {
            let pending = m.update(&c, &b, 1.0, frame * 20, situation(p), &mut level);
            assert_eq!(pending, None);
        }
        let here = at(p);
        m.motions(&c, &here, &mut model, &[], clock(frame * 20), &mut draw)
            .unwrap();
        if m.path_moving(true) {
            walked = true;
            assert_eq!(played_name(&m, &model).as_deref(), Some("stand_walk_fwd_0"));
        }
        if let Some(q) = m.step(&c, 20, &here, &Flat).position() {
            p = q;
        }
    }
    assert!(walked);
    assert!((p[2] - end[2]).abs() < 0.01, "{p:?}");
    // The path is completed; the behaviour then asks it to stand.
    assert!(m.path.path_completed());
    let b = Behaviour::default();
    m.update(&c, &b, 1.0, 8000, situation(p), &mut level);
    m.motions(&c, &at(p), &mut model, &[], clock(8000), &mut draw)
        .unwrap();
    m.step(&c, 20, &at(p), &Flat);
    assert_eq!(m.played, Some(0));
    assert_eq!(m.speed, 0.0);
}

#[test]
fn braking_before_the_end() {
    let c = config(Kind::Dog);
    let mut model = full_model(Kind::Dog, &[]);
    let mut m = MonsterMovement::default();
    m.spawn(0.0);
    let mut level = Level::new();
    let end = [C, 0.0, 25.0 * C];
    let b = Behaviour {
        action: RUN,
        target: Some(Target {
            position: end,
            vertex: None,
            direction: None,
        }),
        acceleration: Some(Acceleration::Calm),
        braking: true,
        ..Behaviour::default()
    };
    let mut p = [C, 0.0, C];
    let mut draw = || 0;
    let mut braked_at = None;
    for frame in 0..300u32 {
        if frame % 10 == 0 {
            m.update(&c, &b, 1.0, frame * 20, situation(p), &mut level);
        }
        let here = at(p);
        m.motions(&c, &here, &mut model, &[], clock(frame * 20), &mut draw)
            .unwrap();
        if let Some(q) = m.step(&c, 20, &here, &Flat).position() {
            p = q;
        }
        if braked_at.is_none() && m.braking {
            braked_at = Some(p);
        }
    }
    // It starts braking with at most b = s · 6.3 / 5 − 2 left (b ≤ 5.94)
    // and still reaches the end.
    let q = braked_at.expect("braked");
    assert!(end[2] - q[2] < 6.3 * 6.3 / 5.0 - 2.0, "{q:?}");
    assert!((p[2] - end[2]).abs() < 0.05, "{p:?}");
}
