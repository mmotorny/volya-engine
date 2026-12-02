// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The periodic automatic save's schedule
//! (docs/behavior/autosave-timing.md 2, cited by section): its settings
//! (2.1), its creation with the client level (2.2), its place in the
//! scheduler's pass (2.3) and each check (2.4), all on the world clock
//! (1), which stands still while the game is paused (4). The save itself
//! is the app's, on the schedule's request.

use std::io;

use crate::config::Config;

/// The scheduler's fixed period of the schedule's checks, ms of world
/// clock (2.3: minimum and maximum 5000 ms, priority scale 0.5).
pub const CHECK_PERIOD: u32 = 3000;

/// The `[alife]` keys of the interval and the delay (2.1).
pub const INTERVAL_KEY: &str = "autosave_interval";
pub const DELAY_KEY: &str = "delay_autosave_interval";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// A value of the form `h:m:s` (2.1), three decimal integers separated by
/// `:`, in ms: ((h × 60 + m) × 60 + s) × 1000. What a value with fewer
/// than three fields gives is unestablished (2.1), and so is anything else
/// that is not three such integers or does not fit the 32-bit clock: such
/// a value fails.
pub fn time_ms(text: &str) -> Option<u32> {
    let mut fields = text.trim().split(':');
    let mut field = || fields.next()?.trim().parse::<u64>().ok();
    let (h, m, s) = (field()?, field()?, field()?);
    if fields.next().is_some() {
        return None;
    }
    let ms = ((h.checked_mul(60)?.checked_add(m)?)
        .checked_mul(60)?
        .checked_add(s)?)
    .checked_mul(1000)?;
    u32::try_from(ms).ok()
}

/// The schedule of one client level (2.2): the interval and the delay,
/// the last-save time, the suppression counter (3), and its next due time
/// in the scheduler's queue (2.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// `autosave_interval`, ms.
    interval: u32,
    /// `delay_autosave_interval`, ms.
    delay: u32,
    /// The last-save time, world clock ms.
    last_save: u32,
    /// The suppression counter (3). TODO(#1420): a lightweight fake held at
    /// 0, its value at creation and while no creature has scored the player
    /// character as an enemy; the creatures' enemy choice that changes it
    /// is not built.
    counter: u32,
    /// When the next check is due, world clock ms.
    due: u32,
    /// A check asked for the save since [`Schedule::take_request`].
    requested: bool,
}

impl Schedule {
    /// The schedule created at world clock `now` (2.2) with `interval` and
    /// `delay` in ms: the last-save time now, the counter 0, its first
    /// check due now (2.3).
    pub fn new(interval: u32, delay: u32, now: u32) -> Self {
        Self {
            interval,
            delay,
            last_save: now,
            counter: 0,
            due: now,
            requested: false,
        }
    }

    /// [`Schedule::new`] with the interval and the delay read from section
    /// `[alife]` of `system` (`config\system.ltx`, which includes
    /// `config\alife.ltx`; 2.1). A missing key is fatal (ltx-config.md 11);
    /// a value [`time_ms`] does not read fails.
    pub fn read(system: &Config, now: u32) -> io::Result<Self> {
        let get = |key: &str| -> io::Result<u32> {
            let text = system.read("alife", key)?;
            time_ms(text).ok_or_else(|| invalid(format!("[alife] {key} = {text}: unestablished")))
        };
        Ok(Self::new(get(INTERVAL_KEY)?, get(DELAY_KEY)?, now))
    }

    /// The interval and the delay, ms.
    pub fn settings(&self) -> (u32, u32) {
        (self.interval, self.delay)
    }

    /// The last-save time, world clock ms.
    pub fn last_save(&self) -> u32 {
        self.last_save
    }

    /// When the next check is due, world clock ms: a scheduler's pass at a
    /// clock past it takes the schedule (2.3, 2.3.2).
    pub fn due(&self) -> u32 {
        self.due
    }

    /// The scheduler's run of the schedule at world clock `now` (2.3): the
    /// check of 2.4, then the next check due [`CHECK_PERIOD`] later.
    /// `simulation`: a single-player simulation has been started;
    /// `player_alive`: the player character exists with health above 0.
    /// The schedule always answers yes to the scheduler's readiness query
    /// (gap found in review), so it is never removed from the queue.
    pub fn run(&mut self, now: u32, simulation: bool, player_alive: bool) {
        self.check(now, simulation, player_alive);
        self.due = now.wrapping_add(CHECK_PERIOD);
    }

    /// One check at `now` (2.4).
    fn check(&mut self, now: u32, simulation: bool, player_alive: bool) {
        // Step 1.
        if !simulation {
            return;
        }
        // Step 2: the sum wraps modulo 2³².
        if self.last_save.wrapping_add(self.interval) >= now {
            return;
        }
        if player_alive && self.counter == 0 {
            // Step 3.
            self.last_save = now;
            self.requested = true;
        } else {
            // Step 4.
            self.last_save = self.last_save.wrapping_add(self.delay);
        }
    }

    /// Whether a check asked for the periodic automatic save since last
    /// taken (2.4 step 3).
    pub fn take_request(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }
}

#[cfg(test)]
mod tests;
