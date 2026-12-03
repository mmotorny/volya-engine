// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A level's static world on WebGL 2 (docs/behavior/static-shading.md): `level.geom`'s vertex and index
//! buffers uploaded as stored, the level's index ranges rebased at upload
//! (WebGL 2 has no base vertex), one vertex array per (vertex layout,
//! vertex buffer, index buffer), the per-draw records in a texture, and
//! shared or object draws batched instanced through an instance-stepped
//! `u32` record buffer (`@location(6)`, repointed per batch).

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::rc::Rc;

use volya_engine_formats::level_geom::{GeomBuffer, GeomLayout, GeomSource, Layout, LevelGeom};

use crate::gl::{
    self, Attribute, Blend as GlBlend, Buffer, BufferKind, Consts as C, Depth, Filter, FrontFace,
    Gl, Owner, RasterState, SamplerDesc, TexFormat, VertexArray, VertexFormat, Wrap,
};
use crate::sky::{SkyPrograms, SkyResources, SkyTextures};
use crate::{Renderer, Target, Texture};

use super::{KeptChunk, NEAREST, link_with, points, units};

pub use crate::shared::world::*;

/// Attributes of `level.geom`'s light-mapped layout.
const LIGHT_MAPPED: [Attribute; 6] = [
    attribute(0, VertexFormat::Float32x3, 0),
    attribute(1, VertexFormat::Unorm8x4, 12),
    attribute(2, VertexFormat::Unorm8x4, 16),
    attribute(3, VertexFormat::Unorm8x4, 20),
    attribute(4, VertexFormat::Sint16x2, 24),
    attribute(5, VertexFormat::Sint16x2, 28),
];
/// The vertex-lit layout's.
const VERTEX_LIT: [Attribute; 6] = [
    attribute(0, VertexFormat::Float32x3, 0),
    attribute(1, VertexFormat::Unorm8x4, 12),
    attribute(2, VertexFormat::Unorm8x4, 16),
    attribute(3, VertexFormat::Unorm8x4, 20),
    attribute(4, VertexFormat::Unorm8x4, 24),
    attribute(5, VertexFormat::Sint16x2, 28),
];
/// The trees' layout's.
const TREE: [Attribute; 5] = [
    attribute(0, VertexFormat::Float32x3, 0),
    attribute(1, VertexFormat::Unorm8x4, 12),
    attribute(2, VertexFormat::Unorm8x4, 16),
    attribute(3, VertexFormat::Unorm8x4, 20),
    attribute(4, VertexFormat::Sint16x4, 24),
];
/// The objects' models' (model-shading.md 1).
const MODEL: [Attribute; 3] = [
    attribute(0, VertexFormat::Sint16x4, 0),
    attribute(1, VertexFormat::Unorm8x4, 8),
    attribute(2, VertexFormat::Sint16x2, 12),
];
/// Each instanced draw's record (`record` / `draw` in world.wgsl), stepped per
/// instance from [`WorldPrograms::instances`].
const INSTANCE_RECORD: gl::VertexLayout = gl::VertexLayout {
    stride: 4,
    instanced: true,
    attributes: &[attribute(6, VertexFormat::Uint32, 0)],
};
/// Initial capacity (in `u32` draw indices) of [`WorldPrograms::instances`].
const INITIAL_INSTANCE_RECORDS: u64 = 16_384;

/// Each level vertex's draw (`id` in world.wgsl), from a buffer of its own.
const ID: gl::VertexLayout = gl::VertexLayout {
    stride: 4,
    instanced: false,
    attributes: &[attribute(7, VertexFormat::Uint32, 0)],
};

pub(crate) const fn attribute(location: u32, format: VertexFormat, offset: u32) -> Attribute {
    Attribute {
        location,
        format,
        offset,
    }
}

/// The vertex buffer layout a program reads.
fn vertex_layout(layout: VertexLayout) -> &'static gl::VertexLayout {
    const fn level(attributes: &'static [Attribute]) -> gl::VertexLayout {
        gl::VertexLayout {
            stride: 32,
            instanced: false,
            attributes,
        }
    }
    const L: gl::VertexLayout = level(&LIGHT_MAPPED);
    const V: gl::VertexLayout = level(&VERTEX_LIT);
    const T: gl::VertexLayout = level(&TREE);
    const M: gl::VertexLayout = gl::VertexLayout {
        stride: MODEL_VERTEX_BYTES as u32,
        instanced: false,
        attributes: &MODEL,
    };
    match layout {
        VertexLayout::Level(Layout::LightMapped) => &L,
        VertexLayout::Level(Layout::Tree) => &T,
        VertexLayout::Model => &M,
        _ => &V,
    }
}

/// The world's units: its records, a surface's maps, base and detail, the
/// light passes' textures.
fn world_unit(binding: (u32, u32)) -> u32 {
    match binding {
        (0, 1) => units::RECORDS,
        (0, 2) => units::BONES,
        (1, 0) => units::SECOND,
        (1, 1) => units::HEMI,
        (1, 2) => units::ENV,
        (2, 0) => units::BASE,
        (2, 1) => units::DETAIL,
        (1, 6) => units::LIGHT_MAP,
        (1, 7) => units::LIGHT_ATT,
        (1, 9) => units::PROJECTOR,
        _ => units::OTHER,
    }
}

/// The objects' render matrices' texture of `rows` rows.
fn bone_texture(gl: &Gl, rows: u32) -> gl::Texture {
    gl.texture(
        TexFormat::Rgba32Float,
        BONES_PER_ROW * BONE_TEXELS,
        rows,
        1,
        false,
    )
}

fn world_point(binding: (u32, u32)) -> u32 {
    match binding {
        (1, 5) => points::LIGHT,
        _ => points::WORLD,
    }
}

/// Source alpha / inverse source alpha for colour and alpha alike: Direct3D
/// 9 applies the colour factors to alpha too.
pub(crate) const ALPHA_BLENDING: GlBlend = GlBlend {
    color: (C::SRC_ALPHA, C::ONE_MINUS_SRC_ALPHA, C::FUNC_ADD),
    alpha: (C::SRC_ALPHA, C::ONE_MINUS_SRC_ALPHA, C::FUNC_ADD),
};

/// The same factors and addition for colour and alpha.
pub(crate) const fn blend(src: u32, dst: u32) -> GlBlend {
    GlBlend {
        color: (src, dst, C::FUNC_ADD),
        alpha: (src, dst, C::FUNC_ADD),
    }
}

/// Depth test less-or-equal, with or without writes.
pub(crate) const fn less_equal(write: bool) -> Option<Depth> {
    Some(Depth {
        compare: C::LEQUAL,
        write,
    })
}

/// Section 4.4: s_base / s_detail wrap, anisotropic (linear min/mag/mip
/// with anisotropy); s_lmap wrap, linear; s_hemi clamp, linear, no mip.
/// The maximum anisotropy and the mip bias are those in force
/// (texture-quality-filtering.md 9; [`WorldPrograms::set_anisotropy`]).
const LINEAR_WRAPPED: SamplerDesc = SamplerDesc {
    mag: Filter::Linear,
    min: Filter::Linear,
    mip: Filter::Linear,
    wrap: [Wrap::Repeat; 3],
    anisotropy: 1,
    top_level: false,
};

/// Reusable per-pass batching buffers, cleared each world pass so encoding
/// allocates nothing on the heap in steady state.
#[derive(Default)]
struct WorldScratch {
    instances: Vec<u32>,
    multi_counts: Vec<i32>,
    multi_offsets: Vec<i32>,
    early: Vec<StaticBatch>,
    late: Vec<StaticBatch>,
    /// The first-person list (hud-first-person-model.md 5.3).
    first_person: Vec<StaticBatch>,
    light_passes: Vec<(u32, bool, std::ops::Range<u32>)>,
    light_batches: Vec<LightBatch>,
    /// Temporary `(range_start, range_end, draw_index, surface)` run buffer.
    run: Vec<(u32, u32, u32, u32)>,
}

/// Programs and samplers shared by every world.
pub(crate) struct WorldPrograms {
    /// [`Renderer::set_unblended_trees`].
    unblended_trees: bool,
    /// By their entry points.
    programs: HashMap<(&'static str, &'static str), gl::Program>,
    /// s_base, s_lmap, s_hemi.
    samplers: [gl::Sampler; 3],
    /// The records' (read with `textureLoad`).
    nearest: gl::Sampler,
    white: gl::Texture,
    white_cube: gl::Texture,
    /// Dynamic `u32` draw-record indices for instanced static, object and light batches.
    instances: RefCell<Buffer>,
    scratch: RefCell<WorldScratch>,
    /// The light passes (dynamic-lights.md 6): their programs, the
    /// attenuation sampler and the constants (one slot per pass).
    light_programs: HashMap<LightProgram, gl::Program>,
    light_programs_mv: Option<HashMap<LightProgram, gl::Program>>,
    light_sampler: gl::Sampler,
    light_constants: Buffer,
    light_slots: u64,
    /// The sky's programs (sky.md).
    pub(crate) sky: SkyPrograms,
    /// The projected light texture (object-projected-light.md 2).
    projector: Projector,
    /// The frame constants of the first-person list
    /// (hud-first-person-model.md 5.3).
    first_person_frame: Buffer,
}

/// The projected light texture, its depth buffer and its cells' frame
/// constants (one slot per cell drawn in a frame).
struct Projector {
    texture: gl::Texture,
    framebuffer: gl::Framebuffer,
    constants: Buffer,
    /// The world the cells were drawn for and each slot's version drawn.
    drawn: RefCell<(Option<std::rc::Weak<Inner>>, Vec<u64>)>,
}

/// Bytes between two cells' constants: past the frame's, a multiple of
/// WebGL's uniform offset alignment (at most 256 on every implementation:
/// documented, OpenGL ES 3.0's maximum).
const CELL_SLOT: u64 = 512;

/// Element 4's states (object-projected-light.md 4.4): no blending, depth
/// test less-or-equal with writes, the usual back-face culling.
const CELL_RASTER: RasterState = RasterState {
    blend: None,
    depth: less_equal(true),
    cull: Some(C::BACK),
    front_face: FrontFace::Cw,
    color_mask: [true; 4],
};

/// The light passes' programs, of the vertex stages `entry` names.
fn light_programs(
    gl: &Gl,
    entry: fn(LightProgram) -> &'static str,
) -> HashMap<LightProgram, gl::Program> {
    LightProgram::ALL
        .iter()
        .map(|&p| {
            let program = link_with(gl, "world", entry(p), "fs_light", world_unit, world_point);
            (p, program)
        })
        .collect()
}

impl WorldPrograms {
    /// Links the light passes' and the sky's multiview programs once (the
    /// first stereo frame).
    pub(crate) fn link_multiview(&mut self, gl: &Gl) {
        if self.light_programs_mv.is_none() {
            self.light_programs_mv = Some(light_programs(gl, LightProgram::entry_point_mv));
        }
        self.sky.link_multiview(gl);
    }

    pub(crate) fn new(gl: &Gl, unblended_trees: bool) -> Self {
        let white = gl.texture(TexFormat::Rgba8, 1, 1, 1, false);
        gl.write_texture(&white, 0, 0, 0, 0, 1, 1, &mut [255; 4]);
        let white_cube = gl.texture(TexFormat::Rgba8, 1, 1, 1, true);
        for face in 0..6 {
            gl.write_texture(&white_cube, 0, face, 0, 0, 1, 1, &mut [255; 4]);
        }
        let light_programs = light_programs(gl, LightProgram::entry_point);
        Self {
            unblended_trees,
            programs: HashMap::new(),
            samplers: [
                gl.sampler(SamplerDesc {
                    anisotropy: Filtering::default().anisotropy,
                    ..LINEAR_WRAPPED
                }),
                gl.sampler(LINEAR_WRAPPED),
                gl.sampler(SamplerDesc {
                    mip: Filter::Nearest,
                    wrap: [Wrap::Clamp; 3],
                    top_level: true,
                    ..LINEAR_WRAPPED
                }),
            ],
            nearest: gl.sampler(NEAREST),
            white,
            white_cube,
            instances: RefCell::new(gl.buffer(BufferKind::Dynamic, INITIAL_INSTANCE_RECORDS * 4)),
            scratch: RefCell::new(WorldScratch::default()),
            light_programs,
            light_programs_mv: None,
            // dynamic-lights.md 6.2: s_lmap and s_att clamp, linear, the
            // first level only.
            light_sampler: gl.sampler(SamplerDesc {
                mag: Filter::Linear,
                min: Filter::Linear,
                mip: Filter::Nearest,
                wrap: [Wrap::Clamp; 3],
                anisotropy: 1,
                top_level: true,
            }),
            light_constants: gl.owning(Owner::Lights, || {
                gl.buffer(BufferKind::Uniform, LIGHT_SLOTS * LIGHT_SLOT)
            }),
            light_slots: LIGHT_SLOTS,
            sky: SkyPrograms::new(gl),
            projector: {
                let size = PROJECTOR_SIZE;
                let texture = gl.texture(TexFormat::Rgba8, size, size, 1, false);
                let depth = gl.texture(TexFormat::Depth32Float, size, size, 1, false);
                Projector {
                    framebuffer: gl.framebuffer(Some(&texture), Some(&depth)),
                    texture,
                    drawn: RefCell::new((None, vec![0; RECEIVER_SLOTS as usize])),
                    constants: gl.buffer(
                        BufferKind::Uniform,
                        crate::shared::world::RECEIVER_SLOTS as u64 * CELL_SLOT,
                    ),
                }
            },
            first_person_frame: gl.buffer(BufferKind::Uniform, FRAME_BYTES),
        }
    }

    /// The program of a cell's draws of surfaces with `program`
    /// (object-projected-light.md 4.4), none for the classes without
    /// element 4.
    fn cell_program(&mut self, gl: &Gl, program: Program) -> Option<gl::Program> {
        let entry = program.cell_entry_points()?;
        Some(
            self.programs
                .entry(entry)
                .or_insert_with(|| {
                    gl.owning(Owner::Renderer, || {
                        link_with(gl, "world", entry.0, entry.1, world_unit, world_point)
                    })
                })
                .clone(),
        )
    }

    /// s_base / s_detail's sampler, and the anisotropic samplers of the
    /// sky, at the maximum anisotropy in force.
    pub(crate) fn set_anisotropy(&mut self, gl: &Gl, anisotropy: u16) {
        self.samplers[0] = gl.sampler(SamplerDesc {
            anisotropy,
            ..LINEAR_WRAPPED
        });
        self.sky.set_anisotropy(gl, anisotropy);
    }

    /// Uploads `records` (`u32` draw indices) to the dynamic instance buffer,
    /// growing it under `Owner::Renderer` if needed, and returns the buffer.
    fn upload_instances(&self, gl: &Gl, records: &[u32]) -> Buffer {
        let bytes = (records.len() as u64) * 4;
        if bytes > self.instances.borrow().size() {
            let cap = (records.len() as u64)
                .next_power_of_two()
                .max(INITIAL_INSTANCE_RECORDS)
                * 4;
            tracing::info!(bytes = cap, "render.grow_instances");
            *self.instances.borrow_mut() =
                gl.owning(Owner::Renderer, || gl.buffer(BufferKind::Dynamic, cap));
        }
        let buf = self.instances.borrow().clone();
        if !records.is_empty() {
            gl.write_buffer(&buf, 0, bytemuck::cast_slice(records));
        }
        buf
    }

    /// Room for `passes` light passes' constants, grown as needed.
    fn light_room(&mut self, gl: &Gl, passes: u64) {
        if passes <= self.light_slots {
            return;
        }
        self.light_slots = passes.next_power_of_two();
        self.light_constants = gl.owning(Owner::Lights, || {
            gl.buffer(BufferKind::Uniform, self.light_slots * LIGHT_SLOT)
        });
    }

    /// The program and states of `key`.
    fn pipeline(&mut self, gl: &Gl, key: PipelineKey) -> (gl::Program, RasterState) {
        let entry = key.program.entry_points();
        let program = self
            .programs
            .entry(entry)
            .or_insert_with(|| link_with(gl, "world", entry.0, entry.1, world_unit, world_point))
            .clone();
        let unblended = self.unblended_trees && key.program == Program::Tree;
        let blend = match if unblended { Blend::Off } else { key.blend } {
            Blend::Off => None,
            Blend::Alpha => Some(ALPHA_BLENDING),
            Blend::Add => Some(blend(C::SRC_ALPHA, C::ONE)),
        };
        // Triangles that appear counter-clockwise on screen are culled
        // (section 10.1).
        let raster = RasterState {
            blend,
            depth: less_equal(key.depth_write),
            cull: Some(C::BACK),
            front_face: FrontFace::Cw,
            color_mask: [true; 4],
        };
        (program, raster)
    }

    /// The multiview program of `program`.
    fn program_mv(&mut self, gl: &Gl, program: Program) -> gl::Program {
        let entry = program.entry_points_mv();
        self.programs
            .entry(entry)
            .or_insert_with(|| link_with(gl, "world", entry.0, entry.1, world_unit, world_point))
            .clone()
    }
}

/// The light passes' states: one / one, the result added and clamped
/// (section 6.2); depth test on (less or equal), write off.
const LIGHT_RASTER: RasterState = RasterState {
    blend: Some(blend(C::ONE, C::ONE)),
    depth: less_equal(false),
    cull: Some(C::BACK),
    front_face: FrontFace::Cw,
    color_mask: [true; 4],
};

/// A surface's textures as bound: its maps (second, hemi, environment)
/// and its base and detail.
#[derive(Clone)]
struct SurfaceTextures {
    maps: [gl::Texture; 3],
    base: [gl::Texture; 2],
}

const OWNED_SINGLE: u32 = u32::MAX;
const OWNED_MULTI: u32 = u32::MAX - 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BatchKind {
    Merged,
    SharedOwned,
    Shared,
    Object,
    Strict,
}

#[derive(Clone, Copy)]
struct StaticBatch {
    surface: u32,
    array: u32,
    /// Index offset (`first_instance != OWNED_MULTI`), or start in `multi_counts`.
    first_index: u32,
    /// Index count (`first_instance != OWNED_MULTI`), or draw count in `multi_counts`.
    index_count: u32,
    /// Offset in `u32` elements into `WorldPrograms::instances`, `OWNED_SINGLE`,
    /// or `OWNED_MULTI`.
    first_instance: u32,
    /// Instance count (`first_instance < OWNED_MULTI`), or draws covered (`Merged`).
    count: u32,
    kind: BatchKind,
}

#[derive(Clone, Copy)]
struct LightBatch {
    program: LightProgram,
    surface: u32,
    base_tex_id: u32,
    array: u32,
    first_index: u32,
    index_count: u32,
    /// Offset in `u32` elements into `WorldPrograms::instances`, `OWNED_SINGLE`,
    /// or `OWNED_MULTI`.
    first_instance: u32,
    instances: u32,
}

const fn uses_second(p: Program) -> bool {
    matches!(p, Program::LightMapped | Program::Terrain)
}

const fn uses_hemi(p: Program) -> bool {
    matches!(p, Program::LightMapped)
}

const fn uses_env(p: Program) -> bool {
    matches!(p, Program::ModelEnv)
}

const fn uses_detail(p: Program) -> bool {
    matches!(
        p,
        Program::LightMapped
            | Program::Terrain
            | Program::VertexLit
            | Program::Tree
            | Program::Wallmark
    )
}

/// Bound surface/pipeline/array state within a world pass step.
#[derive(Default)]
struct SurfaceBindState {
    pipeline: Option<u16>,
    second: u32,
    hemi: u32,
    env: u32,
    base: u32,
    detail: u32,
    array: Option<u32>,
}

impl SurfaceBindState {
    fn bind_surface(
        &mut self,
        gl: &Gl,
        programs: &WorldPrograms,
        inner: &Inner,
        s: u32,
        multiview: bool,
    ) {
        let su = s as usize;
        let pid = inner.surface_pipeline_id[su];
        if self.pipeline != Some(pid) {
            self.pipeline = Some(pid);
            let (_, raster) = &inner.surface_programs[su];
            crate::stats::pipeline();
            gl.use_program(&inner.surface_program(s, multiview));
            gl.set_raster(raster);
        }
        let prog = inner.programs[su];
        let t = &inner.surface_textures[su];
        let [aniso, lmap, hemi] = &programs.samplers;
        let want_second = uses_second(prog) && self.second != t.maps[0].id();
        let want_hemi = uses_hemi(prog) && self.hemi != t.maps[1].id();
        let want_env = uses_env(prog) && self.env != t.maps[2].id();
        if want_second || want_hemi || want_env {
            crate::stats::bind_group();
            if want_second {
                self.second = t.maps[0].id();
                gl.bind_texture(units::SECOND, &t.maps[0], lmap);
            }
            if want_hemi {
                self.hemi = t.maps[1].id();
                gl.bind_texture(units::HEMI, &t.maps[1], hemi);
            }
            if want_env {
                self.env = t.maps[2].id();
                gl.bind_texture(units::ENV, &t.maps[2], hemi);
            }
        }
        let want_base = self.base != t.base[0].id();
        let want_detail = uses_detail(prog) && self.detail != t.base[1].id();
        if want_base || want_detail {
            crate::stats::bind_group();
            if want_base {
                self.base = t.base[0].id();
                gl.bind_texture(units::BASE, &t.base[0], aniso);
            }
            if want_detail {
                self.detail = t.base[1].id();
                gl.bind_texture(units::DETAIL, &t.base[1], aniso);
            }
        }
    }
}

/// Gathers the visible draws of `step`: coalescing contiguous (and, with
/// `WEBGL_multi_draw`, non-contiguous) owned index ranges on the same state and
/// VAO, and batching shared static meshes and object models into
/// hardware-instanced draws (`WorldScratch::instances`).
#[allow(clippy::too_many_arguments)]
fn gather_static_batches(
    inner: &Inner,
    step: &Step,
    has_multi_draw: bool,
    out: &mut Vec<StaticBatch>,
    instances: &mut Vec<u32>,
    multi_counts: &mut Vec<i32>,
    multi_offsets: &mut Vec<i32>,
    run_buf: &mut Vec<(u32, u32, u32, u32)>,
    shows: impl Fn(u32) -> bool,
    hidden: impl Fn(u32) -> bool,
    mut drawn_range: impl FnMut(u32) -> std::ops::Range<u32>,
) {
    struct PendingOwned {
        state_key: (u16, u16, u16),
        surface: u32,
        array: u32,
        elem_size: u32,
        range: std::ops::Range<u32>,
        multi_start: u32,
        multi_len: u32,
        draws: u32,
        from_exclusive: bool,
    }
    let flush_owned = |pending: &mut Option<PendingOwned>, out: &mut Vec<StaticBatch>| {
        if let Some(p) = pending.take()
            && !p.range.is_empty()
        {
            if p.multi_len >= 2 {
                out.push(StaticBatch {
                    surface: p.surface,
                    array: p.array,
                    first_index: p.multi_start,
                    index_count: p.multi_len,
                    first_instance: OWNED_MULTI,
                    count: p.draws,
                    kind: BatchKind::Merged,
                });
            } else {
                let merged = p.from_exclusive || p.draws > 1;
                out.push(StaticBatch {
                    surface: p.surface,
                    array: p.array,
                    first_index: p.range.start,
                    index_count: p.range.len() as u32,
                    first_instance: OWNED_SINGLE,
                    count: p.draws,
                    kind: if merged {
                        BatchKind::Merged
                    } else {
                        BatchKind::SharedOwned
                    },
                });
            }
        }
    };
    let mut extend_owned = |pending: &mut Option<PendingOwned>,
                            out: &mut Vec<StaticBatch>,
                            state_key: (u16, u16, u16),
                            surface: u32,
                            array: u32,
                            range: std::ops::Range<u32>,
                            draws: u32,
                            from_exclusive: bool| {
        if range.is_empty() {
            return;
        }
        if let Some(p) = pending.as_mut()
            && p.state_key == state_key
            && p.array == array
        {
            if p.range.end == range.start {
                p.range.end = range.end;
                p.draws += draws;
                p.from_exclusive |= from_exclusive;
                if p.multi_len > 0
                    && let Some(last_cnt) = multi_counts.last_mut()
                {
                    *last_cnt = p.range.len() as i32;
                }
                return;
            }
            if has_multi_draw {
                if p.multi_len == 0 {
                    p.multi_start = multi_counts.len() as u32;
                    multi_counts.push(p.range.len() as i32);
                    multi_offsets.push((p.range.start * p.elem_size) as i32);
                    p.multi_len = 1;
                }
                multi_counts.push(range.len() as i32);
                multi_offsets.push((range.start * p.elem_size) as i32);
                p.multi_len += 1;
                p.range = range;
                p.draws += draws;
                p.from_exclusive |= from_exclusive;
                return;
            }
        }
        flush_owned(pending, out);
        let elem_size = if inner.array_wide[array as usize] {
            4
        } else {
            2
        };
        *pending = Some(PendingOwned {
            state_key,
            surface,
            array,
            elem_size,
            range,
            multi_start: 0,
            multi_len: 0,
            draws,
            from_exclusive,
        });
    };

    let mut run_key: Option<(u16, u16, u16, u32)> = None;
    let mut run_same_range = true;
    let flush_run = |run_key: &mut Option<(u16, u16, u16, u32)>,
                     run_same_range: &mut bool,
                     run_buf: &mut Vec<(u32, u32, u32, u32)>,
                     instances: &mut Vec<u32>,
                     out: &mut Vec<StaticBatch>| {
        if run_buf.is_empty() {
            *run_key = None;
            *run_same_range = true;
            return;
        }
        let array = run_key.expect("run_key").3;
        if !*run_same_range {
            run_buf.sort_by_key(|&(s, e, _, _)| (s, e));
        }
        let mut idx = 0;
        while idx < run_buf.len() {
            let (start, end, _, surf) = run_buf[idx];
            let first_instance = instances.len() as u32;
            while idx < run_buf.len() && (run_buf[idx].0, run_buf[idx].1) == (start, end) {
                instances.push(run_buf[idx].2);
                idx += 1;
            }
            let n = instances.len() as u32 - first_instance;
            let program = inner.programs[surf as usize];
            out.push(StaticBatch {
                surface: surf,
                array,
                first_index: start,
                index_count: end - start,
                first_instance,
                count: n,
                kind: if program.is_model() {
                    BatchKind::Object
                } else {
                    BatchKind::Shared
                },
            });
        }
        run_buf.clear();
        *run_key = None;
        *run_same_range = true;
    };

    out.clear();
    run_buf.clear();
    let mut pending_owned: Option<PendingOwned> = None;

    for group in &step.groups {
        let members = &step.order[group.start as usize..group.end as usize];
        let i = members[0];
        if !members.iter().any(|&m| shows(m)) {
            continue;
        }
        let iu = i as usize;
        let d = &inner.calls[iu];
        debug_assert_eq!(d.first_vertex, 0);
        let su = d.surface as usize;
        let state_key = (
            inner.surface_pipeline_id[su],
            inner.surface_maps_id[su],
            inner.surface_base_id[su],
        );
        let a = inner.arrays_of[iu];

        if inner.exclusive[iu] {
            flush_run(&mut run_key, &mut run_same_range, run_buf, instances, out);
            if members.iter().any(|&m| hidden(m)) {
                for run in members.split(|&m| hidden(m)) {
                    if run.iter().any(|&m| shows(m)) {
                        let first = &inner.calls[run[0] as usize];
                        let last = &inner.calls[run[run.len() - 1] as usize];
                        extend_owned(
                            &mut pending_owned,
                            out,
                            state_key,
                            d.surface,
                            a,
                            first.first_index..last.first_index + last.index_count,
                            run.len() as u32,
                            true,
                        );
                    }
                }
            } else {
                let last = &inner.calls[*members.last().expect("a member") as usize];
                extend_owned(
                    &mut pending_owned,
                    out,
                    state_key,
                    d.surface,
                    a,
                    d.first_index..last.first_index + last.index_count,
                    members.len() as u32,
                    true,
                );
            }
            continue;
        }

        let range = drawn_range(i);
        if range.is_empty() {
            continue;
        }
        if inner.owned_draw[iu] {
            flush_run(&mut run_key, &mut run_same_range, run_buf, instances, out);
            extend_owned(
                &mut pending_owned,
                out,
                state_key,
                d.surface,
                a,
                range,
                1,
                false,
            );
            continue;
        }

        flush_owned(&mut pending_owned, out);
        let key = (state_key.0, state_key.1, state_key.2, a);
        if run_key != Some(key) {
            flush_run(&mut run_key, &mut run_same_range, run_buf, instances, out);
            run_key = Some(key);
        } else if let Some(&(ps, pe, _, _)) = run_buf.last()
            && (ps, pe) != (range.start, range.end)
        {
            run_same_range = false;
        }
        run_buf.push((range.start, range.end, i, d.surface));
    }
    flush_run(&mut run_key, &mut run_same_range, run_buf, instances, out);
    flush_owned(&mut pending_owned, out);
}

#[allow(clippy::too_many_arguments)]
fn draw_static_batches(
    gl: &Gl,
    programs: &WorldPrograms,
    inner: &Inner,
    frame: &Buffer,
    batches: &[StaticBatch],
    instances_buf: &Buffer,
    vao_state: &mut [(u32, u64)],
    multiview: bool,
) {
    use crate::stats::StaticCall;
    inner.bind_frame_with(gl, programs, frame);
    let mut state = SurfaceBindState::default();
    for b in batches {
        state.bind_surface(gl, programs, inner, b.surface, multiview);
        inner.bind_batch_array(
            gl,
            &mut state.array,
            vao_state,
            instances_buf,
            b.array,
            b.first_instance,
        );
        crate::stats::draw();
        let pname = inner.programs[b.surface as usize].name();
        match b.kind {
            BatchKind::Merged => {
                crate::stats::static_call(pname, StaticCall::Merged, b.count);
                emitted(Kind::Merged);
            }
            BatchKind::SharedOwned | BatchKind::Shared => {
                crate::stats::static_call(pname, StaticCall::Shared, b.count);
                emitted(Kind::Single);
            }
            BatchKind::Object => {
                crate::stats::static_call(pname, StaticCall::Object, b.count);
                emitted(Kind::Object);
            }
            BatchKind::Strict => {
                emitted(Kind::Strict);
            }
        }
        let wide = inner.array_wide[b.array as usize];
        if b.first_instance == OWNED_MULTI {
            gl.multi_draw_elements_prepared(C::TRIANGLES, wide, b.first_index, b.index_count);
        } else {
            let inst = if b.first_instance == OWNED_SINGLE {
                1
            } else {
                b.count
            };
            gl.draw_elements(C::TRIANGLES, b.first_index, b.index_count, wide, inst);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn gather_light_batches(
    inner: &Inner,
    lights: &[(u32, bool, Vec<u32>)],
    has_multi_draw: bool,
    passes_out: &mut Vec<(u32, bool, std::ops::Range<u32>)>,
    batches_out: &mut Vec<LightBatch>,
    instances: &mut Vec<u32>,
    multi_counts: &mut Vec<i32>,
    multi_offsets: &mut Vec<i32>,
    run_buf: &mut Vec<(u32, u32, u32, u32)>,
    mut drawn_range: impl FnMut(u32) -> std::ops::Range<u32>,
) {
    struct PendingLightOwned {
        program: LightProgram,
        surface: u32,
        base_tex_id: u32,
        array: u32,
        elem_size: u32,
        range: std::ops::Range<u32>,
        multi_start: u32,
        multi_len: u32,
    }
    let flush_owned = |pending: &mut Option<PendingLightOwned>, out: &mut Vec<LightBatch>| {
        if let Some(p) = pending.take()
            && !p.range.is_empty()
        {
            if p.multi_len >= 2 {
                out.push(LightBatch {
                    program: p.program,
                    surface: p.surface,
                    base_tex_id: p.base_tex_id,
                    array: p.array,
                    first_index: p.multi_start,
                    index_count: p.multi_len,
                    first_instance: OWNED_MULTI,
                    instances: 1,
                });
            } else {
                out.push(LightBatch {
                    program: p.program,
                    surface: p.surface,
                    base_tex_id: p.base_tex_id,
                    array: p.array,
                    first_index: p.range.start,
                    index_count: p.range.len() as u32,
                    first_instance: OWNED_SINGLE,
                    instances: 1,
                });
            }
        }
    };

    passes_out.clear();
    batches_out.clear();
    for (offset, spot, draws) in lights {
        let start_batch = batches_out.len() as u32;
        let mut pending_owned: Option<PendingLightOwned> = None;
        let mut run_key: Option<(LightProgram, u32, u32)> = None;
        let mut run_same_range = true;
        run_buf.clear();
        let flush_run = |run_key: &mut Option<(LightProgram, u32, u32)>,
                         run_same_range: &mut bool,
                         run_buf: &mut Vec<(u32, u32, u32, u32)>,
                         instances: &mut Vec<u32>,
                         out: &mut Vec<LightBatch>| {
            if run_buf.is_empty() {
                *run_key = None;
                *run_same_range = true;
                return;
            }
            let (prog, base_tex_id, array) = run_key.expect("light run_key");
            if !*run_same_range {
                run_buf.sort_by_key(|&(s, e, _, _)| (s, e));
            }
            let mut idx = 0;
            while idx < run_buf.len() {
                let (start, end, _, surf) = run_buf[idx];
                let first_instance = instances.len() as u32;
                while idx < run_buf.len() && (run_buf[idx].0, run_buf[idx].1) == (start, end) {
                    instances.push(run_buf[idx].2);
                    idx += 1;
                }
                let n = instances.len() as u32 - first_instance;
                out.push(LightBatch {
                    program: prog,
                    surface: surf,
                    base_tex_id,
                    array,
                    first_index: start,
                    index_count: end - start,
                    first_instance,
                    instances: n,
                });
            }
            run_buf.clear();
            *run_key = None;
            *run_same_range = true;
        };

        for &j in draws {
            let d = &inner.lit[j as usize];
            debug_assert_eq!(d.first_vertex, 0);
            let k = d.kept;
            let ku = k as usize;
            let range = drawn_range(k);
            if range.is_empty() {
                continue;
            }
            let base_tex_id = inner.surface_textures[d.surface as usize].base[0].id();
            let a = inner.arrays_of[ku];
            if inner.owned_draw[ku] {
                flush_run(
                    &mut run_key,
                    &mut run_same_range,
                    run_buf,
                    instances,
                    batches_out,
                );
                if let Some(p) = pending_owned.as_mut()
                    && (p.program, p.base_tex_id, p.array) == (d.program, base_tex_id, a)
                {
                    if p.range.end == range.start {
                        p.range.end = range.end;
                        if p.multi_len > 0
                            && let Some(last_cnt) = multi_counts.last_mut()
                        {
                            *last_cnt = p.range.len() as i32;
                        }
                        continue;
                    }
                    if has_multi_draw {
                        if p.multi_len == 0 {
                            p.multi_start = multi_counts.len() as u32;
                            multi_counts.push(p.range.len() as i32);
                            multi_offsets.push((p.range.start * p.elem_size) as i32);
                            p.multi_len = 1;
                        }
                        multi_counts.push(range.len() as i32);
                        multi_offsets.push((range.start * p.elem_size) as i32);
                        p.multi_len += 1;
                        p.range = range;
                        continue;
                    }
                }
                flush_owned(&mut pending_owned, batches_out);
                let elem_size = if inner.array_wide[a as usize] { 4 } else { 2 };
                pending_owned = Some(PendingLightOwned {
                    program: d.program,
                    surface: d.surface,
                    base_tex_id,
                    array: a,
                    elem_size,
                    range,
                    multi_start: 0,
                    multi_len: 0,
                });
                continue;
            }
            flush_owned(&mut pending_owned, batches_out);
            let key = (d.program, base_tex_id, a);
            if run_key != Some(key) {
                flush_run(
                    &mut run_key,
                    &mut run_same_range,
                    run_buf,
                    instances,
                    batches_out,
                );
                run_key = Some(key);
            } else if let Some(&(ps, pe, _, _)) = run_buf.last()
                && (ps, pe) != (range.start, range.end)
            {
                run_same_range = false;
            }
            run_buf.push((range.start, range.end, k, d.surface));
        }
        flush_run(
            &mut run_key,
            &mut run_same_range,
            run_buf,
            instances,
            batches_out,
        );
        flush_owned(&mut pending_owned, batches_out);
        let end_batch = batches_out.len() as u32;
        if end_batch > start_batch {
            passes_out.push((*offset, *spot, start_batch..end_batch));
        }
    }
}

struct Inner {
    /// Each vertex array, one per (vertex buffer, index buffer) the kept
    /// draws use (their layouts agree with their programs'), and each kept
    /// draw's.
    arrays: Vec<VertexArray>,
    array_wide: Vec<bool>,
    /// Last `(instance_buffer_id, byte_offset)` set on `@location(6)` of each VAO.
    vao_state: RefCell<Vec<(u32, u64)>>,
    arrays_of: Vec<u32>,
    /// Per-draw data, one record per kept draw, RGBA32F texels
    /// ([`DRAW_TEXELS`] a record, [`DRAWS_PER_ROW`] records a row);
    /// placements rewrite it.
    draw_texels: gl::Texture,
    /// Each draw given to the world: its index among the kept draws.
    kept_of: Vec<Option<u32>>,
    _buffers: Vec<Buffer>,
    _textures: Vec<Texture>,
    frame: Buffer,
    /// Each surface's textures, its program and states, and deduplicated state keys.
    surface_textures: Vec<SurfaceTextures>,
    surface_programs: Vec<(gl::Program, RasterState)>,
    /// Each surface's multiview program, linked on its first stereo frame
    /// (empty before).
    surface_programs_mv: RefCell<Vec<gl::Program>>,
    surface_pipeline_id: Vec<u16>,
    surface_maps_id: Vec<u16>,
    surface_base_id: Vec<u16>,
    /// Program of each surface.
    programs: Vec<Program>,
    /// Each surface's alpha reference as its records hold it (−1: none).
    alpha_refs: Vec<f32>,
    /// Each surface's records' last texel at rest ([`flags_texel`]).
    flag_texels: Vec<[f32; 4]>,
    /// The objects' render matrices ([`BONE_TEXELS`] a matrix,
    /// [`BONES_PER_ROW`] a row) and its rows, and the first matrix each
    /// posed kept draw's record names.
    bones: RefCell<(gl::Texture, u32)>,
    posed: RefCell<HashMap<u32, u32>>,
    /// The receivers' records as last written: by kept draw, its c_bias
    /// and params texels (object-projected-light.md 6).
    receivers: RefCell<HashMap<u32, [f32; 8]>>,
    /// Section 10.3 step 1 (priority 0–1, not strict) and step 5 (2–3):
    /// the draws in their fixed order.
    early: Step,
    late: Step,
    /// Every draw's call.
    calls: Vec<DrawCall>,
    /// Whether each draw's vertices carry `id != SHARED` ([`owned_spans`]).
    owned_draw: Vec<bool>,
    /// Owned draws without progressive detail windows (`Step::new` groups).
    exclusive: Vec<bool>,
    /// Step 6: strict-sorted draws, ordered each frame.
    strict: RefCell<Vec<(usize, WorldDraw)>>,
    /// The draws light passes may draw again.
    lit: Vec<LitDraw>,
    /// The draws' detail windows, and each kept draw's (`[first, count]`
    /// of them, count 0: none) and its window last drawn by the camera's
    /// passes (0 before any).
    detail: Vec<DetailWindow>,
    detail_of: Vec<[u32; 2]>,
    last_window: RefCell<Vec<u32>>,
    /// The bounding sphere each kept draw's record holds now.
    spheres: RefCell<Vec<[f32; 4]>>,
    sky: Option<SkyResources>,
    sky_error: Option<String>,
    draws: usize,
    skipped: usize,
    buffer_bytes: u64,
    texture_bytes: u64,
    object_draws: usize,
    object_buffer_bytes: u64,
    object_texture_bytes: u64,
}

impl Inner {
    /// The indices of kept draw `k`'s detail window `window`, or its whole
    /// range (none, or without windows).
    fn window_range(&self, k: u32, window: Option<usize>) -> std::ops::Range<u32> {
        let d = &self.calls[k as usize];
        let [first, count] = self.detail_of[k as usize];
        match window.filter(|&j| j < count as usize) {
            Some(j) => {
                let w = self.detail[first as usize + j];
                let start = d.first_index + w.offset();
                start..start + w.index_count()
            }
            None => d.first_index..d.first_index + d.index_count,
        }
    }

    /// The indices kept draw `k` draws in a cell of the projected light
    /// texture: the detail window it was last drawn with
    /// (object-projected-light.md 4.3; window 0 before its first draw, our
    /// choice: unestablished), or its whole range.
    fn cell_range(&self, k: u32) -> std::ops::Range<u32> {
        let has = self.detail_of[k as usize][1] > 0;
        let last = self.last_window.borrow()[k as usize] as usize;
        self.window_range(k, has.then_some(last))
    }

    /// Binds the frame's constants and the records.
    fn bind_frame(&self, gl: &Gl, programs: &WorldPrograms) {
        self.bind_frame_with(gl, programs, &self.frame);
    }

    /// Binds frame constants `frame` and the records.
    fn bind_frame_with(&self, gl: &Gl, programs: &WorldPrograms, frame: &Buffer) {
        crate::stats::bind_group();
        gl.bind_uniforms(points::WORLD, frame, 0, FRAME_BYTES);
        gl.bind_texture(units::RECORDS, &self.draw_texels, &programs.nearest);
        gl.bind_texture(units::BONES, &self.bones.borrow().0, &programs.nearest);
        gl.bind_texture(
            units::PROJECTOR,
            &programs.projector.texture,
            &programs.samplers[2],
        );
    }

    /// Binds surface `s`'s textures, not its program (for cell passes).
    fn bind_textures(&self, gl: &Gl, programs: &WorldPrograms, s: u32) {
        let t = &self.surface_textures[s as usize];
        let [aniso, lmap, hemi] = &programs.samplers;
        crate::stats::bind_group();
        gl.bind_texture(units::SECOND, &t.maps[0], lmap);
        gl.bind_texture(units::HEMI, &t.maps[1], hemi);
        crate::stats::bind_group();
        gl.bind_texture(units::BASE, &t.base[0], aniso);
        gl.bind_texture(units::DETAIL, &t.base[1], aniso);
    }

    fn surface_program(&self, s: u32, multiview: bool) -> gl::Program {
        if multiview {
            self.surface_programs_mv.borrow()[s as usize].clone()
        } else {
            self.surface_programs[s as usize].0.clone()
        }
    }

    fn bind_batch_array(
        &self,
        gl: &Gl,
        bound_array: &mut Option<u32>,
        vao_state: &mut [(u32, u64)],
        instances_buf: &Buffer,
        array: u32,
        first_instance: u32,
    ) {
        let va = &self.arrays[array as usize];
        if *bound_array != Some(array) {
            *bound_array = Some(array);
            crate::stats::buffer();
            gl.bind_vertex_array(va);
        }
        let buf_id = instances_buf.id();
        if first_instance < OWNED_MULTI {
            let byte_offset = 4 * u64::from(first_instance);
            if vao_state[array as usize] != (buf_id, byte_offset) {
                vao_state[array as usize] = (buf_id, byte_offset);
                crate::stats::buffer();
                gl.repoint(va, instances_buf, byte_offset, &INSTANCE_RECORD);
            }
        } else if vao_state[array as usize].0 != buf_id {
            vao_state[array as usize] = (buf_id, 0);
            crate::stats::buffer();
            gl.repoint(va, instances_buf, 0, &INSTANCE_RECORD);
        }
    }
}

/// A static world uploaded to the GPU; cheap to clone (a handle).
#[derive(Clone)]
pub struct World(Rc<Inner>);

impl std::fmt::Debug for World {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("World")
            .field("draws", &self.0.draws)
            .field("buffer_bytes", &self.0.buffer_bytes)
            .field("texture_bytes", &self.0.texture_bytes)
            .finish()
    }
}

impl World {
    /// Bytes of GPU buffers held (vertices, indices, per-draw data).
    pub fn gpu_bytes(&self) -> u64 {
        self.0.buffer_bytes
    }

    /// Bytes of the textures the surfaces use.
    pub fn texture_bytes(&self) -> u64 {
        self.0.texture_bytes
    }

    /// Draws of the static world.
    pub fn draw_count(&self) -> usize {
        self.0.draws
    }

    /// Draws of the objects' models.
    pub fn object_draw_count(&self) -> usize {
        self.0.object_draws
    }

    /// Bytes of GPU buffers held for the objects' models and their draws
    /// (included in [`World::gpu_bytes`]).
    pub fn object_gpu_bytes(&self) -> u64 {
        self.0.object_buffer_bytes
    }

    /// Bytes of the textures only the objects' surfaces use (included in
    /// [`World::texture_bytes`]).
    pub fn object_texture_bytes(&self) -> u64 {
        self.0.object_texture_bytes
    }

    /// Draws left out because their vertex layout does not suit their
    /// surface's program, or their surface is missing.
    pub fn skipped(&self) -> usize {
        self.0.skipped
    }

    /// Why the sky could not be set up, if it could not.
    pub fn sky_error(&self) -> Option<&str> {
        self.0.sky_error.as_deref()
    }

    /// The bounding sphere draw `draw` (its index among the draws the world
    /// was created with) is drawn with now; radius 0: hidden. `None` for a
    /// draw left out.
    pub fn draw_sphere(&self, draw: usize) -> Option<[f32; 4]> {
        let k = (*self.0.kept_of.get(draw)?)?;
        Some(self.0.spheres.borrow()[k as usize])
    }

    pub fn same(&self, other: &World) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// The base of `bases` (ascending, the first 0 or at most `first_vertex`)
/// an object draw from `first_vertex` reads from: the last at or below it.
fn object_base(bases: &[u32], first_vertex: u32) -> usize {
    bases
        .partition_point(|&b| b <= first_vertex)
        .saturating_sub(1)
}

enum Source {
    /// Stored vertex buffer `i` of the level's geometry.
    Vertices(u32),
    /// Stored index buffer `i`, rebased by its segments.
    Rebased(u32),
    /// Vertex buffer `i`'s draw ids ([`fill_draw_ids`]).
    DrawIds(u32),
    /// The objects' vertices.
    ObjectVertices,
    /// The objects' indices rebased by `segments`, 32-bit when `wide`.
    ObjectRebased { segments: Vec<Segment>, wide: bool },
}

/// A buffer of a [`GeometryUpload`] and where its bytes come from.
struct Job {
    buffer: Buffer,
    label: &'static str,
    source: Source,
    bytes: u64,
}

/// A level's static geometry and the objects' models on their way to the
/// GPU ([`Renderer::begin_geometry`]): filled a piece at a time by
/// [`GeometryUpload::step`], so a platform can spread it over task turns.
/// WebGL copies each piece at the call (WebGL 2 specification), so no more
/// than a piece is held; the platform's waits between steps keep the GPU
/// process's memory down on the phone (#443).
pub struct GeometryUpload {
    jobs: Vec<Job>,
    /// The job being filled, and how far.
    next: usize,
    at: u64,
    piece: Vec<u8>,
    segments: Vec<Vec<Segment>>,
    /// Per index buffer and segment, what is learned of it.
    uses: Vec<Vec<SegmentUse>>,
    /// Whether each index buffer is rebased to 32 bits.
    wide: Vec<bool>,
    /// Each level draw's segment, by its range: (index buffer, segment).
    level_segments: HashMap<RangeKey, (u32, u32)>,
    /// [`owned_spans`], once every index buffer is filled.
    owned: Option<Vec<Vec<(u32, u32, u32)>>>,
    id_buffers: Vec<Option<Buffer>>,
    rebased: Rebased,
    vertex_buffers: Vec<Buffer>,
    index_buffers: Vec<Buffer>,
    /// Whether each index buffer (the objects' too) holds 32-bit indices.
    index_wide: Vec<bool>,
    vertex_layouts: Vec<Option<Layout>>,
    buffer_bytes: u64,
    object_buffer_bytes: u64,
    object_vb: u32,
    object_ib: u32,
    /// The objects' vertex buffers' first vertices, ascending: vertex
    /// buffer `object_vb + g` is the objects' from vertex `object_bases[g]`.
    object_bases: Vec<u32>,
    /// The first vertex buffer of the kept geometry's chunks.
    kept_vb: u32,
    /// The kept chunks the draws read, by chunk: their vertex and index
    /// buffers' indices.
    kept: HashMap<u32, (u32, u32)>,
    /// The draws' index ranges it was begun for.
    ranges: Vec<(bool, u32, u32, u32, u32)>,
    /// Whether it was begun with objects' vertices.
    objects: bool,
    /// The draws' detail windows ([`ObjectGeometry::windows`]).
    windows: Vec<DetailWindow>,
}

impl GeometryUpload {
    /// Uploads about `budget` more bytes (whole pieces of at most
    /// [`UPLOAD_PIECE`]), reading the level's buffers from `geom` and the
    /// objects' from `objects` (those it was begun with). Returns whether
    /// everything is uploaded.
    pub fn step(
        &mut self,
        renderer: &Renderer,
        geom: &mut dyn GeomSource,
        objects: &ObjectGeometry,
        budget: u64,
    ) -> Result<bool, String> {
        let mut spent = 0;
        while let Some(job) = self.jobs.get(self.next) {
            if self.at >= job.bytes {
                self.next += 1;
                self.at = 0;
                continue;
            }
            if spent >= budget {
                return Ok(false);
            }
            let at = self.at;
            let n = (job.bytes - at).min(UPLOAD_PIECE as u64) as usize;
            self.piece.clear();
            self.piece.resize(n.next_multiple_of(4), 0);
            let out = &mut self.piece[..n];
            let range = at as usize..at as usize + n;
            match &job.source {
                Source::Vertices(i) => geom.read(GeomBuffer::Vertices(*i), at, out),
                Source::Rebased(i) => fill_rebased(
                    geom,
                    GeomBuffer::Indices(*i),
                    &self.segments[*i as usize],
                    &mut self.uses[*i as usize],
                    self.wide[*i as usize],
                    at,
                    out,
                ),
                Source::DrawIds(i) => {
                    let owned = self.owned.get_or_insert_with(|| {
                        owned_spans(&self.segments, &self.uses, self.vertex_layouts.len())
                    });
                    fill_draw_ids(&owned[*i as usize], at, out);
                    Ok(())
                }
                Source::ObjectVertices => objects
                    .vertices
                    .get(range)
                    .map(|v| out.copy_from_slice(v))
                    .ok_or_else(|| io::Error::other("the objects' vertices changed")),
                Source::ObjectRebased { segments, wide } => {
                    fill_object_rebased(&objects.indices, segments, *wide, at, out)
                }
            }
            .map_err(|e| format!("{}: {e}", job.label))?;
            // Padded to whole words.
            let end = (at as usize + self.piece.len()).min(job.buffer.size() as usize);
            renderer
                .gl
                .write_buffer(&job.buffer, at, &self.piece[..end - at as usize]);
            (renderer.geometry_bytes).set(renderer.geometry_bytes.get() + self.piece.len() as u64);
            // Each piece handed to the GPU at once.
            crate::stats::submit();
            renderer.gl.flush();
            self.at += n as u64;
            spent += n as u64;
        }
        self.piece = Vec::new();
        Ok(true)
    }

    /// The bytes it uploads in all.
    pub fn bytes(&self) -> u64 {
        self.jobs.iter().map(|j| j.bytes).sum()
    }
}

impl Renderer {
    /// Uploads `geom`'s buffers as stored and records `draws` with
    /// `surfaces`. A draw whose vertex layout does not suit its surface's
    /// program, or whose surface is missing, is left out and counted
    /// ([`World::skipped`]). `sky` sets up the sky passes; when that fails
    /// the world has no sky ([`World::sky_error`]). Fails when a draw names
    /// a buffer `geom` lacks.
    pub fn create_world(
        &mut self,
        geom: &LevelGeom,
        surfaces: &[Surface<Texture>],
        draws: &[WorldDraw],
        sky: Option<&SkyTextures<Texture>>,
    ) -> Result<World, String> {
        self.create_world_with(geom, &ObjectGeometry::default(), surfaces, draws, sky)
    }

    /// [`Renderer::create_world`] with the objects' models: `objects`'
    /// buffers are uploaded beside `geom`'s, and draws with
    /// [`WorldDraw::object`] set read them. Fails when such a draw's range
    /// lies outside them.
    pub fn create_world_with(
        &mut self,
        geom: &LevelGeom,
        objects: &ObjectGeometry,
        surfaces: &[Surface<Texture>],
        draws: &[WorldDraw],
        sky: Option<&SkyTextures<Texture>>,
    ) -> Result<World, String> {
        self.create_world_from(&mut geom.source(), objects, surfaces, draws, sky)
    }

    /// [`Renderer::create_world_with`] reading the static geometry from
    /// `geom` as it uploads it, in pieces of at most [`UPLOAD_PIECE`]
    /// bytes, so the CPU never holds more of it than one piece. Also fails
    /// when reading fails.
    pub fn create_world_from(
        &mut self,
        geom: &mut dyn GeomSource,
        objects: &ObjectGeometry,
        surfaces: &[Surface<Texture>],
        draws: &[WorldDraw],
        sky: Option<&SkyTextures<Texture>>,
    ) -> Result<World, String> {
        let mut upload = self.begin_geometry(geom.layout(), objects, draws)?;
        upload.step(self, geom, objects, u64::MAX)?;
        self.finish_world(upload, surfaces, draws, sky)
    }

    /// Begins uploading a level's static geometry laid out as `layout` and
    /// the objects' models for `draws` ([`Renderer::create_world_from`] in
    /// steps): the buffers are made, empty, and filled by
    /// [`GeometryUpload::step`]; [`Renderer::finish_world`] then makes the
    /// world. Fails when a draw names a buffer the geometry lacks.
    pub fn begin_geometry(
        &mut self,
        layout: &GeomLayout,
        objects: &ObjectGeometry,
        draws: &[WorldDraw],
    ) -> Result<GeometryUpload, String> {
        if !objects.vertices.len().is_multiple_of(MODEL_VERTEX_BYTES) {
            return Err("object vertices are not whole model vertices".into());
        }
        let object_vertices = (objects.vertices.len() / MODEL_VERTEX_BYTES) as u64;
        // The kept chunks the draws read, ascending.
        let mut chunks: Vec<(u32, KeptChunk)> = Vec::new();
        for c in draws
            .iter()
            .filter(|d| d.object.is_some())
            .filter_map(|d| d.kept)
        {
            if let Err(at) = chunks.binary_search_by_key(&c, |k| k.0) {
                let chunk = self
                    .kept_chunk(c)
                    .ok_or_else(|| format!("kept geometry chunk {c} is not kept"))?;
                chunks.insert(at, (c, chunk));
            }
        }
        // The world holds the level's own chunks it draws from now on.
        self.release_level_geometry();
        for d in draws {
            let [first, count] = d.windows.map(|w| w as usize);
            let windows_fit = (objects.windows.get(first..first.saturating_add(count)))
                .is_some_and(|w| {
                    w.iter().all(|w| {
                        u64::from(w.offset()) + u64::from(w.index_count())
                            <= u64::from(d.index_count)
                    })
                });
            let kept = (d.kept.filter(|_| d.object.is_some()))
                .and_then(|c| chunks.iter().find(|k| k.0 == c));
            let fits = windows_fit
                && if let Some((_, chunk)) = kept {
                    u64::from(d.first_index) + u64::from(d.index_count)
                        <= u64::from(chunk.index_count)
                        && d.first_vertex < chunk.vertex_count.max(1)
                } else if d.object.is_some() {
                    u64::from(d.first_index) + u64::from(d.index_count)
                        <= objects.indices.len() as u64
                        && u64::from(d.first_vertex) < object_vertices.max(1)
                } else {
                    (d.vertex_buffer as usize) < layout.vertex_buffers.len()
                        && (d.index_buffer as usize) < layout.index_counts.len()
                };
            if !fits {
                return Err(format!("draw {d:?} names a missing buffer"));
            }
        }
        let vertex_layouts: Vec<Option<Layout>> =
            layout.vertex_buffers.iter().map(|b| b.layout).collect();
        let gl = &self.gl;
        // Whole 4-byte words.
        let new_buffer = |_label: &str, kind: BufferKind, bytes: u64, min_size: u64| {
            gl.buffer(kind, bytes.next_multiple_of(4).max(min_size))
        };
        let mut jobs = Vec::new();
        let mut buffer_bytes = 0;
        let mut vertex_buffers = Vec::with_capacity(layout.vertex_buffers.len() + 1);
        for (i, b) in layout.vertex_buffers.iter().enumerate() {
            let bytes = b.bytes();
            buffer_bytes += bytes;
            let label = "level.geom vertices";
            let buffer = new_buffer(label, BufferKind::Vertex, bytes, 0);
            vertex_buffers.push(buffer.clone());
            jobs.push(Job {
                buffer,
                label,
                source: Source::Vertices(i as u32),
                bytes,
            });
        }
        // Each index range a level draw uses is uploaded with its draw's
        // first vertex added (a range drawn from two bases twice), ranges
        // one after another per index buffer, by surface, vertex buffer and
        // draw: the draws read from vertex 0 (WebGL has no base vertex), and
        // draws of a surface and buffers drawn one after another read
        // consecutive ranges, which one draw call can then cover (#387).
        let mut rebased = Rebased::default();
        let mut segments: Vec<Vec<Segment>> = vec![Vec::new(); layout.index_counts.len()];
        let mut uses: Vec<Vec<SegmentUse>> = vec![Vec::new(); layout.index_counts.len()];
        let mut level_segments = HashMap::new();
        let mut order: Vec<u32> = (0..draws.len() as u32)
            .filter(|&i| draws[i as usize].object.is_none())
            .collect();
        order.sort_by_key(|&i| {
            let d = &draws[i as usize];
            (
                d.index_buffer,
                d.surface,
                d.vertex_buffer,
                d.windows[1] > 0,
                i,
            )
        });
        for i in order {
            let d = &draws[i as usize];
            let ib = d.index_buffer as usize;
            let (segments, uses) = (&mut segments[ib], &mut uses[ib]);
            match level_segments.entry(Rebased::key(d)) {
                std::collections::hash_map::Entry::Occupied(e) => {
                    let (_, k): (u32, u32) = *e.get();
                    uses[k as usize].uses += 1;
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    let at = segments.last().map_or(0, |s| s.at + s.count);
                    e.insert((ib as u32, segments.len() as u32));
                    segments.push(Segment {
                        at,
                        first: d.first_index,
                        count: d.index_count,
                        base: d.first_vertex,
                        vb: d.vertex_buffer,
                    });
                    uses.push(SegmentUse {
                        draw: i,
                        uses: 1,
                        span: [u32::MAX, 0],
                    });
                }
            }
        }
        let mut index_buffers = Vec::with_capacity(layout.index_counts.len() + 1);
        let mut index_wide = Vec::with_capacity(layout.index_counts.len() + 1);
        let mut wide = Vec::with_capacity(layout.index_counts.len());
        for (i, list) in segments.iter().enumerate() {
            // 32-bit indices where a vertex buffer drawn from passes 16 bits.
            let w = list.iter().any(|s| {
                layout.vertex_buffers[s.vb as usize].vertex_count > u32::from(u16::MAX) + 1
            });
            wide.push(w);
            let count = list.last().map_or(0, |s| u64::from(s.at + s.count));
            let bytes = count * if w { 4 } else { 2 };
            // Index buffers are at least 4 bytes, as before any were empty.
            buffer_bytes += bytes.next_multiple_of(4).max(4);
            index_wide.push(w);
            let label = "level.geom indices";
            let buffer = new_buffer(label, BufferKind::Index, bytes, 4);
            index_buffers.push(buffer.clone());
            jobs.push(Job {
                buffer,
                label,
                source: Source::Rebased(i as u32),
                bytes,
            });
        }
        // Each level vertex's draw, after the indices that tell it.
        let mut id_buffers = Vec::with_capacity(layout.vertex_buffers.len() + 1);
        for (i, b) in layout.vertex_buffers.iter().enumerate() {
            if b.layout.is_none() {
                id_buffers.push(None);
                continue;
            }
            let bytes = 4 * u64::from(b.vertex_count);
            buffer_bytes += bytes.max(4);
            let label = "level.geom draw ids";
            let buffer = new_buffer(label, BufferKind::Vertex, bytes, 4);
            id_buffers.push(Some(buffer.clone()));
            jobs.push(Job {
                buffer,
                label,
                source: Source::DrawIds(i as u32),
                bytes,
            });
        }
        // The objects' buffers follow the level's.
        let (object_vb, object_ib) = (vertex_buffers.len() as u32, index_buffers.len() as u32);
        // The level's own chunks are the world's.
        let mut object_buffer_bytes: u64 = (chunks.iter())
            .filter(|(c, _)| c & LEVEL_CHUNK != 0)
            .map(|(_, k)| k.vertices.size() + k.indices.size())
            .sum();
        let mut object_bases = vec![0];
        if !objects.vertices.is_empty() {
            // Whole 16-byte vertices: a multiple of 4 bytes, as buffers need.
            let bytes = objects.vertices.len() as u64;
            let label = "object vertices";
            let buffer = new_buffer(label, BufferKind::Vertex, bytes, 0);
            vertex_buffers.push(buffer.clone());
            jobs.push(Job {
                buffer,
                label,
                source: Source::ObjectVertices,
                bytes,
            });
            object_buffer_bytes += bytes;
            // Rebased as they are uploaded, as the level's are (a rebased
            // copy made at once took 2.6 MiB, its 32-bit working copy 4 MiB,
            // in the wasm heap; #357). Each draw reads the vertices from
            // one of `object_bases`, the last at or below its first vertex,
            // its own within 16 bits of it: WebGL 2 has no base vertex, so
            // each base is a vertex array's attribute offset, and the
            // indices stay 16-bit (32-bit took the objects' buffers from 6.0
            // to 19.2 MiB once every detail window was uploaded, #610). A
            // draw whose own vertices pass 16 bits makes them 32-bit, read
            // from vertex 0.
            let label = "object indices";
            let mut tops: HashMap<RangeKey, u32> = HashMap::new();
            for d in draws
                .iter()
                .filter(|d| d.object.is_some() && d.kept.is_none())
            {
                tops.entry(Rebased::key(d)).or_insert_with(|| {
                    let range = d.first_index as usize..(d.first_index + d.index_count) as usize;
                    let top = objects.indices[range].iter().copied().max().unwrap_or(0);
                    u32::from(top) + d.first_vertex
                });
            }
            let mut spans: Vec<(u32, u32)> = tops.iter().map(|(k, &top)| (k.4, top)).collect();
            spans.sort_unstable();
            let limit = u32::from(u16::MAX);
            let wide = spans.iter().any(|&(first, top)| top - first > limit);
            let mut bases: Vec<u32> = Vec::new();
            if !wide {
                for &(first, top) in &spans {
                    if bases.last().is_none_or(|&b| top - b > limit) {
                        bases.push(first);
                    }
                }
            }
            if bases.is_empty() {
                bases.push(0);
            }
            // A vertex buffer index per base, all the one buffer.
            for _ in 1..bases.len() {
                vertex_buffers.push(vertex_buffers[object_vb as usize].clone());
            }
            let mut object_segments: Vec<Segment> = Vec::new();
            for d in draws
                .iter()
                .filter(|d| d.object.is_some() && d.kept.is_none())
            {
                rebased.add(d, || {
                    let at = object_segments.last().map_or(0, |s| s.at + s.count);
                    let g = object_base(&bases, d.first_vertex);
                    object_segments.push(Segment {
                        at,
                        first: d.first_index,
                        count: d.index_count,
                        base: d.first_vertex - bases[g],
                        vb: object_vb + g as u32,
                    });
                    at
                });
            }
            object_bases = bases;
            let count = object_segments.last().map_or(0, |s| s.at + s.count);
            let bytes = (u64::from(count) * if wide { 4 } else { 2 }).max(4);
            object_buffer_bytes += bytes.next_multiple_of(4);
            index_wide.push(wide);
            let buffer = new_buffer(label, BufferKind::Index, bytes, 0);
            index_buffers.push(buffer.clone());
            jobs.push(Job {
                buffer,
                label,
                source: Source::ObjectRebased {
                    segments: object_segments,
                    wide,
                },
                bytes,
            });
        }
        // Then the kept chunks', read where they are.
        let kept_vb = vertex_buffers.len() as u32;
        let mut kept = HashMap::new();
        for (c, chunk) in chunks {
            kept.insert(c, (vertex_buffers.len() as u32, index_buffers.len() as u32));
            vertex_buffers.push(chunk.vertices);
            index_buffers.push(chunk.indices);
            index_wide.push(false);
        }
        Ok(GeometryUpload {
            jobs,
            next: 0,
            at: 0,
            piece: Vec::new(),
            segments,
            uses,
            wide,
            level_segments,
            owned: None,
            id_buffers,
            rebased,
            vertex_buffers,
            index_buffers,
            index_wide,
            vertex_layouts,
            buffer_bytes,
            object_buffer_bytes,
            object_vb,
            object_ib,
            object_bases,
            kept_vb,
            kept,
            ranges: draws.iter().map(Rebased::key).collect(),
            objects: !objects.vertices.is_empty(),
            windows: objects.windows.clone(),
        })
    }

    /// The world of a finished [`GeometryUpload`] (begun with the same
    /// `draws`), with `surfaces` and `sky` as
    /// [`Renderer::create_world_from`] takes them.
    pub fn finish_world(
        &mut self,
        upload: GeometryUpload,
        surfaces: &[Surface<Texture>],
        draws: &[WorldDraw],
        sky: Option<&SkyTextures<Texture>>,
    ) -> Result<World, String> {
        if upload.next < upload.jobs.len() {
            return Err("the geometry is not all uploaded".into());
        }
        if upload.ranges.len() != draws.len()
            || upload
                .ranges
                .iter()
                .zip(draws)
                .any(|(r, d)| *r != Rebased::key(d))
        {
            return Err("the geometry was uploaded for other draws".into());
        }
        let GeometryUpload {
            rebased,
            segments,
            level_segments,
            owned,
            id_buffers,
            vertex_buffers,
            index_buffers,
            index_wide,
            vertex_layouts,
            mut buffer_bytes,
            mut object_buffer_bytes,
            object_vb,
            object_ib,
            object_bases,
            kept_vb,
            kept: kept_chunks,
            objects,
            windows,
            ..
        } = upload;
        let gl = self.gl.clone();
        if self.world_programs.is_none() {
            self.make_world_programs();
        }
        let programs = self.world_programs.as_mut().expect("made");
        buffer_bytes += object_buffer_bytes;

        // Draws that can be drawn: surface present, layouts agree. Object
        // draws are pointed at the objects' buffers.
        let usable = |d: &WorldDraw| {
            surfaces.get(d.surface as usize).is_some_and(|s| {
                if d.object.is_some() {
                    s.program.layout() == VertexLayout::Model && (objects || d.kept.is_some())
                } else {
                    vertex_layouts[d.vertex_buffer as usize].map(VertexLayout::Level)
                        == Some(s.program.layout())
                }
            })
        };
        // Every draw keeps its place (its record's index, which the level's
        // vertices name); those that can't be drawn never are.
        let kept_of: Vec<Option<u32>> = (draws.iter().enumerate())
            .map(|(i, d)| usable(d).then_some(i as u32))
            .collect();
        // Level draws read their rebased ranges from vertex 0.
        let kept: Vec<WorldDraw> = draws
            .iter()
            .copied()
            .map(|mut d| {
                if let Some(&(vb, ib)) = d.kept.and_then(|c| kept_chunks.get(&c)) {
                    // Its range is the chunk's, from the chunk's first vertex.
                    d.vertex_buffer = vb;
                    d.index_buffer = ib;
                    d.first_vertex = 0;
                } else if d.object.is_some() {
                    d.first_index = rebased.first_index(&d);
                    d.vertex_buffer = object_vb + object_base(&object_bases, d.first_vertex) as u32;
                    d.first_vertex = 0;
                    d.index_buffer = object_ib;
                } else if let Some(&(ib, k)) = level_segments.get(&Rebased::key(&d)) {
                    d.first_index = segments[ib as usize][k as usize].at;
                    d.first_vertex = 0;
                }
                d
            })
            .collect();
        // The level draws whose vertices carry `id != SHARED` (`owned_draw`),
        // and those without detail windows (`exclusive`), which `Step::new`
        // statically groups into fixed-range chunks.
        let mut owned_draw = vec![false; draws.len()];
        let mut exclusive = vec![false; draws.len()];
        for o in owned.iter().flatten().flatten() {
            owned_draw[o.2 as usize] = true;
            exclusive[o.2 as usize] = draws[o.2 as usize].windows[1] == 0;
        }
        let usable_count = kept_of.iter().flatten().count();
        let skipped = draws.len() - usable_count;
        let object_draws = (kept.iter().zip(&kept_of))
            .filter(|(d, k)| k.is_some() && d.object.is_some())
            .count();

        let mut records = Vec::with_capacity(kept.len().max(1) * DRAW_BYTES);
        for (d, k) in kept.iter().zip(&kept_of) {
            match (k, surfaces.get(d.surface as usize)) {
                (Some(_), Some(s)) => draw_record(s, d, &mut records),
                _ => records.resize(records.len() + DRAW_BYTES, 0),
            }
        }
        records.resize(records.len().max(DRAW_BYTES), 0);
        buffer_bytes += records.len() as u64;
        object_buffer_bytes += (object_draws * DRAW_BYTES) as u64;
        // Whole rows of the draws texture.
        let rows = (kept.len().max(1) as u32).div_ceil(DRAWS_PER_ROW);
        records.resize(rows as usize * DRAWS_PER_ROW as usize * DRAW_BYTES, 0);
        let width = DRAWS_PER_ROW * DRAW_TEXELS;
        let draws_texture = gl.texture(TexFormat::Rgba32Float, width, rows, 1, false);
        gl.write_texture(&draws_texture, 0, 0, 0, 0, width, rows, &mut records);
        drop(records);
        let frame = gl.buffer(BufferKind::Uniform, FRAME_BYTES);

        // Textures once each (by handle), for their memory; a texture
        // counts as the objects' when no static draw's surface uses it.
        let mut static_surface = vec![false; surfaces.len()];
        for (d, _) in (kept.iter().zip(&kept_of)).filter(|(d, k)| k.is_some() && d.object.is_none())
        {
            static_surface[d.surface as usize] = true;
        }
        let mut textures: Vec<(Texture, bool)> = Vec::new();
        for (s, &st) in surfaces.iter().zip(&static_surface) {
            for t in s.textures.iter().chain([&s.env]).flatten() {
                match textures
                    .iter_mut()
                    .find(|(k, _)| k.texture.same(&t.texture))
                {
                    Some((_, used)) => *used |= st,
                    None => textures.push((t.clone(), st)),
                }
            }
        }
        let (mut texture_bytes, mut object_texture_bytes) = (0, 0);
        for (t, st) in &textures {
            let bytes = t.texture.bytes();
            texture_bytes += bytes;
            if !st {
                object_texture_bytes += bytes;
            }
        }
        let mut textures: Vec<Texture> = textures.into_iter().map(|(t, _)| t).collect();
        // Each surface's textures as bound: white for a missing one, and
        // for a cube map where a 2D texture is read (it has no 2D view on
        // WebGL 2, #492); a map that is not a 6-face square texture binds
        // white (our choice).
        let flat = |t: &Option<Texture>| match t {
            Some(t) if !t.texture.is_cube() => t.texture.clone(),
            _ => programs.white.clone(),
        };
        let surface_textures: Vec<SurfaceTextures> = surfaces
            .iter()
            .map(|s| {
                let [base, second, hemi, detail] = &s.textures;
                let env = match &s.env {
                    Some(t) if t.texture.is_cube() => t.texture.clone(),
                    _ => programs.white_cube.clone(),
                };
                SurfaceTextures {
                    maps: [flat(second), flat(hemi), env],
                    base: [flat(base), flat(detail)],
                }
            })
            .collect();
        let surface_programs: Vec<(gl::Program, RasterState)> = surfaces
            .iter()
            .map(|s| {
                programs.pipeline(
                    &gl,
                    PipelineKey {
                        program: s.program,
                        blend: s.blend,
                        depth_write: s.depth_write,
                    },
                )
            })
            .collect();

        let unblended_trees = programs.unblended_trees;
        let mut pipe_ids: HashMap<PipelineKey, u16> = HashMap::new();
        let mut maps_ids: HashMap<(u32, u32, u32), u16> = HashMap::new();
        let mut base_ids: HashMap<(u32, u32), u16> = HashMap::new();
        let mut surface_pipeline_id = Vec::with_capacity(surfaces.len());
        let mut surface_maps_id = Vec::with_capacity(surfaces.len());
        let mut surface_base_id = Vec::with_capacity(surfaces.len());
        let mut surface_blended = Vec::with_capacity(surfaces.len());
        for (s, t) in surfaces.iter().zip(&surface_textures) {
            let eff_blend = if unblended_trees && s.program == Program::Tree {
                Blend::Off
            } else {
                s.blend
            };
            surface_blended.push(eff_blend != Blend::Off);
            let next_pipe = pipe_ids.len() as u16;
            let pid = *pipe_ids
                .entry(PipelineKey {
                    program: s.program,
                    blend: eff_blend,
                    depth_write: s.depth_write,
                })
                .or_insert(next_pipe);
            surface_pipeline_id.push(pid);

            let mkey = (
                if uses_second(s.program) {
                    t.maps[0].id()
                } else {
                    0
                },
                if uses_hemi(s.program) {
                    t.maps[1].id()
                } else {
                    0
                },
                if uses_env(s.program) {
                    t.maps[2].id()
                } else {
                    0
                },
            );
            let next_maps = maps_ids.len() as u16;
            surface_maps_id.push(*maps_ids.entry(mkey).or_insert(next_maps));

            let bkey = (
                t.base[0].id(),
                if uses_detail(s.program) {
                    t.base[1].id()
                } else {
                    0
                },
            );
            let next_base = base_ids.len() as u16;
            surface_base_id.push(*base_ids.entry(bkey).or_insert(next_base));
        }

        // One vertex array per (vertex buffer, index buffer) the kept draws
        // use, with the instanced record attribute and the draw ids of a level buffer.
        let instances_init = programs.instances.borrow().clone();
        let mut array_keys: HashMap<(u32, u32), u32> = HashMap::new();
        let mut arrays = Vec::new();
        let mut array_wide = Vec::new();
        let arrays_of: Vec<u32> = kept
            .iter()
            .zip(&kept_of)
            .map(|(d, k)| {
                if k.is_none() {
                    return 0;
                }
                *array_keys
                    .entry((d.vertex_buffer, d.index_buffer))
                    .or_insert_with(|| {
                        let layout = surfaces[d.surface as usize].program.layout();
                        let vb = &vertex_buffers[d.vertex_buffer as usize];
                        // An object base's first vertex, as an offset.
                        let offset = (d.vertex_buffer.checked_sub(object_vb))
                            .filter(|_| d.vertex_buffer < kept_vb)
                            .and_then(|g| object_bases.get(g as usize))
                            .map_or(0, |&b| u64::from(b) * MODEL_VERTEX_BYTES as u64);
                        let mut buffers = vec![
                            (vb, offset, vertex_layout(layout)),
                            (&instances_init, 0, &INSTANCE_RECORD),
                        ];
                        if let Some(Some(ids)) = id_buffers.get(d.vertex_buffer as usize) {
                            buffers.push((ids, 0, &ID));
                        }
                        let ib = &index_buffers[d.index_buffer as usize];
                        arrays.push(gl.vertex_array(&buffers, Some(ib)));
                        array_wide.push(index_wide[d.index_buffer as usize]);
                        arrays.len() as u32 - 1
                    })
            })
            .collect();
        let vao_state = RefCell::new(vec![(instances_init.id(), 0u64); arrays.len()]);

        // The draws light passes may draw again (dynamic-lights.md 5.5
        // rule 4), grouped by light program, base texture, VAO and submesh.
        let mut lit: Vec<LitDraw> = (kept.iter().enumerate())
            .filter(|(k, _)| kept_of[*k].is_some())
            .filter_map(|(k, d)| {
                let s = &surfaces[d.surface as usize];
                let light = s.light.filter(|l| l.priority <= 1)?;
                (light.program.layout() == s.program.layout()).then_some(LitDraw {
                    kept: k as u32,
                    program: light.program,
                    surface: d.surface,
                    first_vertex: d.first_vertex,
                })
            })
            .collect();
        lit.sort_by_key(|l| {
            let k = l.kept as usize;
            let d = &kept[k];
            let base_tex_id = surface_textures[l.surface as usize].base[0].id();
            (
                l.program as u8,
                base_tex_id,
                arrays_of[k],
                !owned_draw[k],
                d.first_index,
                d.index_count,
            )
        });
        lit.shrink_to_fit();

        // Section 10.3: step 1 is priorities 0–1, step 5 priorities 2–3,
        // each grouped by state (opaque before blended); strict-sorted
        // draws are step 6. Blended draws within a step keep this fixed
        // order rather than near to far by ssa (our choice: the exact order
        // is unestablished, and a fixed one keeps them in the bundles).
        let mut early = Vec::new();
        let mut late = Vec::new();
        let mut strict = Vec::new();
        for (i, d) in kept.iter().enumerate() {
            if kept_of[i].is_none() {
                continue;
            }
            let s = &surfaces[d.surface as usize];
            if s.strict {
                strict.push((i, *d));
            } else if s.priority <= 1 {
                early.push(i);
            } else {
                late.push(i);
            }
        }
        let order_key = |i: &usize| {
            let d = &kept[*i];
            let surf = d.surface as usize;
            (
                surface_blended[surf],
                surface_pipeline_id[surf],
                surface_maps_id[surf],
                surface_base_id[surf],
                arrays_of[*i],
                !owned_draw[*i],
                d.first_index,
                d.index_count,
            )
        };
        early.sort_by_key(order_key);
        late.sort_by_key(order_key);
        crate::stats::submit();
        gl.flush();
        let order = |v: Vec<usize>| v.into_iter().map(|i| i as u32).collect::<Vec<u32>>();
        let (early, late) = (order(early), order(late));
        let calls: Vec<DrawCall> = kept
            .iter()
            .map(|d| DrawCall {
                surface: d.surface,
                vertex_buffer: d.vertex_buffer,
                index_buffer: d.index_buffer,
                first_index: d.first_index,
                index_count: d.index_count,
                first_vertex: d.first_vertex as i32,
            })
            .collect();
        // Each kept draw's detail windows.
        let detail_of: Vec<[u32; 2]> = (kept.iter().zip(&kept_of))
            .map(|(d, k)| if k.is_some() { d.windows } else { [0, 0] })
            .collect();
        let (sky, sky_error) = match sky.map(|t| SkyResources::new(&gl, t)) {
            Some(Ok(sky)) => {
                for t in sky.textures() {
                    if !textures.iter().any(|k| k.texture.same(&t.texture)) {
                        texture_bytes += t.texture.bytes();
                        textures.push(t.clone());
                    }
                }
                (Some(sky), None)
            }
            Some(Err(e)) => (None, Some(e)),
            None => (None, None),
        };
        let mut buffers: Vec<Buffer> = vertex_buffers;
        buffers.extend(index_buffers);
        buffers.extend(id_buffers.into_iter().flatten());
        Ok(World(Rc::new(Inner {
            arrays,
            array_wide,
            vao_state,
            arrays_of,
            draw_texels: draws_texture,
            kept_of,
            _buffers: buffers,
            _textures: textures,
            frame,
            surface_textures,
            surface_programs,
            surface_programs_mv: RefCell::default(),
            surface_pipeline_id,
            surface_maps_id,
            surface_base_id,
            programs: surfaces.iter().map(|s| s.program).collect(),
            alpha_refs: (surfaces.iter())
                .map(|s| s.alpha_ref.map_or(-1.0, f32::from))
                .collect(),
            flag_texels: surfaces.iter().map(|s| flags_texel(s, None)).collect(),
            bones: RefCell::new((bone_texture(&gl, 1), 1)),
            posed: RefCell::new(HashMap::new()),
            receivers: RefCell::new(HashMap::new()),
            early: Step::new(early, &calls, &exclusive),
            late: Step::new(late, &calls, &exclusive),
            calls,
            owned_draw,
            exclusive,
            strict: RefCell::new(strict),
            lit,
            last_window: RefCell::new(vec![0; detail_of.len()]),
            detail: windows,
            detail_of,
            spheres: RefCell::new(kept.iter().map(|d| d.sphere).collect()),
            sky,
            sky_error,
            draws: usable_count - object_draws,
            skipped,
            buffer_bytes,
            texture_bytes,
            object_draws,
            object_buffer_bytes,
            object_texture_bytes,
        })))
    }

    /// Places draw `draw` (its index among the draws `world` was created
    /// with) at `transform` with bounding sphere `sphere`; a radius of 0
    /// hides it (its screen size is then never above ssa_min, section
    /// 10.2). A draw left out of the world is ignored.
    pub fn place_draw(&self, world: &World, draw: usize, transform: &Mat4, sphere: [f32; 4]) {
        let inner = &world.0;
        let Some(Some(k)) = inner.kept_of.get(draw).copied() else {
            return;
        };
        let mut bytes = Vec::with_capacity(80);
        push_mat(&mut bytes, transform);
        push_vec4(&mut bytes, sphere);
        self.gl.write_texture(
            &inner.draw_texels,
            0,
            0,
            k % DRAWS_PER_ROW * DRAW_TEXELS,
            k / DRAWS_PER_ROW,
            (bytes.len() / 16) as u32,
            1,
            &mut bytes,
        );
        inner.spheres.borrow_mut()[k as usize] = sphere;
        for (i, d) in inner.strict.borrow_mut().iter_mut() {
            if *i == k as usize {
                d.transform = *transform;
                d.sphere = sphere;
            }
        }
    }

    /// Gives object draw `draw` (its index among the draws `world` was
    /// created with) the `L_dynamic_props` `props` (model-shading.md 6),
    /// in its record's c_scale; for object draws only. A draw left out of
    /// the world is ignored.
    pub fn light_draw(&self, world: &World, draw: usize, props: [f32; 4]) {
        let inner = &world.0;
        let Some(Some(k)) = inner.kept_of.get(draw).copied() else {
            return;
        };
        let mut bytes: Vec<u8> = props.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.gl.write_texture(
            &inner.draw_texels,
            0,
            0,
            k % DRAWS_PER_ROW * DRAW_TEXELS + 5,
            k / DRAWS_PER_ROW,
            1,
            1,
            &mut bytes,
        );
        for (i, d) in inner.strict.borrow_mut().iter_mut() {
            if *i == k as usize {
                d.object = Some(props);
            }
        }
    }

    /// The objects' render matrices *K* this frame (model-shading.md 2),
    /// and the first of them each of `draws` (indices among the draws
    /// `world` was created with) is skinned with; `None` draws it at rest.
    /// A draw not named keeps what it had; one left out of the world is
    /// ignored. Only records that change are written.
    pub fn pose_draws(
        &self,
        world: &World,
        matrices: &[BoneMatrix],
        draws: &[(usize, Option<u32>)],
    ) {
        let inner = &world.0;
        if !matrices.is_empty() {
            let rows = (matrices.len() as u32).div_ceil(BONES_PER_ROW);
            let mut bones = inner.bones.borrow_mut();
            if bones.1 < rows {
                *bones = (bone_texture(&self.gl, rows), rows);
            }
            let mut bytes: Vec<u8> =
                Vec::with_capacity((rows * BONES_PER_ROW * BONE_TEXELS) as usize * 16);
            for m in matrices {
                for column in m {
                    bytes.extend(column.iter().flat_map(|v| v.to_le_bytes()));
                }
            }
            bytes.resize((rows * BONES_PER_ROW * BONE_TEXELS) as usize * 16, 0);
            let width = BONES_PER_ROW * BONE_TEXELS;
            self.gl
                .write_texture(&bones.0, 0, 0, 0, 0, width, rows, &mut bytes);
        }
        let mut posed = inner.posed.borrow_mut();
        for &(draw, first) in draws {
            let Some(Some(k)) = inner.kept_of.get(draw).copied() else {
                continue;
            };
            if posed.get(&k).copied() == first {
                continue;
            }
            match first {
                Some(f) => posed.insert(k, f),
                None => posed.remove(&k),
            };
            let mut texel = inner.flag_texels[inner.calls[k as usize].surface as usize];
            texel[3] = first.map_or(0.0, |f| (f + 1) as f32);
            let mut bytes: Vec<u8> = texel.iter().flat_map(|v| v.to_le_bytes()).collect();
            self.gl.write_texture(
                &inner.draw_texels,
                0,
                0,
                k % DRAWS_PER_ROW * DRAW_TEXELS + DRAW_TEXELS - 1,
                k / DRAWS_PER_ROW,
                1,
                1,
                &mut bytes,
            );
        }
    }

    /// The depth buffer for a `width` × `height` target.
    pub(crate) fn depth_texture(&mut self, width: u32, height: u32) -> gl::Texture {
        let fits = self
            .depth
            .as_ref()
            .is_some_and(|d| d.size() == (width, height));
        if !fits {
            self.depth = None;
            self.depth = Some(self.gl.owning(Owner::Targets, || {
                self.gl
                    .texture(TexFormat::Depth32Float, width, height, 1, false)
            }));
        }
        self.depth.clone().expect("depth created")
    }

    /// A framebuffer drawing into `target` with the depth buffer of its
    /// size, kept while both are.
    pub(crate) fn world_framebuffer(&mut self, target: &Target) -> gl::Framebuffer {
        let (w, h) = target.size();
        let depth = self.depth_texture(w, h);
        let kept = self.world_framebuffer.as_ref().filter(|fb| {
            fb.color().is_some_and(|c| c.same(&target.texture.texture))
                && fb.depth().is_some_and(|d| d.same(&depth))
        });
        if let Some(fb) = kept {
            return fb.clone();
        }
        self.world_framebuffer = None;
        let fb = self
            .gl
            .framebuffer(Some(&target.texture.texture), Some(&depth));
        self.world_framebuffer = Some(fb.clone());
        fb
    }
}

/// Which depth pixels of an offscreen world pass must remain valid after it ends.
#[derive(Clone, Copy)]
pub(crate) enum DepthRetain {
    /// Discard the entire depth attachment (`gl.invalidate_depth()`).
    None,
    /// Retain `rect` (`[x, y, w, h]`) inside `tex_size` for a scissored
    /// distortion pass, discarding all depth tiles outside `rect`.
    SubRect {
        rect: [i32; 4],
        tex_size: (u32, u32),
    },
    /// Retain the entire depth attachment.
    Full,
}

/// Where [`Renderer::encode_world`] draws a camera view.
pub(crate) enum WorldTarget<'a> {
    /// Internal top-down `gl::Framebuffer` of `size`, bound and cleared to
    /// `frame.clear` + depth `1.0`, invalidating depth outside `depth_retain`.
    Offscreen {
        framebuffer: &'a gl::Framebuffer,
        size: (u32, u32),
        depth_retain: DepthRetain,
    },
    /// Already-bound external bottom-up `WebGlFramebuffer` at `viewport`
    /// (`[vx, vy, vw, vh]`, `vw > 0`, `vh > 0`), scissored to `viewport` with
    /// optional per-viewport colour/depth clear; the caller invalidates depth
    /// once after all viewports finish.
    External {
        viewport: [i32; 4],
        clear_color: Option<[f32; 4]>,
        clear_depth: Option<f32>,
    },
    /// Already-bound external multiview `XRProjectionLayer` swapchain of `size`
    /// (`[0, 0, size.0, size.1]` across both layers `0..2`), cleared to
    /// `frame.clear` + depth `1.0`; the caller invalidates depth after any
    /// in-pass UI/ray compositing finishes.
    ExternalMultiview { size: (u32, u32) },
}

/// Eye-independent world setup shared across camera views of a [`WorldFrame`]
/// (`docs/architecture/vr.md` §Stereo rendering, #1321).
pub(crate) struct PreparedWorldFrame {
    kept: Option<Vec<bool>>,
    /// The kept draws of the first-person list, strict-sorted ones left
    /// out (hud-first-person-model.md 5.3 step 3).
    first_person: Vec<u32>,
    /// Every kept draw of the frame's first-person models.
    first_person_all: Vec<u32>,
}

impl Renderer {
    /// Prepares the eye-independent world state of `frame` once: draws new
    /// projected light cells, updates receiver records, and expands
    /// `frame.drawn` into the world's `kept` draw bitvec.
    pub(crate) fn prepare_world(&mut self, frame: &WorldFrame) -> PreparedWorldFrame {
        // The projected light texture's cells, then its receivers' records
        // (object-projected-light.md 4, 6), before the frame's geometry.
        if let Some(p) = &frame.projected {
            let _span = tracing::info_span!("render.cells").entered();
            self.draw_cells(frame, p);
            self.place_receivers(&frame.world, p);
        }
        let inner = &frame.world.0;
        let kept_len = inner.spheres.borrow().len();
        // The draws the camera pass keeps, by kept draw.
        let mut kept = frame.drawn.as_ref().map(|drawn| {
            let mut kept = vec![false; kept_len];
            for (w, k) in inner.kept_of.iter().enumerate() {
                if let (Some(k), Some(&d)) = (k, drawn.get(w)) {
                    kept[*k as usize] = d;
                }
            }
            kept
        });
        // hud-first-person-model.md 5.3: the first-person models' draws
        // are the first-person list's (a strict-sorted one the strict
        // step's), no other pass's.
        let mut first_person_all: Vec<u32> = (frame.first_person.iter())
            .flat_map(|f| &f.draws)
            .filter_map(|&w| *inner.kept_of.get(w)?)
            .collect();
        first_person_all.sort_unstable();
        first_person_all.dedup();
        let strict = inner.strict.borrow();
        let is_strict = |k: u32| strict.iter().any(|(i, _)| *i == k as usize);
        let first_person: Vec<u32> = (first_person_all.iter().copied())
            .filter(|&k| !is_strict(k))
            .collect();
        if !first_person.is_empty() {
            let kept = kept.get_or_insert_with(|| vec![true; kept_len]);
            for &k in &first_person {
                kept[k as usize] = false;
            }
        }
        PreparedWorldFrame {
            kept,
            first_person,
            first_person_all,
        }
    }

    /// Draws the world pass of `frame` into `target` (`ssa_min` and
    /// `detail_bounds` evaluated at `lod_size`, clip positions using
    /// `projections`), in the order of section 10.3, for one camera view or,
    /// with two `cams` (`[left, right]`), both eyes in one multiview pass:
    /// that keeps static draws in the union of both eyes' frustums +
    /// `ssa_min` (`may_show_multiview`) and evaluates progressive mesh detail
    /// windows and back-to-front strict sorting at the inter-ocular midpoint
    /// (`docs/architecture/vr.md` §Stereo rendering). `particles` are the
    /// frame's prepared effects. With `first_person`, the first-person
    /// projection as `projections` hold theirs, a single view draws the
    /// frame's first-person list first (hud-first-person-model.md 5.3).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode_world(
        &mut self,
        target: WorldTarget<'_>,
        lod_size: (u32, u32),
        frame: &WorldFrame,
        prepared_world: &PreparedWorldFrame,
        cams: &[CameraView],
        projections: &[Mat4],
        first_person: Option<&Mat4>,
        particles: Option<&crate::particles::PreparedFrame>,
    ) {
        debug_assert!(matches!(cams.len(), 1 | 2) && projections.len() == cams.len());
        let multiview = cams.len() == 2;
        let inner = &frame.world.0;
        if multiview && inner.surface_programs_mv.borrow().is_empty() {
            let programs = self
                .world_programs
                .as_mut()
                .expect("made with the renderer");
            let linked = (inner.programs.iter())
                .map(|&p| programs.program_mv(&self.gl, p))
                .collect();
            *inner.surface_programs_mv.borrow_mut() = linked;
        }
        EMITTED.set([0; 5]);
        let vp0 = multiply(&cams[0].view, &projections[0]);
        let vp1 = if multiview {
            multiply(&cams[1].view, &projections[1])
        } else {
            vp0
        };
        let l = &frame.light;
        let t = frame.time;
        let gl = self.gl.clone();
        let constants = if multiview {
            frame_constants_multiview(frame, &[&cams[0], &cams[1]], &[&vp0, &vp1], lod_size)
        } else {
            frame_constants(frame, &cams[0], &vp0, lod_size)
        };
        gl.write_buffer(&inner.frame, 0, &constants);
        // hud-first-person-model.md 5.3 step 1; view-projection.md 4: VP
        // replaced by V · P_first-person.
        let first_person =
            first_person.filter(|_| !multiview && !prepared_world.first_person.is_empty());
        if let (Some(p), Some(programs)) = (first_person, self.world_programs.as_ref()) {
            let vp = multiply(&cams[0].view, p);
            let constants = frame_constants(frame, &cams[0], &vp, lod_size);
            gl.write_buffer(&programs.first_person_frame, 0, &constants);
        }
        let filtering = frame.filtering;
        let sky = inner.sky.as_ref().zip(frame.sky.as_ref());
        if let Some((resources, sky_frame)) = sky {
            if multiview {
                resources.write_multiview(
                    &gl,
                    sky_frame,
                    [cams[0].eye, cams[1].eye],
                    [&vp0, &vp1],
                    t,
                    filtering.mip_bias,
                );
            } else {
                resources.write(&gl, sky_frame, cams[0].eye, &vp0, t, filtering.mip_bias);
            }
        }

        let (lod_eye, lod_fov) = if multiview {
            (
                std::array::from_fn(|i| (cams[0].eye[i] + cams[1].eye[i]) * 0.5),
                cams[0].fov_y_degrees.min(cams[1].fov_y_degrees),
            )
        } else {
            (cams[0].eye, cams[0].fov_y_degrees)
        };

        // Step 6 order: decreasing squared distance (back to front), the
        // strict-sorted effects among them by their keys (particle-drawing.md
        // 7.3; on equal keys the static draws first, our choice: the queue
        // order of the two is not stated).
        let strict = inner.strict.borrow().clone();
        let distance = |d: &WorldDraw| {
            (0..3)
                .map(|i| (d.sphere[i] - lod_eye[i]).powi(2))
                .sum::<f32>()
        };
        enum Sorted<'a> {
            Static(usize, WorldDraw),
            Effect(&'a crate::particles::Prepared),
        }
        let mut sorted: Vec<(f32, Sorted)> = strict
            .into_iter()
            .map(|(i, d)| (distance(&d), Sorted::Static(i, d)))
            .collect();
        if let Some(prepared) = particles {
            let queue = crate::particles::ParticleQueue::Strict;
            sorted.extend(
                (prepared.draws.iter())
                    .filter(|d| d.queue == queue)
                    .map(|d| (d.key, Sorted::Effect(d))),
            );
        }
        sorted.sort_by(|a, b| b.0.total_cmp(&a.0));

        let excluded = &prepared_world.first_person_all;
        let lights = tracing::info_span!("render.lights").in_scope(|| {
            if multiview {
                self.prepare_lights(frame, &[&vp0, &vp1], excluded)
            } else {
                self.prepare_lights(frame, &[&vp0], excluded)
            }
        });
        let details = frame.details.as_ref().filter(|d| {
            let _span = tracing::info_span!("render.details").entered();
            if multiview {
                self.details.prepare_multiview(
                    &gl,
                    d,
                    [&vp0, &vp1],
                    [l.ambient, l.hemi, l.sun_color],
                    filtering.mip_bias,
                )
            } else {
                self.details.prepare(
                    &gl,
                    d,
                    &vp0,
                    [l.ambient, l.hemi, l.sun_color],
                    filtering.mip_bias,
                )
            }
        });
        let billboards = frame.billboards.as_ref().filter(|b| {
            if multiview {
                self.billboards
                    .prepare_multiview(&gl, b, [&vp0, &vp1], l, filtering.mip_bias)
            } else {
                self.billboards.prepare(&gl, b, &vp0, l, filtering.mip_bias)
            }
        });
        let programs = self
            .world_programs
            .as_ref()
            .expect("made with the renderer");

        use crate::particles::ParticleQueue;
        use crate::stats::{Part, set_part};

        enum StrictAction<'a> {
            Static(StaticBatch),
            Effect(&'a crate::particles::Prepared, std::ops::Range<u32>),
        }

        // Gather all world static, light and strict batches and upload their
        // per-instance record indices once before opening the render pass.
        let planes0 = frustum_planes(&vp0);
        let planes1 = if multiview {
            frustum_planes(&vp1)
        } else {
            planes0
        };
        let ssa0 = ssa_min(
            lod_size.0,
            lod_size.1,
            cams[0].fov_y_degrees,
            frame.geometry_lod,
        );
        let ssa1 = if multiview {
            ssa_min(
                lod_size.0,
                lod_size.1,
                cams[1].fov_y_degrees,
                frame.geometry_lod,
            )
        } else {
            ssa0
        };
        let bounds = detail_bounds(lod_size.0, lod_size.1, lod_fov, frame.geometry_lod);
        let mut strict_actions: Vec<StrictAction<'_>> = Vec::with_capacity(sorted.len());
        let instances_buf = {
            let _span = tracing::info_span!("render.batches").entered();
            let spheres = inner.spheres.borrow();
            let mut last_window = inner.last_window.borrow_mut();
            let kept = prepared_world.kept.as_deref();
            let in_pass = |i: u32| kept.is_none_or(|k| k[i as usize]);
            let may = |i: u32| {
                if multiview {
                    may_show_multiview(
                        spheres[i as usize],
                        &[planes0, planes1],
                        [cams[0].eye, cams[1].eye],
                        [ssa0, ssa1],
                    )
                } else {
                    may_show(spheres[i as usize], &planes0, cams[0].eye, ssa0)
                }
            };
            let shows = |i: u32| in_pass(i) && may(i);
            // A first-person draw is never drawn in a range with others.
            let first_person_draw = |i: u32| prepared_world.first_person.contains(&i);
            let hidden = |i: u32| !in_pass(i) && (may(i) || first_person_draw(i));
            let mut drawn_range = |k: u32| -> std::ops::Range<u32> {
                let ku = k as usize;
                let [first, count] = inner.detail_of[ku];
                if count == 0 {
                    let d = &inner.calls[ku];
                    return d.first_index..d.first_index + d.index_count;
                }
                let window = detail_window(spheres[ku], lod_eye, bounds, count as usize);
                if let Some(j) = window {
                    last_window[ku] = j as u32;
                }
                match window.filter(|&j| j < count as usize) {
                    Some(j) => {
                        let w = inner.detail[first as usize + j];
                        let start = inner.calls[ku].first_index + w.offset();
                        start..start + w.index_count()
                    }
                    None => {
                        let d = &inner.calls[ku];
                        d.first_index..d.first_index + d.index_count
                    }
                }
            };

            let has_multi_draw = gl.has_multi_draw();
            let mut scratch = programs.scratch.borrow_mut();
            let WorldScratch {
                instances,
                multi_counts,
                multi_offsets,
                early,
                late,
                first_person: first_person_batches,
                light_passes,
                light_batches,
                run,
            } = &mut *scratch;
            instances.clear();
            multi_counts.clear();
            multi_offsets.clear();

            // hud-first-person-model.md 5.3: the first-person list, each
            // mesh passing the small-part test (object-detail-level.md 3)
            // without a frustum test, in increasing order of its projected
            // size measure, at its detail window.
            first_person_batches.clear();
            if first_person.is_some() {
                let eye = cams[0].eye;
                let mut list: Vec<(f32, u32)> = (prepared_world.first_person.iter())
                    .filter_map(|&k| {
                        let s = spheres[k as usize];
                        let d2: f32 = (0..3).map(|i| (eye[i] - s[i]).powi(2)).sum();
                        let measure = s[3] / (d2 + 1e-5);
                        (s[3] > 0.0 && measure > ssa0 * 0.99).then_some((measure, k))
                    })
                    .collect();
                list.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, k) in list {
                    let range = drawn_range(k);
                    if range.is_empty() {
                        continue;
                    }
                    let ku = k as usize;
                    let first_instance = if inner.owned_draw[ku] {
                        OWNED_SINGLE
                    } else {
                        instances.push(k);
                        instances.len() as u32 - 1
                    };
                    first_person_batches.push(StaticBatch {
                        surface: inner.calls[ku].surface,
                        array: inner.arrays_of[ku],
                        first_index: range.start,
                        index_count: range.len() as u32,
                        first_instance,
                        count: 1,
                        kind: BatchKind::Object,
                    });
                }
            }

            gather_static_batches(
                inner,
                &inner.early,
                has_multi_draw,
                early,
                instances,
                multi_counts,
                multi_offsets,
                run,
                shows,
                hidden,
                &mut drawn_range,
            );
            if self.light_textures.is_some() && !lights.is_empty() {
                gather_light_batches(
                    inner,
                    &lights,
                    has_multi_draw,
                    light_passes,
                    light_batches,
                    instances,
                    multi_counts,
                    multi_offsets,
                    run,
                    &mut drawn_range,
                );
            } else {
                light_passes.clear();
                light_batches.clear();
            }
            gather_static_batches(
                inner,
                &inner.late,
                has_multi_draw,
                late,
                instances,
                multi_counts,
                multi_offsets,
                run,
                shows,
                hidden,
                &mut drawn_range,
            );

            let mut pending_effect: Option<(&crate::particles::Prepared, std::ops::Range<u32>)> =
                None;
            for (_, item) in sorted {
                let (i, d) = match item {
                    Sorted::Static(i, _) if !shows(i as u32) => continue,
                    Sorted::Static(i, d) => (i, d),
                    Sorted::Effect(e) => {
                        match &mut pending_effect {
                            Some((prev, range))
                                if crate::particles::can_coalesce_strict(
                                    &prev.pass_key,
                                    range,
                                    &e.pass_key,
                                    &e.indices,
                                ) =>
                            {
                                range.end = e.indices.end;
                            }
                            Some((prev, range)) => {
                                strict_actions.push(StrictAction::Effect(prev, range.clone()));
                                *pending_effect.as_mut().expect("some") = (e, e.indices.clone());
                            }
                            None => {
                                pending_effect = Some((e, e.indices.clone()));
                            }
                        }
                        continue;
                    }
                };
                if let Some((prev, range)) = pending_effect.take() {
                    strict_actions.push(StrictAction::Effect(prev, range));
                }
                let range = drawn_range(i as u32);
                if range.is_empty() {
                    continue;
                }
                let a = inner.arrays_of[i];
                let su = d.surface as usize;
                let state_key = (
                    inner.surface_pipeline_id[su],
                    inner.surface_maps_id[su],
                    inner.surface_base_id[su],
                );
                if inner.owned_draw[i] {
                    if let Some(StrictAction::Static(prev)) = strict_actions.last_mut()
                        && prev.first_instance == OWNED_SINGLE
                        && prev.array == a
                        && (
                            inner.surface_pipeline_id[prev.surface as usize],
                            inner.surface_maps_id[prev.surface as usize],
                            inner.surface_base_id[prev.surface as usize],
                        ) == state_key
                        && prev.first_index + prev.index_count == range.start
                    {
                        prev.index_count += range.len() as u32;
                        prev.count += 1;
                    } else {
                        strict_actions.push(StrictAction::Static(StaticBatch {
                            surface: d.surface,
                            array: a,
                            first_index: range.start,
                            index_count: range.len() as u32,
                            first_instance: OWNED_SINGLE,
                            count: 1,
                            kind: BatchKind::Strict,
                        }));
                    }
                } else if let Some(StrictAction::Static(prev)) = strict_actions.last_mut()
                    && prev.first_instance < OWNED_MULTI
                    && prev.surface == d.surface
                    && prev.array == a
                    && prev.first_index == range.start
                    && prev.index_count == range.len() as u32
                {
                    instances.push(i as u32);
                    prev.count += 1;
                } else {
                    let first_instance = instances.len() as u32;
                    instances.push(i as u32);
                    strict_actions.push(StrictAction::Static(StaticBatch {
                        surface: d.surface,
                        array: a,
                        first_index: range.start,
                        index_count: range.len() as u32,
                        first_instance,
                        count: 1,
                        kind: BatchKind::Strict,
                    }));
                }
            }
            if let Some((prev, range)) = pending_effect.take() {
                strict_actions.push(StrictAction::Effect(prev, range));
            }
            gl.prepare_multi_draw(multi_counts, multi_offsets);
            programs.upload_instances(&gl, instances)
        };

        // The pass's commands, to the end of the world (#1384).
        let _pass = tracing::info_span!("render.pass").entered();
        let (viewport, depth_retain) = match target {
            WorldTarget::Offscreen {
                framebuffer,
                size,
                depth_retain,
            } => {
                let [r, g, b] = frame.clear;
                Self::begin_pass_named(
                    &gl,
                    "world",
                    framebuffer,
                    size,
                    Some([r, g, b, 1.0]),
                    Some(1.0),
                );
                ([0, 0, size.0 as i32, size.1 as i32], depth_retain)
            }
            WorldTarget::External {
                viewport,
                clear_color,
                clear_depth,
            } => {
                gl.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
                gl.depth_range(0.0, 1.0);
                gl.set_scissor(Some(viewport));
                if clear_color.is_some() || clear_depth.is_some() {
                    gl.clear(clear_color, clear_depth);
                }
                (viewport, DepthRetain::Full)
            }
            WorldTarget::ExternalMultiview { size } => {
                let vp = [0, 0, size.0 as i32, size.1 as i32];
                gl.viewport(0, 0, vp[2], vp[3]);
                gl.depth_range(0.0, 1.0);
                gl.set_scissor(None);
                let [r, g, b] = frame.clear;
                gl.clear(Some([r, g, b, 1.0]), Some(1.0));
                (vp, DepthRetain::Full)
            }
        };
        // Section 10.3: step 1, the sky (step 3, sky.md section 10), step
        // 5, then step 6; the effects within steps 1, 5 and 6
        // (particle-drawing.md 7.4).
        let scratch = programs.scratch.borrow();
        let mut vao_state = inner.vao_state.borrow_mut();

        // hud-first-person-model.md 5.3: the first-person list first in the
        // frame, after the depth clear, in the depth range [0, 0.02].
        if first_person.is_some() && !scratch.first_person.is_empty() {
            set_part(Part::WorldEarly);
            gl.depth_range(0.0, FIRST_PERSON_DEPTH);
            draw_static_batches(
                &gl,
                programs,
                inner,
                &programs.first_person_frame,
                &scratch.first_person,
                &instances_buf,
                &mut vao_state,
                multiview,
            );
            gl.depth_range(0.0, 1.0);
        }
        set_part(Part::WorldEarly);
        draw_static_batches(
            &gl,
            programs,
            inner,
            &inner.frame,
            &scratch.early,
            &instances_buf,
            &mut vao_state,
            multiview,
        );
        if let Some(prepared) = particles {
            set_part(Part::Particles);
            prepared.draw_queue(&gl, &self.particles, ParticleQueue::Early, multiview);
        }
        // The detail objects after the priority 0–1 draws, before the sky
        // (detail-objects.md 6.1).
        if let Some(d) = details {
            set_part(Part::Details);
            self.details.draw(&gl, d, multiview);
        }
        // The billboards: element 4 before the sky (static-shading.md 10.3
        // step 2); element 1 after the light passes, below.
        if let Some(b) = billboards {
            set_part(Part::Billboards);
            self.billboards.draw(&gl, b, true, multiview);
        }
        if let Some((resources, sky_frame)) = sky {
            set_part(Part::Sky);
            resources.draw(&gl, &programs.sky, sky_frame, viewport, multiview);
        }
        set_part(Part::Lights);
        // The light passes follow the sky and precede the billboards'
        // blended pass (dynamic-lights.md 5.1; particle-drawing.md 7.4).
        if let Some(textures) = self
            .light_textures
            .as_ref()
            .filter(|_| !scratch.light_passes.is_empty())
        {
            let light_map = if multiview {
                programs
                    .light_programs_mv
                    .as_ref()
                    .expect("multiview light programs")
            } else {
                &programs.light_programs
            };
            inner.bind_frame(&gl, programs);
            gl.set_raster(&LIGHT_RASTER);
            let mut program = None;
            let mut base_tex = 0u32;
            let mut array = None;
            for (offset, spot, batch_range) in &scratch.light_passes {
                // Point: s_lmap and s_att the round falloff; spot: s_lmap
                // the projected pattern, s_att the depth falloff (6.2).
                let (lmap, att) = if *spot {
                    (&textures.att, &textures.attclip)
                } else {
                    (&textures.attpoint, &textures.attpoint)
                };
                crate::stats::bind_group();
                gl.bind_uniforms(
                    points::LIGHT,
                    &programs.light_constants,
                    u64::from(*offset),
                    LIGHT_SLOT,
                );
                gl.bind_texture(units::LIGHT_MAP, &lmap.texture, &programs.light_sampler);
                gl.bind_texture(units::LIGHT_ATT, &att.texture, &programs.light_sampler);
                for b in
                    &scratch.light_batches[batch_range.start as usize..batch_range.end as usize]
                {
                    let p = &light_map[&b.program];
                    if program != Some(b.program) {
                        program = Some(b.program);
                        crate::stats::pipeline();
                        gl.use_program(p);
                    }
                    if base_tex != b.base_tex_id {
                        base_tex = b.base_tex_id;
                        crate::stats::bind_group();
                        let t = &inner.surface_textures[b.surface as usize];
                        gl.bind_texture(units::BASE, &t.base[0], &programs.samplers[0]);
                    }
                    inner.bind_batch_array(
                        &gl,
                        &mut array,
                        &mut vao_state,
                        &instances_buf,
                        b.array,
                        b.first_instance,
                    );
                    crate::stats::draw();
                    emitted(Kind::Light);
                    let wide = inner.array_wide[b.array as usize];
                    if b.first_instance == OWNED_MULTI {
                        gl.multi_draw_elements_prepared(
                            C::TRIANGLES,
                            wide,
                            b.first_index,
                            b.index_count,
                        );
                    } else {
                        gl.draw_elements(
                            C::TRIANGLES,
                            b.first_index,
                            b.index_count,
                            wide,
                            b.instances,
                        );
                    }
                }
            }
        }
        if let Some(b) = billboards {
            set_part(Part::Billboards);
            self.billboards.draw(&gl, b, false, multiview);
        }
        set_part(Part::WorldLate);
        draw_static_batches(
            &gl,
            programs,
            inner,
            &inner.frame,
            &scratch.late,
            &instances_buf,
            &mut vao_state,
            multiview,
        );
        let mut particle_state = crate::particles::ParticleDrawState::default();
        if let Some(prepared) = particles {
            set_part(Part::Particles);
            prepared.draw_queue_with_state(
                &gl,
                &self.particles,
                ParticleQueue::Late,
                multiview,
                &mut particle_state,
            );
            // The portal fade (portal-fade.md 5).
            prepared.draw_queue_with_state(
                &gl,
                &self.particles,
                ParticleQueue::Fade,
                multiview,
                &mut particle_state,
            );
        }
        let mut strict_frame_bound = false;
        let mut strict_state = SurfaceBindState::default();
        for action in strict_actions {
            match action {
                StrictAction::Effect(prev, range) => {
                    strict_frame_bound = false;
                    strict_state = SurfaceBindState::default();
                    if let Some(prepared) = particles {
                        set_part(Part::Particles);
                        prepared.draw_range(
                            &gl,
                            &self.particles,
                            prev,
                            range,
                            multiview,
                            &mut particle_state,
                        );
                    }
                }
                StrictAction::Static(b) => {
                    particle_state = crate::particles::ParticleDrawState::default();
                    set_part(Part::Strict);
                    if !strict_frame_bound {
                        strict_frame_bound = true;
                        inner.bind_frame(&gl, programs);
                    }
                    strict_state.bind_surface(&gl, programs, inner, b.surface, multiview);
                    inner.bind_batch_array(
                        &gl,
                        &mut strict_state.array,
                        &mut vao_state,
                        &instances_buf,
                        b.array,
                        b.first_instance,
                    );
                    crate::stats::draw();
                    emitted(Kind::Strict);
                    let wide = inner.array_wide[b.array as usize];
                    let inst = if b.first_instance == OWNED_SINGLE {
                        1
                    } else {
                        b.count
                    };
                    gl.draw_elements(C::TRIANGLES, b.first_index, b.index_count, wide, inst);
                }
            }
        }
        // Step 7: the glows (glows.md section 4).
        if let Some(prepared) = particles {
            set_part(Part::Particles);
            prepared.draw_queue_with_state(
                &gl,
                &self.particles,
                ParticleQueue::Glow,
                multiview,
                &mut particle_state,
            );
            // The bullet tracers, after every step of 10.3
            // (bullet-tracers.md 3; TODO(#1734): the depth they are tested
            // against).
            prepared.draw_queue_with_state(
                &gl,
                &self.particles,
                ParticleQueue::Tracer,
                multiview,
                &mut particle_state,
            );
        }
        match depth_retain {
            DepthRetain::None => gl.invalidate_depth(),
            DepthRetain::SubRect { rect, tex_size } => {
                gl.invalidate_depth_outside(rect, tex_size);
            }
            DepthRetain::Full => {}
        }
        set_part(Part::Screen);
    }

    /// Draws the cells of `p` into the projected light texture
    /// (object-projected-light.md 4): its depth cleared once, then each
    /// cell cleared to its colour and its draws drawn with element 4 of
    /// their surfaces, with the cell's camera.
    fn draw_cells(&mut self, frame: &WorldFrame, p: &ProjectedFrame) {
        let inner = &frame.world.0;
        let gl = self.gl.clone();
        let Some(programs) = self.world_programs.as_mut() else {
            return;
        };
        // The cells new to the texture: given out since last drawn, or
        // every one for another world.
        let cells: Vec<&ProjectedCell> = {
            let mut drawn = programs.projector.drawn.borrow_mut();
            let same =
                (drawn.0.as_ref()).is_some_and(|w| std::ptr::eq(w.as_ptr(), Rc::as_ptr(inner)));
            if !same {
                drawn.0 = Some(Rc::downgrade(&frame.world.0));
                drawn.1.fill(0);
            }
            (p.cells.iter())
                .filter(|c| {
                    let Some(v) = drawn.1.get_mut(c.slot as usize) else {
                        return false;
                    };
                    std::mem::replace(v, c.version) != c.version
                })
                .map(|c| &**c)
                .collect()
        };
        if cells.is_empty() {
            return;
        }
        // Each surface program's element 4, linked before drawing.
        let mut cell_programs: HashMap<Program, Option<gl::Program>> = HashMap::new();
        for cell in &cells {
            for &d in &cell.draws {
                let Some(Some(k)) = inner.kept_of.get(d as usize).copied() else {
                    continue;
                };
                let program = inner.programs[inner.calls[k as usize].surface as usize];
                cell_programs
                    .entry(program)
                    .or_insert_with(|| programs.cell_program(&gl, program));
            }
        }
        let programs = &*programs;
        let projector = &programs.projector;
        let size = (PROJECTOR_SIZE, PROJECTOR_SIZE);
        Renderer::begin_pass_named(&gl, "shadow", &projector.framebuffer, size, None, Some(1.0));
        gl.bind_texture(units::RECORDS, &inner.draw_texels, &programs.nearest);
        gl.bind_texture(units::BONES, &inner.bones.borrow().0, &programs.nearest);
        let cell_cam = frame.camera_view();
        let instances_buf = programs.instances.borrow().clone();
        let mut vao_state = inner.vao_state.borrow_mut();
        for (n, cell) in cells.iter().enumerate() {
            let offset = n as u64 * CELL_SLOT;
            let constants = frame_constants(frame, &cell_cam, &cell.view_projection, size);
            gl.write_buffer(&projector.constants, offset, &constants);
            crate::stats::bind_group();
            gl.bind_uniforms(points::WORLD, &projector.constants, offset, FRAME_BYTES);
            // The cell's pixels: our frames' rows run from the picture's
            // top, as the cell's camera draws them.
            let x = (cell.slot % CELLS_PER_ROW * CELL_SIZE) as i32;
            let y = (cell.slot / CELLS_PER_ROW * CELL_SIZE) as i32;
            let side = CELL_SIZE as i32;
            gl.viewport(x, y, side, side);
            let [r, g, b, a] = cell.clear.map(|c| f32::from(c) / 255.0);
            gl.clear_rect([x, y, side, side], [r, g, b, a]);
            gl.set_raster(&CELL_RASTER);
            let mut active_program = None;
            let mut surface = None;
            let mut active_array = None;
            for &d in &cell.draws {
                let Some(Some(k)) = inner.kept_of.get(d as usize).copied() else {
                    continue;
                };
                let call = &inner.calls[k as usize];
                let program = inner.programs[call.surface as usize];
                let Some(Some(gp)) = cell_programs.get(&program) else {
                    continue;
                };
                if active_program != Some(program) {
                    active_program = Some(program);
                    crate::stats::pipeline();
                    gl.use_program(gp);
                }
                if surface != Some(call.surface) {
                    surface = Some(call.surface);
                    inner.bind_textures(&gl, programs, call.surface);
                }
                let a = inner.arrays_of[k as usize];
                inner.bind_batch_array(
                    &gl,
                    &mut active_array,
                    &mut vao_state,
                    &instances_buf,
                    a,
                    OWNED_SINGLE,
                );
                crate::stats::draw();
                let wide = inner.array_wide[a as usize];
                let range = inner.cell_range(k);
                gl.draw_elements(C::TRIANGLES, range.start, range.len() as u32, wide, 1);
            }
        }
    }

    /// Writes the receivers' slot constants into their records, and clears
    /// them from the draws no longer receivers (object-projected-light.md
    /// 6): c_bias = (C′, h), params = (slot + 1, 0, 0, alpha reference);
    /// only records that change are written.
    fn place_receivers(&self, world: &World, p: &ProjectedFrame) {
        let inner = &world.0;
        let mut now: HashMap<u32, [f32; 8]> = HashMap::with_capacity(p.receivers.len());
        let aref = |k: u32| inner.alpha_refs[inner.calls[k as usize].surface as usize];
        for r in &p.receivers {
            let Some(Some(k)) = inner.kept_of.get(r.draw as usize).copied() else {
                continue;
            };
            let [x, y, z] = r.centre;
            now.insert(k, [x, y, z, r.h, (r.slot + 1) as f32, 0.0, 0.0, aref(k)]);
        }
        let mut last = inner.receivers.borrow_mut();
        let write = |k: u32, texel: u32, values: &[f32]| {
            let mut bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
            self.gl.write_texture(
                &inner.draw_texels,
                0,
                0,
                k % DRAWS_PER_ROW * DRAW_TEXELS + texel,
                k / DRAWS_PER_ROW,
                (values.len() / 4) as u32,
                1,
                &mut bytes,
            );
        };
        for (&k, v) in &now {
            if last.get(&k) != Some(v) {
                write(k, 6, v);
            }
        }
        for &k in last.keys() {
            if !now.contains_key(&k) {
                write(k, 7, &[0.0, 0.0, 0.0, aref(k)]);
            }
        }
        *last = now;
    }

    /// The world's programs for the trees' blending, with the light
    /// textures given so far.
    pub(crate) fn make_world_programs(&mut self) {
        let programs = self.gl.owning(Owner::Renderer, || {
            WorldPrograms::new(&self.gl, self.unblended_trees)
        });
        self.world_programs = Some(programs);
    }

    /// The world's draw calls emitted in the last world frame encoded, by
    /// kind ([`CALL_KINDS`]; #443).
    pub fn world_calls_emitted(&self) -> [u32; 5] {
        EMITTED.get()
    }

    /// Tests only: draws the trees without blending (worlds made after).
    /// The Mac's GPU doesn't repeat the blended trees' pixels exactly from
    /// one drawing of a frame to the next (#435), so frames that should be
    /// the same are compared exactly this way.
    pub fn set_unblended_trees(&mut self, on: bool) {
        self.unblended_trees = on;
        self.make_world_programs();
    }

    /// The draws the last frame's light passes drew, over all passes.
    pub fn light_draws(&self) -> usize {
        self.light_draws
    }

    /// Gives the light passes their attenuation textures
    /// (dynamic-lights.md 6.4); without them no light pass is drawn.
    pub fn set_light_textures(&mut self, textures: LightTextures) {
        self.light_textures = Some(textures);
    }

    /// Writes the constants of `frame`'s light passes and returns each
    /// pass with draws: its constants' offset, whether it is a spot pass,
    /// and the lit draws (indices into the world's) that its frustum and
    /// the camera's view-projection `camera` meet: a superset of those the
    /// camera's pass submitted (section 5.5, rule 1, as level.md 9.2
    /// allows); the projected-size rule 3 is the shaders' as in the
    /// camera's pass.
    /// The first-person models' kept draws `excluded` are left out.
    // TODO(#1857): the first-person models' part of each pass
    // (hud-first-person-model.md 5.4; dynamic-lights.md 5.5): the element
    // they are drawn with there is a review gap.
    fn prepare_lights(
        &mut self,
        frame: &WorldFrame,
        cameras: &[&Mat4],
        excluded: &[u32],
    ) -> Vec<(u32, bool, Vec<u32>)> {
        let Some(p) = self.world_programs.as_mut() else {
            return Vec::new();
        };
        self.light_draws = 0;
        if frame.lights.is_empty() || self.light_textures.is_none() {
            return Vec::new();
        }
        p.light_room(&self.gl, frame.lights.len() as u64);
        let inner = &frame.world.0;
        let spheres = inner.spheres.borrow();
        // The lit draws any active camera frustum meets, once for every pass.
        let cam_planes: Vec<[[f32; 4]; 6]> = cameras.iter().map(|m| frustum_planes(m)).collect();
        let seen: Vec<u32> = (inner.lit.iter().enumerate())
            .filter(|(_, d)| {
                let s = spheres[d.kept as usize];
                s[3] > 0.0 && cam_planes.iter().any(|c| meets(c, s)) && !excluded.contains(&d.kept)
            })
            .map(|(j, _)| j as u32)
            .collect();
        let mut constants = vec![0u8; frame.lights.len() * LIGHT_SLOT as usize];
        let mut out = Vec::new();
        for (i, l) in frame.lights.iter().enumerate() {
            let planes = frustum_planes(&l.frustum);
            let draws: Vec<u32> = (seen.iter().copied())
                .filter(|&j| meets(&planes, spheres[inner.lit[j as usize].kept as usize]))
                .collect();
            if draws.is_empty() {
                continue;
            }
            let at = i * LIGHT_SLOT as usize;
            let bytes = light_constants(l);
            constants[at..at + bytes.len()].copy_from_slice(&bytes);
            out.push((at as u32, l.spot, draws));
        }
        if !out.is_empty() {
            self.gl.write_buffer(&p.light_constants, 0, &constants);
        }
        self.light_draws = out.iter().map(|(_, _, d)| d.len()).sum();
        out
    }
}
