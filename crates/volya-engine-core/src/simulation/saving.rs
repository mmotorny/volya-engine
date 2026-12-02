// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Writing a save from the running simulation, and reading one back into
//! the inputs of [`Simulation::load`] (docs/formats/sav.md, sections 6,
//! 7.1, 11.2 and 11.3).
//!
//! Every record is written as the simulation holds it (each is changed in
//! place, docs/architecture/simulation.md): the records of systems not
//! built yet carry the original's values, all.spawn's or the last a built
//! system applied. The player's update block takes the online player's
//! movement state, acceleration, velocity and active slot when a save
//! collects it (7.4.2).

use std::collections::HashMap;
use std::io;

use volya_engine_formats::object::{
    CompressedVector, FLAG_LOCAL, FLAG_PLAYER, FLAG_VERSION, Kind, NOT_IN_SAVES, Object,
    ObjectRecord, PlayerPhysics, PlayerUpdate, SCRIPT_VERSION, section,
};
use volya_engine_formats::sav::{
    GameTime, RawRecord, Registries, SIMULATION_VERSION, Save, SpawnBinding, empty_registries,
};
use volya_engine_formats::spawn;

use super::{NO_ID, Simulation, class_of, invalid, is_actor};
use crate::camera::Angles;
use crate::character::inventory::Owner;
use crate::character::{CharacterState, apply_pose};
use crate::character_identity::InUse;
use crate::config::Config;
use crate::movement::Flags;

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

/// The player update block's movement state (sav.md 7.4.2) of the
/// movement state `flags` (player-movement.md 3). Turning (0x0040) is never
/// set: the body's heading stays within π/4 of the view's yaw
/// ([`crate::movement::HEADING_SLACK`]), and 7.4.2 sets it only beyond
/// that; nor are the lean flags (0x2000, 0x4000), as leaning is out of
/// scope (player-movement.md 10).
pub fn movement_state(flags: &Flags) -> u16 {
    [
        (flags.forward, 0x0001),
        (flags.back, 0x0002),
        (flags.left, 0x0004),
        (flags.right, 0x0008),
        (flags.crouch, 0x0010),
        (flags.accel, 0x0020),
        (flags.jump, 0x0080),
        (flags.falling, 0x0100),
        (flags.landing && !flags.hard_landing, 0x0200),
        (flags.hard_landing, 0x0400),
        (flags.climbing, 0x0800),
        (flags.sprint, 0x1000),
    ]
    .into_iter()
    .filter(|(set, _)| *set)
    .fold(0, |state, (_, bit)| state | bit)
}

impl Simulation {
    /// The save of the simulation as it stands (sav.md 11.3): chunk 0 with
    /// version 3, `game_time` as chunk 5, `spawn_binding` as chunk 1, and
    /// chunk 2's records (7.1): every object without a parent that can be
    /// saved, in increasing id, each followed by its children recursively,
    /// each child only if it can be saved too. The player's record must be
    /// the first (7.1), an error otherwise. Chunk 9 part 6 holds the in-use
    /// registry (character-identity.md 2.1), in increasing byte order of
    /// the names, which sav.md 9 allows a writer. Each record is written as
    /// it stands, its client data as it holds it (section 8), with flags
    /// bits 0x20 and 0x01 set, version 118 and script version 7 (7.2); the
    /// player's update with physics element count 0 (7.4.2: a writer
    /// writes `m` = 0, the save being of a single-player game).
    ///
    /// A parent's children are written in the order of its child list
    /// (7.1): an object of the simulation gets no parent after it is
    /// registered here, so every list is in increasing id, the order the
    /// game's has after a load and at a New Game (7.1, The child list).
    pub fn save(&self, game_time: GameTime, spawn_binding: SpawnBinding) -> io::Result<Save> {
        self.save_with(game_time, spawn_binding, &[])
    }

    /// The save of a New Game (sav.md 1.1), written as soon as the new
    /// simulation is made: [`Self::save`] with `character`'s items, the
    /// player's supplies (10.3), right after the player's record, children
    /// of the player as its record stands, in the order of its child list
    /// (7.1: creation order, which is increasing id). Nothing has been
    /// online yet, so their client data is empty like every other record's
    /// (section 8).
    pub fn save_new_game(
        &self,
        game_time: GameTime,
        spawn_binding: SpawnBinding,
        character: &CharacterState,
    ) -> io::Result<Save> {
        let id = character.owner.id;
        let o = (self.object(id)).ok_or_else(|| invalid(format!("no player object {id}")))?;
        let mut items = character.item_records(&Owner::of_record(&o.record))?;
        for item in &mut items {
            item.header.client_data.clear();
        }
        self.save_with(game_time, spawn_binding, &items)
    }

    /// The save of the running game (sav.md 11.3): first the online
    /// player's state goes into the records ([`Self::collect_player`]),
    /// then the save as [`Self::save`] writes it, with the player's items
    /// right after the player's record, in the order its character lists
    /// them (its child list, 7.1: increasing id after a load or a New
    /// Game, an item it takes appended), before any child the simulation
    /// holds for it.
    pub fn save_running(
        &mut self,
        game_time: GameTime,
        spawn_binding: SpawnBinding,
        player: &OnlinePlayer,
    ) -> io::Result<Save> {
        let items = self.collect_player(player)?;
        self.save_with(game_time, spawn_binding, &items)
    }

    /// What a save collects from the online player before it is written
    /// (sav.md 8, 1.2 step 1; player-state.md 6): its character's state
    /// into its record ([`CharacterState::apply_to_record`]) and its pose
    /// ([`apply_pose`]) and its update block's movement fields (sav.md
    /// 7.4.2), in place; then its items' records, children of the player
    /// as its record now stands, with their client data
    /// ([`CharacterState::item_records`]). The player's client data stays
    /// as held (TODO(#1412)).
    pub fn collect_player(&mut self, player: &OnlinePlayer) -> io::Result<Vec<ObjectRecord>> {
        let id = player.character.owner.id;
        let o = self
            .object_mut(id)
            .ok_or_else(|| invalid(format!("no player object {id}")))?;
        player.character.apply_to_record(&mut o.record)?;
        apply_pose(&mut o.record, player.position, player.camera)?;
        if let Object::Player(p) = &mut o.record.object {
            apply_movement(&mut p.update, player);
        }
        let owner = Owner::of_record(&o.record);
        player.character.item_records(&owner)
    }

    /// The ids of the objects a save writes, in the order it writes them
    /// ([`Self::save`], sav.md 7.1): every object without a parent that can
    /// be saved, in increasing id, each followed by its children
    /// recursively in increasing id, each child only if it can be saved
    /// too.
    pub fn saved_order(&self) -> Vec<u16> {
        let mut children: HashMap<u16, Vec<u16>> = HashMap::new();
        for o in self.objects() {
            let parent = o.parent();
            if parent != NO_ID {
                children.entry(parent).or_default().push(o.id);
            }
        }
        let mut order = Vec::with_capacity(self.len());
        let mut stack = Vec::new();
        for root in self
            .objects()
            .filter(|o| o.parent() == NO_ID && o.record.can_be_saved())
        {
            stack.push(root.id);
            while let Some(id) = stack.pop() {
                order.push(id);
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
        order
    }

    /// [`Self::save`] with `held`, the player's items, written right after
    /// the player's record; a record of the simulation with the id of one
    /// of them (an item the player took from a holder of the simulation) is
    /// written as `held` has it, once.
    fn save_with(
        &self,
        game_time: GameTime,
        spawn_binding: SpawnBinding,
        held: &[ObjectRecord],
    ) -> io::Result<Save> {
        let mut objects = Vec::with_capacity(self.len());
        for id in self.saved_order() {
            if held.iter().any(|h| h.header.id == id) {
                continue;
            }
            let record = &self.objects[&id].record;
            let player = objects.is_empty();
            if player && !is_actor(record) {
                return Err(invalid(format!(
                    "the player's record must be the first of a save, not {}'s",
                    record.header.name
                )));
            }
            objects.push(saved_record(record)?);
            if player {
                for item in held {
                    objects.push(saved_record(item)?);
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
            // TODO(#75): chunk 9's other parts from their systems (#1405,
            // #1199, #1065); talk contacts stay empty (talk.md 7). Part 1 is
            // the level's (its information portions).
            registries: Registries {
                named_counters: (self.in_use.entries())
                    .map(|(name, value)| (name.to_owned(), value))
                    .collect(),
                ..empty_registries()
            },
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
    /// Its movement state (player-movement.md 3).
    pub movement: Flags,
    /// The desired acceleration the latest movement update left
    /// (player-movement.md 5), world axes.
    pub acceleration: [f32; 3],
    /// Its velocity after the latest physics step, m/s, world axes.
    pub velocity: [f32; 3],
}

/// The player update block's fields a save collects from the online
/// player (sav.md 7.4.2): its movement state, its desired acceleration and
/// its velocity (world axes) as compressed vectors, and its active slot
/// (0xFF none).
fn apply_movement(update: &mut PlayerUpdate, player: &OnlinePlayer) {
    update.movement_state = movement_state(&player.movement);
    update.acceleration = CompressedVector::new(player.acceleration);
    update.velocity = CompressedVector::new(player.velocity);
    update.active_weapon = player.character.active_slot_byte();
}

/// `record` as a save writes it (7.2): flags bits 0x20 and 0x01 set, the
/// other bits as it has them, script version 7; the player's with
/// physics element count 0 (7.4.2).
fn saved_record(record: &ObjectRecord) -> io::Result<RawRecord> {
    let mut record = record.clone();
    if let Object::Player(p) = &mut record.object {
        p.update.physics = PlayerPhysics::None;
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

impl SavedGame {
    /// The in-use registry chunk 9 part 6 holds (character-identity.md 2.1,
    /// 4.3), each entry with its saved value.
    pub fn in_use(&self) -> InUse {
        InUse::from_saved(self.registries.named_counters.clone())
    }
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
