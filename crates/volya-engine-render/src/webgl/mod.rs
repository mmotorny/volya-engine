// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The renderer over the GL layer (`crate::gl`; docs/architecture/
//! rendering.md, The GL renderer). Offscreen passes flip positions in y, so
//! a texture's first row is the picture's top; the last pass draws straight
//! into the [`Destination`]'s bottom-up framebuffer, with no frame copied.
//!
//! Colour values pass through unchanged (no sRGB conversion).

pub mod billboards;
pub mod details;
pub mod overlay;
pub mod particles;
pub mod present;
pub(crate) mod ramp;
pub mod sky;
pub(crate) mod texture;
pub(crate) mod video;
pub mod world;
pub mod xr;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::ops::Range;
use std::rc::Rc;

use web_sys::{WebGlFramebuffer, WebGlTexture};

use crate::gl::{
    self, Attribute, Blend, Buffer, BufferKind, Consts as C, Filter, Framebuffer, Gl, Owner,
    RasterState, SamplerDesc, TexFormat, VertexArray, VertexFormat, VertexLayout, Wrap,
};
use crate::glsl;
use crate::stats;

pub use overlay::{
    CanvasOverlay, OverlayDisc, OverlayGlyph, OverlayPrimitive, OverlayRoundedBox, OverlaySprite,
    PictureZoom,
};
pub use texture::{
    TextureError, TexturePath, TextureUpload, Transcoded, transcode, transcode_into, transcoded_len,
};
pub use video::VideoTexture;
pub use world::{World, WorldDraw, WorldFrame};

pub use crate::shared::ui::*;

/// A clear colour, RGBA in 0 … 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };

    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    fn rgba(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a].map(|c| c as f32)
    }
}

/// Where a finished frame goes (rendering.md, The GL layer).
#[derive(Clone, Copy, Debug)]
pub enum Destination<'a> {
    /// The canvas's default framebuffer, `size` pixels.
    Canvas((u32, u32)),
    /// A framebuffer made outside the renderer (an XR layer's), the frame
    /// shown within `viewport` (x, y, width, height in its pixels).
    Framebuffer(&'a WebGlFramebuffer, [i32; 4]),
    /// Nowhere: the frame is drawn and kept, not shown (the warm-up).
    Hidden((u32, u32)),
}

impl Destination<'_> {
    /// Its size in pixels.
    pub fn size(&self) -> (u32, u32) {
        match *self {
            Self::Canvas(size) | Self::Hidden(size) => size,
            Self::Framebuffer(_, [_, _, w, h]) => (w.max(0) as u32, h.max(0) as u32),
        }
    }
}

/// The WebXR layer a frame is drawn into ([`Renderer::render_xr`],
/// `docs/architecture/vr.md` §Stereo rendering).
#[derive(Clone, Copy, Debug)]
pub enum XrTarget<'a> {
    /// `XRWebGLLayer.framebuffer`, `size` pixels: each eye at its view's
    /// viewport.
    Framebuffer(&'a WebGlFramebuffer, (u32, u32)),
    /// An `XRProjectionLayer` `texture-array` swapchain image: two layers of
    /// `size` pixels, both eyes drawn at once through multiview.
    TextureArray(&'a WebGlTexture, (u32, u32)),
}

/// A stereo frame's layer: a framebuffer whose eyes lie within the layer's
/// viewport, or a 2-layer array of eye size.
#[derive(Clone, Copy)]
enum Layer<'a> {
    Framebuffer(&'a WebGlFramebuffer, [i32; 4]),
    Array(&'a WebGlTexture, (u32, u32)),
}

impl<'a> From<XrTarget<'a>> for Layer<'a> {
    fn from(target: XrTarget<'a>) -> Self {
        match target {
            XrTarget::Framebuffer(framebuffer, (w, h)) => Self::Framebuffer(
                framebuffer,
                [
                    0,
                    0,
                    w.min(i32::MAX as u32) as i32,
                    h.min(i32::MAX as u32) as i32,
                ],
            ),
            XrTarget::TextureArray(texture, size) => Self::Array(texture, size),
        }
    }
}

impl Layer<'_> {
    /// The pixels a pass covers: the whole framebuffer layer, or one eye.
    fn size(self) -> (u32, u32) {
        match self {
            Self::Framebuffer(_, [_, _, w, h]) => (w.max(0) as u32, h.max(0) as u32),
            Self::Array(_, size) => size,
        }
    }
}

/// What is composited over a WebXR frame's eyes: the UI on its quad and the
/// controller ray.
struct XrOverlay<'a> {
    screen: Option<xr::XrScreen<'a>>,
    quad: &'a xr::TheatreQuad,
    views: &'a [xr::XrEyeView],
    ray: Option<xr::ControllerRay>,
}

/// What [`Renderer::render_stereo_world`]'s world part left bound.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StereoDrawn {
    /// Nothing was drawn.
    Nothing,
    /// The layer holds the eyes.
    Layer,
    /// The array layer holds the eyes and stays bound with its transient
    /// depth, discarded after the overlay.
    KeepingDepth,
}

/// `px` scaled by the XR oversample `scale`, at least 1 and at most `max`
/// (0 stays 0).
fn scaled_dim(px: u32, scale: f32, max: u32) -> u32 {
    if px == 0 {
        0
    } else {
        ((px as f32 * scale).round() as u32).max(1).min(max)
    }
}

/// A texture the renderer can draw: cheap to clone (a handle).
#[derive(Clone, Debug)]
pub struct Texture {
    texture: gl::Texture,
    /// Holds Y'CbCr, converted when drawn (a [`VideoTexture`]); drawn with
    /// the movie sampler.
    ycbcr: bool,
}

impl Texture {
    /// Allocated size in texels; texture regions are relative to it.
    pub fn size(&self) -> (u32, u32) {
        self.texture.size()
    }

    /// The underlying texture (every face and mip level).
    pub fn gl(&self) -> &gl::Texture {
        &self.texture
    }

    /// Its mip levels.
    pub fn mip_levels(&self) -> u32 {
        self.texture.levels()
    }

    /// Its layers: 6 for a cube map, `N` for a 2D array texture, else 1.
    pub fn layers(&self) -> u32 {
        self.texture.layers()
    }

    /// Its format, by name: `bc1`, `bc2`, `bc3`, `etc2-rgb8`,
    /// `etc2-rgb8a1`, `etc2-rgba8`, `rgba8`, `bgra8` or `other` (the same
    /// names by either backend, for tests).
    pub fn format_name(&self) -> &'static str {
        match self.texture.format() {
            TexFormat::Bc1 => "bc1",
            TexFormat::Bc2 => "bc2",
            TexFormat::Bc3 => "bc3",
            TexFormat::Etc2Rgb8 => "etc2-rgb8",
            TexFormat::Etc2Rgb8A1 => "etc2-rgb8a1",
            TexFormat::Etc2Rgba8 => "etc2-rgba8",
            TexFormat::Rgba8 => "rgba8",
            _ => "other",
        }
    }

    /// Whether `other` is the same texture drawn the same way.
    fn same(&self, other: &Texture) -> bool {
        self.texture.same(&other.texture) && self.ycbcr == other.ycbcr
    }
}

/// A colour texture with its framebuffer: what a pass draws into.
#[derive(Clone)]
pub(crate) struct Target {
    pub(crate) texture: Texture,
    pub(crate) framebuffer: Framebuffer,
}

impl Target {
    /// A colour target of `size`, RGBA8, one mip level, counted as the video mode's.
    pub(crate) fn new(gl: &Gl, size: (u32, u32)) -> Self {
        Self::with_levels(gl, size, 1)
    }

    /// A colour target of `size` with `levels` mip levels (framebuffer attached
    /// to level 0), RGBA8, counted as the video mode's.
    pub(crate) fn with_levels(gl: &Gl, size: (u32, u32), levels: u32) -> Self {
        let (w, h) = (size.0.max(1), size.1.max(1));
        let max_levels = w.max(h).ilog2() + 1;
        let levels = levels.clamp(1, max_levels);
        let texture = gl.owning(Owner::Targets, || {
            gl.texture(TexFormat::Rgba8, w, h, levels, false)
        });
        let framebuffer = gl.framebuffer(Some(&texture), None);
        Target {
            texture: Texture {
                texture,
                ycbcr: false,
            },
            framebuffer,
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        self.texture.size()
    }
}

/// The texture units programs read on, fixed across programs so that what
/// stays bound from one program to the next (the world's records and a
/// surface's maps) is not bound again.
pub(crate) mod units {
    /// The world's per-draw records (its vertex programs).
    pub const RECORDS: u32 = 0;
    /// A surface's second texture (light map), hemi map and environment.
    pub const SECOND: u32 = 1;
    pub const HEMI: u32 = 2;
    pub const ENV: u32 = 3;
    /// A surface's base and detail textures.
    pub const BASE: u32 = 4;
    pub const DETAIL: u32 = 5;
    /// The light passes' projected pattern and falloff.
    pub const LIGHT_MAP: u32 = 6;
    pub const LIGHT_ATT: u32 = 7;
    /// The projected light texture (object-projected-light.md).
    pub const PROJECTOR: u32 = 8;
    /// The objects' render matrices (its vertex programs).
    pub const BONES: u32 = 9;
    /// Every other program's textures, from here in binding order.
    pub const OTHER: u32 = 10;
}

/// The uniform buffer binding points, one per program family.
pub(crate) mod points {
    pub const WORLD: u32 = 0;
    pub const LIGHT: u32 = 1;
    pub const PARTICLES: u32 = 2;
    pub const SKY: u32 = 3;
    pub const DETAILS: u32 = 4;
    pub const POST: u32 = 5;
    pub const RAMP: u32 = 6;
    pub const BILLBOARDS: u32 = 7;
    pub const OVERLAY: u32 = 8;
    pub const XR: u32 = 9;
}

/// Links `module`'s entry points `vs` and `fs`, its textures on units from
/// `units::OTHER` in the order of `bindings` (WGSL (group, binding)) and its
/// uniform buffer on `point`.
pub(crate) fn link(
    gl: &Gl,
    module: &str,
    vs: &str,
    fs: &str,
    bindings: &[(u32, u32)],
    point: u32,
) -> gl::Program {
    link_with(
        gl,
        module,
        vs,
        fs,
        |b| units::OTHER + bindings.iter().position(|&x| x == b).unwrap_or(0) as u32,
        |_| point,
    )
}

/// Links `module`'s `vs` and `fs` with `unit` and `point` as
/// [`Gl::program`] takes them. A program that doesn't link is a bug in the
/// build's translation, fatal.
pub(crate) fn link_with(
    gl: &Gl,
    module: &str,
    vs: &str,
    fs: &str,
    unit: impl Fn((u32, u32)) -> u32,
    point: impl Fn((u32, u32)) -> u32,
) -> gl::Program {
    let stage = |entry: &str| {
        glsl::stage(module, entry).unwrap_or_else(|| panic!("no program {module} {entry}"))
    };
    gl.program(stage(vs), stage(fs), unit, point)
        .unwrap_or_else(|e| panic!("program {module} {vs} {fs}: {e}"))
}

/// The UI's vertex layout: position, texture coordinates, colour.
const UI_LAYOUT: VertexLayout = VertexLayout {
    stride: VERTEX_BYTES as u32,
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
            format: VertexFormat::Unorm8x4,
            offset: 16,
        },
    ],
};

/// The UI's states: straight (non-premultiplied) alpha, also the movie
/// shader's blending (startup.md 6.6).
const UI_RASTER: RasterState = RasterState {
    blend: Some(Blend::ALPHA),
    ..RasterState::OPAQUE
};

/// Bilinear within a level, nearest level; edges clamped.
pub(crate) const LINEAR_CLAMPED: SamplerDesc = SamplerDesc {
    mag: Filter::Linear,
    min: Filter::Linear,
    mip: Filter::Nearest,
    wrap: [Wrap::Clamp; 3],
    anisotropy: 1,
    top_level: false,
};

/// Textures read with `textureLoad` (no filtering).
pub(crate) const NEAREST: SamplerDesc = SamplerDesc {
    mag: Filter::Nearest,
    min: Filter::Nearest,
    mip: Filter::Nearest,
    wrap: [Wrap::Clamp; 3],
    anisotropy: 1,
    top_level: false,
};

/// The UI's vertices: a buffer for `quads` quads, with its vertex array.
struct UiVertices {
    buffer: Buffer,
    array: VertexArray,
}

impl UiVertices {
    fn new(gl: &Gl, quads: u64) -> Self {
        gl.owning(Owner::Renderer, || {
            let buffer = gl.buffer(
                BufferKind::Dynamic,
                quads * VERTICES_PER_QUAD as u64 * VERTEX_BYTES,
            );
            let array = gl.vertex_array(&[(&buffer, 0, &UI_LAYOUT)], None);
            Self { buffer, array }
        })
    }
}

pub struct Renderer {
    gl: Rc<Gl>,
    ui: gl::Program,
    /// For Y'CbCr video textures.
    movie: gl::Program,
    /// Unflipped UI and movie programs, for the canvas's bottom-up default
    /// framebuffer.
    ui_canvas: gl::Program,
    movie_canvas: gl::Program,
    sampler: gl::Sampler,
    /// For video textures.
    movie_sampler: gl::Sampler,
    vertices: UiVertices,
    /// A vertex array without attributes, for programs that make their
    /// vertices from their index.
    empty: VertexArray,
    video: video::Converter,
    /// The world's programs (made with the renderer, again when the trees'
    /// blending changes).
    world_programs: Option<world::WorldPrograms>,
    /// The light passes' attenuation textures, once given.
    light_textures: Option<world::LightTextures>,
    /// The draws the last frame's light passes drew.
    light_draws: usize,
    /// The world pass's depth buffer, sized to the latest target.
    depth: Option<gl::Texture>,
    /// The latest target drawn straight into with that depth buffer.
    world_framebuffer: Option<Framebuffer>,
    /// The frame drawn at the game's size before the canvas or a layer gets
    /// it: when scaled, lifted, ramped, or a world drawn straight (the
    /// canvas has no depth buffer).
    offscreen: Option<Target>,
    /// [`Renderer::take_picture`].
    picture: Option<(u32, u32, Vec<u8>)>,
    /// Dedicated `1600 × 1200` targets for [`Renderer::render_xr`]'s world-space
    /// UI plane (`xr_screen` carries a full mip chain for trilinear sampling;
    /// `xr_offscreen` carries level 0 when a gamma ramp is active; kept separate
    /// from `offscreen` so per-eye stereo world targets never thrash sizes).
    xr_screen: Option<Target>,
    xr_offscreen: Option<Target>,
    /// Cached unattached framebuffer, 2-layer transient depth array, and
    /// 2-layer ramped intermediate array for `XRProjectionLayer` multiview.
    xr_multiview_fb: Option<Framebuffer>,
    xr_depth_array: Option<gl::Texture>,
    xr_offscreen_array: Option<(gl::Texture, Framebuffer)>,
    /// Textures made ahead of their first use, by source path
    /// ([`Renderer::add_prepared`]).
    prepared: RefCell<HashMap<String, Texture>>,
    /// Textures kept while the game type stays, by source path
    /// ([`Renderer::keep_texture`]): the prefetched models'.
    kept: RefCell<HashMap<String, Texture>>,
    /// Geometry kept while the game type stays ([`Renderer::keep_geometry`]):
    /// the prefetched models'.
    kept_geometry: RefCell<KeptGeometry>,
    /// A level's own models' geometry, kept as it loads until its world is
    /// made ([`world::LEVEL_CHUNK`]).
    level_geometry: RefCell<KeptGeometry>,
    /// Bytes of texture data written so far.
    texture_bytes: Cell<u64>,
    /// Bytes of world geometry written so far.
    geometry_bytes: Cell<u64>,
    /// The particles' programs and buffers (frame-presentation.md 3.1).
    particles: particles::ParticlePrograms,
    /// The off-screen target and the presentation quad
    /// (frame-presentation.md).
    post: present::PostProcess,
    /// Detail objects' programs and the level's models (detail-objects.md).
    details: details::DetailPrograms,
    /// The billboard groups' programs and the level's billboards
    /// (static-shading.md 8.4).
    billboards: billboards::BillboardPrograms,
    /// The display's gamma ramp (display-gamma.md).
    ramp: ramp::RampPass,
    /// Full-canvas 2D overlay pass (`overlay.wgsl`, `#1327`).
    overlay: overlay::OverlayPass,
    /// The WebXR theatre quad and 3D controller ray (vr.md).
    xr: xr::XrPass,
    /// Cached translucent HUD contents currently stored in `xr_screen`, with
    /// its precomputed tight [`xr::UvRect`]s (`None` when unset or overwritten
    /// by `draw_xr_opaque_ui`).
    xr_hud_cache: Option<XrHudCache>,
    /// Stereo XR world oversample factor (`[1.0, 2.0]`, default `1.0`).
    xr_oversample: f32,
    /// Whether single-pass stereo multiview is enabled when `gl.multiview()` is available.
    multiview_enabled: bool,
    /// Whether this renderer turned GPU pass timing on in `gl`.
    gpu_timing: bool,
    /// [`Renderer::set_unblended_trees`].
    unblended_trees: bool,
    /// [`Renderer::set_texture_path`].
    texture_path: TexturePath,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct XrHudQuadKey {
    texture_id: u32,
    texture_gen: u64,
    ycbcr: bool,
    rect: [u32; 4],
    source: [u32; 4],
    color: [u8; 4],
    corners: Option<[[u32; 2]; 4]>,
    corner_colors: Option<[[u8; 4]; 4]>,
}

impl XrHudQuadKey {
    fn from_quad(q: &Quad) -> Self {
        let rect_bits = |r: Rect| {
            [
                r.x.to_bits(),
                r.y.to_bits(),
                r.width.to_bits(),
                r.height.to_bits(),
            ]
        };
        Self {
            texture_id: q.texture.texture.id(),
            texture_gen: q.texture.texture.generation(),
            ycbcr: q.texture.ycbcr,
            rect: rect_bits(q.rect),
            source: rect_bits(q.source),
            color: q.color,
            corners: q
                .corners
                .map(|pts| pts.map(|p| [p[0].to_bits(), p[1].to_bits()])),
            corner_colors: q.corner_colors,
        }
    }
}

struct XrHudCache {
    quads: Vec<XrHudQuadKey>,
    ramp: Option<[u16; 256]>,
    uv_rects: Vec<xr::UvRect>,
}

/// The geometry a renderer keeps across worlds ([`Renderer::keep_geometry`]).
#[derive(Default)]
struct KeptGeometry {
    set: Option<u64>,
    chunks: Vec<Option<KeptChunk>>,
}

/// A chunk of kept geometry: its model vertices and their 16-bit indices.
#[derive(Clone)]
pub(crate) struct KeptChunk {
    pub(crate) vertices: Buffer,
    pub(crate) indices: Buffer,
    pub(crate) vertex_count: u32,
    pub(crate) index_count: u32,
}

/// The first-person projection of `frame` for a target of `size`, as the
/// world's projections are adjusted (`flipped`: for a bottom-up external
/// framebuffer), for a single view of a frame that is not stereo.
// TODO(#1861): the first-person models in stereo views.
fn first_person_projection(
    frame: &WorldFrame,
    views: usize,
    size: (u32, u32),
    flipped: bool,
) -> Option<world::Mat4> {
    let f = frame.first_person.as_ref()?;
    if views != 1 || frame.stereo.is_some() {
        return None;
    }
    Some(if flipped {
        world::d3d9_pixel_centres_flipped_y(&f.projection, size)
    } else {
        world::d3d9_pixel_centres(&f.projection, size)
    })
}

impl Renderer {
    /// A renderer drawing through `gl`.
    pub fn new(gl: Rc<Gl>) -> Self {
        let g = &*gl;
        let ui = link(g, "ui", "vs", "fs", &[(0, 0)], 0);
        let movie = link(g, "ui", "vs", "fs_movie", &[(0, 0)], 0);
        // Video textures: wrap addressing, linear filtering (startup.md
        // 6.6). Anisotropic filtering, which the original enables, is left
        // off (our choice): these quads are scaled nearly evenly, where it
        // makes no visible difference.
        let movie_sampler = g.sampler(SamplerDesc {
            wrap: [Wrap::Repeat, Wrap::Repeat, Wrap::Clamp],
            ..LINEAR_CLAMPED
        });
        let extensions = g.extensions();
        let texture_path = if extensions.bc {
            TexturePath::Bc
        } else if extensions.etc2 {
            TexturePath::Etc2
        } else {
            TexturePath::Rgba8
        };
        // What the renderer makes for itself is kept across games.
        let mut renderer = g.owning(Owner::Renderer, || Self {
            ui,
            movie,
            ui_canvas: link(g, "ui", "vs_canvas", "fs", &[(0, 0)], 0),
            movie_canvas: link(g, "ui", "vs_canvas", "fs_movie", &[(0, 0)], 0),
            sampler: g.sampler(LINEAR_CLAMPED),
            movie_sampler,
            vertices: UiVertices::new(g, 64),
            empty: g.vertex_array(&[], None),
            video: video::Converter::new(g),
            world_programs: None,
            light_textures: None,
            light_draws: 0,
            depth: None,
            world_framebuffer: None,
            offscreen: None,
            picture: None,
            xr_screen: None,
            xr_offscreen: None,
            xr_multiview_fb: None,
            xr_depth_array: None,
            xr_offscreen_array: None,
            prepared: Default::default(),
            kept: Default::default(),
            kept_geometry: Default::default(),
            level_geometry: Default::default(),
            texture_bytes: Default::default(),
            geometry_bytes: Default::default(),
            // Made with the renderer, before any level: what lives across
            // levels is allocated below their data.
            particles: particles::ParticlePrograms::new(g),
            post: present::PostProcess::new(g),
            details: details::DetailPrograms::new(g),
            billboards: billboards::BillboardPrograms::new(g),
            ramp: ramp::RampPass::new(g),
            overlay: overlay::OverlayPass::new(g),
            xr: xr::XrPass::new(g),
            xr_hud_cache: None,
            xr_oversample: 1.0,
            multiview_enabled: g.multiview().is_some(),
            gpu_timing: false,
            unblended_trees: false,
            texture_path,
            gl: gl.clone(),
        });
        renderer.make_world_programs();
        renderer
    }

    /// The GL layer it draws through.
    pub fn gl(&self) -> &Gl {
        &self.gl
    }

    /// The WebGL calls made since the last call, by kind.
    pub fn take_gl_counts(&self) -> gl::Counts {
        self.gl.take_counts()
    }

    /// The largest texture side the context takes.
    pub fn max_texture_size(&self) -> u32 {
        self.gl.max_texture_size()
    }

    /// Sets the stereo XR world oversample factor (`[1.0, 2.0]`; values `< 1.0`
    /// or non-finite clamp/fall back to `1.0`) for [`Renderer::render_xr`]
    /// and [`Renderer::render_xr`] (`docs/architecture/vr.md`).
    pub fn set_xr_oversample(&mut self, scale: f32) {
        self.xr_oversample = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
    }

    /// Stereo XR world oversample factor (`[1.0, 2.0]`).
    pub fn xr_oversample(&self) -> f32 {
        self.xr_oversample
    }

    /// Whether the WebGL 2 context exposes `OVR_multiview2` or `OCULUS_multiview`.
    pub fn supports_multiview(&self) -> bool {
        self.gl.multiview().is_some()
    }

    /// Active multiview mode when enabled (`None` when unsupported or disabled).
    pub fn multiview_mode(&self) -> Option<gl::MultiviewMode> {
        self.multiview_enabled
            .then(|| self.gl.multiview())
            .flatten()
    }

    /// Enables or disables single-pass multiview when supported (for A/B testing).
    pub fn set_multiview_enabled(&mut self, on: bool) {
        self.multiview_enabled = on && self.gl.multiview().is_some();
    }

    /// A fence after everything drawn so far.
    pub fn fence(&self) -> gl::Fence {
        self.gl.fence()
    }

    /// Resolves once the GPU has finished everything issued so far
    /// (`fenceSync`, without `readPixels`).
    pub fn sync_gpu(&self) -> impl Future<Output = ()> + use<> {
        self.gl.sync_gpu()
    }

    /// Resizes the context's canvas (`HtmlCanvasElement` or
    /// `OffscreenCanvas`), returning its previous `(width, height)`.
    pub fn set_canvas_size(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        self.gl.set_canvas_size(width, height)
    }

    /// The particle sprites and vertex bytes the last frame uploaded.
    pub fn last_particle_upload(&self) -> (usize, u64) {
        self.particles.last_upload()
    }

    /// Grows the particles' vertex buffer to hold `particles` sprites at
    /// once, so that no buffer is made while a level runs.
    pub fn reserve_particles(&mut self, particles: usize) {
        self.particles.reserve(&self.gl, particles);
    }

    /// The particles' vertex buffer's size in bytes.
    pub fn particle_buffer_size(&self) -> u64 {
        self.particles.buffer_size()
    }

    /// Keeps `texture`, made from the file at `path`, for
    /// [`Renderer::take_prepared`].
    pub fn add_prepared(&self, path: &str, texture: Texture) {
        self.prepared.borrow_mut().insert(path.to_owned(), texture);
    }

    /// Keeps `texture`, made from the file at `path`, for every level
    /// that draws it while the renderer lives ([`Renderer::kept_texture`]).
    pub fn keep_texture(&self, path: &str, texture: Texture) {
        self.kept.borrow_mut().insert(path.to_owned(), texture);
    }

    /// The texture kept for `path`, if any (it stays kept).
    pub fn kept_texture(&self, path: &str) -> Option<Texture> {
        self.kept.borrow().get(path).cloned()
    }

    /// How many textures are kept.
    pub fn kept_count(&self) -> usize {
        self.kept.borrow().len()
    }

    /// Keeps chunk `chunk` of geometry set `set` while the renderer lives,
    /// as the `prefetched` owner's, for worlds whose object draws name it
    /// ([`WorldDraw::kept`]): `vertices` model vertices
    /// ([`world::MODEL_VERTEX_BYTES`] each), `indices` 16-bit (little
    /// endian), each counted from the chunk's first vertex. Another set's
    /// chunks go first: one set is kept at a time. A chunk numbered with
    /// [`world::LEVEL_CHUNK`] is a level's own, the `level` owner's, kept
    /// beside them until a world is made ([`Renderer::begin_geometry`]).
    pub fn keep_geometry(&self, set: u64, chunk: u32, vertices: &[u8], indices: &[u8]) {
        let level = chunk & world::LEVEL_CHUNK != 0;
        let (slot, owner) = if level {
            (&self.level_geometry, Owner::Level)
        } else {
            (&self.kept_geometry, Owner::Prefetched)
        };
        let mut kept = slot.borrow_mut();
        if kept.set != Some(set) {
            *kept = KeptGeometry {
                set: Some(set),
                chunks: Vec::new(),
            };
        }
        let gl = &self.gl;
        let chunk_buffers = gl.owning(owner, || KeptChunk {
            vertices: gl.buffer_with(BufferKind::Vertex, vertices),
            indices: gl.buffer_with(BufferKind::Index, indices),
            vertex_count: (vertices.len() / world::MODEL_VERTEX_BYTES) as u32,
            index_count: (indices.len() / 2) as u32,
        });
        let bytes = (vertices.len() + indices.len()) as u64;
        self.geometry_bytes.set(self.geometry_bytes.get() + bytes);
        // Handed to the GPU at once, as a world's pieces are.
        crate::stats::submit();
        gl.flush();
        let at = (chunk & !world::LEVEL_CHUNK) as usize;
        if kept.chunks.len() <= at {
            kept.chunks.resize(at + 1, None);
        }
        kept.chunks[at] = Some(chunk_buffers);
    }

    /// The geometry set kept ([`Renderer::keep_geometry`]), if any.
    pub fn kept_geometry_set(&self) -> Option<u64> {
        self.kept_geometry.borrow().set
    }

    /// How many chunks of geometry are kept, and their bytes.
    pub fn kept_geometry(&self) -> (usize, u64) {
        let kept = self.kept_geometry.borrow();
        let chunks = kept.chunks.iter().flatten();
        let bytes = chunks
            .clone()
            .map(|c| c.vertices.size() + c.indices.size())
            .sum();
        (chunks.count(), bytes)
    }

    /// The set of a level's own geometry kept ([`world::LEVEL_CHUNK`]),
    /// if any.
    pub fn level_geometry_set(&self) -> Option<u64> {
        self.level_geometry.borrow().set
    }

    /// Releases a level's own geometry kept, for a level abandoned before
    /// its world is made.
    pub fn release_level_geometry(&self) {
        *self.level_geometry.borrow_mut() = KeptGeometry::default();
    }

    /// Kept chunk `chunk`, if any.
    pub(crate) fn kept_chunk(&self, chunk: u32) -> Option<KeptChunk> {
        let slot = if chunk & world::LEVEL_CHUNK != 0 {
            &self.level_geometry
        } else {
            &self.kept_geometry
        };
        let at = (chunk & !world::LEVEL_CHUNK) as usize;
        slot.borrow().chunks.get(at).cloned().flatten()
    }

    /// The buffers, textures and vertex arrays its context holds now
    /// (every renderer on the context, the prepared textures included).
    pub fn gpu_live(&self) -> crate::gl::Live {
        self.gl.live()
    }

    /// Those of [`Renderer::gpu_live`] the renderer keeps across games
    /// (every [`Owner`]'s but the level's).
    pub fn gpu_kept(&self) -> crate::gl::Live {
        self.gl.kept()
    }

    /// Those of [`Renderer::gpu_live`] made for `owner`.
    pub fn gpu_live_of(&self, owner: Owner) -> crate::gl::Live {
        self.gl.live_of(owner)
    }

    /// Runs `f`, counting the textures it makes as `owner`'s (else they
    /// are the level's): the presenter's menu images, for one.
    pub fn owning<R>(&self, owner: Owner, f: impl FnOnce() -> R) -> R {
        self.gl.owning(owner, f)
    }

    /// Bytes of texture data written since the renderer was made (WebGL
    /// copies each write at the call: none is held).
    pub fn texture_bytes_written(&self) -> u64 {
        self.texture_bytes.get()
    }

    /// Bytes of the worlds' geometry written since the renderer was made,
    /// for the diagnostic log (#443).
    pub fn geometry_bytes_written(&self) -> u64 {
        self.geometry_bytes.get()
    }

    /// The texture prepared for `path`, if any (it is then forgotten).
    pub fn take_prepared(&self, path: &str) -> Option<Texture> {
        self.prepared.borrow_mut().remove(path)
    }

    /// Hands the uploads written so far to the GPU: WebGL copies them at
    /// each call, so nothing waits in the wasm heap (WebGL 2
    /// specification).
    pub fn flush_uploads(&self) {
        stats::submit();
        self.gl.flush();
    }

    /// How many prepared textures are held.
    pub fn prepared_count(&self) -> usize {
        self.prepared.borrow().len()
    }

    /// Forgets every prepared texture.
    pub fn clear_prepared(&self) {
        self.prepared.borrow_mut().clear();
    }

    /// An RGBA texture (8 bits per channel, rows top to bottom), one level.
    pub fn create_rgba_texture(&self, width: u32, height: u32, rgba: &[u8]) -> Texture {
        let texture = self.gl.texture(TexFormat::Rgba8, width, height, 1, false);
        self.gl
            .write_pixels(&texture, 0, 0, 0, 0, width, height, rgba);
        Texture {
            texture,
            ycbcr: false,
        }
    }

    /// A colour target of `size`, RGBA8.
    fn make_target(&self, size: (u32, u32)) -> Target {
        Target::new(&self.gl, size)
    }

    /// The frame drawn into before it is scaled or shown through the ramp,
    /// `size` pixels.
    fn offscreen_frame(&mut self, size: (u32, u32)) -> Target {
        if self.offscreen.as_ref().is_none_or(|t| t.size() != size) {
            self.offscreen = None;
            self.offscreen = Some(self.make_target(size));
        }
        self.offscreen.clone().expect("offscreen frame")
    }

    fn xr_ui_target_size(&self) -> (u32, u32) {
        let max = self.gl.max_texture_size();
        (
            xr::XR_UI_TARGET_WIDTH.clamp(1, max),
            xr::XR_UI_TARGET_HEIGHT.clamp(1, max),
        )
    }

    fn xr_screen_target(&mut self) -> Target {
        let size = self.xr_ui_target_size();
        let levels = size.0.max(size.1).ilog2() + 1;
        if self
            .xr_screen
            .as_ref()
            .is_none_or(|t| t.size() != size || t.texture.mip_levels() != levels)
        {
            self.xr_screen = None;
            self.xr_hud_cache = None;
            self.xr_screen = Some(Target::with_levels(&self.gl, size, levels));
        }
        self.xr_screen.clone().expect("xr screen")
    }

    fn xr_offscreen_target(&mut self) -> Target {
        let size = self.xr_ui_target_size();
        if self.xr_offscreen.as_ref().is_none_or(|t| t.size() != size) {
            self.xr_offscreen = None;
            self.xr_offscreen = Some(self.make_target(size));
        }
        self.xr_offscreen.clone().expect("xr offscreen")
    }

    /// The WebXR UI quad target's `(size, mip_levels)`, once allocated (tests).
    pub fn xr_ui_target(&self) -> Option<((u32, u32), u32)> {
        self.xr_screen
            .as_ref()
            .map(|t| (t.size(), t.texture.mip_levels()))
    }

    fn ensure_xr_multiview_fb(&mut self) -> Framebuffer {
        if self.xr_multiview_fb.is_none() {
            let fb = self
                .gl
                .owning(Owner::Renderer, || self.gl.external_framebuffer());
            self.xr_multiview_fb = Some(fb);
        }
        self.xr_multiview_fb.clone().expect("xr multiview fb")
    }

    fn xr_depth_array(&mut self, size: (u32, u32)) -> gl::Texture {
        let size = (size.0.max(1), size.1.max(1));
        if self
            .xr_depth_array
            .as_ref()
            .is_none_or(|d| d.size() != size)
        {
            self.xr_depth_array = None;
            let tex = self.gl.owning(Owner::Targets, || {
                self.gl
                    .texture_array(TexFormat::Depth24, size.0, size.1, 1, 2)
            });
            self.xr_depth_array = Some(tex);
        }
        self.xr_depth_array.clone().expect("xr depth array")
    }

    fn xr_offscreen_array(&mut self, size: (u32, u32)) -> (gl::Texture, Framebuffer) {
        let size = (size.0.max(1), size.1.max(1));
        if self
            .xr_offscreen_array
            .as_ref()
            .is_none_or(|(t, _)| t.size() != size)
        {
            self.xr_offscreen_array = None;
            let tex = self.gl.owning(Owner::Targets, || {
                self.gl
                    .texture_array(TexFormat::Rgba8, size.0, size.1, 1, 2)
            });
            let fb = self.gl.framebuffer_multiview(Some(&tex), None);
            self.xr_offscreen_array = Some((tex, fb));
        }
        self.xr_offscreen_array.clone().expect("xr offscreen array")
    }

    /// Draws `list` into `destination` (cleared to `clear` first, or to
    /// the world's clear colour when it has a world); through the list's
    /// gamma ramp, if any: [`Renderer::render_scaled_with_overlay`] at the
    /// destination's own size, its last pass straight into the destination
    /// (no `blitFramebuffer`).
    pub fn render(&mut self, destination: &Destination, list: &DrawList, clear: Color) {
        self.render_scaled_with_overlay(destination, list, clear, destination.size(), None);
    }

    /// The warm-up's frame ([`Destination::Hidden`]) of `size`: drawn as
    /// shown, into the presentation's targets and a 1 × 1 scratch target
    /// rather than a frame of the canvas's size.
    fn render_hidden_frame(&mut self, list: &DrawList, clear: Color, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        if list.ramp.is_none()
            && let Some(frame) = &list.world
        {
            let p = frame.presentation;
            self.post.prepare(&self.gl, size, p.supersample, p.resets);
            if let Some(e) = frame.effects {
                self.post.effects = e;
            }
            if self.post.use_target(p.supersample)
                && let Some(t) = self.post.targets.clone()
            {
                self.offscreen = None;
                self.world_framebuffer = None;
                self.depth = None;
                self.post.used = true;
                let batches = self.upload_vertices(list);
                let cam = frame.camera_view();
                let distortion = tracing::info_span!("render.world").in_scope(|| {
                    self.encode_frame(&t.scene, t.size, frame, &cam, Some(&t.distortion))
                });
                let scratch = self.make_target((1, 1));
                let gl = self.gl.clone();
                let (ui, movie) = (&self.ui, &self.movie);
                let samplers = [&self.sampler, &self.movie_sampler];
                let vertices = &self.vertices.array;
                tracing::info_span!("render.post").in_scope(|| {
                    self.post
                        .draw(&gl, &self.empty, &scratch, &p, distortion, || {
                            draw_quads(&gl, vertices, [ui, movie], samplers, &list.quads, &batches)
                        });
                });
                self.post.distorted = distortion.pass;
                stats::submit();
                return;
            }
        }
        let frame = self.offscreen_frame(size);
        self.draw(&frame, list, clear);
        if let Some(table) = &list.ramp {
            let scratch = self.make_target((1, 1));
            self.ramp.draw(
                &self.gl,
                &self.empty,
                &frame,
                &scratch,
                [0.0, 0.0, 1.0, 1.0],
                table,
            );
            stats::submit();
        }
    }

    /// Renders one WebXR frame into `target` (`docs/architecture/vr.md`
    /// §Stereo rendering):
    ///
    /// - When `list.world` is `Some` with stereo eyes, draws the 3D world into
    ///   both eyes ([`Renderer::render_stereo_world`]) and, when
    ///   `!list.quads.is_empty()` or `ray.is_some()`, composites the
    ///   mipmapped `1600 × 1200` UI target (cleared to transparent
    ///   `[0, 0, 0, 0]`, trilinearly filtered, and blended with premultiplied
    ///   alpha) onto `quad` (plus `ray` when present) in both eyes.
    /// - Otherwise clears the layer to solid black and draws `list`
    ///   (`1600 × 1200` mipmapped, cleared to `clear`) onto `quad` (plus `ray`
    ///   when present) in both eyes; a flat world in an
    ///   [`XrTarget::Framebuffer`] is drawn across the whole layer first.
    ///
    /// The multiview programs are linked on the first frame with multiview.
    pub fn render_xr(
        &mut self,
        target: XrTarget<'_>,
        list: &DrawList,
        clear: Color,
        quad: &xr::TheatreQuad,
        views: &[xr::XrEyeView],
        ray: Option<xr::ControllerRay>,
    ) {
        let layer = Layer::from(target);
        if let Layer::Array(_, size) = layer
            && (size.0 == 0 || size.1 == 0 || self.multiview_mode().is_none())
        {
            return;
        }
        if self.multiview_mode().is_some() {
            self.link_multiview();
        }
        let overlay = |screen| XrOverlay {
            screen,
            quad,
            views,
            ray,
        };
        if list.world.is_none() {
            self.particles.clear_last_upload();
        }
        match (&list.world, layer) {
            (Some(frame), _) if frame.stereo.is_some() => {
                let eyes = frame.stereo.expect("stereo");
                let hud = (!list.quads.is_empty())
                    .then(|| self.draw_xr_translucent_ui(&list.quads, list.ramp.as_ref()))
                    .flatten();
                let screen = hud
                    .as_ref()
                    .map(|(t, rects)| xr::XrScreen::Translucent(&t.texture.texture, rects));
                let overlay = (hud.is_some() || ray.is_some()).then(|| overlay(screen));
                self.render_stereo_world(layer, frame, &eyes, list.ramp.as_ref(), overlay);
            }
            (Some(frame), Layer::Framebuffer(framebuffer, viewport)) => {
                self.render(
                    &Destination::Framebuffer(framebuffer, viewport),
                    &DrawList {
                        world: Some(frame.clone()),
                        ramp: list.ramp,
                        ..Default::default()
                    },
                    clear,
                );
                let hud = (!list.quads.is_empty())
                    .then(|| self.draw_xr_translucent_ui(&list.quads, list.ramp.as_ref()))
                    .flatten();
                if hud.is_some() || ray.is_some() {
                    let screen = hud
                        .as_ref()
                        .map(|(t, rects)| xr::XrScreen::Translucent(&t.texture.texture, rects));
                    self.bind_layer_pass(layer);
                    self.draw_xr_overlay(layer, &overlay(screen));
                }
            }
            _ => {
                let screen = (!list.quads.is_empty()).then(|| self.draw_xr_opaque_ui(list, clear));
                stats::pass();
                self.bind_layer(layer, None);
                self.gl.begin_timed_pass("xr");
                let (w, h) = layer.size();
                self.gl.viewport(0, 0, w.max(1) as i32, h.max(1) as i32);
                self.gl.depth_range(0.0, 1.0);
                self.gl.clear(Some(Color::BLACK.rgba()), None);
                if screen.is_some() || ray.is_some() {
                    let screen = screen
                        .as_ref()
                        .map(|t| xr::XrScreen::Opaque(&t.texture.texture));
                    self.draw_xr_overlay(layer, &overlay(screen));
                }
                if let Layer::Array(..) = layer {
                    stats::submit();
                }
            }
        }
        self.gl.end_timed_frame();
    }

    /// Links every pass's multiview programs, once: flat play never pays
    /// for them.
    fn link_multiview(&mut self) {
        let gl = self.gl.clone();
        gl.owning(Owner::Renderer, || {
            if let Some(p) = &mut self.world_programs {
                p.link_multiview(&gl);
            }
            self.particles.link_multiview(&gl);
            self.post.link_multiview(&gl);
            self.details.link_multiview(&gl);
            self.billboards.link_multiview(&gl);
            self.ramp.link_multiview(&gl);
            self.xr.link_multiview(&gl);
        });
    }

    /// Binds `layer` for drawing (its depth `depth_array` when an array).
    fn bind_layer(&mut self, layer: Layer<'_>, depth_array: Option<&gl::Texture>) {
        match layer {
            Layer::Framebuffer(framebuffer, _) => self.gl.bind_draw_external(framebuffer),
            Layer::Array(texture, _) => {
                let fb = self.ensure_xr_multiview_fb();
                self.gl.bind_external_multiview(&fb, texture, depth_array);
            }
        }
    }

    /// Opens the `xr` pass drawing the overlay into a framebuffer layer
    /// after its eyes were drawn; an array layer stays bound.
    fn bind_layer_pass(&mut self, layer: Layer<'_>) {
        if let Layer::Framebuffer(framebuffer, _) = layer {
            stats::pass();
            self.gl.bind_draw_external(framebuffer);
            self.gl.begin_timed_pass("xr");
            self.gl.depth_range(0.0, 1.0);
        }
    }

    /// Draws `overlay` into the bound `layer`: each eye's viewport of a
    /// framebuffer, or both layers of an array at once.
    fn draw_xr_overlay(&mut self, layer: Layer<'_>, overlay: &XrOverlay<'_>) {
        match layer {
            Layer::Framebuffer(..) => self.xr.draw(
                &self.gl,
                overlay.screen,
                overlay.quad,
                overlay.views,
                overlay.ray,
            ),
            Layer::Array(..) => {
                if let [left, right, ..] = overlay.views {
                    self.xr.draw_multiview(
                        &self.gl,
                        overlay.screen,
                        overlay.quad,
                        &[*left, *right],
                        overlay.ray,
                    );
                }
            }
        }
    }

    fn draw_xr_translucent_ui(
        &mut self,
        quads: &[Quad],
        ramp: Option<&[u16; 256]>,
    ) -> Option<(Target, Vec<xr::UvRect>)> {
        let screen = self.xr_screen_target();
        if let Some(cached) = &self.xr_hud_cache
            && cached.ramp.as_ref() == ramp
            && cached.quads.len() == quads.len()
            && cached
                .quads
                .iter()
                .zip(quads)
                .all(|(k, q)| *k == XrHudQuadKey::from_quad(q))
        {
            return (!cached.uv_rects.is_empty()).then(|| (screen, cached.uv_rects.clone()));
        }
        let uv_rects = xr::hud_uv_rects(quads);
        if uv_rects.is_empty() {
            return None;
        }
        match ramp {
            None => self.draw_quads_only(&screen, quads, Color::TRANSPARENT),
            Some(table) => {
                let raw = self.xr_offscreen_target();
                self.draw_quads_only(&raw, quads, Color::TRANSPARENT);
                let (w, h) = screen.size();
                let rect = [0.0, 0.0, w as f32, h as f32];
                self.ramp
                    .draw_premultiplied(&self.gl, &self.empty, &raw, &screen, rect, table);
                stats::submit();
            }
        }
        self.gl.generate_mipmap(&screen.texture.texture);
        self.xr_hud_cache = Some(XrHudCache {
            quads: quads.iter().map(XrHudQuadKey::from_quad).collect(),
            ramp: ramp.copied(),
            uv_rects: uv_rects.clone(),
        });
        Some((screen, uv_rects))
    }

    fn draw_xr_opaque_ui(&mut self, list: &DrawList, clear: Color) -> Target {
        self.xr_hud_cache = None;
        let screen = self.xr_screen_target();
        // Force `supersample = 1` on `1600 × 1200` XR menu surfaces so
        // `present_menu` draws 1:1 without hitting `$user$rendertarget`'s `2048`
        // width cap (`2048 × 1696 != 1600 × 1200`) and setting `blur = 1.0`.
        let lens = list.lens.map(|mut l| {
            l.presentation.supersample = 1;
            l
        });
        match &list.ramp {
            None => self.draw_with_lens(&screen, list, lens, clear),
            Some(table) => {
                let raw = self.xr_offscreen_target();
                self.draw_with_lens(&raw, list, lens, clear);
                let (w, h) = screen.size();
                let rect = [0.0, 0.0, w as f32, h as f32];
                self.ramp
                    .draw(&self.gl, &self.empty, &raw, &screen, rect, table);
                stats::submit();
            }
        }
        self.gl.generate_mipmap(&screen.texture.texture);
        screen
    }

    fn draw_quads_only(&mut self, target: &Target, quads: &[Quad], clear: Color) {
        let batches = self.upload_quad_vertices(quads);
        Self::begin_pass_named(
            &self.gl,
            "xr_ui",
            &target.framebuffer,
            target.size(),
            Some(clear.rgba()),
            None,
        );
        self.draw_quads(quads, &batches);
        stats::submit();
    }

    /// [`Renderer::render`] into `target`.
    fn draw_ramped(&mut self, target: &Target, list: &DrawList, clear: Color) {
        let size = target.size();
        match &list.ramp {
            None => self.draw(target, list, clear),
            Some(table) => {
                let frame = self.offscreen_frame(size);
                self.draw(&frame, list, clear);
                let rect = [0.0, 0.0, size.0 as f32, size.1 as f32];
                self.ramp
                    .draw(&self.gl, &self.empty, &frame, target, rect, table);
                stats::submit();
            }
        }
    }

    /// Binds `target` for a pass: its whole size, depth range 0 … 1, and
    /// clears its colour to `clear` and its depth to `depth`, each if
    /// given.
    pub(crate) fn begin_pass(
        gl: &Gl,
        framebuffer: &Framebuffer,
        size: (u32, u32),
        clear: Option<[f32; 4]>,
        depth: Option<f32>,
    ) {
        Self::begin_pass_named(gl, "ui", framebuffer, size, clear, depth);
    }

    /// Binds the canvas's default framebuffer for a pass of `size` pixels
    /// and clears its colour to `clear` when given.
    pub(crate) fn begin_canvas_pass(gl: &Gl, size: (u32, u32), clear: Option<[f32; 4]>) {
        Self::begin_canvas_pass_named(gl, "ui", size, clear);
    }

    /// [`Renderer::begin_canvas_pass`], its GPU time counted as `name`'s.
    pub(crate) fn begin_canvas_pass_named(
        gl: &Gl,
        name: &'static str,
        size: (u32, u32),
        clear: Option<[f32; 4]>,
    ) {
        stats::pass();
        gl.bind_draw_framebuffer(None);
        gl.begin_timed_pass(name);
        gl.viewport(0, 0, size.0 as i32, size.1 as i32);
        gl.depth_range(0.0, 1.0);
        if clear.is_some() {
            gl.clear(clear, None);
        }
    }

    /// [`Renderer::begin_pass`], its GPU time counted as `name`'s.
    pub(crate) fn begin_pass_named(
        gl: &Gl,
        name: &'static str,
        framebuffer: &Framebuffer,
        size: (u32, u32),
        clear: Option<[f32; 4]>,
        depth: Option<f32>,
    ) {
        stats::pass();
        gl.bind_draw_framebuffer(Some(framebuffer));
        gl.begin_timed_pass(name);
        gl.viewport(0, 0, size.0 as i32, size.1 as i32);
        gl.depth_range(0.0, 1.0);
        if clear.is_some() || depth.is_some() {
            gl.clear(clear, depth);
        }
    }

    /// Draws `list` into `target` as [`Renderer::render`], without the
    /// ramp; a [`DrawList::picture`] frame is read back from it.
    fn draw(&mut self, target: &Target, list: &DrawList, clear: Color) {
        self.draw_with_lens(target, list, list.lens, clear);
        if list.picture {
            let (w, h) = target.size();
            let rgba = self.gl.read_pixels(&target.framebuffer, w, h);
            self.picture = Some((w, h, rgba));
        }
    }

    /// The last [`DrawList::picture`] frame drawn: its width, height and
    /// RGBA pixels, rows top first, before the ramp.
    pub fn take_picture(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.picture.take()
    }

    fn draw_with_lens(
        &mut self,
        target: &Target,
        list: &DrawList,
        lens: Option<MenuLens>,
        clear: Color,
    ) {
        let mut batches = self.upload_vertices(list);
        if list.world.is_none() {
            self.particles.clear_last_upload();
        }
        let drawn = match (&list.world, lens) {
            (Some(frame), _) => self.present_frame(target, frame, &list.quads, &batches),
            (None, Some(lens)) => self.present_menu(target, lens, &list.quads, &batches, clear),
            (None, None) => false,
        };
        if !drawn {
            if let Some(lens) = lens.filter(|_| list.world.is_none()) {
                // No target: the lens's map is not a picture.
                let n = list.quads.len();
                batches = [0..lens.drawn, lens.drawn + 1..n]
                    .into_iter()
                    .flat_map(|r| clip_batches(&batches, r))
                    .collect();
            }
            // Over the world drawn straight into the target, else cleared.
            let clear = list.world.is_none().then(|| clear.rgba());
            Self::begin_pass(&self.gl, &target.framebuffer, target.size(), clear, None);
            self.draw_quads(&list.quads, &batches);
        }
        stats::submit();
    }

    /// A main-menu frame through the off-screen target with its lens
    /// (title-menu.md 4.6) into the `screen`. The menu asks for the
    /// post-process, so the effects count as active
    /// (frame-presentation.md 2.4): the frame goes through the target
    /// whenever it is built (3.1 step 1), and the distortion pass runs (step
    /// 3) with the lens's map alone (particle-drawing.md 6.2). The colour
    /// values are those in force (2.3). Returns whether it drew (a target
    /// was built).
    fn present_menu(
        &mut self,
        screen: &Target,
        lens: MenuLens,
        quads: &[Quad],
        batches: &[(usize, Range<u32>)],
        clear: Color,
    ) -> bool {
        let p = lens.presentation;
        self.post
            .prepare(&self.gl, screen.size(), p.supersample, p.resets);
        let Some(t) = self.post.targets.clone() else {
            return false;
        };
        let menu = clip_batches(batches, 0..lens.drawn);
        let map = clip_batches(batches, lens.drawn..lens.drawn + 1);
        let over = clip_batches(batches, lens.drawn + 1..quads.len());
        // The menu's background is opaque; the clear only keeps the target
        // defined.
        Self::begin_pass(&self.gl, &t.scene, t.size, Some(clear.rgba()), None);
        self.draw_quads(quads, &menu);
        let neutral = 127.0 / 255.0;
        Self::begin_pass_named(
            &self.gl,
            "distortion",
            &t.distortion,
            t.size,
            Some([neutral; 4]),
            None,
        );
        self.draw_quads(quads, &map);
        let gl = self.gl.clone();
        let (ui, movie) = (&self.ui, &self.movie);
        let samplers = [&self.sampler, &self.movie_sampler];
        let vertices = &self.vertices.array;
        let distortion = Distortion {
            pass: true,
            drawn: true,
            uv_rect: None,
        };
        let drawn = tracing::info_span!("render.post").in_scope(|| {
            self.post
                .draw(&gl, &self.empty, screen, &p, distortion, || {
                    draw_quads(&gl, vertices, [ui, movie], samplers, quads, &over)
                })
        });
        self.post.used = true;
        self.post.distorted = true;
        drawn
    }

    /// Draws `list` at `size` pixels and shows the result in `destination`
    /// scaled to fit with its aspect ratio kept, centred, black around it
    /// (#49). At the destination's own size it draws straight into the
    /// frame.
    pub fn render_scaled(
        &mut self,
        destination: &Destination,
        list: &DrawList,
        clear: Color,
        size: (u32, u32),
    ) {
        self.render_scaled_with_overlay(destination, list, clear, size, None);
    }

    /// As [`Renderer::render_scaled`], additionally shifting the letterboxed
    /// game frame upward by `overlay.console_lift_px` device pixels and
    /// compositing `overlay` straight onto [`Destination::Canvas`]
    /// (`#1327`; [`Destination::Framebuffer`] ignores `overlay`).
    pub fn render_scaled_with_overlay(
        &mut self,
        destination: &Destination,
        list: &DrawList,
        clear: Color,
        size: (u32, u32),
        overlay: Option<&CanvasOverlay>,
    ) {
        if let Destination::Framebuffer(fb, viewport) = *destination {
            if let Some(frame) = &list.world
                && let Some(eyes) = frame.stereo
            {
                self.render_stereo_world(
                    Layer::Framebuffer(fb, viewport),
                    frame,
                    &eyes,
                    list.ramp.as_ref(),
                    None,
                );
                self.gl.end_timed_frame();
                return;
            }
            if viewport[2] <= 0 || viewport[3] <= 0 {
                return;
            }
            let dst_size = destination.size();
            let size = if size.0 == 0 || size.1 == 0 {
                dst_size
            } else {
                size
            };
            let frame = self.offscreen_frame(size);
            self.draw(&frame, list, clear);
            let rect = if size == dst_size {
                [0.0, 0.0, size.0 as f32, size.1 as f32]
            } else {
                volya_engine_formats::ui::Resolution::new(size.0, size.1)
                    .letterbox((dst_size.0 as f32, dst_size.1 as f32))
            };
            self.ramp.draw_external(
                &self.gl,
                &self.empty,
                &frame,
                size,
                Some(fb),
                viewport,
                rect,
                list.ramp.as_ref(),
            );
            stats::submit();
            self.gl.end_timed_frame();
            return;
        }
        match *destination {
            Destination::Hidden(dst_size) => {
                let size = if size.0 == 0 || size.1 == 0 {
                    dst_size
                } else {
                    size
                };
                self.render_hidden_frame(list, clear, size);
            }
            Destination::Canvas(dst_size) => {
                self.render_canvas(dst_size, list, clear, size, overlay);
            }
            Destination::Framebuffer(..) => unreachable!("drawn above"),
        }
        self.gl.end_timed_frame();
    }

    /// [`Renderer::render_scaled_with_overlay`] onto the canvas of
    /// `dst_size`: at its own size, without a ramp or lift, straight into
    /// it ([`Renderer::draw_canvas_direct`]); otherwise (a save's picture
    /// too, read from it) through the offscreen frame, fitted, lifted and
    /// ramped into it in one pass.
    fn render_canvas(
        &mut self,
        dst_size: (u32, u32),
        list: &DrawList,
        clear: Color,
        size: (u32, u32),
        overlay: Option<&CanvasOverlay>,
    ) {
        if dst_size.0 == 0 || dst_size.1 == 0 {
            return;
        }
        let (size, lift) = if size.0 == 0 || size.1 == 0 {
            (dst_size, 0.0)
        } else {
            let lift = overlay
                .map(|o| o.console_lift_px)
                .filter(|l| l.is_finite())
                .map_or(0.0, |l| l.max(0.0));
            (size, lift)
        };
        let zoom = overlay.and_then(|o| o.zoom);
        if size == dst_size
            && lift == 0.0
            && zoom.is_none()
            && list.ramp.is_none()
            && !list.picture
            && self.draw_canvas_direct(dst_size, list, clear, overlay)
        {
            return;
        }
        let frame = self.offscreen_frame(size);
        self.draw(&frame, list, clear);
        let [x, mut y, w, h] = if size == dst_size {
            [0.0, 0.0, dst_size.0 as f32, dst_size.1 as f32]
        } else {
            volya_engine_formats::ui::Resolution::new(size.0, size.1)
                .letterbox((dst_size.0 as f32, dst_size.1 as f32))
        };
        y -= lift;
        let [x, y, w, h] = zoom.map_or([x, y, w, h], |z| z.apply([x, y, w, h]));
        let viewport = [
            0,
            0,
            dst_size.0.min(i32::MAX as u32) as i32,
            dst_size.1.min(i32::MAX as u32) as i32,
        ];
        self.ramp.draw_external(
            &self.gl,
            &self.empty,
            &frame,
            size,
            None,
            viewport,
            [x, y, w, h],
            list.ramp.as_ref(),
        );
        if let Some(overlay) = overlay {
            self.overlay.draw_canvas(&self.gl, dst_size, overlay);
        }
        stats::submit();
    }

    /// Presents `list` and `overlay` straight into the canvas of `dst_size`,
    /// without the offscreen frame. Returns `false` only for a world drawn
    /// without the presentation's target, which needs the offscreen frame
    /// and the world's depth (the canvas has no depth buffer).
    fn draw_canvas_direct(
        &mut self,
        dst_size: (u32, u32),
        list: &DrawList,
        clear: Color,
        overlay: Option<&CanvasOverlay>,
    ) -> bool {
        if let Some(frame) = &list.world {
            let p = frame.presentation;
            self.post
                .prepare(&self.gl, dst_size, p.supersample, p.resets);
            if let Some(e) = frame.effects {
                self.post.effects = e;
            }
            let through = self.post.use_target(p.supersample);
            let Some(t) = self.post.targets.clone().filter(|_| through) else {
                return false;
            };
            self.offscreen = None;
            self.world_framebuffer = None;
            self.depth = None;
            self.post.used = true;
            let batches = self.upload_vertices(list);
            let cam = frame.camera_view();
            let distortion = tracing::info_span!("render.world")
                .in_scope(|| self.encode_frame(&t.scene, t.size, frame, &cam, Some(&t.distortion)));
            let gl = self.gl.clone();
            let (ui_canvas, movie_canvas) = (&self.ui_canvas, &self.movie_canvas);
            let samplers = [&self.sampler, &self.movie_sampler];
            let vertices = &self.vertices.array;
            tracing::info_span!("render.post").in_scope(|| {
                self.post
                    .draw_canvas(&gl, &self.empty, dst_size, &p, distortion, || {
                        draw_quads(
                            &gl,
                            vertices,
                            [ui_canvas, movie_canvas],
                            samplers,
                            &list.quads,
                            &batches,
                        )
                    });
            });
            self.post.distorted = distortion.pass;
            if let Some(overlay) = overlay {
                self.overlay.draw_canvas(&self.gl, dst_size, overlay);
            }
            stats::submit();
            return true;
        }

        self.offscreen = None;
        self.particles.clear_last_upload();
        let mut batches = self.upload_vertices(list);
        if let Some(lens) = list.lens {
            let p = lens.presentation;
            self.post
                .prepare(&self.gl, dst_size, p.supersample, p.resets);
            if let Some(t) = self.post.targets.clone() {
                let menu = clip_batches(&batches, 0..lens.drawn);
                let map = clip_batches(&batches, lens.drawn..lens.drawn + 1);
                let over = clip_batches(&batches, lens.drawn + 1..list.quads.len());
                Self::begin_pass(&self.gl, &t.scene, t.size, Some(clear.rgba()), None);
                self.draw_quads(&list.quads, &menu);
                let neutral = 127.0 / 255.0;
                Self::begin_pass_named(
                    &self.gl,
                    "distortion",
                    &t.distortion,
                    t.size,
                    Some([neutral; 4]),
                    None,
                );
                self.draw_quads(&list.quads, &map);
                let gl = self.gl.clone();
                let (ui_canvas, movie_canvas) = (&self.ui_canvas, &self.movie_canvas);
                let samplers = [&self.sampler, &self.movie_sampler];
                let vertices = &self.vertices.array;
                let distortion = Distortion {
                    pass: true,
                    drawn: true,
                    uv_rect: None,
                };
                tracing::info_span!("render.post").in_scope(|| {
                    self.post
                        .draw_canvas(&gl, &self.empty, dst_size, &p, distortion, || {
                            draw_quads(
                                &gl,
                                vertices,
                                [ui_canvas, movie_canvas],
                                samplers,
                                &list.quads,
                                &over,
                            )
                        });
                });
                self.post.used = true;
                self.post.distorted = true;
                if let Some(overlay) = overlay {
                    self.overlay.draw_canvas(&self.gl, dst_size, overlay);
                }
                stats::submit();
                return true;
            }
            let n = list.quads.len();
            batches = [0..lens.drawn, lens.drawn + 1..n]
                .into_iter()
                .flat_map(|r| clip_batches(&batches, r))
                .collect();
        }

        Self::begin_canvas_pass(&self.gl, dst_size, Some(clear.rgba()));
        draw_quads(
            &self.gl,
            &self.vertices.array,
            [&self.ui_canvas, &self.movie_canvas],
            [&self.sampler, &self.movie_sampler],
            &list.quads,
            &batches,
        );
        if let Some(overlay) = overlay {
            self.overlay.draw_canvas(&self.gl, dst_size, overlay);
        }
        stats::submit();
        true
    }

    /// The draw calls and state changes made since the last call (#387).
    pub fn take_frame_stats(&self) -> stats::FrameStats {
        stats::take()
    }

    /// The static world's draw calls by program and kind since the last
    /// call (#387).
    pub fn take_static_calls(&self) -> stats::StaticCalls {
        stats::take_static()
    }

    /// Whether frames can be timed on the GPU
    /// (`EXT_disjoint_timer_query_webgl2`).
    pub fn can_time_gpu(&self) -> bool {
        self.gl.can_time_gpu()
    }

    /// Turns timing frames on the GPU on or off.
    pub fn set_gpu_timing(&mut self, on: bool) {
        self.gpu_timing = on && self.gl.can_time_gpu();
        self.gl.set_gpu_timing(self.gpu_timing);
    }

    /// The GPU times of the frames finished since the last call, in
    /// milliseconds.
    pub fn take_gpu_times(&mut self) -> Vec<f64> {
        self.gl.take_gpu_times()
    }

    /// The GPU times of those frames' passes, by name, in milliseconds.
    pub fn take_gpu_pass_times(&mut self) -> Vec<(&'static str, f64)> {
        self.gl.take_gpu_pass_times()
    }

    /// [`Renderer::render_scaled`] into `target`.
    fn draw_scaled(
        &mut self,
        target: &Target,
        list: &DrawList,
        clear: Color,
        size: (u32, u32),
        console_lift_px: f32,
        zoom: Option<PictureZoom>,
    ) {
        let target_size = target.size();
        let lift = if console_lift_px.is_finite() {
            console_lift_px.max(0.0)
        } else {
            0.0
        };
        if (size == target_size && lift == 0.0 && zoom.is_none()) || size.0 == 0 || size.1 == 0 {
            self.draw_ramped(target, list, clear);
            return;
        }
        let frame = self.offscreen_frame(size);
        self.draw(&frame, list, clear);
        let [x, mut y, w, h] = volya_engine_formats::ui::Resolution::new(size.0, size.1)
            .letterbox((target_size.0 as f32, target_size.1 as f32));
        y -= lift;
        let [x, y, w, h] = zoom.map_or([x, y, w, h], |z| z.apply([x, y, w, h]));
        if let Some(table) = &list.ramp {
            self.ramp
                .draw(&self.gl, &self.empty, &frame, target, [x, y, w, h], table);
            stats::submit();
            return;
        }
        let blit = DrawList {
            quads: vec![Quad::new(Rect::SCREEN, &frame.texture)],
            ..Default::default()
        };
        let batches = self.upload_vertices(&blit);
        Self::begin_pass_named(
            &self.gl,
            "fit",
            &target.framebuffer,
            target_size,
            Some(Color::BLACK.rgba()),
            None,
        );
        if w >= 1.0 && h >= 1.0 {
            // Truncated to whole pixels.
            self.gl.viewport(x as i32, y as i32, w as i32, h as i32);
            stats::buffer();
            self.gl.bind_vertex_array(&self.vertices.array);
            stats::pipeline();
            self.gl.use_program(&self.ui);
            self.gl.set_raster(&UI_RASTER);
            stats::bind_group();
            self.gl
                .bind_texture(units::OTHER, &frame.texture.texture, &self.sampler);
            for (_, vertices) in batches {
                stats::draw();
                self.gl
                    .draw_arrays(C::TRIANGLES, vertices.start, vertices.len() as u32, 1);
            }
        }
        stats::submit();
    }

    /// The level's detail models (docs/behavior/detail-objects.md), their
    /// texture, whether their shader has the alpha test, and room for
    /// `capacity` instances a frame: made with the level's world, so
    /// nothing is made while it runs.
    pub fn set_details(
        &mut self,
        models: &[details::DetailGeometry],
        texture: &Texture,
        alpha_test: bool,
        capacity: usize,
    ) {
        self.details
            .set_level(&self.gl, models, texture, alpha_test, capacity);
    }

    /// Drops the level's detail models.
    pub fn clear_details(&mut self) {
        self.details.clear_level();
    }

    /// Bytes of the detail objects' buffers on the GPU.
    pub fn details_gpu_bytes(&self) -> u64 {
        self.details.gpu_bytes()
    }

    /// The level's billboard texture sets (docs/behavior/static-shading.md
    /// 8.4: each an atlas and its `_nm`), with room for `groups`
    /// billboards a frame: made with the level's world.
    pub fn set_billboards(&mut self, sets: &[(Texture, Texture)], groups: usize) {
        self.billboards.set_level(&self.gl, sets, groups);
    }

    /// Drops the level's billboards.
    pub fn clear_billboards(&mut self) {
        self.billboards.clear_level();
    }

    /// Bytes of the billboards' buffer on the GPU.
    pub fn billboards_gpu_bytes(&self) -> u64 {
        self.billboards.gpu_bytes()
    }

    /// Builds the off-screen target for a `screen` of the game's size and
    /// the presentation's `r__supersample` when either changed, and returns
    /// to the renderer's defaults at a device reset
    /// (frame-presentation.md 1.2: at device creation and every reset);
    /// the platform calls it every frame, so it is made before a level is.
    pub fn prepare_presentation(&mut self, screen: (u32, u32), p: &crate::present::Presentation) {
        self.post.prepare(&self.gl, screen, p.supersample, p.resets);
    }

    /// The `$user$rendertarget` size and whether the last world frame went
    /// through it (tests).
    pub fn presentation_target(&self) -> Option<((u32, u32), bool)> {
        self.post.targets.as_ref().map(|t| (t.size, self.post.used))
    }

    /// The noise texture of the presentation (`fx\fx_noise2`,
    /// frame-presentation.md 3.4).
    pub fn set_presentation_noise(&mut self, texture: &Texture) {
        self.post.set_noise(texture);
    }

    /// Drops the level's presentation noise and the light passes'
    /// attenuation textures, which are the level's (memory.md rule 6).
    pub fn clear_level_textures(&mut self) {
        self.post.clear_noise();
        self.light_textures = None;
    }

    /// One world frame into the `screen` (frame-presentation.md 3.1): the
    /// world into the off-screen target and the presentation quad onto the
    /// screen with `quads` over it in the same pass, or the world straight
    /// onto the screen. Returns whether `quads` were drawn.
    fn present_frame(
        &mut self,
        screen: &Target,
        frame: &WorldFrame,
        quads: &[Quad],
        batches: &[(usize, Range<u32>)],
    ) -> bool {
        let size = screen.size();
        let p = frame.presentation;
        self.post.prepare(&self.gl, size, p.supersample, p.resets);
        // The hand-over of the frame's camera update (2.2).
        if let Some(e) = frame.effects {
            self.post.effects = e;
        }
        let through = self.post.use_target(p.supersample);
        self.post.used = through;
        let mut drawn = false;
        let distorted = match self.post.targets.clone().filter(|_| through) {
            Some(t) => {
                self.world_framebuffer = None;
                self.depth = None;
                let cam = frame.camera_view();
                let distortion = tracing::info_span!("render.world").in_scope(|| {
                    self.encode_frame(&t.scene, t.size, frame, &cam, Some(&t.distortion))
                });
                let gl = self.gl.clone();
                let (ui, movie) = (&self.ui, &self.movie);
                let samplers = [&self.sampler, &self.movie_sampler];
                let vertices = &self.vertices.array;
                drawn = tracing::info_span!("render.post").in_scope(|| {
                    self.post
                        .draw(&gl, &self.empty, screen, &p, distortion, || {
                            draw_quads(&gl, vertices, [ui, movie], samplers, quads, batches)
                        })
                });
                distortion.pass
            }
            None => {
                let framebuffer = self.world_framebuffer(screen);
                let cam = frame.camera_view();
                tracing::info_span!("render.world")
                    .in_scope(|| self.encode_frame(&framebuffer, size, frame, &cam, None))
                    .pass
            }
        };
        self.post.distorted = distorted;
        drawn
    }

    /// Draws both stereo `eyes` of `frame` into `layer`, then `overlay`
    /// (`docs/architecture/vr.md` §Stereo rendering, #1322, #1323). One
    /// decision picks the path: both eyes are drawn straight into the layer
    /// when `xr_oversample == 1.0`, `ramp.is_none()`,
    /// `!post.effects.active()` and no distortion sprite reaches either eye;
    /// otherwise through the presentation's offscreen targets
    /// (`xr_oversample` in `[1.0, 2.0]`), presented y-flipped into the layer
    /// without `blitFramebuffer`.
    ///
    /// - Direct: a framebuffer layer is cleared once and each eye drawn into
    ///   its scissored viewport; an array layer gets both eyes in one
    ///   multiview pass with a transient depth array. Projections negate `y`
    ///   with [`gl::FrontFace`] unflipped, and transient depth is discarded
    ///   (`gl.invalidate_depth()`).
    /// - Otherwise, with multiview (an array layer, or a framebuffer layer
    ///   whose eyes match in size), both eyes are drawn in one multiview pass
    ///   into 2-layer targets and each layer presented; without it, each eye
    ///   in turn through one shared target.
    fn render_stereo_world(
        &mut self,
        layer: Layer<'_>,
        frame: &WorldFrame,
        eyes: &[xr::EyeView; 2],
        ramp: Option<&[u16; 256]>,
        overlay: Option<XrOverlay<'_>>,
    ) {
        if self.multiview_mode().is_some() {
            self.link_multiview();
        }
        let drawn = self.draw_stereo_world(layer, frame, eyes, ramp);
        match layer {
            Layer::Framebuffer(..) => {
                if let Some(overlay) = &overlay {
                    self.bind_layer_pass(layer);
                    self.draw_xr_overlay(layer, overlay);
                }
            }
            Layer::Array(..) => {
                if drawn == StereoDrawn::Nothing {
                    return;
                }
                if let Some(overlay) = &overlay {
                    self.draw_xr_overlay(layer, overlay);
                }
                if drawn == StereoDrawn::KeepingDepth {
                    self.gl.invalidate_depth();
                }
                stats::submit();
            }
        }
    }

    /// The world part of [`Renderer::render_stereo_world`].
    fn draw_stereo_world(
        &mut self,
        layer: Layer<'_>,
        frame: &WorldFrame,
        eyes: &[xr::EyeView; 2],
        ramp: Option<&[u16; 256]>,
    ) -> StereoDrawn {
        let sizes = match layer {
            Layer::Framebuffer(..) => eyes.map(|e| e.viewport_size()),
            Layer::Array(_, size) => [size; 2],
        };
        if sizes[0].0.max(sizes[1].0) == 0 || sizes[0].1.max(sizes[1].1) == 0 {
            return StereoDrawn::Nothing;
        }
        let p = frame.presentation;
        self.post.sync_resets(p.resets);
        if let Some(e) = frame.effects {
            self.post.effects = e;
        }
        let scale = self.xr_oversample.clamp(1.0, 2.0);
        let max = self.gl.max_texture_size();
        let scaled = |(w, h): (u32, u32)| (scaled_dim(w, scale, max), scaled_dim(h, scale, max));
        let targets = sizes.map(scaled);
        // The one decision: whether the eyes go straight into the layer;
        // drawn in turn, an eye no distortion sprite reaches still does.
        let eye_distortion = particles::distortion_uv_in_eyes(&frame.particles, eyes, targets);
        let undistorted = eye_distortion.map(|uv| uv.is_none());
        let straight =
            (scale - 1.0).abs() <= f32::EPSILON && ramp.is_none() && !self.post.effects.active();
        let direct = straight && undistorted == [true; 2];

        if direct {
            self.post.used = false;
            self.post.distorted = false;
            let prepared_world = self.prepare_world_frame(frame);
            return match layer {
                Layer::Framebuffer(framebuffer, viewport) => {
                    self.draw_direct_eyes(framebuffer, viewport, frame, &prepared_world, eyes);
                    StereoDrawn::Layer
                }
                Layer::Array(_, size) => {
                    let depth_array = self.xr_depth_array(size);
                    stats::pass();
                    self.bind_layer(layer, Some(&depth_array));
                    self.gl.begin_timed_pass("world");
                    self.gl.set_y_flipped(false);
                    tracing::info_span!("render.world").in_scope(|| {
                        self.encode_direct(
                            world::WorldTarget::ExternalMultiview { size },
                            size,
                            frame,
                            &prepared_world,
                            [&eyes[0], &eyes[1]],
                        );
                    });
                    self.gl.set_y_flipped(true);
                    StereoDrawn::KeepingDepth
                }
            };
        }

        let target_size = (
            targets[0].0.max(targets[1].0),
            targets[0].1.max(targets[1].1),
        );
        let multiview = match layer {
            Layer::Array(..) => true,
            Layer::Framebuffer(..) => {
                self.multiview_mode().is_some()
                    && sizes[0] == sizes[1]
                    && sizes[0].0 > 0
                    && sizes[0].1 > 0
            }
        };
        if multiview {
            self.draw_stereo_multiview_post(layer, frame, eyes, ramp, target_size, sizes[0])
        } else if let Layer::Framebuffer(framebuffer, viewport) = layer {
            let direct_eyes = undistorted.map(|u| u && straight);
            self.draw_stereo_eyes_post(framebuffer, viewport, frame, eyes, ramp, direct_eyes);
            StereoDrawn::Layer
        } else {
            unreachable!("an array layer is drawn through multiview")
        }
    }

    /// Both eyes straight into `framebuffer`: the layer at `layer_viewport`
    /// cleared once, each eye into its scissored viewport.
    fn draw_direct_eyes(
        &mut self,
        framebuffer: &WebGlFramebuffer,
        layer_viewport: [i32; 4],
        frame: &WorldFrame,
        prepared_world: &world::PreparedWorldFrame,
        eyes: &[xr::EyeView; 2],
    ) {
        let [lx, ly, lw, lh] = layer_viewport;
        let [r, g, b] = frame.clear;
        let black_clear = r == 0.0 && g == 0.0 && b == 0.0;
        let has_layer = lw > 0 && lh > 0;
        let tiled = eyes_tile_layer(layer_viewport, eyes);
        stats::pass();
        self.gl.bind_draw_external(framebuffer);
        self.gl.begin_timed_pass("world");
        self.gl.depth_range(0.0, 1.0);
        let per_eye_color = if has_layer {
            self.gl
                .set_scissor((lx != 0 || ly != 0).then_some(layer_viewport));
            self.gl.viewport(lx, ly, lw, lh);
            let layer_color = if tiled || black_clear {
                [r, g, b, 1.0]
            } else {
                Color::BLACK.rgba()
            };
            self.gl.clear(Some(layer_color), Some(1.0));
            (!tiled && !black_clear).then_some([r, g, b, 1.0])
        } else {
            Some([r, g, b, 1.0])
        };
        let overlap = eyes_overlap(eyes);
        self.gl.set_y_flipped(false);
        let mut drew_eye = false;
        for eye_view in eyes {
            let [_, _, vw, vh] = eye_view.viewport;
            if vw <= 0 || vh <= 0 {
                continue;
            }
            let clear_depth = (!has_layer || (drew_eye && overlap)).then_some(1.0);
            tracing::info_span!("render.world").in_scope(|| {
                self.encode_direct(
                    world::WorldTarget::External {
                        viewport: eye_view.viewport,
                        clear_color: per_eye_color,
                        clear_depth,
                    },
                    eye_view.viewport_size(),
                    frame,
                    prepared_world,
                    [eye_view],
                );
            });
            drew_eye = true;
        }
        self.gl.set_scissor(None);
        self.gl.set_y_flipped(true);
        self.gl.invalidate_depth();
        stats::submit();
    }

    /// Clears what of `framebuffer`'s `layer_viewport` the eyes don't tile
    /// to black, before the eyes are presented into it.
    fn clear_layer_gaps(
        &mut self,
        framebuffer: &WebGlFramebuffer,
        layer_viewport: [i32; 4],
        eyes: &[xr::EyeView; 2],
    ) {
        let [lx, ly, lw, lh] = layer_viewport;
        if eyes_tile_layer(layer_viewport, eyes) || lw <= 0 || lh <= 0 {
            return;
        }
        stats::pass();
        self.gl.bind_draw_external(framebuffer);
        self.gl
            .set_scissor((lx != 0 || ly != 0).then_some(layer_viewport));
        self.gl.viewport(lx, ly, lw, lh);
        self.gl.depth_range(0.0, 1.0);
        self.gl.clear(Some(Color::BLACK.rgba()), None);
        self.gl.set_scissor(None);
    }

    /// Both eyes in one multiview pass into the presentation's 2-layer
    /// targets (`target_size`, LOD at `lod_size`), each layer then presented
    /// into `layer`.
    fn draw_stereo_multiview_post(
        &mut self,
        layer: Layer<'_>,
        frame: &WorldFrame,
        eyes: &[xr::EyeView; 2],
        ramp: Option<&[u16; 256]>,
        target_size: (u32, u32),
        lod_size: (u32, u32),
    ) -> StereoDrawn {
        let p = frame.presentation;
        self.post.prepare_multiview(&self.gl, target_size, p.resets);
        self.post.used = true;
        let Some(t) = self.post.targets.clone() else {
            return StereoDrawn::Nothing;
        };
        let prepared_world = self.prepare_world_frame(frame);
        let cams = eyes.each_ref().map(world::CameraView::from_eye);
        let (distortion, eye_distortions) = tracing::info_span!("render.world").in_scope(|| {
            self.encode_offscreen(
                &t.scene,
                target_size,
                lod_size,
                frame,
                &prepared_world,
                &cams,
                Some(&t.distortion),
            )
        });
        let gl = self.gl.clone();
        match layer {
            Layer::Array(_, eye_size) => {
                tracing::info_span!("render.post").in_scope(|| match ramp {
                    Some(table) => {
                        let (off_tex, off_fb) = self.xr_offscreen_array(target_size);
                        self.post.draw_multiview_offscreen(
                            &gl,
                            &self.empty,
                            &off_fb,
                            target_size,
                            &p,
                            distortion,
                        );
                        stats::pass();
                        self.bind_layer(layer, None);
                        gl.begin_timed_pass("ramp");
                        self.ramp.draw_multiview_array(
                            &gl,
                            &self.empty,
                            &off_tex,
                            target_size,
                            eye_size,
                            Some(table),
                        );
                    }
                    None => {
                        stats::pass();
                        self.bind_layer(layer, None);
                        gl.begin_timed_pass("presentation");
                        self.post.draw_multiview_external(
                            &gl,
                            &self.empty,
                            eye_size,
                            target_size,
                            &p,
                            distortion,
                        );
                    }
                });
                self.post.distorted = distortion.pass;
            }
            Layer::Framebuffer(framebuffer, viewport) => {
                self.clear_layer_gaps(framebuffer, viewport, eyes);
                let ramp_target = ramp.map(|_| self.offscreen_frame(t.size));
                let mut advance_noise = true;
                for (layer_idx, eye_view) in eyes.iter().enumerate() {
                    let [_, _, vw, vh] = eye_view.viewport;
                    let distortion = eye_distortions[layer_idx];
                    tracing::info_span!("render.post").in_scope(|| match (ramp, &ramp_target) {
                        (Some(table), Some(offscreen)) => {
                            self.post.draw_eye_offscreen_layer(
                                &gl,
                                &self.empty,
                                offscreen,
                                target_size,
                                layer_idx as u32,
                                &p,
                                distortion,
                                advance_noise,
                            );
                            let rect = [0.0, 0.0, vw as f32, vh as f32];
                            self.ramp.draw_external(
                                &gl,
                                &self.empty,
                                offscreen,
                                target_size,
                                Some(framebuffer),
                                eye_view.viewport,
                                rect,
                                Some(table),
                            );
                        }
                        _ => {
                            self.post.draw_external_layer(
                                &gl,
                                &self.empty,
                                framebuffer,
                                eye_view.viewport,
                                target_size,
                                layer_idx as u32,
                                &p,
                                distortion,
                                advance_noise,
                            );
                        }
                    });
                    advance_noise = false;
                }
                self.post.distorted = distortion.pass;
                stats::submit();
            }
        }
        StereoDrawn::Layer
    }

    /// Each eye in turn into `framebuffer` through one shared offscreen
    /// target, or straight into its viewport where `direct_eyes` says so
    /// (no distortion sprite reaches it, nothing else post-processes it).
    fn draw_stereo_eyes_post(
        &mut self,
        framebuffer: &WebGlFramebuffer,
        layer_viewport: [i32; 4],
        frame: &WorldFrame,
        eyes: &[xr::EyeView; 2],
        ramp: Option<&[u16; 256]>,
        direct_eyes: [bool; 2],
    ) {
        let scale = self.xr_oversample.clamp(1.0, 2.0);
        let max = self.gl.max_texture_size();
        let [(w0, h0), (w1, h1)] = eyes.map(|e| e.viewport_size());
        let target_size = (
            scaled_dim(w0.max(w1), scale, max),
            scaled_dim(h0.max(h1), scale, max),
        );
        let p = frame.presentation;
        self.post.prepare_eye(&self.gl, target_size, p.resets);
        self.post.used = true;
        let Some(t) = self.post.targets.clone() else {
            return;
        };
        let prepared_world = self.prepare_world_frame(frame);
        self.clear_layer_gaps(framebuffer, layer_viewport, eyes);
        let ramp_target = ramp.map(|_| self.offscreen_frame(t.size));
        let mut any_distorted = false;
        let mut advance_noise = true;
        for (eye_view, direct) in eyes.iter().zip(direct_eyes) {
            let [_, _, vw, vh] = eye_view.viewport;
            if vw <= 0 || vh <= 0 {
                continue;
            }
            let vp_size = eye_view.viewport_size();
            if direct {
                let [r, g, b] = frame.clear;
                stats::pass();
                self.gl.bind_draw_external(framebuffer);
                self.gl.begin_timed_pass("world");
                self.gl.depth_range(0.0, 1.0);
                self.gl.set_y_flipped(false);
                tracing::info_span!("render.world").in_scope(|| {
                    self.encode_direct(
                        world::WorldTarget::External {
                            viewport: eye_view.viewport,
                            clear_color: Some([r, g, b, 1.0]),
                            clear_depth: Some(1.0),
                        },
                        vp_size,
                        frame,
                        &prepared_world,
                        [eye_view],
                    );
                });
                self.gl.set_scissor(None);
                self.gl.set_y_flipped(true);
                self.gl.invalidate_depth();
                continue;
            }
            let eye_size = (
                scaled_dim(vp_size.0, scale, max),
                scaled_dim(vp_size.1, scale, max),
            );
            let cam = world::CameraView::from_eye(eye_view);
            let (distortion, _) = tracing::info_span!("render.world").in_scope(|| {
                self.encode_offscreen(
                    &t.scene,
                    eye_size,
                    vp_size,
                    frame,
                    &prepared_world,
                    &[cam],
                    Some(&t.distortion),
                )
            });
            any_distorted |= distortion.pass;

            let gl = self.gl.clone();
            tracing::info_span!("render.post").in_scope(|| match (ramp, &ramp_target) {
                (Some(table), Some(offscreen)) => {
                    self.post.draw_eye_offscreen(
                        &gl,
                        &self.empty,
                        offscreen,
                        eye_size,
                        &p,
                        distortion,
                        advance_noise,
                    );
                    let rect = [0.0, 0.0, vw as f32, vh as f32];
                    self.ramp.draw_external(
                        &gl,
                        &self.empty,
                        offscreen,
                        eye_size,
                        Some(framebuffer),
                        eye_view.viewport,
                        rect,
                        Some(table),
                    );
                }
                _ => {
                    self.post.draw_external(
                        &gl,
                        &self.empty,
                        framebuffer,
                        eye_view.viewport,
                        eye_size,
                        &p,
                        distortion,
                        advance_noise,
                    );
                }
            });
            advance_noise = false;
        }
        self.post.distorted = any_distorted;
        stats::submit();
    }

    /// Prepares `frame`'s particles for `cams` (one view, or both eyes at
    /// once) with `projections`; `None` without particles.
    fn prepare_particles(
        &mut self,
        frame: &WorldFrame,
        cams: &[world::CameraView],
        projections: &[world::Mat4],
    ) -> Option<particles::PreparedFrame> {
        if frame.particles.is_empty() {
            self.particles.clear_last_upload();
            return None;
        }
        let l = &frame.light;
        let fog = (l.fog_color, l.fog_near, l.fog_far);
        let mip_bias = frame.filtering.mip_bias;
        match (cams, projections) {
            ([cam], [projection]) => self.particles.prepare(
                &self.gl,
                &frame.particles,
                &cam.view,
                projection,
                fog,
                mip_bias,
            ),
            ([c0, c1], [p0, p1]) => self.particles.prepare_multiview(
                &self.gl,
                &frame.particles,
                [&c0.view, &c1.view],
                [p0, p1],
                fog,
                mip_bias,
            ),
            _ => unreachable!("one or two views"),
        }
    }

    /// The world of `frame` for `eyes` (one, or both at once through
    /// multiview) straight into the bound external `target` of `size` per
    /// view, projections y-negated for its bottom-up rows.
    fn encode_direct<const N: usize>(
        &mut self,
        target: world::WorldTarget<'_>,
        size: (u32, u32),
        frame: &WorldFrame,
        prepared_world: &world::PreparedWorldFrame,
        eyes: [&xr::EyeView; N],
    ) {
        let cams = eyes.map(world::CameraView::from_eye);
        let projections = cams
            .each_ref()
            .map(|c| world::d3d9_pixel_centres_flipped_y(&c.projection, size));
        let prepared = self.prepare_particles(frame, &cams, &projections);
        let first_person = first_person_projection(frame, N, size, true);
        self.encode_world(
            target,
            size,
            frame,
            prepared_world,
            &cams,
            &projections,
            first_person.as_ref(),
            prepared.as_ref(),
        );
    }

    /// Runs the eye-independent setup of `frame` once before encoding one
    /// or more camera views (`encode_frame` and `render_stereo_world`):
    /// sampler anisotropy, projected object shadow cells + receiver record
    /// placement, and the camera pass's `kept` draw bitvec.
    fn prepare_world_frame(&mut self, frame: &WorldFrame) -> world::PreparedWorldFrame {
        // The maximum anisotropy in force (texture-quality-filtering.md
        // 5); the samplers are cached by description.
        let anisotropy = frame.filtering.anisotropy.clamp(1, 16);
        if let Some(p) = &mut self.world_programs {
            p.set_anisotropy(&self.gl, anisotropy);
        }
        self.details.set_anisotropy(&self.gl, anisotropy);
        self.particles.set_anisotropy(&self.gl, anisotropy);
        self.prepare_world(frame)
    }

    /// The world pass of `frame` with its particle effects into
    /// `framebuffer` of `size`, then, with a distortion list, the
    /// distortion pass into `distort` (particle-drawing.md 6.2). Returns
    /// whether the frame had a distortion pass and whether it was drawn.
    /// Drawn straight to the screen (no `distort`), the pass's picture
    /// would not be shown (frame-presentation.md 3.1), so it is left
    /// undrawn, but the frame still counts as one with a distortion pass.
    fn encode_frame(
        &mut self,
        framebuffer: &Framebuffer,
        size: (u32, u32),
        frame: &WorldFrame,
        cam: &world::CameraView,
        distort: Option<&Framebuffer>,
    ) -> Distortion {
        let prepared_world = self.prepare_world_frame(frame);
        self.encode_offscreen(
            framebuffer,
            size,
            size,
            frame,
            &prepared_world,
            std::array::from_ref(cam),
            distort,
        )
        .0
    }

    /// [`Renderer::encode_frame`] for `cams` (one view, or both eyes into
    /// 2-layer targets through multiview) with the world prepared, LOD at
    /// `lod_size`. With a distortion pass covering little of the target,
    /// the world keeps its depth and the pass draws only inside the
    /// sprites' scissor box. Returns the frame's distortion and each view's,
    /// bounded by the sprites that view sees (none: an empty box).
    #[allow(clippy::too_many_arguments)]
    fn encode_offscreen<const N: usize>(
        &mut self,
        framebuffer: &Framebuffer,
        size: (u32, u32),
        lod_size: (u32, u32),
        frame: &WorldFrame,
        prepared_world: &world::PreparedWorldFrame,
        cams: &[world::CameraView; N],
        distort: Option<&Framebuffer>,
    ) -> (Distortion, [Distortion; N]) {
        let projections = cams
            .each_ref()
            .map(|c| world::d3d9_pixel_centres(&c.projection, size));
        let prepared = tracing::info_span!("render.particles")
            .in_scope(|| self.prepare_particles(frame, cams, &projections));
        let distorted = prepared
            .as_ref()
            .is_some_and(|p| p.has(particles::ParticleQueue::Distortion));
        // A distortion list none of whose sprites reaches the screen
        // leaves the target as cleared: the presentation reads a texel of
        // the clear value instead and the pass is not drawn (#433).
        let drawn = prepared.as_ref().is_some_and(|p| p.distortion_shown);
        let shown = distort.filter(|_| distorted && drawn);
        let depth_retain = distortion_depth_retain(prepared.as_ref(), shown, size);
        let first_person = first_person_projection(frame, N, size, false);
        self.encode_world(
            world::WorldTarget::Offscreen {
                framebuffer,
                size,
                depth_retain,
            },
            lod_size,
            frame,
            prepared_world,
            cams,
            &projections,
            first_person.as_ref(),
            prepared.as_ref(),
        );
        let mut scissored_uv = None;
        if let (Some(prepared), Some(distort)) = (&prepared, shown) {
            // TODO(#329): particle-drawing.md 6.2 does not state the view
            // and projection of the distortion pass; the scene's
            // (believed).
            stats::set_part(stats::Part::Particles);
            scissored_uv = self
                .particles
                .distort(&self.gl, prepared, distort, size, N == 2);
            stats::set_part(stats::Part::Screen);
        }
        let shared = Distortion {
            pass: distorted,
            drawn: shown.is_some(),
            uv_rect: scissored_uv,
        };
        let per_view = std::array::from_fn(|i| {
            let Some(distort) = shown else {
                return shared;
            };
            let tex_size = distort.color().map_or(size, |c| c.size());
            let view_uv = prepared.as_ref().and_then(|p| p.distortion_uv_eyes[i]);
            let uv_rect = match view_uv {
                None => Some([0.0; 4]),
                Some(uv)
                    if scissored_uv.is_some()
                        || particles::target_scissor_rect(uv, size, tex_size).is_some() =>
                {
                    Some(uv)
                }
                Some(_) => None,
            };
            Distortion {
                pass: distorted,
                drawn: true,
                uv_rect,
            }
        });
        (shared, per_view)
    }

    /// Draws `quads` in their `batches` ([`Renderer::upload_vertices`])
    /// into the bound framebuffer.
    fn draw_quads(&self, quads: &[Quad], batches: &[(usize, Range<u32>)]) {
        draw_quads(
            &self.gl,
            &self.vertices.array,
            [&self.ui, &self.movie],
            [&self.sampler, &self.movie_sampler],
            quads,
            batches,
        );
    }

    /// Writes the vertices of `list` and returns its draw batches: runs of
    /// quads sharing a texture, as (index of a quad with that texture, vertex
    /// range).
    fn upload_vertices(&mut self, list: &DrawList) -> Vec<(usize, Range<u32>)> {
        self.upload_quad_vertices(&list.quads)
    }

    fn upload_quad_vertices(&mut self, quads: &[Quad]) -> Vec<(usize, Range<u32>)> {
        let (data, batches) = quad_vertices(quads, Texture::same);
        if data.len() as u64 > self.vertices.buffer.size() {
            let count =
                (data.len() as u64 / (VERTEX_BYTES * VERTICES_PER_QUAD as u64)).next_power_of_two();
            self.vertices = UiVertices::new(&self.gl, count);
        }
        self.gl.write_buffer(&self.vertices.buffer, 0, &data);
        batches
    }

    /// Renders `list` into a `width` × `height` frame, cleared to `clear`,
    /// and returns its pixels as RGBA, 8 bits per channel, rows top to
    /// bottom. Read at once (tests only); with GPU timing on, the future
    /// waits for the GPU, so the frame's timer queries can be read.
    pub fn capture(
        &mut self,
        list: &DrawList,
        width: u32,
        height: u32,
        clear: Color,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + use<> {
        let target = self.make_target((width, height));
        self.draw_ramped(&target, list, clear);
        self.read_capture(&target, width, height)
    }

    /// As [`Renderer::capture`], with `list` drawn at `size` and shown
    /// scaled to fit ([`Renderer::render_scaled`]).
    pub fn capture_scaled(
        &mut self,
        list: &DrawList,
        size: (u32, u32),
        width: u32,
        height: u32,
        clear: Color,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + use<> {
        self.capture_scaled_with_overlay(list, size, width, height, clear, None)
    }

    /// As [`Renderer::capture_scaled`], with `overlay` lifting the scaled
    /// frame and composited on top ([`Renderer::render_scaled_with_overlay`]).
    pub fn capture_scaled_with_overlay(
        &mut self,
        list: &DrawList,
        size: (u32, u32),
        width: u32,
        height: u32,
        clear: Color,
        overlay: Option<&CanvasOverlay>,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + use<> {
        let target = self.make_target((width, height));
        let lift = overlay.map_or(0.0, |o| o.console_lift_px);
        let zoom = overlay.and_then(|o| o.zoom);
        self.draw_scaled(&target, list, clear, size, lift, zoom);
        if let Some(overlay) = overlay {
            self.overlay.draw(&self.gl, &target, overlay);
        }
        self.read_capture(&target, width, height)
    }

    /// Ends the frame drawn into `target` and reads its pixels; the future
    /// waits for the GPU when timing is on.
    fn read_capture(
        &mut self,
        target: &Target,
        width: u32,
        height: u32,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + use<> {
        self.gl.end_timed_frame();
        let pixels = self.gl.read_pixels(&target.framebuffer, width, height);
        let sync = self.gpu_timing.then(|| self.gl.sync_gpu());
        async move {
            if let Some(sync) = sync {
                sync.await;
            }
            Ok(pixels)
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if self.gpu_timing {
            self.gl.set_gpu_timing(false);
        }
    }
}

/// The parts of `batches` ([`Renderer::upload_vertices`]) that draw the
/// quads `range`.
fn clip_batches(batches: &[(usize, Range<u32>)], range: Range<usize>) -> Vec<(usize, Range<u32>)> {
    let per = VERTICES_PER_QUAD;
    let (start, end) = (range.start as u32 * per, range.end as u32 * per);
    batches
        .iter()
        .filter_map(|(_, r)| {
            let (a, b) = (r.start.max(start), r.end.min(end));
            (a < b).then(|| ((a / per) as usize, a..b))
        })
        .collect()
}

/// Draws `quads` in their `batches` from `vertices` into the bound
/// framebuffer, with the UI program or, for Y'CbCr textures, the movie
/// program and sampler.
fn draw_quads(
    gl: &Gl,
    vertices: &VertexArray,
    [program, movie]: [&gl::Program; 2],
    [sampler, movie_sampler]: [&gl::Sampler; 2],
    quads: &[Quad],
    batches: &[(usize, Range<u32>)],
) {
    if batches.is_empty() {
        return;
    }
    stats::buffer();
    gl.bind_vertex_array(vertices);
    gl.set_raster(&UI_RASTER);
    for (texture, range) in batches {
        let texture = &quads[*texture].texture;
        stats::pipeline();
        gl.use_program(if texture.ycbcr { movie } else { program });
        stats::bind_group();
        let s = if texture.ycbcr {
            movie_sampler
        } else {
            sampler
        };
        gl.bind_texture(units::OTHER, &texture.texture, s);
        stats::draw();
        gl.draw_arrays(C::TRIANGLES, range.start, range.len() as u32, 1);
    }
}

/// Whether `eyes`' positive-area viewports completely cover `layer` without
/// extending past it, so every pixel of `layer` belongs to an eye viewport.
fn eyes_tile_layer(layer: [i32; 4], eyes: &[xr::EyeView; 2]) -> bool {
    viewports_tile_layer(layer, [eyes[0].viewport, eyes[1].viewport])
}

fn viewports_tile_layer(layer: [i32; 4], viewports: [[i32; 4]; 2]) -> bool {
    let [lx, ly, lw, lh] = layer;
    if lw <= 0 || lh <= 0 {
        return false;
    }
    let (lx0, ly0, lx1, ly1) = (
        i64::from(lx),
        i64::from(ly),
        i64::from(lx) + i64::from(lw),
        i64::from(ly) + i64::from(lh),
    );
    let rect = |[x, y, w, h]: [i32; 4]| {
        (w > 0 && h > 0).then(|| {
            let (x0, y0) = (i64::from(x), i64::from(y));
            (x0, y0, x0 + i64::from(w), y0 + i64::from(h))
        })
    };
    let inside =
        |(x0, y0, x1, y1): (i64, i64, i64, i64)| x0 >= lx0 && y0 >= ly0 && x1 <= lx1 && y1 <= ly1;
    let full = |r: (i64, i64, i64, i64)| r == (lx0, ly0, lx1, ly1);
    match (rect(viewports[0]), rect(viewports[1])) {
        (None, None) => false,
        (Some(a), None) | (None, Some(a)) => full(a),
        (Some(a), Some(b)) => {
            if !inside(a) || !inside(b) {
                return false;
            }
            if full(a) || full(b) {
                return true;
            }
            let horiz = a.1 == ly0
                && a.3 == ly1
                && b.1 == ly0
                && b.3 == ly1
                && ((a.0 == lx0 && a.2 == b.0 && b.2 == lx1)
                    || (b.0 == lx0 && b.2 == a.0 && a.2 == lx1));
            let vert = a.0 == lx0
                && a.2 == lx1
                && b.0 == lx0
                && b.2 == lx1
                && ((a.1 == ly0 && a.3 == b.1 && b.3 == ly1)
                    || (b.1 == ly0 && b.3 == a.1 && a.3 == ly1));
            horiz || vert
        }
    }
}

/// Whether both eye viewports have positive area and overlap in framebuffer
/// pixels.
fn eyes_overlap(eyes: &[xr::EyeView; 2]) -> bool {
    viewports_overlap(eyes[0].viewport, eyes[1].viewport)
}

fn viewports_overlap(a: [i32; 4], b: [i32; 4]) -> bool {
    let ([ax, ay, aw, ah], [bx, by, bw, bh]) = (a, b);
    if aw <= 0 || ah <= 0 || bw <= 0 || bh <= 0 {
        return false;
    }
    let (ax0, ay0, ax1, ay1) = (
        i64::from(ax),
        i64::from(ay),
        i64::from(ax) + i64::from(aw),
        i64::from(ay) + i64::from(ah),
    );
    let (bx0, by0, bx1, by1) = (
        i64::from(bx),
        i64::from(by),
        i64::from(bx) + i64::from(bw),
        i64::from(by) + i64::from(bh),
    );
    ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
}

fn distortion_depth_retain(
    prepared: Option<&particles::PreparedFrame>,
    distort: Option<&Framebuffer>,
    size: (u32, u32),
) -> world::DepthRetain {
    let (Some(prepared), Some(distort)) = (prepared, distort) else {
        return world::DepthRetain::None;
    };
    if let Some(sc) = particles::ParticlePrograms::distortion_scissor(prepared, distort, size) {
        world::DepthRetain::SubRect {
            rect: sc.rect,
            tex_size: sc.tex_size,
        }
    } else {
        world::DepthRetain::Full
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_viewport_tiling_and_overlap() {
        assert!(viewports_tile_layer(
            [0, 0, 1024, 512],
            [[0, 0, 512, 512], [512, 0, 512, 512]]
        ));
        assert!(viewports_tile_layer(
            [0, 0, 1024, 512],
            [[500, 0, 524, 512], [0, 0, 500, 512]]
        ));
        assert!(viewports_tile_layer(
            [0, 0, 512, 1024],
            [[0, 0, 512, 512], [0, 512, 512, 512]]
        ));
        assert!(!viewports_tile_layer(
            [0, 0, 132, 64],
            [[0, 0, 60, 64], [66, 0, 66, 64]]
        ));
        assert!(!viewports_tile_layer(
            [0, 0, 128, 64],
            [[0, 0, 64, 64], [64, 0, 0, 0]]
        ));
        assert!(!viewports_overlap([0, 0, 512, 512], [512, 0, 512, 512]));
        assert!(viewports_overlap([0, 0, 513, 512], [512, 0, 512, 512]));
        assert!(!viewports_overlap([0, 0, 512, 512], [0, 0, 0, 512]));
    }
}
