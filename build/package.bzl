# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""Every package's own targets (docs/architecture/build.md, Test tiers):
rustfmt and clippy over its Rust targets, natively and for wasm32, and its
files for the SPDX check. Called last in every BUILD.bazel."""

load("@rules_rust//rust:defs.bzl", "rust_clippy_test", "rustfmt_test")

_RUST_KINDS = ["rust_binary", "rust_library", "rust_shared_library", "rust_test"]

# The premerge tier's tag (`bazel test --config=premerge //...`). Every
# member needs the user's approval (docs/architecture/build.md, Test tiers).
PREMERGE = ["premerge"]

def volya_package(wasm = True):
    """`fmt`, `clippy`, `clippy_wasm` and `all_files`.

    Args:
        wasm: whether the package's crates build for wasm32, for clippy there.
    """
    targets = [
        ":" + r["name"]
        for r in native.existing_rules().values()
        if r["kind"] in _RUST_KINDS
    ]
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
        if wasm:
            rust_clippy_test(
                name = "clippy_wasm",
                platform = Label("//build/platforms:wasm32"),
                targets = targets,
                tags = PREMERGE,
            )
    native.filegroup(
        name = "all_files",
        srcs = native.glob(["**"], allow_empty = True),
        visibility = ["//:__pkg__"],
    )
