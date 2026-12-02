// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use crate::scheduler::is_due;

/// 2.1 and 6: the shipped values.
#[test]
fn reads_the_settings_as_milliseconds() {
    assert_eq!(settings("01:05:00", "00:00:30"), Some((3_900_000, 30_000)));
    let system = volya_engine_formats::ltx::parse(
        b"[alife]\nautosave_interval = 01:05:00\ndelay_autosave_interval = 00:00:30\n",
    )
    .unwrap();
    let s = Schedule::read(&system, 500).unwrap();
    assert_eq!(s.settings(), (3_900_000, 30_000));
}

/// 2.1, the test vectors: the `%d:%d:%d` reading, a field the delay does
/// not read keeping the interval's, 32-bit arithmetic modulo 2³².
#[test]
fn reads_the_test_vectors() {
    for (interval, delay, expected) in [
        ("1: 5: 0x", "+0:0:30", (3_900_000, 30_000)),
        ("01:05:00", "30", (3_900_000, 108_300_000)),
        ("01:05:00", "0:1", (3_900_000, 60_000)),
        ("01:05:00", "abc", (3_900_000, 3_900_000)),
        ("-1:00:00", "00:00:30", (4_291_367_296, 30_000)),
        ("2000:00:00", "00:00:30", (2_905_032_704, 30_000)),
    ] {
        assert_eq!(
            settings(interval, delay),
            Some(expected),
            "{interval} {delay}"
        );
    }
}

/// 2.1: the C runtime's reading field by field.
#[test]
fn scans_as_the_c_runtime() {
    let mut fields = [Some(7); 3];
    // White space before a `:` ends the reading.
    assert_eq!(scan("1 :05:00", &mut fields), 1);
    assert_eq!(fields, [Some(1), Some(7), Some(7)]);
    // A sign with no digits does not match.
    assert_eq!(scan(" \t-x", &mut fields), 0);
    assert_eq!(scan("\t-2:+3:4:5", &mut fields), 3);
    assert_eq!(fields, [Some(-2), Some(3), Some(4)]);
    // Accumulated modulo 2³² without an overflow test, then negated.
    assert_eq!(scan("4294967297:-4294967297:", &mut fields), 2);
    assert_eq!(fields, [Some(1), Some(-1), Some(4)]);
}

/// 2.1: a field missing from `autosave_interval` holds a value left over
/// in memory, unestablished (#1495): it fails.
#[test]
fn a_field_missing_from_the_interval_fails() {
    for interval in ["1 :05:00", "01:05", "", "abc"] {
        assert_eq!(settings(interval, "00:00:30"), None, "{interval}");
    }
    let system = volya_engine_formats::ltx::parse(
        b"[alife]\nautosave_interval = 01:05\ndelay_autosave_interval = 00:00:30\n",
    )
    .unwrap();
    assert!(Schedule::read(&system, 0).is_err());
}

/// 2.1: an absent key is fatal (ltx-config.md 11), and so is a key with
/// no value (a memory access fault in the original).
#[test]
fn a_missing_key_or_value_is_fatal() {
    for text in [
        &b"[alife]\nautosave_interval = 01:05:00\n"[..],
        b"[alife]\nautosave_interval = 01:05:00\ndelay_autosave_interval =\n",
        b"[alife]\nautosave_interval\ndelay_autosave_interval = 00:00:30\n",
    ] {
        let system = volya_engine_formats::ltx::parse(text).unwrap();
        assert!(Schedule::read(&system, 0).is_err());
    }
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
