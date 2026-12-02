// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The rest test against physics-resting.md 5.1 – 5.5.

use super::*;
use crate::movement::GRAVITY;
use crate::physics::INITIAL_STEP;

/// The world's rest-pass countdown *W* as a step's post-step work sees it
/// (5.1): 0 before the first step, then 63, 62, … 0, 63, …
struct Countdown(u32);

impl Countdown {
    fn step(&mut self) -> u32 {
        if self.0 == 0 {
            self.0 = REST_PASS_PERIOD;
        }
        self.0 -= 1;
        self.0
    }
}

fn at(position: Vec3) -> BodySample {
    BodySample {
        position,
        ..BodySample::default()
    }
}

#[test]
fn rest_values_5_1_defaults_and_disable() {
    let d = RestValues::default();
    assert_eq!(
        (
            d.position,
            d.velocity,
            d.orientation,
            d.angular_velocity,
            d.count
        ),
        (0.001, 0.1, 0.005, 0.05, 64)
    );
    let user = |text: &str| volya_engine_formats::ltx::parse(text.as_bytes()).unwrap();
    assert_eq!(RestValues::of_user_data(&user("[other]\nx = 1\n")), None);
    let v = RestValues::of_user_data(&user(
        "[disable]\nlinear_factor = 0.1\nangular_factor = 0.3\n",
    ))
    .unwrap();
    assert!((v.position - 0.0001).abs() < 1e-9 && (v.velocity - 0.01).abs() < 1e-8);
    assert!((v.orientation - 0.0015).abs() < 1e-9 && (v.angular_velocity - 0.015).abs() < 1e-8);
    assert_eq!(v.count, 64);
    // `plakat_01`: change_count 1 shifts the count one bit: 128.
    let v = RestValues::of_user_data(&user(
        "[disable]\nlinear_factor = 1\nangular_factor = 1\nchange_count = 1\n",
    ))
    .unwrap();
    assert_eq!((v.position, v.count), (0.001, 128));
}

#[test]
fn orientation_entries_5_2() {
    // A dMatrix3 whose entry R_ij (from 1) is 10·i + j.
    let mut r = [0.0; 12];
    for i in 0..3 {
        for j in 0..3 {
            r[i * 4 + j] = (10 * (i + 1) + j + 1) as f32;
        }
    }
    assert_eq!(BodySample::orientation_entries(&r), [32.0, 13.0, 21.0]);
}

#[test]
fn made_and_reset_5_2() {
    let v = RestValues::default();
    let mut s = RestState::new(&v, &at([1.0, 2.0, 3.0]), 17);
    assert_eq!(s.counter, 64 + 17);
    assert!(!s.flag);
    s.flag = true;
    // Reset: the counter N + W again, the flag left.
    s.counter = 5;
    s.reset(&v, &at([0.0; 3]), 3);
    assert_eq!((s.counter, s.flag), (67, true));
    // The samples restart from the body: no motion since.
    assert!(s.test(&v, &at([0.0; 3]), false, 2));
}

#[test]
fn a_still_body_votes_at_once_5_5() {
    let v = RestValues::default();
    let mut w = Countdown(0);
    let body = at([5.0, 0.0, 0.0]);
    let mut s = RestState::new(&v, &body, w.0);
    // Moving less than T1 / N = 1.5625e-5 m in a step is still.
    let moved = at([5.0 + 1.5e-5, 0.0, 0.0]);
    assert!(s.test(&v, &moved, false, w.step()));
}

#[test]
fn a_falling_body_never_rests_5_5() {
    let v = RestValues::default();
    let h = INITIAL_STEP;
    let mut w = Countdown(0);
    let mut body = BodySample::default();
    let mut s = RestState::new(&v, &body, w.0);
    for _ in 0..1000 {
        body.velocity[1] -= GRAVITY * h;
        body.position[1] += body.velocity[1] * h;
        assert!(!s.test(&v, &body, false, w.step()));
    }
}

#[test]
fn hysteresis_5_5() {
    let v = RestValues::default();
    let mut w = Countdown(0);
    let mut x = 0.0;
    let mut s = RestState::new(&v, &at([x; 3]), w.0);
    // Between still and too fast (1.25 · T1 / N per step): a clear flag
    // stays clear.
    let between = 1.25 * v.position / 64.0;
    x += between;
    assert!(!s.test(&v, &at([x, 0.0, 0.0]), false, w.step()));
    // Still: set.
    assert!(s.test(&v, &at([x, 0.0, 0.0]), false, w.step()));
    // Between again: a set flag stays set.
    x += between;
    assert!(s.test(&v, &at([x, 0.0, 0.0]), false, w.step()));
    // Too fast (above 1.5 · T1 / N): cleared.
    x += 1.6 * v.position / 64.0;
    assert!(!s.test(&v, &at([x, 0.0, 0.0]), false, w.step()));
    // The angular velocity alike: a change above 1.5 · T4 / N.
    let mut b = at([x, 0.0, 0.0]);
    assert!(s.test(&v, &b, false, w.step()));
    b.angular_velocity = [0.0, 1.6 * v.angular_velocity / 64.0, 0.0];
    assert!(!s.test(&v, &b, false, w.step()));
}

#[test]
fn a_force_in_the_accumulator_clears_the_flag_5_5() {
    let v = RestValues::default();
    let mut w = Countdown(0);
    let body = at([0.0; 3]);
    let mut s = RestState::new(&v, &body, w.0);
    assert!(!s.test(&v, &body, true, w.step()));
    assert!(!s.flag);
    assert!(s.test(&v, &body, false, w.step()));
}

#[test]
fn jitter_rests_at_the_period_sample_before_the_rest_pass_5_5() {
    let v = RestValues::default();
    let mut w = Countdown(0);
    let mut s = RestState::new(&v, &at([0.0; 3]), w.0);
    // Back and forth by 1.25 · T1 / N: each step neither still nor too
    // fast, the net motion over the period nothing.
    let d = 1.25 * v.position / 64.0;
    for k in 1..=200 {
        let x = if k % 2 == 1 { d } else { 0.0 };
        let countdown = w.step();
        let off = s.test(&v, &at([x, 0.0, 0.0]), false, countdown);
        // The counter follows W while the flag is clear, so the period
        // sample comes in the step before a rest pass (W = 0): the 64th.
        assert_eq!(off, k == 64, "step {k}");
        if off {
            return;
        }
        assert_eq!(u32::from(s.counter) % REST_PASS_PERIOD, countdown);
    }
    panic!("never at rest");
}

#[test]
fn a_count_not_a_multiple_of_64_takes_no_period_sample_5_5() {
    let v = RestValues {
        count: 100,
        ..RestValues::default()
    };
    let mut w = Countdown(0);
    let mut s = RestState::new(&v, &at([0.0; 3]), w.0);
    let d = 1.25 * v.position / 100.0;
    for k in 1..=500 {
        let x = if k % 2 == 1 { d } else { 0.0 };
        let countdown = w.step();
        assert!(!s.test(&v, &at([x, 0.0, 0.0]), false, countdown));
        // Reset at every test: N + W.
        assert_eq!(u32::from(s.counter), 100 + countdown);
    }
}

#[test]
fn the_period_covers_the_last_n_steps_5_4() {
    // N = 128: the sums grow only while the counter is below N.
    let v = RestValues {
        count: 128,
        ..RestValues::default()
    };
    let mut w = Countdown(0);
    let mut s = RestState::new(&v, &at([0.0; 3]), w.0);
    assert_eq!(s.counter, 128);
    // A slow drift, each step between still and too fast; over a period
    // of 128 steps |S| / N = 1.25 · T1 / 128, still.
    let d = 1.25 * v.position / 128.0;
    let mut x = 0.0;
    let mut rested = None;
    for k in 1..=300 {
        x += d;
        if s.test(&v, &at([x, 0.0, 0.0]), false, w.step()) {
            rested = Some(k);
            break;
        }
    }
    // The counter, 128 + 0 at first, follows W modulo 64 and reaches 0 at
    // the 128th step, where W is 0.
    assert_eq!(rested, Some(128));
}
