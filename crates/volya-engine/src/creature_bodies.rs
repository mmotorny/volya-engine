// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's stalkers' bodies (docs/behavior/character-bodies.md, cited by
//! section; `volya_engine_core::creature_body`): made and removed as the
//! scripts' objects come and go (2), moving the walking stalkers (3) against
//! the level's mesh, the objects the nearest-object query gathers by their
//! spheres and the joining test of a try (3.2, 3.3).
//!
//! Left to others: monsters' bodies (TODO(#1718)); the bodies as objects
//! of the physics world, meeting the player and movable bodies (4,
//! TODO(#1716)).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::core::collision::CollisionWorld;
use crate::core::collision::body::Shapes;
use crate::core::collision::geometry::{Vec3, length, sub};
use crate::core::config::Config;
use crate::core::creature_body::{
    CreatureBody, CreatureConfig, CreatureMovement, Stride, Surroundings, joining_shapes,
};
use crate::core::physics::contacts::{bounds, overlap, union};
use crate::core::physics::ode::OdeSolver;
use crate::core::physics::shell::Shape;
use crate::core::stalker_movement::{Aim, Walk};
use crate::level_physics::LevelPhysics;
use crate::script::game_object::movement::{Creature, Sphere, StalkerBodies};

/// The bodies and the movements that keep their state, by object id, and
/// the sections' configurations read.
#[derive(Default)]
pub struct CreatureBodies {
    bodies: HashMap<u16, CreatureBody>,
    movements: HashMap<u16, CreatureMovement>,
    configs: HashMap<Vec<u8>, CreatureConfig>,
}

impl CreatureBodies {
    pub fn get(&self, id: u16) -> Option<&CreatureBody> {
        self.bodies.get(&id)
    }

    pub fn movement(&self, id: u16) -> Option<&CreatureMovement> {
        self.movements.get(&id)
    }

    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }
}

/// The player's body as the bodies meet it: its centre and shapes.
#[derive(Clone, Copy, Debug)]
pub struct PlayerShapes {
    pub centre: Vec3,
    pub shapes: Shapes,
}

/// A frame's view of the level for the bodies ([`StalkerBodies`]).
pub struct FrameBodies<'a> {
    pub bodies: &'a mut CreatureBodies,
    pub system: &'a Config,
    pub world: Arc<CollisionWorld>,
    pub physics: &'a RefCell<LevelPhysics>,
    pub player: Option<PlayerShapes>,
    /// The objects the query can gather, as the index recorded them.
    spheres: Vec<Sphere>,
}

impl<'a> FrameBodies<'a> {
    pub fn new(
        bodies: &'a mut CreatureBodies,
        system: &'a Config,
        world: Arc<CollisionWorld>,
        physics: &'a RefCell<LevelPhysics>,
        player: Option<PlayerShapes>,
    ) -> Self {
        Self {
            bodies,
            system,
            world,
            physics,
            player,
            spheres: Vec::new(),
        }
    }
}

impl StalkerBodies for FrameBodies<'_> {
    fn keep(&mut self, creatures: &[Creature], spheres: &[Sphere]) -> Result<(), String> {
        self.spheres = spheres.to_vec();
        let keep: HashMap<u16, (&[u8], Vec3)> = (creatures.iter())
            .filter_map(|c| Some((c.id, (c.body.as_deref()?, c.position))))
            .collect();
        // 2.2: removed when it dies, is wounded, attached or offline; its
        // movement kept while it is online.
        self.bodies.bodies.retain(|id, _| keep.contains_key(id));
        (self.bodies.movements).retain(|id, _| creatures.iter().any(|c| c.id == *id));
        for (&id, &(section, position)) in &keep {
            if self.bodies.bodies.contains_key(&id) {
                continue;
            }
            let config = match self.bodies.configs.get(section) {
                Some(c) => c.clone(),
                None => {
                    let name = String::from_utf8_lossy(section);
                    let s = (self.system.section(&name))
                        .ok_or_else(|| format!("no section [{name}]"))?;
                    let c = CreatureConfig::read(s).map_err(|e| e.to_string())?;
                    self.bodies.configs.insert(section.to_vec(), c.clone());
                    c
                }
            };
            // 2.1: the section's material, by name.
            let names = self.world.materials().iter().map(|m| m.name.as_str());
            let material = config.material_index(names).map_err(|e| e.to_string())?;
            self.bodies
                .bodies
                .insert(id, CreatureBody::new(&config, material, position));
            self.bodies.movements.entry(id).or_default();
        }
        Ok(())
    }

    fn has_body(&self, id: u16) -> bool {
        self.bodies.bodies.contains_key(&id)
    }

    fn walk(&mut self, id: u16, walk: Walk, aim: Option<&mut Aim>, dt: f32) -> Option<[f32; 3]> {
        match walk {
            Walk::Skip => None,
            // 3.2 item 2: put there, its body left.
            Walk::Put(p) => Some(p),
            Walk::Stand => {
                let body = self.bodies.bodies.get_mut(&id)?;
                let movement = self.bodies.movements.entry(id).or_default();
                body.stand(movement, &self.world, aim, dt)
            }
            Walk::Move {
                centre,
                target,
                velocity,
                speed,
                stop,
            } => {
                // 3.2 item 1: no body, no move.
                let mut body = self.bodies.bodies.remove(&id)?;
                let movement = self.bodies.movements.entry(id).or_default();
                let mut around = Around {
                    id,
                    spheres: &self.spheres,
                    bodies: &self.bodies.bodies,
                    physics: self.physics,
                    player: self.player,
                };
                let stride = Stride {
                    centre,
                    target,
                    velocity,
                    speed,
                };
                let p = body.walk(movement, &self.world, &mut around, stride, aim, dt);
                if stop {
                    body.stop();
                }
                self.bodies.bodies.insert(id, body);
                Some(p)
            }
        }
    }
}

/// The half size of the spatial index's top cell, m (3.2).
const TOP_HALF: f32 = 1024.0;

/// What one creature's walk finds around it.
struct Around<'a> {
    id: u16,
    spheres: &'a [Sphere],
    /// The other creatures' bodies (its own taken out).
    bodies: &'a HashMap<u16, CreatureBody>,
    physics: &'a RefCell<LevelPhysics>,
    player: Option<PlayerShapes>,
}

/// Whether any of `a` meets any of `b` by the library's colliders (none
/// when their bounding boxes are apart).
fn meet(solver: &mut OdeSolver, a: &[Shape], b: &[Shape]) -> bool {
    let reach = |s: &[Shape]| s.iter().map(bounds).reduce(|x, y| union(&x, &y));
    if let (Some(x), Some(y)) = (reach(a), reach(b))
        && !overlap(&x, &y)
    {
        return false;
    }
    let mut out = Vec::new();
    a.iter().any(|x| {
        b.iter().any(|y| {
            solver.pair_contacts(x, y, 1, &mut out);
            !out.is_empty()
        })
    })
}

impl Surroundings for Around<'_> {
    /// 3.2's query: an object other than the creature whose sphere's
    /// centre is nearer to `centre` than `radius` plus the sphere's radius.
    /// The index's box test drops none of these, save one whose cube
    /// doesn't lie in the index's top cell when the query box misses the
    /// cube of half size 2048 m about the origin.
    fn any_near(&mut self, centre: Vec3, radius: f32) -> bool {
        let top = |s: &Sphere| s.centre.iter().all(|c| c.abs() <= TOP_HALF - s.radius);
        let loose = centre.iter().all(|c| c.abs() <= 2.0 * TOP_HALF + radius);
        (self.spheres.iter()).any(|s| {
            s.id != self.id
                && length(sub(s.centre, centre)) < radius + s.radius
                && (loose || top(s))
        })
    }

    /// 3.3: the body's bottom sphere, torso cylinder and head sphere meeting
    /// a shell's geometry, the player's or another creature's body's
    /// shapes. TODO(#1716): the collision filter and the contact rules
    /// that decide which contacts are made.
    fn joins(&mut self, centre: Vec3, shapes: Shapes) -> bool {
        let own = joining_shapes(centre, shapes);
        let mut physics = self.physics.borrow_mut();
        if physics.meets_shells(&own) {
            return true;
        }
        let solver = physics.solver_mut();
        if let Some(p) = self.player
            && meet(solver, &own, &joining_shapes(p.centre, p.shapes))
        {
            return true;
        }
        (self.bodies.values()).any(|b| meet(solver, &own, &joining_shapes(b.centre(), b.shapes())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::collision::geometry::add;
    use crate::core::collision::{Cform, CformTriangle};
    use crate::formats::gamemtl::GameMaterial;
    use crate::formats::ltx;
    use crate::level_physics::PhysicsSettings;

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
        let materials = vec![
            GameMaterial {
                id: 0,
                ..GameMaterial::default()
            },
            GameMaterial {
                id: 1,
                name: "creatures\\human".into(),
                ..GameMaterial::default()
            },
        ];
        Arc::new(CollisionWorld::new(cform, materials).unwrap())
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

    fn player_at(feet: Vec3) -> PlayerShapes {
        let shapes = Shapes::of([0.35, 0.9, 0.35]);
        PlayerShapes {
            centre: [feet[0], feet[1] + shapes.r, feet[2]],
            shapes,
        }
    }

    struct Level {
        bodies: CreatureBodies,
        system: Config,
        world: Arc<CollisionWorld>,
        physics: RefCell<LevelPhysics>,
    }

    impl Level {
        fn new() -> Self {
            Self {
                bodies: CreatureBodies::default(),
                system: ltx::parse(SYSTEM).unwrap(),
                world: floor(),
                physics: RefCell::new(LevelPhysics::new(PhysicsSettings::default(), 0.0)),
            }
        }

        fn frame(&mut self, player: Option<PlayerShapes>) -> FrameBodies<'_> {
            FrameBodies::new(
                &mut self.bodies,
                &self.system,
                Arc::clone(&self.world),
                &self.physics,
                player,
            )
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
        let mut f = level.frame(None);
        let all = [
            creature(1, [0.0; 3], true),
            creature(2, [5.0, 0.0, 0.0], false),
        ];
        f.keep(&all, &[]).unwrap();
        assert!(f.has_body(1) && !f.has_body(2));
        // 2.1: the section's material, matched without regard to case.
        assert_eq!(f.bodies.get(1).unwrap().material(), 1);
        assert!(f.bodies.movement(1).unwrap().placed);
        // 2.2: dead, wounded, attached or offline: removed; the movement
        // stays while it is online.
        f.keep(&[creature(1, [0.0; 3], false)], &[]).unwrap();
        assert!(f.bodies.is_empty() && f.bodies.movement(1).is_some());
        f.keep(&[], &[]).unwrap();
        assert!(f.bodies.movement(1).is_none());
        let broken = |section: &[u8]| Creature {
            id: 3,
            position: [0.0; 3],
            body: Some(section.to_vec()),
        };
        assert!(f.keep(&[broken(b"broken")], &[]).is_err(), "a missing key");
        let unknown = f.keep(&[broken(b"unknown_material")], &[]);
        assert!(unknown.unwrap_err().contains("creatures\\nowhere"));
    }

    #[test]
    fn a_walk_without_a_body_does_not_move_it() {
        let mut level = Level::new();
        let mut f = level.frame(None);
        f.keep(&[creature(1, [0.0; 3], false)], &[]).unwrap();
        assert!(!f.has_body(1));
        assert_eq!(f.walk(1, Walk::Skip, Some(&mut aim()), 0.02), None);
        assert_eq!(f.walk(1, walk_x([0.0; 3], 1.8, 0.02), None, 0.02), None);
    }

    #[test]
    fn the_short_hop_puts_it_and_leaves_the_body() {
        let mut level = Level::new();
        let mut f = level.frame(None);
        f.keep(&[creature(1, [0.0; 3], true)], &[]).unwrap();
        let put = f.walk(1, Walk::Put([1.0, 0.0, 0.0]), None, 0.02);
        assert_eq!(put, Some([1.0, 0.0, 0.0]));
        let body = f.bodies.get(1).unwrap();
        assert_eq!(body.position(), [0.0; 3]);
        assert!(body.active());
    }

    #[test]
    fn alone_it_is_placed_where_the_walk_leads() {
        let mut level = Level::new();
        let mut f = level.frame(Some(player_at([10.0, 0.0, 0.0])));
        let spheres = [sphere(1, [0.0; 3]), sphere(0, [10.0, 0.0, 0.0])];
        f.keep(&[creature(1, [0.0; 3], true)], &spheres).unwrap();
        let walk = walk_x([0.0; 3], 1.8, 0.02);
        assert_eq!(f.walk(1, walk, Some(&mut aim()), 0.02), walk.position());
        assert!(!f.bodies.get(1).unwrap().active());
        // The recorded spheres stay as they were through the walks.
        assert_eq!(f.spheres[0], spheres[0]);
    }

    #[test]
    fn the_query_gathers_spheres_strictly_within_reach() {
        let physics = RefCell::new(LevelPhysics::new(PhysicsSettings::default(), 0.0));
        let bodies = HashMap::new();
        let far = Sphere {
            id: 2,
            centre: [3.0, 0.0, 0.0],
            radius: 1.0,
        };
        let spheres = [sphere(1, [0.0; 3]), far];
        let mut around = Around {
            id: 1,
            spheres: &spheres,
            bodies: &bodies,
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
        let mut f = level.frame(None);
        // Active: 2.5 m; the other's sphere (radius 1) 5 m from the step's
        // start and 3 m from where it leads.
        let other = Sphere {
            id: 2,
            centre: [5.0, 0.0, 0.0],
            radius: 1.0,
        };
        f.keep(&[creature(1, [0.0; 3], true)], &[other]).unwrap();
        let walk = Walk::Move {
            centre: [0.0; 3],
            target: [2.0, 0.0, 0.0],
            velocity: [1.8, 0.0, 0.0],
            speed: 1.8,
            stop: false,
        };
        assert_eq!(
            f.walk(1, walk, Some(&mut aim()), 0.02),
            Some([2.0, 0.0, 0.0])
        );
        assert!(!f.bodies.get(1).unwrap().active(), "placed, not tried");
    }

    #[test]
    fn the_player_in_its_way_makes_it_drive() {
        let mut level = Level::new();
        // The player's shapes overlap the stalker's: the try fails at once.
        let mut f = level.frame(Some(player_at([0.5, 0.0, 0.0])));
        let spheres = [sphere(0, [0.5, 0.0, 0.0])];
        f.keep(&[creature(1, [0.0; 3], true)], &spheres).unwrap();
        let mut p = [0.0; 3];
        let mut path = aim();
        for _ in 0..10 {
            p = f
                .walk(1, walk_x(p, 1.8, 0.02), Some(&mut path), 0.02)
                .unwrap();
        }
        let body = f.bodies.get(1).unwrap();
        assert!(body.active() && !f.bodies.movement(1).unwrap().placed);
        // Its velocity set to the walk's before the try (3.2 item 5), it
        // is driven at 1.8 m/s from the first step: 0.2 s, 0.36 m.
        assert!((p[0] - 0.36).abs() < 0.01, "{p:?}");
        assert_eq!(path.current, 0, "the search's segment");
    }

    #[test]
    fn near_another_creature_without_touching_it_tries_the_move() {
        let mut level = Level::new();
        let mut f = level.frame(None);
        let other = creature(2, [1.5, 0.0, 0.0], true);
        let spheres = [sphere(1, [0.0; 3]), sphere(2, [1.5, 0.0, 0.0])];
        f.keep(&[creature(1, [0.0; 3], true), other.clone()], &spheres)
            .unwrap();
        let p = f
            .walk(1, walk_x([0.0; 3], 1.8, 0.02), Some(&mut aim()), 0.02)
            .unwrap();
        assert!((p[0] - 0.036).abs() < 1e-3, "{p:?}");
        assert!(f.bodies.movement(1).unwrap().placed);
        // Remade within the other's shapes: the try fails and the body
        // drives.
        let p = [0.9, 0.0, 0.0];
        f.keep(&[creature(1, p, false), other.clone()], &spheres)
            .unwrap();
        f.keep(&[creature(1, p, true), other], &spheres).unwrap();
        f.walk(1, walk_x(p, 1.8, 0.02), Some(&mut aim()), 0.02)
            .unwrap();
        assert!(!f.bodies.movement(1).unwrap().placed);
    }
}
