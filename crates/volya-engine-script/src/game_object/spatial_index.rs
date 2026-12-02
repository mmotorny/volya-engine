// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The engine's spatial index of objects (docs/behavior/object-visibility.md
//! 2.3, cited as OV) and its box query in the order a script zone's contact
//! update takes its candidates (script-api-script-and-smart-zones.md 5.2,
//! 5.2.2, cited as SZ): an octree of cubic nodes, each node's entries in
//! the order of their placement.

use std::collections::BTreeMap;

/// A sphere: centre and radius.
pub type Sphere = ([f32; 3], f32);

/// The root's half-extent (OV 2.3).
const ROOT_HALF: f32 = 1024.0;
/// The half-extent below which no entry descends (OV 2.3).
const LEAST_HALF: f32 = 8.0;

#[derive(Clone, Debug)]
struct Node {
    centre: [f32; 3],
    /// The half-extent *h*: the cube is the centre ± *h*.
    half: f32,
    children: [Option<usize>; 8],
    /// Its entries, in the order of their placement (SZ 5.2.2).
    list: Vec<u16>,
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    node: usize,
    /// Its node's size as recorded at its placement (OV 2.3).
    size: f32,
    sphere: Sphere,
}

/// The index: its nodes (the root first, made on first need) and its
/// entries by object id.
#[derive(Clone, Debug, Default)]
pub struct SpatialIndex {
    nodes: Vec<Node>,
    entries: BTreeMap<u16, Entry>,
}

impl SpatialIndex {
    fn root(&mut self) -> usize {
        if self.nodes.is_empty() {
            self.nodes.push(Node {
                centre: [0.0; 3],
                half: ROOT_HALF,
                children: [None; 8],
                list: Vec::new(),
            });
        }
        0
    }

    /// The child `i` of node `n`, made when first needed: its centre is
    /// the node's moved by *h* / 2 along x in the + direction when bit 0 of
    /// `i` is set (− otherwise), along y by bit 1, along z by bit 2.
    fn child(&mut self, n: usize, i: usize) -> usize {
        if let Some(c) = self.nodes[n].children[i] {
            return c;
        }
        let (centre, half) = (self.nodes[n].centre, self.nodes[n].half / 2.0);
        let centre = std::array::from_fn(|k| {
            if i >> k & 1 == 1 {
                centre[k] + half
            } else {
                centre[k] - half
            }
        });
        self.nodes.push(Node {
            centre,
            half,
            children: [None; 8],
            list: Vec::new(),
        });
        let c = self.nodes.len() - 1;
        self.nodes[n].children[i] = Some(c);
        c
    }

    /// Places entry `id` with `sphere` (OV 2.3), at the end of its node's
    /// list; an entry already placed is removed first.
    pub fn place(&mut self, id: u16, sphere: Sphere) {
        self.remove(id);
        let (c, r) = sphere;
        let mut n = self.root();
        let size = if c.iter().all(|v| v.abs() <= ROOT_HALF - r) {
            loop {
                let node = &self.nodes[n];
                let h = node.half;
                if !(h > LEAST_HALF && r < h / 2.0) {
                    break 2.0 * h;
                }
                let i = (0..3)
                    .filter(|&k| c[k] > node.centre[k])
                    .fold(0, |i, k| i | 1 << k);
                n = self.child(n, i);
            }
        } else {
            ROOT_HALF
        };
        self.nodes[n].list.push(id);
        self.entries.insert(
            id,
            Entry {
                node: n,
                size,
                sphere,
            },
        );
    }

    /// Removes entry `id`, keeping the order of its node's other entries.
    pub fn remove(&mut self, id: u16) {
        if let Some(e) = self.entries.remove(&id) {
            self.nodes[e.node].list.retain(|&k| k != id);
        }
    }

    /// Updates entry `id`'s place with `sphere` (OV 2.3): it stays at its
    /// node while the sphere lies within the node's centre ± its recorded
    /// size on every axis, otherwise it is removed and placed again. An
    /// entry not yet placed is placed.
    pub fn update(&mut self, id: u16, sphere: Sphere) {
        let Some(e) = self.entries.get_mut(&id) else {
            self.place(id, sphere);
            return;
        };
        e.sphere = sphere;
        let (c, r) = sphere;
        let n = self.nodes[e.node].centre;
        let size = e.size;
        if !(0..3).all(|k| c[k] - r >= n[k] - size && c[k] + r <= n[k] + size) {
            self.place(id, sphere);
        }
    }

    /// Entry `id`'s recorded sphere, none when it isn't placed.
    pub fn sphere(&self, id: u16) -> Option<Sphere> {
        self.entries.get(&id).map(|e| e.sphere)
    }

    /// The ids of the entries placed.
    pub fn ids(&self) -> impl Iterator<Item = u16> + '_ {
        self.entries.keys().copied()
    }

    /// The entries `keep` keeps whose sphere's box (centre ± radius) meets
    /// the box `centre` ± `half` (inclusive), with their spheres, in the
    /// order of SZ 5.2.2: depth first from the root, at each node whose
    /// box (its centre ± 2 *h*) meets the query box its own entries in
    /// list order, then its children 0 to 7.
    pub fn query(
        &self,
        centre: [f32; 3],
        half: f32,
        keep: impl Fn(u16) -> bool,
    ) -> Vec<(u16, Sphere)> {
        let mut found = Vec::new();
        if !self.nodes.is_empty() {
            self.walk(0, centre, half, &keep, &mut found);
        }
        found
    }

    fn walk(
        &self,
        n: usize,
        centre: [f32; 3],
        half: f32,
        keep: &impl Fn(u16) -> bool,
        found: &mut Vec<(u16, Sphere)>,
    ) {
        let node = &self.nodes[n];
        let meets = |c: [f32; 3], r: f32| (0..3).all(|k| (c[k] - centre[k]).abs() <= r + half);
        if !meets(node.centre, 2.0 * node.half) {
            return;
        }
        for &id in &node.list {
            let sphere = self.entries[&id].sphere;
            if keep(id) && meets(sphere.0, sphere.1) {
                found.push((id, sphere));
            }
        }
        for c in node.children.into_iter().flatten() {
            self.walk(c, centre, half, keep, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(found: &[(u16, Sphere)]) -> Vec<u16> {
        found.iter().map(|&(id, _)| id).collect()
    }

    #[test]
    fn children_in_index_order_each_completely_before_the_next() {
        let mut index = SpatialIndex::default();
        // Child 1 (+x) placed first, child 0 (−x, −y, −z) after: the walk
        // takes child 0's subtree first.
        index.place(1, ([3.0, -3.0, -3.0], 0.5));
        index.place(2, ([-3.0, -3.0, -3.0], 0.5));
        index.place(3, ([-3.0, -3.0, 3.0], 0.5));
        index.place(4, ([-3.5, -3.0, -3.0], 0.5));
        let found = index.query([0.0; 3], 10.0, |_| true);
        assert_eq!(ids(&found), [2, 4, 1, 3]);
    }

    #[test]
    fn a_node_s_own_entries_before_its_children() {
        let mut index = SpatialIndex::default();
        index.place(1, ([-3.0, -3.0, -3.0], 0.5));
        // Radius 600 is not below half of 1024: kept at the root.
        index.place(2, ([0.0; 3], 600.0));
        let found = index.query([0.0; 3], 10.0, |_| true);
        assert_eq!(ids(&found), [2, 1]);
    }

    #[test]
    fn a_moved_entry_goes_to_the_end_of_its_new_node_s_list() {
        let mut index = SpatialIndex::default();
        index.place(1, ([-3.0, -3.0, -3.0], 0.5));
        index.place(2, ([-2.0, -3.0, -3.0], 0.5));
        // Within its node: it keeps its place in the list.
        index.update(1, ([-3.5, -3.0, -3.0], 0.5));
        assert_eq!(ids(&index.query([0.0; 3], 10.0, |_| true)), [1, 2]);
        // Out of its node (the leaf of centre x −8, recorded size 16) and
        // back: placed again, after entry 2.
        index.update(1, ([30.0, -3.0, -3.0], 0.5));
        index.update(1, ([-3.0, -3.0, -3.0], 0.5));
        assert_eq!(ids(&index.query([0.0; 3], 10.0, |_| true)), [2, 1]);
        index.remove(2);
        assert_eq!(ids(&index.query([0.0; 3], 10.0, |_| true)), [1]);
    }

    #[test]
    fn the_query_box_and_the_kind_filter() {
        let mut index = SpatialIndex::default();
        index.place(1, ([5.0, 0.0, 0.0], 1.0));
        index.place(2, ([6.5, 0.0, 0.0], 1.0));
        index.place(3, ([0.0; 3], 1.0));
        // Inclusive: 5 − 1 = 4 meets 0 + 4.
        assert_eq!(ids(&index.query([0.0; 3], 4.0, |_| true)), [3, 1]);
        assert_eq!(ids(&index.query([0.0; 3], 4.0, |id| id != 3)), [1]);
    }

    #[test]
    fn an_entry_outside_the_root_s_cube_is_kept_at_the_root() {
        let mut index = SpatialIndex::default();
        index.place(1, ([1400.0, 0.0, 0.0], 0.5));
        index.place(2, ([1300.0, 0.0, 0.0], 0.5));
        assert_eq!(
            ids(&index.query([1350.0, 0.0, 0.0], 100.0, |_| true)),
            [1, 2]
        );
    }
}
