// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Full-canvas 2D overlay pass (`overlay.wgsl`, `#1327`): crisp device-pixel
//! gunmetal discs, rounded keycaps, rotated sprites, and scanlined HUD glyphs
//! composited onto the canvas target after scaling the game picture.

use crate::gl::{
    self, Attribute, Blend, Buffer, BufferKind, Consts as C, Gl, Owner, RasterState, SamplerDesc,
    TexFormat, VertexArray, VertexFormat, VertexLayout, Wrap,
};

use super::{LINEAR_CLAMPED, Target, Texture, link, points, units};

const VERTICES_PER_QUAD: u64 = 6;
const OVERLAY_VERTEX_BYTES: u64 = 104;
const UNIFORM_BYTES: u64 = 32;

const OVERLAY_LAYOUT: VertexLayout = VertexLayout {
    stride: OVERLAY_VERTEX_BYTES as u32,
    instanced: false,
    attributes: &[
        Attribute {
            location: 0,
            format: VertexFormat::Float32x2,
            offset: 0,
        },
        Attribute {
            location: 1,
            format: VertexFormat::Float32x2,
            offset: 8,
        },
        Attribute {
            location: 2,
            format: VertexFormat::Float32x4,
            offset: 16,
        },
        Attribute {
            location: 3,
            format: VertexFormat::Float32x4,
            offset: 32,
        },
        Attribute {
            location: 4,
            format: VertexFormat::Float32x4,
            offset: 48,
        },
        Attribute {
            location: 5,
            format: VertexFormat::Float32x4,
            offset: 64,
        },
        Attribute {
            location: 6,
            format: VertexFormat::Float32x4,
            offset: 80,
        },
        Attribute {
            location: 7,
            format: VertexFormat::Float32x2,
            offset: 96,
        },
    ],
};

const OVERLAY_RASTER: RasterState = RasterState {
    blend: Some(Blend::PREMULTIPLIED_ALPHA),
    ..RasterState::OPAQUE
};

const REPEAT_LINEAR: SamplerDesc = SamplerDesc {
    wrap: [Wrap::Repeat, Wrap::Repeat, Wrap::Clamp],
    ..LINEAR_CLAMPED
};

/// Full-canvas 2D overlay and letterbox vertical shift drawn on
/// [`super::Destination::Canvas`] after scaling the game frame (`#1327`).
#[derive(Clone, Debug, Default)]
pub struct CanvasOverlay {
    /// Vertical upward shift in canvas device pixels applied to the
    /// letterboxed game frame (`0.0` when unlifted).
    pub console_lift_px: f32,
    /// Magnifies the game frame about a point of it (#1360), a presentation
    /// transform only; the overlay's primitives stay as they are.
    pub zoom: Option<PictureZoom>,
    /// Repeat-tiled gunmetal backing texture (`ui\ui_hud_frame_back`) for
    /// [`OverlayPrimitive::Disc`] items.
    pub frame: Option<Texture>,
    /// Linearly-sampled clamped RGBA8 atlas texture for
    /// [`OverlayPrimitive::Sprite`] and [`OverlayPrimitive::ScanlinedGlyph`]
    /// items.
    pub atlas: Option<Texture>,
    /// Primitives drawn back-to-front in canvas device pixels
    /// (`[0..canvas_width, 0..canvas_height]`, `+y` down).
    pub primitives: Vec<OverlayPrimitive>,
}

/// The game frame magnified `scale` times about `focus`, its point as
/// fractions of its width and height, which stays where it was (#1360).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PictureZoom {
    pub scale: f32,
    pub focus: [f32; 2],
}

impl PictureZoom {
    /// Where the frame drawn at `rect` (`[x, y, width, height]`) goes
    /// magnified; `rect` itself unless the zoom magnifies.
    pub fn apply(self, rect: [f32; 4]) -> [f32; 4] {
        let [x, y, w, h] = rect;
        let s = self.scale;
        if !(s.is_finite() && s > 1.0) {
            return rect;
        }
        let [fx, fy] = self.focus.map(|f| {
            if f.is_finite() {
                f.clamp(0.0, 1.0)
            } else {
                0.5
            }
        });
        [x + fx * w * (1.0 - s), y + fy * h * (1.0 - s), w * s, h * s]
    }
}

impl CanvasOverlay {
    pub fn is_empty(&self) -> bool {
        self.primitives.is_empty()
    }
}

/// One primitive in [`CanvasOverlay::primitives`], in canvas device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverlayPrimitive {
    /// Analytical anti-aliased gunmetal disc with backing, tiled `frame`
    /// texture, optional active tint fill, and inner circular rim.
    Disc(OverlayDisc),
    /// Analytical anti-aliased rounded rectangle with fill and inner border.
    RoundedBox(OverlayRoundedBox),
    /// Atlas sub-rectangle placed at 4 arbitrary canvas-pixel corners
    /// (`[top_left, top_right, bottom_right, bottom_left]`), multiplied by
    /// straight RGBA `color`.
    Sprite(OverlaySprite),
    /// Axis-aligned atlas sub-rectangle tinted with `color.rgb` and scanlined
    /// in device pixels (every 3rd row dimmed to `0.2×` alpha).
    ScanlinedGlyph(OverlayGlyph),
}

/// Analytical SDF gunmetal disc parameters in canvas device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayDisc {
    /// Disc centre `[x, y]` in canvas device pixels.
    pub centre: [f32; 2],
    /// Outer radius in canvas device pixels.
    pub radius: f32,
    /// Backing colour (`[r, g, b, a]` in `0.0..=1.0`).
    pub backing: [f32; 4],
    /// Device pixels per texel of [`CanvasOverlay::frame`].
    pub frame_texel_px: f32,
    /// Opacity of [`CanvasOverlay::frame`] over `backing` (`0.0` for none).
    pub frame_opacity: f32,
    /// Opacity multiplier on the disc interior (`backing` + `frame`).
    pub disc_alpha: f32,
    /// Optional active toggle tint (`[r, g, b, a]` in `0.0..=1.0`) over the disc.
    pub active_fill: [f32; 4],
    /// Inner circular rim thickness in canvas device pixels.
    pub rim_width: f32,
    /// Inner circular rim colour (`[r, g, b, a]` in `0.0..=1.0`).
    pub rim_color: [f32; 4],
    /// Overall element opacity (`0.0..=1.0`).
    pub opacity: f32,
}

/// Analytical SDF rounded rectangle parameters in canvas device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayRoundedBox {
    /// Bounding rectangle `[x, y, width, height]` in canvas device pixels.
    pub rect: [f32; 4],
    /// Outer corner radius in canvas device pixels (`0.0` for sharp corners).
    pub corner_radius: f32,
    /// Inner border thickness in canvas device pixels (`0.0` for no border).
    pub border_width: f32,
    /// Interior fill colour (`[r, g, b, a]` in `0.0..=1.0`).
    pub fill_color: [f32; 4],
    /// Border colour (`[r, g, b, a]` in `0.0..=1.0`).
    pub border_color: [f32; 4],
    /// Overall element opacity (`0.0..=1.0`).
    pub opacity: f32,
}

/// Tinted 4-corner atlas sprite in canvas device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlaySprite {
    /// Quad corners `[top_left, top_right, bottom_right, bottom_left]` in
    /// canvas device pixels.
    pub corners: [[f32; 2]; 4],
    /// Source rectangle `[x, y, width, height]` in texels of
    /// [`CanvasOverlay::atlas`].
    pub source: [f32; 4],
    /// Straight RGBA multiplier (`[r, g, b, a]` in `0.0..=1.0`).
    pub color: [f32; 4],
    /// Overall element opacity (`0.0..=1.0`).
    pub opacity: f32,
}

/// Axis-aligned scanlined HUD glyph in canvas device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayGlyph {
    /// Destination rectangle `[x, y, width, height]` in canvas device pixels.
    pub rect: [f32; 4],
    /// Source rectangle `[x, y, width, height]` in texels of
    /// [`CanvasOverlay::atlas`].
    pub source: [f32; 4],
    /// Tint RGB and alpha (`[r, g, b, a]` in `0.0..=1.0`).
    pub color: [f32; 4],
    /// Overall element opacity (`0.0..=1.0`).
    pub opacity: f32,
}

struct OverlayVertices {
    buffer: Buffer,
    array: VertexArray,
}

impl OverlayVertices {
    fn new(gl: &Gl, quads: u64) -> Self {
        gl.owning(Owner::Renderer, || {
            let buffer = gl.buffer(
                BufferKind::Dynamic,
                quads.max(1) * VERTICES_PER_QUAD * OVERLAY_VERTEX_BYTES,
            );
            let array = gl.vertex_array(&[(&buffer, 0, &OVERLAY_LAYOUT)], None);
            Self { buffer, array }
        })
    }
}

pub(crate) struct OverlayPass {
    program: gl::Program,
    uniforms: Buffer,
    frame_sampler: gl::Sampler,
    atlas_sampler: gl::Sampler,
    dummy: gl::Texture,
    vertices: OverlayVertices,
    scratch: Vec<u8>,
}

impl OverlayPass {
    pub(crate) fn new(gl: &Gl) -> Self {
        gl.owning(Owner::Renderer, || {
            let program = link(
                gl,
                "overlay",
                "vs_overlay",
                "fs_overlay",
                &[(0, 1), (0, 3)],
                points::OVERLAY,
            );
            let uniforms = gl.buffer(BufferKind::Uniform, UNIFORM_BYTES);
            let frame_sampler = gl.sampler(REPEAT_LINEAR);
            let atlas_sampler = gl.sampler(LINEAR_CLAMPED);
            let dummy = gl.texture(TexFormat::Rgba8, 1, 1, 1, false);
            gl.write_pixels(&dummy, 0, 0, 0, 0, 1, 1, &[255, 255, 255, 255]);
            let vertices = OverlayVertices::new(gl, 64);
            Self {
                program,
                uniforms,
                frame_sampler,
                atlas_sampler,
                dummy,
                vertices,
                scratch: Vec::with_capacity(
                    64 * (VERTICES_PER_QUAD * OVERLAY_VERTEX_BYTES) as usize,
                ),
            }
        })
    }

    pub(crate) fn draw(&mut self, gl: &Gl, target: &Target, overlay: &CanvasOverlay) {
        if self.draw_into(gl, Some(&target.framebuffer), target.size(), overlay) {
            crate::stats::submit();
        }
    }

    /// Composites `overlay` directly onto the bound bottom-up canvas default
    /// framebuffer (`None`) of `size` device pixels.
    pub(crate) fn draw_canvas(&mut self, gl: &Gl, size: (u32, u32), overlay: &CanvasOverlay) {
        self.draw_into(gl, None, size, overlay);
    }

    fn draw_into(
        &mut self,
        gl: &Gl,
        framebuffer: Option<&crate::gl::Framebuffer>,
        (tw, th): (u32, u32),
        overlay: &CanvasOverlay,
    ) -> bool {
        if overlay.primitives.is_empty() || tw == 0 || th == 0 {
            return false;
        }

        let frame_tex = overlay.frame.as_ref().map_or(&self.dummy, |t| &t.texture);
        let atlas_tex = overlay.atlas.as_ref().map_or(&self.dummy, |t| &t.texture);
        let (fw, fh) = frame_tex.size();
        let (aw, ah) = atlas_tex.size();
        let inv_atlas = [1.0 / aw.max(1) as f32, 1.0 / ah.max(1) as f32];

        self.scratch.clear();
        for prim in &overlay.primitives {
            encode_primitive(&mut self.scratch, prim, inv_atlas);
        }
        let vertex_count = (self.scratch.len() as u64 / OVERLAY_VERTEX_BYTES) as u32;
        if vertex_count == 0 {
            return false;
        }

        if self.scratch.len() as u64 > self.vertices.buffer.size() {
            let needed = (self.scratch.len() as u64)
                .div_ceil(VERTICES_PER_QUAD * OVERLAY_VERTEX_BYTES)
                .next_power_of_two();
            self.vertices = gl.owning(Owner::Renderer, || OverlayVertices::new(gl, needed));
        }
        gl.write_buffer(&self.vertices.buffer, 0, &self.scratch);

        let (y_sign, y_bias) = if framebuffer.is_some() {
            (1.0, 0.0)
        } else {
            (-1.0, th as f32)
        };
        let uniforms = [
            2.0 / tw as f32,
            2.0 / th as f32,
            1.0 / fw.max(1) as f32,
            1.0 / fh.max(1) as f32,
            y_sign,
            y_bias,
            0.0,
            0.0,
        ];
        let mut ubytes = [0u8; UNIFORM_BYTES as usize];
        for (i, v) in uniforms.into_iter().enumerate() {
            ubytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        gl.write_buffer(&self.uniforms, 0, &ubytes);

        gl.bind_draw_framebuffer(framebuffer);
        gl.viewport(0, 0, tw as i32, th as i32);
        gl.depth_range(0.0, 1.0);
        crate::stats::buffer();
        gl.bind_vertex_array(&self.vertices.array);
        crate::stats::pipeline();
        gl.use_program(&self.program);
        gl.set_raster(&OVERLAY_RASTER);
        crate::stats::bind_group();
        gl.bind_uniforms(points::OVERLAY, &self.uniforms, 0, UNIFORM_BYTES);
        gl.bind_texture(units::OTHER, frame_tex, &self.frame_sampler);
        gl.bind_texture(units::OTHER + 1, atlas_tex, &self.atlas_sampler);
        crate::stats::draw();
        gl.draw_arrays(C::TRIANGLES, 0, vertex_count, 1);
        true
    }
}

struct QuadData {
    corners: [[f32; 2]; 4],
    uvs: [f32; 4],
    geom: [f32; 4],
    params: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    color2: [f32; 4],
    extra: [f32; 2],
}

fn push_quad(out: &mut Vec<u8>, q: QuadData) {
    let [tl, tr, br, bl] = q.corners;
    let [u0, v0, u1, v1] = q.uvs;
    for ([x, y], [u, v]) in [
        (tl, [u0, v0]),
        (bl, [u0, v1]),
        (tr, [u1, v0]),
        (tr, [u1, v0]),
        (bl, [u0, v1]),
        (br, [u1, v1]),
    ] {
        for f in [
            x,
            y,
            u,
            v,
            q.geom[0],
            q.geom[1],
            q.geom[2],
            q.geom[3],
            q.params[0],
            q.params[1],
            q.params[2],
            q.params[3],
            q.color0[0],
            q.color0[1],
            q.color0[2],
            q.color0[3],
            q.color1[0],
            q.color1[1],
            q.color1[2],
            q.color1[3],
            q.color2[0],
            q.color2[1],
            q.color2[2],
            q.color2[3],
            q.extra[0],
            q.extra[1],
        ] {
            out.extend_from_slice(&f.to_le_bytes());
        }
    }
}

fn rect_corners([x, y, w, h]: [f32; 4], pad: f32) -> [[f32; 2]; 4] {
    let x0 = x - pad;
    let y0 = y - pad;
    let x1 = x + w + pad;
    let y1 = y + h + pad;
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn encode_primitive(out: &mut Vec<u8>, prim: &OverlayPrimitive, [inv_aw, inv_ah]: [f32; 2]) {
    match *prim {
        OverlayPrimitive::Disc(d) => {
            if d.radius <= 0.0 || d.opacity <= 0.0 {
                return;
            }
            let r = d.radius;
            let corners = rect_corners([d.centre[0] - r, d.centre[1] - r, 2.0 * r, 2.0 * r], 1.0);
            push_quad(
                out,
                QuadData {
                    corners,
                    uvs: [0.0; 4],
                    geom: [d.centre[0], d.centre[1], d.radius, d.rim_width],
                    params: [d.frame_texel_px, d.frame_opacity, d.disc_alpha, 0.0],
                    color0: d.backing,
                    color1: d.active_fill,
                    color2: d.rim_color,
                    extra: [d.opacity, 0.0],
                },
            );
        }
        OverlayPrimitive::RoundedBox(b) => {
            let [x, y, w, h] = b.rect;
            if w <= 0.0 || h <= 0.0 || b.opacity <= 0.0 {
                return;
            }
            let corners = rect_corners(b.rect, 1.0);
            push_quad(
                out,
                QuadData {
                    corners,
                    uvs: [0.0; 4],
                    geom: [x + w * 0.5, y + h * 0.5, w * 0.5, h * 0.5],
                    params: [b.corner_radius, b.border_width, 0.0, 0.0],
                    color0: b.fill_color,
                    color1: b.border_color,
                    color2: [0.0; 4],
                    extra: [b.opacity, 1.0],
                },
            );
        }
        OverlayPrimitive::Sprite(s) => {
            if s.opacity <= 0.0 || s.color[3] <= 0.0 {
                return;
            }
            let [sx, sy, sw, sh] = s.source;
            let uvs = [
                sx * inv_aw,
                sy * inv_ah,
                (sx + sw) * inv_aw,
                (sy + sh) * inv_ah,
            ];
            push_quad(
                out,
                QuadData {
                    corners: s.corners,
                    uvs,
                    geom: [0.0; 4],
                    params: [0.0; 4],
                    color0: s.color,
                    color1: [0.0; 4],
                    color2: [0.0; 4],
                    extra: [s.opacity, 2.0],
                },
            );
        }
        OverlayPrimitive::ScanlinedGlyph(g) => {
            let [_, _, w, h] = g.rect;
            if w <= 0.0 || h <= 0.0 || g.opacity <= 0.0 || g.color[3] <= 0.0 {
                return;
            }
            let [sx, sy, sw, sh] = g.source;
            let uvs = [
                sx * inv_aw,
                sy * inv_ah,
                (sx + sw) * inv_aw,
                (sy + sh) * inv_ah,
            ];
            let corners = rect_corners(g.rect, 0.0);
            push_quad(
                out,
                QuadData {
                    corners,
                    uvs,
                    geom: [0.0; 4],
                    params: [0.0; 4],
                    color0: g.color,
                    color1: [0.0; 4],
                    color2: [0.0; 4],
                    extra: [g.opacity, 3.0],
                },
            );
        }
    }
}
