// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/smart-terrains.md's engine part on every target: the
//! job-online value and switching (9), over the relations' records
//! ([`super::relations::records`]) in a running simulation, a dog's server
//! object made from a script entry of our own whose class replaces the
//! switch predicates by its job-online value as the shipped monster class
//! does (offline-simulation.md 6.5.4).

use std::cell::RefCell;
use std::rc::Rc;

use volya_engine_core::config::PathAliases;
use volya_engine_core::console::{Console, ConsoleFiles};
use volya_engine_core::simulation::graph::Graph;
use volya_engine_core::simulation::{AlifeConfig, Changes, Simulation};
use volya_engine_core::switching::SwitchDistances;
use volya_engine_formats::ltx;
use volya_engine_formats::object::FLAG_PLAYER;

use super::ensure;
use super::files::{FSGAME, Tree};
use super::relations::{SYSTEM, records};
use super::services::run;
use super::simulation::{graph, paths};
use crate::Error;
use crate::Value;
use crate::files::FileSystem;
use crate::game_object::GameObjects;
use crate::loader::{Common, Prefix, Scripts};
use crate::services::EngineServices;
use crate::simulation::AlifeSimulator;
use crate::story::Story;

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[("9 the job-online value and switching", switching)];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("smart terrains {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The dog of the relations' records.
const DOG: u16 = 3;

/// The registrator and the dog's class: a server class over the engine's
/// monster whose predicates are its job-online value while set, the
/// engine's otherwise; `calls` notes each predicate asked.
const SCRIPTS: &[(&str, &str)] = &[
    (
        "job_registrator.script",
        r#"function register(f) f:register("CAI_Dog", "job_dog.dog", "SM_JOBDG", "job_dog") end"#,
    ),
    (
        "job_dog.script",
        r#"
calls = {}
class "dog" (cse_alife_monster_base)
function dog:__init(section) super(section) self.job_online = nil end
function dog:can_switch_online()
  table.insert(calls, "on " .. self.id)
  if self.job_online ~= nil then return self.job_online end
  return cse_alife_monster_base.can_switch_online(self)
end
function dog:can_switch_offline()
  table.insert(calls, "off " .. self.id)
  if self.job_online ~= nil then return not self.job_online end
  return cse_alife_monster_base.can_switch_offline(self)
end
function taken() local c = table.concat(calls, ", ") calls = {} return c end
"#,
    ),
];

struct State {
    s: Scripts,
    alife: Rc<RefCell<AlifeSimulator>>,
}

impl State {
    fn lua(&mut self, name: &str, body: &str) -> Result<(), String> {
        run(&mut self.s, name, body)
    }

    fn taken(&mut self) -> Result<String, String> {
        let r = (self.s)
            .exec("=taken", b"return job_dog.taken()")
            .map_err(message)?;
        Ok(r.first()
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    /// The scripts' predicates handed over, then a switch pass; whether
    /// the dog is online after it.
    fn pass(&mut self) -> Result<bool, String> {
        (self.s.scripted_switching()).map_err(|f| f.error.message)?;
        let mut a = self.alife.borrow_mut();
        let sim = a.simulation.as_mut().ok_or("no simulation")?;
        let mut changes = Changes::default();
        (sim.switch_pass(0, 5, &mut changes)).map_err(|e| e.to_string())?;
        Ok(sim.object(DOG).ok_or("no dog")?.online)
    }
}

fn message(e: Error) -> String {
    e.message
}

/// The relations' records in a running simulation, the dog 1,000 m from
/// the player with its server object made from [`SCRIPTS`]' entry.
fn state() -> Result<State, String> {
    let mut files: std::collections::HashMap<String, Vec<u8>> = SCRIPTS
        .iter()
        .map(|(n, t)| (format!("gamedata/scripts/{n}"), t.as_bytes().to_vec()))
        .collect();
    files.insert("gamedata/scripts/_g.script".to_owned(), Vec::new());
    let tree = Rc::new(Tree(files.into_iter().collect()));
    let aliases = PathAliases::parse(FSGAME, "").map_err(|e| e.to_string())?;
    let mut s = Scripts::new(tree.clone(), &aliases, Prefix::Default).map_err(message)?;
    let console = Console::new(ConsoleFiles {
        default_controls: Vec::new(),
        presets: Default::default(),
    });
    let text = format!("{SYSTEM}[job_dog]:travel\r\nclass = SM_JOBDG\r\nspecies = dog\r\n");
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
    s.load_globals().map_err(message)?;
    let common = Common {
        class_registrators: vec!["job_registrator.register".to_owned()],
        scripts: Vec::new(),
        game_type_function: None,
    };
    s.call_class_registrators(&common).map_err(message)?;
    let mut sim = Simulation::new(
        Graph::new(graph()),
        paths(),
        AlifeConfig {
            distances: SwitchDistances::of(150.0, 0.1),
            objects_per_update: 10,
            stay_after_death: 0,
        },
    );
    let mut records = records("esc_stalker");
    // The player fixes the current level (offline-simulation.md 6.1).
    records[0].header.flags |= FLAG_PLAYER;
    let dog = &mut records[usize::from(DOG)];
    dog.header.section = "job_dog".into();
    dog.header.position = [1_000.0, 0.0, 0.0];
    let dog = dog.clone();
    sim.load(records, &system).map_err(|e| e.to_string())?;
    alife.borrow_mut().simulation = Some(sim);
    (s.server_object_for(&system, &dog)).map_err(|f| f.error.message)?;
    Ok(State { s, alife })
}

/// 9: the switch pass takes the scripted class's predicates, asked in the
/// rule's order (offline-simulation.md 6.5.3): a member whose job-online
/// value is true comes online whatever its distance, one whose value is
/// false goes offline and stays so; unset, the engine's predicates and the
/// distance decide. Objects of engine classes are not asked.
pub fn switching() -> Result<(), String> {
    let mut t = state()?;
    // Unset: on, then off; 1,000 m away it stays offline.
    ensure(!t.pass()?, || "unset: online".into())?;
    let calls = t.taken()?;
    ensure(calls == "on 3, off 3", || format!("unset: {calls}"))?;
    // True: online at once.
    t.lua("true", "alife():object(3).job_online = true")?;
    ensure(t.pass()?, || "true: offline".into())?;
    let calls = t.taken()?;
    ensure(calls == "on 3, off 3", || format!("true: {calls}"))?;
    // False while online: off, then on; it goes offline.
    t.lua("false", "alife():object(3).job_online = false")?;
    ensure(!t.pass()?, || "false: online".into())?;
    let calls = t.taken()?;
    ensure(calls == "off 3, on 3", || format!("false online: {calls}"))?;
    // False while offline: on alone.
    ensure(!t.pass()?, || "false: online again".into())?;
    let calls = t.taken()?;
    ensure(calls == "on 3", || format!("false offline: {calls}"))
}
