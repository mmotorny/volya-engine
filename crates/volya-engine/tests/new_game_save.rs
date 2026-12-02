// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A New Game's simulation saved and read back on the Russian edition
//! (BYOA): the invariants of any save the game writes (docs/formats/sav.md
//! section 15), which objects in which order (7.1) and the records read
//! back for loading (11.2); and the player's and its items' records at a
//! save of the running game (docs/behavior/player-state.md 6); the in-use
//! registry of specific characters kept by a save and its load
//! (docs/behavior/character-identity.md 2.1, 4.3). Skips when
//! `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::time::Instant;

use volya_engine::core::camera::Angles;
use volya_engine::core::character::condition::Conditions;
use volya_engine::core::character::inventory::{InventoryItem, ItemState, Place};
use volya_engine::core::character::{CharacterState, PLAYER_ID};
use volya_engine::core::character_identity::InUse;
use volya_engine::core::clock::GameClock;
use volya_engine::core::config;
use volya_engine::core::movement::Flags;
use volya_engine::core::particles::random::Shared;
use volya_engine::core::simulation::saving::{OnlinePlayer, read_save, spawn_binding};
use volya_engine::core::simulation::{NO_ID, Simulation};
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::core::vfs::{StdVfs, Vfs, read};
use volya_engine::data::GameData;
use volya_engine::level::{
    new_game_character, new_game_offline_simulation, new_game_running, read_loaded_game,
};
use volya_engine_formats::chunks::Chunks;
use volya_engine_formats::object::{CompressedVector, Object, ObjectRecord, PlayerPhysics};
use volya_engine_formats::sav::{MenuData, RawRecord, Save, read_container};
use volya_engine_formats::spawn;
use volya_engine_formats::ui::Resolution;

fn with_game(test: impl FnOnce(&dyn Vfs, &GameData)) {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root = StdVfs::new(archives[0].file.parent().unwrap());
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let data = GameData::read(&tree, None, Resolution::new(1024, 768)).unwrap();
    test(&tree, &data);
}

/// The ids section 7.1 writes: an object that can be saved whose parent,
/// if any, is written too.
fn saved_ids(sim: &Simulation) -> HashSet<u16> {
    fn saved(sim: &Simulation, id: u16, memo: &mut HashMap<u16, bool>) -> bool {
        if let Some(&s) = memo.get(&id) {
            return s;
        }
        let o = sim.object(id).unwrap();
        let parent = o.record.header.parent_id;
        let s = o.record.can_be_saved()
            && (parent == NO_ID || sim.object(parent).is_some() && saved(sim, parent, memo));
        memo.insert(id, s);
        s
    }
    let mut memo = HashMap::new();
    sim.objects()
        .map(|o| o.id)
        .filter(|&id| saved(sim, id, &mut memo))
        .collect()
}

#[test]
fn a_new_game_saved_and_read_back() {
    with_game(|tree, data| {
        let mut sim = new_game_offline_simulation(tree, data, &Shared::new(1)).unwrap();
        let alife = config::load(tree, "gamedata/config/alife.ltx").unwrap();
        let clock = GameClock::new_game(&alife).unwrap();
        let spawn_file = read(tree, "gamedata/spawns/all.spawn").unwrap();
        let binding = spawn_binding("all", &spawn_file).unwrap();

        let start = Instant::now();
        let save = sim.save(clock.game_time(), binding.clone()).unwrap();
        let built = start.elapsed();
        let start = Instant::now();
        let file = save.write().unwrap();
        eprintln!(
            "{} records saved: built in {built:.1?}, written ({} bytes) in {:.1?}",
            save.objects.len(),
            file.len(),
            start.elapsed()
        );

        // Section 15's invariants.
        assert_eq!(file[..8], [0xff, 0xff, 0xff, 0xff, 3, 0, 0, 0]);
        let body = read_container(&file).unwrap();
        assert_eq!(file[8..12], (body.len() as u32).to_le_bytes());
        let chunks = Chunks::parse(&body).unwrap();
        let ids: Vec<u32> = chunks.iter().map(|c| c.id()).collect();
        assert_eq!(ids, [0, 5, 1, 2, 9]);
        assert_eq!(chunks.find(0).unwrap().payload, [3, 0, 0, 0]);
        let time = chunks.find(5).unwrap().payload;
        assert_eq!(time.len(), 16);
        assert_eq!(time[..8], 63_471_533_400_000u64.to_le_bytes());
        // The spawn binding of this edition (section 15): 69,164 bytes.
        assert_eq!(chunks.find(1).unwrap().payload.len(), 69_164);

        let read = Save::read(&file).unwrap();
        assert_eq!(read, save);
        let menu = MenuData::read(&file).unwrap();
        assert_eq!(menu.first, read.objects[0]);
        let identifier = read.spawn_binding.identifier;
        let loaded = read_save(&read, identifier, &data.system).unwrap();
        assert_eq!(loaded.game_time, clock.game_time());

        let player = &loaded.records[0];
        assert_eq!(player.header.section, "actor");
        assert_eq!(player.header.flags & 0x09, 0x09);
        assert_eq!(player.object.object_block().direct_control, 1);
        let mut written = HashSet::new();
        for r in &loaded.records {
            let h = &r.header;
            assert_eq!((h.version, h.script_version), (118, 7), "{}", h.name);
            assert_eq!(h.flags & 0x21, 0x21, "{}", h.name);
            assert_ne!(r.class_id.as_str(), "II_BOLT");
            // Every child follows its parent; parentless ones in increasing id.
            assert!(
                h.parent_id == NO_ID || written.contains(&h.parent_id),
                "{}",
                h.name
            );
            assert!(written.insert(h.id), "{}: written twice", h.name);
            // The same record the simulation holds, flags bits 0x20 and
            // 0x01 set and script version 7.
            let mut expected: ObjectRecord = sim.object(h.id).unwrap().record.clone();
            expected.header.flags |= 0x21;
            expected.header.script_version = 7;
            assert_eq!(*r, expected);
        }
        let roots: Vec<u16> = loaded
            .records
            .iter()
            .filter(|r| r.header.parent_id == NO_ID)
            .map(|r| r.header.id)
            .collect();
        assert!(roots.is_sorted());
        assert_eq!(written, saved_ids(&sim));

        // The player's update as a save writes it (sav.md 7.4.2): as the
        // record holds it, with physics element count 0 (a writer writes
        // `m` = 0); all.spawn's record holds 0 too.
        let actor = spawn::actor_start(&spawn_file).unwrap();
        let mut original = None;
        spawn::for_each_record(&spawn_file, |r| {
            if r.index != actor.index {
                return Ok(ControlFlow::Continue(()));
            }
            original = Some(r.update.to_vec());
            Ok(ControlFlow::Break(()))
        })
        .unwrap();
        let original = original.unwrap();
        assert_eq!(original[original.len() - 2..], [0, 0]);
        let Object::Player(p) = &mut sim.object_mut(PLAYER_ID).unwrap().record.object else {
            panic!("object 0 is not the player");
        };
        p.update.physics = PlayerPhysics::State {
            enabled: 1,
            vectors: [[1.0, 2.0, 3.0]; 5],
            floats: [0.0, 0.0, 0.0, 1.0],
        };
        let mut held = p.update.clone();
        let moved = sim.save(clock.game_time(), binding).unwrap();
        let loaded = read_save(&moved, identifier, &data.system).unwrap();
        let Object::Player(p) = &loaded.records[0].object else {
            panic!("no player");
        };
        held.physics = PlayerPhysics::None;
        assert_eq!(p.update, held);
        let written = &moved.objects[0].update;
        assert_eq!(written[written.len() - 2..], [0, 0]);
    });
}

/// docs/behavior/player-state.md 6: a New Game's player saved, with its
/// items' records after its own (sav.md 7.1) as a save holds them, and
/// read back gives the saved health, money, identity and inventory, each
/// item in the place its client data stores.
#[test]
fn a_new_game_saved_and_loaded_restores_the_player() {
    with_game(|tree, data| {
        let mut sim = new_game_offline_simulation(tree, data, &Shared::new(1)).unwrap();
        let player = sim.object(PLAYER_ID).unwrap().record.clone();
        let started = new_game_character(tree, data, &player, sim.actor_items().start).unwrap();
        // The player hurt and paid before the save.
        let Object::Player(p) = &mut sim.object_mut(PLAYER_ID).unwrap().record.object else {
            panic!("no player");
        };
        p.creature.health = 0.75;
        p.trader.money = 1234;
        let trader = p.trader.clone();
        let alife = config::load(tree, "gamedata/config/alife.ltx").unwrap();
        let clock = GameClock::new_game(&alife).unwrap();
        let spawn_file = read(tree, "gamedata/spawns/all.spawn").unwrap();
        let binding = spawn_binding("all", &spawn_file).unwrap();
        let mut save = sim.save(clock.game_time(), binding).unwrap();

        // The items' records, the binoculars stored in the backpack (item
        // block place 3 after physics flag 2, then the weapon parts as the
        // record holds them, sav.md 8) and the outfit worn down.
        let mut items = started.item_records(&started.owner).unwrap();
        for r in &mut items {
            match &mut r.object {
                Object::MagazineWeapon(w) => {
                    let mut bytes = vec![2, 3];
                    bytes.extend(1.0f32.to_le_bytes());
                    bytes.push(0);
                    bytes.extend(u32::from(w.weapon.ammo_in_magazine).to_le_bytes());
                    bytes.push(w.weapon.installed_addons);
                    bytes.extend(u32::from(w.weapon.ammo_type).to_le_bytes());
                    bytes.push(0);
                    for v in [1u32, 0, 0] {
                        bytes.extend(v.to_le_bytes());
                    }
                    bytes.extend(1.0f32.to_le_bytes());
                    r.header.client_data = bytes;
                }
                Object::Outfit(o) => o.item.condition = 0.5,
                _ => {}
            }
        }
        let raw = items.iter().map(|r| {
            let (spawn, update) = r.write().unwrap();
            RawRecord { spawn, update }
        });
        save.objects.splice(1..1, raw);

        let read = Save::read(&save.write().unwrap()).unwrap();
        let identifier = read.spawn_binding.identifier;
        let loaded = read_save(&read, identifier, &data.system).unwrap();
        let state = CharacterState::loaded(&loaded.records, &data.system).unwrap();

        assert_eq!(state.owner, started.owner);
        assert_eq!(state.conditions, Conditions::new_game(0.75));
        // Money and identity: the loaded record's Trader-like block.
        let Object::Player(p) = &loaded.records[0].object else {
            panic!("no player");
        };
        assert_eq!(p.trader, trader);
        assert_eq!(
            (p.trader.money, p.trader.character_profile.as_str()),
            (1234, "actor")
        );
        let inv = &state.inventory;
        let places: Vec<_> = (inv.items.iter())
            .map(|i| (i.config.section.as_str(), i.place, i.condition))
            .collect();
        assert_eq!(
            places,
            [
                ("detector_simple", Place::Slot(8), 1.0),
                ("device_torch", Place::Slot(9), 1.0),
                ("novice_outfit", Place::Slot(6), 0.5),
                ("wpn_binoc", Place::Backpack, 1.0),
                ("device_pda", Place::Slot(7), 1.0),
            ]
        );
        let ids: Vec<u16> = inv.items.iter().map(|i| i.id).collect();
        let started_ids: Vec<u16> = started.inventory.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, started_ids);
        for (a, b) in inv.items.iter().zip(&started.inventory.items) {
            assert_eq!(a.state, b.state, "{}", a.config.section);
        }
        assert_eq!(inv.active_slot, None);
    });
}

/// The player's and its items' records at a save after moving, taking
/// damage and moving items in the inventory (docs/behavior/player-state.md
/// 6; sav.md 7.1, 7.2, 7.4, 8).
#[test]
fn the_players_state_at_a_save() {
    with_game(|tree, data| {
        let (mut sim, mut character) = new_game_running(tree, data, &Shared::new(1)).unwrap();
        let alife = config::load(tree, "gamedata/config/alife.ltx").unwrap();
        let clock = GameClock::new_game(&alife).unwrap();
        let spawn_file = read(tree, "gamedata/spawns/all.spawn").unwrap();
        let binding = spawn_binding("all", &spawn_file).unwrap();

        // Damage, radiation, and the worn outfit's and the detector's places.
        character.conditions.health = 0.625;
        character.conditions.radiation = 0.25;
        let id = |section: &str| {
            let items = &character.inventory.items;
            items
                .iter()
                .find(|i| i.config.section == section)
                .unwrap()
                .id
        };
        let (detector, torch, outfit, binoculars) = (
            id("detector_simple"),
            id("device_torch"),
            id("novice_outfit"),
            id("wpn_binoc"),
        );
        assert!(character.inventory.move_to_backpack(outfit));
        assert!(character.inventory.move_to_backpack(detector));
        fn item(c: &mut CharacterState, id: u16) -> &mut InventoryItem {
            c.inventory.items.iter_mut().find(|i| i.id == id).unwrap()
        }
        item(&mut character, outfit).condition = 0.75;
        // The binoculars taken in the hands: their slot is the active one
        // at the player's update (active-slot.md 3).
        character.inventory.move_to_backpack(binoculars);
        character.inventory.move_to_slot(binoculars);
        character.inventory.update();
        let active = character.inventory.active_slot;
        assert!(active.is_some());
        assert_eq!(
            active,
            item(&mut character, binoculars).config.slot_number()
        );
        // Switched on, attached to the player (torch.md 9).
        item(&mut character, torch).state = ItemState::Torch { torch_flags: 0b101 };
        let position = [-240.5, -24.0, -130.25];
        let camera = Angles {
            yaw: 0.5,
            pitch: -0.25,
            roll: 0.0,
        };
        let before = sim.object(0).unwrap().record.clone();
        // Sprinting forward (player-movement.md 3).
        let movement = Flags {
            forward: true,
            accel: true,
            sprint: true,
            ..Flags::default()
        };
        let (acceleration, velocity) = ([3.0, 0.0, -4.0], [1.0, -2.0, 2.0]);
        let player = OnlinePlayer {
            character: &character,
            position,
            camera,
            movement,
            acceleration,
            velocity,
        };
        let file = sim
            .save_running(clock.game_time(), binding, &player)
            .unwrap()
            .write()
            .unwrap();
        let read = Save::read(&file).unwrap();
        let loaded = read_save(&read, read.spawn_binding.identifier, &data.system).unwrap();

        // The player's record: health, radiation, position and angles.
        let r = &loaded.records[0];
        let (Object::Player(p), Object::Player(b)) = (&r.object, &before.object) else {
            panic!("{}: not the player", r.header.name)
        };
        assert_eq!(r.header.position, position);
        // The spawn angles as all.spawn has them (sav.md 7.4.1).
        assert_eq!(r.header.angles, before.header.angles);
        assert_eq!(p.creature.health, 0.625);
        let u = &p.update;
        assert_eq!(u.creature.health, 0.625);
        assert_eq!(u.creature.position, position);
        // −yaw and the pitch wrapped into 0 … 2π (sav.md 7.4.1).
        let tau = std::f32::consts::TAU;
        assert_eq!((u.creature.yaw, u.creature.pitch), (tau - 0.5, tau - 0.25));
        // Saved × 100 (sav.md 7.4.2).
        assert_eq!(u.radiation, 25.0);
        // The movement state's bits, the acceleration and velocity as
        // compressed vectors, the active slot and `m` = 0 (sav.md 7.4.2).
        assert_eq!(u.movement_state, 0x1021);
        assert_eq!(u.acceleration, CompressedVector::new(acceleration));
        assert_eq!(u.acceleration.magnitude, 5.0);
        assert_eq!(u.velocity, CompressedVector::new(velocity));
        assert_eq!(u.velocity.magnitude, 3.0);
        for (v, expected) in [(u.acceleration, acceleration), (u.velocity, velocity)] {
            let r = v.vector();
            assert!((0..3).all(|i| (r[i] - expected[i]).abs() < 0.15), "{r:?}");
        }
        assert_eq!(Some(u.active_weapon), active);
        assert_eq!(u.physics, PlayerPhysics::None);
        // The Trader-like block is the simulation's own (2.2).
        assert_eq!(p.trader, b.trader);
        assert!(r.header.client_data.is_empty());

        // Its items right after it, in the order it lists them, ids from
        // the simulation's id space, no bolt.
        let items: Vec<_> = loaded.records[1..6].to_vec();
        let sections: Vec<_> = items.iter().map(|i| i.header.section.as_str()).collect();
        assert_eq!(
            sections,
            [
                "detector_simple",
                "device_torch",
                "novice_outfit",
                "wpn_binoc",
                "device_pda"
            ]
        );
        let ids: Vec<u16> = items.iter().map(|i| i.header.id).collect();
        assert_eq!(ids, sim.actor_items().collect::<Vec<_>>());
        assert!(ids.iter().all(|&id| sim.object(id).is_none()));
        assert!(
            loaded
                .records
                .iter()
                .all(|r| r.class_id.as_str() != "II_BOLT")
        );
        let block = r.object.object_block();
        for i in &items {
            let h = &i.header;
            assert_eq!((h.parent_id, h.position), (0, position), "{}", h.name);
            let o = i.object.object_block();
            assert_eq!(o.game_graph_vertex, block.game_graph_vertex);
            assert_eq!(o.level_graph_node, block.level_graph_node);
        }
        let client = |place: u8, condition: f32| {
            let mut b = vec![2, place];
            b.extend(condition.to_le_bytes());
            b.push(0);
            b
        };
        // Physics flag 2, then the place (backpack 3, slot 1) and the
        // condition; the PDA's display name empty (sav.md 8).
        assert_eq!(items[0].header.client_data, client(3, 1.0));
        assert_eq!(items[1].header.client_data, client(1, 1.0));
        assert_eq!(items[2].header.client_data, client(3, 0.75));
        let mut pda = client(1, 1.0);
        pda.push(0);
        assert_eq!(items[4].header.client_data, pda);
        // TODO(#251): the binoculars' weapon parts.
        assert!(items[3].header.client_data.is_empty());
        let Object::Outfit(o) = &items[2].object else {
            panic!()
        };
        assert_eq!((o.item.condition, o.condition.0), (0.75, 191));
        let Object::Torch(t) = &items[1].object else {
            panic!()
        };
        assert_eq!(t.torch_flags, 0b101);
    });
}

/// Sav.md 1.1: the New Game's save as the simulation is made, the player's
/// supplies right after its record as its children (7.1) and every record
/// without client data, none having been online (8); with what it adds
/// to the New Game's load reported (time and the file it keeps).
#[test]
fn the_new_games_own_save() {
    with_game(|tree, data| {
        let sim = new_game_offline_simulation(tree, data, &Shared::new(1)).unwrap();
        let player = sim.object(PLAYER_ID).unwrap().record.clone();
        let character = new_game_character(tree, data, &player, sim.actor_items().start).unwrap();
        let alife = config::load(tree, "gamedata/config/alife.ltx").unwrap();
        let clock = GameClock::new_game(&alife).unwrap();
        let spawn_file = read(tree, "gamedata/spawns/all.spawn").unwrap();
        let binding = spawn_binding("all", &spawn_file).unwrap();

        let start = Instant::now();
        let save = (sim.save_new_game(clock.game_time(), binding.clone(), &character)).unwrap();
        let built = start.elapsed();
        let start = Instant::now();
        let file = save.write().unwrap();
        eprintln!(
            "New Game save: {} records built in {built:.1?}, written ({} bytes) in {:.1?}",
            save.objects.len(),
            file.len(),
            start.elapsed()
        );

        let read = Save::read(&file).unwrap();
        let loaded = read_save(&read, binding.identifier, &data.system).unwrap();
        let plain = sim.save(clock.game_time(), binding).unwrap();
        let n = character.item_count();
        assert_eq!(loaded.records.len(), plain.objects.len() + n);
        assert_eq!(read.objects[0], plain.objects[0]);
        assert_eq!(read.objects[n + 1..], plain.objects[1..]);
        let ids: Vec<u16> = (loaded.records[1..=n].iter())
            .map(|r| r.header.id)
            .collect();
        assert_eq!(ids, sim.actor_items().collect::<Vec<_>>());
        for r in &loaded.records[1..=n] {
            assert_eq!(r.header.parent_id, PLAYER_ID, "{}", r.header.name);
        }
        assert!(
            loaded
                .records
                .iter()
                .all(|r| r.header.client_data.is_empty())
        );
    });
}

/// character-identity.md 2.1, 4.3; sav.md 9 part 6, 11.2: the in-use
/// registry a New Game filled, with an id taken since, is saved as chunk 9
/// part 6 and is the registry of the loaded game.
#[test]
fn a_saved_game_keeps_the_in_use_registry() {
    with_game(|tree, data| {
        let (mut sim, character) = new_game_running(tree, data, &Shared::new(1)).unwrap();
        let alife = config::load(tree, "gamedata/config/alife.ltx").unwrap();
        let clock = GameClock::new_game(&alife).unwrap();
        let spawn_file = read(tree, "gamedata/spawns/all.spawn").unwrap();
        let binding = spawn_binding("all", &spawn_file).unwrap();

        // The New Game's choices took specific characters (2.1).
        let new_game = sim.in_use().clone();
        assert!(!new_game.is_empty());
        assert!(new_game.entries().all(|(_, value)| value == 1));
        // One more taken, as a choice in play would.
        let extra = "a_specific_character_taken_in_play";
        assert!(!new_game.contains(extra));
        let taken = InUse::from_saved(
            (new_game.entries())
                .map(|(name, value)| (name.to_owned(), value))
                .chain([(extra.to_owned(), 1)]),
        );
        sim.set_in_use(taken.clone());

        let player = sim.object(PLAYER_ID).unwrap().record.header.clone();
        let online = OnlinePlayer {
            character: &character,
            position: player.position,
            camera: Angles::from_spawn(player.angles),
            movement: Flags::default(),
            acceleration: [0.0; 3],
            velocity: [0.0; 3],
        };
        let save = sim
            .save_running(clock.game_time(), binding, &online)
            .unwrap();
        let named: Vec<_> = (save.registries.named_counters.iter())
            .map(|(name, &value)| (name.as_str(), value))
            .collect();
        assert_eq!(named, taken.entries().collect::<Vec<_>>());

        let loaded = read_loaded_game(tree, data, &save.write().unwrap()).unwrap();
        assert_eq!(*loaded.simulation.in_use(), taken);
        eprintln!("{} specific characters in use", taken.len());
    });
}
