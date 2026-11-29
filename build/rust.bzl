# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""Our crates' targets: a library or binary, its unit tests, and a test per
integration test file (docs/architecture/build.md, Rust)."""

load("@bazel_lib//lib:transitions.bzl", "platform_transition_test")
load("@crates//:defs.bzl", "aliases", "all_crate_deps")
load("@gog_installer//:defs.bzl", "GOG_INSTALLER")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

# The workspace's [lints.rust] (Cargo.toml).
LINTS = ["-Dunsafe_code"]

def crate_name(name):
    return name.replace("-", "_")

def volya_library(name, deps = [], dev_deps = [], rustc_flags = [], test_data = [], test_tags = [], **kwargs):
    """A library crate and its unit tests (`<name>-unit`).

    Args:
        name: the package's crate name (hyphens allowed).
        deps: first-party dependencies.
        dev_deps: first-party dev-dependencies.
        rustc_flags: extra rustc flags.
        test_data: the unit tests' runtime data.
        test_tags: the unit tests' tags.
        **kwargs: passed to rust_library.
    """
    rust_library(
        name = name,
        crate_name = crate_name(name),
        srcs = native.glob(["src/**/*.rs"], exclude = ["src/bin/**"]),
        aliases = aliases(),
        deps = all_crate_deps(normal = True) + deps,
        proc_macro_deps = all_crate_deps(proc_macro = True),
        rustc_flags = LINTS + rustc_flags,
        **kwargs
    )
    rust_test(
        name = name + "-unit",
        crate = ":" + name,
        aliases = aliases(normal_dev = True, proc_macro_dev = True),
        deps = all_crate_deps(normal_dev = True) + dev_deps,
        proc_macro_deps = all_crate_deps(proc_macro_dev = True),
        rustc_flags = LINTS + rustc_flags,
        data = test_data,
        tags = test_tags,
    )

def volya_binary(name, srcs, crate_root = None, deps = [], rustc_flags = [], **kwargs):
    """A binary crate.

    Args:
        name: the binary's name.
        srcs: its sources.
        crate_root: its root file.
        deps: first-party dependencies.
        rustc_flags: extra rustc flags.
        **kwargs: passed to rust_binary.
    """
    rust_binary(
        name = name,
        crate_name = crate_name(name),
        srcs = srcs,
        crate_root = crate_root,
        aliases = aliases(),
        deps = all_crate_deps(normal = True) + deps,
        proc_macro_deps = all_crate_deps(proc_macro = True),
        rustc_flags = LINTS + rustc_flags,
        **kwargs
    )

def volya_integration_tests(crate, deps = [], rustc_flags = [], compile_data = [], opt = [], one_off = [], common_tags = [], **kwargs):
    """A rust_test per file in tests/ (Cargo's integration tests).

    Tests tagged `gamedata` are `manual`, out of `bazel test //...`, and
    listed in the package's `:gamedata` suite, which `//:nightly` names
    (docs/architecture/build.md, Test tiers).

    Args:
        crate: the library under test.
        deps: first-party dependencies besides `crate`.
        rustc_flags: extra rustc flags.
        compile_data: files the tests include (`#[path]`, `include!`).
        opt: the tests (the files' stems) built with `-c opt` whatever the
            command line's mode: each a `platform_transition_test` onto
            `//build/platforms:host_opt` (the platform's flags set the mode)
            of its `rust_test`, `<stem>_rust`, `manual` and in no suite.
        one_off: the tests (the files' stems) that are `manual` and in no
            suite, run by name (Test tiers, one-off).
        common_tags: tags of every test; `gamedata` gives them the game
            data.
        **kwargs: passed to every rust_test.
    """
    gamedata = "gamedata" in common_tags
    env = {}
    data = []
    if gamedata:
        # The game files (docs/architecture/build.md, Game data): only the
        # manifest is an input, the files are read beside its target; and
        # the installer, which some tests parse.
        data = ["@gog_game//:manifest.tsv", "@gog_installer//:fingerprint.txt"]
        env = {"VOLYA_GOG_GAME": "$(rootpath @gog_game//:manifest.tsv)"}
        if GOG_INSTALLER:
            env["VOLYA_GOG_INSTALLER"] = GOG_INSTALLER
    nightly = []
    for src in native.glob(["tests/*.rs"], allow_empty = True):
        stem = src[len("tests/"):-len(".rs")]
        tags = list(common_tags)
        if stem in one_off:
            tags.append("manual")
        elif gamedata:
            tags.append("manual")
            nightly.append(":" + stem)
        rust_test(
            name = stem + "_rust" if stem in opt else stem,
            crate_name = stem,
            srcs = [src],
            aliases = aliases(normal_dev = True, proc_macro_dev = True),
            deps = [crate] + all_crate_deps(normal = True, normal_dev = True) + deps,
            proc_macro_deps = all_crate_deps(proc_macro = True, proc_macro_dev = True),
            rustc_flags = LINTS + rustc_flags,
            compile_data = compile_data,
            data = data,
            env = env,
            # The transitioned test runs it; on its own it would run in the
            # command line's mode.
            tags = tags + ["manual"] if stem in opt and "manual" not in tags else tags,
            **kwargs
        )
        if stem in opt:
            # Forwards the test's runfiles and its environment
            # (RunEnvironmentInfo).
            platform_transition_test(
                name = stem,
                binary = ":" + stem + "_rust",
                target_platform = "//build/platforms:host_opt",
                tags = tags,
            )

    # An empty `tests` would mean every test of the package (documented:
    # test_suite), so a package without game-data tests has no suite.
    if nightly:
        native.test_suite(
            name = "gamedata",
            tests = nightly,
            # A suite `//...` matches runs the manual tests it names
            # (docs/architecture/build.md, Tier mechanism).
            tags = ["manual"],
        )
