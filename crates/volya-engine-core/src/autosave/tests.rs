// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use crate::scheduler::is_due;

/// 2.1 and 6: the shipped values.
#[test]
fn reads_the_settings_as_milliseconds() {
    assert_eq!(time_ms("01:05:00"), Some(3_900_000));
    assert_eq!(time_ms("00:00:30"), Some(30_000));
    let system = volya_engine_formats::ltx::parse(
        b"[alife]\nautosave_interval = 01:05:00\ndelay_autosave_interval = 00:00:30\n",
    )
    .unwrap();
    let s = Schedule::read(&system, 500).unwrap();
    assert_eq!(s.settings(), (3_900_000, 30_000));
}

/// 2.1: what fewer than three fields gives is unestablished; ltx-config.md
/// 11: a missing key is fatal.
#[test]
fn an_unestablished_or_missing_value_fails() {
    for text in [
        "01:05",
        "1",
        "",
        "a:b:c",
        "1:2:3:4",
        "-1:00:00",
        "2000:00:00",
    ] {
        assert_eq!(time_ms(text), None, "{text}");
    }
    let system =
        volya_engine_formats::ltx::parse(b"[alife]\nautosave_interval = 01:05:00\n").unwrap();
    assert!(Schedule::read(&system, 0).is_err());
}

/// 2.2: created with the last-save time now and its first check due now;
/// 2.3: a pass takes it once the clock is past the due time, and each
/// check makes the next due 3000 ms later.
#[test]
fn checks_are_due_every_3000_ms_from_creation() {
    let mut s = Schedule::new(3_900_000, 30_000, 1000);
    assert_eq!((s.last_save(), s.due()), (1000, 1000));
    assert!(!is_due(s.due(), 1000));
    assert!(is_due(s.due(), 1016));
    s.run(1016, true, true);
    assert_eq!(s.due(), 4016);
    assert!(!s.take_request());
}

/// 2.4 steps 2 and 3, and the example: the save is due at the first check
/// after last-save time + interval; the next interval counts from it.
#[test]
fn saves_at_the_first_check_past_the_interval() {
    let mut s = Schedule::new(10_000, 3000, 0);
    // Not less than now: nothing.
    s.run(10_000, true, true);
    assert!(!s.take_request());
    assert_eq!(s.last_save(), 0);
    s.run(10_001, true, true);
    assert!(s.take_request());
    assert!(!s.take_request(), "taken once");
    assert_eq!(s.last_save(), 10_001);
    s.run(20_001, true, true);
    assert!(!s.take_request());
    s.run(20_002, true, true);
    assert!(s.take_request());
}

/// 2.4 step 1: without a single-player simulation nothing happens.
#[test]
fn nothing_happens_without_a_simulation() {
    let mut s = Schedule::new(10_000, 3000, 0);
    s.run(50_000, false, true);
    assert!(!s.take_request());
    assert_eq!(s.last_save(), 0);
    assert_eq!(s.due(), 53_000);
}

/// 2.4 step 4: with no living player character the save is postponed by
/// the delay, so it is next due the delay after the time it was due.
#[test]
fn a_dead_player_postpones_the_save_by_the_delay() {
    let mut s = Schedule::new(10_000, 30_000, 0);
    s.run(12_000, true, false);
    assert!(!s.take_request());
    assert_eq!(s.last_save(), 30_000);
    // Due again after 40 000.
    s.run(40_000, true, true);
    assert!(!s.take_request());
    s.run(40_001, true, true);
    assert!(s.take_request());
    assert_eq!(s.last_save(), 40_001);
}

/// 2.4 step 2: the sum wraps modulo 2³², so a schedule whose sum wraps
/// finds the save due at once.
#[test]
fn the_sum_wraps() {
    let mut s = Schedule::new(10_000, 3000, u32::MAX - 100);
    s.run(u32::MAX - 50, true, true);
    assert!(s.take_request());
    assert_eq!(s.due(), (u32::MAX - 50).wrapping_add(CHECK_PERIOD));
}
