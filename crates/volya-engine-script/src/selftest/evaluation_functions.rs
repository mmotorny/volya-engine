// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! `cef_storage:evaluate` (script API X 12) over the evaluation functions
//! (docs/behavior/evaluation-functions.md) on every target: the store of
//! `ef_storage()` with 24 synthetic files, the online forms over a stalker,
//! a rifle and a dog of our own, the simulation forms over monsters of our
//! own.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::config::PathAliases;
use volya_engine_core::console::{Console, ConsoleFiles};
use volya_engine_core::evaluation_functions::FILES;
use volya_engine_formats::evaluation_function::EvaluationFunctionFile;
use volya_engine_formats::ltx;
use volya_engine_formats::model::transform;

use super::ensure;
use super::files::{FSGAME, Tree};
use super::game_object::data;
use super::services::run;
use crate::files::FileSystem;
use crate::game_object::{GameObjects, ObjectClass};
use crate::loader::{Prefix, Scripts};
use crate::services::EngineServices;
use crate::{ErrorKind, Value};

/// The alias of the files (gog-install-additions.md 2).
pub(super) const GAME_AI: &[u8] = b"$game_ai$ = true | false| $game_data$ | ai\\\r\n";

/// The aliases of the test's `fsgame.ltx`, with [`GAME_AI`].
pub(super) fn aliases() -> Result<PathAliases, String> {
    PathAliases::parse(&[FSGAME, GAME_AI].concat(), "").map_err(|e| e.to_string())
}

/// The 24 files (6), in the tree: `WeaponEffectiveness` of its inputs
/// (24, 43 with 12 classes, 0 with 3) whose value at index *k* is *k*;
/// every other of one input, function 27 with 2 classes, both values its
/// own number.
pub(super) fn files() -> Vec<(String, Vec<u8>)> {
    (FILES.iter().enumerate())
        .map(|(k, name)| {
            let own = 61 + k as u32;
            let file = if k == 0 {
                let values = (0..432).map(|i| i as f32).collect();
                let inputs = [(12, 24), (12, 43), (3, 0)];
                EvaluationFunctionFile::of_one_pattern(&inputs, own, (1.0, 100.0), values)
            } else {
                let values = vec![own as f32; 2];
                EvaluationFunctionFile::of_one_pattern(&[(2, 27)], own, (0.0, 100.0), values)
            };
            let path = format!("gamedata/ai/{}", name.replace('\\', "/")).to_ascii_lowercase();
            (path, file.to_bytes())
        })
        .collect()
}

const SYSTEM: &str = concat!(
    "[ranks_properties]\r\ndispersion_novice_k = 1.0\r\ndispersion_experienced_k = 0.1\r\n[stalker]\r\nef_creature_type = 17\r\npanic_threshold = 0\r\nmovement_speeds = stalker_movement_speeds\r\ndisp_walk_stand = 8\r\ndisp_walk_crouch = 4\r\ndisp_run_stand = 14\r\ndisp_run_crouch = 6\r\ndisp_stand_stand = 4\r\ndisp_stand_crouch = 2\r\ndisp_stand_stand_zoom = 1.5\r\ndisp_stand_crouch_zoom = 1.25\r\nweapon_min_queue_size_far = 1\r\nweapon_max_queue_size_far = 6\r\nweapon_min_queue_interval_far = 500\r\nweapon_max_queue_interval_far = 1000\r\nweapon_min_queue_size_medium = 4\r\nweapon_max_queue_size_medium = 6\r\nweapon_min_queue_interval_medium = 500\r\nweapon_max_queue_interval_medium = 750\r\nweapon_min_queue_size_close = 4\r\nweapon_max_queue_size_close = 10\r\nweapon_min_queue_interval_close = 300\r\nweapon_max_queue_interval_close = 500\r\n",
    movement_speeds!(),
    "[wpn_ak74]\r\nef_main_weapon_type = 2\r\nef_weapon_type = 6\r\n\
    [dog]\r\nclass = AI_DOG_R\r\npanic_threshold = 0.1\r\nef_creature_type = 6\r\nef_weapon_type = 2\r\n\
    ef_detector_type = 1\r\nMaxHealthValue = 40\r\neye_range = 30\r\n\
    [medkit]\r\nclass = II_MEDKI\r\n\
    [smart]\r\nclass = SMRTZONE\r\n\
    [human]\r\nclass = AI_STL_S\r\nef_creature_type = 17\r\n"
);

const STALKER: u16 = 1;
const RIFLE: u16 = 2;
const DOG: u16 = 3;

struct State {
    s: Scripts,
    services: Rc<RefCell<EngineServices>>,
}

/// A state with the action planner (`ef_storage()`) and the simulation
/// objects registered over `tree`: a stalker with a rifle at the origin
/// and a dog 10 m away, online, with health 1 of 1 and 0.5.
fn state_over(tree: Tree) -> Result<State, String> {
    let tree = Rc::new(tree);
    let aliases = aliases()?;
    let mut s = Scripts::new(tree.clone(), &aliases, Prefix::Default).map_err(|e| e.message)?;
    let console = Console::new(ConsoleFiles {
        default_controls: Vec::new(),
        presets: Default::default(),
    });
    let system = ltx::parse(SYSTEM.as_bytes()).map_err(|e| e.to_string())?;
    let services = Rc::new(RefCell::new(EngineServices::new(console, system.clone())));
    s.register_engine_services(Rc::clone(&services))
        .map_err(|e| e.message)?;
    let files = Rc::new(RefCell::new(FileSystem::new(
        tree,
        aliases,
        Rc::new(system.clone()),
        Rc::new(system),
    )));
    s.register_configuration_and_files(Rc::clone(&files), Rc::clone(&services))
        .map_err(|e| e.message)?;
    let objects = Rc::new(RefCell::new(GameObjects::new()));
    s.register_game_object_basics(Rc::clone(&objects), Rc::clone(&services), files)
        .map_err(|e| e.message)?;
    s.register_data_streams(Rc::clone(&services))
        .map_err(|e| e.message)?;
    s.register_simulation_objects().map_err(|e| e.message)?;
    s.register_action_planner().map_err(|e| e.message)?;
    let shared = Rc::clone(&objects);
    s.lua_mut()
        .register_object_function("obj", move |args| {
            let Some(Value::Number(id)) = args.first() else {
                return Ok(None);
            };
            Ok(shared.borrow().get(*id as u16).and_then(|o| o.handle()))
        })
        .map_err(|e| e.message)?;
    s.load_globals().map_err(|e| e.message)?;
    let mut dog = data(DOG, "dog", "dog", "AI_DOG_R");
    dog.placement = transform([6.0, 0.0, 8.0], [0.0; 3]);
    dog.health = Some(0.5);
    let mut stalker = data(STALKER, "wolf", "stalker", "AI_STL_S");
    stalker.health = Some(1.0);
    let spawned = [
        (ObjectClass::Named("CAI_Stalker"), stalker),
        (
            ObjectClass::Named("CWeaponAK74"),
            data(RIFLE, "", "wpn_ak74", "WP_AK74"),
        ),
        (ObjectClass::Named("CAI_Dog"), dog),
    ];
    for (class, data) in spawned {
        s.spawn_engine_object(class, data)
            .map_err(|e| e.to_string())?;
    }
    Ok(State { s, services })
}

fn tree(files: Vec<(String, Vec<u8>)>) -> Tree {
    let mut tree = Tree(Default::default());
    tree.0
        .insert("gamedata/scripts/_g.script".into(), Vec::new());
    tree.0.extend(files);
    tree
}

fn state() -> Result<State, String> {
    state_over(tree(files()))
}

/// The online forms (8.7).
pub(super) fn online() -> Result<(), String> {
    let mut t = state()?;
    run(
        &mut t.s,
        "8.7 online",
        r#"
local ef = ef_storage()
local wolf, rifle, dog = obj(1), obj(2), obj(3)
-- 24: the rifle's 6 → 5; 43: the dog's own 2 → 1; 10 m → 1.
eq(ef:evaluate("WeaponEffectiveness", wolf, dog, rifle, dog), (5 * 12 + 1) * 3 + 1, "61")
eq(ef:evaluate("Distance", wolf, dog, rifle, rifle), 10, "0")
eq(ef:evaluate("PersonalCreatureType", wolf, dog, rifle, rifle), 17, "23")
eq(ef:evaluate("PersonalWeaponType", wolf, dog, rifle, rifle), 6, "24 of the item")
eq(ef:evaluate("PersonalHealth", dog, wolf, rifle, rifle), 0.5, "21")
eq(ef:evaluate("PersonalMorale", wolf, dog, rifle, rifle), 66, "22")
eq(ef:evaluate("PersonalAccuracy", wolf, dog, rifle, rifle), 25, "25")
eq(ef:evaluate("PersonalIntelligence", wolf, dog, rifle, rifle), 25, "26")
eq(ef:evaluate("PersonalRelation", wolf, dog, rifle, rifle), 0, "27")
eq(ef:evaluate("CreatureEffectiveness", wolf, dog, rifle, rifle), 62, "62")
eq(ef:evaluate("BirthSpeed", wolf, dog, rifle, rifle), 84, "84")
eq(ef:evaluate("weaponeffectiveness", wolf, dog, rifle, rifle), 0, "letter case matters")
eq(ef:evaluate("NoSuchFunction", wolf), 0, "an unknown name")
eq(ef:evaluate("PersonalCreatureType", rifle), 0, "a member that is not living")
eq(ef:evaluate("Distance", wolf, rifle), 0, "an enemy that is not living")
eq(pcall(ef.evaluate, ef, "Distance"), false, "no member: no form")
"#,
    )?;
    // An online form with fewer than four objects reads through none
    // (8.7): fatal.
    let result = t.s.exec(
        "=fatal",
        b"ef_storage():evaluate(\"Distance\", obj(1), obj(3), obj(2))",
    );
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("no enemy's item: {result:?}"),
    )
}

/// An online object asked a kind it has no answer for fails a check with
/// the kind's text and its class id (5.3).
pub(super) fn online_no_answer() -> Result<(), String> {
    let mut t = state()?;
    let result = t.s.exec(
        "=anomaly",
        b"ef_storage():evaluate(\"EnemyAnomalyType\", obj(1), obj(3), obj(2), obj(2))",
    );
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("no anomaly type: {result:?}"),
    )?;
    log_has(
        &t,
        &[
            "[error]Expression    : false",
            "[error]Description   : Invalid anomaly type request, virtual function is not \
             properly overridden!",
            "[error]Arguments     : AI_DOG_R",
        ],
    )
}

/// Each of `lines` is in the log.
fn log_has(t: &State, lines: &[&str]) -> Result<(), String> {
    let log = t.services.borrow().console.log().join("\n");
    for line in lines {
        ensure(log.contains(line), || {
            format!("no {line:?} in the log:\n{log}")
        })?;
    }
    Ok(())
}

/// The simulation forms (8.7) over monsters of our own.
pub(super) fn simulation() -> Result<(), String> {
    let mut t = state()?;
    let made =
        t.s.exec(
            "=make",
            b"dog = cse_alife_monster_base(\"dog\") medkit = cse_alife_item(\"medkit\") \
              smart = cse_alife_smart_zone(\"smart\") \
              human = cse_alife_human_stalker(\"human\") return dog",
        )
        .map_err(|e| e.message)?;
    let Some(Value::Object(dog)) = made.first() else {
        return Err(format!("made {made:?}"));
    };
    let record = super::simulation_objects::flesh_record(7, 0.25)?;
    t.s.set_simulation_state(*dog, record)
        .map_err(|e| e.message)?;
    run(
        &mut t.s,
        "8.7 simulation",
        r#"
local ef = ef_storage()
eq(ef:evaluate("PersonalCreatureType", dog), 6, "23")
eq(ef:evaluate("PersonalHealth", dog), 0.25, "21: the creature's health")
eq(ef:evaluate("PersonalMorale", dog), 100, "22")
eq(ef:evaluate("PersonalAccuracy", dog), 25, "25")
eq(ef:evaluate("ItemDeterioration", dog, dog, medkit), 0, "3: the item's value 0")
eq(ef:evaluate("PersonalEyeRange", dog), 30, "30")
eq(ef:evaluate("PersonalMaxHealth", dog), 40, "31")
eq(ef:evaluate("PersonalCreatureType", medkit), 0, "not scheduled")
eq(pcall(ef.evaluate, ef, "Distance", dog, obj(3)), false, "mixed forms")
-- A human answers its detector type through the item: a creature given
-- as the item (5.3, unestablished).
local ok, e = pcall(ef.evaluate, ef, "DetectorType", human, dog, dog)
eq(ok, false, "9 of a creature item")
eq(string.find(e, "(#1837)", 1, true) ~= nil, true, "9 of a creature item: " .. e)
"#,
    )?;
    // A smart zone has no scheduled answers (5.3).
    let result = t.s.exec(
        "=smart",
        b"ef_storage():evaluate(\"PersonalCreatureType\", smart)",
    );
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("a smart zone's creature type: {result:?}"),
    )?;
    log_has(
        &t,
        &[
            "[error]Description   : Invalid alife creature type request, virtual function is \
             not properly overloaded!",
            "[error]Arguments     : SMRTZONE",
        ],
    )?;
    let mut t = state()?;
    t.s.exec("=make", b"dog = cse_alife_monster_base(\"dog\")")
        .map_err(|e| e.message)?;
    // A creature asked its anomaly type (5.3).
    let result = t.s.exec(
        "=anomaly",
        b"ef_storage():evaluate(\"EnemyAnomalyType\", dog, dog)",
    );
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("no anomaly type: {result:?}"),
    )?;
    log_has(
        &t,
        &[
            "[error]Expression    : false",
            "[error]Description   : Invalid alife anomaly type request, virtual function is \
             not properly overloaded!",
            "[error]Arguments     : AI_DOG_R",
        ],
    )
}

/// A missing file writes its log line and is fatal at the first
/// `ef_storage()` (3.1).
pub(super) fn missing_file() -> Result<(), String> {
    let mut files = files();
    files.remove(5);
    let mut t = state_over(tree(files))?;
    let result = t.s.exec("=missing", b"ef_storage()");
    ensure(
        matches!(&result, Err(e) if e.kind == ErrorKind::Fatal),
        || format!("missing file: {result:?}"),
    )?;
    log_has(
        &t,
        &[
            "! Evaluation function : File not found \"gamedata\\ai\\common\\victoryprobability.efd\"",
            "[error]Expression    : assertion failed",
            "[error]Description   : false\n",
        ],
    )
}
