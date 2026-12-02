// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Bullets in flight (docs/behavior/bullet-flight.md, WP-6, cited by
//! section): the bullets and their settings (1), the update with its steps
//! per frame and the hand-over (2), one step's ray, contacts and motion
//! (3), the objects' pre-test with the hit probability (4) and the
//! contacts recorded (5). The aimed flag only travels with the bullet (6).
//!
//! What the flight meets is the caller's ([`FlightWorld`]): the level
//! mesh, the objects a ray offers and their bone elements, the values of
//! the hit probability and the impact response at a contact (WP-7). Only
//! single play is here: the air resistance is `air_resistance_k` (3.5).
//! Making a bullet and the update exclude each other by running on one
//! thread (2.1).

use std::io;

use crate::collision::CollisionWorld;
use crate::collision::geometry::{Vec3, add, dot, scale, sub};
use crate::config::{Config, value};
use crate::particles::collision::front_hit;
use crate::particles::random::Shared;

use super::Bullet;
use super::impacts::Response;

/// `[bullet_manager]`'s keys (1.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlightSettings {
    /// `time_step`, milliseconds.
    pub time_step: u32,
    /// `gravity_const`, m/s².
    pub gravity: f32,
    /// `air_resistance_k`.
    pub air_resistance: f32,
    /// `min_bullet_speed`, m/s.
    pub min_speed: f32,
    /// `hit_probability_max_dist`, metres.
    pub hit_probability_max_dist: f32,
}

impl FlightSettings {
    /// `[bullet_manager]` of `system`; a missing key is an error of reading
    /// the configuration (ltx-config.md).
    pub fn read(system: &Config) -> io::Result<Self> {
        let s = |key: &str| system.read("bullet_manager", key);
        Ok(Self {
            time_step: value::int(s("time_step")?) as u32,
            gravity: value::float(s("gravity_const")?),
            air_resistance: value::float(s("air_resistance_k")?),
            min_speed: value::float(s("min_bullet_speed")?),
            hit_probability_max_dist: value::float(s("hit_probability_max_dist")?),
        })
    }

    /// The step's time *dt*, seconds (3.1): formed in floating point,
    /// stored as single precision.
    pub fn dt(&self) -> f32 {
        (f64::from(self.time_step) * 0.001) as f32
    }
}

/// A weapon section's `hit_probability_gd_novice`, `_gd_stalker`,
/// `_gd_veteran` and `_gd_master`, each 1 when absent (4.4, values); an
/// error without the section.
pub fn weapon_hit_probabilities(system: &Config, section: &str) -> io::Result<[f32; 4]> {
    let s = system.section(section).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("no section [{section}]"),
        )
    })?;
    Ok(
        ["gd_novice", "gd_stalker", "gd_veteran", "gd_master"].map(|d| {
            let key = format!("hit_probability_{d}");
            s.get(&key).flatten().map_or(1.0, value::float)
        }),
    )
}

/// A bullet in flight (1.2).
#[derive(Clone, Debug, PartialEq)]
pub struct FlyingBullet {
    /// The bullet as handed: its origin, start speed, greatest distance
    /// (`distance`), holder and weapon ids, hit values, round values and
    /// aimed flag.
    pub made: Bullet,
    pub position: Vec3,
    /// A unit vector.
    pub direction: Vec3,
    pub speed: f32,
    /// The flown distance.
    pub flown: f32,
    /// The device's frame number when it was made.
    pub fired_frame: u64,
    /// Set by WP-7's impact response (3.4).
    pub ricochet: bool,
    /// Set after its first ray (3.4; clear at creation, #1723's gap).
    pub stepped: bool,
    /// Its removal is recorded (2.2 step 3).
    pub ended: bool,
}

impl FlyingBullet {
    /// A new bullet of `made` in frame `frame` (1.2).
    pub fn new(made: Bullet, frame: u64) -> Self {
        let d = made.direction;
        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let direction = if l > 0.0 { d.map(|c| c / l) } else { d };
        Self {
            position: made.origin,
            direction,
            speed: made.speed,
            flown: 0.0,
            fired_frame: frame,
            ricochet: false,
            stepped: false,
            ended: false,
            made,
        }
    }

    /// The greatest distance.
    pub fn greatest(&self) -> f32 {
        self.made.distance
    }
}

/// What a contact touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    /// A triangle of the level mesh, by index.
    Triangle(u32),
    /// A bone element of object `id`.
    Object { id: u16, bone: u16 },
}

/// A recorded contact (5.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub point: Vec3,
    /// The distance along the bullet's ray to the point (5.1).
    pub distance: f32,
    pub struck: Struck,
    /// The material's index in the game materials (`gamemtl.xr`).
    pub material: u32,
    /// For an object, the centre of the struck bone element's shape as
    /// placed (bullet-impacts.md 2.1).
    pub centre: Option<Vec3>,
    /// The bullet as it reached the contact.
    pub bullet: FlyingBullet,
    /// What the impact response kept (bullet-impacts.md 2).
    pub response: Response,
}

/// A whine requested (4.6): played by S20's rules (TODO(#143)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Whine {
    pub point: Vec3,
    /// The sound's owner, the bullet's holder.
    pub holder: u16,
    pub hit_type: u8,
}

/// A living player or stalker (4.2), which the pre-test tests further.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Living {
    Player,
    Stalker,
}

/// An object a ray offers (3.2 step 2: one whose collision form is of the
/// skeleton kind).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub id: u16,
    /// The caller's own index of it, handed back to
    /// [`FlightWorld::elements`].
    pub key: usize,
    /// For a living creature with health above 0 that is the player or a
    /// stalker (4.2): which, and its collision form's bounding sphere
    /// (centre, radius) placed by its transform (4.3).
    pub living: Option<(Living, [f32; 4])>,
}

/// A bone element a ray enters (3.2 step 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementHit {
    pub distance: f32,
    pub bone: u16,
    /// The centre of the element's shape as placed.
    pub centre: Vec3,
    /// The bone's material's index in the game materials (5.3).
    pub material: u32,
}

/// What the flight meets.
pub trait FlightWorld {
    /// The level mesh (3.2 step 1) and its bounding box (3.5 step 2).
    fn level(&self) -> Option<&CollisionWorld>;
    /// The objects the ray from `o` along the unit `d` for `s` metres
    /// offers (`PC` 3.3), into `out`.
    fn targets(&self, o: Vec3, d: Vec3, s: f32, out: &mut Vec<Target>);
    /// Every bone element of `target` the ray enters from outside at a
    /// distance 0 ≤ *t* ≤ `s`, into `out`.
    fn elements(&self, target: &Target, o: Vec3, d: Vec3, s: f32, out: &mut Vec<ElementHit>);
    /// `hit_probability_factor` of holder `holder` when it is a stalker,
    /// else 1 (4.4 step 1).
    fn holder_factor(&self, holder: u16) -> f32;
    /// `hit_probability_gd_novice` of weapon `weapon` when the id names a
    /// weapon object (a firearm or the knife), else `None` (4.4 step 2).
    fn weapon_hit_probability(&self, weapon: u16) -> Option<f32>;
    /// The player's hit probability (4.4, values).
    fn player_hit_probability(&self) -> f32;
    /// WP-7's impact response at recorded `contact`, applied at once: it
    /// may change the bullet's speed, direction and position, stop it or
    /// set its ricochet mark (5.4). What it returns is kept in the record.
    fn respond(&mut self, contact: &Contact, bullet: &mut FlyingBullet) -> Response;
}

/// 1/32767 as the nearest `f32` (4.4 step 3).
const UNIT: f32 = (1.0 / 32767.0) as f32;

/// The holder's own bullets pass it below this flown distance (4.1).
const SHOOTER_DISTANCE: f32 = 3.0;

/// The shortest distance a step moves (3.3).
const LEAST_MOVE: f32 = 0.001;

/// Material factor 0 this close to 1 is passed unrecorded (5.2).
const IGNORED_FACTOR: f32 = 1e-5;

/// One hit of a step's ray (3.2).
#[derive(Clone, Copy, Debug)]
struct Hit {
    distance: f32,
    struck: Struck,
    /// An object element's material; a triangle's is the level's.
    material: u32,
    /// An object element's centre.
    centre: Option<Vec3>,
}

/// The bullets with the contacts and removals their update recorded
/// (sections 1–5).
#[derive(Clone, Debug)]
pub struct BulletFlight {
    pub settings: FlightSettings,
    /// In the order made.
    bullets: Vec<FlyingBullet>,
    /// The milliseconds kept for the next update (2.2 step 1).
    remainder: u32,
    contacts: Vec<Contact>,
    whines: Vec<Whine>,
    /// Working lists, kept between steps.
    hits: Vec<Hit>,
    targets: Vec<Target>,
    elements: Vec<ElementHit>,
}

impl BulletFlight {
    pub fn new(settings: FlightSettings) -> Self {
        Self {
            settings,
            bullets: Vec::new(),
            remainder: 0,
            contacts: Vec::new(),
            whines: Vec::new(),
            hits: Vec::new(),
            targets: Vec::new(),
            elements: Vec::new(),
        }
    }

    /// The bullets, as the hand-over left them, with those the frame made
    /// since (WP-8 draws tracers of the stepped ones).
    pub fn bullets(&self) -> &[FlyingBullet] {
        &self.bullets
    }

    /// A bullet made in device frame `frame` (1.2).
    pub fn fire(&mut self, bullet: Bullet, frame: u64) {
        self.bullets.push(FlyingBullet::new(bullet, frame));
    }

    /// Every bullet and every unhanded contact and removal discarded
    /// (2.3); the kept milliseconds are left (unestablished).
    pub fn clear(&mut self) {
        self.bullets.clear();
        self.contacts.clear();
        self.whines.clear();
    }

    /// The **hand-over** (2.1 step 1): the recorded removals take their
    /// bullets out of the list, and the contacts recorded by the previous
    /// update are handed on (to WP-7's hit and effects).
    pub fn hand_over(&mut self) -> Vec<Contact> {
        self.bullets.retain(|b| !b.ended);
        std::mem::take(&mut self.contacts)
    }

    /// The whines requested since last taken (4.6).
    pub fn take_whines(&mut self) -> Vec<Whine> {
        std::mem::take(&mut self.whines)
    }

    /// The **bullet update** (2.2) in device frame `frame`, the global
    /// timer having advanced `advanced` ms in it; draws of the shared
    /// generator from `random`.
    pub fn update(
        &mut self,
        advanced: u32,
        frame: u64,
        world: &mut impl FlightWorld,
        random: &Shared,
    ) {
        let t = advanced.wrapping_add(self.remainder);
        // A `time_step` of 0 gives no steps (unestablished: the original
        // divides by it).
        let n = t.checked_div(self.settings.time_step).unwrap_or(0);
        self.remainder = t.checked_rem(self.settings.time_step).unwrap_or(0);
        for i in (0..self.bullets.len()).rev() {
            let fired = self.bullets[i].fired_frame;
            let m = if fired == frame {
                1
            } else if fired.wrapping_add(1) == frame && n > 0 {
                n - 1
            } else {
                n
            };
            for _ in 0..m {
                if self.bullets[i].ended {
                    break;
                }
                let mut bullet = self.bullets[i].clone();
                self.step(&mut bullet, world, random);
                self.bullets[i] = bullet;
            }
        }
    }

    /// **One step** (section 3) of `b`.
    fn step(&mut self, b: &mut FlyingBullet, world: &mut impl FlightWorld, random: &Shared) {
        let st = self.settings;
        let dt = st.dt();
        // 3.1.
        let s = (b.speed * dt).min(b.greatest() - b.flown);
        // 3.2.
        b.ricochet = false;
        let (o, d) = (b.position, b.direction);
        self.hits.clear();
        if let Some(level) = world.level() {
            level.ray_nearest(o, d, s, |t| {
                if let Some(at) = front_hit(o, d, &level.corners(t)).filter(|&at| at <= s) {
                    self.hits.push(Hit {
                        distance: at,
                        struck: Struck::Triangle(t),
                        material: level.material_index(t),
                        centre: None,
                    });
                }
                None
            });
        }
        self.targets.clear();
        world.targets(o, d, s, &mut self.targets);
        // Every pre-test before any contact.
        let mut passed = std::mem::take(&mut self.targets);
        passed.retain(|target| self.pretest(b, target, s, world, random));
        for target in &passed {
            self.elements.clear();
            world.elements(target, o, d, s, &mut self.elements);
            for e in &self.elements {
                self.hits.push(Hit {
                    distance: e.distance,
                    struck: Struck::Object {
                        id: target.id,
                        bone: e.bone,
                    },
                    material: e.material,
                    centre: Some(e.centre),
                });
            }
        }
        self.targets = passed;
        // Nearest first; the order of equal distances is unestablished
        // (ours: the level mesh's in the order offered, then the objects').
        self.hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        let mut last: Option<(f32, bool)> = None;
        let hits = std::mem::take(&mut self.hits);
        for (k, hit) in hits.iter().enumerate() {
            if k > 0 && (b.speed < st.min_speed || b.ricochet) {
                break;
            }
            let ignored = self.contact(b, hit, world);
            last = Some((hit.distance, ignored));
        }
        self.hits = hits;
        // 3.3.
        let a = match last {
            Some((at, false)) => at,
            _ => s,
        }
        .max(LEAST_MOVE);
        // 3.4.
        b.stepped = true;
        if !b.ricochet {
            // 3.5.
            if !self.motion(b, d, a, world.level()) {
                b.ended = true;
                return;
            }
        }
        if b.speed < st.min_speed {
            b.ended = true;
        }
    }

    /// 3.5 steps 1 to 4 with `d0` the direction at the step's start and
    /// `a` the distance moved; `false` when the bullet ends.
    fn motion(
        &self,
        b: &mut FlyingBullet,
        d0: Vec3,
        a: f32,
        level: Option<&CollisionWorld>,
    ) -> bool {
        let st = self.settings;
        let dt = st.dt();
        b.position = add(b.position, scale(d0, a));
        b.flown += a;
        if b.flown >= b.greatest() {
            return false;
        }
        if let Some(level) = level {
            let (p, lo, hi) = (b.position, level.bbox_min, level.bbox_max);
            if p[0] < lo[0] || p[0] > hi[0] || p[1] < lo[1] || p[2] < lo[2] || p[2] > hi[2] {
                return false;
            }
        }
        let mut v = scale(b.direction, b.speed);
        let f = -(st.air_resistance * dt);
        v = add(v, scale(v, f));
        v[1] -= st.gravity * dt;
        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        b.speed = speed;
        b.direction = v.map(|c| c / speed);
        true
    }

    /// The **pre-test** (section 4) of `target` for `b`'s ray of length
    /// `s`: whether it passes.
    fn pretest(
        &mut self,
        b: &FlyingBullet,
        target: &Target,
        s: f32,
        world: &impl FlightWorld,
        random: &Shared,
    ) -> bool {
        let holder = b.made.holder;
        // 4.1 (the ricochet mark is always clear here).
        if target.id == holder && b.flown < SHOOTER_DISTANCE {
            return false;
        }
        // 4.2.
        let Some((living, sphere)) = target.living.filter(|_| target.id != holder) else {
            return true;
        };
        // 4.3.
        let Some(d) = sphere_distance(b.position, b.direction, sphere, s) else {
            return false;
        };
        match living {
            // 4.5.
            Living::Stalker => {
                self.whine(b, d);
                true
            }
            // 4.4.
            Living::Player => {
                let f = world.holder_factor(holder);
                let (p, k) = match world.weapon_hit_probability(b.made.weapon) {
                    Some(p) => {
                        let k = ((b.flown + d) / self.settings.hit_probability_max_dist).min(1.0);
                        (p, k)
                    }
                    None => (world.player_hit_probability(), 1.0),
                };
                let threshold = (k * p + (1.0 - k)) * f;
                let u = random.next_k() as f32 * UNIT;
                let enters = u <= threshold && {
                    self.elements.clear();
                    world.elements(target, b.position, b.direction, s, &mut self.elements);
                    !self.elements.is_empty()
                };
                if !enters {
                    self.whine(b, d);
                }
                enters
            }
        }
    }

    /// A whine requested at distance `d` along `b`'s ray (4.6).
    fn whine(&mut self, b: &FlyingBullet, d: f32) {
        self.whines.push(Whine {
            point: add(b.position, scale(b.direction, d)),
            holder: b.made.holder,
            hit_type: b.made.hit_type,
        });
    }

    /// `hit` made a **contact** (section 5) of `b`; whether it was an
    /// ignored one (5.2).
    fn contact(&mut self, b: &mut FlyingBullet, hit: &Hit, world: &mut impl FlightWorld) -> bool {
        // 5.1.
        let point = add(b.position, scale(b.direction, hit.distance));
        // 5.2.
        if let Struck::Triangle(t) = hit.struck
            && let Some(level) = world.level()
            && (level.material(t).factors[0] - 1.0).abs() < IGNORED_FACTOR
        {
            return true;
        }
        // 5.4.
        let mut contact = Contact {
            point,
            distance: hit.distance,
            struck: hit.struck,
            material: hit.material,
            centre: hit.centre,
            bullet: b.clone(),
            response: Response::default(),
        };
        contact.response = world.respond(&contact, b);
        self.contacts.push(contact);
        false
    }
}

/// 4.3: the distance along the ray from `o` along the unit `d` at which
/// its line enters `sphere` (where it leaves it, from inside), at most
/// `s`; `None` when the line misses it or it lies wholly behind `o`.
pub fn sphere_distance(o: Vec3, d: Vec3, sphere: [f32; 4], s: f32) -> Option<f32> {
    let [x, y, z, r] = sphere;
    let to = sub([x, y, z], o);
    let along = dot(to, d);
    let c = dot(to, to) - r * r;
    let disc = along * along - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    let (enter, leave) = (along - root, along + root);
    if leave < 0.0 {
        return None;
    }
    let at = if enter >= 0.0 { enter } else { leave };
    Some(at.min(s))
}

#[cfg(test)]
mod tests;
