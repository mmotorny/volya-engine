// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The combat planner (CH-18, docs/behavior/stalker-combat.md; section
//! numbers are its): the root's inner planner `action_combat_planner` with
//! its evaluators (3) and actions (6, [`actions`]), its start, update and
//! finish (2.3), the combat cover (5.3) and its cover searches (over
//! [`crate::game_object::covers`], valued by
//! [`crate::level::cover_evaluators`]), the group rating and panic (4,
//! [`group_rating`]) and the planner for killing wounded enemies (7,
//! [`wounded`]).
//!
//! What the combat asks of parts Volya Engine doesn't have yet raises a
//! script error naming the issue:
//! - the weapon's jam and hand state, and the line-of-fire test
//!   (TODO(#1132));
//! - the coordinator's wounded list and enemy list (TODO(#1856)).
//!
//! The sound kinds the actions play are the engine's own requests to the
//! stalker's sound player (CH-25 6, `Combat::play`); the stalker's sounds
//! stopped and reset (TODO(#1910)) and the sight's scripted looks
//! (TODO(#1129)) have no receiver yet.

mod actions;
pub mod rating;
mod wounded;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub(super) use rating::group_rating;

use super::{Builder, Pairs, Stalker, engine, engine_action, planner_step};
use crate::action_planner::{EngineStep, Phase, Planner, PropertyStorage};
use crate::classes::EnginePart;
use crate::game_object::covers::{Search, Tests};
use crate::game_object::movement::{
    Look, MovementRequest, ObjectTarget, SightRequest, StalkerParts,
};
use crate::game_object::{GameObject, GameObjects, Kinds};
use crate::inventory::{self, WeaponChoice};
use crate::level::CoverPoint;
use crate::level::cover_evaluators::{Kind, Threat};
use crate::sound::creatures::Times;
use crate::{Error, ErrorKind};
use volya_engine_core::creature_memory::{Place, danger_type};

/// The properties (conventions, `stalker_ids`; numbers for those it
/// doesn't name).
pub const ENEMY: u32 = 7;
pub const ITEM_TO_KILL: u32 = 9;
pub const FOUND_ITEM_TO_KILL: u32 = 10;
pub const ITEM_CAN_KILL: u32 = 11;
pub const FOUND_AMMO: u32 = 12;
pub const READY_TO_KILL: u32 = 13;
pub const READY_TO_DETOUR: u32 = 14;
pub const SEE_ENEMY: u32 = 15;
pub const ENEMY_SEES_ME: u32 = 16;
pub const PANIC: u32 = 17;
pub const IN_COVER: u32 = 18;
pub const LOOKED_OUT: u32 = 19;
pub const POSITION_HOLDED: u32 = 20;
pub const ENEMY_DETOURED: u32 = 21;
pub const USE_SUDDENNESS: u32 = 22;
pub const PURE_ENEMY: u32 = 23;
pub const USE_CROUCH_TO_LOOK_OUT: u32 = 24;
pub const ENEMY_WOUNDED: u32 = 25;
pub const ENEMY_REACHED: u32 = 26;
pub const PREPARED: u32 = 27;
pub const PLAYER_ON_THE_PATH: u32 = 28;
pub const CRITICALLY_WOUNDED: u32 = 29;
pub const ENEMY_CRITICALLY_WOUNDED: u32 = 30;
pub const AIMED: u32 = 31;
pub const PAUSE_AFTER_KILL: u32 = 32;
pub const KILLING_WOUNDED: u32 = 33;
pub const GRENADE_TO_EXPLODE: u32 = 36;

/// The actions (conventions).
pub const GET_ITEM_TO_KILL: u32 = 12;
pub const MAKE_ITEM_KILLING: u32 = 14;
pub const GET_READY_TO_KILL: u32 = 17;
pub const GET_READY_TO_DETOUR: u32 = 18;
pub const KILL_ENEMY: u32 = 19;
pub const RETREAT_FROM_ENEMY: u32 = 20;
pub const TAKE_COVER: u32 = 21;
pub const LOOK_OUT: u32 = 22;
pub const HOLD_POSITION: u32 = 23;
pub const DETOUR_ENEMY: u32 = 25;
pub const SEARCH_ENEMY: u32 = 26;
pub const HIDE_FROM_GRENADE: u32 = 27;
pub const SUDDEN_ATTACK: u32 = 28;
pub const KILL_ENEMY_IF_NOT_VISIBLE: u32 = 29;
pub const REACH_WOUNDED_ENEMY: u32 = 30;
pub const AIM_AT_WOUNDED: u32 = 31;
pub const PREPARE_WOUNDED_ENEMY: u32 = 32;
pub const KILL_WOUNDED_ENEMY: u32 = 33;
pub const POST_COMBAT_WAIT: u32 = 34;
pub const KILL_IF_PLAYER_ON_THE_PATH: u32 = 35;
pub const CRITICALLY_WOUNDED_ACTION: u32 = 36;
pub const KILL_IF_ENEMY_CRITICALLY_WOUNDED: u32 = 37;
pub const PAUSE_AFTER_KILL_ACTION: u32 = 38;

/// The enemy rule's delay of `enemy` (3.1), ms.
const ENEMY_DELAY_MS: u32 = 3_000;
/// How long after the fight the danger choice takes up no danger (2.3),
/// ms.
const DANGER_PAUSE_MS: u32 = 3_000;
/// The best weapon's `ef_weapon_type` with which can fire holds for an
/// enemy seen within 10,000 ms (6.4).
const CAN_FIRE_WEAPON_TYPE: u32 = 6;

/// The movement targets (X 3).
const LEVEL_PATH: i32 = 1;
const DETAIL_LINE: i32 = 0;
const CROUCH: i32 = 0;
const STANDING: i32 = 1;
const WALK: i32 = 0;
const RUN: i32 = 1;
const STAND: i32 = 2;
const MENTAL_DANGER: i32 = 0;
const MENTAL_FREE: i32 = 1;
const MENTAL_PANIC: i32 = 2;

/// The sight types (X 6.3).
const SIGHT_CURRENT: i32 = 0;
const SIGHT_PATH: i32 = 1;
const SIGHT_POSITION: i32 = 3;
const SIGHT_OBJECT: i32 = 4;
const SIGHT_COVER: i32 = 5;
const SIGHT_FIRE_OBJECT: i32 = 9;

/// The item handler's action numbers (CH-20 2.2).
const FIRE1: i32 = 6;
const IDLE: i32 = 8;
const AIM: i32 = 11;
const RELOAD_BY_DISTANCE: i32 = 13;

/// An item request's minimum and maximum queue sizes and intervals (CH-20
/// 2.2).
type Queue = ((i32, i32), (u32, u32));

/// The queue and intervals of a request without an enemy (SW 4.1, SD
/// conventions).
const NO_QUEUE: Queue = ((-1, -1), (300, 300));

/// The sound kinds the actions play (2.3, 5.5, 6; `stalker_ids`).
#[derive(Clone, Copy, Debug)]
enum Sound {
    /// `sound_injuring` (2), 6.14.
    Injuring,
    /// `sound_alarm` (4), 2.3.
    Alarm,
    /// `sound_backup` (8), 6.4.
    Backup,
    /// `sound_detour` (9), 6.7.
    Detour,
    /// The search sound (5.5): `sound_search1_with_allies` (10) or
    /// `sound_search1_no_allies` (11).
    Search,
    /// The panic sound (5.5): `sound_panic_human` (13) or
    /// `sound_panic_monster` (14).
    Panic,
    /// `sound_need_backup` (18), 6.6.
    NeedBackup,
    /// `sound_kill_wounded` (20), 7.
    KillWounded,
}

/// The attack sound's kinds (5.5): `sound_attack_no_allies` (5) and its
/// values.
const ATTACK_NO_ALLIES: u32 = 5;
const ATTACK_TIMES: Times = Times::of(0, 0, 6_000, 4_000);

/// A cover search a combat action makes around the stalker's position
/// (5.3, 6.5, 6.7, 6.9): its evaluator (5.6) with what it is given, the
/// radius and the common search's flags (SD 5.2).
#[derive(Clone, Copy, Debug)]
struct CoverSearch {
    kind: Kind,
    threat: Threat,
    /// The safe evaluator's level vertex *V* (5.6).
    vertex: Option<u32>,
    radius: f32,
    enemy_test: bool,
    reserve: bool,
    /// A plain search (6.5): SD 5.2's steps 1 and 2 without the
    /// reservation test, the enemy test, the weight and the reservation.
    plain: bool,
}

impl CoverSearch {
    /// A search with the enemy test and the reservation on.
    fn new(kind: Kind, point: [f32; 3], (min, max, third): (f32, f32, f32), radius: f32) -> Self {
        CoverSearch {
            kind,
            threat: Threat {
                point,
                min,
                max,
                third,
            },
            vertex: None,
            radius,
            enemy_test: true,
            reserve: true,
            plain: false,
        }
    }

    fn radius(self, radius: f32) -> Self {
        CoverSearch { radius, ..self }
    }
}

/// The view ray's length and its result without a hit (6.5).
const VIEW_RAY_LENGTH: f32 = 10.0;
const VIEW_RAY_MISS: f32 = 100.0;

/// The last player-on-the-path test (3.4).
#[derive(Clone, Copy, Debug)]
struct PathTest {
    player: u16,
    me: [f32; 3],
    at: [f32; 3],
    result: bool,
}

/// One stalker's combat planner: what its evaluators and actions share.
pub(super) struct Combat {
    st: Stalker,
    /// The combat planner's own stored set.
    own: PropertyStorage,
    /// The root's stored set.
    root: PropertyStorage,
    /// The combat planner, for its load mark (2.3).
    planner: Weak<RefCell<Planner>>,
    /// The planner flag the enemy rule reads (3.1): only the start clears
    /// it, nothing sets it.
    flag: Cell<bool>,
    /// Look out's own sequence and its last draw time (6.5).
    look_out: Cell<(u32, u32)>,
    path_test: Cell<Option<PathTest>>,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn distance2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    dot(d, d)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    distance2(a, b).sqrt()
}

fn position(o: &GameObject) -> [f32; 3] {
    let p = o.placement[3];
    [p[0], p[1], p[2]]
}

fn alive(o: &GameObject) -> bool {
    o.entity.as_ref().is_some_and(|e| e.health > 0.0)
}

/// The distance from `p` to the segment `a` – `b` (3.4, believed).
fn segment_distance(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 {
        (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    distance(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t])
}

/// An angle outside [−π, π] brought into it, modulo 2π (5.2).
fn wrapped(a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    if (-PI..=PI).contains(&a) {
        return a;
    }
    let r = a.rem_euclid(TAU);
    if r > PI { r - TAU } else { r }
}

/// The heading toward `d` (5.2).
fn heading(d: [f32; 3]) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    if d[2].abs() >= 1e-7 {
        let h = (d[0] / d[2]).atan();
        if d[2] < 0.0 { h - PI } else { h }
    } else if d[0].abs() >= 1e-7 {
        if d[0] > 0.0 { FRAC_PI_2 } else { -FRAC_PI_2 }
    } else {
        0.0
    }
}

fn unavailable(what: &str, issue: &str) -> String {
    format!("the stalker's combat: {what} isn't available yet (TODO({issue}))")
}

impl Combat {
    fn id(&self) -> u16 {
        self.st.id
    }

    fn now(&self) -> u32 {
        self.st.now()
    }

    fn objects<R>(&self, f: impl FnOnce(&GameObjects) -> R) -> R {
        f(&self.st.objects.borrow())
    }

    fn objects_mut<R>(&self, f: impl FnOnce(&mut GameObjects) -> R) -> R {
        f(&mut self.st.objects.borrow_mut())
    }

    /// Its own game-object stalker part.
    fn me<R>(&self, f: impl FnOnce(&mut crate::game_object::Stalker) -> R) -> Result<R, String> {
        let id = self.id();
        self.objects_mut(|o| {
            (o.get_mut(id).and_then(|o| o.stalker.as_mut()))
                .map(f)
                .ok_or_else(|| format!("the stalker's combat: object {id} is gone"))
        })
    }

    fn store(&self, pairs: Pairs) {
        for &(p, v) in pairs {
            self.own.set(p, v);
        }
    }

    fn stored(&self, p: u32) -> bool {
        self.own.get(p) == Some(true)
    }

    /// The chosen enemy (CM 5.3).
    fn enemy(&self) -> Result<Option<u16>, String> {
        Ok(self.st.choices()?.enemy)
    }

    fn position_of(&self, id: u16) -> Option<[f32; 3]> {
        self.objects(|o| o.get(id).map(position))
    }

    fn my_position(&self) -> Result<[f32; 3], String> {
        self.position_of(self.id())
            .ok_or_else(|| format!("the stalker's combat: object {} is gone", self.id()))
    }

    /// The stalker sees `object` now (CM conventions).
    fn sees(&self, object: u16) -> bool {
        self.objects(|o| o.senses.sees(self.id(), object))
    }

    /// The enemy sees the stalker now, by its own visual memory (3.2): a
    /// creature's, the player's for the player; false for any other.
    fn seen_by(&self, enemy: u16) -> Result<bool, String> {
        let (player, creature) = self.objects(|o| {
            let player = o.get(enemy).is_some_and(|x| x.kinds.has(Kinds::PLAYER));
            (player, o.senses.creatures.contains_key(&enemy))
        });
        if player {
            return Ok(self.objects(|o| o.senses.watcher_sees(enemy, self.id())));
        }
        Ok(creature && self.objects(|o| o.senses.sees(enemy, self.id())))
    }

    /// A stalker or the player (CM conventions).
    fn human(&self, id: u16) -> bool {
        self.objects(|o| {
            (o.get(id)).is_some_and(|x| x.kinds.has(Kinds::STALKER) || x.kinds.has(Kinds::PLAYER))
        })
    }

    /// The record of `object` (conventions): the object place of the newest
    /// of its group's records.
    fn record(&self, object: u16) -> Option<Place> {
        self.objects(|o| (o.senses.group_of(self.id())).and_then(|g| g.memory.latest(object)))
            .map(|(_, place)| place)
    }

    /// The enemy and its record, when it has one.
    fn enemy_record(&self) -> Result<Option<(u16, Place)>, String> {
        Ok(self.enemy()?.and_then(|e| self.record(e).map(|r| (e, r))))
    }

    fn group<R>(&self, f: impl FnOnce(&crate::game_object::senses::Group) -> R) -> Option<R> {
        self.objects(|o| o.senses.group_of(self.id()).map(f))
    }

    fn group_mut<R>(
        &self,
        f: impl FnOnce(&mut crate::game_object::senses::Group) -> R,
    ) -> Option<R> {
        let id = self.id();
        self.objects_mut(|o| {
            let key = o.senses.creatures.get(&id)?.group?;
            o.senses.groups.get_mut(&key).map(f)
        })
    }

    /// The combat members (conventions).
    fn combat_members(&self) -> Vec<u16> {
        self.group(|g| g.combat.clone()).unwrap_or_default()
    }

    /// The coordinator's member count (conventions).
    fn coordinator_members(&self) -> usize {
        self.group(|g| g.coordinator.len()).unwrap_or(0)
    }

    /// Stalker `id`'s sound player has a sound being played (conventions,
    /// believed).
    fn talking(&self, id: u16) -> bool {
        let Some(sounds) = &self.st.sounds else {
            return false;
        };
        let s = sounds.borrow();
        (s.creatures.players.get(&id))
            .is_some_and(|p| p.queued.iter().any(|q| s.emitter(q.key).is_some()))
    }

    fn no_combat_member_talking(&self) -> bool {
        !self.combat_members().iter().any(|&m| self.talking(m))
    }

    /// Plays a sound kind with its five values (5.5; CH-25 6: the start
    /// delay's maximum and minimum, the pause's, and the index −1, a drawn
    /// sound).
    fn play(&self, sound: Sound) -> Result<(), String> {
        let (kind, times) = match sound {
            Sound::Injuring => (2, Times::NONE),
            Sound::Alarm => (4, Times::NONE),
            Sound::Backup => (8, Times::of(0, 0, 6_000, 4_000)),
            Sound::Detour => (9, Times::NONE),
            Sound::Search => {
                let kind = if self.combat_members().len() > 1 {
                    10
                } else {
                    11
                };
                (kind, Times::of(0, 0, 10_000, 10_000))
            }
            Sound::Panic => {
                let human = self.enemy()?.is_some_and(|e| self.human(e));
                (if human { 13 } else { 14 }, Times::of(0, 0, 10_000, 0))
            }
            Sound::NeedBackup => (18, Times::of(3_000, 3_000, 10_000, 10_000)),
            Sound::KillWounded => (20, Times::NONE),
        };
        self.st.play_sound(kind, times)
    }

    /// The attack sound (5.5): when the enemy is human and no combat member
    /// is talking, `sound_attack_no_allies` with fewer than two combat
    /// members. With more, which kind it is reads the coordinator's enemy
    /// list (TODO(#1856)): nothing is played.
    fn attack_sound(&self) -> Result<(), String> {
        if !self.enemy()?.is_some_and(|e| self.human(e)) || !self.no_combat_member_talking() {
            return Ok(());
        }
        if self.combat_members().len() < 2 {
            return self.st.play_sound(ATTACK_NO_ALLIES, ATTACK_TIMES);
        }
        Ok(())
    }

    // Movement (X 3).

    fn request(&self, f: impl FnOnce(&mut MovementRequest)) -> Result<(), String> {
        self.st.request(f)
    }

    fn parts<R>(&self, f: impl FnOnce(&mut StalkerParts) -> R) -> Result<R, String> {
        let id = self.id();
        self.objects_mut(|o| {
            (o.get_mut(id).and_then(|o| o.movement.stalker.as_mut()))
                .map(f)
                .ok_or_else(|| format!("the stalker's combat: object {id} has no movement"))
        })
    }

    /// No desired direction, path type level, detail line.
    fn level_path(&self) -> Result<(), String> {
        self.request(|r| {
            r.desired_direction_set = false;
            r.target.path_type = LEVEL_PATH;
            r.detail_path_type = DETAIL_LINE;
        })
    }

    fn body(&self, b: i32) -> Result<(), String> {
        self.request(|r| r.target.body_state = b)
    }

    fn movement(&self, m: i32) -> Result<(), String> {
        self.request(|r| r.target.movement_type = m)
    }

    fn mental(&self, m: i32) -> Result<(), String> {
        self.request(|r| r.target.mental_state = m)
    }

    /// The stalker's current body state kept and requested (6.1, 6.2,
    /// believed).
    fn keep_body(&self) -> Result<(), String> {
        let body = self.parts(|p| p.current.body_state)?;
        self.body(body)
    }

    /// The destination level vertex: a different one makes the path not
    /// up to date at once (SD conventions), as `set_dest_level_vertex_id`
    /// does.
    fn set_destination(&self, vertex: u32) -> Result<(), String> {
        self.parts(|p| {
            if p.request.dest_level_vertex != Some(vertex) {
                p.path_outdated = true;
            }
            p.request.dest_level_vertex = Some(vertex);
        })
    }

    /// The stay request (SD conventions): the target and desired position
    /// requested from its own position and level vertex.
    fn stay(&self) -> Result<(), String> {
        let (vertex, at) = self
            .objects(|o| (o.get(self.id())).map(|x| (x.level_vertex, position(x))))
            .ok_or("the stalker's combat: the stalker is gone")?;
        let before = self.parts(|p| p.request.dest_level_vertex)?;
        self.st.request_place(vertex, at)?;
        let after = self.parts(|p| p.request.dest_level_vertex)?;
        if before != after {
            self.parts(|p| p.path_outdated = true)?;
        }
        Ok(())
    }

    /// Going to cover `c` (SD conventions).
    fn go_to_cover(&self, c: CoverPoint) -> Result<(), String> {
        self.set_destination(c.level_vertex)?;
        self.request(|r| {
            r.desired_position = c.position;
            r.desired_position_set = true;
        })
    }

    /// The destination toward a record's place (6.8): its level vertex when
    /// accessible, else the target and desired position requested as SP
    /// 3.4's task request does.
    fn destination(&self, place: Place) -> Result<(), String> {
        if self.st.accessible_vertex(place.vertex) {
            return self.set_destination(place.vertex);
        }
        let before = self.parts(|p| p.request.dest_level_vertex)?;
        self.st.request_place(place.vertex, place.position)?;
        let after = self.parts(|p| p.request.dest_level_vertex)?;
        if before != after {
            self.parts(|p| p.path_outdated = true)?;
        }
        Ok(())
    }

    /// `path_completed()` (X 4.1), as the member answers.
    fn path_completed(&self) -> bool {
        self.objects(|o| {
            let Some(x) = o.get(self.id()) else {
                return false;
            };
            let f = x.movement.fighter.as_ref();
            let outdated = f.is_some_and(|f| f.path_outdated || f.detail_path_outdated);
            let completed = (x.movement.stalker.as_ref())
                .is_some_and(|s| !s.path_outdated && s.movement.path_completed());
            completed && !outdated
        })
    }

    /// The remaining path (SD 4.1): summed segment by segment from the
    /// current path point, at least `length`.
    fn remaining_at_least(&self, length: f32) -> Result<bool, String> {
        self.parts(|p| {
            let Some(d) = &p.movement.detail else {
                return false;
            };
            let mut sum = 0.0;
            for w in d.points.get(d.current..).unwrap_or_default().windows(2) {
                sum += distance(w[0].position, w[1].position);
                if sum >= length {
                    return true;
                }
            }
            false
        })
    }

    // Sight (X 6.1).

    fn sight(
        &self,
        sight_type: i32,
        vector: Option<[f32; 3]>,
        object: Option<u16>,
        (a, b): (bool, bool),
        c: Option<bool>,
    ) -> Result<(), String> {
        self.parts(|p| {
            p.sight = SightRequest {
                sight_type,
                vector,
                object,
                a,
                b,
                c,
            };
        })
    }

    /// Look at `p` (conventions), flags (1, 0).
    fn look_at(&self, p: [f32; 3]) -> Result<(), String> {
        self.sight(SIGHT_POSITION, Some(p), None, (true, false), None)
    }

    /// Sight type `t` at `object`, flags (1, 0, 0).
    fn look_at_object(&self, t: i32, object: u16) -> Result<(), String> {
        self.sight(t, None, Some(object), (true, false), Some(false))
    }

    // Weapons (5.2).

    fn item(
        &self,
        action: i32,
        object: Option<u16>,
        (queue, intervals): Queue,
    ) -> Result<(), String> {
        // TODO(#1132): the item handler follows nothing yet; the goal is
        // kept.
        self.parts(|p| {
            p.object_target = Some(ObjectTarget {
                action,
                object,
                queue,
                intervals,
            });
        })
    }

    /// The best-weapon update's record (3.3), renewed; nothing without the
    /// inventory.
    fn weapons(&self) -> Result<WeaponChoice, String> {
        match &self.st.inventory {
            Some(ctx) => inventory::renew_weapon_choice(ctx, self.id()),
            None => Ok(WeaponChoice::default()),
        }
    }

    /// The best weapon, renewed while alive; none when dead (5.2).
    fn best_weapon(&self) -> Result<Option<u16>, String> {
        if !self.st.alive()? {
            return Ok(None);
        }
        Ok(self.weapons()?.best)
    }

    /// The distance rule (SW 4.1) for the distance to the enemy.
    fn distance_rule(&self) -> Result<Queue, String> {
        let Some(enemy) = self.enemy()? else {
            return Ok(NO_QUEUE);
        };
        let d = match self.position_of(enemy) {
            Some(p) => distance(self.my_position()?, p),
            None => return Ok(NO_QUEUE),
        };
        let kind = match (self.best_weapon()?, &self.st.inventory) {
            (Some(w), Some(ctx)) => inventory::weapon_parts(ctx, w).map(|(t, _, _)| t),
            _ => None,
        };
        let band = if d > 30.0 {
            0
        } else if d > 15.0 {
            1
        } else {
            2
        };
        Ok(match kind {
            Some(5) => [
                ((1, 1), (1_000, 1_250)),
                ((2, 4), (750, 1_000)),
                ((3, 5), (500, 750)),
            ][band],
            Some(7) => [
                ((1, 1), (1_250, 1_500)),
                ((1, 1), (750, 1_250)),
                ((1, 1), (500, 1_000)),
            ][band],
            Some(8) => ((1, 1), (3_000, 4_000)),
            _ => self.queue_keys(["far", "medium", "close"][band])?,
        })
    }

    /// SW 1.2's queue keys of band `band`, read as whole numbers without a
    /// presence test (our placement: as they are needed).
    fn queue_keys(&self, band: &str) -> Result<Queue, String> {
        let section = self.objects(|o| (o.get(self.id())).and_then(|x| x.section.clone()));
        let section = volya_engine_formats::cp1251::decode(&section.unwrap_or_default());
        let system = (self.st.evaluations.as_ref())
            .map(|e| Rc::clone(&e.files.borrow().system))
            .ok_or("the stalker's combat: no system configuration")?;
        let read = |key: String| -> Result<i32, String> {
            let found = system
                .section(&section)
                .ok_or_else(|| format!("Can't open section '{section}'"))?;
            match found.get(&key) {
                Some(v) => Ok(v.map_or(0, volya_engine_core::config::value::int) as i32),
                None => Err(format!("Can't find variable {key} in [{section}]")),
            }
        };
        Ok((
            (
                read(format!("weapon_min_queue_size_{band}"))?,
                read(format!("weapon_max_queue_size_{band}"))?,
            ),
            (
                read(format!("weapon_min_queue_interval_{band}"))? as u32,
                read(format!("weapon_max_queue_interval_{band}"))? as u32,
            ),
        ))
    }

    /// Aim by distance (5.2).
    fn aim_by_distance(&self) -> Result<(), String> {
        let rule = self.distance_rule()?;
        self.item(AIM, self.best_weapon()?, rule)
    }

    /// Reload by distance (5.2).
    fn reload_by_distance(&self) -> Result<(), String> {
        let rule = self.distance_rule()?;
        self.item(RELOAD_BY_DISTANCE, self.best_weapon()?, rule)
    }

    /// Fire when facing (5.2).
    fn fire_when_facing(&self) -> Result<(), String> {
        let Some(enemy) = self.enemy()? else {
            return self.aim_by_distance();
        };
        let Some(at) = self.position_of(enemy) else {
            return self.aim_by_distance();
        };
        let h = wrapped(heading(sub(at, self.my_position()?)));
        let b = self.objects(|o| {
            (o.get(self.id()).and_then(|x| x.fighter.as_ref())).map_or(0.0, |f| f.body_heading.0)
        });
        let b = wrapped(b);
        if wrapped(h - b).abs() > std::f32::consts::PI / 8.0 {
            return self.aim_by_distance();
        }
        let rule = self.distance_rule()?;
        self.item(FIRE1, self.best_weapon()?, rule)
    }

    /// Idle with nothing (5.2).
    fn idle_with_nothing(&self) -> Result<(), String> {
        self.item(IDLE, None, NO_QUEUE)
    }

    /// The item in its active slot.
    fn active_item(&self) -> Option<u16> {
        self.st.active_item()
    }

    /// Ready to kill (SW 8), the second form with `more_than_half`: the
    /// best weapon as last chosen in the active slot, with rounds in its
    /// magazine (more than half of it); the weapon's jam and hand state are
    /// CH-20's item handler's (TODO(#1132)), so when the rest holds the
    /// test raises.
    fn ready(&self, more_than_half: bool) -> Result<bool, String> {
        let Some(ctx) = &self.st.inventory else {
            return Ok(false);
        };
        let Some(weapon) = inventory::weapon_choice(ctx, self.id()).best else {
            return Ok(false);
        };
        if self.active_item() != Some(weapon) {
            return Ok(false);
        }
        let Some((_, rounds, size)) = inventory::weapon_parts(ctx, weapon) else {
            return Ok(false);
        };
        if rounds == 0 || (more_than_half && rounds <= u32::from(size) / 2) {
            return Ok(false);
        }
        Err(unavailable("the weapon's jam and hand state", "#1132"))
    }

    /// Can fire (6.4).
    fn can_fire(&self) -> Result<bool, String> {
        let Some(enemy) = self.enemy()? else {
            return Ok(false);
        };
        let Some(at) = self.position_of(enemy) else {
            return Ok(false);
        };
        if self.active_item().is_some() {
            return Err(unavailable("the line-of-fire test", "#1132"));
        }
        // With no item in the active slot the reach is max(50, d + 1), so
        // its tests hold.
        if (at[1] - self.my_position()?[1]).abs() > 2.0 {
            return Ok(false);
        }
        let seen = self.objects(|o| {
            let group = o.senses.group_of(self.id())?;
            let record = (group.memory.seen.iter()).find(|r| r.record.object == Some(enemy))?;
            let vision = o
                .senses
                .creatures
                .get(&self.id())
                .map_or(0, |s| s.vision_at);
            Some((record.record.level_time, vision))
        });
        let Some((time, vision)) = seen else {
            return Ok(false);
        };
        if self.sees(enemy) && time >= vision {
            return Ok(true);
        }
        // Or seen within 10,000 ms with the best weapon (renewed while
        // alive, none failing) of weapon type 6.
        if self.now().wrapping_sub(time) > 10_000 {
            return Ok(false);
        }
        Ok(match (self.best_weapon()?, &self.st.inventory) {
            (Some(w), Some(ctx)) => {
                inventory::weapon_parts(ctx, w).is_some_and(|(t, _, _)| t == CAN_FIRE_WEAPON_TYPE)
            }
            _ => false,
        })
    }

    // The combat cover (5.3).

    /// A cover search (SD 5.2) around the stalker's position, valued by
    /// its evaluator (5.6).
    fn search(&self, search: CoverSearch) -> Result<Option<CoverPoint>, String> {
        let (id, now) = (self.id(), self.now());
        let tests = if search.plain {
            Tests::Plain
        } else {
            Tests::Common {
                enemy_test: search.enemy_test,
                reserve: search.reserve,
            }
        };
        let search = Search {
            kind: search.kind,
            threat: search.threat,
            vertex: search.vertex,
            centre: self.my_position()?,
            radius: search.radius,
            tests,
        };
        self.objects_mut(|o| o.cover_search(id, search, now))
    }

    /// The value now of cover `c` against threat point `p` (5.3 step 1):
    /// the danger-cover evaluator's for this one cover, with SD 5.2's
    /// weight, at most 1,000, leaving it as the evaluator's previous
    /// result when taken (X 9).
    fn value_now(&self, c: CoverPoint, p: [f32; 3]) -> Result<f32, String> {
        let (id, now) = (self.id(), self.now());
        let threat = Threat {
            point: p,
            min: 3.0,
            max: 170.0,
            third: 3.0,
        };
        self.objects_mut(|o| o.cover_value_now(id, threat, c, now))
    }

    /// Forgets the danger-cover evaluator's previous result (SD 3.1 step
    /// 2).
    fn forget_danger_cover(&self) -> Result<(), String> {
        let id = self.id();
        self.objects_mut(|o| o.forget_cover(id, Kind::DangerCover))
    }

    /// The danger-cover search of 5.3: *P*, 3, 170, 3 within 10 m, then
    /// (unless `first_only`) *P*, 10, 170, 10 within 30 m.
    fn danger_cover(&self, p: [f32; 3], first_only: bool) -> Result<Option<CoverPoint>, String> {
        let near = CoverSearch::new(Kind::DangerCover, p, (3.0, 170.0, 3.0), 10.0);
        let found = self.search(near)?;
        if found.is_some() || first_only {
            return Ok(found);
        }
        self.search(CoverSearch::new(
            Kind::DangerCover,
            p,
            (10.0, 170.0, 10.0),
            30.0,
        ))
    }

    /// The combat cover refreshed against threat point `p` (5.3).
    fn refresh_cover(&self, p: [f32; 3]) -> Result<Option<CoverPoint>, String> {
        let kept = self.me(|s| s.combat_cover.clone())?;
        let mut cc = kept.clone();
        if cc.valid
            && let Some(c) = cc.cover
        {
            if distance2(c.position, p) < 9.0 || self.value_now(c, p)? >= cc.value + 1.0 {
                cc.valid = false;
            } else if cc.change_request && cc.last_reached != Some(c) {
                cc.last_reached = Some(c);
                cc.change_request = false;
                // Without the cover-change callbacks.
                cc.cover = self.danger_cover(p, true)?;
            }
        }
        if !cc.valid {
            let new = self.danger_cover(p, false)?;
            cc.valid = true;
            if new != cc.cover {
                self.cover_changed();
                cc.cover = new;
                cc.last_reached = None;
                cc.change_request = false;
            }
            cc.value = match new {
                Some(c) => self.value_now(c, p)?,
                None => f32::MAX,
            };
        }
        let cover = cc.cover;
        self.me(|s| s.combat_cover = cc)?;
        Ok(cover)
    }

    /// The cover-change callback (2.4).
    fn cover_changed(&self) {
        self.store(&[
            (IN_COVER, false),
            (LOOKED_OUT, false),
            (POSITION_HOLDED, false),
            (ENEMY_DETOURED, false),
        ]);
    }

    /// The change request (6.2 step 4): when the path is completed and the
    /// cover is valid and not the last reached one.
    fn request_change(&self) -> Result<(), String> {
        if !self.path_completed() {
            return Ok(());
        }
        self.me(|s| {
            let cc = &mut s.combat_cover;
            if cc.valid && cc.cover != cc.last_reached {
                cc.change_request = true;
            }
        })
    }

    /// The view ray (6.5, SD 4.4).
    fn view_ray(&self) -> Result<f32, String> {
        let physics = self.st.physics.as_ref().map(|p| p.borrow());
        let level = physics.as_ref().and_then(|p| p.level.as_deref());
        self.objects(|o| view_ray(o, level, self.id()))
    }

    // Evaluators (3).

    /// The enemy rule (3.1) with `delay` ms.
    fn enemy_rule(&self, delay: u32) -> Result<bool, String> {
        let choices = self.st.choices()?;
        if choices.enemy.is_some() {
            return Ok(true);
        }
        Ok(!self.flag.get() && self.now().wrapping_sub(choices.enemy_chosen_at) < delay)
    }

    /// `see_enemy` (3.2).
    fn see_enemy(&self) -> Result<bool, String> {
        Ok(self.enemy()?.is_some_and(|e| self.sees(e)))
    }

    /// "enemy sees me" (3.2).
    fn enemy_sees_me(&self) -> Result<bool, String> {
        match self.enemy()? {
            Some(e) => self.seen_by(e),
            None => Ok(false),
        }
    }

    /// "grenade to explode" (3.4).
    fn grenade_to_explode(&self) -> bool {
        self.objects(|o| {
            let chosen = (o.senses.creatures.get(&self.id())).and_then(|s| s.memory.danger.chosen);
            chosen.is_some_and(|d| {
                d.danger_type == danger_type::GRENADE
                    && d.dependent.is_some_and(|x| o.get(x).is_some())
            })
        })
    }

    /// "enemy wounded" (3.4): a `wounded` stalker whose position and level
    /// vertex are accessible (CM 5.2's test).
    fn enemy_wounded(&self) -> Result<bool, String> {
        let Some(enemy) = self.enemy()? else {
            return Ok(false);
        };
        let target = self.objects(|o| {
            (o.get(enemy))
                .filter(|x| x.kinds.has(Kinds::STALKER))
                .filter(|x| x.stalker.as_ref().is_some_and(|s| s.wounded))
                .map(|x| (x.level_vertex, position(x)))
        });
        let Some((vertex, at)) = target else {
            return Ok(false);
        };
        let id = self.id();
        Ok(self.objects_mut(|o| {
            o.with_restrictions(id, |g, r, _| {
                r.accessible_vertex(g, vertex) && r.accessible_position(g, at)
            })
            .unwrap_or(true)
        }))
    }

    /// `enemy_critically_wounded` (3.4): its critical-wound mark (CH-21)
    /// and its root's stored `critically_wounded`; the mark is cleared when
    /// the stored property isn't true.
    fn enemy_critically_wounded(&self) -> Result<bool, String> {
        let Some(enemy) = self.enemy()? else {
            return Ok(false);
        };
        self.objects_mut(|o| {
            let stored = (o.root_storages.get(&enemy))
                .is_some_and(|r| r.get(CRITICALLY_WOUNDED) == Some(true));
            let Some(x) = o.get_mut(enemy).filter(|x| x.kinds.has(Kinds::STALKER)) else {
                return Ok(false);
            };
            let Some(f) = x.fighter.as_mut() else {
                return Ok(false);
            };
            if f.critically_wounded && !stored {
                f.critically_wounded = false;
            }
            Ok(f.critically_wounded && stored)
        })
    }

    /// "player on the path" (3.4).
    fn player_on_the_path(&self) -> Result<bool, String> {
        if self.enemy()?.is_none() {
            return Ok(false);
        }
        let player = self.objects(|o| o.iter().find(|x| x.kinds.has(Kinds::PLAYER)).map(|x| x.id));
        let Some(player) = player else {
            return Ok(false);
        };
        let relations = (self.st.relations.as_ref())
            .ok_or_else(|| "the stalker's combat: the relations aren't registered".to_owned())?;
        let relation = crate::relations::relation_in(relations, self.id(), player)?;
        if !matches!(relation, 2 | 3) || !self.sees(player) {
            return Ok(false);
        }
        let me = self.my_position()?;
        let at = self.position_of(player).unwrap_or_default();
        let close = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() <= 0.001);
        if let Some(t) = self.path_test.get()
            && t.player == player
            && close(t.me, me)
            && close(t.at, at)
        {
            return Ok(t.result);
        }
        let result = self.parts(|p| {
            if p.path_outdated || !p.movement.up_to_date() {
                return false;
            }
            let Some(d) = &p.movement.detail else {
                return false;
            };
            let ahead = d.points.get(d.current..).unwrap_or_default();
            let mut sum = 0.0;
            for w in ahead.windows(2) {
                if sum > 2.0 {
                    break;
                }
                if segment_distance(at, w[0].position, w[1].position) <= 1.0 {
                    return true;
                }
                sum += distance(w[0].position, w[1].position);
            }
            false
        })?;
        self.path_test.set(Some(PathTest {
            player,
            me,
            at,
            result,
        }));
        Ok(result)
    }

    // The planner (2.3).

    /// The stored defaults of 2.1 and 2.3 step 2 (without 24).
    fn reset_stored(&self) {
        self.store(&[
            (IN_COVER, false),
            (LOOKED_OUT, false),
            (POSITION_HOLDED, false),
            (ENEMY_DETOURED, false),
            (USE_SUDDENNESS, true),
            (KILLING_WOUNDED, false),
            (CRITICALLY_WOUNDED, false),
        ]);
    }

    fn start(&self) -> Result<(), String> {
        let planner = self.planner.upgrade();
        let loaded = (planner.as_ref()).is_some_and(|p| p.borrow().loaded() == Some(true));
        // Step 2.
        if !loaded {
            self.reset_stored();
        }
        // Step 3. TODO(#1129): a deferred path search is cancelled too.
        self.me(|s| {
            s.coordinator_cover = None;
            s.combat_mark = true;
        })?;
        self.parts(|p| p.movement.detail = None)?;
        self.flag.set(false);
        // Step 4.
        if !loaded && let Some(enemy) = self.enemy()? {
            self.own.set(USE_SUDDENNESS, !self.seen_by(enemy)?);
        }
        if let Some(p) = &planner {
            p.borrow_mut().clear_loaded();
        }
        // Step 5.
        if !self.combat_members().is_empty() {
            self.own.set(USE_SUDDENNESS, false);
        }
        // Step 6.
        if let Some(enemy) = self.enemy()?
            && self.sees(enemy)
            && self.human(enemy)
            && self.no_combat_member_talking()
            && self.coordinator_members() > 1
            && !self.stored(USE_SUDDENNESS)
        {
            self.play(Sound::Alarm)?;
        }
        // Step 7.
        let id = self.id();
        self.group_mut(|g| {
            if !g.combat.contains(&id) {
                g.combat.push(id);
            }
        });
        Ok(())
    }

    fn finish(&self) -> Result<(), String> {
        if !self.st.alive()? {
            return Ok(());
        }
        let id = self.id();
        let line = self.now().wrapping_add(DANGER_PAUSE_MS);
        self.objects_mut(|o| {
            if let Some(s) = o.senses.creatures.get_mut(&id) {
                s.memory.danger.time_line = line;
            }
        });
        self.group_mut(|g| g.combat.retain(|&m| m != id));
        self.me(|s| s.combat_mark = false)
    }

    fn phase(&self, phase: Phase) -> Result<(), String> {
        match phase {
            Phase::Initialize => self.start(),
            // The general update ran; then SD 6.3's grenade alarm and report
            // steps, which have nothing pending until the coordinator hands
            // alarms and reports (TODO(#1228)).
            Phase::Execute => Ok(()),
            Phase::Finalize => self.finish(),
        }
    }
}

/// The view ray of stalker `id` (6.5, SD 4.4): the engine's ray query
/// with mask 2 from its sight eye along its direction (V 3.1) over 10 m,
/// testing only the level's static collision mesh: the distance of the
/// nearest hit, 100 without one (also without a level).
pub(crate) fn view_ray(
    objects: &GameObjects,
    level: Option<&dyn crate::game_object::physics::LevelQueries>,
    id: u16,
) -> Result<f32, String> {
    let (from, dir) = (objects.sight_eye(id))
        .ok_or_else(|| format!("the stalker's combat: object {id} has no senses"))?;
    let hit = level.and_then(|l| l.static_ray(from, dir, VIEW_RAY_LENGTH));
    Ok(hit.unwrap_or(VIEW_RAY_MISS))
}

/// An evaluator closure over the combat planner.
fn evaluate(
    c: &Rc<Combat>,
    f: impl Fn(&Combat) -> Result<bool, String> + 'static,
) -> crate::action_planner::Evaluation {
    let c = Rc::clone(c);
    engine(move || f(&c))
}

/// An engine action's step over the combat planner (5.1: the engine start
/// first).
fn step(
    c: &Rc<Combat>,
    f: impl Fn(&Combat, Phase) -> Result<(), String> + 'static,
) -> Option<EngineStep> {
    let c2 = Rc::clone(c);
    engine_action(&c.st, move |phase| f(&c2, phase))
}

/// 2.1: adds `action_combat_planner` (58) to the root and builds it.
pub(super) fn build(
    b: &mut Builder,
    root: EnginePart,
    st: &Stalker,
    root_storage: &PropertyStorage,
) -> Result<(), Error> {
    use super::{ALIVE, ANOMALY};
    let cell: Rc<RefCell<Option<Rc<Combat>>>> = Rc::default();
    let at_start = Rc::clone(&cell);
    let part = b.planner(
        root,
        super::ACTION_COMBAT_PLANNER,
        &[(ALIVE, true), (ANOMALY, false), (ENEMY, true)],
        (ENEMY, false),
        planner_step(move |phase| match &*at_start.borrow() {
            Some(c) => c.phase(phase),
            None => Ok(()),
        }),
    )?;
    let planner = b.s.inner_planner(part).ok_or_else(|| Error {
        kind: ErrorKind::Api,
        message: "the combat planner isn't a planner".into(),
    })?;
    let own = b.storage(part)?;
    let seed = (volya_engine_core::perf_counter::now_ms() * 1000.0) as u64 as u32;
    let c = Rc::new(Combat {
        st: st.clone(),
        own: own.clone(),
        root: root_storage.clone(),
        planner: Rc::downgrade(&planner),
        flag: Cell::new(false),
        look_out: Cell::new((seed, 0)),
        path_test: Cell::new(None),
    });
    *cell.borrow_mut() = Some(Rc::clone(&c));
    c.store(&[
        (IN_COVER, false),
        (LOOKED_OUT, false),
        (POSITION_HOLDED, false),
        (ENEMY_DETOURED, false),
        (USE_SUDDENNESS, true),
        (USE_CROUCH_TO_LOOK_OUT, true),
        (KILLING_WOUNDED, false),
        (CRITICALLY_WOUNDED, false),
    ]);
    // 2.1's evaluators, in order.
    b.evaluator(part, PURE_ENEMY, evaluate(&c, |c| c.enemy_rule(0)))?;
    b.evaluator(part, ENEMY, evaluate(&c, |c| c.enemy_rule(ENEMY_DELAY_MS)))?;
    b.evaluator(part, SEE_ENEMY, evaluate(&c, Combat::see_enemy))?;
    b.evaluator(part, ENEMY_SEES_ME, evaluate(&c, Combat::enemy_sees_me))?;
    b.evaluator(
        part,
        ITEM_TO_KILL,
        evaluate(&c, |c| Ok(c.weapons()?.best.is_some())),
    )?;
    b.evaluator(
        part,
        ITEM_CAN_KILL,
        evaluate(&c, |c| Ok(c.weapons()?.killing.is_some())),
    )?;
    b.evaluator(
        part,
        FOUND_ITEM_TO_KILL,
        evaluate(&c, |c| Ok(c.weapons()?.to_take.is_some())),
    )?;
    b.evaluator(
        part,
        FOUND_AMMO,
        evaluate(&c, |c| Ok(c.weapons()?.ammo_to_take.is_some())),
    )?;
    b.evaluator(part, READY_TO_KILL, evaluate(&c, |c| c.ready(false)))?;
    b.evaluator(part, READY_TO_DETOUR, evaluate(&c, |c| c.ready(true)))?;
    b.evaluator(part, PANIC, evaluate(&c, |c| Ok(group_rating(&c.st)? != 0)))?;
    b.evaluator(
        part,
        GRENADE_TO_EXPLODE,
        evaluate(&c, |c| Ok(c.grenade_to_explode())),
    )?;
    b.evaluator(part, ENEMY_WOUNDED, evaluate(&c, Combat::enemy_wounded))?;
    b.evaluator(
        part,
        PLAYER_ON_THE_PATH,
        evaluate(&c, Combat::player_on_the_path),
    )?;
    b.evaluator(
        part,
        ENEMY_CRITICALLY_WOUNDED,
        evaluate(&c, Combat::enemy_critically_wounded),
    )?;
    for p in [
        IN_COVER,
        LOOKED_OUT,
        POSITION_HOLDED,
        ENEMY_DETOURED,
        USE_SUDDENNESS,
    ] {
        b.evaluator(part, p, evaluate(&c, move |c| Ok(c.stored(p))))?;
    }
    // 3.5: read from the root's set.
    for p in [CRITICALLY_WOUNDED, KILLING_WOUNDED] {
        b.evaluator(
            part,
            p,
            evaluate(&c, move |c| Ok(c.root.get(p) == Some(true))),
        )?;
    }
    actions::build(b, part, &c)?;
    wounded::build(b, part, &c)?;
    Ok(())
}
