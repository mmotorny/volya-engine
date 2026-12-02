// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The creature members of script API T (docs/behavior/script-api-sound.md
//! sections 6 and 7): each fighter's sound player (its collections, mask,
//! queued sounds and sound prefix), its hearing thresholds, the
//! characters' voice prefixes, the trader's external sound and the
//! remembered sounds. What these do at once is T's; what the sound player
//! does over time (starting, following the bone, ending) is the creatures'
//! (docs/behavior/creature-sounds.md, CH-25: [`update`] and
//! [`ScriptSounds::forget_creature`](super::ScriptSounds::forget_creature));
//! hearing is CH-14's, the remembered sounds CH-15's. The engine's own
//! requests to the player are [`requests`].

pub mod requests;

use std::collections::{BTreeMap, HashMap};

use volya_engine_core::config::{Config, Section, value};
use volya_engine_formats::cp1251;
use volya_engine_formats::model::transform_point;

use super::{Context, FILE_TYPE, SoundInfo, SoundKey, arg, integer, items, number, numbered, text};
use crate::Value;
use crate::classes::ObjectMaker;
use crate::dialogs::Event as DialogEvent;
use crate::game_object::members::Handle;
use crate::game_object::{GameObject, GameObjects, Kinds, ObjectClass};
use crate::values::to_f32;
pub use requests::{MonsterDelays, MonsterSounds};

/// The bone a collection plays at when `add_sound` names none (6.2).
pub const DEFAULT_BONE: &[u8] = b"bip01_head";

/// The base hearing threshold when the section has no `sound_threshold`
/// (7.1).
pub const DEFAULT_THRESHOLD: f32 = 0.05;

/// The 32-bit linear congruential draw of 6.3 step 6.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Draw(pub u32);

impl Draw {
    /// An integer drawn uniformly from 0 … `range` − 1: the state
    /// advanced (multiplier 134775813, increment 1), scaled by the high 32
    /// bits of its product with `range`.
    pub fn below(&mut self, range: u32) -> u32 {
        self.0 = self.0.wrapping_mul(134_775_813).wrapping_add(1);
        ((u64::from(self.0) * u64::from(range)) >> 32) as u32
    }

    /// A time drawn from `min` and `max` (6.3 step 6): 0 when `max` is 0;
    /// `max` when it is not greater than `min`; otherwise `min` plus an
    /// integer below `max − min`.
    pub fn between(&mut self, min: u32, max: u32) -> u32 {
        if max == 0 {
            0
        } else if max <= min {
            max
        } else {
            min + self.below(max - min)
        }
    }
}

/// A collection of a sound player (6.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    /// The AI sound type its sounds are created with (6.2).
    pub ai_type: i32,
    pub priority: i32,
    pub mask: u32,
    pub bone: Vec<u8>,
    /// Its sounds' names.
    pub sounds: Vec<Vec<u8>>,
    /// The index chosen last, drawn or given (CH-25 3).
    pub last: Option<usize>,
    /// The pick's draw state (CH-25 3): the original starts it from a
    /// high-resolution time counter, so any start reproduces it; ours is 0.
    pub draw: Draw,
}

/// A queued sound (6.3).
#[derive(Clone, Debug, PartialEq)]
pub struct QueuedSound {
    pub priority: i32,
    pub mask: u32,
    pub bone: Vec<u8>,
    /// Its own sound.
    pub key: SoundKey,
    /// Start and stop time, ms of `time_global()`.
    pub start: u32,
    pub stop: u32,
    /// Whether the player has asked for it to be played (CH-25: once, even
    /// when the request makes no emitter).
    pub started: bool,
}

/// A fighter's sound player (6).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundPlayer {
    /// By internal type.
    pub collections: BTreeMap<u32, Collection>,
    /// Believed 0 before any call (6.4).
    pub mask: u32,
    pub queued: Vec<QueuedSound>,
    /// The sound prefix (6.5).
    pub prefix: Option<Vec<u8>>,
    /// The delays' draw state (CH-25 1.1, 3), started as
    /// [`Collection::draw`] is.
    pub draw: Draw,
}

/// A fighter's hearing thresholds (7.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hearing {
    pub current: f32,
    pub base: f32,
}

/// The creatures' sound state, by object id.
#[derive(Default)]
pub struct Creatures {
    pub players: HashMap<u16, SoundPlayer>,
    pub hearing: HashMap<u16, Hearing>,
    /// The characters' `snd_config` texts (6.5), which the engine gives
    /// as they spawn.
    pub voice_prefixes: HashMap<u16, Vec<u8>>,
    /// The monsters' sound delays and last state sound (CH-25 5.2).
    pub monsters: HashMap<u16, MonsterSounds>,
}

impl Creatures {
    /// The object is gone: its sound state goes.
    pub fn forget(&mut self, id: u16) {
        self.players.remove(&id);
        self.hearing.remove(&id);
        self.voice_prefixes.remove(&id);
        self.monsters.remove(&id);
    }
}

fn is_trader(o: &GameObject) -> bool {
    matches!(o.class, ObjectClass::Named("CAI_Trader"))
}

/// The world position of bone `bone` on `o`'s model (CH-25 2.3: the
/// object's world transform applied to the translation of the bone's
/// current transform); the object's own position when its visual lacks the
/// bone (unestablished, T 6.3 and CH-25 2.3: our choice).
pub(crate) fn bone_position(o: &GameObject, bone: &[u8]) -> [f32; 3] {
    let local = (o.visual.as_ref())
        .and_then(|v| v.bone(bone).and_then(|b| v.bones.get(b)))
        .map(|(_, t)| [t[3][0], t[3][1], t[3][2]]);
    match local {
        Some(p) => transform_point(&o.placement, p),
        None => {
            let p = o.placement[3];
            [p[0], p[1], p[2]]
        }
    }
}

/// Whether queued sound `q` goes when the mask `mask` is applied (6.3
/// step 3): its mask shares a bit, or it has no emitter and its stop time
/// has come.
fn goes(s: &super::ScriptSounds, q: &QueuedSound, mask: u32, now: u32) -> bool {
    q.mask & mask != 0 || (s.emitter(q.key).is_none() && now >= q.stop)
}

/// Removes the queued sounds that go under `mask`, each stopped at once
/// (believed: its sound is discarded).
fn remove_queued(s: &mut super::ScriptSounds, id: u16, mask: u32, now: u32) {
    let Some(player) = s.creatures.players.get_mut(&id) else {
        return;
    };
    let queued = std::mem::take(&mut player.queued);
    let (gone, kept): (Vec<_>, Vec<_>) = queued.into_iter().partition(|q| goes(s, q, mask, now));
    if let Some(player) = s.creatures.players.get_mut(&id) {
        player.queued = kept;
    }
    for q in gone {
        s.discard(q.key);
    }
}

/// Object `id`'s sound player updated at `now` (CH-25 2.2), right after
/// the object's own per-frame update (2.1, believed to reproduce the job
/// the original runs later in the same frame): first the removal (6.3 step
/// 3 with the player's mask: the queued sounds sharing a bit with it and
/// the finished ones, each stopped at once), then a pass over the rest in
/// order: a sounding one's emitter moved to its bone's world position
/// (2.3), one due and not started played there (flags 0, delay 0) and
/// marked started, whether or not the play makes an emitter.
pub(crate) fn update(s: &mut super::ScriptSounds, objects: &GameObjects, id: u16, now: u32) {
    let Some(mask) = s.creatures.players.get(&id).map(|p| p.mask) else {
        return;
    };
    remove_queued(s, id, mask, now);
    let Some(o) = objects.get(id) else {
        return;
    };
    let Some(player) = s.creatures.players.get_mut(&id) else {
        return;
    };
    let mut queued = std::mem::take(&mut player.queued);
    for q in &mut queued {
        if s.emitter(q.key).is_some() {
            s.follow(q.key, bone_position(o, &q.bone));
        } else if now >= q.start && !q.started {
            let position = bone_position(o, &q.bone);
            s.play(q.key, super::play_flags(0, 0.0), Some(position), id);
            q.started = true;
        }
    }
    if let Some(player) = s.creatures.players.get_mut(&id) {
        player.queued = queued;
    }
}

/// The four times of a play request (6.3 step 6), ms: the start delay
/// *d*₁ drawn from `min_start` and `max_start`, the pause *d*₂ from
/// `min_stop` and `max_stop`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub max_start: u32,
    pub min_start: u32,
    pub max_stop: u32,
    pub min_stop: u32,
}

impl Times {
    /// No delays: played at once, no pause.
    pub const NONE: Times = Times::of(0, 0, 0, 0);

    /// `play_sound`'s order (6.3): the maximum and minimum start delay,
    /// then the maximum and minimum pause.
    pub const fn of(max_start: u32, min_start: u32, max_stop: u32, min_stop: u32) -> Times {
        Times {
            max_start,
            min_start,
            max_stop,
            min_stop,
        }
    }

    /// A pause bounded by `max_stop` (CH-25 5.2: `play_sound(id, 0, 0, P,
    /// 0)`).
    pub const fn pause(max_stop: u32) -> Times {
        Times::of(0, 0, max_stop, 0)
    }
}

/// Why a play request failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayError {
    /// The index given is past the collection's end (unestablished, 6.3).
    NoIndex,
    /// The sound couldn't be made (S1 5's fatal error).
    Failed(String),
}

impl From<PlayError> for String {
    fn from(e: PlayError) -> String {
        match e {
            PlayError::NoIndex => "play_sound: no sound of that index".into(),
            PlayError::Failed(e) => e,
        }
    }
}

/// `play_sound` (6.3) of collection `internal` on object `id`'s sound
/// player at `now`, `o` the object (its bones place the sound), `index`
/// the sound's index or −1 for a draw; the engine's own requests (CH-25
/// 5.2, 6) are the same request. Refused (nothing happens) without a
/// player, without the collection, without sounds, or when the player's
/// mask or a queued sound of a priority number not above the collection's
/// shares a bit with its mask (step 1). Otherwise the queued sounds
/// sharing a bit with its mask, and the finished ones, are removed (step
/// 3); the sound is chosen (step 4; CH-25 3: drawn again while it equals
/// the last one when the collection has three or more, the chosen index
/// becoming the last), made (step 5), its delays drawn from the player's
/// draw state (step 6; CH-25 3: the start delay first) and queued, played
/// at once when it has no start delay (step 7).
pub(crate) fn play(
    s: &mut super::ScriptSounds,
    o: Option<&GameObject>,
    id: u16,
    internal: u32,
    times: Times,
    index: i32,
    now: u32,
) -> Result<(), PlayError> {
    let Some(player) = s.creatures.players.get(&id) else {
        return Ok(());
    };
    // Step 1.
    let Some(c) = player.collections.get(&internal) else {
        return Ok(());
    };
    let blocked = player.mask & c.mask != 0
        || (player.queued.iter()).any(|q| q.mask & c.mask != 0 && q.priority <= c.priority);
    // Step 2.
    if blocked || c.sounds.is_empty() {
        return Ok(());
    }
    let (mask, count) = (c.mask, c.sounds.len() as u32);
    // Step 3.
    remove_queued(s, id, mask, now);
    let player = s.creatures.players.get_mut(&id).expect("kept above");
    let c = player.collections.get_mut(&internal).expect("kept above");
    // Step 4.
    let chosen = if index != -1 {
        index as usize
    } else {
        let mut i = c.draw.below(count) as usize;
        while count >= 3 && c.last == Some(i) {
            i = c.draw.below(count) as usize;
        }
        i
    };
    let Some(name) = c.sounds.get(chosen).cloned() else {
        return Err(PlayError::NoIndex);
    };
    c.last = Some(chosen);
    let (priority, bone) = (c.priority, c.bone.clone());
    // Step 6's draws.
    let d1 = player.draw.between(times.min_start, times.max_start);
    let d2 = player.draw.between(times.min_stop, times.max_stop);
    // Step 5: the file's own AI sound type, the object its owner.
    let key = s.create(&name, FILE_TYPE).map_err(PlayError::Failed)?;
    let duration = s.sound(key).map_or(0, |x| x.file.duration_ms) as u32;
    let start = now.wrapping_add(d1);
    let stop = start.wrapping_add(duration).wrapping_add(d2);
    // Step 7.
    if let Some(player) = s.creatures.players.get_mut(&id) {
        player.queued.push(QueuedSound {
            priority,
            mask,
            bone: bone.clone(),
            key,
            start,
            stop,
            started: d1 == 0,
        });
    }
    // A later start time is the player's update's ([`update`]).
    if d1 == 0 {
        let position = o.map_or([0.0; 3], |o| bone_position(o, &bone));
        s.play(key, super::play_flags(0, 0.0), Some(position), id);
    }
    Ok(())
}

/// What a collection is registered under and with (6.2): its internal
/// type, AI sound type, priority and mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionSpec {
    pub id: u32,
    pub ai_type: i32,
    pub priority: i32,
    pub mask: u32,
}

/// Registers collection `spec` on object `id`'s sound player as 6.2 does,
/// its sounds `<prefix><item>` and `<prefix><item><i>` (`i` below `n`)
/// for each item of `list` whose file exists, each loaded now (fatal when
/// it can't be, S1 5). Nothing changes when a collection is already
/// registered under its id. The number of sounds registered.
pub(crate) fn register_collection(
    s: &mut super::ScriptSounds,
    id: u16,
    spec: &CollectionSpec,
    list: &[u8],
    prefix: &[u8],
    n: u32,
    bone: Vec<u8>,
) -> Result<usize, String> {
    if (s.creatures.players.get(&id)).is_some_and(|p| p.collections.contains_key(&spec.id)) {
        return Ok(0);
    }
    let mut sounds = Vec::new();
    for item in items(list) {
        let mut base = prefix.to_vec();
        base.extend_from_slice(&item);
        let names = std::iter::once(base.clone()).chain((0..n).map(|i| numbered(&base, i)));
        for name in names {
            if s.exists(&name)? {
                s.load(&name)?;
                sounds.push(name);
            }
        }
    }
    let count = sounds.len();
    let collection = Collection {
        ai_type: spec.ai_type,
        priority: spec.priority,
        mask: spec.mask,
        bone,
        sounds,
        last: None,
        draw: Draw::default(),
    };
    (s.creatures.players.entry(id).or_default().collections).insert(spec.id, collection);
    Ok(count)
}

/// An engine collection of CH-25 4 or 5.1: its spec and the section key
/// whose value is its list of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineCollection {
    pub key: &'static str,
    pub spec: CollectionSpec,
}

const fn engine(
    key: &'static str,
    id: u32,
    ai_type: u32,
    priority: i32,
    mask: u32,
) -> EngineCollection {
    EngineCollection {
        key,
        spec: CollectionSpec {
            id,
            ai_type: ai_type as i32,
            priority,
            mask,
        },
    }
}

/// The AI sound types of CH-25 4 and 5.1 (S1 7.2's names).
const MONSTER_DIE: u32 = 0x2002_0000;
const MONSTER_INJURE: u32 = 0x2001_0000;
const MONSTER_TALK: u32 = 0x2000_4000;
const MONSTER_ATTACK: u32 = 0x2000_2000;
const MONSTER_STEP: u32 = 0x2000_8000;

/// The items of each stalker collection (CH-25 4).
pub const STALKER_ITEMS: u32 = 100;

/// The stalker's 23 collections in registration order (CH-25 4).
pub const STALKER_COLLECTIONS: [EngineCollection; 23] = [
    engine("sound_death", 0, MONSTER_DIE, 0, 0xffff_ffff),
    engine("sound_anomaly_death", 1, MONSTER_DIE, 0, 0xffff_ffff),
    engine("sound_hit", 2, MONSTER_INJURE, 1, 0xffff_ffff),
    engine("sound_friendly_fire", 12, MONSTER_INJURE, 1, 0xffff_ffff),
    engine("sound_panic_human", 13, MONSTER_TALK, 2, 0xd000_0000),
    engine("sound_panic_monster", 14, MONSTER_TALK, 2, 0xd000_0000),
    engine("sound_grenade_alarm", 16, MONSTER_TALK, 3, 0xd000_0000),
    engine(
        "sound_friendly_grenade_alarm",
        17,
        MONSTER_TALK,
        3,
        0xd000_0000,
    ),
    engine("sound_tolls", 15, MONSTER_TALK, 4, 0xd000_0000),
    engine("sound_alarm", 4, MONSTER_TALK, 5, 0xd000_0001),
    engine("sound_attack_no_allies", 5, MONSTER_TALK, 5, 0xd000_0002),
    engine(
        "sound_attack_allies_single_enemy",
        6,
        MONSTER_TALK,
        5,
        0xd000_0004,
    ),
    engine(
        "sound_attack_allies_several_enemies",
        7,
        MONSTER_TALK,
        5,
        0xd000_0008,
    ),
    engine("sound_backup", 8, MONSTER_TALK, 5, 0xd000_0010),
    engine("sound_detour", 9, MONSTER_TALK, 5, 0xd000_0020),
    engine("sound_search1_no_allies", 11, MONSTER_TALK, 5, 0xd000_0040),
    engine(
        "sound_search1_with_allies",
        10,
        MONSTER_TALK,
        5,
        0xd000_0080,
    ),
    engine("sound_humming", 3, MONSTER_TALK, 6, 0xe000_0001),
    engine("sound_need_backup", 18, MONSTER_TALK, 4, 0xd000_0100),
    engine("sound_running_in_danger", 19, MONSTER_TALK, 6, 0xd000_0200),
    engine("sound_kill_wounded", 20, MONSTER_TALK, 5, 0xd000_0400),
    engine(
        "sound_enemy_critically_wounded",
        21,
        MONSTER_TALK,
        4,
        0xd000_0800,
    ),
    engine(
        "sound_enemy_killed_or_wounded",
        22,
        MONSTER_TALK,
        4,
        0xd000_1000,
    ),
];

/// The items of each monster collection (CH-25 5.1).
pub const MONSTER_ITEMS: u32 = 16;

/// The monster's 12 collections in registration order, each only when its
/// section has the key (CH-25 5.1).
pub const MONSTER_COLLECTIONS: [EngineCollection; 12] = [
    engine("sound_idle", 1, MONSTER_TALK, 32768, 0x80),
    engine("sound_distant_idle", 12, MONSTER_TALK, 32769, 0x80),
    engine("sound_eat", 2, MONSTER_TALK, 132, 0x80),
    engine("sound_aggressive", 3, MONSTER_ATTACK, 131, 0x80),
    engine("sound_attack_hit", 4, MONSTER_ATTACK, 9, 0xffff_ffff),
    engine("sound_take_damage", 5, MONSTER_INJURE, 8, 0xffff_ffff),
    engine("sound_strike", 6, MONSTER_ATTACK, 128, 0x8000),
    engine("sound_die", 7, MONSTER_DIE, 1, 0xffff_ffff),
    engine("sound_die_in_anomaly", 8, MONSTER_DIE, 1, 0xffff_ffff),
    engine("sound_threaten", 9, MONSTER_ATTACK, 128, 0x80),
    engine("sound_steal", 10, MONSTER_STEP, 129, 0x80),
    engine("sound_panic", 11, MONSTER_STEP, 130, 0x80),
];

/// The bloodsucker's own collections, after the monster's (CH-25 5.1).
pub const BLOODSUCKER_COLLECTIONS: [EngineCollection; 7] = [
    engine("Sound_Vampire_Grasp", 16384, MONSTER_ATTACK, 12, 0x80),
    engine("Sound_Vampire_Sucking", 16385, MONSTER_ATTACK, 11, 0x80),
    engine("Sound_Vampire_Hit", 16386, MONSTER_ATTACK, 10, 0x80),
    engine("Sound_Vampire_StartHunt", 16387, MONSTER_ATTACK, 13, 0x80),
    engine(
        "Sound_Invisibility_Change_State",
        16390,
        MONSTER_ATTACK,
        128,
        0x1_0000,
    ),
    engine("Sound_Growl", 16389, MONSTER_ATTACK, 14, 0x80),
    engine("Sound_Alien", 16391, MONSTER_ATTACK, 1, 0xffff_ffff),
];

/// The burer's own collections (CH-25 5.1).
pub const BURER_COLLECTIONS: [EngineCollection; 2] = [
    engine("sound_gravi_attack", 16384, MONSTER_ATTACK, 10, 0x80),
    engine("sound_tele_attack", 16385, MONSTER_ATTACK, 11, 0x80),
];

/// The pseudo-dog's own collection, and that of the kinds built on it
/// (CH-25 5.1).
pub const PSEUDO_DOG_COLLECTIONS: [EngineCollection; 1] =
    [engine("sound_psy_attack", 16384, MONSTER_ATTACK, 11, 0x80)];

/// The single kinds' own collections by class id (CH-25 5.1): the
/// bloodsucker (`SM_BLOOD`), the burer (`SM_BURER`), the pseudo-dog
/// (`SM_P_DOG`) and the kinds whose engine reload is the pseudo-dog's, the
/// psy dog (`SM_DOG_P`) and its phantom (`SM_DOG_F`); the pseudo-dog's only
/// while the creature's old-corpse flag ([`old_corpse`]) is clear.
pub fn kind_collections(class_id: &str, old_corpse: bool) -> &'static [EngineCollection] {
    match class_id {
        "SM_BLOOD" => &BLOODSUCKER_COLLECTIONS,
        "SM_BURER" => &BURER_COLLECTIONS,
        "SM_P_DOG" | "SM_DOG_P" | "SM_DOG_F" if !old_corpse => &PSEUDO_DOG_COLLECTIONS,
        _ => &[],
    }
}

/// A game hour in game milliseconds.
const HOUR_MS: f64 = 3_600_000.0;

/// `[monsters_common] corpse_remove_game_time_interval` of `system` (CH-25
/// 5.1), game hours, in game milliseconds.
///
/// TODO(#1798): how the key is read is unestablished: a plain read as
/// a float (ours), so a missing section or key is the configuration
/// reader's fatal error (`ltx-config` 11).
pub fn corpse_remove_interval(system: &Config) -> Result<u64, String> {
    let text = (system.read("monsters_common", "corpse_remove_game_time_interval"))
        .map_err(|e| e.to_string())?;
    Ok((f64::from(value::float(text).max(0.0)) * HOUR_MS) as u64)
}

/// The creature's old-corpse flag as its model choice at spawning leaves
/// it (CH-25 5.1): set only when it is spawned dead (`health` at or below
/// 0) with a recorded game time of death (`death_time` not 0), its id
/// field at −1 (`story_id`: believed the story id) and the game time `now`
/// more than `interval` game ms after `death_time`.
pub fn old_corpse(health: f32, death_time: u64, story_id: i32, now: u64, interval: u64) -> bool {
    health <= 0.0 && death_time != 0 && story_id == -1 && now > death_time.saturating_add(interval)
}

/// A configuration value as the game's text.
fn bytes(value: &str) -> Vec<u8> {
    cp1251::encode(value).unwrap_or_else(|| value.as_bytes().to_vec())
}

impl super::ScriptSounds {
    /// A stalker's own collections, registered at its engine
    /// reinitialisation (CH-25 1.2 step 2, 4) from its section `section`
    /// of the system configuration: each of [`STALKER_COLLECTIONS`] with
    /// [`STALKER_ITEMS`] items, the bone named by the section's `bone_head`
    /// key and the player's sound prefix (the stalker's `snd_config`, set
    /// before). Every key is read unconditionally: a missing one is the
    /// configuration reader's fatal error.
    ///
    /// TODO(#1811): the link to the speaking stalker that all but ids 1 and
    /// 3 carry in their sounds is hearing's (CH-25 4, CH-14).
    pub fn register_stalker_collections(
        &mut self,
        id: u16,
        section: Section,
    ) -> Result<(), String> {
        let read = |key: &str| section.read(key).map(bytes);
        let bone = read("bone_head").map_err(|e| e.to_string())?;
        let prefix = (self.creatures.players.get(&id))
            .and_then(|p| p.prefix.clone())
            .unwrap_or_default();
        for c in &STALKER_COLLECTIONS {
            let list = read(c.key).map_err(|e| e.to_string())?;
            register_collection(
                self,
                id,
                &c.spec,
                &list,
                &prefix,
                STALKER_ITEMS,
                bone.clone(),
            )?;
        }
        Ok(())
    }

    /// A monster's own collections, registered at the engine reload of its
    /// section `section` after the player is cleared (CH-25 1.2 step 1,
    /// 5.1): each of [`MONSTER_COLLECTIONS`] whose key the section has,
    /// then the kind's own ([`kind_collections`] of `class_id`), read
    /// unconditionally; [`MONSTER_ITEMS`] items each, the bone
    /// [`DEFAULT_BONE`] (a fixed text) and an empty sound prefix.
    /// `old_corpse` is the creature's old-corpse flag ([`old_corpse`]).
    /// Its sound delays ([`MonsterDelays`], 5.2) are read with them.
    pub fn register_monster_collections(
        &mut self,
        id: u16,
        class_id: &str,
        old_corpse: bool,
        section: Option<Section>,
    ) -> Result<(), String> {
        let sounds = MonsterSounds {
            delays: MonsterDelays::read(section),
            last: None,
        };
        self.creatures.monsters.insert(id, sounds);
        let optional = MONSTER_COLLECTIONS.iter().filter_map(|c| {
            let value = section.and_then(|s| s.get(c.key))?;
            Some(Ok((c, bytes(value.unwrap_or("")))))
        });
        let own = kind_collections(class_id, old_corpse).iter().map(|c| {
            let value = match section {
                Some(s) => s.read(c.key).map_err(|e| e.to_string())?,
                None => return Err(format!("no section for the key {}", c.key)),
            };
            Ok((c, bytes(value)))
        });
        for entry in optional.chain(own) {
            let (c, list) = entry?;
            register_collection(
                self,
                id,
                &c.spec,
                &list,
                b"",
                MONSTER_ITEMS,
                DEFAULT_BONE.to_vec(),
            )?;
        }
        Ok(())
    }
}

type Results = Result<Vec<Value>, String>;

fn none() -> Results {
    Ok(Vec::new())
}

fn one(v: impl Into<Value>) -> Results {
    Ok(vec![v.into()])
}

/// The `game_object` members of 6 and 7: `args[0]` is the object's handle.
pub(crate) fn member(ctx: &Context, maker: &ObjectMaker, op: &str, args: &[Value]) -> Results {
    let id = maker
        .get::<Handle>(arg(args, 0))
        .map(|h| h.id)
        .ok_or_else(|| format!("{op}: game object expected"))?;
    let args = args.get(1..).unwrap_or(&[]);
    let (kinds, trader, section) = match ctx.objects.borrow().get(id) {
        Some(o) => (o.kinds, is_trader(o), o.section.clone()),
        None => return Err(format!("game object {id} no longer exists")),
    };
    let fighter = kinds.has(Kinds::FIGHTER);
    let now = ctx.now();
    match op {
        // 6.2.
        "add_sound" => {
            let prefix = text(args, 0, op)?;
            let n = integer(args, 1, op)?;
            let ai_type = integer(args, 2, op)? as i32;
            let priority = integer(args, 3, op)? as i32;
            let mask = integer(args, 4, op)?;
            let internal = integer(args, 5, op)?;
            let bone = match args.get(6) {
                Some(_) => text(args, 6, op)?,
                None => DEFAULT_BONE.to_vec(),
            };
            if !fighter {
                return one(0.0);
            }
            ctx.with_sounds(op, line!(), |s| {
                // TODO(#1101): what an object without a sound prefix does
                // is a review gap: the empty prefix (our choice).
                let p = (s.creatures.players.get(&id))
                    .and_then(|p| p.prefix.clone())
                    .unwrap_or_default();
                let spec = CollectionSpec {
                    id: internal,
                    ai_type,
                    priority,
                    mask,
                };
                let count = register_collection(s, id, &spec, &prefix, &p, n, bone)?;
                one(count as f64)
            })
        }
        // 6.3.
        "play_sound" => {
            let internal = integer(args, 0, op)?;
            let time = |i: usize| match args.get(i) {
                Some(_) => integer(args, i, op),
                None => Ok(0),
            };
            let (max_start, min_start, max_stop, min_stop) =
                (time(1)?, time(2)?, time(3)?, time(4)?);
            let index = match args.get(5) {
                Some(_) => integer(args, 5, op)? as i32,
                None => -1,
            };
            if !fighter {
                return none();
            }
            let times = Times::of(max_start, min_start, max_stop, min_stop);
            let played = {
                let objects = ctx.objects.borrow();
                let mut s = ctx.state.borrow_mut();
                play(&mut s, objects.get(id), id, internal, times, index, now)
            };
            match played {
                Ok(()) => none(),
                // An index past the end is unestablished (6.3): fatal here.
                Err(PlayError::NoIndex) => {
                    Err(ctx.fatal(op, line!(), "play_sound: no sound of that index"))
                }
                Err(PlayError::Failed(e)) => Err(ctx.fatal(op, line!(), &e)),
            }
        }
        // 6.4.
        "remove_sound" => {
            let internal = integer(args, 0, op)?;
            if fighter && let Some(player) = ctx.state.borrow_mut().creatures.players.get_mut(&id) {
                player.collections.remove(&internal);
            }
            none()
        }
        "set_sound_mask" => {
            let mask = integer(args, 0, op)?;
            if fighter {
                let mut s = ctx.state.borrow_mut();
                s.creatures.players.entry(id).or_default().mask = mask;
                remove_queued(&mut s, id, mask, now);
            }
            none()
        }
        "active_sound_count" => {
            let only_playing = matches!(args.first(), Some(Value::Boolean(true)));
            if !fighter {
                return one(-1.0);
            }
            let s = ctx.state.borrow();
            let count = (s.creatures.players.get(&id)).map_or(0, |p| {
                (p.queued.iter())
                    .filter(|q| s.emitter(q.key).is_some() || (!only_playing && now >= q.start))
                    .count()
            });
            one(count as f64)
        }
        // 6.5.
        "sound_prefix" => {
            if !args.is_empty() {
                let prefix = text(args, 0, op)?;
                if fighter {
                    let mut s = ctx.state.borrow_mut();
                    s.creatures.players.entry(id).or_default().prefix = Some(prefix);
                }
                return none();
            }
            let s = ctx.state.borrow();
            let prefix = fighter
                .then(|| s.creatures.players.get(&id).and_then(|p| p.prefix.clone()))
                .flatten();
            one(prefix.map_or(Value::Nil, Value::String))
        }
        "sound_voice_prefix" => {
            if !kinds.has(Kinds::INVENTORY_OWNER) {
                return one(Value::Nil);
            }
            let s = ctx.state.borrow();
            let prefix = s
                .creatures
                .voice_prefixes
                .get(&id)
                .cloned()
                .unwrap_or_default();
            one(Value::String(prefix))
        }
        // 6.6: TC2 2.5 and 2.6, carried out by the trader's motion channels
        // (dialogs' events).
        "external_sound_start" => {
            let sound = text(args, 0, op)?;
            if trader {
                let event = DialogEvent::ExternalSoundStart { trader: id, sound };
                ctx.dialogs.borrow_mut().push_event(event);
            }
            none()
        }
        "external_sound_stop" => {
            if trader {
                let event = DialogEvent::ExternalSoundStop { trader: id };
                ctx.dialogs.borrow_mut().push_event(event);
            }
            none()
        }
        // 7.1.
        "set_sound_threshold" | "restore_sound_threshold" => {
            let value = match op {
                "set_sound_threshold" => Some(to_f32(number(args, 0, op)?)),
                _ => None,
            };
            if !fighter {
                return none();
            }
            let base = base_threshold(ctx, section.as_deref());
            let mut s = ctx.state.borrow_mut();
            let hearing = s.creatures.hearing.entry(id).or_insert(Hearing {
                current: base,
                base,
            });
            hearing.current = value.unwrap_or(hearing.base);
            none()
        }
        // 7.2: the Lua side gives the iterator.
        "memory_sound_objects" => {
            if !fighter {
                // Read through no object (7.2): fatal here.
                return Err(ctx.fatal(op, line!(), "memory_sound_objects: not a fighter"));
            }
            // The group's sound records (CH-15 3.3), which no sound reaches
            // yet (TODO(#1811)).
            let objects = ctx.objects.borrow();
            let records = crate::game_object::sight::sound_records(&objects, id);
            let list = (records.into_iter().enumerate())
                .map(|(i, r)| {
                    (
                        Value::Number(i as f64 + 1.0),
                        maker.new_object("sound_memory_object", r),
                    )
                })
                .collect();
            one(Value::Table(list))
        }
        // 7.3.
        "get_sound_info" => {
            // TODO(#1809): a monster's remembered sounds are its own sound
            // memory's (CH-15 8.2): none yet, so every field is zero, as
            // for an object that is not a monster.
            one(maker.new_object("SoundInfo", SoundInfo::default()))
        }
        _ => Err(format!("sound: unknown operation {op}")),
    }
}

/// The base threshold (7.1): the object's section's `sound_threshold`, 0.05
/// when the key is absent (read at first use: our choice).
fn base_threshold(ctx: &Context, section: Option<&[u8]>) -> f32 {
    let section = section.map(volya_engine_formats::cp1251::decode);
    let files = ctx.files.borrow();
    section
        .and_then(|s| {
            files
                .system
                .get(&s, "sound_threshold")
                .flatten()
                .map(str::to_owned)
        })
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(DEFAULT_THRESHOLD)
}
