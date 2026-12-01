// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The Open Dynamics Engine 0.5.0 build and runtime hooks: single-precision
//! core built by `build.rs` (docs/architecture/build.md, Build scripts;
//! docs/architecture/simulation.md), the x87 trigonometric emulation ([`x87`]),
//! the C run time's per-thread generator ([`msvc_rand`]), the wasm32 C heap
//! (`c_heap`), and the global solver lock ([`STEPPING`]).

#[cfg(target_arch = "wasm32")]
pub mod c_heap;
#[cfg(test)]
#[allow(unsafe_code)]
mod harness_rules;
#[cfg(test)]
#[allow(unsafe_code)]
mod harness_rules_2;
#[cfg(test)]
#[allow(unsafe_code)]
mod harness_rules_3;
#[cfg(test)]
#[allow(unsafe_code)]
mod harness_rules_4;
pub mod msvc_rand;
pub mod x87;

use std::sync::Mutex;

/// Held by each world's parameters and step: the library keeps global state
/// (docs/behavior/physics-library.md 3.1, 8).
pub static STEPPING: Mutex<()> = Mutex::new(());

/// ODE's `dReal`: single precision (`dSINGLE`, csrc/ode/include/ode/config.h).
pub type Real = f32;

#[cfg(test)]
#[repr(C)]
struct DxWorld {
    _private: [u8; 0],
}

#[cfg(test)]
#[repr(C)]
struct DxBody {
    _private: [u8; 0],
}

#[cfg(test)]
#[repr(C)]
struct DxJoint {
    _private: [u8; 0],
}

#[cfg(test)]
#[repr(C)]
struct DxJointGroup {
    _private: [u8; 0],
}

#[cfg(test)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct DMass {
    mass: Real,
    c: [Real; 4],
    i: [Real; 12],
}

#[cfg(test)]
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Surface {
    mode: std::ffi::c_int,
    mu: Real,
    mu2: Real,
    bounce: Real,
    bounce_vel: Real,
    soft_erp: Real,
    soft_cfm: Real,
    motion1: Real,
    motion2: Real,
    slip1: Real,
    slip2: Real,
}

#[cfg(test)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DContact {
    surface: Surface,
    geom: harness_rules::ContactGeom,
    fdir1: [Real; 4],
}
