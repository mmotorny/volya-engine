// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The evaluation functions (docs/behavior/evaluation-functions.md, CH-16;
//! section numbers are its): the [`Store`] of 128 slots with the 31
//! primary functions (5.1) and the 24 files loaded into it (3.1, 3.2, 6),
//! lookup by name (3.3), the eight [`Parameters`] (4.1), the class index of
//! a value (4.2, 4.3), a file function's value (4.4), the primary
//! functions' values (5.2) and the enemy functions (5.4).
//!
//! What the primary functions read from the objects is asked of
//! [`Objects`], which the game's objects answer.
//!
//! What is left to other issues:
//! - TODO(#1791): the unestablished parts of the spec: the failed checks'
//!   descriptions of 3.1, a file whose own number is 128 or more, the
//!   class-index sum's intermediate precision (computed here in double
//!   precision), function 3's simulation value.

use std::fmt;
use std::rc::Rc;

use volya_engine_formats::evaluation_function::{self, EvaluationFunctionFile};

/// The store's slots (3.2).
pub const SLOTS: usize = 128;

/// The 24 files in the order the store loads them, under `$game_ai$`
/// (6): they take slots 61 … 84.
pub const FILES: [&str; 24] = [
    "common\\WeaponEffectiveness.efd",
    "common\\CreatureEffectiveness.efd",
    "common\\IntCreatureEffectiveness.efd",
    "common\\AccWeaponEffectiveness.efd",
    "common\\FinCreatureEffectiveness.efd",
    "common\\VictoryProbability.efd",
    "common\\EntityCost.efd",
    "common\\Expediency.efd",
    "common\\SurgeDeathProbability.efd",
    "common\\EquipmentValue.efd",
    "common\\MainWeaponValue.efd",
    "common\\SmallWeaponValue.efd",
    "alife\\TerrainType.efd",
    "alife\\WeaponAttackTimes.efd",
    "alife\\WeaponSuccessProbability.efd",
    "alife\\EnemyDetectability.efd",
    "alife\\EnemyDetectProbability.efd",
    "alife\\EnemyRetreatProbability.efd",
    "alife\\AnomalyDetectProbability.efd",
    "alife\\AnomalyInteractProbability.efd",
    "alife\\AnomalyRetreatProbability.efd",
    "alife\\BirthPercentage.efd",
    "alife\\BirthProbability.efd",
    "alife\\BirthSpeed.efd",
];

/// The primary functions (5.1): number, name, minimum, maximum. The enemy
/// functions 41, 42, 43, 47 and 48 carry their base's name and range.
pub const PRIMARY: [(usize, &str, f32, f32); 31] = [
    (0, "Distance", 3.0, 20.0),
    (1, "GraphPointType0", 0.0, 100.0),
    (2, "EquipmentType", 1.0, 5.0),
    (3, "ItemDeterioration", 0.0, 100.0),
    (4, "EquipmentPreference", 1.0, 3.0),
    (5, "MainWeaponType", 1.0, 4.0),
    (6, "MainWeaponPreference", 1.0, 3.0),
    (7, "ItemValue", 100.0, 2000.0),
    (8, "WeaponAmmoCount", 0.0, 10.0),
    (9, "DetectorType", 0.0, 2.0),
    (21, "PersonalHealth", 0.0, 100.0),
    (22, "PersonalMorale", 0.0, 100.0),
    (23, "PersonalCreatureType", 1.0, 21.0),
    (24, "PersonalWeaponType", 1.0, 12.0),
    (25, "PersonalAccuracy", 0.0, 100.0),
    (26, "PersonalIntelligence", 0.0, 100.0),
    (27, "PersonalRelation", 0.0, 100.0),
    (28, "PersonalGreed", 0.0, 100.0),
    (29, "PersonalAggressiveness", 0.0, 100.0),
    (30, "PersonalEyeRange", 0.0, 100.0),
    (31, "PersonalMaxHealth", 0.0, 1000.0),
    (41, "PersonalHealth", 0.0, 100.0),
    (42, "PersonalCreatureType", 1.0, 21.0),
    (43, "PersonalWeaponType", 1.0, 12.0),
    (44, "EnemyEquipmentCost", 0.0, 12.0),
    (45, "EnemyRukzakWeight", 1.0, 12.0),
    (46, "EnemyAnomality", 1.0, 12.0),
    (47, "PersonalEyeRange", 0.0, 100.0),
    (48, "PersonalMaxHealth", 0.0, 1000.0),
    (49, "EnemyAnomalyType", 0.0, 7.0),
    (50, "EnemyDistanceToGraphPoint", 0.0, 4.0),
];

/// The enemy functions and their bases (5.4).
const ENEMY: [(usize, usize); 5] = [(41, 21), (42, 23), (43, 24), (47, 30), (48, 31)];

/// The log text of a non-item for functions 3 and 7 (5.2).
pub const NON_ITEM: &str =
    "Non-item object specified for the ItemDeterioration evaluation function";
/// The log text of a non-human for functions 4 and 6 (5.2).
pub const NON_HUMAN_PREFERENCE: &str =
    "Non-human object in EquipmentPreference evaluation function";
/// The log text of a non-human for function 8 (5.2).
pub const NON_HUMAN_AMMO: &str = "Non-human object in WeaponAmmoCount evaluation function";
/// The log text of function 50's enemy that is not a dynamic simulation
/// object (5.2).
pub const INVALID_OBJECT: &str = "Invalid object passed to the evaluation function";

/// The parameter set an answer is asked of (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Set {
    Online,
    Simulation,
}

/// One set's four parameters (4.1), by object id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParameterSet {
    pub member: Option<u16>,
    pub enemy: Option<u16>,
    pub member_item: Option<u16>,
    pub enemy_item: Option<u16>,
}

/// The eight parameters every function reads (4.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parameters {
    pub online: ParameterSet,
    pub simulation: ParameterSet,
}

impl Parameters {
    fn set(&self, set: Set) -> &ParameterSet {
        match set {
            Set::Online => &self.online,
            Set::Simulation => &self.simulation,
        }
    }

    fn set_mut(&mut self, set: Set) -> &mut ParameterSet {
        match set {
            Set::Online => &mut self.online,
            Set::Simulation => &mut self.simulation,
        }
    }

    /// The set most functions take: online when the online member is set
    /// (4.1).
    fn current(&self) -> Set {
        if self.online.member.is_some() {
            Set::Online
        } else {
            Set::Simulation
        }
    }
}

/// The six kinds of type objects answer (5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    /// `ef_creature_type`.
    Creature,
    /// `ef_weapon_type`.
    Weapon,
    /// `ef_detector_type`.
    Detector,
    /// `ef_equipment_type`.
    Equipment,
    /// `ef_main_weapon_type`.
    MainWeapon,
    /// `ef_anomaly_type`.
    Anomaly,
}

/// The three values of a living member functions 22, 25 and 26 read
/// (5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Personal {
    Morale,
    Accuracy,
    Intelligence,
}

/// A simulation human's preferences (`items` 2) functions 4 and 6 read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preferences {
    Equipment,
    MainWeapon,
}

/// What the primary functions read from the objects (5.2, 5.3): online
/// objects in [`Set::Online`], simulation objects in [`Set::Simulation`],
/// by id. An error is the implementer's own (a failed check it reports,
/// or a part not available), passed through.
pub trait Objects {
    /// Its position.
    fn position(&mut self, set: Set, id: u16) -> Result<[f32; 3], String>;
    /// Its answer of `kind` (5.3); one with no answer for it fails a check.
    fn answer(&mut self, set: Set, id: u16, kind: TypeKind) -> Result<u32, String>;
    /// Online: whether it is an inventory owner; simulation: whether it is
    /// a human (5.2, 9 and 24).
    fn is_inventory_owner(&mut self, set: Set, id: u16) -> Result<bool, String>;
    /// The vertex type *t0* of its game vertex (function 1), a simulation
    /// object.
    fn vertex_type_t0(&mut self, id: u16) -> Result<u8, String>;
    /// Function 3's value of an item, none for one that is not an
    /// inventory item: online, believed its condition (0 … 1).
    fn item_deterioration(&mut self, set: Set, id: u16) -> Result<Option<f64>, String>;
    /// Function 7's whole number of a simulation item, believed its price;
    /// none for one that is not an inventory item.
    fn item_value(&mut self, id: u16) -> Result<Option<u32>, String>;
    /// A simulation human's preferences of `kind` (`items` 2); none for an
    /// object that is not a human.
    fn preferences(&mut self, id: u16, kind: Preferences) -> Result<Option<Vec<u8>>, String>;
    /// The `box_size` of the first of a simulation weapon's ammunition
    /// types; none for an object that is not a weapon with ammunition types
    /// (4.3, function 8).
    fn first_ammunition_box_size(&mut self, id: u16) -> Result<Option<u32>, String>;
    /// Its health and maximum health (function 21): online, believed the
    /// value scripts read as `health` and `max_health()`; simulation, the
    /// creature's health and its section's `MaxHealthValue`.
    fn health(&mut self, set: Set, id: u16) -> Result<(f32, f32), String>;
    /// A living member's value of functions 22, 25 and 26.
    fn personal(&mut self, set: Set, id: u16, which: Personal) -> Result<f32, String>;
    /// The weapons in an online inventory owner's slots that have enough
    /// rounds (S 8.5's rule), by id (function 24).
    fn slot_weapons_with_enough_rounds(&mut self, id: u16) -> Result<Vec<u16>, String>;
    /// The item a simulation human refers to (function 24), believed its
    /// chosen weapon.
    fn referred_item(&mut self, id: u16) -> Result<Option<u16>, String>;
    /// A simulation object's `eye_range` (function 30).
    fn eye_range(&mut self, id: u16) -> Result<f32, String>;
    /// A simulation object's `MaxHealthValue`, multiplied by the group's
    /// member count for a group of monsters (function 31).
    fn max_health_value(&mut self, id: u16) -> Result<f32, String>;
    /// An online inventory owner's value of its inventory, believed the
    /// carried weight (function 45).
    fn carried_weight(&mut self, id: u16) -> Result<f32, String>;
    /// A simulation object's distance (OS 5.1); none for one that is not a
    /// dynamic simulation object (function 50).
    fn distance(&mut self, id: u16) -> Result<Option<f32>, String>;
}

/// Why a function has no value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A failed check with this log text (5.2).
    FailedCheck(&'static str),
    /// A parameter read but not set: the original reads through an empty
    /// reference (believed: it crashes, 5.2). The parameter's name.
    NotSet(&'static str),
    /// An input of an empty slot (10: believed a crash).
    EmptySlot(usize),
    /// Objects' own error.
    Objects(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::FailedCheck(text) => f.write_str(text),
            Error::NotSet(what) => write!(f, "evaluation function: the {what} is not set"),
            Error::EmptySlot(n) => write!(f, "evaluation function: slot {n} is empty"),
            Error::Objects(e) => f.write_str(e),
        }
    }
}

impl From<String> for Error {
    fn from(e: String) -> Self {
        Error::Objects(e)
    }
}

/// Why a file does not load (3.1): the log line written, then a failed
/// check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    pub log: String,
}

#[derive(Clone, Debug)]
enum Function {
    Primary,
    /// A file function and each pattern's start (3.1).
    File(Rc<(EvaluationFunctionFile, Vec<usize>)>),
}

#[derive(Clone, Debug)]
struct Slot {
    name: String,
    minimum: f32,
    maximum: f32,
    function: Function,
}

/// The store (3.2): 128 slots and the eight parameters.
#[derive(Clone, Debug)]
pub struct Store {
    slots: Vec<Option<Slot>>,
    pub parameters: Parameters,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

/// A file's name (3.1): without folder and extension.
fn file_name(path: &str) -> &str {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

impl Store {
    /// The store with the 31 primary functions in their slots, the others
    /// empty (3.2); [`Store::load`] adds the files.
    pub fn new() -> Self {
        let mut slots = vec![None; SLOTS];
        for (number, name, minimum, maximum) in PRIMARY {
            slots[number] = Some(Slot {
                name: name.to_owned(),
                minimum,
                maximum,
                function: Function::Primary,
            });
        }
        Store {
            slots,
            parameters: Parameters::default(),
        }
    }

    /// Loads the file `name` of [`FILES`] (3.1) whose full path is
    /// `full_path`, from `bytes` (none when not found). Malformed contents
    /// are a [`LoadFailure`] with the reader's text as its line (the
    /// original's handling is outside the spec).
    pub fn load(
        &mut self,
        name: &str,
        full_path: &str,
        bytes: Option<&[u8]>,
    ) -> Result<(), LoadFailure> {
        let Some(bytes) = bytes else {
            return Err(LoadFailure {
                log: format!("! Evaluation function : File not found \"{full_path}\""),
            });
        };
        let version = evaluation_function::version_of(bytes)
            .map_err(|e| LoadFailure { log: e.to_string() })?;
        if version != evaluation_function::VERSION {
            // TODO(#1791): which text fills the line's %s (the full path
            // here).
            return Err(LoadFailure {
                log: format!(
                    "! Evaluation function ({full_path}) : Not supported version of the \
                     Evaluation Function Contructor"
                ),
            });
        }
        let file =
            EvaluationFunctionFile::read(bytes).map_err(|e| LoadFailure { log: e.to_string() })?;
        let number = file.own_number as usize;
        if number >= SLOTS {
            // TODO(#1791): not checked in the original; what it overwrites
            // is unestablished.
            return Err(LoadFailure {
                log: format!("evaluation function {name}: own number {number} out of the store"),
            });
        }
        let mut starts = Vec::with_capacity(file.patterns.len());
        let mut start = 0;
        for p in &file.patterns {
            starts.push(start);
            start += (p.iter())
                .map(|&q| file.inputs[q as usize].value_count as usize)
                .product::<usize>();
        }
        self.slots[number] = Some(Slot {
            name: file_name(name).to_owned(),
            minimum: file.minimum,
            maximum: file.maximum,
            function: Function::File(Rc::new((file, starts))),
        });
        Ok(())
    }

    /// The first filled slot whose name is `name`, byte for byte (3.3).
    pub fn lookup(&self, name: &[u8]) -> Option<usize> {
        (self.slots.iter()).position(|s| s.as_ref().is_some_and(|s| s.name.as_bytes() == name))
    }

    /// Whether slot `number` holds a function.
    pub fn filled(&self, number: usize) -> bool {
        self.slots.get(number).is_some_and(Option::is_some)
    }

    fn slot(&self, number: usize) -> Result<&Slot, Error> {
        (self.slots.get(number))
            .and_then(Option::as_ref)
            .ok_or(Error::EmptySlot(number))
    }

    /// Function `number`'s value for the parameters (4.4, 5.2).
    pub fn value(&mut self, number: usize, objects: &mut dyn Objects) -> Result<f64, Error> {
        if let Some(base) = enemy_base(number) {
            return self.as_enemy(|s| s.value(base, objects));
        }
        match &self.slot(number)?.function {
            Function::Primary => self.primary(number, objects),
            Function::File(file) => {
                let file = Rc::clone(file);
                self.file_value(&file.0, &file.1, objects)
            }
        }
    }

    /// The class index of function `number`'s value with `classes` classes
    /// (4.2, 4.3).
    pub fn class_index(
        &mut self,
        number: usize,
        classes: u32,
        objects: &mut dyn Objects,
    ) -> Result<u32, Error> {
        if let Some(base) = enemy_base(number) {
            return self.as_enemy(|s| s.class_index(base, classes, objects));
        }
        self.slot(number)?;
        let v = self.value(number, objects)?;
        Ok(match number {
            0 => distance_class(v, classes),
            8 => self.ammo_count_class(v, classes, objects)?,
            31 => max_health_class(v, classes),
            _ => {
                let slot = self.slot(number)?;
                range_class(v, slot.minimum, slot.maximum, classes)
            }
        })
    }

    /// `f` with the enemy in the member's place and the enemy's item in
    /// the member's item's place, in the set most functions take, then the
    /// parameters put back (5.4).
    fn as_enemy<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let set = self.parameters.current();
        let saved = *self.parameters.set(set);
        let p = self.parameters.set_mut(set);
        p.member = saved.enemy;
        p.member_item = saved.enemy_item;
        let r = f(self);
        let p = self.parameters.set_mut(set);
        p.member = saved.member;
        p.member_item = saved.member_item;
        r
    }

    fn file_value(
        &mut self,
        file: &EvaluationFunctionFile,
        starts: &[usize],
        objects: &mut dyn Objects,
    ) -> Result<f64, Error> {
        let mut indices = Vec::with_capacity(file.inputs.len());
        for input in &file.inputs {
            indices.push(self.class_index(input.number as usize, input.value_count, objects)?);
        }
        let mut sum = 0f32;
        for (pattern, &start) in file.patterns.iter().zip(starts) {
            let mut k = 0usize;
            for &q in pattern {
                let q = q as usize;
                k = k * file.inputs[q].value_count as usize + indices[q] as usize;
            }
            let v = file.values.get(start + k).copied().ok_or_else(|| {
                Error::Objects(format!(
                    "evaluation function: value {} out of the file",
                    start + k
                ))
            })?;
            sum += v;
        }
        Ok(f64::from(sum))
    }

    fn member(&self, set: Set) -> Result<u16, Error> {
        (self.parameters.set(set).member).ok_or(Error::NotSet("member"))
    }

    fn enemy(&self, set: Set) -> Result<u16, Error> {
        (self.parameters.set(set).enemy).ok_or(Error::NotSet("enemy"))
    }

    fn member_item(&self, set: Set) -> Result<u16, Error> {
        (self.parameters.set(set).member_item).ok_or(Error::NotSet("member's item"))
    }

    /// Functions 2 and 5: the online member's item's answer when that item
    /// is set, else the simulation member's item's.
    fn item_answer(&self, kind: TypeKind, objects: &mut dyn Objects) -> Result<f64, Error> {
        let (set, item) = match self.parameters.online.member_item {
            Some(item) => (Set::Online, item),
            None => (Set::Simulation, self.member_item(Set::Simulation)?),
        };
        Ok(f64::from(objects.answer(set, item, kind)?))
    }

    /// Functions 4 and 6: a simulation human's preference number *j*,
    /// with *j* the class index of function `kind_function` with `classes`
    /// classes.
    fn preference(
        &mut self,
        kind: Preferences,
        kind_function: usize,
        classes: u32,
        objects: &mut dyn Objects,
    ) -> Result<f64, Error> {
        if self.parameters.online.member.is_some() {
            return Ok(0.0);
        }
        let member = self.member(Set::Simulation)?;
        let preferences = objects
            .preferences(member, kind)?
            .ok_or(Error::FailedCheck(NON_HUMAN_PREFERENCE))?;
        let j = self.class_index(kind_function, classes, objects)? as usize;
        // An index past the list reads outside it in the original
        // (outside the spec): every shipped human holds 5 and 4
        // (8.5), the most the class indices give.
        let p = preferences.get(j).copied().ok_or_else(|| {
            Error::Objects(format!(
                "evaluation function: preference {j} of {}",
                preferences.len()
            ))
        })?;
        Ok(f64::from(p))
    }

    /// A primary function's value (5.2).
    fn primary(&mut self, number: usize, objects: &mut dyn Objects) -> Result<f64, Error> {
        let set = self.parameters.current();
        let online = self.parameters.online;
        Ok(match number {
            0 => {
                let a = objects.position(set, self.member(set)?)?;
                let b = objects.position(set, self.enemy(set)?)?;
                f64::from(distance(a, b))
            }
            1 => f64::from(objects.vertex_type_t0(self.member_item(Set::Simulation)?)?),
            2 => self.item_answer(TypeKind::Equipment, objects)?,
            3 => match online.member_item {
                Some(item) => match objects.item_deterioration(Set::Online, item)? {
                    Some(v) => 1.0 - v,
                    None => 0.0,
                },
                None => {
                    let item = self.member_item(Set::Simulation)?;
                    match objects.item_deterioration(Set::Simulation, item)? {
                        Some(v) => v,
                        None => return Err(Error::FailedCheck(NON_ITEM)),
                    }
                }
            },
            4 => self.preference(Preferences::Equipment, 2, 2, objects)?,
            5 => self.item_answer(TypeKind::MainWeapon, objects)?,
            6 => {
                let classes = (self.slot(5)?.maximum + 0.5) as u32;
                self.preference(Preferences::MainWeapon, 5, classes, objects)?
            }
            7 => {
                if online.member.is_some() {
                    return Ok(0.0);
                }
                let item = self.member_item(Set::Simulation)?;
                let v = objects
                    .item_value(item)?
                    .ok_or(Error::FailedCheck(NON_ITEM))?;
                f64::from(v)
            }
            8 => {
                if online.member.is_none() {
                    let member = self.member(Set::Simulation)?;
                    if !objects.is_inventory_owner(Set::Simulation, member)? {
                        return Err(Error::FailedCheck(NON_HUMAN_AMMO));
                    }
                }
                0.0
            }
            9 => {
                let Some(item) = self.parameters.set(set).member_item else {
                    return Ok(0.0);
                };
                let member = self.member(set)?;
                let answering = if objects.is_inventory_owner(set, member)? {
                    item
                } else {
                    member
                };
                f64::from(objects.answer(set, answering, TypeKind::Detector)?)
            }
            21 => {
                let (health, maximum) = objects.health(set, self.member(set)?)?;
                if let Some(Some(slot)) = self.slots.get_mut(21) {
                    slot.maximum = maximum;
                }
                f64::from(health)
            }
            22 | 25 | 26 => {
                let which = match number {
                    22 => Personal::Morale,
                    25 => Personal::Accuracy,
                    _ => Personal::Intelligence,
                };
                f64::from(objects.personal(set, self.member(set)?, which)?)
            }
            23 => f64::from(objects.answer(set, self.member(set)?, TypeKind::Creature)?),
            24 => self.weapon_type(set, objects)?,
            27 | 28 | 29 | 44 | 46 => 0.0,
            30 => f64::from(objects.eye_range(self.member(Set::Simulation)?)?),
            31 => f64::from(objects.max_health_value(self.member(Set::Simulation)?)?),
            45 => match online.member {
                Some(member) if objects.is_inventory_owner(Set::Online, member)? => {
                    f64::from(objects.carried_weight(member)?)
                }
                _ => 0.0,
            },
            49 => {
                let (set, enemy) = match online.enemy {
                    Some(enemy) => (Set::Online, enemy),
                    None => (Set::Simulation, self.enemy(Set::Simulation)?),
                };
                f64::from(objects.answer(set, enemy, TypeKind::Anomaly)?)
            }
            50 => {
                let enemy = self.enemy(Set::Simulation)?;
                let d = objects
                    .distance(enemy)?
                    .ok_or(Error::FailedCheck(INVALID_OBJECT))?;
                match d {
                    d if d < 5.0 => 0.0,
                    d if d < 10.0 => 1.0,
                    d if d < 15.0 => 2.0,
                    d if d < 20.0 => 3.0,
                    _ => 4.0,
                }
            }
            _ => return Err(Error::EmptySlot(number)),
        })
    }

    /// Function 24 (5.2).
    fn weapon_type(&mut self, set: Set, objects: &mut dyn Objects) -> Result<f64, Error> {
        let member = self.member(set)?;
        let owner = objects.is_inventory_owner(set, member)?;
        let v = match (set, owner) {
            (_, false) => objects.answer(set, member, TypeKind::Weapon)?,
            (Set::Online, true) => match self.parameters.online.member_item {
                Some(item) => objects.answer(Set::Online, item, TypeKind::Weapon)?,
                None => {
                    let mut best = 0;
                    for weapon in objects.slot_weapons_with_enough_rounds(member)? {
                        best = best.max(objects.answer(Set::Online, weapon, TypeKind::Weapon)?);
                    }
                    best
                }
            },
            (Set::Simulation, true) => match objects.referred_item(member)? {
                None => 0,
                Some(item) => {
                    self.parameters.simulation.member_item = Some(item);
                    objects.answer(Set::Simulation, item, TypeKind::Weapon)?
                }
            },
        };
        Ok(f64::from(v))
    }

    /// Function 8's class index (4.3).
    fn ammo_count_class(
        &self,
        v: f64,
        classes: u32,
        objects: &mut dyn Objects,
    ) -> Result<u32, Error> {
        if v <= 0.0 {
            return Ok(0);
        }
        if v < 10.0
            && let Some(item) = self.parameters.simulation.member_item
            && let Some(b) = objects.first_ammunition_box_size(item)?
        {
            let factor = if v <= 3.0 * f64::from(b) {
                0.1f32
            } else {
                0.2f32
            };
            return Ok(scaled(factor, classes));
        }
        Ok(classes.wrapping_sub(1))
    }
}

/// The base of enemy function `number` (5.4).
fn enemy_base(number: usize) -> Option<usize> {
    ENEMY.iter().find(|&&(e, _)| e == number).map(|&(_, b)| b)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// The truncation of `factor` · *c* + 0.5, the sum rounded to single
/// precision (4.3).
fn scaled(factor: f32, classes: u32) -> u32 {
    (f64::from(factor) * f64::from(classes) + 0.5) as f32 as u32
}

/// The class index of 4.2.
pub fn range_class(v: f64, minimum: f32, maximum: f32, classes: u32) -> u32 {
    if v <= f64::from(minimum) {
        return 0;
    }
    if v as f32 >= maximum {
        return classes.wrapping_sub(1);
    }
    // TODO(#1791): the sum's intermediate precision; double here.
    let q = (v - f64::from(minimum)) / (f64::from(maximum) - f64::from(minimum));
    (f64::from(classes.wrapping_sub(1)) * q + 0.5) as f32 as u32
}

/// Function 0's class index (4.3).
pub fn distance_class(v: f64, classes: u32) -> u32 {
    if v <= 3.0 {
        0
    } else if v >= 20.0 {
        classes.wrapping_sub(1)
    } else {
        1
    }
}

/// Functions 31's and 48's class index (4.3).
pub fn max_health_class(v: f64, classes: u32) -> u32 {
    if v <= 0.0 {
        return 0;
    }
    if v >= 1000.0 {
        return classes.wrapping_sub(1);
    }
    if v <= 150.0 && v > 100.0 {
        return ((f64::from(classes) + 1.0) * 0.5) as f32 as u32;
    }
    let factor = match v {
        v if v <= 30.0 => 0.1,
        v if v <= 50.0 => 0.2,
        v if v <= 80.0 => 0.3,
        v if v <= 100.0 => 0.4,
        v if v <= 250.0 => 0.6,
        v if v <= 500.0 => 0.7,
        v if v <= 750.0 => 0.8,
        _ => 0.9,
    };
    scaled(factor, classes)
}

#[cfg(test)]
mod tests;
