// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Script windows: base, events and keys (script API G1,
//! docs/behavior/script-api-script-windows-base-events-and-keys.md; section
//! numbers are its): the window class `CUIWindow` (3), the dialog window
//! class `CUIDialogWnd` (4), the script window class `CUIScriptWnd` with
//! `Register`, `AddCallback`, the `Get…` lookups and the methods the engine
//! calls on script classes (5), the constant classes `ui_events`,
//! `DIK_keys`, `key_bindings` and the function `dik_to_bind` (2), and
//! `CUIListItemEx` as a base of script classes (5.7). See
//! docs/architecture/scripts.md, Script windows.
//!
//! Windows are the records of [`WindowFiles::windows`] that the readers of
//! script API G3 build too; a window object's part is its id
//! ([`WindowPart`]), so its members run without borrowing it and can call
//! scripts that use the same object. The engine drives windows with the
//! [`Scripts`] methods below ([`Scripts::update_window`],
//! [`Scripts::dialog_key`], [`Scripts::window_mouse`], …), which run the
//! engine's behaviours of 3.7 and 4.2, call a script window's `Update`,
//! `OnKeyboard` and `Dispatch` overrides (5.6), and deliver messages to its
//! callbacks (5.3), whose lists live in Lua (script_windows.lua). Controls
//! behave as base windows until spec G2 gives them their own behaviours
//! (TODO(#208)); holding a key reaches only them, so it is not offered.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::console::{ACTIONS, KEYS};
use volya_engine_formats::cp1251;
use volya_engine_formats::ui::layout::Rect;

use crate::classes::{
    Conversion, EngineClass, EnginePart, NOT_LOGGED, Objects, Operand, dispatch_within,
};
use crate::hud::HolderPart;
use crate::libc::string_number;
use crate::loader::Scripts;
use crate::services::{EngineServices, Fatal, report_fatal};
use crate::values::{Frect, to_bits32};
use crate::window_files::{
    Collected, GameFont, Window, WindowFiles, WindowId, WindowKind, WindowPart,
};
use crate::{Error, ErrorKind, Value, call_kept_within};

/// The registry key of the entry function (script_windows.lua).
const ENTRY: &str = "volya.script_windows";

/// A dialog window's state (4.2); its holder is [`Window::holder`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dialog {
    /// Marked to work during a pause (4.2); nothing in G1 sets it.
    pub works_during_pause: bool,
}

/// The 54 `ui_events` names and values (2.1), four of them with the
/// trailing space they are registered with.
pub const UI_EVENTS: [(&str, i32); 54] = [
    ("WINDOW_LBUTTON_DOWN", 0),
    ("WINDOW_RBUTTON_DOWN", 1),
    ("WINDOW_LBUTTON_UP", 3),
    ("WINDOW_RBUTTON_UP", 4),
    ("WINDOW_MOUSE_MOVE", 6),
    ("WINDOW_LBUTTON_DB_CLICK", 9),
    ("WINDOW_KEY_PRESSED", 10),
    ("WINDOW_KEY_RELEASED", 11),
    ("WINDOW_MOUSE_CAPTURE_LOST ", 12),
    ("WINDOW_KEYBOARD_CAPTURE_LOST", 13),
    ("STATIC_FOCUS_RECEIVED", 14),
    ("STATIC_FOCUS_LOST", 15),
    ("BUTTON_CLICKED", 16),
    ("BUTTON_DOWN", 17),
    ("TAB_CHANGED", 18),
    ("CHECK_BUTTON_SET", 19),
    ("CHECK_BUTTON_RESET", 20),
    ("RADIOBUTTON_SET", 21),
    ("DRAG_DROP_ITEM_DRAG", 22),
    ("DRAG_DROP_ITEM_DROP ", 23),
    ("DRAG_DROP_ITEM_DB_CLICK", 24),
    ("DRAG_DROP_ITEM_RBUTTON_CLICK", 25),
    ("SCROLLBOX_MOVE", 27),
    ("SCROLLBAR_VSCROLL", 28),
    ("SCROLLBAR_HSCROLL", 29),
    ("LIST_ITEM_CLICKED", 32),
    ("LIST_ITEM_SELECT", 34),
    ("INTERACTIVE_ITEM_CLICK", 37),
    ("PROPERTY_CLICKED", 38),
    ("MESSAGE_BOX_OK_CLICKED", 39),
    ("MESSAGE_BOX_YES_CLICKED", 40),
    ("MESSAGE_BOX_QUIT_WIN_CLICKED", 41),
    ("MESSAGE_BOX_QUIT_GAME_CLICKED", 42),
    ("MESSAGE_BOX_NO_CLICKED", 43),
    ("MESSAGE_BOX_CANCEL_CLICKED", 44),
    ("TALK_DIALOG_TRADE_BUTTON_CLICKED", 45),
    ("TALK_DIALOG_QUESTION_CLICKED", 46),
    ("PDA_DIALOG_WND_BACK_BUTTON_CLICKED", 49),
    ("PDA_DIALOG_WND_MESSAGE_BUTTON_CLICKED", 50),
    ("PDA_CONTACTS_WND_CONTACT_SELECTED", 51),
    ("TRADE_WND_CLOSED", 52),
    ("UNDRESS_OUTFIT", 53),
    ("OUTFIT_RETURNED_BACK", 54),
    ("INVENTORY_DROP_ACTION", 55),
    ("INVENTORY_EAT_ACTION", 56),
    ("INVENTORY_TO_BELT_ACTION ", 57),
    ("INVENTORY_TO_SLOT_ACTION", 58),
    ("INVENTORY_TO_BAG_ACTION", 59),
    ("INVENTORY_ATTACH_ADDON ", 60),
    ("INVENTORY_DETACH_SCOPE_ADDON", 62),
    ("INVENTORY_DETACH_SILENCER_ADDON", 64),
    ("INVENTORY_DETACH_GRENADE_LAUNCHER_ADDON", 66),
    ("EDIT_TEXT_CHANGED", 73),
    ("EDIT_TEXT_COMMIT", 74),
];

/// The event of a double click (2.1, 3.7).
pub const WINDOW_LBUTTON_DB_CLICK: i32 = 9;
/// The events of a key press and release (2.1, 4.2).
pub const WINDOW_KEY_PRESSED: i32 = 10;
pub const WINDOW_KEY_RELEASED: i32 = 11;

/// The `DIK_keys` mouse names and codes (2.2): `mouse1` … `mouse3`.
pub const MOUSE_KEYS: [(&str, u16); 3] = [("MOUSE_1", 337), ("MOUSE_2", 338), ("MOUSE_3", 339)];

/// The 44 `key_bindings` constants and their actions (2.3), each worth the
/// action's number in OS 11.1's order.
pub const KEY_BINDINGS: [(&str, &str); 44] = [
    ("kLEFT", "left"),
    ("kRIGHT", "right"),
    ("kUP", "up"),
    ("kDOWN", "down"),
    ("kJUMP", "jump"),
    ("kCROUCH", "crouch"),
    ("kCROUCH_TOGGLE", "crouch_toggle"),
    ("kACCEL", "accel"),
    ("kFWD", "forward"),
    ("kBACK", "back"),
    ("kL_STRAFE", "lstrafe"),
    ("kR_STRAFE", "rstrafe"),
    ("kL_LOOKOUT", "llookout"),
    ("kR_LOOKOUT", "rlookout"),
    ("kCAM_1", "cam_1"),
    ("kCAM_2", "cam_2"),
    ("kCAM_3", "cam_3"),
    ("kCAM_4", "cam_4"),
    ("kCAM_ZOOM_IN", "cam_zoom_in"),
    ("kCAM_ZOOM_OUT", "cam_zoom_out"),
    ("kTORCH", "torch"),
    ("kNIGHT_VISION", "night_vision"),
    ("kWPN_1", "wpn_1"),
    ("kWPN_2", "wpn_2"),
    ("kWPN_3", "wpn_3"),
    ("kWPN_4", "wpn_4"),
    ("kWPN_5", "wpn_5"),
    ("kWPN_6", "wpn_6"),
    ("kWPN_NEXT", "wpn_next"),
    ("kWPN_FIRE", "wpn_fire"),
    ("kWPN_ZOOM", "wpn_zoom"),
    ("kWPN_RELOAD", "wpn_reload"),
    ("kWPN_FUNC", "wpn_func"),
    ("kDROP", "drop"),
    ("kUSE", "use"),
    ("kSCORES", "scores"),
    ("kCHAT", "chat"),
    ("kSCREENSHOT", "screenshot"),
    ("kQUIT", "quit"),
    ("kCONSOLE", "console"),
    ("kINVENTORY", "inventory"),
    ("kBUY", "buy_menu"),
    ("kSKIN", "skin_menu"),
    ("kTEAM", "team_menu"),
];

/// What `dik_to_bind` returns for a key without an action (2.4): no
/// action's number.
pub const NO_ACTION: i32 = 78;

/// A left press within this many milliseconds of the window's previous one
/// is a double click (3.7).
pub const DOUBLE_CLICK_MS: u32 = 250;

/// The 13 `Get…` lookups and the classes they return (5.4); `None`: the
/// radio button, whose class scripts don't see, so no window found is one.
pub const LOOKUPS: [(&str, Option<&str>); 13] = [
    ("GetButton", Some("CUIButton")),
    ("GetCheckButton", Some("CUICheckButton")),
    ("GetRadioButton", None),
    ("GetStatic", Some("CUIStatic")),
    ("GetEditBox", Some("CUIEditBox")),
    ("GetDialogWnd", Some("CUIDialogWnd")),
    ("GetMessageBox", Some("CUIMessageBox")),
    ("GetPropertiesBox", Some("CUIPropertiesBox")),
    ("GetFrameWindow", Some("CUIFrameWindow")),
    ("GetFrameLineWnd", Some("CUIFrameLineWnd")),
    ("GetProgressBar", Some("CUIProgressBar")),
    ("GetTabControl", Some("CUITabControl")),
    ("GetListWnd", Some("CUIListWnd")),
];

/// The value of action `name` (2.3): its number in OS 11.1's order.
pub fn action_number(name: &str) -> Option<i32> {
    ACTIONS
        .iter()
        .position(|(a, _)| *a == name)
        .map(|n| n as i32)
}

/// The 124 `DIK_keys` constants (2.2): `DIK_<X>` for each key `k<X>` of
/// OS 11.2 with its code, then the three mouse buttons.
pub fn dik_keys() -> Vec<(String, i32)> {
    KEYS.iter()
        .filter_map(|(name, code)| {
            name.strip_prefix('k')
                .map(|x| (format!("DIK_{x}"), i32::from(*code)))
        })
        .chain(
            MOUSE_KEYS
                .iter()
                .map(|(name, code)| ((*name).to_owned(), i32::from(*code))),
        )
        .collect()
}

/// A number argument made an integer (1): truncated toward zero. Beyond
/// the 32-bit signed range, and for NaN, the outcome is unestablished;
/// ours is −2³¹.
fn integer(n: f64) -> i32 {
    to_bits32(n)
}

/// Whether `rect` holds `point` (3.7, "inside a rectangle"), both in the
/// same coordinates: all four edges are inside, compared in f32.
fn holds(rect: Rect, [x, y]: [f32; 2]) -> bool {
    x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
}

/// What the names and the engine's calls share.
#[derive(Clone)]
struct Context {
    services: Rc<RefCell<EngineServices>>,
    files: Rc<RefCell<WindowFiles>>,
    fatal: Rc<RefCell<Option<String>>>,
    /// The windows whose script objects were collected, to destroy if the
    /// scripts still hold them (3.1).
    collected: Rc<RefCell<Vec<WindowId>>>,
}

/// The registration's context, which [`Scripts`] keeps for the engine's
/// calls.
pub(crate) struct Registered {
    ctx: Context,
}

impl Context {
    fn stopped(&self) -> Result<(), String> {
        match &*self.fatal.borrow() {
            Some(message) => Err(message.clone()),
            None => Ok(()),
        }
    }

    /// An assertion failure (conventions): the game stops with the error
    /// report. The error.
    fn assertion(&self, function: &str, line: u32, description: &str) -> String {
        report_fatal(
            &self.services,
            &self.fatal,
            Fatal {
                function,
                file: file!(),
                line,
                expression: "assertion failed",
                description,
                arguments: &[],
            },
        )
    }

    /// A script function the engine called failed (5.3, A 5.3): `log` is
    /// logged and the game stops with `message`, unless it already
    /// stopped (a failure inside it). The error.
    fn failed(&self, log: Option<&str>, message: &str) -> String {
        if let Some(stopped) = &*self.fatal.borrow() {
            return stopped.clone();
        }
        if let Some(log) = log.filter(|l| *l != NOT_LOGGED) {
            self.services.borrow_mut().console.log_mut().write(log);
        }
        *self.fatal.borrow_mut() = Some(message.to_owned());
        message.to_owned()
    }

    fn window<R>(&self, id: WindowId, f: impl FnOnce(&Window) -> R) -> R {
        f(&self.files.borrow().windows[id])
    }

    fn window_mut<R>(&self, id: WindowId, f: impl FnOnce(&mut Window) -> R) -> R {
        f(&mut self.files.borrow_mut().windows[id])
    }

    /// The engine's millisecond time and frame (3.7).
    fn clock(&self) -> (u32, u32) {
        let services = self.services.borrow();
        (services.device.time_global(), services.device.frame_count())
    }

    /// The top-left of window `id` on screen (UL 4.1).
    fn origin(&self, id: WindowId) -> [f32; 2] {
        let files = self.files.borrow();
        let mut at = [0.0, 0.0];
        let mut next = Some(id);
        while let Some(w) = next {
            let w = &files.windows[w];
            at = [at[0] + w.rect.x, at[1] + w.rect.y];
            next = w.parent;
        }
        at
    }

    /// The cursor as window `id` takes positions (3.7): on screen for a
    /// window without a parent, else relative to its own rectangle.
    fn cursor_for(&self, id: WindowId) -> [f32; 2] {
        let cursor = self.files.borrow().cursor;
        if self.window(id, |w| w.parent.is_none()) {
            return cursor;
        }
        let [x, y] = self.origin(id);
        [cursor[0] - x, cursor[1] - y]
    }

    /// Engine call `method` on script window `part` (5.6): the override's
    /// result, or `None` when it has none.
    fn call_override(
        &self,
        part: EnginePart,
        method: &str,
        args: &[Value],
        conversion: Conversion,
    ) -> Result<Option<Value>, String> {
        match dispatch_within(part, method, args, conversion) {
            Ok(result) => Ok(result),
            Err(failure) if failure.error.kind == ErrorKind::Fatal => {
                Err(self.failed(failure.log.as_deref(), &failure.error.message))
            }
            Err(failure) => Err(failure.error.message),
        }
    }
}

fn truth(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

// --- The engine's behaviours (3.4, 3.7, 4.2, 5.3, 5.6) ----------------------

/// Destroys window `id` (3.4): detached from a parent that doesn't own it,
/// its children detached last first (the owned ones destroyed), out of
/// post-process mode.
fn destroy(c: &Context, id: WindowId) -> Result<(), String> {
    let (parent, owned) = c.window(id, |w| (w.parent, w.owned));
    if let (Some(parent), false) = (parent, owned) {
        detach(c, parent, id)?;
    }
    while let Some(child) = c.window(id, |w| w.children.last().copied()) {
        detach(c, id, child)?;
    }
    leave_post_process(c, id);
    c.window_mut(id, |w| w.destroyed = true);
    Ok(())
}

/// Adds window `w`, made by a constructor a script called, held by the
/// scripts: its part, marked to queue the window when its object is
/// collected (3.1).
fn held(c: &Context, mut w: Window) -> WindowPart {
    w.held = true;
    let id = c.files.borrow_mut().add(w);
    let mark = Collected {
        window: id,
        queue: Rc::clone(&c.collected),
    };
    WindowPart(id, Some(Rc::new(mark)))
}

/// Destroys the windows still held by the scripts whose script objects
/// were collected (3.1).
fn destroy_collected(c: &Context) -> Result<(), String> {
    loop {
        let queue = std::mem::take(&mut *c.collected.borrow_mut());
        if queue.is_empty() {
            return Ok(());
        }
        for id in queue {
            if c.window(id, |w| w.held && !w.destroyed) {
                c.window_mut(id, |w| w.held = false);
                destroy(c, id)?;
            }
        }
    }
}

/// `DetachChild` (3.4).
fn detach(c: &Context, id: WindowId, child: WindowId) -> Result<(), String> {
    let owned = {
        let mut files = c.files.borrow_mut();
        let w = &mut files.windows[id];
        if w.mouse_capture == Some(child) {
            w.mouse_capture = None;
        }
        w.children.retain(|&x| x != child);
        let parent = files.windows[child].parent;
        if let Some(p) = parent
            && files.windows[p].children.contains(&child)
        {
            drop(files);
            return Err(c.assertion(
                "CUIWindow::DetachChild",
                line!(),
                "the window is a child of another window",
            ));
        }
        let w = &mut files.windows[child];
        w.parent = None;
        w.owned
    };
    if owned {
        destroy(c, child)?;
    }
    Ok(())
}

/// `AttachChild` (3.4).
fn attach(c: &Context, id: WindowId, child: WindowId) -> Result<(), String> {
    let mut files = c.files.borrow_mut();
    if files.windows[id].children.contains(&child) {
        drop(files);
        return Err(c.assertion(
            "CUIWindow::AttachChild",
            line!(),
            "the window is already a child",
        ));
    }
    if let Some(p) = files.windows[child].parent
        && files.windows[p].children.contains(&child)
    {
        drop(files);
        return Err(c.assertion(
            "CUIWindow::AttachChild",
            line!(),
            "the window is a child of another window",
        ));
    }
    files.windows[child].parent = Some(id);
    files.windows[id].children.push(child);
    Ok(())
}

/// Out of post-process mode (3.6), if marked.
fn leave_post_process(c: &Context, id: WindowId) {
    let mut files = c.files.borrow_mut();
    if files.windows[id].post_process {
        files.post_process.retain(|&w| w != id);
        files.windows[id].post_process = false;
    }
}

/// The engine updates window `id` (3.7, 5.6): a script window's `Update`
/// override, else the window update.
fn update(c: &Context, id: WindowId) -> Result<(), String> {
    if let Some(part) = c.window(id, |w| w.script)
        && c.call_override(part, "Update", &[], Conversion::Nothing)?
            .is_some()
    {
        return Ok(());
    }
    window_update(c, id)
}

/// The window update (3.7): "cursor over" noted while the cursor is
/// shown, then each shown child updated in attach order (of the children
/// when it starts: our choice).
fn window_update(c: &Context, id: WindowId) -> Result<(), String> {
    let (shown, cursor) = {
        let files = c.files.borrow();
        (files.cursor_shown, files.cursor)
    };
    if shown {
        let [x, y] = c.origin(id);
        let (now, _) = c.clock();
        c.window_mut(id, |w| {
            let on_screen = Rect::new(x, y, w.rect.width, w.rect.height);
            w.cursor_over = holds(on_screen, cursor).then(|| w.cursor_over.unwrap_or(now));
        });
    }
    for child in c.window(id, |w| w.children.clone()) {
        if c.window(child, |w| w.shown) {
            update(c, child)?;
        }
    }
    Ok(())
}

/// Window `id` is offered key `key` with event `event` (3.7, 4.2, 5.6):
/// whether it takes it.
fn offer_key(c: &Context, id: WindowId, key: i32, event: i32) -> Result<bool, String> {
    let (script, dialog) = c.window(id, |w| (w.script, w.dialog.is_some()));
    if let Some(part) = script
        && let Some(result) = c.call_override(
            part,
            "OnKeyboard",
            &[f64::from(key).into(), f64::from(event).into()],
            Conversion::Value,
        )?
    {
        return Ok(truth(&result));
    }
    if dialog {
        dialog_keyboard(c, id, key, event)
    } else {
        window_keyboard(c, id, key, event)
    }
}

/// The window keyboard routing (3.7): the capturing child first, then the
/// enabled children, the last attached first.
fn window_keyboard(c: &Context, id: WindowId, key: i32, event: i32) -> Result<bool, String> {
    let (capture, children) = c.window(id, |w| (w.keyboard_capture, w.children.clone()));
    if let Some(child) = capture
        && offer_key(c, child, key, event)?
    {
        return Ok(true);
    }
    for child in children.into_iter().rev() {
        if c.window(child, |w| w.enabled) && offer_key(c, child, key, event)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Tests 1 and 2 of 4.2: the dialog is enabled, and the game isn't paused
/// unless it is marked to work during a pause.
fn dialog_open(c: &Context, id: WindowId) -> bool {
    let (enabled, works) = c.window(id, |w| {
        (w.enabled, w.dialog.is_some_and(|d| d.works_during_pause))
    });
    enabled && (works || !c.services.borrow().pause.is_on())
}

/// A dialog window's own `OnKeyboard` (4.2): tests 1 and 2, then the
/// window keyboard routing.
fn dialog_keyboard(c: &Context, id: WindowId, key: i32, event: i32) -> Result<bool, String> {
    if !dialog_open(c, id) {
        return Ok(false);
    }
    window_keyboard(c, id, key, event)
}

/// The holder gives dialog `id` a key press (`pressed`) or release (4.2).
fn dialog_key(c: &Context, id: WindowId, key: i32, pressed: bool) -> Result<bool, String> {
    if !dialog_open(c, id) {
        return Ok(false);
    }
    if let Some(button) = MOUSE_KEYS
        .iter()
        .position(|(_, code)| i32::from(*code) == key)
    {
        let action = button as u8 + if pressed { 0 } else { 3 };
        if mouse(c, id, c.cursor_for(id), action)? {
            return Ok(true);
        }
    }
    let event = if pressed {
        WINDOW_KEY_PRESSED
    } else {
        WINDOW_KEY_RELEASED
    };
    offer_key(c, id, key, event)
}

/// Window `id` gets mouse action `action` at `position` (3.7): on screen
/// for a window without a parent, else relative to its rectangle. Whether
/// it takes it.
fn mouse(c: &Context, id: WindowId, position: [f32; 2], action: u8) -> Result<bool, String> {
    let mut action = action;
    if action == 0 {
        let (now, frame) = c.clock();
        let mut files = c.files.borrow_mut();
        let previous = files.windows[id].left_press;
        if previous.is_some_and(|t| now.wrapping_sub(t) < DOUBLE_CLICK_MS)
            && files.double_click_frame != Some(frame)
        {
            action = WINDOW_LBUTTON_DB_CLICK as u8;
            files.double_click_frame = Some(frame);
        }
        files.windows[id].left_press = Some(now);
    }
    let (rect, parent, capture, children) = c.window(id, |w| {
        (w.rect, w.parent, w.mouse_capture, w.children.clone())
    });
    let local = if parent.is_none() {
        if !holds(rect, position) {
            return Ok(false);
        }
        [position[0] - rect.x, position[1] - rect.y]
    } else {
        position
    };
    let relative = |child: WindowId| {
        let r = c.window(child, |w| w.rect);
        ([local[0] - r.x, local[1] - r.y], r)
    };
    if let Some(child) = capture {
        mouse(c, child, relative(child).0, action)?;
        return Ok(true);
    }
    if i32::from(action) == WINDOW_LBUTTON_DB_CLICK {
        send_message(c, id, WINDOW_LBUTTON_DB_CLICK)?;
    }
    for child in children.into_iter().rev() {
        let (at, r) = relative(child);
        let (enabled, over) = c.window(child, |w| (w.enabled, w.cursor_over.is_some()));
        let under = holds(Rect::new(0.0, 0.0, r.width, r.height), at);
        if enabled && (under || over) && mouse(c, child, at, action)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Window `sender` sends a message with `event` to its message target (3.7):
/// `Register`'s window, else the parent. The message's extra value is
/// G2's: no receiver here reads it (TODO(#208)).
fn send_message(c: &Context, sender: WindowId, event: i32) -> Result<(), String> {
    let target = c.window(sender, |w| w.message_target.or(w.parent));
    match target {
        Some(target) => receive(c, target, sender, event),
        None => Ok(()),
    }
}

/// Window `id` receives a message (3.7, 5.3): a script window's first
/// matching callback, else each enabled child in attach order.
fn receive(c: &Context, id: WindowId, sender: WindowId, event: i32) -> Result<(), String> {
    let (script, children) = c.window(id, |w| (w.script.is_some(), w.children.clone()));
    if script {
        let name = c.window(sender, |w| w.name.as_deref().map_or(Value::Nil, lua_text));
        let results = call_kept_within(
            ENTRY,
            &[
                "message".into(),
                (id as f64).into(),
                name,
                f64::from(event).into(),
            ],
        )
        .map_err(|e| e.message)?;
        match results.as_slice() {
            [Value::String(o), ..] if o == b"called" => return Ok(()),
            [Value::String(o), message, ..] if o == b"error" => {
                let text = match message {
                    Value::String(s) => String::from_utf8_lossy(s).into_owned(),
                    v => format!("{v:?}"),
                };
                return Err(c.failed(Some(&text), &format!("LUA error: {text}")));
            }
            _ => {}
        }
    }
    for child in children {
        if c.window(child, |w| w.enabled) {
            receive(c, child, sender, event)?;
        }
    }
    Ok(())
}

/// The engine calls `Dispatch(command, value)` on window `id` (5.6): the
/// override's truth value, else true.
fn dispatch(c: &Context, id: WindowId, command: i32, value: i32) -> Result<bool, String> {
    if let Some(part) = c.window(id, |w| w.script)
        && let Some(result) = c.call_override(
            part,
            "Dispatch",
            &[f64::from(command).into(), f64::from(value).into()],
            Conversion::Value,
        )?
    {
        return Ok(truth(&result));
    }
    Ok(true)
}

/// The first window named `name` searched from `id` (5.4): the window,
/// then each child's subtree in attach order.
fn find(files: &WindowFiles, id: WindowId, name: &str) -> Option<WindowId> {
    let w = &files.windows[id];
    if w.name.as_deref() == Some(name) {
        return Some(id);
    }
    w.children
        .iter()
        .find_map(|&child| find(files, child, name))
}

/// Whether window `w` is of engine class `class` or a class derived from
/// it (5.4). Of the controls' classes only the class of the window's kind
/// is known; their hierarchy is G2's (TODO(#208)).
fn is_of(w: &Window, class: &str) -> bool {
    match class {
        "CUIWindow" => true,
        "CUIDialogWnd" => w.dialog.is_some(),
        class => w.kind.class() == Some(class),
    }
}

// --- Registration (1) --------------------------------------------------------

fn arg(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Nil)
}

/// Our wording for a call no form matches (depends on A).
fn no_form(what: &str) -> String {
    format!("{what}: no form of it takes these arguments")
}

fn number(args: &[Value], i: usize, what: &str) -> Result<f64, String> {
    match arg(args, i) {
        Value::Number(n) => Ok(*n),
        _ => Err(no_form(what)),
    }
}

fn boolean(args: &[Value], i: usize, what: &str) -> Result<bool, String> {
    match arg(args, i) {
        Value::Boolean(b) => Ok(*b),
        _ => Err(no_form(what)),
    }
}

fn text(args: &[Value], i: usize, what: &str) -> Result<String, String> {
    match arg(args, i) {
        Value::String(s) => Ok(cp1251::decode(s)),
        _ => Err(no_form(what)),
    }
}

/// `text` as the game's bytes.
fn lua_text(text: &str) -> Value {
    Value::String(cp1251::encode(text).unwrap_or_else(|| text.as_bytes().to_vec()))
}

/// Window argument `i` of a member of window `this`: `None` for nil.
fn window_arg(
    o: &Objects,
    this: WindowId,
    args: &[Value],
    i: usize,
    what: &str,
) -> Result<Option<WindowId>, String> {
    match arg(args, i) {
        Value::Nil => Ok(None),
        v => match o.get::<WindowPart>(v) {
            Some(Operand::This) => Ok(Some(this)),
            Some(Operand::Other(WindowPart(id, _))) => Ok(Some(id)),
            None => Err(no_form(what)),
        },
    }
}

/// The rectangle of `Init` and `SetWndRect` (3.2): four numbers, or an
/// `Frect`'s corners with the differences in f32.
fn rect_arg(o: &Objects, args: &[Value], what: &str) -> Result<Rect, String> {
    match args {
        [
            Value::Number(x),
            Value::Number(y),
            Value::Number(w),
            Value::Number(h),
        ] => Ok(Rect::new(*x as f32, *y as f32, *w as f32, *h as f32)),
        [r] => match o.get::<Frect>(r) {
            Some(Operand::Other(r)) => Ok(Rect::new(r.x1, r.y1, r.x2 - r.x1, r.y2 - r.y1)),
            _ => Err(no_form(what)),
        },
        _ => Err(no_form(what)),
    }
}

/// The result of a lookup that found window `id` (5.4): a script window's
/// own object, else an object of its kind's class.
fn window_object(o: &Objects, w: &Window, id: WindowId) -> Value {
    match w.script {
        Some(part) => Value::Object(part),
        None => o.new_object(w.kind.class().unwrap_or("CUIWindow"), WindowPart::new(id)),
    }
}

type Member = fn(&Context, WindowId, &Objects, &[Value]) -> Result<Vec<Value>, String>;

/// A member of a window class: refused once the game stopped or on a
/// destroyed window (our choice: the original's is undefined).
fn member(class: EngineClass, ctx: &Context, name: &'static str, f: Member) -> EngineClass {
    let c = ctx.clone();
    class.handle_method(name, move |WindowPart(id, _), o, args| {
        guard(&c, id, name)?;
        f(&c, id, o, args)
    })
}

/// A member the engine calls on script classes (5.6), as [`member`].
fn overridable(class: EngineClass, ctx: &Context, name: &'static str, f: Member) -> EngineClass {
    let c = ctx.clone();
    class.handle_overridable(name, move |WindowPart(id, _), o, args| {
        guard(&c, id, name)?;
        f(&c, id, o, args)
    })
}

fn guard(c: &Context, id: WindowId, name: &str) -> Result<(), String> {
    c.stopped()?;
    destroy_collected(c)?;
    if c.window(id, |w| w.destroyed) {
        return Err(format!("{name}: the window was destroyed"));
    }
    Ok(())
}

/// `CUIWindow` (3).
fn window_class(ctx: &Context) -> EngineClass {
    let c = ctx.clone();
    let mut class = EngineClass::new("CUIWindow")
        .constructor(
            0,
            |_| Some(0),
            move |_, _| Ok(held(&c, Window::new(WindowKind::Window))),
        )
        .constructible();
    // 3.2: on the windows here, `Init` and `SetWndRect` both set the
    // rectangle; a control's own are G2's (TODO(#208)).
    class = member(class, ctx, "Init", |c, id, o, args| {
        let rect = rect_arg(o, args, "CUIWindow:Init")?;
        c.window_mut(id, |w| w.rect = rect);
        Ok(Vec::new())
    });
    class = member(class, ctx, "SetWndRect", |c, id, o, args| {
        let rect = rect_arg(o, args, "CUIWindow:SetWndRect")?;
        c.window_mut(id, |w| w.rect = rect);
        Ok(Vec::new())
    });
    class = member(class, ctx, "SetWndPos", |c, id, _, args| {
        let x = number(args, 0, "CUIWindow:SetWndPos")? as f32;
        let y = number(args, 1, "CUIWindow:SetWndPos")? as f32;
        c.window_mut(id, |w| (w.rect.x, w.rect.y) = (x, y));
        Ok(Vec::new())
    });
    class = member(class, ctx, "SetWndSize", |c, _, _, args| {
        number(args, 0, "CUIWindow:SetWndSize")?;
        number(args, 1, "CUIWindow:SetWndSize")?;
        // 3.2: believed a crash for width 0; for other widths the outcome
        // is unestablished, and ours is the same.
        Err(c.assertion(
            "CUIWindow::SetWndSize",
            line!(),
            "the size is read from an invalid location",
        ))
    });
    class = member(class, ctx, "SetWidth", |c, id, _, args| {
        let n = number(args, 0, "CUIWindow:SetWidth")? as f32;
        c.window_mut(id, |w| w.rect.width = n);
        Ok(Vec::new())
    });
    class = member(class, ctx, "SetHeight", |c, id, _, args| {
        let n = number(args, 0, "CUIWindow:SetHeight")? as f32;
        c.window_mut(id, |w| w.rect.height = n);
        Ok(Vec::new())
    });
    class = member(class, ctx, "GetWidth", |c, id, _, _| {
        Ok(vec![f64::from(c.window(id, |w| w.rect.width)).into()])
    });
    class = member(class, ctx, "GetHeight", |c, id, _, _| {
        Ok(vec![f64::from(c.window(id, |w| w.rect.height)).into()])
    });
    // 3.3.
    class = member(class, ctx, "Show", |c, id, _, args| {
        let b = boolean(args, 0, "CUIWindow:Show")?;
        c.window_mut(id, |w| (w.shown, w.enabled) = (b, b));
        Ok(Vec::new())
    });
    class = member(class, ctx, "Enable", |c, id, _, args| {
        let b = boolean(args, 0, "CUIWindow:Enable")?;
        c.window_mut(id, |w| w.enabled = b);
        Ok(Vec::new())
    });
    class = member(class, ctx, "IsShown", |c, id, _, _| {
        Ok(vec![c.window(id, |w| w.shown).into()])
    });
    class = member(class, ctx, "IsEnabled", |c, id, _, _| {
        Ok(vec![c.window(id, |w| w.enabled).into()])
    });
    // 3.4.
    class = member(class, ctx, "AttachChild", |c, id, o, args| {
        // 3.1: only a window the scripts hold, which they let go first.
        let what = "CUIWindow:AttachChild";
        let child = window_arg(o, id, args, 0, what)?.ok_or_else(|| no_form(what))?;
        if !c.window(child, |w| w.held) {
            return Err(no_form(what));
        }
        let script = c.window_mut(child, |w| {
            w.held = false;
            w.script
        });
        if let Some(part) = script {
            call_kept_within(ENTRY, &["keep".into(), Value::Object(part)])
                .map_err(|e| e.message)?;
        }
        attach(c, id, child)?;
        Ok(Vec::new())
    });
    class = member(class, ctx, "DetachChild", |c, id, o, args| {
        if let Some(child) = window_arg(o, id, args, 0, "CUIWindow:DetachChild")? {
            detach(c, id, child)?;
        }
        Ok(Vec::new())
    });
    class = member(class, ctx, "SetAutoDelete", |c, id, _, args| {
        let b = boolean(args, 0, "CUIWindow:SetAutoDelete")?;
        c.window_mut(id, |w| w.owned = b);
        Ok(Vec::new())
    });
    class = member(class, ctx, "IsAutoDelete", |c, id, _, _| {
        Ok(vec![c.window(id, |w| w.owned).into()])
    });
    // 3.5.
    class = member(class, ctx, "SetWindowName", |c, id, _, args| {
        let name = text(args, 0, "CUIWindow:SetWindowName")?;
        c.window_mut(id, |w| w.name = Some(name));
        Ok(Vec::new())
    });
    class = member(class, ctx, "WindowName", |c, id, _, _| {
        Ok(vec![c.window(id, |w| {
            w.name.as_deref().map_or(Value::Nil, lua_text)
        })])
    });
    class = member(class, ctx, "SetFont", |c, id, o, args| {
        let font = match o.get::<GameFont>(arg(args, 0)) {
            Some(Operand::Other(GameFont(font))) => font,
            _ => return Err(no_form("CUIWindow:SetFont")),
        };
        c.window_mut(id, |w| w.font = Some(font));
        Ok(Vec::new())
    });
    class = member(class, ctx, "GetFont", |c, id, o, _| {
        let files = c.files.borrow();
        let mut next = Some(id);
        while let Some(w) = next {
            let w = &files.windows[w];
            if let Some(font) = w.font {
                return Ok(vec![o.new_object("CGameFont", GameFont(font))]);
            }
            next = w.parent;
        }
        Ok(vec![Value::Nil])
    });
    // 3.6.
    class = member(class, ctx, "SetPPMode", |c, id, _, _| {
        let mut files = c.files.borrow_mut();
        files.post_process.retain(|&w| w != id);
        files.post_process.push(id);
        let w = &mut files.windows[id];
        w.post_process = true;
        (w.shown, w.enabled) = (false, false);
        Ok(Vec::new())
    });
    member(class, ctx, "ResetPPMode", |c, id, _, _| {
        leave_post_process(c, id);
        Ok(Vec::new())
    })
}

/// `CUIDialogWnd` (4): no constructor.
fn dialog_class(ctx: &Context) -> EngineClass {
    let class = EngineClass::new("CUIDialogWnd").base("CUIWindow");
    let class = member(class, ctx, "GetHolder", |c, id, o, _| {
        let holder = c.window(id, |w| w.holder);
        Ok(vec![holder.map_or(Value::Nil, |h| {
            o.new_object("CDialogHolder", HolderPart(h))
        })])
    });
    member(class, ctx, "SetHolder", |c, id, o, args| {
        let holder = match o.get::<HolderPart>(arg(args, 0)) {
            Some(Operand::Other(HolderPart(h))) => h,
            _ => return Err(no_form("CUIDialogWnd:SetHolder")),
        };
        c.window_mut(id, |w| w.holder = Some(holder));
        Ok(Vec::new())
    })
}

/// `CUIScriptWnd` (5), but `AddCallback` (script_windows.lua). Its second
/// base, `DLL_Pure`, is missing: an engine class has one base
/// (TODO(#1694)).
fn script_window_class(ctx: &Context) -> EngineClass {
    let c = ctx.clone();
    let mut class = EngineClass::new("CUIScriptWnd")
        .base("CUIDialogWnd")
        .constructor(
            0,
            |_| Some(0),
            move |part, _| {
                // 5.1: hidden, disabled, no holder.
                let mut w = Window::new(WindowKind::ScriptWindow);
                (w.shown, w.enabled) = (false, false);
                w.dialog = Some(Dialog::default());
                w.script = Some(part);
                Ok(held(&c, w))
            },
        );
    class = member(class, ctx, "Register", |c, id, o, args| {
        let what = "CUIScriptWnd:Register";
        let window = window_arg(o, id, args, 0, what)?.ok_or_else(|| no_form(what))?;
        let name = match args.len() {
            1 => None,
            2 => Some(text(args, 1, what)?),
            _ => return Err(no_form(what)),
        };
        c.window_mut(window, |w| {
            if name.is_some() {
                w.name = name;
            }
            w.message_target = Some(id);
        });
        Ok(Vec::new())
    });
    for (method, lookup) in LOOKUPS {
        let c = ctx.clone();
        class = class.handle_method(method, move |WindowPart(id, _), o, args| {
            guard(&c, id, method)?;
            let name = text(args, 0, &format!("CUIScriptWnd:{method}"))?;
            let files = c.files.borrow();
            let Some(found) = find(&files, id, &name) else {
                return Ok(vec![Value::Nil]);
            };
            let w = &files.windows[found];
            Ok(vec![match lookup {
                Some(class) if is_of(w, class) => window_object(o, w, found),
                _ => Value::Nil,
            }])
        });
    }
    class = member(class, ctx, "Load", |_, _, _, args| {
        text(args, 0, "CUIScriptWnd:Load")?;
        Ok(vec![true.into()])
    });
    // 5.6: the engine's own behaviours, which overrides replace.
    class = overridable(class, ctx, "Update", |c, id, _, _| {
        window_update(c, id)?;
        Ok(Vec::new())
    });
    class = overridable(class, ctx, "OnKeyboard", |c, id, _, args| {
        let key = integer(number(args, 0, "CUIScriptWnd:OnKeyboard")?);
        let event = match arg(args, 1) {
            Value::String(s) => string_number(s),
            Value::Number(n) => Some(*n),
            _ => None,
        }
        .ok_or_else(|| no_form("CUIScriptWnd:OnKeyboard"))?;
        let event = integer(event);
        Ok(vec![dialog_keyboard(c, id, key, event)?.into()])
    });
    overridable(class, ctx, "Dispatch", |_, _, _, args| {
        number(args, 0, "CUIScriptWnd:Dispatch")?;
        number(args, 1, "CUIScriptWnd:Dispatch")?;
        Ok(vec![true.into()])
    })
}

/// Registers G1's names over `files` (1), reporting fatal errors to the
/// console of `services`: by [`Scripts::register_window_files`], before
/// the other window classes derive from `CUIWindow`.
pub(crate) fn register(
    s: &mut Scripts,
    services: Rc<RefCell<EngineServices>>,
    files: Rc<RefCell<WindowFiles>>,
) -> Result<(), Error> {
    let ctx = Context {
        services,
        files,
        fatal: s.fatal_flag(),
        collected: Rc::default(),
    };
    s.register_class(window_class(&ctx))?;
    s.register_class(dialog_class(&ctx))?;
    s.register_class(script_window_class(&ctx))?;
    // 5.7: script classes derive from it; its constructor, members and the
    // rest of its hierarchy are G2's (TODO(#208)).
    s.register_class(EngineClass::new("CUIListItemEx").base("CUIWindow"))?;
    let events = UI_EVENTS
        .iter()
        .fold(EngineClass::new("ui_events"), |class, (name, value)| {
            class.constant(name, *value)
        });
    s.register_class(events)?;
    let keys = dik_keys()
        .iter()
        .fold(EngineClass::new("DIK_keys"), |class, (name, value)| {
            class.constant(name, *value)
        });
    s.register_class(keys)?;
    let mut bindings = EngineClass::new("key_bindings");
    for (name, action) in KEY_BINDINGS {
        let number = action_number(action).ok_or_else(|| Error {
            kind: ErrorKind::Api,
            message: format!("no action {action}"),
        })?;
        bindings = bindings.constant(name, number);
    }
    s.register_class(bindings)?;
    let c = ctx.clone();
    let lua = s.lua_mut();
    lua.register("dik_to_bind", move |args| {
        c.stopped()?;
        let key = integer(number(args, 0, "dik_to_bind")?);
        let services = c.services.borrow();
        let single = services.game_type.is_single();
        let action = u16::try_from(key)
            .ok()
            .and_then(|code| services.console.bound_action_in(code, single));
        Ok(vec![
            f64::from(action.map_or(NO_ACTION, |a| a as i32)).into(),
        ])
    })?;
    let c = ctx.clone();
    lua.register_with_objects("__volya_script_window_of", move |maker, args| {
        // A script window's id and the event kept as its low 16 bits (5.3).
        let id = match maker.get::<WindowPart>(arg(args, 0)) {
            Some(WindowPart(id, _)) if c.window(id, |w| w.script.is_some()) => id,
            _ => return Err(no_form("CUIScriptWnd:AddCallback")),
        };
        guard(&c, id, "CUIScriptWnd:AddCallback")?;
        let event = integer(number(args, 1, "CUIScriptWnd:AddCallback")?) & 0xFFFF;
        Ok(vec![(id as f64).into(), f64::from(event).into()])
    })?;
    lua.exec_kept(
        "=script_windows",
        include_bytes!("script_windows.lua"),
        ENTRY,
    )?;
    s.script_windows_state = Some(Registered { ctx });
    Ok(())
}

impl Scripts {
    fn windows(&self) -> Result<Context, Error> {
        self.script_windows_state
            .as_ref()
            .map(|r| r.ctx.clone())
            .ok_or_else(|| Error {
                kind: ErrorKind::Api,
                message: "the script windows are not registered".into(),
            })
    }

    /// Runs engine behaviour `f` on the state: the fatal error once the
    /// game stopped.
    fn drive<T>(&mut self, f: impl FnOnce(&Context) -> Result<T, String>) -> Result<T, Error> {
        let c = self.windows()?;
        self.guarded(|lua| {
            lua.within(|| {
                destroy_collected(&c)?;
                f(&c)
            })
            .map_err(|message| Error {
                kind: ErrorKind::Api,
                message,
            })
        })
    }

    /// The window of window object `object` (a script window's script
    /// object, or an engine one), if it is one.
    pub fn window_of(&self, object: EnginePart) -> Option<WindowId> {
        self.with_part(object, |w: &mut WindowPart| w.0)
    }

    /// The engine updates `window` (3.7, 5.6).
    pub fn update_window(&mut self, window: WindowId) -> Result<(), Error> {
        self.drive(|c| update(c, window))
    }

    /// A parent's offer of key `key` with `event` to `window` (3.7, 5.6):
    /// whether it takes it.
    pub fn offer_window_key(
        &mut self,
        window: WindowId,
        key: i32,
        event: i32,
    ) -> Result<bool, Error> {
        self.drive(|c| offer_key(c, window, key, event))
    }

    /// The holder gives dialog `window` a press (`pressed`) or release of
    /// the key with code `key` (4.2): whether it takes it.
    pub fn dialog_key(&mut self, window: WindowId, key: i32, pressed: bool) -> Result<bool, Error> {
        self.drive(|c| dialog_key(c, window, key, pressed))
    }

    /// The holder gives dialog `window` a mouse movement to `cursor` (4.2):
    /// the cursor, if shown, moves there and the movement is offered.
    /// Whether it takes it.
    pub fn dialog_mouse_move(&mut self, window: WindowId, cursor: [f32; 2]) -> Result<bool, Error> {
        self.drive(|c| {
            if !dialog_open(c, window) {
                return Ok(false);
            }
            if c.files.borrow().cursor_shown {
                c.files.borrow_mut().cursor = cursor;
                mouse(c, window, c.cursor_for(window), 6)?;
            }
            Ok(true)
        })
    }

    /// The holder gives dialog `window` a wheel turn of `value` (4.2):
    /// whether it takes it.
    pub fn dialog_wheel(&mut self, window: WindowId, value: f32) -> Result<bool, Error> {
        self.drive(|c| {
            if !dialog_open(c, window) {
                return Ok(false);
            }
            let action = if value < 1.0 { 8 } else { 7 };
            mouse(c, window, c.cursor_for(window), action)?;
            Ok(true)
        })
    }

    /// `window` gets mouse action `action` (numbered as in 2.1, 0 to 9) at
    /// `position` (3.7): on screen for a window without a parent, else
    /// relative to its rectangle. Whether it takes it.
    pub fn window_mouse(
        &mut self,
        window: WindowId,
        position: [f32; 2],
        action: u8,
    ) -> Result<bool, Error> {
        self.drive(|c| mouse(c, window, position, action))
    }

    /// `sender` sends a message with `event` to its message target (3.7).
    pub fn send_window_message(&mut self, sender: WindowId, event: i32) -> Result<(), Error> {
        self.drive(|c| send_message(c, sender, event))
    }

    /// The engine calls `Dispatch(command, value)` on `window` (5.6).
    pub fn dispatch_window(
        &mut self,
        window: WindowId,
        command: i32,
        value: i32,
    ) -> Result<bool, Error> {
        self.drive(|c| dispatch(c, window, command, value))
    }
}
