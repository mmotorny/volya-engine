// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The app's side of the sequences (docs/behavior/hud-tutorials.md,
//! [`crate::sequences`]): the frame's presses for them, by keyboard and
//! mouse, gamepad and touch, and what they ask of the app.

use crate::core::console::{ACTIONS, Console, KEYS, action_index, key_index};
use crate::core::input::{Action, Control, GamepadButton, Input, MouseButton, TouchButton};
use crate::pda_window::PdaWindow;
use crate::script::entry_points::GameScripts;
use crate::scripts::Services;
use crate::sequences::{Host, Press};

/// How a press is used up when the sequence takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    /// A keyboard key, a mouse button or a touch button.
    Control(Control),
    Pad(GamepadButton),
    /// The page lost its pointer lock.
    Unlock,
}

/// The action a gamepad button acts as, and whether it is the quit key's
/// (crate::controls' table; our design): Menu opens the menu as the key
/// bound to `quit`; east is `crouch_toggle` on foot and the quit key
/// while the gamepad drives the cursor (`cursor`, a window open).
fn pad_action(button: GamepadButton, cursor: bool) -> (Option<&'static str>, bool) {
    use GamepadButton as B;
    match button {
        B::Menu => (Some("quit"), true),
        B::East if cursor => (Some("quit"), true),
        B::South => (Some("jump"), false),
        B::East => (Some("crouch_toggle"), false),
        B::West => (Some("use"), false),
        B::North => (Some("inventory"), false),
        B::View => (Some("active_jobs"), false),
        B::LeftStick => (Some("sprint_toggle"), false),
        B::DpadLeft => (Some("use_bandage"), false),
        B::DpadRight => (Some("use_medkit"), false),
        B::RightShoulder => (Some("wpn_reload"), false),
        _ => (None, false),
    }
}

/// The action a touch button acts as (crate::controls' table; our
/// design), and whether it is the quit key's (Menu does what Escape does).
fn touch_action(button: TouchButton) -> (Option<String>, bool) {
    use TouchButton as T;
    let name = |n: &str| Some(n.to_owned());
    match button {
        T::Menu => (name("quit"), true),
        T::Jump => (name("jump"), false),
        T::Crouch => (name("crouch_toggle"), false),
        T::Inventory => (name("inventory"), false),
        T::Torch => (name("torch"), false),
        T::NightVision => (name("night_vision"), false),
        T::Console => (name("console"), false),
        T::Pda => (name("active_jobs"), false),
        T::Use => (name("use"), false),
        T::Slot(n) => (Some(format!("wpn_{n}")), false),
        T::Medkit => (name("use_medkit"), false),
        T::Bandage => (name("use_bandage"), false),
        T::Fire => (name("wpn_fire"), false),
        T::FireMode => (name("wpn_firemode_next"), false),
        T::Reload => (name("wpn_reload"), false),
        _ => (None, false),
    }
}

/// The frame's presses as the sequence takes them (hud-tutorials.md 5.2):
/// keyboard keys and mouse buttons 4 to 8 by key code and bound action
/// (`KB`; mouse buttons 1 to 3 arrive as mouse presses, 3.5, and are not
/// key presses), then the gamepad's and the touch controls' buttons as the
/// actions they act as. A key bound to `quit` (either slot) is the quit
/// key's, and so is a lost pointer lock: the browser takes Escape to leave
/// it, so the key never reaches the page (docs/architecture/input.md; the
/// lost lock opens the menu likewise).
pub(super) fn presses(input: &Input, console: &Console) -> Vec<(Press, Source)> {
    let quit = action_index("quit");
    let quit_keys = quit.map_or([None; 2], |q| console.keys(q));
    let mut out = Vec::new();
    if input.pointer_unlocked() {
        let press = Press {
            code: None,
            action: quit,
            quit: true,
        };
        out.push((press, Source::Unlock));
    }
    for &(control, pressed) in input.device_changes() {
        if !pressed {
            continue;
        }
        let name = match control {
            Control::Key(k) => k.dik_name(),
            Control::Mouse(
                b @ (MouseButton::Mouse4
                | MouseButton::Mouse5
                | MouseButton::Mouse6
                | MouseButton::Mouse7
                | MouseButton::Mouse8),
            ) => b.key_name(),
            _ => continue,
        };
        let Some(code) = key_index(name).map(|i| KEYS[i].1) else {
            continue;
        };
        let press = Press {
            code: Some(code),
            action: console.bound_action(code),
            quit: quit_keys
                .iter()
                .flatten()
                .any(|k| k.eq_ignore_ascii_case(name)),
        };
        out.push((press, Source::Control(control)));
    }
    for &(button, pressed) in input.pad_changes() {
        let (action, quit) = pad_action(button, input.pad_cursor());
        if pressed && action.is_some() {
            let action = action.and_then(action_index);
            let press = Press {
                code: None,
                action,
                quit,
            };
            out.push((press, Source::Pad(button)));
        }
    }
    for a in input.actions() {
        if let Action::Press {
            control: control @ Control::Touch(button),
            ..
        } = *a
        {
            let (action, quit) = touch_action(button);
            if action.is_some() {
                let press = Press {
                    code: None,
                    action: action.as_deref().and_then(action_index),
                    quit,
                };
                out.push((press, Source::Control(control)));
            }
        }
    }
    out
}

/// Uses up the press of `source` (5.2: kept, dropped or a stop request).
pub(super) fn use_up(input: &mut Input, source: Source) {
    match source {
        Source::Control(c) => input.use_up_press(c),
        Source::Pad(b) => input.use_up_pad_press(b),
        Source::Unlock => input.use_up_unlock(),
    }
}

/// What the sequences ask of the app this frame. The sounds' pause
/// requests and the cursor's place are collected for the app to apply.
pub(super) struct AppHost<'a> {
    pub services: &'a Services,
    pub scripts: Option<&'a mut GameScripts>,
    /// The level's PDA window, while a level with the single-player
    /// in-game interface exists.
    pub pda: Option<&'a mut PdaWindow>,
    /// Whether a level with the single-player in-game interface exists.
    pub level: bool,
    /// The inventory screen or the talk window is open.
    pub others_open: bool,
    /// The cursor's position, UI units, for the PDA's opening.
    pub cursor_ui: [f32; 2],
    pub cursor: Option<[f32; 2]>,
    pub sound_pauses: Vec<bool>,
}

impl<'a> AppHost<'a> {
    pub fn new(
        services: &'a Services,
        scripts: Option<&'a mut GameScripts>,
        cursor_ui: [f32; 2],
    ) -> Self {
        Self {
            services,
            scripts,
            pda: None,
            level: false,
            others_open: false,
            cursor_ui,
            cursor: None,
            sound_pauses: Vec::new(),
        }
    }
}

impl Host for AppHost<'_> {
    fn clock_paused(&self) -> bool {
        self.services.paused()
    }

    fn set_clock_paused(&mut self, on: bool) {
        // AT 4: takes effect with game type none (the title screen) or
        // single-player, which is every game Volya Engine plays.
        self.services.pause_mut().device(on);
    }

    fn pause_sounds(&mut self, on: bool) {
        self.sound_pauses.push(on);
    }

    fn place_cursor(&mut self, at: [f32; 2]) {
        self.cursor = Some(at);
    }

    fn pda_section(&mut self, section: &str) {
        if let Some(pda) = self.pda.as_deref_mut() {
            pda.tutorial_section(section, self.cursor_ui);
        }
    }

    fn close_pda(&mut self) {
        if let Some(pda) = self.pda.as_deref_mut() {
            pda.close();
        }
    }

    fn windows_open(&self) -> Option<bool> {
        self.level
            .then(|| self.others_open || self.pda.as_deref().is_some_and(PdaWindow::is_open))
    }

    fn item_stopped(&mut self, next: bool) -> Result<(), String> {
        match self.scripts.as_deref_mut() {
            Some(s) => (s.scripts().sequence_item_stopped(next)).map_err(|e| e.message),
            None => Ok(()),
        }
    }

    fn action(&mut self, name: &str) -> Option<usize> {
        let action = action_index(name);
        if action.is_none() {
            let line = "! cant find corresponding [id] for action_name";
            self.services.console_mut().log_mut().message(line);
        }
        action
    }

    fn action_key(&self, action: Option<usize>) -> u16 {
        let Some(action) = action.filter(|&a| a < ACTIONS.len()) else {
            return 0;
        };
        let console = self.services.console();
        let [primary, secondary] = console.keys(action);
        primary
            .or(secondary)
            .and_then(key_index)
            .map_or(0, |i| KEYS[i].1)
    }
}

/// Applies `host`'s collected requests: the sounds' pauses to the sound
/// system, the cursor to `input`.
pub(super) fn apply(
    cursor: Option<[f32; 2]>,
    sound_pauses: &[bool],
    input: &mut Input,
    audio: &mut dyn crate::audio::AudioOut,
) {
    if let Some(at) = cursor {
        input.place_cursor(at);
    }
    if let Some(sounds) = audio.sounds() {
        for &on in sound_pauses {
            if on {
                sounds.pause();
            } else {
                sounds.resume();
            }
        }
    }
}
