// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Builds the physics library comparison's scenarios (`csrc/scenarios.c`)
//! and driver (`native.c`) against our build, natively and for wasm32 (the engine
//! worker's check, docs/testing.md), and its comparison (`compare.c`) natively.

use std::env;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("csrc");
    let wasm = env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "wasm32";
    for file in ["compare.c", "harness.h", "native.c", "scenarios.c"] {
        println!("cargo:rerun-if-changed=csrc/{file}");
    }

    let mut h = cc::Build::new();
    h.std("c99")
        .opt_level(2)
        .warnings(true)
        .flag("-ffp-contract=off")
        .flag("-fno-fast-math")
        .file(root.join("scenarios.c"))
        .file(root.join("native.c"));
    if wasm {
        wasm_toolchain(&mut h);
    } else {
        h.file(root.join("compare.c"));
    }
    h.compile("volya_ode_harness");
}

/// LLVM clang for wasm32 with wasi-sdk's C headers; nothing of theirs is
/// linked.
fn wasm_toolchain(build: &mut cc::Build) {
    println!("cargo:rerun-if-env-changed=VOLYA_WASM_CLANG");
    let clang = env::var_os("VOLYA_WASM_CLANG")
        .expect("VOLYA_WASM_CLANG names the wasm32 clang (Bazel sets it)");
    let bin = PathBuf::from(clang)
        .parent()
        .expect("VOLYA_WASM_CLANG names a file")
        .to_path_buf();
    let sysroot = bin.parent().unwrap().join("share/wasi-sysroot");
    build
        .compiler(bin.join("clang"))
        .archiver(bin.join("llvm-ar"))
        .ranlib(bin.join("llvm-ranlib"))
        .flag("--no-default-config")
        .flag("--target=wasm32-wasip1")
        .flag(format!("--sysroot={}", sysroot.display()));
}
