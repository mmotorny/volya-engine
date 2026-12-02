// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Particle effects' platform-free part
//! (docs/behavior/particle-drawing.md sections 4.4 – 7): the batches, their
//! passes and queues, and the frame's vertices and constants as written.

use std::ops::Range;

use crate::Texture;
use crate::world::{Mat4, fog_plane, push_mat};

/// A pass's blending (section 5.2; source / destination factors).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParticleBlend {
    /// `SET`: off.
    Off,
    /// `BLEND`: source alpha / inverse source alpha.
    Alpha,
    /// `ADD`: one / one.
    Add,
    /// `MUL`: destination colour / zero.
    Mul,
    /// `MUL_2X`: destination colour / source colour.
    Mul2x,
    /// `ALPHA-ADD`: source alpha / one.
    AlphaAdd,
}

/// The pixel program and its fixed states (sections 5.2 – 5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParticleProgram {
    /// `particle`, alpha test A · 255 > 200, fog on (`SET`).
    Set,
    /// The portal fade's `portal` and `simple_color` (portal-fade.md 4):
    /// the vertex colour, fog on, no texture.
    Portal,
    /// `particle`, alpha test A · 255 > 0, no fog.
    Blended,
    /// `particle`, no alpha test, no fog (the scripted shaders).
    Plain,
    /// `particle_distort`, no alpha test, no fog.
    Distort,
    /// A glow's `S_SET   ` pass of `effects\glow` (glows.md 6,
    /// static-shading.md 7.5): colour = texel × vertex colour, alpha test
    /// A · 255 > 0, no fog, depth test on, texture clamped with linear
    /// filtering.
    Glow,
    /// `effects\flare`: alpha test A · 255 > 2, depth test off.
    Flare,
    /// The bullet tracers' `S_SET   ` pass of `effects\bullet_tracer`
    /// (bullet-tracers.md 4.7): as [`ParticleProgram::Glow`] with alpha
    /// test A · 255 > 32.
    Tracer,
}

/// Face culling during the effect's draw (section 4.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParticleCull {
    None,
    /// Triangles appearing clockwise on screen are culled.
    Clockwise,
    /// Counter-clockwise ones.
    CounterClockwise,
}

/// Where an effect is drawn in the frame (section 7.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleQueue {
    /// With the non-sorted passes of priorities 0 – 1 (step 1).
    Early,
    /// With the non-sorted passes of priorities 2 – 3 (step 4).
    Late,
    /// The portal fade, after them (portal-fade.md 5).
    Fade,
    /// In the strict-sorted list, back to front (step 5).
    Strict,
    /// In the distortion list, back to front (step 7).
    Distortion,
    /// The glows, after the strict-sorted passes (glows.md section 4).
    Glow,
    /// The bullet tracers, after every step of static-shading.md 10.3
    /// (bullet-tracers.md 3).
    Tracer,
}

/// One pass of an effect's shader.
#[derive(Clone, Debug)]
pub struct ParticlePass {
    pub program: ParticleProgram,
    pub blend: ParticleBlend,
    pub depth_write: bool,
    /// `s_base` clamps (`Texture clamp`); otherwise it wraps.
    pub clamp: bool,
    /// `s_base`.
    pub base: Option<Texture>,
    /// `s_distort`; `None` samples (0, 0, 0, 1) (believed, section 5.3;
    /// TODO(#329)).
    pub distort: Option<Texture>,
}

/// A quad corner: world position, colour (A, R, G, B from the top byte),
/// texture coordinates (section 4.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleVertex {
    pub position: [f32; 3],
    pub colour: u32,
    pub uv: [f32; 2],
}

/// An effect's sprites with one of its passes.
#[derive(Clone, Debug)]
pub struct ParticleBatch {
    pub pass: ParticlePass,
    pub queue: ParticleQueue,
    pub cull: ParticleCull,
    /// |**E** − **C**′|² + 10⁻⁵ (section 7.2).
    pub key: f32,
    /// Four per particle, in the particle list's order.
    pub vertices: Vec<ParticleVertex>,
}

/// Corners stored per sprite quad.
pub(crate) const QUAD_VERTICES: u64 = 4;
/// Bytes of one vertex: position, colour, uv (24, section 4.4).
pub(crate) const VERTEX_BYTES: u64 = 24;
/// Bytes of one sprite quad in the vertex buffer (4 × 24 = 96).
pub(crate) const SPRITE_BYTES: u64 = QUAD_VERTICES * VERTEX_BYTES;
/// Bytes of the particle frame uniform block.
pub(crate) const FRAME_BYTES: u64 = 176;

/// Indices of a sprite: triangles (0, 1, 2) and (3, 2, 1) of its four
/// corners.
pub(crate) const SPRITE_VERTICES: [usize; 6] = [0, 1, 2, 3, 2, 1];

/// The vertex buffer's first size: 21,845 particles' vertices, more than
/// `l01_escape`'s effect objects can hold at once (8,122). Made
/// with the renderer: buffers made with a level's world stay allocated amid
/// the level freed after it and split the wasm heap.
pub(crate) const INITIAL_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey {
    pub(crate) program: ParticleProgram,
    pub(crate) blend: ParticleBlend,
    pub(crate) depth_write: bool,
    pub(crate) cull: ParticleCull,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PassKey {
    pub(crate) pipeline: PipelineKey,
    pub(crate) base_tex_id: u32,
    pub(crate) clamp: bool,
    pub(crate) distort_tex_id: u32,
}

pub(crate) fn pass_key_of(b: &ParticleBatch) -> PassKey {
    PassKey {
        pipeline: PipelineKey {
            program: b.pass.program,
            blend: b.pass.blend,
            depth_write: b.pass.depth_write,
            cull: b.cull,
        },
        base_tex_id: b.pass.base.as_ref().map_or(0, |t| t.gl().id()),
        clamp: b.pass.clamp,
        distort_tex_id: b.pass.distort.as_ref().map_or(0, |t| t.gl().id()),
    }
}

fn clip_point(view_projection: &Mat4, pos: [f32; 3]) -> [f32; 4] {
    let p = [pos[0], pos[1], pos[2], 1.0];
    std::array::from_fn(|i| (0..4).map(|k| p[k] * view_projection[k][i]).sum())
}

/// Whether a sprite's clip-space corners lie wholly outside one plane of the
/// view volume (row vectors; depth 0 … w), by a margin, so it draws no pixel.
fn outside_clip(clip: &[[f32; 4]]) -> bool {
    let margin = |c: &[f32; 4]| 1e-3 * c[3].abs() + 1e-6;
    let all = |f: &dyn Fn(&[f32; 4]) -> bool| clip.iter().all(f);
    all(&|c| c[0] > c[3] + margin(c))
        || all(&|c| c[0] < -c[3] - margin(c))
        || all(&|c| c[1] > c[3] + margin(c))
        || all(&|c| c[1] < -c[3] - margin(c))
        || all(&|c| c[2] > c[3] + margin(c))
        || all(&|c| c[2] < -margin(c))
}

fn is_drawn(b: &ParticleBatch) -> bool {
    let textured = b.pass.base.is_some()
        || matches!(
            b.pass.program,
            ParticleProgram::Distort | ParticleProgram::Portal
        );
    b.vertices.len() >= QUAD_VERTICES as usize && textured
}

/// The batches drawn: those with sprites and, but for a distortion pass,
/// a texture (a normal pass without one is left out, reported where it
/// failed to load).
pub(crate) fn drawn(batches: &[ParticleBatch]) -> Vec<&ParticleBatch> {
    batches.iter().filter(|b| is_drawn(b)).collect()
}

/// Whether `batches` has any drawn batch in [`ParticleQueue::Distortion`].
pub(crate) fn has_distortion(batches: &[ParticleBatch]) -> bool {
    batches
        .iter()
        .any(|b| b.queue == ParticleQueue::Distortion && is_drawn(b))
}

/// The frame's constants ([`FRAME_BYTES`]) for single-pass stereo multiview (or
/// single-view when both matrices match).
pub(crate) fn frame_constants_multiview(
    view_projections: [&Mat4; 2],
    fog: ([f32; 3], f32, f32),
    mip_bias: f32,
) -> Vec<u8> {
    let mut constants = Vec::with_capacity(FRAME_BYTES as usize);
    push_mat(&mut constants, view_projections[0]);
    for v in fog_plane(view_projections[0], fog.1, fog.2) {
        constants.extend_from_slice(&v.to_le_bytes());
    }
    for v in [fog.0[0], fog.0[1], fog.0[2], mip_bias] {
        constants.extend_from_slice(&v.to_le_bytes());
    }
    push_mat(&mut constants, view_projections[1]);
    for v in fog_plane(view_projections[1], fog.1, fog.2) {
        constants.extend_from_slice(&v.to_le_bytes());
    }
    debug_assert_eq!(constants.len(), FRAME_BYTES as usize);
    constants
}

fn clip_half_space(
    poly: &[[f32; 4]; 8],
    len: usize,
    dist: impl Fn(&[f32; 4]) -> f32,
) -> ([[f32; 4]; 8], usize) {
    let mut out = [[0.0; 4]; 8];
    let mut n = 0usize;
    if len == 0 {
        return (out, 0);
    }
    let mut a = poly[len - 1];
    let mut da = dist(&a);
    for &b in &poly[..len] {
        let db = dist(&b);
        if da >= 0.0 {
            out[n] = a;
            n += 1;
        }
        if (da >= 0.0) != (db >= 0.0) {
            let denom = da - db;
            if denom.abs() > 1e-12 {
                let t = (da / denom).clamp(0.0, 1.0);
                out[n] = std::array::from_fn(|i| a[i] + t * (b[i] - a[i]));
                n += 1;
            }
        }
        a = b;
        da = db;
    }
    (out, n)
}

/// Computes the exact 2D screen-space UV bounding rectangle `[u0, v0, u1, v1]`
/// in `[0, 1]²` (picture top-left = `(0, 0)`, bottom-right = `(1, 1)`) of all
/// visible [`ParticleQueue::Distortion`] quads in `batches` under
/// `view_projection` (row vectors, D3D9 depth `0 … w`).
pub(crate) fn distortion_uv(
    batches: &[&ParticleBatch],
    view_projection: &Mat4,
) -> Option<[f32; 4]> {
    let mut u0 = f32::INFINITY;
    let mut v0 = f32::INFINITY;
    let mut u1 = f32::NEG_INFINITY;
    let mut v1 = f32::NEG_INFINITY;
    let mut any = false;

    let mut include_clip = |c: &[f32; 4]| {
        let inv_w = 1.0 / c[3];
        let nx = c[0] * inv_w;
        let ny = c[1] * inv_w;
        let u = nx * 0.5 + 0.5;
        let v = 0.5 - ny * 0.5;
        u0 = u0.min(u);
        v0 = v0.min(v);
        u1 = u1.max(u);
        v1 = v1.max(v);
        any = true;
    };

    for b in batches {
        if b.queue != ParticleQueue::Distortion {
            continue;
        }
        for q in b.vertices.as_chunks::<4>().0 {
            let clip = q.map(|v| clip_point(view_projection, v.position));
            if outside_clip(&clip) {
                continue;
            }
            if clip.iter().all(|c| c[2] >= 0.0 && c[3] > 1e-6) {
                for c in &clip {
                    include_clip(c);
                }
                continue;
            }
            for tri in [[0usize, 1, 2], [3, 2, 1]] {
                let mut poly = [[0.0; 4]; 8];
                poly[0] = clip[tri[0]];
                poly[1] = clip[tri[1]];
                poly[2] = clip[tri[2]];
                let (poly, len) = clip_half_space(&poly, 3, |c| c[2]);
                let (poly, len) = clip_half_space(&poly, len, |c| c[3] - 1e-6);
                for c in &poly[..len] {
                    include_clip(c);
                }
            }
        }
    }

    if !any {
        return None;
    }
    let cu0 = u0.clamp(0.0, 1.0);
    let cv0 = v0.clamp(0.0, 1.0);
    let cu1 = u1.clamp(0.0, 1.0);
    let cv1 = v1.clamp(0.0, 1.0);
    (cu0 < cu1 && cv0 < cv1).then_some([cu0, cv0, cu1, cv1])
}

/// Unions two optional normalized UV rectangles `[u0, v0, u1, v1]`.
pub(crate) fn union_uv(a: Option<[f32; 4]>, b: Option<[f32; 4]>) -> Option<[f32; 4]> {
    match (a, b) {
        (Some([au0, av0, au1, av1]), Some([bu0, bv0, bu1, bv1])) => {
            Some([au0.min(bu0), av0.min(bv0), au1.max(bu1), av1.max(bv1)])
        }
        (Some(r), None) | (None, Some(r)) => Some(r),
        (None, None) => None,
    }
}

/// Expands normalized `uv` (`[u0, v0, u1, v1]` in `[0, 1]²` of `render_size`)
/// by `4` target pixels into an offscreen scissor rectangle `[x, y, w, h]`
/// within `tex_size`, returning `None` when empty or covering `>= 90%` of
/// `tex_size`.
pub(crate) fn target_scissor_rect(
    [u0, v0, u1, v1]: [f32; 4],
    render_size: (u32, u32),
    tex_size: (u32, u32),
) -> Option<[i32; 4]> {
    let (rw, rh) = (render_size.0 as f32, render_size.1 as f32);
    let (tw, th) = (tex_size.0 as i32, tex_size.1 as i32);
    if rw <= 0.0 || rh <= 0.0 || tw <= 0 || th <= 0 || !(u0 < u1 && v0 < v1) {
        return None;
    }
    let x0 = ((u0 * rw).floor() as i32 - 4).clamp(0, tw);
    let y0 = ((v0 * rh).floor() as i32 - 4).clamp(0, th);
    let x1 = ((u1 * rw).ceil() as i32 + 4).clamp(0, tw);
    let y1 = ((v1 * rh).ceil() as i32 + 4).clamp(0, th);
    let (w, h) = (x1 - x0, y1 - y0);
    if w <= 0 || h <= 0 {
        return None;
    }
    let sub_area = u64::try_from(w).unwrap_or(0) * u64::try_from(h).unwrap_or(0);
    let full_area = u64::from(tex_size.0) * u64::from(tex_size.1);
    (sub_area * 10 < full_area * 9).then_some([x0, y0, w, h])
}

/// Partitions `full \ inner` (`[x, y, width, height]` rectangles) into `0..=4`
/// non-overlapping rectangles.
pub(crate) fn complement_rects(full: [i32; 4], inner: [i32; 4]) -> ([[i32; 4]; 4], usize) {
    let [fx, fy, fw, fh] = full;
    let mut out = [[0; 4]; 4];
    if fw <= 0 || fh <= 0 {
        return (out, 0);
    }
    let (fx0, fy0, fx1, fy1) = (fx, fy, fx + fw, fy + fh);
    let [ix, iy, iw, ih] = inner;
    if iw <= 0 || ih <= 0 {
        out[0] = full;
        return (out, 1);
    }
    let cx0 = ix.clamp(fx0, fx1);
    let cy0 = iy.clamp(fy0, fy1);
    let cx1 = (ix + iw).clamp(cx0, fx1);
    let cy1 = (iy + ih).clamp(cy0, fy1);
    if cx0 >= cx1 || cy0 >= cy1 {
        out[0] = full;
        return (out, 1);
    }
    let mut n = 0usize;
    if cy0 > fy0 {
        out[n] = [fx0, fy0, fx1 - fx0, cy0 - fy0];
        n += 1;
    }
    if fy1 > cy1 {
        out[n] = [fx0, cy1, fx1 - fx0, fy1 - cy1];
        n += 1;
    }
    if cx0 > fx0 {
        out[n] = [fx0, cy0, cx0 - fx0, cy1 - cy0];
        n += 1;
    }
    if fx1 > cx1 {
        out[n] = [cx1, cy0, fx1 - cx1, cy1 - cy0];
        n += 1;
    }
    (out, n)
}

/// Per-eye normalized UV bounds `[u0, v0, u1, v1]` of visible
/// [`ParticleQueue::Distortion`] sprites in `batches` (`sizes` per eye;
/// zero-area eyes return `None`), matching `ParticlePrograms::prepare_multiview`'s
/// D3D9 pixel-centre-shifted `view · projection` check.
pub(crate) fn distortion_uv_in_eyes(
    batches: &[ParticleBatch],
    eyes: &[crate::xr::EyeView; 2],
    sizes: [(u32, u32); 2],
) -> [Option<[f32; 4]>; 2] {
    if !has_distortion(batches) {
        return [None, None];
    }
    let drawn = drawn(batches);
    std::array::from_fn(|i| {
        let size = sizes[i];
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        let cam = crate::world::CameraView::from_eye(&eyes[i]);
        let proj = crate::world::d3d9_pixel_centres(&cam.projection, size);
        let vp = crate::world::multiply(&cam.view, &proj);
        distortion_uv(&drawn, &vp)
    })
}

/// Whether any drawn [`ParticleQueue::Distortion`] sprite in `batches` may
/// reach either stereo eye's screen (`sizes` per eye; zero-area eyes skipped),
/// matching `ParticlePrograms::prepare_multiview`'s D3D9 pixel-centre-shifted
/// `view · projection` check.
#[cfg(test)]
pub(crate) fn distortion_visible_in_eyes(
    batches: &[ParticleBatch],
    eyes: &[crate::xr::EyeView; 2],
    sizes: [(u32, u32); 2],
) -> bool {
    distortion_uv_in_eyes(batches, eyes, sizes)
        .iter()
        .any(Option::is_some)
}

/// Builds the static 32-bit index buffer bytes for `quads` sprites, six indices
/// (`[4k, 4k+1, 4k+2, 4k+3, 4k+2, 4k+1]`) per quad.
pub(crate) fn quad_indices(quads: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(quads as usize * SPRITE_VERTICES.len() * 4);
    for k in 0..quads {
        let base = k * QUAD_VERTICES as u32;
        for v in SPRITE_VERTICES {
            out.extend_from_slice(&(base + v as u32).to_le_bytes());
        }
    }
    out
}

/// Appends the four corner vertices of each sprite in `b` to `out` (96 bytes a
/// sprite) and returns the index range (`6` indices per quad) they span.
pub(crate) fn push_sprites(b: &ParticleBatch, out: &mut Vec<u8>) -> Range<u32> {
    let quads = b.vertices.as_chunks::<4>().0;
    out.reserve(quads.len() * SPRITE_BYTES as usize);
    let first_quad = (out.len() as u64 / SPRITE_BYTES) as u32;
    for q in quads {
        for v in q {
            let [px, py, pz] = v.position;
            // A, R, G, B from the top byte to (R, G, B, A) bytes.
            let [a, r, g, bl] = v.colour.to_be_bytes();
            let [u, tv] = v.uv;
            let mut bytes = [0u8; VERTEX_BYTES as usize];
            bytes[0..4].copy_from_slice(&px.to_le_bytes());
            bytes[4..8].copy_from_slice(&py.to_le_bytes());
            bytes[8..12].copy_from_slice(&pz.to_le_bytes());
            bytes[12..16].copy_from_slice(&[r, g, bl, a]);
            bytes[16..20].copy_from_slice(&u.to_le_bytes());
            bytes[20..24].copy_from_slice(&tv.to_le_bytes());
            out.extend_from_slice(&bytes);
        }
    }
    let end_quad = first_quad + quads.len() as u32;
    let per = SPRITE_VERTICES.len() as u32;
    (first_quad * per)..(end_quad * per)
}

#[derive(Clone, Debug)]
pub(crate) struct PlannedDraw<'a> {
    pub(crate) batch: &'a ParticleBatch,
    pub(crate) pass_key: PassKey,
    pub(crate) indices: Range<u32>,
}

/// Whether two adjacent `Strict` draws with no visible static draw between them
/// can coalesce into one indexed draw call.
pub(crate) fn can_coalesce_strict(
    prev_key: &PassKey,
    prev_indices: &Range<u32>,
    next_key: &PassKey,
    next_indices: &Range<u32>,
) -> bool {
    prev_key == next_key && prev_indices.end == next_indices.start
}

/// Groups non-sorted queues (`Early`, `Late`, `Fade`, `Glow`, `Tracer`) by first-seen
/// [`PassKey`], sorts `Strict` and `Distortion` back-to-front (preserving queue
/// order on equal keys), merges consecutive same-pass `Distortion` draws, and
/// packs 4-vertex quads contiguously into `vertex_bytes`.
pub(crate) fn plan_batches<'a>(batches: &[&'a ParticleBatch]) -> (Vec<u8>, Vec<PlannedDraw<'a>>) {
    plan_batches_with(batches, pass_key_of)
}

pub(crate) fn plan_batches_with<'a>(
    batches: &[&'a ParticleBatch],
    key_of: impl Fn(&ParticleBatch) -> PassKey,
) -> (Vec<u8>, Vec<PlannedDraw<'a>>) {
    let total_quads: usize = batches.iter().map(|b| b.vertices.len() / 4).sum();
    let mut vertex_bytes = Vec::with_capacity(total_quads * SPRITE_BYTES as usize);
    let mut next_in_group = vec![u32::MAX; batches.len()];
    let mut groups: [Vec<(PassKey, u32, u32)>; 5] = Default::default();
    let mut strict: Vec<(&'a ParticleBatch, PassKey)> = Vec::new();
    let mut distort: Vec<(&'a ParticleBatch, PassKey)> = Vec::new();

    for (idx, &b) in batches.iter().enumerate() {
        let pk = key_of(b);
        let q = match b.queue {
            ParticleQueue::Early => 0,
            ParticleQueue::Late => 1,
            ParticleQueue::Fade => 2,
            ParticleQueue::Glow => 3,
            ParticleQueue::Tracer => 4,
            ParticleQueue::Strict => {
                strict.push((b, pk));
                continue;
            }
            ParticleQueue::Distortion => {
                distort.push((b, pk));
                continue;
            }
        };
        if let Some((_, _, tail)) = groups[q].iter_mut().find(|(k, _, _)| *k == pk) {
            next_in_group[*tail as usize] = idx as u32;
            *tail = idx as u32;
        } else {
            groups[q].push((pk, idx as u32, idx as u32));
        }
    }

    strict.sort_by(|a, b| b.0.key.total_cmp(&a.0.key));
    distort.sort_by(|a, b| b.0.key.total_cmp(&a.0.key));

    let group_count: usize = groups.iter().map(Vec::len).sum();
    let mut draws = Vec::with_capacity(group_count + strict.len() + distort.len());

    for g in &groups {
        for &(pk, head, _) in g {
            let mut cur = head;
            let first = push_sprites(batches[cur as usize], &mut vertex_bytes);
            let mut end = first.end;
            cur = next_in_group[cur as usize];
            while cur != u32::MAX {
                end = push_sprites(batches[cur as usize], &mut vertex_bytes).end;
                cur = next_in_group[cur as usize];
            }
            draws.push(PlannedDraw {
                batch: batches[head as usize],
                pass_key: pk,
                indices: first.start..end,
            });
        }
    }

    for (b, pk) in strict {
        let indices = push_sprites(b, &mut vertex_bytes);
        draws.push(PlannedDraw {
            batch: b,
            pass_key: pk,
            indices,
        });
    }

    for run in distort.chunk_by(|a, b| a.1 == b.1) {
        let first = push_sprites(run[0].0, &mut vertex_bytes);
        let mut end = first.end;
        for &(b, _) in &run[1..] {
            end = push_sprites(b, &mut vertex_bytes).end;
        }
        draws.push(PlannedDraw {
            batch: run[0].0,
            pass_key: run[0].1,
            indices: first.start..end,
        });
    }

    (vertex_bytes, draws)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xr::{EyeView, FovTangents, Pose, XR_WORLD_NEAR};

    fn quad_sprite(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Vec<ParticleVertex> {
        vec![
            ParticleVertex {
                position: [x0, y1, z],
                colour: 0xFFFF_FFFF,
                uv: [0.0, 0.0],
            },
            ParticleVertex {
                position: [x1, y1, z],
                colour: 0xFFFF_FFFF,
                uv: [1.0, 0.0],
            },
            ParticleVertex {
                position: [x0, y0, z],
                colour: 0xFFFF_FFFF,
                uv: [0.0, 1.0],
            },
            ParticleVertex {
                position: [x1, y0, z],
                colour: 0xFFFF_FFFF,
                uv: [1.0, 1.0],
            },
        ]
    }

    fn distort_batch(vertices: Vec<ParticleVertex>) -> ParticleBatch {
        ParticleBatch {
            pass: ParticlePass {
                program: ParticleProgram::Distort,
                blend: ParticleBlend::Alpha,
                depth_write: false,
                clamp: true,
                base: None,
                distort: None,
            },
            queue: ParticleQueue::Distortion,
            cull: ParticleCull::None,
            key: 1.0,
            vertices,
        }
    }

    fn test_stereo_eyes() -> [EyeView; 2] {
        let near = XR_WORLD_NEAR;
        let far = 20.0;
        [
            EyeView::new(
                Pose {
                    position: [-0.20, 0.0, 0.0],
                    orientation: [0.0, 0.0, 0.0, 1.0],
                },
                FovTangents {
                    left: -1.20,
                    right: 0.80,
                    up: 1.0,
                    down: -1.0,
                },
                near,
                far,
                [0, 0, 64, 64],
            ),
            EyeView::new(
                Pose {
                    position: [0.20, 0.0, 0.0],
                    orientation: [0.0, 0.0, 0.0, 1.0],
                },
                FovTangents {
                    left: -0.80,
                    right: 1.20,
                    up: 1.0,
                    down: -1.0,
                },
                near,
                far,
                [64, 0, 64, 64],
            ),
        ]
    }

    #[test]
    fn distortion_frustum_culling_checks_both_asymmetric_stereo_eyes() {
        let eyes = test_stereo_eyes();
        let sizes = [(64, 64), (64, 64)];

        // Empty list or empty distortion batch is not visible.
        assert!(!distortion_visible_in_eyes(&[], &eyes, sizes));
        assert!(!distortion_visible_in_eyes(
            &[distort_batch(Vec::new())],
            &eyes,
            sizes
        ));

        // Non-distortion batch in front of both eyes does not trigger distortion.
        let mut early = distort_batch(quad_sprite(-0.5, 0.5, -0.5, 0.5, 2.0));
        early.queue = ParticleQueue::Early;
        early.pass.program = ParticleProgram::Portal;
        assert!(!distortion_visible_in_eyes(&[early], &eyes, sizes));

        // Campfire behind the viewer (`z = -3.0`), closer than `near` (`z = 0.02`),
        // beyond `far` (`z = 120.0`), above (`y = 5..6` at `z = 2.0`), below
        // (`y = -6..-5` at `z = 2.0`), or far left/right (`x = ±6..±7` at `z = 2.0`):
        for off_frustum in [
            quad_sprite(-1.0, 1.0, -1.0, 1.0, -3.0),
            quad_sprite(-0.02, 0.02, -0.02, 0.02, 0.02),
            quad_sprite(-1.0, 1.0, -1.0, 1.0, 120.0),
            quad_sprite(-0.5, 0.5, 5.0, 6.0, 2.0),
            quad_sprite(-0.5, 0.5, -6.0, -5.0, 2.0),
            quad_sprite(-7.0, -6.0, -0.5, 0.5, 2.0),
            quad_sprite(6.0, 7.0, -0.5, 0.5, 2.0),
        ] {
            let batches = [distort_batch(off_frustum)];
            assert!(has_distortion(&batches));
            assert!(!distortion_visible_in_eyes(&batches, &eyes, sizes));
        }

        // Visible in front of both eyes (`z = 2.0`):
        assert!(distortion_visible_in_eyes(
            &[distort_batch(quad_sprite(-0.3, 0.3, -0.3, 0.3, 2.0))],
            &eyes,
            sizes,
        ));

        // Visible ONLY in left eye's outward frustum (`x = -2.3..-2.0` at `z = 2.0`:
        // left eye `left = -1.2` reaches `x = -0.2 - 2.4 = -2.6`, while right eye
        // `left = -0.8` stops at `x = +0.2 - 1.6 = -1.4`):
        let left_only = [distort_batch(quad_sprite(-2.3, -2.0, -0.2, 0.2, 2.0))];
        assert!(distortion_visible_in_eyes(&left_only, &eyes, sizes));
        assert!(!distortion_visible_in_eyes(
            &left_only,
            &eyes,
            [(0, 0), (64, 64)]
        ));

        // Visible ONLY in right eye's outward frustum (`x = +2.0..+2.3` at `z = 2.0`):
        let right_only = [distort_batch(quad_sprite(2.0, 2.3, -0.2, 0.2, 2.0))];
        assert!(distortion_visible_in_eyes(&right_only, &eyes, sizes));
        assert_eq!(
            distortion_uv_in_eyes(&right_only, &eyes, sizes).map(|o| o.is_some()),
            [false, true]
        );
        assert!(!distortion_visible_in_eyes(
            &right_only,
            &eyes,
            [(64, 64), (0, 0)]
        ));
    }

    #[test]
    fn distortion_uv_clips_near_plane_straddling_quads_and_partitions_complements() {
        let eyes = test_stereo_eyes();
        let cam = crate::world::CameraView::from_eye(&eyes[0]);
        let proj = crate::world::d3d9_pixel_centres(&cam.projection, (128, 128));
        let vp = crate::world::multiply(&cam.view, &proj);

        // Quad straddling `near = 0.07` (`z = 0.02` behind near, `z = 0.50` in front):
        let straddle = distort_batch(vec![
            ParticleVertex {
                position: [-0.25, 0.15, 0.02],
                colour: 0xFFFF_FFFF,
                uv: [0.0, 0.0],
            },
            ParticleVertex {
                position: [-0.15, 0.15, 0.02],
                colour: 0xFFFF_FFFF,
                uv: [1.0, 0.0],
            },
            ParticleVertex {
                position: [-0.25, -0.05, 0.50],
                colour: 0xFFFF_FFFF,
                uv: [0.0, 1.0],
            },
            ParticleVertex {
                position: [-0.15, -0.05, 0.50],
                colour: 0xFFFF_FFFF,
                uv: [1.0, 1.0],
            },
        ]);
        let uv = distortion_uv(&[&straddle], &vp).expect("near-straddling quad remains visible");
        assert!(uv[0] >= 0.0 && uv[1] >= 0.0 && uv[2] <= 1.0 && uv[3] <= 1.0);
        assert!(uv[0] < uv[2] && uv[1] < uv[3], "{uv:?}");

        // Target scissor expands by 4px and suppresses >=90% coverage:
        assert_eq!(
            target_scissor_rect([0.25, 0.5, 0.5, 0.75], (200, 100), (200, 100)),
            Some([46, 46, 58, 33])
        );
        assert_eq!(
            target_scissor_rect([0.0, 0.0, 0.98, 0.98], (200, 100), (200, 100)),
            None
        );

        // Complement strips partition `full \ inner` with exact area and no overlap:
        let full = [10, 20, 100, 80];
        for inner in [
            [30, 40, 25, 30],
            [10, 20, 100, 80],
            [10, 20, 40, 80],
            [0, 0, 0, 0],
            [200, 200, 10, 10],
        ] {
            let (strips, n) = complement_rects(full, inner);
            let ix0 = inner[0].clamp(10, 110);
            let iy0 = inner[1].clamp(20, 100);
            let ix1 = (inner[0] + inner[2].max(0)).clamp(ix0, 110);
            let iy1 = (inner[1] + inner[3].max(0)).clamp(iy0, 100);
            let inter_area = (ix1 - ix0) * (iy1 - iy0);
            let strip_area: i32 = strips[..n].iter().map(|s| s[2] * s[3]).sum();
            assert_eq!(strip_area + inter_area, 100 * 80, "inner={inner:?}");
            for a in 0..n {
                let [ax, ay, aw, ah] = strips[a];
                assert!(aw > 0 && ah > 0);
                let overlap_inner =
                    ax < ix1 && ix0 < ax + aw && ay < iy1 && iy0 < ay + ah && inter_area > 0;
                assert!(
                    !overlap_inner,
                    "strip {:?} overlaps inner {inner:?}",
                    strips[a]
                );
                for b in (a + 1)..n {
                    let [bx, by, bw, bh] = strips[b];
                    let overlap = ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah;
                    assert!(!overlap, "{:?} overlaps {:?}", strips[a], strips[b]);
                }
            }
        }
    }

    #[test]
    fn indexed_quads_and_pass_batching_preserve_order_and_pack_96_bytes_per_sprite() {
        let idx_bytes = quad_indices(3);
        let indices: Vec<u32> = idx_bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect();
        assert_eq!(
            indices,
            vec![0, 1, 2, 3, 2, 1, 4, 5, 6, 7, 6, 5, 8, 9, 10, 11, 10, 9]
        );

        let tagged_quad = |tag: u8| -> Vec<ParticleVertex> {
            let colour = u32::from_be_bytes([0x80, tag, 0x20, 0x40]);
            quad_sprite(-0.5, 0.5, -0.5, 0.5, f32::from(tag))
                .into_iter()
                .map(|v| ParticleVertex { colour, ..v })
                .collect()
        };
        let make = |queue, key, tex_tag: u32, clamp, tag: u8, count: usize| {
            let mut vertices = Vec::new();
            for c in 0..count {
                vertices.extend(tagged_quad(tag + c as u8));
            }
            (
                ParticleBatch {
                    pass: ParticlePass {
                        program: if queue == ParticleQueue::Distortion {
                            ParticleProgram::Distort
                        } else {
                            ParticleProgram::Blended
                        },
                        blend: ParticleBlend::Alpha,
                        depth_write: false,
                        clamp,
                        base: None,
                        distort: None,
                    },
                    queue,
                    cull: ParticleCull::None,
                    key,
                    vertices,
                },
                tex_tag,
            )
        };

        // Interleaved Early batches (tex 10, 20, 10, 30, 20), Strict batches with equal
        // and distinct keys, and Distortion batches with consecutive and non-consecutive passes:
        let items = [
            make(ParticleQueue::Early, 1.0, 10, true, 1, 1),
            make(ParticleQueue::Early, 1.0, 20, true, 2, 2),
            make(ParticleQueue::Early, 1.0, 10, true, 4, 1),
            make(ParticleQueue::Early, 1.0, 30, false, 5, 1),
            make(ParticleQueue::Early, 1.0, 20, true, 6, 1),
            make(ParticleQueue::Strict, 2.0, 40, true, 10, 1),
            make(ParticleQueue::Strict, 5.0, 40, true, 11, 1),
            make(ParticleQueue::Strict, 5.0, 40, true, 12, 1),
            make(ParticleQueue::Strict, 3.0, 50, true, 13, 1),
            make(ParticleQueue::Distortion, 1.0, 70, true, 20, 1),
            make(ParticleQueue::Distortion, 2.0, 80, true, 21, 1),
            make(ParticleQueue::Distortion, 3.0, 70, true, 22, 1),
            make(ParticleQueue::Distortion, 4.0, 70, true, 23, 1),
        ];
        let refs: Vec<&ParticleBatch> = items.iter().map(|(b, _)| b).collect();
        let key_of = |b: &ParticleBatch| {
            let ptr = std::ptr::from_ref(b);
            let tex_tag = items
                .iter()
                .find(|(item, _)| std::ptr::eq(item, ptr))
                .expect("item in slice")
                .1;
            PassKey {
                pipeline: PipelineKey {
                    program: b.pass.program,
                    blend: b.pass.blend,
                    depth_write: b.pass.depth_write,
                    cull: b.cull,
                },
                base_tex_id: tex_tag,
                clamp: b.pass.clamp,
                distort_tex_id: tex_tag,
            }
        };

        let (vb, planned) = plan_batches_with(&refs, key_of);
        // 14 total quads × 96 bytes = 1,344 bytes (vs 2,016 bytes before).
        assert_eq!(vb.len(), 14 * SPRITE_BYTES as usize);

        // Helper reading the red channel tag of each packed quad in `vb`:
        let quad_tags: Vec<u8> = vb
            .as_chunks::<{ SPRITE_BYTES as usize }>()
            .0
            .iter()
            .map(|q| q[12])
            .collect();

        // Early: 3 draws in first-seen PassKey order [10, 20, 30], intra-group order preserved:
        let early: Vec<&PlannedDraw> = planned
            .iter()
            .filter(|d| d.batch.queue == ParticleQueue::Early)
            .collect();
        assert_eq!(early.len(), 3);
        assert_eq!(early[0].pass_key.base_tex_id, 10);
        assert_eq!(early[0].indices, 0..12);
        assert_eq!(&quad_tags[0..2], &[1, 4]);
        assert_eq!(early[1].pass_key.base_tex_id, 20);
        assert_eq!(early[1].indices, 12..30);
        assert_eq!(&quad_tags[2..5], &[2, 3, 6]);
        assert_eq!(early[2].pass_key.base_tex_id, 30);
        assert_eq!(early[2].indices, 30..36);
        assert_eq!(&quad_tags[5..6], &[5]);

        // Strict: sorted back-to-front [5.0 (tag 11), 5.0 (tag 12), 3.0 (tag 13), 2.0 (tag 10)],
        // equal keys keeping queue order and adjacent same-pass draws contiguous for coalescing:
        let strict: Vec<&PlannedDraw> = planned
            .iter()
            .filter(|d| d.batch.queue == ParticleQueue::Strict)
            .collect();
        assert_eq!(strict.len(), 4);
        assert_eq!(&quad_tags[6..10], &[11, 12, 13, 10]);
        assert!(can_coalesce_strict(
            &strict[0].pass_key,
            &strict[0].indices,
            &strict[1].pass_key,
            &strict[1].indices,
        ));
        assert!(!can_coalesce_strict(
            &strict[1].pass_key,
            &strict[1].indices,
            &strict[2].pass_key,
            &strict[2].indices,
        ));

        // Distortion: sorted back-to-front [4.0 (70), 3.0 (70), 2.0 (80), 1.0 (70)] ->
        // first two merge into 1 draw (70), middle stays separate (80), last stays separate (70):
        let distort: Vec<&PlannedDraw> = planned
            .iter()
            .filter(|d| d.batch.queue == ParticleQueue::Distortion)
            .collect();
        assert_eq!(distort.len(), 3);
        assert_eq!(distort[0].pass_key.distort_tex_id, 70);
        assert_eq!(distort[0].indices, 60..72);
        assert_eq!(distort[1].pass_key.distort_tex_id, 80);
        assert_eq!(distort[1].indices, 72..78);
        assert_eq!(distort[2].pass_key.distort_tex_id, 70);
        assert_eq!(distort[2].indices, 78..84);
        assert_eq!(&quad_tags[10..14], &[23, 22, 21, 20]);
    }
}
