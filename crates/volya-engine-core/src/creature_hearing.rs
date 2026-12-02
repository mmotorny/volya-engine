// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! How creatures hear (docs/behavior/creature-hearing.md, CH-14; section
//! numbers are its): the loudness of a report at a hearer (2.1 step 6), a
//! stalker's weighting and threshold (3), a monster's tests (4.1) and the
//! monsters' kind numbers (5). The sound system's reports and their
//! delivery to the hearers are TODO(#1811).

use volya_engine_formats::ltx::{Config, value};

/// The AI sound type bits of S1 7.2 these rules test.
pub const WEAPON: u32 = 0x8000_0000;
pub const ITEM: u32 = 0x4000_0000;
pub const MONSTER: u32 = 0x2000_0000;
pub const ANOMALY: u32 = 0x1000_0000;
pub const WORLD: u32 = 0x0800_0000;
pub const WEAPON_SHOOT: u32 = 0x8020_0000;
pub const WEAPON_BULLET_HIT: u32 = 0x8008_0000;
pub const ITEM_HIDE: u32 = 0x4100_0000;

/// Whether `t` has every bit of `bits`.
fn all(t: u32, bits: u32) -> bool {
    t & bits == bits
}

/// The loudness at distance `d` of a report of max AI distance `max` and
/// volume factor `volume` (2.1 step 6), before occlusion: `None` when the
/// hearer is skipped.
pub fn loudness(d: f32, max: f32, volume: f32) -> Option<f32> {
    if d > max {
        return None;
    }
    let p = (1.0 - d / max) * volume;
    (p > 1e-7).then_some(p)
}

/// A stalker's hearing (3.1, 3.2).
#[derive(Clone, Debug, PartialEq)]
pub struct StalkerHearing {
    /// The base threshold *T*₀.
    pub base: f32,
    /// The drop factor *s*.
    pub drop: f32,
    /// The decay period *q*, ms.
    pub quant: u32,
    /// The decay base *f*.
    pub decay: f32,
    /// The kind factors `weapon`, `item`, `npc`, `anomaly`, `world`.
    pub factors: [f32; 5],
    /// The current threshold *T*.
    pub current: f32,
    /// The last time, ms.
    pub last_time: u32,
}

impl Default for StalkerHearing {
    /// The defaults of 3.1.
    fn default() -> Self {
        StalkerHearing {
            base: 0.05,
            drop: 0.0,
            quant: 250,
            decay: 0.95,
            factors: [10.0, 1.0, 1.0, 1.0, 1.0],
            current: 0.05,
            last_time: 0,
        }
    }
}

impl StalkerHearing {
    /// The parameters of `section` (3.1), each its default when absent;
    /// the kind factors from its `sound_perceive_section` (its own section
    /// when absent). At reinitialisation the current threshold is the base.
    pub fn read(system: &Config, section: &str) -> Self {
        let d = StalkerHearing::default();
        let get = |section: &str, key| system.get(section, key).flatten();
        let float = |section: &str, key, default| get(section, key).map_or(default, value::float);
        let perceive = get(section, "sound_perceive_section")
            .map_or(section.to_owned(), |s| s.trim().to_owned());
        let keys = ["weapon", "item", "npc", "anomaly", "world"];
        let mut factors = d.factors;
        for (f, key) in factors.iter_mut().zip(keys) {
            *f = float(&perceive, key, *f);
        }
        let base = float(section, "sound_threshold", d.base);
        StalkerHearing {
            base,
            drop: float(section, "self_sound_factor", d.drop),
            quant: get(section, "self_decrease_quant").map_or(d.quant, |v| value::int(v) as u32),
            decay: float(section, "self_decrease_factor", d.decay),
            factors,
            current: base,
            last_time: 0,
        }
    }

    /// Reinitialisation (3.1): *T* ← *T*₀, the last time 0.
    pub fn reinit(&mut self) {
        self.current = self.base;
        self.last_time = 0;
    }

    /// The perceived loudness of `p` for type `t` (3.2 step 5).
    pub fn weighted(&self, t: u32, p: f32) -> f32 {
        let [weapon, item, npc, anomaly, world] = self.factors;
        let mut p = p;
        if all(t, WEAPON) {
            p *= weapon;
        }
        if t & ITEM != 0 {
            p *= item;
        }
        if t & MONSTER != 0 {
            p *= npc;
        }
        if t & ANOMALY != 0 {
            p *= anomaly;
        }
        if t & WORLD != 0 {
            p *= world;
        }
        p
    }

    /// Steps 3 – 7 of 3.2 at `now` for a sound of type `t` and loudness
    /// `p`, the hearer `alive`: the perceived loudness when it reaches the
    /// threshold (step 6 applies), `None` otherwise.
    pub fn hear(&mut self, now: u32, t: u32, p: f32, alive: bool) -> Option<f32> {
        let e = now.wrapping_sub(self.last_time);
        let decayed = self.decay.powf(e as f32 / self.quant as f32) * self.drop * self.current;
        self.current = self.base.max(decayed);
        if !alive {
            return None;
        }
        let heard = self.weighted(t, p);
        let reached = heard >= self.current;
        self.last_time = now;
        self.current = self.current.max(heard);
        reached.then_some(heard)
    }
}

/// A monster's hearing parameters (4.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterHearing {
    /// `SoundThreshold`.
    pub threshold: f32,
    /// `max_hear_dist`.
    pub max_distance: f32,
}

/// What a monster does with a sound (4.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterHeard {
    /// The loudness after step 5, which step 7's callback is given.
    pub power: f32,
    /// Step 6: a near bullet hit.
    pub near_bullet_hit: bool,
    /// Step 8: handed to the sound memory with this kind number.
    pub kind: Option<u32>,
}

/// The source of a sound as a monster's hearing tests it (4.1 step 4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// An object with health: whether it counts (its team differs, the
    /// relation is enemy or 3, its health is above 0).
    Living { counts: bool },
    /// No source, or one without health.
    Other,
}

impl MonsterHearing {
    /// Steps 2 – 8 of 4.1 for a monster that is alive and not the source:
    /// type `t`, loudness `p`, distance `d` to the sound.
    pub fn hear(&self, t: u32, p: f32, d: f32, source: Source) -> Option<MonsterHeard> {
        if t == 0xFFFF_FFFF || d > self.max_distance {
            return None;
        }
        match source {
            Source::Living { counts: false } => return None,
            Source::Other if all(t, ITEM_HIDE) => return None,
            _ => {}
        }
        let power = if all(t, WEAPON_SHOOT) { 1.0 } else { p };
        Some(MonsterHeard {
            power,
            near_bullet_hit: all(t, WEAPON_BULLET_HIT) && d < 2.0,
            kind: (power >= self.threshold).then(|| kind_number(t)),
        })
    }
}

/// A monster's kind number for type `t` (5).
pub fn kind_number(t: u32) -> u32 {
    if !all(t, WEAPON) && t & 0x2800_0000 == 0 {
        return 18;
    }
    const ROWS: [(u32, u32); 13] = [
        (0x8004_0000, 3),
        (0x8020_0000, 0),
        (0x4080_0000, 4),
        (0x4100_0000, 5),
        (0x8010_0000, 7),
        (0x8008_0000, 2),
        (0x2002_0000, 8),
        (0x2001_0000, 9),
        (0x2000_8000, 10),
        (0x2000_4000, 13),
        (0x2000_2000, 1),
        (0x0800_0400, 16),
        (0x0800_0200, 17),
    ];
    ROWS.iter()
        .find(|(bits, _)| all(t, *bits))
        .map_or(18, |(_, k)| *k)
}

#[cfg(test)]
mod tests;
