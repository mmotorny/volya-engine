// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! What a creature sees (docs/behavior/creature-vision.md, CH-13; section
//! numbers are its): the parameter sets and the eye's values a creature
//! reads (2.2), the effective range and field of view (3.2), the trace
//! step's visibility value of a sight record (4.5), the accumulation over
//! the not-yet records and the test of one object (5.2 – 5.4). The seen
//! records the accumulation fills are the group's memory
//! ([`crate::creature_memory`]); the sight pass's queries of the level and
//! the objects are the engine's.

use volya_engine_formats::ltx::{Config, value};

use crate::creature_memory::{GroupMemory, Place};

/// A parameter set (2.2): the nine keys of 1.1 and `still_visible_time`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisionSet {
    pub min: f32,
    pub max: f32,
    pub threshold: f32,
    pub always: f32,
    pub quant: f32,
    pub decrease: f32,
    pub velocity: f32,
    pub luminosity: f32,
    pub transparency: f32,
    /// `still_visible_time`, ms; 0 when absent.
    pub still: u32,
}

/// The nine keys of a set, in [`VisionSet`]'s order (1.1).
const SET_KEYS: [&str; 9] = [
    "min_view_distance",
    "max_view_distance",
    "visibility_threshold",
    "always_visible_distance",
    "time_quant",
    "decrease_value",
    "velocity_factor",
    "luminocity_factor",
    "transparency_threshold",
];

/// A key read without a presence test: a missing section or key is the
/// report's description (ltx-config's fatal read).
fn required<'a>(system: &'a Config, section: &str, key: &str) -> Result<&'a str, String> {
    let Some(found) = system.section(section) else {
        return Err(format!("Can't open section '{section}'"));
    };
    match found.get(key) {
        Some(v) => Ok(v.unwrap_or("")),
        None => Err(format!("Can't find variable {key} in [{section}]")),
    }
}

impl VisionSet {
    /// The set of `section` (2.2): the nine keys without a presence test
    /// or default, `still_visible_time` as an integer when present.
    pub fn read(system: &Config, section: &str) -> Result<Self, String> {
        let mut v = [0.0f32; 9];
        for (slot, key) in v.iter_mut().zip(SET_KEYS) {
            *slot = value::float(required(system, section, key)?);
        }
        let still = system
            .get(section, "still_visible_time")
            .flatten()
            .map_or(0, |s| value::int(s) as u32);
        let [
            min,
            max,
            threshold,
            always,
            quant,
            decrease,
            velocity,
            luminosity,
            transparency,
        ] = v;
        Ok(VisionSet {
            min,
            max,
            threshold,
            always,
            quant,
            decrease,
            velocity,
            luminosity,
            transparency,
            still,
        })
    }
}

/// A creature's vision parameters (2.2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisionParams {
    pub free: VisionSet,
    /// The danger set: a stalker's; a monster has none in use.
    pub danger: Option<VisionSet>,
    /// The eye's raw field of view, degrees, and range, metres
    /// (`eye_fov`, `eye_range`; X 7.4's `set_fov`, `set_range` overwrite
    /// them).
    pub eye_fov: f32,
    pub eye_range: f32,
    /// The raw `eye_range` as read, *R*ₑ of 3.2.
    pub section_range: f32,
    pub far_plane_factor: f32,
    pub fog_density_factor: f32,
}

impl VisionParams {
    /// What a creature of `section` reads at load (2.2): a stalker its
    /// free and danger sets from the sections its `vision_free_section`
    /// and `vision_danger_section` name, a monster one set from its own
    /// section; the eye's `eye_fov` and `eye_range` without defaults;
    /// `far_plane_factor`, `fog_density_factor` with the defaults 1.0 and
    /// 0.05. The two section names are read as the nine keys are (their
    /// absence is unestablished; every stalker section has them, 1.1).
    pub fn read(system: &Config, section: &str, stalker: bool) -> Result<Self, String> {
        let (free, danger) = if stalker {
            let free = required(system, section, "vision_free_section")?.trim();
            let danger = required(system, section, "vision_danger_section")?.trim();
            (
                VisionSet::read(system, free)?,
                Some(VisionSet::read(system, danger)?),
            )
        } else {
            (VisionSet::read(system, section)?, None)
        };
        let eye_fov = value::float(required(system, section, "eye_fov")?);
        let eye_range = value::float(required(system, section, "eye_range")?);
        let or = |key, default| {
            system
                .get(section, key)
                .flatten()
                .map_or(default, value::float)
        };
        Ok(VisionParams {
            free,
            danger,
            eye_fov,
            eye_range,
            section_range: eye_range,
            far_plane_factor: or("far_plane_factor", 1.0),
            fog_density_factor: or("fog_density_factor", 0.05),
        })
    }

    /// The set in force (2.2): the danger set while a stalker's mental
    /// state is danger, else the free set.
    pub fn in_force(&self, mental_danger: bool) -> &VisionSet {
        match (&self.danger, mental_danger) {
            (Some(d), true) => d,
            _ => &self.free,
        }
    }

    /// The effective pair (*r*, φ) of `r0`, `fov0` (3.2): a held item's
    /// range and fov factors when they apply (step 1, the caller's test),
    /// then the weather's far plane `far` and fog density `fog`.
    pub fn effective(
        &self,
        r0: f32,
        fov0: f32,
        item: Option<(f32, f32)>,
        far: f32,
        fog: f32,
    ) -> (f32, f32) {
        let (r0, fov0) = match item {
            Some((kr, kf)) => (r0 * kr, fov0 * kf),
            None => (r0, fov0),
        };
        let re = self.section_range;
        let r = (1.0 / (self.fog_density_factor * fog + 1.0))
            * (re.min(self.far_plane_factor * far) / re)
            * r0;
        (r, fov0)
    }
}

/// The trace step's new visibility value of a sight record (4.5 steps 4,
/// 5): `clear` when the eye and the vis point are within 0.001 m of each
/// other or the transparency between them is at least the set's; `dt` the
/// seconds since the previous trace step.
pub fn traced_value(value: f32, clear: bool, dt: f32) -> f32 {
    let step = 1000.0 * dt;
    if clear {
        (value + step).clamp(-0.5, 1.0)
    } else {
        (value - step).clamp(-0.5, 1.0)
    }
}

/// A record's value with which an object new to the kept list starts (4.5).
pub const NEW_SIGHT_VALUE: f32 = -1e-7;

/// Whether a sight record's value puts its object in sight (4.5: its sign
/// bit clear).
pub fn in_sight(value: f32) -> bool {
    !value.is_sign_negative()
}

/// The point offset a blocked trace draws (4.5 step 5) from the
/// generator's state `x`, which it advances by two draws.
pub fn point_offset(x: &mut u32) -> [f32; 3] {
    let mut draw = || {
        *x = x.wrapping_mul(214_013).wrapping_add(2_531_011);
        ((*x >> 16) & 0x7FFF) as f32
    };
    let n1 = draw();
    let n2 = draw();
    let z = (n1 * std::f32::consts::PI / 32_767.0).cos();
    let b = n2 * 2.0 * std::f32::consts::PI / 32_767.0;
    let s = (1.0 - z * z).max(0.0).sqrt();
    [b.cos() * s * 0.7, b.sin() * s * 0.7, z * 0.7]
}

/// Multiplies the transparency of the hits along a segment (4.6 step 3):
/// `hits` sorted nearest first, each its visual transparency; handling
/// stops at the first after which the product is at most `tau`.
pub fn transparency(hits: impl IntoIterator<Item = f32>, tau: f32) -> f32 {
    let mut t = 1.0f32;
    for h in hits {
        t *= h;
        if t <= tau {
            break;
        }
    }
    t
}

/// A not-yet record (5.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotYet {
    pub object: u16,
    pub value: f32,
    /// Now at its last change.
    pub time: u32,
    /// The time of the object's position history it last saw (5.4).
    pub stamp: u32,
}

/// An object as the memory eye finds it (5.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sighted {
    pub object: u16,
    /// From the memory eye's position to the object's centre.
    pub distance: f32,
    /// The angle between the eye's direction and the direction to it.
    pub angle: f32,
    /// Its light factor λ (5.5).
    pub light: f32,
    pub destroying: bool,
}

/// The reach *R* (5.3) of the effective pair (`r`, `fov` in radians) at
/// `angle`.
pub fn reach(set: &VisionSet, r: f32, fov: f32, angle: f32) -> f32 {
    let half = fov / 2.0;
    let a = angle.clamp(0.0, half);
    r * (set.min + (set.max - set.min) * (1.0 - a / half))
}

/// The angle between the unit `direction` and `to` (5.3: arccos of the dot
/// product clamped to ±0.99999); 0 when `to` has no length.
pub fn angle_to(direction: [f32; 3], to: [f32; 3]) -> f32 {
    let len = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
    if len <= 0.0 {
        return 0.0;
    }
    let dot = (direction[0] * to[0] + direction[1] * to[1] + direction[2] * to[2]) / len;
    dot.clamp(-0.99999, 0.99999).acos()
}

/// The speed as seen (5.4) of an object with position history `history`
/// (time ms, position; the last the latest) against a not-yet record's
/// `stamp`; with the stamp the record then takes (the second-to-last
/// record's time).
pub fn seen_speed(history: &[([f32; 3], u32)], stamp: Option<u32>) -> (f32, Option<u32>) {
    let n = history.len();
    if n < 2 {
        return (0.0, stamp);
    }
    let (p2, t2) = history[n - 2];
    let (p1, t1) = history[n - 1];
    if stamp == Some(t2) {
        return (0.0, stamp);
    }
    let d = [p1[0] - p2[0], p1[1] - p2[1], p1[2] - p2[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (len / (0.001 * t1 as f32 - 0.001 * t2 as f32), Some(t2))
}

/// A creature's not-yet records and the time of its last update (5.1, 5.2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisualMemory {
    pub not_yet: Vec<NotYet>,
    /// The vision flag (5.2 step 1, X 7.4 `enable_vision`): on by default.
    pub enabled: bool,
    /// The time of its last update (5.2 step 2).
    pub updated_at: u32,
}

impl VisualMemory {
    pub fn new() -> Self {
        VisualMemory {
            enabled: true,
            ..Default::default()
        }
    }

    /// The test of one object (5.3), `r`, `fov` (radians) the effective
    /// pair of the raw eye, `dt` seconds, `history` the object's position
    /// history: whether it passes.
    pub fn test(
        &mut self,
        set: &VisionSet,
        (r, fov): (f32, f32),
        o: &Sighted,
        history: &[([f32; 3], u32)],
        dt: f32,
        now: u32,
    ) -> bool {
        if o.destroying {
            return false;
        }
        let reach = reach(set, r, fov, o.angle);
        let found = self.not_yet.iter().position(|n| n.object == o.object);
        if o.distance > reach {
            let Some(i) = found else {
                return false;
            };
            let n = &mut self.not_yet[i];
            n.value -= set.decrease;
            if n.value < 0.0 {
                n.value = 0.0;
            } else {
                n.time = now;
            }
            return n.value >= set.threshold;
        }
        let stamp = found.map(|i| self.not_yet[i].stamp);
        let (speed, stamp) = seen_speed(history, stamp);
        let increment = if set.always + 0.001 >= reach {
            set.threshold
        } else {
            ((set.velocity * speed + 1.0) / set.quant) * (reach - o.distance) * dt * o.light
                / (reach - set.always)
        };
        let top = set.threshold + 0.001;
        let n = match found {
            Some(i) => {
                let n = &mut self.not_yet[i];
                n.value = (n.value + increment).clamp(0.0, top);
                n
            }
            None => {
                self.not_yet.push(NotYet {
                    object: o.object,
                    value: increment.clamp(0.0, top),
                    time: now,
                    stamp: 0,
                });
                self.not_yet.last_mut().expect("just pushed")
            }
        };
        n.time = now;
        if let Some(s) = stamp {
            n.stamp = s;
        }
        n.value >= set.threshold
    }
}

/// An object in sight with its position history and the places a
/// recording takes (object's, own).
pub type InSight<'a> = (Sighted, &'a [([f32; 3], u32)], Place, Place);

/// A seer's update of the seen records (5.2 steps 1 – 5): `bit` its member
/// bit, `in_sight` the objects in sight in the order of the sight records,
/// each with its position history and the places a recording takes
/// (object's, own), `capacity` its `DynamicObjectsCount`.
#[allow(clippy::too_many_arguments)]
pub fn update(
    memory: &mut VisualMemory,
    group: &mut GroupMemory,
    bit: u32,
    capacity: i32,
    set: &VisionSet,
    pair: (f32, f32),
    in_sight: &[InSight<'_>],
    dt: f32,
    now: u32,
) {
    if !memory.enabled {
        return;
    }
    memory.updated_at = now;
    for r in &mut group.seen {
        if r.record.level_time.wrapping_add(set.still) < now {
            r.visible &= !bit;
        }
    }
    for (o, history, object_place, own_place) in in_sight {
        if memory.test(set, pair, o, history, dt, now) {
            group.record_seen(o.object, bit, capacity, now, *object_place, *own_place);
        }
    }
    for n in &mut memory.not_yet {
        if n.time < now {
            n.value = 0.0;
        }
    }
}

/// 5.2 step 7: the level a creature that is the player's enemy reports for
/// the in-game interface: its not-yet record of the player's value over the
/// threshold, limited to 0 … 1 (0 without one).
pub fn reported_level(memory: &VisualMemory, player: u16, set: &VisionSet) -> f32 {
    memory
        .not_yet
        .iter()
        .find(|n| n.object == player)
        .map_or(0.0, |n| (n.value / set.threshold).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests;
