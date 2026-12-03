// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/smart-terrain-jobs.md's engine part on every target, one
//! check per section, over the stalker of the relations' checks
//! ([`super::relations::records`]) online with its stalker planner, the
//! simulation's game graph and patrol path ([`super::simulation`]) and a
//! smart terrain whose script methods are the test's.

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::config::PathAliases;
use volya_engine_core::console::{Console, ConsoleFiles};
use volya_engine_core::simulation::graph::Graph;
use volya_engine_core::simulation::{AlifeConfig, NO_ID, Simulation};
use volya_engine_core::switching::SwitchDistances;
use volya_engine_formats::ltx;
use volya_engine_formats::model::transform;

use super::ensure;
use super::files::{FSGAME, Tree};
use super::relations::{STALKER, SYSTEM, records};
use super::services::run;
use super::simulation::{graph, paths, smart_terrain};
use crate::Error;
use crate::files::FileSystem;
use crate::game_object::movement::StalkerParts;
use crate::game_object::{GameObjects, ObjectClass, SpawnData};
use crate::loader::{Prefix, Scripts};
use crate::object_factory::class_id;
use crate::services::EngineServices;
use crate::simulation::AlifeSimulator;
use crate::stalker_planner::{
    ACTION_ALIFE_PLANNER, ACTION_SMART_TERRAIN_TASK, ACTION_SOLVE_ZONE_PUZZLE,
};
use crate::story::Story;

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("5.1 stalkers", stalkers),
    ("5.1 a smart terrain without a task", no_task),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("smart-terrain jobs {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The New Game's start, game ms (offline-simulation.md 8.3).
const START: u64 = 63_471_533_400_000;

/// The stalker's `smart_terrain_choose_interval`, game ms.
const INTERVAL: u64 = 15 * 60 * 1000;

/// The test's smart-terrain methods, set on the engine class the
/// simulation's views have: `accepts` decides `enabled`, `point` is the
/// point of `walk` the task names (nil for no task); `calls` notes
/// `register_npc` and `task`.
const METHODS: &str = r#"
calls = {}
accepts = false
point = 0
local z = cse_alife_smart_zone
z.enabled = function(self, obj) return accepts end
z.suitable = function(self, obj) return 1 end
z.register_npc = function(self, obj)
  table.insert(calls, "register_npc " .. self.id .. " " .. obj.id)
end
z.task = function(self, obj)
  table.insert(calls, "task " .. obj.id)
  if point == nil then return nil end
  return CALifeSmartTerrainTask("walk", point)
end
function taken() local c = table.concat(calls, ", ") calls = {} return c end
"#;

struct State {
    s: Scripts,
    objects: Rc<RefCell<GameObjects>>,
    services: Rc<RefCell<EngineServices>>,
    alife: Rc<RefCell<AlifeSimulator>>,
    terrain: u16,
}

impl State {
    fn lua(&mut self, name: &str, body: &str) -> Result<(), String> {
        run(&mut self.s, name, body)
    }

    /// The think step (stalker-planner.md 5.2) at clock `ms` and game time
    /// `game_ms`.
    fn think(&mut self, ms: u64, game_ms: u64) -> Result<(), Error> {
        self.services.borrow_mut().device.frame(ms, 0.0, false);
        self.objects.borrow_mut().game_time = game_ms;
        self.s.think_step(STALKER)
    }

    fn taken(&mut self) -> Result<String, String> {
        let r = self.s.exec("=taken", b"return taken()").map_err(message)?;
        Ok(r.first()
            .and_then(crate::Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    /// The stalker's smart-terrain id and time of its last look.
    fn simulation_side(&self) -> (u16, u64) {
        let a = self.alife.borrow();
        let o = a.simulation.as_ref().and_then(|s| s.object(STALKER));
        let terrain =
            (o.and_then(|o| o.record.object.monster_like())).map_or(0, |m| m.smart_terrain_id);
        let look = o.and_then(|o| o.travel.as_ref()).map_or(0, |t| t.last_look);
        (terrain, look)
    }

    /// The alife planner's current action.
    fn alife_action(&self) -> Option<u32> {
        let root = self.s.motivation_manager(STALKER)?;
        let alife = (self.s.with_planner(root, |p| {
            (p.actions.iter())
                .find(|a| a.id == ACTION_ALIFE_PLANNER)
                .map(|a| a.object)
        }))??;
        self.s.with_planner(alife, |p| p.current_action_id())?
    }

    fn parts(&self) -> Option<StalkerParts> {
        let objects = self.objects.borrow();
        objects.get(STALKER)?.movement.stalker.clone()
    }
}

fn message(e: Error) -> String {
    e.message
}

/// The relations' records and a smart terrain in a running simulation,
/// the stalker online with its root, and [`METHODS`] run.
fn state() -> Result<State, String> {
    let tree = Rc::new(Tree(
        [("gamedata/scripts/_g.script".to_owned(), Vec::new())]
            .into_iter()
            .collect(),
    ));
    let aliases = PathAliases::parse(FSGAME, "").map_err(|e| e.to_string())?;
    let mut s = Scripts::new(tree.clone(), &aliases, Prefix::Default).map_err(message)?;
    let console = Console::new(ConsoleFiles {
        default_controls: Vec::new(),
        presets: Default::default(),
    });
    let text = format!("{SYSTEM}[smart]\r\nclass = SMRTTRRN\r\n");
    let system = ltx::parse(text.as_bytes()).map_err(|e| e.to_string())?;
    let services = Rc::new(RefCell::new(EngineServices::new(console, system.clone())));
    s.register_engine_services(Rc::clone(&services))
        .map_err(message)?;
    let game = ltx::parse(b"[story_ids]\r\n[spawn_story_ids]\r\n").map_err(|e| e.to_string())?;
    let files = Rc::new(RefCell::new(FileSystem::new(
        tree,
        aliases,
        Rc::new(system.clone()),
        Rc::new(game),
    )));
    s.register_configuration_and_files(Rc::clone(&files), Rc::clone(&services))
        .map_err(message)?;
    let objects = Rc::new(RefCell::new(GameObjects::new()));
    s.register_game_object_basics(Rc::clone(&objects), Rc::clone(&services), files)
        .map_err(message)?;
    s.register_story(Rc::new(RefCell::new(Story::new())), Rc::default())
        .map_err(message)?;
    let alife = Rc::new(RefCell::new(AlifeSimulator::new()));
    s.register_simulation(Rc::clone(&alife)).map_err(message)?;
    s.register_simulation_objects().map_err(message)?;
    s.register_action_planner().map_err(message)?;
    s.load_globals().map_err(message)?;
    let mut sim = Simulation::new(
        Graph::new(graph()),
        paths(),
        AlifeConfig {
            distances: SwitchDistances::of(150.0, 0.1),
            objects_per_update: 10,
            stay_after_death: 0,
        },
    );
    sim.load(records("esc_stalker"), &system)
        .map_err(|e| e.to_string())?;
    let terrain = sim.take_id().map_err(|e| e.to_string())?;
    sim.register_created(smart_terrain(terrain), None, &system)
        .map_err(|e| e.to_string())?;
    alife.borrow_mut().simulation = Some(sim);
    objects.borrow_mut().game_time = START;
    let data = SpawnData {
        id: STALKER,
        name: b"stalker".to_vec(),
        section: b"stalker".to_vec(),
        class_id: class_id(b"AI_STL_S"),
        story_id: -1,
        custom_data: Vec::new(),
        parent: None,
        placement: transform([0.0; 3], [0.0; 3]),
        level_vertex: 5,
        game_vertex: 0,
        health: Some(1.0),
        server: None,
    };
    s.spawn_engine_object(ObjectClass::Named("CAI_Stalker"), data)
        .map_err(|e| e.error.message)?;
    let mut t = State {
        s,
        objects,
        services,
        alife,
        terrain,
    };
    t.lua("methods", METHODS)?;
    Ok(t)
}

/// 5.1: property 5 runs the smart-terrain choice; without a smart terrain
/// the alife planner takes action 5, with one action 4, which sets the
/// stalker's states, sight and hand, asks for the task and heads for its
/// point: a level path on the task's game vertex, a game path otherwise;
/// from 30,000 ms after its start the hand straps.
pub fn stalkers() -> Result<(), String> {
    let mut t = state()?;
    let think = |t: &mut State, ms, game_ms| {
        t.think(ms, game_ms)
            .map_err(|e| format!("{e:?}; {:?}", t.s.take_failures()))
    };
    // None accepts: the look's time is recorded, action 5.
    think(&mut t, 10_000, START)?;
    ensure(t.simulation_side() == (NO_ID, START), || {
        format!("none accepts: {:?}", t.simulation_side())
    })?;
    ensure(t.alife_action() == Some(ACTION_SOLVE_ZONE_PUZZLE), || {
        format!("none accepts: action {:?}", t.alife_action())
    })?;
    ensure(t.taken()?.is_empty(), || "no smart terrain asked".into())?;
    // Before the interval has passed no look: still none.
    t.lua("accepting", "accepts = true")?;
    think(&mut t, 10_050, START + INTERVAL - 1)?;
    ensure(t.simulation_side().0 == NO_ID, || {
        "a look before the interval".into()
    })?;
    // The next look joins, and action 4 asks for the task at once.
    think(&mut t, 10_100, START + INTERVAL)?;
    let terrain = t.terrain;
    ensure(t.simulation_side() == (terrain, 0), || {
        format!("joined: {:?}", t.simulation_side())
    })?;
    let calls = t.taken()?;
    ensure(
        calls == format!("register_npc {terrain} {STALKER}, task {STALKER}"),
        || format!("joining and the task: {calls}"),
    )?;
    ensure(t.alife_action() == Some(ACTION_SMART_TERRAIN_TASK), || {
        format!("with a smart terrain: action {:?}", t.alife_action())
    })?;
    let p = t.parts().ok_or("no stalker parts")?;
    let r = &p.request;
    let target = &r.target;
    ensure(
        (
            target.path_type,
            r.dest_level_vertex,
            r.desired_position,
            r.desired_position_set,
        ) == (1, Some(5), [0.0; 3], true),
        || format!("on the task's game vertex: {r:?}"),
    )?;
    ensure(
        (
            target.body_state,
            target.movement_type,
            target.mental_state,
            r.detail_path_type,
            r.desired_direction_set,
        ) == (1, 0, 1, 0, false),
        || format!("the states: {r:?}"),
    )?;
    ensure(
        (p.sight.sight_type, p.sight.a, p.sight.b) == (1, false, false),
        || format!("the sight: {:?}", p.sight),
    )?;
    let hand = p.object_target.as_ref().map(|o| (o.action, o.object));
    ensure(hand == Some((8, None)), || format!("the hand: {hand:?}"))?;
    // A task on another game vertex: a game path to it.
    t.lua("elsewhere", "point = 2")?;
    think(&mut t, 10_200, START + INTERVAL)?;
    let r = t.parts().ok_or("no stalker parts")?.request;
    ensure(
        (r.target.path_type, r.dest_game_vertex) == (0, Some(3)),
        || format!("on another game vertex: {r:?}"),
    )?;
    // 30,000 ms after the start: strapped (no best weapon here).
    think(&mut t, 40_099, START + INTERVAL)?;
    let hand = (t.parts().and_then(|p| p.object_target)).map(|o| o.action);
    ensure(hand == Some(8), || format!("before 30 s: {hand:?}"))?;
    think(&mut t, 40_100, START + INTERVAL)?;
    let hand = (t.parts().and_then(|p| p.object_target)).map(|o| (o.action, o.object));
    ensure(hand == Some((9, None)), || format!("from 30 s: {hand:?}"))
}

/// 3.2, 5.1: a smart terrain that gives no task reads through no object.
pub fn no_task() -> Result<(), String> {
    let mut t = state()?;
    t.lua("no task", "accepts = true point = nil")?;
    match t.think(10_000, START) {
        Err(e) if e.message.contains("the smart terrain gave no task") => Ok(()),
        other => Err(format!("{other:?}, want the read through no object")),
    }
}
