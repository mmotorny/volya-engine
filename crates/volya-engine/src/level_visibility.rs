// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The level's camera pass (docs/behavior/visibility-scope.md): its
//! sectors, portals and static visuals (`volya-engine-core::visibility`),
//! its occlusion (`volya-engine-core::occlusion`), the camera's sector, and
//! the latest pass's result, which the dynamic items are tested against
//! (docs/behavior/object-visibility.md 4 – 6).

use std::io;
use std::sync::Arc;

use crate::core::camera::Vec3;
use crate::core::collision::CollisionWorld;
use crate::core::occlusion::{Cached, Occlusion, OcclusionMesh, View};
use crate::core::particles::random::Generator;
use crate::core::visibility::{CameraFrame, CameraSector, PassBuffers, Sectors, triangle_below};
use crate::render::billboards::{
    BillboardDraw, BillboardFrame, BillboardGroup, PackedVertex, QUAD_VERTICES,
};
use crate::render::particles::ParticleVertex;
use volya_engine_formats::level::{Level, Thresholds};

/// A billboard group with its precomputed face normals and bound texture set.
#[derive(Debug)]
struct BillboardEntry {
    group: BillboardGroup,
    normals: [[f32; 3]; 8],
    set: Option<u32>,
}

/// Emits the packed 6-vertex billboard quad for `entry` seen from `eye`,
/// matching [`BillboardGroup::quad`] bit-for-bit without recomputing face
/// normals every frame.
fn quad_packed(entry: &BillboardEntry, eye: [f32; 3], t_a: f32, t_b: f32) -> [PackedVertex; 6] {
    let g = &entry.group;
    let d = [
        g.centre[0] - eye[0],
        g.centre[1] - eye[1],
        g.centre[2] - eye[2],
    ];
    let d2 = (d[0] * d[0] + d[1] * d[1]) + d[2] * d[2];
    let sigma = g.radius / (d2 + 1e-5) * g.coverage;
    let len = d2.sqrt();
    let e = [d[0] / len, d[1] / len, d[2] / len];
    let normals = &entry.normals;
    let w: [f32; 8] = [
        (e[0] * normals[0][0] + e[1] * normals[0][1]) + e[2] * normals[0][2],
        (e[0] * normals[1][0] + e[1] * normals[1][1]) + e[2] * normals[1][2],
        (e[0] * normals[2][0] + e[1] * normals[2][1]) + e[2] * normals[2][2],
        (e[0] * normals[3][0] + e[1] * normals[3][1]) + e[2] * normals[3][2],
        (e[0] * normals[4][0] + e[1] * normals[4][1]) + e[2] * normals[4][2],
        (e[0] * normals[5][0] + e[1] * normals[5][1]) + e[2] * normals[5][2],
        (e[0] * normals[6][0] + e[1] * normals[6][1]) + e[2] * normals[6][2],
        (e[0] * normals[7][0] + e[1] * normals[7][1]) + e[2] * normals[7][2],
    ];
    // Stable ascending insertion sort: equal weights preserve face order.
    let mut order: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    for i in 1..8 {
        let idx = order[i];
        let wi = w[idx];
        let mut j = i;
        while j > 0 && w[order[j - 1]].total_cmp(&wi).is_gt() {
            order[j] = order[j - 1];
            j -= 1;
        }
        order[j] = idx;
    }
    let (f1, f2, f3) = (order[7], order[6], order[5]);
    let beta = (((1.0 - (w[f2] - w[f3]) / (w[f1] - w[f3])) + 1.0) * 0.5 * 255.5)
        .floor()
        .clamp(0.0, 255.0) as u8;
    let alpha = volya_engine_formats::ogf::billboard_fade(sigma, t_a, t_b);
    let scale = -0.5 * g.radius;
    let offset = [e[0] * scale, e[1] * scale, e[2] * scale];
    let (face0, face1) = (&g.faces.faces[f2], &g.faces.faces[f1]);
    let (n0, n1) = (normals[f2], normals[f1]);
    let bytes = |b: [u8; 4]| f32::from_bits(u32::from_le_bytes(b));
    let rgba = |s: [u8; 4]| bytes([s[2], s[1], s[0], s[3]]);
    let corner = |k: usize| -> PackedVertex {
        let (a, b) = (&face0[k], &face1[k]);
        [
            a.position[0] + offset[0],
            a.position[1] + offset[1],
            a.position[2] + offset[2],
            b.position[0] + offset[0],
            b.position[1] + offset[1],
            b.position[2] + offset[2],
            n0[0],
            n0[1],
            n0[2],
            n1[0],
            n1[1],
            n1[2],
            bytes([a.sun, b.sun, alpha, beta]),
            a.uv[0],
            a.uv[1],
            b.uv[0],
            b.uv[1],
            rgba(a.colour),
            rgba(b.colour),
        ]
    };
    let (q0, q1, q2, q3) = (corner(3), corner(0), corner(2), corner(1));
    [q0, q1, q2, q3, q2, q1]
}

/// The camera pass's state for a level's run.
#[derive(Debug)]
pub struct LevelVisibility {
    /// Shared with the level's world ([`crate::level::LevelWorld::sectors`]).
    sectors: Arc<Sectors>,
    occlusion: Occlusion,
    camera: CameraSector,
    frame: CameraFrame,
    /// The pass's working lists, kept with `frame` between frames.
    buffers: PassBuffers,
    /// The latest pass's view and thresholds.
    view: Option<View>,
    thresholds: Option<Thresholds>,
    /// Each visual's static draws (indices of the level's draw items):
    /// those of visual `v` are `draws[starts[v] .. starts[v + 1]]`.
    starts: Vec<u32>,
    draws: Vec<u32>,
    /// The billboard groups (ogf.md 7), each with its texture set (none:
    /// not drawn), and each visual's group (`u32::MAX`: none).
    billboards: Vec<BillboardEntry>,
    billboard_of: Vec<u32>,
    listed_billboards: Vec<(u32, u32, u32)>,
    cell_visuals: Vec<u32>,
    /// The dynamic items' state (object-visibility.md 4, occlusion-tests.md
    /// 5): the level's object instances, and its effect objects by slot.
    pub objects: Vec<Item>,
    pub effects: Vec<Item>,
}

/// A dynamic item's sector and occlusion cache.
#[derive(Clone, Copy, Debug, Default)]
pub struct Item {
    /// Its sector, none until the ray first finds one.
    pub sector: Option<u16>,
    /// The sphere its sector was last found for: a placement since marks it
    /// for a refresh (object-visibility.md 2.3, 4).
    pub at: Option<[f32; 4]>,
    pub cache: Cached,
}

impl Default for LevelVisibility {
    /// A level without sectors: nothing is ever visited.
    fn default() -> Self {
        Self {
            sectors: Arc::default(),
            occlusion: Occlusion::new(None, 0),
            camera: CameraSector::default(),
            frame: CameraFrame::default(),
            buffers: PassBuffers::default(),
            view: None,
            thresholds: None,
            starts: vec![0],
            draws: Vec::new(),
            billboards: Vec::new(),
            billboard_of: Vec::new(),
            listed_billboards: Vec::new(),
            cell_visuals: Vec::new(),
            objects: Vec::new(),
            effects: Vec::new(),
        }
    }
}

impl LevelVisibility {
    /// The sectors of `level`, its occlusion mesh (none without
    /// `level.hom`), the visual of each of its static draws and its
    /// billboard groups by visual.
    pub fn new(
        level: &Level,
        mesh: Option<OcclusionMesh>,
        draw_visuals: impl Iterator<Item = u32>,
        billboards: Vec<(u32, BillboardGroup)>,
    ) -> io::Result<Self> {
        let sectors = Sectors::new(level)?;
        let occlusion = Occlusion::new(mesh, sectors.visual_count());
        let mut by_visual = vec![Vec::new(); sectors.visual_count()];
        for (i, v) in draw_visuals.enumerate() {
            if let Some(d) = by_visual.get_mut(v as usize) {
                d.push(i as u32);
            }
        }
        let mut starts = Vec::with_capacity(by_visual.len() + 1);
        starts.push(0);
        let mut draws = Vec::new();
        for d in by_visual {
            draws.extend(d);
            starts.push(draws.len() as u32);
        }
        let mut billboard_of = vec![u32::MAX; sectors.visual_count()];
        let billboards = (billboards.into_iter().enumerate())
            .map(|(k, (v, g))| {
                if let Some(b) = billboard_of.get_mut(v as usize) {
                    *b = k as u32;
                }
                let normals = std::array::from_fn(|f| g.faces.face_normal(f));
                BillboardEntry {
                    group: g,
                    normals,
                    set: None,
                }
            })
            .collect();
        Ok(Self {
            sectors: Arc::new(sectors),
            occlusion,
            starts,
            draws,
            billboards,
            billboard_of,
            ..Self::default()
        })
    }

    /// The texture set of each billboard group, in the order they were
    /// given ([`LevelVisibility::new`]).
    pub fn set_billboard_sets(&mut self, sets: impl IntoIterator<Item = Option<u32>>) {
        for (b, s) in self.billboards.iter_mut().zip(sets) {
            b.set = s;
        }
    }

    /// The billboard groups.
    pub fn billboard_count(&self) -> usize {
        self.billboards.len()
    }

    /// The billboards of the latest pass's visuals into `out` (ogf.md 7,
    /// 8.2: each listed billboard group's quad for the pass's eye), drawn
    /// set by set, in the pass's order within a set.
    pub fn billboards_into(&mut self, out: &mut BillboardFrame) {
        let vertices = std::sync::Arc::make_mut(&mut out.vertices);
        vertices.clear();
        out.draws.clear();
        let (Some(view), Some(t)) = (self.view.as_ref(), self.thresholds.as_ref()) else {
            return;
        };
        let eye = view.eye;
        let (t_a, t_b) = (t.t_a, t.t_b);
        self.listed_billboards.clear();
        let mut order = 0u32;
        for list in &self.frame.visuals {
            for &v in list {
                if let Some(&k) = self.billboard_of.get(v as usize)
                    && let Some(entry) = self.billboards.get(k as usize)
                    && let Some(set) = entry.set
                {
                    self.listed_billboards.push((set, order, k));
                    order += 1;
                }
            }
        }
        self.listed_billboards
            .sort_unstable_by_key(|&(set, ord, _)| (u64::from(set) << 32) | u64::from(ord));
        vertices.reserve(self.listed_billboards.len() * QUAD_VERTICES);
        for &(set, _, k) in &self.listed_billboards {
            let first = vertices.len() as u32;
            vertices.extend_from_slice(&quad_packed(&self.billboards[k as usize], eye, t_a, t_b));
            match out.draws.last_mut() {
                Some(d) if d.set == set => d.count += QUAD_VERTICES as u32,
                _ => out.draws.push(BillboardDraw {
                    set,
                    first,
                    count: QUAD_VERTICES as u32,
                }),
            }
        }
    }

    /// The static draws of the latest pass's visuals, by draw item (of
    /// `count`).
    pub fn static_draws(&self, count: usize) -> Vec<bool> {
        let mut drawn = Vec::new();
        self.static_draws_into(count, &mut drawn);
        drawn
    }

    /// [`LevelVisibility::static_draws`] into `drawn`, its list kept.
    pub fn static_draws_into(&self, count: usize, drawn: &mut Vec<bool>) {
        if drawn.len() == count {
            drawn.fill(false);
        } else {
            drawn.clear();
            drawn.resize(count, false);
        }
        let starts = &self.starts;
        let draws = &self.draws;
        let out = drawn.as_mut_slice();
        for list in &self.frame.visuals {
            for &v in list {
                let v = v as usize;
                if v + 1 < starts.len() {
                    let s = starts[v] as usize;
                    let e = starts[v + 1] as usize;
                    for &d in &draws[s..e] {
                        if let Some(x) = out.get_mut(d as usize) {
                            *x = true;
                        }
                    }
                }
            }
        }
    }

    /// The static draws a projected-light cell draws for a receiver in
    /// `sector` with query box `min` … `max` (object-projected-light.md
    /// 4.3), by draw item, into `out`.
    pub fn cell_draws(&mut self, sector: u16, min: Vec3, max: Vec3, out: &mut Vec<u32>) {
        self.cell_visuals.clear();
        self.sectors
            .cell_visuals(sector, min, max, &mut self.cell_visuals);
        out.clear();
        for &v in &self.cell_visuals {
            let v = v as usize;
            if v + 1 < self.starts.len() {
                out.extend(&self.draws[self.starts[v] as usize..self.starts[v + 1] as usize]);
            }
        }
    }

    /// The latest pass's thresholds.
    pub fn thresholds(&self) -> Option<&Thresholds> {
        self.thresholds.as_ref()
    }

    /// The sectors, portals and static visual hierarchy.
    pub fn sectors(&self) -> &Arc<Sectors> {
        &self.sectors
    }

    /// The portal's polygon and bounding-sphere centre.
    pub fn portal(&self, portal: u16) -> Option<(&[Vec3], Vec3)> {
        let p = self.sectors.portals.get(usize::from(portal))?;
        Some((self.sectors.polygon(p), p.centre))
    }

    /// The sector and frusta test and the cached occlusion test of a
    /// dynamic item (object-visibility.md 4 – 6.1) with sphere `sphere`
    /// (centre, radius) and lazy world box `bounds`: its sector found again
    /// from the sphere's centre when it moved (kept when none is found),
    /// then skipped without one, when its sector was not visited or the
    /// sphere is outside every frustum it was reached with; only then is
    /// `bounds` evaluated for the cached box test (and returned when seen).
    pub fn item_seen_box(
        &mut self,
        item: &mut Item,
        sphere: [f32; 4],
        bounds: impl FnOnce() -> (Vec3, Vec3),
        collision: &CollisionWorld,
        random: &mut Generator,
    ) -> Option<(Vec3, Vec3)> {
        let centre = [sphere[0], sphere[1], sphere[2]];
        if item.at != Some(sphere) {
            item.at = Some(sphere);
            if let Some(s) = self.sector_of(collision, centre) {
                item.sector = Some(s);
            }
        }
        let sector = item.sector?;
        self.reached(sector, centre, sphere[3])?;
        let (min, max) = bounds();
        self.cached_visible(&mut item.cache, min, max, random)
            .then_some((min, max))
    }

    /// [`LevelVisibility::item_seen_box`] with an already-computed box.
    #[allow(clippy::too_many_arguments)]
    pub fn item_seen(
        &mut self,
        item: &mut Item,
        sphere: [f32; 4],
        min: Vec3,
        max: Vec3,
        collision: &CollisionWorld,
        random: &mut Generator,
    ) -> bool {
        self.item_seen_box(item, sphere, || (min, max), collision, random)
            .is_some()
    }

    /// The camera pass of `view` (visibility-scope.md 1): the camera's
    /// sector found again when it moved (level.md 9.1), then the grid, the
    /// traversal and the static visuals, the tests' values from `random`.
    pub fn camera_pass(
        &mut self,
        view: View,
        thresholds: &Thresholds,
        collision: &CollisionWorld,
        random: &mut Generator,
    ) {
        let sector = self.camera.update(view.eye, &self.sectors, collision);
        (self.sectors).camera_pass_into(
            (sector, &view, thresholds),
            &mut self.occlusion,
            random,
            &mut self.frame,
            &mut self.buffers,
        );
        self.view = Some(view);
        self.thresholds = Some(*thresholds);
    }

    /// The camera's sector, none until one is found (visibility-scope.md 6).
    pub fn camera_sector(&self) -> Option<u16> {
        self.camera.get()
    }

    /// The latest camera pass's result.
    pub fn frame(&self) -> &CameraFrame {
        &self.frame
    }

    /// The sector the downward ray of level.md 9.1 finds from `p`, if any.
    pub fn sector_of(&self, collision: &CollisionWorld, p: Vec3) -> Option<u16> {
        (self.sectors).sector_below(p, triangle_below(collision, p))
    }

    /// The sector and frusta test (object-visibility.md 5): the first
    /// frustum `sector` was reached with in the latest pass that the
    /// sphere is not outside, none when the sector was not visited.
    pub fn reached(&self, sector: u16, centre: Vec3, radius: f32) -> Option<usize> {
        (self.frame.traversal.frusta.get(usize::from(sector))?)
            .iter()
            .position(|f| f.meets(centre, radius))
    }

    /// The cached occlusion test (occlusion-tests.md 5) of the box `min` …
    /// `max` with the item's cache, in the latest pass's view; visible
    /// before any pass.
    pub fn cached_visible(
        &mut self,
        cache: &mut Cached,
        min: Vec3,
        max: Vec3,
        random: &mut Generator,
    ) -> bool {
        let Some(view) = self.view else {
            return true;
        };
        (self.occlusion).cached_visible(cache, min, max, &view, random)
    }

    /// The cached occlusion test (occlusion-tests.md 5) of the box `min` …
    /// `max` with the item's cache, made at `view`: before the frame's
    /// camera pass it projects with the tests' matrix of the previous
    /// drawing and its scan draws the grid early (2.1 step 3).
    pub fn cached_visible_at(
        &mut self,
        view: &View,
        cache: &mut Cached,
        min: Vec3,
        max: Vec3,
        random: &mut Generator,
    ) -> bool {
        (self.occlusion).cached_visible(cache, min, max, view, random)
    }

    /// Runs `f`, the light passes (occlusion-tests.md 4), with occlusion
    /// off.
    pub fn light_passes<R>(&mut self, f: impl FnOnce() -> R) -> R {
        self.occlusion.light_passes(|_| f())
    }
}

/// What the latest camera pass keeps of the level's draws
/// (visibility-scope.md 5, 6): nothing without a camera sector.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// Which pass filled the lists: changes with each pass.
    pub pass: u64,
    /// By draw item: the static draws of the visuals the pass reached.
    pub items: Vec<bool>,
    /// By object instance: those drawn.
    pub objects: Vec<bool>,
    /// The effect objects drawn, in the pass's order.
    pub effects: Vec<usize>,
    /// The portal fade's triangles, each as a quad of its three corners and
    /// the last again (docs/behavior/portal-fade.md 2).
    pub fade: Vec<ParticleVertex>,
    /// The billboards of the billboard groups drawn (ogf.md 7).
    pub billboards: BillboardFrame,
    /// The projected light texture's cells, every slot's as last given
    /// out, and the receivers with their slots (object-projected-light.md
    /// 3, 4).
    pub cells: Vec<std::sync::Arc<crate::projected_light::CellDraw>>,
    pub receivers: Vec<crate::projected_light::ReceiverSlot>,
}

/// The portal fade of the latest pass of `visibility` (portal-fade.md 1 –
/// 3): each entry of the fade list, nearest first from `eye` (equal
/// distances in list order, unestablished), its polygon's fan in the
/// weather's `ambient` colour with the alpha of its measure.
/// Into `out` (cleared first), with `entries` the list's working copy.
pub fn portal_fade_into(
    visibility: &LevelVisibility,
    eye: Vec3,
    ambient: Vec3,
    out: &mut Vec<ParticleVertex>,
    entries: &mut Vec<(f32, u32, u16, f32)>,
) {
    out.clear();
    entries.clear();
    let Some(t) = visibility.thresholds() else {
        return;
    };
    // The binary's conversion: truncation toward zero, +∞ giving 1.
    let byte = |x: f32| -> u32 {
        if x == f32::INFINITY {
            1
        } else {
            (x as i64).clamp(0, 255) as u32
        }
    };
    let [r, g, b] = ambient.map(|a| byte(255.0 * a));
    entries.extend(
        (visibility.frame.traversal.fade.iter().enumerate()).filter_map(|(i, &(p, m))| {
            let (_, c) = visibility.portal(p)?;
            let d = [c[0] - eye[0], c[1] - eye[1], c[2] - eye[2]];
            Some(((d[0] * d[0] + d[1] * d[1]) + d[2] * d[2], i as u32, p, m))
        }),
    );
    // Equal distances in list order, as a stable sort keeps them, without
    // the stable sort's buffer.
    entries.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for &(_, _, p, m) in entries.iter() {
        let Some((polygon, _)) = visibility.portal(p) else {
            continue;
        };
        let a = byte((1.0 - (m - t.t_b) / (t.t_a - t.t_b)) * 255.5);
        let colour = a << 24 | r << 16 | g << 8 | b;
        let corner = |position: Vec3| ParticleVertex {
            position,
            colour,
            uv: [0.0; 2],
        };
        for i in 1..polygon.len().saturating_sub(1) {
            let (v0, v1, v2) = (polygon[0], polygon[i], polygon[i + 1]);
            out.extend([corner(v0), corner(v1), corner(v2), corner(v2)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use volya_engine_formats::ogf::{BillboardVertex as Stored, Billboards};

    #[test]
    fn quad_packed_matches_billboard_group_quad() {
        let faces = std::array::from_fn(|f| {
            let a = f as f32 * std::f32::consts::FRAC_PI_4;
            let (s, c) = a.sin_cos();
            let right = [c, 0.0, -s];
            std::array::from_fn(|k| {
                let (x, y) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][k];
                Stored {
                    position: [x * right[0] + 10.0, y + 2.0, x * right[2] - 5.0],
                    uv: [0.1 * f as f32 + 0.01 * k as f32, 0.2 * k as f32],
                    colour: [10 + f as u8, 20 + k as u8, 30, 200],
                    sun: 40 + (f * 4 + k) as u8,
                }
            })
        });
        let group = BillboardGroup {
            faces: Box::new(Billboards { faces }),
            centre: [10.0, 2.0, -5.0],
            radius: 3.5,
            coverage: 0.85,
        };
        let entry = BillboardEntry {
            normals: std::array::from_fn(|f| group.faces.face_normal(f)),
            group: group.clone(),
            set: Some(0),
        };
        for &[ex, ey, ez] in &[
            [0.0, 2.0, 15.0],
            [25.0, 5.0, -5.0],
            [17.3, -1.5, -18.2],
            [10.0, 20.0, -5.0],
        ] {
            let eye = [ex, ey, ez];
            let got = quad_packed(&entry, eye, 0.08, 0.02);
            let want = group
                .quad(eye, group.measure(eye), 0.08, 0.02)
                .map(|v| v.packed());
            for (g, w) in got.iter().zip(want.iter()) {
                assert_eq!(g.map(f32::to_bits), w.map(f32::to_bits));
            }
        }
    }
}
