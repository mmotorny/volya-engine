// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A hit arriving at a creature, killing and dying
//! (docs/behavior/creature-hits.md, cited by section) over the engine
//! objects: the rules are core's [`volya_engine_core::creature_hits`]; here
//! the objects give them their state and take their outcome. A creature's
//! health is its entity's; its hit state ([`super::GameObject::hits`])
//! keeps the rest.
//!
//! Left to other issues:
//! - TODO(#1132): a stalker's "allowed" (4.2) also needs its active
//!   weapon's animation slot (the combat set is kept, stalker-combat.md
//!   2.3), so no stalker becomes critically wounded; the start's
//!   global-slot function and property 29 in the root's stored set then
//!   (4.2) and the hitter's `sound_enemy_critically_wounded` (3.5 item 5,
//!   TODO(#1850)).
//! - TODO(#961): a monster's motion control (4.3 "allowed", the hit effect
//!   motion of 5.5): never allowed here.
//! - TODO(#972): a monster in a jump (3.2), its morale (5.5) and its squad
//!   (6.3): never in a jump here.
//! - TODO(#1809): a monster's own hit memory (5.5, CM 8.4), with its side
//!   ([`volya_engine_core::creature_hits::monster_side`]), and a neutral
//!   hitter entered as an enemy.
//! - TODO(#1811): the sound a monster's hearing gets from its hitter (5.5).
//! - TODO(#1910): a monster's `sound_take_damage` (5.5 item 2), whose
//!   delays CH-25 6 doesn't give: not played.
//! - TODO(#1850): the killer's `sound_enemy_killed_or_wounded` (6.3),
//!   whose combat-planner actions are unestablished.
//! - TODO(#1851): the burn effect, blood drops and blood marks (5.1 steps
//!   4, 5).
//! - TODO(#1852): the hit's physics (5.1 step 9).
//! - TODO(#981): the relations registry's records of hits and kills (5.1
//!   step 10, 6.3 item 1).
//! - TODO(#1853): a dying stalker's ammunition destroyed (6.3).
//! - TODO(#982): killing by the scheduled update's condition update (6.1).

use volya_engine_core::creature_hits::{CreatureKind, HitContext, HitEvent, Hitter};

use super::callbacks::ObjectEvent;
use super::{GameObject, Kinds};
use crate::loader::Scripts;
use crate::object_factory::class_id;
use crate::sound::ScriptSounds;
use crate::sound::creatures::Times;
use crate::sound::creatures::requests::stalker;
use crate::{Error, ErrorKind};

fn alive(o: &GameObject) -> bool {
    o.entity.as_ref().is_some_and(|e| e.health > 0.0)
}

/// A sound request's error: S1 5's fatal error.
fn sound_error(message: String) -> Error {
    Error {
        kind: ErrorKind::Fatal,
        message,
    }
}

impl Scripts {
    /// Runs `f` on the sounds and the objects, when the sound is
    /// registered.
    fn creature_sound(
        &self,
        f: impl FnOnce(&mut ScriptSounds, &super::GameObjects) -> Result<(), String>,
    ) -> Result<(), Error> {
        let (Some(sounds), Ok(objects)) = (self.script_sounds(), self.game_objects()) else {
            return Ok(());
        };
        let objects = objects.borrow();
        f(&mut sounds.borrow_mut(), &objects).map_err(sound_error)
    }
}

/// The axes of `o`'s placement.
fn axes(o: &GameObject) -> [[f32; 3]; 3] {
    let p = &o.placement;
    [
        [p[0][0], p[0][1], p[0][2]],
        [p[1][0], p[1][1], p[1][2]],
        [p[2][0], p[2][1], p[2][2]],
    ]
}

impl Scripts {
    /// The hit event `hit` arriving at its target (sections 3, 5): nothing
    /// for an object without a hit state. Its hit signal reaches a
    /// stalker's memory, which raises script callback 16 (5.5). Returns
    /// the killer id when the hit kills it (5.1 step 8), for
    /// [`Scripts::creature_kill`].
    pub fn creature_hit(&mut self, hit: &HitEvent) -> Result<Option<u16>, Error> {
        let objects = self.game_objects()?;
        let now = self.registered()?.services.borrow().device.time_global();
        let target = hit.target;
        let (kind, hitter) = {
            let o = objects.borrow();
            let Some(kind) = o
                .get(target)
                .and_then(|t| t.hits.as_ref())
                .map(|h| h.config.kind)
            else {
                return Ok(None);
            };
            let hitter = o.get(hit.hitter).map(|h| Hitter {
                id: hit.hitter,
                living: h.kinds.has(Kinds::LIVING),
                alive: alive(h),
                stalker: h.kinds.has(Kinds::STALKER),
                enemy: false,
            });
            (kind, hitter)
        };
        // Q 4: the relation codes 2 and 3 are `enemy`; relations not
        // registered give none.
        let hitter = hitter.map(|h| Hitter {
            enemy: kind == CreatureKind::Stalker
                && h.living
                && h.id != target
                && matches!(self.relation_between(target, h.id), Ok(2 | 3)),
            ..h
        });
        let (out, signal_to_memory) = {
            let mut o = objects.borrow_mut();
            let Some(t) = o.get_mut(target) else {
                return Ok(None);
            };
            let Some(mut hits) = t.hits.take() else {
                return Ok(None);
            };
            let entity = t.entity.clone().unwrap_or_default();
            if let Some(c) = &t.conditions {
                hits.conditions.power = c.power;
                hits.conditions.radiation = c.radiation;
                hits.conditions.psy_health = c.psy_health;
            }
            hits.conditions.health = entity.health;
            hits.conditions.max_health = entity.max_health;
            let ctx = HitContext {
                now,
                own_id: target,
                invulnerable: t.fighter.as_ref().is_some_and(|f| f.invulnerable),
                wounded: t.stalker.as_ref().is_some_and(|s| s.wounded),
                in_jump: false,
                critical_allowed: false,
                can_be_harmed: t.conditions.as_ref().is_none_or(|c| c.may_be_harmed),
                dead_recorded: entity.death_time != 0 || entity.killer.is_some(),
                axes: axes(t),
                hitter,
            };
            let out = hits.hit(hit, &ctx);
            if let Some(e) = t.entity.as_mut() {
                e.health = hits.conditions.health;
            }
            if let Some(c) = t.conditions.as_mut() {
                c.power = hits.conditions.power;
                c.radiation = hits.conditions.radiation;
                c.psy_health = hits.conditions.psy_health;
                c.wounds = (hits.conditions.wounds.0.iter())
                    .map(|w| w.amounts)
                    .collect();
            }
            let critical = &hits.critical;
            let wounded =
                critical.wound.is_some() && (kind != CreatureKind::Stalker || critical.property);
            if let Some(f) = t.fighter.as_mut() {
                f.critically_wounded = wounded;
            }
            t.hits = Some(hits);
            let memory = kind == CreatureKind::Stalker && alive(t) && !t.destroying;
            (out, memory)
        };
        // 3.5 item 3: `sound_hit`, with no delays (CH-25 6).
        if out.hit_sound {
            self.creature_sound(|s, o| {
                s.request(o.get(target), target, stalker::HIT, Times::NONE, now)
            })?;
        }
        if let Some(signal) = out.signal
            && signal_to_memory
            && self.memory_hit(target, signal.hitter, signal.amount)?
        {
            let event = ObjectEvent::Hit {
                power: f64::from(signal.amount),
                direction: signal.local_direction,
                hitter: signal.hitter,
                bone: f64::from(signal.bone),
            };
            self.raise(target, &event)?;
        }
        Ok(out.killed_by)
    }

    /// Creature `id` killed by killer id `killer` (6.1): unless the killer
    /// is its own id and it already has a killer, its killer and death
    /// times are recorded. Whether it sends the die event (event 6): not
    /// while it is being destroyed.
    pub fn creature_kill(&mut self, id: u16, killer: u16) -> Result<bool, Error> {
        let objects = self.game_objects()?;
        let now = self.registered()?.services.borrow().device.time_global();
        let mut o = objects.borrow_mut();
        let game_time = o.game_time;
        let Some(t) = o.get_mut(id) else {
            return Ok(false);
        };
        let destroying = t.destroying;
        let Some(e) = t.entity.as_mut() else {
            return Ok(false);
        };
        if killer == id && e.killer.is_some() {
            return Ok(false);
        }
        e.killer = Some(killer);
        e.death_time = now;
        e.death_game_time = game_time;
        Ok(!destroying)
    }

    /// The die event arriving at creature `id` (6.3) with killer id
    /// `killer`: without a death time it gets one; its health becomes −1;
    /// it leaves its group; script callback 8 `death` is raised with the
    /// killer (none when no object has its id). Nothing for an object that
    /// is not a living one other than the player. Before that, a stalker
    /// or monster with a hit state plays its death sound (CH-25 6): the
    /// anomaly one when its killer's class id is among its `killer_clsids`
    /// (6.4). The monster's is at the same point (the spec gives it no
    /// order: ours).
    pub fn creature_dies(&mut self, id: u16, killer: u16) -> Result<(), Error> {
        let objects = self.game_objects()?;
        let now = self.registered()?.services.borrow().device.time_global();
        let death = {
            let o = objects.borrow();
            let killer_class = o.get(killer).map(|k| k.class_id);
            (o.get(id))
                .filter(|t| t.kinds.has(Kinds::LIVING) && !t.kinds.has(Kinds::PLAYER))
                .and_then(|t| t.hits.as_ref())
                .map(|h| {
                    let counts = killer_class.is_some_and(|c| {
                        (h.config.killers.iter()).any(|k| class_id(k.as_bytes()) == c)
                    });
                    (h.config.kind, counts)
                })
        };
        if let Some((kind, in_anomaly)) = death {
            self.creature_sound(|s, o| match kind {
                CreatureKind::Stalker => s.stalker_death(o.get(id), id, in_anomaly, now),
                CreatureKind::Monster => s.monster_death(o.get(id), id, in_anomaly, now),
                CreatureKind::Trader => Ok(()),
            })?;
        }
        let killer = {
            let mut o = objects.borrow_mut();
            let game_time = o.game_time;
            let killer = o.get(killer).map(|_| killer);
            let Some(t) = o.get_mut(id) else {
                return Ok(());
            };
            if !t.kinds.has(Kinds::LIVING) || t.kinds.has(Kinds::PLAYER) {
                return Ok(());
            }
            if let Some(e) = t.entity.as_mut() {
                if e.death_time == 0 {
                    e.death_time = now;
                    e.death_game_time = game_time;
                }
                e.health = -1.0;
            }
            if let Some(h) = t.hits.as_mut() {
                h.conditions.health = -1.0;
            }
            killer
        };
        self.senses_die(id)?;
        self.raise(id, &ObjectEvent::Death { killer })
    }
}
