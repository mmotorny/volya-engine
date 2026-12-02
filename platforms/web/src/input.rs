// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Page input on `Window`: decodes keyboard, mouse, gamepad, and text-entry
//! messages into [`volya_engine::core::input`] events, owns the on-screen
//! [`TouchControls`] state machine, and keeps the engine's input state.
//!
//! The page forwards input only while the engine owns the screen
//! ([`capture`], off by default, so the DOM UI keeps its input). Touch and pen
//! pointer events pass synchronously through [`touch_pointer`] (and
//! [`touch_end`]), which run [`TouchControls`] and return any immediate user-
//! gesture activation hint (`FocusText`, `FocusConsole`, `PasteClipboard`) to
//! the DOM event handler. Other messages arrive as compact arrays, positions in
//! CSS pixels relative to `<canvas id="view">`, times in page milliseconds
//! (`Event.timeStamp`):
//!
//! | Message | Meaning |
//! |---|---|
//! | `["move", x, y]` | mouse/pen moved |
//! | `["motion", dx, dy]` | relative mouse motion (pointer lock) |
//! | `["button", x, y, name, pressed, time]` | mouse/pen button ([`MouseButton::name`]) |
//! | `["key", name, pressed]` | key ([`Key::name`]), no auto-repeat |
//! | `["key", "insert", true, read, text]` | an Insert press while the console is open, with the clipboard the page read for it (#639): `read` is `"text"` (and `text` its text), `"none"` (no text) or `"unavailable"` |
//! | `["pad", name, pressed]` | gamepad button ([`GamepadButton::name`]) |
//! | `["axis", name, value]` | gamepad axis ([`GamepadAxis::name`]) |
//! | `["wheel", steps]` | mouse-wheel steps, negative up |
//! | `["blur"]` | the page lost focus: release everything |
//! | `["unlock"]` | the page lost its pointer lock (sent after `["blur"]`) |
//! | `["text", s]` | the characters of `s`, typed through `#text-entry` (#94) |
//! | `["typed", s]` | the characters of `s`, typed into the open console through `#console-entry` (#642): each as the presses of the keys that type it, Shift around those that need it (console-input.md section 2) |

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};

use js_sys::Array;
use serde::Serialize;
use volya_engine::core::console::{Clipboard, typing_key};
use volya_engine::core::input::{
    Action, CursorButton, Event, GamepadAxis, GamepadButton, Input, Key, MouseButton, TouchButton,
    TouchPhase,
};
use volya_engine::formats::ui::Resolution;
use volya_engine::touch_controls::{
    ActivationHint, PointerKind, PointerPhase, TouchControls, TouchOverlayDraw, ViewportLayout,
};
use wasm_bindgen::JsValue;

/// Actions kept for [`state`], across frames.
const RECENT: usize = 32;

#[derive(Default)]
struct State {
    input: Input,
    capture: bool,
    recent: VecDeque<(u64, Action)>,
    /// The canvas's size in CSS pixels.
    css: [f32; 2],
    /// The size the engine draws at, shown scaled to fit the canvas with its
    /// aspect kept (#49); `None` when it fills the canvas.
    render: Option<Resolution>,
    /// The top-left of the drawn area in the canvas, CSS pixels (including any
    /// upward `console_lift` shift).
    offset: [f32; 2],
    /// A primary direct touch began on the drawn area and has not ended.
    touch_down: bool,
    /// Active raw direct touch pointer IDs (while `!cursor_shown`).
    direct_touches: HashSet<i32>,
    /// Last synchronized `cursor_shown` flag, for dropping held direct touches
    /// when the cursor appears (#108).
    was_cursor_shown: bool,
    /// Whether `#console-entry` currently has DOM focus.
    console_focused: bool,
    /// Platform-free HUD touch controls and console key strip state machine.
    touch_controls: TouchControls,
    /// An `immersive-vr` session owns the screen: ray positions arrive in
    /// `1024 × 768` UI units without canvas letterboxing.
    xr: bool,
}

impl State {
    /// Event positions are relative to the drawn area: the engine's screen
    /// is the letterboxed picture (shifted up by `console_lift` when active),
    /// not the canvas.
    fn fit(&mut self) {
        if self.xr {
            self.offset = [0.0, 0.0];
            self.input.set_screen([
                volya_engine::core::input::UI_WIDTH,
                volya_engine::core::input::UI_HEIGHT,
            ]);
            return;
        }
        let [w, h] = self.css;
        let [x, y, fw, fh] = match self.render {
            Some(r) => r.letterbox((w, h)),
            None => [0.0, 0.0, w, h],
        };
        let lift = self.touch_controls.console_lift();
        self.offset = [x, y - lift];
        self.input.set_screen([fw, fh]);
    }

    fn place(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [x - self.offset[0], y - self.offset[1]]
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Whether the page should forward input to the engine.
pub fn capture() -> bool {
    STATE.with(|s| s.borrow().capture)
}

pub fn set_capture(on: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.capture && !on {
            // No more releases will arrive.
            with_recent(&mut s, Input::release_all);
            let _ = s.touch_controls.on_blur_or_unlock();
            s.touch_down = false;
            s.direct_touches.clear();
        }
        s.capture = on;
    });
    sync_touch_controls();
}

/// Initializes or updates whether the browser reports `(pointer: coarse)`.
pub fn set_coarse_pointer(coarse: bool) {
    let now = crate::now();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let events = s.touch_controls.set_touched(coarse, now);
        if s.capture && !events.is_empty() {
            with_recent(&mut s, |input| {
                for event in events {
                    input.handle(event);
                }
            });
        }
        s.fit();
    });
    sync_touch_controls();
}

/// Screen size in CSS pixels, the units of event positions.
pub fn resize(width: f64, height: f64) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.css = [width as f32, height as f32];
        let mut layout = *s.touch_controls.layout();
        layout.width = width as f32;
        layout.height = height as f32;
        s.touch_controls.set_layout(layout);
        s.fit();
    });
}

/// Updates the full viewport, safe-area inset, rotation, and `visualViewport`
/// geometry for [`TouchControls`] and input letterboxing.
pub fn set_viewport(layout: ViewportLayout) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.css = [layout.width, layout.height];
        s.touch_controls.set_layout(layout);
        s.fit();
    });
}

/// Updates whether `#console-entry` has DOM focus (`focus` / `blur`).
pub fn set_console_focused(focused: bool) {
    STATE.with(|s| {
        s.borrow_mut().console_focused = focused;
    });
    sync_touch_controls();
}

/// Synchronizes [`EngineControlState`] from [`crate::engine`] into
/// [`TouchControls`], feeding any transition events into [`Input`].
pub fn sync_touch_controls() {
    sync(false);
}

/// [`sync_touch_controls`] after the app's update within a frame: its events
/// (a tap's release once its wait is over, releases as the view changes) go
/// to the next frame ([`Input::handle_next_frame`]), as this frame's actions
/// are cleared unseen at its end (#1381).
pub fn sync_touch_controls_after_update() {
    sync(true);
}

fn sync(after_update: bool) {
    let (capture, xr, console_focused) = STATE.with(|s| {
        let s = s.borrow();
        (s.capture, s.xr, s.console_focused)
    });
    let ecs = crate::engine::control_state(capture, xr, console_focused);
    let now = crate::now();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if ecs.cursor_shown && !s.was_cursor_shown && !s.direct_touches.is_empty() {
            s.direct_touches.clear();
            s.touch_down = false;
            if s.capture {
                with_recent(&mut s, |input| {
                    if after_update {
                        input.handle_next_frame(Event::TouchDropped);
                    } else {
                        input.handle(Event::TouchDropped);
                    }
                });
            }
        }
        s.was_cursor_shown = ecs.cursor_shown;
        #[cfg(feature = "test-ops")]
        if !crate::engine::active() && !ecs.xr {
            let pad_cursor =
                ecs.cursor_shown && !ecs.console_open && !crate::engine::debug_keyboard_open();
            with_recent(&mut s, |input| input.set_pad_cursor(pad_cursor));
        }
        let events = s.touch_controls.sync_state(ecs, now);
        if s.capture && !events.is_empty() {
            with_recent(&mut s, |input| {
                for event in events {
                    if after_update {
                        input.handle_next_frame(event);
                    } else {
                        input.handle(event);
                    }
                }
            });
        }
        s.fit();
    });
}

/// Produces the renderer-ready [`TouchOverlayDraw`] at `now_ms`.
pub fn touch_overlay_draw(now_ms: f64) -> TouchOverlayDraw {
    STATE.with(|s| {
        let s = s.borrow();
        let mut draw = s.touch_controls.draw(now_ms);
        // The pinch magnifies about the cursor, which so stays where it is
        // drawn unmagnified, as a pointer does under a zoom that follows it
        // continuously (#1360).
        let [x, y] = s.input.cursor_ui();
        draw.zoom_focus = [
            x / volya_engine::core::input::UI_WIDTH,
            y / volya_engine::core::input::UI_HEIGHT,
        ];
        draw
    })
}

/// Processes a synchronous `touch` (`kind = 0`) or `pen` (`kind = 1`) pointer
/// event (`phase`: `0 = down`, `1 = move`, `2 = up`, `3 = cancel`) in canvas
/// CSS pixels.
///
/// Returns an activation code for the DOM event handler:
/// - `0`: not consumed (`pen` outside touch controls; caller runs mouse/pen fallback)
/// - `1`: consumed, no user-activation side effect
/// - `2`: consumed + `FocusText` (`#text-entry`)
/// - `3`: consumed + `FocusConsole` (`#console-entry`)
/// - `4`: consumed + `PasteClipboard` (`navigator.clipboard.readText()`)
pub fn touch_pointer(
    id: i32,
    kind: u8,
    phase: u8,
    x: f32,
    y: f32,
    time_ms: f64,
    is_primary: bool,
) -> u8 {
    let kind = match kind {
        0 => PointerKind::Touch,
        1 => PointerKind::Pen,
        _ => PointerKind::Mouse,
    };
    let phase = match phase {
        0 => PointerPhase::Down,
        1 => PointerPhase::Move,
        2 => PointerPhase::Up,
        _ => PointerPhase::Cancel,
    };

    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.capture {
            return 0;
        }
        let outcome = s
            .touch_controls
            .on_pointer(id, kind, phase, [x, y], time_ms);
        if !outcome.events.is_empty() {
            let events = outcome.events;
            with_recent(&mut s, |input| {
                for event in events {
                    input.handle(event);
                }
            });
        }
        s.fit();
        if outcome.consumed {
            return match outcome.activation {
                None => 1,
                Some(ActivationHint::FocusText) => 2,
                Some(ActivationHint::FocusConsole) => 3,
                Some(ActivationHint::PasteClipboard) => 4,
            };
        }

        if kind == PointerKind::Touch {
            let touch_phase = match phase {
                PointerPhase::Down => {
                    if s.was_cursor_shown {
                        return 1;
                    }
                    s.direct_touches.insert(id);
                    TouchPhase::Start
                }
                PointerPhase::Move => {
                    if !s.direct_touches.contains(&id) {
                        return 1;
                    }
                    TouchPhase::Move
                }
                PointerPhase::Up | PointerPhase::Cancel => {
                    if !s.direct_touches.remove(&id) {
                        return 1;
                    }
                    TouchPhase::End
                }
            };
            let mut raw = vec![Event::Contact {
                id: id.max(0) as u32,
                at: [x, y],
                phase: touch_phase,
            }];
            if is_primary {
                raw.push(Event::Touch {
                    at: [x, y],
                    phase: touch_phase,
                    time: time_ms,
                });
            }
            let placed: Vec<Event> = raw.into_iter().filter_map(|e| s.placed(e)).collect();
            if !placed.is_empty() {
                with_recent(&mut s, |input| {
                    for event in placed {
                        input.handle(event);
                    }
                });
            }
            return 1;
        }

        0
    })
}

/// Consumes any pending `touchend` activation hint, returning `true` when the
/// page should focus `#console-entry` inside the `touchend` handler.
pub fn touch_end() -> bool {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if !s.capture {
            s.touch_controls.on_touch_end();
            return false;
        }
        s.touch_controls.on_touch_end() == Some(ActivationHint::FocusConsole)
    })
}

/// Sets `touched` directly on [`TouchControls`] (tests).
#[cfg(feature = "test-ops")]
pub fn set_debug_touched(touched: bool) {
    let now = crate::now();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let events = s.touch_controls.set_touched(touched, now);
        if s.capture && !events.is_empty() {
            with_recent(&mut s, |input| {
                for event in events {
                    input.handle(event);
                }
            });
        }
        s.fit();
    });
}

/// Steps [`Input::pad_cursor_frame`] when no game runs (`debug_save_keyboard` /
/// `debug_touch_state`, tests).
#[cfg(feature = "test-ops")]
pub fn pad_cursor_frame_recent(time: f64) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        with_recent(&mut s, |input| input.pad_cursor_frame(time, &[], true));
    });
}

/// The `touch_controls_state` op (tests).
#[cfg(feature = "test-ops")]
pub fn touch_controls_state() -> serde_json::Value {
    sync_touch_controls();
    let now = crate::now();
    let snap = STATE.with(|s| s.borrow().touch_controls.snapshot(now));
    let mut val = serde_json::to_value(snap).unwrap_or_default();
    if let serde_json::Value::Object(map) = crate::gpu::touch_art_info()
        && let Some(dst) = val.as_object_mut()
    {
        for (k, v) in map {
            dst.insert(k, v);
        }
    }
    val
}

/// The size the engine draws at (`None`: the canvas's own).
pub fn set_render(render: Option<Resolution>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.render != render {
            s.render = render;
            s.fit();
        }
    });
}

/// Switches input coordinate mapping between the `1024 × 768` XR theatre quad
/// (`on`) and the letterboxed `<canvas id="view">`.
pub fn set_xr(on: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.xr != on {
            s.xr = on;
            s.fit();
        }
    });
    sync_touch_controls();
}

/// UI rectangle `r` (1024 × 768 over the drawn area) in canvas CSS pixels:
/// x, y, width, height.
pub fn css_from_ui(r: volya_engine::formats::ui::layout::Rect) -> [f32; 4] {
    STATE.with(|s| {
        let s = s.borrow();
        let [w, h] = s.input.screen();
        let (sx, sy) = (w / 1024.0, h / 768.0);
        [
            s.offset[0] + r.x * sx,
            s.offset[1] + r.y * sy,
            r.width * sx,
            r.height * sy,
        ]
    })
}

/// Runs `f` on the input state (this frame's actions, the cursor).
pub fn with_input<T>(f: impl FnOnce(&Input) -> T) -> T {
    STATE.with(|s| f(&s.borrow().input))
}

/// Runs `f` on the input state, which it may change: the engine's frame,
/// which UI sequences let place the cursor.
pub fn with_input_mut<T>(f: impl FnOnce(&mut Input) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut().input))
}

/// Ends the frame: this frame's actions have been consumed.
pub fn end_frame() {
    STATE.with(|s| with_recent(&mut s.borrow_mut(), Input::end_frame));
}

/// Handles one input message from the page; ignored unless capturing.
pub fn handle(message: &Array) -> Result<(), JsValue> {
    let event = decode(message)?;
    let clipboard = clipboard(message);
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.capture {
            if let Some(clipboard) = clipboard {
                s.input.clipboard_read(clipboard);
            }
            match event {
                Some(events) => {
                    let events: Vec<Event> =
                        events.into_iter().filter_map(|e| s.placed(e)).collect();
                    with_recent(&mut s, |input| {
                        for event in events {
                            input.handle(event);
                        }
                    })
                }
                None => {
                    with_recent(&mut s, Input::release_all);
                    s.touch_down = false;
                    s.direct_touches.clear();
                    let resent = s.touch_controls.on_blur_or_unlock();
                    if !resent.is_empty() {
                        with_recent(&mut s, |input| {
                            for event in resent {
                                input.handle(event);
                            }
                        });
                    }
                }
            }
        }
    });
    Ok(())
}

impl State {
    /// Whether `at` (relative to the drawn area) is on it.
    fn on_picture(&self, [x, y]: [f32; 2]) -> bool {
        let [w, h] = self.input.screen();
        (0.0..w).contains(&x) && (0.0..h).contains(&y)
    }

    /// `e` with its position relative to the drawn area; `None` for a press
    /// or a touch begun in the black bars around it, which are ignored
    /// rather than taken to the picture's edge (our choice). Moves and
    /// releases outside it still count (the cursor stops at the edge).
    fn placed(&mut self, e: Event) -> Option<Event> {
        Some(match e {
            Event::PointerMoved { at } => Event::PointerMoved { at: self.place(at) },
            Event::PointerButton {
                at,
                button,
                pressed,
                time,
            } => {
                let at = at.map(|a| self.place(a));
                if pressed && at.is_some_and(|a| !self.on_picture(a)) {
                    return None;
                }
                Event::PointerButton {
                    at,
                    button,
                    pressed,
                    time,
                }
            }
            Event::Touch { at, phase, time } => {
                let at = self.place(at);
                match phase {
                    TouchPhase::Start if !self.on_picture(at) => return None,
                    TouchPhase::Start => self.touch_down = true,
                    _ if !self.touch_down => return None,
                    TouchPhase::End => self.touch_down = false,
                    TouchPhase::Move => {}
                }
                Event::Touch { at, phase, time }
            }
            Event::TouchDropped => {
                self.touch_down = false;
                Event::TouchDropped
            }
            Event::Contact { id, at, phase } => Event::Contact {
                id,
                at: self.place(at),
                phase,
            },
            e => e,
        })
    }
}

/// Runs `f` on the input and records the actions it adds.
fn with_recent(s: &mut State, f: impl FnOnce(&mut Input)) {
    let before = s.input.action_count();
    f(&mut s.input);
    let added = (s.input.action_count() - before) as usize;
    let actions = s.input.actions();
    for (i, &action) in actions[actions.len() - added..].iter().enumerate() {
        if s.recent.len() == RECENT {
            s.recent.pop_front();
        }
        s.recent.push_back((before + i as u64 + 1, action));
    }
}

/// The clipboard a key message carries, if any.
fn clipboard(message: &Array) -> Option<Clipboard> {
    if message.get(0).as_string()? != "key" {
        return None;
    }
    Some(match message.get(3).as_string()?.as_str() {
        "text" => Clipboard::Text(message.get(4).as_string().unwrap_or_default()),
        "none" => Clipboard::NoText,
        _ => Clipboard::Unavailable,
    })
}

/// The key presses and releases that type `s` in the console, in order
/// (#642): each character's key ([`typing_key`]), within a press and
/// release of left Shift where it needs one; characters no key types are
/// dropped.
fn typed_keys(s: &str) -> Vec<Event> {
    let key = |key, pressed| Event::Key { key, pressed };
    let mut events = Vec::new();
    for (code, shift) in s.chars().filter_map(typing_key) {
        let Some(k) = Key::ALL.iter().copied().find(|k| k.code() == code) else {
            continue;
        };
        if shift {
            events.push(key(Key::LeftShift, true));
        }
        events.extend([key(k, true), key(k, false)]);
        if shift {
            events.push(key(Key::LeftShift, false));
        }
    }
    events
}

/// `None` for `blur`.
fn decode(message: &Array) -> Result<Option<Vec<Event>>, JsValue> {
    let bad = || JsValue::from_str(&format!("bad input message {message:?}"));
    let num = |i: u32| message.get(i).as_f64().ok_or_else(bad);
    let text = |i: u32| message.get(i).as_string().ok_or_else(bad);
    let flag = |i: u32| message.get(i).as_bool().ok_or_else(bad);
    let at = || -> Result<[f32; 2], JsValue> { Ok([num(1)? as f32, num(2)? as f32]) };
    let event = match text(0)?.as_str() {
        "move" => Event::PointerMoved { at: at()? },
        "motion" => Event::PointerMotion { delta: at()? },
        "button" => Event::PointerButton {
            at: Some(at()?),
            button: MouseButton::from_name(&text(3)?).ok_or_else(bad)?,
            pressed: flag(4)?,
            time: num(5)?,
        },
        "touch" => {
            let phase = match text(3)?.as_str() {
                "start" => TouchPhase::Start,
                "move" => TouchPhase::Move,
                "end" => TouchPhase::End,
                _ => return Err(bad()),
            };
            let id = message.get(5).as_f64().map_or(0, |id| id as u32);
            let primary = message.get(6).as_bool().unwrap_or(true);
            let mut events = vec![Event::Contact {
                id,
                at: at()?,
                phase,
            }];
            if primary {
                events.push(Event::Touch {
                    at: at()?,
                    phase,
                    time: num(4)?,
                });
            }
            return Ok(Some(events));
        }
        "cursor_button" => Event::CursorButton {
            button: CursorButton::from_name(&text(1)?).ok_or_else(bad)?,
            pressed: flag(2)?,
        },
        "touch_drop" => Event::TouchDropped,
        "key" => Event::Key {
            key: Key::from_name(&text(1)?).ok_or_else(bad)?,
            pressed: flag(2)?,
        },
        "pad" => Event::GamepadButton {
            button: GamepadButton::from_name(&text(1)?).ok_or_else(bad)?,
            pressed: flag(2)?,
        },
        "axis" => Event::GamepadAxis {
            axis: GamepadAxis::from_name(&text(1)?).ok_or_else(bad)?,
            value: num(2)? as f32,
        },
        "stick" => Event::TouchStick { value: at()? },
        "stick_cancel" => Event::TouchStickCancel,
        "stick_lock" => Event::TouchLockTarget { centre: at()? },
        "look_delta" => Event::TouchLookDelta {
            delta: at()?,
            speed: num(3).unwrap_or(0.0) as f32,
        },
        "tbutton" => Event::TouchButton {
            button: TouchButton::from_name(&text(1)?).ok_or_else(bad)?,
            pressed: flag(2)?,
        },
        "wheel" => Event::Wheel {
            steps: num(1)? as i32,
        },
        "blur" => return Ok(None),
        "unlock" => Event::PointerUnlocked,
        "text" => {
            let s = text(1)?;
            return Ok(Some(s.chars().map(|ch| Event::Text { ch }).collect()));
        }
        "typed" => return Ok(Some(typed_keys(&text(1)?))),
        _ => return Err(bad()),
    };
    Ok(Some(vec![event]))
}

#[derive(Serialize)]
pub struct Snapshot {
    capture: bool,
    screen: [f32; 2],
    sensitivity: f32,
    /// Normalised, −1 … +1.
    cursor: [f32; 2],
    /// UI units (1024 × 768).
    ui: [f32; 2],
    held: Vec<&'static str>,
    /// Actions since start.
    count: u64,
    /// The latest actions, oldest first.
    recent: Vec<RecentAction>,
}

#[derive(Serialize)]
pub struct RecentAction {
    seq: u64,
    action: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    control: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    to: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    double: bool,
}

/// The `input_state` op.
pub fn state() -> Snapshot {
    STATE.with(|s| {
        let s = s.borrow();
        let input = &s.input;
        Snapshot {
            capture: s.capture,
            screen: input.screen(),
            sensitivity: input.sensitivity(),
            cursor: input.cursor(),
            ui: input.cursor_ui(),
            held: input.held().into_iter().map(|c| c.name()).collect(),
            count: input.action_count(),
            recent: s
                .recent
                .iter()
                .map(|&(seq, action)| {
                    let (action, control, to, double) = match action {
                        Action::Cursor { to } => ("cursor", None, Some(to), false),
                        Action::Press { control, double } => {
                            ("press", Some(control.name()), None, double)
                        }
                        Action::Release { control } => {
                            ("release", Some(control.name()), None, false)
                        }
                        Action::Wheel { up } => (
                            if up { "wheel_up" } else { "wheel_down" },
                            None,
                            None,
                            false,
                        ),
                    };
                    RecentAction {
                        seq,
                        action,
                        control,
                        to,
                        double,
                    }
                })
                .collect(),
        }
    })
}
