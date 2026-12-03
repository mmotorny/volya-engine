// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The player's controls in a level: every input path mapped onto the
//! movement and look actions of docs/behavior/player-movement.md section 2,
//! making a [`movement::Request`] each frame.
//!
//! **Keyboard and mouse** follow the game: the effective bindings of
//! `config\default_controls.ltx` with the user settings applied on top
//! ([`Bindings::read`], section 2.1), and mouse look from relative motion
//! (pointer lock on the web), one count per screen unit (our choice).
//!
//! **Touch is our design** (the original has neither gamepad nor touch,
//! section 2.1); **the gamepad follows the console release's default
//! layout** on foot (docs/behavior/gamepad-layout.md section 2; Xbox names,
//! the browser's Standard gamepad mapping). Both are mapped onto the same
//! actions:
//!
//! | Action | Gamepad | Touch |
//! |---|---|---|
//! | move | left stick | the move stick (left half) |
//! | walk instead of run | the stick pushed less than [`RUN_DEFLECTION`], kept after it is released | the same |
//! | look | right stick, at `rot_speed` at full deflection (8.2) | a drag on the right half, or one begun on Jump or Crouch, as mouse counts (8.1) through [`look_gain`] |
//! | jump | A (south) | Jump |
//! | crouch | B (east), as `crouch_toggle` | Crouch, as `crouch_toggle` |
//! | low crouch | B held [`CROUCH_LOW_HOLD`]: crouched, the left stick's latch walking | Crouch swiped down |
//! | sprint | LS click, as `sprint_toggle` | the stick pushed forward past its rim, kept by the sprint lock ([`SprintLock`]) |
//! | `use` | X (west) | Use, above Jump while an object under the crosshair has a hint (#874) |
//! | open the menu | Menu, as the key bound to `quit` | Menu |
//! | open the inventory screen | Y (north) | Inventory, at the top right |
//! | `torch` (docs/behavior/torch.md 8) | RS click | Torch, at the top right beside Inventory (#363) |
//! | `night_vision` (15.3) | LB held + RS click (our design: the layout's context for it is unestablished) | Night vision, beside Torch, shown while it can act (#363) |
//! | open and close the PDA as `active_jobs` (docs/behavior/pda-window.md 4.1) | View; in the window, B or Menu closes it as the key bound to `quit` | PDA, at the top right beside Inventory, shown over the open window too (#730) |
//! | `wpn_1` … `wpn_6` (active-slot.md 4) | the weapon wheel ([`crate::weapon_wheel`]): LB held, the right stick points at a slot's sector, releasing LB presses its key | a row of slot buttons 1 … 6 under the top right buttons, each shown while its slot holds an item and lit while it is the active slot |
//! | `use_bandage`, `use_medkit` (active-slot.md 9) | d-pad left, right | Medkit and Bandage, left of Night vision, each shown while one can be used |
//! | `wpn_fire` (docs/behavior/weapon-firing.md 2.2) | RT, held past half its travel | Fire, above Crouch, shown while the weapon in the hands fires; held while touched, a drag from it looks |
//! | `wpn_firemode_prev`, `wpn_firemode_next` (weapon-firing.md 5.2) | none yet (#1829) | Fire mode, above Use, as `wpn_firemode_next`, shown for a weapon with fire modes |
//! | `wpn_reload` (docs/behavior/weapon-reloading.md 3.1) | right shoulder (gamepad-layout.md 2) | Reload, left of Fire mode, shown for a weapon with a magazine |
//! | `wpn_next` (weapon-reloading.md 5) | none yet (#1829) | Ammo type, left of Reload, shown for a weapon of more than one ammunition type |
//! | `wpn_fire` with a grenade or the bolt in the hands (docs/behavior/throwing-hands.md 5.1: thrown at once) | right trigger | Fire, shown while a grenade or the bolt is in the hands |
//! | `wpn_zoom` (throwing-hands.md 5.1: held, a throw whose force grows) | left trigger (Aim), held past half its travel | Throw, left of Fire, held while touched, shown while a grenade or the bolt is in the hands |
//! | `wpn_zoom` with a weapon in the hands (docs/behavior/weapon-zoom.md 2: zoomed while held) | left trigger (Aim), held past half its travel | Aim, in Throw's place, held while touched, shown while the weapon in the hands zooms |
//! | `wpn_fire` and `wpn_zoom` with the knife in the hands (docs/behavior/knife.md 2: its first and second attacks, each on a press) | right and left trigger, as above | Fire, and Second attack in Throw's place, held while touched, shown while the knife is in the hands |
//! | `wpn_zoom_inc`, `wpn_zoom_dec` (weapon-zoom.md 2, 3.2; the mouse wheel, active-slot.md 5.2) | none yet (#1829) | Zoom in and Zoom out, in Fire mode's and Reload's places, as a press, shown while the binoculars are zoomed |
//! | `wpn_next` with a grenade in the hands (the grenade type) | none yet (#1829) | Grenade type, in Ammo type's place, shown while a grenade is in the hands and the backpack holds one of another section |
//!
//! The layout's other on-foot buttons do nothing yet: X reloads too, but
//! which of X's reload and action acts when is unestablished
//! (TODO(#1829)), so it stays `use`; the d-pad's up and down do nothing in
//! it. While the weapon wheel is open the right
//! stick points at its sectors and does not look.
//!
//! Climbing ladders (docs/behavior/climbing.md) has no control of its own
//! on any path: forward climbs up, back or looking down past 20° climbs
//! down, sideways lets go (on a leaning ladder a stick's diagonal sector
//! too, as W with A does on the keys), and jump jumps off, all through the
//! actions above.
//!
//! While a screen that takes the mouse is open over the running level (the
//! inventory screen, docs/behavior/inventory-screen.md section 1.3, or the
//! PDA window, docs/behavior/pda-window.md section 6), only
//! the keyboard's keys reach the character, but those the screen uses
//! ([`Controls::keys_only`]).
//!
//! Sticks give the spec's digital directions: eight sectors of 45°
//! ([`stick_directions`]). Crouch is a toggle on the gamepad and on touch,
//! since holding it while moving and looking would need a third thumb. The
//! walk or run choice is latched (our design), so the low crouch (a crouch
//! while walking, 4.2) can be entered and held without a thumb on
//! anything: a push whose peak deflection stays below [`RUN_DEFLECTION`]
//! (walking) or reaches it (running), kept once released, or Crouch swiped
//! down (walking). Nothing latches until set, and any keyboard movement
//! key clears both latches, so the keyboard's `accel` works as bound.
//!
//! The touch controls sprint as mobile shooters do (our design):
//! the stick pushed forward past its rim requests the sprint, and let go on
//! the lock target above it keeps running forward and sprinting hands-free
//! ([`SprintLock`]). The movement layer's rules still decide: whenever they
//! cancel the request (4.3: stopping, crouching, walking, firing), the lock
//! ends. Unlike the keys and the gamepad, whose `sprint_toggle` works in any
//! direction (the spec then sprints only forward), the touch stick requests
//! the sprint only when pushed within 45° of forward ([`SPRINT_CONE`]), or
//! of its lock target where a thumb landing high moved the target aside.

use std::collections::HashMap;

use crate::core::input::{
    Action, Control, GamepadAxis, GamepadButton, Input, Key, MouseButton, TouchButton,
};
use crate::core::movement::{PlayerState, Request, Settings};
use crate::core::weapons::WeaponAction;
use crate::weapon_wheel::{SECTORS, WeaponWheel};
use volya_engine_formats::cp1251;

/// A press of docs/behavior/active-slot.md's actions (1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotAction {
    /// `wpn_<n>`, `n` 1 … 6.
    Key(u8),
    Next,
    Prev,
    Bandage,
    Medkit,
}

/// The actions of section 2.2 this engine acts on, the inventory screen's
/// (`inventory`, `drop`; docs/behavior/inventory-screen.md 6.1) and the
/// torch's (`torch`, `night_vision`; docs/behavior/torch.md 8, 15.3) and
/// the PDA window's (`active_jobs`, `map`, `contacts`;
/// docs/behavior/pda-window.md 4.1), and the active slot's and quick use's
/// (`wpn_1` … `wpn_6`, `next_slot`, `prev_slot`, `use_bandage`,
/// `use_medkit`; docs/behavior/active-slot.md 1), and the weapons'
/// (`wpn_fire`, `wpn_firemode_prev`, `wpn_firemode_next`;
/// docs/behavior/weapon-firing.md 2.2, 5.2; `wpn_zoom`, `wpn_next`;
/// docs/behavior/throwing-hands.md 5.1, active-slot.md 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MoveAction {
    Forward,
    Back,
    LStrafe,
    RStrafe,
    Accel,
    Crouch,
    CrouchToggle,
    SprintToggle,
    Jump,
    Left,
    Right,
    Up,
    Down,
    WpnFire,
    Inventory,
    Drop,
    Torch,
    NightVision,
    ActiveJobs,
    Map,
    Contacts,
    Use,
    Wpn1,
    Wpn2,
    Wpn3,
    Wpn4,
    Wpn5,
    Wpn6,
    NextSlot,
    PrevSlot,
    UseBandage,
    UseMedkit,
    WpnFiremodePrev,
    WpnFiremodeNext,
    WpnReload,
    WpnZoom,
    WpnNext,
    WpnZoomInc,
    WpnZoomDec,
}

impl MoveAction {
    pub const ALL: [MoveAction; 39] = [
        MoveAction::Forward,
        MoveAction::Back,
        MoveAction::LStrafe,
        MoveAction::RStrafe,
        MoveAction::Accel,
        MoveAction::Crouch,
        MoveAction::CrouchToggle,
        MoveAction::SprintToggle,
        MoveAction::Jump,
        MoveAction::Left,
        MoveAction::Right,
        MoveAction::Up,
        MoveAction::Down,
        MoveAction::WpnFire,
        MoveAction::Inventory,
        MoveAction::Drop,
        MoveAction::Torch,
        MoveAction::NightVision,
        MoveAction::ActiveJobs,
        MoveAction::Map,
        MoveAction::Contacts,
        MoveAction::Use,
        MoveAction::Wpn1,
        MoveAction::Wpn2,
        MoveAction::Wpn3,
        MoveAction::Wpn4,
        MoveAction::Wpn5,
        MoveAction::Wpn6,
        MoveAction::NextSlot,
        MoveAction::PrevSlot,
        MoveAction::UseBandage,
        MoveAction::UseMedkit,
        MoveAction::WpnFiremodePrev,
        MoveAction::WpnFiremodeNext,
        MoveAction::WpnReload,
        MoveAction::WpnZoom,
        MoveAction::WpnNext,
        MoveAction::WpnZoomInc,
        MoveAction::WpnZoomDec,
    ];

    /// The action's name in `bind` lines.
    pub fn name(self) -> &'static str {
        match self {
            MoveAction::Forward => "forward",
            MoveAction::Back => "back",
            MoveAction::LStrafe => "lstrafe",
            MoveAction::RStrafe => "rstrafe",
            MoveAction::Accel => "accel",
            MoveAction::Crouch => "crouch",
            MoveAction::CrouchToggle => "crouch_toggle",
            MoveAction::SprintToggle => "sprint_toggle",
            MoveAction::Jump => "jump",
            MoveAction::Left => "left",
            MoveAction::Right => "right",
            MoveAction::Up => "up",
            MoveAction::Down => "down",
            MoveAction::WpnFire => "wpn_fire",
            MoveAction::Inventory => "inventory",
            MoveAction::Drop => "drop",
            MoveAction::Torch => "torch",
            MoveAction::NightVision => "night_vision",
            MoveAction::ActiveJobs => "active_jobs",
            MoveAction::Map => "map",
            MoveAction::Contacts => "contacts",
            MoveAction::Use => "use",
            MoveAction::Wpn1 => "wpn_1",
            MoveAction::Wpn2 => "wpn_2",
            MoveAction::Wpn3 => "wpn_3",
            MoveAction::Wpn4 => "wpn_4",
            MoveAction::Wpn5 => "wpn_5",
            MoveAction::Wpn6 => "wpn_6",
            MoveAction::NextSlot => "next_slot",
            MoveAction::PrevSlot => "prev_slot",
            MoveAction::UseBandage => "use_bandage",
            MoveAction::UseMedkit => "use_medkit",
            MoveAction::WpnFiremodePrev => "wpn_firemode_prev",
            MoveAction::WpnFiremodeNext => "wpn_firemode_next",
            MoveAction::WpnReload => "wpn_reload",
            MoveAction::WpnZoom => "wpn_zoom",
            MoveAction::WpnNext => "wpn_next",
            MoveAction::WpnZoomInc => "wpn_zoom_inc",
            MoveAction::WpnZoomDec => "wpn_zoom_dec",
        }
    }
}

/// The control a key name of `bind` lines names (options-screens.md
/// section 11.2, case-insensitive), `None` for keys this engine does not
/// receive.
pub fn control_named(name: &str) -> Option<Control> {
    MouseButton::from_key_name(name)
        .map(Control::Mouse)
        .or_else(|| Key::from_dik_name(name).map(Control::Key))
}

/// The effective bindings: each action's primary (`bind`) and secondary
/// (`bind_sec`) control.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bindings {
    bound: HashMap<MoveAction, [Option<Control>; 2]>,
}

impl Bindings {
    /// The bindings of the console lines of `files` in order (section
    /// 2.1): `unbindall` removes every binding made so far, `bind` and
    /// `bind_sec` set an action's primary and secondary key. A key this
    /// engine does not receive leaves the slot empty. Binding a key to one
    /// action does not unbind it from another here: the files read are the
    /// console's saved bindings ([`crate::core::console::Console::save`]),
    /// which applied that rule already.
    pub fn read(files: &[&[u8]]) -> Self {
        let mut b = Self::default();
        for file in files {
            for line in cp1251::decode(file).lines() {
                let words: Vec<&str> = line.split_whitespace().collect();
                let slot = match words.first() {
                    Some(&"unbindall") => {
                        b.bound.clear();
                        continue;
                    }
                    Some(&"bind") => 0,
                    Some(&"bind_sec") => 1,
                    _ => continue,
                };
                let (Some(name), Some(key)) = (words.get(1), words.get(2)) else {
                    continue;
                };
                let Some(action) = MoveAction::ALL.into_iter().find(|a| a.name() == *name) else {
                    continue;
                };
                let control = control_named(key);
                b.bound.entry(action).or_default()[slot] = control;
            }
        }
        b
    }

    /// The controls bound to `action`.
    pub fn controls(&self, action: MoveAction) -> impl Iterator<Item = Control> + '_ {
        self.bound
            .get(&action)
            .into_iter()
            .flat_map(|slots| slots.iter().flatten().copied())
    }
}

/// Stick deflection ignored around the centre (our choice).
pub const DEAD_ZONE: f32 = 0.2;
/// Below this deflection a stick walks, beyond it runs (our choice).
pub const RUN_DEFLECTION: f32 = 0.6;
/// Seconds B is held before it is the low crouch (gamepad-layout.md 2,
/// "held: crouch low"; the time is our value, the d-pad's repeat delay).
pub const CROUCH_LOW_HOLD: f32 = 0.4;
/// A stick direction counts once its component is this share of the
/// deflection: sin 22.5°, so the eight directions share the circle.
pub const SECTOR: f32 = 0.382_683_43;

/// Forward, back, left, right and whether to run, from a stick at `[x, y]`
/// (+x right, +y down); `None` inside the dead zone.
pub fn stick_directions([x, y]: [f32; 2]) -> Option<([bool; 4], bool)> {
    let len = x.hypot(y);
    if len < DEAD_ZONE {
        return None;
    }
    let t = SECTOR * len;
    Some(([-y > t, y > t, -x > t, x > t], len >= RUN_DEFLECTION))
}

/// The touch stick is past its rim at this reach (stick radii), pushed
/// toward the lock target (our choice: clearly beyond the full deflection,
/// so a full push alone runs).
pub const SPRINT_RIM: f32 = 1.3;
/// Back below this reach, it is within the rim again (our choice: a little
/// hysteresis, so a thumb resting on the rim doesn't flicker).
pub const SPRINT_RIM_EXIT: f32 = 1.15;
/// Past the rim counts within 45° of the lock target's direction (our
/// choice): the cosine of that angle.
pub const SPRINT_CONE: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// How far straight ahead of the stick's centre the sprint lock target is
/// centred, in stick radii (our choice: above the rim, within a thumb's
/// reach).
pub const LOCK_REACH: f32 = 2.1;
/// The lock target's radius, in stick radii (our choice: 31 CSS pixels at
/// the page's 56-pixel stick radius, a 62-pixel target).
pub const LOCK_RADIUS: f32 = 0.55;
/// The closest the lock target comes: all of it past the rim.
pub const LOCK_MIN_REACH: f32 = SPRINT_RIM + LOCK_RADIUS;

/// The lock target's centre relative to the stick's (stick radii, +y
/// down) for the page's `centre` ([`Input::touch_lock_target`]): straight
/// ahead at [`LOCK_REACH`] by default. Where that wouldn't fit on the
/// screen (a thumb landing high), the page draws it closer, down to
/// [`LOCK_MIN_REACH`], or turned toward the side (our choice); its
/// distance is kept within those, and nonsense gives the default.
pub fn lock_target(centre: Option<[f32; 2]>) -> [f32; 2] {
    let default = [0.0, -LOCK_REACH];
    let Some([x, y]) = centre else {
        return default;
    };
    let len = x.hypot(y);
    if !len.is_finite() || len < 1e-3 {
        return default;
    }
    let scale = len.clamp(LOCK_MIN_REACH, LOCK_REACH) / len;
    [x * scale, y * scale]
}

/// The sprint lock of the touch stick (our design, after mobile shooters):
///
/// - pushed past the rim ([`SPRINT_RIM`]) toward the lock target (within
///   [`SPRINT_CONE`] of its direction: straight ahead unless the target
///   had to move aside), the stick requests the sprint;
/// - back within the rim ([`SPRINT_RIM_EXIT`]) or turned aside while held,
///   it ends the sprint it requested;
/// - let go on the lock target ([`lock_target`], [`LOCK_RADIUS`]) while
///   sprinting, it locks: the stick reads full forward with nobody on it;
/// - let go elsewhere, or its touch cancelled, it ends the sprint it
///   requested;
/// - a touch on the stick, or everything released (focus lost), ends the
///   lock and its sprint;
/// - whenever the movement layer cancels the sprint request, the lock ends
///   and a held push past the rim requests nothing more until it returns
///   within the rim (the spec asks for a fresh request, 4.3).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SprintLock {
    phase: LockPhase,
    /// The stick's latest value, across frames.
    last: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LockPhase {
    #[default]
    Free,
    /// Held past the rim; `sprinting` until the movement layer cancels the
    /// request this push made.
    Past {
        sprinting: bool,
    },
    Locked,
}

impl SprintLock {
    /// Whether the lock holds the stick forward.
    pub fn locked(&self) -> bool {
        self.phase == LockPhase::Locked
    }

    /// Whether the stick is held past the rim.
    pub fn past(&self) -> bool {
        matches!(self.phase, LockPhase::Past { .. })
    }

    /// Lets the stick go from the lock at once, leaving the sprint request
    /// to the movement layer (a crouch about to cancel it).
    pub fn unlock(&mut self) {
        if self.locked() {
            self.phase = LockPhase::Free;
        }
    }

    /// One frame: the stick's `values` this frame in order
    /// ([`Input::touch_stick_values`]; `None` a cancelled touch), whether
    /// everything was `released` since ([`Input::sticks_released`]),
    /// whether the sprint is `requested` after the previous frame, and the
    /// lock target's `centre` ([`lock_target`]). Returns whether to press
    /// `sprint_toggle`.
    pub fn frame(
        &mut self,
        values: &[Option<[f32; 2]>],
        released: bool,
        requested: bool,
        centre: [f32; 2],
    ) -> bool {
        // The movement layer cancelled the request (made by the previous
        // frame at the latest).
        if !requested {
            match self.phase {
                LockPhase::Past { sprinting: true } => {
                    self.phase = LockPhase::Past { sprinting: false }
                }
                LockPhase::Locked => self.phase = LockPhase::Free,
                _ => {}
            }
        }
        let reach = centre[0].hypot(centre[1]);
        let toward = [centre[0] / reach, centre[1] / reach];
        let mut ended = false;
        let mut end = |phase: &mut LockPhase| {
            if matches!(
                *phase,
                LockPhase::Past { sprinting: true } | LockPhase::Locked
            ) {
                ended = true;
            }
            *phase = LockPhase::Free;
        };
        for &value in values {
            let Some(v) = value else {
                // Cancelled: no lock, whatever the last value was.
                self.last = [0.0; 2];
                end(&mut self.phase);
                continue;
            };
            let len = v[0].hypot(v[1]);
            let ahead = v[0] * toward[0] + v[1] * toward[1] >= SPRINT_CONE * len;
            let let_go = v == [0.0; 2] && self.last != [0.0; 2];
            match self.phase {
                // Touched again.
                LockPhase::Locked => end(&mut self.phase),
                LockPhase::Past { sprinting } if let_go => {
                    let d = [self.last[0] - centre[0], self.last[1] - centre[1]];
                    if sprinting && d[0].hypot(d[1]) <= LOCK_RADIUS {
                        self.phase = LockPhase::Locked;
                    } else {
                        end(&mut self.phase);
                    }
                }
                LockPhase::Past { .. } if len < SPRINT_RIM_EXIT || !ahead => end(&mut self.phase),
                _ => {}
            }
            if self.phase == LockPhase::Free && len >= SPRINT_RIM && ahead {
                self.phase = LockPhase::Past { sprinting: true };
            }
            self.last = v;
        }
        if released {
            self.last = [0.0; 2];
            end(&mut self.phase);
        }
        let want = match self.phase {
            LockPhase::Past { sprinting: true } | LockPhase::Locked => Some(true),
            _ if ended => Some(false),
            _ => None,
        };
        want.is_some_and(|w| w != requested)
    }
}

/// The mouse counts a touch look drag turns per CSS pixel up to
/// [`LOOK_PRECISE_SPEED`] (#747: a slow drag across the
/// look half, about 400 px, turns about 180° at the default `mouse_sens`).
pub const LOOK_BASE_GAIN: f32 = 3.25;
/// Up to this speed of a touch look drag (CSS pixels per second) it turns
/// [`LOOK_BASE_GAIN`] counts a pixel (our choice: slow aiming).
pub const LOOK_PRECISE_SPEED: f32 = 300.0;
/// From this speed on a drag turns [`LOOK_MAX_GAIN`] counts a pixel (our
/// choice: a quick flick across the look half, about 2,500 px/s, passes it).
pub const LOOK_FAST_SPEED: f32 = 2000.0;
/// The counts a fast drag turns per CSS pixel (#747:
/// the original's 1,000-DPI mouse at the default `mouse_sens`, about
/// 137.5° per inch of thumb travel at about 153 CSS px an inch).
pub const LOOK_MAX_GAIN: f32 = 6.5;

/// The touch look's acceleration (our design, as mobile shooters do): a
/// drag at `speed` CSS pixels per second gives this many mouse counts per
/// pixel: [`LOOK_BASE_GAIN`] up to [`LOOK_PRECISE_SPEED`], rising linearly to
/// [`LOOK_MAX_GAIN`] at [`LOOK_FAST_SPEED`], level beyond. The counts then
/// turn by `mouse_sens` and `mouse_invert` as any mouse's do (8.1). The
/// speed is the page's, smoothed over its drag's own event times
/// ([`Input::touch_look_moves`]), so how the events fall into frames
/// doesn't change the gain.
pub fn look_gain(speed: f32) -> f32 {
    let t = (speed - LOOK_PRECISE_SPEED) / (LOOK_FAST_SPEED - LOOK_PRECISE_SPEED);
    if t.is_nan() {
        return LOOK_BASE_GAIN;
    }
    LOOK_BASE_GAIN + t.clamp(0.0, 1.0) * (LOOK_MAX_GAIN - LOOK_BASE_GAIN)
}

/// The player's controls.
#[derive(Clone, Debug)]
pub struct Controls {
    pub bindings: Bindings,
    pub settings: Settings,
    /// The latched walk (`true`) or run choice of the gamepad's left stick
    /// and of the touch stick (and the low crouch), `None` until set (see
    /// the module docs).
    pub walk: [Option<bool>; 2],
    /// Each stick's peak deflection in the current push, 0 when released.
    peak: [f32; 2],
    pub sprint_lock: SprintLock,
    /// Seconds the gamepad's B has been held since its press, until it
    /// reaches [`CROUCH_LOW_HOLD`] or is released.
    crouch_hold: Option<f32>,
    /// The gamepad's weapon wheel.
    pub wheel: WeaponWheel,
    /// The slot key the wheel chose this frame ([`Controls::wheel_frame`]).
    wheel_choice: Option<u8>,
    /// While a screen over the level takes the mouse (the inventory
    /// screen): only keyboard keys reach the character, not these (the keys
    /// the screen uses); mouse, wheel, gamepad and touch do not
    /// (inventory-screen.md 1.3; the gamepad and touch part is our design,
    /// since the screen takes them).
    pub keys_only: Option<Vec<Control>>,
    /// The gamepad's right trigger held past [`TRIGGER_PRESS`].
    pad_fire: bool,
    /// The gamepad's left trigger held past [`TRIGGER_PRESS`].
    pad_zoom: bool,
}

/// The gamepad's triggers count as pressed from this travel (our value:
/// half way).
pub const TRIGGER_PRESS: f32 = 0.5;

/// The release of a trigger's press action.
fn release_of(press: WeaponAction) -> WeaponAction {
    match press {
        WeaponAction::ZoomPress => WeaponAction::ZoomRelease,
        _ => WeaponAction::FireRelease,
    }
}

impl Controls {
    pub fn new(bindings: Bindings, settings: Settings) -> Self {
        Self {
            bindings,
            settings,
            walk: [None; 2],
            peak: [0.0; 2],
            sprint_lock: SprintLock::default(),
            crouch_hold: None,
            wheel: WeaponWheel::default(),
            wheel_choice: None,
            keys_only: None,
            pad_fire: false,
            pad_zoom: false,
        }
    }

    /// The weapon actions this frame (docs/behavior/weapon-firing.md 2.2,
    /// 5.2; weapon-reloading.md 3.1, 5; throwing-hands.md 5.1;
    /// active-slot.md 7), in order: the keys and mouse buttons bound to
    /// `wpn_fire`, `wpn_firemode_prev`, `wpn_firemode_next`, `wpn_reload`,
    /// `wpn_zoom` and `wpn_next`, the gamepad's right trigger (`wpn_fire`),
    /// left trigger (`wpn_zoom`, the layout's Aim) and right shoulder
    /// (`wpn_reload`, gamepad-layout.md 2), and the touch Fire, Fire mode
    /// (`wpn_firemode_next`), Reload, Ammo type (`wpn_next`), Throw
    /// (`wpn_zoom`) and Grenade type (`wpn_next`) buttons. While a screen
    /// takes the mouse, only presses of keys it does not use; releases of
    /// `wpn_fire` and `wpn_zoom` always (TODO(#1831): whether a release
    /// reaches the player with a window open).
    // TODO(#1829): the gamepad's fire-mode and `wpn_next` bindings
    // (unestablished contexts).
    pub fn fire_actions(&mut self, input: &Input) -> Vec<WeaponAction> {
        let only = self.keys_only.as_ref();
        let keys_only = only.is_some();
        let mut actions = Vec::new();
        for &(c, pressed) in input.device_changes() {
            let reaches =
                !only.is_some_and(|kept| !matches!(c, Control::Key(_)) || kept.contains(&c));
            for a in MoveAction::ALL {
                if !self.bindings.controls(a).any(|b| b == c) {
                    continue;
                }
                let action = match (a, pressed) {
                    (MoveAction::WpnFire, true) if reaches => WeaponAction::FirePress,
                    (MoveAction::WpnFire, false) => WeaponAction::FireRelease,
                    (MoveAction::WpnFiremodePrev, true) if reaches => WeaponAction::FiremodePrev,
                    (MoveAction::WpnFiremodeNext, true) if reaches => WeaponAction::FiremodeNext,
                    (MoveAction::WpnReload, true) if reaches => WeaponAction::Reload,
                    (MoveAction::WpnZoom, true) if reaches => WeaponAction::ZoomPress,
                    (MoveAction::WpnZoom, false) => WeaponAction::ZoomRelease,
                    (MoveAction::WpnNext, true) if reaches => WeaponAction::NextPress,
                    // weapon-zoom.md 2: press and release alike.
                    (MoveAction::WpnZoomInc, _) if reaches || !pressed => WeaponAction::ZoomInc,
                    (MoveAction::WpnZoomDec, _) if reaches || !pressed => WeaponAction::ZoomDec,
                    _ => continue,
                };
                actions.push(action);
            }
        }
        let triggers = [
            (
                GamepadAxis::RightTrigger,
                &mut self.pad_fire,
                WeaponAction::FirePress,
            ),
            (
                GamepadAxis::LeftTrigger,
                &mut self.pad_zoom,
                WeaponAction::ZoomPress,
            ),
        ];
        for (axis, was, press) in triggers {
            let held = input.axis(axis) >= TRIGGER_PRESS;
            if held != *was {
                *was = held;
                if !held {
                    actions.push(release_of(press));
                } else if !keys_only {
                    actions.push(press);
                }
            }
        }
        if !keys_only
            && input
                .pad_changes()
                .contains(&(GamepadButton::RightShoulder, true))
        {
            actions.push(WeaponAction::Reload);
        }
        for a in input.actions() {
            let action = match a {
                Action::Press {
                    control: Control::Touch(TouchButton::Fire),
                    ..
                } if !keys_only => WeaponAction::FirePress,
                Action::Release {
                    control: Control::Touch(TouchButton::Fire),
                } => WeaponAction::FireRelease,
                Action::Press {
                    control: Control::Touch(TouchButton::FireMode),
                    ..
                } if !keys_only => WeaponAction::FiremodeNext,
                Action::Press {
                    control: Control::Touch(TouchButton::Reload),
                    ..
                } if !keys_only => WeaponAction::Reload,
                Action::Press {
                    control: Control::Touch(TouchButton::AmmoType),
                    ..
                } if !keys_only => WeaponAction::NextPress,
                Action::Press {
                    control: Control::Touch(TouchButton::Throw),
                    ..
                } if !keys_only => WeaponAction::ZoomPress,
                Action::Release {
                    control: Control::Touch(TouchButton::Throw),
                } => WeaponAction::ZoomRelease,
                Action::Press {
                    control: Control::Touch(TouchButton::Aim),
                    ..
                } if !keys_only => WeaponAction::ZoomPress,
                Action::Release {
                    control: Control::Touch(TouchButton::Aim),
                } => WeaponAction::ZoomRelease,
                Action::Press {
                    control: Control::Touch(TouchButton::SecondAttack),
                    ..
                } if !keys_only => WeaponAction::ZoomPress,
                Action::Release {
                    control: Control::Touch(TouchButton::SecondAttack),
                } => WeaponAction::ZoomRelease,
                Action::Press {
                    control: Control::Touch(TouchButton::ZoomIn),
                    ..
                } if !keys_only => WeaponAction::ZoomInc,
                Action::Press {
                    control: Control::Touch(TouchButton::ZoomOut),
                    ..
                } if !keys_only => WeaponAction::ZoomDec,
                Action::Press {
                    control: Control::Touch(TouchButton::GrenadeType),
                    ..
                } if !keys_only => WeaponAction::NextPress,
                _ => continue,
            };
            actions.push(action);
        }
        actions
    }

    /// The keys bound to `action`.
    pub fn keys(&self, action: MoveAction) -> Vec<Key> {
        self.bindings
            .controls(action)
            .filter_map(|c| match c {
                Control::Key(k) => Some(k),
                _ => None,
            })
            .collect()
    }

    /// Whether the player asked for the inventory screen this frame: a
    /// press of a keyboard key bound to `inventory` (inventory-screen.md
    /// 1.1), the touch Inventory button or a gamepad's north button (our
    /// design).
    pub fn inventory_pressed(&self, input: &Input) -> bool {
        let key = input.device_changes().iter().any(|&(c, pressed)| {
            pressed
                && matches!(c, Control::Key(_))
                && self
                    .bindings
                    .controls(MoveAction::Inventory)
                    .any(|b| b == c)
        });
        let touch = input.actions().iter().any(|a| {
            matches!(
                a,
                Action::Press {
                    control: Control::Touch(TouchButton::Inventory),
                    ..
                }
            )
        });
        key || touch || input.pad_changes().contains(&(GamepadButton::North, true))
    }

    /// The PDA tab asked for this frame, with no window open
    /// (pda-window.md 4.1): a press of a keyboard key bound to
    /// `active_jobs` (tab 0), `map` (1) or `contacts` (3), or, as
    /// `active_jobs`, the touch PDA button or a gamepad's View button
    /// (gamepad-layout.md 2). The first in that order when several are
    /// pressed.
    pub fn pda_pressed(&self, input: &Input) -> Option<usize> {
        let actions = [
            MoveAction::ActiveJobs,
            MoveAction::Map,
            MoveAction::Contacts,
        ];
        let key = actions
            .iter()
            .zip(crate::pda_window::ACTION_TABS)
            .find_map(|(&a, tab)| {
                input
                    .device_changes()
                    .iter()
                    .any(|&(c, pressed)| {
                        pressed
                            && matches!(c, Control::Key(_))
                            && self.bindings.controls(a).any(|b| b == c)
                    })
                    .then_some(tab)
            });
        let touch = input.actions().iter().any(|a| {
            matches!(
                a,
                Action::Press {
                    control: Control::Touch(TouchButton::Pda),
                    ..
                }
            )
        });
        let pad = input.pad_changes().contains(&(GamepadButton::View, true));
        key.or((touch || pad).then_some(crate::pda_window::ACTION_TABS[0]))
    }

    /// Whether the player pressed `torch` this frame (torch.md 8): a key
    /// bound to it, a gamepad's right stick click without the left shoulder
    /// held (gamepad-layout.md 2) or the touch Torch button; while a screen takes the
    /// mouse, only keys it does not use.
    pub fn torch_pressed(&self, input: &Input) -> bool {
        let pad = !input.pad_held(GamepadButton::LeftShoulder)
            && input
                .pad_changes()
                .contains(&(GamepadButton::RightStick, true));
        self.command_pressed(input, MoveAction::Torch, pad, TouchButton::Torch)
    }

    /// Whether the player pressed `night_vision` this frame (torch.md
    /// 15.3): a key bound to it, a gamepad's left shoulder + right stick
    /// click (our design) or the touch Night vision button.
    pub fn night_vision_pressed(&self, input: &Input) -> bool {
        // TODO(#1829): the layout puts night vision on RS click in a
        // context it does not establish (gamepad-layout.md 3).
        let pad = input.pad_held(GamepadButton::LeftShoulder)
            && input
                .pad_changes()
                .contains(&(GamepadButton::RightStick, true));
        self.command_pressed(
            input,
            MoveAction::NightVision,
            pad,
            TouchButton::NightVision,
        )
    }

    /// The weapon wheel's frame ([`crate::weapon_wheel`]), before
    /// [`Controls::request`] and [`Controls::slot_actions`]: LB, the right
    /// stick and RS click, `selectable` the slot keys whose slots hold an
    /// item. A screen taking the gamepad closes it.
    pub fn wheel_frame(&mut self, input: &Input, selectable: [bool; SECTORS]) {
        self.wheel_choice = None;
        if self.keys_only.is_some() {
            self.wheel.close();
            return;
        }
        let changes = input.pad_changes();
        self.wheel_choice = self.wheel.frame(
            changes.contains(&(GamepadButton::LeftShoulder, true)),
            input.pad_held(GamepadButton::LeftShoulder),
            [
                input.axis(GamepadAxis::RightX),
                input.axis(GamepadAxis::RightY),
            ],
            changes.contains(&(GamepadButton::RightStick, true)),
            selectable,
        );
    }

    /// The active slot's and quick use's presses this frame
    /// (docs/behavior/active-slot.md 1), in order: the keys bound to them,
    /// then the gamepad's and touch buttons (see the module docs); while a
    /// screen takes the mouse, only keys it does not use.
    pub fn slot_actions(&self, input: &Input) -> Vec<SlotAction> {
        let only = self.keys_only.as_ref();
        let of = |a: MoveAction| match a {
            MoveAction::Wpn1 => Some(SlotAction::Key(1)),
            MoveAction::Wpn2 => Some(SlotAction::Key(2)),
            MoveAction::Wpn3 => Some(SlotAction::Key(3)),
            MoveAction::Wpn4 => Some(SlotAction::Key(4)),
            MoveAction::Wpn5 => Some(SlotAction::Key(5)),
            MoveAction::Wpn6 => Some(SlotAction::Key(6)),
            MoveAction::NextSlot => Some(SlotAction::Next),
            MoveAction::PrevSlot => Some(SlotAction::Prev),
            MoveAction::UseBandage => Some(SlotAction::Bandage),
            MoveAction::UseMedkit => Some(SlotAction::Medkit),
            _ => None,
        };
        let mut actions = Vec::new();
        for &(c, pressed) in input.device_changes() {
            if !pressed
                || only.is_some_and(|kept| !matches!(c, Control::Key(_)) || kept.contains(&c))
            {
                continue;
            }
            actions.extend(
                (MoveAction::ALL.into_iter())
                    .filter(|&a| self.bindings.controls(a).any(|b| b == c))
                    .filter_map(of),
            );
        }
        if only.is_some() {
            return actions;
        }
        // The weapon wheel's choice: its slot key.
        actions.extend(self.wheel_choice.map(SlotAction::Key));
        // gamepad-layout.md 2: the d-pad's left and right (the default
        // preset, S1); its up and down do nothing.
        for &(button, pressed) in input.pad_changes() {
            let action = match button {
                GamepadButton::DpadLeft => SlotAction::Bandage,
                GamepadButton::DpadRight => SlotAction::Medkit,
                _ => continue,
            };
            if pressed {
                actions.push(action);
            }
        }
        for a in input.actions() {
            let Action::Press {
                control: Control::Touch(b),
                ..
            } = a
            else {
                continue;
            };
            let action = match b {
                TouchButton::Slot(key) => SlotAction::Key(*key),
                TouchButton::Medkit => SlotAction::Medkit,
                TouchButton::Bandage => SlotAction::Bandage,
                _ => continue,
            };
            actions.push(action);
        }
        actions
    }

    /// The mouse wheel's total this frame (docs/behavior/active-slot.md
    /// 5.2): + 1 a step turned up (away from the user, believed a positive
    /// DirectInput total), − 1 a step down; 0 while a screen takes the
    /// mouse.
    pub fn wheel_total(&self, input: &Input) -> i32 {
        if self.keys_only.is_some() {
            return 0;
        }
        (input.actions().iter())
            .map(|a| match a {
                Action::Wheel { up: true } => 1,
                Action::Wheel { up: false } => -1,
                _ => 0,
            })
            .sum()
    }

    /// Whether the player pressed `use` this frame: a key bound to it, a
    /// gamepad's X (west, gamepad-layout.md 2) or the touch Use button
    /// (#874).
    pub fn use_pressed(&self, input: &Input) -> bool {
        // X reloads too; which of the two acts when is unestablished
        // (gamepad-layout.md 2, TODO(#1829)): it stays `use`.
        let pad = input.pad_changes().contains(&(GamepadButton::West, true));
        self.command_pressed(input, MoveAction::Use, pad, TouchButton::Use)
    }

    fn command_pressed(
        &self,
        input: &Input,
        action: MoveAction,
        pad: bool,
        touch: TouchButton,
    ) -> bool {
        let only = self.keys_only.as_ref();
        let key = input.device_changes().iter().any(|&(c, pressed)| {
            pressed
                && only.is_none_or(|kept| matches!(c, Control::Key(_)) && !kept.contains(&c))
                && self.bindings.controls(action).any(|b| b == c)
        });
        let touched = input.actions().iter().any(
            |a| matches!(a, Action::Press { control, .. } if *control == Control::Touch(touch)),
        );
        key || (only.is_none() && (pad || touched))
    }
}

impl Controls {
    /// This frame's request from `input`, and whether the player asked for
    /// the menu with a gamepad's Menu button or the touch Menu button (the
    /// keyboard's key bound to `quit` is the app's: it opens the menu
    /// whatever has the keyboard, save-load-screens.md section 2). `player`
    /// is the player after the previous frame (its sprint request for the
    /// sprint lock, its crouch toggle for the low crouch); `dt` the
    /// frame's seconds.
    pub fn request(&mut self, input: &Input, player: &PlayerState, dt: f32) -> (Request, bool) {
        let only = self.keys_only.clone();
        let keys_only = only.is_some();
        let reaches = |c: Control| match &only {
            None => true,
            Some(kept) => matches!(c, Control::Key(_)) && !kept.contains(&c),
        };
        let held = |a| {
            self.bindings
                .controls(a)
                .any(|c| reaches(c) && input.device_held(c))
        };
        let changed = |a, pressed: bool| {
            input.device_changes().iter().any(|&(c, p)| {
                p == pressed && reaches(c) && self.bindings.controls(a).any(|b| b == c)
            })
        };
        let pad = |b: GamepadButton, pressed: bool| {
            !keys_only && input.pad_changes().contains(&(b, pressed))
        };
        let touch = |b: TouchButton, pressed: bool| {
            !keys_only
                && input.actions().iter().any(|a| match a {
                    Action::Press { control, .. } => pressed && *control == Control::Touch(b),
                    Action::Release { control } => !pressed && *control == Control::Touch(b),
                    Action::Cursor { .. } | Action::Wheel { .. } => false,
                })
        };
        let mut r = Request {
            forward: held(MoveAction::Forward),
            back: held(MoveAction::Back),
            left: held(MoveAction::LStrafe),
            right: held(MoveAction::RStrafe),
            accel: held(MoveAction::Accel),
            crouch: held(MoveAction::Crouch),
            crouch_released: changed(MoveAction::Crouch, false),
            crouch_toggle: changed(MoveAction::CrouchToggle, true)
                || pad(GamepadButton::East, true)
                || touch(TouchButton::Crouch, true),
            sprint_toggle: changed(MoveAction::SprintToggle, true)
                || pad(GamepadButton::LeftStick, true),
            jump_pressed: changed(MoveAction::Jump, true)
                || pad(GamepadButton::South, true)
                || touch(TouchButton::Jump, true),
            jump_released: changed(MoveAction::Jump, false)
                || pad(GamepadButton::South, false)
                || touch(TouchButton::Jump, false),
            jump_held: held(MoveAction::Jump)
                || (!keys_only
                    && (input.pad_held(GamepadButton::South)
                        || input.is_held(Control::Touch(TouchButton::Jump)))),
            fire: changed(MoveAction::WpnFire, true),
            mouse: if keys_only {
                [0.0; 2]
            } else {
                input.pointer_motion()
            },
            turn: [
                f32::from(u8::from(held(MoveAction::Right)))
                    - f32::from(u8::from(held(MoveAction::Left))),
                f32::from(u8::from(held(MoveAction::Down)))
                    - f32::from(u8::from(held(MoveAction::Up))),
            ],
        };
        // The touch stick: its reach within the rim, or full forward while
        // the sprint lock holds it.
        // Under a screen the touch stick is gone (the page hides it): as
        // everything released, its lock ends.
        r.sprint_toggle ^= if keys_only {
            self.sprint_lock
                .frame(&[], true, player.sprint_requested, lock_target(None))
        } else {
            self.sprint_lock.frame(
                input.touch_stick_values(),
                input.sticks_released()[1],
                player.sprint_requested,
                lock_target(input.touch_lock_target()),
            )
        };
        // Crouch swiped down (our design): the low crouch, the crouch
        // toggle engaged with touch's latch walking (4.2), as a light push
        // of the touch stick let go would leave it. A lock holding the stick
        // forward lets go now, or its full push would latch running again
        // in this frame (the crouch cancels its sprint, 4.3).
        if touch(TouchButton::CrouchLow, true) {
            if !(player.crouch_toggled ^ r.crouch_toggle) {
                r.crouch_toggle ^= true;
            }
            self.sprint_lock.unlock();
            self.walk[1] = Some(true);
            self.peak[1] = 0.0;
        }
        // B held (gamepad-layout.md 2): its press toggled the crouch; held
        // on, the low crouch, as Crouch swiped down on touch, with the
        // gamepad's latch walking.
        if pad(GamepadButton::East, true) {
            self.crouch_hold = Some(0.0);
        } else if keys_only || !input.pad_held(GamepadButton::East) {
            self.crouch_hold = None;
        } else if let Some(held) = &mut self.crouch_hold {
            *held += dt;
            if *held >= CROUCH_LOW_HOLD {
                self.crouch_hold = None;
                if !(player.crouch_toggled ^ r.crouch_toggle) {
                    r.crouch_toggle ^= true;
                }
                self.walk[0] = Some(true);
                self.peak[0] = 0.0;
            }
        }
        let [x, y] = if keys_only {
            [0.0; 2]
        } else {
            input.touch_stick()
        };
        let reach = x.hypot(y).max(1.0);
        let touch_stick = if self.sprint_lock.locked() {
            [0.0, -1.0]
        } else {
            [x / reach, y / reach]
        };
        let axis = |a| if keys_only { 0.0 } else { input.axis(a) };
        let pads = [
            [axis(GamepadAxis::LeftX), axis(GamepadAxis::LeftY)],
            touch_stick,
        ];
        let keyboard = r.forward || r.back || r.left || r.right;
        if keyboard {
            // Keyboard movement: the latches give way.
            self.walk = [None; 2];
        }
        // The sticks: directions, and walking below the run deflection
        // (`accel` inverts `g_always_run`, 4.1). Released by a blur or lost
        // pointer lock, not let go (the gamepad's under a screen too), a
        // stick's latch and its push's peak stay for the value sent again.
        let released = input.sticks_released();
        let released = [keys_only || released[0], !keys_only && released[1]];
        for (i, stick) in pads.into_iter().enumerate() {
            if released[i] {
                continue;
            }
            if let Some(([f, b, l, rt], _)) = stick_directions(stick) {
                r.forward |= f;
                r.back |= b;
                r.left |= l;
                r.right |= rt;
                self.peak[i] = self.peak[i].max(stick[0].hypot(stick[1]));
                self.walk[i] = Some(self.peak[i] < RUN_DEFLECTION);
            } else {
                self.peak[i] = 0.0;
            }
        }
        // The open weapon wheel takes the right stick.
        let wheel = self.wheel.is_open();
        let dead = |v: f32| if wheel || v.abs() < DEAD_ZONE { 0.0 } else { v };
        r.turn[0] = (r.turn[0] + dead(axis(GamepadAxis::RightX))).clamp(-1.0, 1.0);
        r.turn[1] = (r.turn[1] + dead(axis(GamepadAxis::RightY))).clamp(-1.0, 1.0);
        // Touch look: mouse counts through the look curve.
        let moves: &[([f32; 2], f32)] = if keys_only {
            &[]
        } else {
            input.touch_look_moves()
        };
        for &(delta, speed) in moves {
            let gain = look_gain(speed);
            r.mouse[0] += delta[0] * gain;
            r.mouse[1] += delta[1] * gain;
        }
        for walk in self.walk.into_iter().flatten() {
            r.accel |= self.settings.always_run == walk;
        }
        let back = pad(GamepadButton::Menu, true) || touch(TouchButton::Menu, true);
        (r, back)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::input::Event;

    /// The movement and look lines of the shipped `default_controls.ltx`
    /// (section 2.2), with others around them.
    const DEFAULTS: &[u8] = b"bind left kLEFT\nbind right kRIGHT\nbind up kUP\nbind down kDOWN\n\
bind forward kW\nbind back kS\nbind lstrafe kA\nbind rstrafe kD\nbind llookout kQ\n\
bind rlookout kE\nbind jump kSPACE\nbind crouch kLCONTROL\nbind accel kLSHIFT\n\
bind sprint_toggle kX\nbind wpn_fire mouse1\nbind quit kESCAPE\n";

    fn controls() -> Controls {
        Controls::new(Bindings::read(&[DEFAULTS]), Settings::default())
    }

    /// A player standing, nothing requested.
    fn standing() -> PlayerState {
        PlayerState {
            position: [0.0; 3],
            velocity: [0.0; 3],
            airborne: false,
            flags: crate::core::movement::Flags::default(),
            posture: 0,
            sprint_requested: false,
            crouch_toggled: false,
            yaw: 0.0,
            pitch: 0.0,
            pitch_limits: [-1.5, 1.5],
            fov: crate::core::camera::FOV_Y_DEGREES,
        }
    }

    /// One frame's request for a standing player.
    fn req(c: &mut Controls, i: &Input) -> (Request, bool) {
        c.request(i, &standing(), 1.0 / 60.0)
    }

    fn key(input: &mut Input, key: Key, pressed: bool) {
        input.handle(Event::Key { key, pressed });
    }

    #[test]
    fn reads_bindings_with_unbindall_and_secondary_keys() {
        let b = Bindings::read(&[DEFAULTS]);
        let one = |a| b.controls(a).collect::<Vec<_>>();
        assert_eq!(one(MoveAction::Forward), [Control::Key(Key::W)]);
        assert_eq!(one(MoveAction::Crouch), [Control::Key(Key::LeftControl)]);
        assert_eq!(
            one(MoveAction::WpnFire),
            [Control::Mouse(MouseButton::Left)]
        );
        assert!(
            one(MoveAction::CrouchToggle).is_empty(),
            "unbound by default"
        );
        let user = b"unbindall\nbind jump kX\nbind_sec jump kSPACE\nbind forward kUNKNOWN\n";
        let b = Bindings::read(&[DEFAULTS, user]);
        assert_eq!(
            b.controls(MoveAction::Jump).collect::<Vec<_>>(),
            [Control::Key(Key::X), Control::Key(Key::Space)]
        );
        assert_eq!(b.controls(MoveAction::Forward).count(), 0);
        assert_eq!(b.controls(MoveAction::Back).count(), 0);
    }

    #[test]
    fn keyboard_and_mouse_follow_the_bindings() {
        let mut c = controls();
        let mut i = Input::new();
        key(&mut i, Key::W, true);
        key(&mut i, Key::LeftShift, true);
        key(&mut i, Key::Space, true);
        key(&mut i, Key::X, true);
        key(&mut i, Key::Left, true);
        i.handle(Event::PointerMotion { delta: [3.0, -2.0] });
        let (r, back) = req(&mut c, &i);
        assert!(r.forward && r.accel && r.jump_pressed && r.sprint_toggle && !back);
        assert!(!r.back && !r.left && !r.crouch);
        assert_eq!(r.turn, [-1.0, 0.0]);
        assert_eq!(r.mouse, [3.0, -2.0]);
        i.end_frame();
        key(&mut i, Key::Space, false);
        key(&mut i, Key::Escape, true);
        let (r, back) = req(&mut c, &i);
        assert!(r.jump_released && !r.jump_pressed && !r.sprint_toggle);
        assert!(!back, "the quit key is the app's");
        i.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: true,
        });
        let (r, back) = req(&mut c, &i);
        assert!(r.crouch_toggle && !back, "east crouches in a level");
        i.end_frame();
        i.handle(Event::GamepadButton {
            button: GamepadButton::Menu,
            pressed: true,
        });
        assert!(req(&mut c, &i).1, "a gamepad's Menu button");
        // A gamepad's d-pad acts as the arrow keys in the menu, not as the
        // look keys here.
        let mut i = Input::new();
        i.handle(Event::GamepadButton {
            button: GamepadButton::DpadUp,
            pressed: true,
        });
        assert_eq!(req(&mut c, &i).0.turn, [0.0, 0.0]);
    }

    #[test]
    fn sticks_give_eight_directions_and_walk_when_pushed_a_little() {
        assert_eq!(stick_directions([0.1, 0.1]), None);
        assert_eq!(
            stick_directions([0.0, -1.0]),
            Some(([true, false, false, false], true))
        );
        assert_eq!(
            stick_directions([0.7, -0.7]),
            Some(([true, false, false, true], true))
        );
        assert_eq!(
            stick_directions([-0.3, 0.05]),
            Some(([false, false, true, false], false))
        );
        let mut c = controls();
        let mut i = Input::new();
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -0.4,
        });
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightX,
            value: 0.5,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: true,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::South,
            pressed: true,
        });
        let (r, back) = req(&mut c, &i);
        // Walking with g_always_run on is `accel` held.
        assert!(r.forward && r.accel && r.crouch_toggle && r.jump_pressed && !back);
        assert_eq!(r.turn, [0.5, 0.0]);
        // Released, the stick keeps walking: crouching now is the low
        // crouch, held without the stick.
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: 0.0,
        });
        let (r, _) = req(&mut c, &i);
        assert!(!r.forward && r.accel, "the walk choice is kept");
        // A full push returning gradually through the walk band stays a run.
        for value in [-1.0, -0.8, -0.5, -0.3, -0.1, 0.0] {
            i.handle(Event::GamepadAxis {
                axis: GamepadAxis::LeftY,
                value,
            });
            assert!(!req(&mut c, &i).0.accel, "running at {value}");
        }
        i.handle(Event::GamepadButton {
            button: GamepadButton::Menu,
            pressed: true,
        });
        assert!(req(&mut c, &i).1, "Menu goes back");
    }

    #[test]
    fn the_keyboard_walks_with_always_run_off() {
        let mut c = Controls::new(
            Bindings::read(&[DEFAULTS]),
            Settings {
                always_run: false,
                ..Settings::default()
            },
        );
        let mut i = Input::new();
        // A stick pushed fully once, then the keyboard: W alone walks
        // (`accel` not held), W with Shift runs, Control with W walks into
        // the low crouch.
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        assert!(req(&mut c, &i).0.accel, "the stick runs");
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: 0.0,
        });
        assert!(req(&mut c, &i).0.accel, "and stays latched");
        key(&mut i, Key::W, true);
        let (r, _) = req(&mut c, &i);
        assert!(r.forward && !r.accel, "W walks");
        assert_eq!(c.walk, [None; 2], "the keyboard cleared the latches");
        key(&mut i, Key::LeftShift, true);
        assert!(req(&mut c, &i).0.accel, "Shift runs");
        key(&mut i, Key::LeftShift, false);
        key(&mut i, Key::LeftControl, true);
        let (r, _) = req(&mut c, &i);
        assert!(r.crouch && !r.accel, "crouched walking: the low crouch");
        // Untouched sticks latch nothing.
        let mut c = Controls::new(
            Bindings::read(&[DEFAULTS]),
            Settings {
                always_run: false,
                ..Settings::default()
            },
        );
        assert_eq!(req(&mut c, &Input::new()).0, Request::default());
        assert_eq!(c.walk, [None; 2]);
    }

    #[test]
    fn a_release_of_everything_keeps_the_latch_and_presses_nothing_again() {
        let mut c = controls();
        let mut i = Input::new();
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: true,
        });
        assert!(req(&mut c, &i).0.crouch_toggle);
        i.end_frame();
        // A blur: everything released; the platform sends the stick again,
        // held back in the walk band, and the button state not at all.
        i.release_all();
        let (r, _) = req(&mut c, &i);
        assert!(!r.crouch_toggle && !r.accel && !r.forward);
        i.end_frame();
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -0.4,
        });
        let (r, _) = req(&mut c, &i);
        assert!(r.forward && !r.accel, "the same push: still running");
        assert!(!r.crouch_toggle && !i.pad_held(GamepadButton::East));
        assert_eq!(c.walk[0], Some(false));
    }

    #[test]
    fn touch_controls() {
        let mut c = controls();
        let mut i = Input::new();
        for button in [TouchButton::Jump, TouchButton::Crouch] {
            i.handle(Event::TouchButton {
                button,
                pressed: true,
            });
        }
        let (r, back) = req(&mut c, &i);
        assert!(r.jump_pressed && r.crouch_toggle && !r.forward && !r.sprint_toggle);
        assert!(!r.crouch, "the touch crouch is the toggle");
        assert!(!back);
        i.end_frame();
        i.handle(Event::TouchButton {
            button: TouchButton::Jump,
            pressed: false,
        });
        i.handle(Event::TouchButton {
            button: TouchButton::Menu,
            pressed: true,
        });
        let (r, back) = req(&mut c, &i);
        assert!(r.jump_released && back);
    }

    #[test]
    fn the_standard_touch_controls() {
        let mut c = controls();
        let mut i = Input::new();
        i.handle(Event::TouchStick { value: [0.0, -0.9] });
        // A slow drag (190 px/s): the base gain, 3.25 counts per pixel.
        i.handle(Event::TouchLookDelta {
            delta: [3.0, 1.0],
            speed: 190.0,
        });
        for button in [TouchButton::Jump, TouchButton::Crouch] {
            i.handle(Event::TouchButton {
                button,
                pressed: true,
            });
        }
        let (r, back) = req(&mut c, &i);
        assert!(r.forward && !r.accel && r.jump_pressed && r.crouch_toggle);
        assert!(!r.sprint_toggle, "a full push within the rim runs");
        assert!(!r.crouch, "the touch crouch is the toggle");
        assert_eq!(r.mouse, [9.75, 3.25]);
        assert!(!back);
        i.end_frame();
        i.handle(Event::TouchButton {
            button: TouchButton::Jump,
            pressed: false,
        });
        i.handle(Event::TouchButton {
            button: TouchButton::Menu,
            pressed: true,
        });
        let (r, back) = req(&mut c, &i);
        assert!(r.jump_released && back && r.forward);
        // Released, then a light push and let go: the touch stick keeps
        // walking too.
        i.handle(Event::TouchStick { value: [0.0, 0.0] });
        req(&mut c, &i);
        i.handle(Event::TouchStick { value: [0.0, -0.3] });
        assert!(req(&mut c, &i).0.accel);
        i.handle(Event::TouchStick { value: [0.0, 0.0] });
        let (r, _) = req(&mut c, &i);
        assert!(r.accel && !r.forward);
    }

    #[test]
    fn the_look_curve_is_the_base_gain_when_slow_and_twice_it_when_fast() {
        assert_eq!(look_gain(0.0), LOOK_BASE_GAIN);
        assert_eq!(look_gain(LOOK_PRECISE_SPEED), LOOK_BASE_GAIN);
        assert!((look_gain(1150.0) - 4.875).abs() < 1e-6);
        assert_eq!(look_gain(LOOK_FAST_SPEED), LOOK_MAX_GAIN);
        assert_eq!(look_gain(10_000.0), LOOK_MAX_GAIN);
        assert_eq!(look_gain(f32::NAN), LOOK_BASE_GAIN);
        let mut last = 0.0;
        for speed in (0..3000).step_by(50) {
            let g = look_gain(speed as f32);
            assert!(
                g >= last && (LOOK_BASE_GAIN..=LOOK_MAX_GAIN).contains(&g),
                "{speed}: {g}"
            );
            last = g;
        }
        // Through the controls: a 40-pixel flick at 3600 px/s turns 6.5
        // counts a pixel, the same pixels slowly 3.25 each. The counts
        // are mouse counts: the movement layer scales them by `mouse_sens`
        // and `mouse_invert` (8.1).
        let mut c = controls();
        let mut i = Input::new();
        i.handle(Event::TouchLookDelta {
            delta: [0.0, 40.0],
            speed: 3600.0,
        });
        assert_eq!(req(&mut c, &i).0.mouse, [0.0, 260.0]);
        i.end_frame();
        i.handle(Event::TouchLookDelta {
            delta: [0.0, 40.0],
            speed: 40.0,
        });
        assert_eq!(req(&mut c, &i).0.mouse, [0.0, 130.0]);
    }

    #[test]
    fn uneven_event_batching_at_a_steady_drag_gives_a_steady_gain() {
        // A drag at a steady 1150 px/s, its events (10 px each) falling
        // into frames unevenly, as 120 Hz events into 60 Hz frames with
        // jitter do: every frame turns 4.875 counts per pixel.
        let mut c = controls();
        let mut i = Input::new();
        for batch in [1, 3, 0, 2, 1, 4, 2, 0, 1] {
            for _ in 0..batch {
                i.handle(Event::TouchLookDelta {
                    delta: [10.0, 0.0],
                    speed: 1150.0,
                });
            }
            let turned = req(&mut c, &i).0.mouse[0];
            let pixels = 10.0 * batch as f32;
            assert!((turned - 4.875 * pixels).abs() < 1e-3, "{batch}: {turned}");
            i.end_frame();
        }
    }

    /// The default lock target.
    const AHEAD: [f32; 2] = [0.0, -LOCK_REACH];

    /// One frame of the lock with the stick's `values` and the default
    /// target.
    fn lock(l: &mut SprintLock, values: &[[f32; 2]], requested: bool) -> bool {
        l.frame(&some(values), false, requested, AHEAD)
    }

    fn some(values: &[[f32; 2]]) -> Vec<Option<[f32; 2]>> {
        values.iter().copied().map(Some).collect()
    }

    #[test]
    fn past_the_rim_sprints_and_the_lock_target_keeps_it() {
        let mut l = SprintLock::default();
        // A full push within the rim, and past it aside: nothing.
        assert!(!lock(&mut l, &[[0.0, -1.0]], false));
        assert!(!lock(&mut l, &[[1.6, -0.2]], false) && !l.past());
        // Forward past the rim: sprint requested, once.
        assert!(lock(&mut l, &[[0.2, -1.4]], false) && l.past());
        assert!(
            !lock(&mut l, &[[0.0, -1.2]], true),
            "hysteresis: still past"
        );
        // Back within the rim: the sprint ends.
        assert!(lock(&mut l, &[[0.0, -1.1]], true) && !l.past());
        // Past again, then let go on the target within one frame: locked.
        assert!(lock(&mut l, &[[0.0, -1.5]], false));
        assert!(!lock(&mut l, &[[0.1, -2.0], [0.0, 0.0]], true));
        assert!(l.locked());
        assert!(!lock(&mut l, &[], true) && l.locked(), "hands-free");
        // A touch on the stick ends it and its sprint.
        assert!(lock(&mut l, &[[0.0, 0.0]], true) && !l.locked());
        // Let go past the rim but off the target: the sprint ends.
        assert!(lock(&mut l, &[[0.0, -1.5]], false));
        assert!(lock(&mut l, &[[0.0, 0.0]], true) && !l.past() && !l.locked());
        // Everything released (focus lost) while locked: the lock ends.
        lock(&mut l, &[[0.0, -2.1]], false);
        lock(&mut l, &[[0.0, 0.0]], true);
        assert!(l.locked());
        assert!(l.frame(&[], true, true, AHEAD) && !l.locked());
        // A cancelled touch on the target: no lock, the sprint ends.
        assert!(lock(&mut l, &[[0.0, -1.5]], false));
        let on_target = [Some([0.0, -2.1]), None];
        assert!(l.frame(&on_target, false, true, AHEAD) && !l.locked());
    }

    #[test]
    fn the_lock_target_moved_to_fit_the_screen_is_where_it_locks() {
        // The page's target, its distance kept from all past the rim to
        // the default; nonsense gives the default.
        assert_eq!(lock_target(None), AHEAD);
        assert_eq!(lock_target(Some([f32::NAN, 0.0])), AHEAD);
        assert_eq!(lock_target(Some([0.0, 0.0])), AHEAD);
        assert_eq!(lock_target(Some([0.0, -9.0])), AHEAD);
        assert_eq!(lock_target(Some([0.0, -0.5])), [0.0, -LOCK_MIN_REACH]);
        assert_eq!(lock_target(Some([0.0, -1.9])), [0.0, -1.9]);
        // A thumb landing high: the target closer. A let-go there locks;
        // at the default target's place it doesn't.
        let mut l = SprintLock::default();
        let low = [0.0, -LOCK_MIN_REACH];
        assert!(l.frame(&some(&[[0.0, -1.5]]), false, false, low));
        assert!(!l.frame(&some(&[low, [0.0, 0.0]]), false, true, low));
        assert!(l.locked());
        l.frame(&some(&[[0.0, 0.0]]), false, true, low);
        l.frame(&some(&[[0.0, -1.5]]), false, false, low);
        l.frame(&some(&[[0.0, -2.6], [0.0, 0.0]]), false, true, low);
        assert!(!l.locked());
        // A thumb at the very top: the target beside it, to the right.
        // Past the rim counts toward it, and a let-go on it locks; a push
        // straight ahead no longer reaches past the rim.
        let side = [LOCK_MIN_REACH, 0.0];
        let mut l = SprintLock::default();
        assert!(!l.frame(&some(&[[0.0, -1.6]]), false, false, side) && !l.past());
        l.frame(&some(&[[0.0, 0.0]]), false, false, side);
        assert!(l.frame(&some(&[[1.5, -0.1]]), false, false, side) && l.past());
        assert!(!l.frame(&some(&[side, [0.0, 0.0]]), false, true, side));
        assert!(l.locked());
        // Through the controls: the page's message moves the target, and
        // the lock still sprints forward.
        let mut w = Walk::new();
        w.event(Event::TouchLockTarget { centre: side });
        w.stick([0.0, 0.0]).stick([1.5, 0.0]).frames(2);
        w.stick(side).stick([0.0, 0.0]);
        let s = w.frames(10);
        assert!(w.c.sprint_lock.locked() && s.flags.sprint && s.flags.forward);
    }

    #[test]
    fn the_movement_layer_cancelling_the_sprint_ends_the_lock() {
        let mut l = SprintLock::default();
        assert!(lock(&mut l, &[[0.0, -1.5]], false));
        // Cancelled (e.g. a crouch) while held past the rim: no fresh
        // request until the stick returns within the rim and goes past
        // again, and a let-go on the target doesn't lock.
        assert!(!lock(&mut l, &[[0.0, -1.6]], false) && l.past());
        assert!(!lock(&mut l, &[[0.0, -2.1], [0.0, 0.0]], false) && !l.locked());
        assert!(
            lock(&mut l, &[[0.0, -0.5], [0.0, -1.5]], false),
            "past again"
        );
        // Locked, then cancelled: the lock lets the stick go.
        assert!(!lock(&mut l, &[[0.0, -2.1], [0.0, 0.0]], true) && l.locked());
        assert!(!lock(&mut l, &[], false) && !l.locked());
    }

    #[test]
    fn crouch_swiped_down_while_the_lock_holds_is_the_low_crouch() {
        // Locked, then Crouch swiped down in the lock's last held frame:
        // the lock lets go at once, so the latch stays walking.
        let mut w = Walk::new();
        w.stick([0.0, 0.0]).stick([0.0, -1.5]).frames(2);
        w.stick([0.0, -2.1]).stick([0.0, 0.0]);
        assert!(w.frames(10).flags.sprint && w.c.sprint_lock.locked());
        w.tap(TouchButton::CrouchLow);
        let s = w.frames(30);
        assert!(!w.c.sprint_lock.locked() && !s.sprint_requested);
        assert!(s.posture == 2 && s.crouch_toggled, "{s:?}");
    }

    #[test]
    fn the_sprint_lock_sprints_hands_free_until_the_movement_layer_ends_it() {
        let mut w = Walk::new();
        w.stick([0.0, 0.0]).stick([0.0, -1.0]);
        assert!(!w.frames(10).flags.sprint, "a full push runs");
        w.stick([0.0, -1.5]);
        let s = w.frames(10);
        assert!(s.flags.sprint && s.sprint_requested, "past the rim");
        // Let go on the lock target: still sprinting forward, nobody on
        // the stick.
        w.stick([0.0, -2.1]).stick([0.0, 0.0]);
        let s = w.frames(60);
        assert!(w.c.sprint_lock.locked() && s.flags.sprint && s.flags.forward);
        // A touch on the stick: it stops.
        w.stick([0.0, 0.0]);
        let s = w.frames(1);
        assert!(!w.c.sprint_lock.locked() && !s.sprint_requested);
        w.stick([0.0, 0.0]);
        assert!(!w.frames(60).flags.forward);
        // Locked again, then Crouch: the spec cancels the sprint (4.3) and
        // the lock lets go.
        w.stick([0.0, -2.1]).stick([0.0, 0.0]);
        assert!(w.frames(10).flags.sprint && w.c.sprint_lock.locked());
        w.tap(TouchButton::Crouch);
        let s = w.frames(2);
        assert!(!s.sprint_requested && !w.c.sprint_lock.locked());
        assert!(!w.frames(60).flags.forward, "stopped");
    }

    #[test]
    fn a_latched_walk_holds_the_low_crouch_without_the_stick() {
        let mut w = Walk::new();
        // A light push on the touch stick, let go; then Crouch.
        w.stick([0.0, -0.3]).frames(1);
        w.stick([0.0, 0.0]).frames(1);
        w.tap(TouchButton::Crouch);
        assert_eq!(w.frames(30).posture, 2, "the low crouch, held");
        // A full push runs: the crouch rises to box 1.
        w.stick([0.0, -1.0]);
        assert_eq!(w.frames(1).posture, 1);
        // Let go, then Crouch swiped down: the low crouch again, still
        // toggled.
        w.stick([0.0, 0.0]).frames(1);
        w.tap(TouchButton::CrouchLow);
        let s = w.frames(30);
        assert!(s.posture == 2 && s.crouch_toggled);
        // Standing, swiped down: straight to the low crouch.
        w.tap(TouchButton::Crouch);
        assert_eq!(w.frames(30).posture, 0);
        w.tap(TouchButton::CrouchLow);
        assert_eq!(w.frames(30).posture, 2);
    }

    /// gamepad-layout.md 2: B crouches; held, the low crouch (after
    /// [`CROUCH_LOW_HOLD`], our value).
    #[test]
    fn b_crouches_and_held_is_the_low_crouch() {
        let mut w = Walk::new();
        let b = |w: &mut Walk, pressed| {
            w.event(Event::GamepadButton {
                button: GamepadButton::East,
                pressed,
            });
        };
        // A press: the crouch.
        b(&mut w, true);
        assert_eq!(w.frames(5).posture, 1, "crouched before the hold time");
        b(&mut w, false);
        let s = w.frames(30);
        assert!(
            s.posture == 1 && s.crouch_toggled,
            "a press crouches: {s:?}"
        );
        // Another press stands up.
        b(&mut w, true);
        b(&mut w, false);
        let s = w.frames(30);
        assert!(s.posture == 0 && !s.crouch_toggled, "{s:?}");
        // Held from standing: the crouch, then the low crouch, kept once
        // let go.
        b(&mut w, true);
        assert_eq!(w.frames(20).posture, 1, "0.32 s held");
        let s = w.frames(10);
        assert!(s.posture == 2 && s.crouch_toggled, "0.48 s held: {s:?}");
        b(&mut w, false);
        assert_eq!(w.frames(30).posture, 2, "let go");
        // A full push of the left stick runs: the crouch rises to box 1.
        w.event(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        assert_eq!(w.frames(2).posture, 1);
        w.event(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: 0.0,
        });
        // Held while crouched: the press stands up, the hold crouches low
        // again.
        b(&mut w, true);
        let s = w.frames(40);
        assert!(s.posture == 2 && s.crouch_toggled, "{s:?}");
        b(&mut w, false);
        w.frames(1);
        // Under a screen that takes the mouse B does nothing, held or not.
        w.c.keys_only = Some(Vec::new());
        b(&mut w, true);
        let s = w.frames(40);
        assert!(s.posture == 2 && s.crouch_toggled, "{s:?}");
    }

    #[test]
    fn crouch_swiped_down_is_the_low_crouch() {
        let mut c = controls();
        let mut i = Input::new();
        let swipe = |i: &mut Input| {
            for pressed in [true, false] {
                i.handle(Event::TouchButton {
                    button: TouchButton::CrouchLow,
                    pressed,
                });
            }
        };
        // Standing: the toggle and walking.
        swipe(&mut i);
        let (r, _) = req(&mut c, &i);
        assert!(r.crouch_toggle && r.accel);
        assert_eq!(c.walk[1], Some(true));
        i.end_frame();
        // Crouch pressed first (toggled on), then swiped in the same frame,
        // or toggled already: no second toggle.
        i.handle(Event::TouchButton {
            button: TouchButton::Crouch,
            pressed: true,
        });
        swipe(&mut i);
        assert!(req(&mut c, &i).0.crouch_toggle);
        i.end_frame();
        swipe(&mut i);
        let toggled = PlayerState {
            crouch_toggled: true,
            ..standing()
        };
        let (r, _) = c.request(&i, &toggled, 0.0);
        assert!(!r.crouch_toggle && r.accel);
    }

    /// A floor of the default material, facing up, with `extra` triangles
    /// (corners, material id).
    fn world_with(extra: &[([[f32; 3]; 3], u32)]) -> crate::core::collision::CollisionWorld {
        use crate::core::collision::{Cform, CformTriangle, CollisionWorld};
        use volya_engine_formats::gamemtl::GameMaterial;

        let mut vertices = vec![
            [-50.0, 0.0, -50.0],
            [-50.0, 0.0, 50.0],
            [50.0, 0.0, 50.0],
            [50.0, 0.0, -50.0],
        ];
        let mut triangles: Vec<_> = [[0, 1, 2], [0, 2, 3]]
            .map(|vertices| CformTriangle {
                vertices,
                attributes: 0,
            })
            .to_vec();
        for &(corners, material) in extra {
            let n = vertices.len() as u32;
            vertices.extend(corners);
            triangles.push(CformTriangle {
                vertices: [n, n + 1, n + 2],
                attributes: material,
            });
        }
        let cform = Cform {
            bbox_min: [-50.0, -1.0, -50.0],
            bbox_max: [50.0, 10.0, 50.0],
            vertices,
            triangles,
        };
        CollisionWorld::new(
            cform,
            vec![
                GameMaterial {
                    id: 0,
                    ..GameMaterial::default()
                },
                // For ladders (docs/behavior/climbing.md 1.2).
                GameMaterial {
                    id: 82,
                    name: "materials\\fake_ladders".into(),
                    ..GameMaterial::default()
                },
            ],
        )
        .unwrap()
    }

    /// A floor of the default material, facing up, and the shipped
    /// movement configuration's values (player-movement.md section 1).
    fn floor() -> (
        crate::core::collision::CollisionWorld,
        crate::core::movement::MovementConfig,
    ) {
        use crate::core::movement::{Bobbing, MovementConfig};
        let world = world_with(&[]);
        let config = MovementConfig {
            walk_accel: 17.0,
            run_coef: 2.1,
            run_back_coef: 1.8,
            walk_back_coef: 0.8,
            crouch_coef: 0.45,
            climb_coef: 0.7,
            sprint_koef: 2.6,
            walk_strafe_coef: 1.0,
            run_strafe_coef: 1.0,
            jump_speed: 6.0,
            air_control_param: 0.1,
            camera_height_factor: 0.85,
            crash_speed_min: 14.0,
            crash_speed_max: 30.0,
            body: crate::core::collision::body::BodyConfig {
                boxes: [[0.35, 0.9, 0.35], [0.35, 0.75, 0.35], [0.35, 0.6, 0.35]],
                mass: 80.0,
                restrictor_radii: [0.1; 3],
            },
            lim_pitch: [-1.5, 1.5],
            rot_speed: [3.0, 3.0, 0.0],
            bobbing: Bobbing {
                run_amplitude: 0.0075,
                run_speed: 10.0,
                walk_amplitude: 0.005,
                walk_speed: 7.0,
                limp_amplitude: 0.011,
                limp_speed: 6.0,
            },
        };
        (world, config)
    }

    /// The controls driving a player on [`floor`], frame by frame.
    struct Walk {
        c: Controls,
        p: crate::core::movement::Player,
        world: crate::core::collision::CollisionWorld,
        i: Input,
        now: u64,
    }

    impl Walk {
        fn new() -> Self {
            let (world, config) = floor();
            let c = controls();
            let p = crate::core::movement::Player::new(
                config,
                c.settings,
                [0.0; 3],
                crate::core::camera::Angles::default(),
                0,
            );
            Walk {
                c,
                p,
                world,
                i: Input::new(),
                now: 0,
            }
        }

        fn event(&mut self, event: Event) -> &mut Self {
            self.i.handle(event);
            self
        }

        fn stick(&mut self, value: [f32; 2]) -> &mut Self {
            self.event(Event::TouchStick { value })
        }

        fn tap(&mut self, button: TouchButton) -> &mut Self {
            for pressed in [true, false] {
                self.event(Event::TouchButton { button, pressed });
            }
            self
        }

        fn frames(&mut self, n: usize) -> PlayerState {
            for _ in 0..n {
                self.now += 16;
                let (r, _) = self.c.request(&self.i, &self.p.state(), 0.016);
                self.p.frame(&self.world, self.now, &r);
                self.i.end_frame();
            }
            self.p.state()
        }
    }

    /// Climbing a ladder (docs/behavior/climbing.md) by the touch stick,
    /// look drag and Jump, and by the gamepad's sticks and south button:
    /// the same actions as the keys and the mouse.
    #[test]
    fn ladders_are_climbed_by_touch_and_gamepad() {
        use crate::core::camera::Angles;
        use crate::core::climbing::{ClimbState, Ladder};
        #[derive(Debug, PartialEq)]
        enum Path {
            Stick,
            Pad,
        }
        for path in [Path::Stick, Path::Pad] {
            let pad = path == Path::Pad;
            let mut w = Walk::new();
            // A platform the ladder leads up to, behind it.
            let [a, b, c, d] = [
                [-2.0, 4.0, -0.5],
                [2.0, 4.0, -0.5],
                [2.0, 4.0, -5.0],
                [-2.0, 4.0, -5.0],
            ];
            w.world = world_with(&[([a, b, c], 0), ([a, c, d], 0)]);
            let ladder = Ladder::new("l", [0.0, 2.0, 0.0], [0.0; 3], [0.4, 2.0, 0.02]);
            w.world.set_ladders(vec![ladder]).unwrap();
            let facing = Angles {
                yaw: std::f32::consts::PI,
                ..Angles::default()
            };
            w.p.place([0.0, 0.0, 0.6], facing);
            w.frames(10);
            // Forward climbs (2.5).
            match path {
                Path::Pad => {
                    w.event(Event::GamepadAxis {
                        axis: GamepadAxis::LeftY,
                        value: -1.0,
                    });
                }
                Path::Stick => {
                    w.stick([0.0, -1.0]);
                }
            }
            let s = w.frames(40);
            assert!(s.flags.climbing && s.position[1] > 0.5, "{path:?}: {s:?}");
            assert_eq!(w.p.climber().state(), ClimbState::ClimbingUp);
            // Looking down past 20° while still pushing climbs down.
            match path {
                Path::Pad => {
                    w.event(Event::GamepadAxis {
                        axis: GamepadAxis::RightY,
                        value: 1.0,
                    });
                    w.frames(12);
                    w.event(Event::GamepadAxis {
                        axis: GamepadAxis::RightY,
                        value: 0.0,
                    });
                }
                // A drag down: mouse counts, looking down.
                Path::Stick => {
                    w.event(Event::TouchLookDelta {
                        delta: [0.0, 300.0],
                        speed: 100.0,
                    });
                }
            }
            let high = w.frames(1).position[1];
            let s = w.frames(20);
            assert!(w.p.angles().pitch > 0.35, "{path:?}: {:?}", w.p.angles());
            assert_eq!(w.p.climber().state(), ClimbState::ClimbingDown, "{path:?}");
            assert!(s.position[1] < high, "{path:?}: {s:?}");
            // Jump lets go (3.5).
            for pressed in [true, false] {
                w.event(if pad {
                    Event::GamepadButton {
                        button: GamepadButton::South,
                        pressed,
                    }
                } else {
                    Event::TouchButton {
                        button: TouchButton::Jump,
                        pressed,
                    }
                });
                w.frames(1);
            }
            let s = w.p.state();
            assert!(s.airborne && !s.flags.climbing, "{path:?}: {s:?}");
            assert_eq!(w.p.climber().state(), ClimbState::Leaving, "{path:?}");
        }
    }

    #[test]
    fn under_a_screen_only_its_unused_keys_reach_the_character() {
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind inventory kI\nbind drop kG\n"]);
        assert_eq!(c.keys(MoveAction::Inventory), [Key::I]);
        c.keys_only = Some(vec![Control::Key(Key::I), Control::Key(Key::W)]);
        let mut i = Input::new();
        key(&mut i, Key::A, true);
        key(&mut i, Key::W, true);
        i.handle(Event::PointerMotion { delta: [5.0, 0.0] });
        i.handle(Event::PointerButton {
            at: None,
            button: MouseButton::Left,
            pressed: true,
            time: 0.0,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::South,
            pressed: true,
        });
        i.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        i.handle(Event::TouchButton {
            button: TouchButton::Menu,
            pressed: true,
        });
        let (r, back) = req(&mut c, &i);
        // A reaches it; W is the screen's; the mouse, the gamepad and touch
        // do not.
        assert!(r.left && !r.forward && !r.fire && !r.jump_pressed && !back);
        assert_eq!(r.mouse, [0.0, 0.0]);
        // Without the screen, all of it does.
        c.keys_only = None;
        let (r, back) = req(&mut c, &i);
        assert!(r.forward && r.fire && r.jump_pressed && back);
    }

    #[test]
    fn the_inventory_is_asked_for_by_key_touch_and_gamepad() {
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind inventory kI\n"]);
        let mut i = Input::new();
        assert!(!c.inventory_pressed(&i));
        key(&mut i, Key::I, true);
        assert!(c.inventory_pressed(&i));
        i.end_frame();
        assert!(!c.inventory_pressed(&i), "held, not pressed");
        i.handle(Event::TouchButton {
            button: TouchButton::Inventory,
            pressed: true,
        });
        assert!(c.inventory_pressed(&i));
        i.end_frame();
        i.handle(Event::GamepadButton {
            button: GamepadButton::North,
            pressed: true,
        });
        assert!(c.inventory_pressed(&i));
    }

    #[test]
    fn the_torch_commands_by_key_and_gamepad() {
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind torch kL\nbind night_vision kN\n"]);
        let mut i = Input::new();
        key(&mut i, Key::L, true);
        assert!(c.torch_pressed(&i) && !c.night_vision_pressed(&i));
        i.end_frame();
        assert!(!c.torch_pressed(&i), "held, not pressed");
        key(&mut i, Key::N, true);
        assert!(c.night_vision_pressed(&i) && !c.torch_pressed(&i));
        i.end_frame();
        // R3 alone switches the torch; LB + R3 switches night vision only;
        // the d-pad does neither (#1287).
        for button in [GamepadButton::DpadUp, GamepadButton::DpadDown] {
            i.handle(Event::GamepadButton {
                button,
                pressed: true,
            });
            assert!(!c.torch_pressed(&i) && !c.night_vision_pressed(&i));
            i.end_frame();
        }
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: true,
        });
        assert!(c.torch_pressed(&i) && !c.night_vision_pressed(&i));
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: false,
        });
        i.end_frame();
        i.handle(Event::GamepadButton {
            button: GamepadButton::LeftShoulder,
            pressed: true,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: true,
        });
        assert!(!c.torch_pressed(&i) && c.night_vision_pressed(&i));
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: false,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::LeftShoulder,
            pressed: false,
        });
        i.end_frame();
        // Under a screen that takes the mouse: its unused keys only.
        c.keys_only = Some(vec![Control::Key(Key::N)]);
        key(&mut i, Key::L, false);
        key(&mut i, Key::L, true);
        key(&mut i, Key::N, false);
        key(&mut i, Key::N, true);
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: true,
        });
        assert!(c.torch_pressed(&i) && !c.night_vision_pressed(&i));
        i.end_frame();
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: false,
        });
        i.handle(Event::GamepadButton {
            button: GamepadButton::RightStick,
            pressed: true,
        });
        assert!(!c.torch_pressed(&i));
    }

    #[test]
    fn the_torch_commands_by_touch() {
        let mut c = controls();
        let mut i = Input::new();
        let tap = |i: &mut Input, button| {
            for pressed in [true, false] {
                i.handle(Event::TouchButton { button, pressed });
            }
        };
        tap(&mut i, TouchButton::Torch);
        assert!(c.torch_pressed(&i) && !c.night_vision_pressed(&i));
        i.end_frame();
        assert!(!c.torch_pressed(&i), "one press, one toggle");
        tap(&mut i, TouchButton::NightVision);
        assert!(c.night_vision_pressed(&i) && !c.torch_pressed(&i));
        i.end_frame();
        // Under a screen that takes the mouse touch is the screen's.
        c.keys_only = Some(Vec::new());
        tap(&mut i, TouchButton::Torch);
        tap(&mut i, TouchButton::NightVision);
        assert!(!c.torch_pressed(&i) && !c.night_vision_pressed(&i));
    }

    /// `use` (#874, #1287): its key, the gamepad's west, the touch Use.
    #[test]
    fn use_by_key_gamepad_and_touch() {
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind use kF\n"]);
        let mut i = Input::new();
        key(&mut i, Key::F, true);
        assert!(c.use_pressed(&i) && !c.torch_pressed(&i));
        i.end_frame();
        assert!(!c.use_pressed(&i), "held, not pressed");
        i.handle(Event::GamepadButton {
            button: GamepadButton::DpadRight,
            pressed: true,
        });
        assert!(!c.use_pressed(&i));
        i.end_frame();
        i.handle(Event::GamepadButton {
            button: GamepadButton::West,
            pressed: true,
        });
        assert!(c.use_pressed(&i));
        i.end_frame();
        for pressed in [true, false] {
            i.handle(Event::TouchButton {
                button: TouchButton::Use,
                pressed,
            });
        }
        assert!(c.use_pressed(&i));
        i.end_frame();
        assert!(!c.use_pressed(&i));
    }

    /// docs/behavior/active-slot.md 1: the bound keys in press order, then
    /// the gamepad's and touch buttons (our design); the wheel's total
    /// (5.2); under a screen only the keys it does not use.
    #[test]
    fn slot_actions_follow_the_bindings_the_gamepad_and_touch() {
        let mut c = controls();
        c.bindings = Bindings::read(&[
            DEFAULTS,
            b"bind wpn_1 k1\nbind wpn_6 k6\nbind next_slot kN\nbind_sec prev_slot mouse3\n\
              bind use_bandage kRBRACKET\nbind use_medkit kLBRACKET\n",
        ]);
        let mut i = Input::new();
        key(&mut i, Key::Digit6, true);
        key(&mut i, Key::Digit1, true);
        key(&mut i, Key::RightBracket, true);
        i.handle(Event::PointerButton {
            at: None,
            button: MouseButton::Middle,
            pressed: true,
            time: 0.0,
        });
        let pad =
            |i: &mut Input, button, pressed| i.handle(Event::GamepadButton { button, pressed });
        pad(&mut i, GamepadButton::DpadRight, true);
        i.handle(Event::TouchButton {
            button: TouchButton::Slot(3),
            pressed: true,
        });
        i.handle(Event::Wheel { steps: -2 });
        assert_eq!(
            c.slot_actions(&i),
            [
                SlotAction::Key(6),
                SlotAction::Key(1),
                SlotAction::Bandage,
                SlotAction::Prev,
                SlotAction::Medkit,
                SlotAction::Key(3),
            ]
        );
        assert_eq!(c.wheel_total(&i), 2, "turned up twice");
        i.end_frame();
        assert!(c.slot_actions(&i).is_empty(), "held, not pressed");
        // gamepad-layout.md 2: d-pad left a bandage, right a medkit; up,
        // down and the shoulders select nothing.
        for button in [
            GamepadButton::DpadRight,
            GamepadButton::DpadUp,
            GamepadButton::DpadDown,
            GamepadButton::LeftShoulder,
            GamepadButton::RightShoulder,
        ] {
            pad(&mut i, button, false);
        }
        i.end_frame();
        for button in [
            GamepadButton::DpadUp,
            GamepadButton::DpadDown,
            GamepadButton::LeftShoulder,
            GamepadButton::RightShoulder,
            GamepadButton::DpadLeft,
            GamepadButton::DpadRight,
        ] {
            pad(&mut i, button, true);
        }
        assert_eq!(
            c.slot_actions(&i),
            [SlotAction::Bandage, SlotAction::Medkit]
        );
        i.end_frame();
        // Under a screen that uses `1`: only the other keys.
        c.keys_only = Some(vec![Control::Key(Key::Digit1)]);
        key(&mut i, Key::Digit1, true);
        key(&mut i, Key::N, true);
        pad(&mut i, GamepadButton::DpadLeft, false);
        pad(&mut i, GamepadButton::DpadLeft, true);
        i.handle(Event::Wheel { steps: 1 });
        assert_eq!(c.slot_actions(&i), [SlotAction::Next]);
        assert_eq!(c.wheel_total(&i), 0);
    }

    /// docs/behavior/weapon-firing.md 2.2, 5.2: `wpn_fire`'s presses and
    /// releases and the fire-mode presses by the bindings, the gamepad's
    /// right trigger and the touch Fire and Fire mode buttons.
    #[test]
    fn fire_actions_follow_the_bindings_the_gamepad_and_touch() {
        use WeaponAction::*;
        let mut c = controls();
        c.bindings = Bindings::read(&[
            DEFAULTS,
            b"bind wpn_firemode_prev k9\nbind wpn_firemode_next k0\n",
        ]);
        let mut i = Input::new();
        let mouse = |i: &mut Input, pressed| {
            i.handle(Event::PointerButton {
                at: None,
                button: MouseButton::Left,
                pressed,
                time: 0.0,
            })
        };
        let trigger = |i: &mut Input, value| {
            i.handle(Event::GamepadAxis {
                axis: GamepadAxis::RightTrigger,
                value,
            })
        };
        let touch =
            |i: &mut Input, button, pressed| i.handle(Event::TouchButton { button, pressed });
        mouse(&mut i, true);
        key(&mut i, Key::Digit0, true);
        key(&mut i, Key::Digit9, true);
        trigger(&mut i, 0.4);
        touch(&mut i, TouchButton::Fire, true);
        touch(&mut i, TouchButton::FireMode, true);
        assert_eq!(
            c.fire_actions(&i),
            [
                FirePress,
                FiremodeNext,
                FiremodePrev,
                FirePress,
                FiremodeNext
            ]
        );
        i.end_frame();
        trigger(&mut i, 0.6);
        assert_eq!(c.fire_actions(&i), [FirePress]);
        i.end_frame();
        assert!(c.fire_actions(&i).is_empty(), "held, not pressed");
        mouse(&mut i, false);
        key(&mut i, Key::Digit0, false);
        trigger(&mut i, 0.0);
        touch(&mut i, TouchButton::Fire, false);
        assert_eq!(c.fire_actions(&i), [FireRelease, FireRelease, FireRelease]);
        i.end_frame();
        // Under a screen: no presses but keys it does not use; releases.
        c.keys_only = Some(vec![]);
        mouse(&mut i, true);
        key(&mut i, Key::Digit0, true);
        assert_eq!(c.fire_actions(&i), [FiremodeNext]);
        i.end_frame();
        mouse(&mut i, false);
        assert_eq!(c.fire_actions(&i), [FireRelease]);
    }

    /// The weapon wheel (#1834): LB held opens it and takes the right
    /// stick from the look; releasing LB presses the pointed slot's key;
    /// a screen taking the gamepad closes it.
    #[test]
    fn the_weapon_wheel_on_lb_presses_the_pointed_slots_key() {
        let mut c = controls();
        let mut i = Input::new();
        let pad =
            |i: &mut Input, button, pressed| i.handle(Event::GamepadButton { button, pressed });
        let stick = |i: &mut Input, x: f32, y: f32| {
            i.handle(Event::GamepadAxis {
                axis: GamepadAxis::RightX,
                value: x,
            });
            i.handle(Event::GamepadAxis {
                axis: GamepadAxis::RightY,
                value: y,
            });
        };
        let all = [true; SECTORS];
        // Pointed right and down: slot 3's sector; the look stays still.
        pad(&mut i, GamepadButton::LeftShoulder, true);
        stick(&mut i, 0.9, 0.5);
        c.wheel_frame(&i, all);
        assert!(c.wheel.is_open());
        assert_eq!(c.wheel.highlighted(), Some(3));
        assert_eq!(req(&mut c, &i).0.turn, [0.0, 0.0]);
        assert!(c.slot_actions(&i).is_empty());
        i.end_frame();
        stick(&mut i, 0.0, 0.0);
        pad(&mut i, GamepadButton::LeftShoulder, false);
        c.wheel_frame(&i, all);
        assert!(!c.wheel.is_open());
        assert_eq!(c.slot_actions(&i), [SlotAction::Key(3)]);
        i.end_frame();
        c.wheel_frame(&i, all);
        assert!(c.slot_actions(&i).is_empty(), "once");
        // Closed, the right stick looks again.
        stick(&mut i, 0.9, 0.0);
        assert_eq!(req(&mut c, &i).0.turn, [0.9, 0.0]);
        i.end_frame();
        // A screen taking the gamepad closes it; released after, nothing.
        pad(&mut i, GamepadButton::LeftShoulder, true);
        stick(&mut i, 0.0, -1.0);
        c.wheel_frame(&i, all);
        assert_eq!(c.wheel.highlighted(), Some(1));
        i.end_frame();
        c.keys_only = Some(Vec::new());
        c.wheel_frame(&i, all);
        assert!(!c.wheel.is_open());
        c.keys_only = None;
        i.end_frame();
        pad(&mut i, GamepadButton::LeftShoulder, false);
        c.wheel_frame(&i, all);
        assert!(c.slot_actions(&i).is_empty());
        i.end_frame();
        // LB + RS click: night vision, the wheel closed without a choice.
        pad(&mut i, GamepadButton::LeftShoulder, true);
        c.wheel_frame(&i, all);
        i.end_frame();
        pad(&mut i, GamepadButton::RightStick, true);
        c.wheel_frame(&i, all);
        assert!(c.night_vision_pressed(&i));
        assert!(!c.wheel.is_open());
        i.end_frame();
        pad(&mut i, GamepadButton::LeftShoulder, false);
        c.wheel_frame(&i, all);
        assert!(c.slot_actions(&i).is_empty());
    }

    /// docs/behavior/weapon-reloading.md 3.1, 5: `wpn_reload` and `wpn_next`
    /// presses by the bindings, `wpn_reload` by the gamepad's right
    /// shoulder (gamepad-layout.md 2), also with the left shoulder held
    /// for the weapon wheel, and the touch Reload and Ammo type buttons;
    /// releases do nothing.
    #[test]
    fn reload_actions_follow_the_bindings_the_gamepad_and_touch() {
        use WeaponAction::*;
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind wpn_reload kR\nbind wpn_next kY\n"]);
        let mut i = Input::new();
        let pad =
            |i: &mut Input, button, pressed| i.handle(Event::GamepadButton { button, pressed });
        let touch =
            |i: &mut Input, button, pressed| i.handle(Event::TouchButton { button, pressed });
        key(&mut i, Key::R, true);
        key(&mut i, Key::Y, true);
        pad(&mut i, GamepadButton::RightShoulder, true);
        touch(&mut i, TouchButton::Reload, true);
        touch(&mut i, TouchButton::AmmoType, true);
        assert_eq!(
            c.fire_actions(&i),
            [Reload, NextPress, Reload, Reload, NextPress]
        );
        i.end_frame();
        key(&mut i, Key::R, false);
        key(&mut i, Key::Y, false);
        pad(&mut i, GamepadButton::RightShoulder, false);
        touch(&mut i, TouchButton::Reload, false);
        assert!(c.fire_actions(&i).is_empty(), "releases");
        i.end_frame();
        pad(&mut i, GamepadButton::LeftShoulder, true);
        pad(&mut i, GamepadButton::RightShoulder, true);
        assert_eq!(c.fire_actions(&i), [Reload], "with the wheel open");
    }

    /// docs/behavior/throwing-hands.md 5.1, active-slot.md 7: `wpn_zoom`'s
    /// presses and releases and `wpn_next`'s presses by the bindings, the
    /// gamepad's left trigger (Aim) and the touch Throw and Grenade type
    /// buttons.
    #[test]
    fn throw_actions_follow_the_bindings_the_gamepad_and_touch() {
        use WeaponAction::*;
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind wpn_zoom kZ\nbind wpn_next kX\n"]);
        let mut i = Input::new();
        let trigger = |i: &mut Input, value| {
            i.handle(Event::GamepadAxis {
                axis: GamepadAxis::LeftTrigger,
                value,
            })
        };
        let touch =
            |i: &mut Input, button, pressed| i.handle(Event::TouchButton { button, pressed });
        key(&mut i, Key::Z, true);
        key(&mut i, Key::X, true);
        trigger(&mut i, 0.6);
        touch(&mut i, TouchButton::Throw, true);
        touch(&mut i, TouchButton::GrenadeType, true);
        assert_eq!(
            c.fire_actions(&i),
            [ZoomPress, NextPress, ZoomPress, ZoomPress, NextPress]
        );
        i.end_frame();
        assert!(c.fire_actions(&i).is_empty(), "held, not pressed");
        key(&mut i, Key::Z, false);
        key(&mut i, Key::X, false);
        trigger(&mut i, 0.0);
        touch(&mut i, TouchButton::Throw, false);
        assert_eq!(c.fire_actions(&i), [ZoomRelease, ZoomRelease, ZoomRelease]);
        i.end_frame();
        // Under a screen: releases only.
        c.keys_only = Some(vec![]);
        trigger(&mut i, 0.6);
        touch(&mut i, TouchButton::Throw, true);
        assert!(c.fire_actions(&i).is_empty());
        i.end_frame();
        trigger(&mut i, 0.0);
        assert_eq!(c.fire_actions(&i), [ZoomRelease]);
    }

    /// docs/behavior/weapon-zoom.md 2: the keys bound to `wpn_zoom_inc` and
    /// `wpn_zoom_dec` step on press and release alike; the touch Aim button
    /// holds `wpn_zoom`, Zoom in and Zoom out press the steps.
    #[test]
    fn zoom_actions_follow_the_bindings_and_touch() {
        use WeaponAction::*;
        let mut c = controls();
        c.bindings = Bindings::read(&[DEFAULTS, b"bind wpn_zoom_inc kZ\nbind wpn_zoom_dec kX\n"]);
        let mut i = Input::new();
        let touch =
            |i: &mut Input, button, pressed| i.handle(Event::TouchButton { button, pressed });
        key(&mut i, Key::Z, true);
        key(&mut i, Key::X, true);
        touch(&mut i, TouchButton::Aim, true);
        touch(&mut i, TouchButton::ZoomIn, true);
        touch(&mut i, TouchButton::ZoomOut, true);
        assert_eq!(
            c.fire_actions(&i),
            [ZoomInc, ZoomDec, ZoomPress, ZoomInc, ZoomDec]
        );
        i.end_frame();
        key(&mut i, Key::Z, false);
        touch(&mut i, TouchButton::Aim, false);
        touch(&mut i, TouchButton::ZoomIn, false);
        assert_eq!(c.fire_actions(&i), [ZoomInc, ZoomRelease]);
    }

    /// docs/behavior/knife.md 2: the touch Second attack button holds
    /// `wpn_zoom`, the knife's second attack.
    #[test]
    fn the_second_attack_button_holds_wpn_zoom() {
        use WeaponAction::*;
        let mut c = controls();
        let mut i = Input::new();
        let touch =
            |i: &mut Input, button, pressed| i.handle(Event::TouchButton { button, pressed });
        touch(&mut i, TouchButton::SecondAttack, true);
        assert_eq!(c.fire_actions(&i), [ZoomPress]);
        i.end_frame();
        touch(&mut i, TouchButton::SecondAttack, false);
        assert_eq!(c.fire_actions(&i), [ZoomRelease]);
    }
}
