// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use std::sync::Arc;

use super::super::senses::{CreatureSenses, DangerLocation, Group};
use super::super::{ObjectClass, SpawnData};
use super::*;
use crate::level::LevelVertices;
use crate::level::cover_evaluators::{Kind, Threat};
use crate::object_factory::class_id;
use volya_engine_core::simulation::cover_points::CoverPoints;
use volya_engine_core::simulation::restrictions::RestrictorShape;
use volya_engine_formats::level_ai::{LevelAi, LevelAiHeader, LevelAiLinks, NO_LINK};
use volya_engine_formats::model::transform;
use volya_engine_formats::object::Shape;

const C: f32 = 0.7;
const STALKER: u16 = 1;
const GROUP: (u8, u8, u8) = (1, 2, 3);

/// The four corners of the 5 × 5 grid, the cover points of the checks.
const A: u32 = 0;
const B: u32 = 4;
const CC: u32 = 20;
const D: u32 = 24;

/// A 5 × 5 grid of cell 0.7 at height 0, vertex column · 5 + row, fully
/// linked, with `cover` giving each vertex's cover values; its cover
/// points are the vertices `points`, in that order.
fn level(cover: impl Fn(u32) -> [u8; 4], points: &[u32]) -> LevelVertices {
    level_of(C, cover, points)
}

/// [`level`] with cell size `cell`.
fn level_of(cell: f32, cover: impl Fn(u32) -> [u8; 4], points: &[u32]) -> LevelVertices {
    level_identified(cell, [0; 16], cover, points)
}

/// [`level_of`] with level identifier `identifier`.
fn level_identified(
    cell: f32,
    identifier: [u8; 16],
    cover: impl Fn(u32) -> [u8; 4],
    points: &[u32],
) -> LevelVertices {
    let header = LevelAiHeader {
        vertex_count: 25,
        cell_size: cell,
        height_range: 10.0,
        box_min: [0.0; 3],
        box_max: [4.0 * cell, 10.0, 4.0 * cell],
        identifier,
    };
    let vertices: Vec<(u32, u16)> = (0..25).map(|k| (k, 0)).collect();
    let links: Vec<([u32; 4], [u8; 4])> = (0..25)
        .map(|k| {
            let (c, r) = (k / 5, k % 5);
            let l = [
                if c > 0 { k - 5 } else { NO_LINK },
                if r < 4 { k + 1 } else { NO_LINK },
                if c < 4 { k + 5 } else { NO_LINK },
                if r > 0 { k - 1 } else { NO_LINK },
            ];
            (l, cover(k))
        })
        .collect();
    let mut level = LevelVertices::new(
        Arc::new(LevelAi::new(header, &vertices)),
        Arc::new(LevelAiLinks::new(&links)),
    );
    let made = (points.iter())
        .map(|&k| CoverPoint {
            position: level.ai.position(k).unwrap(),
            level_vertex: k,
        })
        .collect();
    level.cover_points = Arc::new(CoverPoints::from_points(&level.ai, made));
    level
}

fn stalker(id: u16, at: [f32; 3]) -> GameObject {
    let data = SpawnData {
        id,
        name: Vec::new(),
        section: b"stalker".to_vec(),
        class_id: class_id(b"AI_STL_S"),
        story_id: -1,
        custom_data: Vec::new(),
        parent: None,
        placement: transform(at, [0.0; 3]),
        level_vertex: 0,
        game_vertex: 0,
        health: None,
        server: None,
    };
    GameObject::new(ObjectClass::Named("CAI_Stalker"), &data, 0)
}

/// The stalker at the grid's centre (1.4, 0, 1.4) on `level`, alone.
fn objects(level: LevelVertices) -> GameObjects {
    let mut o = GameObjects::new();
    o.level_graph = Some(level);
    o.insert(stalker(STALKER, [2.0 * C, 0.0, 2.0 * C]));
    o
}

/// The stalker and `others` (id, position, cover) in one coordinator.
fn grouped(o: &mut GameObjects, others: &[(u16, [f32; 3], Option<u32>)]) {
    let mut group = Group {
        members: vec![STALKER],
        coordinator: vec![STALKER],
        ..Group::default()
    };
    o.senses
        .creatures
        .insert(STALKER, CreatureSenses::in_group(Some(GROUP)));
    for &(id, at, cover) in others {
        let mut s = stalker(id, at);
        s.stalker.as_mut().unwrap().coordinator_cover = cover.map(|k| corner(o, k));
        o.insert(s);
        o.senses
            .creatures
            .insert(id, CreatureSenses::in_group(Some(GROUP)));
        group.members.push(id);
        group.coordinator.push(id);
    }
    o.senses.groups.insert(GROUP, group);
}

fn corner(o: &GameObjects, k: u32) -> CoverPoint {
    let level = o.level_graph.as_ref().unwrap();
    CoverPoint {
        position: level.ai.position(k).unwrap(),
        level_vertex: k,
    }
}

/// A threat to the +x side at (5, 0, 1.4): 3.6 m from the centre.
const THREAT: [f32; 3] = [5.0, 0.0, 2.0 * C];

fn threat(min: f32, max: f32, third: f32) -> Threat {
    Threat {
        point: THREAT,
        min,
        max,
        third,
    }
}

fn search(kind: Kind, threat: Threat, tests: Tests) -> Search {
    Search {
        kind,
        threat,
        vertex: None,
        centre: [2.0 * C, 0.0, 2.0 * C],
        radius: 10.0,
        tests,
    }
}

const COMMON: Tests = Tests::Common {
    enemy_test: true,
    reserve: false,
};

fn found(o: &mut GameObjects, s: Search, now: u32) -> Option<u32> {
    o.cover_search(STALKER, s, now)
        .unwrap()
        .map(|c| c.level_vertex)
}

#[test]
fn far_takes_the_nearest_and_best_the_farthest_cover() {
    let mut o = objects(level(|_| [0; 4], &[A, B, CC, D]));
    // C and D are equally near the threat: the first valued stays.
    let far = search(Kind::Far, threat(0.0, 170.0, 10.0), Tests::Plain);
    assert_eq!(found(&mut o, far, 0), Some(CC));
    let best = search(Kind::Best, threat(0.0, 300.0, 0.0), COMMON);
    assert_eq!(found(&mut o, best, 0), Some(A));
    // Far values only covers nearer the threat than the centre plus k.
    let far = search(Kind::Far, threat(0.0, 170.0, -0.9), Tests::Plain);
    assert_eq!(found(&mut o, far, 0), Some(CC));
    let far = search(Kind::Far, threat(0.0, 170.0, -1.5), Tests::Plain);
    assert_eq!(found(&mut o, far, 5_000), None);
}

#[test]
fn danger_cover_takes_the_smallest_value_within_its_limits() {
    // C and D lie within the minimum 3 of the threat and nearer than the
    // centre: skipped, though their cover is the smallest.
    let cover = |k| match k {
        B => [3; 4],
        CC | D => [0; 4],
        _ => [6; 4],
    };
    let mut o = objects(level(cover, &[A, B, CC, D]));
    let s = search(Kind::DangerCover, threat(3.0, 170.0, 3.0), COMMON);
    assert_eq!(found(&mut o, s, 0), Some(B));
    // Equal values: the lower vertex, whatever the order they are valued
    // in (the previous result first).
    let mut o = objects(level(|_| [6; 4], &[A, B, CC, D]));
    o.get_mut(STALKER)
        .unwrap()
        .stalker
        .as_mut()
        .unwrap()
        .cover_evaluators
        .danger_cover
        .previous = Some(corner(&o, B));
    assert_eq!(found(&mut o, s, 0), Some(A));
}

#[test]
fn a_fresh_danger_location_weighs_against_its_covers() {
    let mut o = objects(level(|_| [6; 4], &[A, B, CC, D]));
    grouped(&mut o, &[]);
    let location = |start| DangerLocation {
        cover: None,
        position: [0.0; 3],
        start,
        interval: 1_000,
        radius: 3.0,
        mask: u32::MAX,
    };
    o.senses.groups.get_mut(&GROUP).unwrap().danger_locations = vec![location(0)];
    let s = search(Kind::DangerCover, threat(3.0, 170.0, 3.0), COMMON);
    // At 500 ms, A's value is doubled; B lies beyond the location.
    assert_eq!(found(&mut o, s, 500), Some(B));
    // Once it has passed, A again.
    assert_eq!(found(&mut o, s, 1_501), Some(A));
    // The plain search ignores it.
    let plain = search(Kind::DangerCover, threat(3.0, 170.0, 3.0), Tests::Plain);
    o.senses.groups.get_mut(&GROUP).unwrap().danger_locations = vec![location(2_000)];
    assert_eq!(found(&mut o, plain, 2_500), Some(A));
    // Its weight near 0: A is skipped.
    assert_eq!(found(&mut o, s, 2_000), Some(B));
}

#[test]
fn covers_other_members_hold_are_reserved() {
    // Cell 2: A (0, 0), B (0, 8); the threat far to the +x side.
    let mut o = GameObjects::new();
    o.level_graph = Some(level_of(2.0, |_| [6; 4], &[A, B, CC, D]));
    o.insert(stalker(STALKER, [4.0, 0.0, 4.0]));
    // Member 2 stands in A; member 3 holds (0, 6) from far away.
    grouped(
        &mut o,
        &[(2, [0.0; 3], Some(A)), (3, [50.0, 0.0, 50.0], Some(3))],
    );
    let s = Search {
        kind: Kind::Best,
        threat: Threat {
            point: [20.0, 0.0, 4.0],
            min: 0.0,
            max: 300.0,
            third: 0.0,
        },
        vertex: None,
        centre: [4.0, 0.0, 4.0],
        radius: 20.0,
        tests: Tests::Common {
            enemy_test: true,
            reserve: true,
        },
    };
    // A and B are farthest from the threat; A is reserved by member 2.
    assert_eq!(found(&mut o, s, 0), Some(B));
    let cover = |o: &GameObjects, id| {
        let s = o.get(id).unwrap().stalker.as_ref().unwrap();
        s.coordinator_cover.map(|c| c.level_vertex)
    };
    // The stalker holds B; member 3's cover lies within 5 m of it.
    assert_eq!(
        (cover(&o, STALKER), cover(&o, 2), cover(&o, 3)),
        (Some(B), Some(A), None)
    );
}

#[test]
fn a_repeated_search_reuses_the_previous_result() {
    // The previous result is valued first, so a new search shows only as
    // a better cover found: C, nearer the threat, added.
    let far = search(Kind::Far, threat(0.0, 170.0, 10.0), COMMON);
    let fresh = || {
        let mut o = objects(level(|_| [6; 4], &[A, B]));
        assert_eq!(found(&mut o, far, 0), Some(A));
        o.level_graph = Some(level(|_| [6; 4], &[A, B, CC]));
        o
    };
    // Within 10⁻⁵: reused; another argument: searched again.
    let mut o = fresh();
    let mut near = far;
    near.radius += 5e-6;
    assert_eq!(found(&mut o, near, 999), Some(A));
    let mut other = far;
    other.radius = 20.0;
    assert_eq!(found(&mut o, other, 999), Some(CC));
    // 1,000 ms later: searched again.
    let mut o = fresh();
    assert_eq!(found(&mut o, far, 999), Some(A));
    assert_eq!(found(&mut o, far, 1_000), Some(CC));
    // Forgotten: searched again.
    let mut o = fresh();
    o.forget_cover(STALKER, Kind::Far).unwrap();
    assert_eq!(found(&mut o, far, 1), Some(CC));
    // The restrictions changed (a default in-restrictor registered):
    // searched again.
    let mut o = fresh();
    o.restrictors
        .register(9, b"fire".to_vec(), 2, around([4.0 * C, 0.0, 4.0 * C]));
    assert_eq!(found(&mut o, far, 1), Some(CC));
}

/// A 0.2 m box restrictor around `at`.
fn around(at: [f32; 3]) -> RestrictorShape {
    RestrictorShape::placed(
        &[Shape::Box([
            [0.2, 0.0, 0.0],
            [0.0, 10.0, 0.0],
            [0.0, 0.0, 0.2],
            [0.0; 3],
        ])],
        at,
        [0.0; 3],
    )
}

#[test]
fn the_restrictions_and_height_filter_the_query() {
    // B raised 4 m above the centre.
    let raised = || {
        let mut level = level(|_| [6; 4], &[]);
        let made = vec![
            CoverPoint {
                position: [0.0, 0.0, 0.0],
                level_vertex: A,
            },
            CoverPoint {
                position: [0.0, 4.0, 4.0 * C],
                level_vertex: B,
            },
        ];
        level.cover_points = Arc::new(CoverPoints::from_points(&level.ai, made));
        objects(level)
    };
    let s = search(Kind::Best, threat(0.0, 300.0, 0.0), COMMON);
    assert_eq!(found(&mut raised(), s, 0), Some(A));
    // A default in-restrictor over A: A is not accessible.
    let mut o = raised();
    o.restrictors
        .register(9, b"fire".to_vec(), 2, around([0.0; 3]));
    assert_eq!(found(&mut o, s, 0), None);
}

#[test]
fn safe_takes_the_cover_nearest_the_safe_direction() {
    // V is the centre, covered toward −x: the safe direction is −x; A
    // lies −x of the threat at the centre, C +x.
    let v = 12;
    let mut o = objects(level(
        |k| if k == v { [15, 0, 0, 0] } else { [0; 4] },
        &[CC, A],
    ));
    let mut j = threat(0.0, 170.0, 0.0);
    j.point = [2.0 * C, 0.0, 2.0 * C];
    let mut s = search(Kind::Safe, j, COMMON);
    s.vertex = Some(v);
    assert_eq!(found(&mut o, s, 0), Some(A));
}

#[test]
fn safe_without_a_vertex_reads_the_level_identifier() {
    // "Vertex −1"'s cover values are the identifier's eighth and ninth
    // bytes, four bits each from the lowest: 0x0F, 0x00 gives 15 toward
    // −x and 0 elsewhere, so the safe direction is −x, as from a vertex
    // covered toward −x: A wins.
    let mut identifier = [0xAA; 16];
    identifier[7] = 0x0F;
    identifier[8] = 0x00;
    let mut o = objects(level_identified(C, identifier, |_| [0; 4], &[CC, A]));
    let mut j = threat(0.0, 170.0, 0.0);
    j.point = [2.0 * C, 0.0, 2.0 * C];
    let mut s = search(Kind::Safe, j, COMMON);
    s.vertex = Some(u32::MAX);
    assert_eq!(found(&mut o, s, 0), Some(A));
    // Covered toward +x instead (the third value): C wins.
    identifier[8] = 0x0F;
    identifier[7] = 0x00;
    let mut o = objects(level_identified(C, identifier, |_| [0; 4], &[CC, A]));
    assert_eq!(found(&mut o, s, 0), Some(CC));
}

#[test]
fn the_value_now_of_one_cover() {
    let mut o = objects(level(|_| [6; 4], &[A, B, CC, D]));
    grouped(&mut o, &[]);
    let j = threat(3.0, 170.0, 3.0);
    // A's value: its cover 6/15 plus 10 (its step test toward the threat).
    let a = corner(&o, A);
    let v = o.cover_value_now(STALKER, j, a, 0).unwrap();
    assert!((v - 10.4).abs() < 1e-5, "{v}");
    let previous = |o: &GameObjects| {
        let s = o.get(STALKER).unwrap().stalker.as_ref().unwrap();
        s.cover_evaluators
            .danger_cover
            .previous
            .map(|c| c.level_vertex)
    };
    assert_eq!(previous(&o), Some(A));
    // C lies within the minimum: skipped, 1,000, no previous result.
    let c = corner(&o, CC);
    assert_eq!(o.cover_value_now(STALKER, j, c, 0), Ok(1_000.0));
    assert_eq!(previous(&o), None);
    // A fresh danger location over A: valued above 1,000, so 1,000 and
    // not taken.
    o.senses.groups.get_mut(&GROUP).unwrap().danger_locations = vec![DangerLocation {
        cover: None,
        position: [0.0; 3],
        start: 0,
        interval: 100_000,
        radius: 5.0,
        mask: u32::MAX,
    }];
    assert_eq!(o.cover_value_now(STALKER, j, a, 1), Ok(1_000.0));
    assert_eq!(previous(&o), None);
}
