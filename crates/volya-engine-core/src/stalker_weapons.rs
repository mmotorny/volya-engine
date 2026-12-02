// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Stalkers' use of weapons (docs/behavior/stalker-weapons.md, CH-20,
//! cited by section): the stalker's keys (1), the item handler (2, 3;
//! [`item_handler`]), the fire queues by distance (4.1), the origin and
//! direction of its shots (4.2), the line-of-fire test (4.3), its
//! dispersion term (4.4), what its shot effect changes (4.5), its throw
//! (5), the replacement ammunition (6.2) and the ready-to-kill test (8).
//!
//! Each rule takes what it reads of the stalker as arguments; the engine
//! supplies them from the stalker's state. The stalker's own shot effect
//! is the recoil's kind (`RC` 2), which waits on it (TODO(#1748)); here are
//! only its offsets' uses (4.2, 4.5). The scripts' part (9) is the shipped
//! scripts' own.

pub mod item_handler;

use std::io;

use crate::config::{Config, value};
use crate::weapons::hand;

/// `f32(π/180)` (4.4).
pub const DEGREE: f32 = 0.017_453_292;

/// The distance bands of the queue keys (1.2), in key order.
pub const BANDS: [&str; 3] = ["far", "medium", "close"];

/// A fire request's queue sizes and intervals (4.1, 2.2): minimum and
/// maximum queue size, minimum and maximum interval in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    pub min_size: i32,
    pub max_size: i32,
    pub min_interval: i32,
    pub max_interval: i32,
}

impl Queue {
    pub const fn new(min_size: i32, max_size: i32, min_interval: i32, max_interval: i32) -> Self {
        Self {
            min_size,
            max_size,
            min_interval,
            max_interval,
        }
    }
}

/// The request with no enemy (4.1) and of an update that failed (2.1).
pub const NO_ENEMY: Queue = Queue::new(-1, -1, 300, 300);

/// A stalker section's keys (1.1, 1.2), read at its reload without a
/// presence test.
#[derive(Clone, Debug, PartialEq)]
pub struct StalkerWeaponKeys {
    /// `disp_walk_stand`, `disp_walk_crouch`.
    pub walk: [f32; 2],
    /// `disp_run_stand`, `disp_run_crouch`.
    pub run: [f32; 2],
    /// `disp_stand_stand`, `disp_stand_crouch`.
    pub stand: [f32; 2],
    /// `disp_stand_stand_zoom`, `disp_stand_crouch_zoom`.
    pub stand_zoom: [f32; 2],
    /// `weapon_{min,max}_queue_{size,interval}_<band>`, by [`BANDS`].
    pub queues: [Queue; 3],
}

impl StalkerWeaponKeys {
    /// Section `section` of `system`; a missing key is an error of reading
    /// the configuration (ltx-config.md).
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let float = |key: &str| system.read(section, key).map(value::float);
        let int = |key: &str| system.read(section, key).map(|v| value::int(v) as i32);
        let pair = |a: &str, b: &str| -> io::Result<[f32; 2]> { Ok([float(a)?, float(b)?]) };
        let mut queues = [Queue::default(); 3];
        for (q, band) in queues.iter_mut().zip(BANDS) {
            *q = Queue::new(
                int(&format!("weapon_min_queue_size_{band}"))?,
                int(&format!("weapon_max_queue_size_{band}"))?,
                int(&format!("weapon_min_queue_interval_{band}"))?,
                int(&format!("weapon_max_queue_interval_{band}"))?,
            );
        }
        Ok(Self {
            walk: pair("disp_walk_stand", "disp_walk_crouch")?,
            run: pair("disp_run_stand", "disp_run_crouch")?,
            stand: pair("disp_stand_stand", "disp_stand_crouch")?,
            stand_zoom: pair("disp_stand_stand_zoom", "disp_stand_crouch_zoom")?,
            queues,
        })
    }
}

/// `[ranks_properties]`' dispersion keys (1.1): `dispersion_novice_k`,
/// `dispersion_experienced_k`, read without a presence test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankDispersion {
    pub novice: f32,
    pub experienced: f32,
}

impl RankDispersion {
    /// From `game_relations` (`config\creatures\game_relations.ltx`).
    pub fn read(game_relations: &Config) -> io::Result<Self> {
        let float = |key: &str| (game_relations.read("ranks_properties", key)).map(value::float);
        Ok(Self {
            novice: float("dispersion_novice_k")?,
            experienced: float("dispersion_experienced_k")?,
        })
    }

    /// The dispersion factor *f* of a character of rank `rank` (4.4),
    /// set at the stalker's spawn.
    pub fn factor(&self, rank: i32) -> f32 {
        let (n, e) = (self.novice, self.experienced);
        let r = rank.clamp(0, 100) as f32;
        e + (e - n) * (1.0 - r * 0.01)
    }
}

// 4.1 Queue by distance.

/// `ef_weapon_type` of the pistols, the shotguns and the sniper rifles
/// (1.5).
pub const PISTOLS: i32 = 5;
pub const SHOTGUNS: i32 = 7;
pub const SNIPER_RIFLES: i32 = 8;

/// The queue a combat action passes when it fires at an enemy at
/// distance `d` (4.1): by the best weapon's `ef_weapon_type` (`None`
/// without a best weapon, read as 6), `keys` for any other type.
pub fn queue_by_distance(weapon_type: Option<i32>, d: f32, keys: &StalkerWeaponKeys) -> Queue {
    let band = if d > 30.0 {
        0
    } else if d > 15.0 {
        1
    } else {
        2
    };
    match weapon_type.unwrap_or(6) {
        PISTOLS => [
            Queue::new(1, 1, 1_000, 1_250),
            Queue::new(2, 4, 750, 1_000),
            Queue::new(3, 5, 500, 750),
        ][band],
        SHOTGUNS => [
            Queue::new(1, 1, 1_250, 1_500),
            Queue::new(1, 1, 750, 1_250),
            Queue::new(1, 1, 500, 1_000),
        ][band],
        SNIPER_RIFLES => Queue::new(1, 1, 3_000, 4_000),
        _ => keys.queues[band],
    }
}

// 4.2 – 4.5 Directions.

pub type Vec3 = [f32; 3];

/// dir(*a*, *b*) (conventions).
pub fn dir(a: f32, b: f32) -> Vec3 {
    [-a.sin() * b.cos(), b.sin(), a.cos() * b.cos()]
}

/// The heading *H* and elevation *E* of direction `d` (`RC` 5 step 1).
pub fn heading_elevation(d: Vec3) -> (f32, f32) {
    const E: f32 = 1e-7;
    let [x, y, z] = d;
    let flat = x.abs() < E && z.abs() < E;
    let h = if flat {
        0.0
    } else if z.abs() < E {
        if x > 0.0 {
            -std::f32::consts::FRAC_PI_2
        } else {
            std::f32::consts::FRAC_PI_2
        }
    } else if z >= 0.0 {
        -(x / z).atan()
    } else {
        std::f32::consts::PI - (x / z).atan()
    };
    let root = (x * x + z * z).sqrt();
    let e = if flat || root < E {
        if y.abs() < E {
            0.0
        } else if y > 0.0 {
            std::f32::consts::FRAC_PI_2
        } else {
            -std::f32::consts::FRAC_PI_2
        }
    } else {
        (y / root).atan()
    };
    (h, e)
}

/// The stalker's shot effect's offsets (*v*, *h*) while it is active
/// (4.5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShotOffsets {
    pub v: f32,
    pub h: f32,
}

/// Direction `d` **turned by the shot effect** (4.2): unchanged while
/// the effect is inactive (`None`).
pub fn turned(d: Vec3, effect: Option<ShotOffsets>) -> Vec3 {
    match effect {
        None => d,
        Some(ShotOffsets { v, h }) => {
            let (heading, elevation) = heading_elevation(d);
            dir(heading + h, elevation + v)
        }
    }
}

/// The bone turning's extra heading and pitch (4.5, `SMV` 6.5): −*h*
/// and −*v* while the effect is active, 0 otherwise.
pub fn bone_turning(effect: Option<ShotOffsets>) -> (f32, f32) {
    effect.map_or((0.0, 0.0), |o| (-o.h, -o.v))
}

/// The item in the stalker's hands as 4.2 reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InHands {
    None,
    /// A missile: its throw position and direction (section 5).
    Missile {
        position: Vec3,
        direction: Vec3,
    },
    /// A weapon: its fire point and fire direction (`SE` 3.2, brought up
    /// to date by the caller).
    Weapon {
        fire_point: Vec3,
        fire_direction: Vec3,
    },
    Other,
}

/// What 4.2 reads of the stalker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aiming {
    pub position: Vec3,
    /// The object's centre query (believed the middle of its bounds).
    pub centre: Vec3,
    /// The sight eye's position and direction (`CV` 3.1).
    pub eye: (Vec3, Vec3),
    /// The head's current heading and pitch (`SMV` 6.4).
    pub head: (f32, f32),
    pub alive: bool,
    pub script_animations_empty: bool,
    /// Body state 0.
    pub crouched: bool,
    /// Movement type stand (2).
    pub standing_still: bool,
    pub effect: Option<ShotOffsets>,
}

/// The origin and direction of a shot and of the line-of-fire test
/// (4.2).
pub fn fire_origin(item: InHands, s: &Aiming) -> (Vec3, Vec3) {
    let eye = || (s.eye.0, turned(s.eye.1, s.effect));
    match item {
        InHands::None => (s.position, [0.0, 0.0, 1.0]),
        InHands::Missile {
            position,
            direction,
        } => (position, direction),
        InHands::Other => eye(),
        InHands::Weapon {
            fire_point,
            fire_direction,
        } if !s.alive || !s.script_animations_empty => (fire_point, fire_direction),
        InHands::Weapon { .. } if s.crouched || s.standing_still => eye(),
        InHands::Weapon { .. } => {
            let d = turned(dir(-s.head.0, -s.head.1), s.effect);
            let c = s.centre;
            (
                [
                    c[0] + 0.5 * d[0],
                    c[1] + 0.5 * d[1] + 0.5,
                    c[2] + 0.5 * d[2],
                ],
                d,
            )
        }
    }
}

// 4.3 The line-of-fire test.

/// One hit of the object-space ray query, in order (4.3 step 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    /// The hit's pass-through factor (believed the transparency of what
    /// the ray passes).
    pub pass_through: f32,
    /// A living object (an entity): whether the stalker's relation to it
    /// is enemy (codes 2 or 3); `None` for another object or the level.
    pub entity_enemy: Option<bool>,
}

/// The two marks of the test (4.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineOfFire {
    pub enemy: bool,
    pub non_enemy: bool,
}

/// The line-of-fire test (4.3) from origin `p` along `d`: `range` is 50
/// without an enemy, else max(50, distance to it + 1)
/// ([`line_of_fire_range`]); `cast(origin, direction, range)` is the
/// engine's object-space ray query (its settings 1 and 3, believed the
/// dynamic objects and the level); `threshold` the stalker's
/// `transparency_threshold` of its current vision set (`CV`).
pub fn line_of_fire(
    p: Vec3,
    d: Vec3,
    range: f32,
    threshold: f32,
    cast: &mut dyn FnMut(Vec3, Vec3, f32) -> Vec<RayHit>,
) -> LineOfFire {
    let mut marks = LineOfFire::default();
    let mut ray = |direction: Vec3, marks: &mut LineOfFire| {
        let mut k = 1.0_f32;
        for hit in cast(p, direction, range) {
            k *= hit.pass_through;
            match hit.entity_enemy {
                Some(true) => {
                    marks.enemy = true;
                    break;
                }
                Some(false) => {
                    marks.non_enemy = true;
                    break;
                }
                None if k > threshold => {}
                None => break,
            }
        }
    };
    ray(d, &mut marks);
    let (h, e) = heading_elevation(d);
    let step = std::f32::consts::PI / 16.0;
    for (a, b) in [(h - step, e), (h + step, e), (h, e - step), (h, e + step)] {
        if marks.enemy && marks.non_enemy {
            break;
        }
        ray(dir(a, b), &mut marks);
    }
    marks
}

/// The range of the test (4.3 step 2): 50 without an enemy, else
/// max(50, the distance to it + 1).
pub fn line_of_fire_range(enemy_distance: Option<f32>) -> f32 {
    enemy_distance.map_or(50.0, |d| (d + 1.0).max(50.0))
}

// 4.4 The stalker's dispersion term.

/// How the stalker moves, as 4.4 reads its movement type (`SMV` 3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gait {
    Walk,
    Run,
    Stand,
}

/// The handler states of the aiming test (4.4): the aims, reloads, fire
/// and queue waits.
pub fn aiming_state(handler_state: Option<u32>) -> bool {
    matches!(handler_state, Some(9 | 10 | 13..=17 | 21..=24))
}

/// What 4.4 reads of the stalker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Posture {
    pub gait: Gait,
    pub crouched: bool,
    /// The path-building state is 8 and its paths are up to date (`SMV` 4).
    pub path_built: bool,
    /// Its path is completed and up to date.
    pub path_completed: bool,
    /// It has an item in its active slot.
    pub active_item: bool,
    /// The item handler's state (2).
    pub handler_state: Option<u32>,
}

impl Posture {
    /// The **aiming test** (4.4; also `CV` 3.2's).
    pub fn aiming(&self) -> bool {
        self.active_item
            && (self.gait == Gait::Stand || self.crouched || self.path_completed)
            && aiming_state(self.handler_state)
    }
}

/// The term *H* of `WD` 1.1 for a stalker holder (4.4), also what
/// `accuracy()` returns: *k* × *f* × f32(π/180), `f` the dispersion
/// factor ([`RankDispersion::factor`]).
pub fn dispersion_term(keys: &StalkerWeaponKeys, f: f32, s: &Posture) -> f32 {
    let i = usize::from(s.crouched);
    let k = match s.gait {
        _ if s.path_built => None,
        Gait::Walk => Some(keys.walk[i]),
        Gait::Run => Some(keys.run[i]),
        Gait::Stand => None,
    };
    let k = k.unwrap_or(if s.aiming() {
        keys.stand[i]
    } else {
        keys.stand_zoom[i]
    });
    k * f * DEGREE
}

// 5 Throwing.

/// The stalker's throw target and its computed throw (5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Throw {
    pub target: Vec3,
    valid: bool,
    position: Vec3,
    forward: Vec3,
    /// The force, the throw direction and the throw position.
    pub force: f32,
    pub direction: Vec3,
    pub origin: Vec3,
}

impl Throw {
    /// The throw target set (5): the computed throw stays valid only when
    /// `target` is within 0.1 m of the previous one.
    pub fn set_target(&mut self, target: Vec3) {
        let d = [0, 1, 2].map(|k| target[k] - self.target[k]);
        if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > 0.1 {
            self.valid = false;
        }
        self.target = target;
    }

    /// The throw brought up to date (5) for a stalker at `position` with
    /// forward axis `forward`, its sight eye at `eye`, under gravity `g`
    /// (believed the physics world's).
    pub fn update(&mut self, position: Vec3, forward: Vec3, eye: Vec3, g: f32) {
        let near = |a: Vec3, b: Vec3| (0..3).all(|k| (a[k] - b[k]).abs() <= 0.001);
        if self.valid && near(position, self.position) && near(forward, self.forward) {
            return;
        }
        self.position = position;
        self.forward = forward;
        self.valid = true;
        let d = [0, 1, 2].map(|k| self.target[k] - eye[k]);
        let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let t = (2.0 * length / g).sqrt();
        let v = [d[0] / t, d[1] / t + 0.5 * g * t, d[2] / t];
        let force = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        self.force = force;
        self.direction = v.map(|c| c / force);
        self.origin = eye;
    }
}

// 6.2 Replacement ammunition.

/// A stalker's replacement ammunition (6.2): on when its trader flags'
/// bit 0 was set as it came online; the record of the last replaced box.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replacement {
    pub on: bool,
    /// The section and `box_size` of the box replaced last: `SI` 7.2's
    /// further count.
    pub record: Option<(String, u32)>,
}

impl Replacement {
    /// As the stalker comes online with `trader_flags`.
    pub fn came_online(&mut self, trader_flags: u32) {
        self.on = trader_flags & 1 != 0;
    }

    /// An ammunition box of `section` (with `box_size`) left the
    /// inventory of the stalker, `alive`: whether a new item of the
    /// section is to be created at the stalker with it as holder (the box
    /// empty or not useful).
    pub fn box_left(
        &mut self,
        alive: bool,
        section: &str,
        box_size: u32,
        empty: bool,
        useful: bool,
    ) -> bool {
        if !self.on || !alive || !(empty || !useful) {
            return false;
        }
        self.record = Some((section.to_owned(), box_size));
        true
    }

    /// An ammunition box of `section` taken, with rounds and the useful
    /// flag as given: a matching one clears the record.
    pub fn box_taken(&mut self, section: &str, has_rounds: bool, useful: bool) {
        let matches = self.record.as_ref().is_some_and(|(s, _)| s == section);
        if matches && has_rounds && useful {
            self.record = None;
        }
    }

    /// The further count of `SI` 7.2 for rounds of `section`.
    pub fn further_count(&self, section: &str) -> u32 {
        match &self.record {
            Some((s, n)) if s == section => *n,
            _ => 0,
        }
    }
}

// 8 Ready to kill.

/// What section 8 reads of the stalker's best weapon in its active slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadyWeapon {
    pub jammed: bool,
    pub rounds: u16,
    pub magazine_size: u16,
    pub hand_state: u8,
}

/// The ready-to-kill tests (8): `weapon` is the best weapon as last
/// chosen when it is the item in the active slot. The first form; with
/// `more_than_half`, the second.
pub fn ready_to_kill(weapon: Option<ReadyWeapon>, more_than_half: bool) -> bool {
    weapon.is_some_and(|w| {
        let ready = !w.jammed
            && w.rounds > 0
            && matches!(w.hand_state, hand::IDLE | hand::FIRE | hand::SECOND_FIRE);
        ready && (!more_than_half || w.rounds > w.magazine_size / 2)
    })
}

#[cfg(test)]
mod tests;
