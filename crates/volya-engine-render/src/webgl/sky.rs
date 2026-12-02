// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! What surrounds the static world (docs/behavior/sky.md) on WebGL 2: the
//! sky box (section 5), the cloud dome (6)
//! and the sun sprite (7.4, 7.5), drawn after the opaque world (section
//! 10).

use crate::Texture;
use crate::gl::{
    self, Buffer, BufferKind, Consts as C, Filter, FrontFace, Gl, RasterState, SamplerDesc,
    VertexArray, VertexFormat, Wrap,
};
use crate::world::{ALPHA_BLENDING, Mat4, attribute, blend, less_equal};

use super::{link, points, units};

pub use crate::shared::sky::*;

const BOX: gl::VertexLayout = gl::VertexLayout {
    stride: 24,
    instanced: false,
    attributes: &[
        attribute(0, VertexFormat::Float32x3, 0),
        attribute(1, VertexFormat::Float32x3, 12),
    ],
};

const DOME: gl::VertexLayout = gl::VertexLayout {
    stride: 12,
    instanced: false,
    attributes: &[attribute(0, VertexFormat::Float32x3, 0)],
};

/// Default culling (static-shading.md 10.1): every sky and cloud triangle
/// faces the centre, front-facing from inside; depth test on
/// (less-or-equal), depth write off.
const fn raster(blend: Option<gl::Blend>) -> RasterState {
    RasterState {
        blend,
        depth: less_equal(false),
        cull: Some(C::BACK),
        front_face: FrontFace::Cw,
        color_mask: [true; 4],
    }
}

/// The sky's programs and samplers, made with the renderer.
pub(crate) struct SkyPrograms {
    sky: gl::Program,
    clouds: gl::Program,
    sun: gl::Program,
    mv: Option<[gl::Program; 3]>,
    /// Sky: clamp, linear, no mip (5.4); sun: clamp (7.5).
    clamp: gl::Sampler,
    /// Clouds: wrap, anisotropic, linear mip (6.3).
    wrap: gl::Sampler,
    /// The sun's vertices come from their index.
    empty: VertexArray,
}

/// The clouds' sampler (6.3), anisotropic at the value in force.
const CLOUDS: SamplerDesc = SamplerDesc {
    mag: Filter::Linear,
    min: Filter::Linear,
    mip: Filter::Linear,
    wrap: [Wrap::Repeat; 3],
    anisotropy: 16,
    top_level: false,
};

fn pass(gl: &Gl, vs: &str, fs: &str) -> gl::Program {
    link(gl, "sky", vs, fs, &[(1, 0), (1, 1)], points::SKY)
}

impl SkyPrograms {
    /// Links the multiview programs once (the first stereo frame).
    pub(crate) fn link_multiview(&mut self, gl: &Gl) {
        if self.mv.is_none() {
            self.mv = Some([
                pass(gl, "vs_sky_mv", "fs_sky"),
                pass(gl, "vs_clouds_mv", "fs_clouds"),
                pass(gl, "vs_sun_mv", "fs_sun"),
            ]);
        }
    }

    pub(crate) fn new(gl: &Gl) -> Self {
        Self {
            sky: pass(gl, "vs_sky", "fs_sky"),
            clouds: pass(gl, "vs_clouds", "fs_clouds"),
            sun: pass(gl, "vs_sun", "fs_sun"),
            mv: None,
            clamp: gl.sampler(SamplerDesc {
                mag: Filter::Linear,
                min: Filter::Linear,
                mip: Filter::Nearest,
                wrap: [Wrap::Clamp; 3],
                anisotropy: 1,
                top_level: true,
            }),
            wrap: gl.sampler(CLOUDS),
            empty: gl.vertex_array(&[], None),
        }
    }

    /// The clouds' sampler at maximum anisotropy `anisotropy`.
    pub(crate) fn set_anisotropy(&mut self, gl: &Gl, anisotropy: u16) {
        self.wrap = gl.sampler(SamplerDesc {
            anisotropy,
            ..CLOUDS
        });
    }
}

/// The sky's GPU resources for one world.
pub(crate) struct SkyResources {
    uniforms: Buffer,
    /// Per section: its cube map, its cloud texture and its sun sprite's.
    cubes: Vec<gl::Texture>,
    clouds: Vec<gl::Texture>,
    sun: Vec<Option<gl::Texture>>,
    box_array: VertexArray,
    dome_array: VertexArray,
    dome_index_count: u32,
    _buffers: [Buffer; 4],
    textures: Vec<Texture>,
}

impl SkyResources {
    /// Fails when there are no sections or a cube map is not a 6-face
    /// texture.
    pub(crate) fn new(gl: &Gl, textures: &SkyTextures<Texture>) -> Result<Self, String> {
        let sections = &textures.sections;
        if sections.is_empty() {
            return Err("no weather sections".into());
        }
        if sections.iter().any(|s| !s.cube.texture.is_cube()) {
            return Err("sky texture is not a cube map".into());
        }
        let (box_vertices, box_indices) = box_bytes();
        let (dome_vertices, dome_indices, dome_index_count) = dome_bytes();
        let buffers = [
            gl.buffer_with(BufferKind::Vertex, &box_vertices),
            gl.buffer_with(BufferKind::Index, &box_indices),
            gl.buffer_with(BufferKind::Vertex, &dome_vertices),
            gl.buffer_with(BufferKind::Index, &dome_indices),
        ];
        let box_array = gl.vertex_array(&[(&buffers[0], 0, &BOX)], Some(&buffers[1]));
        let dome_array = gl.vertex_array(&[(&buffers[2], 0, &DOME)], Some(&buffers[3]));
        let mut kept: Vec<Texture> = Vec::new();
        for t in sections
            .iter()
            .flat_map(|s| [Some(&s.cube), Some(&s.clouds), s.sun.as_ref()])
            .flatten()
        {
            if !kept.iter().any(|k| k.texture.same(&t.texture)) {
                kept.push(t.clone());
            }
        }
        Ok(Self {
            uniforms: gl.buffer(BufferKind::Uniform, SKY_BYTES),
            cubes: sections.iter().map(|s| s.cube.texture.clone()).collect(),
            clouds: sections.iter().map(|s| s.clouds.texture.clone()).collect(),
            sun: (sections.iter())
                .map(|s| s.sun.as_ref().map(|t| t.texture.clone()))
                .collect(),
            box_array,
            dome_array,
            dome_index_count,
            _buffers: buffers,
            textures: kept,
        })
    }

    pub(crate) fn textures(&self) -> &[Texture] {
        &self.textures
    }

    /// Writes this frame's constants.
    pub(crate) fn write(
        &self,
        gl: &Gl,
        frame: &SkyFrame,
        eye: [f32; 3],
        view_projection: &Mat4,
        time: f32,
        mip_bias: f32,
    ) {
        gl.write_buffer(
            &self.uniforms,
            0,
            &constants(frame, eye, view_projection, time, mip_bias),
        );
    }

    /// Writes this frame's constants for single-pass stereo multiview.
    pub(crate) fn write_multiview(
        &self,
        gl: &Gl,
        frame: &SkyFrame,
        eyes: [[f32; 3]; 2],
        view_projections: [&Mat4; 2],
        time: f32,
        mip_bias: f32,
    ) {
        gl.write_buffer(
            &self.uniforms,
            0,
            &constants_multiview(frame, eyes, view_projections, time, mip_bias),
        );
    }

    /// Section 10's step 3: the sky box, the sun sprite, the cloud dome.
    pub(crate) fn draw(
        &self,
        gl: &Gl,
        p: &SkyPrograms,
        frame: &SkyFrame,
        viewport: [i32; 4],
        multiview: bool,
    ) {
        let (sky_prog, clouds_prog, sun_prog) = if multiview {
            let [s, c, su] = p.mv.as_ref().expect("multiview sky programs");
            (s, c, su)
        } else {
            (&p.sky, &p.clouds, &p.sun)
        };
        let n = self.cubes.len();
        crate::stats::bind_group();
        gl.bind_uniforms(points::SKY, &self.uniforms, 0, SKY_BYTES);
        gl.viewport(viewport[0], viewport[1], viewport[2], viewport[3]);
        gl.depth_range(SKY_DEPTH.0, SKY_DEPTH.1);
        crate::stats::pipeline();
        gl.use_program(sky_prog);
        gl.set_raster(&raster(None));
        let (a, b) = (frame.section % n, frame.section_b % n);
        crate::stats::bind_group();
        gl.bind_texture(units::OTHER, &self.cubes[a], &p.clamp);
        gl.bind_texture(units::OTHER + 1, &self.cubes[b], &p.clamp);
        crate::stats::buffer();
        gl.bind_vertex_array(&self.box_array);
        crate::stats::draw();
        gl.draw_elements(C::TRIANGLES, 0, 60, false, 1);
        gl.depth_range(0.0, 1.0);
        let sun = self.sun.get(frame.sun_section).and_then(Option::as_ref);
        if let (Some(_), Some(sun)) = (frame.sun, sun) {
            crate::stats::pipeline();
            gl.use_program(sun_prog);
            // effects\sun: source alpha / one (sky.md 7.5).
            gl.set_raster(&raster(Some(blend(C::SRC_ALPHA, C::ONE))));
            crate::stats::bind_group();
            gl.bind_texture(units::OTHER, sun, &p.clamp);
            gl.bind_vertex_array(&p.empty);
            crate::stats::draw();
            gl.draw_arrays(C::TRIANGLES, 0, 6, 1);
        }
        if frame.clouds.is_some() {
            gl.depth_range(SKY_DEPTH.0, SKY_DEPTH.1);
            crate::stats::pipeline();
            gl.use_program(clouds_prog);
            gl.set_raster(&raster(Some(ALPHA_BLENDING)));
            crate::stats::bind_group();
            gl.bind_texture(units::OTHER, &self.clouds[a], &p.wrap);
            gl.bind_texture(units::OTHER + 1, &self.clouds[b], &p.wrap);
            crate::stats::buffer();
            gl.bind_vertex_array(&self.dome_array);
            crate::stats::draw();
            gl.draw_elements(C::TRIANGLES, 0, self.dome_index_count, false, 1);
            gl.depth_range(0.0, 1.0);
        }
    }
}
