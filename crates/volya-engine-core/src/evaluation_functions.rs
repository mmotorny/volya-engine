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
//! [`Objects`], which the game's objects answer. The users of section 8
//! reach their functions through the second references
//! ([`Store::user_value`], 3.2), scripts and inputs through the slots.
//!
//! What is left to other issues:
//! - TODO(#1836): the unestablished parts of 3.2: what follows from a file
//!   whose word is the store's own (word 0), from a parameter holding a
//!   file function read as an object, and from a word outside the store.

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
}

/// One of a set's four parameters (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parameter {
    Member,
    Enemy,
    MemberItem,
    EnemyItem,
}

impl Parameter {
    /// Its name in errors.
    fn name(self) -> &'static str {
        match self {
            Parameter::Member => "member",
            Parameter::Enemy => "enemy",
            Parameter::MemberItem => "member's item",
            Parameter::EnemyItem => "enemy's item",
        }
    }

    /// Its store word (3.2) less 1: online 0 … 3, simulation 4 … 7.
    fn word(self, set: Set) -> usize {
        let base = match set {
            Set::Online => 0,
            Set::Simulation => 4,
        };
        base + self as usize
    }

    fn of(self, p: &ParameterSet) -> Option<u16> {
        match self {
            Parameter::Member => p.member,
            Parameter::Enemy => p.enemy,
            Parameter::MemberItem => p.member_item,
            Parameter::EnemyItem => p.enemy_item,
        }
    }

    fn of_mut(self, p: &mut ParameterSet) -> &mut Option<u16> {
        match self {
            Parameter::Member => &mut p.member,
            Parameter::Enemy => &mut p.enemy,
            Parameter::MemberItem => &mut p.member_item,
            Parameter::EnemyItem => &mut p.enemy_item,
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

/// What an object is asked a type as (5.3): a simulation member or enemy
/// answers through its scheduled answers, a simulation item through its
/// item answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// The member or the enemy.
    Party,
    /// The member's or the enemy's item.
    Item,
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
    /// Its answer of `kind` (5.3) when asked as `role`; one with no answer
    /// for it fails a check.
    fn answer(&mut self, set: Set, id: u16, kind: TypeKind, role: Role) -> Result<u32, String>;
    /// Online: whether it is an inventory owner; simulation: whether it is
    /// a human (5.2, 9 and 24).
    fn is_inventory_owner(&mut self, set: Set, id: u16) -> Result<bool, String>;
    /// The vertex type *t0* of its game vertex (function 1), a simulation
    /// object.
    fn vertex_type_t0(&mut self, id: u16) -> Result<u8, String>;
    /// Function 3's value of an item, none for one that is not an
    /// inventory item: online, believed its condition (0 … 1); simulation,
    /// the value the item sets to 0 when it is made (believed always 0).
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
    /// A living member's value of functions 22, 25 and 26: online, 22's is
    /// 66; simulation, 100, 25 and 25 (5.2).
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
    /// A case the spec leaves unestablished: our text naming its issue.
    Unestablished(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::FailedCheck(text) => f.write_str(text),
            Error::NotSet(what) => write!(f, "evaluation function: the {what} is not set"),
            Error::EmptySlot(n) => write!(f, "evaluation function: slot {n} is empty"),
            Error::Objects(e) | Error::Unestablished(e) => f.write_str(e),
        }
    }
}

impl From<String> for Error {
    fn from(e: String) -> Self {
        Error::Objects(e)
    }
}

/// Why a file does not load (3.1): the log line written, then a failed
/// check without a message whose condition is `false`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadFailure {
    pub log: String,
}

/// Why [`Store::load`] did not load a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadError {
    /// The original's failure of 3.1.
    Failed(LoadFailure),
    /// Malformed contents (the original's handling is outside the spec)
    /// or a case the spec leaves unestablished: our own error text.
    Other(String),
}

#[derive(Clone, Debug)]
enum Kind {
    /// A primary function and its number (5.1).
    Primary(usize),
    /// A file function and each pattern's start (3.1).
    File(Rc<(EvaluationFunctionFile, Vec<usize>)>),
}

#[derive(Clone, Debug)]
struct Function {
    name: String,
    minimum: f32,
    maximum: f32,
    kind: Kind,
}

/// The second references (3.2): one to each primary function in the
/// order of [`PRIMARY`], then one to each file function in the order of
/// [`FILES`].
const REFERENCES: usize = PRIMARY.len() + FILES.len();

/// The store (3.2): its 192 words are its own, the eight parameters, the
/// 128 slots and the [`REFERENCES`] second references. A slot or a
/// reference holds a function, by its index in `functions`.
///
/// The users of section 8 set the parameters through
/// [`Store::set_parameters`], [`Store::set_online`] and
/// [`Store::set_online_member_and_enemy`]: a parameter a file function
/// replaced (3.2) holds it until a user sets it.
#[derive(Clone, Debug)]
pub struct Store {
    functions: Vec<Function>,
    slots: Vec<Option<usize>>,
    references: Vec<Option<usize>>,
    pub parameters: Parameters,
    /// Which parameter words (less 1, as [`Parameter::word`]) hold a file
    /// function instead of an object (3.2).
    held: [bool; 8],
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

/// The position of primary function `number` in [`PRIMARY`]'s order.
fn primary_position(number: usize) -> Option<usize> {
    PRIMARY.iter().position(|&(n, ..)| n == number)
}

/// The second reference of function `number` (3.2): a primary function's
/// or one of the files' 61 … 84.
fn reference_of(number: usize) -> Option<usize> {
    match number {
        61..=84 => Some(PRIMARY.len() + number - 61),
        _ => primary_position(number),
    }
}

impl Store {
    /// The store with the 31 primary functions in their slots and second
    /// references, the others empty (3.2); [`Store::load`] adds the files.
    pub fn new() -> Self {
        let mut slots = vec![None; SLOTS];
        let mut references = vec![None; REFERENCES];
        let mut functions = Vec::with_capacity(REFERENCES);
        for (position, (number, name, minimum, maximum)) in PRIMARY.into_iter().enumerate() {
            functions.push(Function {
                name: name.to_owned(),
                minimum,
                maximum,
                kind: Kind::Primary(number),
            });
            slots[number] = Some(position);
            references[position] = Some(position);
        }
        Store {
            functions,
            slots,
            references,
            parameters: Parameters::default(),
            held: [false; 8],
        }
    }

    /// A user's setting of all eight parameters (8.7: the script forms).
    pub fn set_parameters(&mut self, parameters: Parameters) {
        self.parameters = parameters;
        self.held = [false; 8];
    }

    /// A user's setting of the four online parameters (8.1 … 8.4); the
    /// simulation four stay as they are.
    pub fn set_online(&mut self, online: ParameterSet) {
        self.parameters.online = online;
        self.held[..4].fill(false);
    }

    /// A user's setting of the online member and enemy only (8.2: the
    /// enemy choice's use of function 68).
    pub fn set_online_member_and_enemy(&mut self, member: u16, enemy: u16) {
        self.parameters.online.member = Some(member);
        self.parameters.online.enemy = Some(enemy);
        self.held[..2].fill(false);
    }

    /// Loads the file `name` of [`FILES`] (3.1) whose full path is
    /// `full_path`, from `bytes` (none when not found): the function goes
    /// to the store's word 9 + its own number (a slot, a second reference
    /// for 128 … 182, a parameter for 2³⁰ − 8 … 2³⁰ − 1), then the file's
    /// own second reference is set to it (3.2).
    pub fn load(
        &mut self,
        name: &str,
        full_path: &str,
        bytes: Option<&[u8]>,
    ) -> Result<(), LoadError> {
        let Some(bytes) = bytes else {
            return Err(LoadError::Failed(LoadFailure {
                log: format!("! Evaluation function : File not found \"{full_path}\""),
            }));
        };
        let version =
            evaluation_function::version_of(bytes).map_err(|e| LoadError::Other(e.to_string()))?;
        if version != evaluation_function::VERSION {
            return Err(LoadError::Failed(LoadFailure {
                log: format!(
                    "! Evaluation function ({full_path}) : Not supported version of the \
                     Evaluation Function Contructor"
                ),
            }));
        }
        let file =
            EvaluationFunctionFile::read(bytes).map_err(|e| LoadError::Other(e.to_string()))?;
        // 32-bit address arithmetic: the word modulo 2³⁰ (3.1).
        let word = (9 + u64::from(file.own_number)) % (1 << 30);
        let index = self.functions.len();
        match word {
            // The store's own word: believed a crash when the AI services
            // are destroyed, what follows unestablished (3.2).
            0 => {
                return Err(LoadError::Other(format!(
                    "evaluation function {name}: own number {} replaces the store's own word, \
                     what follows is unestablished (TODO(#1836))",
                    file.own_number
                )));
            }
            // A parameter: it holds the function until a user sets it.
            1..=8 => self.held[word as usize - 1] = true,
            9..=136 => self.slots[word as usize - 9] = Some(index),
            137..=191 => self.references[word as usize - 137] = Some(index),
            _ => {
                return Err(LoadError::Other(format!(
                    "evaluation function {name}: what own number {} overwrites outside the \
                     store is unestablished (TODO(#1836))",
                    file.own_number
                )));
            }
        }
        let mut starts = Vec::with_capacity(file.patterns.len());
        let mut start = 0;
        for p in &file.patterns {
            starts.push(start);
            start += (p.iter())
                .map(|&q| file.inputs[q as usize].value_count as usize)
                .product::<usize>();
        }
        self.functions.push(Function {
            name: file_name(name).to_owned(),
            minimum: file.minimum,
            maximum: file.maximum,
            kind: Kind::File(Rc::new((file, starts))),
        });
        if let Some(position) = FILES.iter().position(|&f| f == name) {
            self.references[PRIMARY.len() + position] = Some(index);
        }
        Ok(())
    }

    /// The first filled slot whose name is `name`, byte for byte (3.3).
    pub fn lookup(&self, name: &[u8]) -> Option<usize> {
        (self.slots.iter())
            .position(|s| s.is_some_and(|f| self.functions[f].name.as_bytes() == name))
    }

    /// Whether slot `number` holds a function.
    pub fn filled(&self, number: usize) -> bool {
        self.slots.get(number).is_some_and(Option::is_some)
    }

    fn slot(&self, number: usize) -> Result<usize, Error> {
        (self.slots.get(number).copied().flatten()).ok_or(Error::EmptySlot(number))
    }

    /// The function the second reference of function `number` holds (3.2).
    fn reference(&self, number: usize) -> Result<usize, Error> {
        (reference_of(number).and_then(|r| self.references[r])).ok_or(Error::EmptySlot(number))
    }

    /// The value of the function in slot `number` (4.4, 5.2).
    pub fn value(&mut self, number: usize, objects: &mut dyn Objects) -> Result<f64, Error> {
        let f = self.slot(number)?;
        self.function_value(f, objects)
    }

    /// The class index with `classes` classes of the function in slot
    /// `number` (4.2, 4.3).
    pub fn class_index(
        &mut self,
        number: usize,
        classes: u32,
        objects: &mut dyn Objects,
    ) -> Result<u32, Error> {
        let f = self.slot(number)?;
        self.function_class_index(f, classes, objects)
    }

    /// A user's value of function `number` (8): through its second
    /// reference (3.2).
    pub fn user_value(&mut self, number: usize, objects: &mut dyn Objects) -> Result<f64, Error> {
        let f = self.reference(number)?;
        self.function_value(f, objects)
    }

    /// A user's class index of function `number` with `classes` classes
    /// (8): through its second reference (3.2).
    pub fn user_class_index(
        &mut self,
        number: usize,
        classes: u32,
        objects: &mut dyn Objects,
    ) -> Result<u32, Error> {
        let f = self.reference(number)?;
        self.function_class_index(f, classes, objects)
    }

    /// The index in `functions` of primary function `number`.
    fn primary(number: usize) -> usize {
        primary_position(number).expect("a primary function")
    }

    fn function_value(&mut self, f: usize, objects: &mut dyn Objects) -> Result<f64, Error> {
        match &self.functions[f].kind {
            Kind::Primary(number) => {
                let number = *number;
                match enemy_base(number) {
                    Some(base) => self.as_enemy(|s| s.function_value(Self::primary(base), objects)),
                    None => self.primary_value(number, objects),
                }
            }
            Kind::File(file) => {
                let file = Rc::clone(file);
                self.file_value(&file.0, &file.1, objects)
            }
        }
    }

    fn function_class_index(
        &mut self,
        f: usize,
        classes: u32,
        objects: &mut dyn Objects,
    ) -> Result<u32, Error> {
        let number = match self.functions[f].kind {
            Kind::Primary(number) => Some(number),
            Kind::File(_) => None,
        };
        if let Some(base) = number.and_then(enemy_base) {
            return self
                .as_enemy(|s| s.function_class_index(Self::primary(base), classes, objects));
        }
        let v = self.function_value(f, objects)?;
        match number {
            Some(0) => Ok(distance_class(v, classes)),
            Some(8) => self.ammo_count_class(v, classes, objects),
            Some(31) => Ok(max_health_class(v, classes)),
            _ => {
                let f = &self.functions[f];
                Ok(range_class(v, f.minimum, f.maximum, classes))
            }
        }
    }

    /// Whether parameter `p` of `set` holds something: an object, or a
    /// file function that replaced it (3.2).
    fn is_set(&self, set: Set, p: Parameter) -> bool {
        self.held[p.word(set)] || p.of(self.parameters.set(set)).is_some()
    }

    /// Parameter `p` of `set` read as an object; none when not set.
    fn object(&self, set: Set, p: Parameter) -> Result<Option<u16>, Error> {
        if self.held[p.word(set)] {
            return Err(Error::Unestablished(format!(
                "evaluation function: the {} parameter holds a file function, what reading it \
                 as an object leads to is unestablished (TODO(#1836))",
                p.name()
            )));
        }
        Ok(p.of(self.parameters.set(set)))
    }

    /// Parameter `p` of `set` read as an object, which must be set.
    fn required(&self, set: Set, p: Parameter) -> Result<u16, Error> {
        self.object(set, p)?.ok_or(Error::NotSet(p.name()))
    }

    /// The set most functions take: online when the online member is set
    /// (4.1).
    fn current(&self) -> Set {
        if self.is_set(Set::Online, Parameter::Member) {
            Set::Online
        } else {
            Set::Simulation
        }
    }

    /// Parameter `p` of the online set when that is set, else of the
    /// simulation set (none: crash): functions 2, 3, 5 and 49.
    fn online_else_simulation(&self, p: Parameter) -> Result<(Set, u16), Error> {
        let set = if self.is_set(Set::Online, p) {
            Set::Online
        } else {
            Set::Simulation
        };
        Ok((set, self.required(set, p)?))
    }

    /// Copies parameter `from` of `set` to `to`, with whether it holds a
    /// file function.
    fn copy_parameter(&mut self, set: Set, from: Parameter, to: Parameter) {
        let v = from.of(self.parameters.set(set));
        *to.of_mut(self.parameters.set_mut(set)) = v;
        self.held[to.word(set)] = self.held[from.word(set)];
    }

    /// `f` with the enemy in the member's place and the enemy's item in
    /// the member's item's place, in the set most functions take, then the
    /// parameters put back (5.4).
    fn as_enemy<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let set = self.current();
        let (saved, held) = (*self.parameters.set(set), self.held);
        self.copy_parameter(set, Parameter::Enemy, Parameter::Member);
        self.copy_parameter(set, Parameter::EnemyItem, Parameter::MemberItem);
        let r = f(self);
        let p = self.parameters.set_mut(set);
        p.member = saved.member;
        p.member_item = saved.member_item;
        for q in [Parameter::Member, Parameter::MemberItem] {
            self.held[q.word(set)] = held[q.word(set)];
        }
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
        self.required(set, Parameter::Member)
    }

    fn enemy(&self, set: Set) -> Result<u16, Error> {
        self.required(set, Parameter::Enemy)
    }

    fn member_item(&self, set: Set) -> Result<u16, Error> {
        self.required(set, Parameter::MemberItem)
    }

    /// Functions 2 and 5: the online member's item's answer when that item
    /// is set, else the simulation member's item's.
    fn item_answer(&self, kind: TypeKind, objects: &mut dyn Objects) -> Result<f64, Error> {
        let (set, item) = self.online_else_simulation(Parameter::MemberItem)?;
        Ok(f64::from(objects.answer(set, item, kind, Role::Item)?))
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
        if self.is_set(Set::Online, Parameter::Member) {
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
    fn primary_value(&mut self, number: usize, objects: &mut dyn Objects) -> Result<f64, Error> {
        let set = self.current();
        let online_member = self.is_set(Set::Online, Parameter::Member);
        Ok(match number {
            0 => {
                let a = objects.position(set, self.member(set)?)?;
                let b = objects.position(set, self.enemy(set)?)?;
                f64::from(distance(a, b))
            }
            1 => f64::from(objects.vertex_type_t0(self.member_item(Set::Simulation)?)?),
            2 => self.item_answer(TypeKind::Equipment, objects)?,
            3 => {
                let (set, item) = self.online_else_simulation(Parameter::MemberItem)?;
                match (set, objects.item_deterioration(set, item)?) {
                    (Set::Online, Some(v)) => 1.0 - v,
                    (Set::Online, None) => 0.0,
                    (Set::Simulation, Some(v)) => v,
                    (Set::Simulation, None) => return Err(Error::FailedCheck(NON_ITEM)),
                }
            }
            4 => self.preference(Preferences::Equipment, 2, 2, objects)?,
            5 => self.item_answer(TypeKind::MainWeapon, objects)?,
            6 => {
                let classes = (self.functions[self.slot(5)?].maximum + 0.5) as u32;
                self.preference(Preferences::MainWeapon, 5, classes, objects)?
            }
            7 => {
                if online_member {
                    return Ok(0.0);
                }
                let item = self.member_item(Set::Simulation)?;
                let v = objects
                    .item_value(item)?
                    .ok_or(Error::FailedCheck(NON_ITEM))?;
                f64::from(v)
            }
            8 => {
                if !online_member {
                    let member = self.member(Set::Simulation)?;
                    if !objects.is_inventory_owner(Set::Simulation, member)? {
                        return Err(Error::FailedCheck(NON_HUMAN_AMMO));
                    }
                }
                0.0
            }
            9 => {
                if !self.is_set(set, Parameter::MemberItem) {
                    return Ok(0.0);
                }
                let member = self.member(set)?;
                let (answering, role) = if objects.is_inventory_owner(set, member)? {
                    (self.member_item(set)?, Role::Item)
                } else {
                    (member, Role::Party)
                };
                f64::from(objects.answer(set, answering, TypeKind::Detector, role)?)
            }
            21 => {
                let (health, maximum) = objects.health(set, self.member(set)?)?;
                self.functions[Self::primary(21)].maximum = maximum;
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
            23 => {
                let member = self.member(set)?;
                f64::from(objects.answer(set, member, TypeKind::Creature, Role::Party)?)
            }
            24 => self.weapon_type(set, objects)?,
            27 | 28 | 29 | 44 | 46 => 0.0,
            30 => f64::from(objects.eye_range(self.member(Set::Simulation)?)?),
            31 => f64::from(objects.max_health_value(self.member(Set::Simulation)?)?),
            45 => {
                if !online_member {
                    return Ok(0.0);
                }
                let member = self.member(Set::Online)?;
                if objects.is_inventory_owner(Set::Online, member)? {
                    f64::from(objects.carried_weight(member)?)
                } else {
                    0.0
                }
            }
            49 => {
                let (set, enemy) = self.online_else_simulation(Parameter::Enemy)?;
                f64::from(objects.answer(set, enemy, TypeKind::Anomaly, Role::Party)?)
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
        let weapon = TypeKind::Weapon;
        let v = match (set, owner) {
            (_, false) => objects.answer(set, member, weapon, Role::Party)?,
            (Set::Online, true) if self.is_set(Set::Online, Parameter::MemberItem) => {
                let item = self.member_item(Set::Online)?;
                objects.answer(Set::Online, item, weapon, Role::Item)?
            }
            (Set::Online, true) => {
                let mut best = 0;
                for w in objects.slot_weapons_with_enough_rounds(member)? {
                    best = best.max(objects.answer(Set::Online, w, weapon, Role::Item)?);
                }
                best
            }
            (Set::Simulation, true) => match objects.referred_item(member)? {
                None => 0,
                Some(item) => {
                    self.parameters.simulation.member_item = Some(item);
                    self.held[Parameter::MemberItem.word(Set::Simulation)] = false;
                    objects.answer(Set::Simulation, item, weapon, Role::Item)?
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
            && let Some(item) = self.object(Set::Simulation, Parameter::MemberItem)?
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

/// The class index of 4.2: *v* − *lo*, *hi* − *lo*, the quotient, the
/// product and the addition of 0.5 each rounded to single precision (the
/// x87 unit's 24-bit precision; the values stay in the normal range). The
/// factor *c* − 1, a 32-bit value, is exact below 2³¹ and rounded to
/// single precision from 2³¹ (*c* = 0 gives 2³²); a sum of 2³² converts
/// to 1.
pub fn range_class(v: f64, minimum: f32, maximum: f32, classes: u32) -> u32 {
    let (lo, hi) = (f64::from(minimum), f64::from(maximum));
    if v <= lo {
        return 0;
    }
    if v as f32 >= maximum {
        return classes.wrapping_sub(1);
    }
    let factor = match classes.wrapping_sub(1) {
        f if f < 1 << 31 => f64::from(f),
        f => f64::from(f as f32),
    };
    // Single-precision operands: an operation in double precision rounded
    // to single is the single-precision operation, except where an
    // operand is wider (v, the factor), whose exact result is kept.
    let (d, error) = two_sum(v, -lo);
    let difference = single(d, error);
    let range = (hi - lo) as f32;
    let quotient = (f64::from(difference) / f64::from(range)) as f32;
    let p = factor * f64::from(quotient);
    let product = single(p, factor.mul_add(f64::from(quotient), -p));
    let sum = (f64::from(product) + 0.5) as f32;
    // Below 2³², the integer part as an unsigned 32-bit number; 2³²
    // itself becomes 1 (4.2).
    if f64::from(sum) >= 4_294_967_296.0 {
        1
    } else {
        sum as u32
    }
}

/// `a` + `b` in double precision and its exact error (Knuth's two-sum).
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let bb = s - a;
    (s, (a - (s - bb)) + (b - bb))
}

/// `high` + `low` (`low` within half a double-precision unit of `high`)
/// rounded once to single precision, to nearest, ties to even.
fn single(high: f64, low: f64) -> f32 {
    let r = high as f32;
    let rd = f64::from(r);
    if low == 0.0 || rd == high {
        return r;
    }
    let other = if high > rd {
        r.next_up()
    } else {
        r.next_down()
    };
    let od = f64::from(other);
    if (rd + od) / 2.0 != high {
        return r;
    }
    // `high` is halfway between two single-precision values: the exact
    // value lies on `low`'s side.
    if (low > 0.0) == (od > rd) { other } else { r }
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
