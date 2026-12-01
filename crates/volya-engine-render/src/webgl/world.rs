// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A level's static world on WebGL 2 (docs/behavior/static-shading.md): `level.geom`'s vertex and index
//! buffers uploaded as stored, the level's index ranges rebased at upload
//! (WebGL 2 has no base vertex), one vertex array per (vertex layout,
//! vertex buffer, index buffer), the per-draw records in a texture, and a
//! shared draw's record named by the first-instance uniform (WebGL 2 has no
//! base instance), set only when it changes.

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

/// Draws the draws of `step` that `shows` may show, in order: consecutive
/// draws of one surface and buffers whose vertices are their own and whose
/// ranges follow one another as one call (the same triangles in the same
/// order, #387).
#[allow(clippy::too_many_arguments)]
fn draw_static(
    gl: &Gl,
    programs: &WorldPrograms,
    inner: &Inner,
    step: &Step,
    multiview: bool,
    shows: impl Fn(u32) -> bool,
    hidden: impl Fn(u32) -> bool,
    drawn_range: impl Fn(u32) -> std::ops::Range<u32>,
) {
    use crate::stats::StaticCall;
    /// A call being gathered: draws whose vertices are their own with
    /// consecutive index ranges.
    struct Pending {
        range: std::ops::Range<u32>,
        surface: u32,
        draws: u32,
        wide: bool,
    }
    let flush = |pending: &mut Option<Pending>| {
        if let Some(Pending {
            range,
            surface,
            draws,
            wide,
        }) = pending.take()
        {
            crate::stats::draw();
            crate::stats::static_call(
                inner.programs[surface as usize].name(),
                StaticCall::Merged,
                draws,
            );
            emitted(Kind::Merged);
            gl.set_first_instance(&inner.surface_program(surface, multiview), 0);
            gl.draw_elements(C::TRIANGLES, range.start, range.len() as u32, wide, 1);
        }
    };
    inner.bind_frame(gl, programs);
    let mut surface = None;
    let mut array = None;
    let mut pending: Option<Pending> = None;
    for group in &step.groups {
        let members = &step.order[group.start as usize..group.end as usize];
        let i = members[0];
        // A group of draws with their own vertices is drawn whole when any
        // of them may show (the rest yield no pixels), so its index range
        // is the same every frame: WebKit checks each range a draw call
        // hasn't used before on the GPU (#437).
        if !members.iter().any(|&m| shows(m)) {
            continue;
        }
        // A member that may show but the camera pass left out
        // (`hidden`): the group's other members are drawn in runs without
        // it.
        if inner.exclusive[i as usize] && members.iter().any(|&m| hidden(m)) {
            let d = &inner.calls[i as usize];
            if surface != Some(d.surface) {
                flush(&mut pending);
                surface = Some(d.surface);
                inner.bind_surface(gl, programs, d.surface, multiview);
            }
            let a = inner.arrays_of[i as usize];
            if array != Some(a) {
                flush(&mut pending);
                array = Some(a);
                crate::stats::buffer();
                gl.bind_vertex_array(&inner.arrays[a as usize]);
            }
            flush(&mut pending);
            let wide = inner.index_wide[d.index_buffer as usize];
            for run in members.split(|&m| hidden(m)) {
                if run.iter().any(|&m| shows(m)) {
                    let (first, last) = (
                        &inner.calls[run[0] as usize],
                        &inner.calls[run[run.len() - 1] as usize],
                    );
                    pending = Some(Pending {
                        range: first.first_index..last.first_index + last.index_count,
                        surface: d.surface,
                        draws: run.len() as u32,
                        wide,
                    });
                    flush(&mut pending);
                }
            }
            continue;
        }
        let d = &inner.calls[i as usize];
        // Rebased at upload: WebGL 2 has no base vertex.
        debug_assert_eq!(d.first_vertex, 0);
        if surface != Some(d.surface) {
            flush(&mut pending);
            surface = Some(d.surface);
            inner.bind_surface(gl, programs, d.surface, multiview);
        }
        let a = inner.arrays_of[i as usize];
        if array != Some(a) {
            flush(&mut pending);
            array = Some(a);
            crate::stats::buffer();
            gl.bind_vertex_array(&inner.arrays[a as usize]);
        }
        let wide = inner.index_wide[d.index_buffer as usize];
        let range = d.first_index..d.first_index + d.index_count;
        let program = inner.programs[d.surface as usize];
        if inner.exclusive[i as usize] {
            flush(&mut pending);
            let last = &inner.calls[*members.last().expect("a member") as usize];
            pending = Some(Pending {
                range: range.start..last.first_index + last.index_count,
                surface: d.surface,
                draws: members.len() as u32,
                wide,
            });
            continue;
        }
        // A draw alone, as its own instance (its record).
        flush(&mut pending);
        crate::stats::draw();
        let kind = if program.is_model() {
            StaticCall::Object
        } else {
            StaticCall::Shared
        };
        crate::stats::static_call(program.name(), kind, 1);
        emitted(if program.is_model() {
            Kind::Object
        } else {
            Kind::Single
        });
        gl.set_first_instance(&inner.surface_program(d.surface, multiview), i);
        let range = drawn_range(i);
        gl.draw_elements(C::TRIANGLES, range.start, range.len() as u32, wide, 1);
    }
    flush(&mut pending);
}

struct Inner {
    /// Each vertex array, one per (vertex buffer, index buffer) the kept
    /// draws use (their layouts agree with their programs'), and each kept
    /// draw's.
    arrays: Vec<VertexArray>,
    arrays_of: Vec<u32>,
    /// Each index buffer's indices: 16-bit as stored, 32-bit where indices
    /// rebased past 16 bits.
    index_wide: Vec<bool>,
    /// Per-draw data, one record per kept draw, RGBA32F texels
    /// ([`DRAW_TEXELS`] a record, [`DRAWS_PER_ROW`] records a row);
    /// placements rewrite it.
    draw_texels: gl::Texture,
    /// Each draw given to the world: its index among the kept draws.
    kept_of: Vec<Option<u32>>,
    _buffers: Vec<Buffer>,
    _textures: Vec<Texture>,
    frame: Buffer,
    /// Each surface's textures, its program and states.
    surface_textures: Vec<SurfaceTextures>,
    surface_programs: Vec<(gl::Program, RasterState)>,
    /// Each surface's multiview program, linked on its first stereo frame
    /// (empty before).
    surface_programs_mv: RefCell<Vec<gl::Program>>,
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
    /// Whether each draw's vertices are its own ([`owned_spans`]), so its
    /// call can merge with the next.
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
    /// The indices kept draw `k` draws seen from `eye` with the detail
    /// thresholds `bounds` ([`detail_bounds`]): its detail window
    /// ([`detail_window`]), or its whole range.
    fn drawn_range(&self, k: u32, eye: [f32; 3], bounds: [f32; 2]) -> std::ops::Range<u32> {
        let count = self.detail_of[k as usize][1];
        let sphere = self.spheres.borrow()[k as usize];
        let window = (count > 0)
            .then(|| detail_window(sphere, eye, bounds, count as usize))
            .flatten();
        if let Some(j) = window {
            self.last_window.borrow_mut()[k as usize] = j as u32;
        }
        self.window_range(k, window)
    }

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
        crate::stats::bind_group();
        gl.bind_uniforms(points::WORLD, &self.frame, 0, FRAME_BYTES);
        gl.bind_texture(units::RECORDS, &self.draw_texels, &programs.nearest);
        gl.bind_texture(units::BONES, &self.bones.borrow().0, &programs.nearest);
        gl.bind_texture(
            units::PROJECTOR,
            &programs.projector.texture,
            &programs.samplers[2],
        );
    }

    /// Binds surface `s`'s textures, not its program.
    fn bind_textures(&self, gl: &Gl, programs: &WorldPrograms, s: u32) {
        let t = &self.surface_textures[s as usize];
        let [_, lmap, hemi] = &programs.samplers;
        crate::stats::bind_group();
        gl.bind_texture(units::SECOND, &t.maps[0], lmap);
        gl.bind_texture(units::HEMI, &t.maps[1], hemi);
        self.bind_base(gl, programs, s);
    }

    fn surface_program(&self, s: u32, multiview: bool) -> gl::Program {
        if multiview {
            self.surface_programs_mv.borrow()[s as usize].clone()
        } else {
            self.surface_programs[s as usize].0.clone()
        }
    }

    /// Uses surface `s`'s program and states and binds its textures.
    fn bind_surface(&self, gl: &Gl, programs: &WorldPrograms, s: u32, multiview: bool) {
        let (_, raster) = &self.surface_programs[s as usize];
        let program = self.surface_program(s, multiview);
        crate::stats::pipeline();
        gl.use_program(&program);
        gl.set_raster(raster);
        let t = &self.surface_textures[s as usize];
        let [_, lmap, hemi] = &programs.samplers;
        crate::stats::bind_group();
        gl.bind_texture(units::SECOND, &t.maps[0], lmap);
        gl.bind_texture(units::HEMI, &t.maps[1], hemi);
        // The environment through s_hemi's sampler (world.wgsl's group 1,
        // binding 4).
        gl.bind_texture(units::ENV, &t.maps[2], hemi);
        self.bind_base(gl, programs, s);
    }

    /// Binds surface `s`'s base and detail textures.
    fn bind_base(&self, gl: &Gl, programs: &WorldPrograms, s: u32) {
        let t = &self.surface_textures[s as usize];
        crate::stats::bind_group();
        gl.bind_texture(units::BASE, &t.base[0], &programs.samplers[0]);
        gl.bind_texture(units::DETAIL, &t.base[1], &programs.samplers[0]);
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
            (d.index_buffer, d.surface, d.vertex_buffer, i)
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
        // The level draws whose vertices are their own, which draw calls
        // can merge (their records named by the vertices).
        let mut exclusive = vec![false; draws.len()];
        // A draw with detail windows draws its window of each frame, so its
        // call merges with no other.
        for o in owned.iter().flatten().flatten() {
            exclusive[o.2 as usize] = draws[o.2 as usize].windows[1] == 0;
        }
        let usable_count = kept_of.iter().flatten().count();
        let skipped = draws.len() - usable_count;
        let object_draws = (kept.iter().zip(&kept_of))
            .filter(|(d, k)| k.is_some() && d.object.is_some())
            .count();
        // The draws light passes may draw again (dynamic-lights.md 5.5
        // rule 4), grouped by program and surface.
        let mut lit: Vec<LitDraw> = (kept.iter().enumerate())
            .filter(|(k, _)| kept_of[*k].is_some())
            .filter_map(|(k, d)| {
                let s = &surfaces[d.surface as usize];
                let light = s.light.filter(|l| l.priority <= 1)?;
                (light.program.layout() == s.program.layout()).then_some(LitDraw {
                    kept: k as u32,
                    program: light.program,
                    surface: d.surface,
                    vertex_buffer: d.vertex_buffer,
                    index_buffer: d.index_buffer,
                    first_vertex: d.first_vertex,
                })
            })
            .collect();
        lit.sort_by_key(|l| (l.program as u8, l.surface, l.vertex_buffer, l.index_buffer));
        lit.shrink_to_fit();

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

        // One vertex array per (vertex buffer, index buffer) the kept draws
        // use, with the draw ids of a level buffer.
        let mut array_keys: HashMap<(u32, u32), u32> = HashMap::new();
        let mut arrays = Vec::new();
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
                        let mut buffers = vec![(vb, offset, vertex_layout(layout))];
                        if let Some(Some(ids)) = id_buffers.get(d.vertex_buffer as usize) {
                            buffers.push((ids, 0, &ID));
                        }
                        let ib = &index_buffers[d.index_buffer as usize];
                        arrays.push(gl.vertex_array(&buffers, Some(ib)));
                        arrays.len() as u32 - 1
                    })
            })
            .collect();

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
            let s = &surfaces[d.surface as usize];
            (
                s.blend != Blend::Off,
                s.program as u8,
                d.surface,
                d.vertex_buffer,
                d.index_buffer,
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
            arrays_of,
            index_wide,
            draw_texels: draws_texture,
            kept_of,
            _buffers: buffers,
            _textures: textures,
            frame,
            surface_textures,
            surface_programs,
            surface_programs_mv: RefCell::default(),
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
}

impl Renderer {
    /// Prepares the eye-independent world state of `frame` once: draws new
    /// projected light cells, updates receiver records, and expands
    /// `frame.drawn` into the world's `kept` draw bitvec.
    pub(crate) fn prepare_world(&mut self, frame: &WorldFrame) -> PreparedWorldFrame {
        // The projected light texture's cells, then its receivers' records
        // (object-projected-light.md 4, 6), before the frame's geometry.
        if let Some(p) = &frame.projected {
            self.draw_cells(frame, p);
            self.place_receivers(&frame.world, p);
        }
        let inner = &frame.world.0;
        let kept_len = inner.spheres.borrow().len();
        // The draws the camera pass keeps, by kept draw.
        let kept = frame.drawn.as_ref().map(|drawn| {
            let mut kept = vec![false; kept_len];
            for (w, k) in inner.kept_of.iter().enumerate() {
                if let (Some(k), Some(&d)) = (k, drawn.get(w)) {
                    kept[*k as usize] = d;
                }
            }
            kept
        });
        PreparedWorldFrame { kept }
    }

    /// Draws the world pass of `frame` into `target` (`ssa_min` and
    /// `detail_bounds` evaluated at `lod_size`, clip positions using
    /// `projections`), in the order of section 10.3, for one camera view or,
    /// with two `cams` (`[left, right]`), both eyes in one multiview pass:
    /// that keeps static draws in the union of both eyes' frustums +
    /// `ssa_min` (`may_show_multiview`) and evaluates progressive mesh detail
    /// windows and back-to-front strict sorting at the inter-ocular midpoint
    /// (`docs/architecture/vr.md` §Stereo rendering). `particles` are the
    /// frame's prepared effects.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode_world(
        &mut self,
        target: WorldTarget<'_>,
        lod_size: (u32, u32),
        frame: &WorldFrame,
        prepared_world: &PreparedWorldFrame,
        cams: &[CameraView],
        projections: &[Mat4],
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

        let lights = if multiview {
            self.prepare_lights(frame, &[&vp0, &vp1])
        } else {
            self.prepare_lights(frame, &[&vp0])
        };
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
        use crate::particles::ParticleQueue;
        use crate::stats::{Part, set_part};
        // The static draws that may show (the camera's frustum and the size
        // test, conservatively; the shaders still drop the rest).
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
        let drawn_range = |k: u32| inner.drawn_range(k, lod_eye, bounds);
        let spheres = inner.spheres.borrow();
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
        let hidden = |i: u32| !in_pass(i) && may(i);
        set_part(Part::WorldEarly);
        draw_static(
            &gl,
            programs,
            inner,
            &inner.early,
            multiview,
            shows,
            hidden,
            drawn_range,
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
        // The billboards: element 4 before the sky, element 1 after it
        // (static-shading.md 10.3 steps 2 – 4).
        if let Some(b) = billboards {
            set_part(Part::Billboards);
            self.billboards.draw(&gl, b, true, multiview);
        }
        if let Some((resources, sky_frame)) = sky {
            set_part(Part::Sky);
            resources.draw(&gl, &programs.sky, sky_frame, viewport, multiview);
        }
        if let Some(b) = billboards {
            set_part(Part::Billboards);
            self.billboards.draw(&gl, b, false, multiview);
        }
        set_part(Part::Lights);
        // The light passes follow the sky (dynamic-lights.md 5.1).
        if let Some(textures) = self.light_textures.as_ref().filter(|_| !lights.is_empty()) {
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
            for (offset, spot, draws) in &lights {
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
                let mut program = None;
                let mut surface = None;
                let mut array = None;
                for &j in draws {
                    let d = &inner.lit[j as usize];
                    debug_assert_eq!(d.first_vertex, 0);
                    let p = &light_map[&d.program];
                    if program != Some(d.program) {
                        program = Some(d.program);
                        crate::stats::pipeline();
                        gl.use_program(p);
                    }
                    if surface != Some(d.surface) {
                        surface = Some(d.surface);
                        inner.bind_base(&gl, programs, d.surface);
                    }
                    let a = inner.arrays_of[d.kept as usize];
                    if array != Some(a) {
                        array = Some(a);
                        crate::stats::buffer();
                        gl.bind_vertex_array(&inner.arrays[a as usize]);
                    }
                    crate::stats::draw();
                    emitted(Kind::Light);
                    gl.set_first_instance(p, d.kept);
                    let wide = inner.index_wide[d.index_buffer as usize];
                    // The camera's window (object-detail-level.md 4; for a
                    // static visual our choice, #621).
                    let range = drawn_range(d.kept);
                    gl.draw_elements(C::TRIANGLES, range.start, range.len() as u32, wide, 1);
                }
            }
        }
        set_part(Part::WorldLate);
        draw_static(
            &gl,
            programs,
            inner,
            &inner.late,
            multiview,
            shows,
            hidden,
            drawn_range,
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
        let mut pending_effect: Option<(&crate::particles::Prepared, std::ops::Range<u32>)> = None;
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
                            if let Some(prepared) = particles {
                                set_part(Part::Particles);
                                prepared.draw_range(
                                    &gl,
                                    &self.particles,
                                    prev,
                                    range.clone(),
                                    multiview,
                                    &mut particle_state,
                                );
                            }
                            *pending_effect.as_mut().expect("some") = (e, e.indices.clone());
                        }
                        None => {
                            pending_effect = Some((e, e.indices.clone()));
                        }
                    }
                    continue;
                }
            };
            if let (Some((prev, range)), Some(prepared)) = (pending_effect.take(), particles) {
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
            particle_state = crate::particles::ParticleDrawState::default();
            set_part(Part::Strict);
            inner.bind_frame(&gl, programs);
            inner.bind_surface(&gl, programs, d.surface, multiview);
            crate::stats::buffer();
            gl.bind_vertex_array(&inner.arrays[inner.arrays_of[i] as usize]);
            crate::stats::draw();
            emitted(Kind::Strict);
            gl.set_first_instance(&inner.surface_program(d.surface, multiview), i as u32);
            let wide = inner.index_wide[d.index_buffer as usize];
            let range = drawn_range(i as u32);
            gl.draw_elements(C::TRIANGLES, range.start, range.len() as u32, wide, 1);
        }
        if let (Some((prev, range)), Some(prepared)) = (pending_effect.take(), particles) {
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
            let mut surface = None;
            for &d in &cell.draws {
                let Some(Some(k)) = inner.kept_of.get(d as usize).copied() else {
                    continue;
                };
                let call = &inner.calls[k as usize];
                let program = inner.programs[call.surface as usize];
                let Some(Some(gp)) = cell_programs.get(&program) else {
                    continue;
                };
                crate::stats::pipeline();
                gl.use_program(gp);
                if surface != Some(call.surface) {
                    surface = Some(call.surface);
                    inner.bind_textures(&gl, programs, call.surface);
                }
                crate::stats::buffer();
                gl.bind_vertex_array(&inner.arrays[inner.arrays_of[k as usize] as usize]);
                crate::stats::draw();
                let wide = inner.index_wide[call.index_buffer as usize];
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
    // TODO(#347): the first-person models' part of each pass (section 5.5)
    // waits for hud-scope.md item 26.
    fn prepare_lights(
        &mut self,
        frame: &WorldFrame,
        cameras: &[&Mat4],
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
                s[3] > 0.0 && cam_planes.iter().any(|c| meets(c, s))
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
