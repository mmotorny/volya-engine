// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The engine's scheduler: its prioritised-queue pass and its time budget
//! (docs/behavior/autosave-timing.md 2.3.2, 2.3.3). The tasks themselves
//! (the particle objects, level-placed-effects.md 5.2; the zones,
//! zone-idle-effects.md 6.2) are their owners'; a pass takes the due ones
//! earliest due first and stops at the budget test.

use std::cell::Cell;

/// The budget's adaptation constants (2.3.3).
const RAISE: f32 = f32::from_bits(0x3E99_999A);
const LOWER: f32 = f32::from_bits(0x3DCC_CCCD);
const KEEP: f32 = f32::from_bits(0x3F66_6666);
/// The target's limits, ms (2.3.3).
const TARGET_MIN: f32 = 3.0;
const TARGET_MAX: f32 = 66.0;
/// The budget test follows every this many tasks taken (2.3.2).
const TEST_EVERY: u32 = 3;

/// The budget *B* and the target *T*, ms (2.3.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub budget: f32,
    pub target: f32,
}

impl Budget {
    /// Both 10.0 at program start (2.3.3).
    pub const START: Self = Self {
        budget: 10.0,
        target: 10.0,
    };

    /// The adaptation after a pass (2.3.3), `stopped` when it stopped on
    /// the budget test; every operation in single precision.
    pub fn adapted(self, stopped: bool) -> Self {
        let mut target = self.target;
        if stopped {
            target += RAISE;
        }
        target -= LOWER;
        let target = target.clamp(TARGET_MIN, TARGET_MAX);
        let budget = target * LOWER + self.budget * KEEP;
        Self { budget, target }
    }

    /// The whole-millisecond budget ⌈*B*⌉ a pass gets (2.3.1 step 1).
    pub fn whole_ms(self) -> f64 {
        f64::from(self.budget.ceil())
    }
}

thread_local! {
    /// Kept for the whole run of the program: no level change, load or New
    /// Game sets it (2.3.3). The engine runs on one thread.
    static BUDGET: Cell<Budget> = const { Cell::new(Budget::START) };
}

/// The budget the next pass gets.
pub fn budget() -> Budget {
    BUDGET.with(Cell::get)
}

/// One prioritised-queue pass (2.3.2) against its deadline (2.3.1 step 1).
#[derive(Debug)]
pub struct Pass {
    counter: fn() -> f64,
    deadline: f64,
    taken: u32,
    stopped: bool,
}

impl Pass {
    /// A pass whose deadline is the performance counter `counter` (ms)
    /// read now plus the whole-millisecond budget (2.3.1 step 1).
    pub fn begin(counter: fn() -> f64) -> Self {
        Self {
            counter,
            deadline: counter() + budget().whole_ms(),
            taken: 0,
            stopped: false,
        }
    }

    /// Whether the pass stopped on the budget test: it takes no more tasks.
    pub fn stopped(&self) -> bool {
        self.stopped
    }

    /// A task taken was run: after the 3rd, 6th, 9th, … task the counter is
    /// read, and past the deadline the pass stops (2.3.2, budget test).
    pub fn ran(&mut self) {
        self.taken += 1;
        if self.taken.is_multiple_of(TEST_EVERY) && (self.counter)() > self.deadline {
            self.stopped = true;
        }
    }

    /// The pass ends: the budget adapts (2.3.3).
    pub fn end(self) {
        BUDGET.with(|b| b.set(b.get().adapted(self.stopped)));
    }
}

/// Whether a task due at `due` is taken by a pass at clock `now`: its due
/// time is less than now (2.3.2), on the wrapping 32-bit clock.
pub fn is_due(due: u32, now: u32) -> bool {
    (now.wrapping_sub(due) as i32) > 0
}

/// Sorts due tasks earliest due first (2.3.2) for a pass at `now`; equal
/// due times keep their order (unspecified by the spec; our choice).
pub fn sort_due<T>(tasks: &mut [(u32, T)], now: u32) {
    tasks.sort_by_key(|&(due, _)| std::cmp::Reverse(now.wrapping_sub(due) as i32));
}

#[cfg(test)]
mod tests;
