// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The in-game interface (script API G4,
//! docs/behavior/script-api-in-game-interface-hud.md; section numbers are
//! its): the level interface with its game interface (2), custom statics
//! (3), windows to draw (4), menu stack (5) and switches (6), the
//! player-input switch (9), custom messages (7), `UIGame_custom_script` and
//! the map entities (8), over a [`Hud`] the engine shares. See
//! docs/architecture/scripts.md, The in-game interface.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::config::PathAliases;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::ui::float_attr;
use volya_engine_formats::xml::Document;

use crate::classes::{EngineClass, EnginePart, ObjectMaker, Objects, Operand};
use crate::loader::{Scripts, Trees};
use crate::services::EngineServices;
use crate::values::{Vector, lua_number, to_f32, to_flags32};
use crate::window_files::{
    self, GameFont, WindowFiles, WindowId, WindowKind, WindowPart, number_arg, text_arg,
};
use crate::{Error, ErrorKind, Value};

/// The custom statics' layout file (2; HS 1.3).
pub const CUSTOM_STATICS_FILE: &str = "ui_custom_msgs.xml";

/// A game interface's place in [`Hud`]'s list.
pub type GameInterfaceId = usize;

/// A custom static (3): an entry of a game interface's list.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomStatic {
    pub name: String,
    /// The window's text as the string table gives it, which the engine
    /// sets for its own statics. TODO(#208): scripts set it through G2's
    /// members of the window (`SetTextST`, a fake that sets nothing until
    /// then, TODO(#1905)).
    pub text: String,
    /// The end time in global seconds; negative: no end.
    pub end: f32,
    /// The window built from the layout's element (3.1 step 2): made by a
    /// script's add, or for an entry the engine added when a script first
    /// asks for it (ours: the same element read then).
    pub window: Option<WindowId>,
    /// What an `SDrawStaticStruct` refers to the entry by (ours, 3.2).
    key: u64,
}

/// A custom message (7). TODO(#1532): drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomMessage {
    pub id: String,
    pub x: f32,
    pub y: f32,
    /// TODO(#1149): what the height does is a review gap.
    pub height: f32,
    pub font: UiFont,
    /// One of `CGameFont`'s alignment constants (G3 4.2).
    pub alignment: f64,
    pub colour: u32,
    pub text: String,
    /// The eighth number of `AddCustomMessage`: the text effects on, their
    /// first effect's value (TODO(#1529): unestablished).
    pub effect: Option<f32>,
}

/// A game interface (2): what `get_hud()` returns, or a
/// `UIGame_custom_script` (8.1).
#[derive(Clone, Debug, Default)]
pub struct GameInterface {
    pub custom_statics: Vec<CustomStatic>,
    pub custom_messages: Vec<CustomMessage>,
    /// The single-player game's own (2), not a script's.
    pub single_player: bool,
    /// The layout file (2), read when first needed (ours: the game
    /// interface reads it once, as made).
    layout: Option<Document>,
    next_key: u64,
}

impl GameInterface {
    fn new(single_player: bool) -> Self {
        GameInterface {
            single_player,
            ..GameInterface::default()
        }
    }

    /// Entry `name` (3.1, steps 1, 2 and 4): with `single_instance`, the
    /// list's first entry of that name if there is one; otherwise a new one
    /// appended with end time −1 and no window yet. Its index.
    pub fn add_custom_static(&mut self, name: &str, single_instance: bool) -> usize {
        if single_instance && let Some(i) = self.custom_static(name) {
            return i;
        }
        self.next_key += 1;
        self.custom_statics.push(CustomStatic {
            name: name.to_owned(),
            text: String::new(),
            end: -1.0,
            window: None,
            key: self.next_key,
        });
        self.custom_statics.len() - 1
    }

    /// The index of the first entry named `name` (3.3).
    pub fn custom_static(&self, name: &str) -> Option<usize> {
        self.custom_statics.iter().position(|s| s.name == name)
    }

    /// Removes the first entry named `name`, if any (3.3).
    pub fn remove_custom_static(&mut self, name: &str) {
        if let Some(i) = self.custom_static(name) {
            self.custom_statics.remove(i);
        }
    }

    /// The update at global seconds `now` (3.4): an entry stays while its
    /// end time is negative or later than now; the others' windows are
    /// destroyed and the entries removed, in list order.
    pub fn update(&mut self, now: f32) {
        self.custom_statics.retain(|s| s.end < 0.0 || s.end > now);
    }

    fn by_key(&mut self, key: u64) -> Option<&mut CustomStatic> {
        self.custom_statics.iter_mut().find(|s| s.key == key)
    }
}

/// A `CDialogHolder` (5.4): the level interface, or the main menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    LevelInterface,
    /// The main menu (G5's).
    MainMenu,
}

/// An entry of the menu stack (5.1): the window, the script object holding
/// it, and the crosshair and indicators switches saved when it started
/// (5.2 step 4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuEntry {
    pub window: WindowId,
    pub object: EnginePart,
    saved: Switches,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Switches {
    crosshair: bool,
    indicators: bool,
}

/// The level interface (conventions): the in-game interface object of the
/// running level.
#[derive(Clone, Debug)]
pub struct LevelInterface {
    /// Its game interface (2).
    pub game_interface: Option<GameInterfaceId>,
    /// The windows to draw, each with its active mark (4).
    pub windows_to_draw: Vec<(WindowId, bool)>,
    /// The menu stack, topmost last (5.1). TODO(#1531): the engine's own
    /// windows (inventory, PDA, talk) on it.
    pub menu: Vec<MenuEntry>,
    /// The indicators switch (6.1).
    pub indicators: bool,
    /// The crosshair switch (6.1).
    pub crosshair: bool,
    /// The interface cursor (5.2 step 6, 5.3 step 5).
    pub cursor: bool,
    /// The engine object `get_hud()` returns, in the current game state.
    object: Option<EnginePart>,
}

impl LevelInterface {
    /// Made with both switches on and no game interface (2).
    fn new() -> Self {
        LevelInterface {
            game_interface: None,
            windows_to_draw: Vec::new(),
            menu: Vec::new(),
            indicators: true,
            crosshair: true,
            cursor: false,
            object: None,
        }
    }

    fn switches(&self) -> Switches {
        Switches {
            crosshair: self.crosshair,
            indicators: self.indicators,
        }
    }

    fn set_switches(&mut self, s: Switches) {
        self.crosshair = s.crosshair;
        self.indicators = s.indicators;
    }
}

/// What the interface asks of the engine, in order ([`Hud::take_events`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudEvent {
    /// `level.hide_indicators()` asked the single-player game interface to
    /// close its windows (6.1): the topmost window, when it is the
    /// inventory, PDA, talk or body-search window, is stopped.
    CloseGameWindows,
    /// A window started over the level (5.2 step 7): the player character's
    /// movement requests cleared (the window wants the player stopped: the
    /// default, which no registered class changes) and the actions
    /// `wpn_zoom` and `wpn_fire` delivered (TODO(#1529): released or held).
    MenuStarted,
}

/// The in-game interface as the engine and scripts share it.
#[derive(Debug, Default)]
pub struct Hud {
    /// The player-input switch (9; AT 5.1): process-wide, off at the start.
    /// TODO(#1533): the level ignores its input while it is on.
    pub input_disabled: bool,
    /// Global seconds (conventions), as the engine last set them.
    pub global_seconds: f32,
    /// The level interface, while the level's HUD has made it.
    pub level_interface: Option<LevelInterface>,
    /// Every game interface made, by [`GameInterfaceId`]; none is removed
    /// (ours: a destroyed one is emptied).
    game_interfaces: Vec<GameInterface>,
    events: Vec<HudEvent>,
}

impl Hud {
    pub fn new() -> Self {
        Self::default()
    }

    fn new_game_interface(&mut self, single_player: bool) -> GameInterfaceId {
        self.game_interfaces.push(GameInterface::new(single_player));
        self.game_interfaces.len() - 1
    }

    /// The level's HUD is loaded (2): the level interface made if there is
    /// none, and given a new single-player game interface. The engine
    /// object `get_hud()` returns is the scripts' ([`Scripts::start_hud`]).
    pub fn load(&mut self) {
        let id = self.new_game_interface(true);
        let li = self.level_interface.get_or_insert_with(LevelInterface::new);
        li.game_interface = Some(id);
        li.object = None;
    }

    /// The level ends and its HUD with it (2; ours: the level interface
    /// goes with the level): the game interface destroyed, its custom
    /// statics with it (3.4, O 6.5).
    pub fn unload(&mut self) {
        if let Some(li) = self.level_interface.take()
            && let Some(id) = li.game_interface
        {
            self.game_interfaces[id] = GameInterface::default();
        }
    }

    /// The level interface's game interface.
    pub fn game_interface(&mut self) -> Option<&mut GameInterface> {
        let id = self.level_interface.as_ref()?.game_interface?;
        self.game_interfaces.get_mut(id)
    }

    pub fn game_interface_by_id(&self, id: GameInterfaceId) -> Option<&GameInterface> {
        self.game_interfaces.get(id)
    }

    /// The frame's update at global seconds `seconds` (3.4, 4): the level
    /// interface updates its game interface only while the indicators
    /// switch is on (6.2), and drops the inactive windows to draw
    /// (TODO(#1529): how often is unestablished; ours, every frame).
    pub fn frame(&mut self, seconds: f32) {
        self.global_seconds = seconds;
        let Some(li) = &mut self.level_interface else {
            return;
        };
        li.windows_to_draw.retain(|&(_, active)| active);
        if li.indicators
            && let Some(id) = li.game_interface
        {
            self.game_interfaces[id].update(seconds);
        }
    }

    /// Whether the level interface draws its game interface and the HUD's
    /// main window (6.2).
    pub fn indicators(&self) -> bool {
        self.level_interface
            .as_ref()
            .is_some_and(|li| li.indicators)
    }

    /// The crosshair switch (6.1, 6.2).
    pub fn crosshair(&self) -> bool {
        self.level_interface.as_ref().is_some_and(|li| li.crosshair)
    }

    /// Whether a window is on the menu stack (5.1): an open in-game window
    /// of KB 5 rule 3.
    pub fn menu_open(&self) -> bool {
        (self.level_interface.as_ref()).is_some_and(|li| !li.menu.is_empty())
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<HudEvent> {
        std::mem::take(&mut self.events)
    }
}

/// A `CUIGameCustom`'s engine part: the game interface it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameInterfacePart(pub GameInterfaceId);

/// An `SDrawStaticStruct`'s engine part: the entry it refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CustomStaticPart {
    interface: GameInterfaceId,
    key: u64,
}

/// A `CDialogHolder`'s engine part, as G1's `GetHolder` hands it to
/// scripts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HolderPart(pub Holder);

/// A map entity record, `SZoneMapEntityData` (8.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneMapEntityData {
    pub pos: Vector,
    pub color: u32,
}

impl Default for ZoneMapEntityData {
    /// (0, 0, 0), opaque green (8.4).
    fn default() -> Self {
        ZoneMapEntityData {
            pos: Vector::default(),
            color: 0xff00_ff00,
        }
    }
}

/// A `ZoneMapEntities` list (8.4), which the engine hands to a multiplayer
/// game's `GetMapEntities` (Z).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZoneMapEntities(pub Vec<ZoneMapEntityData>);

/// What the names share.
#[derive(Clone)]
struct Context {
    hud: Rc<RefCell<Hud>>,
    windows: window_files::Context,
}

type Results = Result<Vec<Value>, String>;

impl Context {
    fn stopped(&self) -> Result<(), String> {
        self.windows.stopped()
    }

    /// A debug test failing (believed fatal, 12): the game stops.
    fn fail(&self, function: &str, description: &str, arguments: &[&str]) -> String {
        self.windows.stop(function, line!(), description, arguments)
    }

    /// Reading through no object (conventions, believed a crash; ours, a
    /// fatal error).
    fn crash(&self, function: &str, what: &str) -> String {
        self.windows.stop(
            function,
            line!(),
            "<no expression>",
            &[&format!("{function}: {what}")],
        )
    }

    /// `f` on the running level's level interface, reading through no
    /// object without one (2).
    fn level_interface<R>(
        &self,
        function: &str,
        f: impl FnOnce(&mut LevelInterface, &mut Vec<HudEvent>) -> R,
    ) -> Result<R, String> {
        let mut hud = self.hud.borrow_mut();
        let hud = &mut *hud;
        match &mut hud.level_interface {
            Some(li) => Ok(f(li, &mut hud.events)),
            None => Err(self.crash(function, "there is no level interface")),
        }
    }

    /// The layout of game interface `id` (2), read once.
    fn layout(&self, function: &str, id: GameInterfaceId) -> Result<Document, String> {
        if let Some(layout) = &self.hud.borrow().game_interfaces[id].layout {
            return Ok(layout.clone());
        }
        // A file that can't be opened leaves no elements (ours: each add
        // then fails as 3.1 step 2's missing element).
        let layout = self
            .windows
            .load(function, CUSTOM_STATICS_FILE)?
            .unwrap_or_default();
        self.hud.borrow_mut().game_interfaces[id].layout = Some(layout.clone());
        Ok(layout)
    }

    /// Builds the window of entry `name` of game interface `id` (3.1 step
    /// 2): the element's first occurrence as a static, named `name`. Its
    /// `ttl`, default −1.
    fn build(
        &self,
        function: &str,
        id: GameInterfaceId,
        name: &str,
    ) -> Result<(WindowId, f32), String> {
        let layout = self.layout(function, id)?;
        let e = (layout.find(name, 0))
            .ok_or_else(|| self.fail(function, "XML node not found", &[name]))?;
        let window = window_files::build_static(&self.windows, function, e)?;
        self.windows.files.borrow_mut().windows[window].name = Some(name.to_owned());
        Ok((window, float_attr(e, "ttl", -1.0)))
    }
}

fn arg(args: &[Value], i: usize) -> &Value {
    args.get(i).unwrap_or(&Value::Nil)
}

/// Boolean argument `i` (A: only a Lua boolean matches; our wording).
fn boolean_arg(args: &[Value], i: usize, what: &str) -> Result<bool, String> {
    match arg(args, i) {
        Value::Boolean(b) => Ok(*b),
        _ => Err(format!("{what}: boolean expected")),
    }
}

/// `args` must be one of `counts` long (our wording for a call no form
/// matches, A, E 2.7).
fn forms(args: &[Value], counts: &[usize], what: &str) -> Result<(), String> {
    if counts.contains(&args.len()) {
        Ok(())
    } else {
        Err(format!("{what}: no form of it takes these arguments"))
    }
}

/// A window argument (4: any window for the methods; with `dialog`, only
/// dialog windows, of which the registered are the script windows, G1 1):
/// its window and the object holding it. Our wording for a mismatch (A).
fn window_of(
    part: Option<WindowPart>,
    files: &WindowFiles,
    value: &Value,
    dialog: bool,
    what: &str,
) -> Result<(WindowId, EnginePart), String> {
    let expected = if dialog { "CUIDialogWnd" } else { "CUIWindow" };
    match (part, value) {
        (Some(WindowPart(id, _)), Value::Object(object))
            if !dialog || files.windows[id].kind == WindowKind::ScriptWindow =>
        {
            Ok((id, *object))
        }
        _ => Err(format!("{what}: {expected} expected")),
    }
}

fn method_window(
    o: &Objects,
    files: &WindowFiles,
    args: &[Value],
    dialog: bool,
    what: &str,
) -> Result<(WindowId, EnginePart), String> {
    let v = arg(args, 0);
    let part = match o.get::<WindowPart>(v) {
        Some(Operand::Other(p)) => Some(p),
        _ => None,
    };
    window_of(part, files, v, dialog, what)
}

fn function_window(
    maker: &ObjectMaker,
    files: &WindowFiles,
    args: &[Value],
    what: &str,
) -> Result<(WindowId, EnginePart), String> {
    let v = arg(args, 0);
    window_of(maker.get::<WindowPart>(v), files, v, true, what)
}

/// Adds `window` to the windows to draw (4). TODO(#1149): the disputed
/// check; ours, only the window's first entry is tested, as removal finds
/// it.
fn add_to_draw(li: &mut LevelInterface, files: &mut WindowFiles, window: WindowId) {
    if let Some(&(_, true)) = li.windows_to_draw.iter().find(|(w, _)| *w == window) {
        return;
    }
    li.windows_to_draw.push((window, true));
    let w = &mut files.windows[window];
    w.shown = true;
    w.enabled = true;
}

/// Removes `window` from the windows to draw (4): its first entry marked
/// inactive and the window hidden and disabled.
fn remove_from_draw(li: &mut LevelInterface, files: &mut WindowFiles, window: WindowId) {
    if let Some(entry) = li.windows_to_draw.iter_mut().find(|(w, _)| *w == window) {
        entry.1 = false;
        let w = &mut files.windows[window];
        w.shown = false;
        w.enabled = false;
    }
}

/// Starts `window` held by `object` over the level with `hide` (5.2,
/// steps 2 to 7, step 1 tested by the caller).
fn start(
    li: &mut LevelInterface,
    events: &mut Vec<HudEvent>,
    files: &mut WindowFiles,
    window: WindowId,
    object: EnginePart,
    hide: bool,
) {
    add_to_draw(li, files, window);
    if li.menu.last().map(|e| e.window) != Some(window) {
        let saved = li.switches();
        li.menu.push(MenuEntry {
            window,
            object,
            saved,
        });
        if hide {
            li.crosshair = false;
            li.indicators = false;
        }
    }
    let w = &mut files.windows[window];
    w.holder = Some(Holder::LevelInterface);
    w.shown = true;
    w.enabled = true;
    // The window wants the cursor: the default, which no registered class
    // changes.
    li.cursor = true;
    events.push(HudEvent::MenuStarted);
}

/// Stops `window` (5.3, steps 2 to 5, step 1 tested by the caller).
fn stop(li: &mut LevelInterface, files: &mut WindowFiles, window: WindowId) {
    if li.menu.last().map(|e| e.window) == Some(window) {
        let entry = li.menu.pop().expect("topmost");
        li.set_switches(entry.saved);
        remove_from_draw(li, files, window);
    } else {
        remove_from_draw(li, files, window);
        // Its saved switches handed to the entry above it (believed).
        if let Some(i) = li.menu.iter().position(|e| e.window == window) {
            let entry = li.menu.remove(i);
            if let Some(above) = li.menu.get_mut(i) {
                above.saved = entry.saved;
            }
        }
    }
    let w = &mut files.windows[window];
    w.shown = false;
    w.enabled = false;
    w.holder = None;
    // Every window wants the cursor (as in start).
    li.cursor = !li.menu.is_empty();
}

/// `start_stop_menu(wnd, hide)` on holder `holder` (5.1).
fn start_stop_menu(
    c: &Context,
    holder: Holder,
    window: WindowId,
    object: EnginePart,
    hide: bool,
    what: &str,
) -> Results {
    if holder == Holder::MainMenu {
        // TODO(#212): the main menu's own start_stop_menu is G5's.
        return Err(format!(
            "{what}: the main menu's windows are not implemented"
        ));
    }
    let shown = c.windows.files.borrow().windows[window].shown;
    c.level_interface(what, |li, events| {
        let mut files = c.windows.files.borrow_mut();
        if shown {
            stop(li, &mut files, window);
        } else {
            start(li, events, &mut files, window, object, hide);
        }
    })?;
    Ok(Vec::new())
}

/// `MainInputReceiver` and `level.main_input_receiver` (5.1): the topmost
/// window's object, or nil.
fn main_input_receiver(c: &Context, what: &str) -> Results {
    let top = c.level_interface(what, |li, _| li.menu.last().map(|e| e.object))?;
    Ok(vec![top.map_or(Value::Nil, Value::Object)])
}

/// `AddDialogToRender` and `RemoveDialogToRender` (4) of the level
/// interface.
fn dialog_to_render(c: &Context, window: WindowId, add: bool, what: &str) -> Results {
    c.level_interface(what, |li, _| {
        let mut files = c.windows.files.borrow_mut();
        if add {
            add_to_draw(li, &mut files, window);
        } else {
            remove_from_draw(li, &mut files, window);
        }
    })?;
    Ok(Vec::new())
}

/// `CUIGameCustom` (1.2; 3, 4, 7).
fn game_interface_class(ctx: &Context) -> EngineClass {
    let mut class = EngineClass::new("CUIGameCustom");
    let c = ctx.clone();
    class = class.method_with_objects(
        "AddCustomStatic",
        move |g: &mut GameInterfacePart, o, args| {
            c.stopped()?;
            let what = "CUIGameCustom:AddCustomStatic";
            forms(args, &[2], what)?;
            let name = text_arg(args, 0, what)?;
            let single_instance = boolean_arg(args, 1, what)?;
            let id = g.0;
            let existing = single_instance
                .then(|| c.hud.borrow().game_interfaces[id].custom_static(&name))
                .flatten();
            let key = match existing {
                Some(i) => c.hud.borrow().game_interfaces[id].custom_statics[i].key,
                None => {
                    let (window, ttl) = c.build(what, id, &name)?;
                    let mut hud = c.hud.borrow_mut();
                    let now = hud.global_seconds;
                    let gi = &mut hud.game_interfaces[id];
                    let i = gi.add_custom_static(&name, false);
                    let entry = &mut gi.custom_statics[i];
                    entry.window = Some(window);
                    if ttl > 0.0 {
                        entry.end = now + ttl;
                    }
                    entry.key
                }
            };
            let part = CustomStaticPart { interface: id, key };
            Ok(vec![o.new_object("SDrawStaticStruct", part)])
        },
    );
    let c = ctx.clone();
    class = class.method_with_objects(
        "GetCustomStatic",
        move |g: &mut GameInterfacePart, o, args| {
            c.stopped()?;
            let what = "CUIGameCustom:GetCustomStatic";
            let name = text_arg(args, 0, what)?;
            let hud = c.hud.borrow();
            let gi = &hud.game_interfaces[g.0];
            Ok(vec![gi.custom_static(&name).map_or(Value::Nil, |i| {
                let key = gi.custom_statics[i].key;
                let part = CustomStaticPart {
                    interface: g.0,
                    key,
                };
                o.new_object("SDrawStaticStruct", part)
            })])
        },
    );
    let c = ctx.clone();
    class = class.method(
        "RemoveCustomStatic",
        move |g: &mut GameInterfacePart, args| {
            c.stopped()?;
            let name = text_arg(args, 0, "CUIGameCustom:RemoveCustomStatic")?;
            c.hud.borrow_mut().game_interfaces[g.0].remove_custom_static(&name);
            Ok(Vec::new())
        },
    );
    let c = ctx.clone();
    class = class.method_with_objects(
        "AddCustomMessage",
        move |g: &mut GameInterfacePart, o, args| {
            c.stopped()?;
            let what = "CUIGameCustom:AddCustomMessage";
            forms(args, &[7, 8], what)?;
            let id = text_arg(args, 0, what)?;
            let x = to_f32(number_arg(args, 1, what)?);
            let y = to_f32(number_arg(args, 2, what)?);
            let height = to_f32(number_arg(args, 3, what)?);
            let font = match o.get::<GameFont>(arg(args, 4)) {
                Some(Operand::Other(GameFont(font))) => font,
                _ => return Err(format!("{what}: CGameFont expected")),
            };
            let alignment = number_arg(args, 5, what)?;
            let colour = to_flags32(number_arg(args, 6, what)?);
            let effect = match args.len() {
                8 => Some(to_f32(number_arg(args, 7, what)?)),
                _ => None,
            };
            let mut hud = c.hud.borrow_mut();
            let messages = &mut hud.game_interfaces[g.0].custom_messages;
            if messages.iter().any(|m| m.id == id) {
                drop(hud);
                return Err(c.fail(what, "message already defined !!!", &[&id]));
            }
            messages.push(CustomMessage {
                id,
                x,
                y,
                height,
                font,
                alignment,
                colour,
                text: String::new(),
                effect,
            });
            Ok(Vec::new())
        },
    );
    let c = ctx.clone();
    class = class.method(
        "CustomMessageOut",
        move |g: &mut GameInterfacePart, args| {
            c.stopped()?;
            let what = "CUIGameCustom:CustomMessageOut";
            let id = text_arg(args, 0, what)?;
            let text = text_arg(args, 1, what)?;
            let colour = to_flags32(number_arg(args, 2, what)?);
            // An id without an entry gives itself (TF); the log line's setting
            // is G3's (6): not written.
            let text = c.windows.strings(what)?.get(&text).to_owned();
            let mut hud = c.hud.borrow_mut();
            let messages = &mut hud.game_interfaces[g.0].custom_messages;
            match messages.iter_mut().find(|m| m.id == id) {
                Some(m) => {
                    m.text = text;
                    m.colour = colour;
                    Ok(Vec::new())
                }
                None => {
                    drop(hud);
                    Err(c.fail(what, "cannot find msg", &[&id]))
                }
            }
        },
    );
    let c = ctx.clone();
    class = class.method(
        "RemoveCustomMessage",
        move |g: &mut GameInterfacePart, args| {
            c.stopped()?;
            let what = "CUIGameCustom:RemoveCustomMessage";
            let id = text_arg(args, 0, what)?;
            let mut hud = c.hud.borrow_mut();
            let messages = &mut hud.game_interfaces[g.0].custom_messages;
            match messages.iter().position(|m| m.id == id) {
                Some(i) => {
                    messages.remove(i);
                    Ok(Vec::new())
                }
                None => {
                    drop(hud);
                    Err(c.fail(what, "cannot find msg", &[&id]))
                }
            }
        },
    );
    for (name, add) in [("AddDialogToRender", true), ("RemoveDialogToRender", false)] {
        let c = ctx.clone();
        class = class.method_with_objects(name, move |_: &mut GameInterfacePart, o, args| {
            c.stopped()?;
            let what = format!("CUIGameCustom:{name}");
            let files = c.windows.files.borrow();
            let (window, _) = method_window(o, &files, args, false, &what)?;
            drop(files);
            dialog_to_render(&c, window, add, &what)
        });
    }
    class
}

/// `SDrawStaticStruct` (3.2).
fn custom_static_class(ctx: &Context) -> EngineClass {
    let c = ctx.clone();
    let get = c.clone();
    EngineClass::new("SDrawStaticStruct")
        .writable_property(
            "m_endTime",
            move |s: &CustomStaticPart| {
                // A removed entry's (ours, 3.2: believed a stale reference):
                // nil.
                let mut hud = get.hud.borrow_mut();
                let end = hud.game_interfaces[s.interface]
                    .by_key(s.key)
                    .map(|e| e.end);
                end.map_or(Value::Nil, |end| Value::Number(f64::from(end)))
            },
            {
                let c = c.clone();
                move |s: &mut CustomStaticPart, v: &Value| {
                    let mut hud = c.hud.borrow_mut();
                    let entry = hud.game_interfaces[s.interface].by_key(s.key);
                    let entry = entry.ok_or("SDrawStaticStruct.m_endTime: the entry is gone")?;
                    entry.end = to_f32(lua_number(v));
                    Ok(())
                }
            },
        )
        .method_with_objects("wnd", move |s: &mut CustomStaticPart, o, _| {
            c.stopped()?;
            let what = "SDrawStaticStruct:wnd";
            let entry = (c.hud.borrow_mut().game_interfaces[s.interface].by_key(s.key))
                .map(|e| (e.window, e.name.clone()));
            let (window, name) = entry.ok_or_else(|| format!("{what}: the entry is gone"))?;
            let window = match window {
                Some(w) => w,
                None => {
                    let (w, _) = c.build(what, s.interface, &name)?;
                    let mut hud = c.hud.borrow_mut();
                    if let Some(e) = hud.game_interfaces[s.interface].by_key(s.key) {
                        e.window = Some(w);
                    }
                    w
                }
            };
            Ok(vec![o.new_object("CUIStatic", WindowPart::new(window))])
        })
}

/// `CDialogHolder` (1.2; 4, 5).
fn holder_class(ctx: &Context) -> EngineClass {
    let mut class = EngineClass::new("CDialogHolder");
    for (name, add) in [("AddDialogToRender", true), ("RemoveDialogToRender", false)] {
        let c = ctx.clone();
        class = class.method_with_objects(name, move |h: &mut HolderPart, o, args| {
            c.stopped()?;
            let what = format!("CDialogHolder:{name}");
            let files = c.windows.files.borrow();
            let (window, _) = method_window(o, &files, args, false, &what)?;
            drop(files);
            if h.0 == Holder::MainMenu {
                // TODO(#212): the main menu's list is G5's.
                return Err(format!(
                    "{what}: the main menu's windows are not implemented"
                ));
            }
            dialog_to_render(&c, window, add, &what)
        });
    }
    let c = ctx.clone();
    class = class.method_with_objects("start_stop_menu", move |h: &mut HolderPart, o, args| {
        c.stopped()?;
        let what = "CDialogHolder:start_stop_menu";
        forms(args, &[2], what)?;
        let files = c.windows.files.borrow();
        let (window, object) = method_window(o, &files, args, true, what)?;
        drop(files);
        let hide = boolean_arg(args, 1, what)?;
        start_stop_menu(&c, h.0, window, object, hide, what)
    });
    let c = ctx.clone();
    class.method("MainInputReceiver", move |h: &mut HolderPart, _| {
        c.stopped()?;
        let what = "CDialogHolder:MainInputReceiver";
        if h.0 == Holder::MainMenu {
            // TODO(#212): the main menu's stack is G5's.
            return Err(format!(
                "{what}: the main menu's windows are not implemented"
            ));
        }
        main_input_receiver(&c, what)
    })
}

/// `UIGame_custom_script` (8.1, 8.2): a game interface of its own keeping
/// the script object; `SetClGame` and `Init` overridable, doing nothing.
fn script_game_interface_class(ctx: &Context) -> EngineClass {
    let c = ctx.clone();
    EngineClass::new("UIGame_custom_script")
        .base("CUIGameCustom")
        .constructor(
            0,
            |_| Some(0),
            move |_, _| -> Result<GameInterfacePart, String> {
                Ok(GameInterfacePart(
                    c.hud.borrow_mut().new_game_interface(false),
                ))
            },
        )
        .constructible()
        .overridable("SetClGame", |_: &mut GameInterfacePart, _| Ok(Vec::new()))
        .overridable("Init", |_: &mut GameInterfacePart, _| Ok(Vec::new()))
}

/// `ZoneMapEntities` and `SZoneMapEntityData` (8.4).
fn map_entity_classes() -> [EngineClass; 2] {
    let list = EngineClass::new("ZoneMapEntities").method_with_objects(
        "push_back",
        |l: &mut ZoneMapEntities, o, args| match o.get::<ZoneMapEntityData>(arg(args, 0)) {
            Some(Operand::Other(record)) => {
                l.0.push(record);
                Ok(Vec::new())
            }
            _ => Err("ZoneMapEntities:push_back: SZoneMapEntityData expected".to_owned()),
        },
    );
    let record = EngineClass::new("SZoneMapEntityData")
        .constructor(
            0,
            |_| Some(0),
            |_, _| -> Result<ZoneMapEntityData, String> { Ok(ZoneMapEntityData::default()) },
        )
        .constructible()
        .property_with_objects(
            "pos",
            |d: &ZoneMapEntityData, o| Ok(o.new_object("vector", d.pos)),
            Some(Box::new(|d: &mut ZoneMapEntityData, o, v| {
                match o.get::<Vector>(v) {
                    Some(Operand::Other(pos)) => {
                        d.pos = pos;
                        Ok(())
                    }
                    // Our wording (depends on A).
                    _ => Err("SZoneMapEntityData.pos: vector expected".to_owned()),
                }
            })),
        )
        .writable_property(
            "color",
            |d: &ZoneMapEntityData| Value::Number(f64::from(d.color)),
            // As an unsigned 32-bit number: Lua's number conversion (E 2.4)
            // truncated as E's flags are (ours).
            |d, v| {
                d.color = to_flags32(lua_number(v));
                Ok(())
            },
        );
    [list, record]
}

/// Moves the hidden registrations into `level`, made unless another spec
/// made it.
const NAMESPACES: &[u8] = br#"
local level = rawget(_G, "level")
if level == nil then
  level = {}
  rawset(_G, "level", level)
end
for _, name in ipairs({
  "add_dialog_to_render", "remove_dialog_to_render", "start_stop_menu",
  "main_input_receiver", "show_indicators", "hide_indicators", "disable_input",
  "enable_input",
}) do
  local hidden = "__volya_hud_" .. name
  level[name] = rawget(_G, hidden)
  rawset(_G, hidden, nil)
end
"#;

fn register(scripts: &mut Scripts, ctx: &Context) -> Result<(), Error> {
    scripts.register_class(game_interface_class(ctx))?;
    scripts.register_class(custom_static_class(ctx))?;
    scripts.register_class(holder_class(ctx))?;
    scripts.register_class(script_game_interface_class(ctx))?;
    for class in map_entity_classes() {
        scripts.register_class(class)?;
    }
    let lua = scripts.lua_mut();
    let c = ctx.clone();
    lua.register_object_function("get_hud", move |_| {
        c.stopped()?;
        let hud = c.hud.borrow();
        let li = (hud.level_interface.as_ref())
            .ok_or_else(|| c.crash("get_hud", "there is no level interface"))?;
        Ok(li.game_interface.and(li.object))
    })?;
    for (name, add) in [
        ("add_dialog_to_render", true),
        ("remove_dialog_to_render", false),
    ] {
        let c = ctx.clone();
        lua.register_with_objects(&format!("__volya_hud_{name}"), move |maker, args| {
            c.stopped()?;
            let what = format!("level.{name}");
            let files = c.windows.files.borrow();
            let (window, _) = function_window(maker, &files, args, &what)?;
            drop(files);
            dialog_to_render(&c, window, add, &what)
        })?;
    }
    let c = ctx.clone();
    lua.register_with_objects("__volya_hud_start_stop_menu", move |maker, args| {
        c.stopped()?;
        let what = "level.start_stop_menu";
        forms(args, &[2], what)?;
        let files = c.windows.files.borrow();
        let (window, object) = function_window(maker, &files, args, what)?;
        drop(files);
        let hide = boolean_arg(args, 1, what)?;
        start_stop_menu(&c, Holder::LevelInterface, window, object, hide, what)
    })?;
    let c = ctx.clone();
    lua.register("__volya_hud_main_input_receiver", move |_| {
        c.stopped()?;
        main_input_receiver(&c, "level.main_input_receiver")
    })?;
    let c = ctx.clone();
    lua.register("__volya_hud_show_indicators", move |_| {
        c.stopped()?;
        c.level_interface("level.show_indicators", |li, _| {
            li.crosshair = true;
            li.indicators = true;
        })?;
        Ok(Vec::new())
    })?;
    let c = ctx.clone();
    lua.register("__volya_hud_hide_indicators", move |_| {
        c.stopped()?;
        let single_player = {
            let hud = c.hud.borrow();
            let id = hud
                .level_interface
                .as_ref()
                .and_then(|li| li.game_interface);
            id.is_some_and(|id| hud.game_interfaces[id].single_player)
        };
        c.level_interface("level.hide_indicators", |li, events| {
            if single_player {
                events.push(HudEvent::CloseGameWindows);
            }
            li.crosshair = false;
            li.indicators = false;
        })?;
        Ok(Vec::new())
    })?;
    for (name, disabled) in [("disable_input", true), ("enable_input", false)] {
        let c = ctx.clone();
        lua.register(&format!("__volya_hud_{name}"), move |_| {
            c.stopped()?;
            c.hud.borrow_mut().input_disabled = disabled;
            Ok(Vec::new())
        })?;
    }
    lua.exec("=hud", NAMESPACES).map(drop)
}

/// What a state with the in-game interface registered keeps for the
/// engine's calls.
pub(crate) struct Registered {
    ctx: Context,
}

fn api(message: impl Into<String>) -> Error {
    Error {
        kind: ErrorKind::Api,
        message: message.into(),
    }
}

impl Scripts {
    /// Registers the in-game interface's names (1.2) over `hud`, building
    /// windows into `files` from the game's files over `trees` and
    /// reporting fatal errors to the console of `services`: after the
    /// window description files and the level, before
    /// [`Scripts::load_globals`]. A level interface already there gets its
    /// engine object in this state ([`Scripts::start_hud`]).
    pub fn register_hud(
        &mut self,
        hud: Rc<RefCell<Hud>>,
        services: Rc<RefCell<EngineServices>>,
        files: Rc<RefCell<WindowFiles>>,
        trees: Rc<dyn Trees>,
        aliases: PathAliases,
    ) -> Result<(), Error> {
        let windows = self.window_files_context(services, files, trees, aliases);
        let ctx = Context { hud, windows };
        register(self, &ctx)?;
        self.hud_state = Some(Registered { ctx });
        if let Some(li) = &mut self.hud()?.borrow_mut().level_interface {
            li.object = None;
        }
        self.start_hud()
    }

    fn hud(&self) -> Result<Rc<RefCell<Hud>>, Error> {
        (self.hud_state.as_ref())
            .map(|r| Rc::clone(&r.ctx.hud))
            .ok_or_else(|| api("the in-game interface isn't registered"))
    }

    /// The level's HUD was loaded ([`Hud::load`]): the engine object of its
    /// game interface made, which `get_hud()` returns while it stays (2).
    pub fn start_hud(&mut self) -> Result<(), Error> {
        let hud = self.hud()?;
        let id = match &hud.borrow().level_interface {
            Some(li) if li.object.is_none() => li.game_interface,
            _ => None,
        };
        let Some(id) = id else {
            return Ok(());
        };
        let object =
            (self.lua_mut()).new_engine_object("CUIGameCustom", |_| GameInterfacePart(id))?;
        if let Some(li) = &mut hud.borrow_mut().level_interface {
            li.object = Some(object);
        }
        Ok(())
    }

    /// The level's HUD is about to unload ([`Hud::unload`]): its game
    /// interface's engine object released (a value scripts keep then fails
    /// when used: ours).
    pub fn end_hud(&mut self) -> Result<(), Error> {
        let hud = self.hud()?;
        let object = (hud.borrow_mut().level_interface.as_mut()).and_then(|li| li.object.take());
        if let Some(object) = object {
            self.lua_mut().release_engine_object(object)?;
        }
        Ok(())
    }
}
