// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The trader's dialogs in a New Game on the Russian edition's data (BYOA):
//! every phrase reachable from phrase 0 said with the shipped functions on
//! the implemented script API and the game's own world, the trader and the
//! player character as the level brings them online (dialogue-scope.md 3;
//! talk.md 3.3; dialog-conditions.md 4, 7.2). Skips when
//! `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use volya_engine::app::{App, AppState};
use volya_engine::audio::Silent;
use volya_engine::core::dialogs::Dialogs;
use volya_engine::core::dialogs::conditions::{DialogInProgress, DialogWorld, test};
use volya_engine::core::input::{Event, Input, Key};
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::core::vfs::{StdVfs, Vfs, VfsFile};
use volya_engine::data::GameData;
use volya_engine::script::Value;
use volya_engine::script::loader::{Scripts, Trees};
use volya_engine_formats::dialog_files::Dialog;
use volya_engine_formats::ui::Resolution;

/// The game's trees, owned for the test's lifetime.
struct GameTrees {
    tree: DbVfs<Box<dyn VfsFile + 'static>>,
    root: &'static StdVfs,
}

impl Trees for GameTrees {
    fn with_trees(&self, f: &mut dyn FnMut(&dyn Vfs, &dyn Vfs)) -> io::Result<()> {
        f(&self.tree, self.root);
        Ok(())
    }
}

const PLAYER: u16 = 0;

/// The probe's script part: the dialog functions called in protected mode,
/// so an error is noted and the search goes on (in the game it is fatal,
/// dialog-conditions.md 3), and a recorder of the questions they ask the
/// implemented members: which portions (`alife():has_info`, script API K,
/// P) and which item sections of which holder (`object`, S). Both forward
/// to the members themselves.
const PROBE: &str = r#"
volya_probe = { asked = {}, items = {} }
local real_alife = alife
function alife()
  local a = real_alife()
  if a == nil then return nil end
  local proxy = {}
  return setmetatable(proxy, { __index = function(_, k)
    local v = a[k]
    if type(v) ~= "function" then return v end
    return function(self, ...)
      if rawequal(self, proxy) then self = a end
      if k == "has_info" or k == "dont_has_info" then
        local _, portion = ...
        volya_probe.asked[portion] = true
      end
      return v(self, ...)
    end
  end })
end
local real_object = game_object.object
game_object.object = function(self, what, ...)
  if type(what) == "string" then
    volya_probe.items[self:id() .. " " .. what] = true
  end
  return real_object(self, what, ...)
end
function volya_probe_taken()
  local asked, items = {}, {}
  for k in pairs(volya_probe.asked) do table.insert(asked, k) end
  for k in pairs(volya_probe.items) do table.insert(items, k) end
  volya_probe.asked, volya_probe.items = {}, {}
  table.sort(asked) table.sort(items)
  return table.concat(asked, ","), table.concat(items, ",")
end
function volya_probe_call(name, ...)
  local f = _G
  for part in string.gmatch(name, "[^%.]+") do
    if type(f) ~= "table" then f = nil break end
    f = f[part]
  end
  if type(f) ~= "function" then return false, "the function is missing" end
  local r = { pcall(f, ...) }
  if not r[1] then return false, tostring(r[2]) end
  return true, r[2] ~= nil and r[2] ~= false
end
function volya_probe_give(section, holder)
  local h = level.object_by_id(holder)
  local ok, e = pcall(function()
    return real_alife():create(section, h:position(), h:level_vertex_id(), h:game_vertex_id(), holder).id
  end)
  if ok then return true, e end
  return false, tostring(e)
end
"#;

/// What the search keeps of the functions it called.
#[derive(Default)]
struct Notes {
    /// (function, error) of each function that raised.
    errors: BTreeSet<(String, String)>,
    /// Every function called.
    called: BTreeSet<String>,
    /// The item sections a setting could not give, with the error.
    not_given: BTreeMap<String, String>,
}

/// The scripts as the dialogs' world, their functions called as `PROBE`
/// calls them.
struct Probe<'a> {
    scripts: &'a mut Scripts,
    notes: &'a mut Notes,
}

impl Probe<'_> {
    fn call(&mut self, function: &str, args: Vec<Value>) -> bool {
        self.notes.called.insert(function.to_owned());
        let mut all = vec![Value::from(function)];
        all.extend(args);
        let r = self.scripts.call("volya_probe_call", &all).unwrap();
        match r.as_slice() {
            [Value::Boolean(true), Value::Boolean(b)] => *b,
            [Value::Boolean(false), Value::String(e)] => {
                let e = String::from_utf8_lossy(e).into_owned();
                self.notes.errors.insert((function.to_owned(), e));
                false
            }
            other => panic!("{function}: {other:?}"),
        }
    }

    fn handle(&self, id: u16) -> Value {
        self.scripts
            .game_object(id)
            .map_or(Value::Nil, Value::Object)
    }

    /// The questions asked since the last time: portions, `holder section`.
    fn taken(&mut self) -> (Vec<String>, Vec<String>) {
        let r = self.scripts.call("volya_probe_taken", &[]).unwrap();
        let split = |v: &Value| match v {
            Value::String(s) if s.is_empty() => Vec::new(),
            Value::String(s) => (String::from_utf8_lossy(s).split(','))
                .map(str::to_owned)
                .collect(),
            other => panic!("{other:?}"),
        };
        (split(&r[0]), split(&r[1]))
    }
}

impl DialogWorld for Probe<'_> {
    fn player_holds(&mut self, id: &str) -> bool {
        self.scripts.player_holds(id)
    }

    fn give_to_player(&mut self, id: &str) -> io::Result<()> {
        self.scripts.give_to_player(id)
    }

    fn disable_on_player(&mut self, id: &str) -> io::Result<()> {
        self.scripts.disable_on_player(id)
    }

    fn call_precondition(
        &mut self,
        function: &str,
        first: u16,
        second: u16,
        texts: [&str; 3],
    ) -> io::Result<bool> {
        let mut args = vec![self.handle(first), self.handle(second)];
        args.extend(texts.iter().map(|&t| Value::from(t)));
        Ok(self.call(function, args))
    }

    fn call_action(
        &mut self,
        function: &str,
        speaker: u16,
        listener: u16,
        dialog: &str,
        phrase: &str,
    ) -> io::Result<()> {
        let args = vec![
            self.handle(speaker),
            self.handle(listener),
            Value::from(dialog),
            Value::from(phrase),
        ];
        self.call(function, args);
        Ok(())
    }
}

/// A world the search sets before a path: portions held or not, and items
/// given to a holder.
#[derive(Clone, Debug, Default)]
struct Setting {
    portions: BTreeMap<String, bool>,
    items: BTreeSet<(u16, String)>,
}

struct Run {
    app: App,
    trees: Rc<GameTrees>,
    input: Input,
    t: f64,
    /// The portions the player held when the level ran.
    base: BTreeSet<String>,
    /// The items given so far, kept.
    given: BTreeSet<(u16, String)>,
    notes: Notes,
}

impl Run {
    fn frames(&mut self, n: u32) {
        for _ in 0..n {
            // A load's frames half a second apart, as a level's load takes
            // seconds of real time, counted on the engine's clock: past
            // 3,000 ms at the stalkers' first think steps, below which their
            // enemy rule holds (stalker-planner.md 1.2).
            let loading = matches!(self.app.state(), AppState::Loading { .. });
            self.t += if loading { 500.0 } else { 16.0 };
            (self.app).update(&self.trees.tree, self.t, &mut self.input, &mut Silent);
            self.input.end_frame();
        }
    }

    fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.input.handle(Event::Key { key, pressed });
        }
        self.frames(1);
    }

    fn held(&mut self) -> BTreeSet<String> {
        let scripts = self.app.game_scripts().unwrap();
        let story = scripts.story().borrow();
        let p = story.info_portions.as_ref().unwrap().borrow();
        (p.list(p.player()).iter()).map(|k| k.id.clone()).collect()
    }

    fn probe(&mut self) -> Probe<'_> {
        let scripts = self.app.game_scripts().unwrap().scripts();
        Probe {
            scripts,
            notes: &mut self.notes,
        }
    }

    /// Sets `setting` over the base: every other portion the player holds
    /// disabled, the base and the setting's held ones given, its items given
    /// once.
    fn set(&mut self, setting: &Setting) {
        let held = self.held();
        let mut want = self.base.clone();
        for (id, &h) in &setting.portions {
            if h {
                want.insert(id.clone());
            } else {
                want.remove(id);
            }
        }
        let mut p = self.probe();
        for id in held.difference(&want) {
            p.disable_on_player(id).unwrap();
        }
        for id in want.difference(&held) {
            p.give_to_player(id).unwrap();
        }
        let new: Vec<_> = setting.items.difference(&self.given).cloned().collect();
        for (holder, section) in new {
            let r = (self.probe().scripts)
                .call(
                    "volya_probe_give",
                    &[Value::from(section.as_str()), Value::Number(holder.into())],
                )
                .unwrap();
            if let [Value::Boolean(false), Value::String(e)] = r.as_slice() {
                let e = String::from_utf8_lossy(e).into_owned();
                self.notes.not_given.insert(section.clone(), e);
            }
            self.given.insert((holder, section));
            self.frames(2);
        }
    }
}

/// The dialogs' declarations and path aliases.
struct Files {
    dialogs: Dialogs,
    aliases: volya_engine::core::config::PathAliases,
}

fn new_game() -> Option<(Run, Files)> {
    let archives = gog_archives::archives()?;
    let root: &'static StdVfs =
        Box::leak(Box::new(StdVfs::new(archives[0].file.parent().unwrap())));
    let tree = DbVfs::open_game(root, Some("mods")).unwrap();
    let trees = Rc::new(GameTrees { tree, root });
    let mut data = GameData::read(&trees.tree, None, Resolution::new(1024, 768)).unwrap();
    data.measure_intro(&trees.tree).unwrap();
    data.intro_lengths = vec![0.0; data.intro.items.len()];
    let files = Files {
        dialogs: Dialogs::new(data.info_portions(&trees.tree).unwrap()),
        aliases: data.aliases.clone(),
    };
    let mut app = App::new(data).unwrap();
    app.start_scripts(trees.clone()).unwrap();
    let mut run = Run {
        app,
        trees,
        input: Input::new(),
        t: 0.0,
        base: BTreeSet::new(),
        given: BTreeSet::new(),
        notes: Notes::default(),
    };
    for _ in 0..20 {
        if matches!(run.app.state(), AppState::Menu { .. }) {
            break;
        }
        run.press(Key::Escape);
    }
    run.press(Key::Enter);
    run.press(Key::Enter);
    for _ in 0..400 {
        if matches!(run.app.state(), AppState::Level { .. }) {
            break;
        }
        run.frames(1);
    }
    assert!(matches!(run.app.state(), AppState::Level { .. }));
    run.frames(40);
    run.press(Key::Escape);
    run.frames(5);
    run.base = run.held();
    Some((run, files))
}

/// A dialog searched with its first and second speaker.
struct Searched {
    dialog: Arc<Dialog>,
    first: u16,
    second: u16,
}

/// Why a path failed: the dialog's own conditions, a phrase of the path
/// not sayable, or saying the phrase at an index of it fatal.
#[derive(Debug)]
enum Failed {
    Own,
    NotSayable,
    Fatal(usize),
}

fn run_path(
    run: &mut Run,
    d: &Searched,
    path: &[usize],
    setting: &Setting,
) -> Result<DialogInProgress, Failed> {
    run.set(setting);
    let mut p = run.probe();
    let own = &d.dialog.lists;
    let texts = [d.dialog.id.as_str(), "", ""];
    let own = test(own, &mut p, d.first, d.second, texts);
    if !own.map_err(|_| Failed::Fatal(0))? {
        return Err(Failed::Own);
    }
    let mut talk = DialogInProgress::start(Arc::clone(&d.dialog), d.first, d.second);
    for (k, &i) in path.iter().enumerate() {
        if !talk.sayable().contains(&i) {
            return Err(Failed::NotSayable);
        }
        (talk.say(i, &mut p)).map_err(|_| Failed::Fatal(k))?;
    }
    Ok(talk)
}

/// Whether the last phrase of `next` passes its test under `setting`, in
/// the world the rest of the path leaves (before its parent's effects when
/// saying the parent is fatal), and the portions and items the functions
/// asked.
fn evaluate(
    run: &mut Run,
    d: &Searched,
    next: &[usize],
    setting: &Setting,
) -> (bool, Vec<String>, Vec<String>) {
    let phrases = d.dialog.phrases();
    let id = d.dialog.id.as_str();
    let c = *next.last().unwrap();
    let (first, second, texts, lists);
    if next.len() == 1 {
        run.set(setting);
        (first, second, texts, lists) = (d.first, d.second, [id, "", ""], &d.dialog.lists);
    } else {
        let parent = next[next.len() - 2];
        let texts_of = [id, phrases[parent].id.as_str(), phrases[c].id.as_str()];
        let (said, unsaid) = (&next[..next.len() - 1], &next[..next.len() - 2]);
        let (speaker, listener) = match run_path(run, d, said, setting) {
            Ok(talk) => (other(d, talk.turn()), talk.turn()),
            Err(Failed::Fatal(k)) if k == said.len() - 1 => {
                match run_path(run, d, unsaid, setting) {
                    Ok(talk) => (talk.turn(), other(d, talk.turn())),
                    Err(_) => return (false, Vec::new(), Vec::new()),
                }
            }
            Err(_) => return (false, Vec::new(), Vec::new()),
        };
        (first, second, texts, lists) = (listener, speaker, texts_of, &phrases[c].lists);
    }
    let mut p = run.probe();
    p.taken();
    let passed = test(lists, &mut p, first, second, texts).unwrap();
    let (asked, items) = p.taken();
    (passed, asked, items)
}

fn other(d: &Searched, id: u16) -> u16 {
    if id == d.first { d.second } else { d.first }
}

/// `setting` when `next` is said under it; when saying its last phrase is
/// fatal (none of its continuations sayable, dialog-conditions.md 4.2
/// step 5), a setting under which one of them is said too.
fn said_under(run: &mut Run, d: &Searched, next: &[usize], setting: &Setting) -> Option<Setting> {
    match run_path(run, d, next, setting) {
        Ok(_) => Some(setting.clone()),
        Err(Failed::Fatal(k)) if k == next.len() - 1 && next.len() < 40 => {
            let c = *next.last().unwrap();
            (d.dialog.phrases()[c].links.iter()).find_map(|&g| {
                let mut further = next.to_vec();
                further.push(g);
                reach(run, d, &further, setting)
            })
        }
        Err(_) => None,
    }
}

/// A setting, from `setting`, under which the whole of `next` is said:
/// its last phrase's portion lists as they ask, then every combination of
/// the portions its functions ask, then with the items they ask given.
fn reach(run: &mut Run, d: &Searched, next: &[usize], setting: &Setting) -> Option<Setting> {
    if let Some(s) = said_under(run, d, next, setting) {
        return Some(s);
    }
    let phrases = d.dialog.phrases();
    let lists = match next {
        [_] => &d.dialog.lists,
        _ => &phrases[*next.last().unwrap()].lists,
    };
    let mut s = setting.clone();
    for id in lists.has_info.iter().flatten() {
        s.portions.insert(id.clone(), true);
    }
    for id in lists.dont_has_info.iter().flatten() {
        s.portions.insert(id.clone(), false);
    }
    let fixed: BTreeSet<String> = (lists.has_info.iter().chain(&lists.dont_has_info))
        .flatten()
        .cloned()
        .collect();
    let mut tried_items = false;
    let mut asked = BTreeSet::new();
    loop {
        let mut items = BTreeSet::new();
        let before = asked.len();
        let (passed, a, i) = evaluate(run, d, next, &s);
        asked.extend(a.into_iter().filter(|a| !fixed.contains(a)));
        items.extend(i);
        if let Some(s) = passed.then(|| said_under(run, d, next, &s)).flatten() {
            return Some(s);
        }
        let list: Vec<String> = asked.iter().cloned().collect();
        assert!(list.len() <= 10, "{list:?}");
        for bits in 0..1u32 << list.len() {
            let mut t = s.clone();
            for (k, id) in list.iter().enumerate() {
                t.portions.insert(id.clone(), bits & (1 << k) != 0);
            }
            let (passed, a, i) = evaluate(run, d, next, &t);
            asked.extend(a.into_iter().filter(|a| !fixed.contains(a)));
            items.extend(i);
            if let Some(t) = passed.then(|| said_under(run, d, next, &t)).flatten() {
                return Some(t);
            }
        }
        if asked.len() > before {
            continue;
        }
        if tried_items || items.is_empty() {
            let ids: Vec<&str> = next.iter().map(|&i| phrases[i].id.as_str()).collect();
            eprintln!(
                "{}: {ids:?} not reached; asked {asked:?}, items {items:?}",
                d.dialog.id
            );
            return None;
        }
        tried_items = true;
        for item in items {
            let (holder, section) = item.split_once(' ').unwrap();
            s.items
                .insert((holder.parse().unwrap(), section.to_owned()));
        }
    }
}

/// Says every phrase of `d` the search reaches; the ids said.
fn search(run: &mut Run, d: &Searched) -> BTreeSet<String> {
    let phrases = d.dialog.phrases();
    let mut said = BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    if let Some(s) = reach(run, d, &[0], &Setting::default()) {
        queue.push_back((vec![0], s));
    }
    let mut reached = BTreeSet::from([0]);
    while let Some((path, setting)) = queue.pop_front() {
        let ids: Vec<&str> = path.iter().map(|&i| phrases[i].id.as_str()).collect();
        eprintln!("{}: said {ids:?} under {setting:?}", d.dialog.id);
        said.extend(ids.iter().map(|s| s.to_string()));
        let last = &phrases[*path.last().unwrap()];
        for &c in &last.links {
            if reached.contains(&c) {
                continue;
            }
            let mut next = path.clone();
            next.push(c);
            if let Some(s) = reach(run, d, &next, &setting) {
                reached.insert(c);
                queue.push_back((next, s));
            }
        }
    }
    said
}

/// Each dialog, its first and second speaker (talk.md 3.2, 3.3: the trader
/// opens with his start dialog; the player chooses the others), and the
/// phrases the search can't say.
fn dialogs(trader: u16) -> [(&'static str, u16, u16, &'static [&'static str]); 5] {
    [
        // TODO(#1899): 521111 and 5211111 need `esc_wounded_flash`, 19 to
        // 19111 `dar_document4` in the player's inventory, which `create`
        // makes but doesn't put there.
        (
            "escape_trader_start_dialog",
            trader,
            PLAYER,
            &["521111", "5211111", "19", "191", "1911", "19111"],
        ),
        ("escape_trader_talk_info", PLAYER, trader, &[]),
        ("escape_trader_jobs", PLAYER, trader, &[]),
        // TODO(#1899): its own precondition needs `quest_case_01`.
        (
            "escape_trader_done_blockpost_box",
            PLAYER,
            trader,
            &["0", "2"],
        ),
        ("actor_break_dialog", PLAYER, trader, &[]),
    ]
}

/// The functions the search calls: every precondition and action of the
/// phrases it says, and the preconditions of those it can't.
const CALLED: [&str; 19] = [
    "bar_dialogs.hasnt_darklab_documents",
    "bar_dialogs.have_darklab_documents",
    "dialogs.allow_break_dialog",
    "dialogs.break_dialog",
    "escape_dialog.dont_have_wounded_flash",
    "escape_dialog.have_blockpost_case",
    "escape_dialog.have_wounded_flash",
    "escape_dialog.is_not_tutorial",
    "escape_dialog.is_tutorial",
    "escape_dialog.not_final_job",
    "escape_dialog.run_tutorial_pda",
    "escape_dialog.trader_alredy_give_job",
    "escape_dialog.trader_dont_give_job",
    "escape_dialog.trader_dont_has_job",
    "escape_dialog.trader_give_extra_job",
    "escape_dialog.trader_need_blockpost_box",
    "escape_dialog.trader_need_extra_job",
    "escape_dialog.trader_need_military_case",
    "escape_dialog.tutorial_wounded_end",
];

/// The trader's dialogs (dialogue-scope.md 3; talk.md 3.3) but the
/// generated `tm_trader_dialog` and `tm_trader_reward` (#1458): each phrase
/// said along some path from phrase 0 in the game's world, the player's
/// portions set as the conditions ask. None of the functions reached
/// raises; the phrases left need items script API K's `create` makes in
/// the player but that don't reach its inventory (#1899). First, the start
/// dialog's novice answer in the New Game's world.
#[test]
fn every_reachable_phrase_of_the_traders_dialogs() {
    let Some((mut run, mut files)) = new_game() else {
        return;
    };
    let trader = {
        let s = run.app.game_scripts().unwrap().scripts();
        s.exec("=probe", PROBE.as_bytes()).unwrap();
        match s
            .exec("=trader", b"return db.trader:id()")
            .unwrap()
            .as_slice()
        {
            [Value::Number(n)] => *n as u16,
            other => panic!("{other:?}"),
        }
    };
    novice_answer(&mut run, &mut files, trader);
    for (id, first, second, unsaid) in dialogs(trader) {
        let tree = &run.trees.tree;
        let dialog = files.dialogs.load(tree, &files.aliases, id).unwrap();
        let d = Searched {
            dialog,
            first,
            second,
        };
        let said = search(&mut run, &d);
        let missing: Vec<&str> = (d.dialog.phrases().iter())
            .map(|p| p.id.as_str())
            .filter(|p| !said.contains(*p))
            .collect();
        assert_eq!(missing, unsaid, "{id}: the phrases not said");
    }
    let called: Vec<&str> = run.notes.called.iter().map(String::as_str).collect();
    assert_eq!(called, CALLED);
    assert_eq!(run.notes.errors, BTreeSet::new(), "the functions' errors");
    assert_eq!(run.notes.not_given, BTreeMap::new(), "the items not given");
}

/// The start dialog along the novice answer in the New Game's world: the
/// trader says 0 and the player character can say only 12 (dialog-flow.md
/// 9.2), the trader 3, the player character 31 or 32; 31 gives
/// `esc_trader_newbie` and `esc_trader_tutorial_chosen`, stops the talk and
/// starts the tutorial `part_1_pda` (dialog-conditions.md 7.3, 8), and the
/// trader still says 311, which finishes the dialog. TODO(#1900): the
/// tutorial plays and its end resumes the talk at 321.
fn novice_answer(run: &mut Run, files: &mut Files, trader: u16) {
    let id = "escape_trader_start_dialog";
    let dialog = (files.dialogs)
        .load(&run.trees.tree, &files.aliases, id)
        .unwrap();
    let phrases = dialog.phrases();
    let index = |id: &str| phrases.iter().position(|p| p.id == id).unwrap();
    let ids =
        |list: &[usize]| -> Vec<String> { list.iter().map(|&i| phrases[i].id.clone()).collect() };
    let tutorial = |run: &mut Run| {
        let s = run.app.game_scripts().unwrap().scripts();
        s.exec("=tutorial", b"return game.has_active_tutorial()")
            .unwrap()
    };
    assert_eq!(
        tutorial(run),
        [Value::Boolean(false)],
        "a tutorial at the start"
    );
    let mut p = run.probe();
    let mut talk = DialogInProgress::start(Arc::clone(&dialog), trader, PLAYER);
    for (said, sayable) in [
        ("0", &["12"][..]),
        ("12", &["3"]),
        ("3", &["31", "32"]),
        ("31", &["311"]),
        ("311", &[]),
    ] {
        talk.say(index(said), &mut p).unwrap();
        assert_eq!(ids(talk.sayable()), sayable, "sayable after {said}");
    }
    assert!(talk.is_finished(), "311 finishes the dialog");
    assert_eq!(
        p.notes.errors,
        BTreeSet::new(),
        "the novice answer's errors"
    );
    let called: Vec<&str> = p.notes.called.iter().map(String::as_str).collect();
    assert_eq!(
        called,
        [
            "dialogs.break_dialog",
            "escape_dialog.is_not_tutorial",
            "escape_dialog.is_tutorial",
            "escape_dialog.run_tutorial_pda",
            "escape_dialog.trader_give_extra_job",
        ],
        "the novice answer's functions"
    );
    let held = run.held();
    for portion in ["esc_trader_newbie", "esc_trader_tutorial_chosen"] {
        assert!(held.contains(portion), "{portion} given");
    }
    assert!(
        !held.contains("esc_trader_experienced"),
        "32's portion given"
    );
    assert_eq!(tutorial(run), [Value::Boolean(true)], "part_1_pda started");
}
