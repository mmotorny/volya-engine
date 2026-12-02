// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The server objects script API K's `create` makes
//! (docs/behavior/script-api-simulation-registry-and-game-graph.md 7.1,
//! 7.2, cited as K): the server object of a configuration section (spec C,
//! docs/behavior/script-api-class-ids-and-the-object-factory.md 6.1) and
//! the object of a spawn file record (K 7.2 step 1), as records the
//! simulation registers once `create` has given them their id and place.
//!
//! A section's record is the state docs/behavior/state-at-creation.md
//! (cited as S) gives an object made from a section: its construction
//! and initialisation (S 2.1) and the creation's fields (S 2.2, 3), by
//! kind (S 4, 5); an item's is the one docs/formats/sav.md 10.3 and
//! docs/behavior/player-state.md 3.1 give (S 4.14). The fields S marks
//! **not set** are 0 (S 9: a writer may write 0 for them, believed
//! harmless). What the creation's later steps change (S 7) is theirs.

use std::io;
use std::ops::ControlFlow;

use volya_engine_formats::cp1251;
use volya_engine_formats::object::{self as record, *};
use volya_engine_formats::spawn;

use super::class_of;
use crate::character::inventory::{self, InventoryItem, ItemConfig, NO_ID, Owner};
use crate::config::{Config, value};

/// What a construction reads besides the system configuration.
pub trait Surroundings {
    /// The bytes of file `name` of the game's configuration folder, the
    /// folder of `config\system.ltx` (S 4.1); `None` when it does not
    /// exist.
    fn config_file(&mut self, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// The shared generator's next draw (original-determinism.md 2.2).
    fn draw(&mut self) -> io::Result<u32>;
    /// A line of the game's log.
    fn log(&mut self, line: &str);
}

/// Surroundings without the game's files or generator: a construction
/// that needs them fails ([`io::ErrorKind::Other`]); log lines go to the
/// function.
pub struct Unavailable<'a>(pub &'a mut dyn FnMut(&str));

impl Surroundings for Unavailable<'_> {
    fn config_file(&mut self, name: &str) -> io::Result<Option<Vec<u8>>> {
        Err(io::Error::other(format!(
            "custom data file {name}: the game's files are unavailable"
        )))
    }

    fn draw(&mut self) -> io::Result<u32> {
        Err(io::Error::other("the shared generator is unavailable"))
    }

    fn log(&mut self, line: &str) {
        (self.0)(line)
    }
}

fn unsupported(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message)
}

/// State flags after construction (S 4.1): every bit but 0x40.
pub const STATE_FLAGS: u32 = 0xFFFF_FFBF;
/// Of the crow, phantom, bolt, vehicle, skeleton object, hanging lamp,
/// breakable and searchlight: 0x01 and 0x04 also clear.
const STATE_FLAGS_SWITCHING: u32 = 0xFFFF_FFBA;
/// Of the helicopter: 0x01, 0x04 and 0x08 also clear.
const STATE_FLAGS_HELICOPTER: u32 = 0xFFFF_FFB2;
/// Of the physics object: 0x01, 0x04 and 0x80 also clear.
const STATE_FLAGS_PHYSICS: u32 = 0xFFFF_FF3A;
/// Of zones and restrictors: 0x01 and 0x80 also clear, 0x1000 set.
const STATE_FLAGS_ZONE: u32 = 0xFFFF_FF3E;
/// Of the online/offline group: 0x80 also clear (its initialisation).
const STATE_FLAGS_GROUP: u32 = 0xFFFF_FF3F;
/// No level vertex (S 4.1).
const NO_LEVEL_VERTEX: u32 = 0xFFFF_FFFF;
/// The startup animation the construction gives an object's visual part
/// (S 4.2).
pub const STARTUP_ANIMATION: &str = "$editor";
/// What the initialisation appends to a trader's, stalker's or player's
/// custom data (S 2.1).
pub const GAME_INFO: &str = "\r\n[game_info]\r\n";
/// The initialisation's buffer for that text (S 2.1).
const GAME_INFO_BUFFER: usize = 4096;
/// Rank and reputation of the Trader-like block (S 4.6).
const NO_RANK: i32 = -2_147_483_647;
/// The counts of a stalker's equipment and main-weapon preferences, and
/// the number each draw is taken modulo (S 4.7).
const EQUIPMENT_PREFERENCES: usize = 5;
const MAIN_WEAPON_PREFERENCES: usize = 4;
const PREFERENCE_VALUES: u32 = 3;
/// A scripted character's job-online mode at construction (S 5).
const JOB_ONLINE_AT_CONSTRUCTION: u8 = 2;

/// The state flags of class id `class_id` after construction (S 4.1).
fn state_flags(class_id: &ClassId) -> u32 {
    match class_id.kind() {
        Kind::CrowOrPhantom
        | Kind::Vehicle
        | Kind::SkeletonObject
        | Kind::HangingLamp
        | Kind::Breakable => STATE_FLAGS_SWITCHING,
        Kind::Item if class_id.as_str() == "II_BOLT" => STATE_FLAGS_SWITCHING,
        Kind::PlainVisual if class_id.as_str() == "O_SEARCH" => STATE_FLAGS_SWITCHING,
        Kind::Helicopter => STATE_FLAGS_HELICOPTER,
        Kind::PhysicsObject => STATE_FLAGS_PHYSICS,
        Kind::Zone
        | Kind::Anomaly
        | Kind::VisualAnomaly
        | Kind::TorridZone
        | Kind::LevelChanger
        | Kind::Restrictor
        | Kind::SmartZone
        | Kind::TeamBase => STATE_FLAGS_ZONE,
        Kind::OnOffGroup => STATE_FLAGS_GROUP,
        _ => STATE_FLAGS,
    }
}

fn is_item(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Item
            | Kind::Torch
            | Kind::Pda
            | Kind::Document
            | Kind::Outfit
            | Kind::Ammunition
            | Kind::Knife
            | Kind::MagazineWeapon
            | Kind::WeaponWithGrenadeLauncher
            | Kind::Shotgun
    )
}

/// The server object of configuration section `section` (spec C 6.1: its
/// `class` key's entry), as a record without id, parent or place (K 7.1
/// steps 2, 3 set them; [`place`]); `None` when its class is no
/// simulation kind (K 7.1 step 1: "Cannot find item with section"). A
/// missing section or `class` key is the configuration reader's fatal
/// error (ltx-config.md 11), as is a missing key the construction reads
/// without a test (S, conventions). What S leaves unestablished is
/// [`io::ErrorKind::Unsupported`].
pub fn of_section(
    system: &Config,
    section: &str,
    surroundings: &mut dyn Surroundings,
) -> io::Result<Option<ObjectRecord>> {
    let class = system.read(section, "class")?;
    let Ok(class_id) = ClassId::new(class.trim()) else {
        return Ok(None);
    };
    // S 4.8: a monster group's monster part is constructed for its
    // `monster_section`, the section itself without the key.
    let constructed = match class_id.kind() {
        Kind::MonsterGroup => system
            .get(section, "monster_section")
            .map_or(section, |v| value::unquote(v.unwrap_or(""))),
        _ => section,
    };
    let mut record = if is_item(class_id.kind()) {
        item(system, section)?
    } else {
        let mut c = Construction {
            system,
            section: constructed,
            class_id: &class_id,
            surroundings: &mut *surroundings,
        };
        let object = c.object()?;
        ObjectRecord {
            header: header(section),
            class_id: class_id.clone(),
            single_player: true,
            object,
        }
    };
    // S 4.1: every kind's custom data, then the initialisation's (S 2.1).
    let mut custom_data = custom_data(system, constructed, surroundings)?;
    if matches!(class_id.kind(), Kind::Trader | Kind::Stalker | Kind::Player) {
        custom_data = with_game_info(section, custom_data)?;
    }
    let block = record.object.object_block_mut();
    block.custom_data = custom_data.as_str().into();
    block.state_flags = state_flags(&class_id);
    block.game_graph_vertex = NO_ID;
    block.level_graph_node = NO_LEVEL_VERTEX;
    Ok(Some(record))
}

/// An item section's record (S 4.14: sav.md 10.3, player-state.md 3.1),
/// a PDA's without owner, specific character or information portion (S
/// 4.14).
fn item(system: &Config, section: &str) -> io::Result<ObjectRecord> {
    let config = ItemConfig::read(system, section)?;
    // sav.md 10.3: the item's record at creation, that of player-state.md
    // 3.1 with no supply line (no addons) and no owner yet; spawn flags 0
    // (a save adds its own, sav.md 7.2).
    let nowhere = Owner {
        id: NO_ID,
        position: [0.0; 3],
        game_graph_vertex: NO_ID,
        level_graph_node: NO_LEVEL_VERTEX,
    };
    let mut record = InventoryItem::create(config, NO_ID, None, NO_ID, "").record(&nowhere)?;
    record.header.flags = 0;
    Ok(record)
}

/// The spawn packet of an object created by section `section` before K
/// 7.1 steps 2, 3 (S 3): no id, parent or place yet, spawn flags 0, the
/// script version every record writer writes (S 3).
fn header(section: &str) -> SpawnHeader {
    SpawnHeader {
        section: section.into(),
        name: section.into(),
        game_type: 1,
        after_game_type: 255,
        position: [0.0; 3],
        angles: [0.0; 3],
        respawn_time: 0,
        id: NO_ID,
        parent_id: NO_ID,
        phantom_id: NO_ID,
        flags: 0,
        version: record::VERSION,
        script_version: record::SCRIPT_VERSION,
        client_data: Vec::new(),
        spawn_id: NO_ID,
    }
}

/// The custom data the construction for `section` reads (S 4.1): the
/// whole text of the file its `custom_data` names, else empty; a missing
/// file gives a log line (believed: with the name) and empty custom data.
fn custom_data(
    system: &Config,
    section: &str,
    surroundings: &mut dyn Surroundings,
) -> io::Result<String> {
    let Some(name) = system.get(section, "custom_data") else {
        return Ok(String::new());
    };
    let name = value::unquote(name.unwrap_or(""));
    Ok(match surroundings.config_file(name)? {
        Some(bytes) => cp1251::decode(&bytes),
        None => {
            surroundings.log(&format!("! cannot open config file {name}"));
            String::new()
        }
    })
}

/// A trader's, stalker's or player's custom data after the
/// initialisation (S 2.1). A text that does not fit the initialisation's
/// buffer is unestablished.
fn with_game_info(section: &str, custom_data: String) -> io::Result<String> {
    let length = cp1251::encode(&custom_data).map_or(custom_data.len(), |b| b.len());
    // The text with its terminating zero (believed) within the buffer.
    if length + GAME_INFO.len() + 1 > GAME_INFO_BUFFER {
        return Err(unsupported(format!(
            "[{section}]: custom data of {length} bytes and [game_info] exceed the \
             initialisation's buffer (TODO(#1700))"
        )));
    }
    Ok(custom_data + GAME_INFO)
}

/// Places a record [`of_section`] made (K 7.1 step 2): its position, a
/// creature's update position with it (S 4.4: the spawn packet's), its
/// level vertex and game vertex. The Monster-like update's game vertices
/// stay those of the construction (S 4.5).
pub fn place(record: &mut ObjectRecord, position: [f32; 3], level_vertex: u32, game_vertex: u16) {
    record.header.position = position;
    if let Some(u) = record.object.creature_update_mut() {
        u.position = position;
    }
    let block = record.object.object_block_mut();
    block.game_graph_vertex = game_vertex;
    block.level_graph_node = level_vertex;
}

/// The construction of a section's object of a kind other than an item.
/// Its Object blocks' custom data, state flags and vertices are
/// [`of_section`]'s.
struct Construction<'a> {
    system: &'a Config,
    /// The section it reads (S 4.8: a monster group's `monster_section`).
    section: &'a str,
    class_id: &'a ClassId,
    surroundings: &'a mut dyn Surroundings,
}

impl Construction<'_> {
    fn get(&self, key: &str) -> Option<&str> {
        (self.system.get(self.section, key)).map(|v| value::unquote(v.unwrap_or("")))
    }

    /// Reads `key` without a test (S, conventions): a missing key is fatal.
    fn read(&self, key: &str) -> io::Result<&str> {
        self.system.read(self.section, key)
    }

    /// The Object block (S 4.1).
    fn object_block() -> ObjectBlock {
        ObjectBlock {
            game_graph_vertex: NO_ID,
            distance: 0.0,
            direct_control: 1,
            level_graph_node: NO_LEVEL_VERTEX,
            state_flags: STATE_FLAGS,
            custom_data: Text::default(),
            story_id: -1,
            spawn_story_id: -1,
        }
    }

    /// The Visual block (S 4.2): a monster reads `visual` without a test.
    fn visual(&self) -> io::Result<Visual> {
        let visual = match self.class_id.kind() {
            Kind::Monster | Kind::MonsterGroup => Some(value::unquote(self.read("visual")?)),
            _ => self.get("visual"),
        };
        Ok(Visual {
            model: visual
                .map(inventory::model)
                .unwrap_or_default()
                .as_str()
                .into(),
            flags: 0,
        })
    }

    /// The Skeleton block (S 4.3).
    fn skeleton() -> Skeleton {
        Skeleton {
            startup_animation: STARTUP_ANIMATION.into(),
            flags: 0,
            source_id: NO_ID,
            bone_state: None,
        }
    }

    /// The Creature block (S 4.4).
    fn creature(&self) -> io::Result<Creature> {
        self.read("ef_creature_type")?;
        Ok(Creature {
            object: Self::object_block(),
            visual: self.visual()?,
            team: 0,
            squad: 0,
            group: 0,
            health: 1.0,
            dynamic_out_restrictions: Vec::new(),
            dynamic_in_restrictions: Vec::new(),
            killer_id: NO_ID,
            death_time: 0,
        })
    }

    /// The Creature update (S 4.4): the position [`place`]'s, the
    /// timestamp and flags byte not set.
    fn creature_update() -> CreatureUpdate {
        CreatureUpdate {
            health: 1.0,
            timestamp: 0,
            flags: 0,
            position: [0.0; 3],
            model_yaw: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            team: 0,
            squad: 0,
            group: 0,
        }
    }

    /// The Monster-like block (S 4.5), with the keys its construction reads
    /// without a test.
    fn monster_like(&self) -> io::Result<MonsterLike> {
        let creature = self.creature()?;
        for key in ["MaxHealthValue", "eye_range", "going_speed", "terrain"] {
            self.read(key)?;
        }
        (self.system).read("monsters_common", "stay_after_death_time_interval")?;
        Ok(MonsterLike {
            creature,
            out_restrictions: Text::default(),
            in_restrictions: Text::default(),
            smart_terrain_id: NO_ID,
            smart_terrain_task_reached: 0,
        })
    }

    /// The Monster-like update (S 4.5).
    fn monster_like_update() -> MonsterLikeUpdate {
        MonsterLikeUpdate {
            creature: Self::creature_update(),
            next_game_vertex: NO_ID,
            previous_game_vertex: NO_ID,
            distance_from_previous: 0.0,
            distance_to_next: 0.0,
        }
    }

    /// The Trader-like block (S 4.6) with `trader_flags`.
    fn trader_like(&self, trader_flags: u32) -> io::Result<TraderLike> {
        self.read("max_item_mass")?;
        Ok(TraderLike {
            money: self.get("money").map_or(0, |v| value::int(v) as u32),
            specific_character: Text::default(),
            trader_flags,
            character_profile: self.get("character_profile").unwrap_or("default").into(),
            community: -1,
            rank: NO_RANK,
            reputation: NO_RANK,
            character_name: Text::default(),
        })
    }

    /// A monster's state (S 4.8): Monster-like, Skeleton, special object
    /// id 0xFFFF.
    fn monster_state(&self) -> io::Result<MonsterState> {
        Ok(MonsterState {
            monster: self.monster_like()?,
            skeleton: Self::skeleton(),
            special_object_id: NO_ID,
        })
    }

    /// A scripted character's additions at construction (S 5): job-online
    /// mode 2, not in a smart terrain, a stalker's death items not
    /// dropped; `None` for an engine class id.
    fn character_script(&self, stalker: bool) -> Option<CharacterScript> {
        let id = self.class_id.as_str();
        let scripted = if stalker {
            id == "AI_STL_S"
        } else {
            id.starts_with("SM_")
        };
        scripted.then(|| CharacterScript {
            job_online: Some(JobOnline {
                mode: JOB_ONLINE_AT_CONSTRUCTION,
                condition_list: None,
            }),
            was_in_smart_terrain: Some(false),
            death_items_dropped: stalker.then_some(false),
        })
    }

    /// A scripted anomaly's addition (S 5): no last artefact spawn; in
    /// single-player games, which the records [`of_section`] makes are.
    fn artefact_spawn_script(&self) -> Option<ArtefactSpawnScript> {
        (self.class_id.as_str().starts_with("ZS_")).then_some(ArtefactSpawnScript {
            has_last_spawn: 0,
            last_spawn: None,
        })
    }

    /// `count` preferences, each a draw modulo 3 (S 4.7).
    fn preferences(&mut self, count: usize) -> io::Result<Vec<u8>> {
        (0..count)
            .map(|_| Ok((self.surroundings.draw()? % PREFERENCE_VALUES) as u8))
            .collect()
    }

    /// Object, Shape (none), restrictor type 0 (S 4.12).
    fn restrictor() -> Restrictor {
        Restrictor {
            object: Self::object_block(),
            shapes: Vec::new(),
            restrictor_type: 0,
        }
    }

    /// The Zone fields (S 4.12).
    fn zone(&self) -> io::Result<Zone> {
        Ok(Zone {
            object: Self::object_block(),
            shapes: Vec::new(),
            restrictor_type: 0,
            maximum_power: value::float(self.read("min_start_power")?),
            owner_id: u32::MAX,
            enabled_time: 0,
            disabled_time: 0,
            start_time_shift: 0,
        })
    }

    /// The Anomaly fields (S 4.12); the artefact position offset not set.
    fn anomaly(&self) -> io::Result<Anomaly> {
        Ok(Anomaly {
            zone: self.zone()?,
            offline_interactive_radius: 30.0,
            artefact_spawn_count: 32,
            artefact_position_offset: 0,
        })
    }

    /// The object of a kind other than an item (S 4.7–4.13, 5).
    fn object(&mut self) -> io::Result<Object> {
        Ok(match self.class_id.kind() {
            Kind::Stalker => {
                let trader = self.trader_like(1)?;
                let monster = self.monster_like()?;
                // Drawn when the initialisation makes the brain (S 4.7).
                let equipment_preferences = self.preferences(EQUIPMENT_PREFERENCES)?;
                let main_weapon_preferences = self.preferences(MAIN_WEAPON_PREFERENCES)?;
                Object::Stalker(Box::new(Stalker {
                    trader,
                    monster,
                    equipment_preferences,
                    main_weapon_preferences,
                    skeleton: Self::skeleton(),
                    script: self.character_script(true),
                    update: Self::monster_like_update(),
                    start_dialog: Text::default(),
                }))
            }
            Kind::Monster => Object::Monster(Box::new(Monster {
                state: self.monster_state()?,
                script: self.character_script(false),
                update: Self::monster_like_update(),
            })),
            Kind::MonsterGroup => Object::MonsterGroup(Box::new(MonsterGroup {
                state: self.monster_state()?,
                flag: 1,
                unestablished: 1,
                member_ids: Vec::new(),
                update: Self::monster_like_update(),
                update_flag: 1,
            })),
            Kind::CrowOrPhantom => Object::CrowOrPhantom(Box::new(CrowOrPhantom {
                creature: self.creature()?,
                update: Self::creature_update(),
            })),
            Kind::Trader => Object::Trader(Box::new(Trader {
                object: Self::object_block(),
                visual: self.visual()?,
                trader: self.trader_like(0)?,
            })),
            Kind::Player => {
                let creature = self.creature()?;
                let trader = self.trader_like(0)?;
                // Zero vectors written as direction 0x0000 and length 0
                // (S 4.11); the movement state and active weapon not set.
                let zero = CompressedVector {
                    direction: 0,
                    magnitude: 0.0,
                };
                Object::Player(Box::new(Player {
                    creature,
                    trader,
                    skeleton: Self::skeleton(),
                    holder_id: NO_ID,
                    update: PlayerUpdate {
                        creature: Self::creature_update(),
                        movement_state: 0,
                        acceleration: zero,
                        velocity: zero,
                        radiation: 0.0,
                        active_weapon: 0,
                        physics: PlayerPhysics::None,
                    },
                }))
            }
            Kind::Restrictor => Object::Restrictor(Self::restrictor()),
            Kind::SmartZone => Object::SmartZone(SmartZone {
                restrictor: Self::restrictor(),
                script: match self.class_id.as_str() {
                    "SMRTTRRN" => SmartZoneScript::SmartTerrain(SmartTerrain {
                        duration_end: None,
                        idle_end: None,
                        working: None,
                    }),
                    "RE_SPAWN" => SmartZoneScript::Respawn(Vec::new()),
                    _ => SmartZoneScript::None,
                },
            }),
            Kind::Zone => Object::Zone(self.zone()?),
            Kind::Anomaly => Object::Anomaly(AnomalyObject {
                anomaly: self.anomaly()?,
                script: self.artefact_spawn_script(),
            }),
            Kind::VisualAnomaly => Object::VisualAnomaly(Box::new(VisualAnomaly {
                anomaly: self.anomaly()?,
                visual: self.visual()?,
                idle_animation: STARTUP_ANIMATION.into(),
                attack_animation: Text::default(),
                script: self.artefact_spawn_script(),
            })),
            Kind::TorridZone => Object::TorridZone(TorridZone {
                zone: self.zone()?,
                motion: Text::default(),
            }),
            Kind::LevelChanger => Object::LevelChanger(LevelChanger {
                object: Self::object_block(),
                shapes: Vec::new(),
                restrictor_type: 0,
                destination_game_vertex: NO_ID,
                destination_level_node: NO_LEVEL_VERTEX,
                destination_position: [0.0; 3],
                destination_direction: [0.0; 3],
                destination_level: Text::default(),
                destination_graph_point: Text::default(),
                silent: false,
            }),
            Kind::TeamBase => Object::TeamBase(TeamBase {
                restrictor: Self::restrictor(),
                team: 0,
            }),
            Kind::Climbable => Object::Climbable(Climbable {
                object: Self::object_block(),
                shapes: Vec::new(),
            }),
            Kind::PhysicsObject => Object::PhysicsObject(PhysicsObject {
                object: Self::object_block(),
                visual: self.visual()?,
                skeleton: Self::skeleton(),
                physics_type: 3,
                mass: 10.0,
                fixed_bones: Text::default(),
            }),
            Kind::HangingLamp => Object::HangingLamp(Box::new(HangingLamp {
                object: Self::object_block(),
                visual: self.visual()?,
                skeleton: Self::skeleton(),
                colour: 0xFFFF_FFFF,
                brightness: 1.0,
                colour_animator: Text::default(),
                range: 10.0,
                light_flags: 0x1C,
                startup_animation: STARTUP_ANIMATION.into(),
                fixed_bones: Text::default(),
                health: 100.0,
                virtual_size: 0.1,
                ambient_radius: 10.0,
                ambient_power: 0.1,
                ambient_texture: Text::default(),
                light_texture: Text::default(),
                light_bone: Text::default(),
                spot_cone_angle: (2.0 * std::f64::consts::PI / 3.0) as f32,
                glow_texture: Text::default(),
                glow_radius: 0.7,
                ambient_light_bone: Text::default(),
            })),
            Kind::Vehicle => Object::Vehicle(Box::new(Vehicle {
                object: Self::object_block(),
                visual: self.visual()?,
                skeleton: Self::skeleton(),
                health: 1.0,
            })),
            Kind::Helicopter => Object::Helicopter(Box::new(Helicopter {
                object: Self::object_block(),
                visual: self.visual()?,
                motion: Text::default(),
                skeleton: Self::skeleton(),
                startup_animation: STARTUP_ANIMATION.into(),
                engine_sound: Text::default(),
            })),
            Kind::Breakable => Object::Breakable(Breakable {
                object: Self::object_block(),
                visual: self.visual()?,
                health: 1.0,
            }),
            Kind::SkeletonObject => Object::SkeletonObject(SkeletonObject {
                object: Self::object_block(),
                visual: self.visual()?,
                skeleton: Self::skeleton(),
            }),
            Kind::PlainVisual => Object::PlainVisual(PlainVisual {
                object: Self::object_block(),
                visual: self.visual()?,
            }),
            // The update's working flag and aim direction not set (S 4.13).
            Kind::StationaryGun => Object::StationaryGun(StationaryGun {
                object: Self::object_block(),
                visual: self.visual()?,
                working: false,
                aim_direction: [0.0; 3],
            }),
            Kind::OnOffGroup => Object::OnOffGroup(OnOffGroup {
                object: Self::object_block(),
                member_ids: Vec::new(),
            }),
            kind => {
                return Err(io::Error::other(format!(
                    "a {} is made as an item",
                    kind.name()
                )));
            }
        })
    }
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
mod tests;
