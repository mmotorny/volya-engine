// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Contacts of a shape with the level's static mesh
//! (docs/behavior/physics-contacts.md section 3): the triangles near it and
//! their cache (3.2), the front side, the crossed-triangle records and the
//! push-out contacts (3.3), the ordinary contacts (3.4) and the supports
//! (3.5). A cylinder's ordinary contacts are open (TODO(#1788)): ours stand
//! in.
//! Every contact's normal points from the shape towards the surface: the
//! level is its first geometry (3.1).

use crate::collision::CollisionWorld;
use crate::collision::geometry::{self, Vec3, add, cross, dot, length, scale, sub};
use crate::physics::shell::Shape;

use super::cylinder::{self, RIM_LIMIT};
use super::{Bounds, RawContact, support};

/// A geometry's velocity term per axis (3.2).
const VELOCITY_REACH: f32 = 0.04;
/// A box's margin (3.2).
const BOX_MARGIN: f32 = 0.01;
/// The fetched box is the query box grown by this (3.2).
const FETCH_GROWTH: f32 = 1.3;
/// Ordinary contacts need room for this many more (3.3).
const ORDINARY_ROOM: usize = 10;
/// A candidate's normal makes an angle below 135° with the reference
/// normals of the slots that held records (3.3).
const SECOND_RECORD_DOT: f32 = -0.707_106_77;
/// Cross axes must be this much better to be chosen (3.4).
const CROSS_AXIS_FACTOR: f32 = 1.05;

/// A crossed-triangle record (3.3): the triangle the centre crossed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    pub triangle: u32,
}

/// A geometry's state between its collisions with the level (3.2, 3.3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelState {
    /// The centre at the end of its last collision with the level; none
    /// when made (stored as −∞).
    pub previous: Option<Vec3>,
    /// The box the kept triangles were fetched with, and the triangles.
    fetched: Option<Bounds>,
    triangles: Vec<u32>,
    /// The first and second record.
    pub records: [Option<Record>; 2],
    /// Scratch lists kept empty outside [`collide`] so `PartialEq` sees only
    /// persistent state while avoiding per-step heap allocations: the
    /// triangles in front (3.3) and the sphere's marks (3.4).
    in_front: Vec<u32>,
    marked_edges: Vec<(u32, u32)>,
    marked_vertices: Vec<u32>,
}

impl LevelState {
    /// Whether it holds a crossed-triangle record (2.3, item 6).
    pub fn inside(&self) -> bool {
        self.records.iter().any(Option::is_some)
    }

    /// The rest pass's emptying of the cached data (physics-world.md 4.4):
    /// the kept triangles (our reading of "level-contact data").
    pub fn clear(&mut self) {
        self.fetched = None;
        self.triangles = Vec::new();
    }
}

/// A contact with the level: the library's contact (the level first) and
/// its triangle, whose material it carries (2.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelContact {
    pub contact: RawContact,
    pub triangle: u32,
}

/// 3.2: the query box's half extents of `shape` moving at `velocity` (none
/// for a geometry without a body).
pub fn query_reach(shape: &Shape, velocity: Option<Vec3>) -> Vec3 {
    let v = velocity.unwrap_or([0.0; 3]);
    let mut e = super::reach(shape);
    if let Shape::Box { .. } = shape {
        e = e.map(|x| x + BOX_MARGIN);
    }
    std::array::from_fn(|i| e[i] + VELOCITY_REACH * v[i].abs())
}

/// 3.3: a slot during a collision: its triangle (none: bound +∞), its
/// bound, its reference normal and whether it held a record at the start.
#[derive(Clone, Copy)]
struct Slot {
    triangle: Option<u32>,
    bound: f32,
    reference: Vec3,
    held: bool,
}

impl Slot {
    const EMPTY: Self = Self {
        triangle: None,
        bound: f32::INFINITY,
        reference: [0.0; 3],
        held: false,
    };
}

/// 3.2 – 3.4: the contacts of `shape` (world space) moving at `velocity`
/// with the level's mesh, at most `room` of them, its `state` kept from
/// collision to collision; appended to `out`.
pub fn collide(
    world: &CollisionWorld,
    shape: &Shape,
    velocity: Option<Vec3>,
    state: &mut LevelState,
    room: usize,
    out: &mut Vec<LevelContact>,
) {
    let centre = shape.centre();
    let e = query_reach(shape, velocity);
    let query = (sub(centre, e), add(centre, e));
    // 3.2: fetch again when there is no previous centre, or the query box
    // is not inside the box last fetched.
    let inside_fetched = state
        .fetched
        .is_some_and(|(lo, hi)| (0..3).all(|k| lo[k] <= query.0[k] && query.1[k] <= hi[k]));
    if state.previous.is_none() || !inside_fetched {
        let grown = scale(e, FETCH_GROWTH);
        let fetched = (sub(centre, grown), add(centre, grown));
        state.triangles.clear();
        world.query(fetched.0, fetched.1, &mut state.triangles);
        state.fetched = Some(fetched);
    }
    // 3.3, step 1: no previous centre is one stored as −∞.
    let has_previous = state.previous.is_some();
    let previous = state.previous.unwrap_or([f32::NEG_INFINITY; 3]);
    // Step 2: the kept records, their bounds and reference normals.
    let mut slots = [Slot::EMPTY; 2];
    for (slot, record) in slots.iter_mut().zip(state.records.iter_mut()) {
        let Some(r) = *record else {
            continue;
        };
        slot.held = true;
        let c = world.corners(r.triangle);
        let Some(f) = geometry::front_normal(&c) else {
            *record = None;
            continue;
        };
        slot.reference = f;
        let d = distance(f, c[0], centre);
        if d < 0.0 {
            slot.triangle = Some(r.triangle);
            slot.bound = support(shape, f) - d;
        } else {
            *record = None;
        }
    }
    let inside = state.inside();
    // Step 3.
    let mut crossing = false;
    let mut in_front = std::mem::take(&mut state.in_front);
    in_front.clear();
    let start = out.len();
    let mut marks = Marks {
        edges: std::mem::take(&mut state.marked_edges),
        vertices: std::mem::take(&mut state.marked_vertices),
    };
    marks.edges.clear();
    marks.vertices.clear();
    // Step 4.
    for &t in &state.triangles {
        let c = world.corners(t);
        let rel = c.map(|p| sub(p, centre));
        if !meets_query_box(&rel, e) {
            continue;
        }
        // A degenerate triangle has no front normal: it gives nothing
        // (our reading).
        let Some(f) = geometry::front_normal(&c) else {
            continue;
        };
        let d = distance(f, c[0], centre);
        // In front: `d ≥ 0` or not a number.
        if d >= 0.0 || d.is_nan() {
            if out.len() - start + ORDINARY_ROOM <= room {
                if !inside && !(crossing && has_previous) {
                    ordinary(shape, &c, f, d, world.triangle(t), t, &mut marks, out);
                }
                if !has_previous {
                    in_front.push(t);
                }
            }
            continue;
        }
        let d_previous = dot(f, previous) - dot(f, c[0]);
        if d_previous < 0.0 && !inside {
            continue;
        }
        if !meets_closer(&rel, e) {
            continue;
        }
        let centre_within = within(centre, &c, f);
        let s = support(shape, f);
        if inside {
            crossing = true;
        } else if !has_previous {
            crossing |= centre_within && s > -d;
        } else if !crossing {
            let k = d_previous / (d - d_previous);
            let x = sub(previous, scale(sub(centre, previous), k));
            crossing = within(x, &c, f);
        }
        let which = if centre_within { 0 } else { 1 };
        let p = f64::from(s) - f64::from(d);
        let turned = slots
            .iter()
            .all(|o| !o.held || dot(f, o.reference) > SECOND_RECORD_DOT);
        if p < f64::from(slots[which].bound) && turned {
            let slot = &mut slots[which];
            slot.triangle = Some(t);
            slot.bound = p as f32;
            slot.reference = f;
        }
    }
    // Step 5: the records and push-out contacts, only with the crossing
    // mark.
    if crossing {
        let behind = |t: u32, plane: &[Vec3; 3], f: Vec3| {
            world
                .corners(t)
                .iter()
                .any(|&v| dot(f, v) - dot(f, plane[0]) <= 0.0)
        };
        let mut first = false;
        if let Some(t) = slots[0].triangle {
            let c = world.corners(t);
            let f = geometry::front_normal(&c).expect("a slot's triangle has a normal");
            let abandoned = !has_previous
                && in_front.iter().any(|&u| {
                    let cu = world.corners(u);
                    geometry::front_normal(&cu).is_some_and(|g| within(centre, &cu, g))
                        && behind(u, &c, f)
                });
            if !abandoned {
                let at = out.len();
                push_out(shape, f, distance(f, c[0], centre), t, room, out);
                first = out.len() > at;
                if first {
                    out.drain(start..at);
                }
                state.records[0] = first.then_some(Record { triangle: t });
            }
        }
        if let Some(t) = slots[1].triangle {
            let c = world.corners(t);
            let f = geometry::front_normal(&c).expect("a slot's triangle has a normal");
            let ended = !has_previous && in_front.iter().any(|&u| behind(u, &c, f));
            let count = out.len() - start;
            if !ended && count + ORDINARY_ROOM < room {
                let at = out.len();
                let limit = if first { room - count } else { room };
                push_out(shape, f, distance(f, c[0], centre), t, limit, out);
                let second = out.len() > at;
                if second && !first {
                    out.drain(start..at);
                }
                state.records[1] = second.then_some(Record { triangle: t });
            }
        }
    }
    in_front.clear();
    marks.edges.clear();
    marks.vertices.clear();
    state.in_front = in_front;
    state.marked_edges = marks.edges;
    state.marked_vertices = marks.vertices;
    // Step 6.
    state.previous = Some(centre);
}

/// 3.3: the signed distance `f·p − f·v0` of `p` from the plane through `v0`
/// with front normal `f`.
fn distance(f: Vec3, v0: Vec3, p: Vec3) -> f32 {
    dot(f, p) - dot(f, v0)
}

/// 3.3: whether the line through `x` along `t`'s front normal `f` meets
/// the triangle, its edges included.
fn within(x: Vec3, t: &[Vec3; 3], f: Vec3) -> bool {
    (0..3).all(|k| {
        let m = cross(f, sub(t[(k + 1) % 3], t[k]));
        dot(t[k], m) <= dot(x, m)
    })
}

/// 3.2: whether a triangle (its vertices `rel` minus the centre) passes
/// the query box's test (half extents `e`): the world axes, ends included,
/// and its plane, strictly.
fn meets_query_box(rel: &[Vec3; 3], e: Vec3) -> bool {
    let reaches =
        (0..3).all(|i| rel.iter().any(|v| v[i] >= -e[i]) && rel.iter().any(|v| v[i] <= e[i]));
    if !reaches {
        return false;
    }
    let [a, b, c] = *rel;
    let m = cross(sub(b, a), sub(c, b));
    let r: f32 = (0..3).map(|i| m[i].abs() * e[i]).sum();
    let s = -dot(m, a);
    -r < s && s < r
}

/// 3.3: the closer test: 3.2's, and the nine axes `world axis × edge`
/// (ends included).
fn meets_closer(rel: &[Vec3; 3], e: Vec3) -> bool {
    if !meets_query_box(rel, e) {
        return false;
    }
    let edges = [
        sub(rel[1], rel[0]),
        sub(rel[2], rel[1]),
        sub(rel[0], rel[2]),
    ];
    (0..3).all(|i| {
        let mut axis = [0.0; 3];
        axis[i] = 1.0;
        edges.iter().all(|&edge| {
            let l = cross(axis, edge);
            let p = rel.map(|v| dot(v, l));
            let rho: f32 = (0..3).map(|j| e[j] * l[j].abs()).sum();
            p[0].max(p[1]).max(p[2]) >= -rho && p[0].min(p[1]).min(p[2]) <= rho
        })
    })
}

/// 3.3: the push-out contacts of a record with front normal `f`, the
/// centre at `d` from its plane: normal −f, depth s(f) − d when not
/// negative.
fn push_out(
    shape: &Shape,
    f: Vec3,
    d: f32,
    triangle: u32,
    limit: usize,
    out: &mut Vec<LevelContact>,
) {
    if limit == 0 {
        return;
    }
    let depth = support(shape, f) - d;
    if depth < 0.0 {
        return;
    }
    let normal = scale(f, -1.0);
    let mut emit = |position| {
        out.push(LevelContact {
            contact: RawContact {
                position,
                normal,
                depth,
            },
            triangle,
        });
    };
    match *shape {
        Shape::Sphere { centre, radius } => emit(sub(centre, scale(f, radius))),
        Shape::Box {
            axes,
            centre,
            half_size,
        } => {
            let mut vertices: [Vec3; 8] = std::array::from_fn(|i| {
                (0..3).fold(centre, |p, k| {
                    let s = if i >> k & 1 == 0 { -1.0 } else { 1.0 };
                    add(p, scale(axes[k], s * half_size[k]))
                })
            });
            vertices.sort_by(|a, b| dot(*b, normal).total_cmp(&dot(*a, normal)));
            for &v in vertices.iter().take(3.min(limit)) {
                emit(v);
            }
        }
        // Up to 3 on its rim: the point furthest along the normal (4.3's
        // rim point, our reading) and, when `|c| ≤ 0.70710677`, the two
        // turned ±120° from it (believed, 3.4).
        Shape::Cylinder { .. } => {
            let c = super::cylinder_of(shape).expect("a cylinder");
            let (k, cap, h0, h2) = c.rim(normal);
            emit(k);
            if cylinder::dot(c.a, normal).abs() <= RIM_LIMIT {
                for (p, _, _) in c
                    .turned(cap, h0, h2)
                    .into_iter()
                    .take(limit.saturating_sub(1))
                {
                    emit(p);
                }
            }
        }
    }
}

/// The edges and vertices a sphere's contacts have used (3.4).
struct Marks {
    edges: Vec<(u32, u32)>,
    vertices: Vec<u32>,
}

/// 3.4: a shape's ordinary contacts with a triangle `t` (vertex indices
/// `v`) with front normal `f`, its centre at `d ≥ 0` in front.
#[allow(clippy::too_many_arguments)]
fn ordinary(
    shape: &Shape,
    t: &[Vec3; 3],
    f: Vec3,
    d: f32,
    v: [u32; 3],
    triangle: u32,
    marks: &mut Marks,
    out: &mut Vec<LevelContact>,
) {
    match *shape {
        Shape::Sphere { centre, radius } => {
            if let Some(contact) = sphere(centre, radius, t, f, d, v, marks) {
                out.push(LevelContact { contact, triangle });
            }
        }
        Shape::Box {
            axes,
            centre,
            half_size,
        } => cuboid(centre, axes, half_size, t, f, d, triangle, out),
        Shape::Cylinder { .. } => cylinder_on(shape, t, f, d, triangle, out),
    }
}

/// 3.4: a cylinder's ordinary contacts with a triangle, whose rules are
/// open (TODO(#957)). Ours, as 4.3's box face: the rim point furthest into
/// the plane and, when the axis lies within 45° of the normal, the two
/// turned ±120° from it, each where it lies behind the plane over the
/// triangle, at its own depth, the normal into the mesh.
fn cylinder_on(
    shape: &Shape,
    t: &[Vec3; 3],
    f: Vec3,
    d: f32,
    triangle: u32,
    out: &mut Vec<LevelContact>,
) {
    if support(shape, f) - d < 0.0 {
        return;
    }
    let c = super::cylinder_of(shape).expect("a cylinder");
    let normal = scale(f, -1.0);
    let (k, cap, h0, h2) = c.rim(normal);
    let mut test_point = |p: Vec3| {
        let depth = dot(sub(t[0], p), f);
        let on = sub(p, scale(f, -depth));
        if depth >= 0.0 && inside_triangle(on, t, f) {
            out.push(LevelContact {
                contact: RawContact {
                    position: p,
                    normal,
                    depth,
                },
                triangle,
            });
        }
    };
    test_point(k);
    let along = cylinder::dot(c.a, normal);
    if (1.0 - along * along).max(0.0).sqrt() < RIM_LIMIT {
        for (p, _, _) in c.turned(cap, h0, h2) {
            test_point(p);
        }
    }
}

fn sphere(
    centre: Vec3,
    r: f32,
    t: &[Vec3; 3],
    f: Vec3,
    d: f32,
    v: [u32; 3],
    marks: &mut Marks,
) -> Option<RawContact> {
    if r - d < 0.0 {
        return None;
    }
    let contact = |u: Vec3, depth: f32| RawContact {
        position: sub(centre, scale(u, r)),
        normal: scale(u, -1.0),
        depth,
    };
    let projected = sub(centre, scale(f, d));
    if inside_triangle(projected, t, f) {
        return Some(contact(f, r - d));
    }
    let edges = [(0, 1), (1, 2), (2, 0)];
    // A marked edge: its neighbour of consistent winding used it.
    if edges
        .iter()
        .any(|&(a, b)| marks.edges.contains(&(v[b], v[a])))
    {
        return None;
    }
    let towards = |q: Vec3| {
        let off = sub(centre, q);
        let l = length(off);
        let u = if l > 0.0 {
            scale(off, 1.0 / l)
        } else {
            [0.0, 1.0, 0.0]
        };
        (u, r - l)
    };
    for &(a, b) in &edges {
        let q = closest_on_segment(centre, t[a], t[b]);
        let (u, depth) = towards(q);
        if depth >= 0.0 {
            if !marks.edges.contains(&(v[a], v[b])) {
                marks.edges.push((v[a], v[b]));
            }
            return Some(contact(u, depth));
        }
    }
    if v.iter().any(|i| marks.vertices.contains(i)) {
        return None;
    }
    for k in 0..3 {
        let (u, depth) = towards(t[k]);
        if depth >= 0.0 {
            if !marks.vertices.contains(&v[k]) {
                marks.vertices.push(v[k]);
            }
            return Some(contact(u, depth));
        }
    }
    None
}

/// Whether `p`, in the plane of `t` (normal `f`), lies inside it.
fn inside_triangle(p: Vec3, t: &[Vec3; 3], f: Vec3) -> bool {
    (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), f) >= 0.0)
}

fn closest_on_segment(p: Vec3, a: Vec3, b: Vec3) -> Vec3 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 <= 0.0 {
        return a;
    }
    let s = (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0);
    add(a, scale(ab, s))
}

/// 3.4: a box's separating-axis test against a triangle and its contacts.
#[allow(clippy::too_many_arguments)]
fn cuboid(
    centre: Vec3,
    axes: [Vec3; 3],
    h: Vec3,
    t: &[Vec3; 3],
    f: Vec3,
    d: f32,
    triangle: u32,
    out: &mut Vec<LevelContact>,
) {
    // Code 0: the front normal.
    let mut best = (h[0] * dot(axes[0], f).abs()
        + h[1] * dot(axes[1], f).abs()
        + h[2] * dot(axes[2], f).abs())
        - d;
    if best < 0.0 {
        return;
    }
    let mut normal = scale(f, -1.0);
    let mut code = 0;
    let mut point = None;
    let rel = t.map(|p| sub(p, centre));
    // Codes 1 – 9: a box axis with the triangle's vertex nearest the centre
    // along it, when all three lie on one side.
    for k in 0..3 {
        let p = rel.map(|q| dot(q, axes[k]));
        if !(p.iter().all(|&x| x > 0.0) || p.iter().all(|&x| x < 0.0)) {
            continue;
        }
        let j = (0..3)
            .min_by(|&a, &b| p[a].abs().total_cmp(&p[b].abs()))
            .unwrap_or(0);
        let depth = h[k] - p[j].abs();
        if depth < 0.0 {
            return;
        }
        if depth < best {
            best = depth;
            normal = scale(axes[k], p[j].signum());
            code = 1 + 3 * k + j;
            point = Some(t[j]);
        }
    }
    // Codes 10 – 18: a box axis crossed with an edge, chosen only where its
    // contact point exists.
    for k in 0..3 {
        for m in 0..3 {
            let (w, e) = (t[m], sub(t[(m + 1) % 3], t[m]));
            let Some(a) = geometry::normalize(cross(axes[k], e)) else {
                continue;
            };
            let p = rel.map(|q| dot(q, a));
            let radius: f32 = (0..3).map(|i| h[i] * dot(axes[i], a).abs()).sum();
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            if lo > radius || hi < -radius {
                return;
            }
            // The deeper side's overlap, the axis pointing from the box
            // towards the triangle (`σ`, the triangle's side).
            let (depth, sign) = if radius - lo < hi + radius {
                (radius - lo, 1.0)
            } else {
                (hi + radius, -1.0)
            };
            if depth * CROSS_AXIS_FACTOR < best
                && let Some(q) = cross_point(centre, axes, h, k, scale(a, sign), w, e)
            {
                best = depth;
                normal = scale(a, sign);
                code = 10 + 3 * k + m;
                point = Some(q);
            }
        }
    }
    if dot(normal, f) > 0.0 {
        return;
    }
    let mut emit = |position, depth| {
        out.push(LevelContact {
            contact: RawContact {
                position,
                normal,
                depth,
            },
            triangle,
        })
    };
    if code > 0 {
        if let Some(p) = point {
            emit(p, best);
        }
        return;
    }
    // Code 0: the vertex deepest along the normal, then three more along
    // its edges, each at its own depth, kept when not negative.
    let tk: [f32; 3] = std::array::from_fn(|k| -dot(axes[k], normal) * 2.0 * h[k]);
    let q = tk.map(f32::abs);
    let sigma = tk.map(|x| if x <= 0.0 { 1.0 } else { -1.0 });
    let v = (0..3).fold(centre, |p, k| add(p, scale(axes[k], sigma[k] * h[k])));
    let along = |k: usize, x: Vec3| sub(x, scale(axes[k], sigma[k] * 2.0 * h[k]));
    let d = best;
    let more = if q[1] <= q[0] {
        if q[2] <= q[0] {
            [
                (along(1, v), d - q[1]),
                (along(2, v), d - q[2]),
                (along(1, along(2, v)), (d - q[2]) - q[1]),
            ]
        } else {
            [
                (along(1, v), d - q[1]),
                (along(0, v), d - q[0]),
                (along(1, along(0, v)), (d - q[0]) - q[1]),
            ]
        }
    } else if q[2] <= q[1] {
        [
            (along(0, v), d - q[0]),
            (along(2, v), d - q[2]),
            (along(0, along(2, v)), (d - q[2]) - q[0]),
        ]
    } else {
        [
            (along(0, v), d - q[0]),
            (along(1, v), d - q[1]),
            (along(0, along(1, v)), (d - q[1]) - q[0]),
        ]
    };
    emit(v, d);
    for (p, depth) in more {
        if depth >= 0.0 {
            emit(p, depth);
        }
    }
}

/// 3.4, codes 10 – 18: the contact point of box axis `k` and the triangle's
/// edge from `w` along `e`, the cross axis `l` signed towards the triangle:
/// the edge's point closest to the box edge's line, when it lies on both.
fn cross_point(
    centre: Vec3,
    axes: [Vec3; 3],
    h: Vec3,
    k: usize,
    l: Vec3,
    w: Vec3,
    e: Vec3,
) -> Option<Vec3> {
    let b = [(k + 1) % 3, (k + 2) % 3].into_iter().fold(centre, |p, i| {
        let s = if dot(axes[i], l) >= 0.0 { 1.0 } else { -1.0 };
        add(p, scale(axes[i], s * h[i]))
    });
    let g = sub(w, b);
    let a = axes[k];
    let (ae, ee) = (dot(a, e), dot(e, e));
    let den = ee - ae * ae;
    if den == 0.0 {
        return None;
    }
    let inv = 1.0 / den;
    let (ag, eg) = (dot(a, g), dot(e, g));
    let tau = (ag * ae - eg) * inv;
    let u = (eg * ae - ag * ee) * inv;
    ((0.0..=1.0).contains(&tau) && (-h[k]..=h[k]).contains(&u)).then(|| add(w, scale(e, tau)))
}
