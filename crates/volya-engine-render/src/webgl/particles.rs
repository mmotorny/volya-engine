// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Particle effects in the world pass (docs/behavior/particle-drawing.md
//! sections 4.4 – 7) on WebGL 2: each effect's quads written four vertices
//! a sprite into one dynamic vertex buffer kept and grown, drawn through a
//! static 32-bit quad index buffer, grouped by pass in the non-sorted
//! queues (`Early`, `Late`, `Fade`, `Glow`) and merged across consecutive
//! same-pass draws in the back-to-front `Distortion` and `Strict` queues.

use std::cell::Cell;
use std::ops::Range;

use crate::Renderer;
use crate::gl::{
    self, Buffer, BufferKind, Consts as C, Depth, Filter, Framebuffer, FrontFace, Gl, Owner,
    RasterState, SamplerDesc, TexFormat, VertexArray, VertexFormat, Wrap,
};
use crate::world::{ALPHA_BLENDING, Mat4, attribute, blend, multiply};

use super::{link, points, units};

pub use crate::shared::particles::*;

const LAYOUT: gl::VertexLayout = gl::VertexLayout {
    stride: VERTEX_BYTES as u32,
    instanced: false,
    attributes: &[
        attribute(0, VertexFormat::Float32x3, 0),
        attribute(1, VertexFormat::Unorm8x4, 12),
        attribute(2, VertexFormat::Float32x2, 16),
    ],
};

fn program_slot(p: ParticleProgram) -> usize {
    match p {
        ParticleProgram::Set => 0,
        ParticleProgram::Portal => 1,
        ParticleProgram::Blended => 2,
        ParticleProgram::Plain => 3,
        ParticleProgram::Distort => 4,
        ParticleProgram::Glow => 5,
        ParticleProgram::Flare => 6,
        ParticleProgram::Tracer => 7,
    }
}

fn blend_state(b: ParticleBlend) -> Option<gl::Blend> {
    match b {
        ParticleBlend::Off => None,
        ParticleBlend::Alpha => Some(ALPHA_BLENDING),
        ParticleBlend::Add => Some(blend(C::ONE, C::ONE)),
        ParticleBlend::Mul => Some(blend(C::DST_COLOR, C::ZERO)),
        ParticleBlend::Mul2x => Some(blend(C::DST_COLOR, C::SRC_COLOR)),
        ParticleBlend::AlphaAdd => Some(blend(C::SRC_ALPHA, C::ONE)),
    }
}

/// The states of `key`'s pipeline.
fn raster(key: &PipelineKey) -> RasterState {
    // static-shading.md 10.1's convention, as the world's: a face is
    // front when it appears clockwise on screen.
    let (front_face, cull) = match key.cull {
        ParticleCull::None => (FrontFace::Cw, None),
        ParticleCull::Clockwise => (FrontFace::Ccw, Some(C::BACK)),
        ParticleCull::CounterClockwise => (FrontFace::Cw, Some(C::BACK)),
    };
    RasterState {
        blend: blend_state(key.blend),
        depth: Some(Depth {
            compare: if key.program == ParticleProgram::Flare {
                C::ALWAYS
            } else {
                C::LEQUAL
            },
            write: key.depth_write,
        }),
        cull,
        front_face,
        color_mask: [true; 4],
    }
}

/// The dynamic vertex buffer and static quad index buffer, kept and grown,
/// with their vertex array.
struct Vertices {
    buffer: Buffer,
    _indices: Buffer,
    array: VertexArray,
}

/// Programs and fixed resources for drawing particles.
pub(crate) struct ParticlePrograms {
    programs: [gl::Program; 8],
    programs_mv: Option<[gl::Program; 8]>,
    /// `s_base` clamped and wrapped (anisotropic, linear mip), `s_distort`
    /// (wrap, linear).
    clamp: gl::Sampler,
    wrap: gl::Sampler,
    linear: gl::Sampler,
    /// The glows' and tracers' texture: clamped, linear minification,
    /// magnification and mip filtering.
    glow: gl::Sampler,
    /// (0, 0, 0, 1): `s_distort` without a texture.
    black: gl::Texture,
    frame: Buffer,
    vertices: Vertices,
    last_sprites: Cell<usize>,
    last_upload_bytes: Cell<u64>,
}

/// A batch ready to draw.
pub(crate) struct Prepared {
    pub queue: ParticleQueue,
    pub key: f32,
    pub pass_key: PassKey,
    pub indices: Range<u32>,
    program: ParticleProgram,
    raster: RasterState,
    base: gl::Texture,
    base_sampler: gl::Sampler,
    distort: gl::Texture,
}

/// State bound across a contiguous sequence of particle draws, reset whenever
/// non-particle draws run between them.
#[derive(Default)]
pub(crate) struct ParticleDrawState {
    bound_common: bool,
    pipeline: Option<(ParticleProgram, RasterState)>,
    textures: Option<(u32, u32, u32)>,
}

/// Scissor region of `$user$distort` when visible distortion quads cover `< 90%`
/// of the attachment.
#[derive(Clone, Copy)]
pub(crate) struct DistortionScissor {
    pub uv: [f32; 4],
    pub rect: [i32; 4],
    pub tex_size: (u32, u32),
}

/// The frame's particle draws.
pub(crate) struct PreparedFrame {
    pub draws: Vec<Prepared>,
    /// Some sprite of the distortion list may reach the screen: none can
    /// when every sprite lies wholly outside one plane of the view volume.
    pub distortion_shown: bool,
    /// Normalized UV bounds `[u0, v0, u1, v1]` of visible distortion quads
    /// (union across both eyes for multiview).
    pub distortion_uv: Option<[f32; 4]>,
    /// Per-eye normalized UV bounds `[u0, v0, u1, v1]` of visible distortion
    /// quads.
    pub distortion_uv_eyes: [Option<[f32; 4]>; 2],
}

impl PreparedFrame {
    pub fn has(&self, queue: ParticleQueue) -> bool {
        self.draws.iter().any(|d| d.queue == queue)
    }

    /// Draws `indices` with `draw`'s pass into the bound framebuffer, tracking
    /// bound particle state in `state`.
    pub fn draw_range(
        &self,
        gl: &Gl,
        p: &ParticlePrograms,
        draw: &Prepared,
        indices: Range<u32>,
        multiview: bool,
        state: &mut ParticleDrawState,
    ) {
        if indices.is_empty() {
            return;
        }
        let programs = if multiview {
            p.programs_mv.as_ref().expect("multiview particle programs")
        } else {
            &p.programs
        };
        let program = &programs[program_slot(draw.program)];
        if !state.bound_common {
            state.bound_common = true;
            crate::stats::bind_group();
            gl.bind_uniforms(points::PARTICLES, &p.frame, 0, FRAME_BYTES);
            crate::stats::buffer();
            gl.bind_vertex_array(&p.vertices.array);
        }
        let pipe = (draw.program, draw.raster);
        if state.pipeline != Some(pipe) {
            state.pipeline = Some(pipe);
            crate::stats::pipeline();
            gl.use_program(program);
            gl.set_raster(&draw.raster);
        }
        let tex = (draw.base.id(), draw.base_sampler.id(), draw.distort.id());
        if state.textures != Some(tex) {
            state.textures = Some(tex);
            crate::stats::bind_group();
            gl.bind_texture(units::OTHER, &draw.base, &draw.base_sampler);
            gl.bind_texture(units::OTHER + 1, &draw.distort, &p.linear);
        }
        crate::stats::draw();
        gl.draw_elements(C::TRIANGLES, indices.start, indices.len() as u32, true, 1);
    }

    /// Draws every batch of `queue` in queue order with a fresh [`ParticleDrawState`].
    pub fn draw_queue(&self, gl: &Gl, p: &ParticlePrograms, queue: ParticleQueue, multiview: bool) {
        let mut state = ParticleDrawState::default();
        self.draw_queue_with_state(gl, p, queue, multiview, &mut state);
    }

    /// Draws every batch of `queue` in queue order, continuing `state`.
    pub fn draw_queue_with_state(
        &self,
        gl: &Gl,
        p: &ParticlePrograms,
        queue: ParticleQueue,
        multiview: bool,
        state: &mut ParticleDrawState,
    ) {
        for d in self.draws.iter().filter(|d| d.queue == queue) {
            self.draw_range(gl, p, d, d.indices.clone(), multiview, state);
        }
    }
}

/// A vertex buffer of at least `bytes` (the next power of two, at least
/// 1 KiB) paired with a static 32-bit quad index buffer of matching quad
/// capacity.
fn vertices(gl: &Gl, bytes: u64) -> Vertices {
    gl.owning(Owner::Particles, || {
        let size = bytes.next_power_of_two().max(1024);
        let quads = (size / SPRITE_BYTES).max(1) as u32;
        let buffer = gl.buffer(BufferKind::Dynamic, size);
        let indices = gl.buffer_with(BufferKind::Index, &quad_indices(quads));
        let array = gl.vertex_array(&[(&buffer, 0, &LAYOUT)], Some(&indices));
        Vertices {
            buffer,
            _indices: indices,
            array,
        }
    })
}

/// Section 5.2: anisotropic minification and magnification (at the value
/// in force, texture-quality-filtering.md 5), linear mip; 5.3: `s_distort`
/// linear.
const LINEAR: SamplerDesc = SamplerDesc {
    mag: Filter::Linear,
    min: Filter::Linear,
    mip: Filter::Linear,
    wrap: [Wrap::Repeat; 3],
    anisotropy: 1,
    top_level: false,
};

impl ParticlePrograms {
    /// `s_base`'s anisotropic samplers at maximum anisotropy `anisotropy`.
    pub(crate) fn set_anisotropy(&mut self, gl: &Gl, anisotropy: u16) {
        self.wrap = gl.sampler(SamplerDesc {
            anisotropy,
            ..LINEAR
        });
        self.clamp = gl.sampler(SamplerDesc {
            wrap: [Wrap::Clamp; 3],
            anisotropy,
            ..LINEAR
        });
    }

    /// The programs of vertex stage `vs`, one per fragment stage, in
    /// [`program_slot`] order.
    fn programs(gl: &Gl, vs: &str) -> [gl::Program; 8] {
        [
            "fs_set",
            "fs_portal",
            "fs_blended",
            "fs_plain",
            "fs_distort",
            "fs_glow",
            "fs_flare",
            "fs_tracer",
        ]
        .map(|fs| link(gl, "particle", vs, fs, &[(1, 0), (1, 2)], points::PARTICLES))
    }

    /// Links the multiview programs once (the first stereo frame).
    pub(crate) fn link_multiview(&mut self, gl: &Gl) {
        if self.programs_mv.is_none() {
            self.programs_mv = Some(Self::programs(gl, "vs_particle_mv"));
        }
    }

    pub(crate) fn new(gl: &Gl) -> Self {
        let linear = LINEAR;
        let black = gl.texture(TexFormat::Rgba8, 1, 1, 1, false);
        gl.write_texture(&black, 0, 0, 0, 0, 1, 1, &mut [0, 0, 0, 255]);
        Self {
            programs: Self::programs(gl, "vs_particle"),
            programs_mv: None,
            wrap: gl.sampler(SamplerDesc {
                anisotropy: 16,
                ..linear
            }),
            clamp: gl.sampler(SamplerDesc {
                wrap: [Wrap::Clamp; 3],
                anisotropy: 16,
                ..linear
            }),
            glow: gl.sampler(SamplerDesc {
                wrap: [Wrap::Clamp; 3],
                ..linear
            }),
            linear: gl.sampler(linear),
            black,
            frame: gl.buffer(BufferKind::Uniform, FRAME_BYTES),
            // Buffers for the first level's effects, made with the
            // renderer: nothing of this is allocated while a level's data
            // fills the heap.
            vertices: vertices(gl, INITIAL_BYTES),
            last_sprites: Cell::new(0),
            last_upload_bytes: Cell::new(0),
        }
    }

    pub(crate) fn clear_last_upload(&self) {
        self.last_sprites.set(0);
        self.last_upload_bytes.set(0);
    }

    pub(crate) fn last_upload(&self) -> (usize, u64) {
        (self.last_sprites.get(), self.last_upload_bytes.get())
    }

    /// Grows the vertex and index buffers to hold `particles` sprites.
    pub(crate) fn reserve(&mut self, gl: &Gl, particles: usize) {
        self.grow(gl, particles as u64 * SPRITE_BYTES);
    }

    fn grow(&mut self, gl: &Gl, bytes: u64) {
        if self.vertices.buffer.size() < bytes {
            tracing::info!(bytes, "render.grow_particles");
            self.vertices = vertices(gl, bytes);
        }
    }

    /// The vertex buffer's size in bytes.
    pub(crate) fn buffer_size(&self) -> u64 {
        self.vertices.buffer.size()
    }

    /// Writes the frame's vertices and constants and makes each batch's
    /// draw.
    pub(crate) fn prepare(
        &mut self,
        gl: &Gl,
        batches: &[ParticleBatch],
        view: &Mat4,
        projection: &Mat4,
        fog: ([f32; 3], f32, f32),
        mip_bias: f32,
    ) -> Option<PreparedFrame> {
        self.prepare_multiview(
            gl,
            batches,
            [view, view],
            [projection, projection],
            fog,
            mip_bias,
        )
    }

    /// Writes the frame's vertices and stereo multiview constants once across
    /// both eyes and makes each batch's draw.
    pub(crate) fn prepare_multiview(
        &mut self,
        gl: &Gl,
        batches: &[ParticleBatch],
        views: [&Mat4; 2],
        projections: [&Mat4; 2],
        fog: ([f32; 3], f32, f32),
        mip_bias: f32,
    ) -> Option<PreparedFrame> {
        let batches = drawn(batches);
        if batches.is_empty() {
            self.clear_last_upload();
            return None;
        }
        let same_view =
            std::ptr::eq(views[0], views[1]) && std::ptr::eq(projections[0], projections[1]);
        let vp0 = multiply(views[0], projections[0]);
        let vp1 = if same_view {
            vp0
        } else {
            multiply(views[1], projections[1])
        };
        gl.write_buffer(
            &self.frame,
            0,
            &frame_constants_multiview([&vp0, &vp1], fog, mip_bias),
        );
        let uv0 = distortion_uv(&batches, &vp0);
        let uv1 = if same_view {
            uv0
        } else {
            distortion_uv(&batches, &vp1)
        };
        let distortion_uv = union_uv(uv0, uv1);
        let distortion_shown = distortion_uv.is_some();
        let distortion_uv_eyes = [uv0, uv1];
        let (vertex_bytes, planned) = plan_batches(&batches);
        let texture = |t: &Option<crate::Texture>| {
            t.as_ref()
                .map_or_else(|| self.black.clone(), |t| t.texture.clone())
        };
        let mut draws = Vec::with_capacity(planned.len());
        for p in planned {
            let b = p.batch;
            let base_sampler = if matches!(
                b.pass.program,
                ParticleProgram::Glow | ParticleProgram::Flare | ParticleProgram::Tracer
            ) {
                &self.glow
            } else if b.pass.clamp {
                &self.clamp
            } else {
                &self.wrap
            };
            draws.push(Prepared {
                queue: b.queue,
                key: b.key,
                pass_key: p.pass_key,
                indices: p.indices,
                program: b.pass.program,
                raster: raster(&p.pass_key.pipeline),
                base: texture(&b.pass.base),
                base_sampler: base_sampler.clone(),
                distort: texture(&b.pass.distort),
            });
        }
        let bytes = vertex_bytes.len() as u64;
        self.last_sprites.set((bytes / SPRITE_BYTES) as usize);
        self.last_upload_bytes.set(bytes);
        self.grow(gl, bytes);
        gl.write_buffer(&self.vertices.buffer, 0, &vertex_bytes);
        Some(PreparedFrame {
            draws,
            distortion_shown,
            distortion_uv,
            distortion_uv_eyes,
        })
    }

    /// Scissor rectangle `[x, y, w, h]` inside `distortion`'s backing texture
    /// when `frame`'s distortion quads cover `< 90%` of the attachment.
    pub(crate) fn distortion_scissor(
        frame: &PreparedFrame,
        distortion: &Framebuffer,
        size: (u32, u32),
    ) -> Option<DistortionScissor> {
        let uv = frame.distortion_uv?;
        let tex_size = distortion.color().map_or(size, |c| c.size());
        let rect = target_scissor_rect(uv, size, tex_size)?;
        Some(DistortionScissor { uv, rect, tex_size })
    }

    /// The distortion pass (section 6.2): the distortion list drawn into
    /// the cleared `distortion` framebuffer (of `size`), back to front,
    /// against the scene's depth, returning `Some(uv_rect)` when scissor-clipped.
    pub(crate) fn distort(
        &self,
        gl: &Gl,
        frame: &PreparedFrame,
        distortion: &Framebuffer,
        size: (u32, u32),
        multiview: bool,
    ) -> Option<[f32; 4]> {
        let grey = 127.0 / 255.0;
        if let Some(sc) = Self::distortion_scissor(frame, distortion, size) {
            Renderer::begin_pass_named(gl, "distortion", distortion, size, None, None);
            gl.clear_rect(sc.rect, [grey; 4]);
            gl.set_scissor(Some(sc.rect));
            frame.draw_queue(gl, self, ParticleQueue::Distortion, multiview);
            gl.set_scissor(None);
            gl.invalidate_depth();
            gl.invalidate_color_outside(sc.rect, sc.tex_size);
            return Some(sc.uv);
        }
        Renderer::begin_pass_named(gl, "distortion", distortion, size, Some([grey; 4]), None);
        frame.draw_queue(gl, self, ParticleQueue::Distortion, multiview);
        gl.invalidate_depth();
        None
    }
}
