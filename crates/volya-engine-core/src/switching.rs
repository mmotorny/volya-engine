// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Which of the level's objects are online at the first frame of a New
//! Game (docs/behavior/offline-simulation.md 6.5): the switch distances of
//! `[alife]`, each object's switch capability (the engine's predicates and
//! the shipped scripts' replacements) and the rule, evaluated once at the
//! start positions (6.5.3).
//!
//! No scripts run here. Without them, the scripts' inputs are taken as
//! section 9.1 states them for a New Game: the job-online value the record
//! holds, the actor holds no information portion, so no `[spawner]`
//! condition holds. Once the scripts run, the switch pass takes their
//! replacements instead (smart-terrains.md 9, 10.3:
//! [`crate::simulation::Simulation::set_scripted_switching`]).

use std::io;

use crate::config::{Config, value};
use volya_engine_formats::ltx;
use volya_engine_formats::object::{Kind, Object, ObjectRecord};

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// State flags bit: the object can switch online (6.5.2).
pub const STATE_SWITCH_ONLINE: u32 = 0x02;
/// State flags bit: the object can switch offline.
pub const STATE_SWITCH_OFFLINE: u32 = 0x04;
/// Hanging-lamp light flags: the lamp exists for the first renderer.
pub const LAMP_FIRST_RENDERER: u16 = 0x04;
/// … for the second renderer.
pub const LAMP_SECOND_RENDERER: u16 = 0x08;
/// Job-online mode meaning true (smart-terrains.md 9).
const JOB_ONLINE_TRUE: u8 = 0;
/// Job-online mode meaning "not set" (9.1: 2 in every record).
const JOB_ONLINE_NOT_SET: u8 = 2;
/// Job-online mode followed by a condition list.
const JOB_ONLINE_CONDITION_LIST: u8 = 3;
/// The sections of the scripted artefacts with their own rule (6.5.4).
const ELECTRA_ARTEFACTS: [&str; 3] = [
    "af_electra_flash",
    "af_electra_moonlight",
    "af_electra_sparkler",
];
/// The electra artefacts' distance threshold, metres (6.5.4).
const ELECTRA_DISTANCE: f32 = 50.0;

/// The online and offline distances (6.5.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchDistances {
    pub online: f32,
    pub offline: f32,
    /// The switch distance *d*.
    pub distance: f32,
    /// The switch factor *f*.
    pub factor: f32,
}

impl SwitchDistances {
    /// `d · (1 − f)` and `d · (1 + f)` from `[alife] switch_distance` and
    /// `switch_factor` of `alife`.
    pub fn read(alife: &Config) -> io::Result<Self> {
        let get = |key: &str| {
            alife
                .get("alife", key)
                .flatten()
                .map(value::float)
                .ok_or_else(|| invalid(format!("[alife] has no {key}")))
        };
        Ok(Self::of(get("switch_distance")?, get("switch_factor")?))
    }

    /// The distances of switch distance `d` and factor `f`, in single
    /// precision.
    pub fn of(d: f32, f: f32) -> Self {
        Self {
            online: d * (1.0 - f),
            offline: d * (1.0 + f),
            distance: d,
            factor: f,
        }
    }
}

/// What the scripted replacements read at the start (9.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartState {
    /// The actor's position.
    pub actor: [f32; 3],
    /// The game hour, 0 … 23.
    pub hour: u32,
}

/// Whose scripted replacement of the predicates a record takes
/// (6.5.4), by its class id and section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scripted {
    /// `AI_STL_S`.
    Stalker,
    /// `SM_*`.
    Monster,
    /// The electra artefacts (`SCRPTART` of [`ELECTRA_ARTEFACTS`]).
    Electra,
    /// `SCRPTCAR`.
    Car,
    /// The engine's predicates.
    None,
}

impl Scripted {
    pub fn of(class_id: &str, section: &str) -> Self {
        if class_id == "AI_STL_S" {
            Self::Stalker
        } else if class_id.starts_with("SM_") {
            Self::Monster
        } else if class_id == "SCRPTART" && ELECTRA_ARTEFACTS.contains(&section) {
            Self::Electra
        } else if class_id == "SCRPTCAR" {
            Self::Car
        } else {
            Self::None
        }
    }
}

/// What the switch predicates read from a record: no copy of its names, so
/// the registry holds each once.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub kind: Kind,
    pub scripted: Scripted,
    pub position: [f32; 3],
    pub has_parent: bool,
    /// The Object block's state flags.
    pub state_flags: u32,
    /// The Creature block's health, for creatures.
    pub health: Option<f32>,
    /// Ammunition's rounds left.
    pub rounds_left: Option<u16>,
    /// A hanging lamp's light flags.
    pub lamp_flags: Option<u16>,
    /// A stalker's or monster's job-online value; `None` when not set.
    pub job_online: Option<bool>,
    /// Whether the custom data has a `[spawner]` section.
    pub spawner: bool,
}

impl Candidate {
    pub fn of(record: &ObjectRecord) -> Self {
        let o = &record.object;
        Self {
            kind: record.kind(),
            scripted: Scripted::of(record.class_id.as_str(), &record.header.section),
            position: record.header.position,
            has_parent: record.header.parent_id != 0xFFFF,
            state_flags: o.object_block().state_flags,
            health: o.creature().map(|c| c.health),
            rounds_left: match o {
                Object::Ammunition(a) => Some(a.rounds_left),
                _ => None,
            },
            lamp_flags: match o {
                Object::HangingLamp(l) => Some(l.light_flags),
                _ => None,
            },
            job_online: job_online(o),
            spawner: has_spawner(&o.object_block().custom_data),
        }
    }

    /// What the engine's own predicates read of `record` (6.5.2), without
    /// the scripts' inputs (its job-online value and `[spawner]` section):
    /// a scripted class's base predicates, read at each call.
    pub fn engine_of(record: &ObjectRecord) -> Self {
        let o = &record.object;
        Self {
            kind: record.kind(),
            scripted: Scripted::None,
            position: record.header.position,
            has_parent: record.header.parent_id != 0xFFFF,
            state_flags: o.object_block().state_flags,
            health: o.creature().map(|c| c.health),
            rounds_left: match o {
                Object::Ammunition(a) => Some(a.rounds_left),
                _ => None,
            },
            lamp_flags: match o {
                Object::HangingLamp(l) => Some(l.light_flags),
                _ => None,
            },
            job_online: None,
            spawner: false,
        }
    }

    /// The renderer match `m` of 6.5.2 with the first renderer in
    /// use: true except for a hanging lamp whose light flags lack bit 0x04.
    /// A lamp with neither renderer bit is the game's fatal error (the
    /// owner names the object).
    pub fn renderer_match(&self) -> io::Result<bool> {
        match self.lamp_flags {
            Some(flags) if flags & (LAMP_FIRST_RENDERER | LAMP_SECOND_RENDERER) == 0 => {
                Err(invalid("no renderer type set for hanging-lamp"))
            }
            Some(flags) => Ok(flags & LAMP_FIRST_RENDERER != 0),
            None => Ok(true),
        }
    }

    /// One of the electra artefacts, with a scripted *on* of their own
    /// (6.5.4).
    pub fn is_electra(&self) -> bool {
        self.scripted == Scripted::Electra
    }

    /// The engine's "can switch online" (6.5.2).
    pub fn engine_on(&self, m: bool) -> bool {
        m && self.state_flags & STATE_SWITCH_ONLINE != 0
    }

    /// The engine's "can switch offline" (6.5.2).
    pub fn engine_off(&self, m: bool) -> bool {
        use Kind::*;
        let base = !m || self.state_flags & STATE_SWITCH_OFFLINE != 0;
        match self.kind {
            Zone | Anomaly | VisualAnomaly | TorridZone | LevelChanger | Restrictor | SmartZone
            | TeamBase | Breakable | Climbable => false,
            Player | Stalker | Monster | CrowOrPhantom | MonsterGroup => {
                base && self.health.is_some_and(|h| h > 0.0)
            }
            Ammunition => base && self.rounds_left.is_some_and(|r| r != 0),
            _ => base,
        }
    }

    /// Both predicates `(on, off)` of an offline object at a New Game: the
    /// engine's, or the shipped scripts' replacements (6.5.4), with
    /// the scripts' distances from the record's position.
    pub fn predicates(&self, start: &StartState) -> io::Result<(bool, bool)> {
        self.predicates_in(start, false, self.position)
    }

    /// Both predicates `(on, off)` of the object, `online` or not, the
    /// scripts' distances measured from `node`, the position of its
    /// level-graph node (6.5.4). A `[spawner]` condition never holds
    /// (9.1: each requires an information portion the actor lacks
    /// at the start; we do not evaluate condition lists, and take any for
    /// false). The actor exists and is alive (our choice: the player's
    /// death is not modelled).
    pub fn predicates_in(
        &self,
        state: &StartState,
        online: bool,
        node: [f32; 3],
    ) -> io::Result<(bool, bool)> {
        let m = self.renderer_match()?;
        let on = self.engine_on(m);
        let off = self.engine_off(m);
        let job = self.job_online;
        let off_scripted = job.map_or(off, |j| !j);
        Ok(if self.scripted == Scripted::Stalker {
            // The job value if set; else the engine's without a spawner;
            // else the condition (false), which while offline also needs
            // the engine's. A stalker's `dont_spawn_online` field is a
            // script variable no shipped script sets (6.5.4), so it
            // is taken as false (our omission: no scripts run here).
            let on = match job {
                Some(j) => j,
                None if !self.spawner => on,
                None => false,
            };
            (on, off_scripted)
        } else if self.scripted == Scripted::Monster {
            // As the stalker's, except that an online monster with a
            // spawner whose condition fails keeps the engine's `on` (no
            // record sets `check_distance`).
            let on = match job {
                Some(j) => j,
                None if !self.spawner || online => on,
                None => false,
            };
            (on, off_scripted)
        } else if self.is_electra() {
            let night = state.hour <= 4;
            let d = distance(node, state.actor);
            let on = if self.has_parent {
                true
            } else if online {
                night || d < ELECTRA_DISTANCE
            } else {
                night && d >= ELECTRA_DISTANCE
            };
            (on, off)
        } else if self.scripted == Scripted::Car {
            (on && !self.spawner, off)
        } else {
            (on, off)
        })
    }

    /// Whether the object, of the actor's level and offline at the start,
    /// is online at the first visible frame: one evaluation of 6.5.3
    /// at the stored positions, `on` and (not `off` or distance ≤ the
    /// online distance).
    pub fn online_at_start(
        &self,
        start: &StartState,
        distances: &SwitchDistances,
    ) -> io::Result<bool> {
        let (on, off) = self.predicates(start)?;
        Ok(on && (!off || distance(self.position, start.actor) <= distances.online))
    }
}

/// The rule of 6.5.3: whether an object, `online` or not, is online
/// after one evaluation with predicates `on` and `off` at `distance` from
/// the actor.
pub fn switched(
    online: bool,
    (on, off): (bool, bool),
    distance: f32,
    distances: &SwitchDistances,
) -> bool {
    if online {
        !off || (on && distance <= distances.offline)
    } else {
        on && (!off || distance <= distances.online)
    }
}

/// A stalker's or monster's job-online value as its record holds it:
/// `None` when not set. The saved byte is 0 true, 1 false, 2 none, 3 a
/// condition list (smart-terrains.md 9). A condition list holds when the
/// scripts evaluate it, which they do in their own replacements (the app's
/// switch pass takes those, [`crate::simulation::Simulation::set_scripted_switching`]);
/// without the scripts it is taken for false (our choice: no information
/// portion is held without them).
fn job_online(object: &Object) -> Option<bool> {
    let script = match object {
        Object::Stalker(s) => s.script.as_ref(),
        Object::Monster(m) => m.script.as_ref(),
        _ => None,
    }?;
    job_online_of(script.job_online.as_ref()?.mode)
}

/// The job-online value of saved byte `mode` ([`job_online`]).
fn job_online_of(mode: u8) -> Option<bool> {
    match mode {
        JOB_ONLINE_TRUE => Some(true),
        JOB_ONLINE_NOT_SET => None,
        JOB_ONLINE_CONDITION_LIST => Some(false),
        _ => Some(false),
    }
}

/// Whether custom data `text` has a `[spawner]` section. Text that is not
/// valid LTX counts as none (our choice).
fn has_spawner(text: &str) -> bool {
    let bytes = volya_engine_formats::cp1251::encode(text).unwrap_or_default();
    ltx::parse(&bytes).is_ok_and(|c| c.section("spawner").is_some())
}

/// The Euclidean distance between two points.
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(class: &str, flags: u32, position: [f32; 3]) -> Candidate {
        Candidate {
            kind: Kind::from_class_id(class).unwrap(),
            scripted: Scripted::of(class, "s"),
            position,
            has_parent: false,
            state_flags: flags,
            health: None,
            rounds_left: None,
            lamp_flags: None,
            job_online: None,
            spawner: false,
        }
    }

    fn lamp(flags: u32, light_flags: u16, position: [f32; 3]) -> Candidate {
        Candidate {
            lamp_flags: Some(light_flags),
            ..candidate("O_HLAMP", flags, position)
        }
    }

    fn stalker(flags: u32, health: f32, position: [f32; 3]) -> Candidate {
        Candidate {
            health: Some(health),
            ..candidate("AI_STL_S", flags, position)
        }
    }

    const START: StartState = StartState {
        actor: [0.0; 3],
        hour: 5,
    };
    const DISTANCES: SwitchDistances = SwitchDistances {
        online: 135.0,
        offline: 165.0,
        distance: 150.0,
        factor: 0.1,
    };

    fn online(c: &Candidate) -> bool {
        c.online_at_start(&START, &DISTANCES).unwrap()
    }

    #[test]
    fn distances_from_alife() {
        let c = ltx::parse(b"[alife]\nswitch_distance = 150\nswitch_factor = 0.1\n").unwrap();
        let d = SwitchDistances::read(&c).unwrap();
        assert!((d.online - 135.0).abs() < 1e-4 && (d.offline - 165.0).abs() < 1e-4);
        assert!(SwitchDistances::read(&ltx::parse(b"[alife]\n").unwrap()).is_err());
        assert!(has_spawner("[spawner]\ncond = {+esc_dog_spawn}\n"));
        assert!(!has_spawner("[logic]\nactive = walker\n"));
    }

    #[test]
    fn job_online_bytes() {
        // smart-terrains.md 9: 0 true, 1 false, 2 none, 3 a condition list
        // (false without the scripts).
        assert_eq!(job_online_of(0), Some(true));
        assert_eq!(job_online_of(1), Some(false));
        assert_eq!(job_online_of(2), None);
        assert_eq!(job_online_of(3), Some(false));
    }

    #[test]
    fn lamps_need_the_first_renderer() {
        let far = [500.0, 0.0, 0.0];
        // 0xB55C: first and second renderer; flags without 0x04 (offline
        // switching): online at any distance.
        assert!(online(&lamp(0x03, 0xB55C, far)));
        // Second renderer only: m false, never online.
        assert!(!online(&lamp(0x03, 0x0008, far)));
        assert!(lamp(0x03, 0x0010, far).renderer_match().is_err());
        // Bit 0x04 set: online only within 135 m.
        assert!(!online(&lamp(0x07, 0x04, far)));
        assert!(online(&lamp(0x07, 0x04, [135.0, 0.0, 0.0])));
        // Without bit 0x02 never.
        assert!(!online(&lamp(0x05, 0x04, [1.0, 0.0, 0.0])));
    }

    #[test]
    fn kinds_and_distances() {
        let far = [250.0, 0.0, 0.0];
        let near = [25.0, 0.0, 0.0];
        // Breakables and restrictors never switch offline.
        assert!(online(&candidate("O_BRKBL", 0x07, far)));
        assert!(online(&candidate("SPC_RS_S", 0x07, far)));
        // Physics objects with 0x04 switch by distance.
        assert!(!online(&candidate("O_PHYS_S", 0x07, far)));
        assert!(online(&candidate("O_PHYS_S", 0x07, near)));
        // Ammunition with no rounds never switches offline.
        let empty = Candidate {
            rounds_left: Some(0),
            ..candidate("AMMO", 0x07, far)
        };
        assert!(online(&empty));
        let full = Candidate {
            rounds_left: Some(10),
            ..empty
        };
        assert!(!online(&full));
    }

    #[test]
    fn creatures_and_scripts() {
        let near = [25.0, 0.0, 0.0];
        let far = [250.0, 0.0, 0.0];
        // Camp stalkers (0xFFFFFFBF) online by distance.
        assert!(online(&stalker(0xFFFF_FFBF, 1.0, near)));
        assert!(!online(&stalker(0xFFFF_FFBF, 1.0, far)));
        // Soldiers (0xFFFFFFBB: no 0x04) and the dead at any distance.
        assert!(online(&stalker(0xFFFF_FFBB, 1.0, far)));
        assert!(online(&stalker(0xFFFF_FFBF, 0.0, far)));
        // A [spawner] section keeps them out.
        let spawner = Candidate {
            spawner: true,
            ..stalker(0xFFFF_FFBB, 1.0, near)
        };
        assert!(!online(&spawner));
        // A set job-online value decides both predicates.
        let job = |j| Candidate {
            job_online: Some(j),
            ..spawner.clone()
        };
        assert!(online(&Candidate {
            position: far,
            ..job(true)
        }));
        assert!(!online(&job(false)));
        // The electra artefacts: not at 05:30.
        let electra = Candidate {
            scripted: Scripted::of("SCRPTART", "af_electra_flash"),
            ..candidate("SCRPTART", 0x03, [60.0, 0.0, 0.0])
        };
        assert!(!online(&electra));
        let night = StartState { hour: 2, ..START };
        assert!(electra.online_at_start(&night, &DISTANCES).unwrap());
    }
}
