// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's network step in single play (docs/behavior/weapon-state.md
//! 3.3): at most once per update interval every online object hands the
//! simulation its update (sav.md 7.3), which the simulation reads into the
//! object's record (the engine's `UPDATE_Read`, script API J 5.1), so a
//! record follows its online object with a delay of up to about one
//! interval: its position and the rest its update data carries ("health,
//! position as last simulated", sav.md 7.3).
//!
//! Here the online creatures other than the player write theirs
//! ([`creature_update`]); the player's record is collected as a save
//! collects it ([`super::saving`]), the weapons' updates are #1935's, the
//! other items' TODO(#2034).

use std::io;

use volya_engine_formats::cp1251;
use volya_engine_formats::object::{Object, ObjectRecord};

use super::{Simulation, invalid};

/// The update interval of the bandwidth test, ms (weapon-state.md 3.3 step
/// 1): 1,000 while the network flag 0x01 is set, which every creation of an
/// online object sets in single play (and only removing all of the level's
/// objects clears).
pub const UPDATE_INTERVAL_MS: u32 = 1_000;

/// The bandwidth test (weapon-state.md 3.3 step 1): it passes when more
/// than [`UPDATE_INTERVAL_MS`] have passed since it last passed. The first
/// test passes (our choice: when it last passed before is not given,
/// TODO(#2035)).
#[derive(Clone, Copy, Debug, Default)]
pub struct BandwidthTest {
    passed: Option<u32>,
}

impl BandwidthTest {
    /// Whether the test passes at engine time `now`, ms; a pass is
    /// remembered.
    pub fn pass(&mut self, now: u32) -> bool {
        let due = self
            .passed
            .is_none_or(|t| now.wrapping_sub(t) > UPDATE_INTERVAL_MS);
        if due {
            self.passed = Some(now);
        }
        due
    }
}

/// What an online creature's update carries of its own state.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlineCreature {
    /// Its position as last simulated (sav.md 7.3; the Creature update's
    /// position, 7.4.1).
    pub position: [f32; 3],
    /// Its health (sav.md 7.3; the Creature update's health).
    pub health: f32,
    /// A stalker's current start dialog (talk.md 6, character-talk-state.md
    /// 6.1: the online stalker writes it into its update; sav.md 7.4.2).
    pub start_dialog: Option<Vec<u8>>,
}

/// The update data (sav.md 7.3, after the message type) online creature
/// `online` writes for its record `record`: the Creature update's position
/// and health, a stalker's start dialog; `None` for a record without a
/// Creature update, and for the player (whose record a save collects).
/// The fields whose online values the specs don't give (the Creature
/// update's timestamp, flags, the four angles, team, squad and group; the
/// Monster-like update's location fields) are written as the record holds
/// them (TODO(#2035)).
pub fn creature_update(
    record: &ObjectRecord,
    online: &OnlineCreature,
) -> io::Result<Option<Vec<u8>>> {
    if matches!(record.object, Object::Player(_)) {
        return Ok(None);
    }
    let mut exported = record.clone();
    let Some(u) = exported.object.creature_update_mut() else {
        return Ok(None);
    };
    u.position = online.position;
    u.health = online.health;
    if let (Object::Stalker(s), Some(d)) = (&mut exported.object, &online.start_dialog) {
        s.start_dialog = cp1251::decode(d).as_str().into();
    }
    exported.write_update_data().map(Some)
}

impl Simulation {
    /// The simulation reads update data `data` of object `id` into its
    /// record (sav.md 7.3; the engine's `UPDATE_Read`, script API J 5.1):
    /// a creature's position becomes the spawn packet's position too
    /// (7.4.1: the same value). An error for an object it doesn't hold, or
    /// data its record's layout can't read (the record then as it was).
    pub fn read_update(&mut self, id: u16, data: &[u8]) -> io::Result<()> {
        let o = self
            .object_mut(id)
            .ok_or_else(|| invalid(format!("update of object {id}, which the simulation lacks")))?;
        o.record.read_update_data(data)?;
        Ok(())
    }
}
