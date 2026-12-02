// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The engine's own requests to a creature's sound player
//! (docs/behavior/creature-sounds.md, CH-25, cited by section): the
//! monsters' state sounds with their delays and a script action's monster
//! sound (5.2), the deaths' cries and the stalkers' requests (6). Each is
//! T 6.3's `play_sound` ([`super::play`]) with the values the place gives.
//!
//! TODO(#972): which monster states ask for which state sound, and when,
//! is the monster behaviour's (CH-22): nothing asks for
//! [`ScriptSounds::monster_state_sound`] yet.

use volya_engine_core::config::{Section, value};

use super::{GameObject, Times, play, remove_queued};
use crate::sound::ScriptSounds;

/// The monsters' collections the requests name (5.1).
pub mod monster {
    pub const IDLE: u32 = 1;
    pub const EAT: u32 = 2;
    pub const AGGRESSIVE: u32 = 3;
    pub const ATTACK_HIT: u32 = 4;
    pub const TAKE_DAMAGE: u32 = 5;
    pub const DIE: u32 = 7;
    pub const DIE_IN_ANOMALY: u32 = 8;
    pub const THREATEN: u32 = 9;
    pub const STEAL: u32 = 10;
    pub const PANIC: u32 = 11;
    pub const DISTANT_IDLE: u32 = 12;
}

/// The stalkers' collections the requests name (4).
pub mod stalker {
    pub const DEATH: u32 = 0;
    pub const ANOMALY_DEATH: u32 = 1;
    pub const HIT: u32 = 2;
    pub const HUMMING: u32 = 3;
}

/// The humming's start delay, ms (6: 10,000 … 59,999).
pub const HUMMING: Times = Times::of(60_000, 10_000, 0, 0);

/// How far a group member counts for a monster's pause bound, m (5.2).
pub const GROUP_RANGE: f32 = 20.0;

/// A monster's sound delays (5.2), read from its section at the engine
/// reload: the four delays in ms and the distant idle range in m, none
/// for a key the section lacks.
///
/// TODO(#1910): the second configuration the same reader reads them from
/// when it has the key is unestablished (ours: the section only), and so
/// is what a missing key does where it is needed (ours: an error).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MonsterDelays {
    pub idle: Option<i64>,
    pub eat: Option<i64>,
    pub attack: Option<i64>,
    pub distant_idle: Option<i64>,
    pub distant_idle_range: Option<f32>,
}

impl MonsterDelays {
    /// The keys `idle_sound_delay`, `eat_sound_delay`,
    /// `attack_sound_delay`, `distant_idle_sound_delay` and
    /// `distant_idle_sound_range` of `section`.
    pub fn read(section: Option<Section>) -> MonsterDelays {
        let get = |key: &str| section.and_then(|s| s.get(key)).map(|v| v.unwrap_or(""));
        MonsterDelays {
            idle: get("idle_sound_delay").map(value::int),
            eat: get("eat_sound_delay").map(value::int),
            attack: get("attack_sound_delay").map(value::int),
            distant_idle: get("distant_idle_sound_delay").map(value::int),
            distant_idle_range: get("distant_idle_sound_range").map(value::float),
        }
    }

    /// The kind's own delay of a script action's monster sound (5.2):
    /// idle's, eat's, or the attack delay of aggressive, threaten, steal
    /// and panic.
    fn of_kind(&self, kind: u32) -> Result<i64, String> {
        let (delay, key) = match kind {
            monster::IDLE => (self.idle, "idle_sound_delay"),
            monster::EAT => (self.eat, "eat_sound_delay"),
            _ => (self.attack, "attack_sound_delay"),
        };
        delay.ok_or_else(|| missing(key))
    }
}

fn missing(key: &str) -> String {
    format!("the monster's section has no {key}")
}

/// A monster's sound state beside its player (5.2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MonsterSounds {
    pub delays: MonsterDelays,
    /// The state sound asked for last. TODO(#1910): its value before the
    /// first request is unestablished (ours: none).
    pub last: Option<u32>,
}

/// The pause bound *P* of a state sound (5.2): `delay` · √(1 + *n*),
/// rounded to the nearest (believed: the processor's default mode, ties
/// to even).
pub fn pause_bound(delay: i64, n: usize) -> u32 {
    let p = (delay as f64 * (1.0 + n as f64).sqrt()).round_ties_even();
    p as i64 as u32
}

/// The integer a configuration or script value is made for `play_sound`
/// (its low 32 bits, as T's integers).
fn low32(v: i64) -> u32 {
    v as u32
}

impl ScriptSounds {
    /// Collection `collection` of object `o` (id `id`) played at `now`
    /// with `times` and a drawn sound: an engine request of 6.
    pub fn request(
        &mut self,
        o: Option<&GameObject>,
        id: u16,
        collection: u32,
        times: Times,
        now: u32,
    ) -> Result<(), String> {
        play(self, o, id, collection, times, -1, now).map_err(String::from)
    }

    /// A stalker's death (6): its mask set to 0 and its finished queued
    /// sounds removed, then collection 1 (`sound_anomaly_death`) when it
    /// died in an anomaly, else 0 (`sound_death`), with no delays.
    pub fn stalker_death(
        &mut self,
        o: Option<&GameObject>,
        id: u16,
        in_anomaly: bool,
        now: u32,
    ) -> Result<(), String> {
        if let Some(p) = self.creatures.players.get_mut(&id) {
            p.mask = 0;
        }
        remove_queued(self, id, 0, now);
        let collection = match in_anomaly {
            true => stalker::ANOMALY_DEATH,
            false => stalker::DEATH,
        };
        self.request(o, id, collection, Times::NONE, now)
    }

    /// A monster's death (6): collection 8 (`sound_die_in_anomaly`) when
    /// it died in an anomaly, else 7 (`sound_die`), with no delays.
    pub fn monster_death(
        &mut self,
        o: Option<&GameObject>,
        id: u16,
        in_anomaly: bool,
        now: u32,
    ) -> Result<(), String> {
        let collection = match in_anomaly {
            true => monster::DIE_IN_ANOMALY,
            false => monster::DIE,
        };
        self.request(o, id, collection, Times::NONE, now)
    }

    /// A monster's state sound of kind `kind` (5.2), asked for by its
    /// current state: `no_delay` the request's "no delay", `group` the
    /// number of the other living members of its group within
    /// [`GROUP_RANGE`] of it, `distance` the distance from the player
    /// character to it (believed the player character's). The aggressive
    /// sound after another state sound is the attack hit, with no delays;
    /// otherwise the kind's collection (idle's: the distant idle beyond
    /// `distant_idle_sound_range`) with the pause bound of its delay
    /// ([`pause_bound`]; 0 for the kinds without one), and it becomes the
    /// last state sound.
    #[allow(clippy::too_many_arguments)]
    pub fn monster_state_sound(
        &mut self,
        o: Option<&GameObject>,
        id: u16,
        kind: u32,
        no_delay: bool,
        group: usize,
        distance: f32,
        now: u32,
    ) -> Result<(), String> {
        let state = self.creatures.monsters.entry(id).or_default();
        let delays = state.delays;
        // Step 1.
        if kind == monster::AGGRESSIVE && state.last != Some(monster::AGGRESSIVE) {
            state.last = Some(monster::AGGRESSIVE);
            return self.request(o, id, monster::ATTACK_HIT, Times::NONE, now);
        }
        // Step 2.
        let (collection, delay) = match kind {
            monster::IDLE => {
                let range = (delays.distant_idle_range)
                    .ok_or_else(|| missing("distant_idle_sound_range"))?;
                if distance <= range {
                    (monster::IDLE, Some((delays.idle, "idle_sound_delay")))
                } else {
                    let key = "distant_idle_sound_delay";
                    (monster::DISTANT_IDLE, Some((delays.distant_idle, key)))
                }
            }
            monster::EAT => (kind, Some((delays.eat, "eat_sound_delay"))),
            monster::AGGRESSIVE | monster::PANIC => {
                (kind, Some((delays.attack, "attack_sound_delay")))
            }
            _ => (kind, None),
        };
        let bound = match delay {
            _ if no_delay => 0,
            Some((delay, key)) => pause_bound(delay.ok_or_else(|| missing(key))?, group),
            None => 0,
        };
        // Step 3.
        self.creatures.monsters.entry(id).or_default().last = Some(collection);
        self.request(o, id, collection, Times::pause(bound), now)
    }

    /// A script action's monster sound of kind `kind` (5.2; V 7.3) with
    /// the action's `delay`: idle, eat, aggressive, threaten, steal and
    /// panic with that pause bound, or the kind's own delay when it is −1;
    /// attack hit, take damage and die with no delays; any other kind
    /// nothing.
    pub fn monster_action_sound(
        &mut self,
        o: Option<&GameObject>,
        id: u16,
        kind: i32,
        delay: i32,
        now: u32,
    ) -> Result<(), String> {
        let Ok(kind) = u32::try_from(kind) else {
            return Ok(());
        };
        let times = match kind {
            monster::IDLE
            | monster::EAT
            | monster::AGGRESSIVE
            | monster::THREATEN
            | monster::STEAL
            | monster::PANIC => {
                let delay = match delay {
                    -1 => {
                        let state = self.creatures.monsters.get(&id).copied();
                        state.unwrap_or_default().delays.of_kind(kind)?
                    }
                    d => i64::from(d),
                };
                Times::pause(low32(delay))
            }
            monster::ATTACK_HIT | monster::TAKE_DAMAGE | monster::DIE => Times::NONE,
            _ => return Ok(()),
        };
        self.request(o, id, kind, times, now)
    }
}
