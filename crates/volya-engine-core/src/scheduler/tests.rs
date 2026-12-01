// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::cell::Cell;

use super::*;

/// The whole-millisecond budget after `n` passes, every one stopped or
/// none (autosave-timing.md 2.3.3, test vectors).
fn whole_after(n: usize, stopped: bool) -> f64 {
    let mut b = Budget::START;
    for _ in 0..n {
        b = b.adapted(stopped);
    }
    b.whole_ms()
}

#[test]
fn the_budget_follows_the_test_vectors() {
    let passes = [0, 1, 10, 50, 100, 200, 300, 1000];
    let none = [10.0, 10.0, 10.0, 6.0, 4.0, 3.0, 3.0, 3.0];
    let every = [10.0, 11.0, 11.0, 19.0, 29.0, 49.0, 66.0, 66.0];
    for (k, &n) in passes.iter().enumerate() {
        assert_eq!(whole_after(n, false), none[k], "none stopped, n = {n}");
        assert_eq!(whole_after(n, true), every[k], "every stopped, n = {n}");
    }
}

#[test]
fn the_target_stays_within_its_limits() {
    let mut b = Budget::START;
    for _ in 0..1000 {
        b = b.adapted(false);
    }
    assert_eq!(b.target, 3.0);
    for _ in 0..1000 {
        b = b.adapted(true);
    }
    assert_eq!(b.target, 66.0);
}

thread_local! {
    static NOW: Cell<f64> = const { Cell::new(0.0) };
    static READS: Cell<u32> = const { Cell::new(0) };
}

/// A counter standing at [`NOW`], counting its readings.
fn counter() -> f64 {
    READS.with(|r| r.set(r.get() + 1));
    NOW.with(Cell::get)
}

#[test]
fn the_budget_test_follows_every_third_task() {
    NOW.with(|n| n.set(100.0));
    READS.with(|r| r.set(0));
    let mut pass = Pass::begin(counter);
    // The deadline: the reading plus ⌈10.0⌉ ms.
    NOW.with(|n| n.set(111.0));
    pass.ran();
    pass.ran();
    // Past the deadline, but not yet tested.
    assert!(!pass.stopped());
    assert_eq!(READS.with(Cell::get), 1);
    pass.ran();
    assert!(pass.stopped());
    assert_eq!(READS.with(Cell::get), 2);
    pass.end();
    assert_eq!(budget(), Budget::START.adapted(true));
}

#[test]
fn a_pass_within_its_deadline_does_not_stop() {
    NOW.with(|n| n.set(0.0));
    let mut pass = Pass::begin(counter);
    // At the deadline is not past it.
    NOW.with(|n| n.set(10.0));
    for _ in 0..9 {
        pass.ran();
    }
    assert!(!pass.stopped());
    pass.end();
    assert_eq!(budget(), Budget::START.adapted(false));
}

#[test]
fn due_tasks_are_those_due_before_now_earliest_first() {
    assert!(is_due(9, 10));
    assert!(!is_due(10, 10));
    assert!(!is_due(11, 10));
    assert!(is_due(u32::MAX, 3));
    let mut tasks = [(8, 'a'), (u32::MAX, 'b'), (5, 'c'), (8, 'd')];
    sort_due(&mut tasks, 10);
    assert_eq!(tasks.map(|t| t.1), ['b', 'c', 'a', 'd']);
}
