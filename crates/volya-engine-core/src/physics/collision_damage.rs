// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Collision damage (docs/behavior/collision-damage.md, cited by section):
//! the configuration (1), the **collision energy** of a contact (4.1), the
//! **receiver** of objects whose model has a `[collision_damage]` section
//! (4.2 – 4.4), and the collision damage of creatures hit by objects or
//! the ground (5): the impact by energy (5.1) and the other creatures'
//! damage fraction and hit (5.2).

use std::io;

use volya_engine_formats::gamemtl::{GameMaterial, PASS_THROUGH};

use crate::character::hits::HitType;
use crate::collision::geometry::{Vec3, dot, sub};
use crate::config::{Config, Section, value};
use crate::physics::Fatal;
use crate::physics::shell::{Shell, ShellModel};

/// The least power of a receiver's hit (4.3, item 5).
pub const LEAST_RECEIVED_POWER: f32 = 5.0;
/// `|f_own + f_other|` below this: no hit (4.3, item 3).
const LEAST_FACTOR_SUM: f32 = 1e-7;
/// The other creatures' least damage fraction (5.2, item 2).
pub const LEAST_CREATURE_DAMAGE: f32 = 1e-5;
/// The hit's weapon without an object (the level, 4.4).
pub const NO_OBJECT: u16 = 0xFFFF;

/// The ragdoll keys of a creature section (physics-scope.md 1.3): a
/// creature with them has its ragdoll values (4.3, item 2). The table's
/// last, `bonce_damage_factor_for_objects`, is read from
/// `[collision_damage]` (4.3), never from a creature's section.
pub const RAGDOLL_KEYS: [&str; 13] = [
    "ph_skeleton_airr_ang_factor",
    "ph_skeleton_airr_lin_factor",
    "ph_skeleton_hinger_factor1",
    "ph_skeleton_ddelay",
    "ph_skel_fatal_impulse_factor",
    "ph_skeleton_skin_ddelay",
    "ph_skeleton_skin_friction_start",
    "ph_skeleton_skin_friction_end",
    "ph_character_have_wounded_state",
    "ph_skeleton_skin_ddelay_after_wound",
    "ph_pelvis_factor_low_pose_detect",
    "ph_skel_shot_up_factor",
    "ph_after_death_velocity_factor",
];

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn key(system: &Config, section: &str, key: &str) -> io::Result<f32> {
    system
        .section(section)
        .and_then(|s| s.get(key).flatten())
        .map(value::float)
        .ok_or_else(|| invalid(format!("[{section}] has no {key}")))
}

/// `system.ltx`'s collision constants (section 1, [D1]): read once per
/// level, when its client starts spawning, before the physics world is
/// made. A missing key is an error (the spec does not say what the game
/// does then).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionConstants {
    /// `[physics]` `object_damage_factor`, squared as it is read [K1]: `D`
    /// of 5.1.
    pub object_damage_factor_squared: f32,
    /// `[collision_damage]` `bonce_damage_factor_for_objects` (4.3).
    pub bonce_damage_factor_for_objects: f32,
}

impl CollisionConstants {
    pub fn read(system: &Config) -> io::Result<Self> {
        let f = key(system, "physics", "object_damage_factor")?;
        Ok(Self {
            object_damage_factor_squared: f * f,
            bonce_damage_factor_for_objects: key(
                system,
                "collision_damage",
                "bonce_damage_factor_for_objects",
            )?,
        })
    }

    /// 4.3, item 2: a creature's `bonce_damage_factor_for_objects` when it
    /// has its ragdoll values (its section has every ragdoll key): its own
    /// section's `bonce_damage_factor`, else `[collision_damage]`'s; `None`
    /// without them.
    pub fn creature_bonce(&self, section: Section<'_>) -> Option<f32> {
        if !RAGDOLL_KEYS.iter().all(|k| section.contains(k)) {
            return None;
        }
        Some(
            section
                .get("bonce_damage_factor")
                .flatten()
                .map_or(self.bonce_damage_factor_for_objects, value::float),
        )
    }
}

/// A creature section's crash values (section 1, [C2]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrashValues {
    pub speed_min: f32,
    pub speed_max: f32,
    /// `ph_collision_damage_factor`: 1 when absent.
    pub damage_factor: f32,
}

impl CrashValues {
    /// Loading a creature: both crash speeds are required (an error here:
    /// the spec does not say what the game does without them); a damage
    /// factor above 1 is fatal.
    pub fn read(section: Section<'_>) -> io::Result<Self> {
        let required = |k: &str| {
            section
                .get(k)
                .flatten()
                .map(value::float)
                .ok_or_else(|| invalid(format!("[{}] has no {k}", section.name())))
        };
        let damage_factor = section
            .get("ph_collision_damage_factor")
            .flatten()
            .map_or(1.0, value::float);
        if damage_factor > 1.0 {
            return Err(invalid(Fatal("ph_collision_damage_factor >1.").0));
        }
        Ok(Self {
            speed_min: required("ph_crash_speed_min")?,
            speed_max: required("ph_crash_speed_max")?,
            damage_factor,
        })
    }

    /// `K` of 5.1: the damage factor squared.
    pub fn energy_factor(&self) -> f32 {
        self.damage_factor * self.damage_factor
    }

    /// 5.2, item 1: the damage fraction of contact speed `v`: `(v − min) /
    /// (max − min)` when `v > min`, else 0.
    pub fn damage_fraction(&self, v: f32) -> f32 {
        if v > self.speed_min {
            (v - self.speed_min) / (self.speed_max - self.speed_min)
        } else {
            0.0
        }
    }
}

/// A body's mass and linear velocity, as a contact reads them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyMotion {
    pub mass: f32,
    pub velocity: Vec3,
}

/// 4.1: the collision energy of a contact with library normal `n` between
/// the bodies of its first and second geometry (none for a geometry
/// without one).
pub fn collision_energy(n: Vec3, first: Option<BodyMotion>, second: Option<BodyMotion>) -> f32 {
    match (first, second) {
        (Some(p), Some(q)) => {
            let (a, b) = (dot(n, p.velocity), dot(n, q.velocity));
            if a > b {
                return 0.0;
            }
            let (m1, m2) = (p.mass, q.mass);
            let c = (m1 * a + m2 * b) / (m1 + m2);
            0.5 * m1 * a * a + 0.5 * m2 * b * b - 0.5 * (m1 + m2) * c * c
        }
        (Some(p), None) => {
            let a = (-dot(n, p.velocity)).max(0.0);
            0.5 * p.mass * a * a
        }
        (None, Some(q)) => {
            let b = dot(n, q.velocity).max(0.0);
            0.5 * q.mass * b * b
        }
        (None, None) => 0.0,
    }
}

/// 5.1: the impact by energy of a creature (`m₁`, `a = n·v₁`) and the
/// other body (`m₂`, `b = n·v₂`): `W = ½·K·m₁·a² + ½·D·m₂·b² − ½·(m₁·a +
/// m₂·b)² / (m₁ + m₂)`, `K` the creature's [`CrashValues::energy_factor`]
/// and `D` [`CollisionConstants::object_damage_factor_squared`]; the speed
/// `√(2W / m₁)` × the other material's impact factor, 0 when `W ≤ 0`.
/// Whether the two approach (`player-body-contacts.md` 5.1) is the
/// caller's.
pub fn impact_by_energy(
    k: f32,
    d: f32,
    (m1, a): (f32, f32),
    (m2, b): (f32, f32),
    factor: f32,
) -> f32 {
    let p = m1 * a + m2 * b;
    let w = 0.5 * k * m1 * a * a + 0.5 * d * m2 * b * b - 0.5 * p * p / (m1 + m2);
    if w <= 0.0 {
        return 0.0;
    }
    (2.0 * w / m1).sqrt() * factor
}

/// A collision-damage receiver (4.2): a factor per bone of the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Receiver {
    /// The bone and its factor, in the section's order.
    pub factors: Vec<(usize, f32)>,
}

impl Receiver {
    /// 4.2, set-up: from `[collision_damage]` of the model's user data
    /// `user` (its includes resolved; none without the section): each key a
    /// bone of `model`, its value the bone's factor. A name the model lacks
    /// is fatal ("Wrong bone name"), and so is a bone named twice
    /// ("duplicate bone!").
    pub fn read(model: &ShellModel, user: &Config) -> Result<Option<Self>, Fatal> {
        let Some(section) = user.section("collision_damage") else {
            return Ok(None);
        };
        let mut factors: Vec<(usize, f32)> = Vec::new();
        for e in section.entries() {
            let bone = model.bone_named(e.key()).ok_or(Fatal("Wrong bone name"))?;
            if factors.iter().any(|&(b, _)| b == bone) {
                return Err(Fatal("duplicate bone!"));
            }
            factors.push((bone, value::float(e.value().unwrap_or(""))));
        }
        Ok(Some(Self { factors }))
    }

    /// 4.2: per geometry of `shell` (its elements in order, each element's
    /// geometries in order), the bone and factor of the receiver's callback
    /// it carries: the first geometry made from each named bone; a bone
    /// with no geometry gets none.
    pub fn geometries(&self, shell: &Shell) -> Vec<Option<(usize, f32)>> {
        let mut out: Vec<Option<(usize, f32)>> = Vec::new();
        let mut given: Vec<usize> = Vec::new();
        for g in shell.elements.iter().flat_map(|e| &e.geometries) {
            let pick = g.bone.and_then(|bone| {
                let &(_, k) = self.factors.iter().find(|&&(b, _)| b == bone)?;
                (!given.contains(&bone)).then(|| {
                    given.push(bone);
                    (bone, k)
                })
            });
            out.push(pick);
        }
        out
    }
}

/// The other side of a receiver's contact (4.3, item 2): its material,
/// and the creature's `bonce_damage_factor_for_objects` when it is a
/// creature's character body with its ragdoll values.
#[derive(Clone, Copy, Debug)]
pub struct OtherSide<'a> {
    pub material: &'a GameMaterial,
    pub bonce: Option<f32>,
}

/// 4.3: the power `k × P` of a receiver's contact, `own` its geometry's
/// material, `energy` the contact's [`collision_energy`] and `k` the
/// bone's factor; a hit when it reaches 5, else none.
pub fn received_power(
    own: &GameMaterial,
    other: OtherSide<'_>,
    energy: f32,
    k: f32,
) -> Option<f32> {
    if own.has(PASS_THROUGH) || other.material.has(PASS_THROUGH) {
        return None;
    }
    let f_own = own.impact_factor();
    let f_other = other.bonce.unwrap_or(other.material.impact_factor());
    if (f_own + f_other).abs() < LEAST_FACTOR_SUM {
        return None;
    }
    let p = energy * f_other / (f_own + f_other);
    let power = k * p;
    (power >= LEAST_RECEIVED_POWER).then_some(power)
}

/// A receiver's hit (4.4): a hit event (`env` 2) to the receiver's object
/// itself, its hitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionHit {
    /// `k × P`.
    pub power: f32,
    /// [`HitType::STRIKE`].
    pub kind: HitType,
    /// The own geometry's bone.
    pub bone: usize,
    /// The contact's library normal.
    pub direction: Vec3,
    /// The contact point less the own geometry's position (world axes).
    pub position: Vec3,
    pub impulse: f32,
    pub armour_piercing: f32,
    /// The other geometry's object's id; [`NO_OBJECT`] for the level.
    pub weapon: u16,
}

impl CollisionHit {
    /// 4.4: the hit of power `power` on `bone`, the contact's normal and
    /// point, the own geometry's position and the other object's id.
    pub fn new(
        power: f32,
        bone: usize,
        normal: Vec3,
        point: Vec3,
        own: Vec3,
        weapon: Option<u16>,
    ) -> Self {
        Self {
            power,
            kind: HitType::STRIKE,
            bone,
            direction: normal,
            position: sub(point, own),
            impulse: 0.0,
            armour_piercing: 0.0,
            weapon: weapon.unwrap_or(NO_OBJECT),
        }
    }
}

/// An other creature's collision hit (5.2, item 2), handed directly to its
/// own hit handling: power `f`, direction the recorded normal × sign,
/// position the recorded point, the bone of `player-body-contacts.md` 5.4's
/// query and the record's cause (the caller's), impulse and armour
/// piercing 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureHit {
    pub power: f32,
    pub kind: HitType,
    pub direction: Vec3,
    pub position: Vec3,
    pub impulse: f32,
    pub armour_piercing: f32,
}

/// 5.2: an other creature's movement update: the kept impact `v` (read and
/// cleared by the caller) and its crash values give the damage fraction;
/// a hit when the creature is `alive` and `|f| ≥ 10⁻⁵`, of type
/// `radiation` when the last ground material is `deadly`, else `strike`
/// (single play). There is no deadly-ground term.
pub fn creature_hit(
    crash: &CrashValues,
    v: f32,
    alive: bool,
    deadly: bool,
    (normal, sign, point): (Vec3, f32, Vec3),
) -> Option<CreatureHit> {
    let f = crash.damage_fraction(v);
    (alive && f.abs() >= LEAST_CREATURE_DAMAGE).then(|| CreatureHit {
        power: f,
        kind: if deadly {
            HitType::RADIATION
        } else {
            HitType::STRIKE
        },
        direction: normal.map(|x| x * sign),
        position: point,
        impulse: 0.0,
        armour_piercing: 0.0,
    })
}

#[cfg(test)]
mod tests;
