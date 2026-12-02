// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Platform-free state machine, layout geometry, console key strip, draw
//! primitives, and test snapshot for the on-screen touch controls.
//!
//! Coordinates arrive in `<canvas id="view">` CSS pixels (`[0..width,
//! 0..height]`, always laid out in landscape; on upright portrait phones CSS
//! rotates the canvas 90° clockwise and `turned` is `true`).

use std::collections::HashMap;

use serde::Serialize;

use crate::app::App;
pub use crate::controls::{
    LOCK_MIN_REACH, LOCK_RADIUS, LOCK_REACH, SPRINT_CONE, SPRINT_RIM, SPRINT_RIM_EXIT,
};
use crate::core::input::{CursorButton, Event, Key, STICK_REACH, TouchButton, UI_HEIGHT};

/// Safe-area margin from the viewport edges, CSS pixels.
pub const EDGE: f32 = 16.0;
/// Full deflection radius of the move stick, CSS pixels.
pub const STICK_RADIUS: f32 = 56.0;
/// Diameter of the move stick's knob disc, CSS pixels.
pub const KNOB_SIZE: f32 = 48.0;
/// Outer square size of the segmented sprint ring around the stick, CSS pixels.
pub const SEGMENTS_SIZE: f32 = 2.0 * STICK_RADIUS + 6.0;
/// Unscaled square size of the sprint-lock target, CSS pixels.
pub const LOCK_TARGET_SIZE: f32 = 44.0;
/// Square size of the sprint ahead double-chevron hint, CSS pixels.
pub const SPRINT_HINT_SIZE: f32 = 22.0;
/// Offset from `(safe.left + EDGE, height - safe.bottom - EDGE)` to the resting
/// stick centre, CSS pixels.
pub const STICK_REST_OFFSET: f32 = 64.0;
/// Maximum stick deflection reported per axis, in stick radii.
pub const STICK_MAX_REACH: f32 = STICK_REACH;
/// Travel threshold before a touch on Jump or Crouch begins looking or swiping,
/// CSS pixels.
pub const BUTTON_DRAG: f32 = 10.0;
/// Exponential smoothing window for look drag speed, milliseconds.
pub const LOOK_SMOOTH_MS: f64 = 75.0;
/// Idle duration without a touch before controls begin fading, milliseconds.
pub const IDLE_MS: f64 = 4000.0;
/// Duration of the linear idle opacity ramp (`1.0 -> IDLE_ALPHA`), milliseconds.
pub const FADE_MS: f64 = 600.0;
/// Opacity of faded controls when idle.
pub const IDLE_ALPHA: f32 = 0.6;
/// Cosine of 35°: downward cone within which a drag from Crouch triggers the
/// low crouch.
pub const SWIPE_CONE: f32 = 0.819_152_06;

/// Trackpad emulation (#1359, #1382): the longest touch that is a tap,
/// milliseconds: libinput's tap timeout (`DEFAULT_TAP_TIMEOUT_PERIOD`,
/// documented in its source); Apple and Microsoft publish none.
pub const TAP_MS: f64 = 180.0;
/// Trackpad emulation: the travel past which a touch slides instead of
/// tapping, CSS pixels: libinput's 1.3 mm (`DEFAULT_TAP_MOVE_THRESHOLD`,
/// documented in its source) at about 153 CSS px an inch (believed).
pub const TAP_SLOP: f32 = 8.0;
/// Trackpad emulation: how long a tap's left button stays held after it,
/// awaiting the touch that makes it a drag, milliseconds: libinput's for a
/// one-finger tap (`DEFAULT_DRAG_TIMEOUT_PERIOD_BASE` 160 plus
/// `_PERFINGER` 20, documented in its source).
pub const TAP_DRAG_MS: f64 = 180.0;
/// Trackpad emulation: two fingers' mean vertical travel per wheel step,
/// CSS pixels: xf86-input-libinput's default of 15 libinput units a wheel
/// click (`SCROLL_INCREMENT`, documented in its source), its finger travel
/// after libinput's touchpad scroll filter (1,000 units an inch times
/// 0.9 × 0.2968) 1.43 mm, at about 153 CSS px an inch (believed).
pub const WHEEL_STEP_PX: f32 = 8.6;
/// Trackpad emulation's pinch (#1360): the most it magnifies the picture
/// (our value, as the ergonomic mode's pinch had, #807).
pub const MAX_ZOOM: f32 = 4.0;
/// Trackpad emulation's gain at or below [`TRACK_SLOW_SPEED`]: the cursor's
/// travel per finger travel, in picture heights per canvas height. Fitted to
/// macOS's default trackpad curve (#1382, docs/architecture/input.md): its
/// pointer's screen heights per trackpad height.
pub const TRACK_GAIN_SLOW: f32 = 0.32;
/// Trackpad emulation's gain at or above [`TRACK_FAST_SPEED`] (fitted to
/// macOS's, as [`TRACK_GAIN_SLOW`]).
pub const TRACK_GAIN_FAST: f32 = 2.9;
/// Finger speed up to which the slow gain holds, CSS pixels a second (fitted
/// to macOS's curve, which rises from rest).
pub const TRACK_SLOW_SPEED: f32 = 0.0;
/// Finger speed from which the fast gain holds, CSS pixels a second:
/// macOS's fitted 550 mm/s at about 153 CSS px an inch (believed).
pub const TRACK_FAST_SPEED: f32 = 3300.0;

/// Trackpad emulation's acceleration (#1359): the gain at a finger speed of
/// `speed` CSS pixels a second, rising linearly from [`TRACK_GAIN_SLOW`] to
/// [`TRACK_GAIN_FAST`] between [`TRACK_SLOW_SPEED`] and
/// [`TRACK_FAST_SPEED`], a fit to macOS's default trackpad curve (#1382).
pub fn trackpad_gain(speed: f32) -> f32 {
    let t = (speed - TRACK_SLOW_SPEED) / (TRACK_FAST_SPEED - TRACK_SLOW_SPEED);
    if t.is_nan() {
        return TRACK_GAIN_SLOW;
    }
    TRACK_GAIN_SLOW + (TRACK_GAIN_FAST - TRACK_GAIN_SLOW) * t.clamp(0.0, 1.0)
}

/// Full touch-target height of the console key strip, CSS pixels.
pub const CONSOLE_STRIP_HEIGHT: f32 = 44.0;
/// Drawn height of each keycap inside the 44 px strip bar, CSS pixels.
pub const CONSOLE_KEY_CAP_HEIGHT: f32 = 30.0;
/// Horizontal gap between adjacent console strip keys, CSS pixels.
pub const CONSOLE_STRIP_GAP: f32 = 4.0;
/// Minimum horizontal padding at the left and right ends of the console strip,
/// CSS pixels.
pub const CONSOLE_STRIP_MIN_PAD: f32 = 8.0;

/// Scale factor of a held touch button (`style.css`: `scale(0.92)`).
pub const BUTTON_DOWN_SCALE: f32 = 0.92;
/// Scale factor of the sprint-lock target when past the rim or locked.
pub const LOCK_TARGET_PAST_SCALE: f32 = 1.15;

/// Physical screen safe-area insets in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl SafeInsets {
    /// Maps physical screen insets into the canvas's landscape CSS-pixel frame.
    /// When `turned` (`90°` CW rotation on upright portrait phones), the
    /// canvas's top is the physical screen's right and its left is the physical
    /// screen's top (`style.css`).
    pub fn in_canvas_frame(self, turned: bool) -> Self {
        if turned {
            Self {
                top: self.right,
                right: self.bottom,
                bottom: self.left,
                left: self.top,
            }
        } else {
            self
        }
    }
}

/// Physical screen visual viewport (`window.visualViewport`) in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VisualViewport {
    pub offset_left: f32,
    pub offset_top: f32,
    pub width: f32,
    pub height: f32,
}

/// Viewport and safe-area geometry for `<canvas id="view">`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportLayout {
    /// Canvas width in CSS pixels (landscape: `width >= height`).
    pub width: f32,
    /// Canvas height in CSS pixels.
    pub height: f32,
    /// Device pixel ratio (`window.devicePixelRatio`).
    pub dpr: f32,
    /// `true` when CSS rotates `<canvas id="view">` 90° clockwise on an upright
    /// portrait phone.
    pub turned: bool,
    /// Safe-area insets in physical screen CSS pixels.
    pub physical_insets: SafeInsets,
    /// Active visual viewport in physical screen CSS pixels (`None` defaults to
    /// the full physical screen).
    pub visual_viewport: Option<VisualViewport>,
}

impl Default for ViewportLayout {
    fn default() -> Self {
        Self {
            width: 1024.0,
            height: 768.0,
            dpr: 1.0,
            turned: false,
            physical_insets: SafeInsets::default(),
            visual_viewport: None,
        }
    }
}

impl ViewportLayout {
    /// Safe-area insets rotated into the canvas's landscape CSS-pixel frame.
    pub fn canvas_insets(&self) -> SafeInsets {
        self.physical_insets.in_canvas_frame(self.turned)
    }

    /// Physical screen `[width, height]` in CSS pixels.
    pub fn physical_size(&self) -> [f32; 2] {
        if self.turned {
            [self.height, self.width]
        } else {
            [self.width, self.height]
        }
    }

    /// Effective physical visual viewport, defaulting to the full physical
    /// screen when `visual_viewport` is `None`.
    pub fn effective_visual_viewport(&self) -> VisualViewport {
        self.visual_viewport.unwrap_or_else(|| {
            let [width, height] = self.physical_size();
            VisualViewport {
                offset_left: 0.0,
                offset_top: 0.0,
                width,
                height,
            }
        })
    }

    /// Resting centre `[x, y]` of the move stick in canvas CSS pixels.
    pub fn stick_rest_centre(&self) -> [f32; 2] {
        let safe = self.canvas_insets();
        [
            safe.left + EDGE + STICK_REST_OFFSET,
            self.height - safe.bottom - EDGE - STICK_REST_OFFSET,
        ]
    }

    /// Bounding rectangle `[x, y, size, size]` of `button` in canvas CSS
    /// pixels; `menu_visible` shifts `Console` right of `Menu` when `Menu` is
    /// also shown (`View::Level` or `View::Cursor`).
    pub fn button_rect(&self, button: ButtonId, menu_visible: bool) -> [f32; 4] {
        let safe = self.canvas_insets();
        let w = self.width;
        let h = self.height;
        match button {
            ButtonId::Menu => [safe.left + EDGE, safe.top + EDGE, 44.0, 44.0],
            ButtonId::Console => {
                let x = if menu_visible {
                    safe.left + EDGE + 56.0
                } else {
                    safe.left + EDGE
                };
                [x, safe.top + EDGE, 44.0, 44.0]
            }
            ButtonId::Inventory => [w - safe.right - EDGE - 44.0, safe.top + EDGE, 44.0, 44.0],
            ButtonId::Pda => [
                w - safe.right - EDGE - 56.0 - 44.0,
                safe.top + EDGE,
                44.0,
                44.0,
            ],
            ButtonId::Torch => [
                w - safe.right - EDGE - 112.0 - 44.0,
                safe.top + EDGE,
                44.0,
                44.0,
            ],
            ButtonId::NightVision => [
                w - safe.right - EDGE - 168.0 - 44.0,
                safe.top + EDGE,
                44.0,
                44.0,
            ],
            ButtonId::Use => [
                w - safe.right - EDGE - 8.0 - 64.0,
                h - safe.bottom - EDGE - 100.0 - 64.0,
                64.0,
                64.0,
            ],
            ButtonId::Jump => [
                w - safe.right - EDGE - 80.0,
                h - safe.bottom - EDGE - 80.0,
                80.0,
                80.0,
            ],
            ButtonId::Crouch => [
                w - safe.right - EDGE - 100.0 - 64.0,
                h - safe.bottom - EDGE - 4.0 - 64.0,
                64.0,
                64.0,
            ],
            // Left of Night vision in the top row.
            ButtonId::Medkit => [
                w - safe.right - EDGE - 224.0 - 44.0,
                safe.top + EDGE,
                44.0,
                44.0,
            ],
            ButtonId::Bandage => [
                w - safe.right - EDGE - 280.0 - 44.0,
                safe.top + EDGE,
                44.0,
                44.0,
            ],
            // Above Crouch, left of Use (our design).
            ButtonId::Fire => [
                w - safe.right - EDGE - 92.0 - 80.0,
                h - safe.bottom - EDGE - 92.0 - 80.0,
                80.0,
                80.0,
            ],
            // Above Use.
            ButtonId::FireMode => [
                w - safe.right - EDGE - 18.0 - 44.0,
                h - safe.bottom - EDGE - 176.0 - 44.0,
                44.0,
                44.0,
            ],
            // Left of Fire mode, above Fire.
            ButtonId::Reload => [
                w - safe.right - EDGE - 74.0 - 44.0,
                h - safe.bottom - EDGE - 176.0 - 44.0,
                44.0,
                44.0,
            ],
            // Left of Reload.
            ButtonId::AmmoType => [
                w - safe.right - EDGE - 130.0 - 44.0,
                h - safe.bottom - EDGE - 176.0 - 44.0,
                44.0,
                44.0,
            ],
            // Left of Fire, level with Use.
            ButtonId::Throw => [
                w - safe.right - EDGE - 184.0 - 64.0,
                h - safe.bottom - EDGE - 100.0 - 64.0,
                64.0,
                64.0,
            ],
            // Where Ammo type is for a weapon (never shown together).
            ButtonId::GrenadeType => [
                w - safe.right - EDGE - 130.0 - 44.0,
                h - safe.bottom - EDGE - 176.0 - 44.0,
                44.0,
                44.0,
            ],
            // Where Throw is for a throwable (never shown together).
            ButtonId::Aim | ButtonId::SecondAttack => [
                w - safe.right - EDGE - 184.0 - 64.0,
                h - safe.bottom - EDGE - 100.0 - 64.0,
                64.0,
                64.0,
            ],
            // Where Fire mode and Reload are (the binoculars have
            // neither).
            ButtonId::ZoomIn => [
                w - safe.right - EDGE - 18.0 - 44.0,
                h - safe.bottom - EDGE - 176.0 - 44.0,
                44.0,
                44.0,
            ],
            ButtonId::ZoomOut => [
                w - safe.right - EDGE - 74.0 - 44.0,
                h - safe.bottom - EDGE - 176.0 - 44.0,
                44.0,
                44.0,
            ],
            // A second row under the top row, slot 6 under Inventory.
            ButtonId::Slot1
            | ButtonId::Slot2
            | ButtonId::Slot3
            | ButtonId::Slot4
            | ButtonId::Slot5
            | ButtonId::Slot6 => {
                let key = button.slot_key().unwrap_or(6);
                [
                    w - safe.right - EDGE - 44.0 - f32::from(6 - key) * 56.0,
                    safe.top + EDGE + 56.0,
                    44.0,
                    44.0,
                ]
            }
        }
    }

    /// Maps a physical screen CSS-pixel rectangle `[px, py, pw, ph]` into the
    /// canvas's `[0..width, 0..height]` CSS-pixel frame.
    pub fn physical_rect_to_canvas(&self, [px, py, pw, ph]: [f32; 4]) -> [f32; 4] {
        if self.turned {
            [py, self.height - (px + pw), ph, pw]
        } else {
            [px, py, pw, ph]
        }
    }

    /// Computes the sprint-lock target's centre `[cx, cy]` (in stick radii,
    /// `+y` down) for a move stick centred at `[x0, y0]` in canvas CSS pixels:
    /// straight ahead at [`LOCK_REACH`], stepping closer down to
    /// [`LOCK_MIN_REACH`] where near the top edge, else turning clockwise in
    /// `15°` steps up to `135°`.
    pub fn aim(&self, [x0, y0]: [f32; 2]) -> [f32; 2] {
        let safe = self.canvas_insets();
        let hit = LOCK_RADIUS * STICK_RADIUS;
        let top = safe.top + EDGE;
        let right = self.width - safe.right - EDGE;
        let bottom = self.height - safe.bottom - EDGE;
        let fits = |[x, y]: [f32; 2]| y - hit >= top && y + hit <= bottom && x + hit <= right;

        let mut degrees = 0;
        while degrees <= 135 {
            let turn = (degrees as f32).to_radians();
            let toward = [turn.sin(), -turn.cos()];
            let mut step = 0;
            loop {
                let reach = LOCK_REACH - step as f32 * 0.05;
                if reach < LOCK_MIN_REACH - 1e-5 {
                    break;
                }
                let centre = [toward[0] * reach, toward[1] * reach];
                if fits([x0 + centre[0] * STICK_RADIUS, y0 + centre[1] * STICK_RADIUS]) {
                    return centre;
                }
                step += 1;
            }
            degrees += 15;
        }
        let turn = 135.0_f32.to_radians();
        [turn.sin() * LOCK_MIN_REACH, -turn.cos() * LOCK_MIN_REACH]
    }
}

/// All on-screen round buttons across level, cursor, PDA, and menu-console
/// states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonId {
    Menu,
    Console,
    Inventory,
    Pda,
    Torch,
    NightVision,
    Use,
    Jump,
    Crouch,
    /// The slot keys `wpn_1` … `wpn_6` (docs/behavior/active-slot.md 4).
    Slot1,
    Slot2,
    Slot3,
    Slot4,
    Slot5,
    Slot6,
    /// `use_medkit` and `use_bandage` (active-slot.md 9).
    Medkit,
    Bandage,
    /// `wpn_fire`, held while touched (weapon-firing.md 2.2).
    Fire,
    /// `wpn_firemode_next` (weapon-firing.md 5.2).
    FireMode,
    /// `wpn_reload` (weapon-reloading.md 3.1).
    Reload,
    /// `wpn_next`, the next ammunition type (weapon-reloading.md 5).
    AmmoType,
    /// `wpn_zoom`, held while touched (throwing-hands.md 5.1).
    Throw,
    /// `wpn_next` (active-slot.md 7).
    GrenadeType,
    /// `wpn_zoom`, held while touched (weapon-zoom.md 2).
    Aim,
    /// `wpn_zoom_inc` (weapon-zoom.md 3.2).
    ZoomIn,
    /// `wpn_zoom_dec`.
    ZoomOut,
    /// `wpn_zoom` with the knife in the hands, held while touched: its
    /// second attack (knife.md 2).
    SecondAttack,
}

impl ButtonId {
    pub const ALL: [ButtonId; 27] = [
        ButtonId::Menu,
        ButtonId::Console,
        ButtonId::Inventory,
        ButtonId::Pda,
        ButtonId::Torch,
        ButtonId::NightVision,
        ButtonId::Use,
        ButtonId::Jump,
        ButtonId::Crouch,
        ButtonId::Slot1,
        ButtonId::Slot2,
        ButtonId::Slot3,
        ButtonId::Slot4,
        ButtonId::Slot5,
        ButtonId::Slot6,
        ButtonId::Medkit,
        ButtonId::Bandage,
        ButtonId::Fire,
        ButtonId::FireMode,
        ButtonId::Reload,
        ButtonId::AmmoType,
        ButtonId::Throw,
        ButtonId::GrenadeType,
        ButtonId::Aim,
        ButtonId::ZoomIn,
        ButtonId::ZoomOut,
        ButtonId::SecondAttack,
    ];

    /// The slot key `wpn_<n>` of a slot button, `n` 1 … 6.
    pub fn slot_key(self) -> Option<u8> {
        match self {
            ButtonId::Slot1 => Some(1),
            ButtonId::Slot2 => Some(2),
            ButtonId::Slot3 => Some(3),
            ButtonId::Slot4 => Some(4),
            ButtonId::Slot5 => Some(5),
            ButtonId::Slot6 => Some(6),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ButtonId::Menu => "menu",
            ButtonId::Console => "console",
            ButtonId::Inventory => "inventory",
            ButtonId::Pda => "pda",
            ButtonId::Torch => "torch",
            ButtonId::NightVision => "night_vision",
            ButtonId::Use => "use",
            ButtonId::Jump => "jump",
            ButtonId::Crouch => "crouch",
            ButtonId::Slot1 => "slot_1",
            ButtonId::Slot2 => "slot_2",
            ButtonId::Slot3 => "slot_3",
            ButtonId::Slot4 => "slot_4",
            ButtonId::Slot5 => "slot_5",
            ButtonId::Slot6 => "slot_6",
            ButtonId::Medkit => "medkit",
            ButtonId::Bandage => "bandage",
            ButtonId::Fire => "fire",
            ButtonId::FireMode => "fire_mode",
            ButtonId::Reload => "reload",
            ButtonId::AmmoType => "ammo_type",
            ButtonId::Throw => "throw",
            ButtonId::GrenadeType => "grenade_type",
            ButtonId::Aim => "aim",
            ButtonId::ZoomIn => "zoom_in",
            ButtonId::ZoomOut => "zoom_out",
            ButtonId::SecondAttack => "second_attack",
        }
    }

    pub fn size(self) -> f32 {
        match self {
            ButtonId::Menu
            | ButtonId::Console
            | ButtonId::Inventory
            | ButtonId::Pda
            | ButtonId::Torch
            | ButtonId::NightVision
            | ButtonId::Slot1
            | ButtonId::Slot2
            | ButtonId::Slot3
            | ButtonId::Slot4
            | ButtonId::Slot5
            | ButtonId::Slot6
            | ButtonId::Medkit
            | ButtonId::Bandage
            | ButtonId::FireMode
            | ButtonId::Reload
            | ButtonId::AmmoType
            | ButtonId::GrenadeType
            | ButtonId::ZoomIn
            | ButtonId::ZoomOut => 44.0,
            ButtonId::Use
            | ButtonId::Crouch
            | ButtonId::Throw
            | ButtonId::Aim
            | ButtonId::SecondAttack => 64.0,
            ButtonId::Jump | ButtonId::Fire => 80.0,
        }
    }
}

/// One key in the 7-key console strip shown above the on-screen keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConsoleStripKey {
    pub key: Key,
    pub name: &'static str,
    pub label: &'static str,
}

/// The 7 keys of the console key strip, in left-to-right physical order.
pub const CONSOLE_STRIP_KEYS: [ConsoleStripKey; 7] = [
    ConsoleStripKey {
        key: Key::Escape,
        name: "escape",
        label: "Esc",
    },
    ConsoleStripKey {
        key: Key::Tab,
        name: "tab",
        label: "Tab",
    },
    ConsoleStripKey {
        key: Key::Up,
        name: "up",
        label: "↑",
    },
    ConsoleStripKey {
        key: Key::Down,
        name: "down",
        label: "↓",
    },
    ConsoleStripKey {
        key: Key::PageUp,
        name: "page_up",
        label: "PgUp",
    },
    ConsoleStripKey {
        key: Key::PageDown,
        name: "page_down",
        label: "PgDn",
    },
    ConsoleStripKey {
        key: Key::Insert,
        name: "insert",
        label: "Paste",
    },
];

/// Orientation of the console strip in canvas CSS space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StripOrientation {
    /// Landscape (`!turned`): horizontal bar, upright glyphs.
    Upright,
    /// Upright portrait (`turned`): vertical bar in canvas space, labels
    /// rotated `-90°` counter-clockwise so the canvas's `+90°` CW CSS rotation
    /// presents them upright above the physical keyboard.
    TurnedCounterClockwise,
}

/// Active view of the main touch controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Hidden,
    Level,
    Cursor,
    Pda,
}

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Hidden => "hidden",
            View::Level => "level",
            View::Cursor => "cursor",
            View::Pda => "pda",
        }
    }
}

/// Engine and page state synchronized into [`TouchControls`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineControlState {
    pub capture: bool,
    /// An `immersive-vr` session owns the screen: no touch controls.
    pub xr: bool,
    pub level: bool,
    pub crouch: bool,
    pub low: bool,
    pub sprint: bool,
    pub lock: bool,
    pub torch: Option<bool>,
    pub night_vision: Option<bool>,
    pub pda: bool,
    pub usable: bool,
    /// The slot buttons 1 … 6: `None` hidden, else whether lit.
    pub slots: [Option<bool>; 6],
    pub medkit: bool,
    pub bandage: bool,
    /// The Fire button: the item in the hands is a weapon that fires.
    pub fire: bool,
    /// The Fire mode button: that weapon has fire modes.
    pub fire_mode: bool,
    /// The Reload button: that weapon has a magazine.
    pub reload: bool,
    /// The Ammo type button: that weapon lists more than one ammunition
    /// type.
    pub ammo_type: bool,
    /// The Throw button: a grenade or the bolt is in the hands.
    pub throw: bool,
    /// The Aim button: the weapon in the hands zooms.
    pub aim: bool,
    /// The Second attack button: the knife is in the hands.
    pub second_attack: bool,
    /// The Zoom in and Zoom out buttons: the binoculars are zoomed.
    pub zoom_steps: bool,
    /// The Grenade type button: a grenade is in the hands and the backpack
    /// holds one of another section.
    pub grenade_type: bool,
    pub cursor_shown: bool,
    pub console_open: bool,
    pub console_opens_over_menu: bool,
    pub console_focused: bool,
    pub over_text_field: bool,
}

impl EngineControlState {
    /// Builds [`EngineControlState`] from [`App`] and platform state.
    pub fn from_app(
        app: &App,
        capture: bool,
        xr: bool,
        console_focused: bool,
        over_text_field: bool,
    ) -> Self {
        let lc = app.level_controls();
        Self {
            capture,
            xr,
            level: lc.is_some(),
            crouch: lc.is_some_and(|c| c.crouch),
            low: lc.is_some_and(|c| c.low_crouch),
            sprint: lc.is_some_and(|c| c.sprint),
            lock: lc.is_some_and(|c| c.sprint_lock),
            torch: lc.and_then(|c| c.torch),
            night_vision: lc.and_then(|c| c.night_vision),
            pda: app.pda_over_level(),
            usable: lc.is_some_and(|c| c.usable),
            slots: lc.map_or([None; 6], |c| c.slot_buttons.slots),
            medkit: lc.is_some_and(|c| c.slot_buttons.medkit),
            bandage: lc.is_some_and(|c| c.slot_buttons.bandage),
            fire: lc.is_some_and(|c| c.slot_buttons.fire),
            fire_mode: lc.is_some_and(|c| c.slot_buttons.fire_mode),
            reload: lc.is_some_and(|c| c.slot_buttons.reload),
            ammo_type: lc.is_some_and(|c| c.slot_buttons.ammo_type),
            throw: lc.is_some_and(|c| c.slot_buttons.throw),
            grenade_type: lc.is_some_and(|c| c.slot_buttons.grenade_type),
            aim: lc.is_some_and(|c| c.slot_buttons.aim),
            second_attack: lc.is_some_and(|c| c.slot_buttons.second_attack),
            zoom_steps: lc.is_some_and(|c| c.slot_buttons.zoom_steps),
            cursor_shown: app.cursor_shown(),
            console_open: app.console_open(),
            console_opens_over_menu: app.console_opens_over_menu(),
            console_focused,
            over_text_field,
        }
    }
}

/// Pointer device kind (`PointerEvent.pointerType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Touch,
    Pen,
    Mouse,
}

/// Pointer lifecycle phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// Synchronous user-gesture side effect requested on pointer lift or `touchend`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationHint {
    /// Focus `#text-entry` if the cursor is over the save-game name field.
    FocusText,
    /// Focus `#console-entry` to raise the device's on-screen keyboard.
    FocusConsole,
    /// Read `navigator.clipboard.readText()` and paste into the open console.
    PasteClipboard,
}

/// Result of feeding one pointer event to [`TouchControls::on_pointer`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PointerOutcome {
    /// `true` when owned by the touch controls or console overlay
    /// (`preventDefault()`, do not run mouse/direct-touch fallback).
    pub consumed: bool,
    /// Engine input events produced by this pointer transition, in order.
    pub events: Vec<Event>,
    /// Immediate user-activation side effect for this event handler (`Up`).
    pub activation: Option<ActivationHint>,
}

/// Rim colour state of a button or stick knob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonRim {
    /// Default HUD grey (`rgba(grey, 0.7)` on buttons, `0.85` on knob).
    Grey,
    /// Active toggle or held stick (`rgb(teal_hi)`).
    TealHi,
    /// Pressed down or on sprint-lock target (`#fff`).
    White,
}

/// Rim state of the move stick's outer 112 px base ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickBaseRim {
    Grey,
    TealHi,
    /// Hidden while `past || locked` (the segmented ring shows instead).
    Hidden,
}

/// Tint role of a button glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphColor {
    Grey,
    Teal,
    TealHi,
}

/// Glyph variant drawn inside a [`ButtonDraw`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonGlyph {
    Menu,
    Console,
    Inventory,
    Pda,
    TorchOff,
    TorchOn,
    NightOff,
    NightOn,
    Use,
    Jump,
    CrouchNormal,
    CrouchOn,
    CrouchLow,
    /// A slot button's number, `wpn_<n>`'s.
    Slot(u8),
    /// The same, lit: the active slot.
    SlotOn(u8),
    Medkit,
    Bandage,
    Fire,
    FireMode,
    Reload,
    AmmoType,
    Throw,
    GrenadeType,
    Aim,
    ZoomIn,
    ZoomOut,
    SecondAttack,
}

impl ButtonGlyph {
    /// Unscaled `[width, height]` of the glyph inside its button in CSS pixels.
    pub fn size_css(self) -> [f32; 2] {
        match self {
            ButtonGlyph::Menu => [44.0 * 0.5, 44.0 * 0.5],
            ButtonGlyph::Console | ButtonGlyph::Inventory => [44.0 * 0.56, 44.0 * 0.56],
            ButtonGlyph::Pda => [44.0 * 0.7, 44.0 * 0.35],
            ButtonGlyph::TorchOff | ButtonGlyph::TorchOn => [44.0 * 0.58, 44.0 * 0.58],
            ButtonGlyph::NightOff | ButtonGlyph::NightOn => [44.0 * 0.74, 44.0 * 0.37],
            ButtonGlyph::Use => [64.0 * 0.56, 64.0 * 0.56],
            ButtonGlyph::Jump => [80.0 * 0.56, 80.0 * 0.56],
            ButtonGlyph::CrouchNormal | ButtonGlyph::CrouchOn | ButtonGlyph::CrouchLow => {
                [64.0 * 0.62, 64.0 * 0.62]
            }
            // The console strip's labels at 1.5 times their size.
            ButtonGlyph::Slot(_) | ButtonGlyph::SlotOn(_) => [12.0, 21.0],
            ButtonGlyph::Medkit
            | ButtonGlyph::Bandage
            | ButtonGlyph::FireMode
            | ButtonGlyph::Reload
            | ButtonGlyph::AmmoType
            | ButtonGlyph::GrenadeType
            | ButtonGlyph::ZoomIn
            | ButtonGlyph::ZoomOut => [44.0 * 0.56, 44.0 * 0.56],
            ButtonGlyph::Throw | ButtonGlyph::Aim | ButtonGlyph::SecondAttack => {
                [64.0 * 0.56, 64.0 * 0.56]
            }
            ButtonGlyph::Fire => [80.0 * 0.56, 80.0 * 0.56],
        }
    }

    pub fn color(self) -> GlyphColor {
        match self {
            ButtonGlyph::Menu
            | ButtonGlyph::Console
            | ButtonGlyph::Inventory
            | ButtonGlyph::Pda
            | ButtonGlyph::TorchOff
            | ButtonGlyph::NightOff
            | ButtonGlyph::Slot(_)
            | ButtonGlyph::Medkit
            | ButtonGlyph::Bandage
            | ButtonGlyph::FireMode
            | ButtonGlyph::Reload
            | ButtonGlyph::AmmoType
            | ButtonGlyph::GrenadeType
            | ButtonGlyph::ZoomIn
            | ButtonGlyph::ZoomOut => GlyphColor::Grey,
            ButtonGlyph::Use
            | ButtonGlyph::Jump
            | ButtonGlyph::CrouchNormal
            | ButtonGlyph::Fire
            | ButtonGlyph::Throw
            | ButtonGlyph::Aim
            | ButtonGlyph::SecondAttack => GlyphColor::Teal,
            ButtonGlyph::TorchOn
            | ButtonGlyph::NightOn
            | ButtonGlyph::CrouchOn
            | ButtonGlyph::CrouchLow
            | ButtonGlyph::SlotOn(_) => GlyphColor::TealHi,
        }
    }
}

/// Edge gesture chevron shown while `Jump` or `Crouch` is held down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeChevron {
    Left,
    Right,
    Down,
}

const JUMP_CHEVRONS: [EdgeChevron; 2] = [EdgeChevron::Left, EdgeChevron::Right];
const CROUCH_CHEVRONS: [EdgeChevron; 3] =
    [EdgeChevron::Left, EdgeChevron::Right, EdgeChevron::Down];

/// Renderer-ready description of one visible round touch button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonDraw {
    pub id: ButtonId,
    pub rect: [f32; 4],
    pub centre: [f32; 2],
    pub radius: f32,
    pub scale: f32,
    pub opacity: f32,
    pub down: bool,
    /// `true` when toggle is engaged (`rgba(teal, 0.16)` tint fill).
    pub active: bool,
    pub rim: ButtonRim,
    pub glyph: ButtonGlyph,
    pub glyph_size: [f32; 2],
    pub glyph_color: GlyphColor,
    pub chevrons: &'static [EdgeChevron],
}

/// Renderer-ready description of the sprint chevrons and lock target above a
/// held or locked level stick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SprintLockDraw {
    pub hint_centre: [f32; 2],
    pub hint_size: f32,
    pub hint_angle_rad: f32,
    pub hint_lit: bool,
    pub target_centre: [f32; 2],
    pub target_size: f32,
    pub target_scale: f32,
    pub target_opacity: f32,
    /// `true` when `on_target || locked` (teal spot fill + pale sprint figure).
    pub target_lit: bool,
}

/// Renderer-ready description of the move stick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickDraw {
    pub centre: [f32; 2],
    pub radius: f32,
    pub opacity: f32,
    pub held: bool,
    pub past: bool,
    pub on_target: bool,
    pub locked: bool,
    pub base_rim: StickBaseRim,
    pub segments_shown: bool,
    pub segments_size: f32,
    pub knob_offset: [f32; 2],
    pub knob_size: f32,
    pub knob_disc_opacity: f32,
    pub knob_rim: ButtonRim,
    pub sprint_lock: Option<SprintLockDraw>,
}

/// Renderer-ready description of one key in the console key strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConsoleKeyDraw {
    pub key: Key,
    pub name: &'static str,
    pub label: &'static str,
    /// Full 44 px touch-target rectangle in canvas CSS pixels.
    pub rect: [f32; 4],
    /// Drawn 30 px keycap rectangle in canvas CSS pixels (inset by 7 px).
    pub cap_rect: [f32; 4],
    pub down: bool,
}

/// Renderer-ready description of the 7-key console strip.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleStripDraw {
    pub bar_rect: [f32; 4],
    pub orientation: StripOrientation,
    pub keys: [ConsoleKeyDraw; 7],
}

/// Complete renderer-ready overlay frame produced by [`TouchControls::draw`].
#[derive(Clone, Debug, PartialEq)]
pub struct TouchOverlayDraw {
    pub view: View,
    pub width: f32,
    pub height: f32,
    pub dpr: f32,
    pub turned: bool,
    pub idle_opacity: f32,
    pub console_lift: f32,
    /// The pinch's magnification of the game's picture (#1360), `1.0`
    /// unmagnified, about [`TouchOverlayDraw::zoom_focus`].
    pub zoom: f32,
    /// The picture's point the magnification keeps in place, as fractions
    /// of its width and height: the cursor's, which the caller fills in
    /// (`[0.5, 0.5]` from [`TouchControls::draw`]).
    pub zoom_focus: [f32; 2],
    pub stick: Option<StickDraw>,
    pub buttons: Vec<ButtonDraw>,
    pub console_strip: Option<ConsoleStripDraw>,
}

/// Serializable button entry in [`TouchControlsSnapshot`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ButtonSnapshot {
    pub name: &'static str,
    pub rect: [f32; 4],
    pub pressed: bool,
    pub down: bool,
    pub low: bool,
}

/// Serializable stick state in [`TouchControlsSnapshot`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StickSnapshot {
    pub rect: [f32; 4],
    pub held: bool,
    pub past: bool,
    pub on_target: bool,
    pub locked: bool,
    pub knob: [f32; 2],
    pub target_rect: [f32; 4],
}

/// Serializable console strip key entry in [`TouchControlsSnapshot`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConsoleKeySnapshot {
    pub key: &'static str,
    pub label: &'static str,
    pub rect: [f32; 4],
    pub down: bool,
}

/// Serializable console strip state in [`TouchControlsSnapshot`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConsoleStripSnapshot {
    pub shown: bool,
    pub rect: Option<[f32; 4]>,
    pub keys: Vec<ConsoleKeySnapshot>,
}

/// Serializable snapshot of [`TouchControls`] for the `touch_controls_state`
/// test operation.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TouchControlsSnapshot {
    pub touched: bool,
    pub live: bool,
    pub view: &'static str,
    pub pda_open: bool,
    pub faded: bool,
    pub console_lift: f32,
    /// The pinch's magnification of the picture (#1360), `1.0` unmagnified.
    pub zoom: f32,
    pub move_area: Option<[f32; 4]>,
    pub look_area: Option<[f32; 4]>,
    /// The surface of trackpad emulation (#1359): the whole canvas while
    /// the game's cursor shows (buttons on it keep their touches).
    pub trackpad_area: Option<[f32; 4]>,
    pub buttons: Vec<ButtonSnapshot>,
    pub stick: Option<StickSnapshot>,
    pub console_area: Option<[f32; 4]>,
    pub console_strip: ConsoleStripSnapshot,
}

impl TouchControlsSnapshot {
    pub fn button(&self, name: &str) -> Option<&ButtonSnapshot> {
        self.buttons.iter().find(|b| b.name == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ActiveStick {
    id: i32,
    origin: [f32; 2],
    centre: [f32; 2],
    centre_reach: f32,
    value: [f32; 2],
    past: bool,
    on_target: bool,
    preview: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LockedStick {
    origin: Option<[f32; 2]>,
    centre: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
struct LookDrag {
    at: [f32; 2],
    time_ms: f64,
    speed: f64,
    pending: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PressedButtonEvent {
    Touch(TouchButton),
    Cursor(CursorButton),
}

impl PressedButtonEvent {
    fn into_event(self, pressed: bool) -> Event {
        match self {
            PressedButtonEvent::Touch(button) => Event::TouchButton { button, pressed },
            PressedButtonEvent::Cursor(button) => Event::CursorButton { button, pressed },
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct HeldButtonTouch {
    start: [f32; 2],
    waiting: bool,
}

#[derive(Clone, Debug, Default)]
struct ButtonRuntime {
    held: HashMap<i32, HeldButtonTouch>,
    pressed: Option<PressedButtonEvent>,
}

impl ButtonRuntime {
    fn is_down(&self) -> bool {
        !self.held.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
struct StripKeyRuntime {
    down_pointers: Vec<i32>,
    pressed: bool,
}

impl StripKeyRuntime {
    fn is_down(&self) -> bool {
        !self.down_pointers.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PointerTarget {
    StripKey(usize, PointerKind),
    StripBar,
    ConsoleButton(PointerKind),
    Button(ButtonId),
    ConsoleArea(PointerKind),
    LevelStick,
    Trackpad,
    Look,
    IgnoredConsumed,
}

/// A finger on trackpad emulation's surface.
#[derive(Clone, Copy, Debug)]
struct Finger {
    id: i32,
    start: [f32; 2],
    at: [f32; 2],
}

/// What two fingers on trackpad emulation's surface do (#1360).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum TwoFingers {
    /// Neither has slid yet.
    #[default]
    Undecided,
    /// They slide together: the wheel.
    Scroll,
    /// Their distance changes: the picture's magnification, from `zoom` at
    /// their distance `gap`, CSS pixels.
    Pinch { gap: f32, zoom: f32 },
}

/// Trackpad emulation's gesture state (#1359).
#[derive(Clone, Debug, Default)]
struct Trackpad {
    /// Fingers down, at most two, in the order they landed.
    fingers: Vec<Finger>,
    /// The most fingers down at once in this gesture.
    most: usize,
    /// When the gesture's first finger landed, ms.
    began_ms: f64,
    /// A finger travelled past [`TAP_SLOP`]: not a tap.
    slid: bool,
    /// The one finger's smoothed speed, CSS pixels a second, its last time
    /// and the travel since.
    speed: f64,
    speed_ms: f64,
    pending: f64,
    /// Two fingers' vertical travel not yet a wheel step, CSS pixels (+
    /// toward the content's end).
    scroll_due: f32,
    /// Whether two fingers scroll or pinch, decided once and kept until
    /// both lift.
    two: TwoFingers,
    /// The left button is held by a tap or a drag.
    left: bool,
    /// A tap's left button is held until this time, ms, for a drag.
    tap_wait: Option<f64>,
    /// This gesture began within a tap's wait: the left button stays held
    /// until it ends.
    drag: bool,
}

/// Complete touch controls and console key strip state machine.
#[derive(Clone, Debug)]
pub struct TouchControls {
    touched: bool,
    fade_enabled: bool,
    fade_forced: bool,
    wake_time_ms: Option<f64>,
    layout: ViewportLayout,
    state: EngineControlState,
    view: View,
    pda_shown: bool,
    stick: Option<ActiveStick>,
    let_go: Option<LockedStick>,
    locked_stick: Option<LockedStick>,
    looking: HashMap<i32, LookDrag>,
    buttons: [ButtonRuntime; ButtonId::ALL.len()],
    trackpad: Trackpad,
    /// The pinch's magnification of the picture (#1360), `1.0..=MAX_ZOOM`.
    zoom: f32,
    console_down_pointers: Vec<i32>,
    strip_keys: [StripKeyRuntime; 7],
    active_pointers: HashMap<i32, PointerTarget>,
    pending_touch_end_activation: Option<ActivationHint>,
    preview_button_down: Option<ButtonId>,
    preview_strip_key_down: Option<Key>,
}

impl Default for TouchControls {
    fn default() -> Self {
        Self::new(false)
    }
}

impl TouchControls {
    pub fn new(touched: bool) -> Self {
        Self {
            touched,
            fade_enabled: true,
            fade_forced: false,
            wake_time_ms: None,
            layout: ViewportLayout::default(),
            state: EngineControlState::default(),
            view: View::Hidden,
            pda_shown: false,
            stick: None,
            let_go: None,
            locked_stick: None,
            looking: HashMap::new(),
            buttons: std::array::from_fn(|_| ButtonRuntime::default()),
            trackpad: Trackpad::default(),
            zoom: 1.0,
            console_down_pointers: Vec::new(),
            strip_keys: std::array::from_fn(|_| StripKeyRuntime::default()),
            active_pointers: HashMap::new(),
            pending_touch_end_activation: None,
            preview_button_down: None,
            preview_strip_key_down: None,
        }
    }

    pub fn touched(&self) -> bool {
        self.touched
    }

    pub fn set_touched(&mut self, touched: bool, now_ms: f64) -> Vec<Event> {
        if self.touched == touched {
            return Vec::new();
        }
        self.touched = touched;
        let mut events = Vec::new();
        self.reconcile_views(now_ms, &mut events);
        events
    }

    pub fn layout(&self) -> &ViewportLayout {
        &self.layout
    }

    pub fn set_layout(&mut self, layout: ViewportLayout) {
        self.layout = layout;
    }

    pub fn state(&self) -> &EngineControlState {
        &self.state
    }

    pub fn main_view(&self) -> View {
        self.compute_main_view()
    }

    pub fn pda_shown(&self) -> bool {
        let view = self.compute_main_view();
        self.state.pda && !self.state.level && view != View::Hidden
    }

    pub fn menu_console_button(&self) -> bool {
        self.touched
            && self.state.capture
            && !self.state.xr
            && !self.state.level
            && self.state.console_opens_over_menu
            && !self.state.console_open
    }

    pub fn console_area_shown(&self) -> bool {
        self.touched && self.state.capture && !self.state.xr && self.state.console_open
    }

    pub fn strip_shown(&self) -> bool {
        self.touched
            && self.state.capture
            && !self.state.xr
            && self.state.console_open
            && self.state.console_focused
    }

    /// Picture upward shift in CSS pixels when the landscape console strip
    /// would cover the console's prompt line (`0.0` when `!strip_shown` or
    /// `turned`).
    pub fn console_lift(&self) -> f32 {
        if !self.strip_shown() || self.layout.turned {
            return 0.0;
        }
        let vv = self.layout.effective_visual_viewport();
        let phys_y = vv.offset_top + vv.height - CONSOLE_STRIP_HEIGHT;
        (self.layout.height * 0.5 - phys_y).ceil().max(0.0)
    }

    /// Enables or disables idle fading (e.g. `false` on the UX audit board).
    pub fn set_fade_enabled(&mut self, enabled: bool) {
        self.fade_enabled = enabled;
        if !enabled {
            self.fade_forced = false;
        }
    }

    /// Immediately puts the controls into their faded idle state (`0.6`
    /// opacity, UX audit board).
    pub fn fade_now(&mut self) {
        self.fade_forced = true;
    }

    /// Displays the move stick held at `origin` with deflection `value` (or on
    /// the sprint-lock target when `value` is `None`; UX audit board).
    pub fn show_stick(&mut self, origin: [f32; 2], value: Option<[f32; 2]>) {
        let centre = self.layout.aim(origin);
        let at = value.unwrap_or(centre);
        let past = past_rim(at, centre, false);
        let on_target = past && on_lock_target(at, centre);
        self.locked_stick = None;
        self.stick = Some(ActiveStick {
            id: -1,
            origin,
            centre,
            centre_reach: centre[0].hypot(centre[1]),
            value: at,
            past,
            on_target,
            preview: true,
        });
    }

    /// Displays the move stick locked after letting go from `origin` (UX audit
    /// board).
    pub fn show_locked(&mut self, origin: [f32; 2]) {
        let locked = LockedStick {
            origin: Some(origin),
            centre: self.layout.aim(origin),
        };
        self.stick = None;
        self.let_go = Some(locked);
        self.locked_stick = Some(locked);
    }

    /// Marks `button` visually held for static UX audit rendering.
    pub fn set_preview_button_down(&mut self, button: Option<ButtonId>) {
        self.preview_button_down = button;
    }

    /// Marks strip `key` visually held for static UX audit rendering.
    pub fn set_preview_strip_key_down(&mut self, key: Option<Key>) {
        self.preview_strip_key_down = key;
    }

    /// Idle opacity (`1.0` while active or within `IDLE_MS`, ramping linearly
    /// down to `0.6` over `FADE_MS`).
    pub fn idle_opacity(&self, now_ms: f64) -> f32 {
        if self.fade_forced {
            return IDLE_ALPHA;
        }
        if !self.fade_enabled || !matches!(self.view, View::Level | View::Cursor) {
            return 1.0;
        }
        let Some(wake_ms) = self.wake_time_ms else {
            return 1.0;
        };
        let elapsed = now_ms - wake_ms;
        if elapsed <= IDLE_MS {
            1.0
        } else if elapsed >= IDLE_MS + FADE_MS {
            IDLE_ALPHA
        } else {
            let t = ((elapsed - IDLE_MS) / FADE_MS) as f32;
            1.0 + (IDLE_ALPHA - 1.0) * t
        }
    }

    /// Whether the idle fade is mid-transition (`IDLE_MS < elapsed < IDLE_MS + FADE_MS`).
    pub fn is_fading(&self, now_ms: f64) -> bool {
        if self.fade_forced
            || !self.fade_enabled
            || !matches!(self.view, View::Level | View::Cursor)
        {
            return false;
        }
        let Some(wake_ms) = self.wake_time_ms else {
            return false;
        };
        let elapsed = now_ms - wake_ms;
        elapsed > IDLE_MS && elapsed < IDLE_MS + FADE_MS
    }

    /// Synchronizes engine state and emits any cancellation or button/key
    /// release events caused by hidden controls or view transitions.
    pub fn sync_state(&mut self, state: EngineControlState, now_ms: f64) -> Vec<Event> {
        let mut events = Vec::new();
        self.state = state;
        self.trackpad_expire(now_ms, &mut events);

        if self.state.torch.is_none() {
            self.release_button(ButtonId::Torch, &mut events);
        }
        if self.state.night_vision.is_none() {
            self.release_button(ButtonId::NightVision, &mut events);
        }
        if !self.state.usable {
            self.release_button(ButtonId::Use, &mut events);
        }
        for id in ButtonId::ALL {
            let hidden = match id {
                ButtonId::Medkit => !self.state.medkit,
                ButtonId::Bandage => !self.state.bandage,
                ButtonId::Fire => !self.state.fire,
                ButtonId::FireMode => !self.state.fire_mode,
                ButtonId::Reload => !self.state.reload,
                ButtonId::AmmoType => !self.state.ammo_type,
                ButtonId::Throw => !self.state.throw,
                ButtonId::GrenadeType => !self.state.grenade_type,
                ButtonId::Aim => !self.state.aim,
                ButtonId::SecondAttack => !self.state.second_attack,
                ButtonId::ZoomIn | ButtonId::ZoomOut => !self.state.zoom_steps,
                _ => id
                    .slot_key()
                    .is_some_and(|k| self.state.slots[usize::from(k - 1)].is_none()),
            };
            if hidden {
                self.release_button(id, &mut events);
            }
        }

        if self.state.lock && self.stick.is_none() {
            self.locked_stick = Some(self.let_go.unwrap_or(LockedStick {
                origin: None,
                centre: [0.0, -LOCK_REACH],
            }));
        } else if !self.state.lock && self.locked_stick.is_some() {
            self.locked_stick = None;
        }

        self.reconcile_views(now_ms, &mut events);
        events
    }

    /// Consumes a pending `touchend` activation (`FocusConsole`), if a touch
    /// tap on `Console`, `console_area`, or an unfocused strip key just lifted.
    pub fn on_touch_end(&mut self) -> Option<ActivationHint> {
        self.pending_touch_end_activation.take()
    }

    /// Handles window blur or pointer-lock loss after `Input::release_all`:
    /// clears latched button presses without re-pressing and re-emits any held
    /// non-zero stick deflection while visible.
    pub fn on_blur_or_unlock(&mut self) -> Vec<Event> {
        self.pending_touch_end_activation = None;
        for b in &mut self.buttons {
            b.pressed = None;
            for touch in b.held.values_mut() {
                touch.waiting = false;
            }
        }
        for k in &mut self.strip_keys {
            k.pressed = false;
        }
        self.trackpad.left = false;
        self.trackpad.tap_wait = None;
        self.trackpad.drag = false;
        let mut events = Vec::new();
        if self.view != View::Hidden
            && let Some(stick) = &self.stick
            && !stick.preview
            && stick.value != [0.0, 0.0]
        {
            events.push(Event::TouchStick { value: stick.value });
        }
        events
    }

    /// Processes one pointer event in canvas CSS pixels (`[0..width,
    /// 0..height]`).
    pub fn on_pointer(
        &mut self,
        id: i32,
        kind: PointerKind,
        phase: PointerPhase,
        at: [f32; 2],
        time_ms: f64,
    ) -> PointerOutcome {
        if kind == PointerKind::Mouse {
            return PointerOutcome::default();
        }

        match phase {
            PointerPhase::Down => self.on_pointer_down(id, kind, at, time_ms),
            PointerPhase::Move => self.on_pointer_move(id, at, time_ms),
            PointerPhase::Up => self.on_pointer_up(id, at, time_ms),
            PointerPhase::Cancel => self.on_pointer_cancel(id),
        }
    }

    /// Produces renderer-ready primitives for the current frame at `now_ms`.
    pub fn draw(&self, now_ms: f64) -> TouchOverlayDraw {
        let view = self.view;
        let idle_opacity = self.idle_opacity(now_ms);
        let console_lift = self.console_lift();
        let stick = self.build_stick_draw(view, idle_opacity);
        let buttons = self.build_buttons_draw(view, idle_opacity);
        let console_strip = self.build_strip_draw();

        TouchOverlayDraw {
            view,
            width: self.layout.width,
            height: self.layout.height,
            dpr: self.layout.dpr,
            turned: self.layout.turned,
            idle_opacity,
            console_lift,
            zoom: self.zoom,
            zoom_focus: [0.5, 0.5],
            stick,
            buttons,
            console_strip,
        }
    }

    /// Produces the serializable test snapshot at `now_ms`.
    pub fn snapshot(&self, now_ms: f64) -> TouchControlsSnapshot {
        let view = self.view;
        let idle_opacity = self.idle_opacity(now_ms);
        let console_lift = self.console_lift();
        let width = self.layout.width;
        let height = self.layout.height;

        let move_area = (view == View::Level).then_some([0.0, 0.0, width * 0.5, height]);
        let look_area = (view == View::Level).then_some([width * 0.5, 0.0, width * 0.5, height]);
        let trackpad_area = (view == View::Cursor).then_some([0.0, 0.0, width, height]);

        let menu_visible = matches!(view, View::Level | View::Cursor);
        let mut buttons = Vec::new();
        for id in ButtonId::ALL {
            if !self.is_button_visible(id) {
                continue;
            }
            let rect = self.layout.button_rect(id, menu_visible);
            let down = self.is_button_down(id);
            let (pressed, low) = match id {
                ButtonId::Crouch => (self.state.crouch, self.state.crouch && self.state.low),
                ButtonId::Torch => (self.state.torch == Some(true), false),
                ButtonId::NightVision => (self.state.night_vision == Some(true), false),
                _ => (self.slot_lit(id), false),
            };
            buttons.push(ButtonSnapshot {
                name: id.name(),
                rect,
                pressed,
                down,
                low,
            });
        }

        let stick = self.build_stick_draw(view, idle_opacity).map(|s| {
            let [cx, cy] = s.centre;
            let [tx, ty] = match s.sprint_lock {
                Some(lock) => lock.target_centre,
                None => [cx, cy - LOCK_REACH * STICK_RADIUS],
            };
            StickSnapshot {
                rect: [
                    cx - STICK_RADIUS,
                    cy - STICK_RADIUS,
                    2.0 * STICK_RADIUS,
                    2.0 * STICK_RADIUS,
                ],
                held: s.held,
                past: s.past,
                on_target: s.on_target,
                locked: s.locked,
                knob: s.knob_offset,
                target_rect: [
                    tx - LOCK_TARGET_SIZE * 0.5,
                    ty - LOCK_TARGET_SIZE * 0.5,
                    LOCK_TARGET_SIZE,
                    LOCK_TARGET_SIZE,
                ],
            }
        });

        let console_area = self
            .console_area_shown()
            .then_some([0.0, 0.0, width, height * 0.5]);

        let console_strip = match self.build_strip_draw() {
            Some(strip) => ConsoleStripSnapshot {
                shown: true,
                rect: Some(strip.bar_rect),
                keys: strip
                    .keys
                    .into_iter()
                    .map(|k| ConsoleKeySnapshot {
                        key: k.name,
                        label: k.label,
                        rect: k.rect,
                        down: k.down,
                    })
                    .collect(),
            },
            None => ConsoleStripSnapshot {
                shown: false,
                rect: None,
                keys: Vec::new(),
            },
        };

        TouchControlsSnapshot {
            touched: self.touched,
            live: self.state.level,
            view: view.name(),
            pda_open: self.pda_shown,
            faded: idle_opacity < 1.0,
            console_lift,
            zoom: self.zoom,
            move_area,
            look_area,
            trackpad_area,
            buttons,
            stick,
            console_area,
            console_strip,
        }
    }

    fn compute_main_view(&self) -> View {
        if !self.touched || !self.state.capture || self.state.xr {
            return View::Hidden;
        }
        if self.state.level {
            return View::Level;
        }
        let cursor_controls = !self.state.level
            && self.state.cursor_shown
            && self.state.capture
            && !self.state.console_open;
        if cursor_controls {
            return View::Cursor;
        }
        if self.state.pda && !self.state.level {
            return View::Pda;
        }
        View::Hidden
    }

    fn wake(&mut self, now_ms: f64) {
        self.fade_forced = false;
        if self.fade_enabled {
            self.wake_time_ms = Some(now_ms);
        } else {
            self.wake_time_ms = None;
        }
    }

    fn reconcile_views(&mut self, now_ms: f64, events: &mut Vec<Event>) {
        let next_view = self.compute_main_view();
        let next_pda_shown = self.state.pda && !self.state.level && next_view != View::Hidden;

        if next_view != self.view {
            self.let_go_all(next_pda_shown, events);
        } else if self.pda_shown && !next_pda_shown && next_view != View::Level {
            self.release_button(ButtonId::Pda, events);
        }

        if next_view != View::Cursor {
            // The magnification is trackpad emulation's.
            self.zoom = 1.0;
        }
        if next_view != self.view || next_pda_shown != self.pda_shown {
            self.view = next_view;
            self.pda_shown = next_pda_shown;
            if matches!(next_view, View::Level | View::Cursor) {
                self.wake(now_ms);
            } else {
                self.fade_forced = false;
                self.wake_time_ms = None;
            }
        }

        if !self.is_button_visible(ButtonId::Console) && !self.console_down_pointers.is_empty() {
            self.console_down_pointers.clear();
            self.active_pointers
                .retain(|_, t| !matches!(t, PointerTarget::ConsoleButton(_)));
        }

        if !self.console_area_shown() {
            self.active_pointers
                .retain(|_, t| !matches!(t, PointerTarget::ConsoleArea(_)));
        }

        if !self.strip_shown() {
            self.release_all_strip_keys(events);
            self.active_pointers.retain(|_, t| {
                !matches!(t, PointerTarget::StripKey(_, _) | PointerTarget::StripBar)
            });
        }
    }

    fn let_go_all(&mut self, keep_pda: bool, events: &mut Vec<Event>) {
        if self.stick.is_some() {
            self.end_stick(true, [0.0, 0.0], events);
        }
        self.let_go = None;
        self.locked_stick = None;
        self.looking.clear();
        self.trackpad_let_go(events);
        for id in ButtonId::ALL {
            if id == ButtonId::Console {
                continue;
            }
            if id != ButtonId::Pda || !keep_pda {
                self.release_button(id, events);
            }
        }
        self.console_down_pointers.clear();
        self.active_pointers.retain(|_, t| match *t {
            PointerTarget::Button(ButtonId::Pda) => keep_pda,
            PointerTarget::StripKey(_, _)
            | PointerTarget::StripBar
            | PointerTarget::ConsoleArea(_) => true,
            _ => false,
        });
    }

    fn release_button(&mut self, id: ButtonId, events: &mut Vec<Event>) {
        let idx = id as usize;
        for pid in self.buttons[idx].held.keys().copied().collect::<Vec<_>>() {
            self.looking.remove(&pid);
            self.active_pointers.remove(&pid);
        }
        self.buttons[idx].held.clear();
        if let Some(pressed) = self.buttons[idx].pressed.take() {
            events.push(pressed.into_event(false));
        }
    }

    fn release_all_strip_keys(&mut self, events: &mut Vec<Event>) {
        for (i, runtime) in self.strip_keys.iter_mut().enumerate() {
            runtime.down_pointers.clear();
            if runtime.pressed {
                runtime.pressed = false;
                events.push(Event::Key {
                    key: CONSOLE_STRIP_KEYS[i].key,
                    pressed: false,
                });
            }
        }
    }

    fn is_button_visible(&self, id: ButtonId) -> bool {
        match id {
            ButtonId::Console => self.view == View::Level || self.menu_console_button(),
            ButtonId::Menu => matches!(self.view, View::Level | View::Cursor),
            ButtonId::Inventory | ButtonId::Jump | ButtonId::Crouch => self.view == View::Level,
            ButtonId::Pda => self.view == View::Level || self.pda_shown,
            ButtonId::Torch => self.view == View::Level && self.state.torch.is_some(),
            ButtonId::NightVision => self.view == View::Level && self.state.night_vision.is_some(),
            ButtonId::Use => self.view == View::Level && self.state.usable,
            ButtonId::Medkit => self.view == View::Level && self.state.medkit,
            ButtonId::Bandage => self.view == View::Level && self.state.bandage,
            ButtonId::Fire => self.view == View::Level && self.state.fire,
            ButtonId::FireMode => self.view == View::Level && self.state.fire_mode,
            ButtonId::Reload => self.view == View::Level && self.state.reload,
            ButtonId::AmmoType => self.view == View::Level && self.state.ammo_type,
            ButtonId::Throw => self.view == View::Level && self.state.throw,
            ButtonId::GrenadeType => self.view == View::Level && self.state.grenade_type,
            ButtonId::Aim => self.view == View::Level && self.state.aim,
            ButtonId::SecondAttack => self.view == View::Level && self.state.second_attack,
            ButtonId::ZoomIn | ButtonId::ZoomOut => {
                self.view == View::Level && self.state.zoom_steps
            }
            ButtonId::Slot1
            | ButtonId::Slot2
            | ButtonId::Slot3
            | ButtonId::Slot4
            | ButtonId::Slot5
            | ButtonId::Slot6 => {
                let key = id.slot_key().unwrap_or(1);
                self.view == View::Level && self.state.slots[usize::from(key - 1)].is_some()
            }
        }
    }

    /// A slot button lit: its slot is the active one.
    fn slot_lit(&self, id: ButtonId) -> bool {
        id.slot_key()
            .is_some_and(|k| self.state.slots[usize::from(k - 1)] == Some(true))
    }

    fn is_button_down(&self, id: ButtonId) -> bool {
        if self.preview_button_down == Some(id) {
            return true;
        }
        match id {
            ButtonId::Console => !self.console_down_pointers.is_empty(),
            _ => self.buttons[id as usize].is_down(),
        }
    }

    fn hit_test_button(&self, at: [f32; 2]) -> Option<ButtonId> {
        let menu_visible = matches!(self.view, View::Level | View::Cursor);
        ButtonId::ALL.into_iter().find(|&id| {
            self.is_button_visible(id)
                && rect_contains(self.layout.button_rect(id, menu_visible), at)
        })
    }

    fn on_pointer_down(
        &mut self,
        id: i32,
        kind: PointerKind,
        at: [f32; 2],
        time_ms: f64,
    ) -> PointerOutcome {
        if self.active_pointers.contains_key(&id) {
            let _ = self.on_pointer_cancel(id);
        }

        let mut events = Vec::new();
        let woke = kind == PointerKind::Touch && !self.touched;
        if kind == PointerKind::Touch
            && !self.touched
            && (self.state.level
                || self.state.pda
                || self.state.cursor_shown
                || self.state.console_open
                || self.state.console_opens_over_menu)
        {
            self.touched = true;
            self.reconcile_views(time_ms, &mut events);
        }

        if !self.touched || !self.state.capture || self.state.xr {
            return PointerOutcome {
                consumed: false,
                events,
                activation: None,
            };
        }

        // 1. Console key strip (z-index 2).
        if let Some(strip) = self.build_strip_draw() {
            if let Some((idx, _)) = strip
                .keys
                .iter()
                .enumerate()
                .find(|(_, k)| rect_contains(k.rect, at))
            {
                self.active_pointers
                    .insert(id, PointerTarget::StripKey(idx, kind));
                let runtime = &mut self.strip_keys[idx];
                if !runtime.down_pointers.contains(&id) {
                    runtime.down_pointers.push(id);
                }
                let key = CONSOLE_STRIP_KEYS[idx].key;
                if key != Key::Insert && !runtime.pressed {
                    runtime.pressed = true;
                    events.push(Event::Key { key, pressed: true });
                }
                return PointerOutcome {
                    consumed: true,
                    events,
                    activation: None,
                };
            }
            if rect_contains(strip.bar_rect, at) {
                self.active_pointers.insert(id, PointerTarget::StripBar);
                return PointerOutcome {
                    consumed: true,
                    events,
                    activation: None,
                };
            }
        }

        // 2. Visible round buttons.
        if let Some(button) = self.hit_test_button(at) {
            if matches!(self.view, View::Level | View::Cursor) {
                self.wake(time_ms);
            }
            if button == ButtonId::Console {
                self.active_pointers
                    .insert(id, PointerTarget::ConsoleButton(kind));
                if !self.console_down_pointers.contains(&id) {
                    self.console_down_pointers.push(id);
                }
                return PointerOutcome {
                    consumed: true,
                    events,
                    activation: None,
                };
            }

            self.active_pointers
                .insert(id, PointerTarget::Button(button));
            let waiting = button == ButtonId::Crouch && self.state.crouch;
            let msg = self.button_message(button);
            let runtime = &mut self.buttons[button as usize];
            runtime
                .held
                .insert(id, HeldButtonTouch { start: at, waiting });
            if !waiting && runtime.pressed.is_none() {
                runtime.pressed = Some(msg);
                events.push(msg.into_event(true));
            }
            return PointerOutcome {
                consumed: true,
                events,
                activation: None,
            };
        }

        // 3. Open console top-half tap area.
        if self.console_area_shown()
            && rect_contains([0.0, 0.0, self.layout.width, self.layout.height * 0.5], at)
        {
            self.active_pointers
                .insert(id, PointerTarget::ConsoleArea(kind));
            return PointerOutcome {
                consumed: true,
                events,
                activation: None,
            };
        }

        // 4. Main view areas (Level / Cursor).
        match self.view {
            View::Level => {
                self.wake(time_ms);
                if at[0] < self.layout.width * 0.5 {
                    if self.stick.as_ref().is_none_or(|s| s.preview) {
                        let centre = self.layout.aim(at);
                        self.locked_stick = None;
                        self.stick = Some(ActiveStick {
                            id,
                            origin: at,
                            centre,
                            centre_reach: centre[0].hypot(centre[1]),
                            value: [0.0, 0.0],
                            past: false,
                            on_target: false,
                            preview: false,
                        });
                        self.active_pointers.insert(id, PointerTarget::LevelStick);
                        events.push(Event::TouchLockTarget { centre });
                        events.push(Event::TouchStick { value: [0.0, 0.0] });
                    } else {
                        self.active_pointers
                            .insert(id, PointerTarget::IgnoredConsumed);
                    }
                } else {
                    self.active_pointers.insert(id, PointerTarget::Look);
                    self.start_look(id, at, time_ms);
                }
                PointerOutcome {
                    consumed: true,
                    events,
                    activation: None,
                }
            }
            View::Cursor => {
                self.wake(time_ms);
                // The touch that shows the controls only shows them: no
                // tap before the trackpad is there.
                let target = if woke {
                    PointerTarget::IgnoredConsumed
                } else {
                    self.trackpad_down(id, at, time_ms, &mut events)
                };
                self.active_pointers.insert(id, target);
                PointerOutcome {
                    consumed: true,
                    events,
                    activation: None,
                }
            }
            View::Pda | View::Hidden => PointerOutcome {
                consumed: false,
                events,
                activation: None,
            },
        }
    }

    fn on_pointer_move(&mut self, id: i32, at: [f32; 2], time_ms: f64) -> PointerOutcome {
        let Some(&target) = self.active_pointers.get(&id) else {
            return PointerOutcome::default();
        };
        let mut events = Vec::new();

        match target {
            PointerTarget::LevelStick => {
                if let Some(stick) = &mut self.stick
                    && stick.id == id
                {
                    let value = reach_of(at, stick.origin);
                    let past = past_rim(value, stick.centre, stick.past);
                    let hit = past && on_lock_target(value, stick.centre);
                    stick.value = value;
                    stick.past = past;
                    stick.on_target = hit;
                    events.push(Event::TouchStick { value });
                }
            }
            PointerTarget::Trackpad => self.trackpad_move(id, at, time_ms, &mut events),
            PointerTarget::Look => {
                if let Some(ev) = self.look_to(id, at, time_ms) {
                    events.push(ev);
                }
            }
            PointerTarget::Button(button) => {
                if matches!(
                    button,
                    ButtonId::Jump
                        | ButtonId::Crouch
                        | ButtonId::Fire
                        | ButtonId::Throw
                        | ButtonId::Aim
                        | ButtonId::SecondAttack
                ) {
                    if self.looking.contains_key(&id) {
                        if let Some(ev) = self.look_to(id, at, time_ms) {
                            events.push(ev);
                        }
                    } else if let Some(touch) = self.buttons[button as usize].held.get(&id).copied()
                    {
                        let dx = at[0] - touch.start[0];
                        let dy = at[1] - touch.start[1];
                        let length = dx.hypot(dy);
                        if length >= BUTTON_DRAG {
                            if button == ButtonId::Crouch && dy >= SWIPE_CONE * length {
                                events.push(Event::TouchButton {
                                    button: TouchButton::CrouchLow,
                                    pressed: true,
                                });
                                events.push(Event::TouchButton {
                                    button: TouchButton::CrouchLow,
                                    pressed: false,
                                });
                            } else if touch.waiting {
                                let msg = self.button_message(button);
                                let runtime = &mut self.buttons[button as usize];
                                if runtime.pressed.is_none() {
                                    runtime.pressed = Some(msg);
                                    events.push(msg.into_event(true));
                                }
                            }
                            if let Some(t) = self.buttons[button as usize].held.get_mut(&id) {
                                t.waiting = false;
                            }
                            self.start_look(id, at, time_ms);
                        }
                    }
                }
            }
            PointerTarget::StripKey(_, _)
            | PointerTarget::StripBar
            | PointerTarget::ConsoleButton(_)
            | PointerTarget::ConsoleArea(_)
            | PointerTarget::IgnoredConsumed => {}
        }

        PointerOutcome {
            consumed: true,
            events,
            activation: None,
        }
    }

    fn on_pointer_up(&mut self, id: i32, at: [f32; 2], time_ms: f64) -> PointerOutcome {
        let Some(target) = self.active_pointers.remove(&id) else {
            return PointerOutcome::default();
        };
        let mut events = Vec::new();
        let mut activation = None;

        match target {
            PointerTarget::StripKey(idx, kind) => {
                let runtime = &mut self.strip_keys[idx];
                let was_down = !runtime.down_pointers.is_empty();
                runtime.down_pointers.retain(|&pid| pid != id);
                if was_down && runtime.down_pointers.is_empty() {
                    let key = CONSOLE_STRIP_KEYS[idx].key;
                    if key == Key::Insert {
                        activation = Some(ActivationHint::PasteClipboard);
                    } else {
                        if runtime.pressed {
                            runtime.pressed = false;
                            events.push(Event::Key {
                                key,
                                pressed: false,
                            });
                        }
                        if self.state.console_open && !self.state.console_focused {
                            self.record_tap_activation(
                                kind,
                                ActivationHint::FocusConsole,
                                &mut activation,
                            );
                        }
                    }
                }
            }
            PointerTarget::StripBar | PointerTarget::IgnoredConsumed => {}
            PointerTarget::ConsoleButton(kind) => {
                let was_down = !self.console_down_pointers.is_empty();
                self.console_down_pointers.retain(|&pid| pid != id);
                if was_down && self.console_down_pointers.is_empty() {
                    events.push(Event::TouchButton {
                        button: TouchButton::Console,
                        pressed: true,
                    });
                    events.push(Event::TouchButton {
                        button: TouchButton::Console,
                        pressed: false,
                    });
                    self.record_tap_activation(kind, ActivationHint::FocusConsole, &mut activation);
                }
            }
            PointerTarget::ConsoleArea(kind) => {
                if self.state.console_open {
                    self.record_tap_activation(kind, ActivationHint::FocusConsole, &mut activation);
                }
            }
            PointerTarget::Button(button) => {
                let idx = button as usize;
                if let Some(touch) = self.buttons[idx].held.remove(&id) {
                    if touch.waiting {
                        let msg = self.button_message(button);
                        let runtime = &mut self.buttons[idx];
                        if runtime.pressed.is_none() {
                            runtime.pressed = Some(msg);
                            events.push(msg.into_event(true));
                        }
                    }
                    self.looking.remove(&id);
                    if self.buttons[idx].held.is_empty()
                        && let Some(pressed) = self.buttons[idx].pressed.take()
                    {
                        events.push(pressed.into_event(false));
                    }
                }
            }
            PointerTarget::LevelStick => {
                if let Some(stick) = &self.stick
                    && stick.id == id
                {
                    let value = reach_of(at, stick.origin);
                    self.end_stick(false, value, &mut events);
                }
            }
            PointerTarget::Trackpad => {
                activation = self.trackpad_up(id, at, time_ms, &mut events);
            }
            PointerTarget::Look => {
                self.looking.remove(&id);
            }
        }

        PointerOutcome {
            consumed: true,
            events,
            activation,
        }
    }

    fn on_pointer_cancel(&mut self, id: i32) -> PointerOutcome {
        let Some(target) = self.active_pointers.remove(&id) else {
            return PointerOutcome::default();
        };
        let mut events = Vec::new();

        match target {
            PointerTarget::StripKey(idx, _) => {
                let runtime = &mut self.strip_keys[idx];
                runtime.down_pointers.retain(|&pid| pid != id);
                if runtime.down_pointers.is_empty() && runtime.pressed {
                    runtime.pressed = false;
                    events.push(Event::Key {
                        key: CONSOLE_STRIP_KEYS[idx].key,
                        pressed: false,
                    });
                }
                self.pending_touch_end_activation = None;
            }
            PointerTarget::StripBar | PointerTarget::IgnoredConsumed => {}
            PointerTarget::ConsoleButton(_) => {
                self.console_down_pointers.retain(|&pid| pid != id);
                self.pending_touch_end_activation = None;
            }
            PointerTarget::ConsoleArea(_) => {
                self.pending_touch_end_activation = None;
            }
            PointerTarget::Button(button) => {
                let idx = button as usize;
                if self.buttons[idx].held.remove(&id).is_some() {
                    self.looking.remove(&id);
                    if self.buttons[idx].held.is_empty()
                        && let Some(pressed) = self.buttons[idx].pressed.take()
                    {
                        events.push(pressed.into_event(false));
                    }
                }
            }
            PointerTarget::Trackpad => self.trackpad_cancel(id, &mut events),
            PointerTarget::LevelStick => {
                if let Some(stick) = &self.stick
                    && stick.id == id
                {
                    self.end_stick(true, [0.0, 0.0], &mut events);
                }
            }
            PointerTarget::Look => {
                self.looking.remove(&id);
            }
        }

        PointerOutcome {
            consumed: true,
            events,
            activation: None,
        }
    }

    /// The pinch's magnification of the game's picture (#1360): `1.0`, or
    /// up to [`MAX_ZOOM`] while trackpad emulation runs.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Trackpad emulation's touch scale: UI units per CSS pixel at a gain
    /// of 1, the canvas's height spanning the UI's, divided by the
    /// magnification, so the cursor crosses the magnified picture as fast
    /// as the plain one.
    fn trackpad_scale(&self) -> f32 {
        if self.layout.height > 0.0 {
            UI_HEIGHT / self.layout.height / self.zoom
        } else {
            0.0
        }
    }

    fn trackpad_left(&mut self, pressed: bool, events: &mut Vec<Event>) {
        if self.trackpad.left != pressed {
            self.trackpad.left = pressed;
            events.push(Event::CursorButton {
                button: CursorButton::Click,
                pressed,
            });
        }
    }

    /// Releases a tap's left button once its wait for a drag is over.
    fn trackpad_expire(&mut self, now_ms: f64, events: &mut Vec<Event>) {
        if self.trackpad.tap_wait.is_some_and(|until| now_ms >= until) {
            self.trackpad.tap_wait = None;
            self.trackpad_left(false, events);
        }
    }

    /// Ends every gesture (the view changing), releasing the left button.
    fn trackpad_let_go(&mut self, events: &mut Vec<Event>) {
        self.trackpad_left(false, events);
        self.trackpad = Trackpad::default();
    }

    fn trackpad_down(
        &mut self,
        id: i32,
        at: [f32; 2],
        time_ms: f64,
        events: &mut Vec<Event>,
    ) -> PointerTarget {
        self.trackpad_expire(time_ms, events);
        let pad = &mut self.trackpad;
        if pad.fingers.len() >= 2 {
            return PointerTarget::IgnoredConsumed;
        }
        if pad.fingers.is_empty() {
            *pad = Trackpad {
                began_ms: time_ms,
                speed_ms: time_ms,
                left: pad.left,
                // Within a tap's wait: a drag, the left button held on.
                drag: pad.tap_wait.is_some(),
                ..Trackpad::default()
            };
        } else if pad.drag {
            if pad.slid {
                // A second finger during a drag does nothing.
                return PointerTarget::IgnoredConsumed;
            }
            // Two fingers after all: no drag.
            pad.drag = false;
            self.trackpad_left(false, events);
        }
        let pad = &mut self.trackpad;
        pad.fingers.push(Finger { id, start: at, at });
        pad.most = pad.most.max(pad.fingers.len());
        PointerTarget::Trackpad
    }

    fn trackpad_move(&mut self, id: i32, at: [f32; 2], time_ms: f64, events: &mut Vec<Event>) {
        let scale = self.trackpad_scale();
        let pad = &mut self.trackpad;
        let Some(finger) = pad.fingers.iter_mut().find(|f| f.id == id) else {
            return;
        };
        let prev = finger.at;
        let start = finger.start;
        finger.at = at;
        let crossed = !pad.slid && (at[0] - start[0]).hypot(at[1] - start[1]) >= TAP_SLOP;
        if crossed {
            pad.slid = true;
        }
        match (pad.most, pad.fingers.len()) {
            (1, 1) => {
                let (dx, dy) = (at[0] - prev[0], at[1] - prev[1]);
                pad.pending += (dx as f64).hypot(dy as f64);
                let dt = time_ms - pad.speed_ms;
                if dt > 0.0 {
                    let weight = 1.0 - (-dt / LOOK_SMOOTH_MS).exp();
                    pad.speed += weight * ((pad.pending / dt) * 1000.0 - pad.speed);
                    pad.pending = 0.0;
                    pad.speed_ms = time_ms;
                }
                if pad.slid {
                    // The travel held back while it might have been a tap
                    // goes with the first motion.
                    let from = if crossed { start } else { prev };
                    let k = trackpad_gain(pad.speed as f32) * scale;
                    let delta = [(at[0] - from[0]) * k, (at[1] - from[1]) * k];
                    if delta != [0.0, 0.0] {
                        events.push(Event::CursorMotion { delta });
                    }
                }
            }
            (2, 2) => {
                // Natural scrolling: fingers moving up bring the content's
                // end, as a wheel turned toward the user does.
                pad.scroll_due -= (at[1] - prev[1]) * 0.5;
                if pad.slid && pad.two == TwoFingers::Undecided {
                    pad.two = two_fingers(&pad.fingers, self.zoom);
                }
                if let TwoFingers::Pinch { gap, zoom } = pad.two {
                    let now = finger_gap(&pad.fingers, false);
                    if gap > 0.0 && now > 0.0 {
                        self.zoom = (zoom * now / gap).clamp(1.0, MAX_ZOOM);
                    }
                } else if pad.slid {
                    let steps = (pad.scroll_due / WHEEL_STEP_PX).trunc();
                    if steps != 0.0 {
                        pad.scroll_due -= steps * WHEEL_STEP_PX;
                        events.push(Event::Wheel {
                            steps: steps as i32,
                        });
                    }
                }
            }
            // The finger left of two: nothing until both are up.
            _ => {}
        }
    }

    fn trackpad_up(
        &mut self,
        id: i32,
        at: [f32; 2],
        time_ms: f64,
        events: &mut Vec<Event>,
    ) -> Option<ActivationHint> {
        self.trackpad_move(id, at, time_ms, events);
        let pad = &mut self.trackpad;
        pad.fingers.retain(|f| f.id != id);
        if !pad.fingers.is_empty() {
            return None;
        }
        let tap = !pad.slid && time_ms - pad.began_ms <= TAP_MS;
        let most = pad.most;
        if pad.drag {
            // The drag drops; a second tap instead is a double click.
            pad.drag = false;
            self.trackpad_left(false, events);
            if tap {
                self.trackpad_left(true, events);
                self.trackpad_left(false, events);
            }
            return None;
        }
        if !tap {
            return None;
        }
        if most == 2 {
            for pressed in [true, false] {
                events.push(Event::CursorButton {
                    button: CursorButton::RightClick,
                    pressed,
                });
            }
            return None;
        }
        self.trackpad_left(true, events);
        if self.state.over_text_field {
            // Over the name field the click is whole at once, so the page
            // focuses its input within this very gesture (#94).
            self.trackpad_left(false, events);
            return Some(ActivationHint::FocusText);
        }
        self.trackpad.tap_wait = Some(time_ms + TAP_DRAG_MS);
        None
    }

    fn trackpad_cancel(&mut self, id: i32, events: &mut Vec<Event>) {
        let pad = &mut self.trackpad;
        pad.fingers.retain(|f| f.id != id);
        if pad.fingers.is_empty() && pad.drag {
            pad.drag = false;
            self.trackpad_left(false, events);
        }
    }

    fn record_tap_activation(
        &mut self,
        kind: PointerKind,
        hint: ActivationHint,
        immediate: &mut Option<ActivationHint>,
    ) {
        match kind {
            PointerKind::Touch => self.pending_touch_end_activation = Some(hint),
            PointerKind::Pen => *immediate = Some(hint),
            PointerKind::Mouse => {}
        }
    }

    fn button_message(&self, button: ButtonId) -> PressedButtonEvent {
        if self.view == View::Cursor && button == ButtonId::Menu {
            return PressedButtonEvent::Cursor(CursorButton::Back);
        }
        let tb = match button {
            ButtonId::Menu => TouchButton::Menu,
            ButtonId::Console => TouchButton::Console,
            ButtonId::Inventory => TouchButton::Inventory,
            ButtonId::Pda => TouchButton::Pda,
            ButtonId::Torch => TouchButton::Torch,
            ButtonId::NightVision => TouchButton::NightVision,
            ButtonId::Use => TouchButton::Use,
            ButtonId::Jump => TouchButton::Jump,
            ButtonId::Crouch => TouchButton::Crouch,
            ButtonId::Medkit => TouchButton::Medkit,
            ButtonId::Bandage => TouchButton::Bandage,
            ButtonId::Fire => TouchButton::Fire,
            ButtonId::FireMode => TouchButton::FireMode,
            ButtonId::Reload => TouchButton::Reload,
            ButtonId::AmmoType => TouchButton::AmmoType,
            ButtonId::Throw => TouchButton::Throw,
            ButtonId::GrenadeType => TouchButton::GrenadeType,
            ButtonId::Aim => TouchButton::Aim,
            ButtonId::ZoomIn => TouchButton::ZoomIn,
            ButtonId::ZoomOut => TouchButton::ZoomOut,
            ButtonId::SecondAttack => TouchButton::SecondAttack,
            ButtonId::Slot1
            | ButtonId::Slot2
            | ButtonId::Slot3
            | ButtonId::Slot4
            | ButtonId::Slot5
            | ButtonId::Slot6 => TouchButton::Slot(button.slot_key().unwrap_or(1)),
        };
        PressedButtonEvent::Touch(tb)
    }

    fn end_stick(&mut self, cancelled: bool, value: [f32; 2], events: &mut Vec<Event>) {
        let Some(stick) = self.stick.take() else {
            return;
        };
        if stick.preview {
            return;
        }
        if cancelled {
            events.push(Event::TouchStickCancel);
            self.let_go = None;
            self.locked_stick = None;
            return;
        }
        events.push(Event::TouchStick { value });
        events.push(Event::TouchStick { value: [0.0, 0.0] });
        let let_go = LockedStick {
            origin: Some(stick.origin),
            centre: stick.centre,
        };
        self.let_go = Some(let_go);
        if past_rim(value, stick.centre, stick.past)
            && on_lock_target(value, stick.centre)
            && self.state.sprint
        {
            self.locked_stick = Some(let_go);
        } else {
            self.locked_stick = None;
        }
    }

    fn start_look(&mut self, id: i32, at: [f32; 2], time_ms: f64) {
        self.looking.insert(
            id,
            LookDrag {
                at,
                time_ms,
                speed: 0.0,
                pending: 0.0,
            },
        );
    }

    fn look_to(&mut self, id: i32, at: [f32; 2], time_ms: f64) -> Option<Event> {
        let drag = self.looking.get_mut(&id)?;
        let dx = at[0] - drag.at[0];
        let dy = at[1] - drag.at[1];
        drag.at = at;
        drag.pending += (dx as f64).hypot(dy as f64);
        let dt = time_ms - drag.time_ms;
        if dt > 0.0 {
            let weight = 1.0 - (-dt / LOOK_SMOOTH_MS).exp();
            drag.speed += weight * ((drag.pending / dt) * 1000.0 - drag.speed);
            drag.pending = 0.0;
            drag.time_ms = time_ms;
        }
        Some(Event::TouchLookDelta {
            delta: [dx, dy],
            speed: drag.speed as f32,
        })
    }

    fn build_stick_draw(&self, view: View, idle_opacity: f32) -> Option<StickDraw> {
        if view != View::Level {
            return None;
        }
        let rest = self.layout.stick_rest_centre();

        if let Some(stick) = &self.stick {
            let most = if stick.past { stick.centre_reach } else { 1.0 };
            let knob_offset = clamp_knob_px(stick.value, most);
            let sprint_lock = Some(sprint_lock_draw(
                stick.origin,
                stick.centre,
                stick.past,
                stick.on_target,
            ));
            return Some(StickDraw {
                centre: stick.origin,
                radius: STICK_RADIUS,
                opacity: 1.0,
                held: true,
                past: stick.past,
                on_target: stick.on_target,
                locked: false,
                base_rim: if stick.past {
                    StickBaseRim::Hidden
                } else {
                    StickBaseRim::TealHi
                },
                segments_shown: stick.past,
                segments_size: SEGMENTS_SIZE,
                knob_offset,
                knob_size: KNOB_SIZE,
                knob_disc_opacity: if stick.on_target {
                    0.0
                } else if stick.past {
                    0.35
                } else {
                    1.0
                },
                knob_rim: if stick.on_target {
                    ButtonRim::White
                } else {
                    ButtonRim::TealHi
                },
                sprint_lock,
            });
        }

        if let Some(locked) = &self.locked_stick {
            let centre_px = locked.origin.unwrap_or(rest);
            let knob_offset = [
                locked.centre[0] * STICK_RADIUS,
                locked.centre[1] * STICK_RADIUS,
            ];
            return Some(StickDraw {
                centre: centre_px,
                radius: STICK_RADIUS,
                opacity: 1.0,
                held: false,
                past: false,
                on_target: false,
                locked: true,
                base_rim: StickBaseRim::Hidden,
                segments_shown: true,
                segments_size: SEGMENTS_SIZE,
                knob_offset,
                knob_size: KNOB_SIZE,
                knob_disc_opacity: 0.0,
                knob_rim: ButtonRim::White,
                sprint_lock: Some(sprint_lock_draw(centre_px, locked.centre, true, true)),
            });
        }

        Some(StickDraw {
            centre: rest,
            radius: STICK_RADIUS,
            opacity: idle_opacity,
            held: false,
            past: false,
            on_target: false,
            locked: false,
            base_rim: StickBaseRim::Grey,
            segments_shown: false,
            segments_size: SEGMENTS_SIZE,
            knob_offset: [0.0, 0.0],
            knob_size: KNOB_SIZE,
            knob_disc_opacity: 1.0,
            knob_rim: ButtonRim::Grey,
            sprint_lock: None,
        })
    }

    fn build_buttons_draw(&self, view: View, idle_opacity: f32) -> Vec<ButtonDraw> {
        let menu_visible = matches!(view, View::Level | View::Cursor);
        let button_opacity = if menu_visible { idle_opacity } else { 1.0 };
        let mut out = Vec::new();
        for id in ButtonId::ALL {
            if !self.is_button_visible(id) {
                continue;
            }
            let rect = self.layout.button_rect(id, menu_visible);
            let radius = rect[2] * 0.5;
            let centre = [rect[0] + radius, rect[1] + radius];
            let down = self.is_button_down(id);
            let active = match id {
                ButtonId::Crouch => self.state.crouch,
                ButtonId::Torch => self.state.torch == Some(true),
                ButtonId::NightVision => self.state.night_vision == Some(true),
                _ => self.slot_lit(id),
            };
            let rim = if down {
                ButtonRim::White
            } else if active {
                ButtonRim::TealHi
            } else {
                ButtonRim::Grey
            };
            let glyph = match id {
                ButtonId::Menu => ButtonGlyph::Menu,
                ButtonId::Console => ButtonGlyph::Console,
                ButtonId::Inventory => ButtonGlyph::Inventory,
                ButtonId::Pda => ButtonGlyph::Pda,
                ButtonId::Torch => {
                    if active {
                        ButtonGlyph::TorchOn
                    } else {
                        ButtonGlyph::TorchOff
                    }
                }
                ButtonId::NightVision => {
                    if active {
                        ButtonGlyph::NightOn
                    } else {
                        ButtonGlyph::NightOff
                    }
                }
                ButtonId::Use => ButtonGlyph::Use,
                ButtonId::Jump => ButtonGlyph::Jump,
                ButtonId::Medkit => ButtonGlyph::Medkit,
                ButtonId::Bandage => ButtonGlyph::Bandage,
                ButtonId::Fire => ButtonGlyph::Fire,
                ButtonId::FireMode => ButtonGlyph::FireMode,
                ButtonId::Reload => ButtonGlyph::Reload,
                ButtonId::AmmoType => ButtonGlyph::AmmoType,
                ButtonId::Throw => ButtonGlyph::Throw,
                ButtonId::GrenadeType => ButtonGlyph::GrenadeType,
                ButtonId::Aim => ButtonGlyph::Aim,
                ButtonId::ZoomIn => ButtonGlyph::ZoomIn,
                ButtonId::ZoomOut => ButtonGlyph::ZoomOut,
                ButtonId::SecondAttack => ButtonGlyph::SecondAttack,
                ButtonId::Slot1
                | ButtonId::Slot2
                | ButtonId::Slot3
                | ButtonId::Slot4
                | ButtonId::Slot5
                | ButtonId::Slot6 => {
                    let key = id.slot_key().unwrap_or(1);
                    if active {
                        ButtonGlyph::SlotOn(key)
                    } else {
                        ButtonGlyph::Slot(key)
                    }
                }
                ButtonId::Crouch => {
                    if self.state.crouch && self.state.low {
                        ButtonGlyph::CrouchLow
                    } else if self.state.crouch {
                        ButtonGlyph::CrouchOn
                    } else {
                        ButtonGlyph::CrouchNormal
                    }
                }
            };
            let chevrons: &'static [EdgeChevron] = if down {
                match id {
                    ButtonId::Jump => &JUMP_CHEVRONS,
                    ButtonId::Crouch => &CROUCH_CHEVRONS,
                    _ => &[],
                }
            } else {
                &[]
            };
            out.push(ButtonDraw {
                id,
                rect,
                centre,
                radius,
                scale: if down { BUTTON_DOWN_SCALE } else { 1.0 },
                opacity: button_opacity,
                down,
                active,
                rim,
                glyph,
                glyph_size: glyph.size_css(),
                glyph_color: glyph.color(),
                chevrons,
            });
        }
        out
    }

    fn build_strip_draw(&self) -> Option<ConsoleStripDraw> {
        if !self.strip_shown() {
            return None;
        }
        let vv = self.layout.effective_visual_viewport();
        let phys_x = vv.offset_left;
        let phys_y = vv.offset_top + vv.height - CONSOLE_STRIP_HEIGHT;
        let phys_w = vv.width;
        let phys_h = CONSOLE_STRIP_HEIGHT;

        let pad_left = self.layout.physical_insets.left.max(CONSOLE_STRIP_MIN_PAD);
        let pad_right = self.layout.physical_insets.right.max(CONSOLE_STRIP_MIN_PAD);
        let inner_w = (phys_w - pad_left - pad_right - 6.0 * CONSOLE_STRIP_GAP).max(0.0);
        let key_w = inner_w / 7.0;
        let cap_inset = (CONSOLE_STRIP_HEIGHT - CONSOLE_KEY_CAP_HEIGHT) * 0.5;

        let bar_rect = self
            .layout
            .physical_rect_to_canvas([phys_x, phys_y, phys_w, phys_h]);
        let orientation = if self.layout.turned {
            StripOrientation::TurnedCounterClockwise
        } else {
            StripOrientation::Upright
        };

        let keys = std::array::from_fn(|i| {
            let spec = CONSOLE_STRIP_KEYS[i];
            let kx = phys_x + pad_left + i as f32 * (key_w + CONSOLE_STRIP_GAP);
            let rect =
                self.layout
                    .physical_rect_to_canvas([kx, phys_y, key_w, CONSOLE_STRIP_HEIGHT]);
            let cap_rect = self.layout.physical_rect_to_canvas([
                kx,
                phys_y + cap_inset,
                key_w,
                CONSOLE_KEY_CAP_HEIGHT,
            ]);
            let down =
                self.strip_keys[i].is_down() || self.preview_strip_key_down == Some(spec.key);
            ConsoleKeyDraw {
                key: spec.key,
                name: spec.name,
                label: spec.label,
                rect,
                cap_rect,
                down,
            }
        });

        Some(ConsoleStripDraw {
            bar_rect,
            orientation,
            keys,
        })
    }
}

/// Two fingers' distance apart, CSS pixels, where they landed (`start`)
/// or are now.
fn finger_gap(fingers: &[Finger], start: bool) -> f32 {
    let at = |f: &Finger| if start { f.start } else { f.at };
    match fingers {
        [a, b] => {
            let (a, b) = (at(a), at(b));
            (a[0] - b[0]).hypot(a[1] - b[1])
        }
        _ => 0.0,
    }
}

/// Whether two fingers that have just slid pinch or scroll (#1360): a
/// pinch when their distance has changed more than their midpoint has
/// moved (fingers moving apart or together, or one still while the other
/// moves toward or away from it), a scroll when they move together.
/// Trackpads tell them apart by the fingers' relative motion (libinput
/// documents a pinch as fingers changing their distance; this measure is
/// ours). A pinch magnifies from `zoom` at their distance then.
fn two_fingers(fingers: &[Finger], zoom: f32) -> TwoFingers {
    let [a, b] = fingers else {
        return TwoFingers::Undecided;
    };
    let spread = (finger_gap(fingers, false) - finger_gap(fingers, true)).abs();
    let mid = |p: [f32; 2], q: [f32; 2]| [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
    let (m0, m1) = (mid(a.start, b.start), mid(a.at, b.at));
    let shift = (m1[0] - m0[0]).hypot(m1[1] - m0[1]);
    if spread > shift {
        TwoFingers::Pinch {
            gap: finger_gap(fingers, true),
            zoom,
        }
    } else {
        TwoFingers::Scroll
    }
}

fn rect_contains([x, y, w, h]: [f32; 4], [px, py]: [f32; 2]) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}

fn reach_of([px, py]: [f32; 2], [ox, oy]: [f32; 2]) -> [f32; 2] {
    [
        ((px - ox) / STICK_RADIUS).clamp(-STICK_MAX_REACH, STICK_MAX_REACH),
        ((py - oy) / STICK_RADIUS).clamp(-STICK_MAX_REACH, STICK_MAX_REACH),
    ]
}

fn clamp_knob_px([mut x, mut y]: [f32; 2], most: f32) -> [f32; 2] {
    let len = x.hypot(y);
    if len > most && len > 0.0 {
        x = x / len * most;
        y = y / len * most;
    }
    [x * STICK_RADIUS, y * STICK_RADIUS]
}

fn past_rim([x, y]: [f32; 2], centre: [f32; 2], was: bool) -> bool {
    let len = x.hypot(y);
    let reach = centre[0].hypot(centre[1]);
    if reach <= 0.0 {
        return false;
    }
    let ahead = (x * centre[0] + y * centre[1]) / reach >= SPRINT_CONE * len;
    ahead && len >= if was { SPRINT_RIM_EXIT } else { SPRINT_RIM }
}

fn on_lock_target([x, y]: [f32; 2], centre: [f32; 2]) -> bool {
    (x - centre[0]).hypot(y - centre[1]) <= LOCK_RADIUS
}

fn sprint_lock_draw(
    [cx, cy]: [f32; 2],
    centre: [f32; 2],
    past_or_locked: bool,
    lit_target: bool,
) -> SprintLockDraw {
    let reach = centre[0].hypot(centre[1]);
    let toward = if reach > 0.0 {
        [centre[0] / reach, centre[1] / reach]
    } else {
        [0.0, -1.0]
    };
    let target_centre = [cx + centre[0] * STICK_RADIUS, cy + centre[1] * STICK_RADIUS];
    let hint_dist = (STICK_RADIUS + reach * STICK_RADIUS - LOCK_TARGET_SIZE * 0.5) * 0.5;
    let hint_centre = [cx + toward[0] * hint_dist, cy + toward[1] * hint_dist];
    let hint_angle_rad = toward[0].atan2(-toward[1]);
    SprintLockDraw {
        hint_centre,
        hint_size: SPRINT_HINT_SIZE,
        hint_angle_rad,
        hint_lit: past_or_locked,
        target_centre,
        target_size: LOCK_TARGET_SIZE,
        target_scale: if past_or_locked {
            LOCK_TARGET_PAST_SCALE
        } else {
            1.0
        },
        target_opacity: if past_or_locked { 1.0 } else { 0.6 },
        target_lit: lit_target,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_centre([x, y, w, h]: [f32; 4]) -> [f32; 2] {
        [x + w * 0.5, y + h * 0.5]
    }

    fn level_state() -> EngineControlState {
        EngineControlState {
            capture: true,
            level: true,
            torch: Some(false),
            ..EngineControlState::default()
        }
    }

    fn cursor_state() -> EngineControlState {
        EngineControlState {
            capture: true,
            cursor_shown: true,
            ..EngineControlState::default()
        }
    }

    #[test]
    fn constants_match_reference_angles_and_geometry() {
        assert!((SWIPE_CONE - 35.0_f32.to_radians().cos()).abs() <= 1e-6);
        assert!((LOCK_MIN_REACH - (SPRINT_RIM + LOCK_RADIUS)).abs() <= 1e-6);

        let phys = SafeInsets {
            top: 59.0,
            right: 0.0,
            bottom: 34.0,
            left: 0.0,
        };
        assert_eq!(phys.in_canvas_frame(false), phys);
        assert_eq!(
            phys.in_canvas_frame(true),
            SafeInsets {
                top: 0.0,
                right: 34.0,
                bottom: 0.0,
                left: 59.0,
            }
        );
    }

    /// The slot buttons show while their slots hold an item, lit for the
    /// active one, the quick-use buttons while one can be used; each presses
    /// its action, and hiding releases it (docs/behavior/active-slot.md,
    /// our design).
    #[test]
    fn slot_and_quick_use_buttons_follow_the_inventory() {
        let mut tc = TouchControls::new(true);
        let mut state = EngineControlState {
            capture: true,
            level: true,
            slots: [None, Some(true), None, None, Some(false), Some(false)],
            medkit: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        let shown: Vec<&str> = (snap.buttons.iter())
            .map(|b| b.name)
            .filter(|n| n.starts_with("slot") || *n == "medkit" || *n == "bandage")
            .collect();
        assert_eq!(shown, ["slot_2", "slot_5", "slot_6", "medkit"]);
        assert!(
            snap.button("slot_2").unwrap().pressed,
            "lit: the active slot"
        );
        assert!(!snap.button("slot_5").unwrap().pressed);
        // Fixed places: slot 6 under Inventory, a row of 56 px steps.
        let inventory = snap.button("inventory").unwrap().rect;
        let six = snap.button("slot_6").unwrap().rect;
        let five = snap.button("slot_5").unwrap().rect;
        assert_eq!((six[0], six[1]), (inventory[0], inventory[1] + 56.0));
        assert_eq!(five[0], six[0] - 56.0);
        let slot_pt = rect_centre(six);
        let medkit_pt = rect_centre(snap.button("medkit").unwrap().rect);
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, slot_pt, 10.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Slot(6),
                pressed: true
            }]
        );
        assert_eq!(
            tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, medkit_pt, 10.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Medkit,
                pressed: true
            }]
        );
        state.slots[5] = None;
        state.medkit = false;
        assert_eq!(
            tc.sync_state(state, 20.0),
            vec![
                Event::TouchButton {
                    button: TouchButton::Slot(6),
                    pressed: false
                },
                Event::TouchButton {
                    button: TouchButton::Medkit,
                    pressed: false
                },
            ]
        );
    }

    /// The Fire button shows while the weapon in the hands fires and holds
    /// `wpn_fire` while touched, a drag from it looking; Fire mode shows
    /// for a weapon with fire modes (weapon-firing.md, our design).
    #[test]
    fn the_fire_buttons_follow_the_weapon_in_the_hands() {
        let mut tc = TouchControls::new(true);
        let mut state = EngineControlState {
            capture: true,
            level: true,
            fire: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        assert!(snap.button("fire").is_some());
        assert!(snap.button("fire_mode").is_none());
        let fire = snap.button("fire").unwrap().rect;
        // Clear of Use, Jump and Crouch.
        for other in ["use", "jump", "crouch"] {
            if let Some(b) = snap.button(other) {
                let r = b.rect;
                let apart = fire[0] + fire[2] <= r[0]
                    || r[0] + r[2] <= fire[0]
                    || fire[1] + fire[3] <= r[1]
                    || r[1] + r[3] <= fire[1];
                assert!(apart, "{other}");
            }
        }
        let at = rect_centre(fire);
        let press = |pressed| Event::TouchButton {
            button: TouchButton::Fire,
            pressed,
        };
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, at, 10.0)
                .events,
            vec![press(true)]
        );
        let moved = [at[0] - 30.0, at[1]];
        let look = tc.on_pointer(1, PointerKind::Touch, PointerPhase::Move, moved, 30.0);
        assert!(!look.events.contains(&press(false)), "still held");
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Up, moved, 50.0)
                .events
                .first(),
            Some(&press(false))
        );
        state.fire_mode = true;
        tc.sync_state(state, 60.0);
        let mode = rect_centre(tc.snapshot(60.0).button("fire_mode").unwrap().rect);
        assert_eq!(
            tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, mode, 70.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::FireMode,
                pressed: true
            }]
        );
    }

    /// Reload and Ammo type show for a weapon with a magazine and with
    /// more than one ammunition type, clear of the other buttons, and press
    /// `wpn_reload` and `wpn_next` (weapon-reloading.md, our design).
    #[test]
    fn the_reload_buttons_follow_the_weapon_in_the_hands() {
        let mut tc = TouchControls::new(true);
        let mut state = EngineControlState {
            capture: true,
            level: true,
            fire: true,
            fire_mode: true,
            reload: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        assert!(snap.button("reload").is_some());
        assert!(snap.button("ammo_type").is_none());
        state.ammo_type = true;
        tc.sync_state(state, 10.0);
        let snap = tc.snapshot(10.0);
        let rect = |name| snap.button(name).unwrap().rect;
        for (a, b) in [
            ("reload", "fire"),
            ("reload", "fire_mode"),
            ("reload", "use"),
            ("ammo_type", "fire"),
            ("ammo_type", "reload"),
            ("ammo_type", "crouch"),
        ] {
            if snap.button(b).is_none() {
                continue;
            }
            let (r, o) = (rect(a), rect(b));
            let apart = r[0] + r[2] <= o[0]
                || o[0] + o[2] <= r[0]
                || r[1] + r[3] <= o[1]
                || o[1] + o[3] <= r[1];
            assert!(apart, "{a} and {b}");
        }
        for (k, (name, button)) in [
            ("reload", TouchButton::Reload),
            ("ammo_type", TouchButton::AmmoType),
        ]
        .into_iter()
        .enumerate()
        {
            let at = rect_centre(rect(name));
            let t = 20.0 + 10.0 * k as f64;
            assert_eq!(
                tc.on_pointer(k as i32 + 1, PointerKind::Touch, PointerPhase::Down, at, t)
                    .events,
                vec![Event::TouchButton {
                    button,
                    pressed: true
                }]
            );
        }
    }

    /// Throw and Grenade type show while their state says (a throwable in
    /// the hands; a grenade with another type in the backpack), clear of
    /// the other buttons; Throw holds `wpn_zoom` while touched
    /// (throwing-hands.md 5.1, our design).
    #[test]
    fn the_throw_buttons_follow_the_throwable_in_the_hands() {
        let mut tc = TouchControls::new(true);
        let state = EngineControlState {
            capture: true,
            level: true,
            fire: true,
            fire_mode: true,
            usable: true,
            throw: true,
            grenade_type: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        let rects: Vec<_> = [
            "throw",
            "grenade_type",
            "fire",
            "fire_mode",
            "use",
            "jump",
            "crouch",
        ]
        .iter()
        .map(|n| (n, snap.button(n).unwrap().rect))
        .collect();
        for (a, ra) in &rects {
            for (b, rb) in &rects {
                if a == b {
                    continue;
                }
                let apart = ra[0] + ra[2] <= rb[0]
                    || rb[0] + rb[2] <= ra[0]
                    || ra[1] + ra[3] <= rb[1]
                    || rb[1] + rb[3] <= ra[1];
                assert!(apart, "{a} {b}");
            }
        }
        let press = |button, pressed| Event::TouchButton { button, pressed };
        let at = rect_centre(snap.button("throw").unwrap().rect);
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, at, 10.0)
                .events,
            vec![press(TouchButton::Throw, true)]
        );
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Up, at, 50.0)
                .events
                .first(),
            Some(&press(TouchButton::Throw, false))
        );
        let at = rect_centre(snap.button("grenade_type").unwrap().rect);
        assert_eq!(
            tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, at, 60.0)
                .events,
            vec![press(TouchButton::GrenadeType, true)]
        );
        tc.sync_state(
            EngineControlState {
                throw: false,
                grenade_type: false,
                ..state
            },
            70.0,
        );
        let snap = tc.snapshot(70.0);
        assert!(snap.button("throw").is_none() && snap.button("grenade_type").is_none());
    }

    /// Aim shows for a weapon that zooms and holds `wpn_zoom` while
    /// touched; Zoom in and Zoom out show while the binoculars are zoomed
    /// (weapon-zoom.md 2, 3.2; our design), clear of the other buttons.
    #[test]
    fn the_aim_buttons_follow_the_weapon_in_the_hands() {
        the_aim_buttons();
    }

    /// Second attack shows with the knife in the hands, in Aim's place,
    /// and holds `wpn_zoom` while touched (knife.md 2; our design).
    #[test]
    fn the_second_attack_button_follows_the_knife() {
        let mut tc = TouchControls::new(true);
        let state = EngineControlState {
            capture: true,
            level: true,
            fire: true,
            second_attack: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        let button = snap.button("second_attack").unwrap();
        let fire = snap.button("fire").unwrap().rect;
        let r = button.rect;
        assert!(r[0] + r[2] <= fire[0] || fire[0] + fire[2] <= r[0] || r[1] + r[3] <= fire[1]);
        let press = |button, pressed| Event::TouchButton { button, pressed };
        let at = rect_centre(r);
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, at, 10.0)
                .events,
            vec![press(TouchButton::SecondAttack, true)]
        );
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Up, at, 50.0)
                .events
                .first(),
            Some(&press(TouchButton::SecondAttack, false))
        );
        tc.sync_state(
            EngineControlState {
                second_attack: false,
                ..state
            },
            70.0,
        );
        assert!(tc.snapshot(70.0).button("second_attack").is_none());
    }

    fn the_aim_buttons() {
        let mut tc = TouchControls::new(true);
        let state = EngineControlState {
            capture: true,
            level: true,
            usable: true,
            aim: true,
            zoom_steps: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        let names = [
            "aim", "zoom_in", "zoom_out", "fire", "use", "jump", "crouch",
        ];
        let rects: Vec<_> = (names.iter())
            .map(|n| (n, snap.button(n).map(|b| b.rect)))
            .collect();
        for (a, ra) in &rects {
            for (b, rb) in &rects {
                let (Some(ra), Some(rb)) = (ra, rb) else {
                    continue;
                };
                if a == b {
                    continue;
                }
                let apart = ra[0] + ra[2] <= rb[0]
                    || rb[0] + rb[2] <= ra[0]
                    || ra[1] + ra[3] <= rb[1]
                    || rb[1] + rb[3] <= ra[1];
                assert!(apart, "{a} {b}");
            }
        }
        let press = |button, pressed| Event::TouchButton { button, pressed };
        let at = rect_centre(snap.button("aim").unwrap().rect);
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, at, 10.0)
                .events,
            vec![press(TouchButton::Aim, true)]
        );
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Up, at, 50.0)
                .events
                .first(),
            Some(&press(TouchButton::Aim, false))
        );
        let at = rect_centre(snap.button("zoom_in").unwrap().rect);
        assert_eq!(
            tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, at, 60.0)
                .events,
            vec![press(TouchButton::ZoomIn, true)]
        );
        tc.sync_state(
            EngineControlState {
                aim: false,
                zoom_steps: false,
                ..state
            },
            70.0,
        );
        let snap = tc.snapshot(70.0);
        assert!(
            ["aim", "zoom_in", "zoom_out"]
                .iter()
                .all(|n| snap.button(n).is_none())
        );
    }

    #[test]
    fn view_transitions_cancel_stick_keep_pda_and_release_hidden_toggles() {
        let mut tc = TouchControls::new(true);
        assert_eq!(tc.main_view(), View::Hidden);

        // Hidden -> Level.
        let mut state = EngineControlState {
            capture: true,
            level: true,
            torch: Some(false),
            night_vision: Some(false),
            usable: true,
            ..EngineControlState::default()
        };
        assert!(tc.sync_state(state, 0.0).is_empty());
        assert_eq!(tc.main_view(), View::Level);

        let snap = tc.snapshot(0.0);
        let torch_pt = rect_centre(snap.button("torch").unwrap().rect);
        let nv_pt = rect_centre(snap.button("night_vision").unwrap().rect);
        let use_pt = rect_centre(snap.button("use").unwrap().rect);
        let pda_pt = rect_centre(snap.button("pda").unwrap().rect);
        let jump_pt = rect_centre(snap.button("jump").unwrap().rect);

        // Hold Torch, NightVision, Use; hiding each immediately releases it.
        assert_eq!(
            tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, torch_pt, 10.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Torch,
                pressed: true
            }]
        );
        assert_eq!(
            tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, nv_pt, 10.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::NightVision,
                pressed: true
            }]
        );
        assert_eq!(
            tc.on_pointer(3, PointerKind::Touch, PointerPhase::Down, use_pt, 10.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Use,
                pressed: true
            }]
        );

        state.torch = None;
        state.night_vision = None;
        state.usable = false;
        assert_eq!(
            tc.sync_state(state, 20.0),
            vec![
                Event::TouchButton {
                    button: TouchButton::Torch,
                    pressed: false
                },
                Event::TouchButton {
                    button: TouchButton::NightVision,
                    pressed: false
                },
                Event::TouchButton {
                    button: TouchButton::Use,
                    pressed: false
                },
            ]
        );

        // Hold level stick, Jump, and PDA, then transition Level -> Cursor over open PDA:
        // stick cancels (no lock!), Jump releases, PDA stays held!
        tc.on_pointer(
            10,
            PointerKind::Touch,
            PointerPhase::Down,
            [160.0, 500.0],
            30.0,
        );
        tc.on_pointer(
            10,
            PointerKind::Touch,
            PointerPhase::Move,
            [160.0, 380.0],
            40.0,
        );
        tc.on_pointer(11, PointerKind::Touch, PointerPhase::Down, jump_pt, 40.0);
        tc.on_pointer(12, PointerKind::Touch, PointerPhase::Down, pda_pt, 40.0);

        state.level = false;
        state.pda = true;
        state.cursor_shown = true;
        let events = tc.sync_state(state, 50.0);
        assert_eq!(tc.main_view(), View::Cursor);
        assert!(tc.pda_shown());
        assert_eq!(
            events,
            vec![
                Event::TouchStickCancel,
                Event::TouchButton {
                    button: TouchButton::Jump,
                    pressed: false
                },
            ]
        );
        assert!(tc.snapshot(50.0).button("pda").unwrap().down);

        // Opening console over PDA transitions Cursor -> Pda, still keeping PDA held.
        state.console_open = true;
        assert!(tc.sync_state(state, 60.0).is_empty());
        assert_eq!(tc.main_view(), View::Pda);
        assert!(tc.pda_shown());
        assert!(tc.snapshot(60.0).button("pda").unwrap().down);

        // Lifting PDA now releases it cleanly; losing capture transitions to Hidden.
        assert_eq!(
            tc.on_pointer(12, PointerKind::Touch, PointerPhase::Up, pda_pt, 70.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Pda,
                pressed: false
            }]
        );
        state.capture = false;
        assert!(tc.sync_state(state, 80.0).is_empty());
        assert_eq!(tc.main_view(), View::Hidden);
    }

    #[test]
    fn intro_movie_touch_passes_through_while_live_touch_wakes_controls() {
        let mut tc = TouchControls::new(false);
        // Intro movie: capture=true, level/cursor/pda/console all false -> not consumed, stays untouched.
        tc.sync_state(
            EngineControlState {
                capture: true,
                ..EngineControlState::default()
            },
            0.0,
        );
        let out = tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Down,
            [400.0, 300.0],
            10.0,
        );
        assert!(!out.consumed);
        assert!(!tc.touched());

        // Even on a coarse-pointer device (touched=true), intro movie touches pass through!
        let mut mobile = TouchControls::new(true);
        mobile.sync_state(
            EngineControlState {
                capture: true,
                ..EngineControlState::default()
            },
            0.0,
        );
        let out = mobile.on_pointer(
            2,
            PointerKind::Touch,
            PointerPhase::Down,
            [400.0, 300.0],
            10.0,
        );
        assert!(!out.consumed);

        // Once level controls are live, a touch on desktop sets touched=true and is consumed.
        tc.sync_state(level_state(), 20.0);
        assert_eq!(tc.main_view(), View::Hidden);
        let out = tc.on_pointer(
            3,
            PointerKind::Touch,
            PointerPhase::Down,
            [700.0, 300.0],
            30.0,
        );
        assert!(out.consumed);
        assert!(tc.touched());
        assert_eq!(tc.main_view(), View::Level);

        // Mouse events are never consumed.
        let mouse = tc.on_pointer(
            4,
            PointerKind::Mouse,
            PointerPhase::Down,
            [160.0, 500.0],
            40.0,
        );
        assert!(!mouse.consumed);
    }

    #[test]
    fn level_stick_aim_hysteresis_lock_and_cancel() {
        let mut tc = TouchControls::new(true);
        tc.set_layout(ViewportLayout {
            width: 844.0,
            height: 390.0,
            dpr: 3.0,
            turned: false,
            physical_insets: SafeInsets {
                top: 0.0,
                right: 59.0,
                bottom: 21.0,
                left: 59.0,
            },
            visual_viewport: None,
        });
        let mut state = level_state();
        tc.sync_state(state, 0.0);

        // 1. Open space: straight ahead at LOCK_REACH (2.1).
        let open_aim = tc.layout().aim([200.0, 260.0]);
        assert!((open_aim[0] - 0.0).abs() < 1e-5);
        assert!((open_aim[1] - (-LOCK_REACH)).abs() < 1e-5);

        // 2. High thumb (`safe.top + EDGE + 142`): closer straight ahead (< 2.1, >= LOCK_MIN_REACH).
        let menu_top = EDGE;
        let closer_aim = tc.layout().aim([200.0, menu_top + 142.0]);
        assert!(closer_aim[0].abs() < 1e-5);
        let closer_reach = -closer_aim[1];
        assert!((LOCK_MIN_REACH..LOCK_REACH).contains(&closer_reach));
        assert!((closer_reach - 1.95).abs() < 1e-4);

        // 3. Top corner (`safe.top + EDGE + 4`): turned clockwise (+x > 0).
        let aside_aim = tc.layout().aim([200.0, menu_top + 4.0]);
        assert!(
            aside_aim[0] > 0.5,
            "turned clockwise toward +x: {aside_aim:?}"
        );
        let hit = LOCK_RADIUS * STICK_RADIUS;
        assert!(menu_top + 4.0 + aside_aim[1] * STICK_RADIUS - hit >= menu_top - 1e-3);

        // 4. Sprint hysteresis (`SPRINT_RIM = 1.3`, `SPRINT_RIM_EXIT = 1.15`) and lock on target.
        let origin = [200.0, 260.0];
        let down = tc.on_pointer(1, PointerKind::Touch, PointerPhase::Down, origin, 0.0);
        assert_eq!(
            down.events,
            vec![
                Event::TouchLockTarget {
                    centre: [0.0, -LOCK_REACH]
                },
                Event::TouchStick { value: [0.0, 0.0] },
            ]
        );
        assert!(!tc.snapshot(0.0).stick.unwrap().past);

        // 1.25 radii forward: below SPRINT_RIM (1.3) -> not past.
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Move,
            [origin[0], origin[1] - 1.25 * STICK_RADIUS],
            10.0,
        );
        assert!(!tc.snapshot(10.0).stick.unwrap().past);

        // 1.35 radii forward: crosses SPRINT_RIM -> past!
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Move,
            [origin[0], origin[1] - 1.35 * STICK_RADIUS],
            20.0,
        );
        assert!(tc.snapshot(20.0).stick.unwrap().past);

        // Back to 1.20 radii: above SPRINT_RIM_EXIT (1.15) -> stays past!
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Move,
            [origin[0], origin[1] - 1.20 * STICK_RADIUS],
            30.0,
        );
        assert!(tc.snapshot(30.0).stick.unwrap().past);

        // Back to 1.10 radii: below SPRINT_RIM_EXIT -> exits past!
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Move,
            [origin[0], origin[1] - 1.10 * STICK_RADIUS],
            40.0,
        );
        assert!(!tc.snapshot(40.0).stick.unwrap().past);

        // Push onto target `[0, -2.1]` while engine reports `sprint = true`, then lift -> locked!
        state.sprint = true;
        tc.sync_state(state, 50.0);
        let target_px = [origin[0], origin[1] - LOCK_REACH * STICK_RADIUS];
        tc.on_pointer(1, PointerKind::Touch, PointerPhase::Move, target_px, 60.0);
        let snap = tc.snapshot(60.0).stick.unwrap();
        assert!(snap.past && snap.on_target);

        let up = tc.on_pointer(1, PointerKind::Touch, PointerPhase::Up, target_px, 70.0);
        assert_eq!(up.events.len(), 2);
        assert_eq!(up.events[1], Event::TouchStick { value: [0.0, 0.0] });
        let locked_snap = tc.snapshot(70.0).stick.unwrap();
        assert!(locked_snap.locked && !locked_snap.held);

        // Touching stick again unlocks; pointercancel on target does NOT lock.
        tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, origin, 80.0);
        assert!(!tc.snapshot(80.0).stick.unwrap().locked);
        tc.on_pointer(2, PointerKind::Touch, PointerPhase::Move, target_px, 90.0);
        let cancel = tc.on_pointer(
            2,
            PointerKind::Touch,
            PointerPhase::Cancel,
            target_px,
            100.0,
        );
        assert_eq!(cancel.events, vec![Event::TouchStickCancel]);
        state.lock = false;
        tc.sync_state(state, 100.0);
        assert!(!tc.snapshot(100.0).stick.unwrap().locked);
    }

    #[test]
    fn look_smoothing_jump_drag_and_crouch_gestures() {
        let mut tc = TouchControls::new(true);
        let mut state = level_state();
        tc.sync_state(state, 0.0);

        // 1. Exponential look smoothing (`LOOK_SMOOTH_MS = 75`).
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Down,
            [700.0, 300.0],
            100.0,
        );
        let m1 = tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Move,
            [775.0, 300.0],
            175.0,
        );
        // 75 px over 75 ms -> raw speed 1000 px/s, weight = 1 - e^-1.
        let expected_s1 = 1000.0 * (1.0 - (-1.0_f64).exp());
        match m1.events[0] {
            Event::TouchLookDelta { delta, speed } => {
                assert_eq!(delta, [75.0, 0.0]);
                assert!((speed as f64 - expected_s1).abs() < 1e-2);
            }
            other => panic!("unexpected event: {other:?}"),
        }
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Up,
            [775.0, 300.0],
            180.0,
        );

        // 2. Jump drag-to-look past `BUTTON_DRAG` (`10 px`).
        let jump_pt = rect_centre(tc.snapshot(200.0).button("jump").unwrap().rect);
        let down = tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, jump_pt, 200.0);
        assert_eq!(
            down.events,
            vec![Event::TouchButton {
                button: TouchButton::Jump,
                pressed: true
            }]
        );
        // Within 10 px: no look delta yet.
        assert!(
            tc.on_pointer(
                2,
                PointerKind::Touch,
                PointerPhase::Move,
                [jump_pt[0] - 8.0, jump_pt[1]],
                210.0,
            )
            .events
            .is_empty()
        );
        // Past 10 px: starts look from that threshold point, next move emits TouchLookDelta.
        assert!(
            tc.on_pointer(
                2,
                PointerKind::Touch,
                PointerPhase::Move,
                [jump_pt[0] - 15.0, jump_pt[1]],
                220.0,
            )
            .events
            .is_empty()
        );
        let look_ev = tc.on_pointer(
            2,
            PointerKind::Touch,
            PointerPhase::Move,
            [jump_pt[0] - 45.0, jump_pt[1]],
            250.0,
        );
        assert!(matches!(
            look_ev.events.as_slice(),
            [Event::TouchLookDelta {
                delta: [-30.0, 0.0],
                ..
            }]
        ));
        assert_eq!(
            tc.on_pointer(
                2,
                PointerKind::Touch,
                PointerPhase::Up,
                [jump_pt[0] - 45.0, jump_pt[1]],
                260.0,
            )
            .events,
            vec![Event::TouchButton {
                button: TouchButton::Jump,
                pressed: false
            }]
        );

        // 3. Crouch: standing press toggles immediately; while crouched waits on press,
        // downward swipe within 35° triggers `CrouchLow` without standing up, sideways
        // drag stands up + looks, tap stands up on release, cancel does nothing.
        let crouch_pt = rect_centre(tc.snapshot(300.0).button("crouch").unwrap().rect);
        assert_eq!(
            tc.on_pointer(3, PointerKind::Touch, PointerPhase::Down, crouch_pt, 300.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Crouch,
                pressed: true
            }]
        );
        assert_eq!(
            tc.on_pointer(3, PointerKind::Touch, PointerPhase::Up, crouch_pt, 310.0)
                .events,
            vec![Event::TouchButton {
                button: TouchButton::Crouch,
                pressed: false
            }]
        );

        state.crouch = true;
        tc.sync_state(state, 320.0);

        // Waiting on press while crouched:
        assert!(
            tc.on_pointer(4, PointerKind::Touch, PointerPhase::Down, crouch_pt, 330.0)
                .events
                .is_empty()
        );
        // Swipe down within 35° cone (e.g. dx=5, dy=20 -> angle ~14° < 35°): CrouchLow only!
        assert_eq!(
            tc.on_pointer(
                4,
                PointerKind::Touch,
                PointerPhase::Move,
                [crouch_pt[0] + 5.0, crouch_pt[1] + 20.0],
                340.0,
            )
            .events,
            vec![
                Event::TouchButton {
                    button: TouchButton::CrouchLow,
                    pressed: true
                },
                Event::TouchButton {
                    button: TouchButton::CrouchLow,
                    pressed: false
                },
            ]
        );
        assert!(
            tc.on_pointer(
                4,
                PointerKind::Touch,
                PointerPhase::Up,
                [crouch_pt[0] + 5.0, crouch_pt[1] + 20.0],
                350.0,
            )
            .events
            .is_empty()
        );

        // Cancelled tap while crouched emits nothing:
        tc.on_pointer(5, PointerKind::Touch, PointerPhase::Down, crouch_pt, 360.0);
        assert!(
            tc.on_pointer(
                5,
                PointerKind::Touch,
                PointerPhase::Cancel,
                crouch_pt,
                370.0
            )
            .events
            .is_empty()
        );

        // Sideways drag while crouched presses Crouch on threshold and looks on next move:
        tc.on_pointer(6, PointerKind::Touch, PointerPhase::Down, crouch_pt, 380.0);
        assert_eq!(
            tc.on_pointer(
                6,
                PointerKind::Touch,
                PointerPhase::Move,
                [crouch_pt[0] - 20.0, crouch_pt[1]],
                390.0,
            )
            .events,
            vec![Event::TouchButton {
                button: TouchButton::Crouch,
                pressed: true
            }]
        );
        assert!(matches!(
            tc.on_pointer(
                6,
                PointerKind::Touch,
                PointerPhase::Move,
                [crouch_pt[0] - 40.0, crouch_pt[1]],
                405.0,
            )
            .events
            .as_slice(),
            [Event::TouchLookDelta {
                delta: [-20.0, 0.0],
                ..
            }]
        ));
        assert_eq!(
            tc.on_pointer(
                6,
                PointerKind::Touch,
                PointerPhase::Up,
                [crouch_pt[0] - 40.0, crouch_pt[1]],
                410.0,
            )
            .events,
            vec![Event::TouchButton {
                button: TouchButton::Crouch,
                pressed: false
            }]
        );

        // Plain tap while crouched presses and releases Crouch on lift:
        tc.on_pointer(7, PointerKind::Touch, PointerPhase::Down, crouch_pt, 420.0);
        assert_eq!(
            tc.on_pointer(7, PointerKind::Touch, PointerPhase::Up, crouch_pt, 430.0)
                .events,
            vec![
                Event::TouchButton {
                    button: TouchButton::Crouch,
                    pressed: true
                },
                Event::TouchButton {
                    button: TouchButton::Crouch,
                    pressed: false
                },
            ]
        );
    }

    #[test]
    fn cursor_mode_is_trackpad_emulation_with_taps_drags_and_two_finger_wheel() {
        let mut tc = TouchControls::new(true);
        tc.sync_state(cursor_state(), 0.0);
        assert_eq!(tc.main_view(), View::Cursor);
        // No stick and no cursor buttons: Menu, and the whole canvas a
        // trackpad.
        assert!(tc.draw(0.0).stick.is_none());
        let snap = tc.snapshot(0.0);
        assert!(snap.stick.is_none() && snap.move_area.is_none());
        assert_eq!(snap.trackpad_area, Some([0.0, 0.0, 1024.0, 768.0]));
        assert_eq!(
            snap.buttons.iter().map(|b| b.name).collect::<Vec<_>>(),
            ["menu"]
        );
        let menu_pt = rect_centre(snap.button("menu").unwrap().rect);
        let click = |pressed| Event::CursorButton {
            button: CursorButton::Click,
            pressed,
        };
        let right = |pressed| Event::CursorButton {
            button: CursorButton::RightClick,
            pressed,
        };
        let t = std::cell::Cell::new(0.0);
        let ev = |tc: &mut TouchControls, id, phase, at: [f32; 2], dt: f64| {
            t.set(t.get() + dt);
            let out = tc.on_pointer(id, PointerKind::Touch, phase, at, t.get());
            assert!(out.consumed);
            (out.events, out.activation, t.get())
        };
        use PointerPhase::{Down, Move, Up};

        // Menu is Back.
        assert_eq!(
            ev(&mut tc, 1, Down, menu_pt, 10.0).0,
            [Event::CursorButton {
                button: CursorButton::Back,
                pressed: true
            }]
        );
        ev(&mut tc, 1, Up, menu_pt, 10.0);

        // A slide moves the cursor relatively, but only past the tap's slop,
        // then with the travel held back; no click.
        assert!(ev(&mut tc, 2, Down, [500.0, 400.0], 1000.0).0.is_empty());
        assert!(ev(&mut tc, 2, Move, [505.0, 400.0], 10.0).0.is_empty());
        let (out, ..) = ev(&mut tc, 2, Move, [520.0, 400.0], 10.0);
        let [Event::CursorMotion { delta: [dx, dy] }] = out[..] else {
            panic!("{out:?}");
        };
        assert!(dx > 20.0 * TRACK_GAIN_SLOW && dx < 20.0 * TRACK_GAIN_FAST && dy == 0.0);
        assert!(ev(&mut tc, 2, Up, [520.0, 400.0], 10.0).0.is_empty());

        // Acceleration: the same travel goes further fast than slowly.
        let slide = |tc: &mut TouchControls, id, step_ms: f64| {
            ev(tc, id, Down, [100.0, 300.0], 1000.0);
            let mut x = 0.0;
            for i in 1..=10 {
                for e in ev(tc, id, Move, [100.0 + 20.0 * i as f32, 300.0], step_ms).0 {
                    if let Event::CursorMotion { delta } = e {
                        x += delta[0];
                    }
                }
            }
            ev(tc, id, Up, [300.0, 300.0], step_ms);
            x
        };
        let slow = slide(&mut tc, 3, 200.0);
        let fast = slide(&mut tc, 4, 5.0);
        assert!((slow - 200.0 * trackpad_gain(100.0)).abs() < 1.0, "{slow}");
        assert!(fast > 2.0 * slow, "{fast} against {slow}");

        // A tap is the left button, pressed at once and released once no
        // touch follows within the drag wait.
        let (_, _, t0) = ev(&mut tc, 5, Down, [500.0, 400.0], 1000.0);
        assert_eq!(ev(&mut tc, 5, Up, [503.0, 401.0], 50.0).0, [click(true)]);
        assert!(tc.sync_state(cursor_state(), t0 + 100.0).is_empty());
        assert_eq!(
            tc.sync_state(cursor_state(), t0 + 50.0 + TAP_DRAG_MS),
            [click(false)]
        );

        // Two taps are a double click: the second's press follows its
        // release at once.
        ev(&mut tc, 6, Down, [500.0, 400.0], 1000.0);
        assert_eq!(ev(&mut tc, 6, Up, [500.0, 400.0], 40.0).0, [click(true)]);
        assert!(ev(&mut tc, 7, Down, [500.0, 400.0], 60.0).0.is_empty());
        assert_eq!(
            ev(&mut tc, 7, Up, [500.0, 400.0], 40.0).0,
            [click(false), click(true), click(false)]
        );

        // Tap, then touch again and slide: a drag with the left button
        // held; lifting drops.
        ev(&mut tc, 8, Down, [500.0, 400.0], 1000.0);
        assert_eq!(ev(&mut tc, 8, Up, [500.0, 400.0], 40.0).0, [click(true)]);
        assert!(ev(&mut tc, 9, Down, [500.0, 400.0], 60.0).0.is_empty());
        let (out, _, t1) = ev(&mut tc, 9, Move, [540.0, 400.0], 300.0);
        assert!(matches!(out[..], [Event::CursorMotion { .. }]));
        assert!(tc.sync_state(cursor_state(), t1).is_empty(), "held on");
        assert_eq!(ev(&mut tc, 9, Up, [540.0, 400.0], 10.0).0, [click(false)]);

        // A two-finger tap is the right button.
        ev(&mut tc, 10, Down, [400.0, 400.0], 1000.0);
        assert!(ev(&mut tc, 11, Down, [500.0, 400.0], 20.0).0.is_empty());
        // A third finger does nothing.
        assert!(ev(&mut tc, 12, Down, [600.0, 400.0], 5.0).0.is_empty());
        assert!(ev(&mut tc, 12, Up, [600.0, 400.0], 5.0).0.is_empty());
        assert!(ev(&mut tc, 10, Up, [400.0, 400.0], 30.0).0.is_empty());
        assert_eq!(
            ev(&mut tc, 11, Up, [500.0, 400.0], 10.0).0,
            [right(true), right(false)]
        );

        // Two fingers sliding vertically are wheel steps, up toward the
        // content's end (natural scrolling); sideways nothing.
        ev(&mut tc, 13, Down, [400.0, 400.0], 1000.0);
        ev(&mut tc, 14, Down, [500.0, 400.0], 10.0);
        assert_eq!(
            ev(
                &mut tc,
                13,
                Move,
                [400.0, 400.0 - 2.0 * WHEEL_STEP_PX],
                10.0
            )
            .0,
            [Event::Wheel { steps: 1 }]
        );
        assert_eq!(
            ev(
                &mut tc,
                14,
                Move,
                [500.0, 400.0 - 2.0 * WHEEL_STEP_PX],
                10.0
            )
            .0,
            [Event::Wheel { steps: 1 }]
        );
        assert!(
            ev(
                &mut tc,
                13,
                Move,
                [600.0, 400.0 - 2.0 * WHEEL_STEP_PX],
                10.0
            )
            .0
            .is_empty()
        );
        assert_eq!(
            ev(
                &mut tc,
                14,
                Move,
                [500.0, 400.0 + 2.0 * WHEEL_STEP_PX],
                10.0
            )
            .0,
            [Event::Wheel { steps: -2 }]
        );
        // Lifted one by one: no tap, and the finger left moves nothing.
        assert!(
            ev(&mut tc, 13, Up, [600.0, 400.0 - 2.0 * WHEEL_STEP_PX], 10.0)
                .0
                .is_empty()
        );
        assert!(ev(&mut tc, 14, Move, [700.0, 600.0], 10.0).0.is_empty());
        assert!(ev(&mut tc, 14, Up, [700.0, 600.0], 10.0).0.is_empty());

        // Over the name field a tap clicks whole and asks the page to focus
        // its input within the gesture.
        tc.sync_state(
            EngineControlState {
                over_text_field: true,
                ..cursor_state()
            },
            t.get() + 1000.0,
        );
        ev(&mut tc, 15, Down, [500.0, 400.0], 1000.0);
        let (out, activation, _) = ev(&mut tc, 15, Up, [500.0, 400.0], 30.0);
        assert_eq!(out, [click(true), click(false)]);
        assert_eq!(activation, Some(ActivationHint::FocusText));

        // A tap's button held as the view changes is released.
        tc.sync_state(cursor_state(), t.get() + 1000.0);
        ev(&mut tc, 16, Down, [500.0, 400.0], 1000.0);
        assert_eq!(ev(&mut tc, 16, Up, [500.0, 400.0], 30.0).0, [click(true)]);
        assert_eq!(tc.sync_state(level_state(), t.get() + 10.0), [click(false)]);
    }

    /// A tap's release, let go by the synchronization after the app's
    /// update once its drag wait is over, reaches the next frame's update
    /// rather than this frame's actions, which end unseen (#1381).
    #[test]
    fn a_taps_release_let_go_after_the_update_reaches_the_next_frame() {
        use crate::core::input::{Action, Control, Input, MouseButton};
        let left = Control::Mouse(MouseButton::Left);
        let mut input = Input::default();
        input.set_pad_cursor(true);
        let mut tc = TouchControls::new(true);
        assert!(tc.sync_state(cursor_state(), 0.0).is_empty());
        for (phase, time) in [(PointerPhase::Down, 1000.0), (PointerPhase::Up, 1050.0)] {
            let out = tc.on_pointer(1, PointerKind::Touch, phase, [500.0, 400.0], time);
            for event in out.events {
                input.handle(event);
            }
        }
        // The frame whose update takes the press.
        assert_eq!(
            input.actions(),
            [Action::Press {
                control: left,
                double: false
            }]
        );
        assert!(tc.sync_state(cursor_state(), 1060.0).is_empty());
        input.end_frame();
        // A later frame: the wait is over after its update.
        assert!(input.actions().is_empty());
        for event in tc.sync_state(cursor_state(), 1050.0 + TAP_DRAG_MS) {
            input.handle_next_frame(event);
        }
        assert!(input.actions().is_empty());
        input.end_frame();
        assert_eq!(input.actions(), [Action::Release { control: left }]);
        assert!(input.held().is_empty());
    }

    #[test]
    fn cursor_mode_pinch_magnifies_the_picture_and_never_reaches_the_game() {
        let mut tc = TouchControls::new(true);
        tc.sync_state(cursor_state(), 0.0);
        let t = std::cell::Cell::new(0.0);
        let ev = |tc: &mut TouchControls, id, phase, at: [f32; 2]| {
            t.set(t.get() + 10.0);
            let out = tc.on_pointer(id, PointerKind::Touch, phase, at, t.get());
            assert!(out.consumed);
            out.events
        };
        use PointerPhase::{Down, Move, Up};
        assert_eq!(tc.zoom(), 1.0);
        assert_eq!(tc.draw(0.0).zoom, 1.0);

        // Fingers moving apart magnify by their distance's ratio, sending
        // nothing to the game.
        assert!(ev(&mut tc, 1, Down, [400.0, 400.0]).is_empty());
        assert!(ev(&mut tc, 2, Down, [500.0, 400.0]).is_empty());
        assert!(ev(&mut tc, 1, Move, [380.0, 400.0]).is_empty());
        assert!(ev(&mut tc, 2, Move, [520.0, 400.0]).is_empty());
        assert!((tc.zoom() - 1.4).abs() < 1e-5, "{}", tc.zoom());
        // Their vertical slide now is still the pinch, no wheel.
        assert!(ev(&mut tc, 1, Move, [380.0, 300.0]).is_empty());
        assert!(ev(&mut tc, 2, Move, [520.0, 300.0]).is_empty());
        assert!((tc.zoom() - 1.4).abs() < 1e-5);
        // Up to MAX_ZOOM at most.
        assert!(ev(&mut tc, 2, Move, [1000.0, 300.0]).is_empty());
        assert_eq!(tc.zoom(), MAX_ZOOM);
        assert!(ev(&mut tc, 1, Up, [380.0, 300.0]).is_empty());
        assert!(ev(&mut tc, 2, Up, [1000.0, 300.0]).is_empty());
        assert_eq!(tc.snapshot(t.get()).zoom, MAX_ZOOM);
        assert_eq!(tc.draw(t.get()).zoom, MAX_ZOOM);

        // Magnified, the cursor crosses the picture as fast as unmagnified:
        // its UI travel divided by the zoom.
        ev(&mut tc, 3, Down, [100.0, 300.0]);
        let mut x = 0.0;
        for i in 1..=10 {
            t.set(t.get() + 190.0);
            for e in ev(&mut tc, 3, Move, [100.0 + 20.0 * i as f32, 300.0]) {
                if let Event::CursorMotion { delta } = e {
                    x += delta[0];
                }
            }
        }
        ev(&mut tc, 3, Up, [300.0, 300.0]);
        assert!(
            (x - 200.0 * trackpad_gain(100.0) / MAX_ZOOM).abs() < 0.5,
            "{x}"
        );

        // One finger still and the other moving toward it pinches in, down
        // to the picture's own size.
        ev(&mut tc, 4, Down, [200.0, 400.0]);
        ev(&mut tc, 5, Down, [600.0, 400.0]);
        assert!(ev(&mut tc, 5, Move, [400.0, 400.0]).is_empty());
        assert!((tc.zoom() - MAX_ZOOM / 2.0).abs() < 1e-5, "{}", tc.zoom());
        assert!(ev(&mut tc, 5, Move, [210.0, 400.0]).is_empty());
        assert_eq!(tc.zoom(), 1.0);
        ev(&mut tc, 4, Up, [200.0, 400.0]);
        ev(&mut tc, 5, Up, [210.0, 400.0]);

        // Fingers sliding together scroll and never zoom, even as their
        // distance then changes.
        ev(&mut tc, 6, Down, [400.0, 400.0]);
        ev(&mut tc, 7, Down, [500.0, 400.0]);
        assert!(ev(&mut tc, 6, Move, [400.0, 388.0]).is_empty());
        ev(&mut tc, 7, Move, [500.0, 388.0]);
        ev(&mut tc, 7, Move, [700.0, 388.0]);
        assert_eq!(tc.zoom(), 1.0);
        ev(&mut tc, 6, Up, [400.0, 388.0]);
        ev(&mut tc, 7, Up, [700.0, 388.0]);

        // Leaving the cursor's screens ends the magnification.
        ev(&mut tc, 8, Down, [400.0, 400.0]);
        ev(&mut tc, 9, Down, [500.0, 400.0]);
        ev(&mut tc, 9, Move, [600.0, 400.0]);
        assert_eq!(tc.zoom(), 2.0);
        tc.sync_state(level_state(), t.get());
        assert_eq!(tc.zoom(), 1.0);
    }

    #[test]
    fn trackpad_gain_rises_linearly_between_the_speeds() {
        assert_eq!(trackpad_gain(0.0), TRACK_GAIN_SLOW);
        assert_eq!(trackpad_gain(TRACK_SLOW_SPEED), TRACK_GAIN_SLOW);
        assert_eq!(trackpad_gain(10_000.0), TRACK_GAIN_FAST);
        let mid = (TRACK_SLOW_SPEED + TRACK_FAST_SPEED) * 0.5;
        assert!((trackpad_gain(mid) - (TRACK_GAIN_SLOW + TRACK_GAIN_FAST) * 0.5).abs() < 1e-5);
        assert_eq!(trackpad_gain(f32::NAN), TRACK_GAIN_SLOW);
    }

    #[test]
    fn console_button_area_and_strip_in_landscape_and_upright_portrait() {
        let mut tc = TouchControls::new(true);
        tc.set_layout(ViewportLayout {
            width: 844.0,
            height: 390.0,
            dpr: 3.0,
            turned: false,
            physical_insets: SafeInsets {
                top: 0.0,
                right: 59.0,
                bottom: 21.0,
                left: 59.0,
            },
            visual_viewport: None,
        });

        // 1. Over cursor menu: Console sits right of Menu (`safe.left + 16 + 56`).
        let mut state = EngineControlState {
            capture: true,
            cursor_shown: true,
            console_opens_over_menu: true,
            ..EngineControlState::default()
        };
        tc.sync_state(state, 0.0);
        let snap = tc.snapshot(0.0);
        let menu_rect = snap.button("menu").unwrap().rect;
        let console_rect = snap.button("console").unwrap().rect;
        assert_eq!(console_rect[0], menu_rect[0] + 56.0);
        assert_eq!(console_rect[1], menu_rect[1]);

        // Pen tap on Console returns FocusConsole synchronously on Up;
        // Touch tap defers FocusConsole to `on_touch_end()`.
        let c_pt = rect_centre(console_rect);
        tc.on_pointer(1, PointerKind::Pen, PointerPhase::Down, c_pt, 10.0);
        let pen_up = tc.on_pointer(1, PointerKind::Pen, PointerPhase::Up, c_pt, 20.0);
        assert_eq!(pen_up.activation, Some(ActivationHint::FocusConsole));
        assert_eq!(
            pen_up.events,
            vec![
                Event::TouchButton {
                    button: TouchButton::Console,
                    pressed: true
                },
                Event::TouchButton {
                    button: TouchButton::Console,
                    pressed: false
                },
            ]
        );

        tc.on_pointer(2, PointerKind::Touch, PointerPhase::Down, c_pt, 30.0);
        let touch_up = tc.on_pointer(2, PointerKind::Touch, PointerPhase::Up, c_pt, 40.0);
        assert_eq!(touch_up.activation, None);
        assert_eq!(tc.on_touch_end(), Some(ActivationHint::FocusConsole));
        assert_eq!(tc.on_touch_end(), None);

        // 2. Console open without keyboard focus: top-half `console_area` raises keyboard.
        state.console_open = true;
        state.console_opens_over_menu = false;
        state.console_focused = false;
        tc.sync_state(state, 50.0);
        assert!(!tc.strip_shown());
        assert_eq!(tc.console_lift(), 0.0);
        assert_eq!(
            tc.snapshot(50.0).console_area,
            Some([0.0, 0.0, 844.0, 195.0])
        );

        tc.on_pointer(
            3,
            PointerKind::Touch,
            PointerPhase::Down,
            [400.0, 100.0],
            60.0,
        );
        let area_up = tc.on_pointer(
            3,
            PointerKind::Touch,
            PointerPhase::Up,
            [400.0, 100.0],
            70.0,
        );
        assert!(area_up.consumed);
        assert_eq!(tc.on_touch_end(), Some(ActivationHint::FocusConsole));

        // 3. Landscape with keyboard open (`vv.height = 160`): `phys_y = 116`,
        // `console_lift = ceil(195 - 116) = 79`.
        tc.set_layout(ViewportLayout {
            visual_viewport: Some(VisualViewport {
                offset_left: 0.0,
                offset_top: 0.0,
                width: 844.0,
                height: 160.0,
            }),
            ..*tc.layout()
        });
        state.console_focused = true;
        tc.sync_state(state, 80.0);
        assert!(tc.strip_shown());
        assert_eq!(tc.console_lift(), 79.0);
        let draw = tc.draw(80.0);
        let strip = draw.console_strip.unwrap();
        assert_eq!(strip.orientation, StripOrientation::Upright);
        assert_eq!(strip.bar_rect, [0.0, 116.0, 844.0, 44.0]);

        // Hold `Up` key (index 2): emits Key::Up(true), stays down, releases when strip hides
        // or lifts; `Paste` (index 6) emits `PasteClipboard` on `Up` only!
        let up_pt = rect_centre(strip.keys[2].rect);
        let paste_pt = rect_centre(strip.keys[6].rect);
        assert_eq!(
            tc.on_pointer(4, PointerKind::Touch, PointerPhase::Down, up_pt, 90.0)
                .events,
            vec![Event::Key {
                key: Key::Up,
                pressed: true
            }]
        );
        assert!(tc.snapshot(90.0).console_strip.keys[2].down);

        let p_down = tc.on_pointer(5, PointerKind::Touch, PointerPhase::Down, paste_pt, 95.0);
        assert!(p_down.events.is_empty());
        assert_eq!(p_down.activation, None);
        let p_up = tc.on_pointer(5, PointerKind::Touch, PointerPhase::Up, paste_pt, 100.0);
        assert!(p_up.events.is_empty());
        assert_eq!(p_up.activation, Some(ActivationHint::PasteClipboard));

        // Hiding strip while `Up` is held releases `Key::Up`:
        state.console_focused = false;
        assert_eq!(
            tc.sync_state(state, 110.0),
            vec![Event::Key {
                key: Key::Up,
                pressed: false
            }]
        );

        // 4. Upright portrait (`turned = true`): physical screen 390 x 844, canvas 844 x 390,
        // keyboard shrinks visualViewport to `390 x 500` (`phys_y = 456`):
        // `console_lift == 0.0`, `bar_rect == [456, 0, 44, 390]`, key 0 (`Esc`) at largest canvas `y`
        // and key 6 (`Paste`) at smallest canvas `y`, `TurnedCounterClockwise`!
        tc.set_layout(ViewportLayout {
            width: 844.0,
            height: 390.0,
            dpr: 3.0,
            turned: true,
            physical_insets: SafeInsets {
                top: 59.0,
                right: 0.0,
                bottom: 34.0,
                left: 0.0,
            },
            visual_viewport: Some(VisualViewport {
                offset_left: 0.0,
                offset_top: 0.0,
                width: 390.0,
                height: 500.0,
            }),
        });
        state.console_focused = true;
        tc.sync_state(state, 120.0);
        assert_eq!(tc.console_lift(), 0.0);
        let p_strip = tc.draw(120.0).console_strip.unwrap();
        assert_eq!(
            p_strip.orientation,
            StripOrientation::TurnedCounterClockwise
        );
        assert_eq!(p_strip.bar_rect, [456.0, 0.0, 44.0, 390.0]);
        assert!(p_strip.keys[0].rect[1] > p_strip.keys[6].rect[1]);
        assert_eq!(p_strip.keys[0].label, "Esc");
        assert_eq!(p_strip.keys[6].label, "Paste");

        // Tapping `Esc` in rotated canvas coordinates presses and releases `Key::Escape`!
        let esc_pt = rect_centre(p_strip.keys[0].rect);
        assert_eq!(
            tc.on_pointer(6, PointerKind::Touch, PointerPhase::Down, esc_pt, 130.0)
                .events,
            vec![Event::Key {
                key: Key::Escape,
                pressed: true
            }]
        );
        assert_eq!(
            tc.on_pointer(6, PointerKind::Touch, PointerPhase::Up, esc_pt, 140.0)
                .events,
            vec![Event::Key {
                key: Key::Escape,
                pressed: false
            }]
        );
    }

    #[test]
    fn idle_fade_timing_held_and_locked_stick_opacity_and_wake() {
        let mut tc = TouchControls::new(true);
        let mut state = level_state();
        tc.sync_state(state, 0.0);

        assert_eq!(tc.idle_opacity(0.0), 1.0);
        assert_eq!(tc.idle_opacity(4000.0), 1.0);
        assert!(!tc.is_fading(4000.0));

        assert!((tc.idle_opacity(4300.0) - 0.8).abs() < 1e-5);
        assert!(tc.is_fading(4300.0));

        assert!((tc.idle_opacity(4600.0) - 0.6).abs() < 1e-5);
        assert!((tc.idle_opacity(9000.0) - 0.6).abs() < 1e-5);
        assert!(!tc.is_fading(4600.0));

        let faded_draw = tc.draw(5000.0);
        assert!((faded_draw.buttons[0].opacity - 0.6).abs() < 1e-5);
        assert!((faded_draw.stick.unwrap().opacity - 0.6).abs() < 1e-5);

        // Sprint-locked stick stays at 1.0 opacity even when controls are faded!
        state.lock = true;
        tc.sync_state(state, 5000.0);
        let locked_draw = tc.draw(5000.0);
        assert!((locked_draw.buttons[0].opacity - 0.6).abs() < 1e-5);
        assert_eq!(locked_draw.stick.unwrap().opacity, 1.0);

        // Any Down touch on the controls wakes opacity back to 1.0!
        state.lock = false;
        tc.sync_state(state, 5000.0);
        tc.on_pointer(
            1,
            PointerKind::Touch,
            PointerPhase::Down,
            [180.0, 500.0],
            5100.0,
        );
        assert_eq!(tc.idle_opacity(5100.0), 1.0);
        assert_eq!(tc.draw(5100.0).buttons[0].opacity, 1.0);
        // Even if > 4600 ms pass while the stick is STILL held, the held stick stays at 1.0!
        assert_eq!(tc.draw(10000.0).stick.unwrap().opacity, 1.0);
        assert!((tc.draw(10000.0).buttons[0].opacity - 0.6).abs() < 1e-5);
    }
}
