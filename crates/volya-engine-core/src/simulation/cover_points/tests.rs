// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

use super::*;
use volya_engine_formats::level_ai::{LevelAiHeader, NO_LINK};

const C: f32 = 0.7;

fn header(width: f32, depth: f32, cell_size: f32, vertex_count: u32) -> LevelAiHeader {
    LevelAiHeader {
        vertex_count,
        cell_size,
        height_range: 10.0,
        box_min: [0.0; 3],
        box_max: [width, 10.0, depth],
        identifier: [0; 16],
    }
}

/// A full grid of `columns` × `rows` vertices, vertex column · rows +
/// row, each linked to the cells beside it except where `cut` (a vertex, a
/// link) says none, with the cover values `cover` gives a vertex.
fn grid(
    columns: u32,
    rows: u32,
    cut: &[(u32, usize)],
    cover: impl Fn(u32) -> [u8; 4],
) -> (LevelAi, LevelAiLinks) {
    let h = header(
        C * (columns - 1) as f32,
        C * (rows - 1) as f32,
        C,
        columns * rows,
    );
    assert_eq!(h.row_length(), rows);
    let vertices: Vec<(u32, u16)> = (0..columns * rows).map(|k| (k, 0)).collect();
    let links: Vec<([u32; 4], [u8; 4])> = (0..columns * rows)
        .map(|k| {
            let (c, r) = (k / rows, k % rows);
            let mut l = [
                if c > 0 { k - rows } else { NO_LINK },
                if r + 1 < rows { k + 1 } else { NO_LINK },
                if c + 1 < columns { k + rows } else { NO_LINK },
                if r > 0 { k - 1 } else { NO_LINK },
            ];
            for &(v, i) in cut {
                if v == k {
                    l[i] = NO_LINK;
                }
            }
            (l, cover(k))
        })
        .collect();
    (LevelAi::new(h, &vertices), LevelAiLinks::new(&links))
}

/// The cover points' vertices, in vertex order.
fn vertices(points: &CoverPoints) -> Vec<u32> {
    let mut v: Vec<u32> = points.points().iter().map(|p| p.level_vertex).collect();
    v.sort_unstable();
    v
}

#[test]
fn corners_with_cover_are_cover_points() {
    // Every vertex of the edge is a candidate; the corners have a missing
    // link beside a missing perpendicular one; the edges' middles have
    // perpendicular neighbours whose links in the same direction are
    // missing too; the centre has all four links.
    let (ai, links) = grid(3, 3, &[], |_| [1, 2, 3, 4]);
    let points = CoverPoints::new(&ai, &links);
    assert_eq!(vertices(&points), [0, 2, 6, 8]);
    let two = points
        .points()
        .iter()
        .find(|p| p.level_vertex == 2)
        .unwrap();
    assert_eq!(two.position, ai.position(2).unwrap());
    // Without cover values nothing is a candidate.
    let (ai, links) = grid(3, 3, &[], |k| if k == 0 { [0; 4] } else { [1; 4] });
    assert_eq!(vertices(&CoverPoints::new(&ai, &links)), [2, 6, 8]);
}

#[test]
fn a_neighbour_linked_to_a_candidate_makes_a_cover_point() {
    // A wall between columns 1 and 2 in row 1: 4 lacks +x, 7 lacks −x.
    let cut = [(4, 2), (7, 0)];
    let only = |set: &'static [u32]| move |k: u32| if set.contains(&k) { [5; 4] } else { [0; 4] };
    let (ai, links) = grid(3, 3, &cut, only(&[4, 7]));
    assert!(CoverPoints::new(&ai, &links).is_empty());
    // 5 (top edge) is a candidate: 7's neighbour 8 links in −x to it.
    let (ai, links) = grid(3, 3, &cut, only(&[4, 5, 7]));
    assert_eq!(vertices(&CoverPoints::new(&ai, &links)), [7]);
}

#[test]
fn the_depth_rounds_the_logarithm() {
    // 2H / m = 1.4 / 0.35 = 4: log₂ 4 + 0.5 rounds down to 2.
    let (ai, links) = grid(3, 3, &[], |_| [1; 4]);
    assert_eq!(CoverPoints::new(&ai, &links).depth(), 2);
    // 2H / m = 4.2 / 0.35 = 12: log₂ 12 + 0.5 = 4.08.
    let (ai, links) = grid(7, 2, &[], |_| [1; 4]);
    assert_eq!(CoverPoints::new(&ai, &links).depth(), 4);
}

fn point(x: f32, z: f32, level_vertex: u32) -> CoverPoint {
    CoverPoint {
        position: [x, 0.0, z],
        level_vertex,
    }
}

#[test]
fn the_query_follows_the_tree() {
    // Box 0 … 4, cell 0.5: root centre (2, 2), H = 2, D = 4.
    let ai = LevelAi::new(header(4.0, 4.0, 0.5, 0), &[]);
    let points = CoverPoints::from_points(
        &ai,
        vec![
            point(0.0, 0.0, 0),
            point(0.0, 4.0, 4),
            point(2.0, 2.0, 12),
            point(4.0, 0.0, 20),
            point(4.0, 4.0, 24),
        ],
    );
    assert_eq!(points.depth(), 4);
    let order = |p: [f32; 3], r: f32| -> Vec<u32> {
        let found = points.query(p, r).unwrap();
        found.iter().map(|p| p.level_vertex).collect()
    };
    // Around the root centre every child in turn: (2, 2) lies on the −x,
    // −z side, after (0, 0) in that child's order.
    assert_eq!(order([2.0, 5.0, 2.0], 10.0), [0, 12, 4, 20, 24]);
    // Only the x–z distance counts; the radius is inclusive.
    assert_eq!(order([4.0, -9.0, 4.0], 0.0), [24]);
    assert_eq!(order([2.0, 0.0, 0.0], 2.0), [0, 12, 20]);
    // The circle reaches the root centre exactly but not past it: the
    // child diagonal to the query's is not visited, so the point at the
    // centre is missed although it lies on the circle.
    assert_eq!(order([2.75, 0.0, 3.0], 1.25), Vec::<u32>::new());
    assert_eq!(order([2.75, 0.0, 3.0], 1.2501), [12]);
}

#[test]
fn a_list_holds_its_points_newest_first() {
    // Two points stacked at one x–z position, made in vertex order.
    let ai = LevelAi::new(header(4.0, 4.0, 0.5, 0), &[]);
    let points = CoverPoints::from_points(
        &ai,
        vec![
            CoverPoint {
                position: [1.0, 0.0, 1.0],
                level_vertex: 3,
            },
            CoverPoint {
                position: [1.0, 2.0, 1.0],
                level_vertex: 7,
            },
        ],
    );
    let found = points.query([1.0, 0.0, 1.0], 0.5).unwrap();
    assert_eq!(
        found.iter().map(|p| p.level_vertex).collect::<Vec<_>>(),
        [7, 3]
    );
}

#[test]
fn beyond_the_storage_the_query_fails() {
    let ai = LevelAi::new(header(4.0, 4.0, 0.5, 0), &[]);
    let points = CoverPoints::from_points(&ai, vec![point(1.0, 1.0, 0); MAX_POINTS + 1]);
    assert_eq!(points.query([1.0, 0.0, 1.0], 1.0), Err(StorageExceeded));
    let points = CoverPoints::from_points(&ai, vec![point(1.0, 1.0, 0); MAX_POINTS]);
    assert_eq!(
        points.query([1.0, 0.0, 1.0], 0.1).unwrap().len(),
        MAX_POINTS
    );
}
