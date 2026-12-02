// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's creatures' hits and deaths (docs/behavior/creature-hits.md,
//! cited by section): the hit state a creature spawns with in the scripts
//! ([`hit_state`]), the hit events handed to creatures
//! ([`LevelScreen::send_creature_hit`], `env` 2: the scripts' `hit`, the
//! bullets' hits) and the die events, applied in the scripts' part of a
//! level frame ([`creature_hits_frame`]); the server's records of a death
//! are the level's ([`LevelScreen::record_death`]).
//!
//! TODO(#1077): only creatures that spawn in the scripts have a hit state;
//! a hit on another online creature does nothing.

use std::io;

use crate::characters::CharacterData;
use crate::core::character::hits::HitType;
use crate::core::character_identity::trader_like;
use crate::core::config::{self, Config};
use crate::core::creature_hits::{
    CreatureHitConfig, CreatureHits, CreatureKind, HitEvent, ModelHits, RankFactors,
};
use crate::core::simulation::ACTOR_ID;
use crate::core::vfs::{self, Vfs};
use crate::level::LevelScreen;
use crate::script::entry_points::GameScripts;
use crate::script::game_object::{HitEvent as ScriptHit, Visual};
use crate::script::sound::creatures;
use crate::script::{Error, ErrorKind};
use volya_engine_formats::cp1251;
use volya_engine_formats::model;
use volya_engine_formats::object::{Kind, ObjectRecord};

/// The kind of creature of a record's kind.
fn kind_of(kind: Kind) -> Option<CreatureKind> {
    match kind {
        Kind::Stalker => Some(CreatureKind::Stalker),
        Kind::Monster => Some(CreatureKind::Monster),
        Kind::Trader => Some(CreatureKind::Trader),
        _ => None,
    }
}

/// A stalker's model user data, its includes resolved against `config\`;
/// none without user data.
fn user_data(tree: &dyn Vfs, data: CharacterData, path: &str) -> io::Result<Option<Config>> {
    let context = |e: io::Error| io::Error::new(e.kind(), format!("{path}: {e}"));
    let text =
        (vfs::read(tree, path).and_then(|bytes| model::user_data(&bytes))).map_err(context)?;
    match text {
        Some(t) => {
            let base = data.aliases.dir("$game_config$")?;
            config::parse_in(tree, &t, base).map(Some).map_err(context)
        }
        None => Ok(None),
    }
}

/// The hit state creature `record` spawns with (2.2, 3.3, 4.1, 5.2):
/// its section's keys, its model `visual`'s bones (`model` the model file,
/// whose user data a stalker reads) and its record's health; none for an
/// object that is not a creature or has no model. A creature showing its
/// section's `corpse_visual` (5.2: an old corpse, as the monsters' sound
/// player reckons it) reads no damage table. `game_time` is now's. A
/// missing key read without default is an error.
pub fn hit_state(
    tree: &dyn Vfs,
    data: CharacterData,
    record: &ObjectRecord,
    visual: Option<&Visual>,
    model: Option<&str>,
    id: u16,
    game_time: u64,
) -> io::Result<Option<CreatureHits>> {
    let (Some(kind), Some(visual)) = (kind_of(record.kind()), visual) else {
        return Ok(None);
    };
    let system = data.system;
    let section = record.header.section.as_str();
    let mut config = CreatureHitConfig::read(system, section, kind)?;
    let creature = record.object.creature();
    let health = creature.map_or(1.0, |c| c.health);
    if kind != CreatureKind::Trader
        && let Some(c) = creature.filter(|c| c.health <= 0.0 && c.death_time != 0)
        && system.get(section, "corpse_visual").is_some()
    {
        let interval = creatures::corpse_remove_interval(system).map_err(io::Error::other)?;
        let story = record.object.object_block().story_id;
        if creatures::old_corpse(c.health, c.death_time, story, game_time, interval) {
            config.damage = Default::default();
        }
    }
    let bones: Vec<String> = (visual.bones.iter())
        .map(|(name, _)| cp1251::decode(name).to_lowercase())
        .collect();
    let (model_hits, rank_factor) = if kind == CreatureKind::Stalker {
        let user = match model {
            Some(path) => user_data(tree, data, path)?,
            None => None,
        };
        let hits = match &user {
            Some(u) => ModelHits::read(system, u)?,
            None => ModelHits::default(),
        };
        let rank = trader_like(record).map_or(0, |t| t.rank);
        (hits, RankFactors::read(system)?.factor(rank))
    } else {
        (ModelHits::default(), 1.0)
    };
    CreatureHits::new(
        config,
        bones,
        model_hits,
        rank_factor,
        health,
        u32::from(id),
    )
    .map(Some)
}

/// The script's hit event (GO 5.6) as it arrives (`env` 2): an unknown
/// type is the hit handling's fatal error (PH 2); the bone lookup's "no
/// bone" index (65535) is no bone.
pub fn of_script(hit: &ScriptHit) -> Result<HitEvent, String> {
    let kind = u32::try_from(hit.hit_type)
        .ok()
        .and_then(|t| HitType::new(t).ok())
        .ok_or_else(|| format!("Unknown/unregistered hit type {}", hit.hit_type))?;
    Ok(HitEvent {
        target: hit.target,
        hitter: hit.hitter,
        weapon: hit.weapon,
        kind,
        power: hit.power,
        bone: (hit.bone != u16::MAX).then_some(hit.bone),
        direction: hit.direction,
        position: hit.position,
        impulse: hit.impulse,
        armour_piercing: hit.armour_piercing.unwrap_or(0.0),
        aimed: hit.aimed_bullet,
    })
}

fn fatal(message: impl Into<String>) -> Error {
    Error {
        kind: ErrorKind::Fatal,
        message: message.into(),
    }
}

/// The die event (event 6) of creature `id` with killer id `killer`: the
/// server's records (6.2), then its arrival at the creature (6.3).
fn die(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    id: u16,
    killer: u16,
) -> Result<(), Error> {
    level.record_death(id, killer);
    scripts.scripts().creature_dies(id, killer)
}

/// The hit events handed to the creatures since the last frame and the
/// die events the scripts' `kill` sent, in order (sections 3, 5, 6). The
/// hit event's round trip is unestablished (`env` 2): it arrives at once.
pub fn creature_hits_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
) -> Result<(), Error> {
    for hit in level.take_creature_hits() {
        if hit.target == ACTOR_ID {
            continue;
        }
        let killed = scripts.scripts().creature_hit(&hit)?;
        if let Some(killer) = killed
            && scripts.scripts().creature_kill(hit.target, killer)?
        {
            die(scripts, level, hit.target, killer)?;
        }
    }
    for (id, killer) in level.take_die_events() {
        die(scripts, level, id, killer)?;
    }
    Ok(())
}

/// The script hit `hit` on a creature, queued for [`creature_hits_frame`];
/// a fatal error for an unknown type.
pub fn queue_script_hit(level: &mut LevelScreen, hit: &ScriptHit) -> Result<(), Error> {
    let event = of_script(hit).map_err(fatal)?;
    level.send_creature_hit(event);
    Ok(())
}
