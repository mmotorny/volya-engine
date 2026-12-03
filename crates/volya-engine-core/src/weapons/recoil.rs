// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Recoil (docs/behavior/weapon-recoil.md, WP-5, cited by section): the
//! keys (1), the shot effect with its own generator (2), a shot of the
//! player's weapon (3), the kick (4), the processing and relaxation of
//! each camera update (5), the moves into the first-person camera it asks
//! for (6) and the reset when firing stops (7). The player's camera
//! manager keeps the effect in its list ([`crate::camera_effects`]) as
//! number [`SHOT_EFFECT`]; the level runs the steps that touch the list
//! and the camera.
//!
//! A stalker's own shot effect (stalker-weapons.md 4.5) is the same kind:
//! [`ShotEffect::set_up`], [`ShotEffect::stalker_shot`] and
//! [`ShotEffect::relax`]; what it changes is [`crate::stalker_weapons`]'s.

use std::f32::consts::{FRAC_PI_2, PI};
use std::io;

use crate::config::{Config, value};

use super::dispersion::DEGREES;
use super::firing::FiringKind;
use super::invalid;

/// The shot effect's number in the player's camera manager (2).
pub const SHOT_EFFECT: u32 = 4;

/// f32(10⁻⁷), the threshold of sections 4 and 5.
const EPSILON: f32 = 1e-7;

/// f32(2/32,767), a draw's scale to 0 … 2 (4).
const DRAW_SCALE: f32 = (2.0f64 / 32_767.0) as f32;

/// *c* of 4 step 4: the 32-bit float of bits 0x36CCCE6A.
fn limit_scale() -> f32 {
    f32::from_bits(0x36CC_CE6A)
}

/// The kick's keys every firing kind reads with the shot parameters
/// (1.1), radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KickKeys {
    /// `cam_dispersion`.
    pub dispersion: f32,
    /// `cam_dispersion_inc`, 0 when absent.
    pub dispersion_inc: f32,
}

/// A weapon section's recoil keys (1.1), angles in radians.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoilKeys {
    /// `cam_max_angle`.
    pub max_angle: f32,
    /// `cam_relax_speed`, radians per second.
    pub relax_speed: f32,
    /// `cam_relax_speed_ai`, the converted `cam_relax_speed` when absent.
    pub relax_speed_ai: f32,
    /// `cam_max_angle_horz`.
    pub max_angle_horz: f32,
    /// `cam_step_angle_horz`.
    pub step_angle_horz: f32,
    /// `cam_dispertion_frac`, f32(0.7) when absent.
    pub dispertion_frac: f32,
    /// Read by the firing kinds only: `None` for the knife.
    pub kick: Option<KickKeys>,
    /// The silencer section's `cam_dispersion_k` (weapon-firing.md 6.3):
    /// 1 when absent, else kept within 0 … 1; the section the weapon's
    /// `silencer_name` names, 1 without one.
    pub silencer_k: f32,
}

impl RecoilKeys {
    /// Weapon section `section` of `system` (1.1): a missing key the spec
    /// gives no default for is an error of reading the configuration.
    pub fn read(system: &Config, section: &str) -> io::Result<Self> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let angle = |key: &str| s.read(key).map(|v| value::float(v) * DEGREES);
        let get = |key: &str| s.get(key).flatten();
        let relax_speed = angle("cam_relax_speed")?;
        let firing = FiringKind::of(s.read("class")?.trim()).is_some();
        let kick = if firing {
            Some(KickKeys {
                dispersion: angle("cam_dispersion")?,
                dispersion_inc: get("cam_dispersion_inc")
                    .map_or(0.0, |v| value::float(v) * DEGREES),
            })
        } else {
            None
        };
        let silencer = get("silencer_name").map(str::trim);
        let silencer_k = (silencer.and_then(|name| system.section(name)))
            .and_then(|s| s.get("cam_dispersion_k").flatten())
            .map_or(1.0, |v| value::float(v).clamp(0.0, 1.0));
        Ok(Self {
            max_angle: angle("cam_max_angle")?,
            relax_speed,
            relax_speed_ai: get("cam_relax_speed_ai")
                .map_or(relax_speed, |v| value::float(v) * DEGREES),
            max_angle_horz: angle("cam_max_angle_horz")?,
            step_angle_horz: angle("cam_step_angle_horz")?,
            dispertion_frac: get("cam_dispertion_frac").map_or(0.7, value::float),
            kick,
            silencer_k,
        })
    }

    /// The kick's angle *a* = *n* × `cam_dispersion_inc` +
    /// `cam_dispersion` at counter `n` (3 step 4), both multiplied by
    /// `cam_dispersion_k` in the silencer case (`silencer`, 1.1); `None`
    /// for the knife.
    pub fn angle(&self, n: i32, silencer: bool) -> Option<f32> {
        let k = self.kick?;
        let (dispersion, inc) = if silencer {
            (
                k.dispersion * self.silencer_k,
                k.dispersion_inc * self.silencer_k,
            )
        } else {
            (k.dispersion, k.dispersion_inc)
        };
        Some(n as f32 * inc + dispersion)
    }

    /// The five values a shot effect the player's shot makes holds (2).
    pub fn values(&self) -> EffectValues {
        EffectValues {
            max_angle: self.max_angle.abs(),
            relax_speed: self.relax_speed.abs(),
            frac: self.dispertion_frac.abs(),
            max_angle_horz: self.max_angle_horz,
            step_angle_horz: self.step_angle_horz,
        }
    }

    /// The values a stalker's shot effect is set up with
    /// (stalker-weapons.md 4.5): *R* from `cam_relax_speed_ai`.
    pub fn stalker_values(&self) -> EffectValues {
        EffectValues {
            relax_speed: self.relax_speed_ai.abs(),
            ..self.values()
        }
    }
}

/// The five values of a shot effect (2): *M*, *R*, *f*, *Mh* and *Sh*.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectValues {
    pub max_angle: f32,
    pub relax_speed: f32,
    pub frac: f32,
    pub max_angle_horz: f32,
    pub step_angle_horz: f32,
}

/// What the player's weapon hands on with a shot (3): the values a new
/// effect takes, the kick's angle *a* and whether the current fire mode
/// is 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kick {
    pub values: EffectValues,
    pub angle: f32,
    pub single: bool,
}

/// A stalker's shot effect's offsets (*v*, *h*) while it is active
/// (stalker-weapons.md 4.5).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShotOffsets {
    pub v: f32,
    pub h: f32,
}

/// dir(α, β) = (−sin α · cos β, sin β, cos α · cos β) (5 step 2).
pub fn dir(a: f32, b: f32) -> [f32; 3] {
    [-a.sin() * b.cos(), b.sin(), a.cos() * b.cos()]
}

/// The heading *H* and elevation *E* of direction `d` (5 step 1).
pub fn heading_elevation(d: [f32; 3]) -> (f32, f32) {
    let [x, y, z] = d;
    let flat = x.abs() < EPSILON && z.abs() < EPSILON;
    let h = if flat {
        0.0
    } else if z.abs() < EPSILON {
        if x > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 }
    } else if z >= 0.0 {
        -(x / z).atan()
    } else {
        PI - (x / z).atan()
    };
    let root = (x * x + z * z).sqrt();
    let e = if flat || root < EPSILON {
        if y.abs() < EPSILON {
            0.0
        } else if y > 0.0 {
            FRAC_PI_2
        } else {
            -FRAC_PI_2
        }
    } else {
        (y / root).atan()
    };
    (h, e)
}

/// *x* moved toward 0 by `step` (5 steps 2 – 5): added when *x* < 0,
/// subtracted otherwise; whether it passed 0 to the other sign.
fn toward_zero(x: &mut f32, step: f32) -> bool {
    if *x < 0.0 {
        *x += step;
        *x > 0.0
    } else {
        *x -= step;
        *x < 0.0
    }
}

/// The shot effect (2).
#[derive(Clone, Debug, PartialEq)]
pub struct ShotEffect {
    pub values: EffectValues,
    /// The vertical and horizontal offsets *v* and *h*.
    pub v: f32,
    pub h: f32,
    /// The vertical and horizontal deltas *dv* and *dh*.
    pub dv: f32,
    pub dh: f32,
    pub active: bool,
    /// The delta flag.
    pub delta: bool,
    /// The mode flag.
    pub mode: bool,
    /// Its own generator state *s*.
    state: u32,
    seed_mark: u32,
}

impl Default for ShotEffect {
    /// A stalker's, made with it (stalker-weapons.md 4.5): its values set
    /// up from each weapon it takes, all 0 before.
    fn default() -> Self {
        Self::new(EffectValues::default())
    }
}

impl ShotEffect {
    /// A new effect with `values` (2): *v* = f32(−10⁻⁷), *h* = 0, the
    /// deltas 0, the flags clear, the generator state 1, the seed mark 0.
    pub fn new(values: EffectValues) -> Self {
        Self {
            values,
            v: -1e-7,
            h: 0.0,
            dv: 0.0,
            dh: 0.0,
            active: false,
            delta: false,
            mode: false,
            state: 1,
            seed_mark: 0,
        }
    }

    /// Its generator state and seed mark (2, 9).
    pub fn seed_state(&self) -> (u32, u32) {
        (self.state, self.seed_mark)
    }

    /// A draw (2): the shared generator's formula on its own state.
    fn draw(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.state >> 16) & 0x7fff
    }

    /// 3 step 3: with the seed mark 0, the state and the mark become
    /// `seed`.
    fn take_seed(&mut self, seed: u32) {
        if self.seed_mark == 0 {
            self.state = seed;
            self.seed_mark = seed;
        }
    }

    /// **The kick** (4) with angle `a`, in 32-bit floats.
    // TODO(#1922): the steps draw twice, three times at the upper limit,
    // while the spec's summary says three and four; the steps stand.
    pub fn kick(&mut self, a: f32) {
        let EffectValues {
            max_angle: m,
            frac: f,
            max_angle_horz: mh,
            step_angle_horz: sh,
            ..
        } = self.values;
        let (v0, h0) = (self.v, self.h);
        let u1 = self.draw() as f32 * DRAW_SCALE - 1.0;
        self.v += ((1.0 - f) * u1 + f) * a;
        self.v = within(self.v, m);
        if (self.v - m).abs() < EPSILON {
            self.v *= self.draw() as f32 * limit_scale() + 0.9;
        }
        let u3 = self.draw() as f32 * DRAW_SCALE - 1.0;
        self.h += (self.v / m) * sh * u3;
        self.h = within(self.h, mh);
        self.dv = self.v - v0;
        self.dh = self.h - h0;
        self.active = true;
        self.delta = true;
    }

    /// A shot of a firearm held by the player (3 steps 2 – 5): the
    /// deltas moved into the camera by `turn` (*dv*, *dh*; section 6)
    /// when the mode flag is set, the mode flag set from `kick.single`,
    /// the seed `seed` taken, the kick, then outside fire mode 1 the
    /// effect made inactive and the deltas moved into the camera.
    pub fn player_shot(&mut self, kick: &Kick, seed: u32, turn: &mut dyn FnMut(f32, f32)) {
        if self.mode {
            turn(self.dv, self.dh);
        }
        self.mode = kick.single;
        self.take_seed(seed);
        self.kick(kick.angle);
        if !kick.single {
            self.active = false;
            turn(self.dv, self.dh);
        }
    }

    /// Processing in a camera update (5) of the manager's direction `d`
    /// over frame time `dt`: the direction it leaves. Inactive, nothing.
    pub fn process(&mut self, d: [f32; 3], dt: f32) -> [f32; 3] {
        if !self.active {
            return d;
        }
        let (heading, elevation) = heading_elevation(d);
        let out = if !self.mode {
            dir(heading + self.h, elevation + self.v)
        } else if self.delta {
            dir(heading + self.dh, elevation + self.dv)
        } else {
            d
        };
        self.relax(dt);
        out
    }

    /// **Relaxation** (5) over `dt`, only while active.
    // TODO(#1906): whether *t* and *td* divide by *R* or multiply by
    // f32(1/*R*) is disputed in review; the division as written stands in.
    pub fn relax(&mut self, dt: f32) {
        if !self.active {
            return;
        }
        let r = self.values.relax_speed;
        let rate = |x: f32, along: f32| {
            let t = along.abs() / r;
            if t.abs() < EPSILON { 0.0 } else { x.abs() / t }
        };
        let kh = rate(self.h, self.v);
        let kdh = rate(self.dh, self.dv);
        toward_zero(&mut self.h, dt * kh);
        if self.delta {
            toward_zero(&mut self.dh, dt * kdh);
        }
        if toward_zero(&mut self.v, dt * r) {
            self.active = false;
        }
        if self.delta && toward_zero(&mut self.dv, dt * r) {
            self.delta = false;
        }
        if !self.active {
            self.v = 0.0;
            self.h = 0.0;
            self.seed_mark = 0;
            self.delta = false;
        }
        if !self.delta {
            self.dv = 0.0;
            self.dh = 0.0;
        }
    }

    /// Firing stops (7): an inactive effect is reset, *v* = *h* = 0 and
    /// the seed mark 0; an active one is left as it is.
    pub fn firing_stopped(&mut self) {
        if !self.active {
            self.v = 0.0;
            self.h = 0.0;
            self.seed_mark = 0;
        }
    }

    /// A stalker's set-up as it takes a weapon (stalker-weapons.md 4.5):
    /// the five values become `values` (the offsets, flags and generator
    /// stay).
    pub fn set_up(&mut self, values: EffectValues) {
        self.values = values;
    }

    /// A stalker's shot (stalker-weapons.md 4.5): the seed `seed` taken
    /// with the seed mark 0, then the kick by `a`; no mode flag handling,
    /// so the effect stays active.
    pub fn stalker_shot(&mut self, a: f32, seed: u32) {
        self.take_seed(seed);
        self.kick(a);
    }

    /// The offsets while active (stalker-weapons.md 4.2, 4.5), `None`
    /// otherwise.
    pub fn offsets(&self) -> Option<ShotOffsets> {
        self.active.then_some(ShotOffsets {
            v: self.v,
            h: self.h,
        })
    }
}

/// `x` kept within −`limit` … `limit`: below −`limit` it becomes
/// −`limit`, above `limit` it becomes `limit` (4 steps 3, 5).
fn within(x: f32, limit: f32) -> f32 {
    if x < -limit {
        -limit
    } else if x > limit {
        limit
    } else {
        x
    }
}

#[cfg(test)]
mod tests;
