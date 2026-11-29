// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `//:premerge` holds only static checks (AGENTS.md): every test of
//! `//:premerge_checks` (`//:premerge` but its guards) is tagged `premerge`.
//! `:premerge_unwanted` (a genquery) lists those that aren't, such as a
//! browser suite pulled in by a package's suite.

use std::fs;

#[test]
fn every_test_of_the_checks_is_a_static_check() {
    let path = std::env::var("PREMERGE_UNWANTED").expect("PREMERGE_UNWANTED is set");
    let listed = fs::read_to_string(&path).expect("the query's output is readable");
    let unwanted: Vec<&str> = listed.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(
        unwanted.is_empty(),
        "//:premerge runs tests not tagged `premerge` (static checks only; browser \
         suites and engine tests belong in //... and by name):\n{}",
        unwanted.join("\n")
    );
}
