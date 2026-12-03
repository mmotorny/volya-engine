// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Firing a weapon held by the player (docs/behavior/weapon-firing.md,
//! WP-2, cited by section): the firing kinds (1), the trigger with its
//! timer and period (2), the fire state's entry, update and end with the
//! shot loop (3), the shot and its trace (4), fire modes (5) and the
//! bullets' parameters (6), with the kind additions of section 7.
//!
//! What the shot hands on to other systems is kept as [`FireEffect`]s for
//! the holder to take: the sounds started (S19), the holder told of a shot
//! with its kick and of firing stopping (WP-5, [`super::recoil`]) and the
//! bullets made (WP-6). The player's
//! second trigger (7) is not here: `wpn_zoom` is always taken by zooming
//! first (every shotgun section has `zoom_enabled`), so the player never
//! pulls it. A `wpn_fire` press refused while busy is offered to the
//! cartridge-by-cartridge reload (weapon-reloading.md 6).

use std::io;

use crate::config::{Config, Section, value};

use super::hand::*;
use super::recoil::Kick;
use super::{Holder, ListKey, Weapon, WeaponAction, WeaponKind, dispersion, invalid};

/// The three ways weapons fire (section 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FiringKind {
    /// Keeps the trigger at its fire entry; has fire modes.
    AutomaticCapable,
    /// A pull while the trigger is held pulls again.
    Pistol,
    SingleShot,
}

/// The class ids with additions of their own (section 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Addition {
    Svd,
    Rpg7,
    Rg6,
}

impl FiringKind {
    /// The firing kind of weapon class id `class` and its addition, if any;
    /// `None` for the knife (WP-20) and any other class.
    pub fn of(class: &str) -> Option<(Self, Option<Addition>)> {
        use FiringKind::*;
        Some(match class {
            "WP_LR300" | "WP_VAL" | "WP_VINT" | "WP_AK74" | "WP_GROZA" => (AutomaticCapable, None),
            "WP_PM" | "WP_HPSA" | "WP_USP45" | "WP_WALTH" => (Pistol, None),
            "WP_SVU" | "WP_BINOC" | "WP_SHOTG" | "WP_BM16" => (SingleShot, None),
            "WP_RG6" => (SingleShot, Some(Addition::Rg6)),
            "WP_SVD" => (SingleShot, Some(Addition::Svd)),
            "WP_RPG7" => (SingleShot, Some(Addition::Rpg7)),
            _ => return None,
        })
    }
}

/// What a round carries from its ammunition section (4.2 step 1).
#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub section: String,
    pub k_dist: f32,
    pub k_disp: f32,
    pub k_hit: f32,
    pub k_impulse: f32,
    pub k_pierce: f32,
    /// 0 when absent.
    pub k_ap: f32,
    /// `tracer_color_ID`, 0 when absent (bullet-tracers.md 2.1).
    pub tracer_color: u8,
    /// `k_air_resistance`, else `[bullet_manager]` `air_resistance_k`.
    pub air_resistance: f32,
    pub buck_shot: u32,
    pub impair: f32,
    pub wm_size: f32,
    pub tracer: bool,
    /// Off when absent (bullet-impacts.md).
    pub explosive: bool,
    /// `box_size`: the rounds of a full box (weapon-reloading.md 4.3); a
    /// missing key is fatal, as for an ammunition item
    /// (script-api-inventory.md 7.5).
    pub box_size: u16,
}

impl Round {
    /// The round of ammunition section `name` in `system`: a missing key
    /// the spec gives no default for is an error of reading the
    /// configuration (ltx-config.md).
    pub fn read(system: &Config, name: &str) -> io::Result<Self> {
        let s = (system.section(name)).ok_or_else(|| invalid(format!("no section [{name}]")))?;
        let float = |key: &str| s.read(key).map(value::float);
        let get = |key: &str| s.get(key).flatten();
        let air_resistance = match get("k_air_resistance") {
            Some(v) => value::float(v),
            None => value::float(system.read("bullet_manager", "air_resistance_k")?),
        };
        Ok(Self {
            section: name.to_owned(),
            k_dist: float("k_dist")?,
            k_disp: float("k_disp")?,
            k_hit: float("k_hit")?,
            k_impulse: float("k_impulse")?,
            k_pierce: float("k_pierce")?,
            k_ap: get("k_ap").map_or(0.0, value::float),
            tracer_color: get("tracer_color_ID").map_or(0, |v| value::int(v) as u8),
            air_resistance,
            buck_shot: value::int(s.read("buck_shot")?).max(0) as u32,
            impair: float("impair")?,
            wm_size: float("wm_size")?,
            tracer: value::bool(s.read("tracer")?),
            explosive: get("explosive").is_some_and(value::bool),
            box_size: value::int(s.read("box_size")?) as u16,
        })
    }
}

/// A weapon section's firing keys, read when the weapon is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct FireConfig {
    pub kind: FiringKind,
    pub addition: Option<Addition>,
    /// The period *T* = 60 / `rpm`, seconds (2.1).
    pub period: f32,
    /// `fire_modes`, the automatic-capable kind's only; empty without
    /// (5.1).
    pub fire_modes: Vec<i32>,
    /// `preffered_fire_mode`, −1 when absent (5.1; WP-10's wear reads it).
    pub preferred_fire_mode: i16,
    /// `dispersion_start`, 0 when absent (3.2).
    pub dispersion_start: u8,
    /// `hit_power` by `g_game_difficulty` 0 … 3 (6.2).
    pub hit_power: [f32; 4],
    pub hit_impulse: f32,
    pub fire_distance: f32,
    pub bullet_speed: f32,
    pub use_aim_bullet: bool,
    /// Read only when `use_aim_bullet` is true; 0 otherwise.
    pub time_to_aim: f32,
    /// `fire_dispersion_base`, degrees (WP-4).
    pub fire_dispersion_base: f32,
    /// `tracers`, on when absent (bullet-tracers.md 2.2).
    pub tracers: bool,
    /// `tracers_color_ID`, 255 (no colour of its own) when absent.
    pub tracers_color: u8,
    /// The round of each ammunition type, by its number in `ammo_class`
    /// (weapon-reloading.md 1).
    pub rounds: Vec<Round>,
    /// The magazine's size, `ammo_mag_size`, 0 when absent
    /// (weapon-reloading.md 1).
    pub magazine_size: u16,
    /// `tri_state_reload`, read by the double-barrel and shotgun kinds,
    /// false when absent and for the others (weapon-reloading.md 6).
    pub tri_state_reload: bool,
}

/// `hit_power`'s values by difficulty (6.2): *v1* fills all four; *v2*,
/// *v3*, *v4* replace `gd_veteran`'s, `gd_stalker`'s and `gd_novice`'s.
pub(super) fn hit_power(value: &str) -> [f32; 4] {
    let v: Vec<f32> = value::list(value).take(4).map(value::float).collect();
    let mut out = [v.first().copied().unwrap_or(0.0); 4];
    for (i, &p) in v.iter().enumerate().skip(1) {
        out[3 - i] = p;
    }
    out
}

impl FireConfig {
    /// Weapon section `section` of `system`, of class `class`; `None` for
    /// a class that does not fire here (the knife, WP-20). A missing key
    /// the spec gives no default for is an error.
    pub fn read(system: &Config, section: &str) -> io::Result<Option<Self>> {
        let s =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let class = s.read("class")?.trim();
        let Some((kind, addition)) = FiringKind::of(class) else {
            return Ok(None);
        };
        Self::read_section(system, s, kind, addition).map(Some)
    }

    fn read_section(
        system: &Config,
        s: Section<'_>,
        kind: FiringKind,
        addition: Option<Addition>,
    ) -> io::Result<Self> {
        let float = |key: &str| s.read(key).map(value::float);
        let get = |key: &str| s.get(key).flatten();
        let fire_modes = match (kind, get("fire_modes")) {
            (FiringKind::AutomaticCapable, Some(v)) => {
                value::list(v).map(|m| value::int(m) as i32).collect()
            }
            _ => Vec::new(),
        };
        let use_aim_bullet = value::bool(s.read("use_aim_bullet")?);
        let kind_of = super::WeaponKind::of(s.read("class")?.trim());
        let tri_state_reload = kind_of.is_some_and(|k| super::reloading::tri_state_reload(k, s));
        let rounds = value::list(s.read("ammo_class")?)
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(|n| Round::read(system, n))
            .collect::<io::Result<_>>()?;
        Ok(Self {
            kind,
            addition,
            period: 60.0 / float("rpm")?,
            fire_modes,
            preferred_fire_mode: get("preffered_fire_mode").map_or(-1, |v| value::int(v) as i16),
            dispersion_start: get("dispersion_start").map_or(0, |v| value::int(v) as u8),
            hit_power: hit_power(s.read("hit_power")?),
            hit_impulse: float("hit_impulse")?,
            fire_distance: float("fire_distance")?,
            bullet_speed: float("bullet_speed")?,
            use_aim_bullet,
            time_to_aim: if use_aim_bullet {
                float("time_to_aim")?
            } else {
                0.0
            },
            fire_dispersion_base: float("fire_dispersion_base")?,
            tracers: get("tracers").is_none_or(value::bool),
            tracers_color: get("tracers_color_ID").map_or(255, |v| value::int(v) as u8),
            rounds,
            magazine_size: get("ammo_mag_size").map_or(0, |v| value::int(v).clamp(0, 65535) as u16),
            tri_state_reload,
        })
    }
}

/// The trigger's values (2.1) and the fire mode's (5).
#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    /// The timer *τ*, seconds.
    pub timer: f32,
    pub held: bool,
    /// A shot is owed.
    pub owed: bool,
    /// The queue *q*: shots per burst, −1 for no limit.
    pub queue: i32,
    /// The counter *n*: shots since the last fire entry.
    pub counter: i32,
    /// Set when *n* reaches *q*; nothing of the player's firing reads it.
    pub queue_done: bool,
    /// The burst's first origin and direction (3.2).
    pub first: Option<([f32; 3], [f32; 3])>,
    /// The index of the current fire mode (5.1).
    pub mode_index: usize,
    /// The shot clock when the weapon's previous bullet was made (6.2).
    pub last_bullet: Option<f32>,
}

impl Default for Trigger {
    fn default() -> Self {
        Self {
            timer: 0.0,
            held: false,
            owed: false,
            queue: -1,
            counter: 0,
            queue_done: false,
            first: None,
            mode_index: 0,
            last_bullet: None,
        }
    }
}

/// What the holder gives a shot (6.1) and the frame (3.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireFrame {
    /// The frame time *dt*, `f_time_delta`, seconds.
    pub dt: f32,
    /// The shot's origin and direction: the player's camera's (6.1), a
    /// stalker's own (stalker-weapons.md 4.2).
    pub origin: [f32; 3],
    pub direction: [f32; 3],
    /// `g_game_difficulty`, `None` for a value outside 0 … 3.
    pub difficulty: Option<u8>,
    /// The holder's object id.
    pub holder: u16,
    /// The holder's dispersion term, radians (weapon-dispersion.md 1.4,
    /// 1.5).
    pub dispersion: f32,
    /// The holder is the player (6.2: its power by difficulty and aimed
    /// bullets); a stalker is not (stalker-weapons.md 4.2).
    pub player: bool,
}

impl Default for FireFrame {
    fn default() -> Self {
        Self {
            dt: 0.0,
            origin: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
            difficulty: Some(3),
            holder: 0,
            dispersion: 0.0,
            player: true,
        }
    }
}

/// A bullet handed on (6.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Bullet {
    pub origin: [f32; 3],
    /// A unit vector.
    pub direction: [f32; 3],
    pub speed: f32,
    pub power: f32,
    pub impulse: f32,
    /// The greatest distance.
    pub distance: f32,
    /// Always 8, `fire_wound`.
    pub hit_type: u8,
    pub k_pierce: f32,
    pub k_ap: f32,
    pub air_resistance: f32,
    pub wm_size: f32,
    pub tracer: bool,
    pub tracer_color: u8,
    pub explosive: bool,
    /// May ricochet (bullet-impacts.md 1.2): always for a shot.
    pub ricochets: bool,
    /// The hit flag: a contact with an object makes a hit
    /// (bullet-impacts.md 5.1).
    pub hit: bool,
    pub holder: u16,
    pub weapon: u16,
    pub aimed: bool,
    /// The bullet material (bullet-impacts.md 1.2): a shot's
    /// [`super::impacts::BULLET_MATERIAL`], the knife's strike's
    /// [`super::knife::KNIFE_MATERIAL`].
    pub material: &'static str,
}

/// What firing hands on to other systems.
#[derive(Clone, Debug, PartialEq)]
pub enum FireEffect {
    /// A sound of the hud section, by its key, started at the fire point
    /// (S19).
    Sound(&'static str),
    /// A sound of the hud section, by its key, stopped (S19).
    SoundStopped(&'static str),
    /// The holder is told of a shot (the player's shot camera effect,
    /// weapon-recoil.md 3), with the kick, `None` without recoil keys.
    Shot(Option<Kick>),
    /// The holder is told that firing stopped (weapon-recoil.md 7).
    FiringStopped,
    /// The holder is told that the weapon is hidden (weapon-states.md 4.5,
    /// 2: also as it leaves the holder; weapon-recoil.md 7).
    Hidden,
    /// A bullet made by a trace or a knife's strike (WP-6).
    Bullet(Bullet),
    /// The knife's strike sound started at `origin`: one of its sounds,
    /// chosen by draw `draw` of the shared generator (knife.md 4.2 step 3,
    /// S19).
    StrikeSound { draw: u32, origin: [f32; 3] },
}

/// `hit_type` 8, `fire_wound` (player-hits.md).
pub const FIRE_WOUND: u8 = 8;

/// The power of `powers` for the player at difficulty `difficulty`, by
/// `g_game_difficulty` 0 … 3 (6.2, single play); any other holder's is the
/// first value, *v1* ([`holder_power`]).
pub(super) fn power_for(powers: &[f32; 4], difficulty: Option<u8>) -> f32 {
    // TODO(#1830): a `g_game_difficulty` outside 0 … 3 selects none of the
    // four values (disputed in review); the first stands in.
    difficulty.map_or(powers[3], |g| powers[usize::from(g.min(3))])
}

/// The power of `powers` for the holder of `frame` (6.2): the player's by
/// its difficulty, any other holder's *v1* (the `gd_master` value).
pub(super) fn holder_power(powers: &[f32; 4], frame: &FireFrame) -> f32 {
    if frame.player {
        power_for(powers, frame.difficulty)
    } else {
        powers[3]
    }
}

pub(super) fn normalized(d: [f32; 3]) -> [f32; 3] {
    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if l > 0.0 { d.map(|c| c / l) } else { d }
}

impl Weapon {
    /// Its firing keys, once loaded: the queue is set as the weapon is
    /// taken by its holder, the player (5.2): the current fire mode, the
    /// last of the list; the shown ammunition name as the weapon reads its
    /// section (weapon-reloading.md 1).
    pub fn set_fire(&mut self, config: std::sync::Arc<FireConfig>) {
        if let Some(&mode) = config.fire_modes.last() {
            self.trigger.queue = mode;
        }
        self.set_fire_keys(config);
    }

    /// Its firing keys, once loaded, for a holder that is not the player:
    /// the current fire mode the last of the list, the queue left as its
    /// holder set it (5.2: −1 as the weapon is taken,
    /// [`Weapon::taken_by_other`]; then its item handler's,
    /// stalker-weapons.md 2.2).
    pub fn set_fire_keys(&mut self, config: std::sync::Arc<FireConfig>) {
        if !config.fire_modes.is_empty() {
            self.trigger.mode_index = config.fire_modes.len() - 1;
        }
        self.read_shown_ammo(&config);
        self.fire = Some(config);
    }

    /// Taken by a holder that is not the player (5.2): a weapon with fire
    /// modes gets the queue −1. One whose keys are not loaded yet keeps
    /// the queue it was made with, −1.
    pub fn taken_by_other(&mut self) {
        if self.has_fire_modes() {
            self.trigger.queue = -1;
        }
    }

    /// The current fire mode (5.1): the automatic-capable kind's entry at
    /// the index, every other kind's 1.
    pub fn fire_mode(&self) -> i32 {
        let modes = self.fire.as_ref().map(|c| c.fire_modes.as_slice());
        match modes {
            Some(m) if !m.is_empty() => m[self.trigger.mode_index.min(m.len() - 1)],
            _ => 1,
        }
    }

    /// Whether the weapon has fire modes (5.1).
    pub fn has_fire_modes(&self) -> bool {
        self.fire.as_ref().is_some_and(|c| !c.fire_modes.is_empty())
    }

    /// The fire-mode label the weapon panel shows after the ammunition name
    /// for weapons with fire modes (5.2, HUD 5): " (A)" for −1, else
    /// " (*n*)".
    pub fn fire_mode_label(&self) -> Option<String> {
        if !self.has_fire_modes() {
            return None;
        }
        Some(match self.trigger.queue {
            -1 => " (A)".to_owned(),
            n => format!(" ({n})"),
        })
    }

    /// What firing handed on since last taken.
    pub fn take_fire_effects(&mut self) -> Vec<FireEffect> {
        std::mem::take(&mut self.effects)
    }

    /// A weapon action of the player offered to the weapon (2.2, 5.2;
    /// weapon-reloading.md 3.1, 5): first to the zoom actions' common
    /// handling (weapon-zoom.md 2); then those refused while busy are
    /// refused (`WS` 4), a refused `wpn_fire` press then offered to the
    /// cartridge-by-cartridge reload (weapon-reloading.md 6). Whether the
    /// weapon took it: the zoom steps only while zoomed (weapon-zoom.md
    /// 2), every other action always.
    pub fn action(&mut self, action: WeaponAction, holder: &mut Holder<'_>) -> bool {
        self.sync_magazine(holder);
        if self.kind == WeaponKind::Knife {
            return self.knife_action(action, holder);
        }
        if self.zoom_action(action, holder) {
            return true;
        }
        if matches!(action, WeaponAction::ZoomInc | WeaponAction::ZoomDec) {
            return false;
        }
        if self.refuses(action) {
            if action == WeaponAction::FirePress {
                self.refused_fire_press(holder);
            }
            return true;
        }
        match action {
            WeaponAction::FirePress => self.fire_press(holder),
            WeaponAction::FireRelease => self.fire_release(holder),
            WeaponAction::FiremodePrev => self.change_fire_mode(false),
            WeaponAction::FiremodeNext => self.change_fire_mode(true),
            WeaponAction::Reload => self.reload_step(holder),
            WeaponAction::NextPress => self.next_press(holder),
            // With `zoom_enabled` false nothing else takes them
            // (weapon-zoom.md 2).
            WeaponAction::ZoomPress
            | WeaponAction::ZoomRelease
            | WeaponAction::ZoomInc
            | WeaponAction::ZoomDec => {}
        }
        true
    }

    fn fire_press(&mut self, holder: &mut Holder<'_>) {
        match self.kind {
            // Their `wpn_fire` is the zoom action (weapon-zoom.md 2),
            // taken before; with `zoom_enabled` false, nothing.
            WeaponKind::Binoculars => {}
            _ => self.pull(holder),
        }
    }

    fn fire_release(&mut self, holder: &mut Holder<'_>) {
        if self.kind == WeaponKind::Binoculars {
            // Their release is their zoom's (weapon-zoom.md 2).
            return;
        }
        self.release(holder);
    }

    /// **Pulling the trigger** (2.3).
    fn pull(&mut self, holder: &mut Holder<'_>) {
        let Some(config) = self.fire.clone() else {
            return;
        };
        if config.addition == Some(Addition::Rg6) {
            // TODO(#1755): the RG-6 pulls only in idle with a grenade loaded
            // in its launcher, then launches it (WP-12); without the
            // launcher its pull does nothing, not even the empty handling.
            return;
        }
        // TODO(#1753): a jammed weapon is treated as empty (WP-10).
        if holder.rounds == 0 {
            if !matches!(self.state, RELOAD | MISFIRE) {
                self.empty_handling();
            }
            return;
        }
        if self.trigger.held && config.kind != FiringKind::Pistol {
            return;
        }
        if matches!(self.state, RELOAD | SHOWING | HIDING | MISFIRE) {
            return;
        }
        self.trigger.held = true;
        self.request(FIRE);
    }

    /// The **empty handling** (2.3 step 1): in idle the empty click;
    /// otherwise empty requested unless the next state is already empty or
    /// reload.
    fn empty_handling(&mut self) {
        if self.state == IDLE {
            self.effects.push(FireEffect::Sound("snd_empty"));
        } else if !matches!(self.next, EMPTY | RELOAD) {
            self.request(EMPTY);
        }
    }

    /// **Releasing the trigger** (2.4).
    fn release(&mut self, holder: &mut Holder<'_>) {
        let Some(config) = self.fire.clone() else {
            return;
        };
        if config.kind != FiringKind::AutomaticCapable {
            if self.trigger.timer > 0.0 {
                return;
            }
            self.busy = false;
        }
        self.stop_firing();
        if holder.rounds == 0 && self.state != RELOAD {
            self.reload_step(holder);
        }
    }

    /// **Firing stops** (2.4 step 2): the trigger is released and the
    /// holder told.
    pub(super) fn stop_firing(&mut self) {
        self.trigger.held = false;
        self.effects.push(FireEffect::FiringStopped);
    }

    /// `wpn_firemode_next` or `_prev` (5.2), not busy: with fire modes and
    /// idle, the index moves on, cycling, and the queue becomes its mode.
    fn change_fire_mode(&mut self, next: bool) {
        let Some(config) = self.fire.clone() else {
            return;
        };
        let k = config.fire_modes.len();
        if k == 0 || self.state != IDLE {
            return;
        }
        let i = self.trigger.mode_index % k;
        let i = if next { (i + 1) % k } else { (i + k - 1) % k };
        self.trigger.mode_index = i;
        self.trigger.queue = config.fire_modes[i];
    }

    /// The fire entry (3.1).
    pub(super) fn fire_entry(&mut self) {
        let Some(config) = self.fire.clone() else {
            return;
        };
        let t = &mut self.trigger;
        match config.kind {
            // The holder is always the player. The pull again while the
            // trigger is not held is a network client's (believed never in
            // single play, section 9).
            FiringKind::AutomaticCapable => {
                t.queue_done = false;
                t.owed = true;
                t.counter = 0;
            }
            FiringKind::Pistol | FiringKind::SingleShot => {
                t.owed = true;
                t.held = false;
                t.counter = 0;
                // Whether the RPG-7's entry clears the queue-done flag is
                // disputed in review; nothing of the player's firing reads
                // it.
                if config.addition != Some(Addition::Rpg7) {
                    t.queue_done = false;
                }
                match config.addition {
                    Some(Addition::Svd) => self.busy = true,
                    // TODO(#1755): the RPG-7 launches its loaded rocket
                    // (WP-12).
                    Some(Addition::Rpg7) | Some(Addition::Rg6) | None => {}
                }
            }
        }
    }

    /// The empty entry (3.4; weapon-reloading.md 3.3): the weapon zooms
    /// out (weapon-zoom.md 4), then the common reload attempt: when it
    /// reloads, firing stops; when it fails (idle requested), the empty
    /// click.
    pub(super) fn empty_entry(&mut self, holder: &mut Holder<'_>) {
        self.zoom_out(Some(holder));
        if self.common_attempt(holder) {
            self.stop_firing();
        } else {
            self.effects.push(FireEffect::Sound("snd_empty"));
        }
    }

    /// The SVD's end handler for a recorded fire state (3.1): busy cleared.
    pub(super) fn fire_end(&mut self) {
        if self.fire.as_ref().and_then(|c| c.addition) == Some(Addition::Svd) {
            self.busy = false;
        }
    }

    /// The weapon update's step (3.2), after the steps of `WS`, while no
    /// request is pending.
    pub(super) fn fire_update(&mut self, holder: &mut Holder<'_>) {
        if self.fire.is_none() || self.next != self.state {
            return;
        }
        let dt = holder.frame.dt;
        match self.state {
            IDLE | RELOAD | SHOWING | HIDING => {
                self.trigger.timer = (self.trigger.timer - dt).max(0.0);
            }
            FIRE => {
                if holder.rounds > 0 {
                    self.shot_loop(holder);
                }
                if self.trigger.timer > 0.0 {
                    self.trigger.timer -= dt;
                } else {
                    if holder.rounds == 0 {
                        self.empty_handling();
                    }
                    self.firing_ends();
                }
            }
            // TODO(#1753): the misfire state's step (WP-10).
            MISFIRE => {}
            _ => {}
        }
        // TODO(#142): the weapon's playing sounds moved to its fire point
        // (shot-effects.md 3.2), at most once a frame.
    }

    /// **Firing ends** (3.3): a looping muzzle flame is stopped
    /// (shot-effects.md 5.2).
    fn firing_ends(&mut self) {
        self.busy = true;
        self.shot_effects
            .push(super::shot_effects::Step::FiringEnds);
        self.request(IDLE);
        self.trigger.held = false;
    }

    /// The **shot loop** (3.2).
    fn shot_loop(&mut self, holder: &mut Holder<'_>) {
        let Some(config) = self.fire.clone() else {
            return;
        };
        let here = (holder.frame.origin, holder.frame.direction);
        if self.trigger.counter == 0 {
            self.trigger.first = Some(here);
        }
        loop {
            let t = &self.trigger;
            let go = holder.rounds > 0
                && t.timer <= 0.0
                && (t.held || t.owed)
                && (t.queue < 0 || t.counter < t.queue);
            if !go {
                break;
            }
            let t = &mut self.trigger;
            t.counter += 1;
            t.owed = false;
            t.timer += config.period;
            let from = if t.counter <= i32::from(config.dispersion_start) {
                t.first.unwrap_or(here)
            } else {
                here
            };
            self.shot(holder);
            self.trace(&config, from, holder);
        }
        if self.trigger.counter == self.trigger.queue {
            self.trigger.queue_done = true;
        }
    }

    /// **The shot** (4.1), its effects after the shoot motion
    /// (shot-effects.md 5.1; the pistols' without the holder transform).
    fn shot(&mut self, holder: &mut Holder<'_>) {
        self.effects.push(FireEffect::Sound(if holder.silencer {
            "snd_silncer_shot"
        } else {
            "snd_shoot"
        }));
        // weapon-recoil.md 3: the kick with the counter, which already
        // counts this shot, and the current fire mode.
        let kick = (self.recoil.as_ref()).and_then(|r| {
            Some(Kick {
                values: r.values(),
                angle: r.angle(self.trigger.counter, holder.silencer)?,
                single: self.fire_mode() == 1,
            })
        });
        self.effects.push(FireEffect::Shot(kick));
        let rounds = holder.rounds;
        let (key, mixing): (ListKey, bool) = match self.kind {
            WeaponKind::Pistol => {
                let last = rounds < 2;
                self.slide_open = last;
                let key = if last { "anim_shot_last" } else { "anim_shoot" };
                ((key, holder.in_vehicle), false)
            }
            WeaponKind::DoubleBarrel if rounds == 1 => (("anim_shoot_1", false), true),
            // TODO(#1755): a launcher-capable rifle with a launcher plays
            // WP-12's lists.
            _ => (("anim_shoot", false), true),
        };
        self.play(key, mixing, true, holder);
        self.shot_effects.push(super::shot_effects::Step::Shot {
            pistol: self.kind == WeaponKind::Pistol,
            direction: holder.frame.direction,
        });
    }

    /// **The trace** (4.2) from `(o, d)`.
    // TODO(#1753): the condition falls by the wear times the round's
    // `impair` (step 3), and the misfire test (step 8; WP-10).
    // TODO(#253): the silencer section's factors (6.3): `hit_power` ×
    // `bullet_hit_power_k`, `hit_impulse` and `bullet_speed` ×
    // `bullet_speed_k`.
    fn trace(
        &mut self,
        config: &FireConfig,
        (o, d): ([f32; 3], [f32; 3]),
        holder: &mut Holder<'_>,
    ) {
        // The last round in the magazine (step 1).
        let fired = self.magazine.pop();
        let round = fired.and_then(|t| config.rounds.get(usize::from(t)));
        if let Some(round) = round {
            let tracer = round.tracer && config.tracers;
            let tracer_color = if config.tracers_color == 255 {
                round.tracer_color
            } else {
                config.tracers_color
            };
            let power = holder_power(&config.hit_power, &holder.frame);
            let now = holder.now as f32 / 1000.0;
            // Step 4 (weapon-dispersion.md 1.3, 2.1): θ once for the
            // trace, with the fired round's `k_disp` (the magazine's last
            // until step 7 removes it).
            self.k_disp = round.k_disp;
            let theta = self.theta(holder);
            let d = normalized(d);
            for _ in 0..round.buck_shot {
                let t = &mut self.trigger;
                let aimed = config.use_aim_bullet
                    && holder.frame.player
                    && t.last_bullet
                        .is_none_or(|last| now - last >= config.time_to_aim);
                t.last_bullet = Some(now);
                self.effects.push(FireEffect::Bullet(Bullet {
                    origin: o,
                    direction: dispersion::deviate(d, theta, holder.draw, holder.rand),
                    speed: config.bullet_speed,
                    power: round.k_hit * power,
                    impulse: round.k_impulse * config.hit_impulse,
                    distance: round.k_dist * config.fire_distance,
                    hit_type: FIRE_WOUND,
                    k_pierce: round.k_pierce,
                    k_ap: round.k_ap,
                    air_resistance: round.air_resistance,
                    wm_size: round.wm_size,
                    tracer,
                    tracer_color,
                    explosive: round.explosive,
                    ricochets: true,
                    // bullet-impacts.md 5.1: set in single play, which runs
                    // a local server with a client.
                    hit: true,
                    holder: holder.frame.holder,
                    weapon: holder.weapon,
                    aimed,
                    material: super::impacts::BULLET_MATERIAL,
                }));
            }
            // Step 6: the shot's particle effect at the last bullet's
            // origin and its light (shot-effects.md 5.1).
            (self.shot_effects).push(super::shot_effects::Step::Trace { origin: o });
        }
        holder.rounds = holder.rounds.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests;
