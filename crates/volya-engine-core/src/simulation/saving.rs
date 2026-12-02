// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Writing a save from the running simulation, and reading one back into
//! the inputs of [`Simulation::load`] (docs/formats/sav.md, sections 6,
//! 7.1, 11.2 and 11.3).
//!
//! Every record is written as the simulation holds it (each is changed in
//! place, docs/architecture/simulation.md): the records of systems not
//! built yet carry the original's values, all.spawn's or the last a built
//! system applied. The player update block's movement and physics fields
//! are all.spawn's ([`SpawnPlayerUpdate`], a fake until #1409).

use std::collections::HashMap;
use std::io;

use volya_engine_formats::object::{
    FLAG_LOCAL, FLAG_PLAYER, FLAG_VERSION, Kind, NOT_IN_SAVES, Object, ObjectRecord, PlayerUpdate,
    SCRIPT_VERSION, section,
};
use volya_engine_formats::sav::{
    GameTime, RawRecord, Registries, SIMULATION_VERSION, Save, SpawnBinding, empty_registries,
};
use volya_engine_formats::spawn;

use super::{NO_ID, Simulation, class_of, invalid, is_actor};
use crate::camera::Angles;
use crate::character::inventory::Owner;
use crate::character::{CharacterState, apply_pose};
use crate::config::Config;

/// The spawn binding (sav.md 6) of spawn file `spawn_file` named `name`:
/// its first identifier and one spawn point per object of its object list
/// (section 10.1's object count).
pub fn spawn_binding(name: &str, spawn_file: &[u8]) -> io::Result<SpawnBinding> {
    Ok(SpawnBinding::new(
        name,
        spawn::identifier(spawn_file)?,
        spawn::object_count(spawn_file)?,
    ))
}

/// The player update block as the player's record in all.spawn holds it
/// (sav.md 7.4.2, 10.2), for the fields a save writes from it: the
/// movement state, acceleration, velocity, active weapon, and the physics
/// element count with what follows. The Creature update and the radiation
/// are the player's own.
// TODO(#1409): a lightweight fake of sav.md 7.4.2's player update block:
// a save writes all.spawn's values for these fields instead of the
// player's movement state, acceleration and velocity (compressed
// direction), active slot and `m` = 0, which 7.4.2 states; loading reads
// past them (7.4.2: the online player takes none of them on load).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnPlayerUpdate(PlayerUpdate);

impl SpawnPlayerUpdate {
    /// From the player's record in all.spawn.
    pub fn new(spawn_player: &ObjectRecord) -> io::Result<Self> {
        match &spawn_player.object {
            Object::Player(p) => Ok(Self(p.update.clone())),
            _ => Err(invalid(format!(
                "{}: not the player's record",
                spawn_player.header.name
            ))),
        }
    }

    /// `update` with all.spawn's movement and physics fields.
    fn apply(&self, update: &mut PlayerUpdate) {
        let s = &self.0;
        update.movement_state = s.movement_state;
        update.acceleration = s.acceleration;
        update.velocity = s.velocity;
        update.active_weapon = s.active_weapon;
        update.physics = s.physics.clone();
    }
}

impl Simulation {
    /// The save of the simulation as it stands (sav.md 11.3): chunk 0 with
    /// version 3, `game_time` as chunk 5, `spawn_binding` as chunk 1, and
    /// chunk 2's records (7.1): every object without a parent that can be
    /// saved, in increasing id, each followed by its children recursively,
    /// each child only if it can be saved too. The player's record must be
    /// the first (7.1), an error otherwise. Each record is written as it
    /// stands, its client data as it holds it (section 8), with flags bits
    /// 0x20 and 0x01 set, version 118 and script version 7 (7.2); the
    /// player's update with `spawn_player`'s movement and physics fields.
    ///
    /// A parent's children are written in increasing id: 7.1 writes them
    /// in the order the parent lists them, which no spec gives beyond
    /// creation order at a New Game (offline-simulation.md 8.1, where ids
    /// follow it); the loader needs only that a child follows its parent
    /// (11.3).
    pub fn save(
        &self,
        game_time: GameTime,
        spawn_binding: SpawnBinding,
        spawn_player: &SpawnPlayerUpdate,
    ) -> io::Result<Save> {
        self.save_with(game_time, spawn_binding, spawn_player, &[])
    }

    /// The save of the running game (sav.md 11.3): first the online
    /// player's state goes into the records ([`Self::collect_player`]),
    /// then the save as [`Self::save`] writes it, with the player's items
    /// right after the player's record, in the order its character lists
    /// them (7.1), before any child the simulation holds for it.
    pub fn save_running(
        &mut self,
        game_time: GameTime,
        spawn_binding: SpawnBinding,
        spawn_player: &SpawnPlayerUpdate,
        player: &OnlinePlayer,
    ) -> io::Result<Save> {
        let items = self.collect_player(player)?;
        self.save_with(game_time, spawn_binding, spawn_player, &items)
    }

    /// What a save collects from the online player before it is written
    /// (sav.md 8, 1.2 step 1; player-state.md 6): its character's state
    /// into its record ([`CharacterState::apply_to_record`]) and its pose
    /// ([`apply_pose`]), in place; then its items' records, children of
    /// the player as its record now stands, with their client data
    /// ([`CharacterState::item_records`]). The player's client data stays
    /// as held (TODO(#1412)).
    pub fn collect_player(&mut self, player: &OnlinePlayer) -> io::Result<Vec<ObjectRecord>> {
        let id = player.character.owner.id;
        let o = self
            .object_mut(id)
            .ok_or_else(|| invalid(format!("no player object {id}")))?;
        player.character.apply_to_record(&mut o.record)?;
        apply_pose(&mut o.record, player.position, player.camera)?;
        let owner = Owner::of_record(&o.record);
        player.character.item_records(&owner)
    }

    /// [`Self::save`] with `held`, the player's items, written right after
    /// the player's record.
    fn save_with(
        &self,
        game_time: GameTime,
        spawn_binding: SpawnBinding,
        spawn_player: &SpawnPlayerUpdate,
        held: &[ObjectRecord],
    ) -> io::Result<Save> {
        let mut children: HashMap<u16, Vec<u16>> = HashMap::new();
        for o in self.objects() {
            let parent = o.parent();
            if parent != NO_ID {
                children.entry(parent).or_default().push(o.id);
            }
        }
        let mut objects = Vec::with_capacity(self.len());
        let mut stack = Vec::new();
        for root in self
            .objects()
            .filter(|o| o.parent() == NO_ID && o.record.can_be_saved())
        {
            stack.push(root.id);
            while let Some(id) = stack.pop() {
                let record = &self.objects[&id].record;
                let player = objects.is_empty();
                if player && !is_actor(record) {
                    return Err(invalid(format!(
                        "the player's record must be the first of a save, not {}'s",
                        record.header.name
                    )));
                }
                objects.push(saved_record(record, player.then_some(spawn_player))?);
                if player {
                    for item in held {
                        objects.push(saved_record(item, None)?);
                    }
                }
                if let Some(c) = children.get(&id) {
                    // Pushed last to first, so the first is written next.
                    stack.extend(
                        c.iter()
                            .rev()
                            .filter(|&&c| self.objects[&c].record.can_be_saved()),
                    );
                }
            }
        }
        if objects.is_empty() {
            return Err(invalid("no player to save"));
        }
        Ok(Save {
            simulation_version: SIMULATION_VERSION,
            game_time,
            spawn_binding,
            objects,
            // TODO(#75): chunk 9's parts from their systems (#1403, #1404,
            // #1405, #1199, #1065); talk contacts stay empty (talk.md 7).
            registries: empty_registries(),
        })
    }
}

/// The online player as a save collects it (sav.md 8, 1.2 step 1).
#[derive(Clone, Copy, Debug)]
pub struct OnlinePlayer<'a> {
    /// The player character's state (player-state.md 6).
    pub character: &'a CharacterState,
    /// Where its feet are.
    pub position: [f32; 3],
    /// Its first-person camera's angles (world-coordinates.md 2).
    pub camera: Angles,
}

/// `record` as a save writes it (7.2): flags bits 0x20 and 0x01 set, the
/// other bits as it has them, script version 7; the player's (with
/// `spawn_player`) with all.spawn's movement and physics fields.
fn saved_record(
    record: &ObjectRecord,
    spawn_player: Option<&SpawnPlayerUpdate>,
) -> io::Result<RawRecord> {
    let mut record = record.clone();
    if let (Some(s), Object::Player(p)) = (spawn_player, &mut record.object) {
        s.apply(&mut p.update);
    }
    record.header.flags |= FLAG_VERSION | FLAG_LOCAL;
    record.header.script_version = SCRIPT_VERSION;
    let (spawn, update) = record.write()?;
    Ok(RawRecord { spawn, update })
}

/// A save read for loading (sav.md 11.2): what [`Simulation::load`] and the
/// game clock take, and chunk 9 for its parts.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedGame {
    /// Chunk 5: the game time and both factors.
    pub game_time: GameTime,
    /// Chunk 2's records, typed by their sections' class ids, in stored
    /// order.
    pub records: Vec<ObjectRecord>,
    /// Chunk 9 by part, for its systems.
    pub registries: Registries,
}

/// Reads `save` for loading (sav.md 11.2 steps 3, 4): its spawn binding
/// must name a spawn file with identifier `spawn_identifier` (sav.md 6;
/// opening the file named is the caller's), and each record of chunk 2 is
/// typed by the class id of its section in `system`, for a single-player
/// game (7.1). A section whose class id is not a simulation object's, or a
/// record other than the player's with spawn flags bit 0x08 and direct
/// control 1, stops loading (7.1, 7.4.3).
pub fn read_save(
    save: &Save,
    spawn_identifier: [u8; 16],
    system: &Config,
) -> io::Result<SavedGame> {
    if save.spawn_binding.identifier != spawn_identifier {
        return Err(invalid(
            "Saved game doesn't correspond to the spawn : DELETE SAVED GAME!",
        ));
    }
    let records = save
        .objects
        .iter()
        .map(|r| {
            let section = section(&r.spawn)?;
            let class = class_of(system, &section)?;
            if NOT_IN_SAVES.iter().any(|(c, _)| *c == class) {
                return Err(invalid("Non-ALife object in the saved game!"));
            }
            let record = ObjectRecord::parse_allowing_trailing(&r.spawn, &r.update, class, true)?;
            let h = &record.header;
            if h.flags & FLAG_PLAYER != 0
                && record.object.object_block().direct_control != 0
                && record.kind() != Kind::Player
            {
                return Err(invalid(format!(
                    "{}: a {} saved as the player",
                    h.name,
                    record.kind().name()
                )));
            }
            Ok(record)
        })
        .collect::<io::Result<_>>()?;
    Ok(SavedGame {
        game_time: save.game_time,
        records,
        registries: save.registries.clone(),
    })
}
