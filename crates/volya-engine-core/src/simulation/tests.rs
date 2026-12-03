// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The offline simulation on a small synthetic world: two levels, a 7 m
//! grid of level vertices on the first, and a handful of objects.

use super::*;
use volya_engine_formats::cross_table::CrossTable;
use volya_engine_formats::game_graph::{GameGraph, GraphEdge, GraphLevel, GraphVertex};
use volya_engine_formats::level_ai::{LevelAi, LevelAiHeader};
use volya_engine_formats::object::{
    ClassId, Creature, CreatureUpdate, Item, ItemUpdate, Monster, MonsterLike, MonsterLikeUpdate,
    MonsterState, Object, ObjectBlock, PlainItem, PlainVisual, Restrictor, Skeleton, SmartTerrain,
    SmartZone, SmartZoneScript, SpawnHeader, Visual,
};
use volya_engine_formats::patrol_path::{PathPoint, PatrolPath};

const SYSTEM: &str = "\
    [flesh]\nclass = AI_FLESH\ngoing_speed = 2\ncurrent_level_going_speed = 1\n\
    smart_terrain_choose_interval = 00:15:00\nterrain = 255,255,255,255\n\
    [box]\nclass = O_INVBOX\n[stalker]\nclass = AI_STL\ngoing_speed = 2\ncurrent_level_going_speed = 1\n\
    smart_terrain_choose_interval = 00:15:00\nterrain = 255,255,255,255\n[smart]\nclass = SMRTTRRN\n[bread]\nclass = II_FOOD\n";

const START: u64 = 63_471_533_400_000;
const SECOND: u64 = 1000;
const LEVEL_ID: [u8; 16] = [1; 16];
const GRAPH_ID: [u8; 16] = [9; 16];

fn system() -> Config {
    ltx::parse(SYSTEM.as_bytes()).unwrap()
}

fn vertex(level_id: u8, at: [f32; 3], level_vertex: u32, types: [u8; 4]) -> GraphVertex {
    let offset = if level_id == 1 { 0.0 } else { 1000.0 };
    GraphVertex {
        level_point: at,
        global_point: [at[0] + offset, at[1], at[2]],
        level_id,
        level_vertex,
        types,
        first_edge: 0,
        edge_count: 0,
        first_point: 0,
        point_count: 0,
    }
}

/// A graph of `vertices` with `edges` as (from, to, distance), each
/// vertex's edges in the order given.
fn graph(mut vertices: Vec<GraphVertex>, edges: &[(u16, u16, f32)]) -> GameGraph {
    let mut list = Vec::new();
    for (i, v) in vertices.iter_mut().enumerate() {
        v.first_edge = list.len() as u32;
        for &(_, to, d) in edges.iter().filter(|e| usize::from(e.0) == i) {
            list.push(GraphEdge {
                target: to,
                distance: d,
            });
        }
        v.edge_count = (list.len() as u32 - v.first_edge) as u8;
    }
    let level = |name: &str, id| GraphLevel {
        name: name.into(),
        offset: [0.0; 3],
        id,
        section: format!("level{id:02}"),
        identifier: if id == 1 { LEVEL_ID } else { [2; 16] },
    };
    GameGraph {
        version: 8,
        identifier: GRAPH_ID,
        levels: vec![level("one", 1), level("two", 2)],
        vertices,
        edges: list,
        point_count: 0,
        points_start: 0,
        trailing: Vec::new(),
    }
}

/// Level one: vertices 0 (0, 0, 0), 1 (7, 0, 0), 2 (0, 0, 7), 3 (7, 0, 7)
/// at the grid's corners; level two: vertices 4 and 5. Edges 0 → 1 → 3
/// (7 m each), 0 → 2 → 3 (8 m each), 3 → 0, 4 → 5 (100 m).
fn world() -> GameGraph {
    graph(
        vec![
            vertex(1, [0.0; 3], 0, [1, 0, 0, 0]),
            vertex(1, [7.0, 0.0, 0.0], 110, [1, 0, 0, 0]),
            vertex(1, [0.0, 0.0, 7.0], 10, [1, 0, 0, 0]),
            vertex(1, [7.0, 0.0, 7.0], 120, [1, 0, 0, 0]),
            vertex(2, [0.0; 3], 0, [1, 0, 0, 0]),
            vertex(2, [100.0, 0.0, 0.0], 1, [1, 0, 0, 0]),
        ],
        &[
            (0, 1, 7.0),
            (0, 2, 8.0),
            (1, 3, 7.0),
            (2, 3, 8.0),
            (3, 0, 9.9),
            (4, 5, 100.0),
        ],
    )
}

/// Level one's 11 × 11 level vertices (k = column · 11 + row) and their
/// cells: the nearest corner vertex, the distance in whole cells.
fn navigation(g: &GameGraph) -> Navigation {
    let header = LevelAiHeader {
        vertex_count: 121,
        cell_size: 0.7,
        height_range: 10.0,
        box_min: [0.0; 3],
        box_max: [7.0, 10.0, 7.0],
        identifier: LEVEL_ID,
    };
    let vertices: Vec<(u32, u16)> = (0..121).map(|p| (p, 0)).collect();
    let ai = LevelAi::new(header, &vertices);
    let cells: Vec<(u16, f32)> = (0..121u32)
        .map(|k| {
            let (c, r) = (k / 11, k % 11);
            let (vx, dx) = if c <= 5 { (0, c) } else { (1, 10 - c) };
            let (vz, dz) = if r <= 5 { (0, r) } else { (1, 10 - r) };
            ((vx + 2 * vz) as u16, dx.max(dz) as f32 * 0.7)
        })
        .collect();
    let cross = CrossTable::new(4, LEVEL_ID, GRAPH_ID, &cells);
    Navigation::new(g, 1, ai, cross).unwrap()
}

fn block(gv: u16, lv: u32, distance: f32, flags: u32) -> ObjectBlock {
    ObjectBlock {
        game_graph_vertex: gv,
        distance,
        direct_control: 1,
        level_graph_node: lv,
        state_flags: flags,
        custom_data: String::new().into(),
        story_id: -1,
        spawn_story_id: -1,
    }
}

fn header(id: u16, section: &str, position: [f32; 3]) -> SpawnHeader {
    SpawnHeader {
        section: section.into(),
        name: format!("{section}{id}").into(),
        game_type: 0,
        after_game_type: 0,
        position,
        angles: [0.0; 3],
        respawn_time: 0,
        id,
        parent_id: NO_ID,
        phantom_id: NO_ID,
        flags: 0x21,
        version: 118,
        script_version: 7,
        client_data: vec![1, 2, 3],
        spawn_id: id,
    }
}

fn creature(object: ObjectBlock, health: f32) -> Creature {
    Creature {
        object,
        visual: Visual {
            model: String::new().into(),
            flags: 0,
        },
        team: 0,
        squad: 0,
        group: 0,
        health,
        dynamic_out_restrictions: Vec::new(),
        dynamic_in_restrictions: Vec::new(),
        killer_id: NO_ID,
        death_time: 0,
    }
}

fn skeleton() -> Skeleton {
    Skeleton {
        startup_animation: String::new().into(),
        flags: 0,
        source_id: NO_ID,
        bone_state: None,
    }
}

/// The actor (from the player-state tests' shape) at `position`.
fn actor(position: [f32; 3], gv: u16, lv: u32) -> ObjectRecord {
    let mut r = crate::character::tests::record();
    r.header.id = ACTOR_ID;
    r.header.position = position;
    let b = r.object.object_block_mut();
    *b = block(gv, lv, 0.0, 0xFFFF_FFFF);
    r
}

/// A flesh (`AI_FLESH`, no scripted additions) at vertex `gv`.
fn flesh(id: u16, gv: u16, lv: u32, position: [f32; 3]) -> ObjectRecord {
    let update = CreatureUpdate {
        health: 1.0,
        timestamp: 0,
        flags: 0,
        position,
        model_yaw: 0.0,
        yaw: 0.0,
        pitch: 0.0,
        roll: 0.0,
        team: 0,
        squad: 0,
        group: 0,
    };
    ObjectRecord {
        header: header(id, "flesh", position),
        class_id: ClassId::new("AI_FLESH").unwrap(),
        single_player: true,
        object: Object::Monster(Box::new(Monster {
            state: MonsterState {
                monster: MonsterLike {
                    creature: creature(block(gv, lv, 0.0, 0xFFFF_FFBF), 1.0),
                    out_restrictions: String::new().into(),
                    in_restrictions: String::new().into(),
                    smart_terrain_id: NO_ID,
                    smart_terrain_task_reached: 0,
                },
                skeleton: skeleton(),
                special_object_id: NO_ID,
            },
            script: None,
            update: MonsterLikeUpdate {
                creature: update,
                next_game_vertex: NO_ID,
                previous_game_vertex: NO_ID,
                distance_from_previous: 0.0,
                distance_to_next: 0.0,
            },
        })),
    }
}

/// An inventory box switching by distance (state flags 0x07).
fn inventory_box(id: u16, gv: u16, lv: u32, position: [f32; 3]) -> ObjectRecord {
    ObjectRecord {
        header: header(id, "box", position),
        class_id: ClassId::new("O_INVBOX").unwrap(),
        single_player: true,
        object: Object::PlainVisual(PlainVisual {
            object: block(gv, lv, 0.0, 0x07),
            visual: Visual {
                model: "box".into(),
                flags: 0,
            },
        }),
    }
}

fn bread(id: u16, parent: u16) -> ObjectRecord {
    let mut h = header(id, "bread", [0.0; 3]);
    h.parent_id = parent;
    ObjectRecord {
        header: h,
        class_id: ClassId::new("II_FOOD").unwrap(),
        single_player: true,
        object: Object::Item(PlainItem {
            item: Item {
                object: block(0, 0, 0.0, 0x07),
                visual: Visual {
                    model: String::new().into(),
                    flags: 0,
                },
                condition: 1.0,
            },
            update: ItemUpdate {
                flags: 0,
                physics: None,
            },
        }),
    }
}

fn smart_terrain(id: u16) -> ObjectRecord {
    ObjectRecord {
        header: header(id, "smart", [3.5, 0.0, 3.5]),
        class_id: ClassId::new("SMRTTRRN").unwrap(),
        single_player: true,
        object: Object::SmartZone(SmartZone {
            restrictor: Restrictor {
                object: block(0, 60, 3.5, 0x03),
                shapes: Vec::new(),
                restrictor_type: 0,
            },
            script: SmartZoneScript::SmartTerrain(SmartTerrain {
                duration_end: None,
                idle_end: None,
                working: None,
            }),
        }),
    }
}

fn config(online: f32, offline: f32) -> AlifeConfig {
    AlifeConfig {
        distances: SwitchDistances {
            online,
            offline,
            distance: (online + offline) / 2.0,
            factor: 0.1,
        },
        objects_per_update: 10,
        stay_after_death: 36 * HOUR_MS,
    }
}

/// A patrol path `name` whose point 0 is at `gv`, `lv`, `position`.
fn path(name: &str, gv: u16, lv: u32, position: [f32; 3]) -> PatrolPath {
    PatrolPath {
        name: name.into(),
        points: vec![PathPoint {
            name: "p0".into(),
            position,
            flags: 0,
            level_vertex: lv,
            game_vertex: gv,
        }],
        links: Vec::new(),
    }
}

/// A simulation of `records` over [`world`] with level one's navigation.
fn simulation(records: Vec<ObjectRecord>, config: AlifeConfig) -> Simulation {
    let g = world();
    let nav = navigation(&g);
    let paths = PatrolPaths::from_paths(vec![path("to_3", 3, 119, [7.0, 0.0, 6.3])]);
    let mut sim = Simulation::new(Graph::new(g), paths, config);
    sim.load(records, &system()).unwrap();
    sim.set_navigation(nav).unwrap();
    sim
}

#[test]
fn path_search_ties_masks_and_accessibility() {
    // A square: 0 → 1 → 3 and 0 → 2 → 3, equal lengths and estimates.
    let g = graph(
        vec![
            vertex(1, [0.0; 3], 0, [1, 0, 0, 0]),
            vertex(1, [1.0, 0.0, 0.0], 0, [5, 0, 0, 0]),
            vertex(1, [0.0, 0.0, 1.0], 0, [1, 0, 0, 0]),
            vertex(1, [1.0, 0.0, 1.0], 0, [1, 0, 0, 0]),
        ],
        &[(0, 1, 1.0), (0, 2, 1.0), (1, 3, 1.0), (2, 3, 1.0)],
    );
    let mut graph = Graph::new(g);
    // Of equal f, the most recently opened first: through 2.
    assert_eq!(graph.path(0, 3, &[ANY]), Some(vec![0, 2, 3]));
    assert_eq!(graph.path(0, 0, &[ANY]), Some(vec![0]));
    assert_eq!(graph.path(3, 0, &[ANY]), None);
    // Vertex 1 matches only a mask with t0 = 5; 2 is then not admitted.
    assert_eq!(
        graph.path(0, 3, &[[5, 255, 255, 255], [255, 0, 0, 1]]),
        None
    );
    assert_eq!(
        graph.path(0, 1, &[[5, 255, 255, 255]]),
        Some(vec![0, 1]),
        "the start is never tested"
    );
    graph.set_accessible(2, false);
    assert_eq!(graph.path(0, 3, &[ANY]), Some(vec![0, 1, 3]));
    // An inaccessible start: the masks do not apply.
    graph.set_accessible(0, false);
    assert_eq!(graph.path(0, 3, &[[9, 9, 9, 9]]), Some(vec![0, 1, 3]));
    assert_eq!(graph.path_length(&[0, 1, 3]), Some(2.0));
    assert_eq!(graph.path_length(&[0, 3]), None);
}

const ANY: TerrainMask = graph::ANY_TERRAIN;

#[test]
fn the_switch_rule() {
    let d = SwitchDistances {
        online: 135.0,
        offline: 165.0,
        distance: 150.0,
        factor: 0.1,
    };
    // Offline: on and (not off or within 135 m).
    assert!(switched(false, (true, true), 135.0, &d));
    assert!(!switched(false, (true, true), 136.0, &d));
    assert!(switched(false, (true, false), 1_000.0, &d));
    assert!(!switched(false, (false, false), 0.0, &d));
    // Online: stays unless off and (not on or beyond 165 m).
    assert!(switched(true, (true, true), 165.0, &d));
    assert!(!switched(true, (true, true), 166.0, &d));
    assert!(switched(true, (false, false), 1_000.0, &d));
    assert!(!switched(true, (false, true), 0.0, &d));
}

#[test]
fn the_scripts_predicates_decide_the_switch() {
    // smart-terrains.md 9: a member whose job-online value is true is
    // online at the next switch pass whatever its distance, one whose value
    // is false never; the scripts' server object answers the predicates.
    // The first 9.9 m from the actor, beyond the online distance; the
    // second where the actor stands.
    let records = vec![
        actor([0.0, 0.0, 7.0], 2, 10),
        flesh(1, 1, 110, [7.0, 0.0, 0.0]),
        flesh(2, 2, 10, [0.0, 0.0, 7.0]),
    ];
    let mut sim = simulation(records, config(3.0, 5.0));
    let all = |sim: &Simulation| sim.switch_candidates().collect::<Vec<_>>();
    assert_eq!(all(&sim), [(0, false), (1, false), (2, false)]);
    // The job-online value true: off false, on true.
    sim.set_scripted_switching(1, Some((true, false)));
    // The value false: on false.
    sim.set_scripted_switching(2, Some((false, true)));
    assert!(sim.object(1).unwrap().may_switch_online());
    let c = sim.update(START, 10.0, 5).unwrap();
    assert_eq!(c.online, [0, 1]);
    assert_eq!(all(&sim), [(0, true), (1, true), (2, false)]);
    // Its job freed: the engine's own predicates again, by distance.
    sim.set_scripted_switching(1, None);
    let c = sim.update(START + SECOND, 10.0, 5).unwrap();
    assert_eq!(c.offline, [1]);
    sim.set_scripted_switching(2, None);
    assert_eq!(sim.update(START + 2 * SECOND, 10.0, 5).unwrap().online, [2]);
    // An object the simulation doesn't hold: nothing.
    sim.set_scripted_switching(99, Some((true, false)));
}

#[test]
fn level_list_registries_and_client_data() {
    let mut on_two = flesh(3, 4, 0, [0.0; 3]);
    on_two.object.object_block_mut().story_id = 77;
    let records = vec![
        actor([0.35, 0.0, 0.35], 0, 0),
        inventory_box(1, 0, 0, [0.0; 3]),
        bread(2, 1),
        on_two,
        smart_terrain(4),
    ];
    let sim = simulation(records, config(3.0, 5.0));
    assert_eq!(sim.current_level(), Some(1));
    // The held item and the object of level two are not in the list.
    assert_eq!(sim.level_list().collect::<Vec<_>>(), [0, 1, 4]);
    assert_eq!(sim.schedule().collect::<Vec<_>>(), [3]);
    assert_eq!(sim.by_story_id(77), Some(3));
    // Client data kept only on the current level (sav.md 8).
    let data = |id| sim.object(id).unwrap().record.header.client_data.len();
    assert_eq!((data(1), data(2), data(3)), (3, 3, 0));
}

#[test]
fn a_drop_and_a_take_change_the_parent_and_the_level_list() {
    let records = vec![
        actor([0.35, 0.0, 0.35], 0, 0),
        inventory_box(1, 0, 0, [0.0; 3]),
        bread(2, 1),
    ];
    let mut sim = simulation(records, config(3.0, 5.0));
    assert_eq!(sim.level_list().collect::<Vec<_>>(), [0, 1]);
    sim.set_parent(2, NO_ID);
    assert_eq!(sim.object(2).unwrap().record.header.parent_id, NO_ID);
    assert_eq!(sim.level_list().collect::<Vec<_>>(), [0, 1, 2]);
    sim.set_parent(2, ACTOR_ID);
    assert_eq!(sim.object(2).unwrap().record.header.parent_id, ACTOR_ID);
    assert_eq!(sim.level_list().collect::<Vec<_>>(), [0, 1]);
    // One the simulation doesn't hold: nothing.
    sim.set_parent(9, NO_ID);
    assert!(sim.object(9).is_none());
}

#[test]
fn a_dropped_items_record_is_put_where_its_holders_is() {
    // item-physics.md 4.5: the holder's position, vertex, distance and
    // node; listed on the level, its vertex on it.
    let mut holder = inventory_box(1, 1, 5, [4.0, 5.0, 6.0]);
    holder.object.object_block_mut().distance = 2.5;
    let mut item = bread(2, 1);
    item.object.object_block_mut().game_graph_vertex = 4;
    let records = vec![actor([0.35, 0.0, 0.35], 0, 0), holder, item, bread(3, 1)];
    let mut sim = simulation(records, config(3.0, 5.0));
    sim.leave_holder(2, 1);
    let r = &sim.object(2).unwrap().record;
    assert_eq!(r.header.parent_id, NO_ID);
    assert_eq!(r.header.position, [4.0, 5.0, 6.0]);
    let b = r.object.object_block();
    assert_eq!(
        (b.game_graph_vertex, b.distance, b.level_graph_node),
        (1, 2.5, 5)
    );
    assert_eq!(sim.level_list().collect::<Vec<_>>(), [0, 1, 2]);
    // An item already listed on the level keeps its record's place.
    sim.object_mut(3).unwrap().record.header.parent_id = NO_ID;
    sim.enter_level_list(3);
    sim.object_mut(3).unwrap().record.header.position = [9.0; 3];
    sim.leave_holder(3, 1);
    assert_eq!(sim.object(3).unwrap().record.header.position, [9.0; 3]);
    // One the simulation doesn't hold: nothing.
    sim.leave_holder(9, 1);
}

#[test]
fn walking_switches_by_distance_and_carried_items_follow() {
    let records = vec![
        actor([0.0, 0.0, 7.0], 2, 10),
        inventory_box(1, 0, 0, [0.0; 3]),
        flesh(2, 1, 110, [7.0, 0.0, 0.0]),
    ];
    let mut sim = simulation(records, config(3.0, 5.0));
    let c = sim.update(START, 10.0, 5).unwrap();
    // The actor (distance 0) comes online; the box at 7 m does not.
    assert_eq!(c.online, [0]);
    sim.set_actor_position([0.0, 0.0, 3.0]);
    assert_eq!(sim.update(START + SECOND, 10.0, 5).unwrap().online, [1]);
    assert!(sim.object(1).unwrap().online);
    // 4.5 m: between the distances, it stays.
    sim.set_actor_position([0.0, 0.0, 4.5]);
    assert!(sim.update(START + 2 * SECOND, 10.0, 5).unwrap().is_empty());
    sim.set_actor_position([0.0, 0.0, 5.5]);
    let c = sim.update(START + 3 * SECOND, 10.0, 5).unwrap();
    assert_eq!(c.offline, [1]);
    // Client data is discarded when it switches offline.
    assert!(sim.object(1).unwrap().record.header.client_data.is_empty());
    // The monster left the schedule while online, and is back after.
    sim.set_actor_position([6.0, 0.0, 0.0]);
    let c = sim.update(START + 4 * SECOND, 10.0, 5).unwrap();
    assert_eq!(c.online, [2]);
    assert!(!sim.schedule().any(|id| id == 2));
    sim.set_actor_position([0.0, 0.0, 7.0]);
    sim.update(START + 5 * SECOND, 10.0, 5).unwrap();
    assert!(sim.schedule().any(|id| id == 2));
}

#[test]
fn location_updates() {
    let records = vec![
        actor([0.1, 0.0, 0.1], 0, 0),
        // Offline at vertex 1's own level vertex but standing where the
        // cell names vertex 3: it arrives there, its position kept.
        flesh(1, 1, 110, [6.9, 0.0, 6.2]),
        // Offline with an invalid level vertex: nothing changes.
        flesh(2, 1, 5_000, [7.0, 0.0, 3.5]),
    ];
    let mut sim = simulation(records, config(0.5, 1.0));
    sim.set_actor_position([0.0, 0.0, 2.8]);
    sim.update(START, 10.0, 5).unwrap();
    // Online: level vertex, game vertex and distance from the cell (5.2).
    let a = sim
        .object(ACTOR_ID)
        .unwrap()
        .record
        .object
        .object_block()
        .clone();
    assert_eq!((a.level_graph_node, a.game_graph_vertex), (4, 0));
    assert!((a.distance - 2.8).abs() < 1e-5);
    let f = sim.object(1).unwrap();
    let b = f.record.object.object_block();
    assert_eq!(
        (b.game_graph_vertex, b.level_graph_node, b.distance),
        (3, 120, 0.0)
    );
    assert_eq!(f.record.header.position, [6.9, 0.0, 6.2]);
    let b = sim.object(2).unwrap().record.object.object_block().clone();
    assert_eq!((b.game_graph_vertex, b.level_graph_node), (1, 5_000));
}

/// The target a task naming path `name` gives (7.3): its point 0.
fn task_target(sim: &Simulation, name: &str) -> Target {
    let p = &sim.paths.get(name).unwrap().points[0];
    Target {
        game_vertex: p.game_vertex,
        level_vertex: p.level_vertex,
        position: p.position,
    }
}

/// Object `id` with smart terrain `terrain` and the target of path `path`,
/// the scheduled updates the test's to run ([`step`]).
fn travelling(sim: &mut Simulation, id: u16, terrain: u16, path: &str) {
    let target = task_target(sim, path);
    let o = sim.object_mut(id).unwrap();
    o.record.object.monster_like_mut().unwrap().smart_terrain_id = terrain;
    o.travel.as_mut().unwrap().target = target;
    sim.schedule_by_scripts();
}

/// A simulation update at `now`, each scheduled update due a movement
/// update (7.1 step 3, the task's target already set).
fn step(sim: &mut Simulation, now: u64) {
    sim.update(now, 10.0, 5).unwrap();
    for id in sim.take_scheduled() {
        if sim.scheduled_update_applies(id) {
            sim.movement_update(id, now, 10.0);
        }
    }
}

#[test]
fn a_smart_terrain_without_scripts_gives_no_task() {
    let records = vec![actor([0.0, 0.0, 7.0], 2, 10), flesh(1, 0, 0, [0.0; 3])];
    let mut sim = simulation(records, config(0.5, 1.0));
    sim.object_mut(1)
        .unwrap()
        .record
        .object
        .monster_like_mut()
        .unwrap()
        .smart_terrain_id = 9;
    assert!(sim.update(START, 10.0, 5).is_err());
}

#[test]
fn smart_terrain_look_and_its_interval() {
    let records = vec![
        actor([0.0, 0.0, 7.0], 2, 10),
        flesh(1, 1, 110, [7.0, 0.0, 0.0]),
        smart_terrain(2),
    ];
    let mut sim = simulation(records, config(0.5, 1.0));
    // Without scripts the scheduled update looks; none accepts.
    sim.update(START, 10.0, 5).unwrap();
    let last_look = |sim: &Simulation| sim.object(1).unwrap().travel.as_ref().unwrap().last_look;
    assert_eq!(last_look(&sim), START);
    // Not before 15 game minutes have passed since the last look.
    assert_eq!(sim.smart_terrain_look(1, START + 14 * 60 * SECOND), None);
    let later = START + 15 * 60 * SECOND;
    assert_eq!(sim.smart_terrain_look(1, later), Some(vec![2]));
    assert_eq!(last_look(&sim), later);
    // Taking a smart terrain sets the id at once; the look's end resets
    // the time of the last look; then it no longer looks.
    sim.take_smart_terrain(1, 2);
    let o = sim.object(1).unwrap();
    assert_eq!(o.record.object.monster_like().unwrap().smart_terrain_id, 2);
    assert_eq!(last_look(&sim), later);
    assert!(sim.is_registered_smart_terrain(2) && !sim.is_registered_smart_terrain(1));
    sim.joined_smart_terrain(1);
    assert_eq!(last_look(&sim), 0);
    assert_eq!(sim.smart_terrain_look(1, later + HOUR_MS), None);
    // Scripts turned the choice off.
    sim.object_mut(1)
        .unwrap()
        .record
        .object
        .monster_like_mut()
        .unwrap()
        .smart_terrain_id = NO_ID;
    sim.object_mut(1)
        .unwrap()
        .travel
        .as_mut()
        .unwrap()
        .can_choose = false;
    assert_eq!(sim.smart_terrain_look(1, later + HOUR_MS), None);
}

#[test]
fn scripts_take_the_scheduled_updates() {
    let records = vec![
        actor([0.0, 0.0, 7.0], 2, 10),
        flesh(1, 1, 110, [7.0, 0.0, 0.0]),
        smart_terrain(2),
    ];
    let mut sim = simulation(records, config(0.5, 1.0));
    sim.schedule_by_scripts();
    sim.update(START, 10.0, 5).unwrap();
    sim.update(START + SECOND, 10.0, 5).unwrap();
    // Due once per update; nothing of the update ran.
    assert_eq!(sim.take_scheduled(), [1, 1]);
    assert!(sim.take_scheduled().is_empty());
    assert_eq!(sim.object(1).unwrap().travel.as_ref().unwrap().last_look, 0);
    assert!(sim.scheduled_update_applies(1));
    sim.object_mut(1)
        .unwrap()
        .record
        .object
        .object_block_mut()
        .state_flags &= !0x10;
    assert!(!sim.scheduled_update_applies(1));
}

#[test]
fn travel_over_game_time() {
    let records = vec![actor([0.0, 0.0, 7.0], 2, 10), flesh(1, 0, 0, [0.0; 3])];
    let mut sim = simulation(records, config(0.5, 1.0));
    travelling(&mut sim, 1, 9, "to_3");
    let at = |sim: &Simulation| {
        let o = sim.object(1).unwrap();
        let t = o.travel.as_ref().unwrap();
        // Progress to the millimetre.
        let progress = (t.progress * 1000.0).round() / 1000.0;
        (o.record.object.object_block().game_graph_vertex, progress)
    };
    // The clock starts.
    step(&mut sim, START);
    assert_eq!(at(&sim), (0, 0.0));
    // 50 game seconds at ×10 and 1 m/s on the current level: 5 m of the
    // 7 m edge 0 → 1 (the search takes 0 → 1 → 3, 14 m, over 0 → 2 → 3).
    step(&mut sim, START + 50 * SECOND);
    assert_eq!(
        sim.object(1).unwrap().travel.as_ref().unwrap().path,
        [0, 1, 3]
    );
    assert_eq!(at(&sim), (0, 5.0));
    // The same time again (paused or hidden): nothing.
    step(&mut sim, START + 50 * SECOND);
    assert_eq!(at(&sim), (0, 5.0));
    // 30 s more: arrives at 1 after 2 m, the remaining 1 m on 1 → 3.
    step(&mut sim, START + 80 * SECOND);
    let (v, p) = at(&sim);
    assert_eq!(v, 1);
    assert!((p - 1.0).abs() < 1e-4, "{p}");
    assert_eq!(
        sim.object(1).unwrap().record.header.position,
        [7.0, 0.0, 0.0]
    );
    // 60 s more: at the target's game vertex, at its level point.
    step(&mut sim, START + 140 * SECOND);
    assert_eq!(at(&sim), (3, 0.0));
    let o = sim.object(1).unwrap();
    assert_eq!(o.record.header.position, [7.0, 0.0, 7.0]);
    // The next movement update takes the target's position (7.5 step 3).
    step(&mut sim, START + 141 * SECOND);
    let o = sim.object(1).unwrap();
    assert_eq!(o.record.header.position, [7.0, 0.0, 6.3]);
    assert_eq!(o.record.object.object_block().level_graph_node, 119);
}

#[test]
fn travel_off_the_current_level_uses_going_speed() {
    let records = vec![actor([0.0, 0.0, 7.0], 2, 10), flesh(1, 4, 0, [0.0; 3])];
    let mut sim = simulation(records, config(0.5, 1.0));
    sim.paths = PatrolPaths::from_paths(vec![path("far", 5, 1, [100.0, 0.0, 0.0])]);
    travelling(&mut sim, 1, 9, "far");
    step(&mut sim, START);
    step(&mut sim, START + 100 * SECOND);
    // 100 game s / 10 · 2 m/s.
    let t = sim.object(1).unwrap().travel.as_ref().unwrap().clone();
    assert!((t.progress - 20.0).abs() < 1e-4);
    // Arriving on another level: still not in the current level's list.
    step(&mut sim, START + 600 * SECOND);
    assert_eq!(
        sim.object(1)
            .unwrap()
            .record
            .object
            .object_block()
            .game_graph_vertex,
        5
    );
    assert!(!sim.level_list().any(|id| id == 1));
}

#[test]
fn dead_bodies_are_removed_with_what_they_carry() {
    let mut body = flesh(1, 3, 120, [7.0, 0.0, 7.0]);
    if let Some(c) = body.object.creature_mut() {
        c.health = 0.0;
        c.death_time = START;
    }
    // Dead creatures never switch offline (offline-simulation.md 6.5.2), so it
    // must be offline: its state flags lack 0x02 (cannot switch online).
    body.object.object_block_mut().state_flags = 0x05;
    let records = vec![actor([0.0; 3], 0, 0), body, bread(2, 1)];
    let mut sim = simulation(records, config(0.5, 1.0));
    let c = sim.update(START + 36 * HOUR_MS - 1, 10.0, 5).unwrap();
    assert!(c.removed.is_empty());
    let c = sim.update(START + 36 * HOUR_MS, 10.0, 5).unwrap();
    assert_eq!(c.removed, [2, 1]);
    assert!(sim.object(1).is_none() && sim.object(2).is_none());
}

#[test]
fn removal_ends_on_a_cycle_of_parents() {
    let mut body = flesh(1, 3, 120, [7.0, 0.0, 7.0]);
    if let Some(c) = body.object.creature_mut() {
        c.health = 0.0;
        c.death_time = START;
    }
    body.object.object_block_mut().state_flags = 0x05;
    // Malformed: the body carries 2, 2 carries 3, 3 carries the body.
    body.header.parent_id = NO_ID;
    let mut a = bread(2, 1);
    a.header.parent_id = 1;
    let mut b = bread(3, 2);
    b.header.parent_id = 2;
    let mut sim = simulation(vec![actor([0.0; 3], 0, 0), body, a, b], config(0.5, 1.0));
    sim.object_mut(1).unwrap().record.header.parent_id = 3;
    // In the list despite its parent (it is no item): removed with both.
    sim.level_list.insert(1);
    let mut changes = Changes::default();
    sim.remove(1, &mut changes);
    let mut removed = changes.removed.clone();
    removed.sort();
    assert_eq!(removed, [1, 2, 3]);
}

#[test]
fn client_data_kept_by_the_level_of_the_top_container() {
    // A box on level one with direct control 0: not in the list, but on
    // the current level, so its client data stays (sav.md 8).
    let mut b = inventory_box(1, 0, 0, [0.0; 3]);
    b.object.object_block_mut().direct_control = 0;
    let sim = simulation(vec![actor([0.0; 3], 0, 0), b], config(0.5, 1.0));
    assert!(!sim.level_list().any(|id| id == 1));
    assert_eq!(sim.object(1).unwrap().record.header.client_data.len(), 3);
}

#[test]
fn ids_after_a_load_and_fractional_hours() {
    let mut sim = simulation(
        vec![actor([0.0; 3], 0, 0), inventory_box(40, 0, 0, [0.0; 3])],
        config(0.5, 1.0),
    );
    assert_eq!(sim.take_id().unwrap(), 41);
    assert_eq!(sim.take_id().unwrap(), 42);
    let alife = ltx::parse(b"[alife]\nswitch_distance = 150\nswitch_factor = 0.1\n").unwrap();
    let system = ltx::parse(b"[monsters_common]\nstay_after_death_time_interval = 0.5\n").unwrap();
    let c = AlifeConfig::read(&alife, &system).unwrap();
    assert_eq!(c.stay_after_death, HOUR_MS / 2);
}

#[test]
fn intervals() {
    assert_eq!(interval_ms("00:15:00"), Some(900_000));
    assert_eq!(interval_ms("01:00:30"), Some(3_630_000));
    assert_eq!(interval_ms("15"), None);
}

/// ltx-config.md 11: a stalker's or monster's `going_speed`,
/// `smart_terrain_choose_interval` and `terrain` are read (7.2, 7.4), so a
/// missing one is fatal; `current_level_going_speed` defaults to
/// `going_speed`.
#[test]
fn a_missing_travel_key_is_fatal() {
    let records = || vec![actor([0.0, 0.0, 7.0], 2, 10), flesh(1, 0, 0, [0.0; 3])];
    for key in ["going_speed", "smart_terrain_choose_interval", "terrain"] {
        let without: String = SYSTEM
            .lines()
            .filter(|l| !l.starts_with(&format!("{key} =")))
            .map(|l| format!("{l}\n"))
            .collect();
        let system = ltx::parse(without.as_bytes()).unwrap();
        let mut sim = Simulation::new(
            Graph::new(world()),
            PatrolPaths::default(),
            config(0.5, 1.0),
        );
        let err = sim.load(records(), &system).unwrap_err();
        assert!(err.to_string().contains(key), "{key}: {err}");
    }
    let lenient = SYSTEM.replace("current_level_going_speed = 1\n", "");
    assert_ne!(lenient, SYSTEM);
    let system = ltx::parse(lenient.as_bytes()).unwrap();
    let mut sim = Simulation::new(
        Graph::new(world()),
        PatrolPaths::default(),
        config(0.5, 1.0),
    );
    assert!(sim.load(records(), &system).is_ok());
}

/// object-visual-and-transform.md 4.1, 4.3: coming online on a flat grid
/// (every plane height 0).
#[test]
fn coming_online_corrects_the_height() {
    let mut on_box = inventory_box(1, 0, 0, [3.5, 2.0, 3.6]);
    on_box.object.object_block_mut().state_flags |= 0x80;
    let records = vec![
        actor([0.4, 0.5, 0.4], 3, 120),
        on_box,
        inventory_box(2, 0, 0, [3.5, 2.0, 3.6]),
        flesh(3, 0, 0, [3.5, 2.0, 3.6]),
        bread(4, 3),
        flesh(5, 0, 0, [30.0, 2.0, 3.6]),
    ];
    let mut sim = simulation(records, config(3.0, 5.0));
    let at = |sim: &Simulation, id| {
        let r = &sim.object(id).unwrap().record;
        let b = r.object.object_block();
        (r.header.position, b.level_graph_node, b.game_graph_vertex)
    };
    // The monster always: column 5, row 5, the cell's game vertex 0.
    assert!(sim.come_online(3, [0.0, 0.9, 0.0]));
    assert_eq!(at(&sim, 3), ([3.5, 0.001, 3.6], 60, 0));
    // The inventory box only with bit 0x80.
    assert!(sim.come_online(1, [0.0; 3]));
    assert_eq!(at(&sim, 1), ([3.5, 0.001, 3.6], 60, 0));
    assert!(!sim.come_online(2, [0.0; 3]));
    assert_eq!(at(&sim, 2), ([3.5, 2.0, 3.6], 0, 0));
    // The player takes the level vertex, never the height.
    assert!(!sim.come_online(ACTOR_ID, [0.0; 3]));
    assert_eq!(at(&sim, ACTOR_ID), ([0.4, 0.5, 0.4], 12, 0));
    // An object with a parent is not corrected.
    assert!(!sim.come_online(4, [0.0; 3]));
    // Off the grid: the nearest of its vertex and its links, no correction.
    assert!(!sim.come_online(5, [0.0; 3]));
    assert_eq!(at(&sim, 5).0, [30.0, 2.0, 3.6]);
}

/// object-visual-and-transform.md 4.4 over stacked vertices.
#[test]
fn the_level_vertex_for_a_point() {
    let header = LevelAiHeader {
        vertex_count: 4,
        cell_size: 0.7,
        height_range: 10.0,
        box_min: [0.0; 3],
        box_max: [1.4, 10.0, 1.4],
        identifier: LEVEL_ID,
    };
    // Horizontal planes (direction (0, 126, 0)): 0 at y 3; 1, 2, 3 stacked
    // in the cell of column 1, row 1 at y 0, 1 and 5.
    let flat = 126;
    let q = |y: f32| (y / 10.0 * 65535.0).round() as u16;
    let ai = LevelAi::with_planes(
        header,
        &[
            (0, q(3.0), flat),
            (4, q(0.0), flat),
            (4, q(1.0), flat),
            (4, q(5.0), flat),
        ],
    );
    let cross = CrossTable::new(1, LEVEL_ID, GRAPH_ID, &[(0, 0.0); 4]);
    let g = world();
    let nav = Navigation::new(&g, 1, ai, cross).unwrap();
    let (x, z) = (0.7, 0.75);
    let none = u32::MAX;
    // Its own cell: the start vertex.
    assert_eq!(nav.vertex_for_point(2, [x, 3.0, z]), Some(2));
    // The highest at or below y; all above: the lowest.
    assert_eq!(nav.vertex_for_point(none, [x, 3.0, z]), Some(2));
    assert_eq!(nav.vertex_for_point(none, [x, -1.0, z]), Some(1));
    assert_eq!(nav.vertex_for_point(none, [x, 9.0, z]), Some(3));
    // From vertex 0 (height 3 there): below it and above the cell
    // vertex; above both, vertex 0 not more than 1 m above the cell
    // vertex; otherwise the fallback, vertex 0 without links.
    assert_eq!(nav.vertex_for_point(0, [x, 2.0, z]), Some(2));
    assert_eq!(nav.vertex_for_point(0, [x, 6.0, z]), Some(3));
    assert_eq!(nav.vertex_for_point(0, [x, 3.5, z]), Some(0));
    assert_eq!(nav.vertex_for_point(0, [x, -1.0, z]), Some(0));
    // Off the grid: the nearest outline of all.
    assert_eq!(nav.vertex_for_point(none, [x, 4.8, 3.0]), Some(3));
}

/// sav.md 7.1, 7.2, 11.3: a save's records, which objects and in which
/// order, as written; and read back for loading (11.2).
#[test]
fn a_save_of_the_simulation_and_reading_it_back() {
    use saving::read_save;
    use volya_engine_formats::object::{CompressedVector, PlayerPhysics, PlayerUpdate};
    use volya_engine_formats::sav::{GameTime, Save, SpawnBinding};

    let saved = |mut r: ObjectRecord, flags: u32| {
        r.object.object_block_mut().state_flags = flags;
        r
    };
    fn player_update(r: &mut ObjectRecord) -> &mut PlayerUpdate {
        match &mut r.object {
            Object::Player(p) => &mut p.update,
            _ => unreachable!(),
        }
    }
    // The player's update as the simulation holds it: a save writes it as
    // held, with physics element count 0 (sav.md 7.4.2: a writer writes
    // `m` = 0).
    let mut player = actor([0.35, 0.0, 0.35], 0, 0);
    let u = player_update(&mut player);
    u.radiation = 0.25;
    u.movement_state = 0x0102;
    u.acceleration = CompressedVector {
        direction: 0x0304,
        magnitude: 1.5,
    };
    u.velocity = CompressedVector {
        direction: 0x0506,
        magnitude: 2.5,
    };
    u.active_weapon = 3;
    u.physics = PlayerPhysics::State {
        enabled: 1,
        vectors: [[1.0, 2.0, 3.0]; 5],
        floats: [4.0; 4],
    };
    let records = vec![
        player,
        saved(bread(1, 3), 0x207),
        // Not saved, so its child is not either.
        inventory_box(2, 0, 0, [0.0; 3]),
        saved(inventory_box(3, 0, 0, [0.0; 3]), 0x207),
        saved(bread(4, 2), 0x207),
        // A child that cannot be saved.
        bread(5, 3),
        saved(bread(6, 1), 0x207),
        smart_terrain(7),
        flesh(8, 4, 0, [0.0; 3]),
    ];
    let sim = simulation(records, config(3.0, 5.0));
    let time = GameTime {
        time: START,
        time_factor: 10.0,
        normal_time_factor: 10.0,
    };
    let binding = SpawnBinding::new("all", [5; 16], 9);
    let save = sim.save(time, binding.clone()).unwrap();
    assert_eq!(save.simulation_version, 3);
    assert_eq!(save.game_time, time);
    assert_eq!(save.spawn_binding, binding);

    let file = save.write().unwrap();
    let read = Save::read(&file).unwrap();
    assert_eq!(read, save);
    let system = ltx::parse(
        format!("{SYSTEM}[actor]\nclass = O_ACTOR\n[spectator]\nclass = SPECT\n").as_bytes(),
    )
    .unwrap();
    let loaded = read_save(&read, [5; 16], &system).unwrap();
    assert_eq!(loaded.game_time, time);
    assert_eq!(loaded.registries, read.registries);
    // The parentless objects that can be saved in increasing id, each
    // followed by its children that can be saved, recursively.
    let ids: Vec<u16> = loaded.records.iter().map(|r| r.header.id).collect();
    assert_eq!(ids, [0, 3, 1, 6, 8]);
    for r in &loaded.records {
        let mut expected = sim.object(r.header.id).unwrap().record.clone();
        // Flags bits 0x20 and 0x01 set, the others kept; script version 7.
        expected.header.flags |= 0x21;
        expected.header.script_version = 7;
        if r.header.id == ACTOR_ID {
            player_update(&mut expected).physics = PlayerPhysics::None;
        }
        assert_eq!(*r, expected);
    }
    // The player keeps bit 0x08; client data as each record holds it (the
    // object of level two lost its on registration, sav.md 8).
    assert_eq!(loaded.records[0].header.flags, 0x29);
    let data = |i: usize| loaded.records[i].header.client_data.len();
    assert_eq!((data(1), data(4)), (3, 0));

    // The records load into a simulation that saves the same again.
    let paths = PatrolPaths::from_paths(Vec::new());
    let mut again = Simulation::new(Graph::new(world()), paths, config(3.0, 5.0));
    again.load(loaded.records, &system).unwrap();
    assert_eq!(again.save(time, binding.clone()).unwrap(), save);

    // Another spawn file's identifier.
    let err = read_save(&read, [6; 16], &system).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Saved game doesn't correspond to the spawn : DELETE SAVED GAME!"
    );
    // A record of a kind that is not a simulation object.
    let mut spectator = read.clone();
    let mut r = sim.object(3).unwrap().record.clone();
    r.header.section = "spectator".into();
    let (spawn, update) = r.write().unwrap();
    spectator.objects[1] = volya_engine_formats::sav::RawRecord { spawn, update };
    let err = read_save(&spectator, [5; 16], &system).unwrap_err();
    assert_eq!(err.to_string(), "Non-ALife object in the saved game!");
    // Another kind with spawn flags bit 0x08 and direct control 1.
    let mut second_player = read.clone();
    let mut r = sim.object(8).unwrap().record.clone();
    r.header.flags |= 0x08;
    let (spawn, update) = r.write().unwrap();
    second_player.objects[4] = volya_engine_formats::sav::RawRecord { spawn, update };
    assert!(read_save(&second_player, [5; 16], &system).is_err());

    // Without the player first, nothing is saved.
    let paths = PatrolPaths::from_paths(Vec::new());
    let mut sim = Simulation::new(Graph::new(world()), paths, config(3.0, 5.0));
    let boxed = saved(inventory_box(3, 0, 0, [0.0; 3]), 0x207);
    sim.load(vec![boxed], &system).unwrap();
    assert!(sim.save(time, binding).is_err());
}

/// character-identity.md 2.1, 4.3; sav.md 9 part 6: a save writes the
/// in-use registry as chunk 9 part 6, every entry with its value, and a
/// load reads it back.
#[test]
fn a_save_keeps_the_in_use_registry() {
    use saving::read_save;
    use volya_engine_formats::sav::{GameTime, Save, SpawnBinding};

    let mut sim = simulation(vec![actor([0.35, 0.0, 0.35], 0, 0)], config(3.0, 5.0));
    let taken = InUse::from_saved([
        ("esc_wolf".to_owned(), 1),
        ("escape_trader".to_owned(), 1),
        ("bar_barman".to_owned(), 1),
    ]);
    sim.set_in_use(taken.clone());
    let time = GameTime {
        time: START,
        time_factor: 10.0,
        normal_time_factor: 10.0,
    };
    let save = sim
        .save(time, SpawnBinding::new("all", [5; 16], 1))
        .unwrap();
    // Part 6 in increasing byte order of the names (sav.md 9 allows any).
    let names: Vec<_> = (save.registries.named_counters.iter())
        .map(|(name, &value)| (name.as_str(), value))
        .collect();
    assert_eq!(
        names,
        [("bar_barman", 1), ("esc_wolf", 1), ("escape_trader", 1)]
    );

    let read = Save::read(&save.write().unwrap()).unwrap();
    let system = ltx::parse(format!("{SYSTEM}[actor]\nclass = O_ACTOR\n").as_bytes()).unwrap();
    let loaded = read_save(&read, [5; 16], &system).unwrap();
    assert_eq!(loaded.in_use(), taken);
    // A saved value other than 1 is kept as read.
    let mut odd = read.clone();
    odd.registries.named_counters = [("esc_wolf".to_owned(), 7)].into();
    let loaded = read_save(&odd, [5; 16], &system).unwrap();
    assert_eq!(
        loaded.in_use().entries().collect::<Vec<_>>(),
        [("esc_wolf", 7)]
    );
}

/// sav.md 7.4.2: the player update block's movement state, one bit per
/// movement state flag (player-movement.md 3); the hard landing's flag
/// instead of the landing's.
#[test]
fn the_player_updates_movement_state() {
    use crate::movement::Flags;
    use saving::movement_state;

    let none = Flags::default();
    assert_eq!(movement_state(&none), 0);
    let bit = |set: fn(&mut Flags)| {
        let mut f = none;
        set(&mut f);
        movement_state(&f)
    };
    assert_eq!(bit(|f| f.forward = true), 0x0001);
    assert_eq!(bit(|f| f.back = true), 0x0002);
    assert_eq!(bit(|f| f.left = true), 0x0004);
    assert_eq!(bit(|f| f.right = true), 0x0008);
    assert_eq!(bit(|f| f.crouch = true), 0x0010);
    assert_eq!(bit(|f| f.accel = true), 0x0020);
    assert_eq!(bit(|f| f.jump = true), 0x0080);
    assert_eq!(bit(|f| f.falling = true), 0x0100);
    assert_eq!(bit(|f| f.landing = true), 0x0200);
    assert_eq!(
        bit(|f| {
            f.landing = true;
            f.hard_landing = true;
        }),
        0x0400
    );
    assert_eq!(bit(|f| f.climbing = true), 0x0800);
    assert_eq!(bit(|f| f.sprint = true), 0x1000);
    let running = Flags {
        forward: true,
        accel: true,
        sprint: true,
        ..none
    };
    assert_eq!(movement_state(&running), 0x1021);
}

/// weapon-state.md 3.3 step 1: the bandwidth test passes at its first
/// test, then only once more than the update interval has passed since it
/// last passed (the engine clock wrapping around).
#[test]
fn the_network_step_waits_for_the_update_interval() {
    use network::{BandwidthTest, UPDATE_INTERVAL_MS};
    let mut test = BandwidthTest::default();
    assert!(test.pass(500));
    assert!(!test.pass(501));
    assert!(!test.pass(500 + UPDATE_INTERVAL_MS));
    assert!(test.pass(501 + UPDATE_INTERVAL_MS));
    let mut wrapping = BandwidthTest::default();
    assert!(wrapping.pass(u32::MAX - 10));
    assert!(!wrapping.pass(5));
    assert!(wrapping.pass(UPDATE_INTERVAL_MS));
}

/// A stalker (`AI_STL`) at `position`, the flesh's Monster-like block,
/// with start dialog `dialog`.
fn stalker_record(id: u16, position: [f32; 3], dialog: &str) -> ObjectRecord {
    use volya_engine_formats::object::{Stalker, TraderLike};
    let Object::Monster(m) = flesh(id, 0, 0, position).object else {
        unreachable!()
    };
    let Monster { state, update, .. } = *m;
    ObjectRecord {
        header: header(id, "stalker", position),
        class_id: ClassId::new("AI_STL").unwrap(),
        single_player: true,
        object: Object::Stalker(Box::new(Stalker {
            trader: TraderLike {
                money: 0,
                specific_character: String::new().into(),
                trader_flags: 1,
                character_profile: "default".into(),
                community: -1,
                rank: 0,
                reputation: 0,
                character_name: String::new().into(),
            },
            monster: state.monster,
            equipment_preferences: Vec::new(),
            main_weapon_preferences: Vec::new(),
            skeleton: skeleton(),
            script: None,
            update,
            start_dialog: dialog.into(),
        })),
    }
}

/// sav.md 7.3, 7.4.1, 7.4.2; talk.md 6: an online stalker's update carries
/// its position, health and start dialog; the simulation reads it into the
/// record, whose spawn packet's position follows (the same value), the
/// fields whose online values the specs don't give as the record held
/// them. A player's record and a record without a Creature update give
/// none.
#[test]
fn an_online_creatures_update_reaches_its_record() {
    use network::{OnlineCreature, creature_update};
    let mut record = stalker_record(5, [1.0, 2.0, 3.0], "old_dialog");
    if let Some(u) = record.object.creature_update_mut() {
        u.yaw = 0.75;
    }
    let online = OnlineCreature {
        position: [10.0, 2.5, -4.0],
        health: 0.5,
        start_dialog: Some(b"new_dialog".to_vec()),
    };
    let data = creature_update(&record, &online).unwrap().unwrap();
    let mut sim = simulation(vec![actor([0.0; 3], 0, 0), record], config(135.0, 165.0));
    sim.read_update(5, &data).unwrap();
    let r = &sim.object(5).unwrap().record;
    assert_eq!(r.header.position, [10.0, 2.5, -4.0]);
    let Object::Stalker(s) = &r.object else {
        panic!("not a stalker")
    };
    assert_eq!(s.update.creature.position, [10.0, 2.5, -4.0]);
    assert_eq!(s.update.creature.health, 0.5);
    assert_eq!(s.update.creature.yaw, 0.75);
    assert_eq!(s.start_dialog.as_str(), "new_dialog");
    // The Creature block's health is the state's, not the update's.
    assert_eq!(s.monster.creature.health, 1.0);
    assert!(sim.read_update(6, &data).is_err());

    let flesh = flesh(7, 0, 0, [0.0; 3]);
    let data = creature_update(&flesh, &online).unwrap().unwrap();
    let mut read = flesh.clone();
    read.read_update_data(&data).unwrap();
    assert_eq!(read.header.position, [10.0, 2.5, -4.0]);
    assert_eq!(read.object.creature().unwrap().health, 1.0);

    let player = actor([0.0; 3], 0, 0);
    assert_eq!(creature_update(&player, &online).unwrap(), None);
    assert_eq!(creature_update(&bread(8, NO_ID), &online).unwrap(), None);
}
