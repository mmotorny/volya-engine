// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Frame presentation (docs/behavior/frame-presentation.md) on WebGL 2: the
//! world drawn into an off-screen target
//! sized by `r__supersample` and reduced to the screen by the presentation
//! quad, through `postprocess` or, after a distortion pass,
//! `postprocess_d`.

use crate::gl::{
    self, Buffer, BufferKind, Consts as C, Framebuffer, Gl, Owner, RasterState, SamplerDesc,
    TexFormat, VertexArray, Wrap,
};
use crate::{Distortion, Renderer, Target, Texture};

use super::{LINEAR_CLAMPED, link, points, units};

pub use crate::shared::present::*;

/// The target and what is built with it (1.2): the colour target
/// `$user$rendertarget`, the distortion target `$user$distort` and a depth
/// buffer, all W_t × H_t (`layers == 1` `TEXTURE_2D` for single-view or
/// sequential stereo, `layers == 2` `TEXTURE_2D_ARRAY` for single-pass
/// multiview stereo), in two single-sampled framebuffers: the scene's, and the
/// distortion's sharing the scene's depth.
#[derive(Clone)]
pub(crate) struct Targets {
    screen: (u32, u32),
    supersample: u32,
    pub(crate) layers: u32,
    pub(crate) size: (u32, u32),
    colour: gl::Texture,
    distort: gl::Texture,
    pub(crate) scene: Framebuffer,
    pub(crate) distortion: Framebuffer,
}

struct ArrayPrograms {
    postprocess: gl::Program,
    postprocess_d: gl::Program,
    postprocess_flipped: gl::Program,
    postprocess_d_flipped: gl::Program,
    postprocess_mv: gl::Program,
    postprocess_d_mv: gl::Program,
    postprocess_flipped_mv: gl::Program,
    postprocess_d_flipped_mv: gl::Program,
    cleared: gl::Texture,
}

/// The presentation's programs, the target and the values in force.
pub(crate) struct PostProcess {
    postprocess: gl::Program,
    postprocess_d: gl::Program,
    postprocess_flipped: gl::Program,
    postprocess_d_flipped: gl::Program,
    array: Option<ArrayPrograms>,
    constants: Buffer,
    scene_sampler: gl::Sampler,
    noise_sampler: gl::Sampler,
    /// The level's `fx\fx_noise2` while given; `white` otherwise.
    noise: gl::Texture,
    /// One white texel, the noise without a level's.
    white: gl::Texture,
    /// One texel of the distortion target's clear value (127 / 255).
    cleared: gl::Texture,
    pub(crate) targets: Option<Targets>,
    /// The values last handed over, or the defaults since the target was
    /// built (2.3).
    pub(crate) effects: ScreenEffects,
    /// The noise's countdown T and offsets (3.2).
    countdown: f32,
    offsets: [u32; 2],
    /// The shared generator's state for the noise offsets: not
    /// reproducible in the original, so any start serves.
    random: u32,
    /// The previous frame had a distortion pass (3.1).
    pub(crate) distorted: bool,
    /// The last world frame went through the target.
    pub(crate) used: bool,
    /// [`Presentation::resets`] as last prepared.
    resets: u32,
}

fn program(gl: &Gl, vs: &str, fs: &str) -> gl::Program {
    link(
        gl,
        "postprocess",
        vs,
        fs,
        &[(0, 1), (0, 3), (0, 5)],
        points::POST,
    )
}

impl PostProcess {
    /// Links the 2-layer array and multiview programs once (the first stereo
    /// frame).
    pub(crate) fn link_multiview(&mut self, gl: &Gl) {
        if self.array.is_some() {
            return;
        }
        let cleared = gl.texture_array(TexFormat::Rg8, 1, 1, 1, 2);
        gl.write_pixels_layer(&cleared, 0, 0, 0, 0, 1, 1, &[127; 2]);
        gl.write_pixels_layer(&cleared, 0, 1, 0, 0, 1, 1, &[127; 2]);
        let p = |vs, fs| program(gl, vs, fs);
        self.array = Some(ArrayPrograms {
            postprocess: p("vs_quad_array", "fs_postprocess_array"),
            postprocess_d: p("vs_quad_array", "fs_postprocess_d_array"),
            postprocess_flipped: p("vs_quad_flipped_array", "fs_postprocess_array"),
            postprocess_d_flipped: p("vs_quad_flipped_array", "fs_postprocess_d_array"),
            postprocess_mv: p("vs_quad_mv", "fs_postprocess_array"),
            postprocess_d_mv: p("vs_quad_mv", "fs_postprocess_d_array"),
            postprocess_flipped_mv: p("vs_quad_flipped_mv", "fs_postprocess_array"),
            postprocess_d_flipped_mv: p("vs_quad_flipped_mv", "fs_postprocess_d_array"),
            cleared,
        });
    }

    pub(crate) fn new(gl: &Gl) -> Self {
        let white = gl.texture(TexFormat::Rgba8, 1, 1, 1, false);
        gl.write_texture(&white, 0, 0, 0, 0, 1, 1, &mut [255; 4]);
        let cleared = gl.texture(TexFormat::Rg8, 1, 1, 1, false);
        gl.write_texture(&cleared, 0, 0, 0, 0, 1, 1, &mut [127; 2]);
        Self {
            postprocess: program(gl, "vs_quad", "fs_postprocess"),
            postprocess_d: program(gl, "vs_quad", "fs_postprocess_d"),
            postprocess_flipped: program(gl, "vs_quad_flipped", "fs_postprocess"),
            postprocess_d_flipped: program(gl, "vs_quad_flipped", "fs_postprocess_d"),
            array: None,
            constants: gl.buffer(BufferKind::Uniform, CONSTANTS),
            // s_base0, s_base1: clamped, linear without mip; s_noise
            // wrapped, linear without mip (3.4), its top level only.
            scene_sampler: gl.sampler(LINEAR_CLAMPED),
            noise_sampler: gl.sampler(SamplerDesc {
                wrap: [Wrap::Repeat, Wrap::Repeat, Wrap::Clamp],
                top_level: true,
                ..LINEAR_CLAMPED
            }),
            noise: white.clone(),
            white,
            cleared,
            targets: None,
            effects: ScreenEffects::DEFAULTS,
            countdown: 0.0,
            offsets: [0; 2],
            random: 1,
            distorted: false,
            used: false,
            resets: 0,
        }
    }

    /// The noise texture: its top level only is sampled (3.4).
    pub(crate) fn set_noise(&mut self, texture: &Texture) {
        self.noise = texture.texture.clone();
    }

    /// Drops the level's noise texture, back to white.
    pub(crate) fn clear_noise(&mut self) {
        self.noise = self.white.clone();
    }

    /// Applies a device reset (`resets` changed) without allocating or resizing
    /// `targets`, returning `effects` and `countdown` to defaults.
    pub(crate) fn sync_resets(&mut self, resets: u32) {
        if self.resets != resets {
            self.resets = resets;
            self.effects = ScreenEffects::DEFAULTS;
            self.countdown = 0.0;
        }
    }

    /// Builds the target for a `screen` and `supersample` when either
    /// differs from the one built (as the original at device creation and
    /// every reset, 1.2): the values in force return to the defaults. A
    /// reset that keeps both (`resets` changed) keeps the target and
    /// returns to the defaults as well.
    pub(crate) fn prepare(&mut self, gl: &Gl, screen: (u32, u32), supersample: u32, resets: u32) {
        self.sync_resets(resets);
        let built = self
            .targets
            .as_ref()
            .is_some_and(|t| t.screen == screen && t.supersample == supersample && t.layers == 1);
        if built || screen.0 == 0 || screen.1 == 0 {
            return;
        }
        let size = target_size(screen.0, screen.1, supersample);
        self.targets = None;
        let make = |format| {
            gl.owning(Owner::Targets, || {
                gl.texture(format, size.0, size.1, 1, false)
            })
        };
        let (colour, distort, depth) = (
            make(TexFormat::Rgba8),
            make(TexFormat::Rg8),
            make(TexFormat::Depth32Float),
        );
        self.targets = Some(Targets {
            screen,
            supersample,
            layers: 1,
            size,
            scene: gl.framebuffer(Some(&colour), Some(&depth)),
            distortion: gl.framebuffer(Some(&distort), Some(&depth)),
            colour,
            distort,
        });
        self.effects = ScreenEffects::DEFAULTS;
        self.countdown = 0.0;
    }

    /// Builds a single-sampled offscreen scene + distortion + depth target of
    /// exact `eye_target` size (`max(left_vw, right_vw) × max(left_vh, right_vh)`,
    /// without `r__supersample`'s `128 … 2048` cap) reused sequentially across
    /// both stereo XR eyes (`docs/architecture/vr.md` §Stereo rendering).
    pub(crate) fn prepare_eye(&mut self, gl: &Gl, eye_target: (u32, u32), resets: u32) {
        self.sync_resets(resets);
        if eye_target.0 == 0 || eye_target.1 == 0 {
            return;
        }
        let max = gl.max_texture_size();
        let size = (eye_target.0.min(max), eye_target.1.min(max));
        let built = self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == size && t.supersample == 0 && t.layers == 1);
        if built {
            return;
        }
        self.targets = None;
        let make = |format| {
            gl.owning(Owner::Targets, || {
                gl.texture(format, size.0, size.1, 1, false)
            })
        };
        let (colour, distort, depth) = (
            make(TexFormat::Rgba8),
            make(TexFormat::Rg8),
            make(TexFormat::Depth32Float),
        );
        self.targets = Some(Targets {
            screen: size,
            supersample: 0,
            layers: 1,
            size,
            scene: gl.framebuffer(Some(&colour), Some(&depth)),
            distortion: gl.framebuffer(Some(&distort), Some(&depth)),
            colour,
            distort,
        });
    }

    /// Builds a single-sampled 2-layer `TEXTURE_2D_ARRAY` offscreen scene +
    /// distortion + depth target of `eye_target` size for single-pass stereo
    /// multiview rendering (`scene` and `distortion` sharing single-sampled
    /// `Depth24` `depth` so `ParticlePrograms::distort`'s `LEQUAL` depth test
    /// reads the populated scene depth).
    pub(crate) fn prepare_multiview(&mut self, gl: &Gl, eye_target: (u32, u32), resets: u32) {
        self.sync_resets(resets);
        if eye_target.0 == 0 || eye_target.1 == 0 || gl.multiview().is_none() {
            return;
        }
        let max = gl.max_texture_size();
        let size = (eye_target.0.min(max), eye_target.1.min(max));
        let built = self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == size && t.supersample == 0 && t.layers == 2);
        if built {
            return;
        }
        self.targets = None;
        let make = |format| {
            gl.owning(Owner::Targets, || {
                gl.texture_array(format, size.0, size.1, 1, 2)
            })
        };
        let (colour, distort, depth) = (
            make(TexFormat::Rgba8),
            make(TexFormat::Rg8),
            make(TexFormat::Depth24),
        );
        self.targets = Some(Targets {
            screen: size,
            supersample: 0,
            layers: 2,
            size,
            scene: gl.framebuffer_multiview(Some(&colour), Some(&depth)),
            distortion: gl.framebuffer_multiview(Some(&distort), Some(&depth)),
            colour,
            distort,
        });
    }

    /// Whether the frame goes through the target (3.1 step 1).
    pub(crate) fn use_target(&self, supersample: u32) -> bool {
        self.targets.is_some() && (self.effects.active() || supersample > 1 || self.distorted)
    }

    /// One draw of the shared generator.
    fn draw_random(&mut self) -> u32 {
        self.random = self.random.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.random >> 16) & 0x7FFF
    }

    fn step_noise(&mut self, frame_time: f32) {
        let n = noise_cell(self.effects.noise_grain);
        self.countdown -= frame_time;
        if self.countdown < 0.0 {
            let ox = self.draw_random() % n;
            let oy = self.draw_random() % n;
            self.offsets = [ox, oy];
            while self.countdown < 0.0 {
                self.countdown += 1.0 / self.effects.noise_fps;
            }
        }
    }

    /// The presentation quad (3.1 step 5) into `screen`, with
    /// `postprocess_d` after a distortion pass (reading a texel of the
    /// target's clear value where the pass was not drawn), then `overlay`
    /// (the menus and HUD) in the same pass. Returns whether it drew (a
    /// target was built).
    pub(crate) fn draw(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        screen: &Target,
        presentation: &Presentation,
        distortion: Distortion,
        overlay: impl FnOnce(),
    ) -> bool {
        let Some(t) = self.targets.clone() else {
            return false;
        };
        if t.size.1 != t.screen.1 {
            self.effects.blur = 1.0;
        }
        self.step_noise(presentation.frame_time);
        let corners = quad(
            t.screen,
            t.size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let bytes = quad_constants(t.screen, &corners, &self.effects);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &self.cleared
        };
        Renderer::begin_pass_named(
            gl,
            "presentation",
            &screen.framebuffer,
            screen.size(),
            Some([0.0, 0.0, 0.0, 1.0]),
            None,
        );
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &self.postprocess_d
        } else {
            &self.postprocess
        });
        // Pass states (3.4): no depth test or write, no blending.
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        overlay();
        true
    }

    /// [`PostProcess::draw`] directly into the bottom-up canvas default
    /// framebuffer (`None`) of `screen` pixels, then `overlay` (the menus, HUD
    /// and canvas overlay) in the same pass.
    pub(crate) fn draw_canvas(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        screen: (u32, u32),
        presentation: &Presentation,
        distortion: Distortion,
        overlay: impl FnOnce(),
    ) -> bool {
        let Some(t) = self.targets.clone() else {
            return false;
        };
        if t.size.1 != t.screen.1 {
            self.effects.blur = 1.0;
        }
        self.step_noise(presentation.frame_time);
        let corners = quad_canvas(
            t.screen,
            t.size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let bytes = quad_constants(t.screen, &corners, &self.effects);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &self.cleared
        };
        Renderer::begin_canvas_pass_named(gl, "presentation", screen, Some([0.0, 0.0, 0.0, 1.0]));
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &self.postprocess_d_flipped
        } else {
            &self.postprocess_flipped
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        overlay();
        true
    }

    /// Draws an eye's `[0..eye_size.0, 0..eye_size.1]` scene into `[0..eye_size]`
    /// of `screen` (top-down offscreen [`Target`], before a gamma-ramp pass).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_eye_offscreen(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        screen: &Target,
        eye_size: (u32, u32),
        presentation: &Presentation,
        distortion: Distortion,
        advance_noise: bool,
    ) -> bool {
        let Some(t) = self.targets.clone() else {
            return false;
        };
        if advance_noise {
            self.step_noise(presentation.frame_time);
        }
        let base = quad(
            eye_size,
            eye_size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let sx = eye_size.0.max(1) as f32 / t.size.0.max(1) as f32;
        let sy = eye_size.1.max(1) as f32 / t.size.1.max(1) as f32;
        let corners = base.map(|c| Corner {
            position: c.position,
            tc0: [c.tc0[0] * sx, c.tc0[1] * sy],
            tc1: [c.tc1[0] * sx, c.tc1[1] * sy],
            tc2: c.tc2,
        });
        let bytes = quad_constants(eye_size, &corners, &self.effects);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &self.cleared
        };
        Renderer::begin_pass_named(
            gl,
            "presentation",
            &screen.framebuffer,
            eye_size,
            Some([0.0, 0.0, 0.0, 1.0]),
            None,
        );
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &self.postprocess_d
        } else {
            &self.postprocess
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        true
    }

    /// Draws an eye's presentation quad y-flipped directly into `viewport`
    /// (`[vx, vy, vw, vh]`) of `framebuffer` without `glClear` or
    /// `blitFramebuffer` (`docs/architecture/vr.md` §Stereo rendering).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_external(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        framebuffer: &web_sys::WebGlFramebuffer,
        viewport: [i32; 4],
        eye_size: (u32, u32),
        presentation: &Presentation,
        distortion: Distortion,
        advance_noise: bool,
    ) -> bool {
        let Some(t) = self.targets.clone() else {
            return false;
        };
        let [vx, vy, vw, vh] = viewport;
        if vw <= 0 || vh <= 0 {
            return false;
        }
        if advance_noise {
            self.step_noise(presentation.frame_time);
        }
        let vp_size = (vw as u32, vh as u32);
        let corners = quad_flipped(
            vp_size,
            eye_size,
            t.size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let bytes = quad_constants(vp_size, &corners, &self.effects);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &self.cleared
        };
        crate::stats::pass();
        gl.bind_draw_external(framebuffer);
        gl.begin_timed_pass("presentation");
        gl.viewport(vx, vy, vw, vh);
        gl.depth_range(0.0, 1.0);
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &self.postprocess_d_flipped
        } else {
            &self.postprocess_flipped
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        true
    }

    /// Draws `layer` (`0` or `1`) of a 2-layer `TEXTURE_2D_ARRAY` target into
    /// top-down `screen` (`[0..eye_size]`), before a gamma-ramp pass.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_eye_offscreen_layer(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        screen: &Target,
        eye_size: (u32, u32),
        layer: u32,
        presentation: &Presentation,
        distortion: Distortion,
        advance_noise: bool,
    ) -> bool {
        if self.targets.is_none() || self.array.is_none() {
            return false;
        }
        if advance_noise {
            self.step_noise(presentation.frame_time);
        }
        let (Some(t), Some(arr)) = (self.targets.clone(), &self.array) else {
            return false;
        };
        let base = quad(
            eye_size,
            eye_size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let sx = eye_size.0.max(1) as f32 / t.size.0.max(1) as f32;
        let sy = eye_size.1.max(1) as f32 / t.size.1.max(1) as f32;
        let corners = base.map(|c| Corner {
            position: c.position,
            tc0: [c.tc0[0] * sx, c.tc0[1] * sy],
            tc1: [c.tc1[0] * sx, c.tc1[1] * sy],
            tc2: c.tc2,
        });
        let bytes = quad_constants_layer(eye_size, &corners, &self.effects, layer);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &arr.cleared
        };
        Renderer::begin_pass_named(
            gl,
            "presentation",
            &screen.framebuffer,
            eye_size,
            Some([0.0, 0.0, 0.0, 1.0]),
            None,
        );
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &arr.postprocess_d
        } else {
            &arr.postprocess
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        true
    }

    /// Draws `layer` (`0` or `1`) of a 2-layer `TEXTURE_2D_ARRAY` target
    /// y-flipped directly into `viewport` of `framebuffer` (`XRWebGLLayer`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_external_layer(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        framebuffer: &web_sys::WebGlFramebuffer,
        viewport: [i32; 4],
        eye_size: (u32, u32),
        layer: u32,
        presentation: &Presentation,
        distortion: Distortion,
        advance_noise: bool,
    ) -> bool {
        let [vx, vy, vw, vh] = viewport;
        if vw <= 0 || vh <= 0 || self.targets.is_none() || self.array.is_none() {
            return false;
        }
        if advance_noise {
            self.step_noise(presentation.frame_time);
        }
        let (Some(t), Some(arr)) = (self.targets.clone(), &self.array) else {
            return false;
        };
        let vp_size = (vw as u32, vh as u32);
        let corners = quad_flipped(
            vp_size,
            eye_size,
            t.size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let bytes = quad_constants_layer(vp_size, &corners, &self.effects, layer);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &arr.cleared
        };
        crate::stats::pass();
        gl.bind_draw_external(framebuffer);
        gl.begin_timed_pass("presentation");
        gl.viewport(vx, vy, vw, vh);
        gl.depth_range(0.0, 1.0);
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &arr.postprocess_d_flipped
        } else {
            &arr.postprocess_flipped
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        true
    }

    /// Draws both layers (`0..2`) of a 2-layer `TEXTURE_2D_ARRAY` target into a
    /// top-down 2-layer `screen` multiview framebuffer (`eye_size`), before a
    /// multiview gamma-ramp pass.
    pub(crate) fn draw_multiview_offscreen(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        screen: &Framebuffer,
        eye_size: (u32, u32),
        presentation: &Presentation,
        distortion: Distortion,
    ) -> bool {
        if self.targets.is_none() || self.array.is_none() {
            return false;
        }
        self.step_noise(presentation.frame_time);
        let (Some(t), Some(arr)) = (self.targets.clone(), &self.array) else {
            return false;
        };
        let base = quad(
            eye_size,
            eye_size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let sx = eye_size.0.max(1) as f32 / t.size.0.max(1) as f32;
        let sy = eye_size.1.max(1) as f32 / t.size.1.max(1) as f32;
        let corners = base.map(|c| Corner {
            position: c.position,
            tc0: [c.tc0[0] * sx, c.tc0[1] * sy],
            tc1: [c.tc1[0] * sx, c.tc1[1] * sy],
            tc2: c.tc2,
        });
        let bytes = quad_constants(eye_size, &corners, &self.effects);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &arr.cleared
        };
        Renderer::begin_pass_named(
            gl,
            "presentation",
            screen,
            eye_size,
            Some([0.0, 0.0, 0.0, 1.0]),
            None,
        );
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &arr.postprocess_d_mv
        } else {
            &arr.postprocess_mv
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        true
    }

    /// Draws both layers (`0..2`) of a 2-layer `TEXTURE_2D_ARRAY` target
    /// y-flipped directly into the currently bound multiview swapchain
    /// (`vp_size` per eye, `XRProjectionLayer`).
    pub(crate) fn draw_multiview_external(
        &mut self,
        gl: &Gl,
        empty: &VertexArray,
        vp_size: (u32, u32),
        eye_size: (u32, u32),
        presentation: &Presentation,
        distortion: Distortion,
    ) -> bool {
        if vp_size.0 == 0 || vp_size.1 == 0 || self.targets.is_none() || self.array.is_none() {
            return false;
        }
        self.step_noise(presentation.frame_time);
        let (Some(t), Some(arr)) = (self.targets.clone(), &self.array) else {
            return false;
        };
        let corners = quad_flipped(
            vp_size,
            eye_size,
            t.size,
            &self.effects,
            presentation.pps,
            self.offsets,
        );
        let bytes = quad_constants(vp_size, &corners, &self.effects);
        gl.write_buffer(&self.constants, 0, &bytes);
        let distort = if distortion.drawn {
            &t.distort
        } else {
            &arr.cleared
        };
        gl.viewport(0, 0, vp_size.0 as i32, vp_size.1 as i32);
        gl.depth_range(0.0, 1.0);
        crate::stats::pipeline();
        gl.use_program(if distortion.pass {
            &arr.postprocess_d_flipped_mv
        } else {
            &arr.postprocess_flipped_mv
        });
        gl.set_raster(&RasterState::OPAQUE);
        crate::stats::bind_group();
        gl.bind_uniforms(points::POST, &self.constants, 0, CONSTANTS);
        gl.bind_texture(units::OTHER, &t.colour, &self.scene_sampler);
        gl.bind_texture(units::OTHER + 1, &self.noise, &self.noise_sampler);
        gl.bind_texture(units::OTHER + 2, distort, &self.scene_sampler);
        gl.bind_vertex_array(empty);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLE_STRIP, 0, 4, 1);
        true
    }
}
