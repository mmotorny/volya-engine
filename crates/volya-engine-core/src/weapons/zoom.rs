// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Zooming (aiming) with a weapon held by the player
//! (docs/behavior/weapon-zoom.md, WP-11, cited by section): `zoom_enabled`
//! and the zoom state (1), the actions (2), the zoom factor with and
//! without a scope and the binoculars' zoom steps (3), zooming in and out
//! by kind and what else zooms out (4), the zoom progress's aim step (5),
//! the first-person model's aim offset (6) and zoom inertia (7). The
//! aiming flag, the field of view it gives and the inertia effect's place
//! in the player's camera manager are the level's.
//!
//! The setup of the zoom factors (3.1) runs whenever the addon state
//! changes, so the factors are taken here from the configuration and the
//! addons as they stand. The RPG-7's `max_zoom_factor` is not read: coming
//! online runs the setup again after it, so in play the RPG-7 aims with
//! its `scope_zoom_factor` (3.1). `holder_fov_modifier` and
//! `holder_range_modifier` (9) are a character's sight factors
//! (creature-vision.md 3.3); no step of the player's zoom uses them.
//!
//! The zoom picture (docs/behavior/hud-zoom.md, HUD 15) is the texture of
//! `scope_texture` (1), remade at every setup of the factors, so it is
//! taken here from the addons as they stand, as the factors are; the
//! binoculars' target frames are [`super::binocular_frames`]' (HUD 16).
// TODO(#1755): grenade mode: the sight factor with a launcher fitted
// (3.1), the `grenade_` aim offset (6) and the zoom picture not in use
// (hud-zoom.md 1; grenade mode and the addons are #252's and #253's).

use std::io;
use std::sync::Arc;

use crate::character::inventory::{ADDON_LAUNCHER, ADDON_SCOPE, ItemConfig};
use crate::config::{Config, Section, value};

use super::binocular_frames::{FrameKeys, FrameSet, Targets};
use super::hand::IDLE;
use super::{FireEffect, Holder, Weapon, WeaponAction, WeaponKind, invalid};
use crate::camera::Mat4;

/// The current zoom factor while not zoomed (1, 4).
pub const UNZOOMED: f32 = 67.5;
/// The field of view of a zoom factor: the factor × 0.75 (view-projection.md
/// 3.1).
pub const FOV_PER_FACTOR: f32 = 0.75;
/// The sight factor without `ironsight_zoom_factor` (3.1).
pub const SIGHT_FACTOR: f32 = 50.0;
/// The rotate time *T* without `zoom_rotate_time`, seconds (5).
pub const ROTATE_TIME: f32 = 0.25;
/// The zoom inertia's own section (7).
pub const INERTIA_SECTION: &str = "zoom_inertion_effector";
/// The prefix of the zoom inertia's keys in a weapon section (7).
pub const INERTIA_PREFIX: &str = "ezi_";

/// The first-person model's aim offset (6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimOffset {
    /// `zoom_offset`: along the camera's right, up and direction.
    pub offset: [f32; 3],
    /// `zoom_rotate_x`, `zoom_rotate_y`, radians.
    pub rotate_x: f32,
    pub rotate_y: f32,
}

impl AimOffset {
    /// The three keys of hud section `hud` with `prefix`, each without a
    /// default (6).
    pub fn read(hud: Section<'_>, prefix: &str) -> io::Result<Self> {
        let key = |k: &str| hud.read(&format!("{prefix}{k}"));
        Ok(Self {
            offset: value::floats(key("zoom_offset")?),
            rotate_x: value::float(key("zoom_rotate_x")?),
            rotate_y: value::float(key("zoom_rotate_y")?),
        })
    }

    /// Applied with progress `k` to matrix `m` (6): rows right, up,
    /// direction and position, the fourth column 0, 0, 0, 1. The rows are
    /// turned by Rx(*a*) · Ry(*b*), *a* = `zoom_rotate_x` · *k*, *b* =
    /// `zoom_rotate_y` · *k*; the position moves by *k* · `zoom_offset`
    /// along the rows before turning.
    pub fn apply(&self, m: [[f32; 4]; 4], k: f32) -> [[f32; 4]; 4] {
        let (sa, ca) = (self.rotate_x * k).sin_cos();
        let (sb, cb) = (self.rotate_y * k).sin_cos();
        let rx = [[1.0, 0.0, 0.0], [0.0, ca, sa], [0.0, -sa, ca]];
        let ry = [[cb, 0.0, -sb], [0.0, 1.0, 0.0], [sb, 0.0, cb]];
        let mut rot = [[0.0f32; 3]; 3];
        for (i, row) in rot.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|n| rx[i][n] * ry[n][j]).sum();
            }
        }
        let mut out = m;
        for i in 0..3 {
            for c in 0..3 {
                out[i][c] = (0..3).map(|n| rot[i][n] * m[n][c]).sum();
            }
            out[i][3] = 0.0;
        }
        for c in 0..3 {
            out[3][c] = m[3][c] + (0..3).map(|n| k * self.offset[n] * m[n][c]).sum::<f32>();
        }
        out[3][3] = 1.0;
        out
    }
}

/// The zoom inertia's six keys (7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InertiaKeys {
    /// `camera_move_epsilon` *ε*.
    pub epsilon: f32,
    pub disp_min: f32,
    pub speed_min: f32,
    pub disp_k: f32,
    pub speed_k: f32,
    /// `delta_time` *Δ*, milliseconds.
    pub delta_time: u32,
}

impl InertiaKeys {
    /// The keys read from section `section` with `prefix` (7): each
    /// *prefix* + key when present there, else the key of
    /// `[zoom_inertion_effector]`, where a missing key is an error of
    /// reading the configuration.
    pub fn read(system: &Config, section: Option<&str>, prefix: &str) -> io::Result<Self> {
        let raw = |key: &str| -> io::Result<&str> {
            let own = section.and_then(|s| system.get(s, &format!("{prefix}{key}")).flatten());
            match own {
                Some(v) => Ok(v),
                None => system.read(INERTIA_SECTION, key),
            }
        };
        let float = |key: &str| raw(key).map(value::float);
        Ok(Self {
            epsilon: float("camera_move_epsilon")?,
            disp_min: float("disp_min")?,
            speed_min: float("speed_min")?,
            disp_k: float("zoom_aim_disp_k")?,
            speed_k: float("zoom_aim_speed_k")?,
            delta_time: value::int(raw("delta_time")?).clamp(0, i64::from(u32::MAX)) as u32,
        })
    }
}

/// A weapon section's zoom keys, read when the weapon is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomConfig {
    /// `zoom_enabled` (1).
    pub enabled: bool,
    /// `ironsight_zoom_factor`, 50 when absent (3.1).
    pub ironsight: f32,
    /// The weapon's own `scope_zoom_factor`.
    pub own_scope: Option<f32>,
    /// `scope_status` (PS-15).
    pub scope_status: i64,
    /// `scope_zoom_factor` of the attachable scope's section
    /// (`scope_name`), with `scope_status` 2.
    pub attached_scope: Option<f32>,
    /// `grenade_launcher_status` (PS-15).
    pub launcher_status: i64,
    /// The weapon's own `scope_texture`, with `scope_status` 1
    /// (hud-zoom.md 1).
    pub own_picture: Option<String>,
    /// `scope_texture` of the attachable scope's section, with
    /// `scope_status` 2 (hud-zoom.md 1).
    pub attached_picture: Option<String>,
    /// The binoculars' target frame keys, with `vision_present` true
    /// (hud-binocular-frames.md 1).
    pub frames: Option<FrameKeys>,
    /// The aim offset without a prefix, with `zoom_enabled` true (6).
    pub aim: Option<AimOffset>,
    /// The `grenade_normal_` aim offset of a launcher-capable rifle with
    /// `grenade_launcher_status` 2 (6).
    pub aim_launcher: Option<AimOffset>,
    /// The rotate time *T*, seconds (5).
    pub rotate_time: f32,
    /// The zoom inertia's keys as a new effect reads them, and as a zoom
    /// in reads them again from the weapon's section (7); `None` with
    /// `zoom_enabled` false (nothing adds the effect).
    pub inertia: Option<(InertiaKeys, InertiaKeys)>,
}

impl ZoomConfig {
    /// The keys of weapon `item` of kind `kind` (1, 3.1, 6, 7): a missing
    /// key the spec gives no default for is an error of reading the
    /// configuration. `scope_zoom_factor` is read where a factor uses it
    /// (with `zoom_enabled` true or a permanent scope; every such shipped
    /// section has one); the aim offsets are read once, here, rather than
    /// at each setup (every shipped section has the keys it needs, 6).
    /// `scope_texture` is read where a picture uses it (hud-zoom.md 1:
    /// required); the original reads the attachable scope's as the scope
    /// is attached, here it is read with the section (our choice, a
    /// reading error either way). The binoculars read `vision_present`
    /// and their frame keys (hud-binocular-frames.md 1).
    // TODO(#1684): whether `zoom_rotate_time` is read with the aim
    // offset's prefix; read here without one (no section has it).
    pub fn read(system: &Config, item: &ItemConfig, kind: WeaponKind) -> io::Result<Self> {
        let name = item.section.as_str();
        let s = (system.section(name)).ok_or_else(|| invalid(format!("no section [{name}]")))?;
        let enabled = value::bool(s.read("zoom_enabled")?);
        let get = |key: &str| s.get(key).flatten();
        let own_scope = if enabled || item.scope_status == 1 {
            Some(value::float(s.read("scope_zoom_factor")?))
        } else {
            None
        };
        let texture = |v: &str| value::unquote(v.trim()).to_owned();
        let own_picture = if item.scope_status == 1 {
            Some(texture(s.read("scope_texture")?))
        } else {
            None
        };
        let (attached_scope, attached_picture) = if item.scope_status == 2 {
            let scope = value::unquote(s.read("scope_name")?.trim());
            (
                Some(value::float(system.read(scope, "scope_zoom_factor")?)),
                Some(texture(system.read(scope, "scope_texture")?)),
            )
        } else {
            (None, None)
        };
        let frames = if kind == WeaponKind::Binoculars {
            FrameKeys::read(s)?
        } else {
            None
        };
        let (mut aim, mut aim_launcher, mut rotate_time, mut inertia) =
            (None, None, ROTATE_TIME, None);
        if enabled {
            let hud_name = s.read("hud")?;
            let hud = (system.section(hud_name))
                .ok_or_else(|| invalid(format!("no section [{hud_name}]")))?;
            aim = Some(AimOffset::read(hud, "")?);
            if kind == WeaponKind::LauncherCapableRifle && item.grenade_launcher_status == 2 {
                aim_launcher = Some(AimOffset::read(hud, "grenade_normal_")?);
            }
            if let Some(t) = hud.get("zoom_rotate_time").flatten() {
                rotate_time = value::float(t);
            }
            inertia = Some((
                InertiaKeys::read(system, None, "")?,
                InertiaKeys::read(system, Some(name), INERTIA_PREFIX)?,
            ));
        }
        Ok(Self {
            enabled,
            ironsight: get("ironsight_zoom_factor").map_or(SIGHT_FACTOR, value::float),
            own_scope,
            scope_status: item.scope_status,
            attached_scope,
            launcher_status: item.grenade_launcher_status,
            own_picture,
            attached_picture,
            frames,
            aim,
            aim_launcher,
            rotate_time,
            inertia,
        })
    }

    /// A scope is fitted with installed addons `addons` (conventions):
    /// `scope_status` 1, or 2 with a scope attached.
    pub fn scope_fitted(&self, addons: u8) -> bool {
        self.scope_status == 1 || (self.scope_status == 2 && addons & ADDON_SCOPE != 0)
    }

    /// The sight factor (3.1): `ironsight_zoom_factor`, but the weapon's
    /// `scope_zoom_factor` when no scope is fitted and zoom is enabled.
    pub fn sight_factor(&self, addons: u8) -> f32 {
        match self.own_scope {
            Some(f) if self.enabled && !self.scope_fitted(addons) => f,
            _ => self.ironsight,
        }
    }

    /// The scope factor (3.1): the attached scope's with `scope_status` 2
    /// and a scope attached, the weapon's own with 1; `None` otherwise.
    pub fn scope_factor(&self, addons: u8) -> Option<f32> {
        match self.scope_status {
            1 => self.own_scope,
            2 if addons & ADDON_SCOPE != 0 => self.attached_scope,
            _ => None,
        }
    }

    /// The texture of the zoom picture with installed addons `addons`
    /// (hud-zoom.md 1): the weapon's own `scope_texture` with
    /// `scope_status` 1, the attached scope's with 2 and a scope attached;
    /// no picture otherwise.
    pub fn picture(&self, addons: u8) -> Option<&str> {
        match self.scope_status {
            1 => self.own_picture.as_deref(),
            2 if addons & ADDON_SCOPE != 0 => self.attached_picture.as_deref(),
            _ => None,
        }
    }

    /// The zoom factor (3.1): the scope factor when a scope is fitted,
    /// otherwise the sight factor.
    pub fn zoom_factor(&self, addons: u8) -> f32 {
        match self.scope_factor(addons) {
            Some(f) if self.scope_fitted(addons) => f,
            _ => self.sight_factor(addons),
        }
    }

    /// The aim offset in normal mode (6): `grenade_normal_` with
    /// `grenade_launcher_status` 2 and a launcher attached, else none.
    pub fn aim_offset(&self, addons: u8) -> Option<&AimOffset> {
        match &self.aim_launcher {
            Some(a) if addons & ADDON_LAUNCHER != 0 => Some(a),
            _ => self.aim.as_ref(),
        }
    }
}

/// The binoculars' zoom step (3.2) from current factor `f` with scope
/// factor `s`: `wpn_zoom_inc` (`inc`) narrows by (67.5 − *s*) · 0.7 ·
/// (1/3), `wpn_zoom_dec` widens by the same, kept within *s* … 67.5 −
/// (67.5 − *s*) · 0.3.
pub fn zoom_step(f: f32, s: f32, inc: bool) -> f32 {
    let amount = (UNZOOMED - s) * 0.7 * (1.0 / 3.0);
    let f = if inc { f - amount } else { f + amount };
    let upper = UNZOOMED - (UNZOOMED - s) * 0.3;
    if f < s {
        s
    } else if f > upper {
        upper
    } else {
        f
    }
}

/// What a weapon's zooming hands on to the player's camera manager (4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZoomEvent {
    /// A zoom in by the player: unless the manager has a zoom inertia
    /// effect, one is made with the first keys and then reads the second;
    /// the effect then gets the zoom seed.
    InertiaAdded(InertiaKeys, InertiaKeys),
    /// A zoom out by the player of a zoomed weapon: the effect is removed.
    InertiaRemoved,
}

/// The zoom inertia, a camera effect of the player's camera manager (7).
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomInertia {
    pub keys: InertiaKeys,
    /// The radius *R*.
    pub radius: f32,
    /// Its speed: nothing reads it (7).
    pub speed: f32,
    pub offset: [f32; 3],
    start: [f32; 3],
    target: [f32; 3],
    /// Milliseconds.
    timer: u32,
    seed: u32,
    /// The direction recorded at the previous processing.
    recorded: Option<[f32; 3]>,
}

impl ZoomInertia {
    /// A new effect reading `keys`, those of `[zoom_inertion_effector]`:
    /// its radius `disp_min`, its speed `speed_min`, offsets and timer 0.
    pub fn new(keys: InertiaKeys) -> Self {
        Self {
            keys,
            radius: keys.disp_min,
            speed: keys.speed_min,
            offset: [0.0; 3],
            start: [0.0; 3],
            target: [0.0; 3],
            timer: 0,
            seed: 0,
            recorded: None,
        }
    }

    /// The generator's seed becomes `seed` (7: the zoom seed at a zoom in).
    pub fn set_seed(&mut self, seed: u32) {
        self.seed = seed;
    }

    /// The parameters with the weapon's fire dispersion `d` (7).
    pub fn parameters(&mut self, d: f32) {
        let k = &self.keys;
        self.radius = (k.disp_k * d).max(k.disp_min);
        self.speed = (k.speed_k * d).max(k.speed_min);
    }

    /// The generator's next draw *n*, bits 16 … 30 of the new seed.
    fn next(&mut self) -> u32 {
        self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.seed >> 16) & 0x7fff
    }

    /// A new target: x, then y, each *n* · (*R*/2 − (−*R*/2)) · f32(1/32767)
    /// − *R*/2; z 0.
    fn new_target(&mut self) -> [f32; 3] {
        let half = self.radius / 2.0;
        let mut coordinate = || self.next() as f32 * (half - -half) * (1.0 / 32767.0) - half;
        let x = coordinate();
        let y = coordinate();
        [x, y, 0.0]
    }

    /// Processing (7) of direction `d` given to the effect, with the
    /// frame's elapsed milliseconds `elapsed`: the direction it leaves (not
    /// yet renormalised). The first processing counts as moved (our
    /// choice: unestablished, and without effect with the shipped data). A
    /// `delta_time` of 0 (none in the data) is not stepped.
    pub fn process(&mut self, d: [f32; 3], elapsed: u32) -> [f32; 3] {
        let eps = self.keys.epsilon;
        let moved = self
            .recorded
            .is_none_or(|r| (0..3).any(|i| (d[i] - r[i]).abs() >= eps));
        let delta = self.keys.delta_time;
        if self.timer == 0 {
            self.start = self.offset;
            self.target = self.new_target();
        } else {
            while delta > 0 && self.timer > delta {
                self.timer -= delta;
                self.start = self.target;
                self.target = self.new_target();
            }
        }
        let f = if delta > 0 {
            self.timer as f32 / delta as f32
        } else {
            0.0
        };
        self.offset = std::array::from_fn(|i| self.start[i] * (1.0 - f) + self.target[i] * f);
        self.recorded = Some(d);
        let out = if moved {
            d
        } else {
            std::array::from_fn(|i| d[i] + self.offset[i])
        };
        self.timer = self.timer.wrapping_add(elapsed);
        out
    }
}

impl Weapon {
    /// Its zoom keys, once loaded, as the weapon comes online with
    /// installed addons `addons`: the binoculars' remembered factor
    /// becomes the scope factor (4); then the zoom byte of a loaded saved
    /// game, if any, becomes the zoomed flag, and 0 runs zoom out, any
    /// other value zoom in (4; after the weapon is taken by its holder:
    /// our order).
    // TODO(#1713): whether a saved game's remembered factor of the
    // binoculars (sav.md 7.4) is kept as they come online; not read here.
    pub fn set_zoom(&mut self, config: Arc<ZoomConfig>, addons: u8) {
        if self.kind == WeaponKind::Binoculars {
            self.remembered_factor = config
                .scope_factor(addons)
                .unwrap_or_else(|| config.zoom_factor(addons));
        }
        self.zoom = Some(config);
        if let Some(byte) = self.saved_zoom.take() {
            self.zoomed = byte != 0;
            if byte == 0 {
                self.zoom_out(None);
            } else {
                self.zoom_in(addons, None);
            }
        }
    }

    /// `zoom_enabled` (1); false until its keys are loaded.
    pub fn zoom_enabled(&self) -> bool {
        self.zoom.as_ref().is_some_and(|z| z.enabled)
    }

    /// The field of view the weapon gives the player while it is the
    /// active item with installed addons `addons` (view-projection.md
    /// 3.1): its current zoom factor × 0.75 while zoomed, but 67.5 while
    /// its zoom picture is in use and the zoom progress is below 1 (5);
    /// else 67.5.
    pub fn fov(&self, addons: u8) -> f32 {
        if !self.zoomed || (self.zoom_progress < 1.0 && self.scope_picture(addons).is_some()) {
            UNZOOMED
        } else {
            self.zoom_factor * FOV_PER_FACTOR
        }
    }

    /// The texture of its zoom picture with installed addons `addons`
    /// when it exists and is in use in the current mode (hud-zoom.md 1):
    /// in every mode of every kind here, grenade mode being TODO(#1755).
    pub fn scope_picture(&self, addons: u8) -> Option<&str> {
        self.zoom.as_ref()?.picture(addons)
    }

    /// The zoom picture drawn with the item's interface (hud-zoom.md 2
    /// items 2 – 4): zoomed, the picture there and in use, and the zoom
    /// progress at least 1.
    pub fn picture_drawn(&self, addons: u8) -> Option<&str> {
        if !self.zoomed || self.zoom_progress < 1.0 {
            return None;
        }
        self.scope_picture(addons)
    }

    /// The binoculars' frame set's update in their client update
    /// (hud-binocular-frames.md 4.1, 4.2), when zoomed with zoom progress
    /// at least 1 and the set there, with view-projection `vp` and display
    /// frame time `dt_f`: whether a new frame was made (the found sound,
    /// 4.2). An error of the relations is fatal.
    pub fn update_frames(
        &mut self,
        targets: &mut dyn Targets,
        vp: &Mat4,
        dt_f: f32,
    ) -> Result<bool, String> {
        if self.kind != WeaponKind::Binoculars || !self.zoomed || self.zoom_progress < 1.0 {
            return Ok(false);
        }
        match &mut self.frames {
            Some(set) => set.update(targets, vp, dt_f),
            None => Ok(false),
        }
    }

    /// The frame set whose corner pictures the binoculars' interface draws
    /// (hud-binocular-frames.md 5): zoomed, zoom progress at least 1 and
    /// the set there.
    pub fn frames_drawn(&self) -> Option<&FrameSet> {
        let shown = self.kind == WeaponKind::Binoculars && self.zoomed && self.zoom_progress >= 1.0;
        self.frames.as_ref().filter(|_| shown)
    }

    /// The aim offset with installed addons `addons` (6), for the
    /// first-person model's placement with the zoom progress
    /// ([`Inventory::place_first_person_models`]).
    ///
    /// [`Inventory::place_first_person_models`]: crate::character::inventory::Inventory::place_first_person_models
    pub fn aim_offset(&self, addons: u8) -> Option<&AimOffset> {
        self.zoom.as_ref()?.aim_offset(addons)
    }

    /// The common handling of the zoom actions (2), which every kind but
    /// the knife runs first: whether it took `action`. With `zoom_enabled`
    /// true, `wpn_zoom` (and the binoculars' `wpn_fire`): a press while
    /// not busy zooms in; a release, or a press while busy, zooms out a
    /// zoomed weapon. `wpn_zoom_inc` and `_dec`, press and release alike,
    /// are taken while zoomed, each running its zoom step.
    pub(super) fn zoom_action(&mut self, action: WeaponAction, holder: &mut Holder<'_>) -> bool {
        if self.kind == WeaponKind::Knife || !self.zoom_enabled() {
            return false;
        }
        let binoculars = self.kind == WeaponKind::Binoculars;
        let press = match action {
            WeaponAction::ZoomPress => true,
            WeaponAction::ZoomRelease => false,
            WeaponAction::FirePress if binoculars => true,
            WeaponAction::FireRelease if binoculars => false,
            WeaponAction::ZoomInc | WeaponAction::ZoomDec => {
                if !self.zoomed {
                    return false;
                }
                self.zoom_step(action == WeaponAction::ZoomInc, holder.addons);
                return true;
            }
            _ => return false,
        };
        if press && !self.busy {
            self.zoom_in(holder.addons, Some(holder));
        } else if self.zoomed {
            self.zoom_out(Some(holder));
        }
        true
    }

    /// The zoom step (3.2): only the binoculars' changes the factor.
    fn zoom_step(&mut self, inc: bool, addons: u8) {
        if self.kind != WeaponKind::Binoculars {
            return;
        }
        let Some(s) = self.zoom.as_ref().and_then(|z| z.scope_factor(addons)) else {
            return;
        };
        self.zoom_factor = zoom_step(self.zoom_factor, s, inc);
    }

    /// The common zoom in (4): zoomed, the current factor the zoom factor,
    /// the first-person model's inertia switched off.
    fn common_zoom_in(&mut self, addons: u8) {
        self.zoomed = true;
        self.zoom_factor = self
            .zoom
            .as_ref()
            .map_or(UNZOOMED, |z| z.zoom_factor(addons));
        self.hud.inertia = false;
    }

    /// The common zoom out (4), unconditional.
    fn common_zoom_out(&mut self) {
        self.zoomed = false;
        self.zoom_factor = UNZOOMED;
        self.hud.inertia = true;
    }

    /// **Zoom in** (4) by kind, with installed addons `addons`; without
    /// `holder` (a loaded game) idle is played again at the next client
    /// update. The binoculars, not yet zoomed, make their frame set when
    /// `vision_present` is true and they have none
    /// (hud-binocular-frames.md 2).
    pub(super) fn zoom_in(&mut self, addons: u8, holder: Option<&mut Holder<'_>>) {
        match self.kind {
            WeaponKind::Knife => self.common_zoom_in(addons),
            WeaponKind::Binoculars => {
                if !self.zoomed {
                    self.effects.push(FireEffect::SoundStopped("snd_zoomout"));
                    self.effects.push(FireEffect::Sound("snd_zoomin"));
                    let keys = self.zoom.as_ref().and_then(|z| z.frames.clone());
                    if let Some(keys) = keys.filter(|_| self.frames.is_none()) {
                        self.frames = Some(FrameSet::new(keys));
                    }
                }
                self.gun_zoom_in(addons, holder);
                self.zoom_factor = self.remembered_factor;
            }
            _ => self.gun_zoom_in(addons, holder),
        }
    }

    /// Zoom in of every kind but the knife and the binoculars (4): the
    /// common one, idle played again when idle, and the holder, the
    /// player, gets the zoom inertia.
    fn gun_zoom_in(&mut self, addons: u8, holder: Option<&mut Holder<'_>>) {
        self.common_zoom_in(addons);
        self.idle_again(holder);
        if let Some((base, keys)) = self.zoom.as_ref().and_then(|z| z.inertia) {
            self.zoom_events.push(ZoomEvent::InertiaAdded(base, keys));
        }
    }

    /// **Zoom out** (4) by kind; without `holder` idle is played again at
    /// the next client update. The binoculars' zoom out with zoom progress
    /// at least 1 removes their frame set (hud-binocular-frames.md 2).
    pub(super) fn zoom_out(&mut self, holder: Option<&mut Holder<'_>>) {
        match self.kind {
            WeaponKind::Knife => self.common_zoom_out(),
            WeaponKind::Binoculars => {
                if self.zoomed && self.zoom_progress >= 1.0 {
                    self.effects.push(FireEffect::SoundStopped("snd_zoomin"));
                    self.effects.push(FireEffect::Sound("snd_zoomout"));
                    self.remembered_factor = self.zoom_factor;
                    self.frames = None;
                }
                self.gun_zoom_out(holder);
            }
            _ => self.gun_zoom_out(holder),
        }
    }

    /// Zoom out of every kind but the knife and the binoculars (4), only
    /// when zoomed: the common one, idle played again when idle, and the
    /// player's zoom inertia removed.
    fn gun_zoom_out(&mut self, holder: Option<&mut Holder<'_>>) {
        if !self.zoomed {
            return;
        }
        self.common_zoom_out();
        self.idle_again(holder);
        self.zoom_events.push(ZoomEvent::InertiaRemoved);
    }

    /// Idle's entry again when the hand state is idle (`WS` 4.1); without
    /// `holder`, at the next client update.
    fn idle_again(&mut self, holder: Option<&mut Holder<'_>>) {
        if self.state != IDLE {
            return;
        }
        match holder {
            Some(h) => self.idle(h),
            None => self.idle_owed = true,
        }
    }

    /// Taken by a holder (4): the weapon zooms out. A weapon taken is
    /// never zoomed (leaving its holder clears the flag; a new one starts
    /// not zoomed), so only the knife's unconditional zoom out acts.
    pub fn taken(&mut self) {
        self.zoom_out(None);
    }

    /// The **aim step** (5) of the first-person model's placement, with the
    /// player's aiming flag `aiming` and display frame time `dt_f`: the
    /// zoom progress *k* moves toward 1 while the flag is set and toward 0
    /// while it is clear, by `dt_f` / *T*, kept within 0 … 1.
    pub fn aim_step(&mut self, aiming: bool, dt_f: f32) {
        let t = self.zoom.as_ref().map_or(ROTATE_TIME, |z| z.rotate_time);
        let k = if aiming {
            self.zoom_progress + dt_f / t
        } else {
            self.zoom_progress - dt_f / t
        };
        self.zoom_progress = k.clamp(0.0, 1.0);
    }

    /// What its zooming handed on since last taken.
    pub fn take_zoom_events(&mut self) -> Vec<ZoomEvent> {
        std::mem::take(&mut self.zoom_events)
    }
}

#[cfg(test)]
mod tests;
