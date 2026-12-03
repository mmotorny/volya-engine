// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The player's body against a movable box and other creatures' bodies in a
//! world over the library (physics-contacts.md 1, 2, 5, 7;
//! player-body-contacts.md 3.4, 3.5; character-bodies.md 3.3, 4).

use super::*;
use crate::collision::body::Shapes;
use crate::physics::{LIBRARY_ITERATIONS, World};
use volya_engine_formats::gamemtl::GameMaterial;

/// A box on a body of its own, as a shell's leaf.
struct Leaf {
    group: GroupId,
    body: BodyId,
    half: Vec3,
    woken: bool,
}

impl Leaf {
    fn geom(&self, solver: &OdeSolver) -> Option<Geom> {
        Some(Geom {
            shape: Shape::Box {
                axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
                centre: solver.position(self.body)?,
                half_size: self.half,
            },
            body: Some(self.body),
            material: 1,
            meets_level: false,
        })
    }
}

enum Thing {
    Leaf(Leaf, Option<Bounds>),
    Player(OdeCharacter),
}

impl Grouped for Thing {
    fn group(&self) -> GroupId {
        match self {
            Self::Leaf(l, _) => l.group,
            Self::Player(p) => p.group(),
        }
    }
    fn after_solve(&mut self, solver: &OdeSolver) {
        match self {
            Self::Leaf(l, b) => {
                *b = l
                    .geom(solver)
                    .map(|g| crate::physics::contacts::bounds(&g.shape))
            }
            Self::Player(p) => p.after_solve(solver),
        }
    }
    fn class(&self) -> Class {
        match self {
            Self::Leaf(..) => Class {
                word: 0x4,
                group: 0,
            },
            Self::Player(p) => p.class(),
        }
    }
    fn bounds(&self) -> Option<Bounds> {
        match self {
            Self::Leaf(_, b) => *b,
            Self::Player(p) => p.bounds(),
        }
    }
    fn geometries(&self, solver: &OdeSolver, out: &mut Vec<Geom>) {
        match self {
            Self::Leaf(l, _) => out.extend(l.geom(solver)),
            Self::Player(p) => p.geometries(solver, out),
        }
    }
    fn geometry_contact(&mut self, geom: usize, first: bool, d: &mut Draft) {
        if let Self::Player(p) = self {
            p.geometry_contact(geom, first, d);
        }
    }
    fn object_contact(&mut self, geom: usize, first: bool, d: &mut Draft) {
        if let Self::Player(p) = self {
            p.object_contact(geom, first, d);
        }
    }
    fn wake(&mut self, _: &OdeSolver) {
        if let Self::Leaf(l, _) = self {
            l.woken = true;
        }
    }
    fn spacing(&self) -> Option<Spacing> {
        match self {
            Self::Leaf(..) => None,
            Self::Player(p) => Grouped::spacing(p),
        }
    }
    fn set_spacing(&mut self, s: Spacing) {
        if let Self::Player(p) = self {
            p.set_spacing(s);
        }
    }
}

impl Object for Thing {
    fn kind(&self) -> Kind {
        match self {
            Self::Leaf(..) => Kind::Shell,
            Self::Player(_) => Kind::Character,
        }
    }
    fn has_geometry(&self) -> bool {
        true
    }
    fn height(&self) -> f32 {
        0.0
    }
    fn set_gravity(&mut self, _: bool) {}
    fn add_force(&mut self, _: Vec3) {}
    fn pre_step(&mut self, _: &Params) {}
    fn post_step(&mut self, _: &Params) -> bool {
        false
    }
}

fn materials() -> Vec<GameMaterial> {
    let m = |friction, spring| GameMaterial {
        friction,
        damping: 1.0,
        spring,
        ..GameMaterial::default()
    };
    // 0: the player's (`creatures\actor`'s factors), 1: the leaf's.
    vec![m(0.8, 0.8), m(1.0, 1.0)]
}

fn shapes() -> Shapes {
    Shapes::of([0.35, 0.9, 0.35])
}

/// The player's movement step: its centre at `x`, moving at `vx` along x.
fn step(x: f32, vx: f32) -> WorldStep {
    WorldStep {
        centre: [x, 0.35, 0.0],
        velocity: [vx, 0.0, 0.0],
        shapes: shapes(),
        mass: 80.0,
        material: 0,
        moving: true,
        direction: [1.0, 0.0, 0.0],
        step_assist: false,
        replacement: false,
        blocked: false,
        traction: 1.0,
        climbing: false,
        airborne: false,
    }
}

struct Setup {
    world: World<Thing, OdeSolver>,
    leaf: crate::physics::ObjectId,
    player: crate::physics::ObjectId,
    body: BodyId,
}

/// A leaf of 100 kg (half sizes 0.1, 1.3, 0.7) with its near face at
/// x = 0.5, resting (not active) or not; the player's body active.
fn setup(active_leaf: bool) -> Setup {
    setup_leaf(active_leaf, [0.6, 1.3, 0.0], [0.1, 1.3, 0.7])
}

/// A leaf of 100 kg centred at `at` with half sizes `half`.
fn setup_leaf(active_leaf: bool, at: Vec3, half: Vec3) -> Setup {
    let mut solver = OdeSolver::new();
    solver.set_materials(materials());
    let group = solver.add_group();
    let body = solver.add_sphere(group, at, 100.0, 0.5).unwrap();
    solver.set_gravity(body, false);
    let mut world = World::new(solver, 0.01, LIBRARY_ITERATIONS, -100.0);
    let character = world.solver_mut().add_character(80.0);
    let player = world.add(Thing::Player(character));
    world.activate(player).unwrap();
    let mut leaf = Leaf {
        group,
        body,
        half,
        woken: false,
    };
    let b = leaf
        .geom(world.solver())
        .map(|g| crate::physics::contacts::bounds(&g.shape));
    leaf.woken = false;
    let leaf = world.add(Thing::Leaf(leaf, b));
    if active_leaf {
        world.activate(leaf).unwrap();
    }
    Setup {
        world,
        leaf,
        player,
        body,
    }
}

fn run(s: &mut Setup, step: WorldStep) -> (Vec3, bool) {
    let r = react(s, step);
    (r.velocity, r.blocked)
}

fn react(s: &mut Setup, step: WorldStep) -> Reaction {
    let (p, solver) = s.world.with_solver(s.player);
    let Some(Thing::Player(p)) = p else {
        unreachable!()
    };
    p.set_step(solver, step);
    s.world.step(0, 10);
    let Some(Thing::Player(p)) = s.world.get_mut(s.player) else {
        unreachable!()
    };
    p.take_reaction()
}

/// 1.2, 4.2, 4.3, 7: the player's shapes pressing into the resting leaf
/// wake it, push it along +x and are pushed back.
#[test]
fn the_player_pushes_and_wakes_the_leaf() {
    let mut s = setup(false);
    assert!(!s.world.is_active(s.leaf));
    // The bottom sphere (r 0.35) and torso reach x = 0.51 at 0.16.
    let (dv, blocked) = run(&mut s, step(0.16, 1.0));
    assert!(s.world.is_active(s.leaf), "woken by a kept contact");
    let Some(Thing::Leaf(l, _)) = s.world.get(s.leaf) else {
        unreachable!()
    };
    assert!(l.woken);
    // The outer sphere (radius 0.7 at 0.875 above the centre) overlaps it.
    assert!(blocked);
    assert!(dv[0] < -0.1, "pushed back: {dv:?}");
    let v = s.world.solver().linear_velocity(s.body).unwrap();
    assert!(v[0] > 0.05, "the leaf pushed: {v:?}");
    // Momentum passes between the two (the contacts' softness aside).
    let p = 80.0 * dv[0] + 100.0 * v[0];
    assert!(p.abs() < 2.0, "{p}");
}

/// 4.3, 7 item 3: a thin leaf at the torso's height, which neither sphere
/// reaches, meets the torso cylinder alone (the game's cylinder–box):
/// woken, pushed along +x, the player pushed back.
#[test]
fn the_torso_meets_the_leaf() {
    let s = shapes();
    let (at, _) = s.torso();
    let y = 0.35 + at;
    // The bottom sphere's top and the head sphere's bottom are clear of it.
    assert!(0.7 < y - 0.05 && y + 0.05 < 0.35 + s.h - s.small_radius());
    let mut s = setup_leaf(false, [0.38, y, 0.0], [0.1, 0.05, 0.7]);
    let (dv, _) = run(&mut s, step(0.0, 1.0));
    assert!(s.world.is_active(s.leaf), "woken by the torso's contact");
    assert!(dv[0] < -0.01, "pushed back: {dv:?}");
    let v = s.world.solver().linear_velocity(s.body).unwrap();
    assert!(v[0] > 0.01, "the leaf pushed: {v:?}");
}

/// 1.1: away from the leaf, no contacts; the outer sphere alone only sets
/// "blocked" and does not wake it (physics-contacts.md 1.2, 7 item 5).
#[test]
fn the_outer_sphere_only_blocks() {
    let mut s = setup(false);
    let (dv, blocked) = run(&mut s, step(-3.0, 1.0));
    assert_eq!((dv, blocked), ([0.0; 3], false));
    // At 0: the outer sphere's reach (0.7) meets the face at 0.5, the
    // shapes' (0.35, torso and head 0.29) do not.
    let (dv, blocked) = run(&mut s, step(0.0, 1.0));
    assert!(blocked);
    assert_eq!(dv, [0.0; 3]);
    assert!(!s.world.is_active(s.leaf));
}

/// step-assistance-movable-bodies.md 2.1, 3.3: every contact with the leaf
/// sets the touch flag, the outer sphere's alone too; only those the rules
/// handle as made are counted.
#[test]
fn contacts_with_the_leaf_set_the_touch_flag() {
    let mut s = setup(false);
    let r = react(&mut s, step(-3.0, 1.0));
    assert!(!r.touch && r.made == 0);
    let r = react(&mut s, step(0.0, 1.0));
    assert!(r.touch && r.blocked, "{r:?}");
    assert_eq!(r.made, 0, "the outer sphere's are not counted");
    let r = react(&mut s, step(0.16, 1.0));
    assert!(r.touch && r.made > 0, "{r:?}");
    let r = react(&mut s, step(-3.0, 1.0));
    assert!(!r.touch && r.made == 0, "taken: {r:?}");
}

/// level-cform.md 6.3 with step-assistance-movable-bodies.md 4: the step
/// replacement acts on a movable body's contacts as on the level's (here
/// with "blocked" clear so far): the bottom sphere's contact with the
/// leaf's face, at its centre's height and against the movement, is pushed
/// straight up; with "blocked" set it is kept.
#[test]
fn the_replacement_acts_on_the_leaf() {
    let assisted = |blocked| WorldStep {
        replacement: true,
        blocked,
        step_assist: true,
        ..step(0.16, 1.0)
    };
    let mut s = setup(false);
    let r = react(&mut s, assisted(false));
    assert!(r.made > 0);
    // The outer sphere's contact sets "blocked" too, which keeps the
    // contacts handled after it in the step unreplaced; the bottom
    // sphere's comes first (the player's shapes' order).
    assert!(r.velocity[1] > 0.1, "pushed up: {r:?}");
    let mut s = setup(false);
    let r = react(&mut s, assisted(true));
    assert!(r.velocity[1].abs() < 0.05 && r.velocity[0] < -0.1, "{r:?}");
}

/// 1.2: an active leaf later in the active objects is collided in the
/// player's pass once per step: its contacts are the same as at rest.
#[test]
fn an_active_leaf_is_met_once() {
    let mut s = setup(true);
    let (dv, _) = run(&mut s, step(0.16, 1.0));
    let mut r = setup(false);
    let (dv2, _) = run(&mut r, step(0.16, 1.0));
    assert!((dv[0] - dv2[0]).abs() < 1e-4, "{dv:?} {dv2:?}");
}

/// 4.2: a pair's contacts point from the second geometry towards the
/// first, either way round, the game's cylinder colliders' too (4.3); two
/// cylinders get none (open, TODO(#1788)).
#[test]
fn pair_normals_point_to_the_first() {
    let mut s = OdeSolver::new();
    let sphere = Shape::Sphere {
        centre: [0.0, 0.45, 0.0],
        radius: 0.5,
    };
    let floor = Shape::Box {
        axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        centre: [0.0, -1.0, 0.0],
        half_size: [2.0, 1.0, 2.0],
    };
    let cyl = Shape::Cylinder {
        centre: [0.0, 0.48, 0.0],
        direction: [0.0, 1.0, 0.0],
        height: 1.0,
        radius: 0.3,
    };
    let mut out = Vec::new();
    for (a, b, up) in [
        (&sphere, &floor, 1.0),
        (&floor, &sphere, -1.0),
        (&cyl, &floor, 1.0),
        (&floor, &cyl, -1.0),
    ] {
        s.pair_contacts(a, b, 809, &mut out);
        assert!(!out.is_empty(), "{a:?} {b:?}");
        for c in &out {
            assert!((c.normal[1] - up).abs() < 1e-5, "{c:?}");
            assert!(c.depth > 0.0 && c.depth < 0.06, "{c:?}");
        }
    }
    // A sphere beside the cylinder, the sphere first: along +x.
    let beside = Shape::Sphere {
        centre: [0.75, 0.48, 0.0],
        radius: 0.5,
    };
    s.pair_contacts(&beside, &cyl, 809, &mut out);
    assert_eq!(out.len(), 1);
    assert!((out[0].normal[0] - 1.0).abs() < 1e-5, "{out:?}");
    s.pair_contacts(&cyl, &cyl, 809, &mut out);
    assert!(out.is_empty());
}

/// physics-contacts.md 5, player-body-contacts.md 1.2: the player's object
/// box is its collision space's, the four shapes' and, in single play, the
/// three restrictor cylinders': standing (box 0, `E.y` 1.8) from the feet
/// to 2.15 m above them, out to the outer sphere's 0.7 m.
#[test]
fn the_object_box_reaches_the_restrictor_cylinders() {
    let mut solver = OdeSolver::new();
    let mut c = solver.add_character(80.0);
    // The feet at 0: the body centre 0.35 above them.
    let feet = |b: Bounds| (b.0[1], b.1[1]);
    c.set_step(&mut solver, step(0.0, 0.0));
    let (low, high) = feet(c.bounds().unwrap());
    // The outer sphere's top: 0.35 + 2.5 · 0.35 + 2 · 0.35.
    assert!((high - 1.925).abs() < 1e-5 && low.abs() < 1e-5, "{high}");
    c.after_solve(&solver);
    c.set_restrictors(Restrictors {
        length: 1.8,
        radii: [0.55, 0.55, 0.1],
    });
    c.set_step(&mut solver, step(0.0, 0.0));
    let b = c.bounds().unwrap();
    let (low, high) = feet(b);
    assert!((high - 2.15).abs() < 1e-5 && low.abs() < 1e-5, "{high}");
    assert!(
        (b.1[0] - 0.7).abs() < 1e-5 && (b.0[2] + 0.7).abs() < 1e-5,
        "{b:?}"
    );
    // Wider cylinders than the outer sphere widen it.
    c.after_solve(&solver);
    c.set_restrictors(Restrictors {
        length: 1.8,
        radii: [0.9, 0.55, 0.1],
    });
    c.set_step(&mut solver, step(0.0, 0.0));
    let b = c.bounds().unwrap();
    assert!(
        (b.1[0] - 0.9).abs() < 1e-5 && (b.0[2] + 0.9).abs() < 1e-5,
        "{b:?}"
    );
}

/// The player's body at the origin with its restrictor cylinders
/// (`[actor]`'s radii 0.55, 0.55, 0.1; `E.y` 1.8) and another creature's
/// body of `spacing` with its centre at `x` on the same floor, resting.
struct Creatures {
    world: World<Thing, OdeSolver>,
    player: crate::physics::ObjectId,
    creature: crate::physics::ObjectId,
}

fn creatures(spacing: Spacing, x: f32) -> Creatures {
    let mut solver = OdeSolver::new();
    solver.set_materials(materials());
    let mut world = World::new(solver, 0.01, LIBRARY_ITERATIONS, -100.0);
    let mut p = world.solver_mut().add_character(80.0);
    p.set_restrictors(Restrictors {
        length: 1.8,
        radii: [0.55, 0.55, 0.1],
    });
    let player = world.add(Thing::Player(p));
    world.activate(player).unwrap();
    let c = world.solver_mut().add_creature(80.0, spacing);
    let creature = world.add(Thing::Player(c));
    world.activate(creature).unwrap();
    world.put_to_rest(creature);
    let mut s = Creatures {
        world,
        player,
        creature,
    };
    s.place(s.creature, standing(x));
    s
}

/// A creature standing still with its centre at `x`.
fn standing(x: f32) -> WorldStep {
    WorldStep {
        moving: false,
        direction: [0.0; 3],
        ..step(x, 0.0)
    }
}

impl Creatures {
    fn place(&mut self, id: crate::physics::ObjectId, step: WorldStep) {
        let (o, solver) = self.world.with_solver(id);
        let Some(Thing::Player(c)) = o else {
            unreachable!()
        };
        c.set_step(solver, step);
    }

    fn body(&mut self, id: crate::physics::ObjectId) -> &mut OdeCharacter {
        let Some(Thing::Player(c)) = self.world.get_mut(id) else {
            unreachable!()
        };
        c
    }

    /// A world step meeting the player's movement step `step`: the two
    /// reactions (the player's, the creature's).
    fn run(&mut self, step: WorldStep) -> (Reaction, Reaction) {
        self.place(self.player, step);
        if self.world.is_active(self.creature) {
            self.place(self.creature, standing(self.at()));
        }
        self.world.step(0, 10);
        let p = self.body(self.player).take_reaction();
        let c = self.body(self.creature).take_reaction();
        (p, c)
    }

    fn at(&self) -> f32 {
        match self.world.get(self.creature) {
            Some(Thing::Player(c)) => c.step.map_or(0.0, |s| s.centre[0]),
            _ => unreachable!(),
        }
    }

    fn spacing(&mut self) -> Spacing {
        self.body(self.creature).spacing()
    }
}

fn stalker() -> Spacing {
    Spacing {
        kind: SPACING_STALKER,
        requested: SPACING_STALKER,
        radius: 0.35,
        setting: false,
    }
}

/// player-body-contacts.md 3.5, character-bodies.md 4.2: a stalker whose
/// bottom sphere reaches into the kind-0 cylinder (its near side 0.45 m
/// from the player's axis, within 0.55) is switched to type 1, and the
/// kind-1 cylinder then holds the player back by a capped joint on the
/// player's body alone: the stalker's resting body is neither joined nor
/// woken.
#[test]
fn a_stalker_in_reach_is_switched_and_holds_the_player_alone() {
    let mut s = creatures(stalker(), 0.8);
    let (player, creature) = s.run(step(0.0, 1.0));
    let held = s.spacing();
    assert_eq!((held.kind, held.requested), (SPACING_HELD, SPACING_HELD));
    assert!(player.capped >= 1 && player.blocked, "{player:?}");
    assert!(player.velocity[0] < -0.1, "pushed back: {player:?}");
    assert_eq!(player.made, 0, "the cylinders' contacts reach no rules");
    assert!(!s.world.is_active(s.creature), "not woken");
    assert_eq!(creature.velocity, [0.0; 3]);
    // Once type 1, the kind-0 cylinder's contacts are not made: only the
    // kind-1 cylinder's hold it.
    let (player, _) = s.run(step(0.0, 0.0));
    assert!(player.capped >= 1, "{player:?}");
    assert_eq!(s.spacing().kind, SPACING_HELD);
}

/// player-body-contacts.md 3.5: a monster of type 3 meets the cylinders
/// only as a "blocked" source; out of the cylinders' reach, nothing.
#[test]
fn a_type_three_monster_only_blocks() {
    let none = Spacing {
        kind: SPACING_NONE,
        requested: SPACING_NONE,
        radius: 0.35,
        setting: true,
    };
    let mut s = creatures(none, 0.8);
    let (player, _) = s.run(step(0.0, 0.0));
    assert!(player.blocked && player.capped == 0, "{player:?}");
    assert!(player.velocity[0].abs() < 1e-6, "{player:?}");
    assert_eq!(s.spacing(), none);
    assert!(!s.world.is_active(s.creature));
    let mut s = creatures(none, 2.0);
    let (player, _) = s.run(step(0.0, 0.0));
    assert!(!player.blocked, "{player:?}");
}

/// player-body-contacts.md 3.4: the player's shapes pressing into a
/// creature's body (its setting on, type 2: no cylinder holds it at
/// 0.6 m) join both bodies: the creature's resting body is woken and
/// pushed, the player pushed back, and both bodies' rules handle the
/// contacts; character-bodies.md 4.1: the creature's touch flag is set and
/// its obstacle contact cleared.
#[test]
fn the_player_pushes_a_creatures_body() {
    let monster = Spacing {
        kind: SPACING_MEDIUM_MONSTER,
        requested: SPACING_MEDIUM_MONSTER,
        radius: 0.35,
        setting: true,
    };
    let mut s = creatures(monster, 0.6);
    let (player, creature) = s.run(step(0.0, 1.0));
    assert!(s.world.is_active(s.creature), "woken");
    assert!(player.made > 0 && player.capped == 0, "{player:?}");
    assert!(player.velocity[0] < -0.1, "{player:?}");
    assert!(creature.velocity[0] > 0.1, "{creature:?}");
    assert!(creature.touch && creature.characters && creature.made > 0);
    assert_eq!(s.spacing().kind, SPACING_MEDIUM_MONSTER);
}

/// The kind-0 rule (player-body-contacts.md 3.5): a type-0 body below
/// 1.5 × the kind-0 radius becomes type 1; a type-1 body above it
/// requests type 0, and takes it when the contact is at most 0.05 deep.
#[test]
fn the_kind_zero_rule() {
    let mut s = stalker();
    s.kind_zero_rule(0.55, 0.1);
    assert_eq!((s.kind, s.requested), (SPACING_HELD, SPACING_HELD));
    s.kind_zero_rule(0.55, 0.0);
    assert_eq!(s.kind, SPACING_HELD, "0.35 is below 0.825: it stays");
    let mut wide = Spacing { radius: 0.9, ..s };
    wide.kind_zero_rule(0.55, 0.1);
    assert_eq!((wide.kind, wide.requested), (SPACING_HELD, SPACING_STALKER));
    wide.kind_zero_rule(0.55, 0.05);
    assert_eq!(wide.kind, SPACING_STALKER);
    let mut big = Spacing {
        radius: 0.9,
        ..stalker()
    };
    big.kind_zero_rule(0.55, 0.0);
    assert_eq!(big.kind, SPACING_STALKER, "not below 0.825");
}

/// character-bodies.md 4.1: another creature's callback, after its rules,
/// zeroes the friction while its body moves or is airborne.
#[test]
fn a_moving_creatures_contacts_have_no_friction() {
    let mut solver = OdeSolver::new();
    let mut c = solver.add_creature(80.0, stalker());
    let draft = || Draft {
        contact: Contact {
            normal: [0.0, 1.0, 0.0],
            depth: 0.01,
            surface: super::super::Surface {
                mu: 0.8,
                soft_erp: 0.3,
                soft_cfm: 1e-6,
                ..Default::default()
            },
            ..Default::default()
        },
        made: true,
        materials: (0, 1),
        level: false,
        bodies: true,
        pass_through: (false, false),
        characters: (Some(stalker()), None),
        respaced: None,
        capped: None,
    };
    let friction = |c: &mut OdeCharacter, solver: &mut OdeSolver, step: WorldStep| {
        c.set_step(solver, step);
        let mut d = draft();
        c.object_contact(0, true, &mut d);
        c.after_solve(solver);
        d.contact.surface.mu
    };
    assert!(friction(&mut c, &mut solver, standing(0.0)) > 0.5);
    assert_eq!(friction(&mut c, &mut solver, step(0.0, 1.0)), 0.0);
    let airborne = WorldStep {
        airborne: true,
        ..standing(0.0)
    };
    assert_eq!(friction(&mut c, &mut solver, airborne), 0.0);
    // Not between two character bodies: no touch of its own beyond the
    // rules', its obstacle kept.
    assert!(!c.take_reaction().characters);
}

/// character-bodies.md 3.3: the try's joining test is the body's collision
/// pass alone with the filter and the callbacks: a stalker held only by
/// the player's kind-1 cylinder (a capped joint on the player alone) joins
/// no body; one reaching the player's shapes does.
#[test]
fn the_trial_pass_joins_only_by_made_contacts() {
    let mut s = creatures(stalker(), 0.8);
    s.run(step(0.0, 0.0));
    assert_eq!(s.spacing().kind, SPACING_HELD);
    s.place(s.player, standing(0.0));
    s.place(s.creature, standing(0.8));
    assert!(!s.world.trial_pass(s.creature));
    s.place(s.creature, standing(0.6));
    assert!(s.world.trial_pass(s.creature));
    // The pass made no joint and woke nothing.
    assert!(!s.world.is_active(s.creature));
}
