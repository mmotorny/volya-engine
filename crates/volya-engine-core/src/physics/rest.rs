// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The rest test of an element (docs/behavior/physics-resting.md, cited by
//! section): its rest values and a model's `[disable]` section (5.1), its
//! rest state and its reset (5.2), the per-step and period samples (5.3,
//! 5.4) and the test itself (5.5). What the test reads of the element's
//! body comes in a [`BodySample`]; switching the body off is the caller's
//! (5.7).

use volya_engine_formats::ltx::{Config, value};

use super::REST_PASS_PERIOD;
use crate::collision::geometry::Vec3;

/// A sample is too fast above this many times its threshold (5.3).
pub const TOO_FAST: f32 = 1.5;

/// An element's five rest values (5.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RestValues {
    /// *T*₁: the linear threshold for the position.
    pub position: f32,
    /// *T*₂: the linear threshold for the velocity.
    pub velocity: f32,
    /// *T*₃: the angular threshold for the orientation.
    pub orientation: f32,
    /// *T*₄: the angular threshold for the angular velocity.
    pub angular_velocity: f32,
    /// *N*: the count.
    pub count: u16,
}

impl Default for RestValues {
    /// The defaults (`scope` 1.1).
    fn default() -> Self {
        Self {
            position: 0.001,
            velocity: 0.1,
            orientation: 0.005,
            angular_velocity: 0.05,
            count: REST_PASS_PERIOD as u16,
        }
    }
}

impl RestValues {
    /// The values a model's user data gives (5.1, `scope` 1.1): the
    /// defaults with its `[disable]` section applied, `None` without one.
    /// The data's sections all name both factors; a missing factor leaves
    /// its thresholds (our choice, not in the data). `change_count` is in
    /// one model only and *N* is 64 in the others (5.1, 5.5), so a missing
    /// one shifts by 0. A shift that leaves no count in 16 bits (none in the data, whose one
    /// is 1) keeps the count (our choice).
    pub fn of_user_data(user_data: &Config) -> Option<Self> {
        let s = user_data.section("disable")?;
        let read = |key| s.get(key).flatten();
        let linear = read("linear_factor").map_or(1.0, value::float);
        let angular = read("angular_factor").map_or(1.0, value::float);
        let shift = read("change_count").map_or(0, value::int);
        let d = Self::default();
        let count = (u32::try_from(shift).ok())
            .and_then(|s| u16::try_from(u32::from(d.count).checked_shl(s)?).ok())
            .filter(|&c| c > 0)
            .unwrap_or(d.count);
        Some(Self {
            position: d.position * linear,
            velocity: d.velocity * linear,
            orientation: d.orientation * angular,
            angular_velocity: d.angular_velocity * angular,
            count,
        })
    }
}

/// What the rest test reads of an element's body: its position, linear
/// velocity, orientation entries (5.2: (*R*₃₂, *R*₁₃, *R*₂₁) of the
/// library's rotation) and angular velocity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BodySample {
    pub position: Vec3,
    pub velocity: Vec3,
    pub orientation: Vec3,
    pub angular_velocity: Vec3,
}

impl BodySample {
    /// The orientation entries of a rotation in the library's layout
    /// (`dMatrix3`, rows of four, 5.2).
    pub fn orientation_entries(r: &[f32]) -> Vec3 {
        [r[2 * 4 + 1], r[2], r[4]]
    }
}

/// One kind's sample state (5.2): the last first and second values and
/// their sums.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Kind {
    last_a: Vec3,
    last_b: Vec3,
    sum_a: Vec3,
    sum_b: Vec3,
}

/// A sample's two results (5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    still: bool,
    too_fast: bool,
}

impl Sample {
    /// 5.3 step 3 with `x`, `y` against thresholds `ta`, `tb`.
    fn of(x: f32, y: f32, ta: f32, tb: f32) -> Self {
        Self {
            still: x < ta && y < tb,
            too_fast: x > TOO_FAST * ta || y > TOO_FAST * tb,
        }
    }

    /// The element's sample from its linear and angular ones (5.3).
    fn and(self, other: Self) -> Self {
        Self {
            still: self.still && other.still,
            too_fast: self.too_fast || other.too_fast,
        }
    }
}

fn length(v: Vec3) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Kind {
    fn reset(&mut self, a: Vec3, b: Vec3) {
        *self = Self {
            last_a: a,
            last_b: b,
            ..Self::default()
        };
    }

    /// 5.3: the per-step sample of `a` and `b`, the counter `c`.
    fn step(&mut self, a: Vec3, b: Vec3, c: u16, n: u16, ta: f32, tb: f32) -> Sample {
        let (da, db) = (sub(a, self.last_a), sub(b, self.last_b));
        self.last_a = a;
        self.last_b = b;
        if c < n {
            self.sum_a = add(self.sum_a, da);
            self.sum_b = add(self.sum_b, db);
        }
        let n = f32::from(n);
        Sample::of(length(da) * n, length(db) * n, ta, tb)
    }

    /// 5.4: the period sample; the sums become zero.
    fn period(&mut self, n: u16, ta: f32, tb: f32) -> Sample {
        let n = f32::from(n);
        let s = Sample::of(length(self.sum_a) / n, length(self.sum_b) / n, ta, tb);
        self.sum_a = [0.0; 3];
        self.sum_b = [0.0; 3];
        s
    }
}

/// An element's rest state (5.2). The still and too-fast results of the
/// last samples are not kept: nothing reads them (5.5 takes fresh ones).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RestState {
    /// The rest flag: set, the element votes for rest.
    pub flag: bool,
    /// The counter (16-bit).
    pub counter: u16,
    linear: Kind,
    angular: Kind,
}

impl RestState {
    /// The state of an element made at the world's rest-pass countdown
    /// `countdown` (5.2): its counter *N* + *W*, its samples from `body`.
    /// The rest flag's first value is unestablished (the memory's); here it
    /// is clear (TODO(#1498)).
    pub fn new(values: &RestValues, body: &BodySample, countdown: u32) -> Self {
        let mut s = Self {
            flag: false,
            counter: 0,
            linear: Kind::default(),
            angular: Kind::default(),
        };
        s.reset(values, body, countdown);
        s
    }

    /// 5.2, Reset: the samples restart from `body`, the sums become zero
    /// and the counter *N* + *W*; the flag is left as it was.
    pub fn reset(&mut self, values: &RestValues, body: &BodySample, countdown: u32) {
        self.linear.reset(body.position, body.velocity);
        self.angular.reset(body.orientation, body.angular_velocity);
        self.counter = values.count.wrapping_add(countdown as u16);
    }

    /// 5.5: the rest test of a switched-on body sampled as `body`, with
    /// `accumulating` whether its force or torque accumulator is not zero,
    /// at the world's rest-pass countdown `countdown`. Whether the element
    /// is to be switched off (5.7).
    pub fn test(
        &mut self,
        values: &RestValues,
        body: &BodySample,
        accumulating: bool,
        countdown: u32,
    ) -> bool {
        let n = values.count;
        // 1.
        self.counter = self.counter.wrapping_sub(1);
        let c = self.counter;
        // 2.
        let linear = (self.linear).step(
            body.position,
            body.velocity,
            c,
            n,
            values.position,
            values.velocity,
        );
        let angular = (self.angular).step(
            body.orientation,
            body.angular_velocity,
            c,
            n,
            values.orientation,
            values.angular_velocity,
        );
        self.vote(linear.and(angular));
        // 3.
        if self.counter == 0 {
            let linear = (self.linear).period(n, values.position, values.velocity);
            let angular = (self.angular).period(n, values.orientation, values.angular_velocity);
            self.vote(linear.and(angular));
            self.counter = n;
        }
        // 4.
        if accumulating {
            self.flag = false;
        }
        // 5. The modulus is the stored 64, whatever N is.
        if !self.flag && u32::from(self.counter) % REST_PASS_PERIOD != countdown {
            self.counter = n.wrapping_add(countdown as u16);
        }
        // 6.
        self.flag
    }

    /// The flag after a sample: set, cleared only when too fast; clear, set
    /// when still (5.5 steps 2, 3).
    fn vote(&mut self, s: Sample) {
        if self.flag {
            self.flag = !s.too_fast;
        } else {
            self.flag = s.still;
        }
    }
}

#[cfg(test)]
mod tests;
