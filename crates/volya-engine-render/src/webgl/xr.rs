// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! WebGL 2 pass for the WebXR world-space UI quad and 3D controller ray
//! (docs/architecture/vr.md). Every GL call goes through [`crate::gl::Gl`] so
//! its cached state stays in sync.

use crate::gl::{
    self, Attribute, Blend, Buffer, BufferKind, Consts as C, Filter, Gl, RasterState, SamplerDesc,
    TexFormat, VertexArray, VertexFormat, VertexLayout,
};

use super::{LINEAR_CLAMPED, UI_RASTER, link, points, units};

pub use crate::shared::xr::*;

const PREMULTIPLIED_RASTER: RasterState = RasterState {
    blend: Some(Blend::PREMULTIPLIED_ALPHA),
    ..RasterState::OPAQUE
};

const XR_LAYOUT: VertexLayout = VertexLayout {
    stride: XR_VERTEX_BYTES as u32,
    instanced: false,
    attributes: &[
        Attribute {
            location: 0,
            format: VertexFormat::Float32x3,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: VertexFormat::Float32x2,
            offset: 12,
        },
        Attribute {
            location: 2,
            format: VertexFormat::Unorm8x4,
            offset: 20,
        },
    ],
};

#[derive(Clone, Copy)]
pub(crate) enum XrScreen<'a> {
    Opaque(&'a gl::Texture),
    Translucent(&'a gl::Texture, &'a [UvRect]),
}

impl<'a> XrScreen<'a> {
    fn parts(self) -> Option<(&'a gl::Texture, bool, &'a [UvRect])> {
        const FULL_SLICE: [UvRect; 1] = [UvRect::FULL];
        match self {
            Self::Opaque(tex) => Some((tex, false, &FULL_SLICE)),
            Self::Translucent(_, []) => None,
            Self::Translucent(tex, rects) => Some((tex, true, rects)),
        }
    }
}

pub(crate) struct XrPass {
    program: gl::Program,
    program_mv: Option<gl::Program>,
    uniforms: Buffer,
    vertices: Buffer,
    array: VertexArray,
    screen_sampler: gl::Sampler,
    ray_sampler: gl::Sampler,
    white: gl::Texture,
    scratch: Vec<u8>,
}

impl XrPass {
    /// Links the multiview program once (the first stereo frame).
    pub(crate) fn link_multiview(&mut self, gl: &Gl) {
        if self.program_mv.is_none() {
            self.program_mv = Some(link(gl, "xr", "vs_xr_mv", "fs_xr", &[(0, 1)], points::XR));
        }
    }

    pub(crate) fn new(gl: &Gl) -> Self {
        let program = link(gl, "xr", "vs_xr", "fs_xr", &[(0, 1)], points::XR);
        let uniforms = gl.buffer(BufferKind::Uniform, XR_UNIFORM_BYTES);
        let vertices = gl.buffer(BufferKind::Dynamic, XR_MAX_VERTICES * XR_VERTEX_BYTES);
        let array = gl.vertex_array(&[(&vertices, 0, &XR_LAYOUT)], None);
        let screen_sampler = gl.sampler(SamplerDesc {
            mip: Filter::Linear,
            anisotropy: 16,
            ..LINEAR_CLAMPED
        });
        let ray_sampler = gl.sampler(SamplerDesc {
            top_level: true,
            ..LINEAR_CLAMPED
        });
        let white = gl.texture(TexFormat::Rgba8, 1, 1, 1, false);
        gl.write_texture(&white, 0, 0, 0, 0, 1, 1, &mut [255; 4]);
        Self {
            program,
            program_mv: None,
            uniforms,
            vertices,
            array,
            screen_sampler,
            ray_sampler,
            white,
            scratch: Vec::with_capacity((XR_MAX_VERTICES * XR_VERTEX_BYTES) as usize),
        }
    }

    /// Draws `screen` onto `quad` with trilinear anisotropic mipmap filtering,
    /// and `ray` (when present) in each eye's viewport of the currently bound
    /// external `XRWebGLLayer.framebuffer`.
    pub(crate) fn draw(
        &mut self,
        gl: &Gl,
        screen: Option<XrScreen<'_>>,
        quad: &TheatreQuad,
        views: &[XrEyeView],
        ray: Option<ControllerRay>,
    ) {
        let active_screen = screen.and_then(XrScreen::parts);
        let subquads = active_screen.map_or(&[][..], |(_, _, rects)| rects);
        for view in views {
            let [vx, vy, vw, vh] = view.viewport;
            if vw <= 0 || vh <= 0 {
                continue;
            }
            let (quad_verts, overlay_verts) =
                theatre_subquad_vertices(quad, subquads, view.eye, ray, &mut self.scratch);
            if quad_verts == 0 && overlay_verts == 0 {
                continue;
            }
            let uniform_bytes = view.uniform_bytes();
            gl.write_buffer(&self.uniforms, 0, &uniform_bytes);
            gl.write_buffer(&self.vertices, 0, &self.scratch);

            gl.viewport(vx, vy, vw, vh);
            crate::stats::pipeline();
            gl.use_program(&self.program);
            crate::stats::buffer();
            gl.bind_vertex_array(&self.array);
            crate::stats::bind_group();
            gl.bind_uniforms(points::XR, &self.uniforms, 0, XR_UNIFORM_BYTES);

            if let Some((tex, translucent, _)) = active_screen
                && quad_verts > 0
            {
                gl.set_raster(if translucent {
                    &PREMULTIPLIED_RASTER
                } else {
                    &RasterState::OPAQUE
                });
                gl.bind_texture(units::OTHER, tex, &self.screen_sampler);
                crate::stats::draw();
                gl.draw_arrays(C::TRIANGLES, 0, quad_verts, 1);
            }

            if overlay_verts > 0 {
                gl.set_raster(&UI_RASTER);
                gl.bind_texture(units::OTHER, &self.white, &self.ray_sampler);
                crate::stats::draw();
                gl.draw_arrays(C::TRIANGLES, quad_verts, overlay_verts, 1);
            }
        }
        crate::stats::submit();
    }

    /// Draws `screen` and `ray` across both stereo layers (`0..2`) of the
    /// currently bound multiview framebuffer in a single pass.
    pub(crate) fn draw_multiview(
        &mut self,
        gl: &Gl,
        screen: Option<XrScreen<'_>>,
        quad: &TheatreQuad,
        views: &[XrEyeView; 2],
        ray: Option<ControllerRay>,
    ) {
        let Some(program_mv) = &self.program_mv else {
            return;
        };
        let [_, _, vw, vh] = views[0].viewport;
        if vw <= 0 || vh <= 0 {
            return;
        }
        let active_screen = screen.and_then(XrScreen::parts);
        let subquads = active_screen.map_or(&[][..], |(_, _, rects)| rects);
        let mid_eye = std::array::from_fn(|i| (views[0].eye[i] + views[1].eye[i]) * 0.5);
        let (quad_verts, overlay_verts) =
            theatre_subquad_vertices(quad, subquads, mid_eye, ray, &mut self.scratch);
        if quad_verts == 0 && overlay_verts == 0 {
            return;
        }
        let uniform_bytes = XrEyeView::multiview_uniform_bytes(&views[0], &views[1]);
        gl.write_buffer(&self.uniforms, 0, &uniform_bytes);
        gl.write_buffer(&self.vertices, 0, &self.scratch);

        gl.viewport(0, 0, vw, vh);
        crate::stats::pipeline();
        gl.use_program(program_mv);
        crate::stats::buffer();
        gl.bind_vertex_array(&self.array);
        crate::stats::bind_group();
        gl.bind_uniforms(points::XR, &self.uniforms, 0, XR_UNIFORM_BYTES);

        if let Some((tex, translucent, _)) = active_screen
            && quad_verts > 0
        {
            gl.set_raster(if translucent {
                &PREMULTIPLIED_RASTER
            } else {
                &RasterState::OPAQUE
            });
            gl.bind_texture(units::OTHER, tex, &self.screen_sampler);
            crate::stats::draw();
            gl.draw_arrays(C::TRIANGLES, 0, quad_verts, 1);
        }

        if overlay_verts > 0 {
            gl.set_raster(&UI_RASTER);
            gl.bind_texture(units::OTHER, &self.white, &self.ray_sampler);
            crate::stats::draw();
            gl.draw_arrays(C::TRIANGLES, quad_verts, overlay_verts, 1);
        }
    }
}
