// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The display's gamma ramp (docs/behavior/display-gamma.md): the last
//! step of a presented picture, mapping every channel through the table.

use crate::gl::{self, Buffer, BufferKind, Consts as C, Gl, RasterState, VertexArray};

use super::{LINEAR_CLAMPED, Renderer, Target, link, points, units};

/// Bytes of the ramp's constants: rectangle, UV scale and 256 entries.
const CONSTANTS: u64 = 32 + 256 * 4;

/// The ramp's program and constants, made with the renderer.
pub(crate) struct RampPass {
    program: gl::Program,
    premultiplied_program: gl::Program,
    flipped_program: gl::Program,
    flipped_copy: gl::Program,
    mv: Option<(gl::Program, gl::Program)>,
    constants: Buffer,
    /// As the frame's fit: bilinear, edges clamped.
    sampler: gl::Sampler,
}

impl RampPass {
    /// Links the multiview programs once (the first stereo frame).
    pub(crate) fn link_multiview(&mut self, gl: &Gl) {
        if self.mv.is_none() {
            let program = |fs| link(gl, "ramp", "vs_screen_mv", fs, &[(0, 1)], points::RAMP);
            self.mv = Some((
                program("fs_ramp_flipped_array"),
                program("fs_copy_flipped_array"),
            ));
        }
    }

    pub(crate) fn new(gl: &Gl) -> Self {
        Self {
            program: link(gl, "ramp", "vs_screen", "fs_ramp", &[(0, 1)], points::RAMP),
            premultiplied_program: link(
                gl,
                "ramp",
                "vs_screen",
                "fs_ramp_premultiplied",
                &[(0, 1)],
                points::RAMP,
            ),
            flipped_program: link(
                gl,
                "ramp",
                "vs_screen",
                "fs_ramp_flipped",
                &[(0, 1)],
                points::RAMP,
            ),
            flipped_copy: link(
                gl,
                "ramp",
                "vs_screen",
                "fs_copy_flipped",
                &[(0, 1)],
                points::RAMP,
            ),
            mv: None,
            constants: gl.buffer(BufferKind::Uniform, CONSTANTS),
            sampler: gl.sampler(LINEAR_CLAMPED),
        }
    }

    /// Draws `frame` into `target` within `rect` (target pixels: x, y,
    /// width, height), black around it, every channel mapped through
    /// `table`.
    pub(crate) fn draw(
        &self,
        gl: &Gl,
        empty: &VertexArray,
        frame: &Target,
        target: &Target,
        rect: [f32; 4],
        table: &[u16; 256],
    ) {
        self.draw_into(gl, empty, frame, target, rect, table, false);
    }

    /// Maps premultiplied `frame` through `table` into `target`, preserving
    /// `[0, 0, 0, 0]` transparent background pixels and premultiplied coverage.
    pub(crate) fn draw_premultiplied(
        &self,
        gl: &Gl,
        empty: &VertexArray,
        frame: &Target,
        target: &Target,
        rect: [f32; 4],
        table: &[u16; 256],
    ) {
        self.draw_into(gl, empty, frame, target, rect, table, true);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_into(
        &self,
        gl: &Gl,
        empty: &VertexArray,
        frame: &Target,
        target: &Target,
        [x, y, w, h]: [f32; 4],
        table: &[u16; 256],
        premultiplied: bool,
    ) {
        let mut bytes = Vec::with_capacity(CONSTANTS as usize);
        for v in [x, y, x + w, y + h, 1.0, 1.0, 0.0, 0.0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        for &e in table {
            bytes.extend_from_slice(&(f32::from(e) / 65535.0).to_le_bytes());
        }
        gl.write_buffer(&self.constants, 0, &bytes);
        let clear = if premultiplied {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        Renderer::begin_pass_named(
            gl,
            "ramp",
            &target.framebuffer,
            target.size(),
            Some(clear),
            None,
        );
        crate::stats::pipeline();
        gl.use_program(if premultiplied {
            &self.premultiplied_program
        } else {
            &self.program
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::RAMP, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &frame.texture.texture, &self.sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLES, 0, 3, 1);
    }

    /// Draws `[0..src_size.0, 0..src_size.1]` of `frame` y-flipped directly into
    /// `rect` (`[rx, ry, rw, rh]` in top-down pixels of `viewport`) within
    /// `viewport` (`[vx, vy, vw, vh]`) of `framebuffer` (`None` for the canvas
    /// default framebuffer, `Some` for an external XR framebuffer), mapping
    /// channels through `table` when given, without `blitFramebuffer`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_external(
        &self,
        gl: &Gl,
        empty: &VertexArray,
        frame: &Target,
        src_size: (u32, u32),
        framebuffer: Option<&web_sys::WebGlFramebuffer>,
        viewport: [i32; 4],
        [rx, ry, rw, rh]: [f32; 4],
        table: Option<&[u16; 256]>,
    ) {
        let [vx, vy, vw, vh] = viewport;
        if vw <= 0 || vh <= 0 {
            return;
        }
        let (tex_w, tex_h) = frame.size();
        let sx = src_size.0.max(1) as f32 / tex_w.max(1) as f32;
        let sy = src_size.1.max(1) as f32 / tex_h.max(1) as f32;
        let x0 = vx as f32 + rx;
        let x1 = x0 + rw.max(0.0);
        let y1 = vy as f32 + (vh as f32 - ry);
        let y0 = y1 - rh.max(0.0);
        let mut bytes = Vec::with_capacity(CONSTANTS as usize);
        for v in [x0, y0, x1, y1, sx, sy, 0.0, 0.0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        if let Some(t) = table {
            for &e in t {
                bytes.extend_from_slice(&(f32::from(e) / 65535.0).to_le_bytes());
            }
        } else {
            bytes.resize(CONSTANTS as usize, 0);
        }
        gl.write_buffer(&self.constants, 0, &bytes);
        crate::stats::pass();
        match framebuffer {
            Some(fb) => {
                gl.bind_draw_external(fb);
                gl.begin_timed_pass("ramp");
                gl.viewport(vx, vy, vw, vh);
                gl.depth_range(0.0, 1.0);
            }
            None => {
                gl.bind_draw_framebuffer(None);
                gl.begin_timed_pass("ramp");
                gl.viewport(vx, vy, vw, vh);
                gl.depth_range(0.0, 1.0);
                gl.clear(Some([0.0, 0.0, 0.0, 1.0]), None);
            }
        }
        crate::stats::pipeline();
        gl.use_program(if table.is_some() {
            &self.flipped_program
        } else {
            &self.flipped_copy
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::RAMP, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &frame.texture.texture, &self.sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLES, 0, 3, 1);
    }

    /// Maps `[0..src_size]` of both layers (`0..2`) of 2-layer `frame_array`
    /// y-flipped into the currently bound multiview swapchain (`dst_size` per
    /// eye), applying `table` when given.
    pub(crate) fn draw_multiview_array(
        &self,
        gl: &Gl,
        empty: &VertexArray,
        frame_array: &gl::Texture,
        src_size: (u32, u32),
        dst_size: (u32, u32),
        table: Option<&[u16; 256]>,
    ) {
        let Some((mv_ramp, mv_copy)) = &self.mv else {
            return;
        };
        if dst_size.0 == 0 || dst_size.1 == 0 {
            return;
        }
        let (tex_w, tex_h) = frame_array.size();
        let sx = src_size.0.max(1) as f32 / tex_w.max(1) as f32;
        let sy = src_size.1.max(1) as f32 / tex_h.max(1) as f32;
        let mut bytes = Vec::with_capacity(CONSTANTS as usize);
        for v in [
            0.0,
            0.0,
            dst_size.0 as f32,
            dst_size.1 as f32,
            sx,
            sy,
            0.0,
            0.0,
        ] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        if let Some(t) = table {
            for &e in t {
                bytes.extend_from_slice(&(f32::from(e) / 65535.0).to_le_bytes());
            }
        } else {
            bytes.resize(CONSTANTS as usize, 0);
        }
        gl.write_buffer(&self.constants, 0, &bytes);
        gl.viewport(0, 0, dst_size.0 as i32, dst_size.1 as i32);
        gl.depth_range(0.0, 1.0);
        crate::stats::pipeline();
        gl.use_program(if table.is_some() { mv_ramp } else { mv_copy });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::RAMP, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, frame_array, &self.sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLES, 0, 3, 1);
    }
}
