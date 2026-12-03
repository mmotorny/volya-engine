// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Weapon states in the hands (docs/behavior/weapon-states.md, WP-1, cited
//! by section): the kinds (1), the hand states with their requests and
//! event 19 (2), the motion lists of the hud section and the motion played
//! with its timed end report (3), every kind's entries and end handler (4,
//! 6), the idle choice and the other choices by kind (5) and the
//! binoculars' and the RPG-7's additions (7). `sprint_allowed` and
//! `control_inertion_factor` (8) are the items' configuration's
//! ([`crate::character::inventory::ItemConfig`]). Firing is [`firing`]'s
//! (WP-2), reloading [`reloading`]'s (WP-3), zooming [`zoom`]'s (WP-11),
//! the knife's attacks [`knife`]'s (WP-20).
//!
//! The holder is the player, the level's current view object, or a
//! stalker (stalker-weapons.md): a weapon the player takes has its
//! first-person model active (3.2 step 2), and the motions played are
//! started on it through its hud state ([`HudState`],
//! hud-first-person-model.md), which the level's first-person model
//! takes; a stalker's weapon's model is not active, so its motions only
//! time their end reports.
//! Event 19 comes back at the weapon's next client update, in the order
//! sent (our choice: the spec believes within the next frames, section 10).

use std::collections::{BTreeMap, VecDeque};
use std::io;
use std::sync::Arc;

use volya_engine_formats::skeletal_motions::{MotionSet, quantize};

use crate::character::inventory::{ADDON_SILENCER, Inventory, InventoryItem, ItemState};
use crate::config::Config;
use crate::first_person_model::HudState;
use crate::motion_playback::{KEY_TIME, STOP_AT_END, speed_value};

pub mod attachment;
pub mod binocular_frames;
pub mod dispersion;
pub mod firing;
pub mod flight;
pub mod impacts;
pub mod knife;
pub mod recoil;
pub mod reloading;
pub mod shot_effects;
pub mod throwing;
pub mod tracers;
pub mod zoom;

pub use dispersion::{DispersionConfig, PdmFactors, PlayerAim, PlayerDispersion};
pub use firing::{Bullet, FireConfig, FireEffect, FireFrame, FiringKind, Round, Trigger};
pub use flight::{BulletFlight, FlightSettings, FlightWorld, FlyingBullet};
pub use knife::{KnifeConfig, Strike};
pub use recoil::{Kick, RecoilKeys, ShotEffect};
pub use reloading::{AmmoBox, ShownAmmo, Step};
pub use shot_effects::{EffectKeys, ShotEffects};
pub use tracers::{Tracer, TracerBullet, TracerCamera, Tracers};
pub use zoom::{ZoomConfig, ZoomEvent, ZoomInertia};

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// The hand states (section 2).
pub mod hand {
    pub const IDLE: u8 = 0;
    pub const FIRE: u8 = 1;
    pub const SECOND_FIRE: u8 = 2;
    pub const RELOAD: u8 = 3;
    pub const SHOWING: u8 = 4;
    pub const HIDING: u8 = 5;
    pub const HIDDEN: u8 = 6;
    pub const MISFIRE: u8 = 7;
    pub const EMPTY: u8 = 8;
    /// The launcher-capable rifles' switch to and from grenade mode.
    pub const GRENADE_MODE_SWITCH: u8 = 9;
}

use hand::*;

/// The eight kinds the 17 weapon class ids behave as (section 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponKind {
    Magazine,
    Binoculars,
    Rpg7,
    Pistol,
    LauncherCapableRifle,
    DoubleBarrel,
    Shotgun,
    Knife,
}

impl WeaponKind {
    /// The kind of weapon class id `class`; `None` for any other class.
    pub fn of(class: &str) -> Option<Self> {
        Some(match class {
            "WP_LR300" | "WP_SVD" | "WP_SVU" | "WP_VAL" | "WP_VINT" => WeaponKind::Magazine,
            "WP_BINOC" => WeaponKind::Binoculars,
            "WP_RPG7" => WeaponKind::Rpg7,
            "WP_PM" | "WP_HPSA" | "WP_USP45" | "WP_WALTH" => WeaponKind::Pistol,
            "WP_AK74" | "WP_GROZA" => WeaponKind::LauncherCapableRifle,
            "WP_BM16" => WeaponKind::DoubleBarrel,
            "WP_SHOTG" | "WP_RG6" => WeaponKind::Shotgun,
            "WP_KNIFE" => WeaponKind::Knife,
            _ => return None,
        })
    }
}

/// A cycle of a first-person model (3.1, 3.2): its name, whether its
/// definition stops at end (flags bit 1), its stored speed *q* and its key
/// count *N*.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub name: String,
    pub stop_at_end: bool,
    pub speed: u16,
    pub keys: u32,
}

impl Cycle {
    /// Its length *L* = *N* · f32(1/30) (skeletal-motions.md 5.1).
    pub fn length(&self) -> f32 {
        self.keys as f32 * KEY_TIME
    }

    /// Its **delay** in milliseconds (3.2 step 3): 0 when it does not stop
    /// at end, else floor(*L* / *s* · 1000 + 0.5) with *s* =
    /// f32(*q* · f32(0.0015259022)).
    pub fn delay(&self) -> u32 {
        if !self.stop_at_end {
            return 0;
        }
        let s = speed_value(self.speed);
        (self.length() / s * 1000.0 + 0.5).floor() as u32
    }
}

/// The cycles of a first-person model, by motion set in the order of its
/// motion files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelCycles {
    sets: Vec<Vec<Cycle>>,
}

impl ModelCycles {
    pub fn new(sets: Vec<Vec<Cycle>>) -> Self {
        Self { sets }
    }

    /// The cycles of motion sets `sets` (their definitions that are not fx
    /// motions, with their key counts and stored speeds,
    /// motion-playback.md 2.1).
    pub fn of_sets(sets: &[MotionSet]) -> Self {
        let set = |s: &MotionSet| {
            (s.params.definitions.iter().zip(&s.key_counts))
                .filter(|(d, _)| !d.is_fx())
                .map(|(d, &keys)| Cycle {
                    name: d.name.clone(),
                    stop_at_end: d.flags & STOP_AT_END != 0,
                    speed: quantize(d.speed),
                    keys,
                })
                .collect()
        };
        Self::new(sets.iter().map(set).collect())
    }

    /// The cycle named exactly `name`, the last motion set first, within a
    /// set its first (motion-playback.md 3.4).
    pub fn cycle(&self, name: &str) -> Option<&Cycle> {
        (self.sets.iter().rev()).find_map(|s| s.iter().find(|c| c.name == name))
    }

    /// The **motion list** of a key's value `value` (3.1): the cycles named
    /// `value`, then `value` with 0 … 7 appended, those the model has.
    pub fn list(&self, value: &str) -> Vec<Cycle> {
        std::iter::once(value.to_owned())
            .chain((0..8).map(|d| format!("{value}{d}")))
            .filter_map(|n| self.cycle(&n).cloned())
            .collect()
    }
}

/// A list's key and whether it is a pistol's vehicle list (its value with
/// `_r` appended, 3.1).
pub type ListKey = (&'static str, bool);

/// The lists every kind but the knife builds (3.1).
const COMMON: [&str; 5] = [
    "anim_idle",
    "anim_reload",
    "anim_draw",
    "anim_holster",
    "anim_shoot",
];
/// The pistols' further lists (3.1).
const PISTOL: [&str; 5] = [
    "anim_empty",
    "anim_shot_last",
    "anim_close",
    "anim_draw_empty",
    "anim_reload_empty",
];
/// The double-barrels' further lists (3.1).
const DOUBLE_BARREL: [&str; 6] = [
    "anim_reload_1",
    "anim_shoot_1",
    "anim_idle_1",
    "anim_idle_2",
    "anim_zoomed_idle_1",
    "anim_zoomedidle_2",
];
/// The knife's lists (3.1; knife.md 1.1 step 2).
const KNIFE: [&str; 7] = [
    "anim_idle",
    "anim_hide",
    "anim_draw",
    knife::ATTACK_LISTS[0],
    knife::ATTACK_LISTS[1],
    knife::ATTACK_LISTS[2],
    knife::ATTACK_LISTS[3],
];

/// The motion lists a weapon section builds from its hud section and its
/// first-person model (3.1), by key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponMotions {
    lists: BTreeMap<ListKey, Vec<Cycle>>,
}

/// The weapon section `section`'s hud section's first-person model, its
/// `visual` (conventions); a missing key or section is an error.
pub fn hud_visual(system: &Config, section: &str) -> io::Result<String> {
    let hud = system.read(section, "hud")?;
    Ok(system.read(hud, "visual")?.to_owned())
}

impl WeaponMotions {
    /// The lists weapon section `section` of kind `kind` builds (3.1) with
    /// `cycles`, its first-person model's: a missing key is an error of
    /// reading the configuration, an empty list an assertion failure. A
    /// list built only when its key exists, or when `zoom_enabled` is true,
    /// is absent otherwise.
    /// The double-barrel and shotgun kinds with `tri_state_reload` on
    /// also build the cartridge-by-cartridge lists (weapon-reloading.md
    /// 6).
    // TODO(#1755): the launcher-capable rifles' launcher lists (WP-12).
    pub fn read(
        system: &Config,
        section: &str,
        kind: WeaponKind,
        cycles: &ModelCycles,
    ) -> io::Result<Self> {
        let weapon =
            (system.section(section)).ok_or_else(|| invalid(format!("no section [{section}]")))?;
        let hud_name = weapon.read("hud")?;
        let hud = (system.section(hud_name))
            .ok_or_else(|| invalid(format!("no section [{hud_name}]")))?;
        let mut lists = BTreeMap::new();
        let mut add = |key: &'static str, vehicle: bool| -> io::Result<()> {
            let value = hud.read(key)?;
            let value = if vehicle {
                format!("{value}_r")
            } else {
                value.to_owned()
            };
            let list = cycles.list(&value);
            if list.is_empty() {
                return Err(invalid(format!(
                    "[{hud_name}] {key}: no motion '{value}' in its model (an assertion failure)"
                )));
            }
            lists.insert((key, vehicle), list);
            Ok(())
        };
        if kind == WeaponKind::Knife {
            for key in KNIFE {
                add(key, false)?;
            }
            return Ok(Self { lists });
        }
        let zoom = weapon
            .get("zoom_enabled")
            .flatten()
            .is_some_and(crate::config::value::bool);
        for key in COMMON {
            add(key, false)?;
        }
        if hud.contains("anim_idle_sprint") {
            add("anim_idle_sprint", false)?;
        }
        if zoom {
            add("anim_idle_aim", false)?;
        }
        match kind {
            WeaponKind::Pistol => {
                for key in PISTOL {
                    add(key, false)?;
                }
                for key in PISTOL.into_iter().chain(COMMON) {
                    add(key, true)?;
                }
                if zoom {
                    add("anim_idle_aim", true)?;
                }
            }
            WeaponKind::DoubleBarrel => {
                for key in DOUBLE_BARREL {
                    add(key, false)?;
                }
            }
            _ => {}
        }
        if reloading::tri_state_reload(kind, weapon) {
            for key in reloading::CARTRIDGE_LISTS {
                add(key, false)?;
            }
        }
        Ok(Self { lists })
    }

    /// Lists given directly (tests).
    pub fn new(lists: BTreeMap<ListKey, Vec<Cycle>>) -> Self {
        Self { lists }
    }

    /// The list of `key`, if built.
    pub fn list(&self, key: ListKey) -> Option<&[Cycle]> {
        self.lists.get(&key).map(Vec::as_slice)
    }

    fn has(&self, key: &'static str) -> bool {
        self.list((key, false)).is_some_and(|l| !l.is_empty())
    }
}

/// What a weapon last started on its first-person model (3.2 step 2): the
/// motion and whether mixing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    pub motion: String,
    pub mixing: bool,
}

/// The armed end report (3.2 step 4): due time, whether the weapon is told
/// (the receiver) and the state recorded when the motion was played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EndReport {
    due: u32,
    receiver: bool,
    state: u8,
}

/// The weapon actions the busy flag refuses (section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponAction {
    /// A press of `wpn_next` (31).
    NextPress,
    FirePress,
    FireRelease,
    ZoomPress,
    ZoomRelease,
    /// A press of `wpn_reload` (36); its releases do nothing.
    Reload,
    FiremodePrev,
    FiremodeNext,
    /// `wpn_zoom_inc` (34), pressed or released (weapon-zoom.md 2).
    ZoomInc,
    /// `wpn_zoom_dec` (35), pressed or released.
    ZoomDec,
}

/// What a weapon's update and entries read of its holder, the player, and
/// of the engine.
pub struct Holder<'a> {
    /// `time_global()`, milliseconds (motion-playback.md 4).
    pub now: u32,
    /// The player's movement state's sprint flag, as the latest movement
    /// update left it (5.1).
    pub sprint: bool,
    /// The player is in a vehicle (5.2: `use` 8).
    pub in_vehicle: bool,
    /// The rounds in the weapon's magazine (PS-7).
    pub rounds: u16,
    /// One draw of the shared generator (`original-determinism.md` 2.2).
    pub draw: &'a mut dyn FnMut() -> u32,
    /// One draw of the C runtime's `rand` (`original-determinism.md` 4).
    pub rand: &'a mut dyn FnMut() -> u32,
    /// The weapon's condition, 0 … 1 (weapon-dispersion.md 1.2).
    pub condition: f32,
    /// What the holder gives a shot and the frame time (WP-2).
    pub frame: FireFrame,
    /// The weapon's current ammunition type (PS-7).
    pub ammo_type: u8,
    /// The silencer case (weapon-firing.md 6.3): `silencer_status` 2 and a
    /// silencer attached.
    pub silencer: bool,
    /// The weapon's object id.
    pub weapon: u16,
    /// The holder's ammunition boxes, its belt's then its backpack's, each
    /// in list order (weapon-reloading.md 2).
    pub boxes: &'a mut [AmmoBox],
    /// The weapon's installed addons (PS-15), which its zoom factors read
    /// (weapon-zoom.md 3.1).
    pub addons: u8,
}

/// A request's event 19 (section 2): the state asked for, with the
/// cartridge-by-cartridge step and the pending ammunition type as they
/// were when it was made (weapon-reloading.md 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Request {
    state: u8,
    step: Step,
    pending: Option<u8>,
}

/// A weapon held by the player: its hand state and the rest of its state
/// in the hands.
#[derive(Clone, Debug, PartialEq)]
pub struct Weapon {
    pub kind: WeaponKind,
    /// The hand state (section 2).
    pub state: u8,
    /// The next state, which a request records (section 2).
    pub next: u8,
    /// Event 19s sent and not yet come back, oldest first.
    events: VecDeque<Request>,
    /// The busy flag (section 4).
    pub busy: bool,
    report: Option<EndReport>,
    /// A pistol's slide-open flag (5.2).
    pub slide_open: bool,
    /// Zoomed (weapon-zoom.md 1).
    pub zoomed: bool,
    /// The current zoom factor (weapon-zoom.md 1): 67.5 when made.
    pub zoom_factor: f32,
    /// The binoculars' remembered factor (weapon-zoom.md 4).
    pub remembered_factor: f32,
    /// Its zoom keys, once loaded (weapon-zoom.md 1, 3, 6, 7).
    pub zoom: Option<Arc<ZoomConfig>>,
    /// The zoom byte of a loaded saved game, applied as the zoom keys are
    /// loaded (weapon-zoom.md 4).
    pub saved_zoom: Option<u8>,
    /// Idle is to be played again at the next client update (a zoom in or
    /// out without the holder at hand, weapon-zoom.md 4).
    idle_owed: bool,
    /// What zooming handed on to the player's camera manager.
    zoom_events: Vec<ZoomEvent>,
    /// The first-person model's hud state and marks (sections 2, 3.2,
    /// 4.5; hud-first-person-model.md 1.3, 2); its inertia switch is
    /// weapon-zoom.md 4's.
    pub hud: HudState,
    /// The motion last played (3.2).
    pub played: Option<Played>,
    /// The RPG-7's rocket bone shown in the first-person and the world
    /// model (section 7), as of the last state switch.
    pub rocket_shown: (bool, bool),
    /// Its motion lists, once loaded; a weapon without them plays nothing.
    pub motions: Option<Arc<WeaponMotions>>,
    /// Its firing keys, once loaded; a weapon without them does not fire.
    pub fire: Option<Arc<FireConfig>>,
    /// Its recoil keys, once loaded (weapon-recoil.md 1.1); a weapon
    /// without them kicks nothing.
    pub recoil: Option<Arc<RecoilKeys>>,
    /// The trigger and fire mode (WP-2).
    pub trigger: Trigger,
    /// Its dispersion keys, once loaded (WP-4).
    pub dispersion: Option<Arc<DispersionConfig>>,
    /// The remembered `k_disp` (weapon-dispersion.md 1.3).
    pub k_disp: f32,
    /// The zoom progress *r*, 0 … 1 (weapon-dispersion.md 1.6), advanced by
    /// the aim step (weapon-zoom.md 5).
    pub zoom_progress: f32,
    /// The binoculars' frame set (hud-binocular-frames.md 2).
    pub frames: Option<binocular_frames::FrameSet>,
    /// What firing and reloading handed on and was not yet taken.
    effects: Vec<FireEffect>,
    /// The magazine's rounds, the first loaded first, each its ammunition
    /// type's number (weapon-reloading.md 1); it follows the count the
    /// holder reads ([`Weapon::sync_magazine`]).
    pub magazine: Vec<u8>,
    /// The pending ammunition type (weapon-reloading.md 1, 5).
    pub pending_type: Option<u8>,
    /// The cartridge-by-cartridge step (weapon-reloading.md 6).
    pub step: Step,
    /// Jammed (WP-10: the state a misfire leaves). TODO(#1753): misfires
    /// set it.
    pub jammed: bool,
    /// The ammunition name the weapon panel shows (weapon-reloading.md 1).
    pub shown_ammo: Option<ShownAmmo>,
    /// The boxes returned rounds make, section and rounds, not yet made
    /// (weapon-reloading.md 4.3).
    boxes_made: Vec<(String, u16)>,
    /// Its effect keys, once loaded (shot-effects.md 2); a weapon without
    /// them shows no shot effects.
    pub effect_keys: Option<Arc<EffectKeys>>,
    /// Its shot effects with their queued steps and its first-person flag
    /// (shot-effects.md 3.1).
    pub shot_effects: ShotEffects,
    /// Its strapped mark and last transform update (weapon-attachment.md
    /// 3, 5.2).
    pub mount: attachment::Mount,
    /// The knife's keys, once loaded (knife.md 1); a knife without them
    /// makes no strike.
    pub knife: Option<Arc<KnifeConfig>>,
    /// The knife's swing mark, second-attack flag and current values
    /// (knife.md 2, 3.1).
    pub strike: Strike,
    /// `hit_probability_gd_novice` … `_gd_master`, read when it is loaded
    /// (bullet-flight.md 4.4; each 1 when absent).
    pub hit_probability: [f32; 4],
}

impl Weapon {
    /// A weapon of kind `kind` online with weapon-state byte `byte` (`sav`
    /// 7.4.1): its hand and next state (section 2; no entry runs).
    pub fn new(kind: WeaponKind, byte: u8) -> Self {
        Self {
            kind,
            state: byte,
            next: byte,
            events: VecDeque::new(),
            busy: false,
            report: None,
            slide_open: false,
            zoomed: false,
            zoom_factor: zoom::UNZOOMED,
            remembered_factor: zoom::UNZOOMED,
            zoom: None,
            saved_zoom: None,
            idle_owed: false,
            zoom_events: Vec::new(),
            hud: HudState::new(),
            played: None,
            rocket_shown: (false, false),
            motions: None,
            fire: None,
            recoil: None,
            trigger: Trigger::default(),
            dispersion: None,
            k_disp: 1.0,
            zoom_progress: 0.0,
            frames: None,
            effects: Vec::new(),
            magazine: Vec::new(),
            pending_type: None,
            step: Step::Open,
            jammed: false,
            shown_ammo: None,
            boxes_made: Vec::new(),
            effect_keys: None,
            shot_effects: ShotEffects::default(),
            mount: attachment::Mount::default(),
            knife: None,
            strike: Strike::default(),
            hit_probability: [1.0; 4],
        }
    }

    /// A request (section 2): the next state recorded and event 19 sent,
    /// carrying the step and the pending type (weapon-reloading.md 5).
    pub fn request(&mut self, state: u8) {
        self.next = state;
        self.events.push_back(Request {
            state,
            step: self.step,
            pending: self.pending_type,
        });
    }

    /// The states requested and not yet come back, oldest first.
    pub fn requested(&self) -> impl Iterator<Item = u8> + '_ {
        self.events.iter().map(|r| r.state)
    }

    /// Whether an end report is armed, and when it is due.
    pub fn report_due(&self) -> Option<u32> {
        self.report.map(|r| r.due)
    }

    /// **Take out** (section 2): any armed end report is cancelled,
    /// *showing* requested, the hand and next state set to idle at once,
    /// the first-person model's hidden mark cleared.
    // TODO(#253): first the addons' bones of the world model are updated
    // (PS-15).
    pub fn take_out(&mut self) {
        self.report = None;
        self.request(SHOWING);
        self.state = IDLE;
        self.next = IDLE;
        self.hud.hidden = false;
    }

    /// **Put away** (section 2, single play): *hiding* requested, the
    /// weapon zooms out (weapon-zoom.md 4: idle played again, when idle, at
    /// the next client update), the hand and next state set to hidden at
    /// once, the first-person model marked hidden.
    pub fn put_away(&mut self) {
        self.request(HIDING);
        self.zoom_out(None);
        self.state = HIDDEN;
        self.next = HIDDEN;
        self.hud.hidden = true;
    }

    /// **Leaving the holder** (section 2, dropped): the first-person model
    /// no longer animated and marked hidden, its first-person flag
    /// cleared (hud-first-person-model.md 2), firing stops (WP-2), the
    /// busy flag cleared, idle requested, not zoomed; the strapped mark
    /// cleared after the transform update (weapon-attachment.md 5.4).
    /// First the holder is told (4.5: the player's shot camera effect
    /// ends, weapon-recoil.md 7).
    pub fn leave_holder(&mut self) {
        self.effects.push(FireEffect::Hidden);
        self.mount.left();
        self.shot_effects.first_person = false;
        self.hud.left_holder(true);
        self.stop_firing();
        self.busy = false;
        self.request(IDLE);
        self.zoomed = false;
    }

    /// The draw flag a weapon sets as it is drawn
    /// (hud-first-person-model.md 5.2): clear while zoomed with zoom
    /// progress ≥ 1 and a scope picture in use and present
    /// (`scope_picture`, weapon-zoom.md 5), else set.
    pub fn draw_flag(&self, scope_picture: bool) -> bool {
        !(self.zoomed && self.zoom_progress >= 1.0 && scope_picture)
    }

    /// Whether the busy flag refuses `action` (section 4): every listed
    /// action but the releases of `wpn_fire` and `wpn_zoom`.
    pub fn refuses(&self, action: WeaponAction) -> bool {
        self.busy
            && !matches!(
                action,
                WeaponAction::FireRelease | WeaponAction::ZoomRelease
            )
    }

    /// The weapon's **client update** (3.2) at `holder.now`: first the event
    /// 19s sent before it come back, each setting the step and the pending
    /// type it carries (weapon-reloading.md 5), then switching the hand
    /// state and running its entry (section 2); then, with an end report
    /// armed and
    /// `time_global()` above its due time (unsigned), it is disarmed and the
    /// receiver's end handler gets the recorded state; then the shot
    /// effects' steps (shot-effects.md 7), a weapon in its hidden state
    /// first clearing its first-person flag (hud-first-person-model.md
    /// 4.1 step 1); then the fire step (weapon-firing.md 3.2).
    pub fn update(&mut self, holder: &mut Holder<'_>) {
        self.sync_magazine(holder);
        if std::mem::take(&mut self.idle_owed) {
            self.idle(holder);
        }
        for r in std::mem::take(&mut self.events) {
            self.step = r.step;
            self.pending_type = r.pending;
            self.switch(r.state, holder);
        }
        if let Some(r) = self.report
            && holder.now > r.due
        {
            self.report = None;
            if r.receiver {
                self.end(r.state, holder);
            }
        }
        if self.state == HIDDEN {
            self.shot_effects.first_person = false;
        }
        self.shot_effects.silencer = holder.silencer;
        self.shot_effects.push(shot_effects::Step::ClientUpdate);
        if self.kind != WeaponKind::Knife {
            self.fire_update(holder);
        }
    }

    /// The player's sprint flag changed while this weapon is the item in
    /// the active slot (5.1): any kind but the knife plays the idle choice
    /// again when idle.
    pub fn sprint_changed(&mut self, holder: &mut Holder<'_>) {
        if self.kind != WeaponKind::Knife && self.state == IDLE {
            self.idle(holder);
        }
    }

    /// Event 19 comes back with `state` (section 2).
    fn switch(&mut self, state: u8, holder: &mut Holder<'_>) {
        self.state = state;
        if self.kind == WeaponKind::Knife {
            self.knife_entry(state, holder);
        } else {
            self.entry(state, holder);
        }
        self.show_rocket(holder.rounds);
    }

    /// The RPG-7's rocket bone (section 7): shown while the magazine is
    /// not empty, in the first-person model also in reload.
    fn show_rocket(&mut self, rounds: u16) {
        if self.kind == WeaponKind::Rpg7 {
            let loaded = rounds > 0;
            self.rocket_shown = (loaded || self.state == RELOAD, loaded);
        }
    }

    /// The entries of every kind but the knife (section 4); fire (1) and
    /// empty (8) are weapon-firing.md's (3.1, 3.4); the
    /// cartridge-by-cartridge shotguns enter reload their own way
    /// (weapon-reloading.md 6). The fire points reload, showing and hiding
    /// bring up to date are shot-effects.md 3.2's, which [`ShotEffects`]
    /// brings up to date wherever they are needed, once a frame.
    // TODO(#142): `snd_draw`, `snd_holster` and the open pistol's
    // `snd_close` (S19).
    fn entry(&mut self, state: u8, holder: &mut Holder<'_>) {
        match state {
            IDLE => self.idle(holder),
            FIRE => self.fire_entry(),
            EMPTY => self.empty_entry(holder),
            RELOAD if self.cartridge_by_cartridge() => self.cartridge_entry(holder),
            RELOAD => {
                self.stop_firing();
                self.effects.push(FireEffect::Sound("snd_reload"));
                let key = self.reload_list(holder);
                self.play(key, true, true, holder);
                self.busy = true;
            }
            SHOWING => {
                if self.kind == WeaponKind::Pistol {
                    self.slide_open = holder.rounds < 1;
                }
                let key = self.show_list(holder);
                self.play(key, false, true, holder);
                self.busy = true;
            }
            HIDING => {
                self.stop_firing();
                let key = self.hide_list(holder);
                self.play(key, true, true, holder);
                self.busy = true;
            }
            HIDDEN => {
                self.stop_firing();
                self.report = None;
                self.busy = false;
                self.hud.hidden = true;
                // Made invisible with a holder: nothing drawn changes, as
                // a held object is not drawn on its own (object-visibility.md
                // 2.1) and its holder draws the item in its active slot
                // (character-items.md 8.5, weapon-attachment.md 5.1).
                // The holder told: the player's shot camera effect ends
                // (weapon-recoil.md 7).
                self.effects.push(FireEffect::Hidden);
            }
            // TODO(#1753, #1755): the entries of misfire (7) and the
            // grenade-mode switch (9) are WP-10's and WP-12's.
            _ => {}
        }
    }

    /// The knife's entries (section 6): showing and hiding do not set the
    /// busy flag; the attacks are knife.md 3.1's; hiding first stops the
    /// attack (the trigger cleared, the holder told, knife.md 3.3).
    fn knife_entry(&mut self, state: u8, holder: &mut Holder<'_>) {
        match state {
            IDLE => {
                self.play(("anim_idle", false), true, true, holder);
                self.busy = false;
            }
            SHOWING => self.play(("anim_draw", false), false, true, holder),
            HIDING => {
                self.stop_firing();
                self.play(("anim_hide", false), true, true, holder);
            }
            HIDDEN => {
                self.busy = false;
                self.hud.hidden = true;
                // Made invisible with a holder: as in the other kinds'.
            }
            FIRE | SECOND_FIRE => self.attack_entry(state, holder),
            _ => {}
        }
    }

    /// The end handler (4.6; the knife's, section 6) with the recorded
    /// state.
    fn end(&mut self, recorded: u8, holder: &mut Holder<'_>) {
        if self.kind == WeaponKind::Knife {
            match recorded {
                IDLE | SHOWING => self.request(IDLE),
                HIDING => self.request(HIDDEN),
                FIRE | SECOND_FIRE => self.attack_end(holder),
                // Reload, hidden, misfire and empty (knife.md 3.2; hidden
                // by the review's gap, #1735): nothing.
                _ => {}
            }
            return;
        }
        match recorded {
            IDLE => self.idle(holder),
            RELOAD => self.reload_end(holder),
            SHOWING => self.request(IDLE),
            HIDING => {
                if self.kind == WeaponKind::Pistol {
                    self.slide_open = false;
                }
                self.request(HIDDEN);
            }
            GRENADE_MODE_SWITCH if self.kind == WeaponKind::LauncherCapableRifle => {
                self.request(IDLE);
            }
            FIRE => self.fire_end(),
            _ => {}
        }
    }

    /// The idle entry (4.1): the busy flag cleared and the idle choice
    /// played, mixing, with no receiver.
    fn idle(&mut self, holder: &mut Holder<'_>) {
        self.busy = false;
        if let Some(key) = self.idle_choice(holder) {
            self.play(key, true, false, holder);
        }
    }

    /// Step 2 of 5.1: the sprint list, when the player sprints and it is
    /// not empty.
    fn sprint_list(&self, holder: &Holder<'_>) -> Option<ListKey> {
        let built = self
            .motions
            .as_ref()
            .is_some_and(|m| m.has("anim_idle_sprint"));
        (holder.sprint && built).then_some(("anim_idle_sprint", false))
    }

    /// The idle choice of 5.1.
    fn idle_magazine(&self, holder: &Holder<'_>) -> ListKey {
        if self.zoomed {
            return ("anim_idle_aim", false);
        }
        self.sprint_list(holder).unwrap_or(("anim_idle", false))
    }

    /// The idle choice by kind (section 5); `None` plays nothing.
    // TODO(#1755): a launcher-capable rifle with a grenade launcher plays
    // WP-12's lists (5.4); the lists without one stand in.
    fn idle_choice(&self, holder: &Holder<'_>) -> Option<ListKey> {
        match self.kind {
            WeaponKind::Pistol => Some(if self.slide_open {
                ("anim_empty", holder.in_vehicle)
            } else if holder.in_vehicle {
                let key = if self.zoomed {
                    "anim_idle_aim"
                } else {
                    "anim_idle"
                };
                (key, true)
            } else {
                self.idle_magazine(holder)
            }),
            WeaponKind::DoubleBarrel => {
                if !self.zoomed
                    && let Some(key) = self.sprint_list(holder)
                {
                    return Some(key);
                }
                let keys = if self.zoomed {
                    ["anim_idle_aim", "anim_zoomed_idle_1", "anim_zoomedidle_2"]
                } else {
                    ["anim_idle", "anim_idle_1", "anim_idle_2"]
                };
                keys.get(usize::from(holder.rounds)).map(|&k| (k, false))
            }
            _ => Some(self.idle_magazine(holder)),
        }
    }

    /// The show list (4.3; a pistol's by 5.2).
    // TODO(#1755): a launcher-capable rifle with a grenade launcher shows
    // with WP-12's list (5.4).
    fn show_list(&self, holder: &Holder<'_>) -> ListKey {
        match self.kind {
            WeaponKind::Pistol if self.slide_open => ("anim_draw_empty", holder.in_vehicle),
            WeaponKind::Pistol => ("anim_draw", holder.in_vehicle),
            _ => ("anim_draw", false),
        }
    }

    /// The hide list (4.4; a pistol's by 5.2: `anim_close` when open, its
    /// vehicle list in a vehicle; closed, `anim_holster` in a vehicle too).
    // TODO(#1755): with a grenade launcher, WP-12's list (5.4).
    fn hide_list(&self, holder: &Holder<'_>) -> ListKey {
        match self.kind {
            WeaponKind::Pistol if self.slide_open => ("anim_close", holder.in_vehicle),
            _ => ("anim_holster", false),
        }
    }

    /// The reload list (4.2; a pistol's by 5.2; the double-barrel's by
    /// weapon-reloading.md 4.1).
    // TODO(#1755): with a grenade launcher, WP-12's (5.4).
    fn reload_list(&mut self, holder: &mut Holder<'_>) -> ListKey {
        match self.kind {
            WeaponKind::Pistol if self.slide_open => ("anim_reload_empty", holder.in_vehicle),
            WeaponKind::Pistol => ("anim_reload", holder.in_vehicle),
            WeaponKind::DoubleBarrel => {
                let key = if self.one_barrel_reload(holder) {
                    "anim_reload_1"
                } else {
                    "anim_reload"
                };
                (key, false)
            }
            _ => ("anim_reload", false),
        }
    }

    /// **Playing** a motion from list `key` (3.2), `mixing` or not, the
    /// weapon the receiver or none: one of the list chosen by a draw, the
    /// current hand state recorded, the motion started on the first-person
    /// model, and the end report armed for its delay (none for delay 0).
    /// Without its lists loaded, or with the list not built, nothing.
    fn play(&mut self, key: ListKey, mixing: bool, receiver: bool, holder: &mut Holder<'_>) {
        let Some(motions) = self.motions.clone() else {
            return;
        };
        let Some(list) = motions.list(key).filter(|l| !l.is_empty()) else {
            return;
        };
        let d = (holder.draw)();
        let cycle = &list[d as usize % list.len()];
        self.hud.play(&cycle.name, mixing);
        self.played = Some(Played {
            motion: cycle.name.clone(),
            mixing,
        });
        let delay = cycle.delay();
        self.report = (delay > 0).then_some(EndReport {
            due: holder.now.wrapping_add(delay),
            receiver,
            state: self.state,
        });
    }
}

/// What a weapon's holder reads of item `item` (PS-7): the rounds in its
/// magazine, its ammunition type and whether it is in the silencer case
/// (weapon-firing.md 6.3); 0, 0 and no for an item without them.
fn magazine(item: &InventoryItem) -> (u16, u8, bool) {
    match &item.state {
        ItemState::Weapon(w) => {
            let attached = w.installed_addons & ADDON_SILENCER != 0;
            let silencer = item.config.silencer_status == 2 && attached;
            (w.ammo_in_magazine, w.ammo_type, silencer)
        }
        _ => (0, 0, false),
    }
}

/// The installed addons of an item in state `state` (PS-15), none for an
/// item without them.
pub fn addons_of(state: &ItemState) -> u8 {
    match state {
        ItemState::Weapon(w) => w.installed_addons,
        _ => 0,
    }
}

/// What the holder, the player, gives a weapon's call.
struct Call<'a> {
    now: u32,
    sprint: bool,
    frame: FireFrame,
    draw: &'a mut dyn FnMut() -> u32,
    rand: &'a mut dyn FnMut() -> u32,
}

/// Runs `f` on `item`'s weapon, if it is one, with its holder, the player,
/// and the holder's ammunition boxes `boxes`; the rounds and the
/// ammunition type the weapon leaves are written back.
fn with_holder(
    item: &mut InventoryItem,
    call: &mut Call<'_>,
    boxes: &mut [AmmoBox],
    f: impl FnOnce(&mut Weapon, &mut Holder<'_>),
) {
    let (rounds, ammo_type, silencer) = magazine(item);
    let addons = addons_of(&item.state);
    let Some(w) = &mut item.weapon else {
        return;
    };
    let mut holder = Holder {
        now: call.now,
        sprint: call.sprint,
        // TODO(#1057, #1762): the player in a vehicle (`use` 8).
        in_vehicle: false,
        rounds,
        draw: &mut *call.draw,
        rand: &mut *call.rand,
        condition: item.condition,
        frame: call.frame,
        ammo_type,
        silencer,
        weapon: item.id,
        boxes,
        addons,
    };
    f(w, &mut holder);
    let (rounds, ammo_type) = (holder.rounds, holder.ammo_type);
    if let ItemState::Weapon(state) = &mut item.state {
        state.ammo_in_magazine = rounds;
        state.ammo_type = ammo_type;
    }
}

/// Weapon `item` comes online (weapon-dispersion.md 1.3): its remembered
/// `k_disp` from its magazine.
pub fn came_online(item: &mut InventoryItem) {
    let (rounds, ammo_type, _) = magazine(item);
    if let Some(w) = &mut item.weapon {
        w.came_online(rounds, ammo_type);
    }
}

impl Inventory {
    /// Runs `f` on the items `ids` that are weapons, in turn, with the
    /// holder's ammunition boxes, which then take what the weapons left of
    /// them.
    fn with_weapons(
        &mut self,
        ids: &[u16],
        mut call: Call<'_>,
        mut f: impl FnMut(&mut Weapon, &mut Holder<'_>),
    ) {
        let mut boxes = self.ammo_boxes();
        for &id in ids {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                with_holder(item, &mut call, &mut boxes, &mut f);
            }
        }
        self.apply_boxes(boxes);
    }

    /// The client updates (3.2) of the player's weapons, every one in the
    /// inventory, at `time_global()` `now`, the player's sprint flag
    /// `sprint` and frame `frame`, drawing from the shared generator `draw`
    /// and the C runtime's `rand`.
    pub fn update_weapons(
        &mut self,
        now: u32,
        sprint: bool,
        frame: FireFrame,
        draw: &mut dyn FnMut() -> u32,
        rand: &mut dyn FnMut() -> u32,
    ) {
        let ids: Vec<u16> = (self.items.iter())
            .filter(|i| i.weapon.is_some())
            .map(|i| i.id)
            .collect();
        let call = Call {
            now,
            sprint,
            frame,
            draw,
            rand,
        };
        self.with_weapons(&ids, call, |w, h| w.update(h));
    }

    /// The player's sprint flag changed to `sprint` in a movement update
    /// (5.1): the item in the active slot is told.
    pub fn sprint_changed(
        &mut self,
        now: u32,
        sprint: bool,
        draw: &mut dyn FnMut() -> u32,
        rand: &mut dyn FnMut() -> u32,
    ) {
        let frame = FireFrame::default();
        self.with_weapon_in_hands(now, sprint, frame, draw, rand, |w, h| w.sprint_changed(h));
    }

    /// A weapon action of the player, offered to the item in the hands
    /// (`AS` 4.1; weapon-firing.md 2.2, 5.2; weapon-reloading.md 3.1, 5;
    /// weapon-zoom.md 2): whether a weapon took it.
    pub fn weapon_action(
        &mut self,
        action: WeaponAction,
        now: u32,
        sprint: bool,
        frame: FireFrame,
        draw: &mut dyn FnMut() -> u32,
        rand: &mut dyn FnMut() -> u32,
    ) -> bool {
        let mut taken = false;
        self.with_weapon_in_hands(now, sprint, frame, draw, rand, |w, h| {
            taken = w.action(action, h);
        });
        taken
    }

    /// What the player's weapons' zooming handed on since last taken,
    /// weapon by weapon in inventory order (weapon-zoom.md 4).
    pub fn take_zoom_events(&mut self) -> Vec<ZoomEvent> {
        (self.items.iter_mut())
            .filter_map(|i| i.weapon.as_mut())
            .flat_map(Weapon::take_zoom_events)
            .collect()
    }

    /// The dispersion θ of the weapon in the hands with the player's frame
    /// `frame` (weapon-dispersion.md 1, 3), which updates its remembered
    /// `k_disp`; `None` when the active slot holds no weapon.
    pub fn dispersion_in_hands(&mut self, frame: FireFrame) -> Option<f32> {
        let mut theta = None;
        // The dispersion draws nothing.
        let (mut draw, mut rand) = (|| 0, || 0);
        self.with_weapon_in_hands(0, false, frame, &mut draw, &mut rand, |w, h| {
            theta = Some(w.dispersion(h));
        });
        theta
    }

    fn with_weapon_in_hands(
        &mut self,
        now: u32,
        sprint: bool,
        frame: FireFrame,
        draw: &mut dyn FnMut() -> u32,
        rand: &mut dyn FnMut() -> u32,
        f: impl FnOnce(&mut Weapon, &mut Holder<'_>),
    ) {
        let Some(id) = self.in_hands() else {
            return;
        };
        let call = Call {
            now,
            sprint,
            frame,
            draw,
            rand,
        };
        let mut f = Some(f);
        self.with_weapons(&[id], call, |w, h| {
            if let Some(f) = f.take() {
                f(w, h);
            }
        });
    }

    /// What the player's weapons' firing and reloading handed on since
    /// last taken: those of the weapons that left the inventory first, in
    /// the order they left, then weapon by weapon in inventory order.
    pub fn take_fire_effects(&mut self) -> Vec<FireEffect> {
        let mut effects = std::mem::take(&mut self.released_fire_effects);
        effects.extend(
            (self.items.iter_mut())
                .filter_map(|i| i.weapon.as_mut())
                .flat_map(Weapon::take_fire_effects),
        );
        effects
    }

    /// The boxes the player's weapons' returned rounds make since last
    /// taken, section and rounds, weapon by weapon in inventory order
    /// (weapon-reloading.md 4.3): the game's object creation makes them.
    pub fn take_boxes_made(&mut self) -> Vec<(String, u16)> {
        (self.items.iter_mut())
            .filter_map(|i| i.weapon.as_mut())
            .flat_map(|w| std::mem::take(&mut w.boxes_made))
            .collect()
    }

    /// The weapon in the hands, if the item in the active slot is one.
    pub fn weapon_in_hands(&self) -> Option<&Weapon> {
        self.item(self.in_hands()?)?.weapon.as_ref()
    }

    /// [`Inventory::weapon_in_hands`] with its installed addons.
    pub fn weapon_in_hands_with_addons(&self) -> Option<(&Weapon, u8)> {
        let item = self.item(self.in_hands()?)?;
        Some((item.weapon.as_ref()?, addons_of(&item.state)))
    }

    /// The player's scheduled update (shot-effects.md 3.1;
    /// hud-first-person-model.md 2): the first-person flag of the item in
    /// the active slot, when a hud item, set to whether the player is in
    /// first-person view.
    pub fn set_first_person(&mut self, on: bool) {
        let Some(id) = self.in_hands() else { return };
        let Some(item) = self.items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        if let Some(w) = item.weapon.as_mut() {
            w.shot_effects.first_person = on;
        }
        if let Some(hud) = item.hud_mut() {
            hud.first_person = on;
        }
    }
}

#[cfg(test)]
mod tests;
