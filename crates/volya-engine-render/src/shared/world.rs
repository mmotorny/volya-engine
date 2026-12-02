// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The static world's platform-free part
//! (docs/behavior/static-shading.md): what a frame and its draws are, the
//! per-draw records, the culling done on the CPU and the rebasing of the
//! level's index ranges at upload.

use std::collections::HashMap;
use std::io;

use volya_engine_formats::level_geom::{GeomBuffer, GeomSource, Layout};

use crate::sky::SkyFrame;
use crate::{Texture, World};

/// Row-vector convention (`p · M`), stored row by row.
pub type Mat4 = [[f32; 4]; 4];

/// The maximum anisotropy and mip level-of-detail bias in force on the
/// samplers (texture-quality-filtering.md 5): the bias on every mipmapped
/// sampler, the anisotropy on the anisotropic ones (static-shading.md 4.4's
/// and those that follow it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filtering {
    /// 1 … 16.
    pub anisotropy: u16,
    pub mip_bias: f32,
}

impl Default for Filtering {
    /// The shipped `user.ltx`'s `r__tf_aniso 16`, `r1_tf_mipbias 0`.
    fn default() -> Self {
        Self {
            anisotropy: 16,
            mip_bias: 0.0,
        }
    }
}
/// The tree constants' factor: stored values × 0.5 at load, × K = 1.5 per
/// draw (section 7.3).
pub(crate) const TREE_FACTOR: f32 = 0.75;

/// The vertex and pixel programs of a pass (sections 7, 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Program {
    /// `lmap` / `lmap_dt` (`LM`, `LM_AREF`).
    LightMapped,
    /// `impl_dt` (`BmmDold`, terrain).
    Terrain,
    /// `vert` / `vert_dt` (`V`, `V_AREF`).
    VertexLit,
    /// `tree_w` / `tree_s` (+ `_dt`) with `vert` / `vert_dt` (`D_TREE`).
    Tree,
    /// `wmark` / `vert` (`effects\wallmarkblend`).
    Wallmark,
    /// `simple` (`selflight`).
    SelfLight,
    /// `base_lplanes` (`effects\lightplanes`).
    LightPlanes,
    /// `model_def_lq` (class `MODEL   `, element 1; model-shading.md 4).
    Model,
    /// `model_env_lq` (class `MODELEbB`, element 1).
    ModelEnv,
    /// `model_def_lqs` / `simple` (`models\selflight`, `models\selflightl`).
    ModelSelfLight,
    /// `model_def_lplanes` / `base_lplanes` (`models\lightplanes`).
    ModelLightPlanes,
}

/// The vertex layout a program reads: one of `level.geom`'s, or the
/// objects' models' (model-shading.md 1: position as `s16` × 3
/// and one unused, normal as `u8` × 3 and one unused, texture coordinate as
/// `s16` × 2; 16 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VertexLayout {
    Level(Layout),
    Model,
}

/// Bytes of one model vertex ([`VertexLayout::Model`]).
pub const MODEL_VERTEX_BYTES: usize = 16;

/// One model vertex as stored for drawing: the quantized position, normal
/// and texture coordinate of model-shading.md 1, linked to bone 0.
pub fn model_vertex(position: [i16; 3], normal: [u8; 3], uv: [i16; 2]) -> [u8; MODEL_VERTEX_BYTES] {
    skinned_vertex(position, normal, uv, [0, 0], 0)
}

/// Bones a model vertex can name ([`skinned_vertex`]); the shipped models
/// have at most 61 (skeleton-ogf.md 4).
pub const MODEL_BONES: u16 = 64;

/// [`model_vertex`] with its bones `b₀`, `b₁` and the quantized weight of
/// `b₁` (model-shading.md 1, 2): the bones packed as `b₀ + 64 b₁` in the
/// position's unused fourth component, the weight in the normal's.
pub fn skinned_vertex(
    position: [i16; 3],
    normal: [u8; 3],
    uv: [i16; 2],
    bones: [u16; 2],
    weight: u8,
) -> [u8; MODEL_VERTEX_BYTES] {
    let mut v = [0; MODEL_VERTEX_BYTES];
    for (i, c) in position.iter().enumerate() {
        v[2 * i..2 * i + 2].copy_from_slice(&c.to_le_bytes());
    }
    let links = bones.map(|b| b.min(MODEL_BONES - 1));
    v[6..8].copy_from_slice(&(links[0] + MODEL_BONES * links[1]).to_le_bytes());
    v[8..11].copy_from_slice(&normal);
    v[11] = weight;
    v[12..14].copy_from_slice(&uv[0].to_le_bytes());
    v[14..16].copy_from_slice(&uv[1].to_le_bytes());
    v
}

/// An object's render matrix *K* (model-shading.md 2) as the renderer
/// reads it: its columns 0 – 2, each the four rows' values (column 3 is
/// (0, 0, 0, 1)).
pub type BoneMatrix = [[f32; 4]; 3];

/// [`BoneMatrix`] of `k`.
pub fn bone_matrix(k: &Mat4) -> BoneMatrix {
    std::array::from_fn(|c| std::array::from_fn(|r| k[r][c]))
}

/// RGBA32F texels per render matrix, and matrices per row of the bones
/// texture (world.wgsl's `BONES_PER_ROW`).
pub(crate) const BONE_TEXELS: u32 = 3;
pub(crate) const BONES_PER_ROW: u32 = 64;

/// The objects' models on the GPU side: every model vertex
/// ([`model_vertex`]) in one buffer and every index in another; each draw
/// names its range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectGeometry {
    pub vertices: Vec<u8>,
    pub indices: Vec<u16>,
    /// The draws' detail windows, each mesh's or visual's most detailed
    /// first ([`WorldDraw::windows`] names a draw's): the objects' skinned
    /// progressive meshes', and the static world's progressive visuals'
    /// when the caller adds them.
    pub windows: Vec<DetailWindow>,
}

/// A detail window of a progressive mesh (ogf.md section 6;
/// object-detail-level.md 4): [`Self::index_count`] indices from
/// [`Self::offset`] past its draw's first index. Kept in 6 bytes: the
/// offset's halves and the triangle count, a `u16` as the file stores it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DetailWindow {
    offset: [u16; 2],
    triangles: u16,
}

impl DetailWindow {
    /// The window of `triangles` triangles from index `offset`.
    pub fn new(offset: u32, triangles: u16) -> Self {
        Self {
            offset: [offset as u16, (offset >> 16) as u16],
            triangles,
        }
    }

    /// Its first index past its draw's first index.
    pub fn offset(&self) -> u32 {
        u32::from(self.offset[0]) | u32::from(self.offset[1]) << 16
    }

    /// Its indices: 3 a triangle.
    pub fn index_count(&self) -> u32 {
        3 * u32::from(self.triangles)
    }
}

/// The window drawn of `count` detail windows for a draw with bounding
/// sphere `sphere` seen from `eye` (object-detail-level.md 4): with its
/// measure m = r / (|E − C|² + 10⁻⁵) and the thresholds `[P_lo, P_hi]`,
/// q = √(clamp((m − P_lo) / (P_hi − P_lo), 0, 1)) and window
/// floor((1 − q)(n − 1) + 0.5). `None` without windows.
pub fn detail_window(
    sphere: [f32; 4],
    eye: [f32; 3],
    bounds: [f32; 2],
    count: usize,
) -> Option<usize> {
    let d: [f32; 3] = std::array::from_fn(|i| sphere[i] - eye[i]);
    let m = sphere[3] / (d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + 1e-5);
    let [lo, hi] = bounds;
    let q = ((m - lo) / (hi - lo)).clamp(0.0, 1.0).sqrt();
    volya_engine_formats::level_geom::detail_step(q, count)
}

/// `[P_lo, P_hi]` of a `width` × `height` render target, vertical field of
/// view `fov` degrees and `r__geometry_lod` `geometry_lod` (level.md 9.4).
pub fn detail_bounds(width: u32, height: u32, fov: f32, geometry_lod: f32) -> [f32; 2] {
    let s = (geometry_lod + 1e-7) * (90.0 / fov).powi(2) * width as f32 * height as f32;
    [(16.0f32 / 0.75).powi(2) / s, (64.0f32 / 0.75).powi(2) / s]
}

impl Program {
    /// The vertex layout the program reads.
    pub fn layout(self) -> VertexLayout {
        match self {
            Self::LightMapped | Self::Terrain => VertexLayout::Level(Layout::LightMapped),
            Self::Tree => VertexLayout::Level(Layout::Tree),
            Self::Model | Self::ModelEnv | Self::ModelSelfLight | Self::ModelLightPlanes => {
                VertexLayout::Model
            }
            _ => VertexLayout::Level(Layout::VertexLit),
        }
    }

    /// Whether the program draws the objects' models.
    pub fn is_model(self) -> bool {
        self.layout() == VertexLayout::Model
    }

    /// Its name in the frame statistics.
    pub fn name(self) -> &'static str {
        self.entry_points().0
    }

    /// The entry points of element 4 of the library classes and
    /// `selflight`, which draw the projected light texture's cells
    /// (object-projected-light.md 4.4); `None` for the others.
    pub(crate) fn cell_entry_points(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::LightMapped => Some(("vs_lmap_l", "fs_lmap_l")),
            Self::VertexLit => Some(("vs_vert_l", "fs_vert_l")),
            Self::Terrain => Some(("vs_impl_l", "fs_impl_l")),
            Self::SelfLight => Some(("vs_simple_l", "fs_simple_l")),
            _ => None,
        }
    }

    pub(crate) fn entry_points(self) -> (&'static str, &'static str) {
        match self {
            Self::LightMapped => ("vs_lmap", "fs_lmap"),
            Self::Terrain => ("vs_terrain", "fs_terrain"),
            Self::VertexLit => ("vs_vert", "fs_vert"),
            Self::Tree => ("vs_tree", "fs_vert"),
            Self::Wallmark => ("vs_wmark", "fs_vert"),
            Self::SelfLight => ("vs_simple", "fs_simple"),
            Self::LightPlanes => ("vs_lplanes", "fs_lplanes"),
            Self::Model => ("vs_model", "fs_model"),
            Self::ModelEnv => ("vs_model_env", "fs_model_env"),
            Self::ModelSelfLight => ("vs_model_simple", "fs_simple"),
            Self::ModelLightPlanes => ("vs_model_lplanes", "fs_lplanes"),
        }
    }

    pub(crate) fn entry_points_mv(self) -> (&'static str, &'static str) {
        match self {
            Self::LightMapped => ("vs_lmap_mv", "fs_lmap"),
            Self::Terrain => ("vs_terrain_mv", "fs_terrain"),
            Self::VertexLit => ("vs_vert_mv", "fs_vert"),
            Self::Tree => ("vs_tree_mv", "fs_vert"),
            Self::Wallmark => ("vs_wmark_mv", "fs_vert"),
            Self::SelfLight => ("vs_simple_mv", "fs_simple"),
            Self::LightPlanes => ("vs_lplanes_mv", "fs_lplanes"),
            Self::Model => ("vs_model_mv", "fs_model"),
            Self::ModelEnv => ("vs_model_env_mv", "fs_model_env"),
            Self::ModelSelfLight => ("vs_model_simple_mv", "fs_simple"),
            Self::ModelLightPlanes => ("vs_model_lplanes_mv", "fs_lplanes"),
        }
    }
}

/// The vertex program of a surface's light elements (2 point, 3 spot;
/// docs/behavior/dynamic-lights.md section 6.5), with `add_point` or
/// `add_spot`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LightProgram {
    /// `lmap_*`, `impl_*` (the light-mapped layout).
    LightMapped,
    /// `vert_*`, `simple_*` (the vertex-lit layout).
    VertexLit,
    /// `wmark_*`.
    Wallmark,
    /// `tree_s_*` with object LOD, else `tree_w_*`.
    Tree,
    /// `model_def_*`.
    Model,
}

impl LightProgram {
    pub(crate) const ALL: [Self; 5] = [
        Self::LightMapped,
        Self::VertexLit,
        Self::Wallmark,
        Self::Tree,
        Self::Model,
    ];

    pub(crate) fn entry_point(self) -> &'static str {
        match self {
            Self::LightMapped => "vs_light_lmap",
            Self::VertexLit => "vs_light_vert",
            Self::Wallmark => "vs_light_wmark",
            Self::Tree => "vs_light_tree",
            Self::Model => "vs_light_model",
        }
    }

    pub(crate) fn entry_point_mv(self) -> &'static str {
        match self {
            Self::LightMapped => "vs_light_lmap_mv",
            Self::VertexLit => "vs_light_vert_mv",
            Self::Wallmark => "vs_light_wmark_mv",
            Self::Tree => "vs_light_tree_mv",
            Self::Model => "vs_light_model_mv",
        }
    }

    /// The vertex layout the program reads.
    pub fn layout(self) -> VertexLayout {
        match self {
            Self::LightMapped => VertexLayout::Level(Layout::LightMapped),
            Self::VertexLit | Self::Wallmark => VertexLayout::Level(Layout::VertexLit),
            Self::Tree => VertexLayout::Level(Layout::Tree),
            Self::Model => VertexLayout::Model,
        }
    }
}

/// A shader's light elements (dynamic-lights.md section 6.1): their vertex
/// program, alpha reference and priority. Only priorities 0 and 1 are ever
/// lit (section 5.5, rule 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightElement {
    pub program: LightProgram,
    /// Passes when alpha·255 > it.
    pub alpha_ref: u8,
    pub priority: u8,
}

/// Blending of a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blend {
    Off,
    /// Source alpha / inverse source alpha.
    Alpha,
    /// Source alpha / one.
    Add,
}

/// How a surface is drawn: the normal pass of its shader entry. `T` is
/// the texture: a name while resolving, a [`Texture`] when drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface<T> {
    pub program: Program,
    pub blend: Blend,
    pub depth_write: bool,
    pub fog: bool,
    /// Alpha test reference: passes when alpha·255 > ref.
    pub alpha_ref: Option<u8>,
    /// `dt_params` scale when element 0 uses the detail texture.
    pub detail_scale: Option<f32>,
    pub priority: u8,
    pub strict: bool,
    /// Trees: object LOD (no wave in element 0).
    pub object_lod: bool,
    /// Base, second (light map), hemi map, detail.
    pub textures: [Option<T>; 4],
    /// The cube environment map (`MODELEbB`, model-shading.md 4).
    pub env: Option<T>,
    /// The light elements, if the shader has them.
    pub light: Option<LightElement>,
}

impl<T> Surface<T> {
    pub fn map_textures<U>(self, mut f: impl FnMut(T) -> Option<U>) -> Surface<U> {
        let [a, b, c, d] = self.textures;
        Surface {
            program: self.program,
            blend: self.blend,
            depth_write: self.depth_write,
            fog: self.fog,
            alpha_ref: self.alpha_ref,
            detail_scale: self.detail_scale,
            priority: self.priority,
            strict: self.strict,
            object_lod: self.object_lod,
            textures: [
                a.and_then(&mut f),
                b.and_then(&mut f),
                c.and_then(&mut f),
                d.and_then(&mut f),
            ],
            env: self.env.and_then(&mut f),
            light: self.light,
        }
    }
}

/// A tree instance's stored lighting (ogf.md section 5): scale and bias
/// (r, g, b, hemi, sun).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TreeLight {
    pub scale: [f32; 5],
    pub bias: [f32; 5],
}

/// One draw of the static world: `index_count` indices of index buffer
/// `index_buffer` from `first_index`, each relative to `first_vertex` of
/// vertex buffer `vertex_buffer`, with surface `surface`. An object's draw
/// (`object` set) reads [`ObjectGeometry`] instead, or with `kept` set the
/// renderer's kept geometry, and its buffer indices are ignored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldDraw {
    pub surface: u32,
    pub vertex_buffer: u32,
    pub first_vertex: u32,
    pub index_buffer: u32,
    pub first_index: u32,
    pub index_count: u32,
    /// Model to world.
    pub transform: Mat4,
    /// Bounding sphere: centre, radius.
    pub sphere: [f32; 4],
    pub tree: Option<TreeLight>,
    /// An object's `L_dynamic_props` (model-shading.md 6).
    pub object: Option<[f32; 4]>,
    /// A draw's detail windows: `[first, count]` of
    /// [`ObjectGeometry::windows`], each window within the draw's range;
    /// count 0 draws the range whole.
    pub windows: [u32; 2],
    /// An object's draw from the chunk of the kept geometry
    /// (`Renderer::keep_geometry`): its range is the chunk's, its indices
    /// counted from the chunk's first vertex.
    pub kept: Option<u32>,
}

/// Set in a kept chunk's number for a chunk of a level's own geometry,
/// kept until the level's world is made (`Renderer::keep_geometry`),
/// beside the prefetched models' kept while the game type stays.
pub const LEVEL_CHUNK: u32 = 1 << 31;

/// Bytes of one draw's record in the draws buffer.
pub(crate) const DRAW_BYTES: usize = 144;
/// RGBA32F texels per draw record, and records per row of the draws
/// texture (world.wgsl's `DRAW_TEXELS`, `DRAWS_PER_ROW`): WebGL 2's vertex
/// programs have no storage buffers.
pub(crate) const DRAW_TEXELS: u32 = (DRAW_BYTES / 16) as u32;
pub(crate) const DRAWS_PER_ROW: u32 = 64;

/// Bytes of the frame constants.
pub(crate) const FRAME_BYTES: u64 = 480;

/// The blended environment's values the passes use (section 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldLight {
    pub ambient: [f32; 3],
    pub hemi: [f32; 3],
    pub sun_color: [f32; 3],
    /// The direction sunlight travels.
    pub sun_dir: [f32; 3],
    /// The fog unit's colour (already truncated to bytes).
    pub fog_color: [f32; 3],
    pub fog_near: f32,
    pub fog_far: f32,
}

/// The world as seen in one frame.
#[derive(Clone, Debug)]
pub struct WorldFrame {
    pub world: World,
    /// Start-position.md sections 6 and 7.
    pub view: Mat4,
    pub projection: Mat4,
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    /// Vertical field of view in degrees (size culling, 10.2).
    pub fov_y_degrees: f32,
    pub light: WorldLight,
    /// Seconds (tree sway, cloud drift).
    pub time: f32,
    /// The sky's values; `None` draws no sky.
    pub sky: Option<SkyFrame>,
    /// What shows where nothing is drawn (RGB, 0 … 1).
    pub clear: [f32; 3],
    /// The particle effects drawn (particle-drawing.md), each with its
    /// place in the frame, and the glows (glows.md section 6).
    pub particles: Vec<crate::particles::ParticleBatch>,
    /// The frame's dynamic light passes in their order
    /// (dynamic-lights.md 5.1).
    pub lights: Vec<LightPass>,
    /// How the frame reaches the screen (frame-presentation.md).
    pub presentation: crate::present::Presentation,
    /// The screen-effect values handed over for this frame
    /// (frame-presentation.md 2.2); `None` keeps those in force.
    pub effects: Option<crate::present::ScreenEffects>,
    /// The detail objects drawn (detail-objects.md 5.4, 6).
    pub details: Option<crate::details::DetailFrame>,
    /// The billboard groups' billboards drawn (static-shading.md 8.4).
    pub billboards: Option<crate::billboards::BillboardFrame>,
    /// The projected light texture's cells drawn and its receivers
    /// (object-projected-light.md); `None` draws every object with
    /// element 1.
    pub projected: Option<ProjectedFrame>,
    /// The samplers' filtering in force.
    pub filtering: Filtering,
    /// `r__geometry_lod` (section 10.2; object-detail-level.md 1).
    pub geometry_lod: f32,
    /// By world draw: those the camera pass keeps (visibility-scope.md 5);
    /// `None` draws every one that may show.
    pub drawn: Option<std::sync::Arc<Vec<bool>>>,
    /// Per-eye cameras and destination viewports when drawing a stereo XR
    /// world frame (`docs/architecture/vr.md` §Stereo rendering); `None` for
    /// a single-view frame.
    pub stereo: Option<[crate::xr::EyeView; 2]>,
    /// The first-person models submitted (hud-first-person-model.md 5.3);
    /// `None` submits none.
    pub first_person: Option<FirstPersonFrame>,
}

/// The first-person list of a frame (hud-first-person-model.md 5.3): its
/// draws, each placed by its transform *H*, drawn first in the frame
/// after the depth clear with `projection` (view-projection.md 4) and the
/// depth range [0, 0.02], without a frustum test; a strict-sorted one is
/// drawn in the frame's strict-sorted step with the frame's projection
/// instead. They are left out of every other pass of the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct FirstPersonFrame {
    pub projection: Mat4,
    /// Indices among the draws the world was created with.
    pub draws: Vec<usize>,
}

/// The upper end of the depth range the first-person list is drawn with
/// (hud-first-person-model.md 5.3 step 2).
pub const FIRST_PERSON_DEPTH: f32 = 0.02;

/// Active camera parameters for one world pass (the primary view of a
/// [`WorldFrame`], or one stereo [`crate::xr::EyeView`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CameraView {
    pub(crate) eye: [f32; 3],
    pub(crate) forward: [f32; 3],
    pub(crate) fov_y_degrees: f32,
    pub(crate) view: Mat4,
    pub(crate) projection: Mat4,
}

impl WorldFrame {
    pub(crate) fn camera_view(&self) -> CameraView {
        CameraView {
            eye: self.eye,
            forward: self.forward,
            fov_y_degrees: self.fov_y_degrees,
            view: self.view,
            projection: self.projection,
        }
    }
}

impl CameraView {
    pub(crate) fn from_eye(eye: &crate::xr::EyeView) -> Self {
        Self {
            eye: eye.eye,
            forward: eye.forward,
            fov_y_degrees: eye.fov_y_degrees,
            view: eye.view,
            projection: eye.projection,
        }
    }
}

/// A cell of the projected light texture to draw
/// (object-projected-light.md 4).
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectedCell {
    /// Drawn when new to the renderer for its slot (unique to each giving
    /// out of a slot in a level's run, from 1).
    pub version: u64,
    pub slot: u32,
    /// Its camera ([`cell_view_projection`]).
    pub view_projection: Mat4,
    /// The clear colour's bytes R, G, B, A.
    pub clear: [u8; 4],
    /// The draws it draws with element 4, by their index among the draws
    /// the world was made with.
    pub draws: Vec<u32>,
}

/// An object draw of a receiver, with its slot's constants (section 6).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedReceiver {
    /// Its index among the draws the world was made with.
    pub draw: u32,
    pub slot: u32,
    /// The recorded centre C′ and h = 1.1 R.
    pub centre: [f32; 3],
    pub h: f32,
}

/// The projected light texture's part of a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectedFrame {
    /// Every slot's cell as last given out.
    pub cells: Vec<std::sync::Arc<ProjectedCell>>,
    pub receivers: Vec<ProjectedReceiver>,
    /// `r1_lmodel_lerp`.
    pub lerp: f32,
}

/// Cells per row of the projected light texture, their size and the
/// texture's (section 2).
pub const CELLS_PER_ROW: u32 = 10;
pub const CELL_SIZE: u32 = 51;
pub const PROJECTOR_SIZE: u32 = 512;
/// Slots, and so cells drawn and receivers, a frame (section 2).
pub const RECEIVER_SLOTS: u32 = 100;

/// The camera of a cell for recorded centre `c` and `h` (section 4.1):
/// eye 200 m above `c` looking down, image x along world +x and y along
/// +z, the depth window from 0.001 m above `c` to 7 + h below it; clip =
/// (P, 1) · M with x_n, y_n, z_n of 4.1.
pub fn cell_view_projection(c: [f32; 3], h: f32) -> Mat4 {
    let k = 200.0 / h;
    let q = (207.0 + h) / (207.0 + h - 199.999);
    [
        [k, 0.0, 0.0, 0.0],
        [0.0, 0.0, -q, -1.0],
        [0.0, k, 0.0, 0.0],
        [-k * c[0], -k * c[2], q * (c[1] + 0.001), c[1] + 200.0],
    ]
}

/// One dynamic light's pass (docs/behavior/dynamic-lights.md sections 5,
/// 6): the static draws and objects its frustum meets are drawn again
/// with their light element, adding to the image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightPass {
    /// Element 3 (spot) or 2 (point).
    pub spot: bool,
    /// `L_dynamic_pos`.
    pub position: [f32; 4],
    /// `L_dynamic_color`.
    pub colour: [f32; 4],
    /// `L_dynamic_xform`.
    pub xform: Mat4,
    /// M = V · Q_L: the light's frustum is its clip volume (5.3).
    pub frustum: Mat4,
}

/// The attenuation textures of the light passes (section 6.4):
/// `internal\internal_light_att`, `…_attclip`, `…_attpoint`.
#[derive(Clone, Debug)]
pub struct LightTextures {
    pub att: Texture,
    pub attclip: Texture,
    pub attpoint: Texture,
}

/// Bytes of one light pass's constants, a uniform buffer offset apart.
pub(crate) const LIGHT_SLOT: u64 = 256;
/// Light passes the constants buffer holds at first; it grows beyond.
pub(crate) const LIGHT_SLOTS: u64 = 64;

/// A frustum's planes (a, b, c, d), `a x + b y + c z + d ≥ 0` inside,
/// normalised, from a row-vector clip matrix (0 ≤ z ≤ w).
pub(crate) fn frustum_planes(m: &Mat4) -> [[f32; 4]; 6] {
    let col = |c: usize| [m[0][c], m[1][c], m[2][c], m[3][c]];
    let (x, y, z, w) = (col(0), col(1), col(2), col(3));
    let plane = |p: [f32; 4]| {
        let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-20);
        p.map(|v| v / l)
    };
    let add = |a: [f32; 4], b: [f32; 4], s: f32| std::array::from_fn(|i| a[i] + s * b[i]);
    [
        plane(add(w, x, 1.0)),
        plane(add(w, x, -1.0)),
        plane(add(w, y, 1.0)),
        plane(add(w, y, -1.0)),
        plane(z),
        plane(add(w, z, -1.0)),
    ]
}

/// Whether a sphere is not outside the planes by more than its radius.
pub(crate) fn meets(planes: &[[f32; 4]; 6], s: [f32; 4]) -> bool {
    planes
        .iter()
        .all(|p| p[0] * s[0] + p[1] * s[1] + p[2] * s[2] + p[3] >= -s[3])
}

/// A kept draw whose surface has light elements of priority 0 or 1
/// (section 5.5, rule 4).
#[derive(Clone, Copy, Debug)]
pub(crate) struct LitDraw {
    /// Its index among the kept draws (its record).
    pub(crate) kept: u32,
    pub(crate) program: LightProgram,
    pub(crate) surface: u32,
    pub(crate) first_vertex: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey {
    pub(crate) program: Program,
    pub(crate) blend: Blend,
    pub(crate) depth_write: bool,
}

/// A level vertex's draw where draws share it (world.wgsl's `SHARED`).
pub(crate) const SHARED: u32 = u32::MAX;

pub(crate) fn push_vec4(out: &mut Vec<u8>, v: [f32; 4]) {
    for c in v {
        out.extend_from_slice(&c.to_le_bytes());
    }
}

pub(crate) fn push_mat(out: &mut Vec<u8>, m: &Mat4) {
    for row in m {
        push_vec4(out, *row);
    }
}

pub(crate) fn vec4(v: [f32; 3], w: f32) -> [f32; 4] {
    [v[0], v[1], v[2], w]
}

/// The frame constants of `frame` ([`FRAME_BYTES`]) with `cam` and
/// `view_projection`, and `ssa_min` computed at `lod_size`.
pub(crate) fn frame_constants(
    frame: &WorldFrame,
    cam: &CameraView,
    view_projection: &Mat4,
    lod_size: (u32, u32),
) -> Vec<u8> {
    frame_constants_multiview(
        frame,
        &[cam, cam],
        &[view_projection, view_projection],
        lod_size,
    )
}

/// The frame constants of `frame` ([`FRAME_BYTES`]) for single-pass stereo
/// multiview (`cams[0]` / `view_projections[0]` for view 0, `cams[1]` /
/// `view_projections[1]` for view 1), with each eye's `ssa_min` evaluated at
/// `lod_size`.
pub(crate) fn frame_constants_multiview(
    frame: &WorldFrame,
    cams: &[&CameraView; 2],
    view_projections: &[&Mat4; 2],
    lod_size: (u32, u32),
) -> Vec<u8> {
    let lerp = frame.projected.as_ref().map_or(0.0, |p| p.lerp);
    pack_frame_constants_multiview(
        &frame.light,
        frame.time,
        frame.geometry_lod,
        frame.filtering.mip_bias,
        lerp,
        cams,
        view_projections,
        lod_size,
    )
}

#[allow(clippy::too_many_arguments)]
fn pack_frame_constants_multiview(
    l: &WorldLight,
    time: f32,
    geometry_lod: f32,
    mip_bias: f32,
    lerp: f32,
    cams: &[&CameraView; 2],
    view_projections: &[&Mat4; 2],
    lod_size: (u32, u32),
) -> Vec<u8> {
    let (wave, wind) = sway_constants(time);
    let mut constants = Vec::with_capacity(FRAME_BYTES as usize);
    let eye_vec = |c: &CameraView| {
        vec4(
            c.eye,
            ssa_min(lod_size.0, lod_size.1, c.fov_y_degrees, geometry_lod),
        )
    };
    push_mat(&mut constants, view_projections[0]);
    push_mat(&mut constants, &cams[0].view);
    push_vec4(&mut constants, eye_vec(cams[0]));
    push_vec4(&mut constants, vec4(cams[0].forward, mip_bias));
    push_vec4(&mut constants, vec4(l.ambient, 0.0));
    push_vec4(&mut constants, vec4(l.hemi, 0.0));
    push_vec4(&mut constants, vec4(l.sun_color, 0.0));
    push_vec4(&mut constants, vec4(l.sun_dir, 0.0));
    push_vec4(
        &mut constants,
        fog_plane(view_projections[0], l.fog_near, l.fog_far),
    );
    push_vec4(&mut constants, vec4(l.fog_color, 0.0));
    push_vec4(&mut constants, wave);
    push_vec4(&mut constants, wind);
    push_vec4(&mut constants, [lerp, 0.0, 0.0, 0.0]);
    push_mat(&mut constants, view_projections[1]);
    push_mat(&mut constants, &cams[1].view);
    push_vec4(&mut constants, eye_vec(cams[1]));
    push_vec4(&mut constants, vec4(cams[1].forward, mip_bias));
    push_vec4(
        &mut constants,
        fog_plane(view_projections[1], l.fog_near, l.fog_far),
    );
    debug_assert_eq!(constants.len(), FRAME_BYTES as usize);
    constants
}

/// The trees' `wave` and `wind` of the frame's global time `t` (seconds,
/// single precision), as docs/behavior/tree-sway.md section 2 computes
/// them, in single precision with its constants: `wave` = (0.1, 0.01,
/// 0.11, *t*) · 1/(2π); `wind` = (sin *a*, 0, cos *a*, 0), *a* = *t* · 0.2π,
/// over its length, times 0.005. The sine, cosine, square root and
/// reciprocal are taken in double precision and rounded to single (the
/// original's x87 precision mode is unestablished, section 7).
pub fn sway_constants(t: f32) -> ([f32; 4], [f32; 4]) {
    let inv_tau = f32::from_bits(0x3E22_F983);
    let k = f32::from_bits(0x3F20_D97C);
    let length = f32::from_bits(0x3BA3_D70A);
    let spatial = [0x3DCC_CCCD, 0x3C23_D70A, 0x3DE1_47AE].map(f32::from_bits);
    let wave = [
        spatial[0] * inv_tau,
        spatial[1] * inv_tau,
        spatial[2] * inv_tau,
        t * inv_tau,
    ];
    let a = f64::from(t * k);
    let (x, z) = (a.sin() as f32, a.cos() as f32);
    let sum = x * x + 0.0 * 0.0 + z * z + 0.0 * 0.0;
    let inv = (1.0 / f64::from(sum).sqrt()) as f32;
    let wind = [x * inv * length, 0.0, z * inv * length, 0.0];
    (wave, wind)
}

/// The light pass `l`'s constants, the start of its slot of
/// [`LIGHT_SLOT`] bytes.
pub(crate) fn light_constants(l: &LightPass) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(112);
    push_vec4(&mut bytes, l.position);
    push_vec4(&mut bytes, l.colour);
    push_mat(&mut bytes, &l.xform);
    push_vec4(&mut bytes, [f32::from(u8::from(l.spot)), 0.0, 0.0, 0.0]);
    bytes
}

/// `a · b`, row-vector convention.
pub fn multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// `projection` followed by Direct3D 9's pixel centres in a target of
/// `size` (frame-presentation.md, conventions): Direct3D 9 puts pixel
/// (i, j)'s centre at viewport position (i, j), WebGL at (i + 0.5,
/// j + 0.5), so clip positions move half a pixel right and down
/// (x + w / W, y − w / H; clip y points up) to sample as Direct3D 9 does.
pub fn d3d9_pixel_centres(projection: &Mat4, size: (u32, u32)) -> Mat4 {
    let mut shift: Mat4 =
        std::array::from_fn(|r| std::array::from_fn(|c| f32::from(u8::from(r == c))));
    shift[3][0] = 1.0 / size.0 as f32;
    shift[3][1] = -1.0 / size.1 as f32;
    multiply(projection, &shift)
}

/// [`d3d9_pixel_centres`] with its clip `y` output column negated so naga's
/// `ADJUST_COORDINATE_SPACE` (`-gl_Position.y`) places D3D9 row `0` (picture
/// top) at OpenGL row `size.1 - 1` (viewport top) when drawing straight into a
/// bottom-up external framebuffer (`docs/architecture/vr.md` §Stereo rendering).
pub fn d3d9_pixel_centres_flipped_y(projection: &Mat4, size: (u32, u32)) -> Mat4 {
    let mut m = d3d9_pixel_centres(projection, size);
    for row in &mut m {
        row[1] = -row[1];
    }
    m
}

/// fog_plane from the view-projection matrix (section 9.3): with
/// q = third column + fourth column and ℓ = |q.xyz|,
/// (−q.xyz / (ℓ (far − near)), 1 − (q.w/ℓ − near)/(far − near)).
pub fn fog_plane(view_projection: &Mat4, fog_near: f32, fog_far: f32) -> [f32; 4] {
    let q: [f32; 4] = std::array::from_fn(|r| view_projection[r][2] + view_projection[r][3]);
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt();
    let span = fog_far - fog_near;
    [
        -q[0] / (l * span),
        -q[1] / (l * span),
        -q[2] / (l * span),
        1.0 - (q[3] / l - fog_near) / span,
    ]
}

/// ssa_min for a `width` × `height` render target, vertical field of view
/// `fov` degrees and `r__geometry_lod` `geometry_lod` (section 10.2).
pub fn ssa_min(width: u32, height: u32, fov: f32, geometry_lod: f32) -> f32 {
    let k = 1.0 / ((geometry_lod + 1e-7) * (90.0 / fov).powi(2) * width as f32 * height as f32);
    12.25 * k
}

/// What a draw's call needs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawCall {
    pub(crate) surface: u32,
    pub(crate) vertex_buffer: u32,
    pub(crate) index_buffer: u32,
    pub(crate) first_index: u32,
    pub(crate) index_count: u32,
    pub(crate) first_vertex: i32,
}

/// Whether a draw with bounding sphere `s` may show in a frame with view
/// frustum `planes`, camera position `eye` and `ssa_min`: false only where
/// the shaders would drop all of it (outside the clip volume, or below
/// ssa_min, section 10.2), with margins so that rounding never culls what
/// they would draw.
pub(crate) fn may_show(s: [f32; 4], planes: &[[f32; 4]; 6], eye: [f32; 3], ssa_min: f32) -> bool {
    if s[3] <= 0.0 {
        // The shaders' size test never passes.
        return false;
    }
    let r = s[3] * 1.001 + 0.01;
    if planes
        .iter()
        .any(|p| p[0] * s[0] + p[1] * s[1] + p[2] * s[2] + p[3] < -r)
    {
        return false;
    }
    let d2: f32 = (0..3).map(|i| (eye[i] - s[i]).powi(2)).sum();
    s[3] / (d2 + 1e-5) > ssa_min * 0.99
}

/// Whether a draw with bounding sphere `s` may show in either stereo eye
/// (`planes` and `ssa_min` per eye): kept whenever left OR right keeps it, so
/// single-pass multiview never culls geometry visible at either eye's outer
/// frustum edge (`docs/architecture/vr.md` §Stereo rendering).
pub(crate) fn may_show_multiview(
    s: [f32; 4],
    planes: &[[[f32; 4]; 6]; 2],
    eyes: [[f32; 3]; 2],
    ssa_min: [f32; 2],
) -> bool {
    may_show(s, &planes[0], eyes[0], ssa_min[0]) || may_show(s, &planes[1], eyes[1], ssa_min[1])
}

thread_local! {
    /// The world's draw calls emitted in the frame being encoded, by
    /// [`Kind`] (#443).
    pub(crate) static EMITTED: std::cell::Cell<[u32; 5]> = const { std::cell::Cell::new([0; 5]) };
}

/// The kinds of the world's draw calls, for the diagnostic log (#443).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Merged,
    Single,
    Object,
    Light,
    Strict,
}

/// The names of [`Kind`]s, in order.
pub const CALL_KINDS: [&str; 5] = ["merged", "single", "object", "light", "strict"];

/// Counts a draw call of `kind` in [`EMITTED`].
pub(crate) fn emitted(kind: Kind) {
    let mut e = EMITTED.get();
    e[kind as usize] += 1;
    EMITTED.set(e);
}

/// One step of the static world: its draws in their fixed order, and the
/// groups they are drawn in (ranges of `order`): consecutive draws of one
/// surface and buffers whose vertices are their own and whose index ranges
/// follow one another, else a draw alone.
pub(crate) struct Step {
    pub(crate) order: Vec<u32>,
    pub(crate) groups: Vec<std::ops::Range<u32>>,
}

/// Most draws in a group: a group drawn whole for one draw that may show
/// draws the others' vertices too, which yield no pixels.
pub(crate) const MAX_GROUP: u32 = 16;

impl Step {
    pub(crate) fn new(order: Vec<u32>, calls: &[DrawCall], exclusive: &[bool]) -> Self {
        let mut groups: Vec<std::ops::Range<u32>> = Vec::new();
        for (k, &i) in order.iter().enumerate() {
            let d = &calls[i as usize];
            let joins = groups.last().is_some_and(|g| {
                let j = order[g.end as usize - 1];
                let p = &calls[j as usize];
                exclusive[i as usize]
                    && exclusive[j as usize]
                    && (p.surface, p.vertex_buffer, p.index_buffer)
                        == (d.surface, d.vertex_buffer, d.index_buffer)
                    && p.first_index + p.index_count == d.first_index
            });
            match groups.last_mut() {
                Some(g) if joins && g.end - g.start < MAX_GROUP => g.end += 1,
                _ => groups.push(k as u32..k as u32 + 1),
            }
        }
        Self { order, groups }
    }
}

pub(crate) fn draw_record(surface: &Surface<Texture>, d: &WorldDraw, out: &mut Vec<u8>) {
    push_mat(out, &d.transform);
    push_vec4(out, d.sphere);
    let (scale, bias, sun) = match &d.tree {
        // An object's L_dynamic_props in c_scale's place.
        None if d.object.is_some() => (d.object.unwrap_or_default(), [0.0; 4], [0.0; 2]),
        Some(t) => {
            let f = |v: [f32; 5]| v.map(|c| c * TREE_FACTOR);
            let (s, b) = (f(t.scale), f(t.bias));
            (
                [s[0], s[1], s[2], s[3]],
                [b[0], b[1], b[2], b[3]],
                [s[4], b[4]],
            )
        }
        None => ([0.0; 4], [0.0; 4], [0.0; 2]),
    };
    push_vec4(out, scale);
    push_vec4(out, bias);
    push_vec4(
        out,
        [
            sun[0],
            sun[1],
            surface.detail_scale.unwrap_or(0.0),
            surface.alpha_ref.map_or(-1.0, f32::from),
        ],
    );
    push_vec4(out, flags_texel(surface, None));
}

/// A draw record's last texel: fog, the tree object LOD, the light
/// elements' alpha reference and an object's first render matrix + 1 (0:
/// drawn at rest).
pub(crate) fn flags_texel<T>(surface: &Surface<T>, bones: Option<u32>) -> [f32; 4] {
    [
        f32::from(u8::from(surface.fog)),
        f32::from(u8::from(surface.object_lod)),
        surface.light.map_or(0.0, |l| f32::from(l.alpha_ref)),
        bones.map_or(0.0, |b| (b + 1) as f32),
    ]
}

/// Most bytes of a buffer the CPU holds at once while streaming it to the
/// GPU.
pub const UPLOAD_PIECE: usize = 2 << 20;

/// An index range of a stored index buffer, uploaded with `base` added at
/// index `at` of the rebased buffer (the level's draws read vertex buffer
/// `vb` from vertex 0).
#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub(crate) at: u32,
    pub(crate) first: u32,
    pub(crate) count: u32,
    pub(crate) base: u32,
    pub(crate) vb: u32,
}

/// What the upload learns of a level segment: the first draw using it, how
/// many do, and the vertices its indices reach (`[min, max]`, empty while
/// `min > max`).
#[derive(Clone, Copy)]
pub(crate) struct SegmentUse {
    pub(crate) draw: u32,
    pub(crate) uses: u32,
    pub(crate) span: [u32; 2],
}

/// Where each draw's rebased index range begins, by (object draw, index
/// buffer, first index, index count, base vertex).
/// A draw's index range: (object draw, index buffer, first index, index
/// count, base vertex).
pub(crate) type RangeKey = (bool, u32, u32, u32, u32);

#[derive(Default)]
pub(crate) struct Rebased(pub(crate) HashMap<RangeKey, u32>);

impl Rebased {
    pub(crate) fn key(d: &WorldDraw) -> (bool, u32, u32, u32, u32) {
        (
            d.object.is_some(),
            d.index_buffer,
            d.first_index,
            d.index_count,
            d.first_vertex,
        )
    }

    /// Places `d`'s range with `place` (which returns where it begins)
    /// unless a draw with the same range and base placed it already.
    pub(crate) fn add(&mut self, d: &WorldDraw, place: impl FnOnce() -> u32) {
        self.0.entry(Self::key(d)).or_insert_with(place);
    }

    pub(crate) fn first_index(&self, d: &WorldDraw) -> u32 {
        self.0.get(&Self::key(d)).copied().unwrap_or(d.first_index)
    }
}

/// Fills `out`, the bytes from `at` of a rebased index buffer laid out by
/// `segments` (32-bit indices when `wide`, else 16-bit), from stored index
/// buffer `source` of `geom`, widening each segment's span in `uses` by
/// the vertices it reaches.
pub(crate) fn fill_rebased(
    geom: &mut dyn GeomSource,
    source: GeomBuffer,
    segments: &[Segment],
    uses: &mut [SegmentUse],
    wide: bool,
    at: u64,
    out: &mut [u8],
) -> io::Result<()> {
    let size = if wide { 4 } else { 2 };
    let first = (at / size) as u32;
    let n = (out.len() / size as usize) as u32;
    let mut k = segments.partition_point(|s| s.at + s.count <= first);
    let mut done = 0;
    let mut stored = Vec::new();
    while done < n {
        let s = segments
            .get(k)
            .ok_or_else(|| io::Error::other("rebased indices past their ranges"))?;
        let from = first + done - s.at;
        let take = (s.count - from).min(n - done);
        stored.resize(2 * take as usize, 0);
        geom.read(source, 2 * u64::from(s.first + from), &mut stored)?;
        let dst = &mut out[size as usize * done as usize..size as usize * (done + take) as usize];
        let span = &mut uses[k].span;
        for (j, pair) in stored.as_chunks::<2>().0.iter().enumerate() {
            let index = u32::from(u16::from_le_bytes(*pair)) + s.base;
            span[0] = span[0].min(index);
            span[1] = span[1].max(index);
            if wide {
                dst[4 * j..4 * j + 4].copy_from_slice(&index.to_le_bytes());
            } else {
                let index = u16::try_from(index).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "a rebased index passes 16 bits")
                })?;
                dst[2 * j..2 * j + 2].copy_from_slice(&index.to_le_bytes());
            }
        }
        done += take;
        k += 1;
    }
    Ok(())
}

/// Each level vertex buffer's vertices that one draw alone reaches, as
/// sorted `(first, last, draw)`: those of segments used by one draw whose
/// spans meet no other segment's on the same buffer.
pub(crate) fn owned_spans(
    segments: &[Vec<Segment>],
    uses: &[Vec<SegmentUse>],
    vertex_buffers: usize,
) -> Vec<Vec<(u32, u32, u32)>> {
    let mut spans: Vec<Vec<(u32, u32, u32, bool)>> = vec![Vec::new(); vertex_buffers];
    for (segments, uses) in segments.iter().zip(uses) {
        for (s, u) in segments.iter().zip(uses) {
            if u.span[0] <= u.span[1] {
                spans[s.vb as usize].push((u.span[0], u.span[1], u.draw, u.uses == 1));
            }
        }
    }
    spans
        .into_iter()
        .map(|mut v| {
            v.sort_unstable();
            let mut owned = Vec::with_capacity(v.len());
            // The furthest vertex reached by the spans before each.
            let mut reach: Option<u32> = None;
            for (i, &(first, last, draw, single)) in v.iter().enumerate() {
                let before = reach.is_some_and(|r| r >= first);
                let after = v.get(i + 1).is_some_and(|n| n.0 <= last);
                if single && !before && !after {
                    owned.push((first, last, draw));
                }
                reach = Some(reach.map_or(last, |r| r.max(last)));
            }
            owned
        })
        .collect()
}

/// Fills `out`, the bytes from `at` of vertex buffer `vb`'s draw ids: each
/// vertex's owning draw, else [`SHARED`].
pub(crate) fn fill_draw_ids(owned: &[(u32, u32, u32)], at: u64, out: &mut [u8]) {
    let first = (at / 4) as u32;
    let mut k = owned.partition_point(|o| o.1 < first);
    for (j, slot) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let v = first + j as u32;
        while owned.get(k).is_some_and(|o| o.1 < v) {
            k += 1;
        }
        let id = match owned.get(k) {
            Some(&(f, _, draw)) if f <= v => draw,
            _ => SHARED,
        };
        slot.copy_from_slice(&id.to_le_bytes());
    }
}

/// Fills `out`, the bytes from `at` of the objects' rebased index buffer
/// laid out by `segments` (32-bit indices when `wide`, else 16-bit), from
/// the objects' `indices`; past the last segment with zeros (a buffer is at
/// least 4 bytes).
pub(crate) fn fill_object_rebased(
    indices: &[u16],
    segments: &[Segment],
    wide: bool,
    at: u64,
    out: &mut [u8],
) -> io::Result<()> {
    let size = if wide { 4 } else { 2 };
    let first = (at / size as u64) as u32;
    let mut k = segments.partition_point(|s| s.at + s.count <= first);
    for (j, slot) in out.chunks_exact_mut(size).enumerate() {
        let i = first + j as u32;
        while segments.get(k).is_some_and(|s| s.at + s.count <= i) {
            k += 1;
        }
        let Some(s) = segments.get(k) else {
            slot.fill(0);
            continue;
        };
        let stored = indices
            .get((s.first + i - s.at) as usize)
            .ok_or_else(|| io::Error::other("the objects' indices changed"))?;
        let index = u32::from(*stored) + s.base;
        if wide {
            slot.copy_from_slice(&index.to_le_bytes());
        } else {
            slot.copy_from_slice(&(index as u16).to_le_bytes());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sway_constants() {
        // tree-sway.md section 6's worked values.
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a} against {b}");
        let (wave, wind) = sway_constants(0.0);
        assert_eq!(wind, [0.0, 0.0, 0.005, 0.0]);
        assert_eq!(wave[3], 0.0);
        near(wave[0], 0.1 / std::f32::consts::TAU);
        near(wave[1], 0.01 / std::f32::consts::TAU);
        near(wave[2], 0.11 / std::f32::consts::TAU);
        let (_, wind) = sway_constants(2.5);
        near(wind[0], 0.005);
        near(wind[2], 0.0);
        let (wave, wind) = sway_constants(120.0);
        assert!((wave[3] - 19.0986).abs() < 1e-4);
        near(wind[0], 0.0);
        near(wind[2], 0.005);
        // Every component single precision of the spec's constants.
        assert_eq!(wave[3], 120.0 * f32::from_bits(0x3E22_F983));
    }

    #[test]
    fn a_cell_camera() {
        // object-projected-light.md 4.1: at the depth of C′ the image spans
        // C′ ± h; the depth window from 0.001 m above C′ to 7 + h below.
        let (c, h) = ([10.0, 2.0, -5.0], 0.5);
        let m = cell_view_projection(c, h);
        let clip = |p: [f32; 3]| -> [f32; 3] {
            let v: [f32; 4] =
                std::array::from_fn(|j| p[0] * m[0][j] + p[1] * m[1][j] + p[2] * m[2][j] + m[3][j]);
            [v[0] / v[3], v[1] / v[3], v[2] / v[3]]
        };
        let n = clip([c[0] + h, c[1], c[2] - h]);
        assert!(
            (n[0] - 1.0).abs() < 1e-5 && (n[1] + 1.0).abs() < 1e-5,
            "{n:?}"
        );
        assert!(clip([c[0], c[1] + 0.001, c[2]])[2].abs() < 1e-4);
        assert!((clip([c[0], c[1] - 7.0 - h, c[2]])[2] - 1.0).abs() < 1e-4);
    }

    /// The objects' rebased indices filled piece by piece match the whole
    /// buffer made at once, 16- and 32-bit, a piece starting mid-segment,
    /// zeros past the last.
    #[test]
    fn object_indices_rebase_piece_by_piece() {
        let indices: Vec<u16> = (0..40).map(|i| (i * 7 % 23) as u16).collect();
        let segments = [
            Segment {
                at: 0,
                first: 3,
                count: 9,
                base: 0,
                vb: 0,
            },
            Segment {
                at: 9,
                first: 0,
                count: 14,
                base: 70_000,
                vb: 0,
            },
            Segment {
                at: 23,
                first: 20,
                count: 11,
                base: 5,
                vb: 0,
            },
        ];
        for wide in [false, true] {
            let size = if wide { 4 } else { 2 };
            let mut whole = Vec::new();
            for s in &segments {
                for &i in &indices[s.first as usize..(s.first + s.count) as usize] {
                    let v = u32::from(i) + s.base;
                    if wide {
                        whole.extend_from_slice(&v.to_le_bytes());
                    } else {
                        whole.extend_from_slice(&(v as u16).to_le_bytes());
                    }
                }
            }
            whole.resize(whole.len() + 2 * size, 0);
            let mut pieces = vec![0; whole.len()];
            for (k, piece) in pieces.chunks_mut(3 * size).enumerate() {
                let at = (k * 3 * size) as u64;
                fill_object_rebased(&indices, &segments, wide, at, piece).unwrap();
            }
            assert_eq!(pieces, whole, "wide {wide}");
        }
    }

    #[test]
    fn d3d9_pixel_centres_move_half_a_pixel_right_and_down() {
        let p: Mat4 = std::array::from_fn(|r| std::array::from_fn(|c| f32::from(u8::from(r == c))));
        let m = d3d9_pixel_centres(&p, (2048, 1024));
        // (0, 0, 0, 2) lands at clip (2 / 2048, −2 / 1024, 0, 2): ndc
        // (+1/W, −1/H), half a pixel right and down.
        let v = [0.0, 0.0, 0.0, 2.0f32];
        let out: Vec<f32> = (0..4)
            .map(|c| (0..4).map(|k| v[k] * m[k][c]).sum())
            .collect();
        assert_eq!(out, [2.0 / 2048.0, -2.0 / 1024.0, 0.0, 2.0]);

        // Direct bottom-up external framebuffer projection: after naga's
        // `-gl_Position.y`, top-down pixel `j = 0` (`cy / cw = +1`) lands at
        // OpenGL window `y = H - 0.5` (row `H - 1`) and `j = H - 1` lands at
        // `y = 0.5` (row `0`), while `frustum_planes` encloses the same volume.
        let mf = d3d9_pixel_centres_flipped_y(&p, (64, 48));
        let win_y = |cy: f32| {
            let v = [0.0, cy * 2.0, 0.0, 2.0f32];
            let clip_y: f32 = (0..4).map(|k| v[k] * mf[k][1]).sum();
            let ndc_y = -clip_y / 2.0; // naga ADJUST_COORDINATE_SPACE
            (ndc_y + 1.0) * 0.5 * 48.0
        };
        assert!((win_y(1.0) - 47.5).abs() < 1e-5);
        assert!((win_y(1.0 - 2.0 * 47.0 / 48.0) - 0.5).abs() < 1e-5);
        let p0 = frustum_planes(&d3d9_pixel_centres(&p, (64, 48)));
        let pf = frustum_planes(&mf);
        for s in [
            [0.0, 0.0, 0.5, 0.1],
            [0.0, 1.5, 0.5, 0.1],
            [0.0, -1.5, 0.5, 0.1],
        ] {
            assert_eq!(meets(&p0, s), meets(&pf, s));
        }
    }

    #[test]
    fn multiply_is_row_vector_composition() {
        let mut a: Mat4 = [[0.0; 4]; 4];
        let mut b: Mat4 = [[0.0; 4]; 4];
        for i in 0..4 {
            a[i][i] = 2.0;
            b[i][i] = 1.0;
        }
        // b translates by (1, 2, 3).
        b[3] = [1.0, 2.0, 3.0, 1.0];
        let m = multiply(&a, &b);
        // (1, 1, 1, 1) · a · b = (2, 2, 2, 2) · b = (4, 6, 8, 2).
        let p = [1.0f32; 4];
        let out: Vec<f32> = (0..4)
            .map(|c| (0..4).map(|k| p[k] * m[k][c]).sum())
            .collect();
        assert_eq!(out, [4.0, 6.0, 8.0, 2.0]);
    }

    #[test]
    fn fog_plane_and_ssa_min() {
        // A camera at the origin looking along +z (view-projection.md 2).
        let (n, z) = (0.2, 300.0);
        let mut p: Mat4 = [[0.0; 4]; 4];
        p[0][0] = 1.0;
        p[1][1] = 1.0;
        p[2][2] = z / (z - n);
        p[2][3] = 1.0;
        p[3][2] = -n * z / (z - n);
        let plane = fog_plane(&p, 10.0, 110.0);
        // F = 1 − (d − near)/(far − near), d the distance from the plane
        // q·(P, 1) = 0, which lies near the camera.
        let offset = -p[3][2] / (p[2][2] + 1.0);
        let f = |depth: f32| plane[2] * depth + plane[3];
        assert!((f(10.0 + offset) - 1.0).abs() < 1e-4);
        assert!(f(110.0 + offset).abs() < 1e-4);
        assert!((f(60.0 + offset) - 0.5).abs() < 1e-4);
        let expected = 12.25 / (1024.0 * 768.0);
        assert!((ssa_min(1024, 768, 90.0, 1.0) - expected).abs() < 1e-5 * expected);
        // object-detail-level.md 1: a higher detail lowers the threshold.
        let half = ssa_min(1024, 768, 90.0, 0.5);
        assert!((half - 2.0 * expected).abs() < 1e-5 * expected);
    }

    /// object-detail-level.md 4: m ≥ P_hi draws window 0, m ≤ P_lo the
    /// coarsest, between them by √ of the fraction.
    #[test]
    fn detail_windows_by_measure() {
        let [lo, hi] = detail_bounds(1024, 768, 90.0, 1.0);
        let s = 1024.0 * 768.0;
        assert!((lo * s - 455.11).abs() < 0.01 && (hi * s - 7281.78).abs() < 0.01);
        // A sphere of radius r at distance d: m = r / d².
        let at = |m: f32| [0.0, 0.0, 1.0, m * (1.0 + 1e-5)];
        let pick = |m: f32, n: usize| detail_window(at(m), [0.0; 3], [lo, hi], n);
        assert_eq!(pick(hi * 2.0, 5), Some(0));
        assert_eq!(pick(lo / 2.0, 5), Some(4));
        // A quarter of the way: q = 0.5, window floor(0.5 · 4 + 0.5) = 2.
        assert_eq!(pick(lo + 0.25 * (hi - lo), 5), Some(2));
        assert_eq!(pick(lo, 1), Some(0));
        assert_eq!(pick(lo, 0), None);
        // A higher detail draws finer windows.
        let fine = detail_bounds(1024, 768, 90.0, 1.2);
        assert!(fine[0] < lo && fine[1] < hi);
    }

    #[test]
    fn multiview_culling_keeps_union_of_stereo_frustums_and_packs_frame_constants() {
        // Symmetric 90° perspective projection looking along +z.
        let (n, z) = (0.1f32, 300.0f32);
        let mut proj: Mat4 = [[0.0; 4]; 4];
        proj[0][0] = 1.0;
        proj[1][1] = 1.0;
        proj[2][2] = z / (z - n);
        proj[2][3] = 1.0;
        proj[3][2] = -n * z / (z - n);

        // Two parallel eyes separated along X by 2.0 m ([-1, 0, 0] and [+1, 0, 0]).
        // At z = 10 with 90° FOV, left eye covers x in [-11, +9], right eye covers x in [-9, +11].
        let trans_view = |eye_x: f32| -> Mat4 {
            let mut v: Mat4 = [[0.0; 4]; 4];
            v[0][0] = 1.0;
            v[1][1] = 1.0;
            v[2][2] = 1.0;
            v[3] = [-eye_x, 0.0, 0.0, 1.0];
            v
        };
        let eye_l = [-1.0, 0.0, 0.0];
        let eye_r = [1.0, 0.0, 0.0];
        let view_l = trans_view(eye_l[0]);
        let view_r = trans_view(eye_r[0]);
        let vp_l = multiply(&view_l, &proj);
        let vp_r = multiply(&view_r, &proj);
        let planes = [frustum_planes(&vp_l), frustum_planes(&vp_r)];
        let ssa = [
            ssa_min(1024, 1024, 90.0, 1.0),
            ssa_min(1024, 1024, 90.0, 1.0),
        ];

        // Sphere at (-10.2, 0, 10) radius 0.4: inside left eye's outer frustum (x >= -11),
        // outside right eye's inner frustum (x < -9.4).
        let left_only = [-10.2, 0.0, 10.0, 0.4];
        assert!(may_show(left_only, &planes[0], eye_l, ssa[0]));
        assert!(!may_show(left_only, &planes[1], eye_r, ssa[1]));
        assert!(may_show_multiview(left_only, &planes, [eye_l, eye_r], ssa));

        // Sphere at (+10.2, 0, 10) radius 0.4: inside right eye's outer frustum (x <= +11),
        // outside left eye's inner frustum (x > +9.4).
        let right_only = [10.2, 0.0, 10.0, 0.4];
        assert!(!may_show(right_only, &planes[0], eye_l, ssa[0]));
        assert!(may_show(right_only, &planes[1], eye_r, ssa[1]));
        assert!(may_show_multiview(right_only, &planes, [eye_l, eye_r], ssa));

        // Center sphere (0, 0, 10): visible in both.
        let center = [0.0, 0.0, 10.0, 0.5];
        assert!(may_show_multiview(center, &planes, [eye_l, eye_r], ssa));

        // Behind both cameras (0, 0, -5): culled.
        let behind = [0.0, 0.0, -5.0, 0.5];
        assert!(!may_show_multiview(behind, &planes, [eye_l, eye_r], ssa));

        // Sub-pixel dust speck inside both frustums at (0, 0, 200) with tiny radius: culled by ssa_min.
        let tiny = [0.0, 0.0, 200.0, 1e-6];
        assert!(!may_show_multiview(tiny, &planes, [eye_l, eye_r], ssa));

        // Frame constants pack both eyes into exactly FRAME_BYTES.
        let light = WorldLight {
            ambient: [0.1, 0.1, 0.1],
            hemi: [0.2, 0.2, 0.2],
            sun_color: [0.8, 0.7, 0.6],
            sun_dir: [0.0, -1.0, 0.0],
            fog_color: [0.5, 0.5, 0.5],
            fog_near: 10.0,
            fog_far: 200.0,
        };
        let cam_l = CameraView {
            eye: eye_l,
            forward: [0.0, 0.0, 1.0],
            fov_y_degrees: 90.0,
            view: view_l,
            projection: proj,
        };
        let cam_r = CameraView {
            eye: eye_r,
            forward: [0.0, 0.0, 1.0],
            fov_y_degrees: 90.0,
            view: view_r,
            projection: proj,
        };
        let bytes = pack_frame_constants_multiview(
            &light,
            1.5,
            1.0,
            0.0,
            0.0,
            &[&cam_l, &cam_r],
            &[&vp_l, &vp_r],
            (1024, 1024),
        );
        assert_eq!(bytes.len() as u64, FRAME_BYTES);
    }
}
