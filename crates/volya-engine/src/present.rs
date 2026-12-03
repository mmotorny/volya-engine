// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Scenes to renderer draw lists: textures loaded from the game tree as
//! stored, videos decoded frame by frame to the clock (playing from the
//! start time their sprite names, looping or holding their last frame), the
//! splash picture.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use crate::core::camera::Mat4;
use crate::core::file_cache;
use crate::core::glows::{CORNER_UV, GlowSprite};
use crate::core::texture_quality::TextureQuality;
use crate::core::vfs::Vfs;
use crate::core::vfs::read_ahead::ReadAhead;
use crate::core::weapons::Tracer;
use crate::core::weapons::tracers::{HEAD_UV, TRAIL_UV};
use crate::first_person_models::FirstPersonScene;
use crate::level::LevelWorld;
use crate::level_visibility::Seen;
use crate::particle_drawing::{ParticleDraw, ParticleShader};
use crate::render::details::{DetailDraw, DetailFrame};
use crate::render::gl::Owner;
use crate::render::particles::{
    ParticleBatch, ParticleBlend, ParticleCull, ParticlePass as RenderPass, ParticleProgram,
    ParticleQueue, ParticleVertex,
};
use crate::render::present::{EffectValues, ScreenEffects};
use crate::render::sky::{SkySection, SkyTextures};
use crate::render::world::{
    FirstPersonFrame, GeometryUpload, LightPass, LightTextures, ObjectGeometry, ProjectedCell,
    ProjectedFrame, ProjectedReceiver, Surface, TreeLight, WorldLight, cell_view_projection,
};
use crate::render::{
    DrawList, MenuLens, Quad, Rect, Renderer, Texture, VideoTexture, World, WorldDraw, WorldFrame,
};
use crate::scene::{Scene, TextureId, WorldScene};
use volya_engine_formats::dds::Dds;
use volya_engine_formats::level::{GEOMETRY_LOD, IDENTITY};
use volya_engine_formats::pe::Rgba;
use volya_engine_formats::ui::{UI_HEIGHT, UI_WIDTH};
use volya_engine_formats::video::{Frame, TheoraVideo};

/// `r1_lmodel_lerp` before set: the shipped `user.ltx`'s and the console's
/// default (model-shading.md 7).
pub const LMODEL_LERP: f32 = 0.1;

/// Most video frames decoded per video in one call when playback lags.
const MAX_DECODE: u32 = 4;

struct Player<T = VideoTexture> {
    /// Decodes from `source`, topped up from the tree before each call in a
    /// bounded [`ReadAhead`] window (docs/architecture/memory.md rule 2).
    video: TheoraVideo<ReadAhead>,
    source: ReadAhead,
    texture: T,
    fps: f64,
    start_ms: u64,
    looping: bool,
    /// Passes through the video completed (looping).
    pass: u64,
    /// Frames decoded in this pass.
    decoded: u64,
    /// Frames in the video, once its end was reached.
    frames: Option<u64>,
}

impl<T> Player<T> {
    fn open(
        tree: &dyn Vfs,
        path: &str,
        start_ms: u64,
        looping: bool,
        make_texture: impl FnOnce(u32, u32) -> T,
    ) -> Result<Self, String> {
        let (video, source) = ReadAhead::open(tree, path)
            .and_then(|source| Ok((TheoraVideo::open(source.clone())?, source)))
            .map_err(|e| e.to_string())?;
        let info = video.info().clone();
        Ok(Self {
            texture: make_texture(info.width, info.height),
            video,
            source,
            fps: f64::from(info.fps_numerator) / f64::from(info.fps_denominator.max(1)),
            start_ms,
            looping,
            pass: 0,
            decoded: 0,
            frames: None,
        })
    }

    /// Decodes up to the frame due at `clock`, uploading at most the final
    /// decoded frame.
    fn advance(
        &mut self,
        tree: &dyn Vfs,
        clock: u64,
        upload: impl FnOnce(&mut T, &Frame),
    ) -> Result<(), String> {
        let elapsed = clock.saturating_sub(self.start_ms) as f64;
        let due = (elapsed * self.fps / 1000.0).floor() as u64;
        let mut budget = MAX_DECODE;
        let mut decoded_any = false;
        // At most two rounds: the second after learning the frame count.
        for _ in 0..2 {
            let (pass, index) = match self.frames {
                Some(0) => return Err("video without frames".into()),
                Some(n) if self.looping => (due / n, due % n),
                Some(n) => (0, due.min(n - 1)),
                None => (0, due),
            };
            if pass != self.pass {
                if budget == 0 {
                    break;
                }
                self.video.rewind().map_err(|e| e.to_string())?;
                self.pass = pass;
                self.decoded = 0;
                decoded_any = false;
            }
            while self.decoded <= index && budget > 0 {
                self.source.top_up(tree).map_err(|e| e.to_string())?;
                match self.video.next_frame().map_err(|e| e.to_string())? {
                    Some(_) => {
                        budget -= 1;
                        self.decoded += 1;
                        decoded_any = true;
                    }
                    None => {
                        if self.decoded == 0 {
                            return Err("video without frames".into());
                        }
                        self.frames = Some(self.decoded);
                        break;
                    }
                }
            }
            if !(self.looping && self.frames.is_some() && self.decoded <= index && budget > 0) {
                break;
            }
        }
        let latest_frame = decoded_any.then(|| self.video.current_frame()).flatten();
        if let Some(frame) = latest_frame {
            upload(&mut self.texture, &frame);
        }
        Ok(())
    }
}

/// The lens's offset map `map` drawn as `q`, in pixels of a distortion
/// target of `size` with integer centres, as a quad in UI units
/// (title-menu.md 4.6): white, the texture's coordinates as placed.
fn lens_quad(q: &volya_engine_formats::ui::picture::Quad, size: (u32, u32), map: &Texture) -> Quad {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let ui = |(x, y): (f32, f32)| ((x + 0.5) * UI_WIDTH / w, (y + 0.5) * UI_HEIGHT / h);
    let (min, max) = (ui(q.min), ui(q.max));
    let mut quad = Quad::new(Rect::new(min.0, min.1, max.0 - min.0, max.1 - min.1), map);
    let (tw, th) = map.size();
    let (tw, th) = (tw as f32, th as f32);
    quad.source = Rect::new(
        q.uv_min.0 * tw,
        q.uv_min.1 * th,
        (q.uv_max.0 - q.uv_min.0) * tw,
        (q.uv_max.1 - q.uv_min.1) * th,
    );
    quad
}

/// Whether the presentation's noise texture is due to be made again with
/// `resets` device resets so far, `made` the count it was last made for
/// (none since the world's upload, which made it): at each reset after
/// that (texture-quality-filtering.md 2).
fn noise_due(made: &mut Option<u32>, resets: u32) -> bool {
    let due = made.is_some_and(|m| m != resets);
    *made = Some(resets);
    due
}

/// The texture of the DDS file at `path` of `tree`: as the platform
/// prefetched or prepared it, else read and uploaded
/// ([`Renderer::create_texture`]) with
/// `quality`'s top levels dropped (texture-quality-filtering.md 1).
fn load_texture(
    renderer: &Renderer,
    tree: &dyn Vfs,
    quality: &TextureQuality,
    path: &str,
) -> Result<Texture, String> {
    // Prefetched with the game type's models, kept while it stays.
    if let Some(texture) = renderer.kept_texture(path) {
        return Ok(texture);
    }
    // Prepared while the level loaded (transcoded for this GPU, #113).
    if let Some(texture) = renderer.take_prepared(path) {
        return Ok(texture);
    }
    // Held in the file cache while it is read (docs/architecture/memory.md,
    // File-backed data).
    let bytes = file_cache::read(tree, path).map_err(|e| e.to_string())?;
    let dds = Dds::parse(&bytes).map_err(|e| e.to_string())?;
    let dds = quality.apply(path, &dds);
    renderer
        .create_texture(path, &dds)
        .map_err(|e| e.to_string())
}

/// The portal fade's batch (portal-fade.md 2 – 5) of its triangles
/// `fade`, none without any: `portal` with alpha blending, depth tested,
/// no depth writes, no culling; its vertices into the list `vertices` gives.
fn fade_batch(
    fade: &[crate::render::particles::ParticleVertex],
    vertices: impl FnOnce() -> Vec<ParticleVertex>,
) -> Option<ParticleBatch> {
    (!fade.is_empty()).then(|| ParticleBatch {
        pass: RenderPass {
            program: ParticleProgram::Portal,
            blend: ParticleBlend::Alpha,
            depth_write: false,
            clamp: false,
            base: None,
            distort: None,
        },
        queue: ParticleQueue::Fade,
        cull: ParticleCull::None,
        key: 0.0,
        vertices: {
            let mut vertices = vertices();
            vertices.extend_from_slice(fade);
            vertices
        },
    })
}

/// The lists of a drawn frame given back ([`Presenter::recycle`]), emptied,
/// for the next frame's draw list (docs/architecture/memory.md rule 5).
#[derive(Default)]
struct Spares {
    quads: Vec<Quad>,
    batches: Vec<ParticleBatch>,
    /// The batches' vertex lists.
    vertices: Vec<Vec<ParticleVertex>>,
    lights: Vec<LightPass>,
    detail_draws: Vec<DetailDraw>,
    cells: Vec<Arc<ProjectedCell>>,
    receivers: Vec<ProjectedReceiver>,
    /// By object instance: its receiver's index (the projected lights).
    slot_of: Vec<Option<u32>>,
    /// The glows by shader, then in order: (shader, sprite).
    glows: Vec<(u32, u32)>,
}

impl Spares {
    fn vertices(&mut self) -> Vec<ParticleVertex> {
        self.vertices.pop().unwrap_or_default()
    }
}

/// The objects' geometry of `level`, taken (once), with the static
/// world's detail windows after the objects' own, and the world's draws:
/// its static draws, then its objects'. The prefetched models' geometry its
/// objects draw, and the chunks of their own models', are to be kept by
/// `renderer`: what no platform kept yet is kept now.
fn world_geometry(
    renderer: &Renderer,
    level: &LevelWorld,
) -> Result<(ObjectGeometry, Vec<WorldDraw>), String> {
    if let Some(p) = &level.objects.prefetched {
        for c in p.take_pending() {
            renderer.keep_geometry(c.set, c.index, &c.vertices, &c.indices);
        }
        if renderer.kept_geometry_set() != Some(p.set()) {
            return Err("the prefetched models' geometry is not kept".into());
        }
    }
    for c in level.objects.take_chunks() {
        renderer.keep_geometry(c.set, c.index, &c.vertices, &c.indices);
    }
    let own = (level.objects.draws.iter()).any(|d| {
        d.kept
            .is_some_and(|c| c & crate::render::world::LEVEL_CHUNK != 0)
    });
    if own && renderer.level_geometry_set() != Some(level.objects.set) {
        return Err("the objects' own geometry is not kept".into());
    }
    let mut objects = level
        .objects
        .take_geometry()
        .ok_or("object geometry already uploaded elsewhere")?;
    let at = objects.windows.len() as u32;
    objects.windows.extend_from_slice(&level.detail_windows);
    Ok((objects, world_draws(level, at)))
}

/// The world's draws of `level`: its static draws, then its objects'. A
/// progressive visual draws its detail window of each frame (ogf.md 8.3),
/// its windows `windows_at` on in the geometry's.
fn world_draws(level: &LevelWorld, windows_at: u32) -> Vec<WorldDraw> {
    level
        .draw_items
        .iter()
        .zip(&level.draw_surfaces)
        .zip(&level.draw_windows)
        .filter_map(|((d, surface), &[first, count])| {
            let tree = d.tree.map(|t| &level.tree_instances[t as usize]);
            let (first_index, index_count, windows) = match d.detail {
                Some(span) if count > 0 => (
                    span.first_index,
                    span.index_count,
                    [windows_at + first, count],
                ),
                _ => (d.first_index, 3 * d.triangle_count, [0, 0]),
            };
            Some(WorldDraw {
                surface: (*surface)?,
                vertex_buffer: d.vertex_buffer,
                first_vertex: d.first_vertex,
                index_buffer: d.index_buffer,
                first_index,
                index_count,
                windows,
                transform: tree.map_or(IDENTITY, |t| t.matrix()),
                sphere: level.sectors.sphere(d.visual),
                tree: tree.map(|t| TreeLight {
                    scale: t.scale,
                    bias: t.bias,
                }),
                object: None,
                kept: None,
            })
        })
        .chain(level.objects.draws.iter().map(|d| WorldDraw {
            surface: d.surface,
            vertex_buffer: 0,
            first_vertex: d.first_vertex,
            index_buffer: 0,
            first_index: d.first_index,
            index_count: d.index_count,
            transform: d.transform,
            // Offline at the start: uploaded hidden (a radius of 0,
            // [`Presenter::place_objects`]).
            sphere: if level.objects.instances[d.instance].online {
                d.sphere
            } else {
                [d.sphere[0], d.sphere[1], d.sphere[2], 0.0]
            },
            tree: None,
            object: Some(d.dynamic_props),
            windows: d.windows,
            kept: d.kept,
        }))
        .collect()
}

/// A camera pass's lists by their address and pass ([`Seen::pass`]).
type PassKey = (usize, u64);

/// GPU resources of the scenes drawn.
#[derive(Default)]
pub struct Presenter {
    /// Loaded images; `None` for one that failed (reported once).
    images: HashMap<String, Option<Texture>>,
    videos: HashMap<String, Player>,
    splash: Option<Texture>,
    white: Option<Texture>,
    /// The static world on the GPU and the level it was made from; `None`
    /// inside when the upload failed (reported once).
    world: Option<(Arc<LevelWorld>, Option<World>)>,
    /// The objects' placements last applied to the world's draws; `None`
    /// as uploaded.
    placed: Option<Arc<Vec<Option<Mat4>>>>,
    /// The objects' render matrices last applied; `None`: every object
    /// at rest, as uploaded.
    posed: Option<Arc<crate::level_motions::BonePoses>>,
    /// The first-person model last placed and its transform *H*.
    first_person_placed: Option<(usize, Mat4)>,
    /// The first-person model last lit and its `L_dynamic_props`.
    first_person_lit: Option<(usize, [f32; 4])>,
    /// The world's draw index of the first object draw.
    first_object_draw: usize,
    /// Each static draw item's world draw index (none: not drawn).
    static_draw_of: Vec<Option<u32>>,
    /// The projected light cells as last handed to the renderer, by slot.
    projected_cells: std::cell::RefCell<HashMap<u32, Arc<ProjectedCell>>>,
    /// The latest camera pass's lists (their address and pass) and the
    /// world draws they keep. The lists are not held, so the level refills
    /// them in place (docs/architecture/memory.md rule 5).
    drawn: Option<(PassKey, Arc<Vec<bool>>)>,
    /// The level's effect shaders with their textures, by library index
    /// (particle-drawing.md 5.1), loaded with the world.
    particle_shaders: Vec<Option<ParticleShader<Texture>>>,
    /// The level's glow shaders with their textures (glows.md 6), loaded
    /// with the world; `None` for one whose texture failed.
    glow_shaders: Vec<Option<(Texture, bool)>>,
    /// The bullet tracers' texture (bullet-tracers.md 4.7), loaded with
    /// the world; `None` when it failed.
    tracer_texture: Option<Texture>,
    /// A level's geometry uploaded while it loaded
    /// ([`Presenter::prepare_world`]).
    prepared: Option<PreparedWorld>,
    /// The level whose world is kept through scenes without one
    /// ([`Presenter::hold_world`]).
    held: Option<Arc<LevelWorld>>,
    /// The device resets the presentation's noise texture was last made
    /// for ([`noise_due`]).
    noise_resets: Option<u32>,
    /// `texture_lod` and its list as the latest scene had them, for the
    /// textures loaded now (texture-quality-filtering.md 1.3, 2).
    quality: TextureQuality,
    errors: Vec<String>,
    spares: Spares,
}

/// A level's geometry on its way to the GPU before the level shows (#184).
struct PreparedWorld {
    level: Arc<LevelWorld>,
    upload: GeometryUpload,
    objects: ObjectGeometry,
    draws: Vec<WorldDraw>,
    done: bool,
}

impl Presenter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the splash picture.
    pub fn set_splash(&mut self, renderer: &Renderer, image: &Rgba) {
        self.splash = Some(renderer.owning(Owner::Images, || {
            renderer.create_rgba_texture(image.width, image.height, &image.pixels)
        }));
    }

    /// Errors met since the last call (each texture or video fails once and
    /// is then left out).
    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    fn image(&mut self, renderer: &Renderer, tree: &dyn Vfs, path: &str) -> Option<Texture> {
        self.image_of(renderer, path, || file_cache::read(tree, path))
    }

    /// The texture of the image keyed `path`, read with `read` unless held.
    fn image_of<B: AsRef<[u8]>>(
        &mut self,
        renderer: &Renderer,
        path: &str,
        read: impl FnOnce() -> io::Result<B>,
    ) -> Option<Texture> {
        if let Some(t) = self.images.get(path) {
            return t.clone();
        }
        let loaded = read().map_err(|e| e.to_string()).and_then(|bytes| {
            let bytes = bytes.as_ref();
            let dds = Dds::parse(bytes).map_err(|e| e.to_string())?;
            let dds = self.quality.apply(path, &dds);
            renderer
                .owning(Owner::Images, || renderer.create_texture(path, &dds))
                .map_err(|e| e.to_string())
        });
        let texture = loaded
            .map_err(|e| self.errors.push(format!("{path}: {e}")))
            .ok();
        self.images.insert(path.to_owned(), texture.clone());
        texture
    }

    fn video(
        &mut self,
        renderer: &Renderer,
        tree: &dyn Vfs,
        path: &str,
        start_ms: u64,
        looping: bool,
        clock: u64,
    ) -> Option<Texture> {
        let stale = self
            .videos
            .get(path)
            .is_some_and(|p| p.start_ms != start_ms || p.looping != looping);
        if stale {
            self.videos.remove(path);
        }
        if !self.videos.contains_key(path) {
            match Player::open(tree, path, start_ms, looping, |w, h| {
                renderer.create_video_texture(w, h)
            }) {
                Ok(player) => {
                    self.videos.insert(path.to_owned(), player);
                }
                Err(e) => {
                    self.errors.push(format!("{path}: {e}"));
                    return None;
                }
            }
        }
        let player = self.videos.get_mut(path).expect("player inserted");
        if let Err(e) = player.advance(tree, clock, |texture, frame| {
            renderer.update_video(texture, frame);
        }) {
            self.errors.push(format!("{path}: {e}"));
            self.videos.remove(path);
            return None;
        }
        Some(player.texture.texture().clone())
    }

    /// A device reset releases the presentation's noise texture and makes
    /// it again with the `texture_lod` then in force; it loads no other
    /// texture again (texture-quality-filtering.md 2).
    fn noise_after_reset(&mut self, renderer: &mut Renderer, tree: &dyn Vfs, resets: u32) {
        let Some((level, Some(_))) = &self.world else {
            return;
        };
        if !noise_due(&mut self.noise_resets, resets) {
            return;
        }
        if let Some(path) = &level.presentation_noise {
            match load_texture(renderer, tree, &self.quality, path) {
                Ok(t) => renderer.set_presentation_noise(&t),
                Err(e) => self.errors.push(format!("{path}: {e}")),
            }
        }
    }

    /// The GPU world of the current level, once uploaded.
    pub fn world(&self) -> Option<&World> {
        self.world.as_ref().and_then(|(_, w)| w.as_ref())
    }

    /// The GPU copy of `scene`'s static world, uploaded on first sight:
    /// its geometry and its surfaces' textures, read from `tree`, and the
    /// objects' geometry (taken from the level).
    fn world_frame(
        &mut self,
        renderer: &mut Renderer,
        tree: &dyn Vfs,
        scene: &WorldScene,
    ) -> Option<WorldFrame> {
        let quality = self.quality.clone();
        let current = self
            .world
            .as_ref()
            .is_some_and(|(level, _)| Arc::ptr_eq(level, &scene.world));
        if !current {
            // What the world keeps is the heap's, not the frame's lists'.
            crate::core::memory_manager::outside_frame_lists(|| {
                // The previous world's buffers go before the next's arrive,
                // with its effects' textures.
                self.world = None;
                self.placed = None;
                self.posed = None;
                self.first_person_placed = None;
                self.first_person_lit = None;
                self.particle_shaders.clear();
                self.glow_shaders.clear();
                self.tracer_texture = None;
                self.noise_resets = None;
                renderer.clear_level_textures();
                // The effects' textures first: the world's upload drops the
                // prepared textures it leaves.
                self.particle_shaders = self.load_particle_shaders(renderer, tree, &scene.world);
                // Buffers for every particle the level's effects can hold, made
                // now rather than while the level runs.
                renderer.reserve_particles(scene.world.particle_capacity);
                self.load_lights(renderer, tree, &scene.world);
                if let Some(path) = &scene.world.tracer_texture {
                    self.tracer_texture = load_texture(renderer, tree, &quality, path)
                        .map_err(|e| self.errors.push(format!("{path}: {e}")))
                        .ok();
                }
                // The detail models with the world (detail-objects.md 6), so
                // nothing is made while the level runs.
                renderer.clear_details();
                if let Some(d) = &scene.world.details {
                    match load_texture(renderer, tree, &quality, &d.texture) {
                        Ok(t) => renderer.set_details(&d.models, &t, d.alpha_test, d.capacity),
                        Err(e) => self.errors.push(format!("{}: {e}", d.texture)),
                    }
                }
                self.projected_cells.borrow_mut().clear();
                // The billboards' sets with the world (static-shading.md 8.4).
                renderer.clear_billboards();
                if let Some(b) = &scene.world.billboards {
                    let sets: Result<Vec<_>, _> = (b.sets.iter())
                        .map(|[a, h]| {
                            let t = |p: &String| {
                                load_texture(renderer, tree, &quality, p)
                                    .map_err(|e| format!("{p}: {e}"))
                            };
                            Ok::<_, String>((t(a)?, t(h)?))
                        })
                        .collect();
                    match sets {
                        Ok(sets) => renderer.set_billboards(&sets, b.groups),
                        Err(e) => self.errors.push(e),
                    }
                }
                if let Some(path) = &scene.world.presentation_noise {
                    match load_texture(renderer, tree, &quality, path) {
                        Ok(t) => renderer.set_presentation_noise(&t),
                        Err(e) => self.errors.push(format!("{path}: {e}")),
                    }
                }
                let world = tracing::info_span!("render.upload_world")
                    .in_scope(|| self.upload_world(renderer, tree, &scene.world));
                let world = world
                    .map_err(|e| self.errors.push(format!("{}: {e}", scene.world.dir)))
                    .ok();
                self.world = Some((scene.world.clone(), world));
                self.drawn = None;
            });
        }
        let world = self.world.as_ref()?.1.clone()?;
        self.place_objects(renderer, &world, scene);
        self.pose_objects(renderer, &world, scene);
        let first_person = self.place_first_person(renderer, &world, scene);
        let drawn = scene.seen.as_ref().map(|s| self.drawn(&scene.world, s));
        let e = &scene.environment;
        Some(WorldFrame {
            drawn,
            world,
            view: scene.view,
            projection: scene.projection,
            eye: scene.eye,
            forward: scene.forward,
            fov_y_degrees: scene.fov_y_degrees,
            light: WorldLight {
                ambient: e.ambient,
                hemi: [e.hemi_color[0], e.hemi_color[1], e.hemi_color[2]],
                sun_color: e.sun_color,
                sun_dir: e.sun_dir,
                fog_color: e.fog_rgb(),
                fog_near: e.fog_near,
                fog_far: e.fog_far,
            },
            time: scene.time,
            sky: scene.sky,
            // Where neither the world nor the sky draws (does not occur:
            // the sky box encloses the eye; sky.md 14) and without a sky.
            clear: e.fog_rgb(),
            particles: {
                let mut batches = std::mem::take(&mut self.spares.batches);
                self.particle_batches(scene, &mut batches);
                self.glow_batches(&scene.glows, &mut batches);
                self.tracer_batch(&scene.tracers, &mut batches);
                let fade = scene.seen.as_ref().map_or(&[][..], |s| &s.fade[..]);
                batches.extend(fade_batch(fade, || self.spares.vertices()));
                batches
            },
            lights: {
                let mut lights = std::mem::take(&mut self.spares.lights);
                lights.extend(scene.lights.iter().map(|l| LightPass {
                    spot: l.spot,
                    position: l.position,
                    colour: l.colour,
                    xform: l.xform,
                    frustum: l.frustum,
                }));
                lights
            },
            presentation: Default::default(),
            filtering: Default::default(),
            geometry_lod: GEOMETRY_LOD,
            effects: None,
            projected: (scene.seen.as_ref())
                .map(|s| self.projected(&scene.world, s, scene.first_person.as_ref())),
            details: scene.details.as_ref().map(|d| DetailFrame {
                instances: d.frame.instances.clone(),
                draws: {
                    let mut draws = std::mem::take(&mut self.spares.detail_draws);
                    draws.extend(d.frame.draws.iter().map(|d| DetailDraw {
                        model: d.model,
                        list: d.list,
                        first: d.first,
                        count: d.count,
                    }));
                    draws
                },
                sway: [
                    d.sway.amp1,
                    d.sway.amp2,
                    d.sway.rot1,
                    d.sway.rot2,
                    d.sway.speed,
                ],
                time: d.time,
            }),
            billboards: (scene.seen.as_ref())
                .map(|s| s.billboards.clone())
                .filter(|b| !b.draws.is_empty()),
            stereo: scene.stereo,
            first_person,
        })
    }

    /// The world draws `seen` keeps (in [`world_draws`]' order), made
    /// again only when it changes.
    /// The projected light texture's part of the frame
    /// (object-projected-light.md): the cells drawn, with their draws as
    /// the world's, and every object draw of each receiver.
    /// The first-person model `first_person` draws, lit as the player
    /// (hud-first-person-model.md 5.4), is a receiver with the player's
    /// slot.
    fn projected(
        &mut self,
        level: &LevelWorld,
        seen: &Seen,
        first_person: Option<&FirstPersonScene>,
    ) -> ProjectedFrame {
        let mut cached = self.projected_cells.borrow_mut();
        let mut cells = std::mem::take(&mut self.spares.cells);
        cells.extend((seen.cells.iter()).map(|c| {
            if let Some(p) = cached.get(&c.slot)
                && p.version == c.version
            {
                return p.clone();
            }
            let p = Arc::new(ProjectedCell {
                version: c.version,
                slot: c.slot,
                view_projection: cell_view_projection(c.centre, c.h),
                clear: c.clear,
                draws: (c.draws.iter())
                    .filter_map(|&d| *self.static_draw_of.get(d as usize)?)
                    .collect(),
            });
            cached.insert(c.slot, p.clone());
            p
        }));
        let mut receivers = std::mem::take(&mut self.spares.receivers);
        if !seen.receivers.is_empty() {
            let slot_of = &mut self.spares.slot_of;
            slot_of.clear();
            slot_of.resize(level.objects.instances.len(), None);
            for (k, r) in seen.receivers.iter().enumerate() {
                if let Some(s) = slot_of.get_mut(r.instance) {
                    *s = Some(k as u32);
                }
            }
            for (j, d) in level.objects.draws.iter().enumerate() {
                if let Some(&Some(k)) = slot_of.get(d.instance) {
                    let r = &seen.receivers[k as usize];
                    receivers.push(ProjectedReceiver {
                        draw: (self.first_object_draw + j) as u32,
                        slot: r.slot,
                        centre: r.centre,
                        h: r.h,
                    });
                }
            }
        }
        if let Some(f) = first_person
            && let Some(r) = f.slot
        {
            for (j, d) in level.objects.draws.iter().enumerate() {
                if d.instance == f.instance {
                    receivers.push(ProjectedReceiver {
                        draw: (self.first_object_draw + j) as u32,
                        slot: r.slot,
                        centre: r.centre,
                        h: r.h,
                    });
                }
            }
        }
        ProjectedFrame {
            cells,
            receivers,
            lerp: LMODEL_LERP,
        }
    }

    fn drawn(&mut self, level: &LevelWorld, seen: &Arc<Seen>) -> Arc<Vec<bool>> {
        let key = (Arc::as_ptr(seen) as usize, seen.pass);
        if let Some((k, d)) = &self.drawn
            && *k == key
        {
            return d.clone();
        }
        let items = (level.draw_items.iter().enumerate())
            .zip(&level.draw_surfaces)
            .filter(|(_, surface)| surface.is_some())
            .map(|((i, _), _)| seen.items.get(i).copied().unwrap_or(false));
        let objects = (level.objects.draws.iter())
            .map(|d| seen.objects.get(d.instance).copied().unwrap_or(false));
        // The list refilled in place once the frame drawn with it let it
        // go.
        let mut d = match self.drawn.take() {
            Some((_, d)) if Arc::strong_count(&d) == 1 => d,
            _ => Arc::default(),
        };
        let list = Arc::get_mut(&mut d).expect("held once");
        list.clear();
        list.extend(items.chain(objects));
        self.drawn = Some((key, d.clone()));
        d
    }

    /// The level's glow textures, and the light passes' attenuation
    /// textures given to the renderer; one that fails is reported and
    /// leaves its glows, or every light pass, undrawn.
    fn load_lights(&mut self, renderer: &mut Renderer, tree: &dyn Vfs, level: &LevelWorld) {
        let quality = self.quality.clone();
        let mut load = |path: &String| {
            load_texture(renderer, tree, &quality, path)
                .map_err(|e| self.errors.push(format!("{path}: {e}")))
                .ok()
        };
        let shaders = level
            .glow_shaders
            .iter()
            .map(|s| Some((load(&s.texture)?, s.flare)))
            .collect();
        let attenuation = level.light_textures.as_ref().and_then(|[a, c, p]| {
            Some(LightTextures {
                att: load(a)?,
                attclip: load(c)?,
                attpoint: load(p)?,
            })
        });
        self.glow_shaders = shaders;
        if let Some(t) = attenuation {
            renderer.set_light_textures(t);
        }
    }

    /// The renderer's batches of the scene's glows: one per shader, in
    /// shader order (glows.md 6; the blending makes the order irrelevant).
    fn glow_batches(&mut self, sprites: &[GlowSprite], out: &mut Vec<ParticleBatch>) {
        // By shader, each shader's sprites in their order.
        let mut order = std::mem::take(&mut self.spares.glows);
        order.clear();
        order.extend((sprites.iter().enumerate()).map(|(i, g)| (g.shader, i as u32)));
        order.sort_unstable();
        let mut current = None;
        for &(shader, i) in &order {
            let g = &sprites[i as usize];
            let Some(Some((texture, flare))) = self.glow_shaders.get(shader as usize) else {
                continue;
            };
            if current != Some(shader) {
                current = Some(shader);
                let vertices = self.spares.vertices();
                out.push(ParticleBatch {
                    pass: RenderPass {
                        program: if *flare {
                            ParticleProgram::Flare
                        } else {
                            ParticleProgram::Glow
                        },
                        blend: ParticleBlend::AlphaAdd,
                        depth_write: false,
                        clamp: true,
                        base: Some(texture.clone()),
                        distort: None,
                    },
                    queue: ParticleQueue::Glow,
                    // The default culling: triangles appearing
                    // counter-clockwise are removed (glows.md 6).
                    cull: ParticleCull::CounterClockwise,
                    key: 0.0,
                    vertices,
                });
            }
            let colour = u32::from(g.b) * 0x0101_0101;
            out.last_mut()
                .expect("a batch for the shader")
                .vertices
                .extend(
                    g.corners
                        .iter()
                        .zip(CORNER_UV)
                        .map(|(&position, uv)| ParticleVertex {
                            position,
                            colour,
                            uv,
                        }),
                );
        }
        self.spares.glows = order;
    }

    /// The renderer's batch of the frame's bullet tracers
    /// (bullet-tracers.md 4.6, 4.7): the head and then the trail of each,
    /// in their order, with `effects\bullet_tracer`'s states: blending
    /// source alpha / one, the alpha test against 32, the texture clamped,
    /// depth tested, not written, culling off. None without a tracer.
    fn tracer_batch(&mut self, tracers: &[Tracer], out: &mut Vec<ParticleBatch>) {
        let Some(texture) = &self.tracer_texture else {
            return;
        };
        if tracers.is_empty() {
            return;
        }
        let mut vertices = self.spares.vertices();
        for t in tracers {
            for (corners, uvs) in [(&t.head, &HEAD_UV), (&t.trail, &TRAIL_UV)] {
                vertices.extend(
                    corners
                        .iter()
                        .zip(uvs)
                        .map(|(&position, &uv)| ParticleVertex {
                            position,
                            colour: t.colour,
                            uv,
                        }),
                );
            }
        }
        out.push(ParticleBatch {
            pass: RenderPass {
                program: ParticleProgram::Tracer,
                blend: ParticleBlend::AlphaAdd,
                depth_write: false,
                clamp: true,
                base: Some(texture.clone()),
                distort: None,
            },
            queue: ParticleQueue::Tracer,
            cull: ParticleCull::None,
            key: 0.0,
            vertices,
        });
    }

    /// Every effect shader's textures, each file read once; one that fails
    /// is reported and leaves its pass without it (not drawn).
    fn load_particle_shaders(
        &mut self,
        renderer: &Renderer,
        tree: &dyn Vfs,
        level: &LevelWorld,
    ) -> Vec<Option<ParticleShader<Texture>>> {
        let quality = self.quality.clone();
        let mut loaded: HashMap<String, Option<Texture>> = HashMap::new();
        level
            .particle_shaders
            .iter()
            .map(|s| {
                s.clone().map(|s| {
                    s.map(|path| {
                        loaded
                            .entry(path.clone())
                            .or_insert_with(|| {
                                load_texture(renderer, tree, &quality, &path)
                                    .map_err(|e| self.errors.push(format!("{path}: {e}")))
                                    .ok()
                            })
                            .clone()
                    })
                })
            })
            .collect()
    }

    /// The renderer's batches of the scene's queued effects.
    fn particle_batches(&mut self, scene: &WorldScene, out: &mut Vec<ParticleBatch>) {
        let draws: &[ParticleDraw] = &scene.particles;
        for d in draws {
            let pass = (self.particle_shaders.get(d.effect))
                .and_then(Option::as_ref)
                .and_then(|shader| {
                    if d.distortion {
                        shader.distortion.as_ref()
                    } else {
                        shader.normal.as_ref()
                    }
                });
            let Some(pass) = pass else { continue };
            let mut vertices = self.spares.vertices.pop().unwrap_or_default();
            let range = d.vertices.start as usize..d.vertices.end as usize;
            vertices.extend_from_slice(&scene.particle_vertices[range]);
            out.push(ParticleBatch {
                pass: RenderPass {
                    program: pass.program,
                    blend: pass.blend,
                    depth_write: pass.depth_write,
                    clamp: pass.clamp,
                    base: pass.base.clone(),
                    distort: pass.distort.clone(),
                },
                queue: d.queue,
                cull: d.cull,
                key: d.key,
                vertices,
            });
        }
    }

    /// Takes back a drawn frame's draw list, its lists kept for the next
    /// frame's (docs/architecture/memory.md rule 5).
    pub fn recycle(&mut self, list: DrawList) {
        let DrawList {
            world, mut quads, ..
        } = list;
        quads.clear();
        let s = &mut self.spares;
        s.quads = quads;
        let Some(w) = world else { return };
        let mut batches = w.particles;
        for b in batches.drain(..) {
            let mut v = b.vertices;
            v.clear();
            s.vertices.push(v);
        }
        s.batches = batches;
        let mut lights = w.lights;
        lights.clear();
        s.lights = lights;
        if let Some(d) = w.details {
            let mut draws = d.draws;
            draws.clear();
            s.detail_draws = draws;
        }
        if let Some(p) = w.projected {
            let (mut cells, mut receivers) = (p.cells, p.receivers);
            cells.clear();
            receivers.clear();
            (s.cells, s.receivers) = (cells, receivers);
        }
    }

    /// Moves, hides or shows the objects' draws whose instances' placements
    /// differ from those last applied (the objects switching online and
    /// offline, offline-simulation.md 6.3). A hidden draw gets a bounding
    /// radius of 0, so it is never drawn.
    /// The world's draw index of object draw `j` of the level's
    /// [`crate::objects::LevelObjects::draws`] (tests).
    pub fn object_draw_index(&self, j: usize) -> usize {
        self.first_object_draw + j
    }

    /// Hands the scene's render matrices to the renderer, and to each
    /// object draw the first of its instance's (model-shading.md 2): those
    /// whose instance is animated now or was.
    fn pose_objects(&mut self, renderer: &Renderer, world: &World, scene: &WorldScene) {
        let bones = &scene.bones;
        if self.posed.as_ref().is_some_and(|p| Arc::ptr_eq(p, bones)) {
            return;
        }
        let before = self.posed.take();
        let was = |k: usize| {
            before
                .as_ref()
                .and_then(|b| b.first.get(k).copied().flatten())
        };
        let first = self.first_object_draw;
        let draws: Vec<(usize, Option<u32>)> = (scene.world.objects.draws.iter().enumerate())
            .filter_map(|(j, d)| {
                let now = bones.first.get(d.instance).copied().flatten();
                (now.is_some() || was(d.instance).is_some()).then_some((first + j, now))
            })
            .collect();
        if !draws.is_empty() {
            renderer.pose_draws(world, &bones.matrices, &draws);
        }
        self.posed = Some(bones.clone());
    }

    /// The first-person list of the frame (hud-first-person-model.md 5.3):
    /// the draws of the first-person model `scene` draws, placed at its
    /// transform *H*; those of the one last placed, when another or none
    /// is drawn now, hidden again.
    fn place_first_person(
        &mut self,
        renderer: &Renderer,
        world: &World,
        scene: &WorldScene,
    ) -> Option<FirstPersonFrame> {
        let objects = &scene.world.objects;
        let first = self.first_object_draw;
        let draws_of = |k: usize| {
            (objects.draws.iter().enumerate())
                .filter(move |(_, d)| d.instance == k)
                .map(move |(j, d)| (first + j, d))
        };
        let now = scene.first_person.map(|f| (f.instance, f.transform));
        if let Some((k, _)) = self.first_person_placed
            && now.is_none_or(|(n, _)| n != k)
        {
            for (w, d) in draws_of(k) {
                let t = objects.instances[k].transform;
                renderer.place_draw(world, w, &t, [d.sphere[0], d.sphere[1], d.sphere[2], 0.0]);
            }
        }
        if now != self.first_person_placed
            && let Some((k, h)) = now
        {
            for (w, d) in draws_of(k) {
                renderer.place_draw(world, w, &h, d.sphere_at(&h));
            }
        }
        self.first_person_placed = now;
        // 5.4: its L_dynamic_props the player's of the frame.
        let lit = scene.first_person.map(|f| (f.instance, f.dynamic_props));
        if lit != self.first_person_lit
            && let Some((k, props)) = lit
        {
            for (w, _) in draws_of(k) {
                renderer.light_draw(world, w, props);
            }
        }
        self.first_person_lit = lit;
        let f = scene.first_person?;
        Some(FirstPersonFrame {
            projection: f.projection,
            draws: draws_of(f.instance).map(|(w, _)| w).collect(),
        })
    }

    fn place_objects(&mut self, renderer: &Renderer, world: &World, scene: &WorldScene) {
        if self
            .placed
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, &scene.objects))
        {
            return;
        }
        let objects = &scene.world.objects;
        let before = self.placed.take();
        let first = self.first_object_draw;
        for (j, d) in objects.draws.iter().enumerate() {
            let k = d.instance;
            let now = scene.objects.get(k).copied().flatten();
            let was = match &before {
                Some(b) => b.get(k).copied().flatten(),
                // As uploaded: the instance's own placement if online,
                // hidden otherwise.
                None => objects.instances[k]
                    .online
                    .then_some(objects.instances[k].transform),
            };
            if now == was {
                continue;
            }
            let instance = &objects.instances[k];
            let (transform, sphere) = match now {
                Some(t) => (t, d.sphere_at(&t)),
                None => (
                    instance.transform,
                    [d.sphere[0], d.sphere[1], d.sphere[2], 0.0],
                ),
            };
            renderer.place_draw(world, first + j, &transform, sphere);
        }
        self.placed = Some(scene.objects.clone());
    }

    /// Whether a level's geometry is held, prepared before it shows.
    pub fn preparing_world(&self) -> bool {
        self.prepared.is_some()
    }

    /// Frees what was prepared for a load that was abandoned (#262): its
    /// geometry being uploaded, its objects' own geometry kept and its
    /// prepared textures.
    pub fn abandon_prepared(&mut self, renderer: &Renderer) {
        self.prepared = None;
        renderer.clear_prepared();
        renderer.release_level_geometry();
    }

    /// Uploads about `budget` more bytes of `level`'s geometry before it
    /// shows (a platform spreading the upload over task turns, #184); the
    /// world is then made from it when the level is first drawn. Returns
    /// whether all of it is uploaded.
    pub fn prepare_world(
        &mut self,
        renderer: &mut Renderer,
        tree: &dyn Vfs,
        level: &Arc<LevelWorld>,
        budget: u64,
    ) -> Result<bool, String> {
        if !self
            .prepared
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(&p.level, level))
        {
            self.prepared = None;
            let (objects, draws) = world_geometry(renderer, level)?;
            let upload = renderer.begin_geometry(&level.geometry().layout, &objects, &draws)?;
            self.prepared = Some(PreparedWorld {
                level: level.clone(),
                upload,
                objects,
                draws,
                done: false,
            });
        }
        let Some(p) = self.prepared.as_mut().filter(|p| !p.done) else {
            return Ok(true);
        };
        let path = level.geometry_path();
        let mut file = tree.open(&path).map_err(|e| format!("{path}: {e}"))?;
        let mut source = level.geometry().reader(&mut file);
        p.done = p.upload.step(renderer, &mut source, &p.objects, budget)?;
        if p.done {
            // Uploaded: the CPU copy goes before the level shows.
            p.objects = ObjectGeometry::default();
        }
        Ok(p.done)
    }

    fn upload_world(
        &mut self,
        renderer: &mut Renderer,
        tree: &dyn Vfs,
        level: &LevelWorld,
    ) -> Result<World, String> {
        let quality = self.quality.clone();
        // Prepared while the level loaded, finished here if need be.
        let mut prepared = self
            .prepared
            .take()
            .filter(|p| std::ptr::eq(Arc::as_ptr(&p.level), level));
        let (objects, draws) = match &prepared {
            Some(p) => (None, p.draws.clone()),
            None => {
                let (objects, draws) = world_geometry(renderer, level)?;
                (Some(objects), draws)
            }
        };
        // Each texture file once; one that fails is left unbound (reported).
        let mut textures: HashMap<String, Option<Texture>> = HashMap::new();
        let surfaces: Vec<Surface<Texture>> = level
            .surfaces
            .iter()
            .map(|s| {
                s.clone().map_textures(|path| {
                    textures
                        .entry(path.clone())
                        .or_insert_with(|| {
                            load_texture(renderer, tree, &quality, &path)
                                .map_err(|e| self.errors.push(format!("{path}: {e}")))
                                .ok()
                        })
                        .clone()
                })
            })
            .collect();
        let mut texture = |path: &String| {
            textures
                .entry(path.clone())
                .or_insert_with(|| {
                    load_texture(renderer, tree, &quality, path)
                        .map_err(|e| self.errors.push(format!("{path}: {e}")))
                        .ok()
                })
                .clone()
        };
        // Any section's cube map or cloud texture failing to upload: no sky
        // at any hour (our choice; reported like every texture). A sun
        // texture failing leaves only that section without its sun.
        let sky = level
            .sky
            .sections
            .iter()
            .map(|s| {
                Some(SkySection {
                    cube: texture(&s.cube)?,
                    clouds: texture(&s.clouds)?,
                    sun: s.sun.as_ref().and_then(&mut texture),
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(|sections| SkyTextures { sections });
        self.first_object_draw = draws.len() - level.objects.draws.len();
        let mut next = 0;
        self.static_draw_of = (level.draw_surfaces.iter())
            .map(|s| {
                s.map(|_| {
                    next += 1;
                    next - 1
                })
            })
            .collect();
        // Prepared textures no surface or effect took are not kept.
        renderer.clear_prepared();
        // The static geometry streams from its file to the GPU, a piece
        // at a time.
        let path = level.geometry_path();
        let mut file = tree.open(&path).map_err(|e| format!("{path}: {e}"))?;
        let mut source = level.geometry().reader(&mut file);
        let world = match (prepared.take(), objects) {
            (Some(mut p), _) => {
                if !p.done {
                    p.upload.step(renderer, &mut source, &p.objects, u64::MAX)?;
                }
                renderer.finish_world(p.upload, &surfaces, &draws, sky.as_ref())?
            }
            (None, Some(objects)) => renderer.create_world_from(
                &mut source,
                &objects,
                &surfaces,
                &draws,
                sky.as_ref(),
            )?,
            (None, None) => unreachable!("the objects are taken without a prepared world"),
        };
        if let Some(e) = world.sky_error() {
            self.errors.push(format!("{}: sky: {e}", level.dir));
        }
        Ok(world)
    }

    /// Keeps the GPU world of `level`, once made, through scenes without a
    /// world (the loading screen's, after the level was drawn unseen ahead
    /// of showing, #355), until called with `None`.
    pub fn hold_world(&mut self, level: Option<Arc<LevelWorld>>) {
        self.held = level;
    }

    fn holds_world(&self) -> bool {
        match (&self.held, &self.world) {
            (Some(held), Some((level, _))) => Arc::ptr_eq(held, level),
            _ => false,
        }
    }

    /// The draw list of `scene` at engine clock `clock`. Images and videos
    /// no longer in the scene are released, and so is a world no longer
    /// shown (unless held, [`Presenter::hold_world`]).
    pub fn draw_list(
        &mut self,
        renderer: &mut Renderer,
        tree: &dyn Vfs,
        scene: &Scene,
        clock: u64,
    ) -> DrawList {
        let (w, h) = (
            scene.resolution.width as f32,
            scene.resolution.height as f32,
        );
        // Output pixels with integer centres (the scene's convention) to UI
        // units with the renderer's half-pixel centres.
        let to_ui = |[x, y]: [f32; 2]| [(x + 0.5) * UI_WIDTH / w, (y + 0.5) * UI_HEIGHT / h];
        let mut list = DrawList {
            ramp: scene.ramp,
            picture: scene.picture,
            quads: std::mem::take(&mut self.spares.quads),
            ..Default::default()
        };
        if self.quality != scene.texture_quality {
            self.quality = scene.texture_quality.clone();
        }
        // The off-screen target, made at the game's size before any level
        // (frame-presentation.md 1.2); stereo XR world frames size `post`
        // through `PostProcess::prepare_eye` instead so `1600 × 1200` UI
        // resolution never thrashes the stereo eye target.
        let stereo_world = scene
            .world
            .as_ref()
            .is_some_and(|w| !w.covered && w.stereo.is_some());
        if !stereo_world {
            let screen = (scene.resolution.width, scene.resolution.height);
            renderer.prepare_presentation(screen, &scene.presentation);
        }
        match &scene.world {
            Some(world) => {
                // Uploaded (or kept) even when covered, so it is ready; the
                // frame's lists in the renderer's pool
                // (docs/architecture/memory.md, The allocator).
                let frame = crate::core::memory_manager::frame_lists(|| {
                    self.world_frame(renderer, tree, world)
                });
                list.world = frame.filter(|_| !world.covered).map(|mut f| {
                    f.presentation = scene.presentation;
                    f.filtering = scene.filtering;
                    f.geometry_lod = scene.geometry_lod;
                    if let Some(p) = &mut f.projected {
                        p.lerp = scene.lmodel_lerp;
                    }
                    // The level hands over the player's screen effects
                    // (frame-presentation.md 2.2 step 5).
                    f.effects = Some(head_faded(&world.screen_effects, world.head_fade));
                    f
                });
            }
            None if self.holds_world() => {}
            None => {
                if self.world.take().is_some() {
                    renderer.clear_details();
                    renderer.clear_billboards();
                    renderer.clear_level_textures();
                }
                self.particle_shaders.clear();
                self.glow_shaders.clear();
                self.tracer_texture = None;
            }
        }
        self.noise_after_reset(renderer, tree, scene.presentation.resets);
        // The quads of the sprites before the lens's (some may have no
        // texture).
        let mut before_lens = 0;
        for (i, sprite) in scene.sprites.iter().enumerate() {
            if scene.lens.as_ref().is_some_and(|l| i == l.drawn) {
                before_lens = list.quads.len();
            }
            let texture = match &sprite.texture {
                TextureId::Image { path } => self.image(renderer, tree, path),
                TextureId::SavePicture { path, bytes } => {
                    self.image_of(renderer, path, || Ok::<_, io::Error>(bytes.clone()))
                }
                TextureId::Video {
                    path,
                    start_ms,
                    looping,
                } => self.video(renderer, tree, path, *start_ms, *looping, clock),
                TextureId::Splash => self.splash.clone(),
                TextureId::White => Some(
                    self.white
                        .get_or_insert_with(|| {
                            renderer.owning(Owner::Images, || {
                                renderer.create_rgba_texture(1, 1, &[255; 4])
                            })
                        })
                        .clone(),
                ),
            };
            let Some(texture) = texture else { continue };
            let (tw, th) = texture.size();
            let (tw, th) = (tw as f32, th as f32);
            let corners = sprite.corners.map(to_ui);
            let mut quad = Quad::new(Rect::new(0.0, 0.0, 0.0, 0.0), &texture);
            quad.corners = Some(corners);
            quad.source = Rect::new(
                sprite.uv_min[0] * tw,
                sprite.uv_min[1] * th,
                (sprite.uv_max[0] - sprite.uv_min[0]) * tw,
                (sprite.uv_max[1] - sprite.uv_min[1]) * th,
            );
            let c = sprite.color;
            quad.color = [c.r, c.g, c.b, c.a];
            quad.corner_colors = sprite
                .corner_colors
                .map(|cs| cs.map(|c| [c.r, c.g, c.b, c.a]));
            list.quads.push(quad);
        }
        if let Some(lens) = scene.lens.as_ref().filter(|_| list.world.is_none()) {
            if lens.drawn >= scene.sprites.len() {
                before_lens = list.quads.len();
            }
            let map = match &lens.texture {
                TextureId::Image { path } => self.image(renderer, tree, path),
                _ => None,
            };
            if let (Some(map), Some((size, _))) = (map, renderer.presentation_target()) {
                list.quads
                    .insert(before_lens, lens_quad(&lens.quad(size), size, &map));
                list.lens = Some(MenuLens {
                    drawn: before_lens,
                    presentation: scene.presentation,
                });
            }
        }
        // Images no longer drawn are released too, e.g. the loading image's
        // textures once the overlay ends (loading-screen.md section 2,
        // step 6).
        let lens = scene.lens.as_ref().map(|l| &l.texture);
        self.images.retain(|path, _| {
            let drawn = |t: &TextureId| {
                matches!(t, TextureId::Image { path: p } | TextureId::SavePicture { path: p, .. } if p == path)
            };
            scene.sprites.iter().any(|s| drawn(&s.texture)) || lens.is_some_and(drawn)
        });
        self.videos.retain(|path, _| {
            scene
                .sprites
                .iter()
                .any(|s| matches!(&s.texture, TextureId::Video { path: p, .. } if p == path))
        });
        list
    }
}

/// The screen effects `set` handed over with a WebXR head `fade` (0 … 1)
/// into level geometry (`docs/architecture/vr.md` §Camera, movement and
/// comfort): the set with its base and added colours scaled by
/// 1 − `fade`, so the post-process (frame-presentation.md 3.4) darkens
/// the world toward black; the set itself at 0.
fn head_faded(set: &EffectValues, fade: f32) -> ScreenEffects {
    let keep = 1.0 - fade.clamp(0.0, 1.0);
    if keep >= 1.0 {
        return ScreenEffects::handed_over(set);
    }
    ScreenEffects::handed_over(&EffectValues {
        color_base: set.color_base.map(|c| c * keep),
        color_add: set.color_add.map(|c| c * keep),
        ..*set
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_noise_texture_is_made_again_at_each_device_reset_after_the_upload() {
        let mut made = None;
        // The world's upload made it, with 3 resets so far.
        assert!(!noise_due(&mut made, 3));
        assert!(!noise_due(&mut made, 3));
        assert!(noise_due(&mut made, 4));
        assert!(!noise_due(&mut made, 4));
        assert!(noise_due(&mut made, 6));
    }
    use crate::core::vfs::read_ahead::READ_AHEAD;
    use crate::core::vfs::{DirEntry, VfsFile};
    use std::cell::Cell;
    use std::io::{self, Cursor, Read, Seek, SeekFrom};

    /// MSB-first bit writer matching Theora's `PackBuf` convention.
    #[derive(Default)]
    struct BitWriter {
        bytes: Vec<u8>,
        cur: u8,
        used: u8,
    }

    impl BitWriter {
        fn write(&mut self, value: u64, bits: u8) {
            for shift in (0..bits).rev() {
                let bit = ((value >> shift) & 1) as u8;
                self.cur = (self.cur << 1) | bit;
                self.used += 1;
                if self.used == 8 {
                    self.bytes.push(self.cur);
                    self.cur = 0;
                    self.used = 0;
                }
            }
        }

        fn write_bytes(&mut self, data: &[u8]) {
            for &b in data {
                self.write(u64::from(b), 8);
            }
        }

        fn finish(mut self) -> Vec<u8> {
            if self.used > 0 {
                self.bytes.push(self.cur << (8 - self.used));
            }
            self.bytes
        }
    }

    fn ogg_crc(data: &[u8]) -> u32 {
        let mut crc = 0u32;
        for &b in data {
            crc ^= u32::from(b) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04c1_1db7
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    /// Wraps packets into single-stream Ogg pages (spanning multiple pages when
    /// a packet exceeds 255 lacing segments).
    fn mux_ogg(packets: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut seq = 0u32;
        for (i, pkt) in packets.iter().enumerate() {
            let mut segments = Vec::with_capacity(pkt.len() / 255 + 1);
            segments.resize(pkt.len() / 255, 255u8);
            segments.push((pkt.len() % 255) as u8);
            let mut offset = 0usize;
            for (chunk_idx, seg_slice) in segments.chunks(255).enumerate() {
                let last_chunk = (chunk_idx + 1) * 255 >= segments.len();
                let body_len: usize = seg_slice.iter().map(|&n| usize::from(n)).sum();
                let mut header_type = 0u8;
                if chunk_idx > 0 {
                    header_type |= 0x01;
                }
                if i == 0 && chunk_idx == 0 {
                    header_type |= 0x02;
                }
                if i + 1 == packets.len() && last_chunk {
                    header_type |= 0x04;
                }
                let granpos: u64 = if !last_chunk {
                    u64::MAX
                } else if i < 3 {
                    0
                } else {
                    (i - 2) as u64
                };
                let page_start = out.len();
                out.extend_from_slice(b"OggS");
                out.push(0);
                out.push(header_type);
                out.extend_from_slice(&granpos.to_le_bytes());
                out.extend_from_slice(&1u32.to_le_bytes());
                out.extend_from_slice(&seq.to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.push(seg_slice.len() as u8);
                out.extend_from_slice(seg_slice);
                out.extend_from_slice(&pkt[offset..offset + body_len]);
                let crc = ogg_crc(&out[page_start..]);
                out[page_start + 22..page_start + 26].copy_from_slice(&crc.to_le_bytes());
                offset += body_len;
                seq += 1;
            }
        }
        out
    }

    /// Builds a 16×16 4:2:0 10-fps Ogg Theora stream of `frame_count` frames:
    /// frame 0 is an intra keyframe, and frames `1..frame_count` are `INTER_NOMV`
    /// P-frames that each add a positive DC residual onto the previous frame's
    /// top-left luma block. `pad_per_frame` appends zero bytes to each frame
    /// packet so tests can exercise multi-megabyte streams while keeping each
    /// packet well within [`READ_AHEAD`].
    fn synthetic_ogm(frame_count: usize, pad_per_frame: usize) -> Vec<u8> {
        let mut id = BitWriter::default();
        id.write(0x80, 8);
        id.write_bytes(b"theora");
        id.write(3, 8);
        id.write(2, 8);
        id.write(1, 8);
        id.write(1, 16); // frame_width = 16
        id.write(1, 16); // frame_height = 16
        id.write(16, 24); // pic_width = 16
        id.write(16, 24); // pic_height = 16
        id.write(0, 8); // pic_x
        id.write(0, 8); // pic_y
        id.write(10, 32); // fps_numerator = 10 (100 ms per frame)
        id.write(1, 32); // fps_denominator = 1
        id.write(1, 24); // aspect_numerator
        id.write(1, 24); // aspect_denominator
        id.write(0, 8); // colorspace
        id.write(0, 24); // target_bitrate
        id.write(0, 6); // quality
        id.write(6, 5); // keyframe_granule_shift
        id.write(0, 2); // pixel_fmt = 4:2:0
        id.write(0, 3); // reserved

        let mut comment = Vec::with_capacity(15);
        comment.push(0x81);
        comment.extend_from_slice(b"theora");
        comment.extend_from_slice(&0u32.to_le_bytes());
        comment.extend_from_slice(&0u32.to_le_bytes());

        let mut setup = BitWriter::default();
        setup.write(0x82, 8);
        setup.write_bytes(b"theora");
        setup.write(0, 3); // loop_filter_limits nbits = 0
        setup.write(0, 4); // ac_scale nbits - 1 = 0
        setup.write(0, 64);
        setup.write(0, 4); // dc_scale nbits - 1 = 0
        setup.write(0, 64);
        setup.write(0, 9); // 1 base matrix
        for _ in 0..64 {
            setup.write(16, 8);
        }
        setup.write(62, 6); // qi range of 63 covering 0..63
        for i in 1..6 {
            setup.write(0, 1); // reuse previous qi_ranges
            if i >= 3 {
                setup.write(0, 1);
            }
        }
        // 80 two-leaf Huffman trees: bit 0 -> EOB1 (token 0), bit 1 -> +1 (token 9).
        for _ in 0..80 {
            setup.write(0, 1);
            setup.write(1, 1);
            setup.write(0, 5);
            setup.write(1, 1);
            setup.write(9, 5);
        }

        let mut packets = vec![id.finish(), comment, setup.finish()];
        for k in 0..frame_count {
            let mut f = BitWriter::default();
            f.write(0, 1); // data packet
            if k == 0 {
                f.write(0, 1); // INTRA
                f.write(0, 6); // qi = 0
                f.write(0, 1); // single qi
                f.write(0, 3); // reserved
                f.write(0, 8); // DC Huffman tables [0, 0]
                f.write(1, 1); // fragment 0 DC = +1
            } else {
                f.write(1, 1); // INTER
                f.write(0, 6); // qi = 0
                f.write(0, 1); // single qi
                f.write(0, 1); // partial_sb_flags: false
                f.write(0b11_1111, 6);
                f.write(0, 12);
                f.write(1, 1); // coded_sb_flags: true
                f.write(0b11_1111, 6);
                f.write(0, 12);
                f.write(5, 3); // mode scheme 5 (bit 0 = INTER_NOMV)
                f.write(0, 1); // macroblock 0 = INTER_NOMV
                f.write(0, 1); // mv scheme
                f.write(0, 8); // DC Huffman tables [0, 0]
                f.write(1, 1); // fragment 0 DC residual = +1
            }
            let mut pkt = f.finish();
            pkt.resize(pkt.len() + pad_per_frame, 0);
            packets.push(pkt);
        }
        mux_ogg(&packets)
    }

    struct CountingVfs {
        bytes: Arc<Vec<u8>>,
        opens: Cell<u32>,
        bytes_read: Cell<u64>,
    }

    struct CountingFile<'a> {
        cursor: Cursor<&'a [u8]>,
        bytes_read: &'a Cell<u64>,
    }

    impl Read for CountingFile<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.cursor.read(buf)?;
            self.bytes_read.set(self.bytes_read.get() + n as u64);
            Ok(n)
        }
    }

    impl Seek for CountingFile<'_> {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.cursor.seek(pos)
        }
    }

    impl VfsFile for CountingFile<'_> {
        fn size(&self) -> u64 {
            self.cursor.get_ref().len() as u64
        }
    }

    impl Vfs for CountingVfs {
        fn open(&self, _: &str) -> io::Result<Box<dyn VfsFile + '_>> {
            self.opens.set(self.opens.get() + 1);
            Ok(Box::new(CountingFile {
                cursor: Cursor::new(&self.bytes),
                bytes_read: &self.bytes_read,
            }))
        }

        fn read_dir(&self, _: &str) -> io::Result<Vec<DirEntry>> {
            Ok(Vec::new())
        }
    }

    impl CountingVfs {
        fn new(bytes: Vec<u8>) -> Self {
            Self {
                bytes: Arc::new(bytes),
                opens: Cell::new(0),
                bytes_read: Cell::new(0),
            }
        }
    }

    fn luma_rows(frame: &Frame<'_>) -> Vec<u8> {
        let y = &frame.texture_planes()[0];
        (0..y.height)
            .flat_map(|r| y.row(r).iter().copied())
            .collect()
    }

    #[test]
    fn head_fade_darkens_the_identity_to_black() {
        let id = EffectValues::IDENTITY;
        assert_eq!(head_faded(&id, 0.0), ScreenEffects::identity());
        assert!(!head_faded(&id, 0.0).active());
        let half = head_faded(&id, 0.5);
        assert!(half.active());
        assert_eq!(half.color_base, [64; 3]);
        let black = head_faded(&id, 1.0);
        assert_eq!(black.color_base, [0; 3]);
        assert_eq!(black.color_add, [0; 3]);
    }

    #[test]
    fn the_level_hands_over_its_screen_effects() {
        // frame-presentation.md 2.2 step 5: the set as the renderer takes
        // it, faded with the head as the identity is.
        let set = EffectValues {
            gray: 0.5,
            color_add: [0.2, 0.0, 0.0],
            ..EffectValues::IDENTITY
        };
        let handed = head_faded(&set, 0.0);
        assert_eq!(handed, ScreenEffects::handed_over(&set));
        assert!(handed.active());
        assert_eq!(handed.color_add, [51, 0, 0]);
        assert_eq!(head_faded(&set, 1.0).color_add, [0; 3]);
        assert_eq!(head_faded(&set, 1.0).gray, 0.5);
    }

    #[test]
    fn catch_up_decodes_intermediate_p_frames_and_uploads_only_final_frame() {
        let ogm = synthetic_ogm(5, 0);
        let mut reference = TheoraVideo::open(Cursor::new(ogm.as_slice())).unwrap();
        let mut expected = Vec::new();
        while let Some(frame) = reference.next_frame().unwrap() {
            expected.push(luma_rows(&frame));
        }
        assert_eq!(expected.len(), 5);
        for pair in expected.windows(2) {
            assert!(
                pair[0][0] < pair[1][0],
                "each P-frame must accumulate onto the prior frame ({} vs {})",
                pair[0][0],
                pair[1][0]
            );
        }

        let vfs = CountingVfs::new(ogm);
        let mut player = Player::open(&vfs, "menu.ogm", 0, true, |w, h| {
            assert_eq!((w, h), (16, 16));
            Vec::<u8>::new()
        })
        .unwrap();

        // Frame 0 at t = 0 ms: uploaded once.
        let mut uploads = 0u32;
        player
            .advance(&vfs, 0, |tex, frame| {
                uploads += 1;
                *tex = luma_rows(frame);
            })
            .unwrap();
        assert_eq!(uploads, 1);
        assert_eq!(player.texture, expected[0]);

        // t = 50 ms is still frame 0: zero uploads.
        uploads = 0;
        player
            .advance(&vfs, 50, |_, _| {
                uploads += 1;
            })
            .unwrap();
        assert_eq!(uploads, 0);

        // t = 350 ms jumps to frame 3 (frames 1, 2, 3 due): P-frames 1 and 2
        // decode in order, and only frame 3 is uploaded.
        uploads = 0;
        player
            .advance(&vfs, 350, |tex, frame| {
                uploads += 1;
                assert_eq!(frame.number, 3);
                *tex = luma_rows(frame);
            })
            .unwrap();
        assert_eq!(uploads, 1);
        assert_eq!(player.texture, expected[3]);

        // t = 650 ms wraps to pass 1, frame 1 (6 % 5 == 1): decodes frame 4 of
        // pass 0, learns the length, rewinds, decodes frames 0 and 1 of pass 1,
        // and uploads only frame 1.
        uploads = 0;
        player
            .advance(&vfs, 650, |tex, frame| {
                uploads += 1;
                assert_eq!(frame.number, 1);
                *tex = luma_rows(frame);
            })
            .unwrap();
        assert_eq!(uploads, 1);
        assert_eq!(player.pass, 1);
        assert_eq!(player.texture, expected[1]);
    }

    #[test]
    fn looping_video_streams_in_bounded_window_across_rewinds() {
        let ogm = synthetic_ogm(8, 64 << 10);
        let file_len = ogm.len();
        assert!(file_len > 2 * READ_AHEAD);

        let mut reference = TheoraVideo::open(Cursor::new(ogm.as_slice())).unwrap();
        let mut expected = Vec::new();
        while let Some(frame) = reference.next_frame().unwrap() {
            expected.push(luma_rows(&frame));
        }
        assert_eq!(expected.len(), 8);

        let vfs = CountingVfs::new(ogm);
        let mut player =
            Player::open(&vfs, "ui_mm_main_back_crop.ogm", 0, true, |_, _| Vec::new()).unwrap();
        assert_eq!(player.source.held(), READ_AHEAD);
        assert_eq!(vfs.opens.get(), 1);
        assert_eq!(vfs.bytes_read.get(), READ_AHEAD as u64);

        // Step across three full passes (pass 0 -> rewind -> pass 1 -> rewind -> pass 2),
        // keeping strictly at most READ_AHEAD bytes in memory and matching every frame.
        for step in 0..24u64 {
            player
                .advance(&vfs, step * 100, |tex, frame| {
                    *tex = luma_rows(frame);
                })
                .unwrap();
            assert!(player.source.held() <= READ_AHEAD);
            assert_eq!(player.texture, expected[(step % 8) as usize]);
        }
        assert_eq!(player.pass, 2);
    }

    #[test]
    fn non_looping_video_keeps_bounded_window_and_holds_last_frame() {
        let non_loop = synthetic_ogm(10, 64 << 10);
        assert!(non_loop.len() > 2 * READ_AHEAD);

        let mut reference = TheoraVideo::open(Cursor::new(non_loop.as_slice())).unwrap();
        let mut expected = Vec::new();
        while let Some(frame) = reference.next_frame().unwrap() {
            expected.push(luma_rows(&frame));
        }

        let vfs = CountingVfs::new(non_loop);
        let mut player = Player::open(&vfs, "intro.ogm", 0, false, |_, _| Vec::new()).unwrap();
        assert_eq!(player.source.held(), READ_AHEAD);
        for step in 0..12u64 {
            player
                .advance(&vfs, step * 100, |tex, frame| {
                    *tex = luma_rows(frame);
                })
                .unwrap();
            assert!(player.source.held() <= READ_AHEAD);
            assert_eq!(player.texture, expected[step.min(9) as usize]);
        }
        assert_eq!(player.pass, 0);
    }
}
