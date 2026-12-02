// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The detail path (docs/behavior/stalker-movement.md 5): the smooth
//! trajectory laid over the level path, from the stalker's position and
//! direction to the end position: key points (5.2), turn–straight–turn
//! curves between them (5.3) and their points (5.4), each followed
//! through the level graph (docs/behavior/level-graph.md 3.2, 3.3).

use std::f32::consts::TAU;

use volya_engine_formats::level_ai::LevelAi;

use super::TravelEntry;
use crate::simulation::level_graph::LevelGraph;
use crate::simulation::navigation::stacked;

/// A direction this short becomes (0, 1) (5.1).
const SHORT_DIRECTION: f32 = 0.001;
/// How far a start or end position outside its vertex's cell is moved
/// toward the cell's centre (5.1).
const INTO_CELL: f32 = 0.001;
/// The clamp of the cosine at the corner (5.2).
const CORNER_COSINE: f32 = 0.99999;
/// The corner search's precision, a fraction of the way (5.2).
const CORNER_PRECISION: f32 = 0.01;
/// An arc this long or shorter is a single point (5.4).
const SHORT_ARC: f32 = 0.1;
/// Samples per metre and per radian over the turn rate (5.4).
const SAMPLES: f32 = 10.0;
/// Two points nearer than this are at one place (5.4).
const SAME_POINT: f32 = 1e-7;
/// The largest squared x–z distance from the last point to the end
/// position of a path that is used (5.4).
const END_SLACK: f32 = 1e-7;
/// An arc this near a full turn is none (ours: rounding noise of the
/// tangent's angle).
const FULL_TURN_SLACK: f32 = 1e-5;

/// A point of the detail path (5.4): its position (its height its level
/// vertex's plane's), its level vertex and the travel entry of its code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPoint {
    pub position: [f32; 3],
    pub vertex: u32,
    pub entry: TravelEntry,
}

/// The level graph the detail path is built over: its accessibility with
/// the stalker's restrictions' border disabled (character-paths.md 5) and
/// its vertices' order ([`crate::simulation::navigation::packed_order`]).
#[derive(Clone, Copy)]
pub struct Ground<'a> {
    pub graph: LevelGraph<'a>,
    pub order: Option<&'a [u32]>,
}

impl Ground<'_> {
    fn ai(&self) -> &LevelAi {
        self.graph.ai
    }

    /// The vertex whose cell contains `b` followed from vertex `k0` at
    /// `a`: `k0` when its own cell contains `b` (level-graph.md 3.2,
    /// believed: the caller compares first), else the walk to a point.
    fn follow(&self, k0: u32, a: [f32; 3], b: [f32; 3]) -> Option<u32> {
        if self.ai().cell_contains(k0, b) {
            return Some(k0);
        }
        self.graph.walk_to_point(k0, a, b)
    }

    /// Whether `q` is within the level graph's area widened by half a
    /// cell, over a cell that has a level vertex (5.3).
    fn over_vertex(&self, q: [f32; 2]) -> bool {
        let ai = self.ai();
        let p = ai.packed_at([q[0], 0.0, q[1]]);
        p.is_some_and(|p| stacked(ai, self.order, p).next().is_some())
    }

    /// `q` at the height of vertex `k`'s plane.
    fn on_plane(&self, k: u32, q: [f32; 2]) -> [f32; 3] {
        let y = self.ai().plane_height(k, q[0], q[1]).unwrap_or(f32::NAN);
        [q[0], y, q[1]]
    }

    fn centre(&self, k: u32) -> [f32; 2] {
        let v = self.ai().position(k).unwrap_or([f32::NAN; 3]);
        [v[0], v[2]]
    }
}

/// What the detail path is built from (4 step 2, 5.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    /// The stalker's position and its body heading's direction (x–z).
    pub start: [f32; 3],
    pub start_direction: [f32; 2],
    /// The end position and, with the desired direction set, its x–z.
    pub end: [f32; 3],
    pub end_direction: Option<[f32; 2]>,
    /// The level path, from the stalker's vertex to the destination.
    pub level_path: Vec<u32>,
    /// The candidates in candidate order and the fastest allowed one
    /// (5.1, 5.3).
    pub candidates: Vec<TravelEntry>,
    pub fastest: Option<TravelEntry>,
    pub shortest: bool,
}

type V2 = [f32; 2];

fn xz(p: [f32; 3]) -> V2 {
    [p[0], p[2]]
}

fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(a: V2, s: f32) -> V2 {
    [a[0] * s, a[1] * s]
}

fn dot(a: V2, b: V2) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: V2, b: V2) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn length(a: V2) -> f32 {
    dot(a, a).sqrt()
}

/// The direction rotated a quarter turn, the way positive angles turn.
fn perp(a: V2) -> V2 {
    [-a[1], a[0]]
}

fn rotate(a: V2, angle: f32) -> V2 {
    let (s, c) = angle.sin_cos();
    add(scale(a, c), scale(perp(a), s))
}

fn unit(a: V2) -> Option<V2> {
    let l = length(a);
    (l > 0.0).then(|| scale(a, 1.0 / l))
}

/// A direction normalised, (0, 1) when its squared length is below
/// 0.001 (5.1).
fn direction(d: V2) -> V2 {
    if dot(d, d) < SHORT_DIRECTION {
        [0.0, 1.0]
    } else {
        scale(d, 1.0 / length(d))
    }
}

/// A position moved 0.001 m toward the centre of vertex `k`'s cell when
/// the cell does not contain it (5.1).
fn into_cell(ground: &Ground, k: u32, p: [f32; 3]) -> [f32; 3] {
    if ground.ai().in_cell(k, p) {
        return p;
    }
    let Some(d) = unit(sub(ground.centre(k), xz(p))) else {
        return p;
    };
    [p[0] + d[0] * INTO_CELL, p[1], p[2] + d[1] * INTO_CELL]
}

/// A key point: its position and level vertex.
#[derive(Clone, Copy, Debug)]
struct Key {
    position: [f32; 3],
    vertex: u32,
}

/// The key points of 5.2.
fn key_points(ground: &Ground, start: Key, end: Key, path: &[u32]) -> Vec<Key> {
    let ai = ground.ai();
    let mut keys = vec![start];
    let last = path.len() - 1;
    let mut i = 0;
    while i < last {
        let from = *keys.last().expect("a key point");
        let reaches = |j: usize| {
            ground
                .graph
                .walk_to_vertex(from.vertex, from.position, path[j])
        };
        // The farthest vertex the straight walk reaches (ours: the next one
        // when none does).
        let (mut lo, mut hi, mut found) = (i + 1, last, i + 1);
        while lo <= hi {
            let mid = (lo + hi) / 2;
            if reaches(mid) {
                found = mid;
                lo = mid + 1;
            } else {
                hi = mid - 1;
            }
        }
        i = found;
        keys.push(if i == last {
            end
        } else {
            Key {
                position: ai.position(path[i]).unwrap_or([f32::NAN; 3]),
                vertex: path[i],
            }
        });
    }
    if keys.len() == 1 {
        keys.push(end);
    }
    for b in 1..keys.len().saturating_sub(1) {
        let (p, q) = (keys[b - 1], keys[b + 1]);
        let toward_next = slide(ground, p, keys[b], q, q, p);
        let toward_previous = slide(ground, p, keys[b], q, p, q);
        let turn = |k: &Key| {
            let a = unit(sub(xz(k.position), xz(p.position)));
            let b = unit(sub(xz(q.position), xz(k.position)));
            a.zip(b).map_or(f32::NEG_INFINITY, |(a, b)| dot(a, b))
        };
        keys[b] = match (toward_next, toward_previous) {
            (Some(n), Some(v)) => {
                if turn(&v) > turn(&n) {
                    v
                } else {
                    n
                }
            }
            (Some(k), None) | (None, Some(k)) => k,
            (None, None) => keys[b],
        };
    }
    keys
}

/// Corner point `b` between `p` and `q` slid along the line from `along`
/// (one of them) through `b`, toward that line's point equidistant from
/// `p` and `q` (the other being `other`), as far as the lines from `p`
/// and to `q` stay walkable (5.2). `None` when nothing moves.
fn slide(ground: &Ground, p: Key, b: Key, q: Key, along: Key, other: Key) -> Option<Key> {
    let (x, y, bx) = (xz(along.position), xz(other.position), xz(b.position));
    let u = unit(sub(bx, x))?;
    let xy = sub(y, x);
    let l = length(xy);
    if l == 0.0 {
        return None;
    }
    let cos = (dot(u, xy) / l).clamp(-CORNER_COSINE, CORNER_COSINE);
    let target = add(x, scale(u, l / (2.0 * cos)));
    let at = |t: f32| add(bx, scale(sub(target, bx), t));
    let walkable = |c: V2| {
        let c3 = [c[0], b.position[1], c[1]];
        let k = ground.follow(p.vertex, p.position, c3)?;
        ground.follow(k, c3, q.position).map(|_| k)
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    while hi - lo > CORNER_PRECISION {
        let mid = 0.5 * (lo + hi);
        if walkable(at(mid)).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if lo == 0.0 {
        return None;
    }
    let c = at(lo);
    let vertex = walkable(c)?;
    Some(Key {
        position: ground.on_plane(vertex, c),
        vertex,
    })
}

/// A turn–straight–turn curve (5.3).
#[derive(Clone, Copy, Debug)]
struct Curve {
    /// The circles' centres, radii and senses (+1 the way positive angles
    /// turn, −1 the other).
    centres: [V2; 2],
    radii: [f32; 2],
    senses: [f32; 2],
    /// The arcs' angles (unsigned) and the straight piece's ends.
    arcs: [f32; 2],
    ends: [V2; 2],
    time: f32,
}

/// The curves from position `a` in direction `ua` on entry `ea` to `b` in
/// direction `ub` on entry `eb`, in increasing time, `fastest` giving the
/// straight piece's speed (5.3).
fn curves(
    ground: &Ground,
    (a, ua, ea): (V2, V2, TravelEntry),
    (b, ub, eb): (V2, V2, TravelEntry),
    fastest: TravelEntry,
) -> Vec<Curve> {
    let radius = |e: TravelEntry| e.speed / e.path_turn_rate;
    let (r0, r1) = (radius(ea), radius(eb));
    let mut found = Vec::new();
    for s0 in [1.0_f32, -1.0] {
        for s1 in [1.0_f32, -1.0] {
            // A state's circle: its centre lies a radius to its side.
            let c0 = add(a, scale(perp(ua), s0 * r0));
            let c1 = add(b, scale(perp(ub), s1 * r1));
            let d = sub(c1, c0);
            let k = s1 * r1 - s0 * r0;
            let dd = dot(d, d);
            if dd < k * k {
                continue;
            }
            let (t, straight) = if dd == 0.0 {
                (ua, 0.0)
            } else {
                let l = (dd - k * k).sqrt();
                (scale(sub(scale(d, l), scale(perp(d), k)), 1.0 / dd), l)
            };
            let q0 = sub(c0, scale(perp(t), s0 * r0));
            let q1 = sub(c1, scale(perp(t), s1 * r1));
            if !ground.over_vertex(q0) || !ground.over_vertex(q1) {
                continue;
            }
            let arc = |from: V2, to: V2, s: f32| {
                let phi = cross(from, to).atan2(dot(from, to));
                let a = (s * phi).rem_euclid(TAU);
                if a > TAU - FULL_TURN_SLACK { 0.0 } else { a }
            };
            let arcs = [arc(ua, t, s0), arc(t, ub, s1)];
            let time = straight / fastest.speed
                + arcs[0] / ea.path_turn_rate
                + arcs[1] / eb.path_turn_rate;
            found.push(Curve {
                centres: [c0, c1],
                radii: [r0, r1],
                senses: [s0, s1],
                arcs,
                ends: [q0, q1],
                time,
            });
        }
    }
    found.sort_by(|x, y| x.time.total_cmp(&y.time));
    found
}

/// A stretch's points being laid.
struct Points<'g, 'a> {
    ground: &'g Ground<'a>,
    points: Vec<PathPoint>,
    /// Where the laying is and its vertex.
    at: V2,
    vertex: u32,
}

impl Points<'_, '_> {
    /// Appends a point at `q` on vertex `k` with `entry`, without testing
    /// whether it is the previous point's place (5.4).
    fn push(&mut self, q: V2, k: u32, entry: TravelEntry) {
        self.points.push(PathPoint {
            position: self.ground.on_plane(k, q),
            vertex: k,
            entry,
        });
    }

    /// Follows the laying to `q`: whether it stays on the level graph.
    fn follow(&mut self, q: V2) -> bool {
        let a = [self.at[0], 0.0, self.at[1]];
        let Some(k) = self.ground.follow(self.vertex, a, [q[0], 0.0, q[1]]) else {
            return false;
        };
        self.at = q;
        self.vertex = k;
        true
    }

    /// The first arc (5.4), around `centre` (radius `r`, sense `s`)
    /// through `angle` from the laying's place in direction `u`, its points
    /// with `entry`: a short one is a single point at the departure
    /// position, a long one its *n* + 1 samples from there to its tangent
    /// point. The laying ends at the tangent point `tangent`.
    fn first_arc(
        &mut self,
        (centre, r, s): (V2, f32, f32),
        u: V2,
        angle: f32,
        tangent: V2,
        entry: TravelEntry,
    ) -> bool {
        self.push(self.at, self.vertex, entry);
        let l = r * angle;
        if l <= SHORT_ARC {
            return self.follow(tangent);
        }
        let point = |turned: f32| sub(centre, scale(perp(rotate(u, s * turned)), s * r));
        let n = samples(l, angle, entry);
        for i in 1..=n {
            if !self.follow(point(angle * i as f32 / n as f32)) {
                return false;
            }
            self.push(self.at, self.vertex, entry);
        }
        true
    }

    /// The straight piece to `q` (5.4): a point where it crosses into each
    /// next vertex (believed) and one at its end.
    fn straight(&mut self, q: V2, entry: TravelEntry) -> bool {
        let (a, d) = (self.at, sub(q, self.at));
        let q3 = [q[0], 0.0, q[1]];
        if !self.ground.ai().cell_contains(self.vertex, q3) {
            let mut visited = Vec::new();
            let a3 = [a[0], 0.0, a[1]];
            let found = (self.ground.graph)
                .walk_to_point_visiting(self.vertex, a3, q3, |k| visited.push(k));
            let Some(k) = found else {
                return false;
            };
            let half = self.ground.ai().header.cell_size / 2.0;
            for &v in visited.iter().skip(1) {
                let c = self.ground.centre(v);
                let mut enter = 0.0_f32;
                for axis in 0..2 {
                    if d[axis] != 0.0 {
                        let t0 = (c[axis] - half - a[axis]) / d[axis];
                        let t1 = (c[axis] + half - a[axis]) / d[axis];
                        enter = enter.max(t0.min(t1));
                    }
                }
                self.push(add(a, scale(d, enter.clamp(0.0, 1.0))), v, entry);
            }
            self.vertex = k;
        }
        self.at = q;
        self.push(q, self.vertex, entry);
        true
    }

    /// The second arc (5.4), around `centre` (radius `r`, sense `s`)
    /// through `angle` from direction `u` at its tangent point to the
    /// arrival position `to`, its points with `entry`. A short one is a
    /// single point at `to`, left out when the stretch's last point lies
    /// within 10⁻⁷ of it in x, in z and in height (believed: heights are 0
    /// while the path is built, so x and z decide). A long one is sampled
    /// from `to` back toward the tangent point, each sample followed from
    /// the one before, and its *n* samples without the tangent point are
    /// added in reverse order.
    fn second_arc(
        &mut self,
        (centre, r, s): (V2, f32, f32),
        u: V2,
        angle: f32,
        to: Key,
        entry: TravelEntry,
    ) -> bool {
        let arrival = xz(to.position);
        let l = r * angle;
        if l <= SHORT_ARC {
            let same = self.points.last().is_some_and(|p| {
                (p.position[0] - arrival[0]).abs() < SAME_POINT
                    && (p.position[2] - arrival[1]).abs() < SAME_POINT
            });
            if !same {
                self.push(arrival, to.vertex, entry);
            }
            return true;
        }
        let point = |turned: f32| sub(centre, scale(perp(rotate(u, s * turned)), s * r));
        let n = samples(l, angle, entry);
        let mut back = Points {
            ground: self.ground,
            points: Vec::new(),
            at: arrival,
            vertex: to.vertex,
        };
        for i in 0..n {
            if i > 0 && !back.follow(point(angle * (n - i) as f32 / n as f32)) {
                return false;
            }
            back.push(back.at, back.vertex, entry);
        }
        self.points.extend(back.points.into_iter().rev());
        true
    }
}

/// The sample count *n* of an arc of length `l` and angle `angle` (5.4):
/// min(⌊10 *L* + 1.5⌋, ⌊10 |*θ*| / *w* + 1.5⌋), *w* its entry's path turn
/// rate.
fn samples(l: f32, angle: f32, entry: TravelEntry) -> u32 {
    let w = entry.path_turn_rate;
    ((SAMPLES * l + 1.5).floor())
        .min((SAMPLES * angle / w + 1.5).floor())
        .max(1.0) as u32
}

/// The points of one curve from `from` to `to` (5.4), or `None` when it
/// leaves the level graph: the first arc's carry the departure entry's
/// code, the straight piece's the fastest allowed entry's, the second
/// arc's the arrival entry's.
fn lay(
    ground: &Ground,
    curve: &Curve,
    (from, uf, ef): (Key, V2, TravelEntry),
    (to, eb): (Key, TravelEntry),
    fastest: TravelEntry,
) -> Option<Vec<PathPoint>> {
    let mut p = Points {
        ground,
        points: Vec::new(),
        at: xz(from.position),
        vertex: from.vertex,
    };
    let circle = |i: usize| (curve.centres[i], curve.radii[i], curve.senses[i]);
    if !p.first_arc(circle(0), uf, curve.arcs[0], curve.ends[0], ef) {
        return None;
    }
    p.at = curve.ends[0];
    if !p.straight(curve.ends[1], fastest) {
        return None;
    }
    let t = if curve.ends[0] == curve.ends[1] {
        rotate(uf, curve.senses[0] * curve.arcs[0])
    } else {
        unit(sub(curve.ends[1], curve.ends[0])).unwrap_or(uf)
    };
    if !p.second_arc(circle(1), t, curve.arcs[1], to, eb) {
        return None;
    }
    Some(p.points)
}

/// The arrival entry at the end without a desired direction (5.1): speed
/// 0, turn rates 2π and a code no travel entry has. Its turning circle has
/// radius 0, so its arc adds no point (5.4, believed).
pub const STILL_ARRIVAL: TravelEntry = TravelEntry {
    code: 0xffff_ffff,
    speed: 0.0,
    path_turn_rate: TAU,
    body_turn_rate: TAU,
};

/// Builds the detail path of `b` over `ground` (5): its points, or `None`
/// when the build fails.
pub fn build(ground: &Ground, b: &Build) -> Option<Vec<PathPoint>> {
    let (&first, &last) = (b.level_path.first()?, b.level_path.last()?);
    let fastest = b.fastest?;
    if b.candidates.is_empty() {
        return None;
    }
    let start = Key {
        position: into_cell(ground, first, b.start),
        vertex: first,
    };
    let end = Key {
        position: into_cell(ground, last, b.end),
        vertex: last,
    };
    let end_direction = b.end_direction.map(direction).unwrap_or([0.0, 1.0]);
    let keys = key_points(ground, start, end, &b.level_path);
    let still = [STILL_ARRIVAL];
    let mut points: Vec<PathPoint> = Vec::new();
    let mut departure = direction(b.start_direction);
    for i in 0..keys.len() - 1 {
        let (from, to) = (keys[i], keys[i + 1]);
        let final_stretch = i + 2 == keys.len();
        let arrival_direction = if final_stretch {
            end_direction
        } else {
            unit(sub(xz(keys[i + 2].position), xz(to.position))).unwrap_or(departure)
        };
        let arrivals: &[TravelEntry] = if final_stretch && b.end_direction.is_none() {
            &still
        } else {
            &b.candidates
        };
        let mut best: Option<(f32, Vec<PathPoint>)> = None;
        'pairs: for &ea in &b.candidates {
            for &eb in arrivals {
                let found = curves(
                    ground,
                    (xz(from.position), departure, ea),
                    (xz(to.position), arrival_direction, eb),
                    fastest,
                )
                .into_iter()
                .find_map(|c| {
                    let laid = lay(ground, &c, (from, departure, ea), (to, eb), fastest)?;
                    Some((c.time, laid))
                });
                let Some((time, laid)) = found else {
                    continue;
                };
                if best.as_ref().is_none_or(|(t, _)| time < *t) {
                    best = Some((time, laid));
                }
                if !b.shortest {
                    break 'pairs;
                }
            }
        }
        let (_, mut stretch) = best?;
        if !final_stretch {
            // 5.4: a last point at the x–z place of the one before is
            // dropped; the last segment that remains gives the next
            // stretch's departure direction, and that stretch starts at
            // this one's last point.
            let n = stretch.len();
            if n >= 2 && xz_distance(stretch[n - 1].position, stretch[n - 2].position) < SAME_POINT
            {
                stretch.pop();
            }
            let n = stretch.len();
            if n >= 2 {
                let (a, z) = (stretch[n - 2].position, stretch[n - 1].position);
                if let Some(d) = unit(sub(xz(z), xz(a))) {
                    departure = d;
                }
            }
            stretch.pop();
        }
        points.extend(stretch);
    }
    let last_point = points.last()?;
    let d = sub(xz(last_point.position), xz(end.position));
    (dot(d, d) < END_SLACK).then_some(points)
}

fn xz_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    length(sub(xz(a), xz(b)))
}
