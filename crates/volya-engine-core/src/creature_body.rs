// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The body of a living stalker or monster (docs/behavior/character-bodies.md,
//! cited by section): its configuration (1), its making (2.1) and how it
//! moves a walking creature (3): placed where the walk leads when nothing is
//! near, else a try of the move as sub-moves of the body alone, else driven
//! along the path by the common step of character bodies
//! (docs/behavior/player-movement.md 6.1 – 6.3 on
//! [`crate::collision::body::PlayerBody`], the solver every character body
//! shares).
//!
//! What it needs of the other objects comes through [`Surroundings`]. Left
//! to others: its contacts with the player and with movable bodies (4,
//! TODO(#1716): a driven body meets the level alone), the telekinesis query
//! (5, TODO(#1717)), what a push and the kept impact cause (3.5 TODO(#990),
//! 3.4 TODO(#1512)).

#[cfg(test)]
mod tests;

use std::io;

use crate::collision::CollisionWorld;
use crate::collision::body::{
    BodyConfig, PlayerBody, STEP, Shapes, StepInput, drive_direction, side_force_coefficient,
    step_assisted_drive,
};
use crate::collision::geometry::{Vec3, add, cross, dot, length, normalize, scale, sub};
use crate::config::{Section, value};
use crate::movement::{
    DOWN_FORCE, DRIVE, DRIVE_STEEP, FORCE_LIMIT, GRAVITY, MAX_STEPS, speed_cap_and_drag,
};
use crate::physics::collision_damage::CrashValues;
use crate::physics::shell::Shape;

/// The objects gathered within this distance of the walk's new position,
/// m; [`ACTIVE_GATHER_RADIUS`] while the body is active or a push is
/// pending (3.2 item 1).
pub const GATHER_RADIUS: f32 = 2.0;
pub const ACTIVE_GATHER_RADIUS: f32 = 2.5;
/// The try's most sub-moves (3.3).
pub const MAX_SUB_MOVES: u32 = 15;
/// A distance or frame time "practically 0" (3.3).
pub const NEGLIGIBLE: f32 = 1e-7;
/// A pending push's speed factor and the drive speed's weight in it (3.5).
pub const PUSH_SPEED_FACTOR: f32 = 0.1;
pub const PUSH_DRIVE_WEIGHT: f32 = 10.0;

/// The spacing types (`player-body-contacts.md` 3.5).
pub const SPACING_STALKER: u8 = 0;
pub const SPACING_MEDIUM_MONSTER: u8 = 2;
pub const SPACING_NONE: u8 = 3;
pub const SPACING_ACTOR: u8 = 4;

/// The tokens of `actor_restrictor` (1.1).
const SPACING_TOKENS: [(&str, u8); 4] = [
    ("actor", SPACING_ACTOR),
    ("medium_monster", SPACING_MEDIUM_MONSTER),
    ("stalker", SPACING_STALKER),
    ("none", SPACING_NONE),
];

/// A creature section's body configuration (1.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureConfig {
    /// `ph_box0_center`, `ph_box0_size`, then box 1's.
    pub boxes: [(Vec3, Vec3); 2],
    pub mass: f32,
    /// The crash speeds and `ph_collision_damage_factor` (PH-12's).
    pub crash: CrashValues,
    /// The spacing type `actor_restrictor` sets, when the key exists;
    /// otherwise the kind's (0 for stalkers, 3 for monsters).
    pub spacing: Option<u8>,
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
        })
    }

    /// The shapes of the box the body is made with: box 0 (2.1).
    pub fn shapes(&self) -> Shapes {
        Shapes::of(self.boxes[0].1)
    }
}

/// What the walking step needs of the other objects (3.2, 3.3).
pub trait Surroundings {
    /// The nearest-object query: whether any object other than the creature
    /// lies within `radius` of `centre` (3.2 item 1).
    fn any_near(&mut self, centre: Vec3, radius: f32) -> bool;
    /// Whether a collision pass of the body alone, its centre at `centre`
    /// with shapes `shapes`, would join another body to it (3.3).
    fn joins(&mut self, centre: Vec3, shapes: Shapes) -> bool;
}

/// The shapes of a character body whose contacts can be made with another
/// body: the bottom sphere, the torso cylinder and the head sphere
/// (level-cform.md 5.1) about the body centre `centre`; the outer sphere's
/// contacts are never made (player-body-contacts.md 6, 4).
pub fn joining_shapes(centre: Vec3, s: Shapes) -> [Shape; 3] {
    let (torso_at, torso_half) = s.torso();
    [
        Shape::Sphere {
            centre,
            radius: s.r,
        },
        Shape::Cylinder {
            centre: add(centre, [0.0, torso_at, 0.0]),
            direction: [0.0, 1.0, 0.0],
            height: 2.0 * torso_half,
            radius: s.small_radius(),
        },
        Shape::Sphere {
            centre: add(centre, [0.0, s.h, 0.0]),
            radius: s.small_radius(),
        },
    ]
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

/// The horizontal unit vector from `from` to `to`, zero when they are
/// practically one above the other.
fn horizontal_direction(from: Vec3, to: Vec3) -> Vec3 {
    let d = sub(to, from);
    normalize([d[0], 0.0, d[2]]).unwrap_or([0.0; 3])
}

/// A walking step's new position `target` (feet), its velocity and the
/// walking speed *v* (3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stride {
    pub target: Vec3,
    pub velocity: Vec3,
    pub speed: f32,
}

/// A living creature's body (2).
#[derive(Clone, Debug)]
pub struct CreatureBody {
    body: PlayerBody,
    mass: f32,
    /// Switched on (the library's enabled state).
    active: bool,
    /// The previous walking step was "placed" (3.2).
    placed: bool,
    /// The stored acceleration `a_k` (3.4: every value accepted).
    acceleration: Vec3,
    /// The speed limit `v_max` (3.4).
    speed_limit: f32,
    /// A push pending on its movement (3.5).
    push: Option<Vec3>,
    /// The display frame time not yet stepped, s.
    accumulator: f32,
}

impl CreatureBody {
    /// 2.1: made with box 0 and `ph_mass`, its feet at `position`, switched
    /// on. Its material is unestablished: index 0 (TODO(#1719)).
    pub fn new(config: &CreatureConfig, position: Vec3) -> Self {
        let size = config.boxes[0].1;
        let body = PlayerBody::new(
            BodyConfig {
                boxes: [size; 3],
                mass: config.mass,
            },
            position,
        );
        Self {
            body,
            mass: config.mass,
            active: true,
            placed: false,
            acceleration: [0.0; 3],
            speed_limit: 0.0,
            push: None,
            accumulator: 0.0,
        }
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

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn placed(&self) -> bool {
        self.placed
    }

    /// A push left pending on its movement (3.5). TODO(#990): which hits
    /// leave one (PH-9); nothing calls this yet.
    pub fn push(&mut self, push: Vec3) {
        self.push = Some(push);
    }

    fn switch_off(&mut self) {
        self.active = false;
        self.accumulator = 0.0;
    }

    /// 3.2 for the walk's `stride` over a frame of `dt` seconds, `aim` the
    /// path's points for a drive: the creature's new position (its feet).
    pub fn walk(
        &mut self,
        world: &CollisionWorld,
        around: &mut dyn Surroundings,
        stride: Stride,
        aim: Option<crate::stalker_movement::Aim>,
        dt: f32,
    ) -> Vec3 {
        let Stride {
            target,
            velocity,
            speed,
        } = stride;
        let pending = self.push.is_some();
        // 1. TODO(#1719): the query's centre is disputed (the position at
        // the step's start or the last point passed); the new position here.
        let radius = if self.active || pending {
            ACTIVE_GATHER_RADIUS
        } else {
            GATHER_RADIUS
        };
        if !around.any_near(target, radius) {
            // 2.
            self.body.set_position(target);
            self.switch_off();
            self.placed = true;
            return target;
        }
        // 3. Neither a jump nor gravity switched off exists for its body, so
        // the velocity is always set.
        self.body.set_velocity(velocity);
        if self.try_move(world, around, target, dt) && !pending {
            self.placed = true;
        } else {
            let direction = self.direction(aim);
            self.drive(world, direction, speed, dt);
        }
        // 4.
        self.position()
    }

    /// 3.6: a creature its walk does not move, over `dt` seconds; its new
    /// position when the body drove it.
    pub fn stand(
        &mut self,
        world: &CollisionWorld,
        aim: Option<crate::stalker_movement::Aim>,
        dt: f32,
    ) -> Option<Vec3> {
        if !self.active && self.push.is_none() {
            return None;
        }
        // TODO(#1719): on a path of one point when the previous step was not
        // "placed" the direction is disputed (0); toward the path here.
        let direction = match aim {
            Some(a) if a.points >= 2 && !self.placed => [0.0; 3],
            a => self.direction(a),
        };
        self.drive(world, direction, 0.0, dt);
        Some(self.position())
    }

    /// stalker-movement.md 6.1 step 2: the path's last point reached, the
    /// body's velocity is zeroed (3.2 item 3's states, a jump or gravity
    /// switched off, never hold for its body).
    pub fn stop(&mut self) {
        self.body.set_velocity([0.0; 3]);
    }

    /// 3.4's direction: toward the next point from the current one,
    /// horizontally (from the feet when the current is the last); none
    /// without path points. TODO(#1719): when the previous step was not
    /// "placed" it is toward a travel point found by a search
    /// (unestablished); the same rule here.
    fn direction(&self, aim: Option<crate::stalker_movement::Aim>) -> Vec3 {
        match aim {
            None => [0.0; 3],
            Some(a) => match a.next {
                Some(next) => horizontal_direction(a.current, next),
                None => horizontal_direction(self.position(), a.current),
            },
        }
    }

    /// 3.3: the try of the move from the body's position to `target`; its
    /// success.
    fn try_move(
        &mut self,
        world: &CollisionWorld,
        around: &mut dyn Surroundings,
        target: Vec3,
        dt: f32,
    ) -> bool {
        let q = self.position();
        if around.joins(self.centre(), self.shapes()) {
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
            if around.joins(self.centre(), self.shapes()) {
                joined = true;
                break;
            }
            self.step_alone(world);
        }
        self.body.set_velocity(before);
        if !joined {
            self.switch_off();
        }
        !joined
    }

    /// One step of the body alone with its gravity switched off (3.3): its
    /// contacts with the level solved, no force. TODO(#1719): which of the
    /// common step's forces act in it (believed: as in the world step).
    fn step_alone(&mut self, world: &CollisionWorld) {
        let input = StepInput {
            acceleration: self.acceleration,
            ..StepInput::default()
        };
        self.body.begin_step(world, &input);
        self.body.finish_step([0.0; 3], false);
        self.discard_strikes();
    }

    /// 3.4 (with 3.5's pending push): the inputs of the common step set,
    /// then the body's steps of a frame of `dt` seconds.
    fn drive(&mut self, world: &CollisionWorld, direction: Vec3, speed: f32, dt: f32) {
        let (direction, speed) = match self.push.take() {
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
        self.placed = false;
        // TODO(#1512): the kept impact and damage fraction of PH-12.
        self.run(world, dt);
    }

    /// The frame's steps of `h` while the body is active: as many whole
    /// steps as the accumulated frame time holds, at most
    /// [`MAX_STEPS`] (player-movement.md 6.1; the world's steps of the
    /// frame, our reading).
    fn run(&mut self, world: &CollisionWorld, dt: f32) {
        if !self.active {
            return;
        }
        self.accumulator += dt;
        let mut steps = 0;
        while self.accumulator >= STEP && steps < MAX_STEPS {
            self.accumulator -= STEP;
            steps += 1;
            self.step(world);
        }
        self.accumulator = self.accumulator.min(STEP * MAX_STEPS as f32);
    }

    /// One common step (player-movement.md 6.1 – 6.3): gravity, the drive
    /// and side forces on the ground, the down force without contact, the
    /// force limit, then the speed cap at `v_max` and the drag.
    fn step(&mut self, world: &CollisionWorld) {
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
