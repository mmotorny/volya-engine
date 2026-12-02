// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Script API X 12's `cef_storage` and its `evaluate` over the evaluation
//! functions (docs/behavior/evaluation-functions.md, CH-16; section
//! numbers are its): the store made at the first `ef_storage()` (3.2,
//! script API W 10) with the 24 files of `$game_ai$` (3.1), the eight
//! forms of `evaluate` (8.7), and the objects' answers the primary
//! functions read (5.2, 5.3): the online objects' from [`GameObjects`],
//! the simulation objects' from the [`SimulationObject`]s given.
//!
//! What is left to other issues:
//! - TODO(#1837): the weapon type of an object the simulation schedules
//!   given as a simulation item, and a creature's detector type so (5.3).
//! - TODO(#1797): the answers this module doesn't hold yet (each raises
//!   an error naming the issue).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use volya_engine_core::config::{Config, value};
use volya_engine_core::evaluation_functions::{
    self as ef, FILES, Objects, Personal, Preferences, Role, Set, Store, TypeKind,
};
use volya_engine_formats::cp1251;
use volya_engine_formats::object::Object;

use super::members::Handle;
use super::{Context, GameObject, GameObjects, Kinds, ObjectClass};
use crate::Value;
use crate::classes::{EngineClass, Objects as Parts, Operand};
use crate::files::FileSystem;
use crate::object_factory::id_text;
use crate::services::{EngineServices, Fatal, report_fatal};
use crate::simulation_objects::SimulationObject;
use crate::simulation_objects::classes::derives;

/// A `cef_storage`'s part: the store of evaluation functions (12), made at
/// the first `ef_storage()`.
#[derive(Clone, Debug, Default)]
pub struct EvaluationFunctions {
    pub store: Rc<RefCell<Option<Store>>>,
}

/// The alias the files are found under (3.1).
const GAME_AI: &str = "$game_ai$";

fn fatal(
    services: &RefCell<EngineServices>,
    flag: &RefCell<Option<String>>,
    description: &str,
    argument: &str,
) -> String {
    failed_check(services, flag, "fatal error", description, argument)
}

/// A failed check's report (CL 3.8) with these rows; an empty `argument`
/// has no row.
fn failed_check(
    services: &RefCell<EngineServices>,
    flag: &RefCell<Option<String>>,
    expression: &str,
    description: &str,
    argument: &str,
) -> String {
    let arguments: &[&str] = if argument.is_empty() {
        &[]
    } else {
        &[argument]
    };
    report_fatal(
        services,
        flag,
        Fatal {
            function: "evaluation functions",
            file: file!(),
            line: line!(),
            expression,
            description,
            arguments,
        },
    )
}

/// Makes the store in `store` if it isn't made yet (3.2): the primary
/// functions, then the 24 files in load order. A file not found or of
/// another version writes its log line and fails a check without a
/// message whose condition is `false` (3.1): fatal.
pub(crate) fn make_store(
    store: &RefCell<Option<Store>>,
    files: &RefCell<FileSystem>,
    services: &RefCell<EngineServices>,
    flag: &RefCell<Option<String>>,
) -> Result<(), String> {
    if store.borrow().is_some() {
        return Ok(());
    }
    let mut made = Store::new();
    for name in FILES {
        let (path, bytes) = {
            let files = files.borrow();
            let Ok(path) = files.aliases.path(GAME_AI, name) else {
                drop(files);
                return Err(fatal(services, flag, "alias defined", GAME_AI));
            };
            let bytes = files.index.read(&path).ok();
            (path, bytes)
        };
        match made.load(name, &path, bytes.as_deref()) {
            Ok(()) => {}
            Err(ef::LoadError::Failed(failure)) => {
                services.borrow_mut().console.log_mut().write(&failure.log);
                return Err(failed_check(
                    services,
                    flag,
                    "assertion failed",
                    "false",
                    "",
                ));
            }
            Err(ef::LoadError::Other(e)) => return Err(e),
        }
    }
    *store.borrow_mut() = Some(made);
    Ok(())
}

/// The class's `evaluate` (8.7).
pub(super) fn cef_storage_class(ctx: &Context) -> EngineClass {
    let c = ctx.clone();
    EngineClass::new("cef_storage").method_with_objects(
        "evaluate",
        move |s: &mut EvaluationFunctions, parts, args| {
            c.stopped()?;
            let v = evaluate(&c, s, parts, args)?;
            Ok(vec![Value::Number(v)])
        },
    )
}

/// An argument of a form: a game object's handle or a simulation object.
enum Argument {
    None,
    Online(u16),
    Simulation(Box<SimulationObject>),
}

fn argument(parts: &Parts, v: &Value) -> Option<Argument> {
    Some(match v {
        // A form with fewer objects passes none for each missing one (8.7).
        Value::Nil => Argument::None,
        v => match parts.get::<Handle>(v) {
            Some(Operand::Other(h)) => Argument::Online(h.id),
            _ => match parts.get::<SimulationObject>(v)? {
                Operand::Other(o) => Argument::Simulation(Box::new(o)),
                Operand::This => return None,
            },
        },
    })
}

fn evaluate(
    ctx: &Context,
    s: &mut EvaluationFunctions,
    parts: &Parts,
    args: &[Value],
) -> Result<f64, String> {
    let no_form = || "cef_storage:evaluate: no form of it takes these arguments".to_owned();
    let Some(Value::String(name)) = args.first() else {
        return Err(no_form());
    };
    if !(2..=5).contains(&args.len()) {
        return Err(no_form());
    }
    let mut given = Vec::new();
    for i in 1..5 {
        given.push(argument(parts, args.get(i).unwrap_or(&Value::Nil)).ok_or_else(no_form)?);
    }
    let online = match given[0] {
        Argument::Online(_) => true,
        Argument::Simulation(_) => false,
        Argument::None => return Err(no_form()),
    };
    let mut ids = [None; 4];
    let mut simulation = HashMap::new();
    for (k, a) in given.into_iter().enumerate() {
        match (a, online) {
            (Argument::None, _) => {}
            (Argument::Online(id), true) => ids[k] = Some(id),
            (Argument::Simulation(o), false) => {
                ids[k] = Some(o.id());
                simulation.insert(o.id(), *o);
            }
            _ => return Err(no_form()),
        }
    }
    let mut store = s.store.borrow_mut();
    let store = store
        .as_mut()
        .ok_or_else(|| "cef_storage: the store isn't made".to_owned())?;
    let objects = ctx.objects.borrow();
    let system = ctx.physics.borrow().system.clone().unwrap_or_default();
    // The member and the enemy must be of the form's kind (8.7).
    let fits = |k: usize| match ids[k] {
        None => true,
        Some(id) if online => objects.get(id).is_some_and(|o| o.kinds.has(Kinds::LIVING)),
        Some(id) => simulation
            .get(&id)
            .is_some_and(|o| derives(o.class, "cse_alife_schedulable")),
    };
    let set = ef::ParameterSet {
        member: ids[0],
        enemy: ids[1],
        member_item: ids[2],
        enemy_item: ids[3],
    };
    store.set_parameters(if online {
        ef::Parameters {
            online: set,
            simulation: ef::ParameterSet::default(),
        }
    } else {
        ef::Parameters {
            online: ef::ParameterSet::default(),
            simulation: set,
        }
    });
    let Some(number) = store.lookup(name) else {
        return Ok(0.0);
    };
    if !fits(0) || !fits(1) {
        return Ok(0.0);
    }
    // The online forms read the items without testing that they were
    // given: through none (8.7, believed a crash).
    if online && (ids[2].is_none() || ids[3].is_none()) {
        return Err(fatal(
            &ctx.services,
            &ctx.fatal,
            "evaluation function: an online form without both items",
            "",
        ));
    }
    let no_slot_weapons = HashMap::new();
    let mut answers = Answers {
        services: &ctx.services,
        flag: &ctx.fatal,
        objects: &objects,
        simulation: &simulation,
        system: &system,
        slot_weapons: &no_slot_weapons,
    };
    store.value(number, &mut answers).map_err(|e| match e {
        ef::Error::Objects(e) | ef::Error::Unestablished(e) => e,
        e => fatal(&ctx.services, &ctx.fatal, &e.to_string(), ""),
    })
}

/// Function `number`'s value for the online member `member` and online
/// enemy `enemy`, or with `classes` its class index (8.2: the enemy
/// choice's use), through its second reference (3.2); the store made
/// first. Function 66's use sets the four online parameters, both items
/// cleared; function 68's only the member and the enemy.
pub(crate) fn online(
    ctx: &Context,
    store: &RefCell<Option<Store>>,
    files: &RefCell<FileSystem>,
    (member, enemy): (u16, u16),
    number: usize,
    classes: Option<u32>,
) -> Result<f64, String> {
    make_store(store, files, &ctx.services, &ctx.fatal)?;
    let mut store = store.borrow_mut();
    let store = store
        .as_mut()
        .ok_or_else(|| "the evaluation functions' store isn't made".to_owned())?;
    if number == 68 {
        store.set_online_member_and_enemy(member, enemy);
    } else {
        store.set_online(ef::ParameterSet {
            member: Some(member),
            enemy: Some(enemy),
            member_item: None,
            enemy_item: None,
        });
    }
    let objects = ctx.objects.borrow();
    let system = ctx.physics.borrow().system.clone().unwrap_or_default();
    let simulation = HashMap::new();
    let no_slot_weapons = HashMap::new();
    let mut answers = Answers {
        services: &ctx.services,
        flag: &ctx.fatal,
        objects: &objects,
        simulation: &simulation,
        system: &system,
        slot_weapons: &no_slot_weapons,
    };
    let v = match classes {
        None => store.user_value(number, &mut answers),
        Some(n) => (store.user_class_index(number, n, &mut answers)).map(f64::from),
    };
    v.map_err(|e| match e {
        ef::Error::Objects(e) | ef::Error::Unestablished(e) => e,
        e => fatal(&ctx.services, &ctx.fatal, &e.to_string(), ""),
    })
}

/// The weapon rating (8.1; script API S 8.5): function 61 with stalker
/// `member` as the online member, `enemy` as the online enemy and `weapon`
/// as the online member's item, the enemy's item and the simulation set
/// cleared; the store made first. `slot_weapons` are the weapons in the
/// enemy's slots with enough rounds (function 43's, 5.2), which the
/// caller, holding the inventories, gives.
#[allow(clippy::too_many_arguments)]
pub(crate) fn weapon_rating(
    store: &RefCell<Option<Store>>,
    files: &RefCell<FileSystem>,
    services: &RefCell<EngineServices>,
    flag: &RefCell<Option<String>>,
    objects: &GameObjects,
    system: &Config,
    (member, enemy, weapon): (u16, u16, u16),
    slot_weapons: Vec<u16>,
) -> Result<f32, String> {
    make_store(store, files, services, flag)?;
    let mut store = store.borrow_mut();
    let store = store
        .as_mut()
        .ok_or_else(|| "the evaluation functions' store isn't made".to_owned())?;
    store.set_parameters(ef::Parameters {
        online: ef::ParameterSet {
            member: Some(member),
            enemy: Some(enemy),
            member_item: Some(weapon),
            enemy_item: None,
        },
        simulation: ef::ParameterSet::default(),
    });
    let simulation = HashMap::new();
    let slot_weapons = HashMap::from([(enemy, slot_weapons)]);
    let mut answers = Answers {
        services,
        flag,
        objects,
        simulation: &simulation,
        system,
        slot_weapons: &slot_weapons,
    };
    // The file's values are single precision, and so is their sum (4.4).
    (store.user_value(61, &mut answers))
        .map(|v| v as f32)
        .map_err(|e| match e {
            ef::Error::Objects(e) | ef::Error::Unestablished(e) => e,
            e => fatal(services, flag, &e.to_string(), ""),
        })
}

/// The objects' answers (5.2, 5.3).
struct Answers<'a> {
    services: &'a RefCell<EngineServices>,
    flag: &'a RefCell<Option<String>>,
    objects: &'a GameObjects,
    simulation: &'a HashMap<u16, SimulationObject>,
    system: &'a Config,
    /// The weapons in an online inventory owner's slots with enough
    /// rounds (5.2, function 24), where the caller gives them.
    slot_weapons: &'a HashMap<u16, Vec<u16>>,
}

/// The categories of 5.3's rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Category {
    Living,
    Weapon,
    Thrown,
    Zone,
    Detector,
    Outfit,
    OtherItem,
    None,
}

fn todo(what: &str) -> String {
    format!("evaluation functions: {what} not available yet (TODO(#1797))")
}

impl Answers<'_> {
    fn fatal(&self, description: &str, argument: &str) -> String {
        fatal(self.services, self.flag, description, argument)
    }

    fn online(&self, id: u16) -> Result<&GameObject, String> {
        (self.objects.get(id))
            .ok_or_else(|| self.fatal("evaluation function: no object", &id.to_string()))
    }

    fn simulation(&self, id: u16) -> Result<&SimulationObject, String> {
        (self.simulation.get(&id)).ok_or_else(|| todo("a simulation object not given to evaluate"))
    }

    fn section(&self, set: Set, id: u16) -> Result<String, String> {
        Ok(match set {
            Set::Online => cp1251::decode(self.online(id)?.section.as_deref().unwrap_or_default()),
            Set::Simulation => cp1251::decode(&self.simulation(id)?.section),
        })
    }

    fn category(&self, set: Set, id: u16) -> Result<Category, String> {
        Ok(match set {
            Set::Online => {
                let o = self.online(id)?;
                match o.class {
                    _ if o.kinds.has(Kinds::LIVING) => Category::Living,
                    _ if o.kinds.has(Kinds::WEAPON) => Category::Weapon,
                    _ if o.kinds.has(Kinds::ANOMALOUS_ZONE) => Category::Zone,
                    ObjectClass::Named("CF1" | "CRGD5") => Category::Thrown,
                    ObjectClass::Named("CStalkerOutfit") => Category::Outfit,
                    _ if o.kinds.has(Kinds::ITEM) => Category::OtherItem,
                    _ => Category::None,
                }
            }
            Set::Simulation => {
                let class = self.simulation(id)?.class;
                let is = |base| derives(class, base);
                match () {
                    _ if is("cse_alife_creature_abstract") => Category::Living,
                    _ if is("cse_alife_item_weapon") => Category::Weapon,
                    _ if is("cse_alife_item_grenade") || is("cse_alife_item_bolt") => {
                        Category::Thrown
                    }
                    _ if is("cse_anomalous_zone") => Category::Zone,
                    _ if is("cse_alife_item_detector") => Category::Detector,
                    _ if is("cse_alife_item_custom_outfit") => Category::Outfit,
                    _ => Category::None,
                }
            }
        })
    }

    /// Key `key` of `section` as an unsigned 32-bit integer (5.3): absent,
    /// 4,294,967,295 when `optional`, else fatal (`ltx` 6).
    fn key(&self, section: &str, key: &str, optional: bool) -> Result<u32, String> {
        match self.system.get(section, key).flatten() {
            Some(v) => Ok(value::int(v) as u32),
            None if optional => Ok(u32::MAX),
            None => Err(self.fatal(&format!("no key {key} in section"), section)),
        }
    }

    /// An object asked a kind it has no answer for (5.3): a failed check
    /// with the kind's text and the object's class id text.
    fn no_answer(&self, set: Set, id: u16, kind: TypeKind) -> Result<u32, String> {
        let name = match kind {
            TypeKind::Creature => "creature",
            TypeKind::Weapon => "weapon",
            TypeKind::Detector => "detector",
            TypeKind::Equipment => "equipment",
            TypeKind::MainWeapon => "main weapon",
            TypeKind::Anomaly => "anomaly",
        };
        let (text, class_id) = match set {
            Set::Online => (
                format!(
                    "Invalid {name} type request, virtual function is not properly overridden!"
                ),
                self.online(id)?.class_id,
            ),
            Set::Simulation => (
                format!(
                    "Invalid alife {name} type request, virtual function is not properly \
                     overloaded!"
                ),
                self.simulation(id)?.class_id,
            ),
        };
        let class_id = cp1251::decode(&id_text(class_id));
        Err(failed_check(
            self.services,
            self.flag,
            "false",
            &text,
            &class_id,
        ))
    }
}

impl Objects for Answers<'_> {
    fn position(&mut self, set: Set, id: u16) -> Result<[f32; 3], String> {
        match set {
            Set::Online => {
                let m = self.online(id)?.placement;
                Ok([m[3][0], m[3][1], m[3][2]])
            }
            Set::Simulation => Ok(self.simulation(id)?.state()?.header.position),
        }
    }

    fn answer(&mut self, set: Set, id: u16, kind: TypeKind, role: Role) -> Result<u32, String> {
        use Category as C;
        use TypeKind as K;
        let category = self.category(set, id)?;
        if set == Set::Simulation {
            let scheduled = derives(self.simulation(id)?.class, "cse_alife_schedulable");
            let creature = category == C::Living;
            match role {
                // The member and the enemy answer through their scheduled
                // answers: a creature its creature, weapon and detector
                // types, the others (smart zones, online–offline groups)
                // none (5.3).
                Role::Party
                    if !(creature && matches!(kind, K::Creature | K::Weapon | K::Detector)) =>
                {
                    return self.no_answer(set, id, kind);
                }
                Role::Item
                    if scheduled && (kind == K::Weapon || creature && kind == K::Detector) =>
                {
                    return Err(format!(
                        "evaluation functions: the {kind:?} type of an object the simulation \
                         schedules given as an item is unestablished (TODO(#1837))"
                    ));
                }
                _ => {}
            }
        }
        let section = self.section(set, id)?;
        let read = |key, optional| self.key(&section, key, optional);
        match (category, kind) {
            (C::Living, K::Creature) => read("ef_creature_type", false),
            (C::Living, K::Weapon) => read("ef_weapon_type", true),
            (C::Living, K::Detector) => read("ef_detector_type", true),
            (C::Weapon, K::MainWeapon) => read("ef_main_weapon_type", true),
            (C::Weapon | C::Thrown, K::Weapon) => read("ef_weapon_type", true),
            (C::Zone, K::Weapon) => read("ef_weapon_type", false),
            (C::Zone, K::Anomaly) => read("ef_anomaly_type", false),
            (C::Detector, K::Detector) => read("ef_detector_type", false),
            (C::Outfit, K::Equipment) => read("ef_equipment_type", false),
            (C::OtherItem, K::Weapon) if set == Set::Online => Ok(0),
            // A simulation item without its own weapon-type answer (5.3).
            (_, K::Weapon) if set == Set::Simulation => Ok(0),
            // The detectors online are of no class scripts name.
            _ if set == Set::Online
                && matches!(self.online(id)?.class, ObjectClass::Unnamed(_)) =>
            {
                Err(todo("the answers of an object of no class scripts name"))
            }
            _ => self.no_answer(set, id, kind),
        }
    }

    fn is_inventory_owner(&mut self, set: Set, id: u16) -> Result<bool, String> {
        Ok(match set {
            // The conventions' inventory owners: the stalker, the trader
            // and the player.
            Set::Online => {
                let o = self.online(id)?;
                o.kinds.has(Kinds::STALKER)
                    || o.kinds.has(Kinds::PLAYER)
                    || o.class == ObjectClass::Named("CAI_Trader")
            }
            Set::Simulation => {
                let o = self.simulation(id)?;
                derives(o.class, "cse_alife_human_abstract")
            }
        })
    }

    fn vertex_type_t0(&mut self, _: u16) -> Result<u8, String> {
        Err(todo("a game vertex's vertex type"))
    }

    fn item_deterioration(&mut self, set: Set, id: u16) -> Result<Option<f64>, String> {
        match set {
            Set::Online => {
                let o = self.online(id)?;
                // Believed its condition (5.2).
                Ok((o.kinds.has(Kinds::ITEM))
                    .then(|| o.item.as_ref().map_or(1.0, |i| f64::from(i.condition))))
            }
            // The value the simulation item sets to 0 when it is made
            // (5.2).
            Set::Simulation => {
                Ok(derives(self.simulation(id)?.class, "cse_alife_inventory_item").then_some(0.0))
            }
        }
    }

    fn item_value(&mut self, _: u16) -> Result<Option<u32>, String> {
        Err(todo("a simulation item's value"))
    }

    fn preferences(&mut self, id: u16, kind: Preferences) -> Result<Option<Vec<u8>>, String> {
        let state = self.simulation(id)?.state()?;
        Ok(match &state.object {
            Object::Stalker(s) => Some(match kind {
                Preferences::Equipment => s.equipment_preferences.clone(),
                Preferences::MainWeapon => s.main_weapon_preferences.clone(),
            }),
            _ => None,
        })
    }

    fn first_ammunition_box_size(&mut self, id: u16) -> Result<Option<u32>, String> {
        if !derives(self.simulation(id)?.class, "cse_alife_item_weapon") {
            return Ok(None);
        }
        let section = self.section(Set::Simulation, id)?;
        let Some(first) = (self.system.get(&section, "ammo_class").flatten())
            .and_then(|v| value::list(v).next())
            .map(str::to_owned)
        else {
            return Ok(None);
        };
        Ok(Some(self.key(&first, "box_size", false)?))
    }

    fn health(&mut self, set: Set, id: u16) -> Result<(f32, f32), String> {
        match set {
            Set::Online => {
                let o = self.online(id)?;
                let e = o.entity.as_ref().ok_or_else(|| {
                    self.fatal("evaluation function: the member is not living", "")
                })?;
                Ok((e.health, e.max_health))
            }
            Set::Simulation => {
                let section = self.section(set, id)?;
                let health = {
                    let state = self.simulation(id)?.state()?;
                    let creature = state.object.creature().ok_or_else(|| {
                        self.fatal("evaluation function: the member is not a creature", "")
                    })?;
                    creature.health
                };
                let maximum = self
                    .system
                    .read(&section, "MaxHealthValue")
                    .map_err(|e| self.fatal(&e.to_string(), &section))?;
                Ok((health, value::float(maximum)))
            }
        }
    }

    fn personal(&mut self, set: Set, id: u16, which: Personal) -> Result<f32, String> {
        match set {
            Set::Online => {
                if !self.online(id)?.kinds.has(Kinds::LIVING) {
                    return Err(self.fatal("evaluation function: the member is not living", ""));
                }
                Ok(match which {
                    // Set when the living object loads its section (5.2).
                    Personal::Morale => 66.0,
                    // Set when it is re-initialised at its spawn (5.2).
                    Personal::Accuracy | Personal::Intelligence => 25.0,
                })
            }
            Set::Simulation => {
                if !derives(self.simulation(id)?.class, "cse_alife_creature_abstract") {
                    return Err(self.fatal("evaluation function: the member is not a creature", ""));
                }
                // Set when the simulation object is made (5.2).
                Ok(match which {
                    Personal::Morale => 100.0,
                    Personal::Accuracy | Personal::Intelligence => 25.0,
                })
            }
        }
    }

    fn slot_weapons_with_enough_rounds(&mut self, id: u16) -> Result<Vec<u16>, String> {
        (self.slot_weapons.get(&id).cloned())
            .ok_or_else(|| todo("the weapons in an inventory owner's slots"))
    }

    fn referred_item(&mut self, _: u16) -> Result<Option<u16>, String> {
        Err(todo("the item a simulation human refers to"))
    }

    fn eye_range(&mut self, id: u16) -> Result<f32, String> {
        let section = self.section(Set::Simulation, id)?;
        let v = (self.system.read(&section, "eye_range"))
            .map_err(|e| self.fatal(&e.to_string(), &section))?;
        Ok(value::float(v))
    }

    fn max_health_value(&mut self, id: u16) -> Result<f32, String> {
        if derives(self.simulation(id)?.class, "cse_alife_group_abstract") {
            return Err(todo("a group's member count"));
        }
        let section = self.section(Set::Simulation, id)?;
        let v = (self.system.read(&section, "MaxHealthValue"))
            .map_err(|e| self.fatal(&e.to_string(), &section))?;
        Ok(value::float(v))
    }

    fn carried_weight(&mut self, _: u16) -> Result<f32, String> {
        Err(todo("an inventory's carried weight"))
    }

    fn distance(&mut self, _: u16) -> Result<Option<f32>, String> {
        Err(todo("a simulation object's distance"))
    }
}
