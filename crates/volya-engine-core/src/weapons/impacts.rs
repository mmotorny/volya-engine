// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Bullet impacts and hits (docs/behavior/bullet-impacts.md, WP-7, cited
//! by section): the settings (1.1), the impact response at a recorded
//! contact with its surface normal, ricochet, piercing and stopping (2),
//! and what a handed-over contact makes (3): the effects of the material
//! pair and the explosive rounds (4) and the hit (5).
//!
//! The bullet's values of 1.2 are a shot's ([`super::Bullet`]): the knife's
//! strike (WP-20) and explosions' fragments (WP-16) make none yet, so the
//! bullet material is always `objects\bullet`. Only single play is here:
//! every object contact makes its own hit (2.10).
//!
//! The caller places what this decides: the marks, the sound, the particle
//! effects and the hit's delivery to its target.

use std::io;

use crate::collision::geometry::{Vec3, add, cross, dot, scale};
use crate::config::{Config, value};
use crate::particles::Matrix;
use crate::particles::random::normal_deviate;
use crate::physics::contact_events::PairLists;

use super::firing::FIRE_WOUND;
use super::flight::{Contact, FlyingBullet, Struck};

/// A shot's bullet material (1.2).
pub const BULLET_MATERIAL: &str = "objects\\bullet";

/// `[bullet_manager]`'s keys of the impacts (1.1).
#[derive(Clone, Debug, PartialEq)]
pub struct ImpactSettings {
    /// `collision_energy_min`: despite its name, a factor of the
    /// ricochet's energy (2.4).
    pub energy_factor: f32,
    /// `collision_energy_max`: the ricochet energy's upper limit (2.4).
    pub energy_limit: f32,
    /// `explode_particles`: particle effect names (4.7).
    pub explode_particles: Vec<String>,
}

impl ImpactSettings {
    /// `[bullet_manager]` of `system`; a missing key is an error of reading
    /// the configuration (ltx-config.md).
    pub fn read(system: &Config) -> io::Result<Self> {
        let s = |key: &str| system.read("bullet_manager", key);
        Ok(Self {
            energy_factor: value::float(s("collision_energy_min")?),
            energy_limit: value::float(s("collision_energy_max")?),
            explode_particles: value::list(s("explode_particles")?)
                .map(str::to_owned)
                .collect(),
        })
    }
}

/// What the impact response keeps in the contact's record (2).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Response {
    /// The surface normal *n* (2.1).
    pub normal: Vec3,
    /// The hit power *H* (2.2).
    pub power: f32,
    /// The contact's impulse (2.4 – 2.6; 0 when the bullet is unchanged).
    pub impulse: f32,
}

/// 1.1754944 × 10⁻³⁸, the least normal `f32` (2.1).
const LEAST_SQUARED: f32 = f32::MIN_POSITIVE;
/// An object's normal shorter than this, squared, is −*d* (2.1).
const SHORT_SQUARED: f32 = 1e-7;
/// Factor 0 this close to 1 leaves the bullet unchanged (2.2).
const UNCHANGED: f32 = 1e-5;
/// The cone's half-angle *A* = π/18 (2.3).
const CONE: f32 = std::f32::consts::PI / 18.0;
/// The ricochet test's scale of a draw, 0.5/32767 (2.3).
const TEST_UNIT: f32 = (0.5 / 32767.0) as f32;
/// π/32767 (2.7, 2.8).
const HALF_TURN: f32 = (std::f64::consts::PI / 32767.0) as f32;
/// 2π/32767 (2.8).
const TURN: f32 = (std::f64::consts::TAU / 32767.0) as f32;
/// 1/32767 (2.8).
const UNIT: f32 = (1.0 / 32767.0) as f32;
/// The deviation's angle at *q* = 1, π/36 (2.5).
const DEVIATION: f32 = std::f32::consts::PI / 36.0;
/// How far a piercing bullet moves on (2.5).
const PIERCE_STEP: f32 = 1e-5;

/// `v` made a unit vector, kept as is when its length is 0.
fn unit(v: Vec3) -> Vec3 {
    let l = dot(v, v).sqrt();
    if l > 0.0 { v.map(|c| c / l) } else { v }
}

/// A level triangle's surface normal (2.1) from its vertices in stored
/// order.
pub fn triangle_normal([v0, v1, v2]: [Vec3; 3]) -> Vec3 {
    let n = cross(
        [v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2]],
        [v2[0] - v1[0], v2[1] - v1[1], v2[2] - v1[2]],
    );
    if dot(n, n) > LEAST_SQUARED {
        unit(n)
    } else {
        n
    }
}

/// An object's surface normal (2.1) at contact `point` with the struck
/// element's placed centre `centre` (none when the element cannot be
/// found) for a bullet along `d`.
pub fn element_normal(point: Vec3, centre: Option<Vec3>, d: Vec3) -> Vec3 {
    let n = centre.map_or([0.0; 3], |c| {
        [point[0] - c[0], point[1] - c[1], point[2] - c[2]]
    });
    if dot(n, n) < SHORT_SQUARED {
        return d.map(|c| -c);
    }
    unit(n)
}

/// **The impact response** (2.2 – 2.6) of bullet `b` at contact `point`
/// with surface normal `normal` and the material's factor 0 `factor`,
/// drawing from the shared generator `draw` and the C runtime's `rand`
/// in the order of 2.9.
pub fn respond(
    b: &mut FlyingBullet,
    point: Vec3,
    normal: Vec3,
    factor: f32,
    settings: &ImpactSettings,
    draw: &mut dyn FnMut() -> u32,
    rand: &mut dyn FnMut() -> u32,
) -> Response {
    // 2.2.
    let r = b.speed / b.made.speed;
    let mut out = Response {
        normal,
        power: b.made.power * r,
        impulse: 0.0,
    };
    let p = b.made.k_pierce * factor * r;
    if (factor - 1.0).abs() < UNCHANGED {
        return out;
    }
    let (d, n) = (b.direction, normal);
    let old = b.speed;
    let impulse = b.made.impulse;
    // 2.3.
    let reflected = add(d, scale(n, dot(d, n) * -2.0));
    let turned = cone(reflected, CONE, draw, rand);
    let k = draw() as f32;
    if b.made.ricochets && dot(d, turned) > k * TEST_UNIT + 0.5 + p {
        // 2.4.
        let e = (1.0 - f64::from(dot(d, n).abs()) * f64::from(settings.energy_factor)) as f32;
        let e = if e < 0.0 {
            0.0
        } else if e > settings.energy_limit {
            settings.energy_limit
        } else {
            e
        };
        b.direction = turned;
        b.position = point;
        b.ricochet = true;
        b.speed = (1.0 - factor) * old * e;
        out.impulse = (1.0 - b.speed / old) * impulse * r;
    } else if p >= 1.0 {
        // 2.5.
        b.speed = factor * old;
        let q = 1.0 - b.speed / old;
        out.impulse = impulse * q * r;
        b.position = add(b.position, scale(d, PIERCE_STEP));
        b.direction = deviate(d, q * DEVIATION, draw);
    } else {
        // 2.6.
        b.speed = 0.0;
        out.impulse = impulse * r;
    }
    out
}

/// The basis vector **u** of unit `r` (2.7 step 4).
fn basis(r: Vec3) -> Vec3 {
    let [x, y, z] = r;
    if x.abs() < y.abs() {
        let l = (y * y + z * z).sqrt();
        [0.0, z / l, -y / l]
    } else {
        let l = (z * z + x * x).sqrt();
        [-z / l, 0.0, x / l]
    }
}

/// **The cone** (2.7): `r` turned at random within half-angle `a`.
// TODO(#1727): which C runtime generator state the sign's `rand` draws
// from is not stated; the caller's stands in.
pub fn cone(r: Vec3, a: f32, draw: &mut dyn FnMut() -> u32, rand: &mut dyn FnMut() -> u32) -> Vec3 {
    let angle = normal_deviate(a / 3.0, draw, rand).clamp(-a, a);
    let phi = draw() as f32 * HALF_TURN;
    let t = f64::from(angle).tan() as f32;
    let u = basis(r);
    let v = cross(u, r);
    let (s, c) = (f64::from(phi).sin() as f32, f64::from(phi).cos() as f32);
    unit(add(add(r, scale(u, s * t)), scale(v, c * t)))
}

/// **The deviation** (2.8): `d` deviated at random within angle `b`.
pub fn deviate(d: Vec3, b: f32, draw: &mut dyn FnMut() -> u32) -> Vec3 {
    let (k1, k2) = (draw() as f32, draw() as f32);
    let z = f64::from(k1 * HALF_TURN).cos() as f32;
    let s = (1.0 - z * z).sqrt();
    let phi = f64::from(k2 * TURN);
    let w = [phi.cos() as f32 * s, phi.sin() as f32 * s, z];
    let k3 = draw() as f32;
    // On the x87 unit: the x and y sums take t unrounded.
    let t = f64::from(b).tan() * f64::from(k3) * f64::from(UNIT);
    let sum = |i: usize| (f64::from(d[i]) + f64::from(w[i]) * t) as f32;
    unit([sum(0), sum(1), d[2] + w[2] * t as f32])
}

/// The placement of a contact's particle effects (4.6): axes **i** =
/// **u** × **n**, **j** = **u**, **k** = **n** with **u** from unit **n**
/// as 2.7 step 4 makes it, the origin `point`.
pub fn placement(n: Vec3, point: Vec3) -> Matrix {
    let n = unit(n);
    let u = basis(n);
    let i = cross(u, n);
    [
        [i[0], i[1], i[2], 0.0],
        [u[0], u[1], u[2], 0.0],
        [n[0], n[1], n[2], 0.0],
        [point[0], point[1], point[2], 1.0],
    ]
}

/// A mark (4.3, 4.4): item `item` of pair `pair`'s mark list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A static surface mark at `point` on level triangle `triangle`.
    Triangle {
        pair: usize,
        item: usize,
        triangle: u32,
        point: Vec3,
        size: f32,
    },
    /// A mark on object `id`'s skeletal model at `point`, facing along
    /// `direction`.
    Object {
        id: u16,
        pair: usize,
        item: usize,
        point: Vec3,
        direction: Vec3,
        size: f32,
    },
}

/// The collide sound played (4.5): item `item` of pair `pair`'s collide
/// list, its own (not a copy), played at `point`, not looped, without
/// delay, owned by `holder`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub pair: usize,
    pub item: usize,
    pub point: Vec3,
    pub holder: u16,
}

/// A particle effect made and started (4.6, 4.7), placed by `placement`
/// with no velocity.
#[derive(Clone, Debug, PartialEq)]
pub struct Particles {
    pub name: String,
    pub placement: Matrix,
}

/// A contact's **effects** (section 4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub mark: Option<Mark>,
    pub sound: Option<Sound>,
    /// The pair's particle effect (4.6).
    pub particles: Option<Particles>,
    /// The explosive round's effect (4.7).
    pub explosion: Option<Particles>,
}

/// The material pair of a contact as the caller finds it (4.1): its
/// index, list lengths and particle effect names.
#[derive(Clone, Copy, Debug)]
pub struct Pair<'a> {
    pub index: usize,
    pub lists: PairLists,
    pub particles: &'a [String],
}

/// 4.3 – 4.7: the effects of handed-over `contact`, with its material
/// pair `pair` (none: no pair), whether its material is dynamic
/// (`dynamic`), drawing from the shared generator `draw` (an item of a
/// list of *c* is draw mod *c*), in the order of 4.7. The exceptions of
/// 4.2 are the caller's.
pub fn effects(
    contact: &Contact,
    pair: Option<Pair<'_>>,
    dynamic: bool,
    settings: &ImpactSettings,
    draw: &mut dyn FnMut() -> u32,
) -> Effects {
    let mut out = Effects::default();
    let b = &contact.bullet;
    let mut pick = |c: usize| draw() as usize % c;
    let d = b.direction;
    // 4.6: the effects' direction.
    let n = match contact.struck {
        Struck::Triangle(_) => contact.response.normal,
        Struck::Object { .. } => d.map(|c| -c),
    };
    if let Some(pair) = pair {
        let size = b.made.wm_size;
        if pair.lists.marks > 0 {
            let item = pick(pair.lists.marks);
            out.mark = Some(match contact.struck {
                // 4.3.
                Struck::Triangle(triangle) => Mark::Triangle {
                    pair: pair.index,
                    item,
                    triangle,
                    point: contact.point,
                    size,
                },
                // 4.4: 1 cm short of the point along the ray.
                Struck::Object { id, .. } => Mark::Object {
                    id,
                    pair: pair.index,
                    item,
                    point: add(b.position, scale(d, contact.distance - 0.01)),
                    direction: d,
                    size,
                },
            });
        }
        // 4.5.
        if pair.lists.sounds > 0 {
            out.sound = Some(Sound {
                pair: pair.index,
                item: pick(pair.lists.sounds),
                point: contact.point,
                holder: b.made.holder,
            });
        }
        // 4.6.
        if pair.lists.particles > 0 {
            let item = pick(pair.lists.particles);
            out.particles = pair.particles.get(item).map(|name| Particles {
                name: name.clone(),
                placement: placement(n, contact.point),
            });
        }
    }
    // 4.7. TODO(#1846): an empty list is not stated; ours makes none.
    let names = &settings.explode_particles;
    if b.made.explosive && !dynamic && !names.is_empty() {
        out.explosion = Some(Particles {
            name: names[pick(names.len())].clone(),
            placement: placement(n, contact.point),
        });
    }
    out
}

/// **The hit** an object contact makes (5.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub target: u16,
    /// *H* (2.2).
    pub power: f32,
    /// *d* as the bullet reached the contact.
    pub direction: Vec3,
    pub hitter: u16,
    pub weapon: u16,
    /// The bone of the element hit.
    pub bone: u16,
    /// The contact point in the world: the receiver takes it into the hit
    /// bone's frame (5.2).
    pub point: Vec3,
    pub impulse: f32,
    pub hit_type: u8,
    /// Sent only with type 8 (`fire_wound`); 0 otherwise.
    pub armour_piercing: f32,
    /// `BF` 6.
    pub aimed: bool,
}

/// 5.1, 5.2: the hit of handed-over `contact`, for an object contact of a
/// bullet with its hit flag set.
pub fn hit(contact: &Contact) -> Option<Hit> {
    let Struck::Object { id, bone } = contact.struck else {
        return None;
    };
    let b = &contact.bullet;
    b.made.hit.then_some(Hit {
        target: id,
        power: contact.response.power,
        direction: b.direction,
        hitter: b.made.holder,
        weapon: b.made.weapon,
        bone,
        point: contact.point,
        impulse: contact.response.impulse,
        hit_type: b.made.hit_type,
        armour_piercing: if b.made.hit_type == FIRE_WOUND {
            b.made.k_ap
        } else {
            0.0
        },
        aimed: b.made.aimed,
    })
}

#[cfg(test)]
mod tests;
