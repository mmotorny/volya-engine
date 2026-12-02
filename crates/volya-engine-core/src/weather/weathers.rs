// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The environment's weathers (docs/behavior/script-api-effects-and-weather.md
//! section 7, cited as U 7): every weather cycle of `[weathers]` and weather
//! effect of `[weather_effects]`, the set weather, the current list and its
//! name, the pair A, B with the blend weight *t*, a playing effect and its
//! remaining time, and their change each frame by the time of day τ.
//!
//! Every section of every list is read once into [`Weathers::sections`]
//! (sky.md 3.2: the textures of all 123 sections are made at the start); a
//! list holds its sections' times and indices into it, so a section copied
//! into a weather effect (U 7.2) is the same index at another time.

use std::collections::HashMap;
use std::io;

use super::{DAY, WeatherSection, invalid, parse_time};
use crate::config::Config;

/// A section of a list at its time: seconds of the day, and the index of
/// its values in [`Weathers::sections`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyed {
    pub time: f32,
    pub section: usize,
}

/// A weather cycle or weather effect: its name and its sections ordered by
/// their times (sky.md 3.2).
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherList {
    pub name: String,
    pub sections: Vec<Keyed>,
}

/// Why [`Weathers::set_weather_fx`] started no effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectRefused {
    /// An effect plays: the result is false (U 7.2).
    Playing,
    /// No weather effect has the name (U 7.2 step 1: a failed assertion,
    /// the caller's to report).
    Unknown,
    /// The effect has fewer than two sections.
    // TODO(#1152): U 7.2 does not state the outcome (its review gap 3).
    TooFew,
}

/// `x` wrapped into 0 … 86,400 s.
fn wrap(x: f32) -> f32 {
    x.rem_euclid(DAY)
}

/// The index of the first section of `list` whose time is after `tau`, the
/// first of the list when none is (U 7).
fn first_after(list: &[Keyed], tau: f32) -> usize {
    list.iter().position(|k| k.time > tau).unwrap_or(0)
}

/// The pair of an empty pair at `tau` (U 7.1 step 6): B the first section
/// after τ, A the one before it (the last of the list when B is the first).
fn select(list: &[Keyed], tau: f32) -> [Keyed; 2] {
    let b = first_after(list, tau);
    let a = if b == 0 { list.len() - 1 } else { b - 1 };
    [list[a], list[b]]
}

/// Whether `tau` has passed B's time, with the wrap at 24 h: the time from
/// A to τ is at least that from A to B.
// TODO(#1804): U 7 does not state how "passed, with the wrap" is tested;
// this is our reading, the same as the hourly bracket for one cycle.
fn passed([a, b]: [Keyed; 2], tau: f32) -> bool {
    wrap(tau - a.time) >= wrap(b.time - a.time)
}

/// The environment's weathers (U 7).
#[derive(Clone, Debug, PartialEq)]
pub struct Weathers {
    /// Every section of every cycle and effect, each once by name, in the
    /// order first read.
    pub sections: Vec<WeatherSection>,
    cycles: Vec<WeatherList>,
    effects: Vec<WeatherList>,
    /// The set weather: the cycle to return to.
    set: String,
    /// The current list (a cycle's, or a playing effect's as rescheduled).
    current: WeatherList,
    /// A, B; `None` while cleared.
    pair: Option<[Keyed; 2]>,
    playing: bool,
    /// The playing effect's remaining time (game seconds).
    remaining: f32,
    /// X₀, X₁ of U 7.2: the weather's sections that follow the effect.
    after: [Keyed; 2],
    /// τ, seconds of the day, and the time factor *F* last handed over.
    tau: f32,
    factor: f32,
}

impl Weathers {
    /// Reads every cycle of `[weathers]` and effect of `[weather_effects]`
    /// of `config` (`environment.ltx`, included by `system.ltx`) and starts
    /// at time of day `tau` with time factor `factor` in weather `start`,
    /// bracketed by τ ([`Weathers::set_weather`] with `now`). A missing
    /// section or key is fatal (ltx-config.md 11), as is a time key outside
    /// 0:0:0 … 23:59:59 (`Incorrect weather time`, U 7) and an empty cycle
    /// or effect, which has no pair (our choice).
    pub fn new(config: &Config, start: &str, tau: f32, factor: f32) -> io::Result<Self> {
        let mut sections = Vec::new();
        let mut by_name = HashMap::new();
        let mut lists = |list: &str| -> io::Result<Vec<WeatherList>> {
            let Some(names) = config.section(list) else {
                return Ok(Vec::new());
            };
            names
                .entries()
                .map(|e| {
                    let cycle = e.value().unwrap_or("").trim();
                    let cycle = config
                        .section(cycle)
                        .ok_or_else(|| invalid(format!("no weather cycle [{cycle}]")))?;
                    let mut keyed = cycle
                        .entries()
                        .map(|e| {
                            let time = parse_time(e.key())
                                .filter(|t| (0.0..DAY).contains(t))
                                .ok_or_else(|| {
                                    invalid(format!(
                                        "[{}] {}: Incorrect weather time",
                                        cycle.name(),
                                        e.key()
                                    ))
                                })?;
                            let name = e.value().unwrap_or("").trim();
                            let section = match by_name.get(name) {
                                Some(&i) => i,
                                None => {
                                    let s = config.section(name).ok_or_else(|| {
                                        invalid(format!("no weather section [{name}]"))
                                    })?;
                                    sections.push(WeatherSection::read(s)?);
                                    by_name.insert(name.to_owned(), sections.len() - 1);
                                    sections.len() - 1
                                }
                            };
                            Ok(Keyed { time, section })
                        })
                        .collect::<io::Result<Vec<_>>>()?;
                    if keyed.is_empty() {
                        return Err(invalid(format!("weather [{}] is empty", cycle.name())));
                    }
                    keyed.sort_by(|a, b| a.time.total_cmp(&b.time));
                    Ok(WeatherList {
                        name: e.key().to_owned(),
                        sections: keyed,
                    })
                })
                .collect()
        };
        let cycles = lists("weathers")?;
        let effects = lists("weather_effects")?;
        let first = cycles
            .iter()
            .find(|c| c.name == start)
            .ok_or_else(|| invalid(format!("[weathers] has no {start}")))?
            .clone();
        let mut weathers = Self {
            sections,
            cycles,
            effects,
            set: start.to_owned(),
            after: [first.sections[0]; 2],
            current: first,
            pair: None,
            playing: false,
            remaining: 0.0,
            tau,
            factor,
        };
        weathers.set_weather(start, true);
        Ok(weathers)
    }

    /// `level.set_weather(name, now)` past its empty-name check (U 7.1):
    /// false, changing nothing, when no cycle has the name (the caller
    /// logs it).
    pub fn set_weather(&mut self, name: &str, now: bool) -> bool {
        let Some(cycle) = self.cycles.iter().find(|c| c.name == name) else {
            return false;
        };
        self.set = name.to_owned();
        if now {
            // TODO(#1152): this also clears a state of the sun's lens
            // flare, which U 7.1 does not state (its review gap 1).
            self.playing = false;
            self.pair = None;
        }
        if !self.playing {
            self.current = cycle.clone();
        }
        if now {
            self.pair = Some(select(&self.current.sections, self.tau));
        }
        true
    }

    /// `level.set_weather_fx(name)` past its empty-name check (U 7.2): the
    /// effect's sections rescheduled from the present pair, blending in over
    /// *d* = 5 · *F*, its middle sections at their own offsets, and back to
    /// the weather over *d*.
    pub fn set_weather_fx(&mut self, name: &str) -> Result<(), EffectRefused> {
        if self.playing {
            return Err(EffectRefused::Playing);
        }
        let effect = (self.effects.iter())
            .find(|e| e.name == name)
            .ok_or(EffectRefused::Unknown)?;
        if effect.sections.len() < 2 {
            return Err(EffectRefused::TooFew);
        }
        let mut list = effect.clone();
        let m = list.sections.len() - 1;
        let [a, b] = self.pair();
        let (tau, d) = (self.tau, 5.0 * self.factor);
        // Section 0 keeps the present mix: B − A across midnight, B − τ as
        // is (the review's gap 2 of U 7.2).
        let span = wrap(b.time - a.time);
        let s = &mut list.sections;
        s[0] = Keyed {
            time: wrap(tau - (d * span / (b.time - tau) - d)),
            section: a.section,
        };
        s[1] = Keyed {
            time: wrap(tau + d),
            section: b.section,
        };
        // Each middle section at its own time after the blend in.
        // TODO(#1804): U 7.2 does not state whether a second start reads
        // the times as read or as the first rescheduled them; ours: as read.
        for (k, e) in s.iter_mut().zip(&effect.sections).take(m).skip(2) {
            k.time = wrap(tau + d + e.time);
        }
        let before = &self.current.sections;
        let x0 = before[first_after(before, s[m - 1].time)];
        let x1 = before[first_after(before, x0.time + 0.5)];
        s[m] = Keyed {
            time: wrap(s[m - 1].time + d),
            section: x0.section,
        };
        self.remaining = wrap(s[m].time - tau);
        self.pair = Some([s[0], s[1]]);
        self.after = [x0, x1];
        self.current = list;
        self.playing = true;
        Ok(())
    }

    /// One frame (U 7): the level hands over time of day `tau` and time
    /// factor `factor`, which lowers a playing effect's remaining time by
    /// the game time passed (wrapped at a day); an effect whose remaining
    /// time is not above 0 ends (U 7.3); then the pair changes when τ has
    /// passed B's time: A becomes the old B, B the first section after τ.
    pub fn frame(&mut self, tau: f32, factor: f32) {
        if self.playing {
            self.remaining -= wrap(tau - self.tau);
        }
        self.tau = tau;
        self.factor = factor;
        if self.playing && self.remaining <= 0.0 {
            // U 7.3: the weather returns to the set weather, A, B to X₀, X₁.
            self.playing = false;
            let set = self.set.clone();
            self.set_weather(&set, false);
            self.pair = Some(self.after);
        }
        let list = &self.current.sections;
        self.pair = Some(match self.pair {
            None => select(list, tau),
            Some(pair) if passed(pair, tau) => [pair[1], list[first_after(list, tau)]],
            Some(pair) => pair,
        });
    }

    /// The pair A, B (selected for τ if cleared).
    fn pair(&self) -> [Keyed; 2] {
        self.pair
            .unwrap_or_else(|| select(&self.current.sections, self.tau))
    }

    /// A, B as indices into [`Weathers::sections`] and the blend weight
    /// `t = clamp((τ − τ_A)/(τ_B − τ_A), 0, 1)`, times wrapping at a day
    /// (static-shading.md 9.2).
    pub fn bracket_indices(&self) -> (usize, usize, f32) {
        let [a, b] = self.pair();
        let span = wrap(b.time - a.time);
        let t = if span > 0.0 {
            (wrap(self.tau - a.time) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a.section, b.section, t)
    }

    /// [`Weathers::bracket_indices`] as the sections.
    pub fn bracket(&self) -> (&WeatherSection, &WeatherSection, f32) {
        let (a, b, t) = self.bracket_indices();
        (&self.sections[a], &self.sections[b], t)
    }

    /// The current list's name: a cycle's, or an effect's while it plays
    /// (U 7.4).
    pub fn name(&self) -> &str {
        &self.current.name
    }

    /// Whether a weather effect plays (U 7.4).
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// The set weather (U 7).
    pub fn set_weather_name(&self) -> &str {
        &self.set
    }

    /// The current list.
    pub fn current(&self) -> &WeatherList {
        &self.current
    }

    /// The playing effect's remaining time, game seconds.
    pub fn remaining(&self) -> f32 {
        self.remaining
    }
}

#[cfg(test)]
mod tests;
