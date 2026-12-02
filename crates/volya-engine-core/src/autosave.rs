// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The periodic automatic save's schedule
//! (docs/behavior/autosave-timing.md 2, cited by section): its settings
//! (2.1), its creation as a level is entered (2.2), its place in the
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

/// The three fields of the `h:m:s` reading (2.1): hours, minutes and
/// seconds. Both keys are read into the same three, so a field the delay's
/// text does not read keeps the interval's; `None` is a field nothing has
/// read, whose value is left over in memory (unestablished).
pub type Fields = [Option<i32>; 3];

/// Reads `text` into `fields` as C `sscanf(text, "%d:%d:%d", …)` does with
/// the shipped C runtime (2.1): each field a decimal integer after optional
/// white space and sign, accumulated in 32 bits modulo 2³² and then
/// negated after a `-`; each `:` directly after the number before it; the
/// reading stops at the first field that does not match, and a field not
/// read keeps its value. Returns how many fields were read.
pub fn scan(text: &str, fields: &mut Fields) -> usize {
    let mut rest = text.as_bytes();
    for (k, field) in fields.iter_mut().enumerate() {
        if k > 0 {
            match rest.split_first() {
                Some((b':', tail)) => rest = tail,
                _ => return k,
            }
        }
        // C `isspace`: space, tab, line feed, vertical tab, form feed,
        // carriage return.
        let spaces = (rest.iter())
            .take_while(|c| matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
            .count();
        rest = &rest[spaces..];
        let negative = rest.first() == Some(&b'-');
        if matches!(rest.first(), Some(b'-' | b'+')) {
            rest = &rest[1..];
        }
        let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return k;
        }
        let value = (rest[..digits].iter()).fold(0u32, |v, d| {
            v.wrapping_mul(10).wrapping_add(u32::from(d - b'0'))
        });
        rest = &rest[digits..];
        let value = if negative {
            value.wrapping_neg()
        } else {
            value
        };
        *field = Some(value as i32);
    }
    fields.len()
}

/// The milliseconds of `fields` (2.1): ((h × 60 + m) × 60 + s) × 1000 in
/// 32-bit arithmetic modulo 2³², as an unsigned value; `None` while a
/// field holds the value left over in memory. TODO(#1495): that value is
/// unestablished.
pub fn milliseconds(fields: &Fields) -> Option<u32> {
    let [h, m, s] = fields.map(|f| f.map(|v| v as u32));
    let (h, m, s) = (h?, m?, s?);
    Some(
        h.wrapping_mul(60)
            .wrapping_add(m)
            .wrapping_mul(60)
            .wrapping_add(s)
            .wrapping_mul(1000),
    )
}

/// The interval and the delay, ms, read from the texts of
/// `autosave_interval` and `delay_autosave_interval`, in that order, into
/// the same three fields (2.1). `None`: a field of the interval was not
/// read ([`milliseconds`]).
pub fn settings(interval: &str, delay: &str) -> Option<(u32, u32)> {
    let mut fields = [None; 3];
    scan(interval, &mut fields);
    let interval = milliseconds(&fields)?;
    scan(delay, &mut fields);
    Some((interval, milliseconds(&fields)?))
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
    /// `config\alife.ltx`; 2.1) by [`settings`], first the interval, then
    /// the delay. An absent section or key is fatal (ltx-config.md 11), and
    /// so is a key with no value (the original's memory access fault): an
    /// error. So is a field of `autosave_interval` not read
    /// (TODO(#1495)).
    pub fn read(system: &Config, now: u32) -> io::Result<Self> {
        let text = |key: &str| -> io::Result<&str> {
            let text = system.read("alife", key)?;
            match system.get("alife", key) {
                Some(Some(_)) => Ok(text),
                _ => Err(invalid(format!("[alife] {key} has no value"))),
            }
        };
        let interval = text(INTERVAL_KEY)?;
        let delay = text(DELAY_KEY)?;
        let (interval, delay) = settings(interval, delay).ok_or_else(|| {
            invalid(format!(
                "[alife] {INTERVAL_KEY} = {interval}: the value of a field not read is unestablished"
            ))
        })?;
        Ok(Self::new(interval, delay, now))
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
