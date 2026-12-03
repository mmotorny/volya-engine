// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Script API X, movement, sight and memory
//! (docs/behavior/script-api-movement-sight-and-memory.md; section numbers
//! are its): the `game_object` members of stalker movement (3), paths and
//! patrol paths (4), space restrictions (5) and items, weapons and
//! animations (10) here; sight, vision, memory, enemies, dangers and covers
//! in [`super::sight`] (6 – 9, 12); the monsters' in [`super::monsters`]
//! (11). Each object's [`Parts`] hold what the members set and read.
//!
//! The spec owns what each call reads or sets at once; what the engine does
//! behind them over time is the characters' (CH-9 … CH-24): the
//! restrictions and level paths are CH-9's ([`super::restrictors`]); the
//! rest Volya Engine doesn't run yet: the requests are kept and nothing
//! follows them (TODO(#1129)); the senses are [`super::senses`]'. A
//! member whose answer needs such a part raises a script error naming its
//! issue; one whose state the engine keeps answers from it. A stalker's
//! movement (CH-10, `volya_engine_core::stalker_movement`) follows its
//! movement and sight requests ([`GameObjects::stalker_movement_update`],
//! [`GameObjects::stalker_step`]).

use volya_engine_formats::cp1251;
use volya_engine_formats::model;

use super::members::{Call, boolean, member, number};
use super::{Context, Event, GameObject, GameObjects, Kinds, ObjectClass};
use crate::Value;
use crate::classes::EngineClass;
use crate::loader::Scripts;
use crate::values::{Vector, to_bits32, to_f32};
use volya_engine_core::config::{Config, value};
use volya_engine_core::monster_movement::{Kind as MonsterKind, MonsterConfig};
use volya_engine_core::motion_playback::{AnimatedModel, Clock, Notified};
use volya_engine_core::particles::random::Shared;
use volya_engine_core::simulation::graph::{Graph, terrain_masks};
use volya_engine_core::simulation::level_graph::{Accessibility, LevelGraph, LevelPathStep};
use volya_engine_core::simulation::{navigation, restrictions};
use volya_engine_core::stalker_motions::{Outcome, StalkerModel, StalkerMotions, StalkerState};
use volya_engine_core::stalker_movement::{
    Aim, DEFAULT_EXTRAPOLATE_LENGTH, GameVertex, Ground, Movement, MovementConfig, MovementSpeeds,
    PathPoint, Paths, PatrolState, Pending, Request, Sight, Situation, Walk, detail_path,
};
use volya_engine_core::stalker_weapons::item_handler::ItemHandler;
use volya_engine_core::stalker_weapons::{LineOfFire, RankDispersion, StalkerWeaponKeys};
use volya_engine_core::weapons::{ShotEffect, WeaponKind};
use volya_engine_formats::game_graph::TerrainMask;
use volya_engine_formats::patrol_path::{PatrolPath, PatrolPaths};

/// The largest 32-bit float (conventions).
pub const FLT_MAX: f32 = f32::MAX;

/// Section 3's fallbacks: standing, standing still, danger, no path (3 is
/// believed "no path").
pub const STANDING: i32 = 1;
pub const STAND: i32 = 2;
pub const DANGER: i32 = 0;
pub const NO_PATH: i32 = 3;

/// `set_item`'s queue size and interval when not given (10.1).
pub const DEFAULT_QUEUE_SIZE: i32 = -1;
pub const DEFAULT_INTERVAL: u32 = 300;

/// The radius of the accessibility test (4.3, 5).
pub const ACCESSIBLE_RADIUS: f32 = 0.001;

/// A body state, movement type, mental state and path type (3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementStates {
    pub body_state: i32,
    pub movement_type: i32,
    pub mental_state: i32,
    pub path_type: i32,
}

impl Default for MovementStates {
    /// The fallbacks (our choice where a stalker's first states are
    /// unestablished: standing, standing still, danger, no path).
    fn default() -> Self {
        MovementStates {
            body_state: STANDING,
            movement_type: STAND,
            mental_state: DANGER,
            path_type: NO_PATH,
        }
    }
}

/// A stalker's movement request (3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MovementRequest {
    /// The target body state, movement type, mental state, path type.
    pub target: MovementStates,
    pub detail_path_type: i32,
    /// The desired position and direction, kept when marked not set.
    pub desired_position: [f32; 3],
    pub desired_position_set: bool,
    pub desired_direction: [f32; 3],
    pub desired_direction_set: bool,
    pub dest_level_vertex: Option<u32>,
    /// The destination over the game graph the engine's own actions set
    /// (smart-terrain-jobs.md 5.1), which the game path type's pipeline
    /// reads (character-paths.md 6.2 state 0).
    pub dest_game_vertex: Option<u16>,
}

/// A stalker's sight request (6.1): `None` for a field not written.
#[derive(Clone, Debug, PartialEq)]
pub struct SightRequest {
    pub sight_type: i32,
    pub vector: Option<[f32; 3]>,
    pub object: Option<u16>,
    pub a: bool,
    pub b: bool,
    pub c: Option<bool>,
}

impl Default for SightRequest {
    /// Before any `set_sight` (unestablished): `eSightTypeDummy`, nothing
    /// set (our choice).
    fn default() -> Self {
        SightRequest {
            sight_type: -1,
            vector: None,
            object: None,
            a: false,
            b: false,
            c: None,
        }
    }
}

/// A look of the sight's own list (stalker-combat.md 6.1): a sight
/// request with a weight and a kept time.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub request: SightRequest,
    pub weight: f32,
    pub kept_ms: u32,
}

/// The sight's own list of looks and its current one (stalker-combat.md
/// 6.1): while the list isn't empty, the current look is what the sight
/// follows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Looks {
    pub list: Vec<Look>,
    pub current: usize,
}

impl Looks {
    /// The list emptied and filled with `list`, the first look current.
    pub fn fill(&mut self, list: Vec<Look>) {
        *self = Looks { list, current: 0 };
    }

    /// The current look chosen at a sight update (6.1 steps 1 – 3), `draw`
    /// a draw of the core library's sequence (0 … 32,767): its request;
    /// `None` with an empty list.
    ///
    /// Step 1 keeps a look while less than its kept time has passed since
    /// its start time, which no routine sets: it is indeterminate, what the
    /// allocator's block held before (6.1). Here it never lies within the
    /// kept time before now, so step 1 never keeps a look, as 6.1 derives
    /// for any such value.
    pub fn choose(&mut self, draw: impl FnOnce() -> u32) -> Option<SightRequest> {
        // Step 2.
        if self.list.len() > 1 {
            let others = || (self.list.iter().enumerate()).filter(|&(i, _)| i != self.current);
            let sum: f32 = others().map(|(_, l)| l.weight).sum();
            let mark = draw() as f32 * sum * (1.0f32 / 32_767.0);
            let mut running = 0.0f32;
            let mut chosen = None;
            for (i, l) in others() {
                running += l.weight;
                if running > mark {
                    chosen = Some(i);
                    break;
                }
            }
            // Step 3: starting a look records nothing we read.
            if let Some(i) = chosen {
                self.current = i;
            }
        }
        self.list.get(self.current).map(|l| l.request.clone())
    }
}

/// The object handler's target `set_item` gives (10.1).
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectTarget {
    pub action: i32,
    pub object: Option<u16>,
    /// The minimum and maximum queue sizes (CH-20 2.2).
    pub queue: (i32, i32),
    /// The minimum and maximum intervals, ms.
    pub intervals: (u32, u32),
}

/// A stalker's parts (3, 6, 8.1, 10).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StalkerParts {
    pub request: MovementRequest,
    /// The current states, which the movement update moves toward the
    /// request (CH-10 3.4; the path type the working one).
    pub current: MovementStates,
    /// What its section gives its movement (CH-10 1.2), `None` without a
    /// system configuration.
    pub config: Option<std::rc::Rc<MovementConfig>>,
    /// Its movement (CH-10).
    pub movement: Movement,
    /// Its terrain masks online (character-paths.md 6.3), or the report's
    /// description when its section has no `terrain` key; `None` without a
    /// system configuration.
    pub terrain: Option<Result<Vec<TerrainMask>, String>>,
    /// Whether the path is marked to be rebuilt (3, 4.1).
    pub path_outdated: bool,
    pub sight: SightRequest,
    /// The sight's own list of looks (stalker-combat.md 6.1).
    pub looks: Looks,
    /// Its motion state and script animation queue (10.3; CH-11).
    pub motions: StalkerMotions,
    pub ignore_monster_threshold: f32,
    pub max_ignore_monster_distance: f32,
    /// The last target `set_item` or the engine's actions gave its item
    /// handler (10.1).
    pub object_target: Option<ObjectTarget>,
    /// Its item handler (CH-20 2).
    pub handler: ItemHandler,
    /// Its section's dispersion and queue keys (CH-20 1.1, 1.2), read as
    /// it loads; `None` without a system configuration.
    pub weapon_keys: Option<StalkerWeaponKeys>,
    /// Its dispersion factor *f* (CH-20 4.4), set from its character's
    /// rank as it spawns; `None` without a system configuration or a
    /// character.
    pub dispersion_factor: Option<f32>,
    /// Its line-of-fire test (CH-20 4.3) with the frame it ran in: at most
    /// once per frame.
    pub line_of_fire: Option<(u32, LineOfFire)>,
    /// Its own shot effect (CH-20 4.5): set up from each weapon it takes,
    /// kicked by its weapons' shots, relaxed at the end of each of its
    /// client updates while it lives.
    pub shot_effect: ShotEffect,
    /// The bones its section's `bone_head`, `bone_shoulder` and `bone_spin`
    /// name (CH-10 1.2, 6.5), each `None` when the key is absent
    /// (TODO(#2038): how the keys are read is not stated).
    pub turned_bones: [Option<Vec<u8>>; 3],
}

impl StalkerParts {
    /// The angles of its head, shoulder and spine bones
    /// (stalker-movement.md 6.5, [`Movement::bone_angles`]), with its shot
    /// effect's extra heading and pitch while active (CH-20 4.5).
    pub fn bone_angles(&self) -> [(f32, f32); 2] {
        let extra = volya_engine_core::stalker_weapons::bone_turning(self.shot_effect.offsets());
        self.movement.bone_angles(extra)
    }
}

/// A fighter's parts (4, 5, 7.4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FighterParts {
    /// Its patrol path (4.1; character-paths.md 6.4, 6.5).
    pub patrol: PatrolState,
    /// The detail path's extrapolate length; `None` until set, which reads
    /// as the detail path's first value, 8 (CH-10 5.4).
    pub extrapolate_length: Option<f32>,
    /// The detail path marked to be rebuilt (4.2).
    pub detail_path_outdated: bool,
    /// The movement flag; `None` until set (its first value is
    /// unestablished, TODO(#1129)).
    pub movement_enabled: Option<bool>,
    /// Where it was when movement was disabled (4.2).
    pub disabled_at: [f32; 3],
    /// The path marked to be rebuilt (4.2, 5).
    pub path_outdated: bool,
    /// Its own out- and in-restriction texts (5; character-paths.md 2.2,
    /// 2.3): its spawn data's and what scripts added.
    pub own_out_restrictions: Vec<u8>,
    pub own_in_restrictions: Vec<u8>,
    /// The level path search's memory of its last failure
    /// (character-paths.md 5 step 2).
    pub level_path_step: LevelPathStep,
    /// The last level path found (character-paths.md 5, 6.1).
    pub level_path: Option<Vec<u32>>,
}

impl FighterParts {
    /// It comes online with its spawn data's restriction texts
    /// (character-paths.md 2.3), which become its own; its path is marked
    /// to be rebuilt. TODO(#1254): the names of its dynamic restrictions.
    pub fn come_online(&mut self, out: Vec<u8>, inside: Vec<u8>) {
        self.own_out_restrictions = out;
        self.own_in_restrictions = inside;
        self.path_outdated = true;
    }
}

/// A living object's eye (7.4): a creature's raw field of view and range,
/// read from its section as it comes online (CH-13 2.2), `None` before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Eye {
    pub fov: Option<f32>,
    pub range: Option<f32>,
}

/// Script API X's parts of an object, by its kinds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub eye: Option<Eye>,
    pub fighter: Option<FighterParts>,
    pub stalker: Option<StalkerParts>,
    pub monster: Option<super::monsters::Monster>,
}

impl Parts {
    /// The parts an object of `class` with `kinds` has.
    pub fn of(class: ObjectClass, kinds: Kinds) -> Self {
        Parts {
            eye: kinds.has(Kinds::LIVING).then(Eye::default),
            fighter: kinds.has(Kinds::FIGHTER).then(FighterParts::default),
            stalker: kinds.has(Kinds::STALKER).then(StalkerParts::default),
            monster: kinds
                .has(Kinds::MONSTER)
                .then(|| super::monsters::Monster::of(class)),
        }
    }
}

/// A section key's value read without a presence test (F 2.4): the
/// missing-section or missing-key report's description when absent.
pub(super) fn required_float(system: &Config, section: &str, key: &str) -> Result<f32, String> {
    let Some(found) = system.section(section) else {
        return Err(format!("Can't open section '{section}'"));
    };
    match found.get(key) {
        Some(Some(v)) => Ok(value::float(v)),
        Some(None) => Ok(0.0),
        None => Err(format!("Can't find variable {key} in [{section}]")),
    }
}

/// A section key's string value read without a presence test: a missing
/// section or key is the report's description (ltx-config).
fn required_string(system: &Config, section: &str, key: &str) -> Result<String, String> {
    let Some(found) = system.section(section) else {
        return Err(format!("Can't open section '{section}'"));
    };
    match found.get(key) {
        Some(v) => Ok(v.map_or_else(String::new, |v| v.trim().to_owned())),
        None => Err(format!("Can't find variable {key} in [{section}]")),
    }
}

/// A section key's value, `default` when the key is absent.
pub(super) fn float_or(system: Option<&Config>, section: &[u8], key: &str, default: f32) -> f32 {
    let section = cp1251::decode(section);
    system
        .and_then(|s| s.section(&section))
        .and_then(|s| s.get(key))
        .flatten()
        .map_or(default, value::float)
}

/// What an object reads from its section when it loads: a monster its
/// panic threshold (11.3, a missing key fatal: the report's description is
/// the error); a stalker its ignore thresholds as their `restore_` members
/// set them (our choice: their first values are unestablished) and its
/// movement's speeds and torso limits (CH-10 1.2; a missing speed or
/// `movement_speeds` key fatal), its body and head facing as its placement
/// does (CH-10 6.4: minus the yaw); a stalker also its panic threshold
/// (stalker-combat.md 1.2: the section's key, read without a presence
/// test, then its specific character's value when that is at least 10⁻⁷
/// in size; our placement: the character's value is applied here, as it
/// comes online).
pub(crate) fn load(o: &mut GameObject, system: Option<&Config>) -> Result<(), String> {
    let section = o.section.clone().unwrap_or_default();
    if let (Some(s), Some(system)) = (o.stalker.as_mut(), system) {
        let threshold = required_float(system, &cp1251::decode(&section), "panic_threshold")?;
        let character = s.character_panic_threshold;
        s.panic_threshold = if character.abs() >= 1e-7 {
            character
        } else {
            threshold
        };
    }
    if let Some(monster) = &mut o.movement.monster {
        let Some(system) = system else {
            return Err("no system configuration".into());
        };
        let threshold = required_float(system, &cp1251::decode(&section), "panic_threshold")?;
        monster.panic_threshold = threshold;
        monster.default_panic_threshold = threshold;
        // CH-12 2, 4: its velocities as its section loads; its motions'
        // variants are counted from its model at its first frame (4.1).
        let class_id = String::from_utf8_lossy(&o.class_id.to_be_bytes()).into_owned();
        if let Some(kind) = MonsterKind::of_class_id(&class_id) {
            let name = cp1251::decode(&section);
            let config = MonsterConfig::read(system, &name, kind)?;
            monster.config = Some(std::rc::Rc::new(config));
            let k = o.placement[2];
            monster.movement.spawn(k[0].atan2(k[2]));
            monster.movement.reinitialise();
            monster.frame_at = None;
        }
    }
    if let Some(s) = &mut o.movement.stalker {
        s.ignore_monster_threshold = float_or(system, &section, "ignore_monster_threshold", 1.0);
        s.max_ignore_monster_distance = float_or(system, &section, "max_ignore_distance", 0.0);
        let name = cp1251::decode(&section);
        if let Some(system) = system {
            let speeds = required_string(system, &name, "movement_speeds")?;
            let speeds = MovementSpeeds::read(system, &speeds)?;
            let degrees = |key| system.get(&name, key).flatten().map(value::float);
            let config = MovementConfig::new(
                speeds,
                degrees("max_left_torso_angle"),
                degrees("max_right_torso_angle"),
            );
            s.config = Some(std::rc::Rc::new(config));
            s.terrain = Some(online_terrain(system, &name, &o.custom_data));
            // CH-20 1.1, 1.2: read at its reload.
            s.weapon_keys =
                Some(StalkerWeaponKeys::read(system, &name).map_err(|e| e.to_string())?);
            s.turned_bones = ["bone_head", "bone_shoulder", "bone_spin"].map(|key| {
                let bone = system.get(&name, key).flatten()?;
                Some(bone.trim().as_bytes().to_vec())
            });
        }
        // CH-20 2.1: its item handler set up at its reinitialisation (our
        // placement: as it loads).
        s.handler.setup();
        s.line_of_fire = None;
        let k = o.placement[2];
        s.movement.spawn(-k[0].atan2(k[2]));
    }
    sync_headings(o);
    Ok(())
}

/// A stalker's dispersion factor (CH-20 4.4), set as it spawns from its
/// character's rank, after its values come online (script API Q 2.1):
/// none without a character; `[ranks_properties]`' keys read without a
/// presence test.
pub(crate) fn set_dispersion_factor(o: &mut GameObject, system: &Config) -> Result<(), String> {
    let rank = o.relations.character.map(|c| c.rank);
    let Some(s) = o.movement.stalker.as_mut() else {
        return Ok(());
    };
    s.dispersion_factor = match rank {
        Some(r) => Some(
            RankDispersion::read(system)
                .map_err(|e| e.to_string())?
                .factor(r),
        ),
        None => None,
    };
    Ok(())
}

/// A stalker's terrain masks online (character-paths.md 6.3): by OS 7.4's
/// reading of a `terrain` key in section `[alife]` of its custom data
/// `custom`, else of its section's (TODO(#1872): when they are read; a
/// missing key is the report's description, ltx-config).
fn online_terrain(
    system: &Config,
    section: &str,
    custom: &[u8],
) -> Result<Vec<TerrainMask>, String> {
    let custom = volya_engine_formats::ltx::parse(custom).unwrap_or_default();
    match custom.get("alife", "terrain").flatten() {
        Some(t) => Ok(terrain_masks(t, &custom)),
        None => required_string(system, section, "terrain").map(|t| terrain_masks(&t, system)),
    }
}

/// A script error for an answer the engine can't give yet (our wording).
pub(super) fn unavailable(c: &Call, issue: u32) -> String {
    format!("game_object:{}: not available yet (TODO(#{issue}))", c.name)
}

fn none() -> Result<Vec<Value>, String> {
    Ok(Vec::new())
}

/// `movement_enabled(on)` on fighter `o` (4.2): disabling records its
/// position; enabling again marks the path to be rebuilt when it has
/// moved by 0.001 or more on any axis since. Nothing for another object.
pub(crate) fn set_movement_enabled(o: &mut GameObject, on: bool) {
    let p = position(o);
    if let Some(f) = &mut o.movement.fighter {
        if on {
            let moved = (0..3).any(|i| (p[i] - f.disabled_at[i]).abs() >= 0.001);
            if f.movement_enabled == Some(false) && moved {
                f.path_outdated = true;
            }
        } else {
            f.disabled_at = p;
        }
        f.movement_enabled = Some(on);
    }
}

pub(super) fn position(o: &GameObject) -> [f32; 3] {
    let p = o.placement[3];
    [p[0], p[1], p[2]]
}

/// The members of 3, 4, 5 and 10, then those of [`super::sight`] and
/// [`super::monsters`].
pub(super) fn game_object_members(class: EngineClass, ctx: &Context) -> EngineClass {
    let class = stalker_movement(class, ctx);
    let class = paths(class, ctx);
    let class = restrictions(class, ctx);
    let class = items(class, ctx);
    let class = super::sight::game_object_members(class, ctx);
    super::monsters::game_object_members(class, ctx)
}

/// Every class of the spec but `game_object`.
pub(super) fn classes(ctx: &Context) -> Vec<EngineClass> {
    let mut classes = super::sight::classes(ctx);
    classes.extend(super::monsters::classes(ctx));
    classes
}

fn stalker<'a>(c: &'a mut Call) -> Result<Option<&'a mut StalkerParts>, String> {
    Ok(c.object()?.movement.stalker.as_mut())
}

fn fighter<'a>(c: &'a mut Call) -> Result<Option<&'a mut FighterParts>, String> {
    Ok(c.object()?.movement.fighter.as_mut())
}

/// 3.
fn stalker_movement(class: EngineClass, ctx: &Context) -> EngineClass {
    type Set = fn(&mut MovementRequest, i32);
    let setters: [(&'static str, Set); 5] = [
        ("set_body_state", |r, v| r.target.body_state = v),
        ("set_movement_type", |r, v| r.target.movement_type = v),
        ("set_mental_state", |r, v| r.target.mental_state = v),
        ("set_path_type", |r, v| r.target.path_type = v),
        ("set_detail_path_type", |r, v| r.detail_path_type = v),
    ];
    let mut class = class;
    for (name, set) in setters {
        class = member(class, ctx, name, move |c| {
            let v = to_bits32(c.number(0)?);
            if let Some(s) = stalker(c)? {
                set(&mut s.request, v);
            }
            none()
        });
    }
    type Get = fn(&StalkerParts) -> i32;
    let getters: [(&'static str, Get, i32); 7] = [
        ("body_state", |s| s.current.body_state, STANDING),
        (
            "target_body_state",
            |s| s.request.target.body_state,
            STANDING,
        ),
        ("movement_type", |s| s.current.movement_type, STAND),
        (
            "target_movement_type",
            |s| s.request.target.movement_type,
            STAND,
        ),
        ("mental_state", |s| s.current.mental_state, DANGER),
        (
            "target_mental_state",
            |s| s.request.target.mental_state,
            DANGER,
        ),
        ("path_type", |s| s.current.path_type, NO_PATH),
    ];
    for (name, get, fallback) in getters {
        class = member(class, ctx, name, move |c| {
            Ok(number(stalker(c)?.map_or(fallback, |s| get(s))))
        });
    }
    // Always 0, whatever the target.
    let class = member(class, ctx, "detail_path_type", |_| Ok(number(0)));
    let class = member(class, ctx, "set_desired_position", |c| {
        let p = match c.arg(0) {
            Value::Nil => None,
            _ => Some(c.vector(0)?),
        };
        if let Some(s) = stalker(c)? {
            match p {
                Some(p) => {
                    s.request.desired_position = [p.x, p.y, p.z];
                    s.request.desired_position_set = true;
                }
                None => s.request.desired_position_set = false,
            }
        }
        none()
    });
    let class = member(class, ctx, "set_desired_direction", |c| {
        let d = match c.arg(0) {
            Value::Nil => None,
            _ => Some(c.vector(0)?),
        };
        if let Some(s) = stalker(c)? {
            match d {
                Some(d) => {
                    s.request.desired_direction = [d.x, d.y, d.z];
                    s.request.desired_direction_set = true;
                }
                None => s.request.desired_direction_set = false,
            }
        }
        none()
    });
    let class = member(class, ctx, "set_dest_level_vertex_id", |c| {
        let v = to_bits32(c.number(0)?) as u32;
        let vertices = c.objects.level_vertex_lights.len();
        if let Some(s) = stalker(c)?
            && (v as usize) < vertices
        {
            if s.request.dest_level_vertex != Some(v) {
                s.path_outdated = true;
            }
            s.request.dest_level_vertex = Some(v);
        }
        none()
    });
    member(class, ctx, "head_orientation", |c| {
        let o = c.object()?;
        let head = o.stalker.as_ref().map(|s| (s.head_heading.0, s.head_pitch));
        let Some((head, pitch)) = head else {
            return Ok(vec![c.new_vector([FLT_MAX; 3])]);
        };
        let d = crate::values::direction_of(-head, -pitch);
        Ok(vec![c.new_vector([d.x, d.y, d.z])])
    })
}

/// Whether the level has patrol path `name` with point `point`.
fn patrol_point(c: &Call, name: &[u8], point: i32) -> bool {
    let physics = c.ctx.physics.borrow();
    point >= 0
        && (physics.level.as_ref()).is_some_and(|l| l.patrol_point(name, point as u32).is_some())
}

/// 4.
fn paths(class: EngineClass, ctx: &Context) -> EngineClass {
    let class = member(class, ctx, "set_patrol_path", |c| {
        let name = c.text(0)?;
        let start = to_bits32(c.number(1)?);
        let route = to_bits32(c.number(2)?);
        let random = c.boolean(3)?;
        // A name without a patrol path is unestablished: the path is
        // cleared (believed).
        let name = patrol_point(c, &name, 0).then_some(name);
        if c.object()?.movement.stalker.is_none() {
            return none();
        }
        let Some(f) = fighter(c)? else {
            return none();
        };
        let p = &mut f.patrol;
        if p.name != name {
            p.name = name;
            p.current = -1;
            p.previous = -1;
            p.start = -1;
        }
        if p.start_type != start || p.route_type != route {
            p.outdated = true;
        }
        p.start_type = start;
        p.route_type = route;
        p.random = random;
        none()
    });
    let class = member(class, ctx, "patrol", |c| {
        let o = c.object()?;
        let stalker = o.movement.stalker.is_some();
        let name = o
            .movement
            .fighter
            .as_ref()
            .and_then(|f| f.patrol.name.clone());
        // Another scripted object's is its scripted part's, unestablished
        // (CH-24, TODO(#974)): "".
        Ok(vec![Value::String(match name {
            Some(name) if stalker => name,
            _ => Vec::new(),
        })])
    });
    let class = member(class, ctx, "get_current_point_index", |c| {
        Ok(number(fighter(c)?.map_or(-1, |f| f.patrol.current)))
    });
    let class = member(class, ctx, "set_start_point", |c| {
        let i = to_bits32(c.number(0)?);
        set_point(c, i, |p, i| p.start = i)
    });
    let class = member(class, ctx, "set_previous_point", |c| {
        let i = to_bits32(c.number(0)?);
        set_point(c, i, |p, i| p.previous = i)
    });
    let class = member(class, ctx, "patrol_path_make_inactual", |c| {
        if let Some(f) = fighter(c)? {
            f.patrol.outdated = true;
        }
        none()
    });
    // A stalker's path (CH-10); no other fighter's path is built
    // (TODO(#1129)).
    let class = member(class, ctx, "path_completed", |c| {
        let o = c.object()?;
        let f = o.movement.fighter.as_ref();
        let outdated = f.is_some_and(|f| f.path_outdated || f.detail_path_outdated);
        let completed = (o.movement.stalker.as_ref())
            .is_some_and(|s| !s.path_outdated && s.movement.path_completed());
        Ok(boolean(completed && !outdated))
    });
    let class = member(class, ctx, "location_on_path", |c| {
        if matches!(c.arg(1), Value::Nil) {
            return Ok(number(-1));
        }
        let o = c.object()?;
        if o.movement.fighter.is_none() {
            return Ok(number(-1));
        }
        let d = to_f32(c.number(0)?);
        let o = c.object()?;
        let p = position(o);
        let vertex = o.level_vertex;
        let stalker = o.movement.stalker.as_ref();
        let on_path = stalker.and_then(|s| s.movement.detail.as_ref()?.location(d));
        let is_stalker = stalker.is_some();
        let out = c.arg(1).clone();
        c.o.set(&out, Vector::new(p[0], p[1], p[2]));
        // A stalker's detail path beyond its current point gives that
        // point's level vertex; without one the result is its level vertex
        // (CH-10 5.4). Another fighter's without one is a number of its
        // movement state, unestablished which (TODO(#1129)).
        if let Some((q, k)) = on_path {
            c.o.set(&out, Vector::new(q[0], q[1], q[2]));
            return Ok(number(k));
        }
        if is_stalker {
            return Ok(number(vertex));
        }
        Err(unavailable(c, 1129))
    });
    let class = member(class, ctx, "extrapolate_length", |c| {
        if c.args.is_empty() {
            return Ok(number(fighter(c)?.map_or(0.0, |f| {
                f.extrapolate_length.unwrap_or(DEFAULT_EXTRAPOLATE_LENGTH)
            })));
        }
        let v = to_f32(c.number(0)?);
        if let Some(f) = fighter(c)? {
            if f.extrapolate_length
                .is_none_or(|old| (old - v).abs() >= 0.00001)
            {
                f.detail_path_outdated = true;
            }
            f.extrapolate_length = Some(v);
        }
        none()
    });
    let class = member(class, ctx, "movement_enabled", |c| {
        if c.args.is_empty() {
            return match fighter(c)? {
                None => Ok(boolean(false)),
                Some(f) => match f.movement_enabled {
                    Some(v) => Ok(boolean(v)),
                    None => Err(unavailable(c, 1129)),
                },
            };
        }
        let on = c.boolean(0)?;
        set_movement_enabled(c.object()?, on);
        none()
    });
    // 4.3: the walk toward a target with accessible only
    // (level-graph.md 3.5) from a vertex accessible to the fighter
    // (character-paths.md 3.3), the fighter's border cleared from the
    // accessibility bits as around its level path search
    // (character-paths.md 5 step 1).
    member(class, ctx, "vertex_in_direction", |c| {
        let vertex = to_bits32(c.number(0)?) as u32;
        let d = c.vector(1)?;
        let distance = to_f32(c.number(2)?);
        if fighter(c)?.is_none() {
            return Ok(number(-1));
        }
        let id = c.id;
        let found = c.objects.with_restrictions(id, |g, r, border| {
            if !r.accessible_vertex(g, vertex) {
                return None;
            }
            let mut bits = Accessibility::default();
            bits.clear(border);
            let d = [d.x, d.y, d.z];
            let to = crate::level::vertices::vertex_in_direction(
                g.ai,
                g.links,
                vertex,
                d,
                distance,
                Some(&bits),
            );
            // A result that isn't a valid vertex gives `vertex` itself.
            Some(to.filter(|&k| g.valid(k)).unwrap_or(vertex))
        });
        // Not accessible: a diagnostic (dropped) and −1.
        match found {
            Some(found) => Ok(number(found.map_or(-1, |k| k as i32))),
            None => Err(format!(
                "game_object:{}: without a level graph (unestablished, TODO(#1889))",
                c.name
            )),
        }
    })
}

fn set_point(c: &mut Call, i: i32, set: fn(&mut PatrolState, i32)) -> Result<Vec<Value>, String> {
    let name = fighter(c)?.and_then(|f| f.patrol.name.clone());
    let Some(name) = name else {
        return none();
    };
    if patrol_point(c, &name, i)
        && let Some(f) = fighter(c)?
    {
        set(&mut f.patrol, i);
    }
    none()
}

/// The restrictions of 5 (character-paths.md 2.2 – 4).
fn restrictions(class: EngineClass, ctx: &Context) -> EngineClass {
    let class = member(class, ctx, "add_restrictions", |c| {
        let (out, inside) = (c.text(0)?, c.text(1)?);
        if let Some(f) = fighter(c)? {
            // 2.3.
            if !out.is_empty() || !inside.is_empty() {
                f.own_out_restrictions = restrictions::union(&f.own_out_restrictions, &out);
                f.own_in_restrictions = restrictions::union(&f.own_in_restrictions, &inside);
            }
            f.path_outdated = true;
        }
        none()
    });
    let class = member(class, ctx, "remove_restrictions", |c| {
        let (out, inside) = (c.text(0)?, c.text(1)?);
        if let Some(f) = fighter(c)? {
            if !out.is_empty() || !inside.is_empty() {
                f.own_out_restrictions = restrictions::difference(&f.own_out_restrictions, &out);
                f.own_in_restrictions = restrictions::difference(&f.own_in_restrictions, &inside);
            }
            f.path_outdated = true;
        }
        none()
    });
    let class = member(class, ctx, "remove_all_restrictions", |c| {
        let id = c.id;
        let Some((out, inside)) = c.objects.combined_restrictions(id) else {
            return none();
        };
        // TODO(#1254): the simulation object's dynamic lists emptied.
        if let Some(f) = fighter(c)? {
            if !out.is_empty() || !inside.is_empty() {
                f.path_outdated = true;
            }
            f.own_out_restrictions.clear();
            f.own_in_restrictions.clear();
        }
        none()
    });
    let class = member(class, ctx, "in_restrictions", |c| {
        let combined = c.objects.combined_restrictions(c.id);
        Ok(vec![Value::String(combined.map_or(Vec::new(), |(_, i)| i))])
    });
    let class = member(class, ctx, "out_restrictions", |c| {
        let combined = c.objects.combined_restrictions(c.id);
        Ok(vec![Value::String(combined.map_or(Vec::new(), |(o, _)| o))])
    });
    let class = member(class, ctx, "base_in_restrictions", |c| {
        let own = fighter(c)?.map(|f| f.own_in_restrictions.clone());
        Ok(vec![Value::String(own.unwrap_or_default())])
    });
    let class = member(class, ctx, "base_out_restrictions", |c| {
        let own = fighter(c)?.map(|f| f.own_out_restrictions.clone());
        Ok(vec![Value::String(own.unwrap_or_default())])
    });
    let class = member(class, ctx, "accessible", |c| {
        enum Of {
            Vertex(u32),
            Position([f32; 3]),
        }
        let of = match c.arg(0) {
            Value::Number(_) => Of::Vertex(to_bits32(c.number(0)?) as u32),
            _ => {
                let p = c.vector(0)?;
                Of::Position([p.x, p.y, p.z])
            }
        };
        if fighter(c)?.is_none() {
            return Ok(boolean(false));
        }
        let id = c.id;
        let answer = c.objects.with_restrictions(id, |g, r, _| match of {
            Of::Vertex(k) => r.accessible_vertex(g, k),
            Of::Position(p) => r.accessible_position(g, p),
        });
        match answer {
            Some(a) => Ok(boolean(a)),
            // Without a level graph nothing is restricted (our choice).
            None => Ok(boolean(true)),
        }
    });
    member(class, ctx, "accessible_nearest", |c| {
        let p = c.vector(0)?;
        c.vector(1)?;
        if fighter(c)?.is_none() {
            return Ok(number(-1));
        }
        let id = c.id;
        let found = (c.objects).with_restrictions(id, |g, r, border| {
            r.accessible_nearest(g, border, [p.x, p.y, p.z])
        });
        // Section 4: without restrictions, or without a candidate,
        // unestablished (believed a crash): a script error.
        let Some((k, point)) = found.flatten() else {
            return Err(format!(
                "game_object:{}: no accessible vertex near the restrictions' border (unestablished)",
                c.name
            ));
        };
        let out = c.arg(1).clone();
        c.o.set(&out, Vector::new(point[0], point[1], point[2]));
        Ok(number(k as i32))
    })
}

/// A stalker's `weapon_strapped()` and `weapon_unstrapped()` (10.2,
/// [`super::item_handler::strapped`]); `None` for another object, which
/// answers false to both.
fn strapped_answers(c: &mut Call) -> Result<Option<(bool, bool)>, String> {
    let system = c.ctx.physics.borrow().system.clone();
    let inventories = c.objects.inventories();
    let id = c.id;
    let Some(s) = stalker(c)? else {
        return Ok(None);
    };
    let mut inventories = inventories.borrow_mut();
    let Some(owner) = inventories.owner_mut(id) else {
        return Ok(Some((false, true)));
    };
    Ok(Some(match &system {
        Some(system) => super::item_handler::strapped(system, &s.handler, &mut owner.inventory),
        // Without a system configuration no weapon can be strapped.
        None => (false, true),
    }))
}

/// The player, alive and the level's controlled object (10.4; TODO(#1057):
/// no vehicles, so the player is always the controlled object).
fn controlled_player(c: &Call) -> Option<u16> {
    let player = c.objects.iter().find(|o| o.kinds.has(Kinds::PLAYER))?;
    let alive = player.entity.as_ref().is_some_and(|e| e.health > 0.0);
    alive.then_some(player.id)
}

/// The event of 10.4 to the player: hide (`true`) or restore its weapon,
/// slot −1 (believed: all slots).
pub(super) fn hide_weapon_event(c: &mut Call, hide: bool) {
    if let Some(player) = controlled_player(c) {
        c.objects.push(Event::HideWeapon {
            player,
            hide,
            slot: -1,
        });
    }
}

/// 10.
fn items(class: EngineClass, ctx: &Context) -> EngineClass {
    let class = member(class, ctx, "set_item", |c| {
        let action = to_bits32(c.number(0)?);
        let object = c.handle(1)?;
        let queue_size = match c.args.len() {
            0..=2 => DEFAULT_QUEUE_SIZE,
            _ => to_bits32(c.number(2)?),
        };
        let interval = match c.args.len() {
            0..=3 => DEFAULT_INTERVAL,
            _ => to_bits32(c.number(3)?) as u32,
        };
        if stalker(c)?.is_none() {
            return none();
        }
        let system = c.ctx.physics.borrow().system.clone();
        let now = c.ctx.services.borrow().device.time_global();
        let target = ObjectTarget {
            action,
            object,
            queue: (queue_size, queue_size),
            intervals: (interval, interval),
        };
        let id = c.id;
        super::item_handler::set_goal_in(c.objects, system.as_deref(), now, id, target)?;
        none()
    });
    // A weapon with a magazine (a weapon but the knife) takes it as its
    // fire queue size (CH-20 2.2, WF 5).
    let class = member(class, ctx, "set_queue_size", |c| {
        let n = to_bits32(c.number(0)?);
        let inventories = c.objects.inventories();
        let mut inventories = inventories.borrow_mut();
        let weapon = (inventories.item_mut(c.id)).and_then(|i| i.weapon.as_mut());
        if let Some(w) = weapon.filter(|w| w.kind != WeaponKind::Knife) {
            w.trigger.queue = n;
        }
        none()
    });
    let class = member(class, ctx, "weapon_strapped", |c| {
        Ok(boolean(strapped_answers(c)?.is_some_and(|(s, _)| s)))
    });
    let class = member(class, ctx, "weapon_unstrapped", |c| {
        Ok(boolean(strapped_answers(c)?.is_some_and(|(_, u)| u)))
    });
    let class = member(class, ctx, "accuracy", |c| {
        if !c.object()?.kinds.has(Kinds::INVENTORY_OWNER) {
            return Ok(number(-1));
        }
        let inventories = c.objects.inventories();
        let inventories = inventories.borrow();
        let inventory = inventories.owner(c.id).map(|o| &o.inventory);
        // Another inventory owner's accuracy is not CH-20's; a stalker's
        // needs its keys (a system configuration) and its character.
        let answer = (c.object()?.movement.stalker.as_ref())
            .and_then(|s| super::item_handler::accuracy(s, inventory));
        match answer {
            Some(a) => Ok(number(a)),
            None => Err(unavailable(c, 1912)),
        }
    });
    let class = member(class, ctx, "add_animation", |c| {
        let name = c.text(0)?;
        let (a, b) = (c.boolean(1)?, c.boolean(2)?);
        // A name the model lacks: the diagnostic goes to the routine that
        // returns at once (M 2.3), nothing is appended (CH-11 8.1).
        if let Some(s) = stalker(c)? {
            s.motions.add_animation(&name, a, b);
        }
        none()
    });
    let class = member(class, ctx, "clear_animations", |c| {
        if let Some(s) = stalker(c)? {
            s.motions.clear_animations();
        }
        none()
    });
    let class = member(class, ctx, "animation_count", |c| {
        Ok(number(
            stalker(c)?.map_or(-1, |s| s.motions.animation_count() as i32),
        ))
    });
    let class = member(class, ctx, "animation_slot", |c| {
        let o = c.object()?;
        if !o.kinds.has(Kinds::ITEM) {
            return Ok(number(-1));
        }
        // weapon-attachment.md 1.4: an item with a first-person part
        // (weapons, grenades, the bolt, artefacts) answers its section's
        // `animation_slot`, which it reads when it loads its section
        // (required). TODO(#1894): the answer of another item.
        if !has_first_person_part(o) {
            return Err(unavailable(c, 1894));
        }
        let section = cp1251::decode(o.section.as_deref().unwrap_or_default());
        let system = c.ctx.physics.borrow().system.clone();
        let Some(system) = system else {
            return Err(unavailable(c, 1894));
        };
        let slot = system
            .read(&section, "animation_slot")
            .map_err(|e| e.to_string())?;
        Ok(number(value::int(slot) as i32))
    });
    // TODO(#1129): the objects' models aren't animated for the scripts, so
    // every call gives the diagnostic and does nothing.
    let class = member(class, ctx, "play_cycle", |c| {
        c.text(0)?;
        if c.args.len() > 1 {
            c.boolean(1)?;
        }
        none()
    });
    let class = member(class, ctx, "hide_weapon", |c| {
        hide_weapon_event(c, true);
        none()
    });
    member(class, ctx, "restore_weapon", |c| {
        hide_weapon_event(c, false);
        none()
    })
}

/// Whether item `o` has a first-person part (weapon-attachment.md 1.4):
/// a weapon, a grenade (`G_F1`, `G_RGD5`), the bolt (`II_BOLT`) or an
/// artefact (`AF_*`, `ARTEFACT`, `SCRPTART`).
fn has_first_person_part(o: &GameObject) -> bool {
    let bytes = o.class_id.to_be_bytes();
    let class = String::from_utf8_lossy(&bytes);
    let class = class.trim_end();
    o.kinds.has(Kinds::WEAPON)
        || matches!(
            class,
            "G_F1" | "G_RGD5" | "II_BOLT" | "ARTEFACT" | "SCRPTART"
        )
        || class.starts_with("AF_")
}

/// What a stalker's movement update reads beyond the objects: the game's
/// patrol paths (spec N) and the simulation's game graph (OS 7.4).
#[derive(Clone, Copy, Default)]
pub struct MovementWorld<'a> {
    pub patrol_paths: Option<&'a PatrolPaths>,
    pub game_graph: Option<&'a Graph>,
}

/// How a movement update runs: from its start, or going on after the
/// callback it stopped for, with the extrapolate callback's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementStep {
    Update,
    Resume(Option<bool>),
}

/// The game graph search of one stalker (character-paths.md 6.2, 6.3).
pub(super) struct GameSearch<'a> {
    graph: &'a Graph,
    /// Its game vertex.
    start: u16,
    terrain: Option<&'a Result<Vec<TerrainMask>, String>>,
}

/// The paths of one stalker's movement (CH-10's [`Paths`]): the level
/// graph under its restrictions (character-paths.md 3 – 6.1), the patrol
/// paths and the game graph.
pub(super) struct StalkerPaths<'a> {
    pub(super) graph: LevelGraph<'a>,
    pub(super) order: Option<&'a [u32]>,
    pub(super) restrictions: restrictions::Restrictions<'a>,
    pub(super) border: &'a [u32],
    pub(super) step: &'a mut LevelPathStep,
    pub(super) level_path: &'a mut Option<Vec<u32>>,
    pub(super) log: &'a mut Vec<String>,
    pub(super) patrol_paths: Option<&'a PatrolPaths>,
    pub(super) game: Option<GameSearch<'a>>,
    pub(super) random: Option<&'a Shared>,
    /// Its name and its default out-, default in-, out- and in-restriction
    /// texts.
    pub(super) report: (String, [String; 4]),
}

impl Paths for StalkerPaths<'_> {
    fn level_vertex_of(&mut self, position: [f32; 3]) -> Option<u32> {
        restrictions::level_vertex_of(&self.graph, position)
    }

    fn vertex_position(&mut self, vertex: u32) -> Option<[f32; 3]> {
        self.graph.ai.position(vertex)
    }

    fn accessible_destination(&mut self, vertex: u32, end: [f32; 3]) -> Option<(u32, [f32; 3])> {
        let r = &self.restrictions;
        let d = r.accessible_destination(&self.graph, self.border, vertex, end)?;
        Some((d.vertex, d.end_position))
    }

    fn level_path(&mut self, start: u32, goal: u32) -> Option<Vec<u32>> {
        let r = &self.restrictions;
        let path = r.level_path(&self.graph, self.border, self.step, start, goal);
        self.level_path.clone_from(&path);
        path
    }

    fn detail_path(&mut self, build: &detail_path::Build) -> Option<Vec<PathPoint>> {
        // character-paths.md 5: the border disabled while it is built,
        // when the start vertex is accessible.
        let mut disabled = self.graph.accessibility.clone();
        let start = build.level_path.first().copied()?;
        if self.restrictions.accessible_vertex(&self.graph, start) {
            disabled.clear(self.border);
        }
        let ground = Ground {
            graph: LevelGraph {
                accessibility: &disabled,
                ..self.graph
            },
            order: self.order,
        };
        detail_path::build(&ground, build)
    }

    fn log(&mut self, message: String) {
        self.log.push(message);
    }

    fn accessible_position(&mut self, position: [f32; 3]) -> bool {
        self.restrictions.accessible_position(&self.graph, position)
    }

    fn vertex_count(&mut self) -> u32 {
        self.graph.ai.len() as u32
    }

    /// The shared generator's draw; 0 without one (ours: runs without the
    /// engine).
    fn draw(&mut self) -> u32 {
        self.random.map_or(0, Shared::next_k)
    }

    fn patrol_path(&mut self, name: &[u8]) -> Option<PatrolPath> {
        let name = std::str::from_utf8(name).ok()?;
        self.patrol_paths?.get(name).cloned()
    }

    fn game_path(&mut self, goal: u16) -> Result<Option<Vec<u16>>, String> {
        let Some(game) = &self.game else {
            return Ok(None);
        };
        let masks = match game.terrain {
            Some(Ok(masks)) => masks.as_slice(),
            Some(Err(description)) => return Err(description.clone()),
            None => &[],
        };
        if let Some(path) = game.graph.path(game.start, goal, masks) {
            return Ok(Some(path));
        }
        let graph = &game.graph.graph;
        let level = |v: u16| {
            let id = graph.vertex(v).map(|v| v.level_id);
            (graph.levels.iter())
                .find(|l| Some(l.id) == id)
                .map_or(String::new(), |l| l.name.clone())
        };
        let p = graph.vertex(game.start).map_or([0.0; 3], |v| v.level_point);
        let lines = [
            format!("! Cannot build GAME path! (object {})", self.report.0),
            format!("! CURRENT LEVEL : {}", level(game.start)),
            format!(
                "! CURRENT game point position : [{:.6}][{:.6}][{:.6}]",
                p[0], p[1], p[2]
            ),
            format!("! TARGET LEVEL : {}", level(goal)),
        ];
        self.log.extend(lines);
        Ok(None)
    }

    fn game_vertex(&mut self, vertex: u16) -> Option<GameVertex> {
        let game = self.game.as_ref()?;
        let graph = &game.graph.graph;
        let v = graph.vertex(vertex)?;
        let own = graph.vertex(game.start)?;
        Some(GameVertex {
            level_vertex: v.level_vertex,
            on_level: v.level_id == own.level_id,
        })
    }

    fn report(&mut self) -> (String, [String; 4]) {
        self.report.clone()
    }
}

/// The movement request as CH-10 reads it.
fn core_request(r: &MovementRequest) -> Request {
    Request {
        body_state: r.target.body_state,
        movement_type: r.target.movement_type,
        mental_state: r.target.mental_state,
        path_type: r.target.path_type,
        detail_path_type: r.detail_path_type,
        desired_position: r.desired_position_set.then_some(r.desired_position),
        desired_direction: r.desired_direction_set.then_some(r.desired_direction),
        dest_level_vertex: r.dest_level_vertex,
        dest_game_vertex: r.dest_game_vertex,
    }
}

/// The sight request running: the current look of the sight's list
/// (stalker-combat.md 6.1), else the sight's own.
fn running_sight(s: &StalkerParts) -> &SightRequest {
    (s.looks.list.get(s.looks.current)).map_or(&s.sight, |l| &l.request)
}

/// The sight request as CH-10 reads it, `None` before any `set_sight`.
fn core_sight(s: &SightRequest) -> Option<Sight> {
    (s.sight_type != -1).then_some(Sight {
        sight_type: s.sight_type,
        vector: s.vector,
        a: s.a,
    })
}

/// The headings and the head's pitch the members and the motions read,
/// from the movement.
fn sync_headings(o: &mut GameObject) {
    let Some(m) = o.movement.stalker.as_ref().map(|s| &s.movement) else {
        return;
    };
    let (body, head) = (m.body, m.head);
    if let Some(f) = &mut o.fighter {
        f.body_heading = (body.heading, body.target_heading);
    }
    if let Some(s) = &mut o.stalker {
        s.head_heading = (head.heading, head.target_heading);
        s.head_pitch = head.pitch;
    }
}

pub(super) fn translation(m: &model::Mat4) -> [f32; 3] {
    [m[3][0], m[3][1], m[3][2]]
}

impl GameObjects {
    /// Object `id`'s movement at an update (CH-10 3.1, 6.2, 6.3), a
    /// living stalker's, over the level graph under its restrictions and
    /// `world`'s patrol paths and game graph (character-paths.md 5, 6): the
    /// marks to rebuild its path taken, its current states set for the
    /// members. `step` starts the update or goes on with one that stopped
    /// ([`Pending`]). Without a level graph or its section's speeds nothing
    /// moves. Its movement is enabled unless disabled (X 4.2: its first
    /// value is unestablished). Gives the lines for the log and what the
    /// update stopped for.
    pub fn stalker_movement_update(
        &mut self,
        id: u16,
        world: MovementWorld,
        step: MovementStep,
    ) -> (Vec<String>, Option<Pending>) {
        let mut log = Vec::new();
        let Some(vertices) = self.level_graph.clone() else {
            return (log, None);
        };
        let Some((out, inside)) = self.combined_restrictions(id) else {
            return (log, None);
        };
        let accessibility = Accessibility::default();
        let graph = LevelGraph {
            ai: &vertices.ai,
            links: &vertices.links,
            accessibility: &accessibility,
        };
        let border = self.restrictors.border(&graph, &out, &inside);
        let text = |t: &[u8]| String::from_utf8_lossy(t).into_owned();
        let defaults = [
            text(&self.restrictors.default_out()),
            text(&self.restrictors.default_in()),
        ];
        let restrictors = &self.restrictors;
        let random = self.random.as_ref();
        let Some(o) = self.objects.get_mut(&id) else {
            return (log, None);
        };
        let alive = o.entity.as_ref().is_none_or(|e| e.health > 0.0);
        let (position, level_vertex) = (position(o), o.level_vertex);
        let name = text(o.name.as_deref().unwrap_or_default());
        let game_vertex = o.game_vertex;
        let (Some(s), Some(f)) = (&mut o.movement.stalker, &mut o.movement.fighter) else {
            return (log, None);
        };
        let Some(config) = s.config.clone().filter(|_| alive) else {
            return (log, None);
        };
        let at = Situation {
            position,
            level_vertex,
            enabled: f.movement_enabled != Some(false),
            outdated: s.path_outdated || f.path_outdated || f.detail_path_outdated,
            extrapolate_length: f.extrapolate_length.unwrap_or(DEFAULT_EXTRAPOLATE_LENGTH),
        };
        if at.enabled && step == MovementStep::Update {
            s.path_outdated = false;
            f.path_outdated = false;
            f.detail_path_outdated = false;
        }
        let [default_out, default_in] = defaults;
        let mut paths = StalkerPaths {
            graph,
            order: vertices.order.as_deref(),
            restrictions: restrictors.restrictions(&out, &inside),
            border: &border,
            step: &mut f.level_path_step,
            level_path: &mut f.level_path,
            log: &mut log,
            patrol_paths: world.patrol_paths,
            game: world.game_graph.map(|graph| GameSearch {
                graph,
                start: game_vertex,
                terrain: s.terrain.as_ref(),
            }),
            random,
            report: (name, [default_out, default_in, text(&out), text(&inside)]),
        };
        let mut request = core_request(&s.request);
        // The looks are chosen at each sight update (stalker-combat.md 6.1,
        // believed), here once per scheduled update (TODO(#2039): the sight
        // update is the frame's, CH-10 6.6).
        if step == MovementStep::Update {
            s.looks.choose(|| random.map_or(0, Shared::next_k));
        }
        let patrol = &mut f.patrol;
        let pending = match step {
            MovementStep::Update => {
                s.movement
                    .update(&config, &mut request, at, &mut paths, patrol)
            }
            MovementStep::Resume(answer) => {
                if let Some(on) = answer {
                    s.movement.answer_extrapolate(on);
                }
                s.movement.resume(&config, at, &mut paths, patrol)
            }
        };
        s.request.desired_position_set = request.desired_position.is_some();
        let m = &s.movement;
        s.current = MovementStates {
            body_state: m.current.body_state,
            movement_type: m.current.movement_type,
            mental_state: m.current.mental_state,
            path_type: m.working.path_type,
        };
        sync_headings(o);
        (log, pending)
    }

    /// The stalkers' bodies kept as the object list's walk starts
    /// ([`StalkerBodies::keep`]; [`GameObjects::client_updates`]): the
    /// online creatures, a living stalker's (not attached, not wounded)
    /// with its section.
    pub(super) fn keep_bodies(&mut self, bodies: &mut dyn StalkerBodies) -> Result<(), String> {
        let living = |o: &GameObject| {
            let alive = o.entity.as_ref().is_none_or(|e| e.health > 0.0);
            alive && !o.destroying && o.parent.is_none()
        };
        let creatures: Vec<Creature> = (self.objects.values())
            .filter(|o| o.kinds.has(Kinds::STALKER) || o.kinds.has(Kinds::MONSTER))
            .filter(|o| !o.destroying && o.parent.is_none())
            .map(|o| {
                let wounded = o.stalker.as_ref().is_some_and(|s| s.wounded);
                let body = o.kinds.has(Kinds::STALKER) && living(o) && !wounded;
                Creature {
                    id: o.id,
                    position: translation(&o.placement),
                    body: body.then(|| o.section.clone()).flatten(),
                }
            })
            .collect();
        bodies.keep(&creatures)
    }

    /// Living stalker `id`'s walking step of `dt` seconds in its client
    /// update (CH-10 6.1, 6.4; character-bodies.md 3.2): it walks along
    /// its detail path and turns, its body moving it among the objects
    /// its query can gather by the spheres the spatial index recorded so
    /// far ([`StalkerBodies::walk`]) and its drive setting the path's
    /// current point, its placement set from its position and body
    /// heading (the rotation by its body heading alone); one that moved
    /// has its level vertex brought up to date (level-graph.md 2.3: the
    /// vertex search from its vertex for its position's x and z and its
    /// centre's y). TODO(#1536): its game vertex follows. Nothing for any
    /// other object.
    pub(super) fn stalker_step(
        &mut self,
        id: u16,
        dt: f32,
        bodies: &mut dyn StalkerBodies,
    ) -> Result<(), String> {
        let walking = self.get(id).is_some_and(|o| {
            let alive = o.entity.as_ref().is_none_or(|e| e.health > 0.0);
            let configured = (o.movement.stalker.as_ref()).is_some_and(|s| s.config.is_some());
            alive && !o.destroying && o.parent.is_none() && configured
        });
        if !walking {
            return Ok(());
        }
        let spheres: Vec<Sphere> = (self.objects.values())
            .filter(|o| o.collidable)
            .filter_map(|o| {
                let (centre, radius) = self.index.sphere(o.id)?;
                Some(Sphere {
                    id: o.id,
                    centre,
                    radius,
                })
            })
            .collect();
        let vertices = self.level_graph.clone();
        let server_time = self.server_time;
        let Some(o) = self.objects.get_mut(&id) else {
            return Ok(());
        };
        let enabled =
            (o.movement.fighter.as_ref()).is_none_or(|f| f.movement_enabled != Some(false));
        let from = translation(&o.placement);
        let Some(s) = o.movement.stalker.as_mut() else {
            return Ok(());
        };
        let sight = core_sight(running_sight(s));
        let Some(config) = s.config.as_ref() else {
            return Ok(());
        };
        let walk = (s.movement).frame(config, dt, from, enabled, bodies.has_body(id), sight);
        // CH-10 6.5: the recorded pitch the bones take.
        s.movement.take_recorded_pitch(server_time);
        let mut aim = s.movement.aim();
        let moved = bodies.walk(id, walk, aim.as_mut(), dt, &spheres);
        if let Some(aim) = aim {
            s.movement.set_current(aim.current);
        }
        let heading = s.movement.body.heading;
        let p = moved.unwrap_or(from);
        o.placement = model::transform(p, [0.0, -heading, 0.0]);
        if moved.is_some()
            && let Some(v) = &vertices
        {
            let centre = o.visual.as_ref().map_or([0.0; 3], |v| v.centre);
            let y = model::transform_point(&o.placement, centre)[1];
            let k = navigation::vertex_for_point(
                &v.ai,
                Some(&v.links),
                v.order.as_deref(),
                o.level_vertex,
                [p[0], y, p[2]],
            );
            if let Some(k) = k {
                o.level_vertex = k;
            }
        }
        sync_headings(o);
        Ok(())
    }
}

/// An online creature as the stalkers' bodies see it: its id, its position
/// (feet) and, for a living stalker that has a body (character-bodies.md
/// 2.1, 2.2: alive, not attached, not wounded), its section.
#[derive(Clone, Debug, PartialEq)]
pub struct Creature {
    pub id: u16,
    pub position: [f32; 3],
    pub body: Option<Vec<u8>>,
}

/// An object the nearest-object query of the stalkers' bodies can gather
/// (character-bodies.md 3.2): its id and the sphere the spatial index
/// last recorded for it (its kind's, [`GameObjects::answered_sphere`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
    pub id: u16,
    pub centre: [f32; 3],
    pub radius: f32,
}

/// The stalkers' bodies (docs/behavior/character-bodies.md), the level's.
pub trait StalkerBodies {
    /// The frame's online creatures (`creatures`): the bodies of those with
    /// a section exist, made where missing (2.1); every other body is
    /// removed (2.2). An error is fatal.
    fn keep(&mut self, creatures: &[Creature]) -> Result<(), String>;
    /// Whether stalker `id` has a body (3.2 item 1).
    fn has_body(&self, id: u16) -> bool;
    /// Stalker `id`'s walk of a frame of `dt` seconds (3.2, 3.6), `aim` its
    /// path, whose current point its drive may set (3.4), `spheres` the
    /// objects its query can gather (3.2: marked collidable, in the index,
    /// by the sphere last recorded there): its new position, none when it
    /// does not move.
    fn walk(
        &mut self,
        id: u16,
        walk: Walk,
        aim: Option<&mut Aim>,
        dt: f32,
        spheres: &[Sphere],
    ) -> Option<[f32; 3]>;
}

/// Open ground, for runs without a level: every stalker has a body and no
/// other object is ever near, so every walk places its stalker where it
/// leads (character-bodies.md 3.2 item 4) and none stands on an active
/// body.
pub struct OpenGround;

impl StalkerBodies for OpenGround {
    fn keep(&mut self, _: &[Creature]) -> Result<(), String> {
        Ok(())
    }

    fn has_body(&self, _: u16) -> bool {
        true
    }

    fn walk(
        &mut self,
        _: u16,
        walk: Walk,
        _: Option<&mut Aim>,
        _: f32,
        _: &[Sphere],
    ) -> Option<[f32; 3]> {
        walk.position()
    }
}

impl Scripts {
    /// Object `id`'s movement at the end of its think step, after its
    /// decision planner (CH-10 conventions;
    /// [`GameObjects::stalker_movement_update`]), over the level's patrol
    /// paths and the simulation's game graph, its lines written to the
    /// log. Each callback its update stops for is called and the update
    /// goes on (character-paths.md 6.4, 6.5: `patrol_path_in_point` and
    /// the extrapolate callback); a script error or the update's fatal
    /// error is fatal.
    pub fn stalker_movement_update(&mut self, id: u16) -> Result<(), crate::Error> {
        let Some(basics) = self.game_object_state.as_ref() else {
            return Ok(());
        };
        let objects = std::rc::Rc::clone(&basics.objects);
        let patrol_paths = self.patrol_paths();
        let simulation = (self.simulation_state.as_ref()).map(|r| std::rc::Rc::clone(&r.ctx.state));
        objects.borrow_mut().record_stalker_state(id);
        let mut step = MovementStep::Update;
        loop {
            let (log, pending) = {
                let simulation = simulation.as_ref().map(|s| s.borrow());
                let world = MovementWorld {
                    patrol_paths: patrol_paths.as_deref(),
                    game_graph: (simulation.as_ref())
                        .and_then(|s| s.simulation.as_ref())
                        .map(|s| &s.graph),
                };
                objects
                    .borrow_mut()
                    .stalker_movement_update(id, world, step)
            };
            self.write_log(log);
            step = match pending {
                None => return Ok(()),
                Some(Pending::InPoint(point)) => {
                    let event = super::callbacks::ObjectEvent::PatrolPathInPoint { point };
                    self.raise(id, &event)?;
                    MovementStep::Resume(None)
                }
                Some(Pending::Extrapolate(point)) => {
                    let on = self.patrol_extrapolate_callback(id, point)?;
                    MovementStep::Resume(Some(on))
                }
                Some(Pending::Fatal(message)) => {
                    return Err(self.movement_fatal(message));
                }
            };
        }
    }

    /// The movement update's fatal error `description` (console-log.md
    /// 3.8; our function name).
    pub(crate) fn movement_fatal(&mut self, description: String) -> crate::Error {
        let services = match self.registered() {
            Ok(r) => std::rc::Rc::clone(&r.services),
            Err(e) => return e,
        };
        let message = crate::services::report_fatal(
            &services,
            &self.fatal_flag(),
            crate::services::Fatal {
                function: "stalker movement",
                file: file!(),
                line: line!(),
                expression: "fatal error",
                description: &description,
                arguments: &[],
            },
        );
        crate::Error {
            kind: crate::ErrorKind::Fatal,
            message,
        }
    }

    pub(crate) fn write_log(&mut self, log: Vec<String>) {
        if log.is_empty() {
            return;
        }
        if let Ok(r) = self.registered() {
            let mut services = r.services.borrow_mut();
            for line in log {
                services.console.log_mut().write(&line);
            }
        }
    }

    /// Object `id` asks for a client update ([`GameObjects::ask`]), as its
    /// scheduled update does.
    pub fn ask_client_update(&mut self, id: u16) {
        if let Some(basics) = self.game_object_state.as_ref() {
            basics.objects.borrow_mut().ask(id);
        }
    }

    /// The object list's per-frame update at `now` ms on open ground
    /// ([`OpenGround`]; [`Scripts::client_updates_with`]).
    pub fn client_updates(&mut self, now: u32, paused: bool) {
        let walked = self.client_updates_with(now, paused, &mut OpenGround);
        walked.expect("open ground keeps every body");
    }

    /// The object list's per-frame update at engine time `now` ms
    /// (object-visibility.md 2.3), the stalkers' bodies `bodies`: nothing
    /// while the game is `paused` or when no time passed since the
    /// previous frame; otherwise its walk ([`GameObjects::client_updates`]).
    /// An error is fatal.
    pub fn client_updates_with(
        &mut self,
        now: u32,
        paused: bool,
        bodies: &mut dyn StalkerBodies,
    ) -> Result<(), String> {
        let Some(basics) = self.game_object_state.as_ref() else {
            return Ok(());
        };
        let objects = std::rc::Rc::clone(&basics.objects);
        let last = objects.borrow_mut().movement_frame_at.replace(now);
        if paused || last == Some(now) {
            return Ok(());
        }
        let order = objects.borrow_mut().client_update_order(bodies)?;
        let handlers = self.handler_context();
        let dt = basics.services.borrow().device.f_time_delta();
        for id in order {
            // A stalker's item handler, first thing in its client update
            // (stalker-weapons.md 2.1).
            if let Some(h) = &handlers {
                h.update(id, false)?;
            }
            let mut o = objects.borrow_mut();
            o.client_update(id, now, bodies)?;
            // Its shot effect's relaxation, at the end of a living
            // stalker's client update (stalker-weapons.md 4.5).
            if let Some(x) = o.get_mut(id)
                && x.entity.as_ref().is_some_and(|e| e.health > 0.0)
                && let Some(s) = x.movement.stalker.as_mut()
            {
                s.shot_effect.relax(dt);
            }
        }
        Ok(())
    }
}

/// The torso slot's end notifications (stalker-motions.md 3.5) handed to
/// the functions stalker `s`'s item handler registered on it
/// (stalker-weapons.md 3).
fn torso_ends(s: &mut StalkerParts) {
    for _ in 0..s.motions.take_torso_ends() {
        s.handler.torso_ended();
    }
}

/// What the stalker motion update reads of stalker `o` (stalker-motions.md
/// 1): its current states and its body's and head's headings as the
/// engine keeps them; the item in hand and the item handler are the
/// caller's (CH-20).
// TODO(#1524): the speed table's entries. TODO(#1249):
// no critical wound (CH-21). TODO(#1248): silent for the head (CH-25).
fn stalker_state(o: &GameObject) -> StalkerState {
    let states = o.movement.stalker.as_ref().map(|s| s.current);
    let body = o.fighter.as_ref().map_or((0.0, 0.0), |f| f.body_heading);
    let head = o.stalker.as_ref().map_or((0.0, 0.0), |s| s.head_heading);
    let state =
        |v: Option<i32>, fallback: u8| v.and_then(|v| u8::try_from(v).ok()).unwrap_or(fallback);
    let movement = o.movement.stalker.as_ref().map(|s| &s.movement);
    let path_yaw = movement
        .and_then(|m| m.detail.as_ref()?.segment_heading())
        .unwrap_or(body.0);
    StalkerState {
        body_state: state(states.map(|s| s.body_state), STANDING as u8),
        movement_type: state(states.map(|s| s.movement_type), STAND as u8),
        mental_state: state(states.map(|s| s.mental_state), DANGER as u8),
        body_yaw: body.0,
        body_target_yaw: body.1,
        head_yaw: head.0,
        head_target_yaw: head.1,
        // CH-10 6.6: the reported speed, 0 below 10⁻⁷.
        speed: movement
            .map(|m| m.reported_speed)
            .filter(|v| v.abs() >= 1e-7)
            .unwrap_or(0.0),
        path_yaw,
        sight_turning: movement.is_some_and(|m| m.turning),
        ..StalkerState::default()
    }
}

impl GameObjects {
    /// A living stalker's state recorded at its update, at the server time
    /// (CH-10 6.5).
    fn record_stalker_state(&mut self, id: u16) {
        let time = self.server_time;
        let Some(o) = self.objects.get_mut(&id) else {
            return;
        };
        let alive = o.entity.as_ref().is_none_or(|e| e.health > 0.0);
        if let Some(s) = o.movement.stalker.as_mut().filter(|_| alive) {
            s.movement.record(time);
        }
    }
}

impl Scripts {
    /// The bones a living stalker `id`'s head, shoulder and spine callbacks
    /// go to (CH-10 6.5: set up with its partition mask, stalker-motions.md
    /// 3.1): the names its section's `bone_head`, `bone_shoulder` and
    /// `bone_spin` give; `None` for anything else.
    pub fn stalker_turned_bones(&self, id: u16) -> Option<[Option<Vec<u8>>; 3]> {
        let objects = self.game_object_state.as_ref()?.objects.borrow();
        let o = objects.get(id)?;
        let alive = o.entity.as_ref().is_some_and(|e| e.health > 0.0);
        let s = o.movement.stalker.as_ref().filter(|_| alive)?;
        Some(s.turned_bones.clone())
    }

    /// Stalker `id`'s bone turns (CH-10 6.5, [`Movement::bone_angles`]):
    /// the head bone's (*u*, *v*), then the shoulder's and the spine's.
    pub fn stalker_bone_angles(&self, id: u16) -> Option<[(f32, f32); 2]> {
        let objects = self.game_object_state.as_ref()?.objects.borrow();
        let s = objects.get(id)?.movement.stalker.as_ref()?;
        Some(s.bone_angles())
    }

    /// Stalker `id`'s model given to its motion state after its spawning
    /// ([`StalkerMotions::set_model`]); whether it is a stalker.
    pub fn set_stalker_model(
        &mut self,
        id: u16,
        model: StalkerModel,
    ) -> Result<bool, crate::Error> {
        let objects = self.game_objects()?;
        let mut objects = objects.borrow_mut();
        let Some(o) = objects.get_mut(id) else {
            return Ok(false);
        };
        let alive = o.entity.as_ref().is_some_and(|e| e.health > 0.0);
        let Some(s) = o.movement.stalker.as_mut() else {
            return Ok(false);
        };
        s.motions.set_model(model, alive);
        Ok(true)
    }

    /// Stalker `id`'s motion update (stalker-motions.md 3.3) on its
    /// `model`, whose health is above 0 (3.2): the ends its model reached
    /// (`notified`, those a tracks update outside it took, and the
    /// model's own) handed to its slots, callback 29 (`script_animation`) called when a
    /// script animation ended, then the script mode or the normal
    /// selection, `draw` the global generator. The body's target heading
    /// follows the legs (7.2, 7.3). Nothing for an object that isn't a
    /// living stalker; a script error, or a fatal error of the playback, is
    /// fatal.
    pub fn update_stalker_motions(
        &mut self,
        id: u16,
        model: &mut AnimatedModel,
        notified: &[Notified],
        clock: Clock,
        draw: &mut dyn FnMut() -> u32,
    ) -> Result<Option<Outcome>, crate::Error> {
        let objects = self.game_objects()?;
        let alive = |o: &GameObject| o.entity.as_ref().is_some_and(|e| e.health > 0.0);
        let ended = {
            let mut objects = objects.borrow_mut();
            let Some(o) = objects.get_mut(id).filter(|o| alive(o)) else {
                return Ok(None);
            };
            let Some(s) = o.movement.stalker.as_mut() else {
                return Ok(None);
            };
            s.motions.notified(notified, clock.time_global);
            let ended = s
                .motions
                .take_script_animation_end(model, clock.time_global);
            torso_ends(s);
            ended
        };
        if ended {
            self.raise(id, &super::callbacks::ObjectEvent::ScriptAnimation)?;
        }
        let callback_set = self.has_callback(id, 29)?;
        let system = self.physics_state()?.borrow().system.clone();
        let mut objects = objects.borrow_mut();
        let inventories = objects.inventories();
        let Some(o) = objects.get_mut(id).filter(|o| alive(o)) else {
            return Ok(None);
        };
        let mut state = stalker_state(o);
        let Some(s) = o.movement.stalker.as_mut() else {
            return Ok(None);
        };
        // CH-20: the item in its active slot and its item handler.
        let fatal = |message: String| crate::Error {
            kind: crate::ErrorKind::Fatal,
            message,
        };
        if let Some(system) = &system
            && let Some(owner) = inventories.borrow_mut().owner_mut(id)
        {
            state.item = super::item_handler::active_item(system, &s.handler, &mut owner.inventory)
                .map_err(fatal)?;
        }
        state.object_handler_state = s.handler.state().unwrap_or(0);
        state.torso_registered = s.handler.torso_registered();
        let out = (s.motions)
            .update(model, &state, callback_set, clock, draw)
            .map_err(|e| fatal(e.to_string()))?;
        torso_ends(s);
        if let Some(yaw) = out.body_target_yaw {
            s.movement.body.target_heading = yaw;
            if let Some(f) = o.fighter.as_mut() {
                f.body_heading.1 = yaw;
            }
        }
        Ok(Some(out))
    }
}
