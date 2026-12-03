// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The stalker planner (CH-17, docs/behavior/stalker-planner.md; section
//! numbers are its): a stalker's root planner, its motivation manager of
//! script API W (1), with its properties and evaluators (1.2), actions
//! (1.3) and goals (1.4); the inner planners for death, life without a
//! fight and anomalies (2); the engine's own actions in them (3); the think
//! step of the stalker's scheduled update (5); what a save holds of it (6).
//! The scripts reach the root through W's members and add their own parts
//! to it (4); the root's update hands them control by planning (W 6.3).
//!
//! The combat planner is docs/behavior/stalker-combat.md's (CH-18,
//! [`combat`]); the danger planner is CH-19's: the root holds it as an
//! inner planner whose start raises a script error naming its issue. What
//! the engine's actions ask of systems Volya Engine doesn't run yet
//! (sounds, the item handler, sight, motions) has no receiver, named by
//! TODOs; what they would have to carry out raises a script error naming
//! its issue. The alife planner's smart-terrain property and action are
//! docs/behavior/smart-terrain-jobs.md's (CH-28, 5.1). See
//! docs/architecture/scripts.md, The stalker planner.

pub mod combat;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::action_planner::{
    EngineEvaluate, EngineStep, Evaluation, Phase, PlanPart, Planner, PropertyStorage, RootParts,
    WorldProperty, WorldState,
};
use crate::classes::EnginePart;
use crate::game_object::item_handler::{self, HandlerContext};
use crate::game_object::movement::{
    DEFAULT_INTERVAL, DEFAULT_QUEUE_SIZE, MovementRequest, ObjectTarget, SightRequest, StalkerParts,
};
use crate::game_object::{GameObject, GameObjects};
use crate::inventory::{self, Inventories};
use crate::loader::Scripts;
use crate::object_factory::class_id;
use crate::services::EngineServices;
use crate::simulation::AlifeSimulator;
use crate::simulation::movement::BRAIN_ENTRY;
use crate::sound::creatures::Times;
use crate::sound::creatures::requests::{HUMMING, stalker as stalker_sounds};
use crate::{Error, ErrorKind, Value, call_kept_within};
use volya_engine_core::simulation::NO_ID;
use volya_engine_core::simulation::restrictions;

/// The danger planner (CH-19).
const DANGER: &str = "#1228";
/// A stalker dying while firing (3.2).
const FIRING: &str = "#1507";

/// The properties (conventions, `stalker_ids`).
pub const ALIVE: u32 = 0;
pub const DEAD: u32 = 1;
pub const ALREADY_DEAD: u32 = 2;
pub const ALIFE: u32 = 3;
pub const PUZZLE_SOLVED: u32 = 4;
pub const SMART_TERRAIN_TASK: u32 = 5;
pub const ITEMS: u32 = 6;
pub const ENEMY: u32 = 7;
pub const DANGER_PROPERTY: u32 = 8;
pub const ANOMALY: u32 = 42;
pub const INSIDE_ANOMALY: u32 = 43;

/// The actions (conventions, `stalker_ids`).
pub const ACTION_DEAD: u32 = 0;
pub const ACTION_DYING: u32 = 1;
pub const ACTION_GATHER_ITEMS: u32 = 2;
pub const ACTION_NO_ALIFE: u32 = 3;
pub const ACTION_SMART_TERRAIN_TASK: u32 = 4;
pub const ACTION_SOLVE_ZONE_PUZZLE: u32 = 5;
pub const GET_OUT_OF_ANOMALY: u32 = 10;
pub const DETECT_ANOMALY: u32 = 11;
pub const ACTION_DEATH_PLANNER: u32 = 56;
pub const ACTION_ALIFE_PLANNER: u32 = 57;
pub const ACTION_COMBAT_PLANNER: u32 = 58;
pub const ACTION_ANOMALY_PLANNER: u32 = 59;
pub const ACTION_DANGER_PLANNER: u32 = 60;

/// How long "enemy" stays true after the last update of the enemy choice
/// that had an enemy, ms (1.2).
pub const ENEMY_KEPT_MS: u32 = 3_000;

/// The strap time's delay before its random part, and the random part's
/// range, ms (3.4).
const STRAP_DELAY_MS: u32 = 30_000;
const STRAP_RANDOM_MS: u32 = 30_000;

/// How long after its start the smart-terrain action straps the best
/// weapon, ms (smart-terrain-jobs.md 5.1).
const TASK_STRAP_MS: u32 = 30_000;

/// `object.idle` and `object.strap` (script API V 1.2), the item handler's
/// targets.
const OBJECT_IDLE: i32 = 8;
const OBJECT_STRAP: i32 = 9;

/// The sight type `look.path_dir` (X 6.1).
const LOOK_PATH_DIR: i32 = 1;

/// `detect_anomaly`'s duration before its random part, and the random
/// part's range, ms (3.6).
const DETECT_MS: u32 = 15_000;
const DETECT_RANDOM_MS: u32 = 5_000;

/// The movement targets of `X` 3 the engine's actions set (3).
const GAME_PATH: i32 = 0;
const LEVEL_PATH: i32 = 1;
const DETAIL_LINE: i32 = 0;
const STANDING: i32 = 1;
const WALK: i32 = 0;
const MENTAL_DANGER: i32 = 0;
const MENTAL_FREE: i32 = 1;

/// The radiation zone's class id (1.2, believed).
const RADIATION_ZONE: &[u8] = b"Z_RADIO";
/// The bolt's class id (3.2).
const BOLT: &[u8] = b"II_BOLT";

/// (property, value) pairs.
type Pairs<'a> = &'a [(u32, bool)];

fn state(pairs: Pairs) -> WorldState {
    let properties: Vec<WorldProperty> = (pairs.iter())
        .map(|&(c, v)| WorldProperty::new(c, v))
        .collect();
    WorldState::of(&properties)
}

/// The point of a smart terrain's task (smart-terrain-jobs.md 3.2).
#[derive(Clone, Copy, Debug)]
struct TaskPoint {
    game_vertex: u16,
    level_vertex: u32,
    position: [f32; 3],
}

/// The evaluation functions' access for the engine's own calls (EF).
#[derive(Clone)]
struct Evaluations {
    ctx: crate::game_object::Context,
    store: Rc<RefCell<Option<volya_engine_core::evaluation_functions::Store>>>,
    files: Rc<RefCell<crate::files::FileSystem>>,
}

/// What the engine's evaluators and actions of one stalker read and write.
#[derive(Clone)]
struct Stalker {
    id: u16,
    objects: Rc<RefCell<GameObjects>>,
    services: Rc<RefCell<EngineServices>>,
    inventories: Rc<RefCell<Inventories>>,
    /// The inventory's members, which renew the best weapon; none when the
    /// inventory isn't registered.
    inventory: Option<inventory::Context>,
    simulation: Option<Rc<RefCell<AlifeSimulator>>>,
    /// The evaluation functions (the group rating, stalker-combat.md 4.1).
    evaluations: Option<Evaluations>,
    /// The relations (stalker-combat.md 3.4), when registered.
    relations: Option<crate::relations::Context>,
    /// The sound players (stalker-combat.md conventions: talking), when
    /// registered.
    sounds: Option<Rc<RefCell<crate::sound::ScriptSounds>>>,
    /// The physics state, whose level answers the view ray
    /// (stalker-combat.md 6.5), when registered.
    physics: Option<Rc<RefCell<crate::game_object::physics::PhysicsState>>>,
    /// The state's fatal error, set by a fault the spec believes fatal.
    fatal: Rc<RefCell<Option<String>>>,
}

impl Stalker {
    fn now(&self) -> u32 {
        self.services.borrow().device.time_global()
    }

    /// A memory access fault the spec believes fatal (`what` reads through
    /// a null reference): a fatal error (our wording), the state stopped;
    /// an earlier fatal error stands. The error to raise.
    #[track_caller]
    fn access_violation(&self, what: &str) -> String {
        if let Some(earlier) = self.fatal.borrow().clone() {
            return earlier;
        }
        crate::services::report_fatal(
            &self.services,
            &self.fatal,
            crate::services::Fatal {
                function: what,
                file: file!(),
                line: std::panic::Location::caller().line(),
                expression: "fatal error",
                description: "<no expression>",
                arguments: &["access violation"],
            },
        )
    }

    /// Its sound player asked to play collection `collection` with `times`
    /// and a drawn sound (CH-25 6, the engine's own request); nothing when
    /// the sound isn't registered. A sound that can't be made is S1 5's
    /// fatal error.
    fn play_sound(&self, collection: u32, times: Times) -> Result<(), String> {
        let Some(sounds) = &self.sounds else {
            return Ok(());
        };
        let now = self.now();
        let played = {
            let objects = self.objects.borrow();
            let o = objects.get(self.id);
            sounds
                .borrow_mut()
                .request(o, self.id, collection, times, now)
        };
        played.map_err(|e| {
            crate::services::report_fatal(
                &self.services,
                &self.fatal,
                crate::services::Fatal {
                    function: "play_sound",
                    file: file!(),
                    line: line!(),
                    expression: "fatal error",
                    description: "<no expression>",
                    arguments: &[&e],
                },
            )
        })
    }

    fn with<R>(&self, f: impl FnOnce(&GameObject) -> R) -> Result<R, String> {
        let objects = self.objects.borrow();
        let o = objects
            .get(self.id)
            .ok_or_else(|| format!("the stalker planner: object {} is gone", self.id))?;
        Ok(f(o))
    }

    fn choices(&self) -> Result<crate::game_object::Choices, String> {
        self.with(|o| {
            o.stalker
                .as_ref()
                .map(|s| s.choices.clone())
                .unwrap_or_default()
        })
    }

    /// Its health (CH-5) is above 0 (1.2).
    fn alive(&self) -> Result<bool, String> {
        self.with(|o| o.entity.as_ref().is_some_and(|e| e.health > 0.0))
    }

    /// The enemy rule (1.2): a chosen enemy, or the clock less than
    /// 3,000 ms past the recorded time (0 until the choice first has one).
    fn enemy(&self) -> Result<bool, String> {
        let choices = self.choices()?;
        Ok(choices.enemy.is_some()
            || self.now().wrapping_sub(choices.enemy_chosen_at) < ENEMY_KEPT_MS)
    }

    /// The anomaly rule (1.2), reading the stored `anomaly` of the root's
    /// set `root`.
    fn anomaly_rule(&self, root: &PropertyStorage) -> Result<bool, String> {
        if self.touches_anomaly()? || root.get(ANOMALY) == Some(true) {
            self.anomaly_condition()
        } else {
            Ok(false)
        }
    }

    /// A draw in [0, `n`) of the random parts' sequence (3.4.1).
    fn draw(&self, n: u32) -> u32 {
        self.services.borrow_mut().random_parts.draw(n)
    }

    /// Its best weapon, renewed (CH-20; script API S 8.4); none without
    /// the inventory.
    fn renew_best_weapon(&self) -> Result<Option<u16>, String> {
        match &self.inventory {
            Some(ctx) => inventory::renew_best_weapon(ctx, self.id),
            None => Ok(None),
        }
    }

    /// Its best weapon as last chosen (CH-20; `SI` 8.4), not renewed.
    fn best_weapon(&self) -> Option<u16> {
        (self.inventory.as_ref()).and_then(|ctx| inventory::weapon_choice(ctx, self.id).best)
    }

    /// The item in its active slot.
    fn active_item(&self) -> Option<u16> {
        let inventories = self.inventories.borrow();
        let inventory = &inventories.owner(self.id)?.inventory;
        let slot = inventory.active_slot?;
        inventory.slots.get(usize::from(slot)).copied().flatten()
    }

    /// The firing condition of `action_dying` (3.2), which needs the
    /// dying-fire flag: the death doesn't set it yet (TODO(#1507)); with it set, the
    /// condition's other terms (the inventory's weight, the active weapon's
    /// rounds, 501 ms past the death time) are #1507's.
    fn firing(&self) -> Result<bool, String> {
        let flag = self.with(|o| o.stalker.as_ref().is_some_and(|s| s.dying_fire))?;
        if !flag {
            return Ok(false);
        }
        Err(format!(
            "action_dying: a stalker dying while firing isn't carried out yet (TODO({FIRING}))"
        ))
    }

    /// Whether it touches a zone object that is not a radiation zone (1.2,
    /// 2.3).
    fn touches_anomaly(&self) -> Result<bool, String> {
        let objects = self.objects.borrow();
        let o = objects
            .get(self.id)
            .ok_or_else(|| format!("the stalker planner: object {} is gone", self.id))?;
        let touching = o
            .stalker
            .as_ref()
            .map(|s| s.touching.as_slice())
            .unwrap_or_default();
        let radiation = class_id(RADIATION_ZONE);
        Ok(touching.iter().any(|t| {
            objects.get(*t).is_some_and(|z| {
                z.kinds.has(crate::game_object::Kinds::ANOMALOUS_ZONE) && z.class_id != radiation
            })
        }))
    }

    /// In an anomaly, the anomaly rule's condition (1.2): true without a
    /// chosen enemy; with one, when the group rating (stalker-combat.md
    /// 4.2) is 0.
    fn anomaly_condition(&self) -> Result<bool, String> {
        if self.choices()?.enemy.is_none() {
            Ok(true)
        } else {
            Ok(combat::group_rating(self)? == 0)
        }
    }

    /// The simulation exists (2.2).
    fn simulation_exists(&self) -> bool {
        (self.simulation.as_ref()).is_some_and(|s| s.borrow().simulation.is_some())
    }

    /// Sets movement targets of `X` 3 (3).
    fn request(&self, f: impl FnOnce(&mut MovementRequest)) -> Result<(), String> {
        let mut objects = self.objects.borrow_mut();
        let request = objects
            .get_mut(self.id)
            .and_then(|o| o.movement.stalker.as_mut())
            .map(|p| &mut p.request)
            .ok_or_else(|| format!("the stalker planner: object {} has no movement", self.id))?;
        f(request);
        Ok(())
    }

    /// The common start of 3.3 – 3.5: no desired direction, detail path
    /// line, standing, walking, with `path` and `mental`.
    fn start_targets(&self, path: Option<i32>, mental: i32) -> Result<(), String> {
        self.request(|r| {
            r.desired_direction_set = false;
            if let Some(path) = path {
                r.target.path_type = path;
            }
            r.detail_path_type = DETAIL_LINE;
            r.target.body_state = STANDING;
            r.target.movement_type = WALK;
            r.target.mental_state = mental;
        })
    }

    /// `f` on its stalker parts.
    fn parts(&self, f: impl FnOnce(&mut StalkerParts)) -> Result<(), String> {
        let mut objects = self.objects.borrow_mut();
        let parts = (objects.get_mut(self.id))
            .and_then(|o| o.movement.stalker.as_mut())
            .ok_or_else(|| format!("the stalker planner: object {} has no movement", self.id))?;
        f(parts);
        Ok(())
    }

    /// Its script animations cleared as `clear_animations()` clears them
    /// (X 10.3).
    fn clear_animations(&self) -> Result<(), String> {
        self.parts(|s| s.motions.clear_animations())
    }

    /// The handlers' context, when the physics state is registered.
    fn handlers(&self) -> Option<HandlerContext> {
        Some(HandlerContext {
            objects: Rc::clone(&self.objects),
            services: Rc::clone(&self.services),
            physics: Rc::clone(self.physics.as_ref()?),
            relations: self.relations.clone(),
        })
    }

    /// Its line-of-fire test (CH-20 4.3), at most once per frame.
    fn line_of_fire(&self) -> Result<volya_engine_core::stalker_weapons::LineOfFire, String> {
        let h = (self.handlers()).ok_or("the line-of-fire test: no physics state")?;
        Ok(h.line_of_fire(self.id, None))
    }

    /// Its item handler's goal (CH-20 2.2) with `queue` and `intervals`;
    /// without the physics state only the target is kept.
    fn item_goal(
        &self,
        action: i32,
        object: Option<u16>,
        queue: (i32, i32),
        intervals: (u32, u32),
    ) -> Result<(), String> {
        let target = ObjectTarget {
            action,
            object,
            queue,
            intervals,
        };
        match self.handlers() {
            Some(h) => h.set_goal(self.id, target),
            None => self.parts(|s| s.object_target = Some(target)),
        }
    }

    /// Its item handler's goal as `set_item(action, object)` sets it (X
    /// 10.1).
    fn set_item(&self, action: i32, object: Option<u16>) -> Result<(), String> {
        self.item_goal(
            action,
            object,
            (DEFAULT_QUEUE_SIZE, DEFAULT_QUEUE_SIZE),
            (DEFAULT_INTERVAL, DEFAULT_INTERVAL),
        )
    }

    /// Whether its weapon is strapped, as `weapon_strapped()` answers (X
    /// 10.2, [`item_handler::strapped`]).
    fn weapon_strapped(&self) -> bool {
        let system = (self.physics.as_ref()).and_then(|p| p.borrow().system.clone());
        let Some(system) = system else {
            return false;
        };
        let objects = self.objects.borrow();
        let Some(s) = objects
            .get(self.id)
            .and_then(|o| o.movement.stalker.as_ref())
        else {
            return false;
        };
        let mut inventories = self.inventories.borrow_mut();
        let Some(owner) = inventories.owner_mut(self.id) else {
            return false;
        };
        item_handler::strapped(&system, &s.handler, &mut owner.inventory).0
    }

    /// The brains' Lua side's operation `op` on it ([`BRAIN_ENTRY`]).
    fn brain(&self, op: &str) -> Result<Vec<Value>, String> {
        let args = [Value::from(op), Value::Number(f64::from(self.id))];
        call_kept_within(BRAIN_ENTRY, &args).map_err(|e| e.message)
    }

    /// Property 5, `property_smart_terrain_task` (smart-terrain-jobs.md
    /// 5.1): false without a simulation; otherwise the smart-terrain choice
    /// (`OS` 7.2, K 12.1 step 1, with its interval and per-object setting)
    /// is run for it, then true when it has a smart terrain.
    fn has_smart_terrain_task(&self) -> Result<bool, String> {
        let Some(simulation) = (self.simulation.as_ref()).filter(|_| self.simulation_exists())
        else {
            return Ok(false);
        };
        self.brain("choose")?;
        let shared = simulation.borrow();
        let terrain = (shared.simulation.as_ref()).and_then(|s| s.smart_terrain(self.id));
        Ok(terrain.is_some_and(|t| t != NO_ID))
    }

    /// Its smart terrain's task (smart-terrain-jobs.md 3.2): the point's
    /// game vertex, level vertex and position.
    fn task(&self) -> Result<TaskPoint, String> {
        let got = self.brain("task")?;
        let n = |i: usize| match got.get(i) {
            Some(Value::Number(n)) => Ok(*n),
            _ => Err("action_smart_terrain_task: the task's point is not a number".to_owned()),
        };
        Ok(TaskPoint {
            game_vertex: n(0)? as u16,
            level_vertex: n(1)? as u32,
            position: [n(2)? as f32, n(3)? as f32, n(4)? as f32],
        })
    }

    /// The movement targets toward the task's point (smart-terrain-jobs.md
    /// 5.1; 3.4): on the task's game vertex a level path to its level
    /// vertex and position when the vertex is accessible, otherwise the
    /// destination requested from them ([`Self::request_place`]); on
    /// another game vertex a game path to the task's game vertex.
    fn go_to(&self, task: TaskPoint) -> Result<(), String> {
        if self.with(|o| o.game_vertex)? != task.game_vertex {
            return self.request(|r| {
                r.target.path_type = GAME_PATH;
                r.dest_game_vertex = Some(task.game_vertex);
            });
        }
        self.request(|r| r.target.path_type = LEVEL_PATH)?;
        if self.accessible_vertex(task.level_vertex) {
            return self.set_destination(task.level_vertex, task.position);
        }
        self.request_place(task.level_vertex, task.position)
    }

    /// Whether level vertex `vertex` is accessible to its restrictions (X
    /// 5); without a level graph nothing is restricted (as the member, our
    /// choice).
    fn accessible_vertex(&self, vertex: u32) -> bool {
        let mut objects = self.objects.borrow_mut();
        (objects.with_restrictions(self.id, |g, r, _| r.accessible_vertex(g, vertex)))
            .unwrap_or(true)
    }

    /// The destination vertex and the desired position (X 3), a vertex
    /// other than the previous one marking the path to be rebuilt (CH-9
    /// 4.1).
    fn set_destination(&self, vertex: u32, position: [f32; 3]) -> Result<(), String> {
        self.parts(|p| {
            if p.request.dest_level_vertex != Some(vertex) {
                p.path_outdated = true;
            }
            p.request.dest_level_vertex = Some(vertex);
            p.request.desired_position = position;
            p.request.desired_position_set = true;
        })
    }

    /// The destination requested from position `position` and level vertex
    /// `vertex` (CH-9 4.1): the position put on the vertex's plane when it
    /// lies in the vertex's cell, otherwise the vertex's position; both
    /// kept when accessible, otherwise the nearest accessible place
    /// (`accessible_nearest`) of the vertex's position (an inaccessible
    /// vertex) or of the position. Without a level graph nothing is
    /// restricted (our choice, as [`Self::accessible_vertex`]).
    fn request_place(&self, vertex: u32, position: [f32; 3]) -> Result<(), String> {
        let place = {
            let mut objects = self.objects.borrow_mut();
            objects.with_restrictions(self.id, |g, r, border| {
                // 1.
                let at = g.ai.position(vertex);
                let p = match at {
                    Some(_) if g.ai.cell_contains(vertex, position) => {
                        let y = g.ai.plane_height(vertex, position[0], position[2]);
                        [position[0], y.unwrap_or(position[1]), position[2]]
                    }
                    Some(at) => at,
                    None => position,
                };
                // 2 – 4.
                match (r.accessible_position(g, p), r.accessible_vertex(g, vertex)) {
                    (true, true) => Some((vertex, p)),
                    (true, false) => r.accessible_nearest(g, border, at.unwrap_or(p)),
                    (false, _) => r.accessible_nearest(g, border, p),
                }
            })
        };
        let (vertex, position) = match place {
            None => (vertex, position),
            Some(found) => found.ok_or_else(|| {
                "the stalker planner: no accessible vertex near the restrictions' border \
                 (unestablished)"
                    .to_owned()
            })?,
        };
        self.set_destination(vertex, position)
    }

    /// Adds the zone objects `zones` to its in-restrictions by object id
    /// (CH-9 2.3's dynamic restrictions, no out ids): each online one whose
    /// name does not already occur in its combined in-text, its name added
    /// as `add_restrictions` adds it, the path marked to be rebuilt when
    /// one is. TODO(#1254): the simulation object's "add" of each id.
    fn add_in_restrictions(&self, zones: &[u16]) -> Result<(), String> {
        let mut objects = self.objects.borrow_mut();
        let Some((_, combined)) = objects.combined_restrictions(self.id) else {
            return Ok(());
        };
        let occurs = |text: &[u8], name: &[u8]| text.windows(name.len()).any(|w| w == name);
        let mut names: Vec<u8> = Vec::new();
        for &z in zones {
            let Some(name) = objects.get(z).and_then(|o| o.name.clone()) else {
                continue;
            };
            if name.is_empty() || occurs(&combined, &name) || occurs(&names, &name) {
                continue;
            }
            if !names.is_empty() {
                names.push(b',');
            }
            names.extend(&name);
        }
        if names.is_empty() {
            return Ok(());
        }
        let fighter = (objects.get_mut(self.id))
            .and_then(|o| o.movement.fighter.as_mut())
            .ok_or_else(|| format!("the stalker planner: object {} is not a fighter", self.id))?;
        fighter.own_in_restrictions = restrictions::union(&fighter.own_in_restrictions, &names);
        fighter.path_outdated = true;
        Ok(())
    }

    /// The slot items in a run of `action_dying` (3.2): the slots from 0
    /// to 10 in order, each slot's item dealt with before the next slot is
    /// visited; an empty slot and a bolt passed over (the bolt test first,
    /// so a bolt in the active slot is neither moved nor marked). The
    /// active slot's item gets the dropped mark (script API S 5.4), which
    /// the inventories' update turns into event 3; every other one is moved
    /// to the backpack (inventory-screen 5.4 **to backpack**, refused for
    /// an item already there; no event: it stays in the inventory).
    /// TODO(#1865): the move's other effects (the owner's handler for the
    /// item's change of place) are unstated.
    fn deal_with_slot_items(&self) {
        let bolt = class_id(BOLT);
        let objects = self.objects.borrow();
        let mut inventories = self.inventories.borrow_mut();
        let Some(owner) = inventories.owner(self.id) else {
            return;
        };
        let active = owner.inventory.active_slot;
        let slots = owner.inventory.slots;
        for (slot, item) in slots.iter().enumerate() {
            let Some(item) = *item else { continue };
            if objects.get(item).is_some_and(|o| o.class_id == bolt) {
                continue;
            }
            if active.is_some_and(|a| usize::from(a) == slot) {
                inventories.mark_dropped(item);
            } else if let Some(owner) = inventories.owner_mut(self.id) {
                owner.inventory.move_to_backpack(item);
            }
        }
    }

    /// The root's in-cover flag (3.1; stalker-combat.md 5.1).
    fn set_in_cover(&self, on: bool) -> Result<(), String> {
        let mut objects = self.objects.borrow_mut();
        let o = (objects.get_mut(self.id))
            .ok_or_else(|| format!("the stalker planner: object {} is gone", self.id))?;
        if let Some(s) = o.stalker.as_mut() {
            s.in_cover = on;
        }
        Ok(())
    }

    /// Its movement disabled as by `movement_enabled(false)` (3.2; X 4.2).
    fn disable_movement(&self) -> Result<(), String> {
        let mut objects = self.objects.borrow_mut();
        let o = (objects.get_mut(self.id))
            .ok_or_else(|| format!("the stalker planner: object {} is gone", self.id))?;
        crate::game_object::movement::set_movement_enabled(o, false);
        Ok(())
    }
}

/// 3.1: what every engine action does besides its own step: starting
/// records the clock as its start time (the action's default), resets the
/// stalker's motion manager (CH-11, believed its script animation
/// request; TODO(#1129): no motion manager yet) and clears the root's
/// in-cover flag (stalker-combat.md 5.1); finishing resets the same motion
/// request (TODO(#1129)).
fn engine_action(
    st: &Stalker,
    step: impl Fn(Phase) -> Result<(), String> + 'static,
) -> Option<EngineStep> {
    let st = st.clone();
    Some(Rc::new(move |phase| {
        if phase == Phase::Initialize {
            st.set_in_cover(false)?;
        }
        step(phase)
    }))
}

/// An engine planner action's own step (W 8): the engine start of 3.1 is
/// an action's, not a planner's.
fn planner_step(step: impl Fn(Phase) -> Result<(), String> + 'static) -> Option<EngineStep> {
    Some(Rc::new(step))
}

fn constant(value: bool) -> Evaluation {
    Evaluation::Constant(value)
}

fn engine(f: impl Fn() -> Result<bool, String> + 'static) -> Evaluation {
    let f: EngineEvaluate = Rc::new(f);
    Evaluation::Engine(f)
}

/// What building a planner makes.
struct Builder<'a> {
    s: &'a mut Scripts,
    parts: Vec<EnginePart>,
}

impl Builder<'_> {
    fn evaluator(&mut self, planner: EnginePart, id: u32, e: Evaluation) -> Result<(), Error> {
        let part = self.s.add_engine_evaluator(planner, id, e)?;
        self.parts.push(part);
        Ok(())
    }

    fn action(
        &mut self,
        planner: EnginePart,
        id: u32,
        pre: Pairs,
        effect: (u32, bool),
        step: Option<EngineStep>,
    ) -> Result<(), Error> {
        let part = (self.s).add_engine_action(planner, id, &state(pre), &state(&[effect]), step)?;
        self.parts.push(part);
        Ok(())
    }

    fn planner(
        &mut self,
        planner: EnginePart,
        id: u32,
        pre: Pairs,
        effect: (u32, bool),
        step: Option<EngineStep>,
    ) -> Result<EnginePart, Error> {
        let part = (self.s).add_engine_planner_action(
            planner,
            id,
            &state(pre),
            &state(&[effect]),
            step,
        )?;
        self.parts.push(part);
        Ok(part)
    }

    /// An action (or, with `inner`, a planner action) with several effects
    /// and its weight (CH-18 2.1). Its part.
    fn add(
        &mut self,
        planner: EnginePart,
        id: u32,
        (pre, effects): (Pairs, Pairs),
        weight: u16,
        step: Option<EngineStep>,
        inner: bool,
    ) -> Result<EnginePart, Error> {
        let (pre, effects) = (state(pre), state(effects));
        let part = if inner {
            (self.s).add_engine_planner_action(planner, id, &pre, &effects, step)?
        } else {
            (self.s).add_engine_action(planner, id, &pre, &effects, step)?
        };
        self.s.with_action(part, |a| a.weight = weight);
        self.parts.push(part);
        Ok(part)
    }

    fn storage(&self, planner: EnginePart) -> Result<PropertyStorage, Error> {
        (self.s.with_planner(planner, |p| p.storage.clone())).ok_or_else(|| Error {
            kind: ErrorKind::Api,
            message: "not a planner".into(),
        })
    }
}

impl Scripts {
    /// Builds stalker `id`'s root, set up with its handle `handle` (1.1):
    /// the seven evaluators of 1.2, then the six actions of 1.3 (the inner
    /// planners built as they are added, 2), its goal the life goal until
    /// its first update chooses (1.4). The root and every engine part made.
    pub(crate) fn build_root(&mut self, id: u16, handle: EnginePart) -> Result<RootParts, Error> {
        let (objects, services) = self.planner_shared()?;
        let inventories = objects.borrow().inventories();
        // The stalker's reload reads its section into its memory, which
        // sets the enemy rule's recorded time to 0 (1.2).
        if let Some(s) = (objects.borrow_mut().get_mut(id)).and_then(|o| o.stalker.as_mut()) {
            s.choices.enemy_chosen_at = 0;
        }
        let inventory = self.inventory_context().ok();
        let simulation = (self.simulation_state.as_ref()).map(|r| Rc::clone(&r.ctx.state));
        let evaluations = match (self.object_context(), self.registered()) {
            (Ok(ctx), Ok(r)) => Some(Evaluations {
                ctx,
                store: Rc::clone(&r.evaluation_store),
                files: Rc::clone(&r.files),
            }),
            _ => None,
        };
        let stalker = Stalker {
            id,
            objects: Rc::clone(&objects),
            services,
            inventories,
            inventory,
            simulation,
            evaluations,
            relations: self.relations_context(),
            sounds: self.script_sounds(),
            physics: self.physics_state().ok(),
            fatal: self.fatal_flag(),
        };
        let root = self.new_engine_planner(Some(handle))?;
        let mut b = Builder {
            s: self,
            parts: Vec::new(),
        };
        let root_storage = b.storage(root)?;
        (objects.borrow_mut().root_storages).insert(id, root_storage.clone());
        // 1.2, in their order.
        b.evaluator(root, ALREADY_DEAD, constant(false))?;
        b.evaluator(root, PUZZLE_SOLVED, constant(false))?;
        let st = stalker.clone();
        b.evaluator(root, ALIVE, engine(move || st.alive()))?;
        let st = stalker.clone();
        b.evaluator(root, ENEMY, engine(move || st.enemy()))?;
        let st = stalker.clone();
        b.evaluator(
            root,
            DANGER_PROPERTY,
            engine(move || Ok(st.choices()?.danger)),
        )?;
        let st = stalker.clone();
        let stored = root_storage.clone();
        b.evaluator(root, ANOMALY, engine(move || st.anomaly_rule(&stored)))?;
        let st = stalker.clone();
        b.evaluator(
            root,
            ITEMS,
            engine(move || Ok(st.choices()?.item.is_some())),
        )?;
        // 1.3, in their order.
        let death = b.planner(
            root,
            ACTION_DEATH_PLANNER,
            &[(ALIVE, false), (ALREADY_DEAD, false)],
            (ALREADY_DEAD, true),
            None,
        )?;
        build_death_planner(&mut b, death, &stalker)?;
        let alife = b.planner(
            root,
            ACTION_ALIFE_PLANNER,
            &[
                (ALIVE, true),
                (ENEMY, false),
                (ANOMALY, false),
                (DANGER_PROPERTY, false),
                (ITEMS, false),
                (PUZZLE_SOLVED, false),
            ],
            (PUZZLE_SOLVED, true),
            None,
        )?;
        build_alife_planner(&mut b, alife, &stalker)?;
        combat::build(&mut b, root, &stalker, &root_storage)?;
        b.planner(
            root,
            ACTION_DANGER_PLANNER,
            &[
                (ALIVE, true),
                (ENEMY, false),
                (ANOMALY, false),
                (DANGER_PROPERTY, true),
            ],
            (DANGER_PROPERTY, false),
            planner_step(|phase| match phase {
                Phase::Initialize => Err(format!(
                    "the stalker's danger planner is CH-19's (TODO({DANGER}))"
                )),
                _ => Ok(()),
            }),
        )?;
        // 2.3: each update of the anomaly planner, after its general
        // update, copies its stored `anomaly` into the root's set; the
        // planner's own set is known once it is made.
        let own: Rc<RefCell<Option<PropertyStorage>>> = Rc::default();
        let copied = Rc::clone(&own);
        let to_root = root_storage.clone();
        let anomaly = b.planner(
            root,
            ACTION_ANOMALY_PLANNER,
            &[(ALIVE, true), (ANOMALY, true)],
            (ANOMALY, false),
            planner_step(move |phase| {
                if phase == Phase::Execute
                    && let Some(own) = &*copied.borrow()
                    && let Some(v) = own.get(ANOMALY)
                {
                    to_root.set(ANOMALY, v);
                }
                Ok(())
            }),
        )?;
        *own.borrow_mut() = Some(b.storage(anomaly)?);
        build_anomaly_planner(&mut b, anomaly, &stalker, &root_storage)?;
        let st = stalker.clone();
        b.action(
            root,
            ACTION_GATHER_ITEMS,
            &[
                (ALIVE, true),
                (ENEMY, false),
                (ANOMALY, false),
                (DANGER_PROPERTY, false),
                (ITEMS, true),
            ],
            (ITEMS, false),
            engine_action(&stalker, move |phase| gather_items(&st, phase)),
        )?;
        // 1.4: the life goal until the first update chooses.
        let life = state(&[(PUZZLE_SOLVED, true)]);
        b.s.with_planner(root, |p| p.set_goal(&life));
        Ok((root, b.parts))
    }

    /// The think step of stalker `id` (5.2), or, when scripts have taken
    /// it over (CH-24), the scripted actions instead (5.1 step 3; the
    /// local-control flag believed always set): the root's update (1.4:
    /// the goal choice, then the general update), then, when it is alive,
    /// its movement (CH-10, [`Self::stalker_movement_update`]). Its place
    /// in the scheduled update is after the
    /// binder's `update` (5.1 step 2).
    pub fn think_step(&mut self, id: u16) -> Result<(), Error> {
        let (objects, _) = self.planner_shared()?;
        let scripted = (objects.borrow().get(id))
            .and_then(|o| o.scripted.as_ref())
            .is_some_and(|c| c.controlled);
        // TODO(#1136): under script control the movement update's own step
        // (CH-10 3.1 step 3).
        if scripted {
            return self.run_action_queue(id);
        }
        self.update_motivation_manager(id)?;
        self.stalker_movement_update(id)?;
        Ok(())
    }

    /// The root's saved state of stalker `id` (6): the end of its saved
    /// state.
    pub fn save_motivation_manager(&self, id: u16) -> Result<Vec<u8>, Error> {
        let root = self.motivation_manager(id).ok_or_else(|| no_root(id))?;
        let mut out = Vec::new();
        self.save_planner(root, &mut out)?;
        Ok(out)
    }

    /// Loads stalker `id`'s root from `bytes` as [`Self::save_motivation_manager`]
    /// wrote it (6): the bytes read. The mark loading sets on a planner is
    /// read by nothing, so none is kept.
    pub fn load_motivation_manager(&self, id: u16, bytes: &[u8]) -> Result<usize, Error> {
        let root = self.motivation_manager(id).ok_or_else(|| no_root(id))?;
        self.load_planner(root, bytes)
    }

    /// A planner's state (6): its evaluators' own state (none of the
    /// engine's or W's evaluators writes any), its actions' own state (an
    /// inner planner writes its planner state the same way; the others
    /// none), then its stored set.
    fn save_planner(&self, planner: EnginePart, out: &mut Vec<u8>) -> Result<(), Error> {
        let (actions, storage) = self.planner_parts(planner)?;
        for action in actions {
            if self.inner_planner(action).is_some() {
                self.save_planner(action, out)?;
            }
        }
        storage.save(out);
        Ok(())
    }

    fn load_planner(&self, planner: EnginePart, bytes: &[u8]) -> Result<usize, Error> {
        let (actions, storage) = self.planner_parts(planner)?;
        let mut at = 0;
        for action in actions {
            if self.inner_planner(action).is_some() {
                at += self.load_planner(action, &bytes[at..])?;
            }
        }
        let read = (bytes.get(at..))
            .and_then(|rest| storage.load(rest))
            .ok_or_else(|| Error {
                kind: ErrorKind::Runtime,
                message: "the stalker planner's saved state ends early".into(),
            })?;
        Ok(at + read)
    }

    /// A planner's actions' parts in id order, and its stored set.
    fn planner_parts(
        &self,
        planner: EnginePart,
    ) -> Result<(Vec<EnginePart>, PropertyStorage), Error> {
        self.with_planner(planner, |p| {
            (
                p.actions.iter().map(|a| a.object).collect(),
                p.storage.clone(),
            )
        })
        .ok_or_else(|| Error {
            kind: ErrorKind::Api,
            message: "not a planner".into(),
        })
    }

    fn inner_planner(&self, part: EnginePart) -> Option<Rc<RefCell<Planner>>> {
        self.with_part(part, |p: &mut PlanPart| p.planner.clone())
            .flatten()
    }
}

fn no_root(id: u16) -> Error {
    Error {
        kind: ErrorKind::Api,
        message: format!("object {id} has no motivation manager"),
    }
}

/// 2.1: building stores dead = false in its own set, then adds its parts.
fn build_death_planner(b: &mut Builder, death: EnginePart, stalker: &Stalker) -> Result<(), Error> {
    let own = b.storage(death)?;
    own.set(DEAD, false);
    b.evaluator(death, ALREADY_DEAD, constant(false))?;
    let stored = own.clone();
    b.evaluator(
        death,
        DEAD,
        engine(move || Ok(stored.get(DEAD) == Some(true))),
    )?;
    let st = stalker.clone();
    b.action(
        death,
        ACTION_DYING,
        &[(DEAD, false)],
        (DEAD, true),
        engine_action(stalker, move |phase| dying(&st, &own, phase)),
    )?;
    b.action(
        death,
        ACTION_DEAD,
        &[(DEAD, true)],
        (ALREADY_DEAD, true),
        engine_action(stalker, |_| Ok(())),
    )
}

/// 3.2, `action_dying`, by its firing condition ([`Stalker::firing`]).
/// Starting: while it holds, the fire action and the move to the backpack
/// (#1507). Each run: the movement disabled; then, when it doesn't hold,
/// the slot items dealt with ([`Stalker::deal_with_slot_items`]: the active
/// one marked dropped, the others moved to the backpack) and dead = true
/// stored.
fn dying(st: &Stalker, own: &PropertyStorage, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => st.firing().map(|_| ()),
        Phase::Execute => {
            st.disable_movement()?;
            if st.firing()? {
                return Ok(());
            }
            st.deal_with_slot_items();
            own.set(DEAD, true);
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

/// 2.2: building removes its parts (it has none), then adds them.
fn build_alife_planner(b: &mut Builder, alife: EnginePart, stalker: &Stalker) -> Result<(), Error> {
    b.evaluator(alife, PUZZLE_SOLVED, constant(false))?;
    let st = stalker.clone();
    b.evaluator(
        alife,
        SMART_TERRAIN_TASK,
        engine(move || st.has_smart_terrain_task()),
    )?;
    let st = stalker.clone();
    b.evaluator(alife, ALIFE, engine(move || Ok(st.simulation_exists())))?;
    let st = stalker.clone();
    let strap_time = Cell::new(0);
    b.action(
        alife,
        ACTION_NO_ALIFE,
        &[(ALIFE, false), (PUZZLE_SOLVED, false)],
        (PUZZLE_SOLVED, true),
        engine_action(stalker, move |phase| {
            zone_puzzle(&st, &strap_time, phase, true)
        }),
    )?;
    let st = stalker.clone();
    let start = Cell::new(0);
    b.action(
        alife,
        ACTION_SMART_TERRAIN_TASK,
        &[(ALIFE, true), (SMART_TERRAIN_TASK, true)],
        (SMART_TERRAIN_TASK, false),
        engine_action(stalker, move |phase| smart_terrain_task(&st, &start, phase)),
    )?;
    let st = stalker.clone();
    let strap_time = Cell::new(0);
    b.action(
        alife,
        ACTION_SOLVE_ZONE_PUZZLE,
        &[
            (ALIFE, true),
            (SMART_TERRAIN_TASK, false),
            (PUZZLE_SOLVED, false),
        ],
        (PUZZLE_SOLVED, true),
        engine_action(stalker, move |phase| {
            zone_puzzle(&st, &strap_time, phase, false)
        }),
    )
}

/// `action_smart_terrain_task` (smart-terrain-jobs.md 5.1). Starting: the
/// start recorded in `start`; the script animations cleared; no desired
/// direction, detail line, standing, walking, mental state free; the sight
/// request `look.path_dir` with flags A and B 0 (TODO(#1129): the sight
/// control follows it); the hand idle with the best weapon unless it is
/// strapped, idle without one first; one further movement setting cleared
/// (TODO(#1795): which is unestablished). Each run: from 30,000 ms after
/// the start the best weapon strapped; the humming sound
/// (`sound_humming` with a start delay of 10,000 … 59,999 ms, CH-25 6);
/// the task asked for, and the targets toward
/// its point ([`Stalker::go_to`]). Finishing: the script animations
/// cleared, the setting set again (TODO(#1795)). The best weapon is CH-20's
/// choice as `best_weapon()` renews it.
fn smart_terrain_task(st: &Stalker, start: &Cell<u32>, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            start.set(st.now());
            st.clear_animations()?;
            st.start_targets(None, MENTAL_FREE)?;
            st.parts(|s| {
                s.sight = SightRequest {
                    sight_type: LOOK_PATH_DIR,
                    vector: None,
                    object: None,
                    a: false,
                    b: false,
                    c: None,
                };
            })?;
            let best = st.renew_best_weapon()?;
            st.set_item(OBJECT_IDLE, None)?;
            if best.is_some() && !st.weapon_strapped() {
                st.set_item(OBJECT_IDLE, best)?;
            }
            Ok(())
        }
        Phase::Execute => {
            if st.now() >= start.get().wrapping_add(TASK_STRAP_MS) {
                let best = st.renew_best_weapon()?;
                st.set_item(OBJECT_STRAP, best)?;
            }
            st.play_sound(stalker_sounds::HUMMING, HUMMING)?;
            let task = st.task()?;
            st.go_to(task)
        }
        Phase::Finalize => st.clear_animations(),
    }
}

/// 3.4, `action_no_alife` (`no_alife`) and `action_solve_zone_puzzle`.
/// Starting: no desired direction, game path, detail line, standing,
/// walking, mental state free; `action_no_alife` also drops the desired
/// position; the sight update of 3.3 (TODO(#1129)); the strap time
/// recorded in `strap_time`. Each run: `action_no_alife` plays the humming
/// sound kind (as `action_smart_terrain_task`); both ask the
/// item handler for `idle` with the best weapon, renewed while alive,
/// before the strap time, and from it on for `strap` with the best weapon
/// when alive with one, else `idle` with no object.
fn zone_puzzle(
    st: &Stalker,
    strap_time: &Cell<u32>,
    phase: Phase,
    no_alife: bool,
) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            st.start_targets(Some(GAME_PATH), MENTAL_FREE)?;
            if no_alife {
                st.request(|r| r.desired_position_set = false)?;
            }
            // The start, or, when it holds its best weapon (renewed while
            // alive), 30,000 ms plus a random part after it.
            let start = st.now();
            let holds_best = st.alive()? && {
                let best = st.renew_best_weapon()?;
                best.is_some() && best == st.active_item()
            };
            strap_time.set(if holds_best {
                (start.wrapping_add(STRAP_DELAY_MS)).wrapping_add(st.draw(STRAP_RANDOM_MS))
            } else {
                start
            });
            Ok(())
        }
        Phase::Execute => {
            if no_alife {
                st.play_sound(stalker_sounds::HUMMING, HUMMING)?;
            }
            let alive = st.alive()?;
            if st.now() < strap_time.get() {
                let best = if alive {
                    st.renew_best_weapon()?
                } else {
                    st.best_weapon()
                };
                return st.set_item(OBJECT_IDLE, best);
            }
            match st.best_weapon().filter(|_| alive) {
                Some(best) => st.set_item(OBJECT_STRAP, Some(best)),
                None => st.set_item(OBJECT_IDLE, None),
            }
        }
        Phase::Finalize => Ok(()),
    }
}

/// 3.3, `action_gather_items`. Starting: no desired direction, level
/// path, detail line, standing, walking, mental state danger; the sounds
/// stopped (TODO(#1910)) and the item handler asked to hold the best
/// weapon idle (believed, CH-20's request).
/// Each run: with a chosen item, its level vertex and position as the
/// targets; the sight updated (TODO(#1129)). Finishing: the desired
/// position dropped; the sounds reset if alive (TODO(#1910)).
fn gather_items(st: &Stalker, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            st.start_targets(Some(LEVEL_PATH), MENTAL_DANGER)?;
            let best = st.best_weapon();
            st.set_item(OBJECT_IDLE, best)
        }
        Phase::Execute => {
            let Some(item) = st.choices()?.item else {
                return Ok(());
            };
            let target = {
                let objects = st.objects.borrow();
                objects.get(item).map(|o| {
                    let p = o.placement[3];
                    (o.level_vertex, [p[0], p[1], p[2]])
                })
            };
            match target {
                Some((vertex, position)) => st.request(|r| {
                    r.dest_level_vertex = Some(vertex);
                    r.desired_position = position;
                    r.desired_position_set = true;
                }),
                None => Ok(()),
            }
        }
        Phase::Finalize => st.request(|r| r.desired_position_set = false),
    }
}

/// 2.3: building stores anomaly = false in its own set and the root's,
/// then adds its parts.
fn build_anomaly_planner(
    b: &mut Builder,
    anomaly: EnginePart,
    stalker: &Stalker,
    root: &PropertyStorage,
) -> Result<(), Error> {
    let own = b.storage(anomaly)?;
    own.set(ANOMALY, false);
    root.set(ANOMALY, false);
    let st = stalker.clone();
    b.evaluator(
        anomaly,
        INSIDE_ANOMALY,
        engine(move || {
            if st.touches_anomaly()? {
                st.anomaly_condition()
            } else {
                Ok(false)
            }
        }),
    )?;
    // The root's rule, reading the root's set too.
    let st = stalker.clone();
    let in_root = root.clone();
    b.evaluator(anomaly, ANOMALY, engine(move || st.anomaly_rule(&in_root)))?;
    let st = stalker.clone();
    let stored = own.clone();
    b.action(
        anomaly,
        GET_OUT_OF_ANOMALY,
        &[(INSIDE_ANOMALY, true)],
        (INSIDE_ANOMALY, false),
        engine_action(stalker, move |phase| {
            get_out_of_anomaly(&st, &stored, phase)
        }),
    )?;
    let st = stalker.clone();
    let until = Cell::new(0);
    b.action(
        anomaly,
        DETECT_ANOMALY,
        &[(INSIDE_ANOMALY, false), (ANOMALY, true)],
        (ANOMALY, false),
        engine_action(stalker, move |phase| {
            detect_anomaly(&st, &own, &until, phase)
        }),
    )
}

/// 3.6, `detect_anomaly`. Starting: the sounds stopped (TODO(#1910)); its
/// duration's end recorded in `until`; the throw target set 10 m ahead
/// (CH-20's throw, which no throw reads yet: TODO(#2020)). Each run: while
/// the duration has not passed and no enemy is chosen, the item handler's
/// idle request, whose object is not stated (TODO(#1903)); otherwise
/// anomaly = false stored in the anomaly planner's set.
fn detect_anomaly(
    st: &Stalker,
    own: &PropertyStorage,
    until: &Cell<u32>,
    phase: Phase,
) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            let start = st.now();
            until.set((start.wrapping_add(DETECT_MS)).wrapping_add(st.draw(DETECT_RANDOM_MS)));
            Ok(())
        }
        Phase::Execute => {
            if !(st.now() < until.get() && st.choices()?.enemy.is_none()) {
                own.set(ANOMALY, false);
            }
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

/// 3.5, `get_out_of_anomaly`. Starting: the sounds stopped
/// (TODO(#1910)); the sight update of 3.3 (TODO(#1129)); level path,
/// detail line, standing, walking, mental state danger; the item handler's
/// request, which is not stated (TODO(#1903)); anomaly = true stored in the anomaly planner's
/// set. Each run: the same targets; every zone object it touches (1.2),
/// radiation zones included, added to its in-restrictions by object id,
/// then its destination requested from its own position and level vertex
/// (CH-9 2.3, 4.1).
fn get_out_of_anomaly(st: &Stalker, own: &PropertyStorage, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            st.start_targets(Some(LEVEL_PATH), MENTAL_DANGER)?;
            own.set(ANOMALY, true);
            Ok(())
        }
        Phase::Execute => {
            st.start_targets(Some(LEVEL_PATH), MENTAL_DANGER)?;
            let (touching, vertex, position) = st.with(|o| {
                let touching = (o.stalker.as_ref()).map_or(Vec::new(), |s| s.touching.clone());
                let p = o.placement[3];
                (touching, o.level_vertex, [p[0], p[1], p[2]])
            })?;
            let zones: Vec<u16> = {
                let objects = st.objects.borrow();
                (touching.into_iter())
                    .filter(|&t| {
                        (objects.get(t))
                            .is_some_and(|z| z.kinds.has(crate::game_object::Kinds::ANOMALOUS_ZONE))
                    })
                    .collect()
            };
            st.add_in_restrictions(&zones)?;
            st.request_place(vertex, position)
        }
        Phase::Finalize => Ok(()),
    }
}
