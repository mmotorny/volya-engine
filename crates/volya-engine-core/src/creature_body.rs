// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The body of a living stalker or monster (docs/behavior/character-bodies.md,
//! cited by section): its configuration (1), its making (2.1) and how it
//! moves a walking creature (3): placed where the walk leads when nothing is
//! near, else a try of the move as sub-moves of the body alone, else driven
//! along the path by the common step of character bodies
//! (docs/behavior/player-movement.md 6.1 – 6.3 on
//! [`crate::collision::body::PlayerBody`], the solver every character body
//! shares). The drive sets the step's inputs; the physics world steps the
//! body ([`CreatureBody::world_step`]), its contacts with the player and
//! the movable bodies (4) made by its stand-in there
//! ([`crate::physics::ode::character`]), whose reaction comes back
//! ([`CreatureBody::react`]).
//!
//! What it needs of the other objects comes through [`Surroundings`]; what
//! the creature's movement keeps across its bodies, [`CreatureMovement`].
//! Left to others: the telekinesis query (5, TODO(#1717)), what a push and
//! the kept impact cause (3.5 TODO(#990), 3.4 TODO(#1512)).

#[cfg(test)]
mod tests;

use std::io;

use crate::collision::CollisionWorld;
use crate::collision::body::{
    BodyConfig, PlayerBody, Reaction, STEP, Shapes, StepInput, WorldStep, drive_direction,
    side_force_coefficient, step_assisted_drive,
};
use crate::collision::geometry::{Vec3, add, cross, dot, length, normalize, scale, sub};
use crate::config::{Section, value};
use crate::movement::{DOWN_FORCE, DRIVE, DRIVE_STEEP, FORCE_LIMIT, GRAVITY, speed_cap_and_drag};
use crate::physics::collision_damage::CrashValues;
use crate::physics::ode::character::{
    SPACING_ACTOR, SPACING_MEDIUM_MONSTER, SPACING_NONE, SPACING_STALKER, Spacing,
};
use crate::stalker_movement::Aim;

/// The objects gathered within this distance of the query centre, m;
/// [`ACTIVE_GATHER_RADIUS`] while the body is active or a push is pending
/// (3.2 item 3).
pub const GATHER_RADIUS: f32 = 2.0;
pub const ACTIVE_GATHER_RADIUS: f32 = 2.5;
/// The try's most sub-moves (3.3).
pub const MAX_SUB_MOVES: u32 = 15;
/// A distance, frame time or speed "practically 0" (3.3, 3.4).
pub const NEGLIGIBLE: f32 = 1e-7;
/// A pending push's speed factor and the drive speed's weight in it (3.5).
pub const PUSH_SPEED_FACTOR: f32 = 0.1;
pub const PUSH_DRIVE_WEIGHT: f32 = 10.0;
/// The direction by kind's limits (3.4): a tangent's horizontal length
/// taken as it is, and the least length of a vector made unit.
const TANGENT_LENGTH: f32 = 0.1;
const SHORT: f32 = 1e-5;

/// The tokens of `actor_restrictor` (1.1).
const SPACING_TOKENS: [(&str, u8); 4] = [
    ("actor", SPACING_ACTOR),
    ("medium_monster", SPACING_MEDIUM_MONSTER),
    ("stalker", SPACING_STALKER),
    ("none", SPACING_NONE),
];

/// A creature section's body configuration (1.1).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureConfig {
    /// `ph_box0_center`, `ph_box0_size`, then box 1's.
    pub boxes: [(Vec3, Vec3); 2],
    pub mass: f32,
    /// The crash speeds and `ph_collision_damage_factor` (PH-12's).
    pub crash: CrashValues,
    /// The spacing type `actor_restrictor` sets, when the key exists;
    /// otherwise the kind's (0 for stalkers, 3 for monsters).
    pub spacing: Option<u8>,
    /// `material`: a game material's name, matched without regard to case
    /// ([`CreatureConfig::material_index`]).
    pub material: String,
}

impl CreatureConfig {
    /// 1.1: every key but `actor_restrictor` and the damage factor is
    /// required (a missing one an error here: the spec gives no message);
    /// a damage factor above 1 is fatal. An `actor_restrictor` value that is
    /// none of the four tokens is an error (our choice: the spec lists no
    /// other).
    pub fn read(section: Section<'_>) -> io::Result<Self> {
        let get = |key: &str| {
            section.get(key).flatten().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("[{}] has no {key}", section.name()),
                )
            })
        };
        let vector = |key: &str| get(key).map(value::floats::<3>);
        let crash = CrashValues::read(section)?;
        let spacing = match section.get("actor_restrictor") {
            None => None,
            Some(v) => Some(
                value::token(v.unwrap_or(""), &SPACING_TOKENS).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("[{}] actor_restrictor {v:?}", section.name()),
                    )
                })?,
            ),
        };
        Ok(Self {
            boxes: [
                (vector("ph_box0_center")?, vector("ph_box0_size")?),
                (vector("ph_box1_center")?, vector("ph_box1_size")?),
            ],
            mass: value::float(get("ph_mass")?),
            crash,
            spacing,
            material: get("material")?.to_string(),
        })
    }

    /// The shapes of the box the body is made with: box 0 (2.1).
    pub fn shapes(&self) -> Shapes {
        Shapes::of(self.boxes[0].1)
    }

    /// Its body's spacing when its section is loaded (1.1;
    /// player-body-contacts.md 3.5): `actor_restrictor`'s type, else the
    /// kind's (0 for a `stalker`, 3 for a monster); its body radius; its
    /// setting, off for a stalker's body.
    pub fn spacing(&self, stalker: bool) -> Spacing {
        let kind = self.spacing.unwrap_or(if stalker {
            SPACING_STALKER
        } else {
            SPACING_NONE
        });
        Spacing {
            kind,
            requested: kind,
            radius: self.shapes().r,
            setting: !stalker,
        }
    }

    /// The index of its `material` among the game materials `names`,
    /// without regard to case (1.1); an unknown name is an error (the spec
    /// gives no other outcome).
    pub fn material_index<'a>(&self, names: impl IntoIterator<Item = &'a str>) -> io::Result<u32> {
        let found = names
            .into_iter()
            .position(|n| n.eq_ignore_ascii_case(&self.material));
        found.map(|i| i as u32).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("no game material {}", self.material),
            )
        })
    }
}

/// What the walking step needs of the other objects (3.2, 3.3).
pub trait Surroundings {
    /// The nearest-object query: whether any object other than the creature
    /// is gathered within `radius` of `centre` (3.2).
    fn any_near(&mut self, centre: Vec3, radius: f32) -> bool;
    /// Whether a collision pass of the body alone, placed as `step` has it
    /// (its centre and velocity, its rules), would join another body to it
    /// (3.3; physics-contacts.md 1.1, the collision filter and the
    /// callbacks deciding which contacts are made).
    fn joins(&mut self, step: WorldStep) -> bool;
}

/// The try's sub-moves over distance `l` for body radius `r` (3.3): `count`
/// of length `length`, then a last one of `last`, always tried.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubMoves {
    pub count: u32,
    pub length: f32,
    pub last: f32,
}

pub fn sub_moves(l: f32, r: f32) -> SubMoves {
    let n = (l / r).floor() as u32;
    let (count, length) = if n > MAX_SUB_MOVES {
        (MAX_SUB_MOVES, l / MAX_SUB_MOVES as f32)
    } else {
        (n, r)
    };
    SubMoves {
        count,
        length,
        last: (l - count as f32 * length).max(0.0),
    }
}

/// `v` without its vertical part, made unit; zero when nothing is left.
fn horizontal(v: Vec3) -> Vec3 {
    normalize([v[0], 0.0, v[2]]).unwrap_or([0.0; 3])
}

fn horizontal_length(v: Vec3) -> f32 {
    v[0].hypot(v[2])
}

/// Where a travel point lies on the path (3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TravelKind {
    /// Inside a segment.
    Segment,
    /// At a point.
    Point,
}

/// The travel-point search's result (3.4): the point, its index, its kind
/// and the path direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TravelPoint {
    pub point: Vec3,
    pub index: usize,
    pub kind: TravelKind,
    pub direction: Vec3,
}

/// The travel-point search's state: the best candidate so far and the last
/// segment examined.
struct Search<'a> {
    q: Vec3,
    points: &'a [Vec3],
    reach: f32,
    best: f32,
    found: Option<TravelPoint>,
    last_t: Vec3,
}

impl Search<'_> {
    fn candidate(&mut self, point: Vec3, index: usize, kind: TravelKind, t: Vec3) {
        let d = length(sub(self.q, point));
        if d < self.best {
            self.best = d;
            self.found = Some(TravelPoint {
                point,
                index,
                kind,
                direction: t,
            });
        }
    }

    /// A fallback travel point: the best distance becomes its distance
    /// from `q`.
    fn fallback(&mut self, index: usize) {
        self.best = length(sub(self.q, self.points[index]));
        self.found = Some(TravelPoint {
            point: self.points[index],
            index,
            kind: TravelKind::Point,
            direction: self.last_t,
        });
    }

    fn far(&self, p: Vec3) -> bool {
        length(sub(self.q, p)) > self.reach
    }

    /// The upward search from point `from`, stopping when a point is past
    /// the reach if `stop`; whether it ran to its end.
    fn upward(&mut self, from: usize, stop: bool) -> bool {
        let (q, n) = (self.q, self.points.len());
        let mut passed = true;
        let mut i = from;
        while i + 1 < n {
            let (a, b) = (self.points[i], self.points[i + 1]);
            let t = normalize(sub(b, a)).unwrap_or([0.0; 3]);
            self.last_t = t;
            let s = dot(sub(q, a), t);
            let e = dot(sub(q, b), t);
            let check = if s >= 0.0 && e >= 0.0 {
                passed = true;
                b
            } else if s >= 0.0 {
                let f = add(a, scale(t, s));
                self.candidate(f, i, TravelKind::Segment, t);
                f
            } else {
                if passed {
                    self.candidate(a, i, TravelKind::Point, t);
                }
                passed = false;
                a
            };
            if stop && self.far(check) {
                return false;
            }
            i += 1;
        }
        true
    }

    /// The downward search from point `from`; whether it ended at point 1.
    fn downward(&mut self, from: usize) -> bool {
        let q = self.q;
        let mut passed = true;
        let mut i = from;
        while i > 1 {
            let (a, b) = (self.points[i - 1], self.points[i]);
            let t = normalize(sub(b, a)).unwrap_or([0.0; 3]);
            self.last_t = t;
            let s = dot(sub(q, b), t);
            let e = dot(sub(q, a), t);
            let check = if s <= 0.0 && e <= 0.0 {
                passed = true;
                a
            } else if s <= 0.0 {
                let f = add(b, scale(t, s));
                self.candidate(f, i - 1, TravelKind::Segment, t);
                f
            } else {
                if passed {
                    self.candidate(b, i, TravelKind::Point, t);
                }
                passed = false;
                b
            };
            if self.far(check) {
                return false;
            }
            i -= 1;
        }
        i == 1
    }
}

/// 3.4's travel-point search from the feet `q` along `points` (at least
/// one), `kept` the kept index and `reach` the reach `D`.
pub fn travel_point(q: Vec3, points: &[Vec3], kept: usize, reach: f32) -> TravelPoint {
    let n = points.len();
    let mut s = Search {
        q,
        points,
        reach,
        best: f32::INFINITY,
        found: None,
        last_t: [0.0, 0.0, 1.0],
    };
    if kept < n {
        if s.upward(kept, true) && s.best == f32::INFINITY {
            s.fallback(n - 1);
        }
        if s.downward(kept) && s.best == f32::INFINITY {
            s.fallback(1);
        }
    }
    if s.best > reach {
        s.upward(0, false);
        if s.best == f32::INFINITY {
            s.fallback(n - 1);
        }
    }
    s.found
        .expect("the whole path's search ends with a travel point")
}

/// 3.4's direction by kind toward `travel` from the feet `q`, `points` the
/// path's and `r` the body radius (made horizontal and unit by the drive).
pub fn direction_by_kind(q: Vec3, travel: &TravelPoint, points: &[Vec3], r: f32) -> Vec3 {
    let last = points.len() - 1;
    // The tangent.
    let (mut v, mut i) = (travel.direction, travel.index);
    let tangent = loop {
        let h = horizontal_length(v);
        if h >= TANGENT_LENGTH {
            break v;
        } else if h >= SHORT {
            break [v[0] / h, 0.0, v[2] / h];
        } else if i >= last {
            break v;
        }
        v = normalize(sub(points[i + 1], points[i])).unwrap_or([0.0; 3]);
        i += 1;
    };
    let w = sub(travel.point, q);
    let l = length(w);
    if l < SHORT {
        return tangent;
    }
    let w_unit = scale(w, 1.0 / l);
    let k = if l > r { 0.5 } else { 0.5 * l };
    let toward = |m: Vec3| normalize(add(m, scale(w_unit, k))).unwrap_or([0.0; 3]);
    match travel.kind {
        TravelKind::Segment => toward(tangent),
        TravelKind::Point if travel.index == last => w_unit,
        TravelKind::Point if horizontal_length(w_unit) < SHORT => tangent,
        TravelKind::Point => {
            let mut m = horizontal([w_unit[2], 0.0, -w_unit[0]]);
            if dot(m, tangent) < 0.0 {
                m = scale(m, -1.0);
            }
            toward(m)
        }
    }
}

/// A walking step's query centre `centre`, its new position `target`
/// (feet), its velocity and the walking speed *v* (3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stride {
    pub centre: Vec3,
    pub target: Vec3,
    pub velocity: Vec3,
    pub speed: f32,
}

/// What a creature's movement keeps for its bodies, made once for it and
/// kept while it is online, whatever bodies it has (3.2, 3.4, 3.5).
#[derive(Clone, Debug, PartialEq)]
pub struct CreatureMovement {
    /// The previous walking step was "placed" (3.2); set when made (3.4).
    pub placed: bool,
    /// The kept travel point and index (3.4). The point is unset when
    /// made: the "placed" branch, a path of one point or a search sets it.
    pub travel: Option<Vec3>,
    pub index: usize,
    /// A push pending (3.5). TODO(#990): which hits leave one (PH-9);
    /// nothing sets one yet.
    pub push: Option<Vec3>,
}

impl Default for CreatureMovement {
    fn default() -> Self {
        Self {
            placed: true,
            travel: None,
            index: 0,
            push: None,
        }
    }
}

/// A living creature's body (2).
#[derive(Clone, Debug)]
pub struct CreatureBody {
    body: PlayerBody,
    mass: f32,
    /// Switched on (the library's enabled state).
    active: bool,
    /// The stored acceleration `a_k` (3.4: every value accepted).
    acceleration: Vec3,
    /// The speed limit `v_max` (3.4).
    speed_limit: f32,
}

impl CreatureBody {
    /// 2.1: made with box 0 and `ph_mass`, the section's material (index
    /// `material` among the game materials), its feet at `position`,
    /// switched on. Actor-obstacle triangles don't hold it (4.1).
    pub fn new(config: &CreatureConfig, material: u32, position: Vec3) -> Self {
        let size = config.boxes[0].1;
        let mut body = PlayerBody::new(
            BodyConfig {
                boxes: [size; 3],
                mass: config.mass,
                // Other creatures' bodies have no restrictor cylinders
                // (player-body-contacts.md 1.1); unread.
                restrictor_radii: [crate::collision::body::RESTRICTOR_RADIUS; 3],
            },
            position,
        );
        body.set_material(material);
        body.set_actor_obstacles(false);
        Self {
            body,
            mass: config.mass,
            active: true,
            acceleration: [0.0; 3],
            speed_limit: 0.0,
        }
    }

    pub fn mass(&self) -> f32 {
        self.mass
    }

    /// Its feet.
    pub fn position(&self) -> Vec3 {
        self.body.position()
    }

    pub fn centre(&self) -> Vec3 {
        self.body.centre()
    }

    pub fn shapes(&self) -> Shapes {
        self.body.shapes()
    }

    pub fn velocity(&self) -> Vec3 {
        self.body.velocity()
    }

    pub fn material(&self) -> u32 {
        self.body.material()
    }

    pub fn active(&self) -> bool {
        self.active
    }

    fn switch_off(&mut self) {
        self.active = false;
    }

    /// A contact in the world woke it (physics-contacts.md 1.2, 1.5): the
    /// library switches a woken body on.
    pub fn switch_on(&mut self) {
        self.active = true;
    }

    /// What its stand-in in the physics world takes of its latest step
    /// ([`PlayerBody::world_step`]).
    pub fn stand_in(&self) -> WorldStep {
        self.body.world_step()
    }

    /// Its stand-in placed where the body is, between the world's steps.
    pub fn placed(&self) -> WorldStep {
        WorldStep {
            centre: self.centre(),
            ..self.body.world_step()
        }
    }

    /// The reaction of its stand-in's contacts in the world step just run
    /// ([`PlayerBody::react`]).
    pub fn react(&mut self, reaction: Reaction) {
        self.body.react(reaction);
    }

    /// 3.2 items 3 – 6 for the walk's `stride` over a frame of `dt`
    /// seconds, `aim` the path for a drive: the creature's new position
    /// (its feet).
    pub fn walk(
        &mut self,
        movement: &mut CreatureMovement,
        around: &mut dyn Surroundings,
        stride: Stride,
        aim: Option<&mut Aim>,
        dt: f32,
    ) -> Vec3 {
        let Stride {
            centre,
            target,
            velocity,
            speed,
        } = stride;
        let pending = movement.push.is_some();
        // 3.
        let radius = if self.active || pending {
            ACTIVE_GATHER_RADIUS
        } else {
            GATHER_RADIUS
        };
        if !around.any_near(centre, radius) {
            // 4.
            self.body.set_position(target);
            self.switch_off();
            movement.placed = true;
            return target;
        }
        // 5. Neither a jump nor gravity switched off exists for its body, so
        // the velocity is always set.
        self.body.set_velocity(velocity);
        if self.try_move(around, target, dt) && !pending {
            movement.placed = true;
        } else {
            self.drive(movement, aim, speed);
        }
        // 6.
        self.position()
    }

    /// 3.6: a creature its walk does not move, `aim` its path: driven at
    /// speed 0 when the body is active or a push is pending; its new
    /// position then.
    pub fn stand(
        &mut self,
        movement: &mut CreatureMovement,
        aim: Option<&mut Aim>,
    ) -> Option<Vec3> {
        if !self.active && movement.push.is_none() {
            return None;
        }
        self.drive(movement, aim, 0.0);
        Some(self.position())
    }

    /// 3.2 item 7: the path's last point reached, the body's velocity is
    /// zeroed (item 5's states, a jump or gravity switched off, never hold
    /// for its body).
    pub fn stop(&mut self) {
        self.body.set_velocity([0.0; 3]);
    }

    /// 3.4's direction and speed limit for the walking speed `speed`, the
    /// kept travel point and index brought up to date, the path's current
    /// point set by a search.
    fn direction(
        &self,
        movement: &mut CreatureMovement,
        aim: Option<&mut Aim>,
        speed: f32,
    ) -> (Vec3, f32) {
        let q = self.position();
        let Some(aim) = aim.filter(|a| !a.points.is_empty()) else {
            return ([0.0; 3], 0.0);
        };
        let points = &aim.points;
        let n = points.len();
        let direction = if movement.placed {
            let c = aim.current.min(n - 1);
            movement.travel = Some(q);
            movement.index = c;
            match points.get(c + 1) {
                Some(&next) => sub(next, points[c]),
                None => sub(points[c], q),
            }
        } else if n == 1 {
            movement.travel = Some(points[0]);
            return ([0.0; 3], 0.0);
        } else {
            // Still unset (after a first drive without path points), the
            // reach is measured from whatever the engine's uncleared pool
            // memory holds, so the reach and its outcome are unestablished
            // (3.4): from the feet here (our choice), a reach of 0 that
            // searches the whole path.
            let reach = 2.0 * movement.travel.map_or(0.0, |t| length(sub(q, t)));
            let found = travel_point(q, points, movement.index, reach);
            aim.current = found.index;
            movement.index = found.index;
            movement.travel = Some(found.point);
            if speed <= NEGLIGIBLE {
                [0.0; 3]
            } else {
                direction_by_kind(q, &found, points, self.shapes().r)
            }
        };
        (horizontal(direction), speed)
    }

    /// 3.3: the try of the move from the body's position to `target`; its
    /// success.
    fn try_move(&mut self, around: &mut dyn Surroundings, target: Vec3, dt: f32) -> bool {
        let q = self.position();
        if around.joins(self.placed()) {
            return false;
        }
        let l = length(sub(target, q));
        if l <= NEGLIGIBLE || dt <= NEGLIGIBLE {
            return true;
        }
        let before = self.body.velocity();
        let along = scale(sub(target, q), 1.0 / l);
        let moves = sub_moves(l, self.shapes().r);
        let mut joined = false;
        for i in 0..=moves.count {
            let length = if i < moves.count {
                moves.length
            } else {
                moves.last
            };
            self.body.set_velocity(scale(along, length / STEP));
            self.active = true;
            if around.joins(self.placed()) {
                joined = true;
                break;
            }
            self.step_alone();
        }
        self.body.set_velocity(before);
        if !joined {
            self.switch_off();
        }
        !joined
    }

    /// One step of the body alone (3.3): its gravity off, no pass with the
    /// level and none of the common step, so it moves at the velocity set.
    /// Its pass's contacts with objects without bodies would act on it
    /// too: the level's world holds none (the static-geometry objects,
    /// physics-contacts.md 6, come with their specs).
    fn step_alone(&mut self) {
        let p = add(self.position(), scale(self.body.velocity(), STEP));
        self.body.set_position(p);
    }

    /// 3.4 (with 3.5's pending push): the inputs of the common step set,
    /// which the world's steps then take ([`Self::world_step`]).
    fn drive(&mut self, movement: &mut CreatureMovement, aim: Option<&mut Aim>, speed: f32) {
        let (direction, speed) = self.direction(movement, aim, speed);
        let (direction, speed) = match movement.push.take() {
            // TODO(#990): the push handed to the body.
            Some(p) => {
                let w = add(scale(direction, PUSH_DRIVE_WEIGHT * speed), p);
                (
                    normalize(w).unwrap_or([0.0; 3]),
                    PUSH_SPEED_FACTOR * length(w),
                )
            }
            None => (direction, speed),
        };
        self.acceleration = direction;
        self.speed_limit = speed;
        if length(direction) > 0.0 {
            self.active = true;
        }
        movement.placed = false;
        // TODO(#1512): the kept impact and damage fraction of PH-12.
    }

    /// A step of the physics world while the body is active, before the
    /// world's contacts (its stand-in placed where it began, our order as
    /// the player's, docs/architecture/simulation.md): one common step
    /// (player-movement.md 6.1 – 6.3) against the level: gravity, the
    /// drive and side forces on the ground, the down force without
    /// contact, the force limit, then the speed cap at `v_max` and the
    /// drag.
    pub fn world_step(&mut self, world: &CollisionWorld) {
        if !self.active {
            return;
        }
        let m = self.mass;
        let before = self.body.position();
        let airborne = self.body.airborne();
        let c = self.body.begin_step(
            world,
            &StepInput {
                acceleration: self.acceleration,
                ..StepInput::default()
            },
        );
        let f = c.traction;
        let mut force = [0.0, -GRAVITY * m, 0.0];
        let mut drive = [0.0; 3];
        let side = |force: &mut Vec3, velocity: Vec3| {
            let input = normalize([c.direction[0], 0.0, c.direction[2]]);
            if let Some(s) = input.and_then(|d| normalize(cross(d, [0.0, 1.0, 0.0]))) {
                let k = side_force_coefficient(&c);
                *force = add(*force, scale(s, -k * f * dot(velocity, s)));
            }
        };
        if c.moving && !airborne {
            let d = drive_direction(&c);
            drive = if c.walkable {
                scale(d, DRIVE * f * m)
            } else {
                scale(d, DRIVE_STEEP * f * m)
            };
            if c.step_assist {
                drive = step_assisted_drive(drive, &c, m);
            }
            force = add(force, drive);
            side(&mut force, self.body.velocity());
            if c.ground.is_none() {
                force[1] -= DOWN_FORCE * m;
            }
        } else if c.moving && c.step_assist {
            side(&mut force, self.body.velocity());
        }
        let limit = FORCE_LIMIT * m / STEP;
        let total = length(force);
        if total > limit {
            force = scale(force, limit / total);
        }
        self.body.set_drive_force(drive);
        let r = self.body.finish_step(force, false);
        speed_cap_and_drag(&mut self.body, &c, &r, self.speed_limit, before, false, m);
        self.discard_strikes();
    }

    /// The creature routine's strikes are PH-12's (TODO(#1512)).
    fn discard_strikes(&mut self) {
        self.body.take_strikes();
    }
}
