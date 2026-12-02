// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! What a weapon's shot shows besides the bullet
//! (docs/behavior/shot-effects.md, WP-9, cited by section): the keys of
//! the weapon and hud sections (2), the fire points, the fire direction
//! and the effect transform (3), the effect objects of a shot (4, 5) and
//! the shot light (6), each client update's steps (7) and going offline
//! (8).
//!
//! The weapon queues its steps ([`Step`]) in the order the spec runs them
//! within its client update; the level runs them against its effect
//! objects and light records ([`ShotEffects::run`]) right after the
//! weapons' updates of the frame, and the draw step
//! ([`ShotEffects::draw_step`]) after that.
//!
//! The player's second trigger (`WF` 7) is never pulled (`firing`'s module
//! notes), so the double-barrel's second fire (5.5) never runs; the second
//! flame of the launchers' grenade shot is [`Step::SecondFlame`], which
//! WP-12 queues (TODO(#1755)).

use std::io;

use crate::config::{Config, Section, value};
use crate::lights::{LightId, Lights};
use crate::particles::placed::{Origin, PlacedEffects};
use crate::particles::{Matrix, Vec3, cross, dot, place_point, sub};

use super::{WeaponKind, invalid};

/// The pistols' assertion failure (5.1).
pub const LOOPED_PISTOL_FLAME: &str = "can't set looped particles system for shoting with pistol";

/// Shells farther from the camera than this, squared, are not shown (5.4).
const SHELL_REACH_SQUARED: f32 = 4.0;

/// The shot light's keys (2.2), read with a prefix.
#[derive(Clone, Debug, PartialEq)]
pub struct LightKeys {
    /// `light_color`'s (R, G, B); alpha 1.
    pub colour: Vec3,
    pub range: f32,
    pub var_colour: f32,
    pub var_range: f32,
    /// `light_time`, seconds.
    pub time: f32,
}

impl LightKeys {
    /// The keys with `prefix` of `section`; a missing key is an error of
    /// reading the configuration.
    fn read(section: Section<'_>, prefix: &str) -> io::Result<Self> {
        let read = |key: &str| section.read(&format!("{prefix}{key}"));
        Ok(Self {
            colour: value::floats(read("light_color")?),
            range: value::float(read("light_range")?),
            var_colour: value::float(read("light_var_color")?),
            var_range: value::float(read("light_var_range")?),
            time: value::float(read("light_time")?),
        })
    }
}

/// The points of a hud section (2.4).
#[derive(Clone, Debug, PartialEq)]
pub struct HudPoints {
    /// `fire_bone`: the first-person model's bone the points hang on.
    pub fire_bone: String,
    pub fire_point: Vec3,
    /// `fire_point2`, else `fire_point`.
    pub fire_point2: Vec3,
    /// `shell_point`, read only when the weapon section has
    /// `shell_particles`, else (0, 0, 0).
    pub shell_point: Vec3,
}

/// A weapon section's effect keys (2.1, 2.3) with its hud section's points
/// (2.4).
#[derive(Clone, Debug, PartialEq)]
pub struct EffectKeys {
    /// The shot light's keys; `None` when `light_disabled` is set.
    pub light: Option<LightKeys>,
    /// The `silencer_` light keys, read with `silencer_status` 2 while the
    /// light is enabled (2.3).
    pub silencer_light: Option<LightKeys>,
    pub shell: Option<String>,
    pub flame: Option<String>,
    pub smoke: Option<String>,
    pub shot: Option<String>,
    /// `flame_particles_2`, replaced by the launchers'
    /// `grenade_flame_particles`.
    pub second_flame: Option<String>,
    pub silencer_flame: Option<String>,
    pub silencer_smoke: Option<String>,
    /// The world points: `fire_point`, `fire_point2` (else `fire_point`),
    /// `shell_point`.
    pub fire_point: Vec3,
    pub fire_point2: Vec3,
    pub shell_point: Vec3,
    pub hud: HudPoints,
}

/// A key's value when present: an empty one when it has none.
fn name(section: Section<'_>, key: &str) -> Option<String> {
    section.get(key).map(|v| v.unwrap_or("").to_owned())
}

/// A three-number key (2.1): up to three numbers, the missing ones 0.
fn point(section: Section<'_>, key: &str) -> io::Result<Vec3> {
    section.read(key).map(value::floats)
}

impl EffectKeys {
    /// Weapon section `section` of kind `kind` and its hud section, read
    /// in the order of 2.1; a missing required key or section is an error
    /// of reading the configuration. The silencer case's light keys are
    /// read here rather than when the silencer is attached (2.3), so a
    /// section missing them fails at its load.
    pub fn read(system: &Config, section: &str, kind: WeaponKind) -> io::Result<Self> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let enabled = !s
            .get("light_disabled")
            .is_some_and(|v| value::bool(v.unwrap_or("")));
        let light = enabled.then(|| LightKeys::read(s, "")).transpose()?;
        let shell = name(s, "shell_particles");
        let shell_point = point(s, "shell_point")?;
        let flame = name(s, "flame_particles");
        let smoke = name(s, "smoke_particles");
        let shot = name(s, "shot_particles");
        let mut second_flame = name(s, "flame_particles_2");
        let fire_point = point(s, "fire_point")?;
        let fire_point2 = match s.get("fire_point2") {
            Some(_) => point(s, "fire_point2")?,
            None => fire_point,
        };
        let silencer_status = s.get("silencer_status").flatten().map_or(0, value::int);
        let (mut silencer_flame, mut silencer_smoke, mut silencer_light) = (None, None, None);
        if kind != WeaponKind::Knife && silencer_status == 2 {
            silencer_flame = name(s, "silencer_flame_particles");
            silencer_smoke = name(s, "silencer_smoke_particles");
            if enabled {
                silencer_light = Some(LightKeys::read(s, "silencer_")?);
            }
        }
        if kind == WeaponKind::LauncherCapableRifle {
            second_flame = Some(s.read("grenade_flame_particles")?.to_owned());
        }
        let hud_name = s.read("hud")?;
        let hud = (system.section(hud_name))
            .ok_or_else(|| invalid(format!("no section [{hud_name}]")))?;
        let hud_fire_point = point(hud, "fire_point")?;
        let hud = HudPoints {
            fire_bone: hud.read("fire_bone")?.to_owned(),
            fire_point: hud_fire_point,
            fire_point2: match hud.get("fire_point2") {
                Some(_) => point(hud, "fire_point2")?,
                None => hud_fire_point,
            },
            shell_point: if shell.is_some() {
                point(hud, "shell_point")?
            } else {
                [0.0; 3]
            },
        };
        Ok(Self {
            light,
            silencer_light,
            shell,
            flame,
            smoke,
            shot,
            second_flame,
            silencer_flame,
            silencer_smoke,
            fire_point,
            fire_point2,
            shell_point,
            hud,
        })
    }

    /// The current flame name (2.3).
    fn flame(&self, silencer: bool) -> Option<&str> {
        if silencer {
            self.silencer_flame.as_deref()
        } else {
            self.flame.as_deref()
        }
    }

    /// The current smoke name (2.3).
    fn smoke(&self, silencer: bool) -> Option<&str> {
        if silencer {
            self.silencer_smoke.as_deref()
        } else {
            self.smoke.as_deref()
        }
    }

    /// The light keys in use (2.3).
    fn light(&self, silencer: bool) -> Option<&LightKeys> {
        if silencer {
            self.silencer_light.as_ref()
        } else {
            self.light.as_ref()
        }
    }
}

/// The basis of direction `d` (3.3): rows 0 – 2 are **i**, **j**, **k**,
/// row 3 (0, 0, 0, 1).
// TODO(#1725): a direction pointing straight down divides by 0 here; what
// the effects placed by such a transform show is not stated.
pub fn basis(d: Vec3) -> Matrix {
    let s = (1.0 / dot(d, d)).sqrt();
    let k = d.map(|c| c * s);
    let i = if (k[1] - 1.0).abs() < 0.00001 {
        let l = (k[0] * k[0] + k[1] * k[1]).sqrt();
        [-k[1] / l, k[0] / l, 0.0]
    } else {
        let l = (k[0] * k[0] + k[2] * k[2]).sqrt();
        [k[2] / l, 0.0, -k[0] / l]
    };
    let j = cross(k, i);
    [
        [i[0], i[1], i[2], 0.0],
        [j[0], j[1], j[2], 0.0],
        [k[0], k[1], k[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// The holder transform (3.4) of the holder's fire direction `d` at the
/// weapon's position `p`: rows (*d*_z, 0, −*d*ₓ), **d** × row 0, **d**,
/// **p**, none normalised. The fourth column, unestablished in the spec,
/// is (0, 0, 0, 1) (believed without effect).
pub fn holder_transform(d: Vec3, p: Vec3) -> Matrix {
    let r0 = [d[2], 0.0, -d[0]];
    let r1 = cross(d, r0);
    [
        [r0[0], r0[1], r0[2], 0.0],
        [r1[0], r1[1], r1[2], 0.0],
        [d[0], d[1], d[2], 0.0],
        [p[0], p[1], p[2], 1.0],
    ]
}

/// `m` with row 3 replaced by `p`.
fn at(m: &Matrix, p: Vec3) -> Matrix {
    let mut r = *m;
    r[3] = [p[0], p[1], p[2], 1.0];
    r
}

/// Where a weapon's points come from (3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mount {
    /// The first-person model's fire bone matrix *B* in the model's space
    /// and the transform *H* it is drawn with (HUD 26), when known.
    pub hud: Option<(Matrix, Matrix)>,
    /// The weapon's transform *X* (`OV`), when known.
    pub transform: Option<Matrix>,
    /// The weapon has a holder.
    pub held: bool,
}

/// The points, the fire direction and the effect transform *E* (3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Points {
    pub fire: Vec3,
    pub fire2: Vec3,
    pub shell: Vec3,
    pub direction: Vec3,
    pub transform: Matrix,
}

/// The points of `keys` on `mount` (3.2), with the first-person flag
/// `first_person`; `None` when the transforms they need are not known.
pub fn points(keys: &EffectKeys, mount: &Mount, first_person: bool) -> Option<Points> {
    if first_person && mount.held {
        let (b, h) = mount.hud?;
        let map = |p: Vec3| place_point(place_point(p, &b), &h);
        let d = [h[2][0], h[2][1], h[2][2]];
        Some(Points {
            fire: map(keys.hud.fire_point),
            fire2: map(keys.hud.fire_point2),
            shell: map(keys.hud.shell_point),
            direction: d,
            transform: basis(d),
        })
    } else {
        let x = mount.transform?;
        Some(Points {
            fire: place_point(keys.fire_point, &x),
            fire2: place_point(keys.fire_point2, &x),
            shell: place_point(keys.shell_point, &x),
            direction: [x[2][0], x[2][1], x[2][2]],
            transform: x,
        })
    }
}

/// A step a weapon queues for its effects, in the order of its client
/// update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The client update's steps (7).
    ClientUpdate,
    /// The shot (5.1) with the holder's fire direction (`WF` 6.1); the
    /// pistols' leaves out the holder transform.
    Shot { pistol: bool, direction: Vec3 },
    /// The trace's step 6 (5.1): the shot effect at the last bullet's
    /// origin, and the light start.
    Trace { origin: Vec3 },
    /// Firing ends (`WF` 3.3): a looped flame is stopped.
    FiringEnds,
    /// The second-flame start (5.5).
    SecondFlame,
    /// The second trigger released (`WF` 7): a looped second flame is
    /// removed (5.5).
    SecondTriggerReleased,
}

/// What a weapon's steps act on.
pub struct Scene<'a> {
    pub effects: &'a mut PlacedEffects,
    pub lights: &'a mut Lights,
    /// The engine's frame counter.
    pub frame: u64,
    pub mount: Mount,
    /// The camera's position (5.4).
    pub camera: Vec3,
    /// `f_time_delta`, seconds (6.2).
    pub dt: f32,
    /// The weapon's own velocity **V** (5.1).
    pub velocity: Vec3,
    /// One draw of the shared generator (`original-determinism.md` 2.2).
    pub draw: &'a mut dyn FnMut() -> u32,
}

/// The shot light's state (6).
#[derive(Clone, Debug, PartialEq)]
pub struct ShotLight {
    /// The light record, once made.
    pub record: Option<LightId>,
    /// The remaining time *t*, seconds; −1 unlit.
    pub remaining: f32,
    /// The current colour and range, drawn at the start.
    pub colour: Vec3,
    pub range: f32,
    /// The frame it was last started in.
    started: Option<u64>,
}

impl Default for ShotLight {
    fn default() -> Self {
        Self {
            record: None,
            remaining: -1.0,
            colour: [0.0; 3],
            range: 0.0,
            started: None,
        }
    }
}

/// `base` varied by `v` with draw `r` (6.1): *base* + (−*v* + *r* · 2*v* ·
/// (1 / 32767)), each step rounded to single precision.
fn varied(base: f32, v: f32, r: u32) -> f32 {
    let unit = (1.0 / 32767.0) as f32;
    base + ((-0.0 - v) + r as f32 * (2.0 * v) * unit)
}

/// A weapon's effect objects, its light and its first-person flag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotEffects {
    /// The first-person flag (3.1).
    pub first_person: bool,
    /// The silencer case (2.3, `WF` 6.3) as last applied.
    pub silencer: bool,
    steps: Vec<Step>,
    /// The held flame (5.2) and second flame (5.5): effect objects.
    flame: Option<usize>,
    second_flame: Option<usize>,
    pub light: ShotLight,
    /// The points as last brought up to date, with their frame (3.2).
    points: Option<(u64, Points)>,
}

impl ShotEffects {
    /// Queues `step`.
    pub fn push(&mut self, step: Step) {
        self.steps.push(step);
    }

    /// The steps queued and not yet run.
    pub fn queued(&self) -> &[Step] {
        &self.steps
    }

    /// Drops the queued steps (a weapon without its keys or effects).
    pub fn clear_steps(&mut self) {
        self.steps.clear();
    }

    /// The held flame, if any.
    pub fn flame(&self) -> Option<usize> {
        self.flame
    }

    /// The held second flame, if any.
    pub fn second_flame(&self) -> Option<usize> {
        self.second_flame
    }

    /// Runs the queued steps with `keys` in `scene`; an error is the
    /// game's fatal error or failed assertion.
    pub fn run(&mut self, keys: &EffectKeys, scene: &mut Scene<'_>) -> Result<(), String> {
        for step in std::mem::take(&mut self.steps) {
            match step {
                Step::ClientUpdate => self.client_update(keys, scene),
                Step::Shot { pistol, direction } => self.shot(keys, scene, pistol, direction)?,
                Step::Trace { origin } => {
                    if let Some(p) = self.points(keys, scene) {
                        let name = keys.shot.as_deref();
                        plain(scene.effects, name, &p.transform, origin, true, &mut None)?;
                    }
                    if let Some(light) = keys.light(self.silencer) {
                        self.light_start(light, scene);
                    }
                }
                Step::FiringEnds => {
                    if self.flame.is_some_and(|i| looped(scene.effects, i)) {
                        self.flame_stop(scene);
                    }
                }
                Step::SecondFlame => self.second_flame_start(keys, scene)?,
                Step::SecondTriggerReleased => {
                    if let Some(i) = self.second_flame.filter(|&i| looped(scene.effects, i)) {
                        scene.effects.stop_deferred(i);
                        scene.effects.remove(i);
                        self.second_flame = None;
                    }
                }
            }
        }
        Ok(())
    }

    /// The points of 3.2, brought up to date once per frame.
    fn points(&mut self, keys: &EffectKeys, scene: &Scene<'_>) -> Option<Points> {
        match self.points {
            Some((frame, p)) if frame == scene.frame => Some(p),
            _ => {
                let p = points(keys, &scene.mount, self.first_person)?;
                self.points = Some((scene.frame, p));
                Some(p)
            }
        }
    }

    /// The client update's steps (7): the light's time (6.2), the flame
    /// placement (5.2), the second flame's placement (5.5).
    fn client_update(&mut self, keys: &EffectKeys, scene: &mut Scene<'_>) {
        if let Some(id) = self.light.record
            && self.light.remaining > 0.0
        {
            self.light.remaining -= scene.dt;
            if self.light.remaining <= 0.0 {
                scene.lights.set_active(id, false);
            }
        }
        if self.flame.is_some() {
            self.flame_placement(keys, scene);
        }
        if let Some(i) = self.second_flame
            && let Some(p) = self.points(keys, scene)
            && !place_plain(scene.effects, i, &p.transform, p.fire2)
        {
            self.second_flame = None;
        }
    }

    /// The shot (5.1).
    fn shot(
        &mut self,
        keys: &EffectKeys,
        scene: &mut Scene<'_>,
        pistol: bool,
        direction: Vec3,
    ) -> Result<(), String> {
        // Step 1: a held weapon has no physics body (believed), so V is
        // the scene's.
        // Without the transforms the points need, nothing is placed.
        let v = scene.velocity;
        let Some(p) = self.points(keys, scene) else {
            return Ok(());
        };
        self.shell_start(keys, scene, &p.transform, p.shell, v)?;
        self.flame_start(keys, scene)?;
        if pistol {
            if self.flame.is_some_and(|i| looped(scene.effects, i)) {
                return Err(LOOPED_PISTOL_FLAME.to_owned());
            }
        } else if !self.first_person
            && scene.mount.held
            && let (Some(x), Some((_, p))) = (scene.mount.transform, &mut self.points)
        {
            // 3.4: E for the rest of the frame.
            p.transform = holder_transform(direction, [x[3][0], x[3][1], x[3][2]]);
        }
        if let Some(p) = self.points(keys, scene) {
            let name = keys.smoke(self.silencer);
            plain(scene.effects, name, &p.transform, p.fire, true, &mut None)?;
        }
        Ok(())
    }

    /// The **flame start** (5.2).
    fn flame_start(&mut self, keys: &EffectKeys, scene: &mut Scene<'_>) -> Result<(), String> {
        let Some(name) = keys.flame(self.silencer).filter(|n| !n.is_empty()) else {
            return Ok(());
        };
        if let Some(i) = self.flame
            && looped(scene.effects, i)
            && scene
                .effects
                .get(i)
                .is_some_and(|o| o.instance.is_playing())
        {
            self.flame_placement(keys, scene);
            return Ok(());
        }
        self.flame_stop(scene);
        let i = scene.effects.add_with_life(name, Origin::Weapon, false)?;
        self.flame = Some(i);
        self.flame_placement(keys, scene);
        if self.flame == Some(i) {
            scene.effects.play(i);
        }
        Ok(())
    }

    /// The **flame stop** (5.2): the held flame gets auto-remove, is
    /// stopped and is no longer held.
    fn flame_stop(&mut self, scene: &mut Scene<'_>) {
        if let Some(i) = self.flame.take() {
            scene.effects.set_auto_remove(i);
            scene.effects.stop_deferred(i);
        }
    }

    /// The **flame placement** (5.2): fixed placement by *E* at the fire
    /// point, then a held flame not looped, not playing and with life 0 or
    /// less is stopped and destroyed.
    fn flame_placement(&mut self, keys: &EffectKeys, scene: &mut Scene<'_>) {
        let Some(i) = self.flame else { return };
        let Some(p) = self.points(keys, scene) else {
            return;
        };
        let effects = &mut *scene.effects;
        effects.place_fixed(i, &at(&p.transform, p.fire));
        let Some(o) = effects.get(i) else { return };
        let Some(life) = o.life else { return };
        if !life.looped && !o.instance.is_playing() && life.ms <= 0 {
            effects.stop_deferred(i);
            effects.remove(i);
            self.flame = None;
        }
    }

    /// The **shell start** (5.4) at `p` with velocity `w`.
    fn shell_start(
        &mut self,
        keys: &EffectKeys,
        scene: &mut Scene<'_>,
        e: &Matrix,
        p: Vec3,
        w: Vec3,
    ) -> Result<(), String> {
        let Some(name) = keys.shell.as_deref() else {
            return Ok(());
        };
        let d = sub(p, scene.camera);
        if dot(d, d) > SHELL_REACH_SQUARED {
            return Ok(());
        }
        let effects = &mut *scene.effects;
        let i = effects.add_with_life(name, Origin::Weapon, true)?;
        effects.place_moving(i, &at(e, p), w);
        effects.play(i);
        Ok(())
    }

    /// The **second-flame start** (5.5): a plain effect without
    /// auto-remove at fire point 2, held.
    pub fn second_flame_start(
        &mut self,
        keys: &EffectKeys,
        scene: &mut Scene<'_>,
    ) -> Result<(), String> {
        let Some(p) = self.points(keys, scene) else {
            return Ok(());
        };
        let name = keys.second_flame.as_deref();
        plain(
            scene.effects,
            name,
            &p.transform,
            p.fire2,
            false,
            &mut self.second_flame,
        )
    }

    /// The **light start** (6.1).
    fn light_start(&mut self, keys: &LightKeys, scene: &mut Scene<'_>) {
        if self.light.record.is_none() {
            let id = scene.lights.create();
            // The first renderer reports 0x51, not 0x5a: no shadow.
            scene.lights.set_shadow(id, false);
            self.light.record = Some(id);
        }
        if self.light.started == Some(scene.frame) {
            return;
        }
        self.light.started = Some(scene.frame);
        self.light.remaining = keys.time;
        let mut colour = keys.colour;
        for c in [2, 1, 0] {
            colour[c] = varied(keys.colour[c], keys.var_colour, (scene.draw)());
        }
        self.light.colour = colour;
        self.light.range = varied(keys.range, keys.var_range, (scene.draw)());
    }

    /// The weapon's **draw step** (6.2): while the light record exists and
    /// its remaining time is above 0, it is put at the fire point with the
    /// current colour and range times *t* / `light_time` and switched on.
    pub fn draw_step(&mut self, keys: &EffectKeys, scene: &mut Scene<'_>) {
        let Some(id) = self.light.record else { return };
        let Some(light) = keys.light(self.silencer) else {
            return;
        };
        if self.light.remaining <= 0.0 {
            return;
        }
        let Some(p) = self.points(keys, scene) else {
            return;
        };
        let f = self.light.remaining / light.time;
        let lights = &mut *scene.lights;
        lights.set_position(id, p.fire);
        lights.set_rgb(id, self.light.colour.map(|c| c * f));
        lights.set_range(id, self.light.range * f);
        if lights.get(id).is_some_and(|r| !r.active) {
            lights.set_active(id, true);
        }
    }

    /// **Going offline** (8): the first-person flag cleared, the flame let
    /// go, the second flame removed, the light record switched off and
    /// released. Queued steps are dropped.
    pub fn offline(&mut self, effects: &mut PlacedEffects, lights: &mut Lights) {
        self.first_person = false;
        self.steps.clear();
        if let Some(i) = self.flame.take() {
            effects.set_auto_remove(i);
            effects.stop_deferred(i);
        }
        if let Some(i) = self.second_flame.take() {
            effects.stop_deferred(i);
            effects.remove(i);
        }
        if let Some(id) = self.light.record.take() {
            lights.set_active(id, false);
            lights.destroy(id);
        }
        self.light = ShotLight::default();
    }
}

/// The **plain effect start** (4.2) of `name` at `p` with effect
/// transform `e` and auto-remove `auto_remove`, into holding place
/// `holding` (`None` for an effect not held).
fn plain(
    effects: &mut PlacedEffects,
    name: Option<&str>,
    e: &Matrix,
    p: Vec3,
    auto_remove: bool,
    holding: &mut Option<usize>,
) -> Result<(), String> {
    let Some(name) = name else {
        return Ok(());
    };
    if let Some(held) = *holding {
        if !place_plain(effects, held, e, p) {
            *holding = None;
        }
        return Ok(());
    }
    let i = effects.add_with_life(name, Origin::Weapon, auto_remove)?;
    if place_plain(effects, i, e, p) {
        effects.play(i);
        *holding = Some(i);
    }
    Ok(())
}

/// Object `i` carries the looped mark (4.1).
fn looped(effects: &PlacedEffects, i: usize) -> bool {
    (effects.get(i).and_then(|o| o.life)).is_some_and(|l| l.looped)
}

/// A plain effect's placement (4.2) of object `i`: fixed placement by `e`
/// at `p`; when it is not auto-remove, not looped and its life is 0 or
/// less it is stopped and destroyed at once. `false` when it no longer
/// exists.
fn place_plain(effects: &mut PlacedEffects, i: usize, e: &Matrix, p: Vec3) -> bool {
    if !effects.is_live(i) {
        return false;
    }
    effects.place_fixed(i, &at(e, p));
    let life = effects.get(i).and_then(|o| o.life);
    if life.is_some_and(|l| !l.auto_remove && !l.looped && l.ms <= 0) {
        effects.stop_deferred(i);
        effects.remove(i);
        return false;
    }
    true
}

#[cfg(test)]
mod tests;
