// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The stalkers' item handlers as the engine runs them
//! (docs/behavior/stalker-weapons.md, CH-20; section numbers are its).
//! Each stalker keeps its handler ([`StalkerParts::handler`], the core's
//! [`ItemHandler`]), which reads and changes the stalker's inventory of
//! script API S ([`Inventories`]) through [`StalkerHands`]: its goal from
//! `set_item` and the engine's actions ([`set_goal_in`],
//! [`HandlerContext::set_goal`]), its update in the stalker's client update
//! and scheduled update ([`HandlerContext::update`]), its line-of-fire test
//! ([`HandlerContext::line_of_fire`]); and what reads it: `weapon_strapped()`
//! and `weapon_unstrapped()` (X 10.2, [`strapped`]), `accuracy()` (4.4,
//! [`accuracy`]), the item in the hands as the stalker's motions read it
//! (`SM` 6.2, [`active_item`]) and the ready-to-kill tests (8,
//! [`ready_to_kill`]).
//!
//! The presses and releases reach the item in the stalker's hands. The
//! stalkers' weapons run their client updates with the stalker as holder
//! ([`Scripts::stalker_weapons_update`]): their keys and motions loaded by
//! the engine as the player's are ([`WeaponLoading`]), their shots from
//! the stalker's origin and direction (4.2) with its dispersion term
//! (4.4), each shot kicking its shot effect (4.5), whose relaxation ends
//! each of its client updates; the bullets go to the engine's flight.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::character::inventory::{Inventory, InventoryItem, ItemState};
use volya_engine_core::config::{Config, value};
use volya_engine_core::particles::random::Shared;
use volya_engine_core::stalker_motions::ActiveItem;
use volya_engine_core::stalker_movement::{RUN, STAND, WALK};
use volya_engine_core::stalker_weapons::item_handler::{GoalError, Hands, ItemHandler, Key};
use volya_engine_core::stalker_weapons::{
    self as sw, Aiming, Gait, InHands, LineOfFire, Posture, Queue, RayHit, ReadyWeapon,
};
use volya_engine_core::weapons::attachment::MountKeys;
use volya_engine_core::weapons::firing::FireFrame;
use volya_engine_core::weapons::{Bullet, FireEffect, WeaponAction};
use volya_engine_formats::model::transform_point;

use super::movement::{ObjectTarget, StalkerParts};
use super::physics::PhysicsState;
use super::{GameObject, GameObjects};
use crate::inventory::Inventories;
use crate::services::EngineServices;

/// The relation codes of an enemy (4.3: 2 or 3).
const ENEMY_RELATIONS: [i32; 2] = [2, 3];

/// Whether `o` is a living stalker.
fn living_stalker(o: &GameObject) -> bool {
    let alive = o.entity.as_ref().is_some_and(|e| e.health > 0.0);
    alive && o.movement.stalker.is_some()
}

/// Whether item `i` has a first-person part (weapon-attachment.md 1.4): a
/// weapon, a grenade, the bolt or an artefact.
fn first_person_part(i: &InventoryItem) -> bool {
    let class = i.config.class_id.as_str();
    i.config.is_weapon()
        || matches!(
            class,
            "G_F1" | "G_RGD5" | "II_BOLT" | "ARTEFACT" | "SCRPTART"
        )
        || class.starts_with("AF_")
}

/// Whether item `i` is a weapon that can be strapped (weapon-attachment.md
/// 1.2: its section has the four strap keys). A section whose keys don't
/// read can't (the level's reading of them is fatal).
fn can_strap(system: &Config, i: &InventoryItem) -> bool {
    i.weapon.is_some() && MountKeys::read(system, &i.config.section).is_ok_and(|k| k.can_strap)
}

/// What the handler reads and changes of a stalker (2): its inventory (an
/// empty one until its inventory is made, as its first item makes it), its
/// generator, its queue of script animations and its line-of-fire test.
pub(crate) struct StalkerHands<'a> {
    id: u16,
    now: u32,
    inventories: &'a mut Inventories,
    system: &'a Config,
    random: Option<Shared>,
    /// The C runtime's `rand` (original-determinism.md 4).
    crt: Option<Shared>,
    script_animations_empty: bool,
    line_of_fire: &'a mut dyn FnMut(&Inventory) -> LineOfFire,
    /// The inventory of a stalker that has none made.
    empty: Inventory,
}

impl StalkerHands<'_> {
    fn owner(&self) -> &Inventory {
        match self.inventories.owner(self.id) {
            Some(o) => &o.inventory,
            None => &self.empty,
        }
    }
}

impl Hands for StalkerHands<'_> {
    fn inventory(&self) -> &Inventory {
        self.owner()
    }

    fn inventory_mut(&mut self) -> &mut Inventory {
        match self.inventories.owner_mut(self.id) {
            Some(o) => &mut o.inventory,
            None => &mut self.empty,
        }
    }

    fn now(&self) -> u32 {
        self.now
    }

    /// The core library's sequence (`SP` 3.4.1): the engine's shared
    /// generator; 0 in runs without the engine.
    fn draw(&mut self) -> u32 {
        self.random.as_ref().map_or(0, Shared::next_k)
    }

    fn can_strap(&self, item: u16) -> bool {
        self.owner()
            .item(item)
            .is_some_and(|i| can_strap(self.system, i))
    }

    /// A box without `box_size` is fatal as it spawns, so never met here.
    fn ammo_total(&self, item: u16) -> u32 {
        self.inventories.ammo_total(self.system, item).unwrap_or(0)
    }

    fn has_first_person_part(&self, item: u16) -> bool {
        self.owner().item(item).is_some_and(first_person_part)
    }

    fn script_animations_empty(&self) -> bool {
        self.script_animations_empty
    }

    fn line_of_fire(&mut self) -> LineOfFire {
        let inventory = match self.inventories.owner(self.id) {
            Some(o) => &o.inventory,
            None => &self.empty,
        };
        (self.line_of_fire)(inventory)
    }

    /// To the item in the hands as the player's presses go (`WF` 2, `WR` 3,
    /// `TH` 5): a weapon first, else a throwable; a release of `wpn_reload`
    /// does nothing. The weapon's holder is the stalker; no action of the
    /// trigger reads the shot's origin and direction, which its update's
    /// shots take (4.2).
    fn key(&mut self, key: Key, pressed: bool) {
        let action = match (key, pressed) {
            (Key::Fire, true) => WeaponAction::FirePress,
            (Key::Fire, false) => WeaponAction::FireRelease,
            (Key::Reload, true) => WeaponAction::Reload,
            (Key::Reload, false) => return,
        };
        let (now, id) = (self.now, self.id);
        let (random, crt) = (self.random.clone(), self.crt.clone());
        let mut draw = || random.as_ref().map_or(0, Shared::next_k);
        let mut rand = || crt.as_ref().map_or(0, Shared::next_k);
        let frame = FireFrame {
            holder: id,
            player: false,
            ..FireFrame::default()
        };
        let (system, inventories) = (self.system, &mut *self.inventories);
        let taken = inventories.with_ammunition(system, id, |inventory| {
            inventory.weapon_action(action, now, false, frame, &mut draw, &mut rand)
        });
        // An inventory not made yet holds nothing to take it.
        let taken = matches!(taken, Ok(Some(true)));
        let inventory = self.inventory_mut();
        if !taken {
            inventory.throwable_action(action);
        }
    }

    fn drop_item(&mut self, item: u16) {
        self.inventories.drop_event(self.id, item);
    }
}

/// Lends the objects to the function it is given, for as long as it runs.
type Borrow<'a> = &'a mut dyn FnMut(&mut dyn FnMut(&mut GameObjects));

/// Runs `f` on stalker `id`'s handler with its hands over `inventories`,
/// the handler taken out of the objects meanwhile; `None` for an object
/// that is not a stalker. The objects are lent (`borrow`) only to take
/// the handler out and to put it back, not while `f` runs.
fn with_hands<R>(
    borrow: Borrow<'_>,
    inventories: &RefCell<Inventories>,
    system: &Config,
    now: u32,
    id: u16,
    line_of_fire: &mut dyn FnMut(&Inventory) -> LineOfFire,
    f: impl FnOnce(&mut ItemHandler, &mut StalkerHands<'_>) -> R,
) -> Result<Option<R>, String> {
    let mut taken = None;
    borrow(&mut |objects| {
        let random = objects.random.clone();
        let crt = objects.crt.clone();
        if let Some(s) = (objects.get_mut(id)).and_then(|o| o.movement.stalker.as_mut()) {
            let empty = s.motions.queue().is_empty();
            taken = Some((std::mem::take(&mut s.handler), empty, random, crt));
        }
    });
    let Some((mut handler, script_animations_empty, random, crt)) = taken else {
        return Ok(None);
    };
    let result = {
        let mut inventories = inventories.borrow_mut();
        let mut hands = StalkerHands {
            id,
            now,
            inventories: &mut inventories,
            system,
            random,
            crt,
            script_animations_empty,
            line_of_fire,
            empty: empty_inventory(),
        };
        f(&mut handler, &mut hands)
    };
    let mut handler = Some(handler);
    borrow(&mut |objects| {
        if let Some(s) = (objects.get_mut(id)).and_then(|o| o.movement.stalker.as_mut())
            && let Some(h) = handler.take()
        {
            s.handler = h;
        }
    });
    Ok(Some(result))
}

/// The goal (2.2) of stalker `id` in `objects` (already borrowed, as a
/// member's are) from `set_item(action, object)` or the engine's request
/// with `target`'s queue sizes and intervals, at clock `now`: the target
/// recorded, then given to its handler when there is a system
/// configuration. An action without a conversion is a script error
/// naming its issue.
pub(crate) fn set_goal_in(
    objects: &mut GameObjects,
    system: Option<&Config>,
    now: u32,
    id: u16,
    target: ObjectTarget,
) -> Result<(), String> {
    let queue = Queue::new(
        target.queue.0,
        target.queue.1,
        target.intervals.0 as i32,
        target.intervals.1 as i32,
    );
    let (action, object) = (target.action, target.object);
    let Some(s) = (objects.get_mut(id)).and_then(|o| o.movement.stalker.as_mut()) else {
        return Ok(());
    };
    s.object_target = Some(target);
    let Some(system) = system else {
        return Ok(());
    };
    let inventories = objects.inventories();
    let mut borrow = |g: &mut dyn FnMut(&mut GameObjects)| g(objects);
    // The goal reads no line of fire.
    let mut no_test = |_: &Inventory| LineOfFire::default();
    let set = with_hands(
        &mut borrow,
        &inventories,
        system,
        now,
        id,
        &mut no_test,
        |h, hands| h.set_goal(action, object, queue, hands),
    )?;
    match set {
        Some(Err(GoalError::Unestablished(a))) => Err(format!(
            "set_item: what action {a} asks of the item handler is unestablished (TODO(#1896))"
        )),
        Some(Err(GoalError::Unknown(a))) => Err(format!(
            "set_item: action {a} has no item handler goal (unestablished, TODO(#1896))"
        )),
        _ => Ok(()),
    }
}

/// The shared parts the engine's own calls on the handlers read.
#[derive(Clone)]
pub(crate) struct HandlerContext {
    pub objects: Rc<RefCell<GameObjects>>,
    pub services: Rc<RefCell<EngineServices>>,
    pub physics: Rc<RefCell<PhysicsState>>,
    /// The relations (4.3), when registered: without them no hit is an
    /// enemy.
    pub relations: Option<crate::relations::Context>,
}

impl HandlerContext {
    fn now(&self) -> u32 {
        self.services.borrow().device.time_global()
    }

    fn system(&self) -> Option<Rc<Config>> {
        self.physics.borrow().system.clone()
    }

    /// The goal (2.2) of stalker `id` ([`set_goal_in`]).
    pub fn set_goal(&self, id: u16, target: ObjectTarget) -> Result<(), String> {
        let system = self.system();
        let now = self.now();
        set_goal_in(
            &mut self.objects.borrow_mut(),
            system.as_deref(),
            now,
            id,
            target,
        )
    }

    /// Stalker `id`'s handler update (2.1) while its health is above 0;
    /// when `until_run` (its scheduled update), only until its planner has
    /// run once. Nothing without a system configuration. The update's
    /// error after its retry is an error.
    pub fn update(&self, id: u16, until_run: bool) -> Result<(), String> {
        let Some(system) = self.system() else {
            return Ok(());
        };
        let due = (self.objects.borrow().get(id)).is_some_and(|o| {
            let ran = (o.movement.stalker.as_ref()).is_some_and(|s| s.handler.has_run());
            living_stalker(o) && !(until_run && ran)
        });
        if !due {
            return Ok(());
        }
        let now = self.now();
        let inventories = self.objects.borrow().inventories();
        let mut borrow = |g: &mut dyn FnMut(&mut GameObjects)| g(&mut self.objects.borrow_mut());
        let mut test = |inventory: &Inventory| self.line_of_fire(id, Some(inventory));
        let updated = with_hands(
            &mut borrow,
            &inventories,
            &system,
            now,
            id,
            &mut test,
            |h, hands| h.update(hands),
        )?;
        updated
            .unwrap_or(Ok(()))
            .map_err(|e| format!("the item handler of object {id}: {e}"))
    }

    /// Stalker `id`'s line-of-fire test (4.3), at most once per frame: the
    /// frame's result when it ran already. `inventory` its inventory when
    /// borrowed by the caller. Without the origin and direction of 4.2
    /// ([`GameObjects::shot_aim`]) the test finds no mark.
    pub fn line_of_fire(&self, id: u16, inventory: Option<&Inventory>) -> LineOfFire {
        let frame = self.services.borrow().device.frame_count();
        let cached = (self.objects.borrow().get(id))
            .and_then(|o| o.movement.stalker.as_ref()?.line_of_fire)
            .filter(|&(f, _)| f == frame);
        if let Some((_, l)) = cached {
            return l;
        }
        let result = match inventory {
            Some(i) => self.run_line_of_fire(id, i),
            None => {
                let inventories = self.objects.borrow().inventories();
                let inventories = inventories.borrow();
                match inventories.owner(id) {
                    Some(o) => self.run_line_of_fire(id, &o.inventory),
                    None => self.run_line_of_fire(id, &empty_inventory()),
                }
            }
        };
        let mut objects = self.objects.borrow_mut();
        if let Some(s) = (objects.get_mut(id)).and_then(|o| o.movement.stalker.as_mut()) {
            s.line_of_fire = Some((frame, result));
        }
        result
    }

    fn run_line_of_fire(&self, id: u16, inventory: &Inventory) -> LineOfFire {
        let Some(setup) = self.objects.borrow().line_of_fire_setup(id, inventory) else {
            return LineOfFire::default();
        };
        let LineOfFireSetup {
            origin,
            direction,
            range,
            threshold,
        } = setup;
        let mut cast =
            |from: [f32; 3], dir: [f32; 3], length: f32| self.ray_hits(id, from, dir, length);
        sw::line_of_fire(origin, direction, range, threshold, &mut cast)
    }

    /// The engine's object-space ray query (4.3 step 3, believed: the
    /// dynamic objects and the level): the level's triangles the segment
    /// meets, each passing its material's transparency (`CV` 4.7), and the
    /// living objects' skeleton forms (glows.md 5.1), the stalker's own
    /// excepted, in order of distance. TODO(#1902): objects that are not
    /// living (their pass-through factor is unestablished) are left out.
    fn ray_hits(&self, me: u16, from: [f32; 3], dir: [f32; 3], length: f32) -> Vec<RayHit> {
        let (level, objects) = {
            let physics = self.physics.borrow();
            match physics.level.as_deref() {
                Some(l) => (
                    l.sight_hits(from, dir, length),
                    l.object_hits(from, dir, length),
                ),
                None => (Vec::new(), Vec::new()),
            }
        };
        let mut hits: Vec<RayHit> = (level.iter())
            .map(|h| RayHit {
                distance: h.distance,
                pass_through: h.transparency,
                entity_enemy: None,
            })
            .collect();
        let living: Vec<(u16, f32)> = {
            let o = self.objects.borrow();
            (objects.into_iter())
                .filter(|&(id, _)| id != me && o.get(id).is_some_and(|x| x.entity.is_some()))
                .collect()
        };
        for (id, distance) in living {
            let relation = match &self.relations {
                Some(r) => crate::relations::relation_in(r, me, id).unwrap_or(-1),
                None => -1,
            };
            hits.push(RayHit {
                distance,
                pass_through: 1.0,
                entity_enemy: Some(ENEMY_RELATIONS.contains(&relation)),
            });
        }
        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        hits
    }
}

/// An inventory with nothing in it, for a stalker that has none made.
fn empty_inventory() -> Inventory {
    use volya_engine_core::character::inventory::{InventoryConfig, SLOT_COUNT};
    Inventory::new(InventoryConfig {
        max_weight: 0.0,
        max_belt: 0,
        persistent: [false; SLOT_COUNT],
    })
}

/// What the line-of-fire test starts from (4.2, 4.3 steps 1, 2).
struct LineOfFireSetup {
    origin: [f32; 3],
    direction: [f32; 3],
    range: f32,
    threshold: f32,
}

impl GameObjects {
    /// Stalker `id`'s line-of-fire origin and direction (4.2), range (4.3
    /// step 2: by its chosen enemy) and threshold (its vision set's
    /// `transparency_threshold`, `CV`); `None` without its senses or
    /// without the origin and direction ([`GameObjects::shot_aim`]).
    fn line_of_fire_setup(&self, id: u16, inventory: &Inventory) -> Option<LineOfFireSetup> {
        let o = self.get(id)?;
        let s = o.movement.stalker.as_ref()?;
        let senses = self.senses.creatures.get(&id)?;
        let params = senses.params.as_ref().ok()?;
        let danger = s.current.mental_state == super::movement::DANGER;
        let threshold = params.in_force(danger).transparency;
        let (origin, direction) = self.shot_aim(id, inventory)?;
        let p = o.placement[3];
        let enemy = o.stalker.as_ref().and_then(|x| x.choices.enemy);
        let distance = enemy.and_then(|e| self.get(e)).map(|e| {
            let q = e.placement[3];
            let d = [0, 1, 2].map(|k| q[k] - p[k]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        });
        Some(LineOfFireSetup {
            origin,
            direction,
            range: sw::line_of_fire_range(distance),
            threshold,
        })
    }

    /// Stalker `id`'s origin and direction of a shot and of the
    /// line-of-fire test (4.2), with `inventory`, the turns by its shot
    /// effect included. `None` in the cases that read its sight eye (3,
    /// 5; `CV` 3.1) without one; with a missile in its hands, whose throw
    /// is section 5's (TODO(#2020)); and for a weapon in case 4 whose
    /// transform was never placed ([`GameObjects::weapon_fire_points`]).
    pub(crate) fn shot_aim(&self, id: u16, inventory: &Inventory) -> Option<([f32; 3], [f32; 3])> {
        let o = self.get(id)?;
        let s = o.movement.stalker.as_ref()?;
        let p = o.placement[3];
        let position = [p[0], p[1], p[2]];
        let centre = transform_point(
            &o.placement,
            o.visual.as_ref().map_or([0.0; 3], |v| v.centre),
        );
        let alive = o.entity.as_ref().is_some_and(|e| e.health > 0.0);
        let script_animations_empty = s.motions.queue().is_empty();
        let crouched = s.current.body_state == 0;
        let standing_still = s.current.movement_type == STAND;
        let item = match inventory.in_hands().and_then(|i| inventory.item(i)) {
            None => InHands::None,
            Some(i) if i.throwable.is_some() => return None,
            Some(i) if i.weapon.is_some() => {
                let placed = self.weapon_fire_points.get(&i.id).copied();
                // Case 4 reads them; the others don't.
                if (!alive || !script_animations_empty) && placed.is_none() {
                    return None;
                }
                let (fire_point, fire_direction) = placed.unwrap_or((position, [0.0, 0.0, 1.0]));
                InHands::Weapon {
                    fire_point,
                    fire_direction,
                }
            }
            Some(_) => InHands::Other,
        };
        // Cases 3 and 5 read the sight eye; the others don't.
        let by_eye = match item {
            InHands::Other => true,
            InHands::Weapon { .. } => {
                alive && script_animations_empty && (crouched || standing_still)
            }
            _ => false,
        };
        let eye = match self.sight_eye(id) {
            Some(eye) => eye,
            None if by_eye => return None,
            None => (position, [0.0, 0.0, 1.0]),
        };
        let aiming = Aiming {
            position,
            centre,
            eye,
            head: (s.movement.head.heading, s.movement.head.pitch),
            alive,
            script_animations_empty,
            crouched,
            standing_still,
            effect: s.shot_effect.offsets(),
        };
        Some(sw::fire_origin(item, &aiming))
    }
}

/// The item in the active slot of `inventory`, as `item`.
fn in_active_slot(inventory: &Inventory) -> Option<u16> {
    let slot = inventory.active_slot?;
    inventory.slots.get(usize::from(slot)).copied().flatten()
}

/// `weapon_strapped()` and `weapon_unstrapped()` (X 10.2) of a stalker
/// with `handler` and `inventory`: with a weapon that can be strapped in
/// its active slot, outside the handler states 3 – 6, its mark becomes the
/// handler's fact 2 (weapon-attachment.md 3) and answers; otherwise
/// strapped false, unstrapped true unless such a weapon is in states 3 – 6.
pub(crate) fn strapped(
    system: &Config,
    handler: &ItemHandler,
    inventory: &mut Inventory,
) -> (bool, bool) {
    let Some(id) = in_active_slot(inventory) else {
        return (false, true);
    };
    let Some(item) = inventory.items.iter_mut().find(|i| i.id == id) else {
        return (false, true);
    };
    let strappable = can_strap(system, item);
    let Some(w) = item.weapon.as_mut() else {
        return (false, true);
    };
    if !strappable {
        return (false, true);
    }
    // Before its first update the handler has no state, which is none of
    // 3 – 6.
    let state = handler.state().unwrap_or(u32::MAX);
    match w.mount.strapped_test(true, state, handler.strapped()) {
        Some(mark) => (mark, !mark),
        None => (false, false),
    }
}

/// The item in a stalker's active slot as its motions read it (`SM` 6.2,
/// 6.3): a weapon with its strapped answer, animation slot (its section's
/// `animation_slot`, required) and hand state; a missile with its slot and
/// state. TODO(#1776): the reload kind of `SM` 6.3 is not settled: 0.
pub(crate) fn active_item(
    system: &Config,
    handler: &ItemHandler,
    inventory: &mut Inventory,
) -> Result<ActiveItem, String> {
    let (strapped, _) = strapped(system, handler, inventory);
    let Some(i) = in_active_slot(inventory).and_then(|id| inventory.item(id)) else {
        return Ok(ActiveItem::None);
    };
    let slot = || -> Result<usize, String> {
        let v = (system.read(&i.config.section, "animation_slot")).map_err(|e| e.to_string())?;
        Ok(value::int(v).max(0) as usize)
    };
    Ok(if let Some(w) = &i.weapon {
        ActiveItem::Weapon {
            strapped,
            slot: slot()?,
            state: u32::from(w.state),
            reload_kind: 0,
        }
    } else if let Some(t) = &i.throwable {
        ActiveItem::Missile {
            slot: slot()?,
            state: u32::from(t.state),
        }
    } else {
        ActiveItem::Other
    })
}

/// `accuracy()` of a stalker (4.4: its dispersion term), `None` without its
/// keys or dispersion factor.
pub(crate) fn accuracy(parts: &StalkerParts, inventory: Option<&Inventory>) -> Option<f32> {
    let keys = parts.weapon_keys.as_ref()?;
    let f = parts.dispersion_factor?;
    let gait = match parts.current.movement_type {
        WALK => Gait::Walk,
        RUN => Gait::Run,
        _ => Gait::Stand,
    };
    let completed = parts.movement.path_completed() && !parts.path_outdated;
    let posture = Posture {
        gait,
        crouched: parts.current.body_state == 0,
        path_built: completed,
        path_completed: completed,
        active_item: inventory.and_then(in_active_slot).is_some(),
        handler_state: parts.handler.state(),
    };
    Some(sw::dispersion_term(keys, f, &posture))
}

/// The ready-to-kill tests (8) of a stalker whose best weapon as last
/// chosen is `best`, with `inventory`: the second form with
/// `more_than_half`.
pub(crate) fn ready_to_kill(
    best: Option<u16>,
    inventory: &Inventory,
    more_than_half: bool,
) -> bool {
    let weapon = best
        .filter(|&b| in_active_slot(inventory) == Some(b))
        .and_then(|b| inventory.item(b))
        .and_then(|i| {
            let w = i.weapon.as_ref()?;
            let rounds = match &i.state {
                ItemState::Weapon(s) => s.ammo_in_magazine,
                _ => 0,
            };
            Some(ReadyWeapon {
                jammed: w.jammed,
                rounds,
                magazine_size: i.config.ammo_mag_size,
                hand_state: w.state,
            })
        });
    sw::ready_to_kill(weapon, more_than_half)
}

/// The seed a stalker's shot effect takes (4.5: a value no code of the
/// stalker writes, unestablished). TODO(#1907): 0 stands in, which leaves
/// the seed mark 0, so each shot takes it again.
const SHOT_SEED: u32 = 0;

/// What the engine does for the stalkers' weapons.
pub trait WeaponLoading {
    /// Weapon `item` a stalker holds, whose keys and motions are not loaded
    /// yet (its motion lists absent): loaded as the player's are as the
    /// weapon is loaded (weapon-states.md 3.1, weapon-firing.md 2.1, 6.3,
    /// weapon-recoil.md 1.1, weapon-dispersion.md 1, shot-effects.md 2),
    /// its queue left as its holder set it (weapon-firing.md 5.2); it
    /// comes online with its magazine (weapon-dispersion.md 1.3). An error
    /// is fatal.
    fn load(&mut self, item: &mut InventoryItem) -> Result<(), String>;
}

impl HandlerContext {
    /// The client updates (weapon-states.md 3.2) of the weapons of every
    /// stalker with an inventory, the stalker their holder, at
    /// `time_global()` and `f_time_delta`; the bullets made, in order.
    ///
    /// Each stalker's weapons, loaded first where not yet, are updated
    /// with its shots' origin and direction (4.2) and dispersion term
    /// (4.4; 0 without its keys, as a holder without a term,
    /// weapon-dispersion.md 1.4), drawing from the shared generator and
    /// the C runtime's `rand` and reloading from its ammunition
    /// ([`Inventories::with_ammunition`]). Each shot told to the holder
    /// kicks its shot effect (4.5); the rest a stalker is told does
    /// nothing (weapon-states.md 4.5: other holders do nothing). A stalker
    /// without its origin and direction this frame
    /// ([`GameObjects::shot_aim`]) has its weapons wait for them.
    fn weapons_update(&self, loading: &mut dyn WeaponLoading) -> Result<Vec<Bullet>, String> {
        let Some(system) = self.system() else {
            return Ok(Vec::new());
        };
        let (now, dt) = {
            let services = self.services.borrow();
            (
                services.device.time_global(),
                services.device.f_time_delta(),
            )
        };
        let inventories = self.objects.borrow().inventories();
        let (stalkers, random, crt) = {
            let o = self.objects.borrow();
            let stalker = |id: &u16| o.get(*id).is_some_and(|x| x.movement.stalker.is_some());
            let owners = inventories.borrow();
            let ids: Vec<u16> = owners.owners().map(|(id, _)| id).filter(stalker).collect();
            (ids, o.random.clone(), o.crt.clone())
        };
        let mut draw = || random.as_ref().map_or(0, Shared::next_k);
        let mut rand = || crt.as_ref().map_or(0, Shared::next_k);
        let mut bullets = Vec::new();
        for id in stalkers {
            let mut inventories = inventories.borrow_mut();
            let Some(owner) = inventories.owner_mut(id) else {
                continue;
            };
            for item in &mut owner.inventory.items {
                if item.weapon.as_ref().is_some_and(|w| w.motions.is_none()) {
                    loading.load(item)?;
                }
            }
            let frame = {
                let objects = self.objects.borrow();
                let Some((origin, direction)) = objects.shot_aim(id, &owner.inventory) else {
                    continue;
                };
                let parts = (objects.get(id)).and_then(|o| o.movement.stalker.as_ref());
                let dispersion = parts.and_then(|p| accuracy(p, Some(&owner.inventory)));
                FireFrame {
                    dt,
                    origin,
                    direction,
                    difficulty: None,
                    holder: id,
                    dispersion: dispersion.unwrap_or(0.0),
                    player: false,
                }
            };
            let effects = inventories.with_ammunition(&system, id, |inventory| {
                inventory.update_weapons(now, false, frame, &mut draw, &mut rand);
                // A stalker's weapons never zoom.
                drop(inventory.take_zoom_events());
                // TODO(#2022): the boxes returned rounds make.
                drop(inventory.take_boxes_made());
                // TODO(#2021): the steps of their shot effects.
                for item in &mut inventory.items {
                    if let Some(w) = &mut item.weapon {
                        w.shot_effects.clear_steps();
                    }
                }
                inventory.released_effects.clear();
                inventory.take_fire_effects()
            })?;
            drop(inventories);
            let mut objects = self.objects.borrow_mut();
            let parts = (objects.get_mut(id)).and_then(|o| o.movement.stalker.as_mut());
            let Some(parts) = parts else {
                continue;
            };
            for effect in effects.into_iter().flatten() {
                match effect {
                    FireEffect::Bullet(b) => bullets.push(b),
                    FireEffect::Shot(Some(kick)) => {
                        parts.shot_effect.stalker_shot(kick.angle, SHOT_SEED);
                    }
                    // TODO(#142): the weapons' sounds (S19).
                    FireEffect::Sound(_)
                    | FireEffect::SoundStopped(_)
                    | FireEffect::StrikeSound { .. } => {}
                    FireEffect::Shot(None) | FireEffect::FiringStopped | FireEffect::Hidden => {}
                }
            }
        }
        Ok(bullets)
    }
}

impl crate::loader::Scripts {
    /// The handlers' context, once the game object basics are registered.
    pub(crate) fn handler_context(&self) -> Option<HandlerContext> {
        let basics = self.game_object_state.as_ref()?;
        Some(HandlerContext {
            objects: Rc::clone(&basics.objects),
            services: Rc::clone(&basics.services),
            physics: self.physics_state().ok()?,
            relations: self.relations_context(),
        })
    }

    /// The client updates of the stalkers' weapons
    /// ([`HandlerContext::weapons_update`]): the bullets made, for the
    /// engine's flight. An error is fatal.
    pub fn stalker_weapons_update(
        &mut self,
        loading: &mut dyn WeaponLoading,
    ) -> Result<Vec<Bullet>, crate::Error> {
        let Some(ctx) = self.handler_context() else {
            return Ok(Vec::new());
        };
        ctx.weapons_update(loading).map_err(|message| crate::Error {
            kind: crate::ErrorKind::Fatal,
            message,
        })
    }

    /// Stalker `id`'s handler update in its scheduled update (2.1: only
    /// until its planner has run once; our placement: after its think
    /// step, `SP` 5.1 step 4's further work). An error is fatal.
    pub fn item_handler_scheduled_update(&mut self, id: u16) -> Result<(), crate::Error> {
        let Some(ctx) = self.handler_context() else {
            return Ok(());
        };
        ctx.update(id, true).map_err(|message| crate::Error {
            kind: crate::ErrorKind::Fatal,
            message,
        })
    }
}

#[cfg(test)]
mod tests;
