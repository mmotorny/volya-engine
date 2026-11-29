# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""Every package's own targets (docs/architecture/build.md, Static checks):
rustfmt and clippy over its Rust targets, natively and for wasm32, its
files for the SPDX check, and the tests `bazel test //...` runs in it, for
//build:default_only. Called last in every BUILD.bazel."""

load("@rules_rust//rust:defs.bzl", "rust_clippy_test", "rustfmt_test")

_RUST_KINDS = ["rust_binary", "rust_library", "rust_shared_library", "rust_test"]

# A static check's tags: `premerge` for //build:premerge_only, `manual` to keep
# it out of `bazel test //...` (they gate merging, by name: `//:premerge`).
PREMERGE = ["premerge", "manual"]

def volya_package(wasm = True):
    """`fmt`, `clippy`, `clippy_wasm`, `all_files` and the suites `lints`,
    `default_tests` and `all_tests`.

    Args:
        wasm: whether the package's crates build for wasm32, for clippy there.
    """
    targets = [
        ":" + r["name"]
        for r in native.existing_rules().values()
        if r["kind"] in _RUST_KINDS
    ]
    lints = []
    if targets:
        rustfmt_test(
            name = "fmt",
            targets = targets,
            tags = PREMERGE,
        )
        rust_clippy_test(
            name = "clippy",
            targets = targets,
            tags = PREMERGE,
        )
        lints += [":fmt", ":clippy"]
        if wasm:
            rust_clippy_test(
                name = "clippy_wasm",
                platform = Label("//build/platforms:wasm32"),
                targets = targets,
                tags = PREMERGE,
            )
            lints.append(":clippy_wasm")
    # What `bazel test //...` runs in the package, named explicitly: its tests
    # and test suites not tagged `manual` (genquery takes no wildcards).
    default = [
        ":" + r["name"]
        for r in native.existing_rules().values()
        if (r["kind"].endswith("_test") or r["kind"] == "test_suite") and
           "manual" not in r.get("tags", [])
    ]
    # Every test and test suite of the package but the static checks, for
    # //:all_tests (which they check: //tools/suites:areas).
    every = [
        ":" + r["name"]
        for r in native.existing_rules().values()
        if (r["kind"].endswith("_test") or r["kind"] == "test_suite") and
           "premerge" not in r.get("tags", [])
    ]
    native.filegroup(
        name = "all_files",
        srcs = native.glob(["**"], allow_empty = True),
        visibility = ["//:__pkg__"],
    )
    # Tagged `premerge`: an empty `tests` would mean every non-manual test of
    # the package, the tag keeps it to static checks.
    native.test_suite(
        name = "lints",
        tags = PREMERGE,
        tests = lints,
        visibility = ["//:__pkg__"],
    )
    # Manual, as every suite here: `bazel test //...` would run every test a
    # suite it matches names.
    native.test_suite(
        name = "default_tests",
        tags = ["manual"],
        tests = default,
        visibility = ["//:__pkg__"],
    )
    native.test_suite(
        name = "all_tests",
        tags = ["manual"],
        tests = every,
        visibility = ["//:__pkg__"],
    )
