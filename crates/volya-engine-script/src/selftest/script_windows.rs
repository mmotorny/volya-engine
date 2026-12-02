// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/script-api-script-windows-base-events-and-keys.md on every
//! target, one check per section, over windows and scripts of our own.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::config::PathAliases;
use volya_engine_core::console::{Console, ConsoleFiles};
use volya_engine_formats::ltx;
use volya_engine_formats::text::font::UiFont;
use volya_engine_formats::ui::layout::Rect;

use super::ensure;
use super::loading::scripts_with;
use super::services::run;
use crate::hud::{Holder, Hud};
use crate::loader::{Prefix, Scripts};
use crate::script_windows::{KEY_BINDINGS, UI_EVENTS, dik_keys};
use crate::services::{EngineServices, GameType};
use crate::window_files::{WindowFiles, WindowId, WindowPart};
use crate::{ErrorKind, Value};

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("1 registered", registered),
    ("2.1 ui_events", ui_events),
    ("2.2 DIK_keys", dik),
    ("2.3 key_bindings", bindings),
    ("2.4 dik_to_bind", dik_to_bind),
    ("3.1 CUIWindow()", initial),
    ("3.1 who destroys it", held),
    ("3.2 rectangle", rectangle),
    ("3.3 shown and enabled", shown),
    ("3.4 children", children),
    ("3.5 name and font", name_and_font),
    ("3.6 post-process mode", post_process),
    ("3.7 updates", updates),
    ("3.7 keyboard", keyboard),
    ("3.7 mouse", mouse),
    ("3.7 messages", messages),
    ("4 dialog windows", dialogs),
    ("5.1 making one", making),
    ("5.2 Register", register),
    ("5.3 AddCallback", callbacks),
    ("5.4 Get…", lookups),
    ("5.5 Load", load),
    ("5.6 Update, OnKeyboard, Dispatch", overridable),
    ("5.7 methods the engine never calls", never_called),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("script windows {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// Script classes as the shipped interface scripts declare theirs: `log`
/// records what the engine called.
const SCRIPTS: &str = r#"
log = {}
local function note(text) table.insert(log, text) end
class "test_wnd" (CUIScriptWnd)
function test_wnd:__init() super() end
class "keys_wnd" (CUIScriptWnd)
function keys_wnd:__init(name, takes) super() self.name, self.takes = name, takes end
function keys_wnd:OnKeyboard(key, event)
  note(self.name .. " key " .. key .. " " .. event)
  if self.takes then return true end
  return CUIScriptWnd.OnKeyboard(self, key, event)
end
function keys_wnd:Update()
  note(self.name .. " update")
  CUIScriptWnd.Update(self)
end
function keys_wnd:Dispatch(command, value)
  note(self.name .. " dispatch " .. command .. " " .. value)
  return false
end
class "menu_wnd" (CUIScriptWnd)
function menu_wnd:__init() super() end
function menu_wnd:Show(f) note("script Show") end
class "failing_wnd" (CUIScriptWnd)
function failing_wnd:__init() super() end
function failing_wnd:Update() error("update failed", 0) end
class "plain_wnd" (CUIWindow)
function plain_wnd:__init() super() end
function plain_wnd:Update() note("plain update") end
function plain_wnd:OnKeyboard() note("plain key") return true end
class "list_item" (CUIListItemEx)
function list_item:__init() super() end
"#;

const TEST_XML: &[u8] = br#"<window>
  <static x="1" y="2" width="3" height="4"><window_name>st</window_name></static>
  <button x="1" y="2" width="3" height="4"><window_name>btn</window_name></button>
</window>
"#;

const FSGAME: &[u8] = b"$game_data$ = false| true | $fs_root$ | gamedata\\\r\n\
    $game_scripts$ = true | false| $game_data$ | scripts\\\r\n\
    $game_config$ = true | false| $game_data$ | config\\\r\n";

struct State {
    s: Scripts,
    services: Rc<RefCell<EngineServices>>,
    files: Rc<RefCell<WindowFiles>>,
}

/// A game script state with the services and the windows' names
/// registered and `_G` (holding [`SCRIPTS`]) loaded; the UI fonts created.
fn state() -> Result<State, String> {
    let (mut s, trees) = scripts_with(
        &[("_g.script", SCRIPTS)],
        &[("config/ui/test.xml", TEST_XML)],
        Prefix::Default,
    )?;
    let console = Console::new(ConsoleFiles {
        default_controls: Vec::new(),
        presets: Default::default(),
    });
    let system = ltx::parse(b"").map_err(|e| e.to_string())?;
    let services = Rc::new(RefCell::new(EngineServices::new(console, system)));
    let files = Rc::new(RefCell::new(WindowFiles {
        fonts_created: true,
        ..WindowFiles::default()
    }));
    let aliases = PathAliases::parse(FSGAME, "").map_err(|e| e.to_string())?;
    s.register_engine_services(Rc::clone(&services))
        .map_err(|e| e.message)?;
    s.register_window_files(
        Rc::clone(&services),
        Rc::clone(&files),
        trees.clone(),
        aliases.clone(),
    )
    .map_err(|e| e.message)?;
    // G4's holders, which `GetHolder` gives.
    let hud = Rc::new(RefCell::new(Hud::new()));
    s.register_hud(hud, Rc::clone(&services), Rc::clone(&files), trees, aliases)
        .map_err(|e| e.message)?;
    s.load_globals().map_err(|e| e.message)?;
    Ok(State { s, services, files })
}

impl State {
    /// Runs `code`; the windows of the objects it returns.
    fn windows(&mut self, code: &str) -> Result<Vec<WindowId>, String> {
        let results = self
            .s
            .exec("=windows", code.as_bytes())
            .map_err(|e| e.message)?;
        results
            .iter()
            .map(|v| match v {
                Value::Object(part) => self
                    .s
                    .window_of(*part)
                    .ok_or_else(|| format!("{v:?} is no window")),
                v => Err(format!("{v:?} is no window")),
            })
            .collect()
    }

    /// The global `log`, joined by `|`, emptied.
    fn log(&mut self) -> Result<String, String> {
        let r = self
            .s
            .exec(
                "=log",
                b"local t = table.concat(log, '|') for i = #log, 1, -1 do log[i] = nil end return t",
            )
            .map_err(|e| e.message)?;
        Ok(r.first().and_then(Value::as_str).unwrap_or("").to_owned())
    }

    /// The engine's frame at `ms`.
    fn frame(&self, ms: u64) {
        self.services.borrow_mut().device.frame(ms, 0.0, false);
    }
}

/// `code` must stop the state with a fatal error whose report includes
/// `rows`.
fn fatal_in(st: &mut State, code: &str, rows: &[&str]) -> Result<(), String> {
    let result =
        st.s.exec("=fatal", format!("pcall(function() {code} end)").as_bytes());
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("{code}: {result:?}, not fatal"),
    )?;
    let log = st.services.borrow().console.log().join("\n");
    for row in rows {
        ensure(log.contains(row), || {
            format!("{code}: no {row:?} in the log:\n{log}")
        })?;
    }
    Ok(())
}

fn fatal(code: &str, rows: &[&str]) -> Result<(), String> {
    fatal_in(&mut state()?, code, rows)
}

/// Section 1: the classes, their members and what the listing has that
/// the game lacks.
pub fn registered() -> Result<(), String> {
    let mut st = state()?;
    run(
        &mut st.s,
        "1",
        r##"
local class_mt = getmetatable(CUIWindow)
for _, c in ipairs({"CUIWindow", "CUIDialogWnd", "CUIScriptWnd", "CUIListItemEx", "ui_events",
    "DIK_keys", "key_bindings"}) do
  eq(getmetatable(_G[c]) == class_mt, true, c .. " is a class")
end
eq(type(dik_to_bind), "function", "dik_to_bind")
local w = CUIWindow()
for _, m in ipairs({"Init", "SetWndRect", "SetWndPos", "SetWndSize", "SetWidth", "SetHeight",
    "GetWidth", "GetHeight", "Show", "Enable", "IsShown", "IsEnabled", "AttachChild",
    "DetachChild", "SetAutoDelete", "IsAutoDelete", "SetWindowName", "SetFont", "WindowName",
    "GetFont", "SetPPMode", "ResetPPMode"}) do
  eq(type(w[m]), "function", "CUIWindow:" .. m)
end
local s = test_wnd()
for _, m in ipairs({"GetHolder", "SetHolder", "Register", "AddCallback", "GetButton",
    "GetCheckButton", "GetRadioButton", "GetStatic", "GetEditBox", "GetDialogWnd",
    "GetMessageBox", "GetPropertiesBox", "GetFrameWindow", "GetFrameLineWnd", "GetProgressBar",
    "GetTabControl", "GetListWnd", "Load", "Update", "OnKeyboard", "Dispatch", "Show"}) do
  eq(type(s[m]), "function", "CUIScriptWnd:" .. m)
end
eq(s.GetListWndEx, nil, "GetListWndEx")
eq(key_bindings.kEXT_1, nil, "kEXT_1")
eq(key_bindings.kEXT_2, nil, "kEXT_2")
eq(ui_events.SCROLLBOX_STOP, nil, "SCROLLBOX_STOP")
eq(pcall(CUIDialogWnd), false, "CUIDialogWnd has no constructor")
eq(pcall(CUIScriptWnd), false, "CUIScriptWnd only through a script class")
eq(type(list_item()), "userdata", "a script class on CUIListItemEx")
"##,
    )
}

/// Section 2.1.
pub fn ui_events() -> Result<(), String> {
    let mut st = state()?;
    let all = UI_EVENTS
        .iter()
        .map(|(n, v)| format!("{{{n:?}, {v}}}"))
        .collect::<Vec<_>>()
        .join(", ");
    run(
        &mut st.s,
        "2.1",
        &format!(
            r##"
for _, e in ipairs({{{all}}}) do eq(ui_events[e[1]], e[2], e[1]) end
eq(ui_events.BUTTON_CLICKED, 16, "BUTTON_CLICKED")
eq(ui_events.LIST_ITEM_CLICKED, 32, "LIST_ITEM_CLICKED")
eq(ui_events.SCROLLBAR_VSCROLL, 28, "SCROLLBAR_VSCROLL")
eq(ui_events.SCROLLBAR_HSCROLL, 29, "SCROLLBAR_HSCROLL")
eq(ui_events.EDIT_TEXT_CHANGED, 73, "EDIT_TEXT_CHANGED")
eq(ui_events.EDIT_TEXT_COMMIT, 74, "EDIT_TEXT_COMMIT")
eq(ui_events.INVENTORY_DETACH_GRENADE_LAUNCHER_ADDON, 66, "the last")
-- Registered with a trailing space.
eq(ui_events.DRAG_DROP_ITEM_DROP, nil, "DRAG_DROP_ITEM_DROP")
eq(ui_events["DRAG_DROP_ITEM_DROP "], 23, "DRAG_DROP_ITEM_DROP with a space")
eq(ui_events["WINDOW_MOUSE_CAPTURE_LOST "], 12, "WINDOW_MOUSE_CAPTURE_LOST with a space")
eq(ui_events["INVENTORY_TO_BELT_ACTION "], 57, "INVENTORY_TO_BELT_ACTION with a space")
eq(ui_events["INVENTORY_ATTACH_ADDON "], 60, "INVENTORY_ATTACH_ADDON with a space")
"##
        ),
    )?;
    let spaced = UI_EVENTS.iter().filter(|(n, _)| n.ends_with(' ')).count();
    ensure(spaced == 4, || format!("{spaced} names with a space"))
}

/// Section 2.2.
pub fn dik() -> Result<(), String> {
    let keys = dik_keys();
    ensure(keys.len() == 124, || format!("{} DIK_keys", keys.len()))?;
    let mut st = state()?;
    let all = keys
        .iter()
        .map(|(n, v)| format!("{{{n:?}, {v}}}"))
        .collect::<Vec<_>>()
        .join(", ");
    run(
        &mut st.s,
        "2.2",
        &format!(
            r##"
for _, k in ipairs({{{all}}}) do eq(DIK_keys[k[1]], k[2], k[1]) end
eq(DIK_keys.DIK_ESCAPE, 1, "DIK_ESCAPE")
eq(DIK_keys.DIK_RETURN, 28, "DIK_RETURN")
eq(DIK_keys.DIK_NUMPADENTER, 156, "DIK_NUMPADENTER")
eq(DIK_keys.DIK_Q, 16, "DIK_Q")
eq(DIK_keys.DIK_0, 11, "DIK_0")
eq(DIK_keys.MOUSE_1, 337, "MOUSE_1")
eq(DIK_keys.MOUSE_2, 338, "MOUSE_2")
eq(DIK_keys.MOUSE_3, 339, "MOUSE_3")
"##
        ),
    )
}

/// Section 2.3.
pub fn bindings() -> Result<(), String> {
    let mut st = state()?;
    ensure(KEY_BINDINGS.len() == 44, || "44 constants".into())?;
    run(
        &mut st.s,
        "2.3",
        r##"
local want = {kLEFT = 0, kRIGHT = 1, kUP = 2, kDOWN = 3, kJUMP = 4, kCROUCH = 5,
  kCROUCH_TOGGLE = 6, kACCEL = 7, kFWD = 9, kBACK = 10, kL_STRAFE = 11, kR_STRAFE = 12,
  kL_LOOKOUT = 13, kR_LOOKOUT = 14, kCAM_1 = 16, kCAM_2 = 17, kCAM_3 = 18, kCAM_4 = 19,
  kCAM_ZOOM_IN = 20, kCAM_ZOOM_OUT = 21, kTORCH = 22, kNIGHT_VISION = 23, kWPN_1 = 24,
  kWPN_2 = 25, kWPN_3 = 26, kWPN_4 = 27, kWPN_5 = 28, kWPN_6 = 29, kWPN_NEXT = 31,
  kWPN_FIRE = 32, kWPN_ZOOM = 33, kWPN_RELOAD = 36, kWPN_FUNC = 37, kDROP = 41, kUSE = 42,
  kSCORES = 43, kCHAT = 44, kSCREENSHOT = 46, kQUIT = 47, kCONSOLE = 48, kINVENTORY = 49,
  kBUY = 50, kSKIN = 51, kTEAM = 52}
local n = 0
for name, value in pairs(want) do eq(key_bindings[name], value, name) n = n + 1 end
eq(n, 44, "constants")
"##,
    )
}

/// Section 2.4: the first action of the current game's kind bound to the
/// key, 78 for none, read at each call.
pub fn dik_to_bind() -> Result<(), String> {
    let mut st = state()?;
    {
        let mut services = st.services.borrow_mut();
        let console = &mut services.console;
        console.exec("bind forward kW");
        console.exec("bind_sec quit kESCAPE");
        // A multiplayer and a single-player action share a key.
        console.exec("bind skin_menu kO");
        console.exec("bind active_jobs kO");
        console.exec("bind turn_engine kU");
    }
    run(
        &mut st.s,
        "2.4",
        r##"
eq(dik_to_bind(DIK_keys.DIK_W), key_bindings.kFWD, "the action")
eq(dik_to_bind(DIK_keys.DIK_ESCAPE), key_bindings.kQUIT, "a secondary slot")
eq(dik_to_bind(DIK_keys.DIK_Z), 78, "no action")
eq(dik_to_bind(DIK_keys.DIK_O), 53, "the single-player action in single player")
eq(dik_to_bind(DIK_keys.DIK_U), 15, "a single-player action")
eq(dik_to_bind(DIK_keys.MOUSE_1), 78, "a mouse button without an action")
eq(dik_to_bind(9999), 78, "no such key")
eq(dik_to_bind(DIK_keys.DIK_W + 0.9), key_bindings.kFWD, "truncated toward zero")
"##,
    )?;
    st.services.borrow_mut().console.exec("bind back kW");
    st.services.borrow_mut().game_type = GameType::Deathmatch;
    run(
        &mut st.s,
        "2.4 again",
        r##"
eq(dik_to_bind(DIK_keys.DIK_W), key_bindings.kBACK, "the bindings read again")
eq(dik_to_bind(DIK_keys.DIK_O), key_bindings.kSKIN, "the first action in multiplayer")
eq(dik_to_bind(DIK_keys.DIK_U), 78, "a single-player action in multiplayer")
"##,
    )
}

/// Section 3.1.
pub fn initial() -> Result<(), String> {
    let mut st = state()?;
    run(
        &mut st.s,
        "3.1",
        r##"
local w = CUIWindow()
eq(w:GetWidth(), 0, "width")
eq(w:GetHeight(), 0, "height")
eq(w:IsShown(), true, "shown")
eq(w:IsEnabled(), true, "enabled")
eq(w:IsAutoDelete(), false, "not owned")
eq(w:WindowName(), nil, "no name")
eq(w:GetFont(), nil, "no font")
"##,
    )?;
    let ids = st.windows("return CUIWindow()")?;
    let files = st.files.borrow();
    let w = &files.windows[ids[0]];
    ensure(
        w.rect == Rect::default()
            && w.parent.is_none()
            && w.children.is_empty()
            && w.message_target.is_none()
            && !w.post_process,
        || format!("{w:?}"),
    )
}

/// Section 3.1, who destroys a window: collecting the script object of a
/// window the scripts hold destroys it; `AttachChild` takes only such a
/// window and lets it go, keeping a script window's object.
pub fn held() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
parent = CUIWindow()
local loose, plain, kept, dropped = CUIWindow(), plain_wnd(), test_wnd(), test_wnd()
local loose_child, kept_child = CUIWindow(), CUIWindow()
loose_child:SetAutoDelete(true)
loose:AttachChild(loose_child)
kept:AttachChild(kept_child)
parent:AttachChild(plain)
parent:AttachChild(kept)
-- The last script object constructed stays referenced by `super`.
last = plain_wnd()
return loose, plain, kept, loose_child, kept_child, dropped
"##,
    )?;
    let [loose, plain, kept, loose_child, kept_child, dropped] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    {
        let files = st.files.borrow();
        ensure(files.windows[loose].held, || {
            "a script's window is held".into()
        })?;
        ensure(!files.windows[kept].held, || "attached: let go".into())?;
    }
    st.exec_ok("collectgarbage() collectgarbage()")?;
    st.s.update_window(kept).map_err(|e| e.message)?;
    {
        let files = st.files.borrow();
        ensure(files.windows[loose].destroyed, || {
            "a held window is destroyed when collected".into()
        })?;
        ensure(files.windows[loose_child].destroyed, || {
            "with its owned children".into()
        })?;
        ensure(files.windows[dropped].destroyed, || {
            "a held script window is destroyed when collected".into()
        })?;
        for (id, what) in [
            (plain, "plain"),
            (kept, "kept"),
            (kept_child, "kept's child"),
        ] {
            ensure(!files.windows[id].destroyed, || {
                format!("{what}: a window let go is not destroyed")
            })?;
        }
    }
    // The script window's own object is kept.
    let part = st.files.borrow().windows[kept].script;
    let alive = part.and_then(|p| st.s.with_part(p, |_: &mut WindowPart| ()));
    ensure(alive.is_some(), || {
        "the script window's object is kept".into()
    })?;
    run(
        &mut st.s,
        "3.1",
        r##"
local p, c = CUIWindow(), CUIWindow()
raises(function() p:AttachChild(nil) end, "no form", "nil")
p:AttachChild(c)
raises(function() p:AttachChild(c) end, "no form", "already taken away")
raises(function() CUIWindow():AttachChild(c) end, "no form", "taken away, to another")
p:DetachChild(c)
raises(function() p:AttachChild(c) end, "no form", "detached: still taken away")
local s = test_wnd()
local xml = CScriptXmlInit()
xml:ParseFile("test.xml")
xml:InitButton("button", s)
raises(function() p:AttachChild(s:GetButton("btn")) end, "no form", "an engine window")
"##,
    )
}

/// Section 3.2.
pub fn rectangle() -> Result<(), String> {
    let mut st = state()?;
    run(
        &mut st.s,
        "3.2",
        r##"
local w = CUIWindow()
w:SetWndRect(1, 2, 3, 4)
eq(w:GetWidth(), 3, "SetWndRect width")
eq(w:GetHeight(), 4, "SetWndRect height")
local r = Frect()
r:set(10, 20, 15.5, 30)
w:Init(r)
eq(w:GetWidth(), 5.5, "Init(rect) width")
eq(w:GetHeight(), 10, "Init(rect) height")
w:Init(5, 6, 7, 8)
eq(w:GetWidth(), 7, "Init width")
w:SetWndRect(r)
eq(w:GetHeight(), 10, "SetWndRect(rect) height")
w:SetWndPos(100, 200)
w:SetWidth(0.1)
eq(w:GetWidth(), 0.10000000149011612, "SetWidth in f32")
w:SetHeight(9)
eq(w:GetHeight(), 9, "SetHeight")
raises(function() w:SetWndRect(1, 2) end, "no form", "two numbers")
global_window = w
"##,
    )?;
    let ids = st.windows("return global_window")?;
    let rect = st.files.borrow().windows[ids[0]].rect;
    ensure(rect == Rect::new(100.0, 200.0, 0.1, 9.0), || {
        format!("{rect:?}")
    })?;
    fatal("CUIWindow():SetWndSize(0, 2)", &["SetWndSize"])?;
    fatal("CUIWindow():SetWndSize(1, 2)", &["SetWndSize"])
}

/// Section 3.3.
pub fn shown() -> Result<(), String> {
    let mut st = state()?;
    run(
        &mut st.s,
        "3.3",
        r##"
local w = CUIWindow()
w:Show(false)
eq(w:IsShown(), false, "hidden")
eq(w:IsEnabled(), false, "Show disables")
w:Enable(true)
eq(w:IsShown(), false, "Enable doesn't show")
eq(w:IsEnabled(), true, "enabled")
w:Show(true)
w:Enable(false)
eq(w:IsShown(), true, "shown")
eq(w:IsEnabled(), false, "disabled")
"##,
    )
}

/// Section 3.4.
pub fn children() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
parent, a, b, owned, grandchild = CUIWindow(), CUIWindow(), CUIWindow(), CUIWindow(), CUIWindow()
parent:AttachChild(a)
parent:AttachChild(b)
owned:SetAutoDelete(true)
grandchild:SetAutoDelete(true)
owned:AttachChild(grandchild)
parent:AttachChild(owned)
return parent, a, b, owned, grandchild
"##,
    )?;
    let [parent, a, b, owned, _] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    {
        let files = st.files.borrow();
        let p = &files.windows[parent];
        ensure(p.children == [a, b, owned], || format!("{:?}", p.children))?;
        ensure(files.windows[a].parent == Some(parent), || {
            "a's parent".into()
        })?;
    }
    st.files.borrow_mut().windows[parent].mouse_capture = Some(a);
    run(
        &mut st.s,
        "3.4",
        r##"
parent:DetachChild(nil)
parent:DetachChild(a)
eq(a:IsShown(), true, "a window not owned stays")
parent:DetachChild(owned)
raises(function() owned:IsShown() end, "destroyed", "an owned window is destroyed")
raises(function() grandchild:IsShown() end, "destroyed", "with its owned children")
local loose = CUIWindow()
loose:SetAutoDelete(true)
parent:DetachChild(loose)
raises(function() loose:IsShown() end, "destroyed", "an owned window not a child")
"##,
    )?;
    {
        let files = st.files.borrow();
        let p = &files.windows[parent];
        ensure(p.children == [b], || format!("{:?}", p.children))?;
        ensure(p.mouse_capture.is_none(), || "the capture released".into())?;
        ensure(files.windows[a].parent.is_none(), || "a's parent".into())?;
    }
    // A window attached twice or to two parents is taken away after the
    // first (3.1), so scripts can't reach those assertions.
    fatal(
        "local p, q, c = CUIWindow(), CUIWindow(), CUIWindow() p:AttachChild(c) q:DetachChild(c)",
        &["child of another window"],
    )
}

/// Section 3.5.
pub fn name_and_font() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
parent, child = CUIWindow(), CUIWindow()
parent:AttachChild(child)
return parent, child
"##,
    )?;
    run(
        &mut st.s,
        "3.5",
        r##"
child:SetWindowName("имя")
eq(child:WindowName(), "имя", "the name")
eq(child:GetFont(), nil, "no font up the parents")
parent:SetFont(GetFontSmall())
eq(type(child:GetFont()), "userdata", "the parent's font")
raises(function() child:SetFont(nil) end, "no form", "not a font")
"##,
    )?;
    let files = st.files.borrow();
    ensure(files.windows[ids[0]].font == Some(UiFont::Small), || {
        "the parent's font".into()
    })?;
    ensure(files.windows[ids[1]].font.is_none(), || {
        "the child's".into()
    })
}

/// Section 3.6.
pub fn post_process() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
a, b = CUIWindow(), CUIWindow()
a:SetPPMode()
b:SetPPMode()
a:SetPPMode()
return a, b
"##,
    )?;
    let list = st.files.borrow().post_process.clone();
    ensure(list == [ids[1], ids[0]], || format!("{list:?}"))?;
    run(
        &mut st.s,
        "3.6",
        r##"
eq(a:IsShown(), false, "hidden")
eq(a:IsEnabled(), false, "disabled")
a:ResetPPMode()
eq(a:IsShown(), false, "ResetPPMode doesn't show")
a:ResetPPMode()
local p = CUIWindow()
b:SetAutoDelete(true)
p:AttachChild(b)
p:DetachChild(b)
"##,
    )?;
    let list = st.files.borrow().post_process.clone();
    ensure(list.is_empty(), || format!("{list:?}"))
}

/// Section 3.7: updates go to shown children in attach order; "cursor
/// over" is noted while the cursor is shown.
pub fn updates() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
root, one, two, hidden, plain = CUIWindow(), keys_wnd("one"), keys_wnd("two"), keys_wnd("hidden"), plain_wnd()
for _, w in ipairs({one, two, plain}) do w:Show(true) end
root:SetWndRect(100, 100, 200, 200)
one:SetWndRect(10, 10, 50, 50)
for _, w in ipairs({one, two, hidden, plain}) do root:AttachChild(w) end
return root, one, two
"##,
    )?;
    let [root, one, two] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    st.frame(5000);
    {
        let mut files = st.files.borrow_mut();
        files.cursor = [115.0, 115.0];
        files.cursor_shown = true;
    }
    st.s.update_window(root).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "one update|two update", || log.clone())?;
    {
        let files = st.files.borrow();
        ensure(files.windows[one].cursor_over == Some(5000), || {
            "cursor over one".into()
        })?;
        ensure(files.windows[two].cursor_over.is_none(), || {
            "no cursor over two".into()
        })?;
    }
    // Over since it began; gone when the cursor leaves or hides.
    st.frame(6000);
    st.s.update_window(root).map_err(|e| e.message)?;
    ensure(
        st.files.borrow().windows[one].cursor_over == Some(5000),
        || "cursor over kept".into(),
    )?;
    st.files.borrow_mut().cursor = [0.0, 0.0];
    st.s.update_window(root).map_err(|e| e.message)?;
    ensure(st.files.borrow().windows[one].cursor_over.is_none(), || {
        "cursor left".into()
    })?;
    // The right and bottom edges are inside ("inside a rectangle").
    st.files.borrow_mut().cursor = [160.0, 160.0];
    st.s.update_window(root).map_err(|e| e.message)?;
    ensure(st.files.borrow().windows[one].cursor_over.is_some(), || {
        "the right and bottom edges".into()
    })?;
    st.files.borrow_mut().cursor = [160.0, 160.01];
    st.s.update_window(root).map_err(|e| e.message)?;
    ensure(st.files.borrow().windows[one].cursor_over.is_none(), || {
        "below the bottom edge".into()
    })?;
    st.log().map(drop)
}

/// Section 3.7: keys go to the capturing child, then to the enabled
/// children, the last attached first, until one takes it.
pub fn keyboard() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
root, first, taker, last, off = CUIWindow(), keys_wnd("first"), keys_wnd("taker", true), keys_wnd("last"), keys_wnd("off")
for _, w in ipairs({first, taker, last}) do w:Show(true) end
for _, w in ipairs({first, taker, off, last}) do root:AttachChild(w) end
return root, first
"##,
    )?;
    let [root, first] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    let taken = st.s.offer_window_key(root, 30, 10).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(taken && log == "last key 30 10|taker key 30 10", || {
        format!("{taken} {log}")
    })?;
    st.files.borrow_mut().windows[root].keyboard_capture = Some(first);
    let taken = st.s.offer_window_key(root, 31, 11).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(
        taken && log == "first key 31 11|last key 31 11|taker key 31 11",
        || format!("{taken} {log}"),
    )?;
    // A base window takes nothing.
    let ids = st.windows("return CUIWindow()")?;
    let taken =
        st.s.offer_window_key(ids[0], 1, 10)
            .map_err(|e| e.message)?;
    ensure(!taken, || "a base window took a key".into())
}

/// Section 3.7: mouse actions, double clicks and the children under the
/// cursor.
pub fn mouse() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
handler = test_wnd()
handler:AddCallback("root", ui_events.WINDOW_LBUTTON_DB_CLICK, function() table.insert(log, "root double") end)
handler:AddCallback("child", ui_events.WINDOW_LBUTTON_DB_CLICK, function() table.insert(log, "child double") end)
root, child, other = CUIWindow(), CUIWindow(), CUIWindow()
handler:Register(root, "root")
handler:Register(child, "child")
root:SetWndRect(100, 100, 200, 200)
child:SetWndRect(10, 10, 50, 50)
other:SetWndRect(150, 150, 10, 10)
root:AttachChild(child)
root:AttachChild(other)
return root, child, other
"##,
    )?;
    let [root, child, other] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    // Outside a window without a parent: not taken, no press noted.
    st.frame(1000);
    let taken =
        st.s.window_mouse(root, [10.0, 10.0], 0)
            .map_err(|e| e.message)?;
    ensure(!taken, || "outside".into())?;
    ensure(
        st.files.borrow().windows[root].left_press == Some(1000),
        || "the press is noted first".into(),
    )?;
    st.files.borrow_mut().windows[root].left_press = None;
    // The press reaches the child under the cursor, relative to it.
    st.s.window_mouse(root, [115.0, 115.0], 0)
        .map_err(|e| e.message)?;
    st.frame(1100);
    let taken =
        st.s.window_mouse(root, [115.0, 115.0], 0)
            .map_err(|e| e.message)?;
    // The root's second press became a double click; the child got 9.
    let log = st.log()?;
    ensure(!taken && log == "root double|child double", || {
        format!("{taken} {log}")
    })?;
    {
        let files = st.files.borrow();
        ensure(files.windows[child].left_press == Some(1000), || {
            "a double click isn't a left press".into()
        })?;
        ensure(files.windows[other].left_press.is_none(), || {
            "not under the cursor".into()
        })?;
    }
    // One double click a frame.
    st.s.window_mouse(root, [115.0, 115.0], 0)
        .map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log.is_empty(), || format!("a second double click: {log}"))?;
    // 250 ms later: a press.
    st.frame(1350);
    st.s.window_mouse(root, [115.0, 115.0], 0)
        .map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log.is_empty(), || format!("250 ms: {log}"))?;
    // A child not under the cursor with "cursor over" still gets it; a
    // disabled one doesn't.
    st.files.borrow_mut().windows[other].cursor_over = Some(0);
    st.s.window_mouse(root, [115.0, 115.0], 1)
        .map_err(|e| e.message)?;
    // The mouse capture gets the action alone, and it is taken.
    st.files.borrow_mut().windows[root].mouse_capture = Some(other);
    let taken =
        st.s.window_mouse(root, [115.0, 115.0], 6)
            .map_err(|e| e.message)?;
    ensure(taken, || "the capture takes it".into())?;
    // A press on the right and bottom edges of the root and the child
    // reaches the child.
    st.frame(5000);
    {
        let mut files = st.files.borrow_mut();
        files.windows[root].mouse_capture = None;
        files.windows[child].left_press = None;
    }
    st.files.borrow_mut().windows[root].rect = Rect::new(100.0, 100.0, 60.0, 60.0);
    st.s.window_mouse(root, [160.0, 160.0], 0)
        .map_err(|e| e.message)?;
    ensure(
        st.files.borrow().windows[child].left_press == Some(5000),
        || "the root's and the child's edges".into(),
    )?;
    Ok(())
}

/// Section 3.7: a window's message target and messages passed down.
pub fn messages() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
top = test_wnd()
top:Show(true)
inner = test_wnd()
inner:Show(true)
frame, button, deep = CUIWindow(), CUIWindow(), CUIWindow()
button:SetWindowName("b")
deep:SetWindowName("d")
top:AttachChild(button)
top:AttachChild(frame)
frame:AttachChild(deep)
frame:AttachChild(inner)
inner:AddCallback("d", 16, function() table.insert(log, "inner got d") end)
top:AddCallback("b", 16, function() table.insert(log, "top got b") end)
top:AddCallback("d", 16, function() table.insert(log, "top got d") end)
return button, deep
"##,
    )?;
    let [button, deep] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    st.s.send_window_message(button, 16)
        .map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "top got b", || format!("to the parent: {log}"))?;
    // To the frame, which passes it to its enabled children only.
    st.s.send_window_message(deep, 16).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "inner got d", || format!("passed down: {log}"))?;
    st.exec_ok("inner:Enable(false)")?;
    st.s.send_window_message(deep, 16).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log.is_empty(), || format!("to a disabled child: {log}"))?;
    st.exec_ok("top:Register(deep)")?;
    st.s.send_window_message(deep, 16).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "top got d", || format!("registered: {log}"))?;
    // A window without a parent or target sends to no one.
    st.exec_ok("frame:DetachChild(deep)")?;
    st.s.send_window_message(button, 99)
        .map_err(|e| e.message)?;
    Ok(())
}

impl State {
    fn exec_ok(&mut self, code: &str) -> Result<(), String> {
        self.s
            .exec("=code", code.as_bytes())
            .map(drop)
            .map_err(|e| e.message)
    }
}

/// Section 4: a dialog's holder, and the keys and mouse its holder gives.
pub fn dialogs() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
dialog = keys_wnd("dialog")
plain = test_wnd()
inner = keys_wnd("inner")
inner:Show(true)
plain:AttachChild(inner)
return dialog, plain
"##,
    )?;
    let [dialog, plain] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    // 1: not enabled.
    let taken = st.s.dialog_key(dialog, 30, true).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(!taken && log.is_empty(), || format!("disabled: {log}"))?;
    st.exec_ok("dialog:Enable(true) plain:Enable(true)")?;
    // 4: OnKeyboard with WINDOW_KEY_PRESSED, then a release.
    st.s.dialog_key(dialog, 30, true).map_err(|e| e.message)?;
    st.s.dialog_key(dialog, 30, false).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "dialog key 30 10|dialog key 30 11", || log.clone())?;
    // The default OnKeyboard: the children.
    let taken = st.s.dialog_key(plain, 31, true).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(!taken && log == "inner key 31 10", || {
        format!("{taken} {log}")
    })?;
    // 3: a mouse key is first a mouse action at the cursor.
    {
        let mut files = st.files.borrow_mut();
        files.cursor = [5.0, 5.0];
        files.windows[dialog].rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        files.windows[dialog].left_press = None;
    }
    st.frame(100);
    st.s.dialog_key(dialog, 337, true).map_err(|e| e.message)?;
    ensure(
        st.files.borrow().windows[dialog].left_press == Some(100),
        || "the left press".into(),
    )?;
    let log = st.log()?;
    ensure(log == "dialog key 337 10", || log.clone())?;
    // 2: paused.
    st.services.borrow_mut().pause.device(true);
    let taken = st.s.dialog_key(dialog, 30, true).map_err(|e| e.message)?;
    let moved =
        st.s.dialog_mouse_move(dialog, [1.0, 1.0])
            .map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(!taken && !moved && log.is_empty(), || {
        format!("paused: {log}")
    })?;
    st.services.borrow_mut().pause.device(false);
    // Movements and wheel turns are taken; the cursor moves while shown.
    let moved =
        st.s.dialog_mouse_move(dialog, [2.0, 3.0])
            .map_err(|e| e.message)?;
    ensure(moved && st.files.borrow().cursor == [5.0, 5.0], || {
        "a hidden cursor doesn't move".into()
    })?;
    st.files.borrow_mut().cursor_shown = true;
    st.s.dialog_mouse_move(dialog, [2.0, 3.0])
        .map_err(|e| e.message)?;
    ensure(st.files.borrow().cursor == [2.0, 3.0], || "moved".into())?;
    let turned = st.s.dialog_wheel(dialog, 0.5).map_err(|e| e.message)?;
    ensure(turned, || "a wheel turn".into())?;
    run(
        &mut st.s,
        "4.1",
        r##"
eq(dialog:GetHolder(), nil, "no holder")
raises(function() dialog:SetHolder(CUIWindow()) end, "no form", "not a holder")
"##,
    )?;
    st.files.borrow_mut().windows[dialog].holder = Some(Holder::LevelInterface);
    run(
        &mut st.s,
        "4.1 holder",
        r##"
local holder = dialog:GetHolder()
eq(type(holder), "userdata", "the holder")
eq(type(holder.start_stop_menu), "function", "a CDialogHolder")
plain:SetHolder(holder)
"##,
    )?;
    let h = st.files.borrow().windows[plain].holder;
    ensure(h == Some(Holder::LevelInterface), || format!("{h:?}"))
}

/// Section 5.1: hidden and disabled, nothing more.
pub fn making() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows("return test_wnd()")?;
    let files = st.files.borrow();
    let w = &files.windows[ids[0]];
    ensure(
        !w.shown
            && !w.enabled
            && w.rect == Rect::default()
            && w.name.is_none()
            && w.dialog.is_some()
            && w.holder.is_none(),
        || format!("{w:?}"),
    )
}

/// Section 5.2.
pub fn register() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
s, box = test_wnd(), CUIWindow()
s:Register(box, "msg_box")
return s, box
"##,
    )?;
    let files = st.files.borrow();
    let b = &files.windows[ids[1]];
    ensure(
        b.name.as_deref() == Some("msg_box")
            && b.message_target == Some(ids[0])
            && b.parent.is_none()
            && files.windows[ids[0]].children.is_empty(),
        || format!("{b:?}"),
    )
}

/// Section 5.3: the first entry for the sender's name and event, called
/// with its object or none; the message goes no further.
pub fn callbacks() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
s = test_wnd()
s:Show(true)
btn, quiet, child, unnamed, empty = CUIWindow(), CUIWindow(), test_wnd(), CUIWindow(), CUIWindow()
btn:SetWindowName("btn")
quiet:SetWindowName("quiet")
empty:SetWindowName("")
child:Show(true)
s:AttachChild(btn)
s:AttachChild(quiet)
s:AttachChild(child)
s:AttachChild(unnamed)
s:AttachChild(empty)
s:AddCallback("", 16, function() table.insert(log, "empty name") end)
s:AddCallback("btn", 18.9, function() table.insert(log, "eighteen") end)
s:AddCallback("btn", -0.9, function() table.insert(log, "zero") end)
local o = {}
s:AddCallback("btn", ui_events.BUTTON_CLICKED, function(...)
  table.insert(log, "object " .. select("#", ...) .. " " .. tostring(rawequal(..., o)))
end, o)
s:AddCallback("btn", ui_events.BUTTON_CLICKED, function() table.insert(log, "second") end)
s:AddCallback("btn", 65536 + 17, function(...) table.insert(log, "none " .. select("#", ...)) end)
s:AddCallback("quiet", 16, nil)
child:AddCallback("quiet", 16, function() table.insert(log, "child") end)
s:AddCallback("btn", 20, function() error("callback failed", 0) end)
return btn, quiet, unnamed, empty
"##,
    )?;
    let [btn, quiet, unnamed, empty] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    st.s.send_window_message(btn, 16).map_err(|e| e.message)?;
    st.s.send_window_message(btn, 17).map_err(|e| e.message)?;
    st.s.send_window_message(quiet, 16).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "object 1 true|none 0", || log.clone())?;
    // An unnamed sender matches no entry, `""` only the empty name; events
    // are truncated toward zero.
    st.s.send_window_message(unnamed, 16)
        .map_err(|e| e.message)?;
    st.s.send_window_message(empty, 16).map_err(|e| e.message)?;
    st.s.send_window_message(btn, 18).map_err(|e| e.message)?;
    st.s.send_window_message(btn, 0).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "empty name|eighteen|zero", || log.clone())?;
    run(
        &mut st.s,
        "5.3",
        r##"
raises(function() s:AddCallback("btn", 16) end, "no form", "two arguments")
raises(function() s:AddCallback(1, 16, print) end, "no form", "a number name")
raises(function() CUIScriptWnd.AddCallback(CUIWindow(), "a", 16, print) end, "no form",
  "not a script window")
"##,
    )?;
    let result = st.s.send_window_message(btn, 20);
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal && e.message == "LUA error: callback failed"),
        || format!("{result:?}"),
    )?;
    let log = st.services.borrow().console.log().join("\n");
    ensure(log.contains("callback failed"), || log.clone())
}

/// Section 5.4: depth first from the script window, the first window
/// found of the method's class.
pub fn lookups() -> Result<(), String> {
    let mut st = state()?;
    run(
        &mut st.s,
        "5.4",
        r##"
local s = test_wnd()
s:SetWindowName("self")
local xml = CScriptXmlInit()
xml:ParseFile("test.xml")
local frame = CUIWindow()
s:AttachChild(frame)
local st = xml:InitStatic("static", frame)
local twin = CUIWindow()
twin:SetWindowName("st")
s:AttachChild(twin)
local btn = xml:InitButton("button", s)
eq(type(s:GetStatic("st")), "userdata", "the static, depth first")
eq(s:GetStatic("st"):WindowName(), "st", "its name")
eq(s:GetStatic("st"):GetWidth(), 3, "the reader's window")
eq(s:GetButton("st"), nil, "the first found is not a button")
eq(type(s:GetButton("btn")), "userdata", "the button")
eq(s:GetStatic("btn"), nil, "of another class")
eq(s:GetStatic("none"), nil, "no such name")
eq(s:GetRadioButton("btn"), nil, "no radio button")
eq(rawequal(s:GetDialogWnd("self"), s), true, "the script window itself")
eq(s:GetDialogWnd("st"), nil, "not a dialog")
eq(s:GetListWnd("self"), nil, "a dialog isn't a list")
"##,
    )
}

/// Section 5.5.
pub fn load() -> Result<(), String> {
    let mut st = state()?;
    run(
        &mut st.s,
        "5.5",
        r#"eq(test_wnd():Load("anything"), true, "Load")"#,
    )
}

/// Section 5.6: the engine calls the overrides, or the engine's own
/// behaviours; scripts reach the same.
pub fn overridable() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
plain, keys = test_wnd(), keys_wnd("keys")
return plain, keys
"##,
    )?;
    let [plain, keys] = ids[..] else {
        return Err(format!("{ids:?}"));
    };
    let r = st.s.dispatch_window(plain, 2, 1).map_err(|e| e.message)?;
    ensure(r, || "the default Dispatch gives true".into())?;
    let r = st.s.dispatch_window(keys, 2, 1).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(!r && log == "keys dispatch 2 1", || format!("{r} {log}"))?;
    st.s.update_window(keys).map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(log == "keys update", || log.clone())?;
    run(
        &mut st.s,
        "5.6",
        r##"
eq(plain:Dispatch(1, 2), true, "Dispatch from a script")
eq(keys:Dispatch(3, 4), false, "the override from a script")
eq(plain:OnKeyboard(1, 10), false, "OnKeyboard from a script")
plain:Update()
local d, child = test_wnd(), keys_wnd("child")
d:Enable(true)
child:Show(true)
d:AttachChild(child)
d:OnKeyboard(30.9, " 10 ")
d:OnKeyboard(-2.9, 11.5)
raises(function() d:OnKeyboard("30", 10) end, "no form", "a text key")
raises(function() d:OnKeyboard(30, "ten") end, "no form", "a text that is no number")
"##,
    )?;
    let log = st.log()?;
    ensure(
        log == "keys dispatch 3 4|child key 30 10|child key -2 11",
        || log.clone(),
    )?;
    // An error in an override ends the game.
    let ids = st.windows("failing = failing_wnd() return failing")?;
    let result = st.s.update_window(ids[0]);
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal && e.message == "LUA error: update failed"),
        || format!("{result:?}"),
    )?;
    let log = st.services.borrow().console.log().join("\n");
    ensure(log.contains("update failed"), || log.clone())
}

/// Section 5.7: the engine's `Show` and the windows of script classes on
/// `CUIWindow` reach no override.
pub fn never_called() -> Result<(), String> {
    let mut st = state()?;
    let ids = st.windows(
        r##"
root, plain = CUIWindow(), plain_wnd()
root:AttachChild(plain)
menu = menu_wnd()
menu:Show(true)
return root, menu
"##,
    )?;
    let log = st.log()?;
    ensure(log == "script Show", || log.clone())?;
    ensure(!st.files.borrow().windows[ids[1]].shown, || {
        "the script's Show is not the engine's".into()
    })?;
    st.s.update_window(ids[0]).map_err(|e| e.message)?;
    let taken =
        st.s.offer_window_key(ids[0], 1, 10)
            .map_err(|e| e.message)?;
    let log = st.log()?;
    ensure(!taken && log.is_empty(), || format!("{taken} {log}"))
}
