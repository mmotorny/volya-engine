// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The stalkers' bodies in a level's physics world on synthetic worlds
//! (character-bodies.md 2, 3, 4).

use super::*;
use crate::core::collision::body::{BodyConfig, StepInput};
use crate::core::collision::geometry::add;
use crate::core::collision::{Cform, CformTriangle};
use crate::core::movement::GRAVITY;
use crate::core::physics::ode::character::{SPACING_HELD, SPACING_STALKER};
use crate::core::physics::shell::{self, ItemBuild};
use crate::formats::gamemtl::{DYNAMIC, GameMaterial};
use crate::formats::ltx;
use crate::level_physics::PhysicsSettings;
use volya_engine_formats::model::transform;

const SYSTEM: &[u8] = b"[stalker]\n\
ph_box0_center = 0.0, 0.9, 0.0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.40, 0.6, 0.40\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
material = Creatures\\Human\n\
[broken]\nph_mass = 80\n\
[unknown_material]\n\
ph_box0_center = 0.0, 0.9, 0.0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.40, 0.6, 0.40\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
material = creatures\\nowhere\n";

/// The floor's, the stalkers', the player's and the crate's materials.
fn materials() -> Vec<GameMaterial> {
    let m = |id, name: &str, flags| GameMaterial {
        id,
        name: name.into(),
        flags,
        ..GameMaterial::default()
    };
    vec![
        m(0, "floor", 0),
        m(1, "creatures\\human", DYNAMIC),
        m(2, "creatures\\actor", DYNAMIC),
        m(3, "objects\\clothes", DYNAMIC),
    ]
}

fn floor() -> Arc<CollisionWorld> {
    let cform = Cform {
        bbox_min: [-50.0, 0.0, -50.0],
        bbox_max: [50.0, 0.0, 50.0],
        vertices: vec![
            [-50.0, 0.0, -50.0],
            [-50.0, 0.0, 50.0],
            [50.0, 0.0, 50.0],
            [50.0, 0.0, -50.0],
        ],
        triangles: [[0, 1, 2], [0, 2, 3]]
            .map(|vertices| CformTriangle {
                vertices,
                attributes: 0,
            })
            .to_vec(),
    };
    Arc::new(CollisionWorld::new(cform, materials()).unwrap())
}

fn creature(id: u16, position: Vec3, body: bool) -> Creature {
    Creature {
        id,
        position,
        body: body.then(|| b"stalker".to_vec()),
    }
}

/// A creature's sphere: radius 1 centred 0.9 m above its feet.
fn sphere(id: u16, position: Vec3) -> Sphere {
    Sphere {
        id,
        centre: add(position, [0.0, 0.9, 0.0]),
        radius: 1.0,
    }
}

/// The player's object.
const PLAYER: u16 = 0;

struct Level {
    bodies: CreatureBodies,
    system: Config,
    world: Arc<CollisionWorld>,
    physics: RefCell<LevelPhysics>,
    /// The player's body, when it is in the level.
    player: Option<PlayerBody>,
}

impl Level {
    fn new() -> Self {
        let world = floor();
        let mut physics = LevelPhysics::new(PhysicsSettings::default(), 0.0);
        physics.set_level(Arc::clone(&world));
        Self {
            bodies: CreatureBodies::default(),
            system: ltx::parse(SYSTEM).unwrap(),
            world,
            physics: RefCell::new(physics),
            player: None,
        }
    }

    /// The player's body (`[actor]`'s box, mass and restrictor radii)
    /// standing at `feet`, in the world.
    fn with_player(mut self, feet: Vec3) -> Self {
        let config = BodyConfig {
            boxes: [[0.35, 0.9, 0.35]; 3],
            mass: 80.0,
            restrictor_radii: [0.55, 0.55, 0.1],
        };
        let mut body = PlayerBody::new(config, feet);
        body.set_material(2);
        self.physics.get_mut().add_player(&config, PLAYER).unwrap();
        self.player = Some(body);
        self
    }

    fn frame(&mut self) -> FrameBodies<'_> {
        let player = self.player.as_ref().map(placed);
        FrameBodies::new(
            &mut self.bodies,
            &self.system,
            Arc::clone(&self.world),
            &self.physics,
            player,
        )
    }

    /// The world's steps of a frame of `dt`, each with the player's
    /// movement step when it is in the level (standing: gravity alone).
    fn steps(&mut self, dt: f32) {
        self.steps_walking(dt, false);
    }

    /// [`Self::steps`], the player walking along +x when `walking`: a
    /// drive of 25 m/s² while slower than 1.5 m/s (a stand-in for the
    /// movement's, player-movement.md 6.2).
    fn steps_walking(&mut self, dt: f32, walking: bool) {
        let mut physics = self.physics.borrow_mut();
        physics.begin_frame(dt, 0);
        if let Some(body) = &mut self.player {
            let input = StepInput {
                acceleration: if walking { [1.0, 0.0, 0.0] } else { [0.0; 3] },
                ..StepInput::default()
            };
            for _ in 0..(dt / 0.01).round() as u32 {
                body.begin_step(&self.world, &input);
                let drive = if walking && body.velocity()[0] < 1.5 {
                    25.0 * 80.0
                } else {
                    0.0
                };
                body.finish_step([drive, -GRAVITY * 80.0, 0.0], false);
                physics.player_step(body);
            }
        }
        physics.end_frame();
    }

    fn body(&self, id: u16) -> Option<CreatureBody> {
        self.physics.borrow().creature(id).cloned()
    }

    /// A crate: a box of half size 0.5 and `mass` kg resting on the floor
    /// with its centre at `x`, object 9.
    fn with_crate(self, x: f32, mass: f32) -> Self {
        let mut model = crate::level_physics::tests::item_model();
        let bone = &mut model.bones[0].physics;
        bone.shape.cuboid.half_size = [0.5; 3];
        bone.mass = mass;
        model.header.box_min = [-0.5; 3];
        model.header.box_max = [0.5; 3];
        let at = transform([x, 0.5, 0.0], [0.0; 3]);
        let s = shell::item(&model, ItemBuild::Item, at, &materials()).unwrap();
        (self.physics.borrow_mut().add_shell(9, &s, &model, false)).unwrap();
        self
    }
}

fn walk_x(from: Vec3, speed: f32, dt: f32) -> Walk {
    Walk::Move {
        centre: from,
        target: [from[0] + speed * dt, from[1], from[2]],
        velocity: [speed, 0.0, 0.0],
        speed,
        stop: false,
    }
}

fn aim() -> Aim {
    Aim {
        points: vec![[0.0, 0.0, 0.0], [20.0, 0.0, 0.0]],
        current: 0,
    }
}

#[test]
fn bodies_follow_the_living_stalkers() {
    let mut level = Level::new();
    let mut f = level.frame();
    let all = [
        creature(1, [0.0; 3], true),
        creature(2, [5.0, 0.0, 0.0], false),
    ];
    f.keep(&all).unwrap();
    assert!(f.has_body(1) && !f.has_body(2));
    // 2.1: the section's material, matched without regard to case; in the
    // world as a stalker's body: type 0, its setting off.
    assert_eq!(level.body(1).unwrap().material(), 1);
    let spacing = level.physics.borrow().creature_spacing(1).unwrap();
    assert_eq!((spacing.kind, spacing.setting), (SPACING_STALKER, false));
    let mut f = level.frame();
    assert!(f.bodies.movement(1).unwrap().placed);
    // 2.2: dead, wounded, attached or offline: removed; the movement
    // stays while it is online.
    f.keep(&[creature(1, [0.0; 3], false)]).unwrap();
    assert!(!f.has_body(1) && f.bodies.movement(1).is_some());
    f.keep(&[]).unwrap();
    assert!(f.bodies.movement(1).is_none());
    assert_eq!(f.physics.borrow().creature_objects().count(), 0);
    let broken = |section: &[u8]| Creature {
        id: 3,
        position: [0.0; 3],
        body: Some(section.to_vec()),
    };
    assert!(f.keep(&[broken(b"broken")]).is_err(), "a missing key");
    let unknown = f.keep(&[broken(b"unknown_material")]);
    assert!(unknown.unwrap_err().contains("creatures\\nowhere"));
}

#[test]
fn a_walk_without_a_body_does_not_move_it() {
    let mut level = Level::new();
    let mut f = level.frame();
    f.keep(&[creature(1, [0.0; 3], false)]).unwrap();
    assert!(!f.has_body(1));
    assert_eq!(f.walk(1, Walk::Skip, Some(&mut aim()), 0.02, &[]), None);
    assert_eq!(
        f.walk(1, walk_x([0.0; 3], 1.8, 0.02), None, 0.02, &[]),
        None
    );
}

#[test]
fn the_short_hop_puts_it_and_leaves_the_body() {
    let mut level = Level::new();
    let mut f = level.frame();
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let put = f.walk(1, Walk::Put([1.0, 0.0, 0.0]), None, 0.02, &[]);
    assert_eq!(put, Some([1.0, 0.0, 0.0]));
    let body = level.body(1).unwrap();
    assert_eq!(body.position(), [0.0; 3]);
    assert!(body.active());
}

#[test]
fn alone_it_is_placed_where_the_walk_leads() {
    let mut level = Level::new().with_player([10.0, 0.0, 0.0]);
    let spheres = [sphere(1, [0.0; 3]), sphere(PLAYER, [10.0, 0.0, 0.0])];
    let mut f = level.frame();
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let walk = walk_x([0.0; 3], 1.8, 0.02);
    assert_eq!(
        f.walk(1, walk, Some(&mut aim()), 0.02, &spheres),
        walk.position()
    );
    assert!(!level.body(1).unwrap().active());
}

#[test]
fn the_query_gathers_spheres_strictly_within_reach() {
    let physics = RefCell::new(LevelPhysics::new(PhysicsSettings::default(), 0.0));
    let far = Sphere {
        id: 2,
        centre: [3.0, 0.0, 0.0],
        radius: 1.0,
    };
    let spheres = [sphere(1, [0.0; 3]), far];
    let mut around = Around {
        id: 1,
        spheres: &spheres,
        physics: &physics,
        player: None,
    };
    // 3.2: nearer than the radius plus the sphere's, strictly; its own
    // sphere is never gathered.
    assert!(!around.any_near([0.0; 3], 2.0));
    assert!(around.any_near([0.0; 3], 2.001));
    around.id = 2;
    // The other's sphere: centred 0.9 m above its feet, radius 1.
    assert!(around.any_near([0.0, -0.05, 0.0], 0.0));
    assert!(!around.any_near([0.0, -0.2, 0.0], 0.0));
    // Outside the index's top cell, kept there: the query box must meet
    // the cube of half size 2048 m about the origin.
    let outside = [Sphere {
        id: 3,
        centre: [3000.0, 0.0, 0.0],
        radius: 1.0,
    }];
    around.spheres = &outside;
    assert!(!around.any_near([3000.5, 0.0, 0.0], 2.0));
    let edge = [Sphere {
        id: 3,
        centre: [2050.0, 0.0, 0.0],
        radius: 1.0,
    }];
    around.spheres = &edge;
    assert!(around.any_near([2049.5, 0.0, 0.0], 2.0));
}

#[test]
fn the_query_is_about_the_step_start_not_where_it_leads() {
    let mut level = Level::new();
    let mut f = level.frame();
    // Active: 2.5 m; the other's sphere (radius 1) 5 m from the step's
    // start and 3 m from where it leads.
    let other = Sphere {
        id: 2,
        centre: [5.0, 0.0, 0.0],
        radius: 1.0,
    };
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let walk = Walk::Move {
        centre: [0.0; 3],
        target: [2.0, 0.0, 0.0],
        velocity: [1.8, 0.0, 0.0],
        speed: 1.8,
        stop: false,
    };
    assert_eq!(
        f.walk(1, walk, Some(&mut aim()), 0.02, &[other]),
        Some([2.0, 0.0, 0.0])
    );
    assert!(!level.body(1).unwrap().active(), "placed, not tried");
}

/// The frames of a stalker walking along +x at 1.8 m/s from `from` for
/// `frames` frames of 0.02 s, the world stepped after each; its positions.
fn walk_frames(level: &mut Level, from: Vec3, frames: usize, others: &[Sphere]) -> Vec<Vec3> {
    let mut path = aim();
    let mut p = from;
    let mut seen = Vec::new();
    for _ in 0..frames {
        let mut spheres = vec![sphere(1, p)];
        spheres.extend_from_slice(others);
        let mut f = level.frame();
        p = f
            .walk(1, walk_x(p, 1.8, 0.02), Some(&mut path), 0.02, &spheres)
            .unwrap();
        level.steps(0.02);
        seen.push(p);
    }
    seen
}

#[test]
fn the_player_in_its_way_makes_it_drive() {
    // The player's shapes overlap the stalker's: the try's pass joins the
    // player's body at once, and the body is driven by the world's steps.
    let mut level = Level::new().with_player([0.5, 0.0, 0.0]);
    level.frame().keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let player = [sphere(PLAYER, [0.5, 0.0, 0.0])];
    walk_frames(&mut level, [0.0; 3], 1, &player);
    let body = level.body(1).unwrap();
    assert!(body.active() && !level.bodies.movement(1).unwrap().placed);
}

#[test]
fn near_another_creature_without_touching_it_tries_the_move() {
    let mut level = Level::new();
    let other = creature(2, [1.5, 0.0, 0.0], true);
    let spheres = [sphere(1, [0.0; 3]), sphere(2, [1.5, 0.0, 0.0])];
    let mut f = level.frame();
    f.keep(&[creature(1, [0.0; 3], true), other.clone()])
        .unwrap();
    let p = f
        .walk(
            1,
            walk_x([0.0; 3], 1.8, 0.02),
            Some(&mut aim()),
            0.02,
            &spheres,
        )
        .unwrap();
    assert!((p[0] - 0.036).abs() < 1e-3, "{p:?}");
    assert!(f.bodies.movement(1).unwrap().placed);
    // Remade within the other's shapes: the try's pass joins the other's
    // body and the body drives.
    let p = [0.9, 0.0, 0.0];
    f.keep(&[creature(1, p, false), other.clone()]).unwrap();
    f.keep(&[creature(1, p, true), other]).unwrap();
    f.walk(1, walk_x(p, 1.8, 0.02), Some(&mut aim()), 0.02, &spheres)
        .unwrap();
    assert!(!f.bodies.movement(1).unwrap().placed);
}

/// Done when of #1716 (character-bodies.md 3.3, 3.4, 4.1): a stalker
/// walking into a heavy crate is held by it: its try's pass joins the
/// crate's body, and driven it meets the crate in the world's steps.
#[test]
fn a_stalker_walking_into_a_crate_is_held_by_it() {
    // The crate's near face at x = 1.5.
    let mut level = Level::new().with_crate(2.0, 100_000.0);
    level.frame().keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let crate_sphere = Sphere {
        id: 9,
        centre: [2.0, 0.5, 0.0],
        radius: 0.87,
    };
    let seen = walk_frames(&mut level, [0.0; 3], 150, &[crate_sphere]);
    let last = *seen.last().unwrap();
    // The bottom sphere (r 0.35) against the face: the feet at 1.15. As
    // the crate settles its face tilts a little, and the bottom sphere's
    // contacts whose normal then points down are dropped
    // (player-body-contacts.md 2.2, rule 2): a few centimetres more, until
    // the torso meets it.
    let far = seen.iter().map(|p| p[0]).fold(0.0, f32::max);
    assert!(far < 1.25, "{far} {last:?}");
    assert!(last[0] > 1.1 && last[0] < 1.2, "held at the face: {last:?}");
    assert!(level.body(1).unwrap().active());
}

/// Done when of #1716 (player-body-contacts.md 3.5, character-bodies.md
/// 4.2): a stalker walking into the standing player is switched to type 1
/// by the kind-0 cylinder and does not walk through the player: their
/// axes stay apart.
#[test]
fn a_stalker_walking_into_the_player_does_not_pass_through() {
    let feet = [2.0, 0.0, 0.0];
    let mut level = Level::new().with_player(feet);
    level.frame().keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let mut path = aim();
    let mut p = [0.0; 3];
    let mut closest = f32::INFINITY;
    for _ in 0..150 {
        let at = level.player.as_ref().unwrap().position();
        let spheres = [sphere(1, p), sphere(PLAYER, at)];
        let mut f = level.frame();
        p = f
            .walk(1, walk_x(p, 1.8, 0.02), Some(&mut path), 0.02, &spheres)
            .unwrap();
        level.steps(0.02);
        let at = level.player.as_ref().unwrap().position();
        let body = level.body(1).unwrap().position();
        closest = closest.min(at[0] - body[0]);
    }
    let spacing = level.physics.borrow().creature_spacing(1).unwrap();
    assert_eq!(spacing.kind, SPACING_HELD);
    // Their bottom spheres (0.35 each) meet at 0.7 between the axes.
    assert!(closest > 0.6, "{closest}");
}

/// The user's report on #1716 (player-body-contacts.md 3.5,
/// character-bodies.md 4.2): the player walking into a standing stalker
/// is held by the kind-1 cylinder, 0.55 m from its axis to the stalker's
/// bottom sphere, the stalker's resting body not pushed.
#[test]
fn the_player_walking_into_a_standing_stalker_is_held() {
    let mut level = Level::new().with_player([0.0; 3]);
    let stalker = [2.0, 0.0, 0.0];
    level.frame().keep(&[creature(1, stalker, true)]).unwrap();
    // Nothing near: placed where it stands, its body switched off.
    let mut f = level.frame();
    f.walk(1, walk_x(stalker, 0.0, 0.02), None, 0.02, &[]);
    assert!(!level.body(1).unwrap().active());
    let mut furthest: f32 = 0.0;
    for _ in 0..150 {
        level.steps_walking(0.02, true);
        furthest = furthest.max(level.player.as_ref().unwrap().position()[0]);
    }
    let spacing = level.physics.borrow().creature_spacing(1).unwrap();
    assert_eq!(spacing.kind, SPACING_HELD);
    // The stalker's bottom sphere at 2 − 0.35: the player's axis held near
    // 1.65 − 0.55.
    assert!(furthest < 1.15, "{furthest}");
    assert!(furthest > 1.0, "{furthest}");
    let body = level.body(1).unwrap();
    assert!(!body.active() && body.position() == stalker);
}

/// character-bodies.md 4.3: the spacing type a body got stays when the
/// body is removed and made again while the creature is online; going
/// offline drops it (its section is loaded again at its next spawn).
#[test]
fn the_spacing_type_outlives_the_body() {
    let mut level = Level::new();
    let mut f = level.frame();
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    f.bodies.spacings.clear();
    f.physics.borrow_mut().remove_creature(1);
    let held = Spacing {
        kind: SPACING_HELD,
        requested: SPACING_HELD,
        radius: 0.35,
        setting: false,
    };
    f.bodies.spacings.insert(1, held);
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    assert_eq!(f.physics.borrow().creature_spacing(1), Some(held));
    f.keep(&[creature(1, [0.0; 3], false)]).unwrap();
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    assert_eq!(f.physics.borrow().creature_spacing(1), Some(held));
    f.keep(&[]).unwrap();
    f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
    let spacing = f.physics.borrow().creature_spacing(1).unwrap();
    assert_eq!(spacing.kind, SPACING_STALKER);
}
