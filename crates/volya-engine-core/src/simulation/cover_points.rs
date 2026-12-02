// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's cover points (docs/behavior/level-graph.md 2.4, cited by
//! section): made from the level graph when it is loaded, kept in a
//! quadtree over x–z, and the query of the cover points within a radius
//! (4.3) that every cover search starts from.

use volya_engine_formats::level_ai::{LevelAi, LevelAiLinks};

#[cfg(test)]
mod tests;

/// The storage's fixed sizes (2.4), its nodes the squares above depth
/// *D* (the root included: 58,353 on `l01_escape`, the measured most):
/// what happens beyond them is unestablished (no level comes near).
pub const MAX_NODES: usize = 262_144;
pub const MAX_POINTS: usize = 131_072;

/// A cover point (2.4): its vertex's position and the vertex's number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverPoint {
    pub position: [f32; 3],
    pub level_vertex: u32,
}

/// No child.
const NONE: u32 = u32::MAX;

/// The level's cover points and their tree (2.4), kept compactly (an
/// approved leaner structure, docs/architecture/memory.md): the squares
/// above depth *D* with their four children (an index of `inner`, or of
/// `leaves` one step above *D*), and each list's points together in
/// `points`.
#[derive(Clone, Debug)]
pub struct CoverPoints {
    /// The lists' points, each list's together, newest first.
    points: Vec<CoverPoint>,
    /// The squares above depth *D*, the root first.
    inner: Vec<[u32; 4]>,
    /// The lists: their first point in `points` and their length.
    leaves: Vec<[u32; 2]>,
    /// The root square's centre (x, z) and half size *H*.
    centre: [f32; 2],
    half: f32,
    /// The depth *D*.
    depth: u32,
    /// Whether the storage's sizes were exceeded (unestablished what the
    /// game does then).
    exceeded: bool,
}

/// The storage's sizes were exceeded (2.4): unestablished.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StorageExceeded;

/// The child of a node centred at `c` holding (`x`, `z`) (2.4's side
/// rule): +x when the centre's x is below the point's, likewise in z.
fn side(c: [f32; 2], x: f32, z: f32) -> usize {
    (usize::from(c[0] < x) << 1) | usize::from(c[1] < z)
}

/// The centre of child `k` of a node centred at `c` with half size `h`.
fn child_centre(c: [f32; 2], h: f32, k: usize) -> [f32; 2] {
    let q = h * 0.5;
    let x = if k & 2 != 0 { c[0] + q } else { c[0] - q };
    let z = if k & 1 != 0 { c[1] + q } else { c[1] - q };
    [x, z]
}

impl CoverPoints {
    /// The cover points of the graph `ai` with `links` (2.4).
    pub fn new(ai: &LevelAi, links: &LevelAiLinks) -> Self {
        let n = ai.len().min(links.len()) as u32;
        let valid = |l: u32| l < n;
        let links_of = |k: u32| links.links(k).unwrap_or([u32::MAX; 4]);
        // Pass 1: the candidates.
        let candidate: Vec<bool> = (0..n)
            .map(|k| {
                let cover = links.cover(k).unwrap_or([0; 4]);
                cover != [0; 4] && links_of(k).iter().any(|&l| !valid(l))
            })
            .collect();
        // Pass 2: a missing link in direction d with a missing
        // perpendicular link, or a perpendicular neighbour linked in d to
        // a candidate.
        let is_point = |k: u32| {
            let own = links_of(k);
            (0..4).filter(|&d| !valid(own[d])).any(|d| {
                [(d + 1) % 4, (d + 3) % 4].into_iter().any(|p| {
                    let l = own[p];
                    !valid(l) || {
                        let across = links_of(l)[d];
                        valid(across) && candidate[across as usize]
                    }
                })
            })
        };
        let points: Vec<CoverPoint> = (0..n)
            .filter(|&k| candidate[k as usize] && is_point(k))
            .filter_map(|k| {
                Some(CoverPoint {
                    position: ai.position(k)?,
                    level_vertex: k,
                })
            })
            .collect();
        Self::from_points(ai, points)
    }

    /// The tree of `points` (in the order they are made) over `ai`'s box
    /// and cell size (2.4).
    pub fn from_points(ai: &LevelAi, points: Vec<CoverPoint>) -> Self {
        let h = &ai.header;
        let centre = [
            (h.box_min[0] + h.box_max[0]) * 0.5,
            (h.box_min[2] + h.box_max[2]) * 0.5,
        ];
        let half = (h.box_max[0] - h.box_min[0]).max(h.box_max[2] - h.box_min[2]) * 0.5;
        let m = h.cell_size * 0.5;
        // The logarithm in the x87 unit, the sum stored as single
        // precision, then rounded down.
        let depth = ((f64::from(2.0 * half / m)).log2() + 0.5) as f32;
        let depth = depth.floor().max(0.0) as u32;
        // Made as the game makes them: each point to the head of its
        // square's list.
        let mut inner: Vec<[u32; 4]> = Vec::new();
        let mut lists: Vec<Vec<CoverPoint>> = Vec::new();
        let mut exceeded = points.len() > MAX_POINTS;
        for p in points.into_iter().take(MAX_POINTS) {
            let (x, z) = (p.position[0], p.position[2]);
            if inner.is_empty() && lists.is_empty() {
                if depth == 0 {
                    lists.push(Vec::new());
                } else {
                    inner.push([NONE; 4]);
                }
            }
            let (mut node, mut c, mut hh) = (0usize, centre, half);
            let mut placed = true;
            for level in 0..depth {
                let k = side(c, x, z);
                let mut next = inner[node][k];
                if next == NONE {
                    if level + 1 < depth {
                        if inner.len() >= MAX_NODES {
                            placed = false;
                            break;
                        }
                        next = inner.len() as u32;
                        inner.push([NONE; 4]);
                    } else {
                        next = lists.len() as u32;
                        lists.push(Vec::new());
                    }
                    inner[node][k] = next;
                }
                c = child_centre(c, hh, k);
                hh *= 0.5;
                node = next as usize;
            }
            if !placed {
                exceeded = true;
                break;
            }
            lists[node].push(p);
        }
        // Kept compactly: each list's points together, newest first.
        inner.shrink_to_fit();
        let mut kept = Vec::with_capacity(lists.iter().map(Vec::len).sum());
        let leaves = (lists.into_iter())
            .map(|list| {
                let start = kept.len() as u32;
                kept.extend(list.into_iter().rev());
                [start, kept.len() as u32 - start]
            })
            .collect();
        Self {
            points: kept,
            inner,
            leaves,
            centre,
            half,
            depth,
            exceeded,
        }
    }

    /// The cover points, each list's together, newest first.
    pub fn points(&self) -> &[CoverPoint] {
        &self.points
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The depth *D*.
    pub fn depth(&self) -> u32 {
        self.depth
    }

    /// The storage's node count: the squares above depth *D*.
    pub fn nodes(&self) -> usize {
        self.inner.len()
    }

    /// The bytes held on the heap.
    pub fn heap_bytes(&self) -> usize {
        self.points.capacity() * size_of::<CoverPoint>()
            + self.inner.capacity() * size_of::<[u32; 4]>()
            + self.leaves.capacity() * size_of::<[u32; 2]>()
    }

    /// The cover point query (4.3): the points whose squared x–z distance
    /// to `centre` is at most `radius`², in the order the tree is visited.
    pub fn query(&self, centre: [f32; 3], radius: f32) -> Result<Vec<CoverPoint>, StorageExceeded> {
        if self.exceeded {
            return Err(StorageExceeded);
        }
        let mut found = Vec::new();
        if !(self.inner.is_empty() && self.leaves.is_empty()) {
            self.visit(0, 0, self.centre, self.half, centre, radius, &mut found);
        }
        Ok(found)
    }

    /// Visits node `node` at depth `level` (a list's square at *D*),
    /// centred at `c` with half size `h`.
    #[allow(clippy::too_many_arguments)]
    fn visit(
        &self,
        node: usize,
        level: u32,
        c: [f32; 2],
        h: f32,
        p: [f32; 3],
        rho: f32,
        found: &mut Vec<CoverPoint>,
    ) {
        let (x, z) = (p[0], p[2]);
        if level == self.depth {
            let [start, len] = self.leaves[node];
            for &q in &self.points[start as usize..(start + len) as usize] {
                let (dx, dz) = (q.position[0] - x, q.position[2] - z);
                if dx * dx + dz * dz <= rho * rho {
                    found.push(q);
                }
            }
            return;
        }
        let children = self.inner[node];
        let k = side(c, x, z);
        let (dx, dz) = ((x - c[0]).abs(), (z - c[1]).abs());
        let order: &[usize] = if rho <= dz {
            if rho > dx { &[k, k ^ 2] } else { &[k] }
        } else if rho <= dx {
            &[k, k ^ 1]
        } else if rho * rho <= dx * dx + dz * dz {
            &[k, k ^ 1, k ^ 2]
        } else {
            &[0, 1, 2, 3]
        };
        for &child in order {
            let next = children[child];
            if next != NONE {
                let cc = child_centre(c, h, child);
                self.visit(next as usize, level + 1, cc, h * 0.5, p, rho, found);
            }
        }
    }
}
