// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The stalker's **item handler** (docs/behavior/stalker-weapons.md 2, 3,
//! cited by section): an action planner of its own (script API W 6.3, 7,
//! over [`crate::planning`]) whose properties and actions belong to the
//! none-object and to each weapon and missile the stalker holds; its goal
//! (2.2), properties (2.3), actions (2.4) and what they do (2.5), items
//! taken and lost (2.6) and strapping (3).
//!
//! The handler reads and changes the stalker through [`Hands`]: its
//! inventory (the slots, the active slot and its requests, the items'
//! hand states, `AS`), its presses and releases (handed to the item in
//! its hands as the player's are) and what other specifications answer.
//! The engine sets the handler up at the stalker's reinitialisation,
//! updates it in the stalker's updates while it is alive (2.1), hands it
//! the torso slot's end notifications ([`ItemHandler::torso_ended`],
//! `SM` 3.5) and reads its state ([`ItemHandler::state`], `X` 10.2,
//! `SM` 6.5) and strapped mark ([`ItemHandler::strapped`], `WA` 3's fact 2).
//!
//! An action or property id is the object's id in the high 16 bits and
//! the number in the low 16 (conventions: the **action number** is the low
//! part). The none-object's id part is unestablished; [`NONE_OBJECT`]
//! here (TODO(#1896)).

use std::collections::BTreeMap;

use crate::character::active_slot::RequestKind;
use crate::character::inventory::{Inventory, InventoryItem, ItemState};
use crate::planning::search::{self, Step};
use crate::planning::world::{WorldProperty, WorldState};
use crate::weapons::{WeaponKind, hand, throwing};

use super::{LineOfFire, NO_ENEMY, Queue};

/// The none-object's id part (TODO(#1896): unestablished).
pub const NONE_OBJECT: u16 = u16::MAX;

/// The property or action id of number `p` of `object`.
pub fn id(object: u16, p: u32) -> u32 {
    (u32::from(object) << 16) | (p & 0xFFFF)
}

/// The none-object's hands free (0) and idle (20) properties, and its
/// plain action (8) (2.1).
pub const HANDS_FREE: u32 = 0;
pub const NO_ITEM: u32 = 20;
pub const NONE_PLAIN: u32 = 8;

/// A weapon's properties (2.3).
pub mod property {
    pub const HIDDEN: u32 = 1;
    pub const STRAPPED: u32 = 2;
    pub const STRAP_CHANGE: u32 = 3;
    pub const AIMED_1: u32 = 6;
    pub const AIMED_2: u32 = 7;
    pub const EMPTY: u32 = 10;
    pub const FULL: u32 = 12;
    pub const READY: u32 = 14;
    pub const FIRED_1: u32 = 16;
    pub const SPARE_ROUNDS: u32 = 18;
    pub const IDLE: u32 = 20;
    pub const IDLE_STRAPPED: u32 = 21;
    pub const QUEUE_1: u32 = 23;
    pub const QUEUE_2: u32 = 24;
    /// A missile's hand states throw begin, throw act, throw end.
    pub const THROW_BEGIN: u32 = 29;
    pub const THROW_ACT: u32 = 30;
    pub const THROW_END: u32 = 31;
}

use property::*;

/// The keys the handler presses and releases (2.5): `wpn_fire` (32) and
/// `wpn_reload` (36).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Fire,
    Reload,
}

/// What the handler reads and changes of its stalker.
pub trait Hands {
    /// The stalker's inventory (its slots, active slot, items).
    fn inventory(&self) -> &Inventory;
    fn inventory_mut(&mut self) -> &mut Inventory;
    /// `time_global()`.
    fn now(&self) -> u32;
    /// One draw of the core library's sequence (bits 16 – 30, `SP` 3.4.1).
    fn draw(&mut self) -> u32;
    /// Whether weapon `item` can be strapped (`WA` 1.2).
    fn can_strap(&self, item: u16) -> bool;
    /// Item `item`'s `get_ammo_total()` without the further count (`SI`
    /// 7.2).
    fn ammo_total(&self, item: u16) -> u32;
    /// Whether item `item` has a first-person part.
    fn has_first_person_part(&self, item: u16) -> bool;
    /// The stalker's queue of script animations is empty (`SM` 8).
    fn script_animations_empty(&self) -> bool;
    /// The line-of-fire test (4.3), at most once per frame.
    fn line_of_fire(&mut self) -> LineOfFire;
    /// `key` pressed (or released) to the inventory, which hands it to the
    /// item in the hands.
    fn key(&mut self, key: Key, pressed: bool);
    /// Event 3 naming `item` (`SI` 5.1).
    fn drop_item(&mut self, item: u16);
}

/// What an action does (2.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Plain,
    Show,
    Hide,
    Drop,
    Strapping,
    StrappingToIdle,
    Unstrapping,
    UnstrappingToIdle,
    /// Sets mark 6 (`true`) or 7.
    Aim(bool),
    QueueWait,
    Fire,
    Reload,
    Switch,
    Threaten,
}

/// A property of the action's own object, or (with [`N`]) of the
/// none-object, and its value.
type Cond = (u32, bool);
/// The none-object's flag on a [`Cond`] number.
const N: u32 = 0x8000_0000;

const fn t(p: u32) -> Cond {
    (p, true)
}
const fn f(p: u32) -> Cond {
    (p, false)
}

/// An action's row (2.4): number, kind, conditions, effects.
type Row = (u32, Kind, &'static [Cond], &'static [Cond]);

/// The actions per weapon (2.4).
const WEAPON: &[Row] = &[
    (0, Kind::Show, &[t(1), t(N)], &[f(1), f(N)]),
    (
        1,
        Kind::Hide,
        &[f(1), f(2), f(3), f(N)],
        &[t(1), t(N), f(6), f(7)],
    ),
    (2, Kind::Drop, &[f(1), f(2), f(3)], &[t(22), f(6), f(7)]),
    (8, Kind::Plain, &[f(1), f(2), f(3)], &[t(20), f(6), f(7)]),
    (3, Kind::Strapping, &[f(1), f(2)], &[t(2), t(3), f(6), f(7)]),
    (4, Kind::StrappingToIdle, &[f(1), t(2), t(3)], &[f(3)]),
    (5, Kind::Unstrapping, &[f(1), t(2)], &[f(2), t(3)]),
    (6, Kind::UnstrappingToIdle, &[f(1), f(2), t(3)], &[f(3)]),
    (7, Kind::Plain, &[f(1), t(2), f(3), f(21)], &[t(21)]),
    (
        9,
        Kind::Aim(true),
        &[f(1), f(2), f(3), t(4)],
        &[t(6), t(8), f(7)],
    ),
    (
        10,
        Kind::Aim(false),
        &[f(1), f(2), f(3), t(5)],
        &[t(7), t(9), f(6)],
    ),
    (
        23,
        Kind::Aim(true),
        &[f(1), f(2), f(3), t(4), t(14)],
        &[t(6), t(25), f(7)],
    ),
    (
        24,
        Kind::Aim(false),
        &[f(1), f(2), f(3), t(5)],
        &[t(7), t(26), f(6)],
    ),
    (
        11,
        Kind::Aim(true),
        &[f(1), f(2), f(3), t(4), t(12), t(14)],
        &[t(6), t(27), f(7)],
    ),
    (
        12,
        Kind::Aim(false),
        &[f(1), f(2), f(3), t(5), t(13), t(15)],
        &[t(7), t(28), f(6)],
    ),
    (
        21,
        Kind::QueueWait,
        &[f(1), f(2), f(3), t(4), f(23)],
        &[t(23), f(7)],
    ),
    (
        22,
        Kind::QueueWait,
        &[f(1), f(2), f(3), t(4), f(24)],
        &[t(24), f(6)],
    ),
    (
        17,
        Kind::Fire,
        &[f(1), f(2), f(3), t(4), t(6), f(10), t(14), t(23)],
        &[t(16)],
    ),
    (
        18,
        Kind::Fire,
        &[f(1), f(2), f(3), t(5), t(7), f(11), t(15), t(24)],
        &[t(17)],
    ),
    (
        13,
        Kind::Reload,
        &[f(1), f(2), f(3), f(14), t(18)],
        &[f(10), t(14), f(6), f(7)],
    ),
    (
        15,
        Kind::Reload,
        &[f(1), f(2), f(3), f(12), t(18)],
        &[f(10), t(14), t(12), f(6), f(7)],
    ),
    (
        14,
        Kind::Reload,
        &[f(1), f(2), f(3), f(15), t(19)],
        &[f(11), t(15), f(6), f(7)],
    ),
    (
        16,
        Kind::Reload,
        &[f(1), f(2), f(3), f(13), t(19)],
        &[f(11), t(15), t(13), f(6), f(7)],
    ),
    (
        19,
        Kind::Switch,
        &[f(2), f(3), f(4), t(5)],
        &[t(4), f(5), f(6), f(7)],
    ),
    (
        20,
        Kind::Switch,
        &[f(2), f(3), t(4), f(5)],
        &[f(4), t(5), f(6), f(7)],
    ),
    (25, Kind::Plain, &[f(1), f(2), f(3), f(18)], &[t(18)]),
    (26, Kind::Plain, &[f(1), f(2), f(3), f(19)], &[t(19)]),
];

/// The actions per missile (2.4).
const MISSILE: &[Row] = &[
    (0, Kind::Show, &[t(1), t(N)], &[f(1), f(N)]),
    (1, Kind::Hide, &[f(1), f(N)], &[t(1), t(N)]),
    (2, Kind::Drop, &[f(1)], &[t(22)]),
    (
        8,
        Kind::Plain,
        &[f(1), f(16), f(29), f(30)],
        &[t(20), t(2), t(25)],
    ),
    (27, Kind::Fire, &[f(1), f(29)], &[t(29)]),
    (28, Kind::Threaten, &[f(1), t(29), f(30)], &[t(30)]),
    (29, Kind::Plain, &[f(1), t(30), f(31)], &[t(31)]),
    (30, Kind::Plain, &[t(31), f(16)], &[t(16)]),
];

/// A weapon's evaluated properties (2.3).
const WEAPON_PROPERTIES: &[u32] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28,
];
/// A missile's (2.3).
const MISSILE_PROPERTIES: &[u32] = &[1, 2, 16, 20, 22, 25, 29, 30, 31];

/// The aim's delay, ms (2.5).
const AIM_DELAY: u32 = 500;
/// The queue wait's delay until set, ms (2.5, 2.2).
const QUEUE_DELAY: u32 = 300;
/// Threaten's release, ms after its start (2.5).
const THREATEN_DELAY: u32 = 2_000;

/// The kinds of item the handler has entries for (2.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Weapon,
    Missile,
}

impl ItemKind {
    /// What `item` is to the handler: a weapon (the items in a weapon's
    /// states in the hands; TODO(#1896): which classes), a missile (a
    /// grenade or the bolt), or nothing.
    pub fn of(item: &InventoryItem) -> Option<Self> {
        if item.weapon.is_some() {
            Some(ItemKind::Weapon)
        } else if item.throwable.is_some() {
            Some(ItemKind::Missile)
        } else {
            None
        }
    }
}

/// An action as the handler holds it.
#[derive(Clone, Debug, PartialEq)]
struct Action {
    id: u32,
    object: u16,
    kind: Kind,
    conditions: WorldState,
    effects: WorldState,
    start: u32,
    delay: u32,
}

/// A function on the torso slot (3): what it does at the slot's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TorsoFunction {
    /// Mark 2 := the value.
    Strapped(bool),
    /// Mark 3 := false.
    StrapChangeDone,
}

/// The handler's stored marks (2.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// 2 strapped and 3 strap change (3).
    pub strapped: bool,
    pub strap_change: bool,
    /// 6, 7 aimed (2.5).
    pub aimed_1: bool,
    pub aimed_2: bool,
    /// 35 (its other uses unestablished).
    pub m35: bool,
}

/// The goal requests the handler cannot convert (2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalError {
    /// `reload`, `reload2` (2, 3) and actions 18 – 22 have no conversion
    /// (unestablished, TODO(#1896)).
    Unestablished(i32),
    /// Beyond the action constants.
    Unknown(i32),
}

/// The stalker's item handler (2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemHandler {
    /// The items with entries (2.6), by id.
    items: BTreeMap<u16, ItemKind>,
    /// By id, increasing.
    actions: Vec<Action>,
    goal: WorldState,
    actual: bool,
    cached: BTreeMap<u32, bool>,
    plan: Vec<u32>,
    /// The first id of the most recent plan with a step (W 6.3).
    plan_first: Option<u32>,
    current: Option<u32>,
    initialized: bool,
    marks: Marks,
    /// The stored queue sizes and intervals and the next change (2.2).
    queue: Queue,
    next_change: u32,
    torso: Vec<(u32, TorsoFunction)>,
    /// The planner has run once (2.1).
    ran: bool,
}

impl ItemHandler {
    /// **Set-up** (2.1) at the stalker's reinitialisation: the planner set
    /// up (W 6.2), the queue numbers, next change and marks cleared, the
    /// none-object's plain action added and the goal idle with no object.
    /// The items' entries stay.
    pub fn new() -> Self {
        let mut h = Self::default();
        h.setup();
        h
    }

    /// Set-up (2.1) again.
    pub fn setup(&mut self) {
        self.goal.clear();
        self.cached.clear();
        self.plan.clear();
        self.actual = true;
        self.current = None;
        self.initialized = false;
        self.queue = Queue::default();
        self.next_change = 0;
        self.marks = Marks::default();
        self.torso.clear();
        self.actions.retain(|a| a.object != NONE_OBJECT);
        let none = |p| WorldState::of(&[WorldProperty::new(id(NONE_OBJECT, p), true)]);
        self.add_action(Action {
            id: id(NONE_OBJECT, NONE_PLAIN),
            object: NONE_OBJECT,
            kind: Kind::Plain,
            conditions: none(HANDS_FREE),
            effects: none(NO_ITEM),
            start: 0,
            delay: 0,
        });
        self.set_goal_state(none(NO_ITEM));
    }

    fn add_action(&mut self, a: Action) {
        let at = self.actions.partition_point(|b| b.id <= a.id);
        self.actions.insert(at, a);
        self.actual = false;
    }

    /// W 6.2's `set_goal_world_state`.
    fn set_goal_state(&mut self, goal: WorldState) {
        self.actual = self.actual && goal.same(&self.goal);
        self.goal = goal;
    }

    /// The handler state (2): the current action's number; `None` before
    /// the first update.
    pub fn state(&self) -> Option<u32> {
        self.current.map(|c| c & 0xFFFF)
    }

    /// The current action's object, `None` for the none-object or before
    /// the first update.
    pub fn state_object(&self) -> Option<u16> {
        self.current
            .map(|c| (c >> 16) as u16)
            .filter(|&o| o != NONE_OBJECT)
    }

    /// The stored marks (2.3).
    pub fn marks(&self) -> Marks {
        self.marks
    }

    /// Mark 2 (3): `WA` 3's fact 2, `SP` 3.2's strapped weapon.
    pub fn strapped(&self) -> bool {
        self.marks.strapped
    }

    /// The goal (2.2).
    pub fn goal(&self) -> &WorldState {
        &self.goal
    }

    /// The planner has run once (2.1: the scheduled update updates it only
    /// until then).
    pub fn has_run(&self) -> bool {
        self.ran
    }

    /// Whether functions are registered on the torso slot (`SM` 3.3
    /// step 2).
    pub fn torso_registered(&self) -> bool {
        !self.torso.is_empty()
    }

    /// **Taken** (2.6): after the inventory's own step, a weapon's or a
    /// missile's properties and actions are added; other items add
    /// nothing. The stalker's shot effect is set up from a weapon (4.5:
    /// [`crate::weapons::recoil::ShotEffect::set_up`]) by what runs the
    /// stalker, once its weapons shoot (TODO(#1901)). TODO(#1776): a torch is switched on.
    pub fn taken(&mut self, item: &InventoryItem) {
        let Some(kind) = ItemKind::of(item) else {
            return;
        };
        self.items.insert(item.id, kind);
        let rows = match kind {
            ItemKind::Weapon => WEAPON,
            ItemKind::Missile => MISSILE,
        };
        let o = item.id;
        let state = |conds: &[Cond]| {
            let props: Vec<WorldProperty> = (conds.iter())
                .map(|&(p, v)| {
                    let object = if p & N != 0 { NONE_OBJECT } else { o };
                    WorldProperty::new(id(object, p & !N), v)
                })
                .collect();
            WorldState::of(&props)
        };
        for &(number, kind, conditions, effects) in rows {
            let delay = match kind {
                Kind::Aim(_) => AIM_DELAY,
                Kind::QueueWait => QUEUE_DELAY,
                Kind::Threaten => THREATEN_DELAY,
                _ => 0,
            };
            self.add_action(Action {
                id: id(o, number),
                object: o,
                kind,
                conditions: state(conditions),
                effects: state(effects),
                start: 0,
                delay,
            });
        }
    }

    /// **Lost** (2.6, believed): after the inventory's own step, item
    /// `item`'s properties and actions are removed. TODO(#1776): the goal's
    /// object lost, and a torch switched off.
    pub fn lost(&mut self, item: u16) {
        if self.items.remove(&item).is_some() {
            self.actions.retain(|a| a.object != item);
            self.actual = false;
        }
    }

    /// **The goal** (2.2) from `set_item` or the engine's request: action
    /// number `action` (0 … 17) on `object` (`None` for no object) with
    /// `queue`.
    pub fn set_goal(
        &mut self,
        action: i32,
        object: Option<u16>,
        queue: Queue,
        hands: &mut dyn Hands,
    ) -> Result<(), GoalError> {
        let p = match action {
            0 => 4,
            1 => 5,
            4 | 11 => 25,
            5 => 9,
            6 => 16,
            7 => 17,
            8 | 15 => 20,
            9 => 21,
            10 => 22,
            12 => 26,
            13 => 27,
            14 => 28,
            16 => NO_ITEM,
            17 => 34,
            2 | 3 | 18..=22 => return Err(GoalError::Unestablished(action)),
            _ => return Err(GoalError::Unknown(action)),
        };
        let goal = match object {
            Some(o) if action != 16 => {
                let weapon = (hands.inventory().item(o)).is_some_and(|i| i.weapon.is_some());
                let p = if p == IDLE_STRAPPED && weapon && !hands.can_strap(o) {
                    IDLE
                } else {
                    p
                };
                id(o, p)
            }
            _ => id(NONE_OBJECT, NO_ITEM),
        };
        self.set_goal_state(WorldState::of(&[WorldProperty::new(goal, true)]));
        if let Some(o) = object {
            self.queue_and_interval(o, queue, hands);
        }
        Ok(())
    }

    /// The goal's queue and interval (2.2) on `o` when it is a weapon with
    /// a magazine.
    fn queue_and_interval(&mut self, o: u16, queue: Queue, hands: &mut dyn Hands) {
        let magazine = (hands.inventory().item(o))
            .and_then(|i| i.weapon.as_ref())
            .is_some_and(|w| w.kind != WeaponKind::Knife);
        let now = hands.now();
        if !magazine || (queue == self.queue && now < self.next_change) {
            return;
        }
        self.queue = queue;
        let mut draw = |min: i32, max: i32| {
            let r = i64::from(hands.draw());
            (i64::from(min) + r % (i64::from(max) - i64::from(min))) as i32
        };
        let q = if queue.min_size == queue.max_size {
            queue.min_size.max(1)
        } else {
            draw(queue.min_size, queue.max_size).max(1)
        };
        let i = if queue.min_interval == queue.max_interval {
            queue.min_interval
        } else {
            draw(queue.min_interval, queue.max_interval)
        };
        self.next_change = now.wrapping_add(i as u32);
        if let Some(w) = (hands.inventory_mut().items.iter_mut())
            .find(|x| x.id == o)
            .and_then(|x| x.weapon.as_mut())
        {
            w.trigger.queue = q;
        }
        let delay = if i == 0 { QUEUE_DELAY } else { i as u32 };
        for a in &mut self.actions {
            if a.object == o && (a.id & 0xFFFF == 21 || a.id & 0xFFFF == 22) {
                a.delay = delay;
            }
        }
    }

    /// **The update** (2.1): the planner's update (W 6.3); when it fails
    /// with an error the goal becomes idle with no object (queue −1, −1,
    /// intervals 300, 300) and the planner is updated once more, whose
    /// error is returned. The engine calls it while the stalker's health is
    /// above 0.
    pub fn update(&mut self, hands: &mut dyn Hands) -> Result<(), String> {
        let result = self.planner_update(hands);
        self.ran = true;
        if result.is_ok() {
            return result;
        }
        self.set_goal(16, None, NO_ENEMY, hands)
            .map_err(|e| format!("{e:?}"))?;
        self.planner_update(hands)
    }

    /// W 6.3.
    fn planner_update(&mut self, hands: &mut dyn Hands) -> Result<(), String> {
        let mut actual = self.actual;
        if actual {
            for (&c, &v) in &self.cached {
                let held = self.evaluator_at_least(c)?;
                if evaluate(&self.items, self.marks, held, &*hands)? != v {
                    actual = false;
                    break;
                }
            }
        }
        if !actual {
            self.actual = true;
            self.cached.clear();
            let steps: Vec<Step> = (self.actions.iter())
                .map(|a| Step {
                    id: a.id,
                    preconditions: &a.conditions,
                    effects: &a.effects,
                })
                .collect();
            let mut planning = Planning {
                items: &self.items,
                marks: self.marks,
                cached: &mut self.cached,
                hands,
            };
            if let Some(plan) = search::search(&mut planning, &self.goal, &steps)? {
                if let Some(&first) = plan.first() {
                    self.plan_first = Some(first);
                }
                self.plan = plan;
            }
        }
        let first = self
            .plan_first
            .ok_or("the item handler has never found a plan with a step (W 6.3)")?;
        if !self.initialized {
            self.initialized = true;
            self.current = Some(first);
            self.initialize(first, hands)?;
        } else if self.current != Some(first) {
            if let Some(c) = self.current {
                self.finalize(c, hands)?;
            }
            self.current = Some(first);
            self.initialize(first, hands)?;
        }
        self.execute(first, hands)
    }

    /// The actuality test's evaluator for cached condition `c` (W 7.2):
    /// the first whose id is not below it.
    fn evaluator_at_least(&self, c: u32) -> Result<u32, String> {
        let mut ids = self.evaluator_ids();
        ids.sort_unstable();
        (ids.into_iter().find(|&e| e >= c)).ok_or_else(|| no_evaluator(c))
    }

    fn evaluator_ids(&self) -> Vec<u32> {
        let mut ids = vec![id(NONE_OBJECT, HANDS_FREE), id(NONE_OBJECT, NO_ITEM)];
        for (&o, &kind) in &self.items {
            let props = match kind {
                ItemKind::Weapon => WEAPON_PROPERTIES,
                ItemKind::Missile => MISSILE_PROPERTIES,
            };
            ids.extend(props.iter().map(|&p| id(o, p)));
        }
        ids
    }

    /// The action W 6.2's `action(id)` finds: the first whose id is not
    /// below `id`.
    fn action_at(&self, id: u32) -> Result<usize, String> {
        let at = self.actions.partition_point(|a| a.id < id);
        if at < self.actions.len() {
            Ok(at)
        } else {
            // TODO(#1896): the position past the end (W 6.4).
            Err(format!(
                "no item handler action at or after {id:#x} (W 6.4)"
            ))
        }
    }

    /// The common start (2.5).
    fn common_start(&mut self, at: usize, now: u32) {
        self.actions[at].start = now;
        self.marks.aimed_1 = false;
        self.marks.aimed_2 = false;
    }

    fn register(&mut self, action: u32, f: TorsoFunction) {
        self.torso.push((action, f));
    }

    /// An action's start (2.5, 3).
    fn initialize(&mut self, id: u32, hands: &mut dyn Hands) -> Result<(), String> {
        let at = self.action_at(id)?;
        let (o, kind, action) = (
            self.actions[at].object,
            self.actions[at].kind,
            self.actions[at].id,
        );
        let now = hands.now();
        match kind {
            Kind::QueueWait => self.actions[at].start = now,
            Kind::Fire => {
                self.actions[at].start = now;
                let release = hands.script_animations_empty() && hands.line_of_fire().non_enemy;
                hands.key(Key::Fire, !release);
            }
            _ => self.common_start(at, now),
        }
        match kind {
            Kind::Show => show(o, hands),
            Kind::Drop if hands.inventory().item(o).is_some() => hands.drop_item(o),
            Kind::Strapping => {
                self.marks.strap_change = true;
                self.register(action, TorsoFunction::Strapped(true));
            }
            Kind::Unstrapping => {
                self.marks.strap_change = true;
                self.register(action, TorsoFunction::Strapped(false));
            }
            Kind::StrappingToIdle | Kind::UnstrappingToIdle => {
                self.register(action, TorsoFunction::StrapChangeDone);
            }
            Kind::Reload => hands.key(Key::Reload, true),
            _ => {}
        }
        Ok(())
    }

    /// An action's run (2.5).
    fn execute(&mut self, id: u32, hands: &mut dyn Hands) -> Result<(), String> {
        let at = self.action_at(id)?;
        let a = &self.actions[at];
        let (o, kind, start, delay) = (a.object, a.kind, a.start, a.delay);
        let now = hands.now();
        let due = now >= start.wrapping_add(delay);
        match kind {
            Kind::Show => show_run(o, hands),
            Kind::Hide => {
                let inventory = hands.inventory_mut();
                if inventory.active_slot.is_some() {
                    inventory.request(None, RequestKind::Other);
                }
                self.marks.m35 = false;
            }
            Kind::Aim(first) if due => {
                if first {
                    self.marks.aimed_1 = true;
                } else {
                    self.marks.aimed_2 = true;
                }
                set_queue_done(o, false, hands);
            }
            Kind::QueueWait if due => set_queue_done(o, false, hands),
            Kind::Fire => {
                if hands.script_animations_empty() && hands.line_of_fire().non_enemy {
                    hands.key(Key::Fire, false);
                } else {
                    // Fire's conditions hold (¬1: `o` is the item in the
                    // hands), where `o` and the item in the hands agree.
                    let firing = (hands.inventory().item(o))
                        .and_then(|i| i.weapon.as_ref())
                        .is_some_and(|w| w.state == hand::FIRE);
                    if !firing {
                        hands.key(Key::Fire, true);
                    }
                }
            }
            Kind::Reload => {
                // Reload's conditions hold (¬1), where `o` and the item in
                // the hands agree.
                let item = hands.inventory().item(o);
                let busy = item.and_then(|i| i.weapon.as_ref()).is_some_and(|w| w.busy);
                if !busy && item.is_some_and(|i| rounds(i) == 0) {
                    hands.key(Key::Reload, true);
                }
            }
            Kind::Threaten if due => hands.key(Key::Fire, false),
            _ => {}
        }
        Ok(())
    }

    /// An action's finish (2.5, 3).
    fn finalize(&mut self, id: u32, hands: &mut dyn Hands) -> Result<(), String> {
        let at = self.action_at(id)?;
        let a = &self.actions[at];
        let (o, kind, action) = (a.object, a.kind, a.id);
        let due = hands.now() >= a.start.wrapping_add(a.delay);
        match kind {
            Kind::QueueWait if !due => set_queue_done(o, false, hands),
            Kind::Fire => hands.key(Key::Fire, false),
            // TODO(#1896): whether the to-idle kinds unregister too.
            Kind::Strapping
            | Kind::Unstrapping
            | Kind::StrappingToIdle
            | Kind::UnstrappingToIdle => self.torso.retain(|&(owner, _)| owner != action),
            _ => {}
        }
        Ok(())
    }

    /// The torso slot's end notification (`SM` 3.5, 3): each function
    /// registered on it, in order, does its part and unregisters itself.
    pub fn torso_ended(&mut self) {
        for (_, f) in std::mem::take(&mut self.torso) {
            match f {
                TorsoFunction::Strapped(v) => self.marks.strapped = v,
                TorsoFunction::StrapChangeDone => self.marks.strap_change = false,
            }
        }
    }
}

fn no_evaluator(c: u32) -> String {
    // TODO(#1896): the evaluator past the end of the list (W 7.2, 6.4).
    format!("no item handler evaluator for {c:#x} (W 7.2)")
}

/// The rounds in weapon `item`'s magazine.
fn rounds(item: &InventoryItem) -> u16 {
    match &item.state {
        ItemState::Weapon(w) => w.ammo_in_magazine,
        _ => 0,
    }
}

fn set_queue_done(o: u16, done: bool, hands: &mut dyn Hands) {
    let item = hands.inventory_mut().items.iter_mut().find(|i| i.id == o);
    if let Some(w) = item.and_then(|i| i.weapon.as_mut()) {
        w.trigger.queue_done = done;
    }
}

/// Show's move (2.5, believed `IS` 5.4's): the item occupying `o`'s slot
/// (`o` included) to the backpack and `o` into its slot, which requests
/// the slot only when it is the active slot or no slot is active or
/// pending (`AS` 7).
fn show(o: u16, hands: &mut dyn Hands) {
    let inventory = hands.inventory_mut();
    let Some(slot) = inventory.item(o).and_then(|i| i.config.slot_number()) else {
        return;
    };
    if let Some(occupant) = inventory.slots[usize::from(slot)] {
        inventory.move_to_backpack(occupant);
    }
    inventory.move_to_backpack(o);
    inventory.place_in_slot(o, slot);
}

/// Show's run (2.5).
fn show_run(o: u16, hands: &mut dyn Hands) {
    let in_hands = hands.inventory().in_hands();
    if in_hands == Some(o) {
        return;
    }
    // TODO(#1896): the busy flag of an item that is not a weapon.
    let busy = |h: &dyn Hands, i: u16| {
        (h.inventory().item(i))
            .and_then(|x| x.weapon.as_ref())
            .is_some_and(|w| w.busy)
    };
    match in_hands {
        None => show(o, hands),
        Some(i) if !hands.has_first_person_part(i) => show(o, hands),
        Some(i) if !busy(hands, i) => show(o, hands),
        Some(_) => {}
    }
}

/// The value of property `c` (2.3), from the world and the marks.
fn evaluate(
    items: &BTreeMap<u16, ItemKind>,
    marks: Marks,
    c: u32,
    hands: &dyn Hands,
) -> Result<bool, String> {
    let (o, p) = ((c >> 16) as u16, c & 0xFFFF);
    let inventory = hands.inventory();
    if o == NONE_OBJECT {
        return match p {
            HANDS_FREE => Ok(hands_free(inventory)),
            NO_ITEM => Ok(false),
            _ => Err(no_evaluator(c)),
        };
    }
    let kind = items.get(&o).ok_or_else(|| no_evaluator(c))?;
    let item = inventory.item(o);
    match kind {
        ItemKind::Weapon => {
            let weapon = item.and_then(|i| i.weapon.as_ref());
            let state = weapon.map(|w| w.state);
            let n = item.map_or(0, rounds);
            Ok(match p {
                HIDDEN => !(inventory.in_hands() == Some(o) && state != Some(hand::SHOWING)),
                STRAPPED => marks.strapped,
                STRAP_CHANGE => marks.strap_change,
                4 => true,
                AIMED_1 => marks.aimed_1,
                AIMED_2 => marks.aimed_2,
                EMPTY => n == 0,
                FULL => item.is_some_and(|i| n == i.config.ammo_mag_size),
                READY => {
                    // TODO(#1753): a weapon's jam (WP-10) is never set yet.
                    let jammed = weapon.is_some_and(|w| w.jammed);
                    !jammed && n > 0 && state != Some(hand::RELOAD)
                }
                SPARE_ROUNDS => hands.ammo_total(o) != u32::from(n),
                QUEUE_1 | QUEUE_2 => !weapon.is_some_and(|w| w.trigger.queue_done),
                5 | 8 | 9 | 11 | 13 | 15 | 19 | 16 | 17 | 20 | 21 | 22 | 25..=28 => false,
                _ => return Err(no_evaluator(c)),
            })
        }
        ItemKind::Missile => {
            let state = item.and_then(|i| i.throwable.as_ref()).map(|t| t.state);
            Ok(match p {
                HIDDEN => state == Some(throwing::state::HIDDEN),
                THROW_BEGIN => state == Some(throwing::state::THROW_BEGIN),
                THROW_ACT => state == Some(throwing::state::THROW_ACT),
                THROW_END => state == Some(throwing::state::THROW_END),
                2 | 16 | 20 | 22 | 25 => false,
                _ => return Err(no_evaluator(c)),
            })
        }
    }
}

/// none.0 (2.1 step 3): no item in the hands, or it is free (`AS` 3.1),
/// or it is showing (hand state 4 for weapons, 1 for missiles).
fn hands_free(inventory: &Inventory) -> bool {
    let Some(item) = inventory.in_hands().and_then(|i| inventory.item(i)) else {
        return true;
    };
    if item.hand_free() {
        return true;
    }
    if let Some(w) = &item.weapon {
        return w.state == hand::SHOWING;
    }
    (item.throwable.as_ref()).is_some_and(|t| t.state == throwing::state::SHOWING)
}

/// The search's view of the handler (W 7.2): world values computed on
/// first need and cached.
struct Planning<'a> {
    items: &'a BTreeMap<u16, ItemKind>,
    marks: Marks,
    cached: &'a mut BTreeMap<u32, bool>,
    hands: &'a mut dyn Hands,
}

impl search::Planning for Planning<'_> {
    fn world_value(&mut self, condition: u32) -> Result<bool, String> {
        if let Some(&v) = self.cached.get(&condition) {
            return Ok(v);
        }
        let v = evaluate(self.items, self.marks, condition, &*self.hands)?;
        self.cached.insert(condition, v);
        Ok(v)
    }

    fn weight(&mut self, _: usize, _: &WorldState, _: &WorldState) -> Result<u16, String> {
        // Every action has weight 1 (2.4).
        Ok(1)
    }
}
