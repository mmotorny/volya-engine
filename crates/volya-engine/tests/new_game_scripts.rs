// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A New Game of the Russian edition (BYOA) with its scripts: the engine's
//! calls into the shipped scripts from program start to the level's first
//! frames, recorded by the app, in the order and under the captions of
//! docs/behavior/script-api-engine-entry-points.md section 3 (its worked
//! example, 3.6, up to the level's client objects), with the time and the
//! game scripts' pool they take. Skips when `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::cell::Cell;
use std::io;
use std::rc::Rc;
use std::time::Instant;

use volya_engine::app::{App, AppState};
use volya_engine::audio::Silent;
use volya_engine::controls::MoveAction;
use volya_engine::core::camera::Angles;
use volya_engine::core::dialogs::conditions::DialogWorld;
use volya_engine::core::input::{Control, Event, Input, Key, MouseButton, TouchButton};
use volya_engine::core::memory_manager::GAME_SCRIPTS;
use volya_engine::core::simulation::NO_ID;
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::core::vfs::{StdVfs, Vfs, VfsFile};
use volya_engine::data::GameData;
use volya_engine::player_hint::PlayerHint;
use volya_engine::script::Value;
use volya_engine::script::entry_points::EngineCall;
use volya_engine::script::game_object::Kinds;
use volya_engine::script::loader::Trees;
use volya_engine::script::services::GameType;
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

/// Puts the camera 1.5 m from the trader, towards the player's start,
/// looking at his body's centre; his id.
fn aim_at_trader(app: &mut App) -> u16 {
    let level = app.level_mut().unwrap();
    let world = std::sync::Arc::clone(level.world());
    let instance = (world.objects.instances.iter())
        .find(|i| i.name == "escape_trader")
        .expect("the trader drawn");
    let (sphere, trader_id) = (instance.sphere, instance.id);
    let start = level.player().state().position;
    let (dx, dz) = (start[0] - sphere[0], start[2] - sphere[2]);
    let k = 1.5 / (dx * dx + dz * dz).sqrt();
    let h = (level.player().config).eye_height(level.player().body().box_index());
    let eye = [sphere[0] + dx * k, start[1] + h, sphere[2] + dz * k];
    let to = [sphere[0] - eye[0], sphere[1] - eye[1], sphere[2] - eye[2]];
    let angles = Angles {
        yaw: to[0].atan2(to[2]),
        pitch: -(to[1] / (to[0] * to[0] + to[2] * to[2]).sqrt()).atan(),
        roll: 0.0,
    };
    level.set_camera(eye, angles);
    trader_id
}

fn press(input: &mut Input, key: Key) {
    input.handle(Event::Key { key, pressed: true });
    input.handle(Event::Key {
        key,
        pressed: false,
    });
}

#[test]
fn a_new_games_calls_into_scripts_before_the_first_frame() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root: &'static StdVfs =
        Box::leak(Box::new(StdVfs::new(archives[0].file.parent().unwrap())));
    let tree = DbVfs::open_game(root, Some("mods")).unwrap();
    let trees = Rc::new(GameTrees { tree, root });
    let mut data = GameData::read(&trees.tree, None, Resolution::new(1024, 768)).unwrap();
    data.measure_intro(&trees.tree).unwrap();
    data.intro_lengths = vec![0.0; data.intro.items.len()];
    let system = data.system.clone();
    let mut app = App::new(data).unwrap();

    // Program start (3.1 step 2): startup.
    let pool = GAME_SCRIPTS.in_use_bytes();
    let start = Instant::now();
    app.start_scripts(trees.clone()).unwrap();
    let startup_ms = start.elapsed().as_secs_f64() * 1000.0;
    let startup_pool = GAME_SCRIPTS.in_use_bytes() - pool;
    let startup = EngineCall::Startup {
        registrators: vec![
            "class_registrator.register".into(),
            "game_registrator.register".into(),
        ],
        initialized: Vec::new(),
    };
    assert_eq!(app.script_calls(), std::slice::from_ref(&startup));

    let (mut input, mut audio) = (Input::new(), Silent);
    let mut t = 0.0;
    let frame = Cell::new(16.0);
    let mut step = |app: &mut App, input: &mut Input| {
        t += frame.get();
        let start = Instant::now();
        app.update(&trees.tree, t, input, &mut audio);
        input.end_frame();
        start.elapsed().as_secs_f64() * 1000.0
    };
    // The logos and the title menu call nothing.
    for _ in 0..20 {
        if matches!(app.state(), AppState::Menu { .. }) {
            break;
        }
        press(&mut input, Key::Escape);
        step(&mut app, &mut input);
    }
    assert!(matches!(app.state(), AppState::Menu { .. }));
    assert_eq!(app.script_calls().len(), 1);
    for _ in 0..2 {
        press(&mut input, Key::Enter);
        step(&mut app, &mut input);
    }

    // The captions, one per frame: each frame runs the work of the caption
    // shown before it, the engine's calls into scripts first.
    let mut by_caption: Vec<(String, Vec<EngineCall>)> = Vec::new();
    let mut caption = String::new();
    let mut script_ms = 0.0;
    let mut spawning = (0.0, 0);
    // The load's captions half a second apart, as a level's load takes
    // seconds of real time, all counted on the engine's clock (no pause):
    // it reads past 3,000 ms at the stalkers' first think steps, below
    // which their enemy rule is true (stalker-planner.md 1.2, believed
    // never so at a New Game's).
    frame.set(500.0);
    loop {
        let calls = app.script_calls().len();
        let before = GAME_SCRIPTS.in_use_bytes();
        let ms = step(&mut app, &mut input);
        if caption == "st_client_spawning" {
            spawning = (ms, GAME_SCRIPTS.in_use_bytes() - before);
        }
        let new = app.script_calls()[calls..].to_vec();
        if !new.is_empty() {
            script_ms += ms;
            by_caption.push((caption.clone(), new));
        }
        match app.state() {
            AppState::Loading {
                loading: Some(l), ..
            } => caption = l.stage.map(|s| s.caption_id().to_owned()).unwrap(),
            AppState::Loading { .. } => {}
            AppState::Level { .. } => break,
            other => panic!("left the load: {other:?}"),
        }
    }
    frame.set(16.0);
    let new_game_pool = GAME_SCRIPTS.in_use_bytes() - pool;
    let game_type = |server: bool, result: &str| EngineCall::GameType {
        function: "game_registrator.get_game_clsid".into(),
        game_type: "single".into(),
        server,
        result: result.into(),
    };
    let want = vec![
        (
            "st_server_starting".to_owned(),
            vec![game_type(true, "SV_SINGL")],
        ),
        (
            "st_loading_alife_simulator".to_owned(),
            vec![
                EngineCall::Rebuild,
                startup,
                EngineCall::StartGameCallback("_G.start_game_callback".into()),
            ],
        ),
        (
            "st_client_connecting_to".to_owned(),
            vec![game_type(false, "CL_SINGL")],
        ),
    ];
    assert_eq!(by_caption, want);

    // No entry point called in the level's first frames (3.4), none of the
    // tutorial or weapon functions.
    let calls = app.script_calls().len();
    for _ in 0..40 {
        step(&mut app, &mut input);
    }
    assert!(
        matches!(app.state(), AppState::Level { .. }),
        "the level runs: {:?}",
        app.state()
    );
    assert_eq!(app.script_calls().len(), calls);

    // 3.3 step 11.4: the level's client objects online at the start are in
    // the scripts, through the factory, with their binding functions
    // called: the trader door's `bind_physic_object.init` attached its
    // `generic_physics_binder` (script API L 8).
    let level = app.level().unwrap();
    let sim = level.simulation().unwrap();
    // smart-terrains.md 10.3: `esc_shustryi` joined `esc_lager` in the
    // post-registration step and began a job whose online value is true,
    // so the first switch pass brought it online, 392.4 m from the player;
    // `esc_vagon_wounded`'s job keeps it offline.
    let by_name = |name: &str| {
        (sim.objects())
            .find(|o| o.record.header.name.as_str() == name)
            .unwrap_or_else(|| panic!("{name}"))
    };
    let shustryi = by_name("esc_shustryi");
    let terrain = shustryi
        .record
        .object
        .monster_like()
        .unwrap()
        .smart_terrain_id;
    assert_eq!(
        sim.object(terrain).map(|t| t.record.header.name.as_str()),
        Some("esc_lager")
    );
    assert!(shustryi.online, "esc_shustryi online by its job");
    assert!(!by_name("esc_vagon_wounded").online);
    // #1220 (TODO(#1077)): the stalkers of the smart terrain nearest the
    // player run their binders: the Rookie Village's, `esc_lager`.
    let camp = volya_engine::scripts::bound_terrain(&sim).expect("a bound smart terrain");
    assert_eq!(
        sim.object(camp).unwrap().record.header.name.as_str(),
        "esc_lager",
        "the bound smart terrain"
    );
    let held = |o: &volya_engine::core::simulation::SimObject| {
        o.record.kind() == volya_engine_formats::object::Kind::Stalker
            && (o.record.object.monster_like()).is_some_and(|m| m.smart_terrain_id == camp)
    };
    let campers: Vec<(u16, String)> = (sim.level_list())
        .filter_map(|id| sim.object(id))
        .filter(|o| o.online && held(o))
        .map(|o| (o.id, o.record.header.name.as_str().to_owned()))
        .collect();
    let online: Vec<(u16, Option<String>)> = (sim.level_list())
        .filter_map(|id| sim.object(id))
        .filter(|o| o.online && o.record.header.parent_id == NO_ID)
        .map(|o| {
            let binding = system.get(o.record.header.section.as_str(), "script_binding");
            let binding = binding.flatten().map(|b| b.trim().to_owned());
            // The doors, the player under the fake of its binding (#1120),
            // the trader, whose binder runs his scheme, the smart
            // terrains and respawners (#1688) and the stalkers of the
            // bound smart terrain (#1220).
            let trader = o.record.kind() == volya_engine_formats::object::Kind::Trader;
            let smart_zone =
                volya_engine::scripts::SMART_ZONE_CLASS_IDS.contains(&o.record.class_id.as_str());
            let runs = level.doors().holds(o.id) || o.id == 0 || trader || smart_zone || held(o);
            (o.id, binding.filter(|b| !b.is_empty() && !runs))
        })
        .collect();
    let smart_zones: Vec<u16> = (sim.level_list())
        .filter_map(|id| sim.object(id))
        .filter(|o| o.online && o.record.header.parent_id == NO_ID)
        .filter(|o| {
            volya_engine::scripts::SMART_ZONE_CLASS_IDS.contains(&o.record.class_id.as_str())
        })
        .map(|o| o.id)
        .collect();
    let door = (sim.level_list())
        .filter_map(|id| sim.object(id))
        .find(|o| {
            o.record.header.name.as_str() == "trader_door"
                && (o.record.object.object_block().custom_data)
                    .contains("scripts\\esc_trader_door.ltx")
        })
        .map(|o| o.id)
        .expect("the trader door");
    let vertices = sim.navigation().unwrap().ai.len();
    // The online items the online objects carry (script API S 2.2).
    let carried: Vec<(u16, u16)> = (sim.objects())
        .filter(|o| o.online && o.record.header.parent_id != NO_ID)
        .map(|o| (o.record.header.parent_id, o.id))
        .collect();
    drop(sim);
    let scripts = app.game_scripts().unwrap();
    // TODO(#1077): every one, once the interface their binders call is
    // implemented; now those without a binding function, the doors, the
    // trader, the smart terrains and respawners, the stalkers of the
    // bound smart terrain and the player.
    let expected: Vec<u16> = (online.iter())
        .filter(|(_, b)| b.is_none())
        .map(|&(id, _)| id)
        .collect();
    let spawned: Vec<u16> = {
        let objects = scripts.objects().borrow();
        (online.iter())
            .map(|&(id, _)| id)
            .filter(|&id| objects.get(id).is_some())
            .collect()
    };
    let bound = (spawned.iter())
        .filter(|&&id| scripts.scripts().attached_binder(id).is_some())
        .count();
    let left_out = online.iter().filter(|(_, b)| b.is_some()).count();
    eprintln!(
        "client objects: {} online ({left_out} left out for their binders), {} spawned, {bound} bound",
        online.len(),
        spawned.len()
    );
    // Script API K: `alife()` is the level's simulation in the game, the
    // trader (story id 3) and the player in it.
    let alife = scripts.scripts().exec(
        "=alife",
        b"local a = alife() return a ~= nil and a:story_object(3) ~= nil, \
          a ~= nil and a:actor() ~= nil, a ~= nil and a:level_name(a:level_id())",
    );
    assert_eq!(
        alife.unwrap(),
        [
            Value::Boolean(true),
            Value::Boolean(true),
            Value::String(b"l01_escape".to_vec())
        ],
        "alife() in the game"
    );
    let lights = scripts.objects().borrow().level_vertex_lights.len();
    assert_eq!(lights, vertices, "a light byte per level vertex");
    eprintln!(
        "st_client_spawning: {:.1} ms with the scripts' spawning, the game scripts' pool +{} K, \
         {lights} light bytes",
        spawning.0,
        spawning.1 / 1024
    );
    assert_eq!(spawned, expected, "the online objects spawned");
    // #1688: the smart terrains and respawners (client class
    // `ce_smart_zone`) spawn with their binders.
    assert!(
        !smart_zones.is_empty(),
        "smart terrains and respawners online"
    );
    for &id in &smart_zones {
        assert!(
            scripts.scripts().attached_binder(id).is_some(),
            "object {id}'s binder"
        );
    }
    eprintln!("{} smart terrains and respawners bound", smart_zones.len());
    eprintln!("esc_lager's stalkers online: {campers:?}");
    assert!(!campers.is_empty(), "esc_lager's stalkers online");
    for (id, name) in &campers {
        assert!(
            scripts.scripts().attached_binder(*id).is_some(),
            "{name}'s binder"
        );
    }
    // Script API S 2.2: an item an inventory owner in the scripts carries
    // is in its inventory, so `npc:object` finds it; one whose carrier is
    // left out isn't in the scripts.
    let inventories = scripts.scripts().inventories().unwrap();
    let mut held = 0;
    for &(carrier, item) in &carried {
        let objects = scripts.objects().borrow();
        let owner = (objects.get(carrier)).is_some_and(|o| o.kinds.has(Kinds::INVENTORY_OWNER));
        if owner && objects.get(item).is_some() {
            held += 1;
            assert_eq!(
                inventories.borrow().holder(item),
                Some(carrier),
                "item {item}"
            );
        } else if objects.get(carrier).is_none() {
            assert!(
                objects.get(item).is_none(),
                "item {item} without its carrier"
            );
        }
    }
    eprintln!(
        "carried items: {} online, {held} in a scripts owner's inventory",
        carried.len()
    );
    // The trader's supplies (new-game-supplies.md 3.2) came into his
    // inventory; his `buy_supplies` at the start destroyed all but his PDA
    // (script API S 5.6), which `npc:object` finds.
    let supplies = scripts.scripts().exec(
        "=supplies",
        b"local t = db.trader local p = t:object('device_pda') \
          return t:object_count(), p ~= nil and p:section(), t:object('wpn_pm') ~= nil",
    );
    assert_eq!(
        supplies.unwrap(),
        [
            Value::Number(1.0),
            Value::String(b"device_pda".to_vec()),
            Value::Boolean(false)
        ],
        "the trader's supplies in the scripts"
    );
    assert!(
        scripts.scripts().attached_binder(door).is_some(),
        "the door's binder"
    );
    let handle = scripts.scripts().game_object(door).unwrap();
    scripts
        .scripts()
        .exec(
            "=door",
            br#"
function door_binder(d)
  local b = d:binded_object()
  return d:name(), d:section(), d:clsid() == clsid.script_phys, rawequal(b.st, db.storage[d:id()]),
    d:mass() > 0, d:level_vertex_light(d:level_vertex_id()) <= 1
end
"#,
        )
        .unwrap();
    let state = scripts
        .scripts()
        .call("door_binder", &[Value::Object(handle)])
        .unwrap();
    assert_eq!(
        state,
        [
            Value::from("trader_door"),
            Value::from("physic_object"),
            Value::Boolean(true),
            Value::Boolean(true),
            Value::Boolean(true),
            Value::Boolean(true),
        ],
        "the door's handle and binder"
    );

    // Escape skips the intro (startup.md 6.5): the level runs.
    press(&mut input, Key::Escape);
    step(&mut app, &mut input);
    assert!(matches!(app.state(), AppState::Level { intro: None, .. }));

    // The trader's binder (`bind_monster.bind`) runs his scheme
    // `mob_trader` over `esc_trader.ltx` (trader-and-crows-scope.md 1.1):
    // a New Game starts the start chain with his talk off; it is on from
    // `new_start_intro3`, after the 5 s wait, `spinka_idle` (1.667 s) and
    // his first phrase `vstuplenie` (23.367 s), whose ends the global motion
    // channel raises (TC2).
    let trader = |app: &mut App| {
        let scripts = app.game_scripts().unwrap();
        let state = scripts.scripts().exec(
            "=trader",
            b"local t = db.trader if t == nil then return nil end \
              return db.storage[t:id()].active_section, t:is_talk_enabled(), t:clsid() == clsid.script_trader",
        );
        match state.unwrap().as_slice() {
            [Value::String(s), Value::Boolean(talk), Value::Boolean(true)] => {
                (String::from_utf8_lossy(s).into_owned(), *talk)
            }
            other => panic!("the trader's scheme: {other:?}"),
        }
    };
    let start = trader(&mut app);
    assert_eq!(start, ("mob_trader@new_start_wait".to_owned(), false));
    // #1181: with his talk off his binder's hint text is empty
    // (hud-pickup-hint.md 1.4): rule 1 gives an empty hint, a line with
    // no visible text.
    let trader_id = aim_at_trader(&mut app);
    step(&mut app, &mut input);
    step(&mut app, &mut input);
    let picked = app.level().unwrap().state().talk.picked;
    assert_eq!(
        picked,
        Some(trader_id),
        "the trader under the crosshair at the start"
    );
    assert_eq!(
        app.level().unwrap().hint(),
        Some(&PlayerHint::Text(String::new())),
        "the trader's hint with his talk off"
    );
    // Where the bound stalkers stand before the trader's start chain.
    let placed = |app: &mut App| -> Vec<[f32; 3]> {
        let objects = app.game_scripts().unwrap().objects().borrow();
        (campers.iter())
            .map(|(id, _)| {
                objects.get(*id).map_or([0.0; 3], |o| {
                    let p = o.placement[3];
                    [p[0], p[1], p[2]]
                })
            })
            .collect()
    };
    let before = placed(&mut app);
    let mut chain = vec![start];
    frame.set(33.0);
    let mut ms = 0.0;
    while ms < 40_000.0 && chain.last().unwrap().0 != "mob_trader@new_start_intro3" {
        step(&mut app, &mut input);
        ms += 33.0;
        let now = trader(&mut app);
        if *chain.last().unwrap() != now {
            eprintln!("the trader at {ms} ms: {now:?}");
            chain.push(now);
        }
    }
    frame.set(16.0);
    let sections: Vec<(&str, bool)> = chain.iter().map(|(s, t)| (s.as_str(), *t)).collect();
    assert_eq!(
        sections,
        [
            ("mob_trader@new_start_wait", false),
            ("mob_trader@new_start_intro1", false),
            ("mob_trader@new_start_intro2", false),
            ("mob_trader@new_start_intro3", true),
        ],
        "the trader's start chain"
    );
    assert!(
        ms >= 5_000.0 + 1_667.0 + 23_367.0 - 2_000.0,
        "the start chain took {ms} ms"
    );
    let scripts = app.game_scripts().unwrap();
    assert!(
        scripts.scripts().player_holds("esc_trader_hello_played"),
        "intro1 gave esc_trader_hello_played"
    );
    // #1220: some 30 s in, the bound stalkers took their jobs' logic
    // (smart-terrain-jobs.md 4.5, 6; smart-terrains.md 10.2): those of
    // `logic@esc_lager_kamp1` are at the campfire under the camp scheme.
    let mut sections = Vec::new();
    for (id, name) in &campers {
        let active = scripts.scripts().exec(
            "=camper",
            format!("local st = db.storage[{id}] return st ~= nil and st.active_section or nil")
                .as_bytes(),
        );
        let active = match active.unwrap().as_slice() {
            [Value::String(s)] => String::from_utf8_lossy(s).into_owned(),
            other => format!("{other:?}"),
        };
        sections.push((name.as_str(), active));
    }
    eprintln!("esc_lager's stalkers' active sections: {sections:?}");
    let at_campfire: Vec<&str> = (sections.iter())
        .filter(|(_, s)| s == "kamp1@esc_lager")
        .map(|&(n, _)| n)
        .collect();
    assert_eq!(
        at_campfire,
        ["esc_lager5", "esc_lager6", "esc_lager7"],
        "the campfire's stalkers under the camp scheme"
    );
    // #1522: those under a walker scheme walk their patrol paths
    // (character-paths.md 6.4, 8: `move_mgr` sets the patrol path type).
    let mut walkers = Vec::new();
    for (i, (id, name)) in campers.iter().enumerate() {
        if !sections[i].1.starts_with("walker@") {
            continue;
        }
        let objects = scripts.objects().borrow();
        let Some(o) = objects.get(*id) else {
            continue;
        };
        let path_type = o.movement.stalker.as_ref().map(|s| s.current.path_type);
        let (a, b) = (before[i], o.placement[3]);
        let moved = ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        walkers.push((name.as_str(), path_type, moved));
    }
    eprintln!("esc_lager's walkers (path type, metres moved): {walkers:?}");
    assert!(!walkers.is_empty(), "walkers among esc_lager's stalkers");
    assert!(
        (walkers.iter()).any(|&(_, path_type, moved)| path_type == Some(2) && moved > 1.0),
        "a walker walks its patrol path: {walkers:?}"
    );

    // Script API Q 2.1, 5, 8.1: the trader came online with his New Game
    // identity (character-identity.md 8: his community and rank), which the
    // ranking reads; the player has no entry. The player came online with
    // its record's (character-identity.md 7): community `actor`, rank 0.
    let relations = scripts.scripts().exec(
        "=relations",
        b"local t = db.trader actor_stats.add_to_ranking(t:id()) \
          return t:character_community(), t:character_rank(), t:team(), \
            actor_stats.get_actor_ranking(), db.actor:character_community(), \
            db.actor:character_rank()",
    );
    assert_eq!(
        relations.unwrap(),
        [
            Value::from("trader"),
            Value::Number(330.0),
            Value::Number(0.0),
            Value::Number(1.0),
            Value::from("actor"),
            Value::Number(0.0),
        ],
        "the trader's relations"
    );

    // Script API S 6: the trader comes online with his record's money, and
    // what `give_money` sets reaches the record (event 32) with the next
    // level frame.
    let money = |app: &App| {
        let level = app.level().unwrap();
        let sim = level.simulation().unwrap();
        let trader = sim.by_story_id(3).and_then(|id| sim.object(id)).unwrap();
        volya_engine::core::character_identity::trader_like(&trader.record).map(|t| t.money)
    };
    let before = money(&app).expect("the trader's money");
    let scripts = app.game_scripts().unwrap();
    let given = scripts.scripts().exec(
        "=money",
        b"db.trader:give_money(100) return db.trader:money()",
    );
    let given = match given.unwrap().as_slice() {
        [Value::Number(n)] => *n as u32,
        other => panic!("the trader's money: {other:?}"),
    };
    assert_eq!(given, before + 100, "the trader's money in the scripts");
    step(&mut app, &mut input);
    assert_eq!(money(&app), Some(given), "the record's money");

    // #1171: with his talk on, the touch Use aimed at him starts it, as
    // his use key does (use-action.md 1.2, 6.2; our design, #874).
    let trader_id = aim_at_trader(&mut app);
    step(&mut app, &mut input);
    step(&mut app, &mut input);
    let picked = app.level().unwrap().state().talk.picked;
    assert_eq!(picked, Some(trader_id), "the trader under the crosshair");
    // #1181: his binder's hint text with his talk on (hud-pickup-hint.md
    // 1.3 rule 1, 1.4).
    assert_eq!(
        app.level().unwrap().hint(),
        Some(&PlayerHint::Text("character_use".to_owned())),
        "the trader's hint with his talk on"
    );
    for pressed in [true, false] {
        input.handle(Event::TouchButton {
            button: TouchButton::Use,
            pressed,
        });
    }
    for _ in 0..5 {
        step(&mut app, &mut input);
    }
    assert!(app.talk_open(), "the touch Use starts his talk");
    press(&mut input, Key::Escape);
    for _ in 0..5 {
        step(&mut app, &mut input);
    }
    assert!(!app.talk_open(), "the quit key ends it");
    // #1182: his start dialog taken along answer 32 to
    // `esc_trader_can_leave` (trader-and-crows-scope.md 1.1; talk.md 8),
    // the questions clicked; Use ends the talk, and Use starts the next.
    let touch_use = |input: &mut Input| {
        for pressed in [true, false] {
            input.handle(Event::TouchButton {
                button: TouchButton::Use,
                pressed,
            });
        }
    };
    let talk_state = |app: &App| match app.state() {
        AppState::Level { talk, .. } => talk,
        _ => None,
    };
    input.set_screen([1024.0, 768.0]);
    touch_use(&mut input);
    for _ in 0..5 {
        step(&mut app, &mut input);
    }
    assert!(app.talk_open(), "the touch Use starts his talk again");
    let holds = |app: &mut App| {
        let scripts = app.game_scripts().unwrap();
        scripts.scripts().player_holds("esc_trader_can_leave")
    };
    let mut time = 0.0;
    for _ in 0..20 {
        if holds(&mut app) {
            break;
        }
        let Some(t) = talk_state(&app) else { break };
        let ids = app.level().unwrap().state().talk.choices;
        let k = ids.iter().position(|id| "321111".starts_with(id.as_str()));
        let q = &t.window.questions[k.unwrap_or(0)];
        let at = [q.at[0] + 20.0, q.at[1] + q.height / 2.0];
        input.handle(Event::PointerMoved { at });
        step(&mut app, &mut input);
        for pressed in [true, false] {
            time += 50.0;
            input.handle(Event::PointerButton {
                at: Some(at),
                button: MouseButton::Left,
                pressed,
                time,
            });
            step(&mut app, &mut input);
        }
        for _ in 0..3 {
            step(&mut app, &mut input);
        }
    }
    assert!(holds(&mut app), "esc_trader_can_leave given");
    if app.talk_open() {
        press(&mut input, Key::F);
        for _ in 0..5 {
            step(&mut app, &mut input);
        }
    }
    assert!(!app.talk_open(), "Use ends it");
    for _ in 0..30 {
        step(&mut app, &mut input);
    }
    assert!(
        app.level().unwrap().state().talk.talking.is_empty(),
        "both sides end"
    );
    press(&mut input, Key::F);
    for _ in 0..5 {
        step(&mut app, &mut input);
    }
    let talk = app.level().unwrap().state().talk;
    assert!(
        app.talk_open(),
        "the touch Use starts his talk after the dialog: {talk:?}"
    );
    press(&mut input, Key::Escape);
    for _ in 0..5 {
        step(&mut app, &mut input);
    }
    assert!(!app.talk_open(), "the quit key ends it again");
    let scripts = app.game_scripts().unwrap();

    // Spec L 5.2, 8: each level frame runs the door's scheduled update,
    // its binder's `update(delta)`, `delta` the frame's 16 ms.
    scripts
        .scripts()
        .exec(
            "=count",
            br#"
updates, last_delta = 0, nil
local binder = bind_physic_object.generic_physics_binder
local update = binder.update
binder.update = function(self, delta)
  if self.object:name() == "trader_door" then
    updates, last_delta = updates + 1, delta
  end
  return update(self, delta)
end
"#,
        )
        .unwrap();
    for _ in 0..10 {
        step(&mut app, &mut input);
    }
    let scripts = app.game_scripts().unwrap();
    let counted = scripts
        .scripts()
        .exec("=counted", b"return updates, last_delta")
        .unwrap();
    assert_eq!(
        counted,
        [Value::Number(10.0), Value::Number(16.0)],
        "the door's updates"
    );

    // Script API O 5, 6.1 and 10 in the app's level frames: the door
    // scheme's fast call (`close_door`) ran until the door was closed; the
    // player's use action on the door raises its `use_object` on the
    // binder's `use_callback`, as its update sets it (here wrapped to
    // record the arguments).
    assert_eq!(scripts.scripts().level_calls().unwrap(), 0);
    scripts
        .scripts()
        .exec(
            "=door_calls",
            br#"
local binder = bind_physic_object.generic_physics_binder
local use = binder.use_callback
binder.use_callback = function(self, obj, who)
  if obj:name() == "trader_door" then
    door_used = { rawequal(self, obj:binded_object()), obj:id(), who and who:id() }
  end
  return use(self, obj, who)
end
function door_calls_read()
  if not door_used then return nil end
  return door_used[1], door_used[2], door_used[3]
end
"#,
        )
        .unwrap();

    // Facing the leaf from 0.6 m in front of it, a use.
    let level = app.level_mut().unwrap();
    let leaf = level.doors().boxes()[0];
    let start = level.player().state().position;
    let k = (0..3)
        .min_by(|&a, &b| leaf.half_size[a].total_cmp(&leaf.half_size[b]))
        .unwrap();
    let mut n = leaf.axes[k];
    let side =
        |p: [f32; 3], n: [f32; 3]| (0..3).map(|i| (p[i] - leaf.centre[i]) * n[i]).sum::<f32>();
    if side(start, n) < 0.0 {
        n = n.map(|v| -v);
    }
    let d = leaf.half_size[k] + 0.6;
    let feet = [
        leaf.centre[0] + n[0] * d,
        start[1],
        leaf.centre[2] + n[2] * d,
    ];
    let h = (level.player().config).eye_height(level.player().body().box_index());
    let angles = Angles {
        yaw: (-n[0]).atan2(-n[2]),
        pitch: 0.0,
        roll: 0.0,
    };
    level.set_camera([feet[0], feet[1] + h, feet[2]], angles);
    let Some(Control::Key(use_key)) = (level.controls().bindings)
        .controls(MoveAction::Use)
        .find(|c| matches!(c, Control::Key(_)))
    else {
        panic!("a key bound to use");
    };
    step(&mut app, &mut input);
    step(&mut app, &mut input);
    assert_eq!(app.level().unwrap().crosshair().id(), Some(door));
    press(&mut input, use_key);
    step(&mut app, &mut input);
    let scripts = app.game_scripts().unwrap();
    assert_eq!(
        scripts.scripts().call("door_calls_read", &[]).unwrap(),
        [
            Value::Boolean(true),
            Value::Number(f64::from(door)),
            Value::Number(0.0),
        ],
        "the door's use callback: the binder, the door, the user"
    );

    // Script API Y (11): the door scheme's calls on the door's shell act on
    // the level's door. Its limits come back as the hinge's, seen from its
    // fixed frame element; the opening motor of its sections, (2100, −3),
    // turns the leaf from the pose it was made in.
    scripts
        .scripts()
        .exec(
            "=door_scheme",
            br#"
function door_joint(d)
  local ph_shell = d:get_physics_shell()
  local joint = ph_shell:get_joint_by_bone_name("door")
  local low, hi = 0, 0
  low, hi = joint:get_limits(low, hi, 0)
  return joint, low, hi
end
function door_scheme(d, force, velocity)
  local joint, low, hi = door_joint(d)
  joint:set_max_force_and_velocity(force, velocity, 0)
  return low, hi, joint:get_axis_angle(90)
end
function door_angle(d)
  return (door_joint(d)):get_axis_angle(90)
end
"#,
        )
        .unwrap();
    let before = app
        .level()
        .unwrap()
        .physics()
        .hinge_angle(door, "door")
        .unwrap();
    let scripts = app.game_scripts().unwrap();
    let handle = scripts.scripts().game_object(door).unwrap();
    let opened = scripts
        .scripts()
        .call(
            "door_scheme",
            &[Value::Object(handle), 2100.0.into(), (-3.0).into()],
        )
        .unwrap();
    let number = |v: &Value| match v {
        Value::Number(n) => *n as f32,
        other => panic!("not a number: {other:?}"),
    };
    let (low, high) = (number(&opened[0]), number(&opened[1]));
    assert!(
        low <= 0.0 && high > 1.0,
        "the door's limits ({low}, {high})"
    );
    // The opening motor acts as the level runs.
    for _ in 0..30 {
        step(&mut app, &mut input);
    }
    let after = app
        .level()
        .unwrap()
        .physics()
        .hinge_angle(door, "door")
        .unwrap();
    let scripts = app.game_scripts().unwrap();
    let angle = scripts
        .scripts()
        .call("door_angle", &[Value::Object(handle)])
        .unwrap();
    let angle = number(&angle[0]);
    eprintln!(
        "the door scheme: limits ({low}, {high}), the hinge from {before} to {after}, the \
         script's angle {angle}"
    );
    assert!(
        (after - before).abs() > 0.1,
        "the scripts' motor turns the door: {before} -> {after}"
    );
    assert_eq!(angle, after, "the script reads the level's hinge");

    // Script API P over the game's own portions: a give to the player
    // through the scripts' story (as a dialog's effect gives it) is the
    // level's, and the scripts see it a frame later.
    let scripts = app.game_scripts().unwrap();
    (scripts.scripts().give_to_player("esc_trader_can_leave")).unwrap();
    step(&mut app, &mut input);
    let held = {
        let portions = app.level().unwrap().info_portions().unwrap().borrow();
        portions.holds(portions.player(), "esc_trader_can_leave")
    };
    assert!(held, "the level's portions have the scripts' give");
    let scripts = app.game_scripts().unwrap();
    assert!(
        scripts.scripts().player_holds("esc_trader_can_leave"),
        "the scripts see it"
    );

    // The services as the load left them: the game type and app_ready().
    let scripts = app.game_scripts().unwrap();
    {
        let services = scripts.services().borrow();
        assert_eq!(services.game_type, GameType::Single);
        assert!(services.app_ready());
        assert_eq!(services.device.precache_frame(), 0, "the phase ended");
    }
    // Script API B over the app's systems: the scripts' console is the
    // app's (2.1, 2.5: the New Game's difficulty), and the device has the
    // frames' size and the level's camera (3.2).
    let difficulty = app.console().status("g_game_difficulty").unwrap();
    let video = app.video_mode();
    let eye = app.level().unwrap().camera().view.eye;
    let scripts = app.game_scripts().unwrap();
    let read = b"local d = device() local p = d.cam_pos \
        return get_console():get_string('g_game_difficulty'), d.width, d.height, p.x, p.y, p.z";
    let device = scripts.scripts().exec("=t", read).unwrap();
    assert_eq!(device[0], Value::from(difficulty.as_str()));
    let numbers: Vec<f32> = device[1..].iter().map(number).collect();
    let expected = [video.width as f32, video.height as f32];
    assert_eq!(numbers, [&expected[..], &eye].concat());
    // `show()` opens the app's console window (2.4), `hide()` closes it.
    (scripts.scripts().exec("=t", b"get_console():show()")).unwrap();
    step(&mut app, &mut input);
    assert!(app.console_open(), "show()");
    let scripts = app.game_scripts().unwrap();
    (scripts.scripts().exec("=t", b"get_console():hide()")).unwrap();
    step(&mut app, &mut input);
    assert!(!app.console_open(), "hide()");
    let scripts = app.game_scripts().unwrap();
    // The start callback's namespaces are loaded in the new state.
    let loaded = scripts
        .scripts()
        .exec(
            "=t",
            b"return type(rawget(_G, 'task_manager')), type(rawget(_G, 'dialog_manager'))",
        )
        .unwrap();
    assert_eq!(loaded, [Value::from("table"), "table".into()]);
    // The New Game's objects were made through the object factory (spec C
    // 6.1): `alife()` gives the `esc_lager` smart terrain's script object,
    // and the same object for the trader its binder was given. Script API
    // J 5.1, 5.3, 5.4: the smart terrain read its configuration in its
    // `STATE_Read` and was registered (`on_register`), and the campfire's
    // stalkers were registered and spawned.
    let made = scripts
        .scripts()
        .exec(
            "=t",
            b"local sim = alife() local t = sim:object('esc_lager')\n\
              local stalkers = 0\n\
              for i = 1, 65534 do\n\
                local s = sim:object(i)\n\
                if s and s:clsid() == clsid.script_stalker \
                   and string.find(s:name(), '^esc_lager') then\n\
                  stalkers = stalkers + 1\n\
                end\n\
              end\n\
              return t.registred, t.initialized, t:clsid() == clsid.smart_terrain, \
              sim:object('escape_trader'):clsid() == clsid.script_trader, stalkers",
        )
        .unwrap();
    assert_eq!(
        made,
        [
            Value::Boolean(true),
            true.into(),
            true.into(),
            true.into(),
            7.0.into()
        ]
    );
    // Script API K 7.1, 7.4 with spec J 5.3, 5.4 (#1253): a monster the
    // scripts create during play, of a New Game monster's scripted section
    // at its place, gets its script object (the shipped `se_monster`)
    // through the factory, held for the simulation's object, and `create`
    // runs its `on_before_register` (not in the simulation yet), its
    // `on_register` (the simulation running) and its `on_spawn` last.
    let monster = {
        let level = app.level().unwrap();
        let sim = level.simulation().unwrap();
        (sim.objects())
            .find(|o| {
                o.record.kind() == volya_engine_formats::object::Kind::Monster
                    && o.record.class_id.as_str().starts_with("SM_")
            })
            .map(|o| o.id)
            .expect("a scripted monster")
    };
    let scripts = app.game_scripts().unwrap();
    let code = format!(
        "local sim = alife() local model = sim:object({monster})\n\
         local calls, kept = {{}}, {{}}\n\
         for _, m in ipairs({{'on_before_register', 'on_register', 'on_spawn'}}) do\n\
           local f = se_monster.se_monster[m]\n\
           kept[m] = f\n\
           se_monster.se_monster[m] = function(self, ...)\n\
             table.insert(calls, m .. ' ' .. tostring(sim:object(self.id) ~= nil))\n\
             return f(self, ...)\n\
           end\n\
         end\n\
         local o = sim:create(model:section_name(), model.position, \
           model.m_level_vertex_id, model.m_game_vertex_id)\n\
         for m, f in pairs(kept) do se_monster.se_monster[m] = f end\n\
         return o:clsid() == model:clsid(), sim:object(o.id) == o, table.concat(calls, ', ')"
    );
    let created = scripts.scripts().exec("=t", code.as_bytes()).unwrap();
    assert_eq!(
        created,
        [
            Value::Boolean(true),
            true.into(),
            "on_before_register false, on_register true, on_spawn true".into()
        ],
        "a monster created during play"
    );
    // character-identity.md 4.1, 4.4 (#1844): a stalker the scripts create
    // by section during play, of a New Game stalker's scripted section with
    // a `character_profile` at its place, makes the specific-character
    // choice in its registration, so the shipped `se_stalker:on_register`
    // reads the chosen community; the chosen specific character is in the
    // in-use registry.
    let (stalker, profile) = {
        let level = app.level().unwrap();
        let sim = level.simulation().unwrap();
        (sim.objects())
            .find_map(|o| {
                let section = o.record.header.section.as_str();
                let profile = system.get(section, "character_profile").flatten()?;
                (o.record.class_id.as_str() == "AI_STL_S")
                    .then(|| (o.id, profile.trim().to_owned()))
            })
            .expect("a scripted stalker with a profile")
    };
    let taken = {
        let level = app.level().unwrap();
        level.simulation().unwrap().in_use().len()
    };
    let scripts = app.game_scripts().unwrap();
    let code = format!(
        "local sim = alife() local model = sim:object({stalker})\n\
         local f, read = se_stalker.se_stalker.on_register\n\
         se_stalker.se_stalker.on_register = function(self, ...)\n\
           local r = f(self, ...) read = self:community() return r\n\
         end\n\
         local o = sim:create(model:section_name(), model.position, \
           model.m_level_vertex_id, model.m_game_vertex_id)\n\
         se_stalker.se_stalker.on_register = f\n\
         return o.id, o:clsid() == model:clsid(), sim:object(o.id) == o, \
           o:profile_name(), read, o:community()"
    );
    let created = scripts.scripts().exec("=t", code.as_bytes()).unwrap();
    let id = number(&created[0]) as u16;
    assert_eq!(
        created[1..4],
        [Value::Boolean(true), true.into(), profile.as_str().into()],
        "a stalker created during play, of its section's profile"
    );
    assert!(
        matches!(&created[4], Value::String(s) if !s.is_empty()) && created[4] == created[5],
        "the community its on_register read {:?}, then {:?}",
        created[4],
        created[5]
    );
    let level = app.level().unwrap();
    let sim = level.simulation().unwrap();
    let chosen = sim
        .object(id)
        .and_then(|o| volya_engine::core::character_identity::trader_like(&o.record))
        .map(|t| t.specific_character.to_string())
        .expect("the stalker's Trader-like block");
    assert!(
        !chosen.is_empty() && sim.in_use().contains(&chosen),
        "specific character {chosen:?} chosen and in use"
    );
    assert!(sim.in_use().len() <= taken + 1, "one id taken at most");
    eprintln!(
        "scripts: startup {startup_ms:.1} ms, game scripts' pool {} K; the New Game's frames \
         with calls into scripts {script_ms:.1} ms, the pool after it {} K",
        startup_pool / 1024,
        new_game_pool / 1024
    );
}
