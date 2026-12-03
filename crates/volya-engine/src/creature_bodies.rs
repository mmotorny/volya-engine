// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's stalkers' bodies (docs/behavior/character-bodies.md, cited by
//! section; `volya_engine_core::creature_body`): made and removed as the
//! scripts' objects come and go (2), each an object of the level's physics
//! world (4, `LevelPhysics::add_creature`), moving the walking stalkers (3):
//! the objects the nearest-object query gathers by their spheres (3.2), the
//! try's joining test a collision pass of the body alone in the world
//! (3.3), the drive stepped by the world's steps (3.4).
//!
//! Left to others: monsters' bodies (TODO(#1718)).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use crate::core::collision::CollisionWorld;
use crate::core::collision::body::{PlayerBody, WorldStep};
use crate::core::collision::geometry::{Vec3, length, sub};
use crate::core::config::Config;
use crate::core::creature_body::{
    CreatureBody, CreatureConfig, CreatureMovement, Stride, Surroundings,
};
use crate::core::physics::ode::character::Spacing;
use crate::core::stalker_movement::{Aim, Walk};
use crate::level_physics::LevelPhysics;
use crate::script::game_object::movement::{Creature, Sphere, StalkerBodies};

/// What the creatures' movements keep across their bodies while they are
/// online, by object id, and the sections' configurations read. The
/// bodies themselves are the physics world's ([`LevelPhysics`]).
#[derive(Default)]
pub struct CreatureBodies {
    movements: HashMap<u16, CreatureMovement>,
    /// The spacing a removed body left (4.3: remaking the body leaves the
    /// type as it is; its section's loading, at its next spawn, sets it).
    spacings: HashMap<u16, Spacing>,
    configs: HashMap<Vec<u8>, CreatureConfig>,
}

impl CreatureBodies {
    pub fn movement(&self, id: u16) -> Option<&CreatureMovement> {
        self.movements.get(&id)
    }
}

/// A frame's view of the level for the bodies ([`StalkerBodies`]).
pub struct FrameBodies<'a> {
    pub bodies: &'a mut CreatureBodies,
    pub system: &'a Config,
    pub world: Arc<CollisionWorld>,
    pub physics: &'a RefCell<LevelPhysics>,
    /// The player's body where it is ([`placed`]).
    pub player: Option<WorldStep>,
}

impl<'a> FrameBodies<'a> {
    pub fn new(
        bodies: &'a mut CreatureBodies,
        system: &'a Config,
        world: Arc<CollisionWorld>,
        physics: &'a RefCell<LevelPhysics>,
        player: Option<WorldStep>,
    ) -> Self {
        Self {
            bodies,
            system,
            world,
            physics,
            player,
        }
    }
}

/// The player's body's stand-in placed where the body is, between the
/// world's steps (the tries meet it there, 3.3).
pub fn placed(body: &PlayerBody) -> WorldStep {
    WorldStep {
        centre: body.centre(),
        ..body.world_step()
    }
}

impl StalkerBodies for FrameBodies<'_> {
    fn keep(&mut self, creatures: &[Creature]) -> Result<(), String> {
        let keep: HashMap<u16, (&[u8], Vec3)> = (creatures.iter())
            .filter_map(|c| Some((c.id, (c.body.as_deref()?, c.position))))
            .collect();
        let online = |id: &u16| creatures.iter().any(|c| c.id == *id);
        let mut physics = self.physics.borrow_mut();
        // 2.2: removed when it dies, is wounded, attached or offline; its
        // movement and spacing kept while it is online.
        let gone: Vec<u16> = (physics.creature_objects())
            .filter(|id| !keep.contains_key(id))
            .collect();
        for id in gone {
            if let Some(s) = physics.remove_creature(id) {
                self.bodies.spacings.insert(id, s);
            }
        }
        self.bodies.movements.retain(|id, _| online(id));
        self.bodies.spacings.retain(|id, _| online(id));
        let mut made: Vec<u16> = keep.keys().copied().collect();
        made.sort_unstable();
        for id in made {
            if physics.creature(id).is_some() {
                continue;
            }
            let (section, position) = keep[&id];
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
            let body = CreatureBody::new(&config, material, position);
            let spacing = match self.bodies.spacings.get(&id) {
                Some(&s) => s,
                None => config.spacing(true),
            };
            physics.add_creature(id, body, spacing);
            self.bodies.movements.entry(id).or_default();
        }
        Ok(())
    }

    fn has_body(&self, id: u16) -> bool {
        self.physics.borrow().creature(id).is_some()
    }

    fn walk(
        &mut self,
        id: u16,
        walk: Walk,
        aim: Option<&mut Aim>,
        dt: f32,
        spheres: &[Sphere],
    ) -> Option<[f32; 3]> {
        if matches!(walk, Walk::Skip) {
            return None;
        }
        // 3.2 item 1: no body, no move.
        let mut body = self.physics.borrow_mut().take_creature(id)?;
        let movement = self.bodies.movements.entry(id).or_default();
        let p = match walk {
            Walk::Skip => None,
            // 3.2 item 2: put there, its body left.
            Walk::Put(p) => Some(p),
            Walk::Stand => body.stand(movement, aim),
            Walk::Move {
                centre,
                target,
                velocity,
                speed,
                stop,
            } => {
                let mut around = Around {
                    id,
                    spheres,
                    physics: self.physics,
                    player: self.player,
                };
                let stride = Stride {
                    centre,
                    target,
                    velocity,
                    speed,
                };
                let p = body.walk(movement, &mut around, stride, aim, dt);
                if stop {
                    body.stop();
                }
                Some(p)
            }
        };
        self.physics.borrow_mut().put_creature(id, body);
        p
    }
}

/// The half size of the spatial index's top cell, m (3.2).
const TOP_HALF: f32 = 1024.0;

/// What one creature's walk finds around it.
struct Around<'a> {
    id: u16,
    spheres: &'a [Sphere],
    physics: &'a RefCell<LevelPhysics>,
    player: Option<WorldStep>,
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

    /// 3.3: the collision pass of its body's stand-in alone in the world.
    fn joins(&mut self, step: WorldStep) -> bool {
        self.physics
            .borrow_mut()
            .creature_joins(self.id, step, self.player)
    }
}

#[cfg(test)]
mod tests;
