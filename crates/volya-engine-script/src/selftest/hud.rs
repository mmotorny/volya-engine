// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/script-api-in-game-interface-hud.md on every target, one
//! check per section, over a layout file of our own.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::config::PathAliases;
use volya_engine_core::console::{Console, ConsoleFiles};
use volya_engine_formats::ltx;

use super::ensure;
use super::loading::scripts_with;
use super::services::run;
use crate::ErrorKind;
use crate::Value;
use crate::hud::{Hud, HudEvent, ZoneMapEntities, ZoneMapEntityData};
use crate::loader::{Prefix, Scripts};
use crate::services::EngineServices;
use crate::values::Vector;
use crate::window_files::{WindowFiles, WindowKind};

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("1 registered", registered),
    ("2 get_hud", get_hud),
    ("3 custom statics", custom_statics),
    ("3.4 update", update),
    ("4 windows to draw", windows_to_draw),
    ("5 menus", menus),
    ("6 indicators", indicators),
    ("7 custom messages", custom_messages),
    (
        "8 UIGame_custom_script and map entities",
        script_game_interface,
    ),
    ("9 player-input switch", input_switch),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("hud {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

const CUSTOM_MSGS: &[u8] = br#"<window>
  <main_task x="10" y="20" width="100" height="30"/>
  <gun_jammed x="1" y="2" width="3" height="4" ttl="3"/>
  <cs_radiation_danger x="5" y="6" width="7" height="8"/>
</window>
"#;

const GAME_FILES: &[(&str, &[u8])] = &[
    ("config/ui/ui_custom_msgs.xml", CUSTOM_MSGS),
    (
        "config/localization.ltx",
        b"[string_table]\r\nlanguage = rus\r\nfiles = st_test\r\n",
    ),
    (
        "config/text/rus/st_test.xml",
        b"<string_table><string id=\"st_hello\"><text>hello</text></string></string_table>",
    ),
];

const FSGAME: &[u8] = b"$game_data$ = false| true | $fs_root$ | gamedata\\\r\n\
    $game_scripts$ = true | false| $game_data$ | scripts\\\r\n\
    $game_config$ = true | false| $game_data$ | config\\\r\n";

/// A script window class, as `ui_numpad.script` derives its own (5.4), a
/// plain window's, and a script game interface (8.1).
const SCRIPTS: &str = "class \"test_wnd\" (CUIScriptWnd)\n\
    function test_wnd:__init() super() end\n\
    class \"plain_wnd\" (CUIWindow)\n\
    function plain_wnd:__init() super() end\n\
    class \"test_ui\" (UIGame_custom_script)\n\
    function test_ui:__init() super() self.calls = {} end\n\
    function test_ui:SetClGame(g) table.insert(self.calls, 'SetClGame ' .. tostring(g)) end\n\
    function test_ui:Init() table.insert(self.calls, 'Init') end\n";

struct State {
    s: Scripts,
    services: Rc<RefCell<EngineServices>>,
    files: Rc<RefCell<WindowFiles>>,
    hud: Rc<RefCell<Hud>>,
}

/// A game script state with the services, the window files and the
/// in-game interface registered and `_G` loaded, over [`GAME_FILES`]; with
/// `loaded`, the level's HUD loaded at global seconds 100.
fn state(loaded: bool) -> Result<State, String> {
    let (mut s, trees) = scripts_with(&[("_g.script", SCRIPTS)], GAME_FILES, Prefix::Default)?;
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
    let hud = Rc::new(RefCell::new(Hud::new()));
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
    s.register_hud(
        Rc::clone(&hud),
        Rc::clone(&services),
        Rc::clone(&files),
        trees,
        aliases,
    )
    .map_err(|e| e.message)?;
    s.load_globals().map_err(|e| e.message)?;
    if loaded {
        hud.borrow_mut().load();
        hud.borrow_mut().frame(100.0);
        s.start_hud().map_err(|e| e.message)?;
    }
    Ok(State {
        s,
        services,
        files,
        hud,
    })
}

/// `code` must stop the state with a fatal error whose report includes
/// `row`.
fn fatal(loaded: bool, code: &str, row: &str) -> Result<(), String> {
    let mut t = state(loaded)?;
    let result =
        t.s.exec("=fatal", format!("pcall(function() {code} end)").as_bytes());
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("{code}: {result:?}, not fatal"),
    )?;
    let log = t.services.borrow().console.log().join("\n");
    ensure(log.contains(row), || {
        format!("{code}: no {row:?} in the log:\n{log}")
    })
}

/// 1.1, 1.2: the classes and functions registered, with their
/// constructors.
pub fn registered() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "1",
        r#"
for _, c in ipairs({"CUIGameCustom", "SDrawStaticStruct", "CDialogHolder",
    "UIGame_custom_script", "ZoneMapEntities", "SZoneMapEntityData"}) do
  eq(type(_G[c]), "userdata", c .. " is a class")
end
for _, c in ipairs({"CUIGameCustom", "SDrawStaticStruct", "CDialogHolder", "ZoneMapEntities"}) do
  raises(function() return _G[c]() end, "", c .. " has no constructor")
end
eq(type(get_hud), "function", "get_hud")
for _, f in ipairs({"add_dialog_to_render", "remove_dialog_to_render", "start_stop_menu",
    "main_input_receiver", "show_indicators", "hide_indicators", "disable_input",
    "enable_input"}) do
  eq(type(level[f]), "function", "level." .. f)
  eq(rawget(_G, "__volya_hud_" .. f), nil, f .. " hidden")
end
local hud = get_hud()
for _, m in ipairs({"AddCustomStatic", "GetCustomStatic", "RemoveCustomStatic",
    "AddCustomMessage", "CustomMessageOut", "RemoveCustomMessage", "AddDialogToRender",
    "RemoveDialogToRender"}) do
  eq(type(hud[m]), "function", "CUIGameCustom:" .. m)
end
eq(type(UIGame_custom_script.SetClGame), "function", "SetClGame")
eq(type(UIGame_custom_script.Init), "function", "Init")
eq(type(SZoneMapEntityData()), "userdata", "SZoneMapEntityData()")
"#,
    )
}

/// 2: `get_hud()` returns the same object while the HUD stays; without a
/// level interface it reads through no object.
pub fn get_hud() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "2",
        r#"
local a, b = get_hud(), get_hud()
eq(type(a), "userdata", "an object")
eq(rawequal(a, b), true, "the same object")
first = a
"#,
    )?;
    // A new level's HUD: a new game interface, a new object.
    t.s.end_hud().map_err(|e| e.message)?;
    t.hud.borrow_mut().unload();
    t.hud.borrow_mut().load();
    t.s.start_hud().map_err(|e| e.message)?;
    run(
        &mut t.s,
        "2",
        r#"eq(rawequal(get_hud(), first), false, "another object")"#,
    )?;
    fatal(false, "get_hud()", "there is no level interface")
}

/// 3.1 – 3.3, 3.5 and section 10's worked example.
pub fn custom_statics() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "3",
        r#"
local hud = get_hud()
local s = hud:AddCustomStatic("main_task", true)
eq(s.m_endTime, -1, "no ttl: no end")
eq(type(s:wnd()), "userdata", "a window")
hud:AddCustomStatic("main_task", true).m_endTime = 105
eq(hud:GetCustomStatic("main_task").m_endTime, 105, "the same entry, single instance")
eq(hud:GetCustomStatic("nope"), nil, "no such entry")
eq(hud:GetCustomStatic("Main_Task"), nil, "names are case-sensitive")
hud:AddCustomStatic("main_task", false)
local j = hud:AddCustomStatic("gun_jammed", true)
eq(j.m_endTime, 103, "ttl 3 from global seconds 100")
j.m_endTime = 0.1
eq(j.m_endTime, 0.10000000149011612, "stored as a 32-bit float")
-- 10, news_manager.script: the static shows about 5 seconds more.
hud:GetCustomStatic("main_task").m_endTime = 100 + 5
hud:RemoveCustomStatic("nope")
hud:RemoveCustomStatic("gun_jammed")
eq(hud:GetCustomStatic("gun_jammed"), nil, "removed")
"#,
    )?;
    {
        let mut hud = t.hud.borrow_mut();
        let g = hud.game_interface().ok_or("no game interface")?;
        let names: Vec<(&str, f32)> = (g.custom_statics.iter())
            .map(|s| (s.name.as_str(), s.end))
            .collect();
        ensure(names == [("main_task", 105.0), ("main_task", -1.0)], || {
            format!("entries: {names:?}")
        })?;
        let window = g.custom_statics[0].window.ok_or("no window")?;
        let files = t.files.borrow();
        let w = &files.windows[window];
        ensure(
            w.kind == WindowKind::Static && w.name.as_deref() == Some("main_task"),
            || format!("window: {w:?}"),
        )?;
        ensure(w.rect.x == 10.0 && w.rect.width == 100.0, || {
            format!("rect: {:?}", w.rect)
        })?;
    }
    // An entry the engine added gets its window when a script asks.
    t.hud
        .borrow_mut()
        .game_interface()
        .ok_or("no game interface")?
        .add_custom_static("cs_radiation_danger", false);
    run(
        &mut t.s,
        "3",
        r#"
local w = get_hud():GetCustomStatic("cs_radiation_danger"):wnd()
eq(type(w), "userdata", "the engine's entry's window")
-- The fake of #1905 (TODO(#208)): SetTextST sets nothing.
eq(select('#', w:SetTextST("st_text")), 0, "SetTextST returns nothing")
"#,
    )?;
    {
        let mut hud = t.hud.borrow_mut();
        let g = hud.game_interface().ok_or("no game interface")?;
        let i = g.custom_static("cs_radiation_danger").ok_or("no entry")?;
        let text = &g.custom_statics[i].text;
        ensure(text.is_empty(), || format!("the text: {text:?}"))?;
    }
    fatal(
        true,
        "get_hud():AddCustomStatic('missing', true)",
        "XML node not found",
    )
}

/// 3.4: the update at global seconds, gated by the indicators switch.
pub fn update() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "3.4",
        r#"
local hud = get_hud()
hud:AddCustomStatic("main_task", true).m_endTime = 101
hud:AddCustomStatic("cs_radiation_danger", true)
hud:AddCustomStatic("gun_jammed", true)
"#,
    )?;
    let names = |hud: &mut Hud| -> Vec<String> {
        (hud.game_interface().map(|g| g.custom_statics.clone()))
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.name)
            .collect()
    };
    let mut hud = t.hud.borrow_mut();
    hud.frame(101.0);
    let n = names(&mut hud);
    ensure(n == ["cs_radiation_danger", "gun_jammed"], || {
        format!("at 101: {n:?}")
    })?;
    hud.level_interface
        .as_mut()
        .ok_or("no level interface")?
        .indicators = false;
    hud.frame(104.0);
    ensure(names(&mut hud).len() == 2, || "updated while hidden".into())?;
    hud.level_interface
        .as_mut()
        .ok_or("no level interface")?
        .indicators = true;
    hud.frame(104.0);
    let n = names(&mut hud);
    ensure(n == ["cs_radiation_danger"], || format!("at 104: {n:?}"))
}

/// 4: the windows to draw, through the three forms.
pub fn windows_to_draw() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "4",
        r#"
local hud = get_hud()
d = test_wnd()
w = plain_wnd()
hud:AddDialogToRender(w)
hud:AddDialogToRender(w)
level.add_dialog_to_render(d)
raises(function() level.add_dialog_to_render(w) end, "CUIDialogWnd expected", "level forms take dialogs")
raises(function() hud:AddDialogToRender(1) end, "CUIWindow expected", "a window")
"#,
    )?;
    let draw = |t: &State| -> Vec<(usize, bool)> {
        t.hud
            .borrow()
            .level_interface
            .as_ref()
            .map(|li| li.windows_to_draw.clone())
            .unwrap_or_default()
    };
    let list = draw(&t);
    ensure(list.len() == 2 && list.iter().all(|e| e.1), || {
        format!("added once each: {list:?}")
    })?;
    let (w, d) = (list[0].0, list[1].0);
    {
        let files = t.files.borrow();
        let shown = |i: usize| (files.windows[i].shown, files.windows[i].enabled);
        ensure(shown(w) == (true, true) && shown(d) == (true, true), || {
            "shown and enabled".into()
        })?;
    }
    run(
        &mut t.s,
        "4",
        "get_hud():RemoveDialogToRender(w) level.remove_dialog_to_render(d) \
         level.remove_dialog_to_render(test_wnd())",
    )?;
    let list = draw(&t);
    ensure(list == [(w, false), (d, false)], || {
        format!("marked inactive: {list:?}")
    })?;
    {
        let files = t.files.borrow();
        ensure(!files.windows[w].shown && !files.windows[w].enabled, || {
            "hidden and disabled".into()
        })?;
    }
    // Added again before the update: a second entry.
    run(&mut t.s, "4", "get_hud():AddDialogToRender(w)")?;
    let list = draw(&t);
    ensure(list == [(w, false), (d, false), (w, true)], || {
        format!("a second entry: {list:?}")
    })?;
    t.hud.borrow_mut().frame(100.0);
    let list = draw(&t);
    ensure(list == [(w, true)], || {
        format!("inactive dropped: {list:?}")
    })?;
    fatal(
        false,
        "level.add_dialog_to_render(test_wnd())",
        "there is no level interface",
    )
}

/// 5: starting and stopping windows on the menu stack.
pub fn menus() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "5",
        r#"
eq(level.main_input_receiver(), nil, "an empty stack")
a = test_wnd()
b = test_wnd()
level.start_stop_menu(a, true)
eq(rawequal(level.main_input_receiver(), a), true, "a on top")
level.start_stop_menu(b, false)
eq(rawequal(level.main_input_receiver(), b), true, "b on top")
raises(function() level.start_stop_menu(a) end, "no form", "two arguments")
raises(function() level.start_stop_menu(a, 1) end, "boolean expected", "a boolean")
raises(function() level.start_stop_menu(plain_wnd(), true) end, "CUIDialogWnd expected", "a dialog")
"#,
    )?;
    let events = t.hud.borrow_mut().take_events();
    ensure(events == [HudEvent::MenuStarted; 2], || {
        format!("events: {events:?}")
    })?;
    {
        let hud = t.hud.borrow();
        let li = hud.level_interface.as_ref().ok_or("no level interface")?;
        ensure(!li.indicators && !li.crosshair && li.cursor, || {
            "a hid both switches, the cursor is on".into()
        })?;
        ensure(li.menu.len() == 2 && li.windows_to_draw.len() == 2, || {
            format!("{:?}", li.menu)
        })?;
    }
    // Stopping a, below b: b's entry gets a's saved switches, restored
    // when b stops.
    run(
        &mut t.s,
        "5",
        r#"
level.start_stop_menu(a, false)
eq(rawequal(level.main_input_receiver(), b), true, "b stays on top")
level.start_stop_menu(b, true)
eq(level.main_input_receiver(), nil, "empty again")
"#,
    )?;
    let hud = t.hud.borrow();
    let li = hud.level_interface.as_ref().ok_or("no level interface")?;
    ensure(li.indicators && li.crosshair && !li.cursor, || {
        "the switches restored, the cursor off".into()
    })?;
    let files = t.files.borrow();
    let hidden = (files.windows.iter())
        .filter(|w| w.kind == WindowKind::ScriptWindow)
        .all(|w| !w.shown && !w.enabled && w.holder.is_none());
    ensure(hidden, || "both hidden, without a holder".into())?;
    drop((files, hud));
    fatal(
        false,
        "level.main_input_receiver()",
        "there is no level interface",
    )
}

/// 6.1: the two switches; hiding asks the single-player game interface
/// to close its windows.
pub fn indicators() -> Result<(), String> {
    let mut t = state(true)?;
    run(&mut t.s, "6", "level.hide_indicators()")?;
    let switches = |t: &State| {
        let hud = t.hud.borrow();
        (hud.indicators(), hud.crosshair())
    };
    ensure(switches(&t) == (false, false), || "hidden".into())?;
    let events = t.hud.borrow_mut().take_events();
    ensure(events == [HudEvent::CloseGameWindows], || {
        format!("events: {events:?}")
    })?;
    run(&mut t.s, "6", "level.show_indicators()")?;
    ensure(switches(&t) == (true, true), || "shown".into())?;
    fatal(
        false,
        "level.show_indicators()",
        "there is no level interface",
    )
}

/// 7: custom messages.
pub fn custom_messages() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "7",
        r#"
local hud = get_hud()
hud:AddCustomMessage("a", 10, 20, 0.5, GetFontDI(), CGameFont.alCenter, GetARGB(255, 1, 2, 3))
hud:AddCustomMessage("b", 1, 2, 3, GetFontSmall(), CGameFont.alLeft, 0, 1.5)
hud:CustomMessageOut("a", "st_hello", 7)
hud:CustomMessageOut("b", "unknown", 8)
-- 7: game_last_ui.script's calls, with a text eighth argument.
raises(function()
  hud:AddCustomMessage("c", 1, 2, 3, GetFontSmall(), CGameFont.alLeft, 0, "")
end, "number expected", "a text is no number")
raises(function() hud:AddCustomMessage("c", 1, 2, 3) end, "no form", "too few")
hud:RemoveCustomMessage("b")
"#,
    )?;
    {
        let mut hud = t.hud.borrow_mut();
        let g = hud.game_interface().ok_or("no game interface")?;
        let m = &g.custom_messages;
        ensure(m.len() == 1, || format!("messages: {m:?}"))?;
        ensure(
            m[0].id == "a"
                && m[0].text == "hello"
                && m[0].colour == 7
                && m[0].x == 10.0
                && m[0].alignment == 2.0
                && m[0].effect.is_none(),
            || format!("message: {:?}", m[0]),
        )?;
    }
    let add = "local h = get_hud() h:AddCustomMessage('a', 0, 0, 0, GetFontDI(), 0, 0)";
    fatal(true, &format!("{add} {add}"), "message already defined !!!")?;
    fatal(
        true,
        "get_hud():CustomMessageOut('x', 'y', 0)",
        "cannot find msg",
    )?;
    fatal(
        true,
        "get_hud():RemoveCustomMessage('x')",
        "cannot find msg",
    )
}

/// 8: a script game interface of its own, its overrides, and the map
/// entities.
pub fn script_game_interface() -> Result<(), String> {
    let mut t = state(true)?;
    run(
        &mut t.s,
        "8",
        r#"
local ui = test_ui()
ui:SetClGame(5)
ui:Init()
UIGame_custom_script.SetClGame(ui, 6)
UIGame_custom_script.Init(ui)
eq(table.concat(ui.calls, "|"), "SetClGame 5|Init", "the overrides; the base does nothing")
eq(UIGame_custom_script.IR_OnKeyboardPress, nil, "8.3: no such member")
ui:AddCustomStatic("main_task", true)
eq(get_hud():GetCustomStatic("main_task"), nil, "its own custom statics")
eq(rawequal(get_hud(), ui), false, "not the level's")
local d = SZoneMapEntityData()
eq(d.color, 4278255360, "opaque green")
eq(d.pos.x + d.pos.y + d.pos.z, 0, "at the origin")
local p = d.pos
p.x = 9
eq(d.pos.x, 0, "pos reads a copy")
"#,
    )?;
    // The list is the engine's (8.4).
    let list = (t.s.lua_mut())
        .new_engine_object("ZoneMapEntities", |_| ZoneMapEntities::default())
        .map_err(|e| e.message)?;
    t.s.exec("=t", b"function __take(l) __list = l end")
        .map_err(|e| e.message)?;
    t.s.call("__take", &[Value::Object(list)])
        .map_err(|e| e.message)?;
    run(
        &mut t.s,
        "8.4",
        r#"
local d = SZoneMapEntityData()
d.pos = vector():set(1, 2, 3)
d.color = 5
__list:push_back(d)
d.color = 6
raises(function() __list:push_back(1) end, "SZoneMapEntityData expected", "a record")
"#,
    )?;
    let records = t.s.with_part(list, |l: &mut ZoneMapEntities| l.0.clone());
    let want = ZoneMapEntityData {
        pos: Vector::new(1.0, 2.0, 3.0),
        color: 5,
    };
    ensure(records == Some(vec![want]), || {
        format!("a copy appended: {records:?}")
    })
}

/// 9: the player-input switch, with or without a level.
pub fn input_switch() -> Result<(), String> {
    let mut t = state(false)?;
    run(&mut t.s, "9", "level.disable_input()")?;
    ensure(t.hud.borrow().input_disabled, || "on".into())?;
    run(&mut t.s, "9", "level.enable_input()")?;
    ensure(!t.hud.borrow().input_disabled, || "off".into())
}
