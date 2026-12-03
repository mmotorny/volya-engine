// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Monster movement and motions (docs/behavior/monster-movement.md, CH-12,
//! cited by section): the velocity entries and travel table of a monster's
//! section ([`velocity`], 2), each kind's motion table ([`tables`], 4), the
//! scheduled update that turns what the behaviour asks into an action,
//! velocity masks and a path (3, 8), and each frame the choice of a motion
//! (5), the speed and its acceleration (6), the turning of the body (7),
//! the walk along the path and the playing of the chosen role (10).
//!
//! [`MonsterMovement`] keeps one monster's state. Its path is built and
//! walked by stalker movement's routines (stalker-movement.md 5, 6.1;
//! [`Movement::path_update`], [`Movement::walk_at`]). What monster
//! behaviour (CH-22, monster-behaviour.md) or a script asks of it at each
//! scheduled update is a [`Behaviour`], given to [`MonsterMovement::update`];
//! [`MonsterMovement::motions`] and [`MonsterMovement::step`] are the
//! frame's parts (the order of the two is unestablished, 14).
//!
//! Left to others: the monster's body, whose velocity would give the
//! actual speed (5.5) and which moves a walking monster (TODO(#1718)); the
//! kinds' own choices and the other unestablished items of 14
//! (TODO(#2047)); the giant's step effect (11), which needs the step
//! events of CH-11 (TODO(#2050)).

pub mod tables;
pub mod velocity;

#[cfg(test)]
mod tests;

use std::f32::consts::{FRAC_PI_3, FRAC_PI_6, PI, TAU};
use std::fmt;

use volya_engine_formats::ltx::Config;
use volya_engine_formats::skeletal_motions::quantize;

use crate::motion_playback::{
    self, ALL_PARTITIONS, AnimatedModel, Clock, Notified, PlaybackId, Start, speed_value,
};
use crate::stalker_movement::{
    LEVEL_PATH, Masks, Movement, Orientation, Paths, Pending, Request, STATE_COMPLETED,
    STATE_FOLLOW, Situation, Walk, heading, normalised,
};

pub use tables::{End, Flag, Kind, KindTable, Position, Role, Transition, Variant, Velocity};
pub use velocity::{Velocities, VelocityEntry};

/// The actions (conventions).
pub const STAND_IDLE: u8 = 0;
pub const SIT_IDLE: u8 = 1;
pub const LIE_IDLE: u8 = 2;
pub const WALK: u8 = 3;
pub const WALK_BACKWARD: u8 = 4;
pub const RUN: u8 = 5;
pub const EAT: u8 = 6;
pub const SLEEP: u8 = 7;
pub const REST: u8 = 8;
pub const DRAG: u8 = 9;
pub const ATTACK: u8 = 10;
pub const STEAL: u8 = 11;
pub const LOOK_AROUND: u8 = 12;

/// Special parameter 0x01: moving backward (5.2, 7.1).
pub const BACKWARD: u32 = 0x01;

/// The roles the choice names itself: turning left and right (5.6) and
/// the attack that locks the choice (5.8).
pub const TURN_LEFT: u8 = 1;
pub const TURN_RIGHT: u8 = 2;
pub const ATTACK_ROLE: u8 = 23;

/// The value of a played motion's end notification (ours: any value, the
/// monster its only receiver).
pub const END_NOTIFICATION: u32 = 0;

/// A speed or angle this small is none (5.5, 5.6, 6, 7.2).
const NONE: f32 = 1e-7;
/// The heading a stand point's turn is done within, 1° (5.2).
const STAND_POINT_TURN: f32 = 0.01745;
/// The slack of the speed ranges' tests (5.5) and of the turn speed (7.2).
const SLACK: f32 = 0.001;
/// A playback speed below this gets it added (5.5).
const SLOW_PLAYBACK: f32 = 0.5;
/// A heading within this of its target is reached (6, 7.2), and a speed
/// within it of its target is kept (6).
const REACHED: f32 = 1e-5;
/// A segment longer than this gives the target pitch (7.3).
const PITCH_SEGMENT: f32 = 1.0;

/// What a monster's section and kind give its movement (2, 4).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterConfig {
    pub kind: Kind,
    /// Its section, for the log (4.1).
    pub section: String,
    pub velocities: Velocities,
}

impl MonsterConfig {
    /// A monster of kind `kind` with section `section` of `system` (2): a
    /// missing required key is the report's description.
    pub fn read(system: &Config, section: &str, kind: Kind) -> Result<Self, String> {
        Ok(MonsterConfig {
            kind,
            section: section.to_owned(),
            velocities: Velocities::read(system, section, kind)?,
        })
    }

    /// The velocity entry role `role` copies (4.1).
    pub fn entry(&self, role: &Role) -> VelocityEntry {
        let v = &self.velocities;
        match role.velocity {
            Velocity::Zero => VelocityEntry::missing(velocity::CODE_ZERO),
            Velocity::Code(code) => (v.entry(code)).unwrap_or(VelocityEntry::missing(code)),
            Velocity::WalkUpper => (v.walk_upper).unwrap_or(VelocityEntry::missing(0)),
        }
    }

    /// The entry of role number `role` in its kind's table.
    fn role_entry(&self, role: u8) -> Option<VelocityEntry> {
        self.kind.table().role(role).map(|r| self.entry(r))
    }
}

/// A fatal error of the motions (console-log.md 3.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MonsterFatal {
    /// 4.1: a role whose prefix names no motion.
    NoAnimation {
        prefix: String,
        section: String,
    },
    /// 5.5: no role of a speed chain fits.
    SpeedRanges,
    /// 5.1: the entry of a role the kind does not set is read, an access
    /// violation (believed to end the program).
    UnsetRole(u8),
    Playback(motion_playback::Fatal),
}

impl MonsterFatal {
    /// The line written to the log before the report, if any (4.1).
    pub fn log(&self) -> Option<String> {
        match self {
            MonsterFatal::NoAnimation { prefix, section } => Some(format!(
                "Error! No animation: {prefix} for monster {section}"
            )),
            _ => None,
        }
    }

    /// The failed check's expression, when the spec names one (4.1).
    pub fn expression(&self) -> Option<&'static str> {
        match self {
            MonsterFatal::NoAnimation { .. } => Some("count != 0"),
            _ => None,
        }
    }
}

impl fmt::Display for MonsterFatal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MonsterFatal::NoAnimation { prefix, section } => {
                write!(f, "Error! No animation: {prefix} for monster {section}")
            }
            MonsterFatal::SpeedRanges => f.write_str("probably incompatible speed ranges"),
            // Ours: the original reports no text of its own.
            MonsterFatal::UnsetRole(role) => {
                write!(f, "access violation: monster role {role} is not set")
            }
            MonsterFatal::Playback(e) => e.fmt(f),
        }
    }
}

/// The acceleration type (6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Acceleration {
    #[default]
    Calm,
    Aggressive,
}

/// Where a monster's path leads (8.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub position: [f32; 3],
    /// Its level vertex, when the behaviour gives one.
    pub vertex: Option<u32>,
    /// The desired direction at the end.
    pub direction: Option<[f32; 3]>,
}

/// A request to face a position (7.1): its minimum interval, ms, and its
/// offset, radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub position: [f32; 3],
    pub interval: u32,
    pub offset: f32,
}

/// What the behaviour (monster-behaviour.md, CH-22) or a script holding
/// the monster (V; [`action_of_move`], [`action_of_animation`]) asks of the
/// movement at a scheduled update (3 step 3, 8.1): the entry point of
/// monster behaviour.
#[derive(Clone, Debug, PartialEq)]
pub struct Behaviour {
    /// The action, 0 … 12 (conventions).
    pub action: u8,
    /// The path target; with none, nothing is built.
    pub target: Option<Target>,
    /// Path building switched on (8.1).
    pub build_path: bool,
    /// The detail path's shortest choice (8.1).
    pub shortest: bool,
    /// Acceleration switched on, with its type (3 step 3).
    pub acceleration: Option<Acceleration>,
    /// Braking switched on.
    pub braking: bool,
    /// The special parameters (5.2).
    pub special: u32,
    /// The run-look flag set right after the behaviour (5.6; the test is
    /// [`run_look_angle`]).
    pub run_look: Option<Flag>,
    /// The forced-velocity flag (8.2; CH-23's invisibility and flying).
    pub forced_velocity: bool,
    /// The script's speed `force` (8.2, 9.1).
    pub speed_force: bool,
    /// A position to face (7.1).
    pub face: Option<Face>,
    /// The monster's damaged threshold (3 step 2; CH-22's
    /// `DamagedThreshold`).
    pub damaged_threshold: f32,
    /// CH-22's `Melee_Rotation_Factor` (7.2).
    pub melee_rotation_factor: f32,
}

impl Default for Behaviour {
    /// Standing idle, nothing switched on; the melee rotation factor
    /// `Melee_Rotation_Factor`'s value when absent (monster-behaviour.md
    /// 1.1).
    fn default() -> Self {
        Behaviour {
            action: STAND_IDLE,
            target: None,
            build_path: true,
            shortest: false,
            acceleration: None,
            braking: false,
            special: 0,
            run_look: None,
            forced_velocity: false,
            speed_force: false,
            face: None,
            damaged_threshold: 0.0,
            melee_rotation_factor: 1.5,
        }
    }
}

/// The action a script's move part sets (9.1): `walk_fwd` 0, `walk_bkwd`
/// 1, `run_fwd` 2, `drag` 3, `steal` 5; `jump` (4) none.
pub fn action_of_move(movement: i32) -> Option<u8> {
    Some(match movement {
        0 => WALK,
        1 => WALK_BACKWARD,
        2 => RUN,
        3 => DRAG,
        5 => STEAL,
        _ => return None,
    })
}

/// The action a script's animation part sets (9.1): `stand_idle` 0 …
/// `look_around` 7; `turn` (8) none.
pub fn action_of_animation(animation: i32) -> Option<u8> {
    Some(match animation {
        0 => STAND_IDLE,
        1 => SIT_IDLE,
        2 => LIE_IDLE,
        3 => EAT,
        4 => SLEEP,
        5 => REST,
        6 => ATTACK,
        7 => LOOK_AROUND,
        _ => return None,
    })
}

/// The velocity masks of `action` (8.2) for a monster of `kind`: `None`
/// where building is switched off.
pub fn velocity_masks(
    kind: Kind,
    action: u8,
    damaged: bool,
    forced_velocity: bool,
    speed_force: bool,
) -> Option<Masks> {
    let giant = kind == Kind::Giant;
    let (mut wanted, allowed) = match action {
        WALK => {
            if damaged {
                (0x30, 0x20)
            } else {
                (0x18, 0x08)
            }
        }
        RUN if giant => {
            if damaged {
                (0x30, 0x20)
            } else {
                (0x18, 0x08)
            }
        }
        RUN => {
            if damaged {
                (0x70, 0x40)
            } else {
                (0x1C, 0x04)
            }
        }
        DRAG => (0x110, 0x100),
        STEAL => (0x90, 0x80),
        WALK_BACKWARD => (0, 0),
        _ => return None,
    };
    let mut allowed = allowed;
    if forced_velocity && !giant {
        wanted = 0x210;
        allowed = 0x200;
    }
    if speed_force {
        wanted = allowed;
    }
    Some(Masks { allowed, wanted })
}

/// The action of a travel code (5.2): the kinds' own choice for another
/// code is stand idle but the chimera's (unestablished, TODO(#2047):
/// stand idle here too).
pub fn action_of_code(code: u32) -> u8 {
    match code {
        velocity::CODE_STAND => STAND_IDLE,
        velocity::CODE_WALK | velocity::CODE_WALK_DAMAGED => WALK,
        velocity::CODE_RUN | velocity::CODE_RUN_DAMAGED | velocity::CODE_FORCED => RUN,
        velocity::CODE_STEAL => STEAL,
        velocity::CODE_DRAG => DRAG,
        _ => STAND_IDLE,
    }
}

/// The ground under a monster: its level vertices' planes (7.3; CH-8).
pub trait Ground {
    /// The height of level vertex `vertex`'s plane at (`x`, `z`).
    fn plane_height(&self, vertex: u32, x: f32, z: f32) -> Option<f32>;
}

/// The monster as a frame sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameAt {
    pub position: [f32; 3],
    pub level_vertex: u32,
    /// Its movement is enabled (conventions, believed SM's flag).
    pub enabled: bool,
    /// It has a body (character-bodies.md 3.2 item 1).
    pub body: bool,
}

/// What the movement tells the behaviour (7.2, 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A turn finished (7.2).
    TurnFinished,
    /// The speed changed by a factor of more than 1.5 between frames (12;
    /// believed a speed change).
    SpeedChanged,
}

/// The factor of a speed change the behaviour is told of (12).
const SPEED_CHANGE: f32 = 1.5;

/// The variant of a role played with `count` motions (10.1): its fixed
/// one, or a draw of the shared generator modulo the count.
fn variant_of(role: &Role, count: u32, draw: &mut dyn FnMut() -> u32) -> u32 {
    match role.variant {
        Variant::Fixed(n) => n,
        Variant::Random => draw() % count.max(1),
    }
}

/// Every role's variant count on a model whose motions `has` names (4.1),
/// in table order; a role with none is fatal.
pub fn variant_counts(
    table: &KindTable,
    section: &str,
    has: impl Fn(&str) -> bool,
) -> Result<Vec<u32>, MonsterFatal> {
    (table.roles.iter())
        .map(|r| {
            let count = (0u32..)
                .take_while(|n| has(&format!("{}{n}", r.prefix)))
                .count() as u32;
            if count == 0 {
                return Err(MonsterFatal::NoAnimation {
                    prefix: r.prefix.to_owned(),
                    section: section.to_owned(),
                });
            }
            Ok(count)
        })
        .collect()
}

/// The roles a transition from role `from` to role `to` plays first, in
/// order (5.4); none when no entry matches.
pub fn transition_roles(table: &KindTable, from: u8, to: u8) -> Vec<u8> {
    let position = |r: u8| table.role(r).map(|r| r.position);
    let matches = |end: End, r: u8| match end {
        End::Role(x) => x == r,
        End::Position(p) => position(r) == Some(p),
    };
    let mut roles = Vec::new();
    let mut current = from;
    // A chained entry restarts the scan; a table can't chain more often
    // than it has entries.
    for _ in 0..=table.transitions.len() {
        let Some(t) =
            (table.transitions.iter()).find(|t| matches(t.from, current) && matches(t.to, to))
        else {
            break;
        };
        roles.push(t.via);
        if !t.chained {
            break;
        }
        current = t.via;
    }
    roles
}

/// One monster's movement and motions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonsterMovement {
    /// Its path (8.1; stalker movement's routines).
    pub path: Movement,
    /// The requested action (3).
    pub action: u8,
    pub special: u32,
    pub damaged: bool,
    /// The run-look flag set (5.6).
    pub run_look: Option<Flag>,
    acceleration_on: bool,
    acceleration: Acceleration,
    braking_on: bool,
    /// Braking has started (6).
    braking: bool,
    /// Path building is switched on (8.1).
    building: bool,
    forced_velocity: bool,
    melee_rotation_factor: f32,
    /// The current speed *c* (6), m/s.
    pub speed: f32,
    /// The target speed of the frame (6).
    pub target_speed: f32,
    /// The turn speed (7.2), rad/s.
    pub turn_speed: f32,
    /// The body's heading and pitch with their targets (7).
    pub body: Orientation,
    /// What it told the behaviour since last taken.
    events: Vec<Event>,
    /// Every role's variant count (4.1), once its model is known.
    counts: Option<Vec<u32>>,
    /// The role being played and the role the speed and turning follow (6,
    /// 7.2: the chosen one, after 5.3 – 5.6, before 5.5).
    pub played: Option<u8>,
    pub chosen: Option<u8>,
    /// The playback speed of 5.5, −1 for the motion's own.
    pub playback_speed: f32,
    /// The choice is locked (5.8).
    pub locked: bool,
    /// A transition's sequence plays (5.4): its roles still to play with
    /// their variants, and the role it leads to.
    sequence: Option<(Vec<(u8, u32)>, u8)>,
    /// The playback of the role being played and the speed it started
    /// with (10.2).
    playback: Option<(PlaybackId, f32)>,
    /// The time of the last accepted facing request, ms (7.1).
    faced_at: u32,
}

impl MonsterMovement {
    /// At spawn: the body heading, current and target, `h`; pitches 0
    /// (as stalker-movement.md 6.4's).
    pub fn spawn(&mut self, h: f32) {
        let h = normalised(h);
        self.body = Orientation {
            heading: h,
            pitch: 0.0,
            target_heading: h,
            target_pitch: 0.0,
        };
        self.playback_speed = -1.0;
    }

    /// At its reinitialisation (4.1): the variant counts are taken again
    /// from its model at the next frame, nothing played.
    pub fn reinitialise(&mut self) {
        self.counts = None;
        self.played = None;
        self.chosen = None;
        self.locked = false;
        self.sequence = None;
        self.playback = None;
        // 7.1: the direction control's reset (believed here); the target
        // heading becomes the target body angle it already is.
        self.faced_at = 0;
    }

    /// The events since they were last taken.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Whether it is path moving (conventions): building switched on, its
    /// detail path followed with a current point that is not the last,
    /// its movement `enabled`.
    pub fn path_moving(&self, enabled: bool) -> bool {
        self.building
            && enabled
            && self.path.state == STATE_FOLLOW
            && (self.path.detail.as_ref()).is_some_and(|d| !d.points.is_empty() && !d.finished())
    }

    /// The scheduled update (3, 8.1) at `now` (the global clock, ms) of a
    /// monster with health `health`, the behaviour having asked `behaviour`: the flags cleared and set again,
    /// the damaged flag, the action and the velocity masks; then its path
    /// built (CP 6.1, SM 5). It stops only at a fatal error.
    pub fn update(
        &mut self,
        config: &MonsterConfig,
        behaviour: &Behaviour,
        health: f32,
        now: u32,
        at: Situation,
        paths: &mut dyn Paths,
    ) -> Option<Pending> {
        // 1. The run-look flags are set right after the behaviour (5.6),
        // TODO(#2047): which side sets which.
        self.special = 0;
        self.acceleration_on = false;
        self.braking_on = false;
        self.run_look = None;
        // 2.
        self.damaged = health < behaviour.damaged_threshold;
        // 3.
        self.action = behaviour.action;
        self.special = behaviour.special;
        self.run_look = behaviour.run_look;
        if let Some(a) = behaviour.acceleration {
            self.acceleration_on = true;
            self.acceleration = a;
        }
        self.braking_on = behaviour.braking;
        self.forced_velocity = behaviour.forced_velocity;
        self.melee_rotation_factor = behaviour.melee_rotation_factor;
        if let Some(face) = behaviour.face {
            self.face(face, at.position, now);
        }
        // 4.
        let masks = velocity_masks(
            config.kind,
            self.action,
            self.damaged,
            self.forced_velocity,
            behaviour.speed_force,
        );
        if self.action == DRAG {
            self.special |= BACKWARD;
        }
        self.building = behaviour.build_path && masks.is_some() && behaviour.target.is_some();
        let target = behaviour.target?;
        let request = Request {
            path_type: LEVEL_PATH,
            desired_position: Some(target.position),
            desired_direction: target.direction,
            dest_level_vertex: target.vertex,
            ..Request::default()
        };
        let masks = masks.filter(|_| self.building);
        let table = &config.velocities.table;
        let shortest = behaviour.shortest;
        self.path
            .path_update(table, &request, masks, shortest, at, paths)
    }

    /// A frame's motions (4.1, 5, 10) on its `model`, `notified` the ends
    /// its model reached since the last frame, `draw` the shared generator:
    /// the variant counts the first time, the end of the played motion
    /// (5.4, 5.8), then unless locked the choice of the motion, and the
    /// playback's speed (10.2).
    pub fn motions(
        &mut self,
        config: &MonsterConfig,
        at: &FrameAt,
        model: &mut AnimatedModel,
        notified: &[Notified],
        clock: Clock,
        draw: &mut dyn FnMut() -> u32,
    ) -> Result<(), MonsterFatal> {
        let table = config.kind.table();
        if self.counts.is_none() {
            let motions = std::sync::Arc::clone(model.motions());
            let has = |name: &str| motions.definitions().any(|(_, d)| d.name == name);
            self.counts = Some(variant_counts(table, &config.section, has)?);
        }
        let ended = self.playback.is_some_and(|(id, _)| {
            (notified.iter()).any(|n| n.playback == id && n.value == END_NOTIFICATION)
        });
        let mut choose = !self.locked;
        let mut transitions = true;
        if ended {
            match self.sequence.as_mut() {
                // 5.4: the sequence's next role, or at its end the choice
                // plays the new role (believed).
                Some((roles, _)) if !roles.is_empty() => {
                    let (role, variant) = roles.remove(0);
                    self.play(config, role, Some(variant), model, clock, draw)?;
                }
                Some(_) => {
                    self.sequence = None;
                    transitions = false;
                    choose = true;
                }
                // 5.8.
                None => {
                    if let Some(role) = self.played {
                        self.play(config, role, None, model, clock, draw)?;
                    }
                    self.locked = false;
                    choose = true;
                }
            }
        }
        if choose && self.sequence.is_none() {
            self.choose(config, at, model, clock, draw, transitions)?;
        }
        // 10.2.
        let speed = self.playback_speed;
        if let Some((id, start)) = self.playback
            && let Some(p) = model.playback_mut(id)
        {
            p.speed = if speed > 0.0 { speed } else { start };
        }
        Ok(())
    }

    /// 5.1 steps 1 – 5.
    fn choose(
        &mut self,
        config: &MonsterConfig,
        at: &FrameAt,
        model: &mut AnimatedModel,
        clock: Clock,
        draw: &mut dyn FnMut() -> u32,
        transitions: bool,
    ) -> Result<(), MonsterFatal> {
        let table = config.kind.table();
        let moving = self.path_moving(at.enabled);
        // 1.
        if moving {
            self.path_heading();
        }
        // 2.
        let action = if moving {
            self.path_action()
        } else {
            self.action
        };
        let Some(&role) = table.actions.get(usize::from(action)) else {
            return Ok(());
        };
        let mut role = self.special_role(config.kind, role);
        // 5.1: step 3 reads the entry of a role the kind does not set,
        // through the transition scan or the turn choice.
        if table.role(role).is_none() {
            return Err(MonsterFatal::UnsetRole(role));
        }
        // 3.
        if transitions && let Some(played) = self.played.filter(|&p| p != role) {
            let via = transition_roles(table, played, role);
            if !via.is_empty() {
                let counts = self.counts.clone().unwrap_or_default();
                let mut roles: Vec<(u8, u32)> = Vec::new();
                for r in via {
                    let Some(i) = table.roles.iter().rposition(|x| x.role == r) else {
                        continue;
                    };
                    roles.push((r, variant_of(&table.roles[i], counts[i], draw)));
                }
                if !roles.is_empty() {
                    let (first, variant) = roles.remove(0);
                    self.sequence = Some((roles, role));
                    self.play(config, first, Some(variant), model, clock, draw)?;
                    return Ok(());
                }
            }
        }
        role = self.replaced(table, role);
        role = self.turned(config, role, moving);
        // 4.
        self.chosen = Some(role);
        let (best, playback_speed) = self.chained(config, model, role)?;
        self.playback_speed = playback_speed;
        // 5.
        if self.played != Some(best) {
            self.play(config, best, None, model, clock, draw)?;
        }
        Ok(())
    }

    /// Facing a position (7.1) at `now`, from `position`.
    pub fn face(&mut self, face: Face, position: [f32; 3], now: u32) {
        if u64::from(now) < u64::from(self.faced_at) + u64::from(face.interval) {
            return;
        }
        let d = [
            face.position[0] - position[0],
            face.position[2] - position[2],
        ];
        let h = if d[0].abs() <= NONE && d[1].abs() <= NONE {
            0.0
        } else {
            heading(d[0], d[1])
        };
        let e = normalised(h - self.body.heading);
        let t = if e > 0.0 {
            h + face.offset
        } else {
            h - face.offset
        };
        self.body.target_heading = t.rem_euclid(TAU);
        self.faced_at = now;
    }

    /// 7.1 while path moving: the heading of the current path direction,
    /// turned by π when moving backward; a heading within 10⁻⁷ of 0
    /// leaves the target.
    fn path_heading(&mut self) {
        let Some(d) = self.path.detail.as_ref() else {
            return;
        };
        let c = d.current;
        let direction = match (d.points.get(c), d.points.get(c + 1)) {
            (Some(a), Some(b)) => {
                let v = [0, 1, 2].map(|k| b.position[k] - a.position[k]);
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if l > 0.0 {
                    v.map(|x| x / l)
                } else {
                    [0.0, 0.0, 1.0]
                }
            }
            _ => [0.0, 0.0, 1.0],
        };
        let h = heading(direction[0], direction[2]);
        if h.abs() < NONE {
            return;
        }
        let h = if self.special & BACKWARD != 0 {
            h + PI
        } else {
            h
        };
        self.body.target_heading = normalised(h);
    }

    /// 5.2 while path moving: the action of the current point's code; at a
    /// stand point the stand action while the body turns, then the next
    /// point's.
    fn path_action(&self) -> u8 {
        let Some(d) = self.path.detail.as_ref() else {
            return self.action;
        };
        let c = d.current;
        let mut code = d.points[c].entry.code;
        if code == velocity::CODE_STAND && c < d.end() {
            let off = normalised(self.body.heading - self.body.target_heading);
            if off.abs() > STAND_POINT_TURN {
                return STAND_IDLE;
            }
            code = d.points[c + 1].entry.code;
        }
        action_of_code(code)
    }

    /// The kinds' special-parameter handling (5.2). TODO(#2047): the
    /// one-motion sequences' roles, the handling of the bloodsucker,
    /// chimera, controller, cat, fracture and snork, and which bit wins
    /// when two are set.
    fn special_role(&self, kind: Kind, role: u8) -> u8 {
        let set = |bit: u32| self.special & bit != 0;
        match kind {
            Kind::Dog | Kind::PseudoDog if set(0x40) => 46,
            Kind::Flesh if set(0x40) => 46,
            Kind::Flesh if set(0x02) => 29,
            _ => role,
        }
    }

    /// 5.3: the first replacement of `role` whose flag is set.
    fn replaced(&self, table: &KindTable, role: u8) -> u8 {
        let set = |flag: Flag| match flag {
            Flag::Damaged => self.damaged,
            other => self.run_look == Some(other),
        };
        (table.replacements.iter())
            .find(|&&(a, _, flag)| a == role && set(flag))
            .map_or(role, |&(_, b, _)| b)
    }

    /// 5.6: turning in place. TODO(#2047): the chimera's own choice
    /// (none here).
    fn turned(&self, config: &MonsterConfig, role: u8, moving: bool) -> u8 {
        let Some(r) = config.kind.table().role(role) else {
            return role;
        };
        let speed = config.entry(r).speed;
        let d = normalised(normalised(self.body.target_heading) - normalised(self.body.heading));
        let still = speed.abs() < NONE && r.position == Position::Standing && d.abs() >= NONE;
        if !(still || (moving && d.abs() > FRAC_PI_6)) || config.kind == Kind::Chimera {
            return role;
        }
        if d > 0.0 { TURN_RIGHT } else { TURN_LEFT }
    }

    /// 5.5: the role of `role`'s speed chain the actual speed fits, and the
    /// playback speed (−1: the motion's own). The actual speed is the
    /// current speed (TODO(#1718): the body's velocity while it is
    /// active).
    fn chained(
        &self,
        config: &MonsterConfig,
        model: &AnimatedModel,
        role: u8,
    ) -> Result<(u8, f32), MonsterFatal> {
        let own = (role, -1.0);
        let Some(entry) = config.role_entry(role) else {
            return Ok(own);
        };
        if self.forced_velocity || entry.speed.abs() < NONE {
            return Ok(own);
        }
        let table = config.kind.table();
        let Some(chain) = table.chains.iter().find(|c| c.contains(&role)) else {
            return Ok(own);
        };
        let s = self.speed;
        let n = chain.len();
        let range = |m: u8| {
            let e = config.role_entry(m).unwrap_or(VelocityEntry::missing(0));
            (e.min_factor * e.speed, e.max_factor * e.speed)
        };
        let fits = |i: usize| {
            let (lo, hi) = range(chain[i]);
            (lo <= s + SLACK && s <= hi + SLACK)
                || (s < lo && i == 0)
                || (hi <= s + SLACK && i + 1 == n)
        };
        let c = chain.iter().position(|&m| m == role).unwrap_or(0);
        let best = (0..=c)
            .rev()
            .find(|&i| fits(i))
            .or_else(|| (c + 1..n).find(|&i| fits(i)))
            .ok_or(MonsterFatal::SpeedRanges)?;
        let m = chain[best];
        let speed = config.role_entry(m).map_or(0.0, |e| e.speed);
        let prefix = table.role(m).map_or("", |r| r.prefix);
        let motions = model.motions();
        let Some(motion) = motions.cycle(&format!("{prefix}0")) else {
            return Ok((m, -1.0));
        };
        let definition = speed_value(quantize(motions.definition(motion).speed));
        let mut p = definition / speed * s;
        if p < SLOW_PLAYBACK {
            p += SLOW_PLAYBACK;
        }
        Ok((m, p))
    }

    /// Plays `role` (10): its variant `variant` or one chosen (10.1), as a
    /// cycle on its definition's partition (or the one named `default`)
    /// with mixing on channel 0, at the phase of the motion still playing
    /// (10.2). Playing the attack role locks the choice (5.8).
    fn play(
        &mut self,
        config: &MonsterConfig,
        role: u8,
        variant: Option<u32>,
        model: &mut AnimatedModel,
        clock: Clock,
        draw: &mut dyn FnMut() -> u32,
    ) -> Result<(), MonsterFatal> {
        let table = config.kind.table();
        let Some(i) = table.roles.iter().rposition(|r| r.role == role) else {
            return Ok(());
        };
        let r = &table.roles[i];
        let count = self.counts.as_ref().map_or(1, |c| c[i]);
        let variant = variant.unwrap_or_else(|| variant_of(r, count, draw));
        self.played = Some(role);
        if role == ATTACK_ROLE {
            self.locked = true;
        }
        let motions = std::sync::Arc::clone(model.motions());
        // TODO(#2047): a fixed variant the model lacks.
        let Some(motion) = motions.cycle(&format!("{}{variant}", r.prefix)) else {
            return Ok(());
        };
        let partition = match motions.definition(motion).bone_or_partition {
            // TODO(#2047): a model without a partition named `default`
            // plays it on every partition.
            ALL_PARTITIONS => motions.partition_named("default"),
            p => Some(p),
        };
        let phase = (self.playback)
            .and_then(|(id, _)| model.playback(id))
            .filter(|p| p.advancing && p.length > 0.0)
            .map(|p| (p.time % p.length) / p.length);
        let start = Start {
            partition,
            mixing: true,
            notification: Some(END_NOTIFICATION),
            channel: 0,
        };
        let id = (model.play_cycle(motion, start, clock)).map_err(MonsterFatal::Playback)?;
        self.playback = None;
        if let Some(id) = id
            && let Some(p) = model.playback_mut(id)
        {
            if let Some(f) = phase {
                p.time = p.length * f;
            }
            self.playback = Some((id, p.speed));
        }
        Ok(())
    }

    /// A frame of `dt_ms` milliseconds' movement (6, 7, SM 6.1): the speed
    /// toward its target, the target pitch and the turning, then the walk
    /// along the path while path moving; what the walk asks of the body.
    pub fn step(
        &mut self,
        config: &MonsterConfig,
        dt_ms: u32,
        at: &FrameAt,
        ground: &dyn Ground,
    ) -> Walk {
        let dt = dt_ms as f32 * 0.001;
        let before = self.speed;
        let walk = self.step_speed_and_walk(config, dt, at, ground);
        self.speed_changed(before);
        walk
    }

    /// 12: the speed-change event, the speed `before` the frame's.
    /// TODO(#2047): when either speed is 0.
    fn speed_changed(&mut self, before: f32) {
        let after = self.speed;
        if before.abs() < NONE || after.abs() < NONE {
            return;
        }
        let factor = if after > before {
            after / before
        } else {
            before / after
        };
        if factor > SPEED_CHANGE {
            self.events.push(Event::SpeedChanged);
        }
    }

    /// [`Self::step`]'s speed, turning and walk.
    fn step_speed_and_walk(
        &mut self,
        config: &MonsterConfig,
        dt: f32,
        at: &FrameAt,
        ground: &dyn Ground,
    ) -> Walk {
        let moving = self.path_moving(at.enabled);
        let (target, acceleration) = self.speed_target(config, at.enabled, at.position);
        self.target_speed = target;
        self.ramp(target, acceleration, dt);
        self.target_pitch(config.kind, moving, at, ground);
        self.turn(config, dt);
        if !moving {
            return Walk::Stand;
        }
        let (walk, speed) = self.path.walk_at(dt, at.position, self.speed, at.body);
        self.speed = speed;
        walk
    }

    /// The acceleration by type (2.4).
    fn by_type(&self, config: &MonsterConfig) -> f32 {
        match self.acceleration {
            Acceleration::Calm => config.velocities.calm,
            Acceleration::Aggressive => config.velocities.aggressive,
        }
    }

    /// The acceleration toward `target` (6): `None` for unlimited.
    fn acceleration_to(&self, config: &MonsterConfig, target: f32) -> Option<f32> {
        let on = if target < self.speed {
            self.braking_on
        } else {
            self.acceleration_on
        };
        on.then(|| self.by_type(config))
    }

    /// The entry of the current point of the path, or at a stand point
    /// with a next point once the body has turned, the next point's (6).
    fn path_entry(&self) -> Option<crate::stalker_movement::TravelEntry> {
        let d = self.path.detail.as_ref()?;
        let c = d.current;
        let own = d.points.get(c)?.entry;
        if own.code == velocity::CODE_STAND
            && let Some(next) = d.points.get(c + 1)
            && normalised(self.body.heading - self.body.target_heading).abs() < REACHED
        {
            return Some(next.entry);
        }
        Some(own)
    }

    /// 6: the target speed and the acceleration toward it.
    fn speed_target(
        &mut self,
        config: &MonsterConfig,
        enabled: bool,
        position: [f32; 3],
    ) -> (f32, Option<f32>) {
        if self.forced_velocity {
            let t = self.path_entry().map_or(0.0, |e| e.speed.abs());
            return (t, self.acceleration_to(config, t));
        }
        let Some(entry) = self.chosen.and_then(|r| config.role_entry(r)) else {
            return (0.0, None);
        };
        if entry.speed.abs() < NONE {
            self.braking = false;
            return (0.0, None);
        }
        if self.brakes(config, enabled, position, entry.speed) {
            return (0.0, self.acceleration_to(config, 0.0));
        }
        let t = entry.speed.abs();
        (t, self.acceleration_to(config, t))
    }

    /// Whether braking applies (6), the role's speed `v`: braking on, the
    /// detail path's current point not its last, movement `enabled`
    /// (whether building is switched on is not read).
    fn brakes(
        &mut self,
        config: &MonsterConfig,
        enabled: bool,
        position: [f32; 3],
        v: f32,
    ) -> bool {
        let detail = (self.path.detail.as_ref()).filter(|d| !d.points.is_empty() && !d.finished());
        let Some(d) = detail.filter(|_| self.braking_on && enabled) else {
            self.braking = false;
            return false;
        };
        let a = self.by_type(config);
        let s0 = if self.braking { v } else { self.speed };
        let b = s0 * v / (2.0 * a) - 2.0;
        let p = |i: usize| d.points[i].position;
        let dist = |a: [f32; 3], b: [f32; 3]| {
            let v = [0, 1, 2].map(|k| b[k] - a[k]);
            (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
        };
        let c = d.current;
        let end = d.end();
        let mut rest = dist(position, p(c + 1));
        for i in c + 2..=end {
            rest += dist(p(i - 1), p(i));
        }
        let mut to_stand = None;
        let mut sum = 0.0;
        for pair in d.points[c..=end].windows(2) {
            sum += dist(pair[0].position, pair[1].position);
            if pair[1].entry.code == velocity::CODE_STAND {
                to_stand = Some(sum);
                break;
            }
        }
        // Test 1 reads the path's state; test 2 the run to a stand point.
        let rest_met = if !self.path.up_to_date() {
            false
        } else if self.path.state == STATE_COMPLETED {
            true
        } else {
            rest < b
        };
        let brake = rest_met || to_stand.is_some_and(|l| l < b);
        self.braking = brake;
        brake
    }

    /// The speed ramp (6) toward `target` at `acceleration` (`None`:
    /// unlimited) over `dt` seconds.
    fn ramp(&mut self, target: f32, acceleration: Option<f32>, dt: f32) {
        let c = self.speed;
        if (target - c).abs() < REACHED {
            return;
        }
        self.speed = match acceleration {
            None if c < target => target,
            None => 0.0,
            Some(a) if c < target => (c + a * dt).min(target),
            Some(a) => (c - a * dt).max(0.0),
        };
    }

    /// 7.3: the target pitch, but the bloodsucker's, zombie's and
    /// controller's.
    fn target_pitch(&mut self, kind: Kind, moving: bool, at: &FrameAt, ground: &dyn Ground) {
        if matches!(kind, Kind::Bloodsucker | Kind::Zombie | Kind::Controller) {
            return;
        }
        if moving && let Some(d) = self.path.detail.as_ref() {
            let (a, b) = (
                d.points[d.current].position,
                d.points[d.current + 1].position,
            );
            let v = [0, 1, 2].map(|k| b[k] - a[k]);
            if (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() > PITCH_SEGMENT {
                let horizontal = (v[0] * v[0] + v[2] * v[2]).sqrt();
                self.body.target_pitch = -(v[1] / horizontal).atan();
                return;
            }
        }
        let h = self.body.heading;
        let [x, _, z] = at.position;
        let v = at.level_vertex;
        if let (Some(y0), Some(y1)) = (
            ground.plane_height(v, x, z),
            ground.plane_height(v, x + h.sin(), z + h.cos()),
        ) {
            self.body.target_pitch = -(y1 - y0).atan();
        }
    }

    /// 7.2: the turn speed, the heading and the pitch.
    fn turn(&mut self, config: &MonsterConfig, dt: f32) {
        let rate = if self.forced_velocity {
            self.path_entry().map_or(0.0, |e| e.body_turn_rate)
        } else {
            (self.chosen.and_then(|r| config.role_entry(r))).map_or(0.0, |e| e.body_turn_rate)
        };
        let target = if self.action == ATTACK {
            rate * self.melee_rotation_factor
        } else {
            rate
        };
        // The turn acceleration is unlimited by default (CH-22, CH-23 may
        // set one).
        self.turn_speed = if self.speed.abs() >= NONE && self.target_speed.abs() >= NONE {
            self.speed * target / (self.target_speed + SLACK)
        } else {
            target
        };
        let o = &mut self.body;
        let before = normalised(o.target_heading - o.heading).abs();
        o.heading = step_angle(o.heading, o.target_heading, self.turn_speed * dt);
        let pitch_speed =
            (4.0 * (o.target_pitch - o.pitch).abs()).clamp(FRAC_PI_6, 5.0 * FRAC_PI_6);
        o.pitch = step_angle(o.pitch, o.target_pitch, pitch_speed * dt);
        let after = normalised(o.target_heading - o.heading).abs();
        if before > REACHED && after <= REACHED {
            self.events.push(Event::TurnFinished);
        }
    }

    /// The world rotation of its body (7.2): right, up and forward for
    /// heading *h* and pitch *q*.
    pub fn rotation(&self) -> [[f32; 3]; 3] {
        let (h, q) = (self.body.heading, self.body.pitch);
        let (sh, ch, sq, cq) = (h.sin(), h.cos(), q.sin(), q.cos());
        [
            [ch, 0.0, -sh],
            [sh * sq, cq, ch * sq],
            [cq * sh, -sq, cq * ch],
        ]
    }
}

/// SM 6.4's step: `current` toward `target` by at most `reach`, the
/// shorter way, snapping when closer.
fn step_angle(current: f32, target: f32, reach: f32) -> f32 {
    let d = normalised(target - current);
    if d.abs() <= reach {
        target
    } else {
        normalised(current + reach.copysign(d))
    }
}

/// The run-look test's angle range (5.6), for the behaviour: whether the
/// angle `e` between the path direction and the direction to the enemy
/// sets a run-look flag.
pub fn run_look_angle(e: f32) -> bool {
    FRAC_PI_3 < e.abs() && e.abs() < 5.0 * FRAC_PI_6
}
