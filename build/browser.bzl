# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""Browser suites as tests (docs/architecture/build.md, Browser suites): one
per suite and target, `bazel_skylib`'s `native_test` of `//tools/suite
TARGET SUITE SITE SITE_NEXT [REFERENCES]` on the test site. The paths are
arguments, as Bazel expands `$(rootpath)` in a test's `args` but
`native_test` passes its `env` as written (both measured, bazel_skylib
1.9.2, Bazel 9.3.3)."""

load("@bazel_skylib//rules:native_binary.bzl", "native_test")
load("@gog_installer//:defs.bzl", "GOG_INSTALLER")
load("@local_tools//:defs.bzl", "CACHE_DIR", "HOME")

# Suites that measure (docs/architecture/build.md, Browser suites).
MEASURING = ["draw-calls", "fidelity", "game-level", "game-memory"]

def suite_group(name, tests):
    """A test_suite of browser suites. The tier filter applies to the tests
    it expands to (docs/architecture/build.md, Tier mechanism), so it needs
    no `manual`.

    Args:
        name: the group's name.
        tests: the suites.
    """
    native.test_suite(name = name, tests = tests)

def browser_suite(suite, target, tags = [], timeout = "moderate", gamedata = True, references = None, references_root = None, oneoff = False):
    """`<suite>_<target>`: the browser suite `suite` on `target`.

    Args:
        suite: the suite's name (tests/browser/<suite>.js).
        target: `chrome` or `iphone`.
        tags: tags besides the ones every suite has (`browser`, its tier's).
        timeout: Bazel's timeout (the suite's report timeout is its own).
        gamedata: whether the suite reads the installer.
        references: what the page compares with (the fidelity,
            audio-fidelity, d3d9probes and platform suites'), served as
            `<suite>/...`.
        references_root: the folder that holds `<suite>/`, or a file in it
            (the runner's REFERENCES); `references` when that is the folder.
        oneoff: in the one-off tier instead of the nightly one
            (docs/architecture/build.md, Test tiers).
    """
    # The iOS Simulator and the measurements run alone on the machine.
    if (target == "iphone" or suite in MEASURING) and "exclusive" not in tags:
        fail("{} on {} must be tagged exclusive".format(suite, target))
    browser = "@local_tools//:chrome_version.txt" if target == "chrome" else "@local_tools//:simulator_runtime.txt"
    site = "//platforms/web:site_test"
    site_next = "//platforms/web:site_next"
    args = [target, suite, "$(rootpath {})".format(site), "$(rootpath {})".format(site_next)]
    data = [browser, site, site_next] + native.glob(["*.js", "*.html"])
    if references:
        data.append(references)
        if references_root:
            data.append(references_root)
        args.append("$(rootpath {})".format(references_root or references))
    env = {
        # The user's: under Bazel's own HOME, Chrome sends no report
        # (measured; why is not known).
        "HOME": HOME,
        "VOLYA_CACHE": CACHE_DIR,
        "VOLYA_TESTS": native.package_name(),
    }
    if gamedata:
        data.append("@gog_installer//:fingerprint.txt")
        if GOG_INSTALLER:
            env["VOLYA_GOG_INSTALLER"] = GOG_INSTALLER
    name = "{}_{}".format(suite.replace("-", "_"), target)
    native_test(
        name = name,
        src = "//tools/suite",
        out = name,
        args = args,
        data = data,
        env = env,
        # The nightly or one-off tier, never `bazel test //...`; the real
        # browser and Simulator, profiles outside the execroot; one browser
        # suite at a time per invocation (--local_resources).
        tags = ["browser", "oneoff" if oneoff else "nightly", "no-sandbox", "resources:browser:1"] + tags,
        timeout = timeout,
    )
