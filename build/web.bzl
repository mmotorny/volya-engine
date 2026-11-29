# SPDX-FileCopyrightText: 2026 Maksym Motorny
# SPDX-License-Identifier: BSD-3-Clause

"""The web app's site (docs/architecture/build.md, The web app): the wasm
built for wasm32 in a site's profile and features, through wasm-bindgen, with
the static files and the third-party notices (build/notices.bzl), stamped.

A macro, not a rule: every site is the same four bazel_lib steps (the wasm
through `platform_transition_filegroup`, wasm-bindgen and the stamp as
`run_binary`, the assembly as `copy_to_directory`); the macro names them once
for the three sites. The stamp stays our tool (`tools/site stamp`): it hashes
the assembled files into the engine and the service worker."""

load("@bazel_lib//lib:copy_to_directory.bzl", "copy_to_directory")
load("@bazel_lib//lib:run_binary.bzl", "run_binary")
load("@bazel_lib//lib:transitions.bzl", "platform_transition_filegroup")

def web_site(name, wasm, platform, notices, static, static_root = "static", **kwargs):
    """A site directory, `name`: the static files, the wasm-bindgen output in
    `pkg/` and the notices as `third-party-licenses.txt`, stamped for tests.

    Args:
      name: The site directory's name.
      wasm: The engine's `rust_shared_library`.
      platform: Its wasm32 platform, whose flags set the profile and the
        features (build/platforms).
      notices: The third-party notices (a third_party_notices target).
      static: The static files.
      static_root: Their directory, relative to the package.
      **kwargs: Common attributes of the site's target.
    """
    package = native.package_name()
    platform_transition_filegroup(
        name = name + "_wasm",
        srcs = [wasm],
        target_platform = platform,
        visibility = ["//visibility:private"],
    )
    run_binary(
        name = name + "_bindgen",
        srcs = [":" + name + "_wasm"],
        args = [
            "--target",
            "web",
            "--no-typescript",
            "--out-name",
            "volya_engine_web",
            "--out-dir",
            "$(RULEDIR)/{}_pkg".format(name),
            "$(execpath :{}_wasm)".format(name),
        ],
        out_dirs = [name + "_pkg"],
        mnemonic = "WasmBindgen",
        progress_message = "Running wasm-bindgen for %{label}",
        tool = Label("@tools//:wasm-bindgen-cli__wasm-bindgen"),
        visibility = ["//visibility:private"],
    )
    copy_to_directory(
        name = name + "_files",
        srcs = static + [notices, ":" + name + "_bindgen"],
        root_paths = [package + "/" + static_root, package],
        replace_prefixes = {
            name + "_pkg": "pkg",
            "third_party_notices.txt": "third-party-licenses.txt",
        },
        visibility = ["//visibility:private"],
    )
    run_binary(
        name = name,
        srcs = [":" + name + "_files"],
        args = ["stamp", "$(execpath :{}_files)".format(name), "$(RULEDIR)/" + name],
        out_dirs = [name],
        mnemonic = "WebSite",
        progress_message = "Building the site %{label}",
        tool = Label("//tools/site"),
        **kwargs
    )
