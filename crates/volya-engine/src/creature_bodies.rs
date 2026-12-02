// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's stalkers' bodies (docs/behavior/character-bodies.md, cited by
//! section; `volya_engine_core::creature_body`): made and removed as the
//! scripts' objects come and go (2), moving the walking stalkers (3) against
//! the level's mesh, the other objects found by the nearest-object query
//! and the joining test of a try (3.2, 3.3).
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
    CreatureBody, CreatureConfig, Stride, Surroundings, joining_shapes,
};
use crate::core::physics::contacts::{bounds, overlap, union};
use crate::core::physics::ode::OdeSolver;
use crate::core::physics::shell::Shape;
use crate::core::stalker_movement::{Aim, Walk};
use crate::level_physics::LevelPhysics;
use crate::script::game_object::movement::{Creature, StalkerBodies};

/// The bodies, by object id, and the sections' configurations read.
#[derive(Default)]
pub struct CreatureBodies {
    bodies: HashMap<u16, CreatureBody>,
    configs: HashMap<Vec<u8>, CreatureConfig>,
}

impl CreatureBodies {
    pub fn get(&self, id: u16) -> Option<&CreatureBody> {
        self.bodies.get(&id)
    }

    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }
}

/// The player's body as the bodies meet it: its feet, centre and shapes.
#[derive(Clone, Copy, Debug)]
pub struct PlayerShapes {
    pub feet: Vec3,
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
    /// The online creatures' positions, as they move.
    creatures: Vec<(u16, Vec3)>,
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
            creatures: Vec::new(),
        }
    }
}

impl StalkerBodies for FrameBodies<'_> {
    fn keep(&mut self, creatures: &[Creature]) -> Result<(), String> {
        self.creatures = creatures.iter().map(|c| (c.id, c.position)).collect();
        let keep: HashMap<u16, (&[u8], Vec3)> = (creatures.iter())
            .filter_map(|c| Some((c.id, (c.body.as_deref()?, c.position))))
            .collect();
        // 2.2: removed when it dies, is wounded, attached or offline.
        self.bodies.bodies.retain(|id, _| keep.contains_key(id));
        for (&id, &(section, position)) in &keep {
            if self.bodies.bodies.contains_key(&id) {
                continue;
            }
            let config = match self.bodies.configs.get(section) {
                Some(c) => *c,
                None => {
                    let name = String::from_utf8_lossy(section);
                    let s = (self.system.section(&name))
                        .ok_or_else(|| format!("no section [{name}]"))?;
                    let c = CreatureConfig::read(s).map_err(|e| e.to_string())?;
                    self.bodies.configs.insert(section.to_vec(), c);
                    c
                }
            };
            // 2.1.
            self.bodies
                .bodies
                .insert(id, CreatureBody::new(&config, position));
        }
        Ok(())
    }

    fn walk(&mut self, id: u16, walk: Walk, aim: Option<Aim>, dt: f32) -> Option<[f32; 3]> {
        let moved = match walk {
            // character-bodies.md's review gap (TODO(#1520)): put there
            // without the body.
            Walk::Put(p) => Some(p),
            Walk::Stand => {
                let body = self.bodies.bodies.get_mut(&id)?;
                body.stand(&self.world, aim, dt)
            }
            Walk::Move {
                target,
                velocity,
                speed,
                stop,
            } => {
                // 3.2: no body, no move.
                let mut body = self.bodies.bodies.remove(&id)?;
                let mut around = Around {
                    id,
                    creatures: &self.creatures,
                    bodies: &self.bodies.bodies,
                    physics: self.physics,
                    player: self.player,
                };
                let stride = Stride {
                    target,
                    velocity,
                    speed,
                };
                let p = body.walk(&self.world, &mut around, stride, aim, dt);
                if stop {
                    body.stop();
                }
                self.bodies.bodies.insert(id, body);
                Some(p)
            }
        };
        if let Some(p) = moved
            && let Some(c) = self.creatures.iter_mut().find(|c| c.0 == id)
        {
            c.1 = p;
        }
        moved
    }
}

/// What one creature's walk finds around it.
struct Around<'a> {
    id: u16,
    creatures: &'a [(u16, Vec3)],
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
    /// 3.2 item 1: the player, the other online creatures and the shells.
    /// TODO(#1719): how the query measures an object's distance is
    /// unestablished: here the distance to a creature's feet and to a
    /// shell's nearest box.
    fn any_near(&mut self, centre: Vec3, radius: f32) -> bool {
        let within = |p: Vec3| length(sub(p, centre)) <= radius;
        if self.player.is_some_and(|p| within(p.feet)) {
            return true;
        }
        if (self.creatures.iter()).any(|&(id, p)| id != self.id && within(p)) {
            return true;
        }
        let mut near = false;
        self.physics.borrow().each_box(|_, b| {
            near |= b.distance(centre) <= radius;
        });
        near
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
    use crate::core::collision::{Cform, CformTriangle};
    use crate::formats::gamemtl::GameMaterial;
    use crate::formats::ltx;
    use crate::level_physics::PhysicsSettings;

    const SYSTEM: &[u8] = b"[stalker]\n\
ph_box0_center = 0.0, 0.9, 0.0\nph_box0_size = 0.35, 0.9, 0.35\n\
ph_box1_center = 0.0, 0.6, 0.0\nph_box1_size = 0.40, 0.6, 0.40\n\
ph_crash_speed_min = 10\nph_crash_speed_max = 30\nph_mass = 80\n\
[broken]\nph_mass = 80\n";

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
        let materials = vec![GameMaterial {
            id: 0,
            ..GameMaterial::default()
        }];
        Arc::new(CollisionWorld::new(cform, materials).unwrap())
    }

    fn creature(id: u16, position: Vec3, body: bool) -> Creature {
        Creature {
            id,
            position,
            body: body.then(|| b"stalker".to_vec()),
        }
    }

    fn player_at(feet: Vec3) -> PlayerShapes {
        let shapes = Shapes::of([0.35, 0.9, 0.35]);
        PlayerShapes {
            feet,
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
            target: [from[0] + speed * dt, from[1], from[2]],
            velocity: [speed, 0.0, 0.0],
            speed,
            stop: false,
        }
    }

    const AIM: Aim = Aim {
        current: [0.0, 0.0, 0.0],
        next: Some([20.0, 0.0, 0.0]),
        points: 2,
    };

    #[test]
    fn bodies_follow_the_living_stalkers() {
        let mut level = Level::new();
        let mut f = level.frame(None);
        let all = [
            creature(1, [0.0; 3], true),
            creature(2, [5.0, 0.0, 0.0], false),
        ];
        f.keep(&all).unwrap();
        assert!(f.bodies.get(1).is_some() && f.bodies.get(2).is_none());
        // 2.2: dead, wounded, attached or offline: removed.
        f.keep(&[creature(1, [0.0; 3], false)]).unwrap();
        assert!(f.bodies.is_empty());
        let broken = Creature {
            id: 3,
            position: [0.0; 3],
            body: Some(b"broken".to_vec()),
        };
        assert!(f.keep(&[broken]).is_err(), "a missing key is fatal");
    }

    #[test]
    fn a_walk_without_a_body_does_not_move_it() {
        let mut level = Level::new();
        let mut f = level.frame(None);
        f.keep(&[creature(1, [0.0; 3], false)]).unwrap();
        assert_eq!(
            f.walk(1, walk_x([0.0; 3], 1.8, 0.02), Some(AIM), 0.02),
            None
        );
        // The short hop's put needs none (TODO(#1520)).
        let put = f.walk(1, Walk::Put([1.0, 0.0, 0.0]), None, 0.02);
        assert_eq!(put, Some([1.0, 0.0, 0.0]));
    }

    #[test]
    fn alone_it_is_placed_where_the_walk_leads() {
        let mut level = Level::new();
        let mut f = level.frame(Some(player_at([10.0, 0.0, 0.0])));
        f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
        let walk = walk_x([0.0; 3], 1.8, 0.02);
        assert_eq!(f.walk(1, walk, Some(AIM), 0.02), walk.position());
        assert!(!f.bodies.get(1).unwrap().active());
    }

    #[test]
    fn the_player_in_its_way_makes_it_drive() {
        let mut level = Level::new();
        // The player's shapes overlap the stalker's: the try fails at once.
        let mut f = level.frame(Some(player_at([0.5, 0.0, 0.0])));
        f.keep(&[creature(1, [0.0; 3], true)]).unwrap();
        let mut p = [0.0; 3];
        for _ in 0..10 {
            p = f.walk(1, walk_x(p, 1.8, 0.02), Some(AIM), 0.02).unwrap();
        }
        let body = f.bodies.get(1).unwrap();
        assert!(body.active() && !body.placed());
        // Its velocity set to the walk's before the try (3.2 item 3), it
        // is driven at 1.8 m/s from the first step: 0.2 s, 0.36 m.
        assert!((p[0] - 0.36).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn near_another_creature_without_touching_it_tries_the_move() {
        let mut level = Level::new();
        let mut f = level.frame(None);
        let other = creature(2, [1.5, 0.0, 0.0], true);
        f.keep(&[creature(1, [0.0; 3], true), other.clone()])
            .unwrap();
        let p = f
            .walk(1, walk_x([0.0; 3], 1.8, 0.02), Some(AIM), 0.02)
            .unwrap();
        assert!((p[0] - 0.036).abs() < 1e-3, "{p:?}");
        assert!(f.bodies.get(1).unwrap().placed());
        // Remade within the other's shapes: the try fails and the body
        // drives.
        let p = [0.9, 0.0, 0.0];
        f.keep(&[creature(1, p, false), other.clone()]).unwrap();
        f.keep(&[creature(1, p, true), other]).unwrap();
        f.walk(1, walk_x(p, 1.8, 0.02), Some(AIM), 0.02).unwrap();
        assert!(!f.bodies.get(1).unwrap().placed());
    }
}
