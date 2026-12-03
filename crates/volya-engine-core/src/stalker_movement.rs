// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Stalker movement (docs/behavior/stalker-movement.md, CH-10, cited by
//! section): the speeds of `[stalker_movement_speeds]` and the travel
//! table built from them (1, 2), the movement update that turns the
//! movement request into current states and speeds over the path
//! pipelines of the level, game and patrol path types (3, 4;
//! docs/behavior/character-paths.md 6.1, 6.2, 6.4; [`patrol`]), the detail
//! path ([`detail_path`], 5), walking along it and the turning of body and
//! head (6).
//!
//! [`Movement`] keeps one stalker's state. [`Movement::update`] is the
//! scheduled update's part (3.1), [`Movement::frame`] the stalker's frame
//! update (6.6: 6.1, then 6.3 and 6.2, then 6.4), [`turn_bone`] and
//! [`Movement::bone_angles`] the turns of its head, shoulder and spine
//! bones (6.5). What they need of the level and of the
//! stalker's restrictions comes through [`Paths`]. An update stops at each
//! script callback its pipeline calls ([`Pending`]): the caller calls it
//! and the update goes on with [`Movement::resume`].
//!
//! Left to others: the stand-path flag is switched only by the combat
//! planner's action 35 (CH-18), which doesn't exist yet, so it stays off;
//! the script-control step (3.1 step 3) is CH-24's; the body that moves a walking stalker is
//! PH-22's (6.1 step 3; [`crate::creature_body`]), [`Walk`] what a frame
//! asks of it.

pub mod detail_path;
pub mod patrol;

#[cfg(test)]
mod tests;

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_8, PI, TAU};

use volya_engine_formats::ltx::{Config, value};

pub use detail_path::{Ground, PathPoint};
pub use patrol::PatrolState;

use volya_engine_formats::patrol_path::PatrolPath;

/// Body states, movement types and mental states (the scripts' numbers,
/// X 3).
pub const CROUCH: i32 = 0;
pub const STANDING: i32 = 1;
pub const WALK: i32 = 0;
pub const RUN: i32 = 1;
pub const STAND: i32 = 2;
pub const DANGER: i32 = 0;
pub const FREE: i32 = 1;
pub const PANIC: i32 = 2;

/// The path types (3.1).
pub const GAME_PATH: i32 = 0;
pub const LEVEL_PATH: i32 = 1;
pub const PATROL_PATH: i32 = 2;
pub const NO_PATH: i32 = 3;

/// What a frame's walk (6.1) asks of the stalker's body
/// (docs/behavior/character-bodies.md 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walk {
    /// It does not walk (character-bodies.md 3.6).
    Stand,
    /// The walking step ends at once, nothing changed: the stalker has no
    /// body or the frame is too short (character-bodies.md 3.2 item 1).
    Skip,
    /// Put on the last path point the step passed, its body neither placed,
    /// tried nor driven (6.1 step 2's short hop; character-bodies.md 3.2
    /// item 2).
    Put([f32; 3]),
    /// Moved from `centre`, the query centre (its position at the step's
    /// start or the last path point it passed), toward `target` (6.1 step
    /// 3) at `velocity` (the limited unit direction times the speed
    /// `speed`); `stop` when the path's last point became current (6.1
    /// step 2: the body's velocity zeroed after the move).
    Move {
        centre: [f32; 3],
        target: [f32; 3],
        velocity: [f32; 3],
        speed: f32,
        stop: bool,
    },
}

impl Walk {
    /// The position the walk plans, when it moves.
    pub fn position(&self) -> Option<[f32; 3]> {
        match *self {
            Walk::Stand | Walk::Skip => None,
            Walk::Put(p) | Walk::Move { target: p, .. } => Some(p),
        }
    }
}

/// The detail path a body's drive aims along (character-bodies.md 3.4):
/// its points and its current point, which the drive's travel-point search
/// sets ([`Movement::set_current`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Aim {
    pub points: Vec<[f32; 3]>,
    pub current: usize,
}

/// The travel code bits (2).
pub const CODE_STAND: u32 = 0x01;
pub const CODE_WALK: u32 = 0x02;
pub const CODE_RUN: u32 = 0x04;
pub const CODE_STANDING: u32 = 0x08;
pub const CODE_CROUCH: u32 = 0x10;
pub const CODE_DANGER: u32 = 0x40;
pub const CODE_FREE: u32 = 0x80;
pub const CODE_PANIC: u32 = 0x100;
pub const CODE_FORWARD: u32 = 0x8000_0000;
/// The second direction bit (believed backward).
pub const CODE_SECOND_DIRECTION: u32 = 0x4000_0000;

/// The path-building states (character-paths.md 6): none; the game path
/// type's choice of its destination, its search and the taking of its next
/// game vertex (6.2); the patrol path type's choice of a point (6.4); the
/// level path's search, its taking, the building of the detail path, its
/// following and the destination reached (6.1); the request to move to
/// another level (6.2).
pub const STATE_NONE: i32 = -1;
pub const STATE_GAME_DESTINATION: i32 = 0;
pub const STATE_GAME_SEARCH: i32 = 1;
pub const STATE_GAME_NEXT: i32 = 2;
pub const STATE_PATROL_POINT: i32 = 3;
pub const STATE_SEARCH: i32 = 4;
pub const STATE_TAKE: i32 = 5;
pub const STATE_BUILD: i32 = 6;
pub const STATE_FOLLOW: i32 = 7;
pub const STATE_COMPLETED: i32 = 8;
pub const STATE_OTHER_LEVEL: i32 = 9;

/// The detail path's extrapolate length when not set (5.4, X 4.2).
pub const DEFAULT_EXTRAPOLATE_LENGTH: f32 = 8.0;

/// The keys of `[stalker_movement_speeds]` (1.1), in the order they are
/// read (ours: the table's).
pub const SPEED_KEYS: [&str; 19] = [
    "danger_crouch_walk_forward",
    "danger_crouch_walk_backward",
    "danger_crouch_walk_left",
    "danger_crouch_walk_right",
    "danger_crouch_run_forward",
    "danger_crouch_run_backward",
    "danger_crouch_run_left",
    "danger_crouch_run_right",
    "danger_stand_walk_forward",
    "danger_stand_walk_backward",
    "danger_stand_walk_left",
    "danger_stand_walk_right",
    "danger_stand_run_forward",
    "danger_stand_run_backward",
    "danger_stand_run_left",
    "danger_stand_run_right",
    "free_stand_walk_forward",
    "free_stand_run_forward",
    "panic_stand_run_forward",
];

/// The torso limits when their keys are absent, degrees (1.2).
const DEFAULT_MAX_LEFT_TORSO: f32 = 90.0;
const DEFAULT_MAX_RIGHT_TORSO: f32 = 60.0;

/// Body turn rates without a path: danger, otherwise (3.4).
const STILL_DANGER_BODY_RATE: f32 = TAU;
const STILL_BODY_RATE: f32 = FRAC_PI_2;
/// Head turn rates: free under the standing torso rule, danger or panic
/// (3.4).
const FREE_HEAD_RATE: f32 = FRAC_PI_2;
const ALERT_HEAD_RATE: f32 = 3.0 * FRAC_PI_2;
/// The request's defaults (3.1).
const DEFAULT_BODY_RATE: f32 = TAU;
const DEFAULT_HEAD_RATE: f32 = 3.0 * FRAC_PI_2;
/// A moving entry's largest difference from the segment heading (3.4).
const SEGMENT_SLACK: f32 = PI / 16.0;
/// The body turn rate while a free stalker stops to turn (3.4).
const STOP_TO_TURN_RATE: f32 = PI;
/// A heading "within" its target (3.4, 6.3).
const HEADING_EPSILON: f32 = 0.001;
/// The run test's look-ahead, metres, and largest turn (3.5).
const RUN_LOOK_AHEAD: f32 = 2.0;
const RUN_TURN: f32 = 3.0 * FRAC_PI_8;
/// A segment shorter than this has no direction (3.5) and a hop this
/// short ends the path (6.1).
const SHORT: f32 = 0.001;
/// The shortest frame walked, seconds (6.1).
const MIN_DT: f32 = 1e-5;
/// A speed below this is none (6.3).
const STILL_SPEED: f32 = 1e-7;
/// How far behind the server time the recorded pitch is taken, ms (6.5).
const RECORD_LAG: i64 = 50;
/// The most records of its state a stalker keeps (6.5 doesn't state the
/// original's count; only the newest at or before the time taken and those
/// after it are read, so the bound only matters while no client update
/// takes the pitch).
const MAX_RECORDS: usize = 64;
/// The vertical part of the walking direction: its limit and the value it
/// is limited to (6.1).
const STEEP: f32 = 0.9;
const STEEP_LIMITED: f32 = 0.8;
/// The two angles from the body heading whose sum makes the body turn
/// the way the head looks (6.4).
const OPPOSITE_SUM: f32 = 3.14059;

/// An angle brought into [−π, π].
pub fn normalised(a: f32) -> f32 {
    let mut a = a % TAU;
    if a > PI {
        a -= TAU;
    } else if a < -PI {
        a += TAU;
    }
    a
}

/// The heading of the horizontal direction (`dx`, `dz`) (conventions).
pub fn heading(dx: f32, dz: f32) -> f32 {
    dx.atan2(dz)
}

/// The pitch of direction `d` (conventions; positive looks down).
pub fn pitch(d: [f32; 3]) -> f32 {
    let h = (d[0] * d[0] + d[2] * d[2]).sqrt();
    -(d[1] / h).atan()
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn length_of(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    length_of(sub(a, b))
}

/// The speeds of a stalker's `movement_speeds` section (1.1), in
/// [`SPEED_KEYS`] order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementSpeeds(pub [f32; 19]);

impl MovementSpeeds {
    /// Section `section` of `system`, each key read without a presence
    /// test (1.2): a missing section or key is the report's description
    /// (ltx-config).
    pub fn read(system: &Config, section: &str) -> Result<Self, String> {
        let Some(found) = system.section(section) else {
            return Err(format!("Can't open section '{section}'"));
        };
        let mut speeds = [0.0; 19];
        for (speed, key) in speeds.iter_mut().zip(SPEED_KEYS) {
            *speed = match found.get(key) {
                Some(Some(v)) => value::float(v),
                Some(None) => 0.0,
                None => return Err(format!("Can't find variable {key} in [{section}]")),
            };
        }
        Ok(Self(speeds))
    }

    /// The speed of key `key`.
    pub fn of(&self, key: &str) -> f32 {
        SPEED_KEYS
            .iter()
            .position(|k| *k == key)
            .map_or(0.0, |i| self.0[i])
    }
}

/// A travel entry (2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelEntry {
    pub code: u32,
    /// Metres per second.
    pub speed: f32,
    /// Radians per second: the trajectory's turning circles have radius
    /// speed / path turn rate.
    pub path_turn_rate: f32,
    /// Radians per second: how fast the body heading follows (6.4).
    pub body_turn_rate: f32,
}

/// The travel table (2): its entries in increasing code.
#[derive(Clone, Debug, PartialEq)]
pub struct TravelTable {
    entries: Vec<TravelEntry>,
}

impl TravelTable {
    /// The 17 entries of 2 from `speeds`.
    pub fn new(speeds: &MovementSpeeds) -> Self {
        let s = |key: &str| speeds.of(key);
        let entry = |code, speed, path_turn_rate, body_turn_rate| TravelEntry {
            code,
            speed,
            path_turn_rate,
            body_turn_rate,
        };
        let mut entries = vec![
            entry(0x89, 0.0, FRAC_PI_4, TAU),
            entry(0x109, 0.0, TAU, TAU),
            entry(0x49, 0.0, TAU, TAU),
            entry(0x91, 0.0, TAU, TAU),
            entry(0x111, 0.0, TAU, TAU),
            entry(0x51, 0.0, TAU, TAU),
            entry(
                0x8000_008a,
                s("free_stand_walk_forward"),
                FRAC_PI_8,
                FRAC_PI_4,
            ),
            entry(
                0x8000_008c,
                s("free_stand_run_forward"),
                PI / 16.0,
                FRAC_PI_8,
            ),
            entry(
                0x8000_010c,
                s("panic_stand_run_forward"),
                PI / 16.0,
                FRAC_PI_8,
            ),
        ];
        let danger = [
            (0x4a, s("danger_stand_walk_forward"), TAU),
            (0x52, s("danger_crouch_walk_forward"), PI),
            (0x4c, s("danger_stand_run_forward"), TAU),
            (0x54, s("danger_crouch_run_forward"), TAU),
        ];
        for top in [CODE_FORWARD, CODE_SECOND_DIRECTION] {
            for &(code, speed, body) in &danger {
                entries.push(entry(top | code, speed, 100.0 * PI, body));
            }
        }
        entries.sort_by_key(|e| e.code);
        Self { entries }
    }

    /// A table of `entries` (another creature's, as a monster's,
    /// monster-movement.md 2.2), kept in increasing code.
    pub fn of(mut entries: Vec<TravelEntry>) -> Self {
        entries.sort_by_key(|e| e.code);
        Self { entries }
    }

    /// The entries in increasing code.
    pub fn entries(&self) -> &[TravelEntry] {
        &self.entries
    }

    /// The entry of `code`.
    pub fn entry(&self, code: u32) -> Option<TravelEntry> {
        let i = self.entries.binary_search_by_key(&code, |e| e.code).ok()?;
        Some(self.entries[i])
    }

    /// The candidates of `masks` in candidate order (5.3) and the fastest
    /// allowed one (5.1): those whose code has no bit outside the wanted
    /// mask; first those that fit the allowed mask too, in decreasing code,
    /// then the others in increasing code. Of equal speeds the fastest is
    /// the first in increasing code (ours).
    pub fn candidates(&self, masks: Masks) -> (Vec<TravelEntry>, Option<TravelEntry>) {
        let fits = |e: &&TravelEntry, mask: u32| e.code & !mask == 0;
        let wanted: Vec<&TravelEntry> = self
            .entries
            .iter()
            .filter(|e| fits(e, masks.wanted))
            .collect();
        let mut order: Vec<TravelEntry> = (wanted.iter().rev())
            .filter(|e| fits(e, masks.allowed))
            .map(|e| **e)
            .collect();
        let fastest = (wanted.iter()).filter(|e| fits(e, masks.allowed)).fold(
            None::<TravelEntry>,
            |best, e| match best {
                Some(b) if b.speed >= e.speed => Some(b),
                _ => Some(**e),
            },
        );
        order.extend(
            (wanted.iter())
                .filter(|e| !fits(e, masks.allowed))
                .map(|e| **e),
        );
        (order, fastest)
    }
}

/// The travel masks (3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Masks {
    pub allowed: u32,
    pub wanted: u32,
}

/// The mask of the working states (3.2).
pub fn mask(body_state: i32, movement_type: i32, mental_state: i32) -> u32 {
    let mut m = CODE_FORWARD;
    m |= if body_state == STANDING {
        CODE_STANDING
    } else {
        CODE_CROUCH
    };
    m |= match mental_state {
        DANGER => CODE_DANGER,
        FREE => CODE_FREE,
        _ => CODE_PANIC,
    };
    match movement_type {
        WALK => m |= CODE_WALK,
        RUN => m |= CODE_RUN,
        _ => m = (m & !(CODE_FORWARD | CODE_SECOND_DIRECTION)) | CODE_STAND,
    }
    m
}

/// The masks of the working states, and whether they switch shortest
/// choice on (3.2).
pub fn masks(body_state: i32, movement_type: i32, mental_state: i32) -> (Masks, bool) {
    let m = mask(body_state, movement_type, mental_state);
    if mental_state == DANGER {
        let masks = Masks {
            allowed: m,
            wanted: m | CODE_STAND,
        };
        (masks, false)
    } else {
        let masks = Masks {
            allowed: m | CODE_STAND,
            wanted: m | CODE_STAND | CODE_WALK,
        };
        (masks, true)
    }
}

/// What a stalker's section gives its movement (1.2): the travel table of
/// its `movement_speeds` (one per section name, shared) and its torso
/// limits, radians.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementConfig {
    pub speeds: MovementSpeeds,
    pub table: TravelTable,
    pub max_left_torso_angle: f32,
    pub max_right_torso_angle: f32,
}

impl MovementConfig {
    /// From `speeds` and the stalker section's `max_left_torso_angle` and
    /// `max_right_torso_angle` (degrees, `None` when absent).
    pub fn new(speeds: MovementSpeeds, left: Option<f32>, right: Option<f32>) -> Self {
        MovementConfig {
            table: TravelTable::new(&speeds),
            speeds,
            max_left_torso_angle: left.unwrap_or(DEFAULT_MAX_LEFT_TORSO).to_radians(),
            max_right_torso_angle: right.unwrap_or(DEFAULT_MAX_RIGHT_TORSO).to_radians(),
        }
    }
}

/// The movement request (X 3) as the update reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    pub body_state: i32,
    pub movement_type: i32,
    pub mental_state: i32,
    pub path_type: i32,
    pub detail_path_type: i32,
    pub desired_position: Option<[f32; 3]>,
    pub desired_direction: Option<[f32; 3]>,
    pub dest_level_vertex: Option<u32>,
    /// The game path type's destination (character-paths.md 6.2 state 0):
    /// the one the engine's own actions set.
    pub dest_game_vertex: Option<u16>,
}

impl Default for Request {
    /// The request's defaults (3.1): standing, stand, danger, no path,
    /// line, nothing desired.
    fn default() -> Self {
        Request {
            body_state: STANDING,
            movement_type: STAND,
            mental_state: DANGER,
            path_type: NO_PATH,
            detail_path_type: 0,
            desired_position: None,
            desired_direction: None,
            dest_level_vertex: None,
            dest_game_vertex: None,
        }
    }
}

/// The current states the stalker reports (3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurrentStates {
    pub body_state: i32,
    pub movement_type: i32,
    pub mental_state: i32,
}

impl CurrentStates {
    /// The states of travel code `code` (3.4).
    pub fn of(code: u32) -> Self {
        CurrentStates {
            body_state: if code & CODE_STANDING != 0 {
                STANDING
            } else {
                CROUCH
            },
            mental_state: if code & CODE_DANGER != 0 {
                DANGER
            } else if code & CODE_FREE != 0 {
                FREE
            } else {
                PANIC
            },
            movement_type: match code & 0x7 {
                CODE_STAND => STAND,
                CODE_WALK => WALK,
                _ => RUN,
            },
        }
    }
}

/// A heading and pitch with their targets (6.4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Orientation {
    pub heading: f32,
    pub pitch: f32,
    pub target_heading: f32,
    pub target_pitch: f32,
}

/// The sight request (X 6.1) as the update reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub sight_type: i32,
    pub vector: Option<[f32; 3]>,
    /// Flag *A* (believed "turn the torso only").
    pub a: bool,
}

/// The sight types (X 6.3).
pub const SIGHT_CURRENT_DIRECTION: i32 = 0;
pub const SIGHT_PATH_DIRECTION: i32 = 1;
pub const SIGHT_DIRECTION: i32 = 2;

/// A detail path being followed (5.4, 6.1).
#[derive(Clone, Debug, PartialEq)]
pub struct DetailPath {
    pub points: Vec<PathPoint>,
    /// The current point.
    pub current: usize,
    /// The number of points the extrapolation added past the path's end
    /// (5.4).
    pub extension: usize,
}

impl DetailPath {
    /// Points `points`, current from point 0, not extrapolated.
    pub fn new(points: Vec<PathPoint>) -> Self {
        DetailPath {
            points,
            current: 0,
            extension: 0,
        }
    }

    /// The last point before the extension (5.4).
    pub fn end(&self) -> usize {
        (self.points.len() - self.extension).saturating_sub(1)
    }

    /// Whether the last point before the extension is current (5.4, 6.1).
    pub fn finished(&self) -> bool {
        self.current >= self.end()
    }

    /// The x–z heading of the current segment, `None` past the end.
    pub fn segment_heading(&self) -> Option<f32> {
        let a = self.points.get(self.current)?.position;
        let b = self.points.get(self.current + 1)?.position;
        Some(heading(b[0] - a[0], b[2] - a[2]))
    }

    /// `location_on_path(d)` (X 4.2; 5.4): beyond the current point, the
    /// first later point whose segment from the one before is longer than
    /// `d`, or the last; its position and level vertex. `None` when no
    /// point lies beyond the current one.
    pub fn location(&self, d: f32) -> Option<([f32; 3], u32)> {
        let later = self.points.get(self.current + 1..)?;
        let last = later.last()?;
        let found = (self.current + 1..self.points.len())
            .find(|&i| distance(self.points[i - 1].position, self.points[i].position) > d)
            .map_or(last, |i| &self.points[i]);
        Some((found.position, found.vertex))
    }
}

/// With the extrapolation flag on, `detail` is extended past its last
/// point along its last segment by `length` metres (5.4): one point there,
/// with the last point's level vertex and travel entry (TODO(#1870): the
/// extension's points, their vertices and codes; none for a length of 0
/// or less or a path without a last segment).
fn extend(detail: &mut DetailPath, length: f32) {
    let n = detail.points.len();
    if n < 2 || length <= 0.0 {
        return;
    }
    let (a, last) = (detail.points[n - 2], detail.points[n - 1]);
    let d = sub(last.position, a.position);
    let l = length_of(d);
    if l <= 0.0 {
        return;
    }
    let k = length / l;
    detail.points.push(PathPoint {
        position: [
            last.position[0] + d[0] * k,
            last.position[1] + d[1] * k,
            last.position[2] + d[2] * k,
        ],
        ..last
    });
    detail.extension = 1;
}

/// What the movement needs of the level and of the stalker's
/// restrictions (CH-8, CH-9).
pub trait Paths {
    /// The level vertex of `position` (3.3; CH-9).
    fn level_vertex_of(&mut self, position: [f32; 3]) -> Option<u32>;
    /// The position of level vertex `vertex`.
    fn vertex_position(&mut self, vertex: u32) -> Option<[f32; 3]>;
    /// The level path type's reset (character-paths.md 6.1): destination
    /// `vertex` and end position `end` made accessible.
    fn accessible_destination(&mut self, vertex: u32, end: [f32; 3]) -> Option<(u32, [f32; 3])>;
    /// The level path search (character-paths.md 5) from `start` to
    /// `goal`.
    fn level_path(&mut self, start: u32, goal: u32) -> Option<Vec<u32>>;
    /// The detail path built over the level path (5), the stalker's
    /// restrictions' border disabled (character-paths.md 5).
    fn detail_path(&mut self, build: &detail_path::Build) -> Option<Vec<PathPoint>>;
    /// A message for the log.
    fn log(&mut self, message: String);

    /// Whether `position` is accessible (character-paths.md 3.4).
    fn accessible_position(&mut self, _position: [f32; 3]) -> bool {
        true
    }
    /// The level graph's vertex count.
    fn vertex_count(&mut self) -> u32 {
        u32::MAX
    }
    /// A draw of the shared generator, 0 … 32,767
    /// (original-determinism.md 2.2).
    fn draw(&mut self) -> u32 {
        0
    }
    /// The level's patrol path `name` (OS 4).
    fn patrol_path(&mut self, _name: &[u8]) -> Option<PatrolPath> {
        None
    }
    /// The game path search from the stalker's game vertex to `goal`
    /// (character-paths.md 6.2 state 1), its log lines written on a
    /// failure.
    fn game_path(&mut self, _goal: u16) -> Result<Option<Vec<u16>>, String> {
        Ok(None)
    }
    /// Game vertex `vertex`, as the game path type takes it.
    fn game_vertex(&mut self, _vertex: u16) -> Option<GameVertex> {
        None
    }
    /// The stalker's name and its default out-, default in-, out- and
    /// in-restriction texts, for a fatal error's report
    /// (character-paths.md 6.5).
    fn report(&mut self) -> (String, [String; 4]) {
        Default::default()
    }
}

/// A game vertex of a game path (character-paths.md 6.2 state 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameVertex {
    pub level_vertex: u32,
    /// It is on the stalker's level.
    pub on_level: bool,
}

/// What stops an update until its caller has done it ([`Movement::resume`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    /// The callback `patrol_path_in_point` (O, id 9) with the reached
    /// point's index (character-paths.md 6.5 step 1).
    InPoint(u32),
    /// The extrapolate callback (O 8) with the current point's index,
    /// answered by [`Movement::answer_extrapolate`] (character-paths.md
    /// 6.4 state 6).
    Extrapolate(u32),
    /// A fatal error with this message (console-log.md 3.8).
    Fatal(String),
}

/// The stalker as the update sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Situation {
    pub position: [f32; 3],
    pub level_vertex: u32,
    /// Its movement is enabled (X 4.2).
    pub enabled: bool,
    /// Its path was marked to be rebuilt since the last update (X 3, 4,
    /// 5).
    pub outdated: bool,
    /// The detail path's extrapolate length (X 4.2).
    pub extrapolate_length: f32,
}

/// What the level path pipeline is built toward (3.3).
#[derive(Clone, Debug, PartialEq)]
struct Destination {
    vertex: Option<u32>,
    desired_position: Option<[f32; 3]>,
    desired_direction: Option<[f32; 3]>,
    path_type: i32,
    game_vertex: Option<u16>,
    /// The patrol path, for the patrol path type.
    patrol: Option<Vec<u8>>,
}

/// One stalker's movement (3, 6).
#[derive(Clone, Debug, PartialEq)]
pub struct Movement {
    /// The working state (3.1 step 1).
    pub working: Request,
    masks: Option<Masks>,
    shortest: bool,
    /// The stand-path flag (3.1): off when the movement is created, left
    /// as it is by reinitialisation, switched only by the combat planner's
    /// action 35 (CH-18).
    pub stand_path: bool,
    /// The path-building state (character-paths.md 6).
    pub state: i32,
    /// The path is marked to be rebuilt.
    outdated: bool,
    destination: Option<Destination>,
    /// The destination and end position the pipeline builds toward
    /// (character-paths.md 6.1's reset).
    target: Option<(u32, [f32; 3])>,
    /// The level path found (character-paths.md 5).
    pub level_path: Option<Vec<u32>>,
    /// The game path found and the index of the game vertex its level
    /// stretch leads to (character-paths.md 6.2).
    pub game_path: Option<(Vec<u16>, usize)>,
    /// The patrol point reached whose callback the update stopped for
    /// (character-paths.md 6.5).
    reached: Option<u32>,
    /// The extrapolate callback's answer the update stopped for.
    extrapolate: Option<bool>,
    /// The update's pipeline runs (3.1 steps 2, 4).
    moving: bool,
    /// An update stopped for its caller ([`Pending`]).
    suspended: bool,
    pub detail: Option<DetailPath>,
    /// The current states (3.4).
    pub current: CurrentStates,
    /// The speed, metres per second (3.4, 6.1).
    pub speed: f32,
    pub body_turn_rate: f32,
    pub head_turn_rate: f32,
    pub body: Orientation,
    pub head: Orientation,
    /// The standing torso rule is on (3.4, 6.3).
    pub torso_rule: bool,
    /// The torso rule's turning flag (6.3; CH-11's sight turning flag).
    pub turning: bool,
    /// The remembered point index (3.4): a stand point with this index is
    /// not new.
    remembered_point: Option<usize>,
    /// The heading of its last move (6.2).
    last_move_heading: Option<f32>,
    /// The sight flag *A* of the sight running, `None` when none runs
    /// (6.5).
    pub sight_a: Option<bool>,
    /// The speed it reports (6.1 step 4), which the torso rule (6.3) and
    /// the motions (CH-11) read.
    pub reported_speed: f32,
    /// Its recorded states (6.5): server time, ms, and head pitch, oldest
    /// first.
    records: std::collections::VecDeque<(u32, f32)>,
    /// The recorded pitch the bones take (6.5).
    pub recorded_pitch: f32,
}

impl Default for Movement {
    fn default() -> Self {
        Movement {
            working: Request::default(),
            masks: None,
            shortest: false,
            stand_path: false,
            state: STATE_NONE,
            outdated: true,
            destination: None,
            target: None,
            level_path: None,
            game_path: None,
            reached: None,
            extrapolate: None,
            moving: false,
            suspended: false,
            detail: None,
            current: CurrentStates {
                body_state: STANDING,
                movement_type: STAND,
                mental_state: DANGER,
            },
            speed: 0.0,
            body_turn_rate: DEFAULT_BODY_RATE,
            head_turn_rate: DEFAULT_HEAD_RATE,
            body: Orientation::default(),
            head: Orientation::default(),
            torso_rule: true,
            turning: false,
            remembered_point: None,
            last_move_heading: None,
            sight_a: None,
            reported_speed: 0.0,
            records: std::collections::VecDeque::new(),
            recorded_pitch: 0.0,
        }
    }
}

impl Movement {
    /// At spawn (6.4): body and head headings, current and target, minus
    /// the creature's yaw `yaw`, normalised; the pitches 0.
    pub fn spawn(&mut self, yaw: f32) {
        let h = normalised(-yaw);
        let o = Orientation {
            heading: h,
            pitch: 0.0,
            target_heading: h,
            target_pitch: 0.0,
        };
        self.body = o;
        self.head = o;
    }

    /// Whether the path is completed (X 4.1): marked up to date and the
    /// path-building state 8.
    pub fn path_completed(&self) -> bool {
        !self.outdated && self.state == STATE_COMPLETED
    }

    /// Whether the path is marked up to date (stalker-combat.md 3.4).
    pub fn up_to_date(&self) -> bool {
        !self.outdated
    }

    /// The scheduled update's movement (3.1; the script-control step,
    /// CH-24's, is the caller's); `patrol` the stalker's patrol path (X
    /// 4.1). It stops at a callback or a fatal error its pipeline meets
    /// ([`Pending`]), and goes on with [`Self::resume`]. With movement
    /// disabled it does nothing (6.6): the states, speeds, turn rates and
    /// the torso rule's on/off keep their values.
    pub fn update(
        &mut self,
        config: &MovementConfig,
        request: &mut Request,
        at: Situation,
        paths: &mut dyn Paths,
        patrol: &mut PatrolState,
    ) -> Option<Pending> {
        self.suspended = false;
        if !at.enabled {
            return None;
        }
        self.outdated |= at.outdated;
        // Step 1.
        self.working = *request;
        // Step 2.
        self.moving = self.working.movement_type != STAND || self.stand_path;
        if self.moving {
            self.path_settings(request, patrol);
            // Step 4.
            let w = &self.working;
            let (masks, shortest) = masks(w.body_state, w.movement_type, w.mental_state);
            if self.masks != Some(masks) {
                self.masks = Some(masks);
                self.outdated = true;
            }
            self.shortest |= shortest;
            // character-paths.md 6: a patrol path out of date marks the
            // path to be rebuilt.
            if self.working.path_type == PATROL_PATH && patrol.outdated {
                self.outdated = true;
            }
            if self.outdated {
                self.restart(paths);
            }
        }
        self.suspended = true;
        self.resume(config, at, paths, patrol)
    }

    /// The update stopped for [`Pending`] goes on, its caller having done
    /// it: the rest of the pipeline (4), then step 5. Nothing when no
    /// update stopped.
    pub fn resume(
        &mut self,
        config: &MovementConfig,
        at: Situation,
        paths: &mut dyn Paths,
        patrol: &mut PatrolState,
    ) -> Option<Pending> {
        if !self.suspended {
            return None;
        }
        if self.moving
            && let Some(pending) = self.pipeline(&config.table, at, paths, patrol)
        {
            if matches!(pending, Pending::Fatal(_)) {
                self.suspended = false;
            }
            return Some(pending);
        }
        self.suspended = false;
        // Step 5.
        self.current_states(config);
        self.run_test(at.position);
        None
    }

    /// Another creature's path building over the level path type, as a
    /// monster's (monster-movement.md 8.1): steps 1 – 4 of 3.1 and the
    /// pipeline of 4 with its own travel table `table`, its masks `masks`
    /// (`None`: building switched off, nothing runs) and its shortest
    /// choice `shortest`, no current states, sight or torso rule. It stops
    /// only at a fatal error ([`Pending::Fatal`]).
    pub fn path_update(
        &mut self,
        table: &TravelTable,
        request: &Request,
        masks: Option<Masks>,
        shortest: bool,
        at: Situation,
        paths: &mut dyn Paths,
    ) -> Option<Pending> {
        self.suspended = false;
        self.moving = masks.is_some() && at.enabled;
        if !self.moving {
            return None;
        }
        self.outdated |= at.outdated;
        self.working = *request;
        let mut request = *request;
        let mut patrol = PatrolState::default();
        self.path_settings(&mut request, &patrol);
        if self.masks != masks {
            self.masks = masks;
            self.outdated = true;
        }
        self.shortest = shortest;
        if self.outdated {
            self.restart(paths);
        }
        self.pipeline(table, at, paths, &mut patrol)
    }

    /// Another creature's walk of a frame of `dt` seconds along its detail
    /// path at speed `speed` (6.1; monster-movement.md 6: its own speed),
    /// `body` whether it has a body: what the walk asks of the body, and
    /// the speed after it (0 once the path's last point is reached).
    pub fn walk_at(&mut self, dt: f32, position: [f32; 3], speed: f32, body: bool) -> (Walk, f32) {
        self.speed = speed;
        let walk = self.walk(dt, position, body);
        (walk, self.speed)
    }

    /// The extrapolate callback's answer (character-paths.md 6.4 state 6)
    /// for [`Pending::Extrapolate`].
    pub fn answer_extrapolate(&mut self, on: bool) {
        self.extrapolate = Some(on);
    }

    /// 3.3.
    fn path_settings(&mut self, request: &mut Request, patrol: &PatrolState) {
        if matches!(self.working.path_type, GAME_PATH | PATROL_PATH) {
            request.desired_position = None;
            self.working.desired_position = None;
        }
        let path_type = self.working.path_type;
        let destination = Destination {
            vertex: self.working.dest_level_vertex,
            desired_position: self.working.desired_position,
            desired_direction: self.working.desired_direction,
            path_type,
            game_vertex: self.working.dest_game_vertex,
            patrol: (path_type == PATROL_PATH)
                .then(|| patrol.name.clone())
                .flatten(),
        };
        if self.destination.as_ref() != Some(&destination) {
            self.destination = Some(destination);
            self.outdated = true;
        }
    }

    /// A path marked to be rebuilt restarts the pipeline (4): the state
    /// reset by path type, and for the level path type the destination
    /// made accessible (character-paths.md 6).
    fn restart(&mut self, paths: &mut dyn Paths) {
        self.state = match self.working.path_type {
            GAME_PATH => STATE_GAME_DESTINATION,
            LEVEL_PATH => STATE_SEARCH,
            PATROL_PATH => STATE_PATROL_POINT,
            _ => STATE_NONE,
        };
        self.detail = None;
        self.target = None;
        self.game_path = None;
        self.reached = None;
        self.extrapolate = None;
        if self.state == STATE_SEARCH {
            self.target = self.reset_target(paths);
        }
        self.outdated = false;
    }

    /// The destination and the detail path's end (3.3), made accessible
    /// (character-paths.md 6.1).
    fn reset_target(&self, paths: &mut dyn Paths) -> Option<(u32, [f32; 3])> {
        let (vertex, end) = match self.working.desired_position {
            Some(p) => (paths.level_vertex_of(p)?, p),
            None => {
                let v = self.working.dest_level_vertex?;
                (v, paths.vertex_position(v)?)
            }
        };
        paths.accessible_destination(vertex, end)
    }

    /// The pipeline of the path type (4; character-paths.md 6.1, 6.2,
    /// 6.4): a search stops at state 5 until the next update, which builds
    /// the detail path (done at once, not deferred). It stops for a
    /// callback or a fatal error.
    fn pipeline(
        &mut self,
        table: &TravelTable,
        at: Situation,
        paths: &mut dyn Paths,
        patrol: &mut PatrolState,
    ) -> Option<Pending> {
        let path_type = self.working.path_type;
        loop {
            match self.state {
                STATE_GAME_DESTINATION => {
                    self.game_path = None;
                    self.working.dest_game_vertex?;
                    self.state = STATE_GAME_SEARCH;
                }
                STATE_GAME_SEARCH => {
                    let goal = self.working.dest_game_vertex?;
                    match paths.game_path(goal) {
                        Err(message) => return Some(Pending::Fatal(message)),
                        Ok(None) => return None,
                        Ok(Some(path)) => {
                            self.game_path = Some((path, 0));
                            self.state = STATE_GAME_NEXT;
                        }
                    }
                }
                STATE_GAME_NEXT => {
                    let (path, at_vertex) = self.game_path.as_mut()?;
                    // TODO(#1872): the first vertex taken is the one after
                    // the stalker's own; with none next the path is done.
                    let Some(&next) = path.get(*at_vertex + 1) else {
                        self.state = STATE_COMPLETED;
                        return None;
                    };
                    *at_vertex += 1;
                    let vertex = paths.game_vertex(next)?;
                    if !vertex.on_level {
                        // TODO(#1872): the request to the simulation object
                        // to move to the other level.
                        self.state = STATE_OTHER_LEVEL;
                        return None;
                    }
                    let k = vertex.level_vertex;
                    let end = paths.vertex_position(k)?;
                    self.target = paths.accessible_destination(k, end);
                    self.state = STATE_SEARCH;
                }
                STATE_PATROL_POINT => {
                    if let Some(pending) = self.patrol_point(at, paths, patrol) {
                        return Some(pending);
                    }
                    if self.state == STATE_PATROL_POINT {
                        return None;
                    }
                }
                STATE_SEARCH => {
                    let (goal, _) = self.target?;
                    self.level_path = paths.level_path(at.level_vertex, goal);
                    if self.level_path.is_some() {
                        self.state = STATE_TAKE;
                    }
                    return None;
                }
                STATE_TAKE => self.state = STATE_BUILD,
                STATE_BUILD => {
                    let extrapolate = match path_type {
                        GAME_PATH => true,
                        PATROL_PATH => match (patrol.current(), self.extrapolate.take()) {
                            (None, _) => true,
                            (Some(_), Some(on)) => on,
                            (Some(i), None) => return Some(Pending::Extrapolate(i)),
                        },
                        _ => false,
                    };
                    let length = extrapolate.then_some(at.extrapolate_length);
                    let built = self.build(table, at, paths, length);
                    self.state = if built { STATE_FOLLOW } else { STATE_SEARCH };
                    if !built {
                        return None;
                    }
                }
                STATE_FOLLOW => {
                    if !self.detail.as_ref().is_some_and(DetailPath::finished) {
                        return None;
                    }
                    match path_type {
                        // character-paths.md 6.4: the point is reached.
                        PATROL_PATH => {
                            self.state = STATE_PATROL_POINT;
                            if let Some(i) = patrol.current() {
                                self.reached = Some(i);
                                return Some(Pending::InPoint(i));
                            }
                        }
                        // 6.2: the level stretch is done.
                        GAME_PATH => self.state = STATE_GAME_NEXT,
                        _ => {
                            self.state = STATE_COMPLETED;
                            return None;
                        }
                    }
                }
                _ => return None,
            }
        }
    }

    /// The patrol path type's state 3 (character-paths.md 6.4, 6.5): after
    /// a reached point's callback, the next point; on a path not under
    /// way, the start point; then the current point's level vertex and
    /// position become the destination (state 4), or with none left the
    /// path is finished (state 8). The state stays 3 while the choice is
    /// pending.
    fn patrol_point(
        &mut self,
        at: Situation,
        paths: &mut dyn Paths,
        patrol: &mut PatrolState,
    ) -> Option<Pending> {
        let name = patrol.name.clone()?;
        let path = paths.patrol_path(&name)?;
        if let Some(reached) = self.reached.take()
            && patrol.under_way()
            && patrol.current() == Some(reached)
        {
            patrol::advance(patrol, &path, reached, paths);
        }
        if !patrol.under_way() {
            let start = match patrol::start_point(patrol, &path, at.position, paths) {
                patrol::Start::Point(i) => i,
                patrol::Start::None => {
                    let (who, texts) = paths.report();
                    let labels = [
                        "DEFAULT OUT RESTRICTIONS :",
                        "DEFAULT IN RESTRICTIONS  :",
                        "OUT RESTRICTIONS         :",
                        "IN RESTRICTIONS          :",
                    ];
                    // TODO(#1871): the separator between label and text.
                    for (label, text) in labels.iter().zip(texts) {
                        paths.log(format!("{label}{text}"));
                    }
                    let path_name = String::from_utf8_lossy(&name);
                    return Some(Pending::Fatal(format!(
                        "any vertex in patrol path [{path_name}] in inaccessible for object [{who}]"
                    )));
                }
                patrol::Start::Unestablished => return None,
            };
            patrol.current = start as i32;
            patrol.outdated = false;
            patrol.finished = false;
            let point = &path.points[start as usize];
            if patrol::at_point(at.position, point.position) {
                self.reached = Some(start);
                return Some(Pending::InPoint(start));
            }
        }
        if patrol.finished {
            self.state = STATE_COMPLETED;
            return None;
        }
        let point = path.points.get(patrol.current()? as usize)?;
        if point.level_vertex >= paths.vertex_count() {
            let (who, _) = paths.report();
            let path_name = String::from_utf8_lossy(&name);
            return Some(Pending::Fatal(format!(
                "patrol path[{path_name}], point on path [{}],object [{who}]",
                point.name
            )));
        }
        self.target = paths.accessible_destination(point.level_vertex, point.position);
        self.state = STATE_SEARCH;
        None
    }

    /// 4 step 2, 5: the detail path from the stalker's position and body
    /// heading to the end position, extrapolated by `extrapolate` metres
    /// when given (5.4).
    fn build(
        &mut self,
        table: &TravelTable,
        at: Situation,
        paths: &mut dyn Paths,
        extrapolate: Option<f32>,
    ) -> bool {
        let (Some((_, end)), Some(level_path), Some(masks)) =
            (self.target, self.level_path.as_ref(), self.masks)
        else {
            return false;
        };
        let (candidates, fastest) = table.candidates(masks);
        let h = self.body.heading;
        let build = detail_path::Build {
            start: at.position,
            start_direction: [h.sin(), h.cos()],
            end,
            end_direction: self.working.desired_direction.map(|d| [d[0], d[2]]),
            level_path: level_path.clone(),
            candidates,
            fastest,
            shortest: self.shortest,
        };
        let Some(points) = paths.detail_path(&build) else {
            paths.log(format!(
                "! Can't build the detail path from [{}][{}][{}] to [{}][{}][{}]",
                at.position[0], at.position[1], at.position[2], end[0], end[1], end[2]
            ));
            self.detail = None;
            return false;
        };
        // 3.4: the remembered index stays; the new path's point with it is
        // not new.
        let mut detail = DetailPath::new(points);
        if let Some(length) = extrapolate {
            extend(&mut detail, length);
        }
        self.detail = Some(detail);
        true
    }

    /// 3.4: the current states, speed and turn rates.
    fn current_states(&mut self, config: &MovementConfig) {
        // The remembered index is forgotten once the current point is
        // another one, or there is none.
        let current = self
            .detail
            .as_ref()
            .filter(|d| !d.points.is_empty())
            .map(|d| d.current);
        if current.is_none() || current != self.remembered_point {
            self.remembered_point = None;
        }
        self.torso_rule = true;
        let free = self.working.mental_state == FREE;
        let following = self.working.movement_type != STAND
            && self.state == STATE_FOLLOW
            && self.detail.as_ref().is_some_and(|d| !d.finished());
        // In free the rule is off only in the cases below, which set the
        // head rate themselves.
        let head_rate = || {
            if free {
                FREE_HEAD_RATE
            } else {
                ALERT_HEAD_RATE
            }
        };
        let detail = match (following, self.detail.as_ref()) {
            (true, Some(d)) => d,
            _ => {
                self.speed = 0.0;
                self.body_turn_rate = if self.working.mental_state == DANGER {
                    STILL_DANGER_BODY_RATE
                } else {
                    STILL_BODY_RATE
                };
                self.head_turn_rate = head_rate();
                self.current = CurrentStates {
                    body_state: self.working.body_state,
                    movement_type: STAND,
                    mental_state: self.working.mental_state,
                };
                return;
            }
        };
        let table = &config.table;
        let c = detail.current;
        let last = detail.end();
        let own = detail.points[c].entry;
        let next = detail.points.get(c + 1).map(|p| p.entry);
        let segment = detail.segment_heading().unwrap_or(self.body.heading);
        let mut entry = own;
        let mut stop_to_turn = false;
        let mut head_rate_override = None;
        if own.speed == 0.0 {
            let mut keep = false;
            if free {
                self.body.target_heading = segment;
                self.head.target_heading = segment;
                self.torso_rule = false;
                head_rate_override = Some(own.body_turn_rate);
                let aligned = normalised(self.body.heading - segment).abs() <= HEADING_EPSILON;
                keep = !aligned && self.remembered_point != Some(c);
            }
            if !keep {
                // Remembered whether or not a next point exists; on the
                // last point its own entry stays.
                self.remembered_point = Some(c);
                if c < last {
                    entry = next.unwrap_or(own);
                }
            }
        } else if self.working.mental_state == PANIC {
            if normalised(self.body.heading - segment).abs() > SEGMENT_SLACK {
                let code = (own.code & !CODE_PANIC) | CODE_DANGER;
                entry = table.entry(code).unwrap_or(own);
            }
        } else if free && normalised(self.body.heading - segment).abs() > SEGMENT_SLACK {
            stop_to_turn = true;
            self.body.target_heading = segment;
            self.head.target_heading = segment;
            self.torso_rule = false;
        }
        self.current = CurrentStates::of(entry.code);
        if stop_to_turn {
            self.speed = 0.0;
            self.body_turn_rate = STOP_TO_TURN_RATE;
            head_rate_override = Some(STOP_TO_TURN_RATE);
        } else {
            self.speed = entry.speed;
            self.body_turn_rate = entry.body_turn_rate;
        }
        self.head_turn_rate = head_rate_override.unwrap_or_else(head_rate);
    }

    /// 3.5.
    fn run_test(&mut self, position: [f32; 3]) {
        if self.current.movement_type != RUN || self.current.mental_state != DANGER {
            return;
        }
        let Some(d) = self.detail.as_ref().filter(|d| !d.finished()) else {
            return;
        };
        let c = d.current;
        if c + 2 >= d.points.len() {
            return;
        }
        let p = |i: usize| d.points[i].position;
        let direction = |a: [f32; 3], b: [f32; 3]| {
            let v = sub(b, a);
            let l = length_of(v);
            (l, [v[0] / l, v[1] / l, v[2] / l])
        };
        let (l, reference) = direction(p(c), p(c + 1));
        let reference = if l < SHORT {
            [0.0, 0.0, 1.0]
        } else {
            reference
        };
        let mut sum = distance(position, p(c + 1));
        for i in c + 1..d.points.len() - 1 {
            if sum >= RUN_LOOK_AHEAD {
                break;
            }
            let (l, dir) = direction(p(i), p(i + 1));
            if l >= SHORT {
                let cos = (0..3).map(|k| reference[k] * dir[k]).sum::<f32>();
                if cos.clamp(-1.0, 1.0).acos() > RUN_TURN {
                    self.current.movement_type = WALK;
                    return;
                }
            }
            sum += l;
        }
    }

    /// The sight update (6.6 step 2): while the standing torso rule is on,
    /// the rule (6.3), then the sight's targets (6.2). Flag *A* of the
    /// running sight is taken for the bones (6.5) either way.
    fn sight_update(&mut self, config: &MovementConfig, sight: Option<Sight>) {
        self.sight_a = sight.map(|s| s.a);
        if !self.torso_rule {
            return;
        }
        self.torso(config.max_left_torso_angle, config.max_right_torso_angle);
        self.sight_targets(sight);
    }

    /// 6.2: the head target from the sight, a path-direction sight's body
    /// target too. Types other than current direction, path direction and
    /// direction keep the head target (TODO(#1525)).
    fn sight_targets(&mut self, sight: Option<Sight>) {
        let mut path_direction = false;
        match sight.map(|s| (s.sight_type, s.vector)) {
            Some((SIGHT_CURRENT_DIRECTION, _)) => {
                self.head.target_heading = self.head.heading;
                self.head.target_pitch = self.head.pitch;
            }
            Some((SIGHT_PATH_DIRECTION, _)) => {
                let segment = self.detail.as_ref().and_then(DetailPath::segment_heading);
                let h = segment
                    .or(self.last_move_heading)
                    .unwrap_or(self.head.heading);
                let p = if segment.is_some() || self.last_move_heading.is_some() {
                    0.0
                } else {
                    self.head.pitch
                };
                self.head.target_heading = h;
                self.head.target_pitch = p;
                path_direction = true;
            }
            Some((SIGHT_DIRECTION, Some(v))) => {
                self.head.target_heading = heading(v[0], v[2]);
                self.head.target_pitch = pitch(v);
            }
            _ => {}
        }
        if path_direction {
            self.body.target_heading = self.head.target_heading;
        }
    }

    /// 6.3, with the torso limits `left` and `right`, on the reported
    /// speed (6.1).
    fn torso(&mut self, left: f32, right: f32) {
        if self.reported_speed >= STILL_SPEED {
            self.turning = false;
            return;
        }
        if !self.turning {
            let limit = if (self.body.heading - self.head.heading).sin() > 0.0 {
                right
            } else {
                left
            };
            if normalised(self.head.heading - self.body.heading).abs() <= limit {
                self.body.target_heading = self.body.heading;
            } else {
                self.turning = true;
                self.body.target_heading = self.head.heading;
            }
        } else if normalised(self.body.heading - self.head.target_heading).abs() <= HEADING_EPSILON
        {
            self.turning = false;
            self.body.target_heading = self.body.heading;
        } else {
            self.body.target_heading = self.head.target_heading;
        }
    }

    /// The frame update of a living stalker (6.6), `dt` seconds after the
    /// previous one: the walking step along the detail path from
    /// `position` (6.1; none with movement disabled, `enabled` false), the
    /// sight update with the running sight `sight` (6.3, 6.2), then the
    /// turning of body and head (6.4). What the walk asks of the stalker's
    /// body (character-bodies.md 3.2, 3.6), `body` whether it has one.
    pub fn frame(
        &mut self,
        config: &MovementConfig,
        dt: f32,
        position: [f32; 3],
        enabled: bool,
        body: bool,
        sight: Option<Sight>,
    ) -> Walk {
        let walk = if enabled {
            self.walk(dt, position, body)
        } else {
            Walk::Stand
        };
        // 6.1 step 4 and its last paragraph; character-bodies.md 3.2
        // items 1, 2 and 7.
        match walk {
            Walk::Skip => {}
            Walk::Stand | Walk::Put(_) | Walk::Move { stop: true, .. } => {
                self.reported_speed = 0.0;
            }
            Walk::Move { speed, .. } => self.reported_speed = speed,
        }
        self.sight_update(config, sight);
        self.turn(dt);
        walk
    }

    /// Where the detail path leads its body's drive (character-bodies.md
    /// 3.4, 3.6), up to its last point before the extension (TODO(#1870)):
    /// none without path points.
    pub fn aim(&self) -> Option<Aim> {
        let d = self.detail.as_ref().filter(|d| !d.points.is_empty())?;
        let end = d.end();
        Some(Aim {
            points: d.points[..=end].iter().map(|p| p.position).collect(),
            current: d.current.min(end),
        })
    }

    /// The detail path's current point becomes `current`, as a body's drive
    /// found it (character-bodies.md 3.4).
    pub fn set_current(&mut self, current: usize) {
        if let Some(d) = self.detail.as_mut().filter(|d| current <= d.end()) {
            d.current = current;
        }
    }

    /// 6.1; character-bodies.md 3.2 items 1 – 3, `body` whether the stalker
    /// has one.
    fn walk(&mut self, dt: f32, position: [f32; 3], body: bool) -> Walk {
        if self.speed == 0.0 || self.state != STATE_FOLLOW {
            return Walk::Stand;
        }
        let v = self.speed;
        let Some(d) = self.detail.as_mut().filter(|d| !d.finished()) else {
            return Walk::Stand;
        };
        if !body || dt < MIN_DT {
            return Walk::Skip;
        }
        let p = |d: &DetailPath, i: usize| d.points[i].position;
        // 1. The walk ends at the last point before the extension
        // (TODO(#1870)).
        let end = d.end();
        while d.current < end {
            let c = d.current;
            let here = distance(position, p(d, c));
            if here > distance(p(d, c), p(d, c + 1)) && here > distance(position, p(d, c + 1)) {
                d.current += 1;
            } else {
                break;
            }
        }
        // 2.
        let mut at = position;
        let mut rest = v * dt;
        let mut hop = (at, at);
        while d.current < end {
            let target = p(d, d.current + 1);
            hop = (at, target);
            let length = distance(at, target);
            if rest < length {
                break;
            }
            at = target;
            rest -= length;
            d.current += 1;
        }
        let (from, to) = hop;
        let hop_length = distance(from, to);
        if hop_length < SHORT {
            d.current = end;
            self.speed = 0.0;
            // character-bodies.md 3.2 item 2: put there, its body left.
            return if at != position {
                Walk::Put(at)
            } else {
                Walk::Stand
            };
        }
        // character-bodies.md 3.2 item 3: the query centre.
        let centre = at;
        // 3: toward the next point, or past the last along the hop.
        let toward = if d.finished() {
            sub(to, from)
        } else {
            sub(p(d, d.current + 1), at)
        };
        let l = length_of(toward);
        let mut velocity = [0.0; 3];
        if l > 0.0 {
            let mut u = [toward[0] / l, toward[1] / l, toward[2] / l];
            if u[1] > STEEP || u[1] < -STEEP {
                u[1] = if u[1] > 0.0 {
                    STEEP_LIMITED
                } else {
                    -STEEP_LIMITED
                };
                let n = length_of(u);
                u = [u[0] / n, u[1] / n, u[2] / n];
            }
            at = [
                at[0] + u[0] * rest,
                at[1] + u[1] * rest,
                at[2] + u[2] * rest,
            ];
            self.last_move_heading = Some(heading(u[0], u[2]));
            velocity = [u[0] * v, u[1] * v, u[2] * v];
        }
        // The last point reached: the stop comes in the same frame (6.1
        // step 2), the body's velocity zeroed too.
        let stop = d.finished();
        if stop {
            self.speed = 0.0;
        }
        Walk::Move {
            centre,
            target: at,
            velocity,
            speed: v,
            stop,
        }
    }

    /// 6.4.
    fn turn(&mut self, dt: f32) {
        let a = normalised(self.body.target_heading - self.body.heading);
        let b = normalised(self.head.heading - self.body.heading);
        if a * b < 0.0 && a.abs() + b.abs() > OPPOSITE_SUM {
            self.body.target_heading = self.head.heading;
        }
        let step = |current: f32, target: f32, rate: f32| {
            let d = normalised(target - current);
            let reach = rate * dt;
            if d.abs() <= reach {
                target
            } else {
                normalised(current + reach.copysign(d))
            }
        };
        let (body, head) = (self.body_turn_rate, self.head_turn_rate);
        self.body.heading = step(self.body.heading, self.body.target_heading, body);
        self.body.pitch = step(self.body.pitch, self.body.target_pitch, body);
        self.head.heading = step(self.head.heading, self.head.target_heading, head);
        self.head.pitch = step(self.head.pitch, self.head.target_pitch, head);
    }

    /// Its state recorded at server time `time` ms (6.5: at each update):
    /// the head pitch.
    pub fn record(&mut self, time: u32) {
        if self.records.len() == MAX_RECORDS {
            self.records.pop_front();
        }
        self.records.push_back((time, self.head.pitch));
    }

    /// The recorded pitch taken in the client update at server time `now`
    /// ms (6.5): at `now` less 50 ms, from the records.
    pub fn take_recorded_pitch(&mut self, now: u32) {
        let t = i64::from(now) - RECORD_LAG;
        let time = |r: &(u32, f32)| i64::from(r.0);
        let Some(newest) = self.records.back() else {
            return;
        };
        if time(newest) < t || self.records.len() == 1 {
            self.recorded_pitch = newest.1;
        } else {
            let enclosing = (0..self.records.len() - 1).rev().find(|&i| {
                let (a, b) = (&self.records[i], &self.records[i + 1]);
                time(a) <= t && t <= time(b)
            });
            if let Some(i) = enclosing {
                let (a, b) = (self.records[i], self.records[i + 1]);
                let span = time(&b) - time(&a);
                let fraction = if span == 0 {
                    1.0
                } else {
                    (t - time(&a)) as f32 / span as f32
                };
                let mut d = b.1 - a.1;
                if d > PI {
                    d -= TAU;
                } else if d < -PI {
                    d += TAU;
                }
                self.recorded_pitch = a.1 + fraction * d;
            }
        }
        // The server time only grows: the records before the newest at or
        // before `t` are not read again.
        if let Some(k) = self.records.iter().rposition(|r| time(r) <= t) {
            self.records.drain(..k);
        }
    }

    /// The angles (*u*, *v*) of the bone named by `bone_head`, then of
    /// those named by `bone_shoulder` and `bone_spin` (each), for
    /// [`turn_bone`] (6.5): from Δ, the head's heading plus the extra
    /// heading of `extra` less the body's, and *p*, the recorded pitch
    /// plus the extra pitch, shared by flag *A* of the running sight;
    /// `extra` the stalker's aiming (its shot effect's, stalker-weapons.md
    /// 4.5, [`crate::stalker_weapons::bone_turning`]).
    pub fn bone_angles(&self, extra: (f32, f32)) -> [(f32, f32); 2] {
        let delta = normalised(self.head.heading + extra.0 - self.body.heading);
        let p = normalised(self.recorded_pitch + extra.1);
        let (head, others) = if self.sight_a == Some(false) {
            ((0.5, 1.0), (0.25, 0.0))
        } else {
            ((0.0, 0.0), (0.5, 0.5))
        };
        let angles = |(h, s): (f32, f32)| (normalised(-delta * h), normalised(-p * s));
        [angles(head), angles(others)]
    }
}

/// A bone's current matrix *T* (model space, row vectors) turned by the
/// heading angle `u` and the pitch angle `v` (6.5): rows 0 – 2 become
/// (rows 0 – 2 of *T*) · *X*(*v*) · *Y*(*u*), row 3 is kept and column 3
/// is (0, 0, 0, 1).
pub fn turn_bone(t: &mut [[f32; 4]; 4], u: f32, v: f32) {
    let (su, cu) = u.sin_cos();
    let (sv, cv) = v.sin_cos();
    let r = [
        [cu, 0.0, su],
        [sv * su, cv, -sv * cu],
        [-cv * su, sv, cv * cu],
    ];
    for row in &mut t[..3] {
        let x = [row[0], row[1], row[2]];
        for (c, value) in row[..3].iter_mut().enumerate() {
            *value = (0..3).map(|k| x[k] * r[k][c]).sum();
        }
        row[3] = 0.0;
    }
    t[3][3] = 1.0;
}
