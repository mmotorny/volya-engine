// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The server objects script API K's `create` makes
//! (docs/behavior/script-api-simulation-registry-and-game-graph.md 7.1,
//! 7.2, cited as K): the server object of a configuration section (spec C,
//! docs/behavior/script-api-class-ids-and-the-object-factory.md 6.1) and
//! the object of a spawn file record (K 7.2 step 1), as records the
//! simulation registers once `create` has given them their id and place.
//!
//! An item section's record is the one docs/formats/sav.md 10.3 ("State at
//! creation") and docs/behavior/player-state.md 3.1 give an item created by
//! section. No spec gives the state at creation of the other kinds, so
//! they are [`io::ErrorKind::Unsupported`] (TODO(#1535)).

use std::io;
use std::ops::ControlFlow;

use volya_engine_formats::object::{ClassId, Kind, ObjectRecord};
use volya_engine_formats::spawn;

use super::class_of;
use crate::character::inventory::{InventoryItem, ItemConfig, NO_ID, Owner};
use crate::config::Config;

fn unsupported(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message)
}

/// The server object of configuration section `section` (spec C 6.1: its
/// `class` key's entry), as a record without id, parent or place (K 7.1
/// steps 2, 3 set them); `None` when its class is no simulation kind (K
/// 7.1 step 1: "Cannot find item with section"). A missing section or
/// `class` key is the configuration reader's fatal error (ltx-config.md
/// 11), as is a missing key the item reads (player-state.md 1, 3.4). A
/// kind whose state at creation no spec gives is
/// [`io::ErrorKind::Unsupported`].
pub fn of_section(system: &Config, section: &str) -> io::Result<Option<ObjectRecord>> {
    let class = system.read(section, "class")?;
    let Ok(class_id) = ClassId::new(class.trim()) else {
        return Ok(None);
    };
    match class_id.kind() {
        Kind::Item
        | Kind::Torch
        | Kind::Document
        | Kind::Outfit
        | Kind::Ammunition
        | Kind::Knife
        | Kind::MagazineWeapon
        | Kind::WeaponWithGrenadeLauncher
        | Kind::Shotgun => {}
        // player-state.md 3.1 gives the player's PDA's owner fields, which
        // its supplies step sets; a PDA made by section alone has none.
        Kind::Pda => {
            return Err(unsupported(format!(
                "[{section}]: the state at creation of a PDA made by section (TODO(#1535))"
            )));
        }
        kind => {
            return Err(unsupported(format!(
                "[{section}]: the state at creation of a {} (TODO(#1535))",
                kind.name()
            )));
        }
    }
    let config = ItemConfig::read(system, section)?;
    // sav.md 10.3: the item's record at creation, that of player-state.md
    // 3.1 with no supply line (no addons) and no owner yet; spawn flags 0
    // (a save adds its own, sav.md 7.2).
    let nowhere = Owner {
        id: NO_ID,
        position: [0.0; 3],
        game_graph_vertex: 0,
        level_graph_node: 0,
    };
    let mut record = InventoryItem::create(config, NO_ID, None, NO_ID, "").record(&nowhere)?;
    record.header.flags = 0;
    Ok(Some(record))
}

/// The object of the record of `spawn_file` with object index `spawn_id`
/// (K 7.2 step 1, offline-simulation.md 8.1), read with its section's
/// class from `system`, without id (step 2 gives it); `None` when the
/// spawn file has no such record. A class of no simulation kind is an
/// error (K 7.2: fatal).
pub fn of_spawn_record(
    spawn_file: &mut (impl io::Read + io::Seek),
    spawn_id: u16,
    system: &Config,
) -> io::Result<Option<ObjectRecord>> {
    let mut found = None;
    spawn::for_each_record_in(spawn_file, |r| {
        if r.index != u32::from(spawn_id) {
            return Ok(ControlFlow::Continue(()));
        }
        let section = volya_engine_formats::object::section(r.spawn)?;
        let class = class_of(system, &section)?;
        found = Some(ObjectRecord::parse(r.spawn, r.update, class, true)?);
        Ok(ControlFlow::Break(()))
    })?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use volya_engine_formats::ltx;
    use volya_engine_formats::object::Object;

    use super::*;
    use crate::character::inventory::{AMMO_IN_RESERVE, ITEM_STATE_FLAGS};

    const SYSTEM: &str = "\
[detector_simple]
class = D_SIMDET
inv_weight = 0
visual = equipments\\item_datchik1.ogf
[quest_doc]
class = II_DOC
inv_weight = 0.1
[ammo_9x18_fmj]
class = AMMO
inv_weight = 0.2
box_size = 20
[wpn_pm]
class = WP_PM
inv_weight = 1
ammo_mag_size = 8
condition = 0.5
scope_status = 0
grenade_launcher_status = 0
silencer_status = 2
[device_pda]
class = D_PDA
inv_weight = 0.3
[stalker]
class = AI_STL_S
[no_kind]
class = NO_SUCH
[no_class]
inv_weight = 1
";

    fn system() -> Config {
        ltx::parse(SYSTEM.as_bytes()).unwrap()
    }

    fn made(section: &str) -> ObjectRecord {
        of_section(&system(), section).unwrap().unwrap()
    }

    /// sav.md 10.3, player-state.md 3.1: an item's record at creation.
    #[test]
    fn an_item_as_created_by_section() {
        let r = made("detector_simple");
        assert!(matches!(r.object, Object::Item(_)));
        let h = &r.header;
        assert_eq!(h.section.as_str(), "detector_simple");
        assert_eq!((h.game_type, h.after_game_type), (1, 255));
        assert_eq!((h.respawn_time, h.flags, h.version), (0, 0, 118));
        assert_eq!(
            (h.phantom_id, h.spawn_id, h.parent_id),
            (NO_ID, NO_ID, NO_ID)
        );
        let item = r.object.item().unwrap();
        assert_eq!(item.condition, 1.0);
        let visual = r.object.visual().unwrap();
        assert_eq!(visual.model.as_str(), "equipments\\item_datchik1");
        let block = r.object.object_block();
        assert_eq!(block.state_flags, ITEM_STATE_FLAGS);
        assert_eq!((block.story_id, block.spawn_story_id), (-1, -1));
        assert_eq!(block.direct_control, 1);
        assert!(block.custom_data.is_empty());
    }

    /// sav.md 10.3: a document's information portion is empty, a weapon's
    /// state; script-api-inventory.md 7.5: ammunition holds a full box.
    #[test]
    fn the_kinds_state_at_creation() {
        let Object::Document(d) = made("quest_doc").object else {
            panic!("not a document")
        };
        assert!(d.info_portion.is_empty());
        let Object::Ammunition(a) = made("ammo_9x18_fmj").object else {
            panic!("not ammunition")
        };
        assert_eq!((a.rounds_left, a.update_rounds_left), (20, 20));
        let Object::MagazineWeapon(w) = made("wpn_pm").object else {
            panic!("not a magazine weapon")
        };
        assert_eq!(w.weapon.ammo_in_reserve, AMMO_IN_RESERVE);
        assert_eq!(w.weapon.ammo_in_magazine, 8);
        // No supply line: no addon, though the silencer is attachable.
        assert_eq!(w.weapon.installed_addons, 0);
        assert_eq!(
            (w.weapon.weapon_state, w.weapon.ammo_type, w.fire_mode),
            (0, 0, 0)
        );
        assert_eq!(w.weapon.item.condition, 0.5);
    }

    #[test]
    fn kinds_without_a_state_at_creation() {
        for section in ["device_pda", "stalker"] {
            let e = of_section(&system(), section).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::Unsupported, "{section}");
        }
    }

    fn chunk(id: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = id.to_le_bytes().to_vec();
        out.extend((payload.len() as u32).to_le_bytes());
        out.extend(payload);
        out
    }

    fn with_length(packet: &[u8]) -> Vec<u8> {
        let mut out = (packet.len() as u16).to_le_bytes().to_vec();
        out.extend(packet);
        out
    }

    /// A spawn file (sav.md 10.1) of `records`, object index by position.
    fn spawn_file(records: &[ObjectRecord]) -> Vec<u8> {
        let mut list = Vec::new();
        for (index, r) in records.iter().enumerate() {
            let (spawn, update) = r.write().unwrap();
            let mut packets = chunk(0, &with_length(&spawn));
            packets.extend(chunk(1, &with_length(&update)));
            let mut object = chunk(0, &(index as u16).to_le_bytes());
            object.extend(chunk(1, &packets));
            list.extend(chunk(index as u32, &object));
        }
        let mut objects = chunk(0, &(records.len() as u32).to_le_bytes());
        objects.extend(chunk(1, &list));
        objects.extend(chunk(2, &[]));
        let mut file = chunk(0, &[0; 44]);
        file.extend(chunk(1, &objects));
        file.extend(chunk(2, &[]));
        file
    }

    /// K 7.2 step 1: the record with that object index, read with its
    /// section's class; none for an index the file lacks.
    #[test]
    fn a_spawn_records_object() {
        let records: Vec<ObjectRecord> = ["detector_simple", "wpn_pm"]
            .iter()
            .map(|s| {
                let mut r = made(s);
                r.header.flags = volya_engine_formats::object::FLAG_VERSION;
                r.header.name = format!("{s}_record").into();
                r
            })
            .collect();
        let file = spawn_file(&records);
        let system = system();
        let read = |index| of_spawn_record(&mut io::Cursor::new(&file), index, &system);
        assert_eq!(read(1).unwrap().as_ref(), Some(&records[1]));
        assert_eq!(read(0).unwrap().as_ref(), Some(&records[0]));
        assert!(read(2).unwrap().is_none());
    }

    /// K 7.1 step 1: no class makes one; the reader's failures.
    #[test]
    fn sections_without_an_object() {
        assert!(of_section(&system(), "no_kind").unwrap().is_none());
        for section in ["no_class", "missing"] {
            let e = of_section(&system(), section).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{section}");
        }
    }
}
