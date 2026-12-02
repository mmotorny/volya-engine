// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The contact events of contacts with the level
//! (docs/behavior/collision-damage.md section 2, cited by section): the
//! triangle routines of shell geometries and creature shapes, the
//! **strength** of a contact (2.1), and the mark (2.2), sound (2.3, 2.4)
//! and particles (2.5) it makes from the pair of its two materials, the
//! marks and particles **queued** for the level's next frame update (2.6).
//!
//! The level colliders hand each contact a routine gets to its geometry's
//! object as a [`Strike`]; [`effects`] decides what it makes.

use std::io;

use crate::collision::geometry::{Vec3, add, cross, dot, sub};
use crate::config::{Config, value};

/// The two triangle routines (2.1): a shell geometry's and a creature
/// shape's. They do the same with different thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routine {
    Shell,
    Creature,
}

/// A routine's thresholds on the strength `s` (2.1 table); every
/// comparison is strict.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    pub mark: f32,
    pub sound: f32,
    pub particles: f32,
}

impl Routine {
    pub fn thresholds(self) -> Thresholds {
        match self {
            Self::Shell => Thresholds {
                mark: 30.0,
                sound: 10.0,
                particles: 15.0,
            },
            Self::Creature => Thresholds {
                mark: 100.0,
                sound: 20.0,
                particles: 60.0,
            },
        }
    }
}

/// Sounds and particles only below this squared distance to the camera
/// (70 m, 2.1).
pub const EVENT_DISTANCE_SQUARED: f32 = 4_900.0;
/// A surface mark's size (2.2).
pub const MARK_SIZE: f32 = 0.09;
/// The play volume's divisor less the threshold: `√10000 × 150` (2.3).
const VOLUME_SPAN: f32 = 15_000.0;
/// A contact-sound holder's owner plays only above this squared speed
/// (0.1 m/s, 2.4).
pub const HOLDER_SPEED_SQUARED: f32 = 0.01;

/// `[sound]` `snd_collide_min_volume` and `snd_collide_max_volume` of
/// `system.ltx` (section 1), read once per level when its client starts
/// spawning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollideVolume {
    pub min: f32,
    pub max: f32,
}

impl CollideVolume {
    /// From the system configuration. A missing key is an error (the spec
    /// does not say what the game does then).
    pub fn read(system: &Config) -> io::Result<Self> {
        let key = |k: &str| {
            system
                .section("sound")
                .and_then(|s| s.get(k).flatten())
                .map(value::float)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, format!("[sound] has no {k}"))
                })
        };
        Ok(Self {
            min: key("snd_collide_min_volume")?,
            max: key("snd_collide_max_volume")?,
        })
    }

    /// 2.3: the play volume of strength `s` under the sound threshold `t`:
    /// `min + (max − min) × s / (√10000 × 150 − t)`, without an upper
    /// limit.
    pub fn volume(&self, s: f32, t: f32) -> f32 {
        self.min + (self.max - self.min) * s / (VOLUME_SPAN - t)
    }
}

/// The velocity of a body at `point`, linear and angular together: `v +
/// ω × (point − centre)`, `centre` the body's position (2.1, item 2).
pub fn velocity_at(linear: Vec3, angular: Vec3, centre: Vec3, point: Vec3) -> Vec3 {
    add(linear, cross(angular, sub(point, centre)))
}

/// 2.1, item 2: the strength `√m × |n · v|`, `m` the body's mass, `n` the
/// contact's normal, `v` the body's velocity at the contact point.
pub fn strength(mass: f32, normal: Vec3, velocity: Vec3) -> f32 {
    mass.sqrt() * dot(normal, velocity).abs()
}

/// What a triangle routine reads of one contact with the level (2.1): its
/// strength, point, the particles' direction (the library normal, reversed
/// when the body was the second geometry's: for a contact with the level,
/// the reverse of the library normal, 2.5), the triangle and its material,
/// the geometry's material, and whether the triangle's material is
/// pass-through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub routine: Routine,
    pub strength: f32,
    pub position: Vec3,
    pub direction: Vec3,
    pub triangle: u32,
    pub triangle_material: u32,
    pub geometry_material: u32,
    pub pass_through: bool,
}

/// The lengths of a pair's lists (`pairs` 2 – 4): collide marks, collide
/// sounds and collide particles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PairLists {
    pub marks: usize,
    pub sounds: usize,
    pub particles: usize,
}

/// A mark or particle effect queued for the level's next frame update
/// (2.6): the pair and the item of its list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Queued {
    /// 2.2: a surface mark at `position` on `triangle`, of size
    /// [`MARK_SIZE`].
    Mark {
        pair: usize,
        item: usize,
        triangle: u32,
        position: Vec3,
    },
    /// 2.5: a particle effect, removed when it has finished, at `position`
    /// with `direction` its direction, played.
    Particles {
        pair: usize,
        item: usize,
        position: Vec3,
        direction: Vec3,
    },
}

/// A collide sound started at once (2.3): played independently, 3D, not
/// looped, without delay, at `position` with `volume`; frequency and range
/// are the file's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContactSound {
    pub pair: usize,
    pub item: usize,
    pub position: Vec3,
    pub volume: f32,
}

/// What one contact makes (2.2 – 2.5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effects {
    pub mark: Option<Queued>,
    pub sound: Option<ContactSound>,
    /// 2.4: the object is asked for its contact-sound holder, which plays
    /// one of the pair's collide sounds ([`holder_sound`]).
    pub ask_holder: bool,
    pub particles: Option<Queued>,
}

/// 2.1 – 2.5: the effects of `strike`, `distance_squared` from the camera,
/// with the pair `pair` of its two materials (none: nothing happens) and
/// that pair's list lengths. `random` is the engine's shared generator: a
/// random item of a list of `n` items is `r mod n` (conventions). The mark,
/// the sound and the particles are decided in that order, each drawing
/// only when it is made.
pub fn effects(
    strike: &Strike,
    distance_squared: f32,
    pair: Option<(usize, PairLists)>,
    volume: &CollideVolume,
    random: &mut dyn FnMut() -> u32,
) -> Effects {
    let mut out = Effects::default();
    let Some((pair, lists)) = pair else {
        return out;
    };
    let t = strike.routine.thresholds();
    let s = strike.strength;
    let mut pick = |n: usize| random() as usize % n;
    // 2.2: at any distance.
    if s > t.mark && lists.marks > 0 {
        out.mark = Some(Queued::Mark {
            pair,
            item: pick(lists.marks),
            triangle: strike.triangle,
            position: strike.position,
        });
    }
    let near = distance_squared < EVENT_DISTANCE_SQUARED;
    if near && lists.sounds > 0 {
        if !strike.pass_through {
            // 2.3.
            if s > t.sound {
                out.sound = Some(ContactSound {
                    pair,
                    item: pick(lists.sounds),
                    position: strike.position,
                    volume: volume.volume(s, t.sound),
                });
            }
        } else {
            // 2.4: at any strength.
            out.ask_holder = true;
        }
    }
    // 2.5.
    if near && s > t.particles && lists.particles > 0 {
        out.particles = Some(Queued::Particles {
            pair,
            item: pick(lists.particles),
            position: strike.position,
            direction: strike.direction,
        });
    }
    out
}

/// An object's contact-sound holder as 2.4 reads it: whether its sound has
/// no emitter, and its owner's reported speed squared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Holder {
    pub idle: bool,
    pub speed_squared: f32,
}

/// 2.4: the item of the pair's `sounds` collide sounds (non-empty) the
/// holder plays at the contact point (at position, owned by its owner, 3D,
/// not looped, without delay, at a new emitter's volume), if it is idle
/// and its owner moves faster than 0.1 m/s.
pub fn holder_sound(
    holder: Holder,
    sounds: usize,
    random: &mut dyn FnMut() -> u32,
) -> Option<usize> {
    (holder.idle && holder.speed_squared > HOLDER_SPEED_SQUARED && sounds > 0)
        .then(|| random() as usize % sounds)
}

/// The level's list of queued marks and particles (2.6): each runs once,
/// at the level's next frame update, and is removed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    items: Vec<Queued>,
}

impl Queue {
    pub fn push(&mut self, q: Queued) {
        self.items.push(q);
    }

    /// The frame update: every queued call, in order, removed.
    pub fn run(&mut self) -> std::vec::Drain<'_, Queued> {
        self.items.drain(..)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl Extend<Queued> for Queue {
    fn extend<I: IntoIterator<Item = Queued>>(&mut self, items: I) {
        self.items.extend(items);
    }
}

#[cfg(test)]
mod tests;
