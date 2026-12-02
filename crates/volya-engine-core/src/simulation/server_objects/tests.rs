// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use volya_engine_formats::ltx;
use volya_engine_formats::object::Object;

use super::*;
use crate::character::inventory::{AMMO_IN_RESERVE, ITEM_STATE_FLAGS};
use crate::particles::random::Generator;

const SYSTEM: &str = "\
[detector_simple]
class = D_SIMDET
inv_weight = 0
visual = equipments\\item_datchik1.ogf
[bolt]
class = II_BOLT
inv_weight = 0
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
[monsters_common]
stay_after_death_time_interval = 1000
[creature]
ef_creature_type = 1
MaxHealthValue = 1
eye_range = 10
going_speed = 1
terrain = 255,255,255,255
max_item_mass = 50
[bandit]:creature
class = AI_STL_S
visual = actors\\hero\\stalker_novice.ogf
money = 5000
character_profile = sim_bandit_novice
custom_data = stalker_custom_data.ltx
[engine_stalker]:creature
class = AI_STL
custom_data = missing.ltx
[dog_weak]:creature
class = SM_DOG_S
visual = monsters\\dog\\dog
[flesh]:creature
class = AI_FLESH
visual = monsters\\flesh\\flesh
[no_visual_dog]:creature
class = AI_DOG_B
[dog_pack]
class = AI_FLE_G
monster_section = dog_weak
[trader]:creature
class = AI_TRADE
visual = actors\\trader
[actor]:creature
class = O_ACTOR
visual = actors\\hero\\stalker_novice
[crow]:creature
class = AI_CROW
[zone]
class = Z_ZONE
min_start_power = 0.5
[zone_mosquito_bald]
class = ZS_MBALD
min_start_power = 0.3
[zone_fuzz]
class = Z_BFUZZ
min_start_power = 0.2
visual = physics\\anomaly\\fuzz.ogf
[zone_torrid]
class = Z_TORRID
min_start_power = 0.1
[level_changer]
class = LVL_CHNG
[space_restrictor]
class = SPACE_RS
[smart_zone]
class = SMRTZONE
[smart_terrain]
class = SMRTTRRN
[respawn]
class = RE_SPAWN
[team_base]
class = Z_TEAMBS
[searchlight]
class = O_SEARCH
[inventory_box]
class = O_INVBOX
[stationary_gun]
class = W_STMGUN
[lamp]
class = O_HLAMP
[physic_object]
class = O_PHYSIC
[breakable]
class = O_BRKBL
[climbable]
class = O_CLMBL
[skeleton]
class = P_SKELET
[car]
class = C_NIVA
[helicopter]
class = C_HLCPTR
[group]
class = ON_OFF_G
[no_kind]
class = NO_SUCH
[no_class]
inv_weight = 1
";

/// The file `[bandit]` names (state-at-creation.md 6).
const STALKER_CUSTOM_DATA: &[u8] = b"; stalker_custom_data.ltx";

fn system() -> Config {
    ltx::parse(SYSTEM.as_bytes()).unwrap()
}

/// Surroundings of a test: its configuration files, a generator and the
/// log lines given.
struct Fake {
    files: Vec<(&'static str, Vec<u8>)>,
    random: Generator,
    log: Vec<String>,
}

impl Fake {
    fn new() -> Self {
        Self {
            files: vec![("stalker_custom_data.ltx", STALKER_CUSTOM_DATA.to_vec())],
            random: Generator::new(7),
            log: Vec::new(),
        }
    }
}

impl Surroundings for Fake {
    fn config_file(&mut self, name: &str) -> io::Result<Option<Vec<u8>>> {
        Ok((self.files.iter())
            .find(|(n, _)| *n == name)
            .map(|(_, b)| b.clone()))
    }

    fn draw(&mut self) -> io::Result<u32> {
        Ok(self.random.next_k())
    }

    fn log(&mut self, line: &str) {
        self.log.push(line.to_owned());
    }
}

fn made(section: &str) -> ObjectRecord {
    of_section(&system(), section, &mut Fake::new())
        .unwrap()
        .unwrap()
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
    assert_eq!(
        (block.game_graph_vertex, block.level_graph_node),
        (NO_ID, NO_LEVEL_VERTEX)
    );
    assert!(block.custom_data.is_empty());
}

/// sav.md 10.3: a document's information portion is empty, a weapon's
/// state; script-api-inventory.md 7.5: ammunition holds a full box;
/// state-at-creation.md 4.14: a PDA without owner, the bolt's flags.
#[test]
fn the_items_state_at_creation() {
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
    let Object::Pda(p) = made("device_pda").object else {
        panic!("not a PDA")
    };
    assert_eq!(p.original_owner_id, NO_ID);
    assert!(p.specific_character.is_empty() && p.info_portion.is_empty());
    assert_eq!(made("bolt").object.object_block().state_flags, 0xFFFF_FFBA);
}

/// state-at-creation.md 6: `agr_bandit_respawn_1`'s worked example.
#[test]
fn a_scripted_stalker() {
    let r = made("bandit");
    let Object::Stalker(s) = &r.object else {
        panic!("not a stalker")
    };
    let t = &s.trader;
    assert_eq!(t.money, 5000);
    assert!(t.specific_character.is_empty() && t.character_name.is_empty());
    assert_eq!(t.trader_flags, 1);
    assert_eq!(t.character_profile.as_str(), "sim_bandit_novice");
    assert_eq!(
        (t.community, t.rank, t.reputation),
        (-1, -2_147_483_647, -2_147_483_647)
    );
    let c = &s.monster.creature;
    let o = &c.object;
    assert_eq!(o.distance, 0.0);
    assert_eq!(o.direct_control, 1);
    assert_eq!(o.state_flags, 0xFFFF_FFBF);
    assert_eq!(
        o.custom_data.as_str(),
        "; stalker_custom_data.ltx\r\n[game_info]\r\n"
    );
    assert_eq!((o.story_id, o.spawn_story_id), (-1, -1));
    assert_eq!(c.visual.model.as_str(), "actors\\hero\\stalker_novice");
    assert_eq!(c.visual.flags, 0);
    assert_eq!((c.team, c.squad, c.group, c.health), (0, 0, 0, 1.0));
    assert!(c.dynamic_out_restrictions.is_empty() && c.dynamic_in_restrictions.is_empty());
    assert_eq!((c.killer_id, c.death_time), (NO_ID, 0));
    let m = &s.monster;
    assert!(m.out_restrictions.is_empty() && m.in_restrictions.is_empty());
    assert_eq!(
        (m.smart_terrain_id, m.smart_terrain_task_reached),
        (NO_ID, 0)
    );
    // Five then four draws modulo 3.
    let mut g = Generator::new(7);
    let mut draws = |n| (0..n).map(|_| (g.next_k() % 3) as u8).collect::<Vec<_>>();
    assert_eq!(s.equipment_preferences, draws(5));
    assert_eq!(s.main_weapon_preferences, draws(4));
    let k = &s.skeleton;
    assert_eq!(
        (k.startup_animation.as_str(), k.flags, k.source_id),
        ("$editor", 0, NO_ID)
    );
    let u = &s.update;
    assert_eq!(u.creature.health, 1.0);
    assert_eq!((u.next_game_vertex, u.previous_game_vertex), (NO_ID, NO_ID));
    assert_eq!((u.distance_from_previous, u.distance_to_next), (0.0, 0.0));
    assert!(s.start_dialog.is_empty());
    let mut r = r;
    r.header.flags = FLAG_VERSION;
    let packet = r.write_spawn_packet().unwrap();
    assert_eq!(&packet.bytes[packet.scripted_additions..], [2, 0, 0]);
}

/// state-at-creation.md 4.1: a custom data file that doesn't exist.
#[test]
fn a_missing_custom_data_file() {
    let mut fake = Fake::new();
    let r = of_section(&system(), "engine_stalker", &mut fake)
        .unwrap()
        .unwrap();
    assert_eq!(fake.log, ["! cannot open config file missing.ltx"]);
    let Object::Stalker(s) = &r.object else {
        panic!("not a stalker")
    };
    assert_eq!(
        r.object.object_block().custom_data.as_str(),
        "\r\n[game_info]\r\n"
    );
    assert_eq!(s.script, None);
    assert_eq!(s.trader.character_profile.as_str(), "default");
    assert_eq!(s.trader.money, 0);
}

/// state-at-creation.md 4.8, 6: `dog_weak`.
#[test]
fn a_scripted_monster() {
    let mut r = made("dog_weak");
    let Object::Monster(m) = &r.object else {
        panic!("not a monster")
    };
    assert_eq!(m.state.special_object_id, NO_ID);
    let c = &m.state.monster.creature;
    assert!(c.object.custom_data.is_empty());
    assert_eq!(c.visual.model.as_str(), "monsters\\dog\\dog");
    r.header.flags = FLAG_VERSION;
    let packet = r.write_spawn_packet().unwrap();
    assert_eq!(&packet.bytes[packet.scripted_additions..], [2, 0]);
    let Object::Monster(m) = made("flesh").object else {
        panic!("not a monster")
    };
    assert_eq!(m.script, None);
}

/// state-at-creation.md 4.2, 4.5: a monster reads `visual` without a test,
/// as monster-likes read their keys: missing, the reader's fatal error.
#[test]
fn keys_read_without_a_test() {
    let e = of_section(&system(), "no_visual_dog", &mut Fake::new()).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    let system = ltx::parse(b"[s]\nclass = AI_STL\n").unwrap();
    let e = of_section(&system, "s", &mut Fake::new()).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
    let system = ltx::parse(b"[z]\nclass = Z_ZONE\n").unwrap();
    let e = of_section(&system, "z", &mut Fake::new()).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
}

/// state-at-creation.md 4.8: a monster group's monster part is the
/// monster section's, its section the one asked for.
#[test]
fn a_monster_group() {
    let r = made("dog_pack");
    assert_eq!(r.header.section.as_str(), "dog_pack");
    let Object::MonsterGroup(g) = &r.object else {
        panic!("not a monster group")
    };
    let c = &g.state.monster.creature;
    assert_eq!(c.visual.model.as_str(), "monsters\\dog\\dog");
    assert_eq!((g.flag, g.unestablished, g.update_flag), (1, 1, 1));
    assert!(g.member_ids.is_empty());
}

/// state-at-creation.md 4.10, 4.11, 2.1.
#[test]
fn a_trader_and_the_player() {
    let r = made("trader");
    let Object::Trader(t) = &r.object else {
        panic!("not a trader")
    };
    assert_eq!(t.trader.trader_flags, 0);
    assert_eq!(t.object.custom_data.as_str(), "\r\n[game_info]\r\n");
    let r = made("actor");
    let Object::Player(p) = &r.object else {
        panic!("not the player")
    };
    assert_eq!(p.holder_id, NO_ID);
    assert_eq!(p.trader.trader_flags, 0);
    assert_eq!(
        p.creature.object.custom_data.as_str(),
        "\r\n[game_info]\r\n"
    );
    let zero = CompressedVector {
        direction: 0,
        magnitude: 0.0,
    };
    assert_eq!((p.update.acceleration, p.update.velocity), (zero, zero));
    assert_eq!(p.update.radiation, 0.0);
    assert_eq!(p.update.physics, PlayerPhysics::None);
}

/// state-at-creation.md 2.1: a text that doesn't fit the buffer is
/// unestablished.
#[test]
fn custom_data_beyond_the_buffer() {
    let fits = 4096 - GAME_INFO.len() - 1;
    for (length, fit) in [(fits, true), (fits + 1, false)] {
        let mut fake = Fake::new();
        fake.files[0].1 = vec![b';'; length];
        let made = of_section(&system(), "bandit", &mut fake);
        match fit {
            true => assert!(made.is_ok()),
            false => assert_eq!(made.unwrap_err().kind(), io::ErrorKind::Unsupported),
        }
    }
}

/// state-at-creation.md 4.1, 4.12, 4.13, 5.
#[test]
fn zones_and_other_objects() {
    let Object::Zone(z) = made("zone").object else {
        panic!("not a zone")
    };
    assert_eq!(z.maximum_power, 0.5);
    assert_eq!(z.owner_id, 0xFFFF_FFFF);
    assert_eq!(z.object.state_flags, 0xFFFF_FF3E);
    let Object::Anomaly(a) = made("zone_mosquito_bald").object else {
        panic!("not an anomaly")
    };
    assert_eq!(a.anomaly.offline_interactive_radius, 30.0);
    assert_eq!(a.anomaly.artefact_spawn_count, 32);
    assert!(a.script.is_some());
    let Object::VisualAnomaly(v) = made("zone_fuzz").object else {
        panic!("not a visual anomaly")
    };
    assert_eq!(v.visual.model.as_str(), "physics\\anomaly\\fuzz");
    assert_eq!(v.idle_animation.as_str(), "$editor");
    assert_eq!(v.script, None);
    let Object::HangingLamp(l) = made("lamp").object else {
        panic!("not a lamp")
    };
    assert_eq!(l.spot_cone_angle, 2.094_395_2);
    assert_eq!((l.light_flags, l.health, l.glow_radius), (0x1C, 100.0, 0.7));
    let flags = |s| made(s).object.object_block().state_flags;
    assert_eq!(flags("helicopter"), 0xFFFF_FFB2);
    assert_eq!(flags("physic_object"), 0xFFFF_FF3A);
    assert_eq!(flags("group"), 0xFFFF_FF3F);
    assert_eq!(flags("crow"), 0xFFFF_FFBA);
    assert_eq!(flags("searchlight"), 0xFFFF_FFBA);
    assert_eq!(flags("inventory_box"), 0xFFFF_FFBF);
    assert_eq!(flags("climbable"), 0xFFFF_FFBF);
    let Object::PhysicsObject(p) = made("physic_object").object else {
        panic!("not a physics object")
    };
    assert_eq!((p.physics_type, p.mass), (3, 10.0));
    for (section, additions) in [
        ("smart_terrain", &[0, 0, 0][..]),
        ("respawn", &[0]),
        ("zone_mosquito_bald", &[0]),
        ("smart_zone", &[]),
    ] {
        let mut r = made(section);
        r.header.flags = FLAG_VERSION;
        let packet = r.write_spawn_packet().unwrap();
        assert_eq!(
            &packet.bytes[packet.scripted_additions..],
            additions,
            "{section}"
        );
    }
}

/// Every kind's record is one a save writes and reads back.
#[test]
fn every_kind_round_trips() {
    let system = system();
    let mut kinds = std::collections::BTreeSet::new();
    for section in system.sections() {
        let mut fake = Fake::new();
        let Ok(Some(mut r)) = of_section(&system, section.name(), &mut fake) else {
            continue;
        };
        kinds.insert(r.kind());
        place(&mut r, [1.0, 2.0, 3.0], 4, 5);
        r.header.flags = FLAG_VERSION;
        let (spawn, update) = r.write().unwrap();
        let read = ObjectRecord::parse(&spawn, &update, r.class_id.as_str(), true).unwrap();
        assert_eq!(read, r, "{}", section.name());
    }
    // Every kind but the torch, outfit, knife and two weapon kinds.
    assert_eq!(kinds.len(), 34 - 5);
}

/// K 7.1 step 2's place, a creature's update position with it.
#[test]
fn placed() {
    let mut r = made("bandit");
    place(&mut r, [1.0, 2.0, 3.0], 4, 5);
    assert_eq!(r.header.position, [1.0, 2.0, 3.0]);
    let block = r.object.object_block();
    assert_eq!((block.game_graph_vertex, block.level_graph_node), (5, 4));
    let Object::Stalker(s) = &r.object else {
        panic!("not a stalker")
    };
    assert_eq!(s.update.creature.position, [1.0, 2.0, 3.0]);
    assert_eq!(s.update.next_game_vertex, NO_ID);
}

/// Without the game's files, a section naming custom data fails; one
/// without makes its object.
#[test]
fn unavailable_surroundings() {
    let mut lines = |_: &str| {};
    let mut unavailable = Unavailable(&mut lines);
    let e = of_section(&system(), "bandit", &mut unavailable).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::Other);
    assert!(of_section(&system(), "flesh", &mut unavailable).is_ok());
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
            r.header.flags = FLAG_VERSION;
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
    let system = system();
    assert!(
        of_section(&system, "no_kind", &mut Fake::new())
            .unwrap()
            .is_none()
    );
    for section in ["no_class", "missing"] {
        let e = of_section(&system, section, &mut Fake::new()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{section}");
    }
}
