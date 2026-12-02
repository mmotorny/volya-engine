// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Shot dispersion (docs/behavior/weapon-dispersion.md, WP-4, cited by
//! section): the dispersion θ, the weapon's part plus the holder's term
//! (1), the remembered `k_disp` (1.3), the player's term (1.5) with its
//! camera speed (1.7), a bullet turned within θ (2), and the crosshair's
//! value and target radius (3). `dispersion_start` is the shot loop's
//! (weapon-firing.md 3.2, [`super::firing`]).
//!
//! The statements the review disputed are unestablished; the spec's main
//! text stands in for each.
// TODO(#1838): the disputed rounding and order of 1.5's "runs" product and
// 2.2's deviation, and a u₁ of 0.

use std::io;

use crate::config::{Config, value};
use crate::movement::Flags;

use super::{Holder, Weapon, invalid};

/// π/180 in single precision: keys in degrees are multiplied by it when
/// read (conventions).
pub const DEGREES: f32 = 0.017_453_292;

/// The crosshair's value while `cl_dynamiccrosshair` is off, radians (3).
pub const STATIC_CROSSHAIR: f32 = 0.02;

/// A weapon's five `PDM_*` factors (1.5), each 1 when its key is absent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdmFactors {
    /// `PDM_disp_base`, *Pb*.
    pub base: f32,
    /// `PDM_disp_vel_factor`, *Pv*.
    pub vel: f32,
    /// `PDM_disp_accel_factor`, *Pa*.
    pub accel: f32,
    /// `PDM_disp_crouch`, *Pc*.
    pub crouch: f32,
    /// `PDM_disp_crouch_no_acc`, *Pn*.
    pub crouch_no_acc: f32,
}

/// No active weapon: every factor 1 (1.5).
impl Default for PdmFactors {
    fn default() -> Self {
        Self {
            base: 1.0,
            vel: 1.0,
            accel: 1.0,
            crouch: 1.0,
            crouch_no_acc: 1.0,
        }
    }
}

/// A weapon section's dispersion keys, read when the weapon is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct DispersionConfig {
    /// `fire_dispersion_base`, read in degrees, radians (1.2; weapon-firing.md
    /// 6.3).
    pub base: f32,
    /// `fire_dispersion_condition_factor` (1.2).
    pub condition_factor: f32,
    /// The silencer section's `fire_dispersion_base_k`, 1 when absent
    /// (weapon-firing.md 6.3): the section the weapon's `silencer_name`
    /// names (inventory-screen.md 5.8), 1 without one.
    pub silencer_k: f32,
    pub factors: PdmFactors,
    /// `min_radius` and `max_radius`: read, no use found (4).
    pub min_radius: f32,
    pub max_radius: f32,
}

impl DispersionConfig {
    /// Weapon section `section` of `system`: a missing key the spec gives
    /// no default for is an error of reading the configuration.
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let float = |key: &str| s.read(key).map(value::float);
        let factor = |key: &str| s.get(key).flatten().map_or(1.0, value::float);
        let silencer = s.get("silencer_name").flatten().map(str::trim);
        let silencer_k = (silencer.and_then(|name| system.section(name)))
            .and_then(|s| s.get("fire_dispersion_base_k").flatten())
            .map_or(1.0, value::float);
        Ok(Self {
            base: float("fire_dispersion_base")? * DEGREES,
            condition_factor: float("fire_dispersion_condition_factor")?,
            silencer_k,
            factors: PdmFactors {
                base: factor("PDM_disp_base"),
                vel: factor("PDM_disp_vel_factor"),
                accel: factor("PDM_disp_accel_factor"),
                crouch: factor("PDM_disp_crouch"),
                crouch_no_acc: factor("PDM_disp_crouch_no_acc"),
            },
            min_radius: float("min_radius")?,
            max_radius: float("max_radius")?,
        })
    }

    /// The weapon's part *W* (1.2) at condition `condition` with remembered
    /// `k_disp`, in the silencer case when `silencer`.
    pub fn weapon_part(&self, condition: f32, k_disp: f32, silencer: bool) -> f32 {
        let b = if silencer {
            self.base * self.silencer_k
        } else {
            self.base
        };
        ((1.0 - condition) * self.condition_factor + 1.0) * b * k_disp
    }
}

/// The player section's `disp_*` keys (1.5), read when the player is
/// loaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerDispersion {
    /// `disp_base`, read in degrees, radians: *Db*.
    pub base: f32,
    /// `disp_aim`, read in degrees, radians: *Da*.
    pub aim: f32,
    /// `disp_vel_factor`, *Kv*.
    pub vel_factor: f32,
    /// `disp_accel_factor`, *Ka*.
    pub accel_factor: f32,
    /// `disp_crouch_factor`, *Kc*.
    pub crouch_factor: f32,
    /// `disp_crouch_no_acc_factor`, *Kn*.
    pub crouch_no_acc_factor: f32,
}

/// The player's inputs to its term (1.5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerAim {
    /// The aiming flag.
    pub aiming: bool,
    /// The active weapon's factors and zoom progress *r* (1.6), `None`
    /// without an active weapon.
    pub weapon: Option<(PdmFactors, f32)>,
    /// The movement state's crouch flag.
    pub crouched: bool,
    /// The run rule's result ([`runs`]).
    pub runs: bool,
    /// The body speed *v_b*, m/s.
    pub body_speed: f32,
    /// The camera speed *v_c*, m/s (1.7).
    pub camera_speed: f32,
}

/// The player's dispersion term's run input (1.5): `PM` 4.1's rule on the
/// movement state `flags` and the aiming flag, without the ability
/// condition.
// TODO(#1839): the lean flags, taken as clear.
pub fn runs(always_run: bool, flags: &Flags, aiming: bool) -> bool {
    let exempt = flags.crouch || flags.jump || flags.landing || flags.climbing;
    (always_run != flags.accel) && !(aiming && !exempt)
}

impl PlayerDispersion {
    /// The player's section `section` of `system`; a missing key is an
    /// error of reading the configuration.
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let float = |key: &str| system.read(section, key).map(value::float);
        Ok(Self {
            base: float("disp_base")? * DEGREES,
            aim: float("disp_aim")? * DEGREES,
            vel_factor: float("disp_vel_factor")?,
            accel_factor: float("disp_accel_factor")?,
            crouch_factor: float("disp_crouch_factor")?,
            crouch_no_acc_factor: float("disp_crouch_no_acc_factor")?,
        })
    }

    /// The player's term *H* (1.5), radians.
    pub fn term(&self, a: &PlayerAim) -> f32 {
        if a.aiming && a.weapon.is_some_and(|(_, r)| r >= 1.0) {
            return self.aim;
        }
        let p = a.weapon.map_or_else(PdmFactors::default, |(p, _)| p);
        let kv = self.vel_factor;
        let mut h = self.base * p.base;
        h *= 1.0 + a.camera_speed * 0.1 * kv * p.vel;
        if a.runs {
            h *= 1.0 + a.body_speed * 0.1 * kv * p.vel * (1.0 + self.accel_factor * p.accel);
        } else {
            h *= 1.0 + a.body_speed * 0.1 * kv * p.vel;
        }
        if a.crouched {
            h *= 1.0 + self.crouch_factor * p.crouch;
            if !a.runs {
                h *= 1.0 + self.crouch_no_acc_factor * p.crouch_no_acc;
            }
        }
        h
    }
}

/// The player's camera speed (1.7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraSpeed {
    /// *v_c*, m/s.
    pub speed: f32,
    /// The remembered position *p′*.
    last: [f32; 3],
}

/// As the player is created: *v_c* 0, *p′* (0, 0, 1).
impl Default for CameraSpeed {
    fn default() -> Self {
        Self {
            speed: 0.0,
            last: [0.0, 0.0, 1.0],
        }
    }
}

impl CameraSpeed {
    /// A client update of the player in no holder with its camera at `p`
    /// and display frame time `dt_f`: *v_c* = |*p′* − *p*| / `dt_f`, then
    /// *p′* ← *p*. With `dt_f` 0 (a paused game) nothing (believed never
    /// computed then, 6).
    pub fn update(&mut self, p: [f32; 3], dt_f: f32) {
        if dt_f <= 0.0 {
            return;
        }
        let d = [0, 1, 2].map(|i| self.last[i] - p[i]);
        self.speed = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / dt_f;
        self.last = p;
    }
}

/// 1/32767 in single precision.
const UNIT: f32 = (1.0 / 32767.0) as f32;
/// π/32767 in single precision, 9.5876727 × 10⁻⁵ (2.2 step 3).
const HALF_TURN: f32 = (std::f64::consts::PI / 32767.0) as f32;

/// A bullet's direction (2.2): unit shot direction `d` turned at random
/// within `theta`, drawing from the shared generator `draw` and the C
/// runtime's `rand`.
pub fn deviate(
    d: [f32; 3],
    theta: f32,
    draw: &mut dyn FnMut() -> u32,
    rand: &mut dyn FnMut() -> u32,
) -> [f32; 3] {
    let alpha = if theta == 0.0 {
        0.0
    } else {
        let s = theta * 0.333_333_34;
        let e = loop {
            let u1 = draw() as f32 * UNIT;
            let u2 = draw() as f32 * UNIT;
            // A u₁ of 0 makes e infinite, kept only with a u₂ of 0.
            let e = -f64::from(u1).ln();
            if f64::from(u2) <= (-(e - 1.0) * (e - 1.0) / 2.0).exp() {
                break e as f32;
            }
        };
        let k = if rand() % 2 == 1 {
            1.253_918_5
        } else {
            -1.253_918_5
        };
        (k * e * s).max(-theta).min(theta)
    };
    let phi = draw() as f32 * HALF_TURN;
    let v1 = if d[0].abs() < d[1].abs() {
        let l = (d[1] * d[1] + d[2] * d[2]).sqrt();
        [0.0, d[2] / l, -d[1] / l]
    } else {
        let l = (d[0] * d[0] + d[2] * d[2]).sqrt();
        [-d[2] / l, 0.0, d[0] / l]
    };
    let v2 = [
        v1[1] * d[2] - v1[2] * d[1],
        v1[2] * d[0] - v1[0] * d[2],
        v1[0] * d[1] - v1[1] * d[0],
    ];
    let t = f64::from(alpha).tan();
    let ts = (t * f64::from(phi).sin()) as f32;
    let tc = (t * f64::from(phi).cos()) as f32;
    let b = [0, 1, 2].map(|i| d[i] + ts * v1[i] + tc * v2[i]);
    let k = (1.0 / (b[0] * b[0] + b[1] * b[1] + b[2] * b[2])).sqrt();
    b.map(|c| c * k)
}

/// The crosshair's target radius in pixels (3) for value `x`, the
/// projection matrix last applied `projection` (row-vector convention) and
/// render target width `width`: |*X* / *Y*| × *w* × 0.5 of the point
/// (0.2 sin *x*, 0, 0.2, 1) × `projection`.
pub fn crosshair_radius(x: f32, projection: &[[f32; 4]; 4], width: f32) -> f32 {
    let p = [0.2 * x.sin(), 0.0, 0.2, 1.0];
    let column = |j: usize| (0..4).map(|i| p[i] * projection[i][j]).sum::<f32>();
    (column(0) / column(3)).abs() * width * 0.5
}

impl Weapon {
    /// The remembered `k_disp` as the weapon comes online with `rounds` in
    /// its magazine of ammunition type `ammo_type` (1.3): that type's
    /// `k_disp` when there are rounds.
    pub fn came_online(&mut self, rounds: u16, ammo_type: u8) {
        let round = (self.fire.as_ref()).and_then(|c| c.rounds.get(usize::from(ammo_type)));
        if rounds > 0
            && let Some(round) = round
        {
            self.k_disp = round.k_disp;
        }
    }

    /// The dispersion θ (1.1), radians, with `holder`: the remembered
    /// `k_disp` first taken from the round fired next when the magazine
    /// holds rounds (1.3), then the weapon's part plus the holder's term.
    /// A weapon without its keys loaded has no part of its own.
    pub fn dispersion(&mut self, holder: &Holder<'_>) -> f32 {
        self.sync_magazine(holder);
        let last = self.magazine.last().copied();
        let round = last.and_then(|t| self.fire.as_ref()?.rounds.get(usize::from(t)));
        if let Some(round) = round {
            self.k_disp = round.k_disp;
        }
        self.theta(holder)
    }

    /// θ with the remembered `k_disp` as it is (1.1).
    pub(super) fn theta(&self, holder: &Holder<'_>) -> f32 {
        let w = (self.dispersion.as_ref()).map_or(0.0, |c| {
            c.weapon_part(holder.condition, self.k_disp, holder.silencer)
        });
        w + holder.frame.dispersion
    }
}

#[cfg(test)]
mod tests;
