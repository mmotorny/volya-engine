// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The patrol path a stalker walks (docs/behavior/character-paths.md 6.4,
//! 6.5; script API X 4.1): what `set_patrol_path` and its siblings set,
//! the choice of the start point and of the next point when one is
//! reached.

use volya_engine_formats::patrol_path::PatrolPath;

use super::Paths;

/// The start types (character-paths.md 6.5; spec N's `patrol` constants).
pub const START: i32 = 0;
/// The number of `patrol.continue`: as a start type, the point with the
/// highest index.
pub const HIGHEST: i32 = 1;
pub const NEAREST: i32 = 2;
pub const CUSTOM: i32 = 3;
pub const NEXT: i32 = 4;
/// The route type `patrol.stop` (6.5 step 3).
pub const STOP: i32 = 0;

/// A draw of the shared generator is at most this (6.5 step 2).
const DRAW_MAX: f32 = 32_767.0;
/// The start point counts as reached at once within this on each axis
/// (6.5).
const AT_START: f32 = 0.1;

/// A fighter's patrol path (X 4.1): indices −1 for "none".
#[derive(Clone, Debug, PartialEq)]
pub struct PatrolState {
    pub name: Option<Vec<u8>>,
    pub start_type: i32,
    pub route_type: i32,
    pub random: bool,
    pub current: i32,
    pub previous: i32,
    pub start: i32,
    /// Marked to be rebuilt.
    pub outdated: bool,
    /// No point was left (6.5 step 3): the path is finished.
    pub finished: bool,
}

impl Default for PatrolState {
    fn default() -> Self {
        PatrolState {
            name: None,
            start_type: 0,
            route_type: 0,
            random: false,
            current: -1,
            previous: -1,
            start: -1,
            outdated: false,
            finished: false,
        }
    }
}

impl PatrolState {
    /// Whether the path is under way (6.5): its start point chosen, and
    /// not out of date since.
    pub fn under_way(&self) -> bool {
        !self.outdated && self.current >= 0
    }

    fn index(i: i32) -> Option<u32> {
        u32::try_from(i).ok()
    }

    /// The current point's index.
    pub fn current(&self) -> Option<u32> {
        Self::index(self.current)
    }
}

/// The start point's choice (6.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Point(u32),
    /// No point: a fatal error.
    None,
    /// What the choice gives is unestablished (a custom start type without
    /// a start point, a start type outside 6.5's table).
    Unestablished,
}

/// The start point of `path` for `state`'s start type, the character at
/// `position` (6.5).
pub fn start_point(
    state: &PatrolState,
    path: &PatrolPath,
    position: [f32; 3],
    paths: &mut dyn Paths,
) -> Start {
    let n = path.points.len() as u32;
    let point = |i: Option<u32>| i.map_or(Start::None, Start::Point);
    match state.start_type {
        START => point((n > 0).then_some(0)),
        HIGHEST => point(n.checked_sub(1)),
        NEAREST => point(nearest(path, position, paths)),
        // TODO(#1871): a custom start without a start point.
        CUSTOM => match PatrolState::index(state.start).filter(|&i| i < n) {
            Some(i) => Start::Point(i),
            None => Start::Unestablished,
        },
        NEXT => {
            let after = PatrolState::index(state.previous).and_then(|p| {
                if p + 1 < n {
                    Some(p + 1)
                } else {
                    linked(path, p, None, state.random, paths)
                }
            });
            point(after.or_else(|| nearest(path, position, paths)))
        }
        _ => Start::Unestablished,
    }
}

/// Whether `position` is within 0.1 m of `point` on each axis: the start
/// point counts as reached at once (6.5).
pub fn at_point(position: [f32; 3], point: [f32; 3]) -> bool {
    (0..3).all(|i| (position[i] - point[i]).abs() <= AT_START)
}

/// The point of `path` nearest `position` (squared 3D distance; the first
/// in index order among equals, ours) whose position is accessible.
fn nearest(path: &PatrolPath, position: [f32; 3], paths: &mut dyn Paths) -> Option<u32> {
    let mut best: Option<(f32, u32)> = None;
    for (i, p) in path.points.iter().enumerate() {
        if !paths.accessible_position(p.position) {
            continue;
        }
        let d: f32 = (0..3).map(|k| (p.position[k] - position[k]).powi(2)).sum();
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, i as u32));
        }
    }
    best.map(|(_, i)| i)
}

/// 6.5 step 2: among the points `from` links to, in stored order, other
/// than `not` and with accessible positions, the first, or with `random`
/// and more than one, the one the shared generator draws by the links'
/// weights.
fn linked(
    path: &PatrolPath,
    from: u32,
    not: Option<u32>,
    random: bool,
    paths: &mut dyn Paths,
) -> Option<u32> {
    let mut candidates = Vec::new();
    for link in path.links.iter().filter(|l| l.from == from) {
        let Some(point) = path.points.get(link.to as usize) else {
            continue;
        };
        if Some(link.to) != not && paths.accessible_position(point.position) {
            candidates.push((link.to, link.weight));
        }
    }
    if random && candidates.len() > 1 {
        let sum: f32 = candidates.iter().map(|c| c.1).sum();
        let r = paths.draw() as f32 * sum / DRAW_MAX;
        let mut running = 0.0;
        for &(to, weight) in &candidates {
            running += weight;
            if running >= r {
                return Some(to);
            }
        }
        // Rounding left the sum short of the draw: the last (ours).
        return candidates.last().map(|c| c.0);
    }
    candidates.first().map(|c| c.0)
}

/// Point `reached` of `path` was reached and its callback called (6.5
/// steps 2 – 4): the next point becomes current, the reached one
/// previous; with none left the path is finished.
pub fn advance(state: &mut PatrolState, path: &PatrolPath, reached: u32, paths: &mut dyn Paths) {
    let previous = PatrolState::index(state.previous);
    let mut next = linked(path, reached, previous, state.random, paths);
    if next.is_none() && state.route_type != STOP {
        next = (path.links.iter())
            .filter(|l| l.from == reached)
            .find(|l| {
                (path.points.get(l.to as usize))
                    .is_some_and(|p| paths.accessible_position(p.position))
            })
            .map(|l| l.to);
    }
    match next {
        Some(next) => {
            state.previous = reached as i32;
            state.current = next as i32;
        }
        None => state.finished = true,
    }
}
