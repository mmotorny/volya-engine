// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! A New Game's level (docs/behavior/level-loading.md): which level, its
//! static world, and the view from the player's start
//! (docs/behavior/world-coordinates.md 4, docs/behavior/view-projection.md
//! 2.3), under the weather of the game clock's
//! time of day (docs/formats/sav.md sections 5 and 12,
//! docs/behavior/static-shading.md section 9), with its collision world
//! (docs/formats/level-cform.md), walked by the player in first person
//! (docs/behavior/player-movement.md) within its character's condition
//! (docs/behavior/player-state.md), its objects switched online and
//! offline by the offline simulation as the player moves
//! (docs/behavior/offline-simulation.md).
//!
//! [`LevelScreen::load`] reads everything synchronously through the VFS
//! but the geometry's buffers: only their layout is read
//! ([`LevelWorld::geometry`]), and the presenter streams them from the file
//! to the GPU on the first frame drawn, so the CPU never holds them whole.

use std::borrow::Cow;
use std::cell::{Ref, RefCell};
use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use serde::Serialize;

use crate::attached_items::{self, AttachedItems, Holder, Holdings, ItemSection, ShownItem};
use crate::characters::{self, Characters};
use crate::controls::{Controls, SlotAction};
use crate::core::artefacts::{
    ArtefactRecord, ArtefactSection, Artefacts, Behaviour as ArtefactBehaviour,
};
use crate::core::autosave::Schedule;
use crate::core::camera::{self, Angles, Mat4, Vec3};
use crate::core::camera_effects::CameraEffects;
use crate::core::character::active_slot::{BANDAGE_CLASS, MEDKIT_CLASS, RIFLE_SLOT_MASK};
use crate::core::character::condition::Activity;
use crate::core::character::hits::{Hit, HitType, TYPE_COUNT};
use crate::core::character::inventory::{Inventory, InventoryItem, Place};
use crate::core::character::{self, CharacterState, HitMovement, SpecificCharacter};
use crate::core::character_identity::Identities;
use crate::core::climbing::Ladder;
use crate::core::clock::GameClock;
use crate::core::collision::{CollisionWorld, geometry};
use crate::core::config;
use crate::core::config::Config;
use crate::core::detector::DetectorSection;
use crate::core::file_cache::{self, CachedFile};
use crate::core::first_person_model;
use crate::core::info_portions::InfoPortions;
use crate::core::input::Input;
use crate::core::level::{DrawItem, Level};
use crate::core::lights::LightId;
use crate::core::lights::{LightSettings, Lights};
use crate::core::movement::{Flags, MovementConfig, Player};
use crate::core::news::News;
use crate::core::object_light::{self, SkyVisibility};
use crate::core::occlusion::object_box;
use crate::core::occlusion::{OcclusionMesh, View};
use crate::core::particles::placed::{Origin, PlacedEffect, PlacedEffects, particle_capacity};
use crate::core::particles::random::Shared;
use crate::core::physics::Timers;
use crate::core::physics::collision_damage::CollisionConstants;
use crate::core::physics::contact_events::{
    CollideVolume, ContactSound, PairLists as ContactPairLists,
};
use crate::core::physics::shell::ItemBuild;
use crate::core::simulation::cover_points::CoverPoints;
use crate::core::simulation::graph::Graph;
use crate::core::simulation::navigation::Navigation;
use crate::core::simulation::saving::{read_save, spawn_binding};
use crate::core::simulation::{AlifeConfig, Changes, Simulation};
use crate::core::sound::Fatal;
use crate::core::sound::ambient::AmbientParticles;
use crate::core::sound::player_body::{
    BodyEvent, BodySoundNames, BodyState, DEATHS, ShockEffector,
};
use crate::core::talk::TalkSides;
use crate::core::vfs::{self, Vfs};
use crate::core::visibility::{Frustum, Sectors};
use crate::core::weapons::attachment::{Mount as WeaponMount, MountKeys, WeaponBones};
pub use crate::core::weapons::binocular_frames::{Corner, Targets as FrameTargets};
use crate::core::weapons::dispersion::{self, CameraSpeed};
use crate::core::weapons::flight::{
    self, BulletFlight, Contact, ElementHit, FlightSettings, FlightWorld, FlyingBullet, Living,
    Struck, Target as BulletTarget,
};
use crate::core::weapons::impacts::{self, ImpactSettings, Response};
use crate::core::weapons::recoil::{self, RecoilKeys, ShotEffect};
use crate::core::weapons::shot_effects::{self, EffectKeys, Mount, Scene as ShotScene};
use crate::core::weapons::throwing::{ThrowConfig, ThrowEvent, ThrowHolder};
use crate::core::weapons::tracers::{self, Tracer, TracerBullet, TracerCamera, Tracers};
use crate::core::weapons::zoom::{self, ZoomConfig, ZoomEvent, ZoomInertia};
use crate::core::weapons::{
    self, Bullet, DispersionConfig, FireConfig, FireEffect, FireFrame, KnifeConfig, PlayerAim,
    PlayerDispersion, WeaponAction, WeaponKind, WeaponMotions,
};
use crate::core::weather::weathers::Weathers;
use crate::core::weather::{Environment, texture_name as weather_texture_name};
use crate::core::zones::{
    AutosaveTask, Behaviour, SoundEvent, Target, ZoneRecord, ZoneSection, Zones,
};
use crate::creature_bodies::{CreatureBodies, FrameBodies, placed};
use crate::crosshair::{self, CrosshairRecord, PickShape};
use crate::data::GameData;
use crate::detector::{DetectorReport, DetectorSound, PlayerDetectors};
use crate::first_person_models::{self, FirstPersonModels, FirstPersonScene};
use crate::footsteps::{self, MaterialPairs, PlayerFootsteps};
use crate::held_weapons::HeldWeapon;
use crate::level_details::{self, DetailsScene, DetailsWorld, LevelDetailObjects};
use crate::level_doors::{DoorReport, LevelDoors};
use crate::level_lights::{self, GlowShader, LevelLights, LightCamera, LightsData};
use crate::level_physics::{Collisions, LevelPhysics, PhysicsReport, PhysicsSettings};
use crate::level_sound::ZoneSoundNames;
use crate::level_sound::{LevelSoundData, SoundInputs};
use crate::level_talk::{self, Candidate, LevelTalk, TalkReport};
use crate::level_visibility::{Item, LevelVisibility, Seen, portal_fade_into};
use crate::loading_screen::Stage;
use crate::objects::{self, LevelObjects, LoadedModel, Names, ObjectsReport};
use crate::particle_drawing::{self, ParticleShader};
use crate::player_hint::{self, HintConfig, HintKind, PlayerHint};
use crate::render::billboards::BillboardGroup;
use crate::render::present::EffectValues;
use crate::render::sky::{SkySection, SkyTextures};
use crate::render::world::{DetailWindow, Surface};
use crate::scene::{Scene, WorldScene};
use crate::script::dialogs::Event as DialogEvent;
use crate::script::game_object::callbacks::ObjectEvent;
use crate::script::level::LevelVertices;
use crate::script::simulation::AlifeSimulator;
use crate::script::story::{SharedInfoPortions, SharedNews};
use crate::scripts::{ClientObject, ClientSpawning};
use crate::shading::{self, ShaderLibrary};
use crate::sky::{self, Flares, SkyCamera, SunFade};
use crate::torch::{PlayerTorchData, PlayerTorches, TorchReport, TorchSound};
use crate::weapon_wheel::{WeaponWheel, WheelSlot};
use std::collections::{HashMap, HashSet};
use volya_engine_formats::env_mod::{self, EnvModifier};
use volya_engine_formats::game_graph::GameGraph;
use volya_engine_formats::gamemtl;
use volya_engine_formats::lanims::ColourAnimations;
use volya_engine_formats::level::{GEOMETRY_LOD, SSA_LOD_A, SSA_LOD_B, Thresholds};
use volya_engine_formats::level::{LevelFile, split_shader_entry};
use volya_engine_formats::level_geom::{GeomBuffer, GeomFile, GeomLayout, GeomSource};
use volya_engine_formats::level_hom;
use volya_engine_formats::model as model_math;
use volya_engine_formats::object::{self as record, ObjectRecord};
use volya_engine_formats::ogf::{TreeInstance, VisualType};
use volya_engine_formats::particles as particle_records;
use volya_engine_formats::patrol_path::PatrolPaths;
use volya_engine_formats::sav::Save;
use volya_engine_formats::sav::registries::{InfoPortion, PerObject};
use volya_engine_formats::shaders_xr;
use volya_engine_formats::spawn;
use volya_engine_formats::ui::Resolution;

/// The spawn file's name: the first server parameter `all`
/// (level-loading.md section 2.1).
pub const SPAWN_NAME: &str = "all";
/// Files a level directory must hold to be a level (section 2.2).
pub const LEVEL_FILES: [&str; 4] = ["level", "level.ltx", "level.geom", "level.cform"];
/// `rs_vis_distance` of the shipped `user.ltx` (view-projection.md 2.1),
/// in force until the app hands over the console's.
pub const VIS_DISTANCE: f32 = 1.0;
/// Minimum configurable VR standing eye height, metres (`docs/architecture/vr.md`).
pub const XR_MIN_EYE_HEIGHT: f32 = 1.38;
/// Maximum configurable VR standing eye height, metres (`docs/architecture/vr.md`).
pub const XR_MAX_EYE_HEIGHT: f32 = 2.00;
/// Clearance kept between a scaled crouched/low-crouched VR eye and the top of
/// `PlayerBody`'s crouch (`1.50 m`) / low-crouch (`1.20 m`) collision box so
/// taller players never poke above vent ceilings (`docs/architecture/vr.md`).
const XR_CROUCH_CEILING_MARGIN: f32 = 0.10;
/// Longest frame the sun's fade advances by, seconds (our choice).
const MAX_STEP: f32 = 0.1;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// The static world shared between the level and the presenter.
#[derive(Debug)]
pub struct LevelWorld {
    /// The level directory name, e.g. `l01_escape`.
    pub name: String,
    /// The level directory in the game tree.
    pub dir: String,
    pub shaders: Vec<String>,
    pub draw_items: Vec<DrawItem>,
    /// The tree instances the draw items name ([`DrawItem::tree`]).
    pub tree_instances: Vec<TreeInstance>,
    /// The surfaces of the shader entries the draw items use, textures as
    /// file paths (static-shading.md sections 4.2, 7, 8).
    pub surfaces: Vec<Surface<String>>,
    /// The sectors, portals and static visual hierarchy, shared with the
    /// camera pass: each draw item's bounding sphere is its visual's
    /// ([`Sectors::sphere`]).
    pub sectors: Arc<Sectors>,
    /// The progressive visuals' detail windows, from their
    /// [`DrawItem::detail`] spans' starts (a `level.geom` record shared by
    /// tree instances once), and each draw item's (`[first, count]` of
    /// them; count 0: none).
    pub detail_windows: Vec<DetailWindow>,
    pub draw_windows: Vec<[u32; 2]>,
    /// The surface of each draw item; `None` where its entry is not drawn.
    pub draw_surfaces: Vec<Option<u32>>,
    /// Shader entries not drawn, with why.
    pub not_drawn: Vec<(String, String)>,
    /// The sky's textures as file paths, per hourly section of the weather
    /// cycle (sky.md sections 3.2, 5–7).
    pub sky: SkyTextures<String>,
    /// The lens-flare section of each hourly section, the sun sprite's
    /// texture as a file path (sky.md 7.2).
    pub flares: Vec<Flares>,
    /// The layout of `level.geom`'s vertex and index buffers, which stay
    /// in the file until the presenter uploads them.
    geometry: GeomFile,
    /// Each library effect's shader with located textures, for the
    /// effects the level's records, its zones and its weather's ambient
    /// effects can show (particle-drawing.md 5.1); `None` for the others and
    /// those not drawn.
    pub particle_shaders: Vec<Option<ParticleShader<String>>>,
    /// The most particles the level's effect objects can hold at once, for
    /// the renderer's buffers, which are sized for them with the world.
    pub particle_capacity: usize,
    /// The spawned objects drawn with the static world
    /// (docs/behavior/object-visual-and-transform.md).
    pub objects: LevelObjects,
    /// The glows' shaders, textures as file paths (glows.md 6).
    pub glow_shaders: Vec<GlowShader<String>>,
    /// The light passes' attenuation textures as file paths: `att`,
    /// `attclip`, `attpoint` (dynamic-lights.md 6.4).
    pub light_textures: Option<[String; 3]>,
    /// The presentation's noise texture `fx\fx_noise2` as a file path
    /// (frame-presentation.md 3.4).
    pub presentation_noise: Option<String>,
    /// The bullet tracers' texture `fx\fx_tracer` as a file path
    /// (bullet-tracers.md 4.7).
    pub tracer_texture: Option<String>,
    /// The detail models, their texture and shader (detail-objects.md 6);
    /// `None` for a level without `level.details`.
    pub details: Option<DetailsWorld>,
    /// The billboard groups' texture sets (ogf.md 7, static-shading.md
    /// 8.4); `None` for a level without billboards drawn.
    pub billboards: Option<BillboardsWorld>,
}

/// The progressive draw items' detail windows (ogf.md section 6), each
/// from its [`DrawItem::detail`] span's start, a `level.geom` record once
/// however many visuals share it; and each item's `[first, count]` of them.
fn detail_windows(
    level: &Level,
    geom: &GeomLayout,
    items: &[DrawItem],
) -> (Vec<DetailWindow>, Vec<[u32; 2]>) {
    let mut windows = Vec::new();
    let mut records: HashMap<u32, [u32; 2]> = HashMap::new();
    let of = items
        .iter()
        .map(|d| {
            let v = &level.visuals[d.visual as usize];
            let (Some(_), Some(w)) = (d.detail, v.detail_levels(&geom.progressive_meshes)) else {
                return [0, 0];
            };
            let mut add = || {
                let first = windows.len() as u32;
                // The span starts at the first window's start.
                let start = w.steps.iter().map(|s| s.index_offset).min().unwrap_or(0);
                windows.extend(
                    (w.steps.iter())
                        .map(|s| DetailWindow::new(s.index_offset - start, s.triangle_count)),
                );
                [first, w.steps.len() as u32]
            };
            match v.window_record {
                Some(k) => *records.entry(k).or_insert_with(add),
                None => add(),
            }
        })
        .collect();
    windows.shrink_to_fit();
    (windows, of)
}

/// What the presenter uploads for the billboards.
#[derive(Clone, Debug)]
pub struct BillboardsWorld {
    /// Each set's atlas and its `_nm`, as file paths.
    pub sets: Vec<[String; 2]>,
    /// The billboard groups, for the vertices a frame can draw.
    pub groups: usize,
}

/// Every texture file of `surfaces` and `sky`, each once.
fn texture_paths(surfaces: &[Surface<String>], sky: Option<&SkyTextures<String>>) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let surfaces = surfaces
        .iter()
        .flat_map(|s| s.textures.iter().chain([&s.env]).flatten());
    let sky = sky.into_iter().flat_map(|sky| {
        sky.sections
            .iter()
            .flat_map(|s| [Some(&s.cube), Some(&s.clouds), s.sun.as_ref()])
            .flatten()
    });
    for path in surfaces.chain(sky) {
        if seen.insert(path.as_str()) {
            paths.push(path.clone());
        }
    }
    paths
}

/// Adds the billboards' textures to `paths`, each once.
fn billboard_texture_paths(paths: &mut Vec<String>, billboards: Option<&BillboardsWorld>) {
    for t in billboards.into_iter().flat_map(|b| b.sets.iter().flatten()) {
        if !paths.contains(t) {
            paths.push(t.clone());
        }
    }
}

/// Adds the glows' and the light passes' textures to `paths`, each once.
fn light_texture_paths(
    paths: &mut Vec<String>,
    glows: &[GlowShader<String>],
    lights: Option<&[String; 3]>,
) {
    let glows = glows.iter().map(|g| &g.texture);
    for t in glows.chain(lights.into_iter().flatten()) {
        if !paths.contains(t) {
            paths.push(t.clone());
        }
    }
}

impl LevelWorld {
    /// Every texture file the level uploads, each once.
    pub fn texture_paths(&self) -> Vec<String> {
        let mut paths = texture_paths(&self.surfaces, Some(&self.sky));
        for s in self.particle_shaders.iter().flatten() {
            for t in s.textures() {
                if !paths.contains(t) {
                    paths.push(t.clone());
                }
            }
        }
        light_texture_paths(&mut paths, &self.glow_shaders, self.light_textures.as_ref());
        if let Some(d) = &self.details
            && !paths.contains(&d.texture)
        {
            paths.push(d.texture.clone());
        }
        billboard_texture_paths(&mut paths, self.billboards.as_ref());
        for t in [&self.presentation_noise, &self.tracer_texture]
            .into_iter()
            .flatten()
        {
            if !paths.contains(t) {
                paths.push(t.clone());
            }
        }
        paths
    }

    /// The layout of the static geometry's buffers, to be read from
    /// [`LevelWorld::geometry_path`].
    pub fn geometry(&self) -> &GeomFile {
        &self.geometry
    }

    /// The path of `level.geom` in the game tree.
    pub fn geometry_path(&self) -> String {
        format!("{}\\level.geom", self.dir)
    }
}

/// A dynamic item of the camera pass ([`LevelScreen::dynamic_items`]).
#[derive(Debug)]
enum DynamicItem {
    Light(LightId),
    Object(usize, [f32; 4]),
    Effect(usize, [f32; 4]),
    /// A glow: only counted for the turn of full updates
    /// (object-projected-light.md 5.3); glows are handled with the lights.
    Glow,
}

/// The camera pass's working lists beside [`Seen`]
/// ([`LevelScreen::dynamic_items`]), kept between frames.
#[derive(Debug, Default)]
struct PassLists {
    /// The frame's projected-light receivers with their sectors, and the
    /// receivers alone.
    receivers: Vec<(crate::projected_light::Receiver, u16)>,
    taken: Vec<crate::projected_light::Receiver>,
    /// The receivers given a slot this frame.
    new: Vec<(usize, u32)>,
    /// The portal fade's entries.
    fade: Vec<(f32, u32, u16, f32)>,
    /// Scratch list of near-clearance collision triangles (`update_view`).
    near_triangles: Vec<u32>,
    /// Scratch list of attached-item placements (`place_attached_items`).
    attached_placements: Vec<(usize, Option<volya_engine_formats::model::Mat4>)>,
}

/// The lists a frame's scene shares ([`WorldScene`]), kept between frames:
/// each refilled in place once the frame drawn with it lets it go.
#[derive(Debug, Default)]
struct SceneLists {
    particles: Arc<Vec<particle_drawing::ParticleDraw>>,
    particle_vertices: Arc<Vec<crate::render::particles::ParticleVertex>>,
    lights: Arc<Vec<crate::core::lights::LightPass>>,
    glows: Arc<Vec<crate::core::glows::GlowSprite>>,
    tracers: Arc<Vec<Tracer>>,
    /// The effect objects drawn of the origins drawn.
    records: Vec<usize>,
}

/// `list` emptied for refilling: in place where nothing else holds it.
fn refilled<T>(list: &mut Arc<Vec<T>>) -> &mut Vec<T> {
    if Arc::get_mut(list).is_none() {
        *list = Arc::default();
    }
    let list = Arc::get_mut(list).expect("held once");
    list.clear();
    list
}

/// The parts of an online stalker's motion update
/// ([`LevelScreen::with_stalker_motions`]).
pub struct StalkerMotionParts<'a> {
    pub model: &'a mut crate::core::motion_playback::AnimatedModel,
    pub give: Option<crate::core::stalker_motions::StalkerModel>,
    pub notified: Vec<crate::core::motion_playback::Notified>,
    pub clock: crate::core::motion_playback::Clock,
    pub random: &'a mut crate::core::sound::random::SharedRandom,
}

/// The parts of an online monster's frame
/// ([`LevelScreen::with_monster_motions`]); the generator is the one the
/// stalkers' motions draw from.
pub struct MonsterMotionParts<'a> {
    pub model: &'a mut crate::core::motion_playback::AnimatedModel,
    pub notified: Vec<crate::core::motion_playback::Notified>,
    pub clock: crate::core::motion_playback::Clock,
    pub random: &'a mut crate::core::sound::random::SharedRandom,
}

/// The level shown.
pub struct LevelScreen {
    world: Arc<LevelWorld>,
    /// Shared with the sound system, whose level mesh it is
    /// (sound-occlusion.md section 3).
    collision: Arc<CollisionWorld>,
    /// The level's sound data until the app creates its sounds.
    sound_data: Option<LevelSoundData>,
    /// A fatal error met while the level ran, until the app takes it.
    fatal: Option<String>,
    /// The stalkers' bodies (docs/behavior/character-bodies.md).
    creature_bodies: CreatureBodies,
    /// What switched in the simulation since the scripts last took it
    /// ([`LevelScreen::take_script_changes`]).
    script_changes: Changes,
    /// The startup animations of the objects with a shell
    /// (physics-shells.md 7), played as each spawns.
    startup_animations: StartupAnimations,
    /// The objects destroyed whose shells are deleted after the scripts'
    /// destroying of them (script API L 6), at the latest before the next
    /// update's physics ([`LevelScreen::delete_destroyed_shells`]).
    destroyed_shells: Vec<u16>,
    /// The object the player's use action targeted since last taken
    /// ([`LevelScreen::take_used`]).
    used: Option<u16>,
    /// The movement state's climbing flag as last seen (active-slot.md 6).
    climbing: bool,
    /// The items quick use used since last taken
    /// ([`LevelScreen::take_quick_used`]).
    quick_used: Vec<InventoryItem>,
    /// The boxes the player's weapons' returned rounds make, section and
    /// rounds, not yet made ([`LevelScreen::make_returned_boxes`]).
    boxes_made: Vec<(String, u16)>,
    /// The weapons' motion lists by weapon section, as loaded
    /// ([`LevelScreen::load_weapon_motions`]).
    weapon_motions: HashMap<String, Arc<WeaponMotions>>,
    /// The first-person models (hud-first-person-model.md).
    first_person: FirstPersonModels,
    /// `hud_weapon` (hud-first-person-model.md 5.1: HUD flag 0x04).
    hud_weapon: bool,
    /// The weapons' firing keys by weapon section, as loaded (`None` for
    /// a class that does not fire, weapon-firing.md 1).
    weapon_fire: HashMap<String, Option<Arc<FireConfig>>>,
    /// The knives' keys by weapon section (knife.md 1), read when loaded.
    weapon_knife: HashMap<String, Arc<KnifeConfig>>,
    /// The weapons' zoom keys and the player's zoom state
    /// (weapon-zoom.md).
    zoom: LevelZoom,
    /// The weapons' recoil keys and the player's shot seed
    /// (weapon-recoil.md).
    recoil: LevelRecoil,
    /// The player's camera manager's camera effects
    /// (script-api-effects-and-weather.md 6.2).
    camera_effects: CameraEffects<PlayerCameraEffect>,
    /// The weapons' effect keys by weapon section, as loaded, with their
    /// first-person model's fire bone, its index and bind matrix
    /// (shot-effects.md 2, 3.2).
    weapon_effects: HashMap<String, (Arc<EffectKeys>, FireBone)>,
    /// The shot dispersion's keys and the player's state for it
    /// (weapon-dispersion.md).
    dispersion: LevelDispersion,
    /// The bullets in flight (bullet-flight.md).
    bullets: LevelBullets,
    /// `f_time_delta` (script API B 3.3), seconds: the weapons' frame time
    /// (weapon-firing.md, conventions).
    frame_time: f32,
    /// The throwables' keys and motions by section, as loaded
    /// (throwing-hands.md 1).
    throw_configs: HashMap<String, Arc<ThrowConfig>>,
    /// The player's thrown grenades and bolts (physics-throwing.md).
    thrown: thrown::ThrownObjects,
    /// `time_delta` (script API B 3.3), milliseconds: the throwables'
    /// (throwing-hands.md 4).
    time_delta: u32,
    /// Log lines the level wrote since the last call, for the console.
    log: Vec<String>,
    /// The crosshair record from this frame's pick (use-action.md 2.1,
    /// 2.2).
    crosshair: CrosshairRecord,
    /// This frame's pick (use-action.md 2.1) and the ray it was made
    /// along, for the HUD's crosshair (hud-crosshair.md 4, 6); none before
    /// the first.
    crosshair_pick: Option<crosshair::PickRay>,
    /// `[inventory] take_dist` (use-action.md 2.2).
    take_dist: f32,
    /// The usable parts' hint texts (hud-pickup-hint.md 1.4), by object
    /// id: the scripts' (script API P 8) and the inventory boxes'.
    tip_texts: BTreeMap<u16, String>,
    /// What the player's hint reads from the configuration
    /// (hud-pickup-hint.md 1.3).
    hint_config: HintConfig,
    /// The player's hint (hud-pickup-hint.md 1), chosen after the
    /// crosshair record.
    player_hint: Option<PlayerHint>,
    /// The periodic automatic save's schedule (autosave-timing.md 2.2),
    /// created as the level was entered ([`read_autosave`]), given to it
    /// as its loading ends and destroyed with it; `None` until then.
    autosave: Option<Schedule>,
    /// What the dialogs and trade asked of the talk and the trader since
    /// last taken ([`LevelScreen::take_dialog_events`]).
    dialog_events: Vec<DialogEvent>,
    /// The player's footsteps (S11); `None` only in the unit tests' empty
    /// level.
    footsteps: Option<PlayerFootsteps>,
    /// The player's sky visibility (object-projected-light.md 5.2,
    /// sound-weather-ambient.md 4.3), for the sounds of the weather; the
    /// player's model's header sphere (ogf.md section 2), centre and radius
    /// in model space, its rays start from; the level's frame count and
    /// the latest frame's time (s), for its once-per-frame steps.
    sky_visibility: SkyVisibility,
    player_sphere: ([f32; 3], f32),
    /// The player's model's header box (object-projected-light.md 3.2).
    player_box: (Vec3, Vec3),
    /// The player's model, not drawn, for its game object in the scripts
    /// ([`objects::undrawn_model`]); `None` only in the unit tests' empty
    /// level.
    player_model: Option<Rc<(LoadedModel, Names)>>,
    frames: u64,
    frame_s: f32,
    player: Player,
    /// The player character's state (docs/behavior/player-state.md); `None`
    /// only in the unit tests' empty level.
    character: Option<CharacterState>,
    /// The spawn binding of the spawn file the game started from (sav.md
    /// 6), a save's chunk 1; `None` only in the unit tests' empty level.
    spawn_binding: Option<volya_engine_formats::sav::SpawnBinding>,
    controls: Controls,
    /// The near plane of the current view (view-projection.md 3.1).
    near: f32,
    /// How far a WebXR head inside level geometry fades the view to black,
    /// 0 … 1 (`docs/architecture/vr.md` §Camera, movement and comfort);
    /// 0 in flat play.
    head_fade: f32,
    /// The player's screen effects the scripts last combined; the identity
    /// until they do (frame-presentation.md 2.2 step 3).
    screen_effects: EffectValues,
    /// The environment's weathers (script-api-effects-and-weather.md 7):
    /// the current list, the pair A, B and a playing weather effect.
    weathers: Weathers,
    /// The game clock (sav.md sections 5, 12).
    clock: GameClock,
    modifiers: Vec<EnvModifier>,
    environment: Environment,
    /// When the level was shown first (engine clock, ms), later by the
    /// time paused since.
    shown: u64,
    /// The previous update (engine clock, ms).
    last: u64,
    back: bool,
    /// The sun's fade (sky.md 7.3).
    sun_fade: SunFade,
    /// The offline simulation (offline-simulation.md), shared with the
    /// scripts' `alife()` (script API K); none only in the unit tests'
    /// empty level.
    simulation: SharedSimulation,
    /// The holders' information portions (info-portions.md), shared with
    /// the scripts' story; `None` only in the unit tests' empty level.
    info_portions: Option<SharedInfoPortions>,
    /// The player's news (game-news.md), shared with the scripts' story.
    news: SharedNews,
    /// The characters' skeleton forms, shared with the scripts' level
    /// queries ([`LevelScreen::update_object_forms`]).
    object_forms: crosshair::SharedForms,
    /// The news items added since the last call of
    /// [`LevelScreen::take_news_lines`], for the HUD's news lines
    /// (game-news.md 2.2 step 3).
    news_lines: Vec<crate::core::news::NewsItem>,
    /// The story told the PDA its contents changed since the last call of
    /// [`LevelScreen::take_pda_changed`] (script API P 4.1 step 6, 5.2
    /// step 6).
    pda_changed: bool,
    /// The `article_type` of each article the player character received
    /// since the last call of [`LevelScreen::take_articles_received`], for
    /// the PDA (pda-diary.md 6.1).
    articles_received: Vec<Option<String>>,
    /// The sequences the scripts started since the last call of
    /// [`LevelScreen::take_sequences`] (script API P 11.1), by name.
    sequences: Vec<Vec<u8>>,
    /// Where each of the objects' instances is drawn; `None` while it is
    /// not online. Shared with the scenes, replaced when it changes.
    placements: Arc<Vec<Option<Mat4>>>,
    /// Where the scripts' engine objects of the online stalkers and
    /// monsters are, as last given ([`Self::place_characters`]).
    character_placements: HashMap<u16, Mat4>,
    /// The level's network step's bandwidth test (weapon-state.md 3.3).
    network: crate::core::simulation::network::BandwidthTest,
    /// The motions the instances play (motion-playback.md).
    motions: crate::level_motions::LevelMotions,
    /// The traders' motion channels (scripted-motion-channels.md).
    motion_channels: crate::level_motion_channels::LevelMotionChannels,
    stalker_motions: crate::level_stalker_motions::LevelStalkerMotions,
    monster_motions: crate::level_monster_motions::LevelMonsterMotions,
    /// Instance of each object id with a loaded visual, but the items
    /// shown on their holders and the items held (until dropped,
    /// [`Self::item_left`]).
    instances: HashMap<u16, usize>,
    /// Instance of each item with a loaded visual, held or not
    /// (item-physics.md 4).
    item_instances: HashMap<u16, usize>,
    /// The stalkers' items shown on them (character-items.md 8).
    attached_items: AttachedItems,
    /// The weapons the characters hold (weapon-attachment.md).
    held_weapons: crate::held_weapons::HeldWeapons,
    /// The level's particle objects: the effects of `level.ps_static`
    /// (level-placed-effects.md), the zones' idle effects
    /// (zone-idle-effects.md) and the weather's ambient effect
    /// (weather-ambient-effects.md).
    effects: Option<PlacedEffects>,
    /// The zone objects (zone-idle-effects.md).
    zones: Zones,
    /// The zone sections read, by name.
    zone_sections: HashMap<String, ZoneSection>,
    /// The artefact objects (artefact-idle-effects.md) and the artefact
    /// sections read, by name.
    artefacts: Artefacts,
    artefact_sections: HashMap<String, ArtefactSection>,
    /// The weather's ambient effect object, while it exists (P11 3).
    weather_effect: Option<usize>,
    /// The size of the frames drawn: the video mode before each update
    /// ([`LevelScreen::set_view_size`]) and each frame's own size. The
    /// camera pass's view and size thresholds and the effects' view test
    /// take it.
    view_size: std::cell::Cell<(u32, u32)>,
    /// The binoculars whose frame set found a new creature since last
    /// taken (hud-binocular-frames.md 4.2: the found sound).
    frames_found: Vec<u16>,
    /// Active WebXR stereo head pose and per-eye asymmetric inputs
    /// (`docs/architecture/vr.md` §Stereo rendering); `None` in flat 2D.
    stereo_view: std::cell::Cell<
        Option<(
            crate::render::xr::Pose,
            [crate::render::xr::StereoEyeInput; 2],
        )>,
    >,
    /// Stationary head-tracking anchor (`local` reference space) and snap-turn
    /// yaw (`docs/architecture/vr.md` §Camera, movement and comfort); `None`
    /// until the first XR frame (or after a re-anchor).
    xr_stage: std::cell::Cell<Option<XrStage>>,
    /// Player-configured standing VR eye height in metres (`[1.38, 2.00]`);
    /// `None` uses Marked One's `Player::base_eye()` (`1.53 m` standing).
    xr_eye_height: Option<f32>,
    /// Stereo XR world oversample factor (`[1.0, 2.0]`, default `1.0`) for
    /// the offscreen eye target while `StereoViews::target_size` stays at the
    /// `1.0×` base eye viewport (`docs/architecture/vr.md`).
    xr_oversample: f32,
    /// `r__supersample` in force: the frame's target size, and with it the
    /// size thresholds (static-shading.md 10.2, frame-presentation.md 1.1).
    supersample: u32,
    /// `rs_vis_distance`, read every frame (view-projection.md 2.1).
    vis_distance: f32,
    /// `r__geometry_lod`, `r1_ssa_lod_a`, `r1_ssa_lod_b`, read every frame
    /// (object-detail-level.md 1).
    geometry_lod: [f32; 3],
    /// Which effect objects are drawn, by origin (tests compare frames
    /// without them): placed, zones', weather's, artefacts', impacts',
    /// weapons'.
    effects_drawn: [bool; 6],
    /// The level's dynamic light records (docs/behavior/dynamic-lights.md):
    /// chunk 6's, the sun's and every source's; its glows and lamps.
    lights: LevelLights,
    /// The global clock (sound-weather-ambient.md 3.1), ms, as the app
    /// last gave it.
    global_ms: u64,
    /// The player's torches (docs/behavior/torch.md).
    torches: PlayerTorches,
    /// The detail objects (docs/behavior/detail-objects.md), run by the
    /// frames drawn.
    details: Option<std::cell::RefCell<LevelDetailObjects>>,
    /// The level's one shared generator: the particles', the detail
    /// objects' and the occlusion's values (occlusion-tests.md 5).
    random: Shared,
    /// The camera pass (visibility-scope.md).
    visibility: std::cell::RefCell<LevelVisibility>,
    /// What the latest camera pass keeps of the draws.
    seen: Arc<Seen>,
    /// The projected light texture's slots
    /// (docs/behavior/object-projected-light.md).
    projected: crate::projected_light::ProjectedLight,
    /// The dynamic items of a frame's pass and the light records it
    /// listed, kept between frames ([`LevelScreen::dynamic_items`]).
    dynamic: Vec<(f32, u32, DynamicItem)>,
    listed_lights: Vec<LightId>,
    /// The pass's other working lists, kept between frames.
    pass_lists: PassLists,
    /// The scene's lists, kept between frames ([`LevelScreen::scene`]).
    scene_lists: std::cell::RefCell<SceneLists>,
    /// `r__detail_density` and the wind strength *W* as the app last gave
    /// them.
    detail_density: f32,
    wind: f32,
    /// The engine's frame number: one per update, paused or not.
    frame: u64,
    /// The player's detectors (docs/behavior/sound-detector.md).
    detectors: PlayerDetectors,
    /// The player's PDAs (docs/behavior/sound-notifications.md 3).
    pdas: crate::player_pdas::PlayerPdas,
    /// The length of each hit type's sound list (sound-player-body.md 2).
    hit_sound_lists: [usize; TYPE_COUNT],
    /// The body sounds' events since the sound side last took them
    /// (sound-player-body.md 3, 6).
    body_events: Vec<BodyEvent>,
    /// The events on the level's objects for the scripts since the last
    /// [`LevelScreen::take_object_events`] (script API O 4), by receiver.
    object_events: Vec<(u16, ObjectEvent)>,
    /// The hit events handed to creatures other than the player
    /// (creature-hits.md 3), for the scripts' part of the frame
    /// ([`crate::creature_hits::creature_hits_frame`]).
    creature_hits: Vec<crate::core::creature_hits::HitEvent>,
    /// The die events (creature-hits.md 6.1) the scripts' `kill` sent: the
    /// creature and the killer id.
    die_events: Vec<(u16, u16)>,
    /// The player's item ids at the last [`LevelScreen::take_object_events`];
    /// `None` before the first.
    script_items: Option<Vec<u16>>,
    /// The player's inventory and money as the scripts were last given them
    /// (script API S, `scripts::sync_player`); `None` before.
    pub script_player: Option<(Inventory, u32)>,
    /// The difficulty the character's immunities were last read for
    /// (player-hits.md 3).
    difficulty: Option<String>,
    /// The doors under the door scheme and the player's hint
    /// ([`LevelDoors`]).
    doors: LevelDoors,
    /// The physics world (physics-world.md), made under
    /// `st_client_spawning`, shared with script API Y's members
    /// ([`crate::level_physics::ScriptWorld`]).
    physics: Rc<RefCell<LevelPhysics>>,
    /// The characters' talks (docs/behavior/talk.md).
    talk: LevelTalk,
    /// The smart terrain whose stalkers' binders run
    /// ([`crate::scripts::bound_terrain`], TODO(#1077)).
    bound_terrain: Option<u16>,
}

/// What the interface of the item in the active slot draws of the zoom
/// ([`LevelScreen::zoom_hud`]): the binoculars' corner pictures in order,
/// then the zoom picture's texture (a path under `textures\`).
#[derive(Clone, Debug, PartialEq)]
pub struct ZoomHud {
    pub corners: Vec<Corner>,
    pub picture: Option<String>,
}

/// The binoculars' found sounds ([`LevelScreen::take_found_sounds`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FoundSounds {
    /// Each frame set's binoculars and found sound name.
    pub sets: Vec<(u16, String)>,
    /// The binoculars whose set found a new creature.
    pub found: Vec<u16>,
}

/// What the engine interface reports.
#[derive(Clone, Debug, Serialize)]
pub struct LevelState {
    pub name: String,
    pub draws: usize,
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// The view's vertical field of view, degrees (view-projection.md 3.1).
    pub fov: f32,
    pub far_plane: f32,
    pub near_plane: f32,
    /// The game time, game milliseconds (sav.md section 12).
    pub game_time: u64,
    /// Its time of day, seconds.
    pub time_of_day: f32,
    /// The hourly blend weight t (static-shading.md 9.2).
    pub weather_t: f32,
    /// The bracketing hourly sections A and B.
    pub weather_sections: [String; 2],
    pub player: PlayerReport,
    /// The player character's state (player-state.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<CharacterReport>,
    pub objects: ObjectsReport,
    /// The lights, glows and lamps (docs/behavior/dynamic-lights.md, glows.md,
    /// hanging-lamps.md).
    pub lights: crate::level_lights::LightsReport,
    /// The player's attached torch (torch.md).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub torch: Option<TorchReport>,
    /// The player's detectors (sound-detector.md).
    pub detectors: Vec<DetectorReport>,
    /// The doors under the door scheme ([`LevelDoors`]).
    pub doors: Vec<DoorReport>,
    /// The physics world (physics-world.md).
    pub physics: PhysicsReport,
    /// The talks (docs/behavior/talk.md).
    pub talk: TalkReport,
    /// The information portions the player character holds, in list order
    /// (info-portions.md 2).
    pub portions: Vec<String>,
    /// The hud section of the first-person model drawn
    /// (hud-first-person-model.md 5), if any.
    pub first_person_model: Option<String>,
}

/// The level's placed effects as the engine interface reports them.
#[derive(Clone, Debug, Default, Serialize)]
pub struct EffectsReport {
    /// The world clock they run on, ms.
    pub clock: u32,
    pub particles: usize,
    pub records: Vec<PlacedReport>,
}

/// One record's instance.
#[derive(Clone, Debug, Serialize)]
pub struct PlacedReport {
    pub name: String,
    pub group: bool,
    pub playing: bool,
    /// The latest scheduled period, ms.
    pub period: u32,
    pub updates: u64,
    /// Bounding sphere: centre and radius.
    pub sphere: [f32; 4],
    pub effects: Vec<EffectReport>,
}

/// One effect instance (a record's, a group member's or a child).
#[derive(Clone, Debug, Serialize)]
pub struct EffectReport {
    pub name: String,
    pub playing: bool,
    pub stopping: bool,
    pub position: [f32; 3],
    pub count: usize,
    /// The first particles: what drawing reads.
    pub particles: Vec<ParticleReport>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ParticleReport {
    pub position: [f32; 3],
    pub size: [f32; 3],
    pub rotation: [f32; 3],
    /// A · 2²⁴ + R · 2¹⁶ + G · 2⁸ + B.
    pub colour: u32,
    pub age: f32,
    pub frame: u16,
}

/// Particles reported per effect at most.
const REPORTED_PARTICLES: usize = 16;

/// The zones and the weather's ambient effect as the engine interface
/// reports them.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ZonesReport {
    pub zones: Vec<ZoneReport>,
    /// The weather's ambient effect object, while it exists.
    pub weather: Option<WeatherEffectReport>,
}

/// One zone object (zone-idle-effects.md).
#[derive(Clone, Debug, Serialize)]
pub struct ZoneReport {
    pub id: u16,
    pub name: String,
    pub section: String,
    /// `idle`, `disabled`, …
    pub state: String,
    pub fast: bool,
    pub position: Vec3,
    /// The idle effect's name.
    pub effect: Option<String>,
    pub playing: bool,
    pub particles: usize,
    /// The idle sound's name.
    pub sound: Option<String>,
    pub sound_on: bool,
    /// The idle light is active.
    pub light: bool,
}

/// The weather's ambient effect object (weather-ambient-effects.md 3).
#[derive(Clone, Debug, Serialize)]
pub struct WeatherEffectReport {
    pub name: String,
    pub playing: bool,
    pub stopping: bool,
    pub sphere: [f32; 4],
    pub particles: usize,
}

/// The level's side of the ambient rule's effect object
/// (weather-ambient-effects.md 3): made among the level's particle objects,
/// placed once at the rule's position in world axes.
pub struct WeatherParticles<'a> {
    effects: &'a mut Option<PlacedEffects>,
    object: &'a mut Option<usize>,
}

impl AmbientParticles for WeatherParticles<'_> {
    fn start(&mut self, particles: &str, position: Vec3) -> Result<(), Fatal> {
        let Some(effects) = self.effects.as_mut() else {
            return Ok(());
        };
        let i = effects.add(particles, Origin::Weather).map_err(Fatal)?;
        // P11 3.2: rows 0 – 2 the identity, row 3 the position.
        let mut m = crate::core::particles::IDENTITY;
        m[3] = [position[0], position[1], position[2], 1.0];
        effects.start(i, &m, [0.0; 3]);
        *self.object = Some(i);
        Ok(())
    }

    fn stop(&mut self) {
        if let (Some(effects), Some(i)) = (self.effects.as_mut(), *self.object) {
            effects.stop_deferred(i);
        }
    }

    fn is_playing(&self) -> bool {
        match (self.effects.as_ref(), *self.object) {
            (Some(effects), Some(i)) => effects.get(i).is_some_and(|p| p.instance.is_playing()),
            _ => false,
        }
    }

    fn remove(&mut self) {
        if let (Some(effects), Some(i)) = (self.effects.as_mut(), self.object.take()) {
            effects.remove(i);
        }
    }
}

/// The report of `effects`' placed records (level-placed-effects.md).
pub fn effects_report(effects: Option<&PlacedEffects>) -> EffectsReport {
    let Some(effects) = effects else {
        return EffectsReport::default();
    };
    let library = effects.library();
    let records = effects
        .effects()
        .filter(|p| p.origin == Origin::Placed)
        .map(|p| {
            let s = p.instance.sphere();
            PlacedReport {
                name: p.name.clone(),
                group: matches!(
                    p.instance,
                    crate::core::particles::placed::Instance::Group(_)
                ),
                playing: p.instance.is_playing(),
                period: p.period(),
                updates: p.updates(),
                sphere: [s.centre[0], s.centre[1], s.centre[2], s.radius],
                effects: p
                    .instance
                    .effects()
                    .map(|e| EffectReport {
                        name: library.effect_at(e.record()).name.to_owned(),
                        playing: e.is_playing(),
                        stopping: e.is_stopping(),
                        position: e.position(),
                        count: e.particles().len(),
                        particles: (e.particles().iter().take(REPORTED_PARTICLES))
                            .map(|q| ParticleReport {
                                position: q.position,
                                size: q.size,
                                rotation: q.rotation,
                                colour: q.colour,
                                age: q.age,
                                frame: q.frame,
                            })
                            .collect(),
                    })
                    .collect(),
            }
        })
        .collect();
    EffectsReport {
        clock: effects.clock(),
        particles: (effects.effects())
            .filter(|p| p.origin == Origin::Placed)
            .flat_map(|p| p.instance.effects())
            .map(|e| e.particles().len())
            .sum(),
        records,
    }
}

/// The player character's state as the engine interface reports it
/// (player-state.md sections 2–4).
#[derive(Clone, Debug, Serialize)]
pub struct CharacterReport {
    pub health: f32,
    pub max_health: f32,
    pub power: f32,
    pub max_power: f32,
    pub satiety: f32,
    pub radiation: f32,
    pub psy_health: f32,
    pub morale: f32,
    pub alcohol: f32,
    pub limping: bool,
    pub cant_walk: bool,
    pub cant_sprint: bool,
    /// Each wound's size, in list order, and the total bleeding
    /// (player-hits.md 5.1, 5.2).
    pub wounds: Vec<f32>,
    pub total_bleeding: f32,
    /// Its money and identity (2.2): its simulation object's Trader-like
    /// block, `None` without one.
    pub identity: Option<IdentityReport>,
    /// The carried weight (3.4).
    pub weight: f32,
    /// `None` for no active slot.
    pub active_slot: Option<u8>,
    /// In the order the player lists them.
    pub items: Vec<ItemReport>,
}

/// Without a simulation (unit tests), an id above every one inventory
/// `inv` holds, its throwables' held objects too, and above `others`.
fn free_id(
    inv: &character::inventory::Inventory,
    others: impl Iterator<Item = u16>,
) -> io::Result<u16> {
    let held = (inv.items.iter())
        .flat_map(|i| [Some(i.id), i.throwable.as_ref().and_then(|t| t.held)])
        .flatten()
        .chain(others)
        .max()
        .unwrap_or(0);
    held.checked_add(1)
        .filter(|&id| id != character::inventory::NO_ID)
        .ok_or_else(|| invalid("no id left"))
}

/// What the touch slot, quick-use and weapon buttons show
/// ([`LevelScreen::slot_buttons`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotButtons {
    /// Slot keys 1 … 6: `None` hidden, else whether lit (the active slot).
    pub slots: [Option<bool>; 6],
    pub medkit: bool,
    pub bandage: bool,
    /// The item in the hands is a weapon that fires or the knife
    /// (`wpn_fire`).
    pub fire: bool,
    /// That weapon has fire modes (`wpn_firemode_next`).
    pub fire_mode: bool,
    /// That weapon has a magazine (`wpn_reload`).
    pub reload: bool,
    /// That weapon lists more than one ammunition type (`wpn_next`).
    pub ammo_type: bool,
    /// A grenade or the bolt is in the hands (`wpn_zoom`).
    pub throw: bool,
    /// The weapon in the hands zooms (`wpn_zoom`, weapon-zoom.md 2).
    pub aim: bool,
    /// The knife is in the hands: its second attack (`wpn_zoom`,
    /// knife.md 2).
    pub second_attack: bool,
    /// That weapon is zoomed and its zoom steps change its factor
    /// (`wpn_zoom_inc`, `wpn_zoom_dec`: the binoculars', weapon-zoom.md
    /// 3.2).
    pub zoom_steps: bool,
    /// A grenade is in the hands and the backpack holds one of another
    /// section (`wpn_next`).
    pub grenade_type: bool,
}

/// The player's money and identity as the engine interface reports them.
#[derive(Clone, Debug, Serialize)]
pub struct IdentityReport {
    pub money: u32,
    pub specific_character: String,
    pub character_profile: String,
    pub community: i32,
    pub rank: i32,
    pub reputation: i32,
    pub character_name: String,
}

/// One inventory item as the engine interface reports it.
#[derive(Clone, Debug, Serialize)]
pub struct ItemReport {
    pub id: u16,
    pub section: String,
    pub class_id: String,
    /// `slot`, `belt`, `backpack` or `none`.
    pub place: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<u8>,
    pub condition: f32,
}

impl CharacterReport {
    /// State `s` with the player's Trader-like block `p` (its simulation
    /// object's).
    fn of(s: &CharacterState, p: Option<&record::TraderLike>) -> Self {
        let c = &s.conditions;
        Self {
            health: c.health,
            max_health: c.max_health,
            power: c.power,
            max_power: c.max_power,
            satiety: c.satiety,
            radiation: c.radiation,
            psy_health: c.psy_health,
            morale: c.morale,
            alcohol: c.alcohol,
            limping: c.limping,
            cant_walk: c.cant_walk,
            cant_sprint: c.cant_sprint,
            wounds: c.wounds.0.iter().map(|w| w.size()).collect(),
            total_bleeding: c.total_bleeding(),
            identity: p.map(|p| IdentityReport {
                money: p.money,
                specific_character: p.specific_character.to_string(),
                character_profile: p.character_profile.to_string(),
                community: p.community,
                rank: p.rank,
                reputation: p.reputation,
                character_name: p.character_name.to_string(),
            }),
            weight: s.inventory.weight(),
            active_slot: s.inventory.active_slot,
            items: s
                .inventory
                .items
                .iter()
                .map(|i| ItemReport {
                    id: i.id,
                    section: i.config.section.clone(),
                    class_id: i.config.class_id.as_str().to_owned(),
                    place: match i.place {
                        Place::None => "none",
                        Place::Slot(_) => "slot",
                        Place::Belt => "belt",
                        Place::Backpack => "backpack",
                    },
                    slot: match i.place {
                        Place::Slot(s) => Some(s),
                        _ => None,
                    },
                    condition: i.condition,
                })
                .collect(),
        }
    }
}

/// The player's movement as the engine interface reports it.
#[derive(Clone, Debug, Serialize)]
pub struct PlayerReport {
    /// Feet.
    pub position: Vec3,
    pub velocity: Vec3,
    pub airborne: bool,
    /// The collision box: 0 standing, 1 crouch, 2 low crouch.
    pub posture: usize,
    pub moving: bool,
    pub running: bool,
    pub crouch: bool,
    pub sprint: bool,
    pub jump: bool,
    pub falling: bool,
    pub landing: bool,
    /// On a ladder (docs/behavior/climbing.md 3.6).
    pub climbing: bool,
    /// The toggles the touch controls show.
    pub crouch_toggled: bool,
    pub sprint_requested: bool,
    /// The touch stick's sprint lock holds it forward.
    pub sprint_locked: bool,
    /// The player's hint (hud-pickup-hint.md 1.3) as the level holds it:
    /// rule 1's hint text before its lookup, else the built-in key.
    pub hint: Option<String>,
}

/// The level of a new game and where its actor starts: the actor's object
/// in the spawn file names a game-graph vertex, whose level the game
/// graph's level table names (level-loading.md section 2.2).
pub fn new_game_level(tree: &dyn Vfs, data: &GameData) -> io::Result<(String, spawn::ActorStart)> {
    read_new_game(tree, data).map(|n| (n.level, n.actor))
}

/// What creating a New Game reads: the level, the actor's start, the game
/// graph, and the spawn file, held in the file cache and read in place
/// (docs/architecture/memory.md, File-backed data) until the offline
/// simulation is made from it.
struct NewGame {
    level: String,
    actor: spawn::ActorStart,
    spawn_path: String,
    spawn: CachedFile,
    graph: GameGraph,
}

/// The spawn file at `path`, held whole in the file cache.
fn read_spawn(tree: &dyn Vfs, path: &str) -> io::Result<CachedFile> {
    file_cache::read(tree, path)
        .map_err(|e| io::Error::new(e.kind(), format!("Can't find spawn file: {path}")))
}

fn read_new_game(tree: &dyn Vfs, data: &GameData) -> io::Result<NewGame> {
    let spawn_path = data
        .aliases
        .path("$game_spawn$", &format!("{SPAWN_NAME}.spawn"))?;
    let spawn = read_spawn(tree, &spawn_path)?;
    let actor = spawn::actor_start_in(&mut io::Cursor::new(&*spawn))?;
    let graph = GameGraph::read(&mut tree.open(&data.aliases.path("$game_data$", "game.graph")?)?)?;
    let level = graph.vertex_level(actor.game_graph_vertex)?.name.clone();
    Ok(NewGame {
        level,
        actor,
        spawn_path,
        spawn,
        graph,
    })
}

/// The weather name of `level` (`[<level>] weathers` of `game.ltx`'s
/// includes), level-loading.md section 2.6. The weather script is replaced
/// by its result.
pub(crate) fn start_weather(tree: &dyn Vfs, data: &GameData, level: &str) -> io::Result<String> {
    let game = config::load(tree, &data.aliases.path("$game_config$", "game.ltx")?)?;
    Ok(game
        .get(level, "weathers")
        .flatten()
        // TODO(#330): level-loading.md 2.6 has the weather script read the
        // key, but not whether it checks for it first; `default` without
        // it is our choice.
        .unwrap_or("default")
        .to_owned())
}

/// The player's record in `spawn_file`: object `index`, whose class must be
/// the player's (sav.md 10.1: index 63; offline-simulation.md 9.1: the only `O_ACTOR`
/// record).
pub fn player_record(spawn_file: &[u8], index: u32, system: &Config) -> io::Result<ObjectRecord> {
    player_record_in(&mut io::Cursor::new(spawn_file), index, system)
}

/// As [`player_record`], reading the spawn file from `spawn_file`.
fn player_record_in(
    spawn_file: &mut (impl io::Read + io::Seek),
    index: u32,
    system: &Config,
) -> io::Result<ObjectRecord> {
    let mut found = None;
    spawn::for_each_record_in(spawn_file, |r| {
        if r.index != index {
            return Ok(std::ops::ControlFlow::Continue(()));
        }
        let section = record::section(r.spawn)?;
        let class = system
            .get(&section, "class")
            .flatten()
            .map(str::trim)
            .ok_or_else(|| invalid(format!("section [{section}] has no class")))?;
        found = Some(ObjectRecord::parse(r.spawn, r.update, class, true)?);
        Ok(std::ops::ControlFlow::Break(()))
    })?;
    let found = found.ok_or_else(|| invalid(format!("spawn file: no object {index}")))?;
    if found.kind() != record::Kind::Player {
        return Err(invalid(format!(
            "{}: {} is not the player's class",
            found.header.name,
            found.class_id.as_str()
        )));
    }
    Ok(found)
}

/// The player character at a New Game (player-state.md sections 2, 3)
/// from its record `player`, whose specific character (its own, else its
/// profile's) supplies it. Its items take ids from `first_id` on
/// (offline-simulation.md 8.1).
pub fn new_game_character(
    tree: &dyn Vfs,
    data: &GameData,
    player: &ObjectRecord,
    first_id: u16,
) -> io::Result<CharacterState> {
    let record::Object::Player(p) = &player.object else {
        return Err(invalid(format!("{}: not the player", player.header.name)));
    };
    let mut characters = Characters::new(tree, data);
    let specific = characters
        .for_trader(&p.trader)?
        .cloned()
        .unwrap_or_else(|| SpecificCharacter {
            // Our choice: a profile without a description supplies nothing
            // and fills nothing.
            id: p.trader.specific_character.to_string(),
            rank: character::NOT_SET,
            reputation: character::NOT_SET,
            ..SpecificCharacter::default()
        });
    CharacterState::new_game(&character::NewGame {
        record: player,
        system: &data.system,
        character: &specific,
        // new-game-supplies.md 2: the player's own generator, seeded as
        // every other object's (our choice).
        seed: crate::core::simulation::supplies::seed(character::PLAYER_ID),
        first_id,
    })
}

/// The New Game's player: its spawn file record, its simulation object's
/// Trader-like block (its money and identity chosen, character-identity.md
/// 7) and its character, as a New Game makes them (tests and debugging).
pub fn new_game_player(
    tree: &dyn Vfs,
    data: &GameData,
) -> io::Result<(ObjectRecord, record::TraderLike, CharacterState)> {
    let new = read_new_game(tree, data)?;
    let player = player_record(&new.spawn, new.actor.index, &data.system)?;
    let (sim, character) = new_game_running(tree, data, &Shared::default())?;
    let trader = match sim.object(character.owner.id).map(|o| &o.record.object) {
        Some(record::Object::Player(p)) => p.trader.clone(),
        _ => return Err(invalid("no player object")),
    };
    Ok((player, trader, character))
}

/// The New Game's offline simulation and player character after the
/// first switch pass, the player online with its bolt, made as a New Game
/// makes them, drawing from `random` (tests and debugging).
pub fn new_game_running(
    tree: &dyn Vfs,
    data: &GameData,
    random: &Shared,
) -> io::Result<(Simulation, CharacterState)> {
    let new = read_new_game(tree, data)?;
    let dir = data.aliases.path("$game_levels$", &new.level)?;
    let clock = GameClock::new_game(&*alife(tree, data)?)?;
    let (mut sim, mut character) = new_game_simulation(tree, data, &new.spawn, new.graph, random)?;
    first_switch_pass(tree, data, &mut sim, &mut character, &dir, &clock)?;
    Ok((sim, character))
}

/// The New Game's offline simulation before its first switch pass, made
/// as a New Game makes it, drawing from `random` (tests and debugging).
pub fn new_game_offline_simulation(
    tree: &dyn Vfs,
    data: &GameData,
    random: &Shared,
) -> io::Result<Simulation> {
    let new = read_new_game(tree, data)?;
    new_game_simulation(tree, data, &new.spawn, new.graph, random).map(|(sim, _)| sim)
}

/// `config\alife.ltx`, or the system configuration where it holds
/// `[alife]` already.
fn alife<'a>(tree: &dyn Vfs, data: &'a GameData) -> io::Result<Cow<'a, Config>> {
    match data.system.section("alife") {
        Some(_) => Ok(Cow::Borrowed(&data.system)),
        None => Ok(Cow::Owned(config::load(
            tree,
            &data.aliases.path("$game_config$", "alife.ltx")?,
        )?)),
    }
}

/// The periodic automatic save's schedule of a level entered at engine
/// clock `now`, the world clock the level's scheduler then runs on
/// (autosave-timing.md 2.2): created with the client level, before any of
/// its loading, so the loading time counts towards the first interval; its
/// settings read from `[alife]` (`config\alife.ltx`, [`Schedule::read`]).
pub fn read_autosave(tree: &dyn Vfs, data: &GameData, now: u64) -> io::Result<Schedule> {
    Schedule::read(&*alife(tree, data)?, now as u32)
}

/// A New Game's offline simulation (offline-simulation.md) and player
/// character: every record of `spawn_file` created and registered (8.1),
/// read in place, the player character
/// supplying the player (player-state.md sections 2, 3), the stalkers'
/// and traders' identities chosen with draws from `random`
/// (character-identity.md 4.2). The current level's navigation data and
/// the first switch pass come later ([`first_switch_pass`]).
fn new_game_simulation(
    tree: &dyn Vfs,
    data: &GameData,
    spawn_file: &[u8],
    graph: GameGraph,
    random: &Shared,
) -> io::Result<(Simulation, CharacterState)> {
    let alife = alife(tree, data)?;
    let mut spawn_file = io::Cursor::new(spawn_file);
    let paths = PatrolPaths::read(&mut spawn_file)?;
    let mut sim = Simulation::new(
        Graph::new(graph),
        paths,
        AlifeConfig::read(&alife, &data.system)?,
    );
    let mut character = None;
    let mut descriptions = Characters::new(tree, data);
    let communities = characters::communities(tree, data)?;
    let mut identities = Identities {
        descriptions: &mut descriptions,
        system: &data.system,
        strings: &data.strings,
        communities: &communities,
        random,
    };
    sim.new_game_in(
        &mut spawn_file,
        &data.system,
        &mut |player, first_id| {
            let c = new_game_character(tree, data, player, first_id)?;
            let n = u16::try_from(c.item_count()).map_err(|_| invalid("too many items"))?;
            character = Some(c);
            Ok(n)
        },
        Some(&mut identities),
    )?;
    let character = earlier(character, "player character")?;
    Ok((sim, character))
}

/// What loading a save makes (sav.md 11.2): the level, the player's start
/// (its saved record's), the spawn file's path and the spawn binding a
/// save of this game writes (sav.md 6), the offline simulation, the player
/// character and the game clock.
pub struct LoadedGame {
    pub level: String,
    pub actor: spawn::ActorStart,
    pub spawn_path: String,
    pub spawn_binding: volya_engine_formats::sav::SpawnBinding,
    pub simulation: Simulation,
    pub character: CharacterState,
    pub clock: GameClock,
    /// Chunk 9 part 1, the holders' information portions
    /// (info-portions.md 2).
    pub info_portions: PerObject<Vec<InfoPortion>>,
    /// Chunk 9 part 5, the player's news (game-news.md 4).
    pub news: Vec<volya_engine_formats::sav::registries::News>,
}

/// Reads `.sav` file `file` (sav.md 11.2, "Reading the save", in its
/// order): chunk 0's version and chunk 5's time (the game clock); chunk 1
/// names the spawn file, `$game_spawn$` + name + `.spawn`, read as at a New
/// Game, whose identifier must be the saved one (section 6); chunk 2's
/// records ([`read_save`]) are registered in increasing id, then the
/// post-registration step ([`Simulation::load`]); chunk 9 is read and
/// checked, its part 6 replacing the in-use registry
/// (character-identity.md 4.3). The player character is made from the records
/// ([`CharacterState::loaded`]) and holds the player's items, as at a New
/// Game: they are not the simulation's, their ids kept from its pool. The
/// level is that of the player's game-graph vertex, the player at its
/// record's position (sav.md 7.2, 11.2) and looking as its update's yaw and
/// pitch give ([`character::loaded_angles`], sav.md 7.4.1).
pub fn read_loaded_game(tree: &dyn Vfs, data: &GameData, file: &[u8]) -> io::Result<LoadedGame> {
    let mut spawn = None;
    let save = Save::read_binding(file, |binding| {
        let path = data
            .aliases
            .path("$game_spawn$", &format!("{}.spawn", binding.spawn_name))?;
        let file = read_spawn(tree, &path)?;
        let identifier = spawn::identifier(&file)?;
        spawn = Some((path, file, identifier, binding.spawn_name.clone()));
        if binding.identifier != identifier {
            return Err(invalid(
                "Saved game doesn't correspond to the spawn : DELETE SAVED GAME!",
            ));
        }
        Ok(())
    })?;
    let (spawn_path, spawn, identifier, spawn_name) = earlier(spawn, "spawn file")?;
    let binding = spawn_binding(&spawn_name, &spawn)?;
    let saved = read_save(&save, identifier, &data.system)?;
    // TODO(#1405, #1199, #1065): chunk 9's other parts to their
    // systems, between the registration and the post-registration step
    // (11.2 steps 5 to 7); part 1 goes to the level's information portions
    // as it makes them, before the scripts' `on_register`.
    let graph = GameGraph::read(&mut tree.open(&data.aliases.path("$game_data$", "game.graph")?)?)?;
    let character = CharacterState::loaded(&saved.records, &data.system)?;
    let player = &saved.records[0];
    let h = &player.header;
    let block = player.object.object_block();
    // As stored angles a0 = pitch, a1 = −yaw (world-coordinates.md 2).
    let camera = character::loaded_angles(player)?;
    let actor = spawn::ActorStart {
        index: u32::from(h.spawn_id),
        name: h.name.to_string(),
        position: h.position,
        angles: [camera.pitch, -camera.yaw, 0.0],
        game_graph_vertex: block.game_graph_vertex,
        level_graph_node: block.level_graph_node,
    };
    let level = graph.vertex_level(actor.game_graph_vertex)?.name.clone();
    let alife = alife(tree, data)?;
    let paths = PatrolPaths::read(&mut io::Cursor::new(&*spawn))?;
    let mut simulation = Simulation::new(
        Graph::new(graph),
        paths,
        AlifeConfig::read(&alife, &data.system)?,
    );
    // 11.2 step 6: chunk 9 part 6 replaces the in-use registry
    // (character-identity.md 4.3). Before the records here: registering
    // them makes no choice (4.3) and the post-registration step changes no
    // identity (4.1), so neither reads or changes it.
    simulation.set_in_use(saved.in_use());
    let owner = character.owner.id;
    let (items, records): (Vec<_>, Vec<_>) = (saved.records.into_iter())
        .partition(|r| r.header.parent_id == owner && r.header.id != owner);
    simulation.load(records, &data.system)?;
    for item in &items {
        simulation.reserve_id(item.header.id);
    }
    Ok(LoadedGame {
        level,
        actor,
        spawn_path,
        spawn_binding: binding,
        simulation,
        character,
        clock: GameClock::new(saved.game_time),
        info_portions: saved.registries.info_portions,
        news: (saved.registries.news.into_iter())
            .find(|(holder, _)| *holder == owner)
            .map(|(_, list)| list)
            .unwrap_or_default(),
    })
}

/// The current level's navigation data read from its directory `dir`
/// (6.1; held in the file cache, docs/architecture/memory.md), and the
/// first switch pass at `clock`'s time (6.2, offline-simulation.md 6.5.3: all
/// objects evaluated once while the loading image shows), which brings the
/// player online: it then receives its bolt (player-state.md 3.2) with the
/// next id.
/// The objects of `level_objects` online at the start come online
/// (object-visual-and-transform.md 4.1, [`Simulation::come_online`]), each
/// with its model's sphere centre (the player's model's for the player),
/// their records and instances then placed as the simulation's records
/// stand. An object without a model is left as stored: its sphere centre
/// is unestablished (4.1 step 4; our choice).
/// The shot dispersion's keys and the player's state for it
/// (weapon-dispersion.md).
struct LevelDispersion {
    /// The weapons' keys by weapon section, as loaded.
    weapons: HashMap<String, Arc<DispersionConfig>>,
    /// The player's keys, once read (1.5).
    player: Option<PlayerDispersion>,
    /// The player's camera speed (1.7).
    camera_speed: CameraSpeed,
    /// The main thread's C runtime `rand` (original-determinism.md 4): 1
    /// as the thread first uses it.
    crt: Shared,
    /// `cl_dynamiccrosshair`, on by default (3).
    dynamic_crosshair: bool,
    /// The crosshair's value *x*, radians (3).
    crosshair: f32,
    /// The weapon in the hands' dispersion θ as last computed (1; the zoom
    /// inertia's *D*, weapon-zoom.md 7), 0 without one.
    theta: f32,
}

impl Default for LevelDispersion {
    fn default() -> Self {
        Self {
            weapons: HashMap::new(),
            player: None,
            camera_speed: CameraSpeed::default(),
            crt: Shared::new(1),
            dynamic_crosshair: true,
            crosshair: 0.0,
            theta: 0.0,
        }
    }
}

/// The weapons' zoom keys and the player's zoom state (weapon-zoom.md).
#[derive(Default)]
struct LevelZoom {
    /// The weapons' zoom keys by weapon section, as loaded.
    configs: HashMap<String, Arc<ZoomConfig>>,
    /// The player's aiming flag (5), as its latest update left it.
    aiming: bool,
    /// The zoom seed (2).
    seed: u32,
}

/// The zoom inertia's number in the player's camera manager
/// (weapon-zoom.md 7: kind 5).
const ZOOM_INERTIA: u32 = 5;

/// A camera effect of the player's camera manager
/// (script-api-effects-and-weather.md 6.2).
#[derive(Clone, Debug)]
enum PlayerCameraEffect {
    /// weapon-zoom.md 7, number [`ZOOM_INERTIA`].
    ZoomInertia(ZoomInertia),
    /// weapon-recoil.md 2, number [`recoil::SHOT_EFFECT`].
    Shot(ShotEffect),
}

impl PlayerCameraEffect {
    fn zoom_inertia(&mut self) -> Option<&mut ZoomInertia> {
        match self {
            Self::ZoomInertia(z) => Some(z),
            Self::Shot(_) => None,
        }
    }

    fn shot(&mut self) -> Option<&mut ShotEffect> {
        match self {
            Self::Shot(s) => Some(s),
            Self::ZoomInertia(_) => None,
        }
    }
}

/// The weapons' recoil keys and the player's shot seed
/// (weapon-recoil.md 1, 9).
#[derive(Default)]
struct LevelRecoil {
    /// The weapons' recoil keys by weapon section, as loaded.
    keys: HashMap<String, Arc<RecoilKeys>>,
    /// The player's shot seed (9).
    seed: u32,
}

fn come_online_at_start(
    shared: &mut AlifeSimulator,
    level_objects: &mut [objects::LevelObject],
    spawned: &mut objects::Spawned,
    player_centre: [f32; 3],
) -> io::Result<()> {
    let sim = earlier(shared.simulation.as_mut(), "simulation")?;
    for o in level_objects.iter_mut().filter(|o| o.online) {
        let k = spawned.instances.iter().position(|i| i.id == o.id);
        let centre = match k {
            Some(k) => {
                spawned.models[spawned.instances[k].model]
                    .header
                    .sphere_centre
            }
            None if o.record.kind() == record::Kind::Player => player_centre,
            None => continue,
        };
        sim.come_online(o.id, centre);
        let Some(now) = sim.object(o.id) else {
            continue;
        };
        o.record.header.position = now.record.header.position;
        *o.record.object.object_block_mut() = now.record.object.object_block().clone();
        if let Some(k) = k {
            let i = &mut spawned.instances[k];
            i.place(&o.record.header, &spawned.models[i.model]);
        }
    }
    Ok(())
}

/// The stalkers' items shown on them (character-items.md 8), once their
/// models are loaded: each of `carried` spawned with a model, and each
/// stalker of `level_objects` with a model and a list (8.1).
fn shown_items(
    system: &Config,
    level_objects: &[objects::LevelObject],
    carried: Vec<(objects::LevelObject, ItemSection)>,
    spawned: &objects::Spawned,
) -> AttachedItems {
    let instance: HashMap<u16, usize> = (spawned.instances.iter().enumerate())
        .map(|(k, i)| (i.id, k))
        .collect();
    let items = (carried.into_iter())
        .filter_map(|(o, attachment)| {
            let item = ShownItem {
                instance: *instance.get(&o.id)?,
                section: o.record.header.section.to_string(),
                attachment,
            };
            Some((o.id, item))
        })
        .collect();
    let holders = (level_objects.iter())
        .filter(|o| o.record.kind() == record::Kind::Stalker)
        .filter_map(|o| {
            let list = attached_items::holder_list(system, o.record.header.section.as_str());
            let holder = Holder {
                instance: *instance.get(&o.id)?,
                list,
            };
            (!holder.list.is_empty()).then_some((o.id, holder))
        })
        .collect();
    AttachedItems::new(items, holders)
}

fn first_switch_pass(
    tree: &dyn Vfs,
    data: &GameData,
    sim: &mut Simulation,
    character: &mut CharacterState,
    dir: &str,
    clock: &GameClock,
) -> io::Result<()> {
    let level = sim
        .current_level()
        .ok_or_else(|| invalid("spawn file: no actor"))?;
    sim.set_navigation(Navigation::read(tree, dir, &sim.graph.graph, level)?)?;
    sim.update(
        clock.time(),
        clock.game_time().normal_time_factor,
        hour(clock),
    )?;
    character.receive_bolt(&data.system, sim.take_id()?)?;
    Ok(())
}

/// The file of texture `name`: `$level$<name>.dds`, then
/// `$game_textures$<name>.dds` (the saved-games folder has no place on this
/// platform); neither is "Can't find texture" (static-shading.md 4.2).
/// Without a level (`dir` empty: the prefetching) only the latter.
fn locate_texture(tree: &dyn Vfs, data: &GameData, dir: &str, name: &str) -> io::Result<String> {
    let level = format!("{dir}\\{name}.dds");
    if !dir.is_empty() && tree.exists(&level) {
        return Ok(level);
    }
    let path = data
        .aliases
        .path("$game_textures$", &format!("{name}.dds"))?;
    if !tree.exists(&path) {
        return Err(invalid(format!("Can't find texture '{name}'")));
    }
    Ok(path)
}

/// The shaders of the effects the level's particle objects and the effects
/// or groups `names` can show (the
/// records' effects, their groups' member effects and the children their
/// member flags use; particle-drawing.md 5.1), by library index, with
/// their textures located by `locate` (a texture found nowhere fails the
/// load, as the level's do); and the effects not drawn, with why.
#[allow(clippy::type_complexity)]
fn particle_shaders(
    tree: &dyn Vfs,
    data: &GameData,
    definitions: &HashMap<String, shaders_xr::Definition>,
    effects: &PlacedEffects,
    names: &[&str],
    locate: &mut dyn FnMut(&str) -> io::Result<String>,
) -> io::Result<(Vec<Option<ParticleShader<String>>>, Vec<(String, String)>)> {
    use volya_engine_formats::particles::member_flags as m;
    let library = effects.library();
    let mut wanted = vec![false; library.effect_count()];
    let mut want = |name: &str| {
        if let Some(i) = library.effect(name) {
            wanted[i] = true;
        }
    };
    let objects = effects.effects().map(|p| p.name.as_str());
    for name in objects.chain(names.iter().copied()) {
        if library.effect(name).is_some() {
            want(name);
        } else if let Some(g) = library.group(name) {
            for member in library.group_at(g).members.iter() {
                want(member.effect);
                for (bit, child) in [
                    (m::PER_PARTICLE_CHILD, member.per_particle_child),
                    (m::BIRTH_CHILD, member.birth_child),
                    (m::DEATH_CHILD, member.death_child),
                ] {
                    if member.flags & bit != 0 {
                        want(child);
                    }
                }
            }
        }
    }
    let shader_dir = data.aliases.path("$game_shaders$", "r1")?;
    let scripted = |module: &str| {
        vfs::read(tree, &format!("{shader_dir}\\{module}.s"))
            .is_ok_and(|text| shading::defines_normal_or_special(&String::from_utf8_lossy(&text)))
    };
    let mut shaders = vec![None; library.effect_count()];
    let mut not_drawn = Vec::new();
    for (i, effect) in library.effects().enumerate() {
        let Some(sprite) = effect.sprite.filter(|_| wanted[i]) else {
            continue;
        };
        match particle_drawing::resolve(definitions, &scripted, sprite.shader, sprite.texture) {
            Ok(shader) => {
                let mut paths = HashMap::new();
                for t in shader.textures() {
                    paths.insert(t.clone(), locate(t)?);
                }
                shaders[i] = Some(shader.map(|t| paths.get(&t).cloned()));
            }
            Err(why) => not_drawn.push((effect.name.to_owned(), why)),
        }
    }
    Ok((shaders, not_drawn))
}

/// The camera's matrix (view-projection.md 1.1): rows right, up made
/// perpendicular to the direction, direction, eye.
fn camera_matrix(view: &crate::core::movement::View) -> crate::core::particles::Matrix {
    let (d, u, e) = (view.direction, view.up, view.eye);
    let ud = u[0] * d[0] + u[1] * d[1] + u[2] * d[2];
    let u = [u[0] - d[0] * ud, u[1] - d[1] * ud, u[2] - d[2] * ud];
    let l = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
    let u = u.map(|c| c / l);
    let r = [
        u[1] * d[2] - u[2] * d[1],
        u[2] * d[0] - u[0] * d[2],
        u[0] * d[1] - u[1] * d[0],
    ];
    [
        [r[0], r[1], r[2], 0.0],
        [u[0], u[1], u[2], 0.0],
        [d[0], d[1], d[2], 0.0],
        [e[0], e[1], e[2], 1.0],
    ]
}

/// A first-person model's fire bone: its index and bind matrix.
type FireBone = (usize, crate::core::particles::Matrix);

/// Bone `name` of the model file at `path`, the first-person model of
/// weapon section `section`; a model without it is the fatal error of
/// shot-effects.md 2.4.
fn fire_bone(tree: &dyn Vfs, path: &str, name: &str, section: &str) -> io::Result<FireBone> {
    let file = vfs::read(tree, path)?;
    let (_, bones) = volya_engine_formats::model::skeleton(&file)?;
    let missing = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("There is no '{name}' bone for weapon '{section}'."),
        )
    };
    let i = bones
        .iter()
        .position(|b| b.name == name)
        .ok_or_else(missing)?;
    let pose = volya_engine_formats::model::bind_pose(&bones)?;
    Ok((i, pose[i]))
}

/// The effect names weapon sections may show (shot-effects.md 2.1), for
/// their shaders.
fn weapon_effect_names(system: &Config) -> Vec<&str> {
    const KEYS: [&str; 8] = [
        "shell_particles",
        "flame_particles",
        "smoke_particles",
        "shot_particles",
        "flame_particles_2",
        "silencer_flame_particles",
        "silencer_smoke_particles",
        "grenade_flame_particles",
    ];
    (system.sections())
        .flat_map(|s| KEYS.iter().filter_map(move |k| s.get(k).flatten()))
        .filter(|n| !n.is_empty())
        .collect()
}

/// Every surface the level draws: the static world's and the objects'.
struct Resolved {
    surfaces: Vec<Surface<String>>,
    /// The surface of each draw item; `None` where its entry is not drawn.
    draw_surfaces: Vec<Option<u32>>,
    /// Static shader entries not drawn, with why.
    not_drawn: Vec<(String, String)>,
    /// The surface of each object entry (`<shader>/<texture>`).
    object_surfaces: Vec<Option<u32>>,
    /// Object entries not drawn, with why.
    objects_not_drawn: Vec<(String, String)>,
    /// `shaders.xr`'s definitions, by name.
    definitions: HashMap<String, shaders_xr::Definition>,
    /// The billboards' texture sets (located), and each billboard group's.
    billboard_sets: Vec<[String; 2]>,
    billboard_set_of: Vec<Option<u32>>,
}

/// Every entry of the shader table is created at load, in table order,
/// whether or not a draw uses it (level.md 3): what is fatal for one fails
/// the load (static-shading.md 3.4, 4.2, 7), and each texture of a surface
/// is located.
fn create_table(
    library: &ShaderLibrary,
    shaders: &[String],
    locate: &mut dyn FnMut(String) -> io::Result<String>,
) -> io::Result<()> {
    for entry in shaders.iter().filter(|e| !e.is_empty()) {
        match library.resolve(entry) {
            Err(shading::NotDrawn::Fatal(why)) => {
                return Err(invalid(format!("shader {entry:?}: {why}")));
            }
            Ok(surface) => {
                for t in surface.textures.into_iter().flatten().chain(surface.env) {
                    locate(t)?;
                }
            }
            // TODO(#332): which textures a class this engine
            // does not draw loads, and so whether they exist, is unchecked.
            Err(shading::NotDrawn::Unsupported(_)) => {}
        }
    }
    Ok(())
}

/// What the shader library is made of: `shaders.xr`'s definitions by
/// name, `textures.ltx`'s associations, and the scripted shaders' folder.
#[allow(clippy::type_complexity)]
fn shader_files(
    tree: &dyn Vfs,
    data: &GameData,
) -> io::Result<(
    HashMap<String, shaders_xr::Definition>,
    HashMap<String, shading::Association>,
    String,
)> {
    let aliases = &data.aliases;
    let definitions = shaders_xr::parse(&vfs::read(
        tree,
        &aliases.path("$game_data$", "shaders.xr")?,
    )?)?
    .into_iter()
    .map(|d| (d.name.clone(), d))
    .collect();
    let textures_ltx = config::load(tree, &aliases.path("$game_textures$", "textures.ltx")?)?;
    let associations = shading::associations(&textures_ltx);
    Ok((
        definitions,
        associations,
        aliases.path("$game_shaders$", "r1")?,
    ))
}

/// Whether `shader_dir\<module>.s` exists and defines a normal or special
/// pass.
fn scripted(tree: &dyn Vfs, shader_dir: &str, module: &str) -> bool {
    vfs::read(tree, &format!("{shader_dir}\\{module}.s"))
        .is_ok_and(|text| shading::defines_normal_or_special(&String::from_utf8_lossy(&text)))
}

/// The texture files of the surfaces of `prefetched`'s models, each once:
/// each mesh's pair resolved as a level's object entries are
/// (model-shading.md 4), its textures located without a level. Loaded
/// with the models, before any level (texture-quality-filtering.md 2: the
/// prefetching loads the textures created so far). An entry not drawn, or
/// one that fails, adds none (our choice): the level that uses it resolves
/// it again, and fails there as it does without prefetching.
fn prefetched_textures(
    tree: &dyn Vfs,
    data: &GameData,
    prefetched: &objects::Prefetched,
) -> io::Result<Vec<String>> {
    if prefetched.is_empty() {
        return Ok(Vec::new());
    }
    let (definitions, associations, shader_dir) = shader_files(tree, data)?;
    let scripted = |module: &str| scripted(tree, &shader_dir, module);
    let library = ShaderLibrary {
        definitions: &definitions,
        scripted: &scripted,
        associations: &associations,
    };
    let mut entries = std::collections::HashSet::new();
    let mut names = std::collections::HashSet::new();
    let mut paths = Vec::new();
    let model_names = prefetched.names();
    for mesh in prefetched.models().flat_map(|m| &m.meshes) {
        let entry = format!(
            "{}/{}",
            model_names.get(mesh.shader),
            model_names.get(mesh.texture)
        );
        if !entries.insert(entry.clone()) {
            continue;
        }
        let Ok(surface) = library.resolve(&entry) else {
            continue;
        };
        if !surface.program.is_model() {
            continue;
        }
        for name in surface.textures.into_iter().flatten().chain(surface.env) {
            if names.insert(name.clone())
                && let Ok(path) = locate_texture(tree, data, "", &name)
            {
                paths.push(path);
            }
        }
    }
    Ok(paths)
}

/// The surfaces of the shader entries `draw_items` use and of the objects'
/// entries `object_entries` (model-shading.md 4: a model mesh's pair
/// resolves like an entry of the shader table; only the model programs
/// draw them). A texture that resolves nowhere fails the load ("Can't find
/// texture", static-shading.md 4.2).
fn resolve_surfaces(
    tree: &dyn Vfs,
    data: &GameData,
    dir: &str,
    shaders: &[String],
    draw_items: &[DrawItem],
    object_entries: &[String],
    billboard_shaders: &[u16],
) -> io::Result<Resolved> {
    let (definitions, associations, shader_dir) = shader_files(tree, data)?;
    let scripted = |module: &str| scripted(tree, &shader_dir, module);
    let library = ShaderLibrary {
        definitions: &definitions,
        scripted: &scripted,
        associations: &associations,
    };
    let mut paths: HashMap<String, String> = HashMap::new();
    let mut locate = |name: String| -> io::Result<String> {
        if let Some(p) = paths.get(&name) {
            return Ok(p.clone());
        }
        let path = locate_texture(tree, data, dir, &name)?;
        paths.insert(name, path.clone());
        Ok(path)
    };
    create_table(&library, shaders, &mut locate)?;
    let mut surfaces = Vec::new();
    let mut by_entry: HashMap<String, Result<u32, String>> = HashMap::new();
    let mut resolve = |entry: &str, model: bool| -> io::Result<Result<u32, String>> {
        if let Some(s) = by_entry.get(entry) {
            return Ok(s.clone());
        }
        let surface = match library.resolve(entry) {
            // static-shading.md 3.4, 7.1, 7.4: the level does not load.
            Err(shading::NotDrawn::Fatal(why)) => {
                return Err(invalid(format!("shader {entry:?}: {why}")));
            }
            Ok(surface) if surface.program.is_model() != model => Err(if model {
                "not a model shader".to_owned()
            } else {
                "a model shader".to_owned()
            }),
            Ok(surface) => {
                let [a, b, c, d] = surface.textures.clone();
                let env = surface.env.clone();
                let mut resolved = surface.map_textures(|_| None::<String>);
                resolved.textures = [
                    a.map(&mut locate).transpose()?,
                    b.map(&mut locate).transpose()?,
                    c.map(&mut locate).transpose()?,
                    d.map(&mut locate).transpose()?,
                ];
                resolved.env = env.map(&mut locate).transpose()?;
                surfaces.push(resolved);
                Ok(surfaces.len() as u32 - 1)
            }
            Err(why) => Err(why.to_string()),
        };
        by_entry.insert(entry.to_owned(), surface.clone());
        Ok(surface)
    };
    let mut not_drawn = Vec::new();
    let mut draw_surfaces = Vec::with_capacity(draw_items.len());
    let mut seen: HashMap<u16, Option<u32>> = HashMap::new();
    for item in draw_items {
        if let Some(s) = seen.get(&item.shader) {
            draw_surfaces.push(*s);
            continue;
        }
        let entry = shaders
            .get(usize::from(item.shader))
            .map_or("", String::as_str);
        let surface = match resolve(entry, false)? {
            Ok(s) => Some(s),
            Err(why) => {
                not_drawn.push((entry.to_owned(), why));
                None
            }
        };
        seen.insert(item.shader, surface);
        draw_surfaces.push(surface);
    }
    let mut objects_not_drawn = Vec::new();
    let mut object_surfaces = Vec::with_capacity(object_entries.len());
    for entry in object_entries {
        object_surfaces.push(match resolve(entry, true)? {
            Ok(s) => Some(s),
            Err(why) => {
                objects_not_drawn.push((entry.clone(), why));
                None
            }
        });
    }
    // The billboard groups' sets (static-shading.md 8.4), by shader entry.
    let mut billboard_sets: Vec<[String; 2]> = Vec::new();
    let mut set_of_shader: HashMap<u16, Option<u32>> = HashMap::new();
    let mut billboard_set_of = Vec::with_capacity(billboard_shaders.len());
    for &shader in billboard_shaders {
        if let Some(&s) = set_of_shader.get(&shader) {
            billboard_set_of.push(s);
            continue;
        }
        let entry = shaders.get(usize::from(shader)).map_or("", String::as_str);
        let set = match library.billboard_textures(entry) {
            Ok([a, b]) => {
                billboard_sets.push([locate(a)?, locate(b)?]);
                Some(billboard_sets.len() as u32 - 1)
            }
            Err(why) => {
                not_drawn.push((entry.to_owned(), why.to_string()));
                None
            }
        };
        set_of_shader.insert(shader, set);
        billboard_set_of.push(set);
    }
    Ok(Resolved {
        surfaces,
        draw_surfaces,
        not_drawn,
        object_surfaces,
        objects_not_drawn,
        definitions,
        billboard_sets,
        billboard_set_of,
    })
}

/// Keeps a chunk of geometry as it is made: the platform's renderer
/// ([`NewGameLoad::keep_geometry_with`]); gives back a chunk it can't keep.
pub type GeometryKeeper =
    Arc<dyn Fn(objects::GeometryChunk) -> Option<objects::GeometryChunk> + Send + Sync>;

/// A new game's level being loaded stage by stage
/// (docs/behavior/loading-screen.md section 5): [`NewGameLoad::run`] does
/// the part of each stage's work this engine has, in the stages' order;
/// [`NewGameLoad::finish`] makes the level. Stages whose systems do not
/// exist here (server, life simulation, details, AI) do nothing; the
/// level's objects (docs/behavior/offline-simulation.md 6.5) are switched online,
/// spawned with their models, given surfaces and light inputs in the
/// stages named after those steps (placed there by us).
/// The offline simulation as the level and the scripts' `alife()` (script
/// API K) share it.
pub type SharedSimulation = Rc<RefCell<AlifeSimulator>>;

#[derive(Default)]
pub struct NewGameLoad {
    name: Option<String>,
    actor: Option<spawn::ActorStart>,
    dir: String,
    /// The `level` file, held in the file cache and read in place from
    /// `st_opening_stream` to its last reader, `st_loading_sectors_portals`
    /// (docs/architecture/memory.md, File-backed data); its chunks are
    /// parsed under the captions that read them.
    level_file: Option<CachedFile>,
    /// Its shader table, from `st_loading_shaders`.
    shaders: Option<Vec<String>>,
    geom: Option<GeomFile>,
    collision: Option<Arc<CollisionWorld>>,
    draw_items: Vec<DrawItem>,
    tree_instances: Vec<TreeInstance>,
    detail_windows: Vec<DetailWindow>,
    draw_windows: Vec<[u32; 2]>,
    modifiers: Vec<EnvModifier>,
    movement: Option<MovementConfig>,
    /// The actor section's `material` (physics-contacts.md 5).
    player_material: Option<String>,
    /// The actor section's `missile_throw_offset` (physics-throwing.md 1).
    missile_throw_offset: Option<Vec3>,
    /// The throwable sections, whose visuals the level loads for the
    /// thrown objects, and the first of their instances
    /// (physics-throwing.md).
    thrown_sections: Vec<thrown::ThrownSection>,
    thrown_first: Option<usize>,
    controls: Option<Controls>,
    weather: Option<Weathers>,
    clock: Option<GameClock>,
    character: Option<CharacterState>,
    surfaces: Vec<Surface<String>>,
    draw_surfaces: Vec<Option<u32>>,
    not_drawn: Vec<(String, String)>,
    sky: Option<SkyTextures<String>>,
    flares: Vec<Flares>,
    /// The spawn file's path, which `st_creating_new_game` reads.
    spawn_path: String,
    spawn_binding: Option<volya_engine_formats::sav::SpawnBinding>,
    /// The `.sav` file a load reads under `st_creating_new_game`
    /// ([`NewGameLoad::load_save`]); none for a New Game.
    save: Option<Vec<u8>>,
    /// The game type's prefetched models, made under
    /// `st_prefetching_objects` or given by the game type
    /// ([`NewGameLoad::set_prefetched`]).
    prefetched: Option<Arc<objects::Prefetched>>,
    /// The offline simulation once `st_creating_new_game` made it, shared
    /// with the scripts' `alife()` from then on
    /// ([`NewGameLoad::share_simulation`]).
    simulation: SharedSimulation,
    info_portions: Option<SharedInfoPortions>,
    /// The player's news: a New Game's empty, a load's the saved list
    /// (game-news.md 4).
    news: SharedNews,
    /// The characters' skeleton forms, shared with the scripts.
    object_forms: crosshair::SharedForms,
    /// The objects whose visuals the level loads.
    level_objects: Vec<objects::LevelObject>,
    /// The items the stalkers of `level_objects` may show
    /// ([`attached_items::carried_items`]), whose visuals it loads too.
    carried_items: Vec<(objects::LevelObject, ItemSection)>,
    /// The other items the objects of `level_objects` hold
    /// ([`objects::held_items`]), whose visuals it loads too, not drawn
    /// while held.
    held_items: Vec<objects::LevelObject>,
    /// Those of them with a model and their holders, once loaded.
    attached_items: Option<AttachedItems>,
    /// The first-person models' instances by hud section, once loaded
    /// ([`crate::first_person_models`]).
    hud_instances: HashMap<String, usize>,
    spawned: Option<objects::Spawned>,
    /// Keeps each chunk of the objects' own geometry as it is made
    /// ([`NewGameLoad::keep_geometry_with`]); without it the chunks wait
    /// with the objects.
    keep_geometry: Option<GeometryKeeper>,
    /// Per model, per mesh: its surface.
    mesh_surfaces: Vec<Vec<Option<u32>>>,
    objects_not_drawn: Vec<(String, String)>,
    dynamic_props: Vec<[f32; 4]>,
    sound: Option<LevelSoundData>,
    /// The engine clock of the frame a stage runs in (ms).
    now: u64,
    particle_shaders: Vec<Option<ParticleShader<String>>>,
    particle_capacity: usize,
    /// The level's detail objects (detail-objects.md 2.1) and what the
    /// presenter uploads of them.
    details: Option<LevelDetailObjects>,
    details_world: Option<DetailsWorld>,
    /// The level's particle objects and the engine clock their clock was
    /// last brought to.
    effects: Option<(PlacedEffects, u64)>,
    /// The level's one shared generator (occlusion-tests.md 5).
    random: Shared,
    /// The camera pass, made from the level before its visuals go.
    visibility: Option<LevelVisibility>,
    /// The shader entry of each billboard group the camera pass keeps.
    billboard_shaders: Vec<u16>,
    /// The billboards' texture sets and groups, for the presenter.
    billboards_world: Option<BillboardsWorld>,
    /// The zone objects online at the start and the sections of every zone
    /// of the level's objects.
    zones: Zones,
    zone_sections: HashMap<String, ZoneSection>,
    /// The section of each zone record of the level's objects.
    zone_record_sections: Vec<String>,
    /// The artefact objects online at the start, the sections of every
    /// artefact of the level's objects, and each artefact record's section.
    artefacts: Artefacts,
    artefact_sections: HashMap<String, ArtefactSection>,
    artefact_record_sections: Vec<String>,
    /// The material pairs, read with the materials (S9).
    pairs: Option<Arc<MaterialPairs>>,
    /// The player's visual, from its record.
    player_visual: Option<String>,
    /// Its model's header sphere (sound-weather-ambient.md 4.3) and box
    /// (object-projected-light.md 3.2).
    player_sphere: Option<([f32; 3], f32)>,
    player_box: Option<(Vec3, Vec3)>,
    /// Its model, not drawn, as its game object in the scripts carries it
    /// ([`objects::undrawn_model`]).
    player_model: Option<Rc<(LoadedModel, Names)>>,
    /// The stalkers' `hit_probability_factor` as they came online
    /// ([`LevelBullets::factors`]).
    hit_probability_factors: HashMap<u16, f32>,
    footsteps: Option<PlayerFootsteps>,
    /// The level's lights, glows and their shaders
    /// (docs/behavior/dynamic-lights.md, glows.md), and chunk 7's records
    /// until their shaders are resolved.
    lights: LightsData,
    glow_records: Vec<volya_engine_formats::level::Glow>,
    /// The light passes' attenuation textures (dynamic-lights.md 6.4).
    light_textures: Option<[String; 3]>,
    presentation_noise: Option<String>,
    /// The bullet tracers' texture (bullet-tracers.md 4.7).
    tracer_texture: Option<String>,
    /// The player's torches' data (torch.md 1, 3).
    torches: Option<PlayerTorchData>,
    /// The player's detectors' sections (sound-detector.md 2.1).
    detectors: Option<Vec<DetectorSection>>,
    /// The length of each hit type's sound list (sound-player-body.md 2).
    hit_sound_lists: [usize; TYPE_COUNT],
    /// The doors under the door scheme ([`LevelDoors`]), found with the
    /// objects.
    doors: Option<LevelDoors>,
    /// `[inventory] take_dist` (use-action.md 2.2), read with the objects.
    take_dist: Option<f32>,
    /// `[bullet_manager]` (bullet-flight.md 1.3), read with the objects.
    flight: Option<FlightSettings>,
    /// The tracers' settings and colour table (bullet-tracers.md 1), read
    /// with the objects.
    tracers: Option<Tracers>,
    /// `[bullet_manager]`'s impact keys (bullet-impacts.md 1.1), read with
    /// the objects.
    impacts: Option<ImpactSettings>,
    /// What the player's hint reads from the configuration
    /// (hud-pickup-hint.md 1.3), read with the objects.
    hint_config: Option<HintConfig>,
    /// The characters' talks (docs/behavior/talk.md), made with the
    /// objects.
    talk: Option<LevelTalk>,
    /// The console's physics values as the load runs.
    physics_settings: PhysicsSettings,
    /// The physics world, made under `st_client_spawning`, shared with
    /// the scripts.
    physics: Option<Rc<RefCell<LevelPhysics>>>,
    startup_animations: StartupAnimations,
    /// The smart terrain whose stalkers' binders run, chosen as the
    /// objects spawn ([`crate::scripts::bound_terrain`], TODO(#1077)).
    bound_terrain: Option<u16>,
}

/// The startup animations of the physics objects with a shell whose model
/// has motions (physics-shells.md 7), read with the objects, by instance:
/// its model, the model's motions and the animation's name.
type StartupAnimations =
    HashMap<usize, (usize, Arc<crate::core::motion_playback::Motions>, String)>;

/// The zone objects of `level_objects` (zone-idle-effects.md 1.1: the
/// records of the class ids its behaviours cover), each with its section
/// read from `system` once (`sections`, by name): fatal where a required
/// key is missing.
fn zone_objects<'a>(
    level_objects: &'a [objects::LevelObject],
    system: &Config,
    sections: &mut HashMap<String, ZoneSection>,
) -> io::Result<Vec<(&'a objects::LevelObject, ZoneRecord)>> {
    let mut out = Vec::new();
    for o in level_objects {
        let Some(behaviour) = Behaviour::of(o.record.class_id.as_str()) else {
            continue;
        };
        let Some(record) = ZoneRecord::of(o.id, &o.record) else {
            continue;
        };
        let name = o.record.header.section.as_str();
        if !sections.contains_key(name) {
            let section = system
                .section(name)
                .ok_or_else(|| invalid(format!("no section [{name}]")))?;
            sections.insert(name.to_string(), ZoneSection::read(section, behaviour)?);
        }
        out.push((o, record));
    }
    Ok(out)
}

/// The section of artefact record `record` (artefact-idle-effects.md 1.1:
/// class id `ARTEFACT` or `SCRPTART`), read from `system` once
/// (`sections`, by name): fatal where a required key is missing. `None`
/// for other records.
fn artefact_section<'a>(
    record: &ObjectRecord,
    system: &Config,
    sections: &'a mut HashMap<String, ArtefactSection>,
) -> io::Result<Option<&'a ArtefactSection>> {
    let Some(behaviour) = ArtefactBehaviour::of(record.class_id.as_str()) else {
        return Ok(None);
    };
    let name = record.header.section.as_str();
    if !sections.contains_key(name) {
        let section = system
            .section(name)
            .ok_or_else(|| invalid(format!("no section [{name}]")))?;
        sections.insert(name.to_string(), ArtefactSection::read(section, behaviour)?);
    }
    Ok(sections.get(name))
}

/// What artefact object `id` takes from its record and its loaded model,
/// if any (artefact-idle-effects.md 3.1, 4.1, 6.2): *X*, its parent, row 3
/// of bone 0's bind matrix (the rest pose; a model without bones is placed
/// at the object's origin) and the model header's sphere.
fn artefact_record(
    id: u16,
    record: &ObjectRecord,
    model: Option<&objects::LoadedModel>,
) -> ArtefactRecord {
    let h = &record.header;
    let bone = model.filter(|m| m.bone_count() > 0).map_or([0.0; 3], |m| {
        let b = m.bind(0);
        [b[3][0], b[3][1], b[3][2]]
    });
    let sphere = model.map_or(([0.0; 3], 0.0), |m| {
        (m.header.sphere_centre, m.header.sphere_radius)
    });
    ArtefactRecord {
        id,
        name: h.name.to_string(),
        transform: model_math::transform(h.position, h.angles),
        parent: h.parent_id != crate::core::simulation::NO_ID,
        bone,
        sphere,
    }
}

/// The game hour of `clock`, 0 … 23 (the scripts' switch rules,
/// offline-simulation.md 6.5.4).
fn hour(clock: &GameClock) -> u32 {
    (clock.time_of_day() / 3600.0) as u32
}

/// A geometry source that remembers whether a read failed.
struct ReadFailures<S> {
    source: S,
    failed: bool,
}

impl<S: GeomSource> GeomSource for ReadFailures<S> {
    fn layout(&self) -> &GeomLayout {
        self.source.layout()
    }

    fn read(&mut self, buffer: GeomBuffer, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let result = self.source.read(buffer, offset, out);
        self.failed |= result.is_err();
        result
    }
}

/// What a stage needs from an earlier one, or an error naming it.
fn earlier<T>(value: Option<T>, what: &str) -> io::Result<T> {
    value.ok_or_else(|| invalid(format!("loading stages out of order: no {what}")))
}

impl NewGameLoad {
    /// The game clock's time (game ms), once `st_creating_new_game` made
    /// it.
    pub fn game_time(&self) -> Option<u64> {
        self.clock.as_ref().map(GameClock::time)
    }

    /// Stalker `id`'s `hit_probability_factor` as it comes online
    /// (bullet-flight.md 4.4 step 1).
    pub fn set_hit_probability_factor(&mut self, id: u16, factor: f32) {
        self.hit_probability_factors.insert(id, factor);
    }

    /// Shares the simulation with the scripts' `alife()` (script API K):
    /// it moves into `shared`, which the load and then the level hold.
    pub fn share_simulation(&mut self, shared: SharedSimulation) {
        if Rc::ptr_eq(&self.simulation, &shared) {
            return;
        }
        let sim = self.simulation.borrow_mut().simulation.take();
        shared.borrow_mut().simulation = sim;
        self.simulation = shared;
    }

    /// The path of the game's spawn file in the archive tree, once
    /// `st_creating_new_game` has run (a load's the one its save names).
    pub fn spawn_path(&self) -> &str {
        &self.spawn_path
    }

    /// The engine's shared generator (original-determinism.md 2.2), which
    /// the level takes over: a handle drawing from the same state.
    pub fn random(&self) -> Shared {
        self.random.clone()
    }

    /// The files the original has mapped and open under `stage`, once it
    /// has run, with their sizes in `tree` (docs/architecture/memory.md,
    /// File-backed data): `all.spawn` while `st_creating_new_game` reads
    /// it; the `level` file from `st_opening_stream`, `level.details` from
    /// `st_loading_details`, `level.ai` and `level.gct` from
    /// `st_loading_ai_objects`, each to the level's end. The file cache's
    /// budget under that caption, with the file being read beside them
    /// ([`crate::core::file_cache::budget`]).
    pub fn original_open(&self, stage: Stage, tree: &dyn Vfs) -> Vec<(String, u64)> {
        let at = |s: Stage| Stage::ALL.iter().position(|&a| a == s);
        let from = |s: Stage| at(stage) >= at(s);
        let mut paths = Vec::new();
        if stage == Stage::CreatingNewGame {
            paths.push(self.spawn_path.clone());
        }
        let dir = &self.dir;
        if !dir.is_empty() {
            for (name, first) in [
                ("level", Stage::OpeningStream),
                ("level.details", Stage::LoadingDetails),
                ("level.ai", Stage::LoadingAiObjects),
                ("level.gct", Stage::LoadingAiObjects),
            ] {
                if from(first) {
                    paths.push(format!("{dir}\\{name}"));
                }
            }
        }
        paths
            .into_iter()
            .filter_map(|p| crate::core::file_cache::file_size(tree, &p).map(|size| (p, size)))
            .collect()
    }

    /// Has `keep` keep each chunk of the level's own models' geometry as
    /// `st_client_spawning` makes it ([`objects::spawn`]).
    pub fn keep_geometry_with(&mut self, keep: Option<GeometryKeeper>) {
        self.keep_geometry = keep;
    }

    /// The game type's prefetched models, for a load that skips
    /// `st_prefetching_objects` (loading-screen.md 5: the game type is
    /// unchanged).
    pub fn set_prefetched(&mut self, prefetched: Option<Arc<objects::Prefetched>>) {
        self.prefetched = prefetched;
    }

    /// Loads `.sav` file `file` instead of a New Game (sav.md 11.2,
    /// [`read_loaded_game`]).
    pub fn load_save(&mut self, file: Vec<u8>) {
        self.save = Some(file);
    }

    /// The New Game's save (sav.md 1.1) once `st_creating_new_game` made
    /// the simulation: its records as made, at the clock's game time, with
    /// the spawn file's binding as chunk 1
    /// ([`Simulation::save_new_game`]).
    pub fn new_game_save(&self) -> io::Result<volya_engine_formats::sav::Save> {
        let made = "the new game is not made";
        let character = (self.character.as_ref()).ok_or_else(|| invalid(made))?;
        let clock = (self.clock.as_ref()).ok_or_else(|| invalid(made))?;
        let binding = (self.spawn_binding.clone()).ok_or_else(|| invalid(made))?;
        let shared = self.simulation.borrow();
        let sim = (shared.simulation.as_ref()).ok_or_else(|| invalid(made))?;
        sim.save_new_game(clock.game_time(), binding, character)
    }

    /// The models made under `st_prefetching_objects`
    /// ([`objects::Prefetching`]), with their textures' files listed: the
    /// prefetched models it loads with.
    pub fn set_prefetched_made(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        mut prefetched: objects::Prefetched,
    ) -> io::Result<()> {
        prefetched.textures = prefetched_textures(tree, data, &prefetched)?;
        let (chunks, vertices, indices) = prefetched.geometry();
        tracing::info!(
            models = prefetched.len(),
            textures = prefetched.textures.len(),
            chunks,
            vertices,
            indices,
            "prefetched"
        );
        self.prefetched = Some(Arc::new(prefetched));
        Ok(())
    }

    /// The prefetched models it loads with, once `st_prefetching_objects`
    /// has run or they were given.
    pub fn prefetched(&self) -> Option<&Arc<objects::Prefetched>> {
        self.prefetched.as_ref()
    }

    /// Once `st_client_spawning` has run: the objects online at the start
    /// (offline-simulation.md 9.1) as the scripts' spawning takes them, in
    /// the level list's order, those inside a container (as the level's
    /// visuals) left out but for the online items each carries, which
    /// follow it in increasing id (a child spawns after its parent, script
    /// API S 2.2); and byte 11 of each level vertex, taken from the
    /// navigation data, with its positions, links and cover values for the
    /// scripts (script-api-level.md 3); the level's name; at the game
    /// clock's time.
    pub fn client_objects(&mut self) -> io::Result<ClientSpawning<'_>> {
        let clock = earlier(self.clock.as_ref(), "game clock")?;
        let (game_time, time_factor) = (clock.time(), clock.time_factor());
        let mut shared = self.simulation.borrow_mut();
        let sim = earlier(shared.simulation.as_mut(), "simulation")?;
        let lights = (sim.navigation_mut())
            .map(|n| std::mem::take(&mut n.vertex_lights))
            .unwrap_or_default();
        let sim = &*sim;
        let bound_terrain = crate::scripts::bound_terrain(sim);
        self.bound_terrain = bound_terrain;
        let vertices = (sim.navigation()).and_then(|n| {
            let links = n.links.as_ref()?;
            let cover_points = (n.cover_points.clone())
                .unwrap_or_else(|| Arc::new(CoverPoints::new(&n.ai, links)));
            Some(LevelVertices {
                ai: Arc::clone(&n.ai),
                links: Arc::clone(links),
                order: n.order().cloned(),
                cover_points,
            })
        });
        let spawned = earlier(self.spawned.as_ref(), "objects")?;
        let shared = earlier(self.physics.as_ref(), "physics world")?;
        let physics = shared.borrow();
        let collision = earlier(self.collision.as_ref(), "level.cform")?;
        let doors = earlier(self.doors.as_ref(), "objects")?;
        let shown = earlier(self.attached_items.as_ref(), "objects")?;
        let held: HashSet<u16> = self.held_items.iter().map(|o| o.id).collect();
        let models: HashMap<u16, usize> = (spawned.instances.iter())
            .filter(|i| !shown.holds(i.id) && !held.contains(&i.id))
            .map(|i| (i.id, i.model))
            .collect();
        // The player's model is not drawn (its own, `player_model`).
        let player = (self.character.as_ref()).map(|c| c.owner.id);
        let player_model = self.player_model.as_deref();
        let no_id = crate::core::simulation::NO_ID;
        let mut carried: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
        for o in sim.objects() {
            let parent = o.record.header.parent_id;
            if o.online && parent != no_id {
                carried.entry(parent).or_default().push(o.id);
            }
        }
        let objects = (sim.level_list())
            .filter_map(|id| sim.object(id))
            .filter(|o| o.online && o.record.header.parent_id == no_id)
            .flat_map(|o| {
                let items = carried.get(&o.id).into_iter().flatten();
                std::iter::once(o).chain(items.filter_map(|&id| sim.object(id)))
            })
            .map(|o| ClientObject {
                id: o.id,
                record: o.record.clone(),
                model: match player_model {
                    Some((m, names)) if player == Some(o.id) => Some((m, names)),
                    _ => (models.get(&o.id)).map(|&m| (&spawned.models[m], &spawned.names)),
                },
                physics: physics.script_physics(o.id),
                shell: physics.script_shell(o.id),
                door: doors.holds(o.id),
                bound_terrain,
            })
            .collect();
        Ok(ClientSpawning {
            objects,
            vertex_lights: lights,
            vertices,
            level_name: self.name.clone(),
            game_time,
            time_factor,
            physics: Rc::clone(shared),
            collision: Arc::clone(collision),
            paths: sim.paths.clone(),
            info_portions: self.info_portions.clone(),
            news: Rc::clone(&self.news),
            object_forms: Rc::clone(&self.object_forms),
        })
    }

    /// The level directory name, once the new game is created.
    pub fn level_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Every texture file the level uploads (its surfaces', its objects'
    /// and the sky's), each once, once `st_loading_textures` has run.
    pub fn texture_paths(&self) -> Vec<String> {
        let mut paths = texture_paths(&self.surfaces, self.sky.as_ref());
        for s in self.particle_shaders.iter().flatten() {
            for t in s.textures() {
                if !paths.contains(t) {
                    paths.push(t.clone());
                }
            }
        }
        light_texture_paths(
            &mut paths,
            &self.lights.glow_shaders,
            self.light_textures.as_ref(),
        );
        if let Some(d) = &self.details_world
            && !paths.contains(&d.texture)
        {
            paths.push(d.texture.clone());
        }
        billboard_texture_paths(&mut paths, self.billboards_world.as_ref());
        for t in [&self.presentation_noise, &self.tracer_texture]
            .into_iter()
            .flatten()
        {
            if !paths.contains(t) {
                paths.push(t.clone());
            }
        }
        paths
    }

    /// The engine clock of the frame the next stage runs in.
    pub fn set_clock(&mut self, now: u64) {
        self.now = now;
    }

    /// The console's physics values in force for the next stage.
    pub fn set_physics_settings(&mut self, settings: PhysicsSettings) {
        self.physics_settings = settings;
    }

    /// Does the work of `stage`.
    pub fn run(&mut self, stage: Stage, tree: &dyn Vfs, data: &GameData) -> io::Result<()> {
        let dir = self.dir.clone();
        let file =
            |name: &str, e: io::Error| io::Error::new(e.kind(), format!("{dir}\\{name}: {e}"));
        match stage {
            // The level and its start (level-loading.md section 2.2); the
            // New Game's clock (sav.md section 5); the offline simulation's
            // New Game (offline-simulation.md 8.1), the player character
            // supplying the player (player-state.md sections 2, 3). Made
            // from the spawn file held in the file cache, which goes at the
            // stage's end (docs/architecture/memory.md, The original).
            //
            // A load reads its save here instead ([`read_loaded_game`]).
            // TODO(#1434): a lightweight fake of the load's captions, not
            // given (loading-screen.md covers a New Game): a load shows the
            // New Game's.
            Stage::CreatingNewGame => {
                let (level, actor, spawn_path, binding, clock, sim, character, portions, news) =
                    if let Some(save) = self.save.take() {
                        let l = read_loaded_game(tree, data, &save)?;
                        let (sim, character) = (l.simulation, l.character);
                        (
                            l.level,
                            l.actor,
                            l.spawn_path,
                            l.spawn_binding,
                            l.clock,
                            sim,
                            character,
                            l.info_portions,
                            l.news,
                        )
                    } else {
                        let new = read_new_game(tree, data)?;
                        let clock = GameClock::new_game(&*alife(tree, data)?)?;
                        let (sim, character) =
                            new_game_simulation(tree, data, &new.spawn, new.graph, &self.random)?;
                        let binding = spawn_binding(SPAWN_NAME, &new.spawn)?;
                        (
                            new.level,
                            new.actor,
                            new.spawn_path,
                            binding,
                            clock,
                            sim,
                            character,
                            PerObject::new(),
                            Vec::new(),
                        )
                    };
                self.spawn_binding = Some(binding);
                self.dir = data.aliases.path("$game_levels$", &level)?;
                self.name = Some(level);
                self.actor = Some(actor);
                self.spawn_path = spawn_path;
                self.player_visual = sim
                    .object(character.owner.id)
                    .and_then(|o| o.record.object.visual())
                    .map(|v| v.model.to_string());
                // info-portions.md 2: at a New Game no holder holds a
                // portion yet; a load restores the saved lists (sav.md 9
                // part 1, 11.2 step 6), with none of their effects.
                let declarations = data.info_portions(tree)?;
                let mut held = InfoPortions::new(declarations, character.owner.id);
                held.restore_saved(&portions);
                self.info_portions = Some(Rc::new(RefCell::new(held)));
                // game-news.md 4: a load empties the list and appends the
                // saved items; the delay queue starts empty (2.4).
                self.news = Rc::new(RefCell::new(News::from_saved(&news)));
                self.character = Some(character);
                self.simulation.borrow_mut().simulation = Some(sim);
                self.clock = Some(clock);
            }
            // `level.ltx` is read under this caption; a level's files must
            // all exist (level-loading.md section 2.2).
            Stage::ClientConnectingTo => {
                for name in LEVEL_FILES {
                    tree.open(&format!("{dir}\\{name}"))
                        .map_err(|e| file(name, e))?;
                }
            }
            // The `level` file is opened and read in place
            // (console-diagnostics.md 2.4.1): held in the file cache, its
            // header checked; nothing is made from it here.
            Stage::OpeningStream => {
                let level = file_cache::read(tree, &format!("{dir}\\level"))
                    .map_err(|e| file("level", e))?;
                LevelFile::new(&level).map_err(|e| file("level", e))?;
                self.level_file = Some(level);
            }
            // Chunk 2, the level's shaders (console-diagnostics.md 2.4.1).
            Stage::LoadingShaders => {
                let level = earlier(self.level_file.as_ref(), "level")?;
                let level = LevelFile::new(level).map_err(|e| file("level", e))?;
                self.shaders = Some(level.shaders().map_err(|e| file("level", e))?);
            }
            // The collision mesh with its materials mapped and indexed
            // (level-cform.md sections 2, 3.3). `gamemtl.xr` is read here,
            // not at game start as the game does (our choice; only the
            // level needs it), with its material pairs (S9). Without it
            // there are no materials, so the mapping fails as the game's
            // does (section 1).
            Stage::LoadingCform => {
                let path = data.aliases.path("$game_data$", "gamemtl.xr")?;
                let at = |e: io::Error| io::Error::new(e.kind(), format!("{path}: {e}"));
                let (materials, pairs) = match vfs::read(tree, &path) {
                    Ok(bytes) => {
                        let materials = gamemtl::parse(&bytes).map_err(at)?;
                        let pairs = MaterialPairs::read(&bytes, &materials).map_err(at)?;
                        (materials, pairs)
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        (Vec::new(), MaterialPairs::empty())
                    }
                    Err(e) => return Err(e),
                };
                self.pairs = Some(Arc::new(pairs));
                // Read as a stream into the world's own form, so the file
                // is never held whole.
                let f = tree
                    .open(&format!("{dir}\\level.cform"))
                    .map_err(|e| file("level.cform", e))?;
                let collision =
                    CollisionWorld::read(f, materials).map_err(|e| file("level.cform", e))?;
                self.collision = Some(Arc::new(collision));
            }
            Stage::LoadingGeometry => {
                let mut f = tree
                    .open(&format!("{dir}\\level.geom"))
                    .map_err(|e| file("level.geom", e))?;
                // The buffers' layout only: the presenter reads the
                // buffers themselves as it uploads them.
                self.geom = Some(GeomFile::read(&mut f).map_err(|e| file("level.geom", e))?);
            }
            // The static visuals' draw list (placed
            // under this caption by us: the spec names the spatial index).
            // The visuals, portals and sectors (chunks 3, 4 and 8) are read
            // from the `level` file here and go at the stage's end; the
            // camera pass keeps them in its own form, with the occlusion
            // mesh, none without `level.hom` (level-hom.md 3; read here by
            // us, with the pass that takes it).
            Stage::LoadingSpatialDb => {
                let file_bytes = earlier(self.level_file.as_ref(), "level")?;
                let level_file = LevelFile::new(file_bytes).map_err(|e| file("level", e))?;
                let shaders = earlier(self.shaders.take(), "shader table")?;
                let parts = || -> io::Result<Level> {
                    let visuals = level_file.visuals(shaders.len())?;
                    let portals = level_file.portals()?;
                    let sectors = level_file.sectors(visuals.len(), &portals)?;
                    Ok(Level {
                        header: level_file.header,
                        shaders: Vec::new(),
                        visuals,
                        portals,
                        sectors,
                        lights: Vec::new(),
                        glows: Vec::new(),
                    })
                };
                let level = &parts().map_err(|e| file("level", e))?;
                self.shaders = Some(shaders);
                let occlusion_mesh = match vfs::read(tree, &format!("{dir}\\level.hom")) {
                    Ok(bytes) => Some(OcclusionMesh::new(
                        &level_hom::parse(&bytes).map_err(|e| file("level.hom", e))?,
                    )),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e),
                };
                let geom = earlier(self.geom.as_ref(), "level.geom")?;
                // The draws' indices are checked as they are read from the
                // file, a piece at a time.
                let mut f = tree
                    .open(&format!("{dir}\\level.geom"))
                    .map_err(|e| file("level.geom", e))?;
                let mut indices = ReadFailures {
                    source: geom.reader(&mut f),
                    failed: false,
                };
                let draw_list = level.static_draw_items_from(&mut indices).map_err(|e| {
                    // A read that failed is the file's; anything else the
                    // level's visuals.
                    file(
                        if indices.failed {
                            "level.geom"
                        } else {
                            "level"
                        },
                        e,
                    )
                })?;
                let draw_items = draw_list.items;
                (self.detail_windows, self.draw_windows) =
                    detail_windows(level, &geom.layout, &draw_items);
                self.draw_items = draw_items;
                self.tree_instances = draw_list.trees;
                // The camera pass keeps the sectors, portals and visual
                // hierarchy in its own form.
                // The billboard groups' faces (ogf.md 7), kept for their
                // quads; their shaders are resolved with the surfaces.
                let mut billboards = Vec::new();
                self.billboard_shaders.clear();
                for (i, v) in level.visuals.iter().enumerate() {
                    let h = &v.header;
                    if let (VisualType::BillboardGroup, Some(faces)) = (h.kind, &v.billboards) {
                        self.billboard_shaders.push(h.shader);
                        billboards.push((
                            i as u32,
                            BillboardGroup {
                                faces: faces.clone(),
                                centre: h.sphere_centre,
                                radius: h.sphere_radius,
                                coverage: volya_engine_formats::ogf::coverage_factor(h),
                            },
                        ));
                    }
                }
                self.visibility = Some(LevelVisibility::new(
                    level,
                    occlusion_mesh,
                    self.draw_items.iter().map(|d| d.visual),
                    billboards,
                )?);
            }
            // The glows (chunk 7, console-diagnostics.md 2.4.1) and the
            // lights (chunk 6, read here with them by us), for the light
            // passes (dynamic-lights.md 3.1, glows.md 2.1); `level.env_mod`
            // comes after the sectors (optional, sky.md 9.1).
            Stage::LoadingSectorsPortals => {
                let level = earlier(self.level_file.as_ref(), "level")?;
                let level = LevelFile::new(level).map_err(|e| file("level", e))?;
                let shaders = earlier(self.shaders.as_ref(), "shader table")?.len();
                let lights = level.lights().map_err(|e| file("level", e))?;
                self.lights.level_lights = (lights.iter())
                    .filter_map(level_lights::level_light)
                    .collect();
                self.glow_records = level.glows(shaders).map_err(|e| file("level", e))?;
                self.modifiers = match vfs::read(tree, &format!("{dir}\\level.env_mod")) {
                    Ok(file) => env_mod::parse(&file)?,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
                    Err(e) => return Err(e),
                };
                // The file's last reader: released here, not at the level's
                // end (rule 5, #789).
                self.level_file = None;
            }
            // The actor, the start weather (level-loading.md 2.6) and the
            // objects' models (object-visual-and-transform.md, skeleton-ogf.md), placed under
            // this caption by us (the client creates the objects here).
            Stage::ClientSpawning => {
                let name = earlier(self.name.as_deref(), "level")?;
                // physics-world.md 1.1, 1.2: the world, before the client
                // receives the level's objects, its floor below the lowest
                // y of the level's extent (the collision mesh's box).
                let lowest_y = earlier(self.collision.as_deref(), "level.cform")?.bbox_min[1];
                let mut physics = LevelPhysics::new(self.physics_settings, lowest_y);
                // collision-damage.md 1 [D1]: the collision constants, read
                // as the client starts spawning, before the world is made;
                // 4.3: the player's factor with its ragdoll values.
                let constants = CollisionConstants::read(&data.system)?;
                let actor_section = (data.system.section(spawn::ACTOR_SECTION))
                    .ok_or_else(|| invalid("no actor section"))?;
                physics.set_collisions(Collisions {
                    volume: CollideVolume::read(&data.system)?,
                    constants,
                    player_bonce: constants.creature_bonce(actor_section),
                    pairs: earlier(self.pairs.clone(), "gamemtl.xr")?,
                    random: self.random.clone(),
                });
                self.physics = Some(Rc::new(RefCell::new(physics)));
                // player-movement.md section 1: the actor's section is the
                // one its spawn record names.
                self.movement = Some(MovementConfig::read(&data.system, spawn::ACTOR_SECTION)?);
                // physics-contacts.md 5: the actor's spawn gives its body's
                // shapes the section's material; without the key, fatal.
                self.player_material = Some(
                    (data.system.read(spawn::ACTOR_SECTION, "material")?)
                        .trim()
                        .to_owned(),
                );
                self.missile_throw_offset = Some(thrown::missile_throw_offset(
                    &data.system,
                    spawn::ACTOR_SECTION,
                )?);
                self.controls = Some(data.controls.clone());
                // The environment's weathers, in the level's start weather
                // bracketed by the time of day
                // (script-api-effects-and-weather.md 7).
                let weather_name = start_weather(tree, data, name)?;
                let clock = earlier(self.clock.as_ref(), "game clock")?;
                let (tau, factor) = (clock.time_of_day(), clock.time_factor());
                let weather = Weathers::new(&data.system, &weather_name, tau, factor)?;
                // The level's sound data (docs/behavior/level-sound-scope.md),
                // placed under this caption by us, with the weather it needs.
                // Its files are checked now, with or without audio output
                // (S1 section 5: fatal at level load).
                let mut sound = LevelSoundData::read(tree, data, &dir, name, &weather.sections)?;
                // The player's footsteps (S11) on its cycles (S10), placed
                // under this caption by us, with the player's movement.
                let pairs = earlier(self.pairs.clone(), "gamemtl.xr")?;
                let collision = earlier(self.collision.as_deref(), "level.cform")?;
                let visual = earlier(self.player_visual.as_deref(), "player's visual")?;
                let cycles = footsteps::read_cycles(tree, data, &dir, visual)?;
                // The sky rays' origin (sound-weather-ambient.md 4.3): the
                // player's model's header, read with its skeleton as the
                // torches read it.
                let path = objects::locate_model(tree, data, &dir, visual)?;
                let (header, bones) =
                    volya_engine_formats::model::skeleton(&vfs::read(tree, &path)?)
                        .map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
                self.player_sphere = Some((header.sphere_centre, header.sphere_radius));
                self.player_box = Some((header.box_min, header.box_max));
                // Its game object in the scripts carries its visual (script
                // API M 4), whether or not the first-person view draws it.
                // TODO(#418): the model does not change with the worn
                // outfit's `actor_visual`.
                let model = objects::undrawn_model(&path, header, &bones)
                    .map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
                self.player_model = Some(Rc::new(model));
                // The player's model is set (player-hits.md 4.3): the damage
                // table against its bones.
                let character = earlier(self.character.as_mut(), "player character")?;
                character
                    .set_model(bones.into_iter().map(|b| b.name).collect())
                    .map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
                // The player's body sounds (sound-player-body.md 2), read with
                // the player's configuration; created with the level's.
                let names = BodySoundNames::read(&data.system, spawn::ACTOR_SECTION)?;
                self.hit_sound_lists = std::array::from_fn(|t| names.hits[t].len());
                sound.body = Some((names, ShockEffector::read(&data.system)));
                self.footsteps = Some(PlayerFootsteps::new(
                    data,
                    spawn::ACTOR_SECTION,
                    collision.materials(),
                    pairs.clone(),
                    cycles,
                )?);
                sound.pairs = Some(pairs);
                // The player's torches (torch.md 1.2, 3), placed under this
                // caption by us with the objects' models; their night-vision
                // sounds are loaded with their sections (14).
                let character = earlier(self.character.as_ref(), "player character")?;
                let torches =
                    crate::torch::read_player_torches(tree, data, &dir, character, visual)?;
                sound.torches = (character.inventory.items.iter())
                    .filter_map(|i| {
                        let t = torches
                            .torches
                            .iter()
                            .find(|t| t.section == i.config.section)?;
                        Some((i.id, t.item.night_vision.clone()?))
                    })
                    .collect();
                self.torches = Some(torches);
                // The player's detectors' sections (sound-detector.md 2.1),
                // read as their items are made; their sound lists are loaded
                // with them (2.2).
                let detectors = crate::detector::read_sections(&data.system, character)?;
                sound.detectors = (character.inventory.items.iter())
                    .filter_map(|i| {
                        let s = detectors.iter().find(|s| s.name == i.config.section)?;
                        crate::detector::is_detector(i.config.class_id.as_str())
                            .then(|| (i.id, s.clone()))
                    })
                    .collect();
                self.detectors = Some(detectors);
                // The new-contact sound list (sound-notifications.md 2.2),
                // read as the HUD's main window is set up (believed: as
                // the level starts) and created with the level's sounds.
                sound.new_contact = crate::core::pda::new_contact_list(&data.system)?;
                // The zones online at the start are created as the client
                // creates its objects (zone-idle-effects.md 3.1), on the
                // effects' clock brought to this frame; their sounds are
                // the level's (S15 2.1).
                let (effects, at) = earlier(self.effects.as_mut(), "particles.xr")?;
                effects.advance(self.now.saturating_sub(*at));
                *at = self.now;
                for (o, record) in
                    zone_objects(&self.level_objects, &data.system, &mut self.zone_sections)?
                {
                    self.zone_record_sections
                        .push(o.record.header.section.to_string());
                    if o.online {
                        let section = self.zone_sections[o.record.header.section.as_str()].clone();
                        self.zones
                            .create(&record, section, effects.clock(), effects)
                            .map_err(invalid)?;
                    }
                }
                sound.zones = (self.zones.zones().iter())
                    .map(|z| z.section.sounds.clone())
                    .collect();
                // physics-shells.md 1, 7: the shells as the client creates
                // its objects; the doors with them (physics-shells.md 10).
                let materials = earlier(self.collision.as_ref(), "level.cform")?.materials();
                let physics = earlier(self.physics.as_ref(), "physics world")?;
                (physics.borrow_mut()).load_shells(
                    tree,
                    data,
                    &dir,
                    &self.level_objects,
                    materials,
                )?;
                // item-physics.md 1.3: the models of the items that may
                // leave their holders, for their shells.
                let items: Vec<objects::LevelObject> = (self.level_objects.iter())
                    .filter(|o| crate::core::simulation::is_item(o.record.kind()))
                    .chain(self.carried_items.iter().map(|(o, _)| o))
                    .chain(&self.held_items)
                    .cloned()
                    .collect();
                (physics.borrow_mut()).load_item_models(tree, data, &dir, &items)?;
                // physics-throwing.md 4 step 5: the thrown objects' models,
                // by throwable section.
                self.thrown_sections = thrown::thrown_sections(&data.system);
                let visuals: Vec<(String, String)> = (self.thrown_sections.iter())
                    .map(|t| (t.section.clone(), t.visual.clone()))
                    .collect();
                (physics.borrow_mut()).load_thrown_models(tree, data, &dir, &visuals)?;
                let doors = LevelDoors::load(tree, data, &self.level_objects, &physics.borrow())?;
                self.doors = Some(doors);
                self.talk = Some(LevelTalk::default());
                let take_dist = data.system.read("inventory", "take_dist")?;
                self.take_dist = Some(volya_engine_formats::ltx::value::float(take_dist));
                // bullet-flight.md 1.3: at the end of the level's loading
                // (ours: with the objects), the bullet list empty.
                let flight = FlightSettings::read(&data.system)?;
                // bullet-tracers.md 1: the colour table at the level
                // object's creation, the settings with the bullets' (ours:
                // both here).
                self.tracers = Some(Tracers::read(&data.system, flight.time_step)?);
                self.flight = Some(flight);
                self.impacts = Some(ImpactSettings::read(&data.system)?);
                self.hint_config = Some(HintConfig::read(&data.system));
                sound.check(tree, &data.aliases)?;
                self.sound = Some(sound);
                self.weather = Some(weather);
                let mut level_objects = std::mem::take(&mut self.level_objects);
                let mut pending = Vec::new();
                let keeper = self.keep_geometry.clone();
                let mut keep = |c: objects::GeometryChunk| {
                    let left = match &keeper {
                        Some(k) => k(c),
                        None => Some(c),
                    };
                    if let Some(mut c) = left {
                        c.vertices.shrink_to_fit();
                        c.indices.shrink_to_fit();
                        pending.push(c);
                    }
                };
                // character-items.md 8.5: the models of the items the
                // stalkers may show, after the level's objects.
                let carried = std::mem::take(&mut self.carried_items);
                let own = level_objects.len();
                level_objects.extend(carried.iter().map(|(o, _)| o.clone()));
                // item-physics.md 4.2: the other items held, after them.
                level_objects.extend(self.held_items.iter().cloned());
                // hud-first-person-model.md 1.2: the first-person models
                // of the hud sections of the player's items and of the
                // items on the level, last.
                let huds = {
                    let character = earlier(self.character.as_ref(), "player character")?;
                    let sections = (character.inventory.items.iter())
                        .map(|i| i.config.section.as_str())
                        .chain((level_objects.iter()).map(|o| o.record.header.section.as_str()));
                    first_person_models::hud_sections(&data.system, sections)
                };
                let player = (level_objects.iter())
                    .find(|o| o.record.kind() == record::Kind::Player)
                    .cloned();
                let huds = if player.is_some() { huds } else { Vec::new() };
                // physics-throwing.md: the thrown objects' visuals, before
                // the first-person models.
                let mut thrown_count = 0;
                if let Some(player) = &player {
                    let thrown = thrown::thrown_objects(player, &self.thrown_sections);
                    thrown_count = thrown.len();
                    level_objects.extend(thrown);
                }
                if let Some(player) = &player {
                    let hud_objects =
                        first_person_models::hud_objects(&data.system, player, &huds)?;
                    level_objects.extend(hud_objects);
                }
                let mut spawned = objects::spawn(
                    tree,
                    data,
                    &dir,
                    &level_objects,
                    self.prefetched.as_ref(),
                    &mut keep,
                )?;
                let first_hud = spawned.instances.len() - huds.len();
                self.thrown_first = (thrown_count > 0).then(|| first_hud - thrown_count);
                self.hud_instances = (huds.into_iter().enumerate())
                    .map(|(j, hud)| (hud, first_hud + j))
                    .collect();
                level_objects.truncate(own);
                spawned.chunks = pending;
                self.attached_items =
                    Some(shown_items(&data.system, &level_objects, carried, &spawned));
                // The objects online at the start come online
                // (object-visual-and-transform.md 4.1): with their models'
                // spheres, before anything below places them.
                let player_centre = earlier(self.player_sphere, "player's model")?.0;
                come_online_at_start(
                    &mut self.simulation.borrow_mut(),
                    &mut level_objects,
                    &mut spawned,
                    player_centre,
                )?;
                // The artefacts online at the start are created as the
                // client creates its objects (artefact-idle-effects.md 3.1),
                // with their models' bones, on the effects' clock.
                let (effects, _) = earlier(self.effects.as_mut(), "particles.xr")?;
                for o in &level_objects {
                    let Some(section) =
                        artefact_section(&o.record, &data.system, &mut self.artefact_sections)?
                    else {
                        continue;
                    };
                    self.artefact_record_sections.push(section.name.clone());
                    if o.online {
                        let model = (spawned.instances.iter())
                            .find(|i| i.id == o.id)
                            .map(|i| &spawned.models[i.model]);
                        let record = artefact_record(o.id, &o.record, model);
                        self.artefacts
                            .create(&record, section.clone(), effects)
                            .map_err(invalid)?;
                    }
                }
                // physics-shells.md 7: the startup animation of a physics
                // object with a shell whose model has motions, online now
                // or later (each model's motions read once).
                let physics = physics.borrow();
                let mut read: HashMap<usize, Arc<crate::core::motion_playback::Motions>> =
                    HashMap::new();
                for (k, i) in spawned.instances.iter().enumerate() {
                    if !physics.builds_shell(i.id) {
                        continue;
                    }
                    let Some(o) = level_objects.iter().find(|o| o.id == i.id) else {
                        continue;
                    };
                    let record::Object::PhysicsObject(p) = &o.record.object else {
                        continue;
                    };
                    // An animated skeleton (`ShellModel::has_motions`); one
                    // without a name stopped the shell's build (9).
                    let loaded = &spawned.models[i.model];
                    if loaded.header.kind != 3 {
                        continue;
                    }
                    let name = p.skeleton.startup_animation.to_string();
                    let motions = match read.get(&i.model) {
                        Some(m) => m.clone(),
                        None => {
                            let m = Arc::new(crate::level_motions::model_motions(
                                tree,
                                data,
                                &dir,
                                loaded,
                                &spawned.names,
                            )?);
                            read.insert(i.model, m.clone());
                            m
                        }
                    };
                    (self.startup_animations).insert(k, (i.model, motions, name));
                }
                drop(physics);
                self.spawned = Some(spawned);
                // The lamps' colour animations (docs/formats/lanims-xr.md),
                // read here with the lamps (our choice: when the game reads
                // the file is unestablished); without the file, none.
                let path = data.aliases.path("$game_data$", "lanims.xr")?;
                self.lights.animations = match vfs::read(tree, &path) {
                    Ok(bytes) => ColourAnimations::parse(&bytes)
                        .map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => ColourAnimations::default(),
                    Err(e) => return Err(e),
                };
            }
            // Every texture file the level needs is located here. The
            // presenter reads and uploads them with the first frame that
            // draws the world, the first under the loading image: our
            // departure from section 5, which reads them under this caption.
            Stage::LoadingTextures => {
                let shaders = earlier(self.shaders.as_ref(), "shader table")?;
                let spawned = earlier(self.spawned.as_ref(), "objects")?;
                let entries: Vec<String> = spawned
                    .models
                    .iter()
                    .flat_map(|m| &m.meshes)
                    .map(|m| {
                        let names = &spawned.names;
                        format!("{}/{}", names.get(m.shader), names.get(m.texture))
                    })
                    .collect();
                let resolved = resolve_surfaces(
                    tree,
                    data,
                    &dir,
                    shaders,
                    &self.draw_items,
                    &entries,
                    &self.billboard_shaders,
                )?;
                if let Some(v) = &mut self.visibility {
                    v.set_billboard_sets(resolved.billboard_set_of.iter().copied());
                }
                self.billboards_world =
                    (!resolved.billboard_sets.is_empty()).then(|| BillboardsWorld {
                        sets: resolved.billboard_sets.clone(),
                        groups: self.billboard_shaders.len(),
                    });
                let mut object_surfaces = resolved.object_surfaces.into_iter();
                self.mesh_surfaces = spawned
                    .models
                    .iter()
                    .map(|m| {
                        m.meshes
                            .iter()
                            .map(|_| object_surfaces.next().flatten())
                            .collect()
                    })
                    .collect();
                self.surfaces = resolved.surfaces;
                self.draw_surfaces = resolved.draw_surfaces;
                self.not_drawn = resolved.not_drawn;
                self.objects_not_drawn = resolved.objects_not_drawn;
                let definitions = resolved.definitions;
                // The sky's textures for every section of every weather
                // cycle and weather effect (sky.md 3.2): cube maps, cloud
                // textures and the sun sprites of their lens-flare
                // sections. A texture of any section that resolves nowhere
                // fails the load, as any texture of the level does
                // (static-shading.md 4.2; for the sections not yet in use,
                // our choice).
                let weather = earlier(self.weather.as_ref(), "weather")?;
                let mut located: HashMap<String, String> = HashMap::new();
                let mut locate = |name: &str| -> io::Result<String> {
                    if let Some(p) = located.get(name) {
                        return Ok(p.clone());
                    }
                    let path = locate_texture(tree, data, &dir, name)?;
                    located.insert(name.to_owned(), path.clone());
                    Ok(path)
                };
                let mut sections = Vec::with_capacity(weather.sections.len());
                let mut flares = Vec::with_capacity(weather.sections.len());
                for s in &weather.sections {
                    let mut f = Flares::read(&data.system, &s.flares)?;
                    if let Some(sun) = &mut f.sun {
                        sun.texture = locate(&sun.texture)?;
                    }
                    sections.push(SkySection {
                        cube: locate(&s.sky_texture)?,
                        clouds: locate(&s.clouds_texture)?,
                        sun: f.sun.as_ref().map(|s| s.texture.clone()),
                    });
                    flares.push(f);
                }
                self.sky = Some(SkyTextures { sections });
                // The glows' shaders (glows.md 2): chunk 7's entries, and
                // `effects\glow` with each lamp's glow texture; a texture
                // found nowhere fails the load, as the level's do.
                let mut shader_of = |texture: &str, flare: bool| -> io::Result<u32> {
                    let texture = locate(texture)?;
                    let shader = GlowShader { texture, flare };
                    let shaders = &mut self.lights.glow_shaders;
                    Ok(match shaders.iter().position(|s| *s == shader) {
                        Some(i) => i as u32,
                        None => {
                            shaders.push(shader);
                            shaders.len() as u32 - 1
                        }
                    })
                };
                for g in std::mem::take(&mut self.glow_records) {
                    let entry = &shaders[usize::from(g.shader)];
                    let (shader, list) = split_shader_entry(entry).unwrap_or(("", ""));
                    let flare = match shader {
                        "effects\\glow" => false,
                        "effects\\flare" => true,
                        _ => {
                            // TODO(#347): no shipped glow has another shader.
                            self.not_drawn
                                .push((entry.clone(), "glow shader not drawn".into()));
                            continue;
                        }
                    };
                    let texture = shading::texture_list(list)
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    let i = shader_of(&texture, flare)?;
                    self.lights.level_glows.push((g.position, g.radius, i));
                }
                self.lights.lamp_glows = spawned
                    .lamps
                    .iter()
                    .map(|l| {
                        l.glow
                            .as_ref()
                            .map(|g| shader_of(&weather_texture_name(&g.texture), false))
                            .transpose()
                    })
                    .collect::<io::Result<_>>()?;
                // The torches' glows: `effects\glow` with `glow_texture`
                // (torch.md 3 step 7, glows.md 2.2).
                if let Some(torches) = &mut self.torches {
                    for t in &mut torches.torches {
                        let texture = weather_texture_name(&t.definition.glow_texture);
                        t.glow_shader = shader_of(&texture, false)?;
                    }
                }
                // dynamic-lights.md 6.4.
                self.light_textures = Some([
                    locate("internal\\internal_light_att")?,
                    locate("internal\\internal_light_attclip")?,
                    locate("internal\\internal_light_attpoint")?,
                ]);
                // The detail models' shader and texture (detail-objects.md
                // 6.2), located like the level's.
                if let Some(d) = &self.details {
                    self.details_world = Some(level_details::resolve(
                        d.cache.grid(),
                        &definitions,
                        &mut locate,
                    )?);
                }
                // The presentation's noise (frame-presentation.md 3.4).
                self.presentation_noise = Some(locate("fx\\fx_noise2")?);
                // The bullet tracers' (bullet-tracers.md 4.7).
                self.tracer_texture = Some(locate("fx\\fx_tracer")?);
                self.flares = flares;
                // The shaders of the effects the level can show
                // (particle-drawing.md 5.1), their textures located like
                // the level's.
                // (particle-drawing.md 5.1): the placed records', every
                // zone section's of the level's objects and every ambient
                // effect of the weather's sets.
                if let Some((effects, _)) = &self.effects {
                    let sound = earlier(self.sound.as_ref(), "sound data")?;
                    let zones =
                        (self.zone_sections.values()).filter_map(|s| s.idle_particles.as_deref());
                    let weather: Vec<&str> = (sound.sets.values())
                        .flat_map(|s| &s.effects)
                        .map(|e| e.particles.as_str())
                        .collect();
                    let artefacts =
                        (self.artefact_sections.values()).filter_map(|s| s.particles.as_deref());
                    let weapons = weapon_effect_names(&data.system);
                    let names: Vec<&str> = (zones.chain(artefacts))
                        .chain(weather.iter().copied())
                        .chain(weapons)
                        .collect();
                    let (shaders, not_drawn) =
                        particle_shaders(tree, data, &definitions, effects, &names, &mut locate)?;
                    self.particle_shaders = shaders;
                    self.not_drawn.extend(not_drawn);
                    // The most particles at once: every placed record's,
                    // zone's and artefact's (each may come online) and the
                    // largest ambient
                    // effect (one at a time).
                    let library = effects.library();
                    let capacity = |n: &str| particle_capacity(library, n).unwrap_or(0);
                    let zone_sections = &self.zone_sections;
                    let zones: usize = (self.zone_record_sections.iter())
                        .filter_map(|s| zone_sections.get(s))
                        .filter_map(|s| s.idle_particles.as_deref())
                        .map(capacity)
                        .sum();
                    let artefact_sections = &self.artefact_sections;
                    let artefacts: usize = (self.artefact_record_sections.iter())
                        .filter_map(|s| artefact_sections.get(s))
                        .filter_map(|s| s.particles.as_deref())
                        .map(capacity)
                        .sum();
                    let placed: usize = (effects.effects())
                        .filter(|p| p.origin == Origin::Placed)
                        .map(|p| capacity(&p.name))
                        .sum();
                    let ambient = weather.iter().map(|n| capacity(n)).max().unwrap_or(0);
                    self.particle_capacity = placed + zones + artefacts + ambient;
                }
            }
            // The objects' light inputs against the static collision under
            // the start's sun (object-projected-light.md 5.2), placed under this
            // caption by us. They are kept while the level runs (our
            // choice: the game retests them, the sun's ray as the sun moves).
            Stage::ClientSynchronising => {
                let collision = earlier(self.collision.as_deref(), "level.cform")?;
                let weather = earlier(self.weather.as_mut(), "weather")?;
                let clock = earlier(self.clock.as_ref(), "game clock")?;
                let actor = earlier(self.actor.as_ref(), "actor")?;
                let spawned = earlier(self.spawned.as_ref(), "objects")?;
                weather.frame(clock.time_of_day(), clock.time_factor());
                let (a, b, t) = weather.bracket();
                let sun = Environment::blend(a, b, t, &[], actor.position, VIS_DISTANCE).sun_dir;
                // The sun-visibility ray goes along −d_B, the direction of
                // the sun's record B (dynamic-lights.md 3.1, 11).
                let d_b = crate::core::lights::sun_b_direction(sun);
                self.dynamic_props = objects::light_inputs(collision, &spawned.instances, d_b);
            }
            // `level.ai` and `level.gct`, then the level's objects
            // (loading-screen.md 5): the current level's navigation data
            // and the offline simulation's first switch pass
            // ([`first_switch_pass`]); every ladder of the level in the
            // collision world, present from the first frame
            // (docs/behavior/climbing.md 1.1 – 1.3). Then `level.ps_static`'s
            // effects, made, placed and started (level-placed-effects.md
            // sections 1 – 4): read after the level's objects in the game,
            // under this caption here (our placement), with the effect
            // library read at launch.
            Stage::LoadingAiObjects => {
                let mut shared = self.simulation.borrow_mut();
                let sim = earlier(shared.simulation.as_mut(), "simulation")?;
                let character = earlier(self.character.as_mut(), "player character")?;
                let clock = earlier(self.clock.as_ref(), "game clock")?;
                first_switch_pass(tree, data, sim, character, &dir, clock)?;
                self.level_objects = objects::level_objects(sim);
                // character-items.md 8: the items the stalkers may show.
                self.carried_items =
                    attached_items::carried_items(sim, &data.system, &self.level_objects);
                // item-physics.md 4.2: the other items they hold, which
                // lie in the world with their visuals once dropped.
                let shown: Vec<u16> = self.carried_items.iter().map(|(o, _)| o.id).collect();
                self.held_items = objects::held_items(sim, &self.level_objects, &shown);
                let collision = earlier(self.collision.as_mut(), "level.cform")?;
                let collision = Arc::get_mut(collision)
                    .ok_or_else(|| invalid("the collision world is shared before its ladders"))?;
                let ladders = (self.level_objects.iter())
                    .filter_map(|o| Ladder::from_record(&o.record))
                    .collect();
                collision.set_ladders(ladders)?;
                let records = match vfs::read(tree, &format!("{dir}\\level.ps_static")) {
                    Ok(bytes) => particle_records::parse_placed(&bytes)
                        .map_err(|e| file("level.ps_static", e))?,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
                    Err(e) => return Err(e),
                };
                // The library serves the zones' and the weather's effects too.
                // The effects collide with the level (particle-collision.md).
                let world = self.collision.clone();
                let effects = PlacedEffects::new_in(
                    data.effects.clone(),
                    &records,
                    self.now as u32,
                    world,
                    self.random.clone(),
                )
                .map_err(|e| invalid(format!("{dir}\\level.ps_static: {e}")))?;
                self.effects = Some((effects, self.now));
            }
            // detail-objects.md 2.1: the file, the sway values and the
            // cache.
            Stage::LoadingDetails => {
                self.details = level_details::read(tree, &dir, &data.system)?;
            }
            // The models of `prefetch_visuals_single` and their textures'
            // files (console-diagnostics.md 2.4.1), kept while the game
            // type stays; the level's objects take their models from them.
            // No object is pre-created: `prefetch_objects_single` is empty.
            // Without a platform keeping the geometry as it is made, it
            // waits with them for a presenter to keep it.
            Stage::PrefetchingObjects => {
                let prefetched = objects::Prefetched::load_pending(tree, data)?;
                self.set_prefetched_made(tree, data, prefetched)?;
            }
            // The game is made under `st_creating_new_game`, as the
            // original's; nothing under `st_server_connecting`.
            Stage::ServerStarting | Stage::LoadingAlifeSimulator | Stage::ServerConnecting => {}
        }
        Ok(())
    }

    /// The level after every stage ran, shown from engine clock `now`.
    pub fn finish(mut self, now: u64) -> io::Result<LevelScreen> {
        let startup_animations = std::mem::take(&mut self.startup_animations);
        let name = earlier(self.name, "level")?;
        let actor = earlier(self.actor, "actor")?;
        let shaders = earlier(self.shaders, "shader table")?;
        let visibility = earlier(self.visibility, "sectors")?;
        let geom = earlier(self.geom, "level.geom")?;
        let collision = earlier(self.collision, "level.cform")?;
        let movement = earlier(self.movement, "actor")?;
        let controls = earlier(self.controls, "controls")?;
        let mut weathers = earlier(self.weather, "weather")?;
        let sky = earlier(self.sky, "sky")?;
        let clock = earlier(self.clock, "game clock")?;
        let character = earlier(self.character, "player character")?;
        let spawn_binding = earlier(self.spawn_binding, "spawn file")?;
        let spawned = earlier(self.spawned, "objects")?;
        let simulation = self.simulation;
        earlier(simulation.borrow().simulation.as_ref(), "simulation")?;
        let info_portions = earlier(self.info_portions, "information portions")?;
        let footsteps = earlier(self.footsteps, "footsteps")?;
        let player_sphere = earlier(self.player_sphere, "player's model")?;
        let player_box = earlier(self.player_box, "player's model")?;
        let torches = earlier(self.torches, "torches")?;
        let detectors = earlier(self.detectors, "detectors")?;
        let mut doors = earlier(self.doors, "objects")?;
        let take_dist = earlier(self.take_dist, "objects")?;
        let flight = earlier(self.flight, "objects")?;
        let tracers = earlier(self.tracers, "objects")?;
        let impacts = earlier(self.impacts, "objects")?;
        let impacts = LevelImpacts::new(impacts, footsteps.pairs().clone(), &collision);
        let hint_config = earlier(self.hint_config, "objects")?;
        let talk = earlier(self.talk, "objects")?;
        let physics = earlier(self.physics, "physics world")?;
        if self.dynamic_props.len() != spawned.instances.len() {
            return Err(invalid("loading stages out of order: no light inputs"));
        }
        let objects = LevelObjects::new(
            spawned,
            &self.mesh_surfaces,
            &self.dynamic_props,
            self.objects_not_drawn,
        );
        let glow_shaders = self.lights.glow_shaders.clone();
        let lights = LevelLights::new(std::mem::take(&mut self.lights), objects.lamps.clone())?;
        let placements: Vec<Option<Mat4>> = objects
            .instances
            .iter()
            .map(|i| i.online.then_some(i.transform))
            .collect();
        let attached_items = earlier(self.attached_items, "objects")?;
        let held: HashSet<u16> = self.held_items.iter().map(|o| o.id).collect();
        let first_person = FirstPersonModels::new(std::mem::take(&mut self.hud_instances));
        let thrown = match self.thrown_first {
            Some(first) => thrown::ThrownObjects::new(
                &self.thrown_sections,
                first,
                earlier(self.missile_throw_offset, "actor")?,
            ),
            None => thrown::ThrownObjects::default(),
        };
        let instances = objects
            .instances
            .iter()
            .enumerate()
            .filter(|(k, i)| {
                !attached_items.holds(i.id)
                    && !held.contains(&i.id)
                    && !first_person.holds(*k)
                    && !thrown.holds(*k)
            })
            .map(|(k, i)| (i.id, k))
            .collect();
        let item_instances = (objects.instances.iter().enumerate())
            .filter(|(_, i)| crate::core::simulation::is_item(i.kind))
            .map(|(k, i)| (i.id, k))
            .collect();
        let motion_channels = crate::level_motion_channels::LevelMotionChannels::new(&objects);
        let mut stalker_motions = crate::level_stalker_motions::LevelStalkerMotions::default();
        let mut monster_motions = crate::level_monster_motions::LevelMonsterMotions::default();
        for (k, i) in objects.instances.iter().enumerate() {
            if i.online {
                stalker_motions.spawned(k, &i.class_id);
                monster_motions.spawned(k, &i.class_id);
            }
        }
        // The first update after loading receives the rest of the load's
        // time (level-placed-effects.md section 5.3).
        let effects = self.effects.map(|(mut e, at)| {
            e.advance(now.saturating_sub(at));
            e
        });
        // player-movement.md 7.1, world-coordinates.md 2: standing at the stored
        // position, the camera at the spawn's angles.
        let mut player = Player::new(
            movement,
            controls.settings,
            actor.position,
            Angles::from_spawn(actor.angles),
            now,
        );
        // physics-contacts.md 5: the actor's spawn gives the body's shapes
        // its section's material, by name without regard to case; the
        // body enters the physics world, which meets the doors' leaves
        // (7) and the level's mesh.
        let material_name = earlier(self.player_material, "actor")?;
        let material = (collision.materials().iter())
            .position(|m| m.name.eq_ignore_ascii_case(&material_name))
            .ok_or_else(|| invalid(format!("no game material {material_name}")))?;
        player.body_mut().set_material(material as u32);
        {
            let mut physics = physics.borrow_mut();
            physics.set_level(collision.clone());
            physics.add_player(&player.config.body, character.owner.id)?;
            doors.sync(&physics);
        }
        let eye = player.view().eye;
        weathers.frame(clock.time_of_day(), clock.time_factor());
        let (a, b, t) = weathers.bracket();
        let environment = Environment::blend(a, b, t, &self.modifiers, eye, VIS_DISTANCE);
        let name_for_torches = name.clone();
        let mut screen = LevelScreen {
            world: Arc::new(LevelWorld {
                name,
                dir: self.dir,
                shaders,
                draw_items: self.draw_items,
                tree_instances: self.tree_instances,
                sectors: visibility.sectors().clone(),
                detail_windows: self.detail_windows,
                draw_windows: self.draw_windows,
                surfaces: self.surfaces,
                draw_surfaces: self.draw_surfaces,
                not_drawn: self.not_drawn,
                sky,
                flares: self.flares,
                geometry: geom,
                objects,
                particle_shaders: self.particle_shaders,
                particle_capacity: self.particle_capacity,
                glow_shaders,
                light_textures: self.light_textures,
                presentation_noise: self.presentation_noise,
                tracer_texture: self.tracer_texture,
                details: self.details_world,
                billboards: self.billboards_world,
            }),
            collision,
            sound_data: self.sound,
            fatal: None,
            creature_bodies: CreatureBodies::default(),
            script_changes: Changes::default(),
            startup_animations: HashMap::new(),
            destroyed_shells: Vec::new(),
            used: None,
            climbing: false,
            quick_used: Vec::new(),
            boxes_made: Vec::new(),
            weapon_motions: HashMap::new(),
            weapon_fire: HashMap::new(),
            weapon_knife: HashMap::new(),
            zoom: LevelZoom::default(),
            recoil: LevelRecoil::default(),
            camera_effects: CameraEffects::default(),
            weapon_effects: HashMap::new(),
            first_person,
            hud_weapon: true,
            dispersion: LevelDispersion::default(),
            bullets: LevelBullets {
                flight: Some(BulletFlight::new(flight)),
                impacts: Some(impacts),
                tracers: Some(tracers),
                factors: std::mem::take(&mut self.hit_probability_factors),
                ..LevelBullets::default()
            },
            frame_time: 0.0,
            throw_configs: HashMap::new(),
            thrown,
            time_delta: 0,
            log: Vec::new(),
            crosshair: CrosshairRecord::default(),
            crosshair_pick: None,
            take_dist,
            tip_texts: BTreeMap::new(),
            hint_config,
            player_hint: None,
            autosave: None,
            dialog_events: Vec::new(),
            footsteps: Some(footsteps),
            sky_visibility: SkyVisibility::default(),
            player_sphere,
            player_box,
            player_model: self.player_model,
            frames: 0,
            frame_s: 0.0,
            player,
            character: Some(character),
            spawn_binding: Some(spawn_binding),
            controls,
            near: camera::NEAR,
            head_fade: 0.0,
            screen_effects: EffectValues::IDENTITY,
            environment,
            weathers,
            clock,
            modifiers: self.modifiers,
            shown: now,
            last: now,
            back: false,
            sun_fade: SunFade::default(),
            simulation,
            info_portions: Some(info_portions),
            news: self.news,
            object_forms: self.object_forms,
            news_lines: Vec::new(),
            pda_changed: false,
            articles_received: Vec::new(),
            sequences: Vec::new(),
            motions: crate::level_motions::LevelMotions::new(placements.len()),
            motion_channels,
            stalker_motions,
            monster_motions,
            placements: Arc::new(placements),
            character_placements: HashMap::new(),
            network: Default::default(),
            instances,
            item_instances,
            attached_items,
            held_weapons: Default::default(),
            effects,
            view_size: std::cell::Cell::new((1024, 768)),
            frames_found: Vec::new(),
            stereo_view: std::cell::Cell::new(None),
            xr_stage: std::cell::Cell::new(None),
            xr_eye_height: None,
            xr_oversample: 1.0,
            supersample: 1,
            vis_distance: VIS_DISTANCE,
            geometry_lod: [GEOMETRY_LOD, SSA_LOD_A, SSA_LOD_B],
            zones: self.zones,
            zone_sections: self.zone_sections,
            artefacts: self.artefacts,
            artefact_sections: self.artefact_sections,
            weather_effect: None,
            effects_drawn: [true; 6],
            lights,
            global_ms: 0,
            torches: PlayerTorches::new(torches, &name_for_torches),
            details: self.details.map(std::cell::RefCell::new),
            random: self.random,
            visibility: visibility.into(),
            seen: Arc::default(),
            projected: Default::default(),
            dynamic: Vec::new(),
            listed_lights: Vec::new(),
            pass_lists: PassLists::default(),
            scene_lists: Default::default(),
            detail_density: level_details::DENSITY_DEFAULT,
            wind: 0.0,
            frame: 0,
            detectors: PlayerDetectors::new(detectors),
            pdas: Default::default(),
            hit_sound_lists: self.hit_sound_lists,
            body_events: Vec::new(),
            object_events: Vec::new(),
            creature_hits: Vec::new(),
            die_events: Vec::new(),
            script_items: None,
            script_player: None,
            difficulty: None,
            doors,
            physics,
            talk,
            bound_terrain: self.bound_terrain,
        };
        screen.torches_frame(0.0);
        screen.update_view();
        screen.sync_zone_lights();
        screen.lights_frame(0.0, false);
        // TODO(#365, sound-weather-ambient.md 4.3, disputed): whether a frame
        // draws the level, updating the player's sky visibility, before the
        // rule's first read is unestablished; we take that it does (the
        // level drawn under the loading image), so the first read sees the
        // first update's target rather than the initial 0.5.
        screen.objects_gathered();
        screen.attach_head_callbacks();
        screen.startup_animations = startup_animations;
        let shells: Vec<u16> = screen.physics.borrow().shell_objects().collect();
        screen.spawn_shells(&shells)?;
        Ok(screen)
    }
}

#[derive(Clone, Copy, Debug)]
struct XrStage {
    yaw: f32,
    anchor_pos: [f32; 3],
}

/// The level's camera from [`LevelScreen::camera`], the one source every
/// camera read goes through: the player's flat view, or while WebXR stereo
/// is active the 6DoF head anchored onto the player's eye
/// (`docs/architecture/vr.md` §Camera, movement and comfort).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelCamera {
    pub view: crate::core::movement::View,
    /// Horizontal facing, radians.
    pub yaw: f32,
    /// Pitch, radians, positive looking down.
    pub pitch: f32,
    /// The near plane away from walls (view-projection.md 3.1; WebXR's
    /// comfort near plane).
    pub near: f32,
    /// Whether a WebXR head drives it: the player's look input and
    /// scripted turns leave it alone.
    pub head_tracked: bool,
}

/// One frame's drawing camera from [`LevelScreen::frame_camera`]: the
/// stereo views' enclosing head while they exist, else the player's view.
struct FrameCamera {
    target: (u32, u32),
    eye: Vec3,
    forward: Vec3,
    up: Vec3,
    right: Vec3,
    fov_y_degrees: f32,
    view: Mat4,
    projection: Mat4,
    stereo: Option<crate::render::xr::StereoViews>,
}

fn rot_xz(yaw: f32, [x, z]: [f32; 2]) -> [f32; 2] {
    let (s, c) = yaw.sin_cos();
    [x * c + z * s, -x * s + z * c]
}

fn rot_y(yaw: f32, [x, y, z]: [f32; 3]) -> [f32; 3] {
    let (s, c) = yaw.sin_cos();
    [x * c + z * s, y, -x * s + z * c]
}

impl LevelScreen {
    /// Loads the new game's level at engine clock `now`: every stage of
    /// [`NewGameLoad`] at once.
    pub fn load(tree: &dyn Vfs, data: &GameData, now: u64) -> io::Result<Self> {
        let mut load = NewGameLoad::default();
        load.set_clock(now);
        for stage in Stage::ALL {
            load.run(stage, tree, data)?;
        }
        load.finish(now)
    }

    /// Places the player with its eye at `eye` (tests and debugging), and
    /// runs the camera pass and the lights from there (no time passes).
    pub fn set_camera(&mut self, eye: Vec3, angles: Angles) {
        let h = self
            .player
            .config
            .eye_height(self.player.body().box_index());
        self.player.place([eye[0], eye[1] - h, eye[2]], angles);
        self.xr_stage.set(None);
        self.update_view();
        self.lights_frame(0.0, false);
    }

    /// Leaves the objects out of the frames drawn (tests and comparisons);
    /// only before the world is shared with a presenter. Returns whether
    /// it could.
    pub fn hide_objects(&mut self) -> bool {
        Arc::get_mut(&mut self.world).is_some_and(|w| {
            w.objects.draws.clear();
            true
        })
    }

    pub fn world(&self) -> &Arc<LevelWorld> {
        &self.world
    }

    /// The level's collision world, for the player's body.
    pub fn collision(&self) -> &CollisionWorld {
        &self.collision
    }

    fn ensure_xr_stage(&self, head: crate::render::xr::Pose) -> XrStage {
        if let Some(stage) = self.xr_stage.get() {
            return stage;
        }
        let stage = XrStage {
            yaw: self.player.angles().yaw - head.horizontal_yaw(),
            anchor_pos: head.position,
        };
        self.xr_stage.set(Some(stage));
        stage
    }

    /// Sets or clears the player-configured VR standing eye height in metres
    /// (`[1.38, 2.00]`; `None` uses Marked One's `1.53 m` default). `PlayerBody`
    /// physics, collision boxes, and flat `Player::view()` stay untouched.
    pub fn set_xr_eye_height(&mut self, height: Option<f32>) {
        self.xr_eye_height = height
            .filter(|h| h.is_finite() && *h > 0.0)
            .map(|h| h.clamp(XR_MIN_EYE_HEIGHT, XR_MAX_EYE_HEIGHT));
    }

    /// Configured VR standing eye height override, if any.
    pub fn xr_eye_height(&self) -> Option<f32> {
        self.xr_eye_height
    }

    /// Sets the stereo XR world oversample factor (`[1.0, 2.0]`; values `< 1.0`
    /// or non-finite clamp/fall back to `1.0`).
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

    /// Base eye anchor for WebXR head tracking: starts from [`Player::base_eye`]
    /// (preserving `eye_feet` rising-step smoothing) and, when `xr_eye_height`
    /// is set, scales the posture's eye height proportionally while clamping
    /// crouch (`box 1`, `1.50 m`) and low crouch (`box 2`, `1.20 m`) at least
    /// `0.10 m` below the posture's collision box top (`1.40 m` / `1.10 m`).
    pub fn xr_base_eye(&self) -> Vec3 {
        let mut base = self.player.base_eye();
        if let Some(target_h) = self.xr_eye_height {
            let target_h = target_h.clamp(XR_MIN_EYE_HEIGHT, XR_MAX_EYE_HEIGHT);
            let box_idx = self.player.body().box_index();
            let standing_orig = self.player.config.eye_height(0);
            let posture_orig = self.player.config.eye_height(box_idx);
            if (target_h - standing_orig).abs() > 1e-5 && standing_orig > 1e-4 {
                let mut scaled = posture_orig * (target_h / standing_orig);
                if box_idx > 0 {
                    let box_h = 2.0 * self.player.config.body.boxes[box_idx][1];
                    scaled = scaled.min(box_h - XR_CROUCH_CEILING_MARGIN);
                }
                base[1] += scaled - posture_orig;
            }
        }
        base
    }

    fn xr_world_head(&self, head: crate::render::xr::Pose) -> crate::render::xr::Pose {
        let stage = self.ensure_xr_stage(head);
        let raw = [
            head.position[0] - stage.anchor_pos[0],
            head.position[1] - stage.anchor_pos[1],
            head.position[2] - stage.anchor_pos[2],
        ];
        let delta = if raw.iter().all(|c| c.is_finite()) {
            raw
        } else {
            [0.0; 3]
        };
        let base_eye = self.xr_base_eye();
        let offset = rot_y(stage.yaw, delta);
        let world_pos = [
            base_eye[0] + offset[0],
            base_eye[1] + offset[1],
            base_eye[2] + offset[2],
        ];
        crate::render::xr::Pose::from_feet_yaw(world_pos, stage.yaw).transform_pose(
            crate::render::xr::Pose {
                position: [0.0; 3],
                orientation: head.orientation,
            },
        )
    }

    /// The level's camera, the one source every camera read goes through:
    /// while WebXR stereo is active the 6DoF world-space head (bypassing
    /// desktop `cam_inert`, pitch clamp, zero-roll lock, walk bob and FoV
    /// zoom) at the stereo views' field of view, otherwise [`Player::view`]
    /// at the player's angles.
    pub fn camera(&self) -> LevelCamera {
        let Some((head, _)) = self.stereo_view.get() else {
            let angles = self.player.angles();
            return LevelCamera {
                view: self.player.view(),
                yaw: angles.yaw,
                pitch: angles.pitch,
                near: camera::NEAR,
                head_tracked: false,
            };
        };
        let world_head = self.xr_world_head(head);
        let fov_y_degrees = self
            .stereo_views()
            .map_or_else(|| self.player.view().fov_y_degrees, |s| s.fov_y_degrees);
        let direction = world_head.forward();
        LevelCamera {
            view: crate::core::movement::View {
                eye: world_head.position,
                direction,
                up: world_head.up(),
                fov_y_degrees,
            },
            yaw: world_head.horizontal_yaw(),
            pitch: (-direction[1].clamp(-1.0, 1.0)).asin(),
            near: crate::render::xr::XR_WORLD_NEAR,
            head_tracked: true,
        }
    }

    /// The camera a frame `width` × `height` draws from: the stereo views'
    /// enclosing head while they exist, else the player's view and
    /// [`LevelScreen::view_projection`].
    fn frame_camera(&self, width: u32, height: u32) -> FrameCamera {
        if let Some(s) = self.stereo_views() {
            return FrameCamera {
                target: s.target_size,
                eye: s.head.position,
                forward: s.head.forward(),
                up: s.head.up(),
                right: s.head.right(),
                fov_y_degrees: s.fov_y_degrees,
                view: s.view,
                projection: s.projection,
                stereo: Some(s),
            };
        }
        let (view, projection) = self.view_projection(width, height);
        let v = self.player.view();
        FrameCamera {
            target: crate::render::present::target_size(width, height, self.supersample),
            eye: v.eye,
            forward: v.direction,
            up: v.up,
            right: [view[0][0], view[1][0], view[2][0]],
            fov_y_degrees: v.fov_y_degrees,
            view,
            projection,
            stereo: None,
        }
    }

    /// Rotates the WebXR stage yaw by `delta_yaw` radians (e.g. `±π / 6` snap
    /// turn; `docs/architecture/vr.md` §Camera, movement and comfort), pivoting
    /// around the current head XZ so `world_head.position` never jumps.
    pub fn xr_snap_turn(&mut self, delta_yaw: f32) {
        if !delta_yaw.is_finite() || delta_yaw == 0.0 {
            return;
        }
        if let Some((head, _)) = self.stereo_view.get() {
            let mut stage = self.ensure_xr_stage(head);
            let offset = [
                head.position[0] - stage.anchor_pos[0],
                head.position[2] - stage.anchor_pos[2],
            ];
            let rotated_offset = rot_xz(-delta_yaw, offset);
            stage.anchor_pos[0] = head.position[0] - rotated_offset[0];
            stage.anchor_pos[2] = head.position[2] - rotated_offset[1];
            stage.yaw += delta_yaw;
            self.xr_stage.set(Some(stage));
            let world_head = self.xr_world_head(head);
            let pitch = (-world_head.forward()[1].clamp(-1.0, 1.0)).asin();
            self.player.sync_xr_yaw(world_head.horizontal_yaw(), pitch);
        } else {
            let a = self.player.angles();
            self.player.turn_camera(a.yaw + delta_yaw, a.pitch);
        }
    }

    /// Resets the WebXR head-tracking anchor (`XRReferenceSpace` `reset` event)
    /// so the next XR frame re-anchors the player's neutral head pose onto
    /// Marked One's current eye position and facing.
    pub fn xr_reanchor(&self) {
        self.xr_stage.set(None);
    }

    /// The environment at the camera at the clock's time of day
    /// (static-shading.md 9.2) and the near
    /// plane: 0.01 m while the cube of half-size 0.2 m around the eye meets
    /// a static collision triangle (view-projection.md 3.1; movable
    /// objects do not exist here).
    ///
    /// While a WebXR head drives the camera, also how far its near sphere
    /// in the level's collision geometry fades the view
    /// ([`crate::core::head_fade`]); flat play never fades.
    fn update_view(&mut self) {
        let LevelCamera {
            view,
            near,
            head_tracked,
            ..
        } = self.camera();
        let eye = view.eye;
        let (a, b, t) = self.weathers.bracket();
        self.environment = Environment::blend(a, b, t, &self.modifiers, eye, self.vis_distance);
        let c = camera::NEAR_CLEARANCE;
        let mut found = std::mem::take(&mut self.pass_lists.near_triangles);
        found.clear();
        self.collision.query(
            [eye[0] - c, eye[1] - c, eye[2] - c],
            [eye[0] + c, eye[1] + c, eye[2] + c],
            &mut found,
        );
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let close = found
            .iter()
            .any(|&t| geometry::box_intersects(eye, axes, [c; 3], &self.collision.corners(t)));
        self.near = if close { camera::NEAR_CLOSE } else { near };
        self.head_fade = if head_tracked {
            let body_eye = self.xr_base_eye();
            crate::core::head_fade::fade(&self.collision, body_eye, eye, &mut found)
        } else {
            0.0
        };
        self.pass_lists.near_triangles = found;
    }

    /// A frame at `now` with game time paused (a movie item's
    /// `pause_state`, level-loading.md section 2.3): the game clock stands
    /// still, nothing moves and the shaders' clock stands still (our
    /// reading: which clock the shaders use is not established, ogf.md
    /// section 10); input is not read. The sun's fade (sky.md 7.3) does
    /// not change either (our choice: the specs do not say what k_t is
    /// while game time is paused).
    pub fn paused(&mut self, now: u64) {
        self.paused_frame(now, true);
    }

    /// A paused frame at `now` whose world is covered (the menu over it,
    /// [`LevelScreen::covered_scene`]): as [`LevelScreen::paused`], without
    /// the detail pass (detail-objects.md 5.1).
    pub fn covered_paused(&mut self, now: u64) {
        self.paused_frame(now, false);
    }

    fn paused_frame(&mut self, now: u64, details: bool) {
        self.frame += 1;
        let elapsed = now.saturating_sub(self.last);
        self.shown += elapsed;
        self.last = now;
        self.clock.set_paused(true);
        self.clock.advance(elapsed);
        self.player.paused(now);
        // physics-world.md 2.2: `dt_f` is 0, so no step runs.
        self.physics.borrow_mut().frame(0.0, now);
        // The frame still draws its lights and glows; no time passes.
        self.lights_frame(0.0, details);
    }

    /// The level waits until `now` before it first shows (the platform
    /// preparing its world for the GPU, #184): no clock moves, as if it
    /// were made at `now`, but the placed effects' world clock: the wait is
    /// the rest of the load, which their first update receives
    /// (level-placed-effects.md section 5.3).
    pub fn wait(&mut self, now: u64) {
        self.frame += 1;
        let elapsed = now.saturating_sub(self.last);
        self.shown += elapsed;
        self.last = now;
        self.player.paused(now);
        if let Some(effects) = &mut self.effects {
            effects.advance(elapsed);
        }
    }

    /// One frame at `now` with this frame's `input`. The game clock
    /// advances by the real time since the previous frame, uncapped (our
    /// choice: the specs cap only the movement's and the display's frame
    /// times, player-movement.md 3.2).
    pub fn update(&mut self, now: u64, input: &Input) {
        self.frame += 1;
        let elapsed = now.saturating_sub(self.last);
        let dt = (elapsed as f32 / 1000.0).min(MAX_STEP);
        self.last = now;
        self.bullets_hand_over();
        // The previous frame's drawing gathers its objects after that
        // frame's sound rules (sound-weather-ambient.md 4.3): the player's
        // sky rays from where it ended, before this frame moves anything.
        tracing::trace_span!(target: "bench", "level.sky_rays")
            .in_scope(|| self.objects_gathered());
        self.frames += 1;
        self.frame_s = elapsed as f32 / 1000.0;
        // The previous frame's idle sound starts and stops were the sound
        // side's to play.
        self.zones.clear_events();
        self.clock.set_paused(false);
        self.clock.advance(elapsed);
        self.weathers
            .frame(self.clock.time_of_day(), self.clock.time_factor());
        self.deliver_portions();
        let view_camera = self.camera();
        if view_camera.head_tracked {
            self.player.sync_xr_yaw(view_camera.yaw, view_camera.pitch);
        }
        let player = self.player.state();
        self.wheel_frame(input);
        let (mut request, back) = self.controls.request(input, &player, dt);
        // weapon-firing.md 2.2: a `wpn_fire` press also clears the sprint
        // request (player-movement.md 4.3), from every input path.
        let weapon_actions = self.controls.fire_actions(input);
        request.fire |= weapon_actions.contains(&WeaponAction::FirePress);
        if view_camera.head_tracked {
            request.mouse = [0.0; 2];
            request.turn = [0.0; 2];
        }
        // player-state.md 4.3: the condition's limits for this frame's
        // movement; 4.4: a jump's cost; 4.1, 4.2: the conditions over the
        // game time this frame advanced, with the state the movement left.
        // weapon-states.md 8: `c` of the look, the active item's factor.
        if let Some(c) = &mut self.character {
            self.player.limits = c.movement_limits();
            self.player.control_inertia = c.control_inertion_factor();
        }
        let sprinted = self.player.state().flags.sprint;
        // The climbing states' clock is the footsteps' step clock
        // (climbing.md, conventions): the global clock.
        self.player.set_step_clock(self.global_ms as u32);
        // The shells of the objects destroyed last frame are gone before
        // this frame's physics.
        self.delete_destroyed_shells();
        // collision-damage.md 2.6: the marks and particles the contacts
        // queued run once, at this frame update (TODO(#1508, #1509): their
        // effects are unestablished); 2.1: the contact events of this
        // frame's steps measure from the camera as it stands.
        {
            let mut physics = self.physics.borrow_mut();
            drop(physics.run_queued());
            physics.set_camera(view_camera.view.eye);
        }
        // physics-shells.md 8.2: the objects' frame updates read their
        // shells before the frame's steps (physics-world.md 2.1).
        tracing::info_span!("engine.physics").in_scope(|| {
            tracing::trace_span!(target: "bench", "physics.shells_frame")
                .in_scope(|| self.shells_frame_update());
            // physics-world.md 2.1, 2.2: the physics world's steps on the
            // movement's display frame time, each with the movement step it
            // meets (the player's body is one of its objects,
            // physics-contacts.md 5; our order, docs/architecture/simulation.md).
            tracing::trace_span!(target: "bench", "physics.player_and_world").in_scope(|| {
                let mut physics = self.physics.borrow_mut();
                self.player
                    .frame_with(&self.collision, now, &request, &mut physics.steps(now));
                physics.end_frame();
                // The leaves where their shells hold them.
                self.doors.sync(&physics);
            });
            // use-action.md 2.1, 2.2: the crosshair's pick and the player's
            // record of it (the HUD's pick and the player's update, in an
            // order that is unestablished: ours, after the physics steps); the
            // talk's character under the crosshair is the record's.
            tracing::trace_span!(target: "bench", "physics.crosshair").in_scope(|| {
                self.update_crosshair(now);
                let character = (self.crosshair.object).filter(|o| o.character);
                self.talk.set_picked(character.map(|o| o.id));
                // use-action.md 1.2: the press while the player character is alive
                // (while it talks the talk screen takes the input); 3: the use
                // action on the object under the crosshair, whatever it is, is the
                // scripts' (script API M 6.3: its use callback, use-action.md 4;
                // the door scheme's, 4.1), which offer a living character the talk
                // (6.2; script API R 4.2).
                let health = (self.character.as_ref()).map_or(0.0, |c| c.conditions.health);
                if self.controls.use_pressed(input)
                    && health > 0.0
                    && let Some(id) = self.crosshair.id()
                {
                    self.used = Some(id);
                }
                self.fall_hit();
            });
        });
        // weapon-states.md 5.1: after the player's movement update, a
        // change of its sprint flag is told to the item in the active slot.
        let sprint = self.player.state().flags.sprint;
        let (time_global, random) = (self.global_ms as u32, &self.random);
        let crt = &self.dispersion.crt;
        if sprint != sprinted
            && let Some(c) = &mut self.character
        {
            c.inventory
                .sprint_changed(time_global, sprint, &mut || random.next_k(), &mut || {
                    crt.next_k()
                });
        }
        self.slot_frame(input);
        self.dispersion_frame();
        let fire = self.fire_frame();
        self.weapon_frame(&weapon_actions, fire);
        self.aim_frame();
        let mut launches = Vec::new();
        if let Some(c) = &mut self.character {
            if self.player.jump_started() {
                c.jump();
            }
            let was_alive = c.conditions.alive();
            let f = self.player.state().flags;
            c.update(
                self.clock.time(),
                Activity {
                    moving: f.forward || f.back || f.left || f.right,
                    runs: self.player.state_runs(),
                    sprints: f.sprint,
                },
            );
            // weapon-states.md 3.2: the client updates of the player's
            // weapons, after its scheduled update (the pass over the game's
            // objects; our order).
            // shot-effects.md 3.1, hud-first-person-model.md 2: the
            // player's scheduled update sets the first-person flag of the
            // item in the active slot. The player
            // is always the current view object, on its first-person
            // camera. TODO(#1762): not while in a holder.
            c.inventory.set_first_person(true);
            let (random, crt) = (&self.random, &self.dispersion.crt);
            (c.inventory).update_weapons(
                time_global,
                sprint,
                fire,
                &mut || random.next_k(),
                &mut || crt.next_k(),
            );
            // weapon-reloading.md 4.3: the boxes returned rounds make.
            self.boxes_made.extend(c.inventory.take_boxes_made());
            // throwing-hands.md 4: the throwables' client updates, after
            // the weapons'.
            let throws = c.inventory.update_throwables();
            for event in throws {
                match event {
                    // 5.1: the held object made and come to its throwable
                    // (event 1) at once (our choice).
                    ThrowEvent::SpawnHeld { throwable, section } => {
                        let id = match self.simulation.borrow_mut().simulation.as_mut() {
                            Some(s) => s.take_id(),
                            None => free_id(&c.inventory, self.thrown.objects()),
                        };
                        match id {
                            Ok(id) => {
                                c.inventory.held_arrived(throwable, id);
                                self.thrown.held_made(id, &section);
                            }
                            Err(e) => {
                                self.fatal.get_or_insert(e.to_string());
                            }
                        }
                    }
                    // physics-throwing.md 3: the held object leaves its
                    // throwable and flies, below.
                    ThrowEvent::Launched(launch) => launches.push(launch),
                    // TODO(#141): `snd_checkout` (S18).
                    ThrowEvent::Checkout { .. } => {}
                    ThrowEvent::Destroyed { id } => {
                        let frame = self.frame;
                        self.log
                            .push(format!("Destroying local grenade[{id}][{frame}]"));
                    }
                }
            }
            // What the shots handed on.
            for effect in c.inventory.take_fire_effects() {
                match effect {
                    // TODO(#142): the hud section's sounds (S19).
                    FireEffect::Sound(_) | FireEffect::SoundStopped(_) => {}
                    // TODO(#142): the knife's strike sound (S19).
                    FireEffect::StrikeSound { .. } => {}
                    // weapon-recoil.md 3: the shot effect found in the
                    // player's manager, or made and added; its deltas
                    // moved into the first-person camera (6).
                    FireEffect::Shot(Some(kick)) => {
                        let seed = self.recoil.seed;
                        let player = &mut self.player;
                        let effect = self.camera_effects.find_or_add(recoil::SHOT_EFFECT, || {
                            PlayerCameraEffect::Shot(ShotEffect::new(kick.values))
                        });
                        if let Some(effect) = effect.shot() {
                            effect.player_shot(&kick, seed, &mut |dv, dh| {
                                player.move_into_camera(dv, dh)
                            });
                        }
                    }
                    FireEffect::Shot(None) => {}
                    // weapon-recoil.md 7.
                    FireEffect::FiringStopped => {
                        let effect = self.camera_effects.find_mut(recoil::SHOT_EFFECT);
                        if let Some(effect) = effect.and_then(PlayerCameraEffect::shot) {
                            effect.firing_stopped();
                        }
                    }
                    FireEffect::Hidden => {
                        let effect = self.camera_effects.find_mut(recoil::SHOT_EFFECT);
                        if let Some(e) = effect.and_then(PlayerCameraEffect::shot)
                            && e.active
                            && e.mode
                        {
                            self.player.move_into_camera(e.dv, e.dh);
                        }
                        self.camera_effects.remove(recoil::SHOT_EFFECT);
                    }
                    // bullet-flight.md 1.2: made in this frame.
                    FireEffect::Bullet(b) => {
                        if let Some(flight) = &mut self.bullets.flight {
                            flight.fire(b, self.frame);
                        }
                    }
                }
            }
            // The player dies (sound-player-body.md 6: believed once, as
            // health reaches 0); death itself is out of scope (#248).
            if was_alive && !c.conditions.alive() {
                let pick = usize::from(c.random.rand15()) % DEATHS;
                let feet = self.player.state().position;
                self.body_events.push(BodyEvent::Death { pick, feet });
                // Script API O 4, id 8: no hit names its hitter, so no
                // killer.
                (self.object_events).push((c.owner.id, ObjectEvent::Death { killer: None }));
            }
        }
        // physics-throwing.md 3 – 5: the held objects released fly; the
        // thrown objects' scheduled updates.
        for launch in launches {
            self.launch_thrown(launch);
        }
        self.thrown_frame(self.global_ms as u32);
        self.first_person_frame();
        self.shot_effects_frame();
        self.back |= back;
        tracing::info_span!("engine.simulation").in_scope(|| self.simulate());
        // The player's torches (torch.md 4, 6, 8, 15.3) after the
        // movement, aimed by this frame's camera.
        self.torches.take_sounds();
        // The previous frame's detector sounds were the sound side's.
        self.detectors.take_sounds();
        let alive = self
            .character
            .as_ref()
            .is_some_and(|c| c.conditions.alive());
        if let Some(c) = &mut self.character {
            let (lights, glows) = (&mut self.lights.lights, &mut self.lights.glows);
            self.torches.sync(c, lights, glows);
            if self.controls.torch_pressed(input) {
                self.torches.torch_command(alive, lights, glows);
            }
            if self.controls.night_vision_pressed(input) {
                self.torches.night_vision_command(alive, c);
            }
        }
        self.torches_frame(elapsed as f32 / 1000.0);
        // The lamps' frame updates (hanging-lamps.md 4) on the global clock.
        self.lights
            .lamps_frame(self.global_ms as f32 / 1000.0, elapsed as f32 / 1000.0);
        // motion-playback.md 4.1: the objects' tracks updates on
        // `time_global()`, the global clock, then their poses, the
        // traders' heads turned toward the player (head-bone-turning.md
        // 3.1: the controlled object).
        tracing::info_span!("engine.poses").in_scope(|| {
            self.motions.controlled = Some(self.player.state().position);
            self.motions.update(crate::core::motion_playback::Clock {
                time_global: self.global_ms as u32,
                frame: self.frame as u32,
            });
            // Their notifications reach the traders' motion channels, whose
            // check follows (scripted-motion-channels.md 4.1).
            // The stalkers' are their next motion update's
            // (stalker-motions.md 3.5).
            let notified = self.motions.take_notifications();
            self.stalker_motions.tracks_updated(notified);
            self.monster_motions.tracks_updated(notified);
            (self.motion_channels).tracks_updated(notified);
            // character-items.md 8.5: the attached items placed as their
            // holders' bones were computed.
            self.place_attached_items();
        });
        // The placed effects on the world clock, which is the global clock
        // (autosave-timing.md 1, sound-weather-ambient.md 3.1): it stands
        // still while the pause is on (the menu, a `pause_state on` intro
        // item, the hidden page), when the app runs no update but
        // [`LevelScreen::paused`] or none at all, so the elapsed time here is
        // the global clock's.
        // The zones' updates and one scheduler pass over the effect
        // objects, zones and artefacts, on the same clock
        // (zone-idle-effects.md 6, autosave-timing.md 2.3.2).
        tracing::info_span!("engine.particles").in_scope(|| {
            let simulation_eye = self.camera().view.eye;
            if let Some(effects) = &mut self.effects {
                let eye = simulation_eye;
                effects.begin_frame(elapsed);
                let s = self.player.state();
                let player = self.character.as_ref().map(|c| Target {
                    position: s.position,
                    // TODO(#684, env 4.2, 10): the radius of the item in the
                    // active slot is unestablished; only the model's counts.
                    radius: self.player_sphere.1,
                    alive: c.conditions.alive(),
                    speed: geometry::length(s.velocity),
                });
                let frame = crate::core::zones::Frame {
                    clock: effects.clock(),
                    elapsed: elapsed as u32,
                    camera: eye,
                    colours: self.lights.animations(),
                    player,
                };
                // The artefacts' client updates in the same pass over the
                // objects and their scheduled updates in the scheduler's
                // (artefact-idle-effects.md 6).
                // autosave-timing.md 2.3: the schedule in the same pass.
                let simulation = self.simulation.borrow().simulation.is_some();
                let autosave = (self.autosave.as_mut()).map(|schedule| AutosaveTask {
                    schedule,
                    simulation,
                });
                if let Err(e) = (self.zones).frame(&frame, effects, &mut self.artefacts, autosave) {
                    self.fatal.get_or_insert(e);
                }
                // The player's detectors (sound-detector.md 3 – 5) in the same
                // pass over the objects and the scheduler's after it, on the
                // same clock, following the inventory as it stands.
                let feet = self.player.state().position;
                if let Some(c) = &self.character {
                    self.detectors.sync(c, feet);
                }
                self.detectors
                    .frame(effects.clock(), elapsed as u32, feet, eye, &self.zones);
            }
            self.zone_hits();
            // The idle lights of zones updated or created this frame.
            self.sync_zone_lights();
        });
        // sky.md 7.3, k_t from the game clock.
        let (a, b, t) = self.weathers.bracket_indices();
        self.sun_fade.frame(
            sky::flares_in_effect(a, b, t),
            &self.world.flares,
            dt,
            self.clock.time_factor(),
        );
        self.update_view();
        self.lights_frame(elapsed as f32 / 1000.0, true);
        // The leaves where their shells now hold them, for the next
        // frame's pick.
        self.doors.sync(&self.physics.borrow());
        self.bullets_frame();
    }

    /// The player's transform (sound-weather-ambient.md 4.3): at its feet,
    /// turned about y by the body's heading so that the model's +z points
    /// along it (player-movement.md 7: the heading turns about y only).
    /// TODO(#365): the specs do not give the actor's transform in
    /// first-person view; this is our reading.
    fn player_transform(&self) -> volya_engine_formats::model::Mat4 {
        let feet = self.player.state().position;
        volya_engine_formats::model::transform(feet, [0.0, -self.player.heading(), 0.0])
    }

    /// The origin of the player's sky rays (sound-weather-ambient.md 4.3):
    /// its transform applied to its model's sphere centre *C*, raised by
    /// 0.3 *R*.
    pub fn sky_ray_origin(&self) -> Vec3 {
        let (c, r) = self.player_sphere;
        let c = volya_engine_formats::model::transform_point(&self.player_transform(), c);
        object_light::ray_origin(c, r)
    }

    /// The drawing of the current frame gathers the level's objects
    /// (sound-weather-ambient.md 4.3): the player's sky visibility is
    /// updated, at most once per frame, from [`Self::sky_ray_origin`]
    /// against the static collision.
    fn objects_gathered(&mut self) {
        let origin = self.sky_ray_origin();
        self.sky_visibility
            .update(self.frames, &self.collision, origin, self.frame_s);
    }

    /// The player's sky visibility as the current frame's rules read it
    /// (sound-weather-ambient.md 4.3): the frame's smoothing step applied
    /// if it has not run, no rays cast.
    pub fn read_sky_visibility(&mut self) -> f32 {
        self.sky_visibility.read(self.frames, self.frame_s)
    }

    /// The player's sky visibility: its latest value and target.
    pub fn sky_visibility(&self) -> (f32, f32) {
        (self.sky_visibility.value(), self.sky_visibility.target())
    }

    /// The player's torches placed and coloured for a frame of `dt`
    /// seconds (torch.md 7), the torch bytes kept (9).
    fn torches_frame(&mut self, dt: f32) {
        if let Some(c) = &mut self.character {
            self.torches
                .sync(c, &mut self.lights.lights, &mut self.lights.glows);
        }
        let LevelCamera {
            view, yaw, pitch, ..
        } = self.camera();
        let aim = crate::core::torch::Aim { yaw, pitch };
        let (animations, lights, glows) = self.lights.parts_mut();
        self.torches.frame(
            self.player.state().position,
            aim,
            view.eye,
            dt,
            self.global_ms as f32 / 1000.0,
            animations,
            lights,
            glows,
        );
    }

    /// A hit on the player character (player-hits.md section 4,
    /// sound-player-body.md section 3), at once: its sound is picked
    /// (S17 3 items 1 – 3) and left for the sound side, the movement takes
    /// its sprint cancel and slowdown (PS-1 4.1), and the character the
    /// rest (4.2 – 4.6). An error (also left as the level's fatal error)
    /// where the worn outfit's bone table names a bone the model lacks.
    pub fn hit(&mut self, hit: Hit) -> io::Result<()> {
        let c = (self.character.as_mut()).ok_or_else(|| invalid("no player character"))?;
        let alive = c.conditions.alive();
        let n = self.hit_sound_lists[hit.kind.index()];
        if n > 0 && hit.kind != HitType::TELEPATIC {
            let pick = usize::from(c.random.rand15()) % n;
            let s = self.player.state();
            let h = self.player.config.eye_height(s.posture);
            let eye = [s.position[0], s.position[1] + h, s.position[2]];
            self.body_events.push(BodyEvent::Hit {
                kind: hit.kind,
                power: hit.power,
                pick: Some(pick),
                alive,
                eye,
            });
        }
        let m = HitMovement::of(hit.kind, hit.power);
        self.player.hit(m.cancels_sprint, m.slowdown);
        c.hit(&hit).inspect_err(|e| {
            self.fatal.get_or_insert(e.to_string());
        })
    }

    /// The fall hit of the frame's movement update (environment-hits.md
    /// 3.2): while the player is alive, its damage fraction as the power,
    /// type `radiation` on deadly ground and `strike` otherwise. The hit
    /// event's round trip is unestablished (`env` 2, 10): it arrives at
    /// once. TODO(#702): its bone, direction and cause from the physics
    /// contact; it has no bone.
    fn fall_hit(&mut self) {
        let Some(d) = self.player.damage() else {
            return;
        };
        if !self
            .character
            .as_ref()
            .is_some_and(|c| c.conditions.alive())
        {
            return;
        }
        let kind = if d.deadly {
            HitType::RADIATION
        } else {
            HitType::STRIKE
        };
        let _ = self.hit(Hit {
            kind,
            power: d.fraction,
            bone: None,
            armour_piercing: 0.0,
        });
    }

    /// The zones' effects on the player this frame (environment-hits.md
    /// 6), in order: a bald or burning fuzz zone's three direction draws
    /// from the shared generator (6.1 item 1), then its hit, at once (the
    /// round trip, `env` 2, is unestablished). TODO(#701): the hits'
    /// directions and impulses act through the physics.
    fn zone_hits(&mut self) {
        for e in self.zones.take_player_effects() {
            let Some(c) = &mut self.character else {
                return;
            };
            if e.draws_direction {
                for _ in 0..3 {
                    c.random.rand15();
                }
            }
            if let Some(hit) = e.hit {
                let _ = self.hit(hit);
            }
        }
    }

    /// The console's physics values before a frame (physics-world.md 2.3,
    /// 2.4), with the display frame time as it stands.
    pub fn set_physics_settings(&mut self, settings: PhysicsSettings) {
        let dt_f = self.player.frame_time();
        self.physics.borrow_mut().follow(settings, dt_f);
    }

    /// The stalkers' bodies of a frame of their movement
    /// (character-bodies.md), the configuration `system`.
    pub fn stalker_bodies<'a>(&'a mut self, system: &'a Config) -> FrameBodies<'a> {
        let player = placed(self.player.body());
        FrameBodies::new(
            &mut self.creature_bodies,
            system,
            Arc::clone(&self.collision),
            &self.physics,
            Some(player),
        )
    }

    /// What the stalkers' movements keep across their bodies.
    pub fn creature_bodies(&self) -> &CreatureBodies {
        &self.creature_bodies
    }

    /// The physics world (physics-world.md).
    pub fn physics(&self) -> std::cell::Ref<'_, LevelPhysics> {
        self.physics.borrow()
    }

    /// The physics world, to change (tests: what the scripts' members
    /// would ask of it).
    pub fn physics_mut(&self) -> std::cell::RefMut<'_, LevelPhysics> {
        self.physics.borrow_mut()
    }

    /// The physics timers since last taken (physics-world.md 6).
    pub fn take_physics_timers(&mut self) -> Timers {
        self.physics.borrow_mut().take_timers()
    }

    /// Stalker `id`'s `hit_probability_factor` as it comes online
    /// (bullet-flight.md 4.4 step 1).
    pub fn set_hit_probability_factor(&mut self, id: u16, factor: f32) {
        self.bullets.factors.insert(id, factor);
    }

    /// `g_game_difficulty` is `name` (player-hits.md 3 items 1, 2): the
    /// character's immunities and hit probability (bullet-flight.md 4.4)
    /// are read again when it changes; a missing immunity section is
    /// fatal.
    pub fn set_difficulty(&mut self, name: &str) {
        if self.difficulty.as_deref() == Some(name) {
            return;
        }
        self.difficulty = Some(name.to_owned());
        if let Some(c) = &mut self.character
            && let Err(e) = c.set_difficulty(name)
        {
            self.fatal.get_or_insert(e.to_string());
        }
    }

    /// The body sounds' events of the hits and death since last taken.
    pub fn take_body_events(&mut self) -> Vec<BodyEvent> {
        std::mem::take(&mut self.body_events)
    }

    /// What the body sounds' per-update rules read (sound-player-body.md
    /// 4): the limping state, whether the player is alive and the total
    /// bleeding.
    pub fn body_state(&self) -> BodyState {
        self.character.as_ref().map_or(
            BodyState {
                limping: false,
                alive: true,
                bleeding: 0.0,
            },
            |c| BodyState {
                limping: c.conditions.limping,
                alive: c.conditions.alive(),
                bleeding: c.conditions.total_bleeding(),
            },
        )
    }

    /// The player's torches.
    pub fn torches(&self) -> &PlayerTorches {
        &self.torches
    }

    /// What the touch Torch and Night vision buttons show
    /// ([`PlayerTorches::buttons`]): both hidden while the player can't use
    /// the commands (health 0, torch.md 8).
    pub fn torch_buttons(&self) -> (Option<bool>, Option<bool>) {
        match &self.character {
            Some(c) if c.conditions.alive() => self.torches.buttons(c),
            _ => (None, None),
        }
    }

    /// This frame's night-vision sound commands, taken (the app plays them
    /// on the level's sounds, torch.md 14).
    pub fn take_torch_sounds(&mut self) -> Vec<TorchSound> {
        self.torches.take_sounds()
    }

    /// The collide sounds the contacts started this frame, taken (the app
    /// plays them on the level's pair sounds, collision-damage.md 2.3).
    pub fn take_contact_sounds(&mut self) -> Vec<ContactSound> {
        self.physics.borrow_mut().take_contact_sounds()
    }

    /// The doors under the door scheme and the player's hint.
    pub fn doors(&self) -> &LevelDoors {
        &self.doors
    }

    /// The usable parts' hint texts the scripts hold (script API P 8, in
    /// the scripts' Windows-1251; hud-pickup-hint.md 1.4), for the
    /// player's hint, when they changed.
    pub fn set_tip_texts(&mut self, texts: &BTreeMap<u16, Vec<u8>>) {
        use volya_engine_formats::cp1251;
        let same = texts.len() == self.tip_texts.len()
            && (texts.iter().zip(&self.tip_texts))
                .all(|((a, t), (b, u))| a == b && cp1251::decode(t) == *u);
        if !same {
            self.tip_texts = (texts.iter())
                .map(|(&id, t)| (id, cp1251::decode(t)))
                .collect();
        }
    }

    /// The crosshair record (use-action.md 2.2).
    pub fn crosshair(&self) -> &CrosshairRecord {
        &self.crosshair
    }

    /// This frame's pick and its ray (use-action.md 2.1); none before the
    /// first.
    pub fn crosshair_pick(&self) -> Option<&crosshair::PickRay> {
        self.crosshair_pick.as_ref()
    }

    /// The character the HUD's crosshair takes its colour from
    /// (hud-crosshair.md 4): the pick's object, at any distance, when it
    /// is a stalker or a trader (living, not a monster, an inventory
    /// owner) online with health above 0 (its record's; a trader's record
    /// has none: alive, as the talk takes it).
    pub fn crosshair_character(&self) -> Option<u16> {
        let id = self.crosshair_pick.as_ref()?.pick.object?;
        let &k = self.instances.get(&id)?;
        let kind = self.world.objects.instances[k].kind;
        if !matches!(kind, record::Kind::Stalker | record::Kind::Trader) {
            return None;
        }
        let shared = self.simulation.borrow();
        let o = shared
            .simulation
            .as_ref()?
            .object(id)
            .filter(|o| o.online)?;
        let health = o.record.object.creature().map_or(1.0, |c| c.health);
        (health > 0.0).then_some(id)
    }

    /// The engine's frame number: one per update, paused or not.
    pub fn frame_number(&self) -> u64 {
        self.frame
    }

    /// The display frame time `dt_f` of the latest frame, s
    /// (player-movement.md 3.2).
    pub fn display_frame_time(&self) -> f32 {
        self.player.frame_time()
    }

    /// The player's hint (hud-pickup-hint.md 1), as the player's update
    /// last chose it.
    pub fn hint(&self) -> Option<&PlayerHint> {
        self.player_hint.as_ref()
    }

    /// The player's hint for the crosshair record's object
    /// (hud-pickup-hint.md 1.3), in single play (1.2; the player is in
    /// no holder here, TODO(#1057)). A living kind's health is its
    /// record's (a trader's record has none: alive, as the talk takes
    /// it).
    fn choose_hint(&self) -> Option<PlayerHint> {
        let id = self.crosshair.id();
        let kind = id.map(|id| {
            let Some(&k) = self.instances.get(&id) else {
                return HintKind::Other;
            };
            let i = &self.world.objects.instances[k];
            let shared = self.simulation.borrow();
            let record = (shared.simulation.as_ref())
                .and_then(|s| s.object(id))
                .map(|o| &o.record);
            let section = record.map_or("", |r| r.header.section.as_str());
            let health = record
                .and_then(|r| r.object.creature())
                .map_or(1.0, |c| c.health);
            self.hint_config
                .kind(i.kind, &i.class_id, section, &i.visual, health)
        });
        let tip = id
            .and_then(|id| self.tip_texts.get(&id))
            .map(String::as_str);
        player_hint::choose(kind, tip)
    }

    /// Whether the use action has something to act on that the player
    /// sees: a hint, or a character under the crosshair (use-action.md 3
    /// step 7), for the touch controls' use button.
    pub fn usable(&self) -> bool {
        self.hint().is_some() || self.crosshair.object.is_some_and(|o| o.character)
    }

    /// The characters' skeleton forms (glows.md 5.1: stalkers, traders and
    /// monsters online, by their models' bone shapes as last posed; the
    /// player's by its model at rest where its transform places it, as the
    /// bullets meet it) given to the scripts' level queries for the frame.
    pub fn update_object_forms(&mut self) {
        let player_transform = self.player_transform();
        let shared = self.simulation.borrow();
        let sim = shared.simulation.as_ref();
        let online = |id: u16| {
            id != crate::core::simulation::ACTOR_ID
                && sim.and_then(|s| s.object(id)).is_none_or(|o| o.online)
        };
        let world = &self.world.objects;
        let mut forms = self.object_forms.borrow_mut();
        forms.clear();
        for (k, i) in world.instances.iter().enumerate() {
            if !is_character(i.kind) || !online(i.id) {
                continue;
            }
            let Some(placement) = self.placements[k] else {
                continue;
            };
            let model = &world.models[i.model];
            let h = &model.header;
            let poses = self.motions.bone_poses(k);
            let shapes = (0..model.bone_count())
                .filter_map(|b| {
                    let shape = model.bone_shape(b)?;
                    let bone = poses.and_then(|p| p.get(b).copied());
                    let bone = bone.unwrap_or_else(|| model.bind(b));
                    Some(PickShape::of_bone(shape, &bone, &placement))
                })
                .collect();
            forms.push(crosshair::ObjectForm {
                id: i.id,
                centre: model_math::transform_point(&placement, h.sphere_centre),
                radius: h.sphere_radius,
                shapes,
            });
        }
        if let (Some(c), Some((model, _))) = (&self.character, self.player_model.as_deref()) {
            let x = &player_transform;
            let shapes = (0..model.bone_count())
                .filter_map(|b| Some(PickShape::of_bone(model.bone_shape(b)?, &model.bind(b), x)))
                .collect();
            let h = &model.header;
            forms.push(crosshair::ObjectForm {
                id: c.owner.id,
                centre: model_math::transform_point(x, h.sphere_centre),
                radius: h.sphere_radius,
                shapes,
            });
        }
    }

    /// The crosshair's pick (use-action.md 2.1) from the player's view
    /// against the level mesh and the online objects other than the
    /// player, and the crosshair record from it (2.2) at engine clock
    /// `now`. The objects are those with a physics shell, by their shell's
    /// boxes, and the characters (stalkers, traders, monsters), by their
    /// models' bone shapes in the current pose ([`crosshair`]); which
    /// other objects have a collision form the pick meets is TODO(#1114).
    fn update_crosshair(&mut self, now: u64) {
        let view = self.camera().view;
        let length = crosshair::RAY_LENGTH * self.environment.far_plane;
        let mesh_dist =
            crosshair::pick_mesh_distance(&self.collision, view.eye, view.direction, length);
        let mut pick = crosshair::Pick {
            object: None,
            distance: mesh_dist,
        };
        let shared = self.simulation.borrow();
        let sim = shared.simulation.as_ref();
        let online = |id: u16| {
            id != crate::core::simulation::ACTOR_ID
                && sim.and_then(|s| s.object(id)).is_none_or(|o| o.online)
        };
        self.physics
            .borrow()
            .pick_ray(view.eye, view.direction, online, &mut pick);
        let world = &self.world.objects;
        for (k, i) in world.instances.iter().enumerate() {
            if !is_character(i.kind) || !online(i.id) {
                continue;
            }
            let Some(placement) = self.placements[k] else {
                continue;
            };
            let model = &world.models[i.model];
            let h = &model.header;
            let c = model_math::transform_point(&placement, h.sphere_centre);
            if crosshair::ray_sphere(view.eye, view.direction, c, h.sphere_radius).is_none() {
                continue;
            }
            let poses = self.motions.bone_poses(k);
            let mut min_d: Option<f32> = None;
            for b in 0..model.bone_count() {
                let Some(shape) = model.bone_shape(b) else {
                    continue;
                };
                let bone = poses.and_then(|p| p.get(b).copied());
                let bone = bone.unwrap_or_else(|| model.bind(b));
                if let Some(d) =
                    PickShape::of_bone(shape, &bone, &placement).ray(view.eye, view.direction)
                    && min_d.is_none_or(|m| d < m)
                {
                    min_d = Some(d);
                }
            }
            if let Some(d) = min_d.filter(|&d| d < pick.distance) {
                pick = crosshair::Pick {
                    object: Some(i.id),
                    distance: d,
                };
            }
        }
        drop(shared);
        pick.distance = pick.distance.max(crosshair::NEAREST);
        self.crosshair_pick = Some(crosshair::PickRay {
            eye: view.eye,
            direction: view.direction,
            pick,
        });
        let instances = &self.instances;
        let character =
            |id: u16| (instances.get(&id)).is_some_and(|&k| is_character(world.instances[k].kind));
        self.crosshair.update(&pick, self.take_dist, now, character);
        // hud-pickup-hint.md 1.2: right after the record.
        self.player_hint = self.choose_hint();
    }

    /// The bullets' hand-over (bullet-flight.md 2.1 step 1), at the start
    /// of the level's frame update: the contacts recorded by the previous
    /// update, in the order recorded, make their effects and hits
    /// (bullet-impacts.md 3).
    fn bullets_hand_over(&mut self) {
        self.impact_effects_frame();
        let Some(flight) = &mut self.bullets.flight else {
            return;
        };
        let contacts = flight.hand_over();
        // The copy the frames' tracers are drawn from (bullet-tracers.md
        // 3).
        tracers::copy(flight.bullets(), &mut self.bullets.copy);
        for contact in &contacts {
            self.bullet_contact(contact);
        }
    }

    /// One handed-over contact (bullet-impacts.md 3): its effects (4),
    /// then an object contact's hit (5). In single play every object
    /// contact makes its own hit (2.10).
    fn bullet_contact(&mut self, contact: &Contact) {
        let Some(level) = &self.bullets.impacts else {
            return;
        };
        let object = match contact.struck {
            Struck::Object { id, .. } => Some(id),
            Struck::Triangle(_) => None,
        };
        // TODO(#1727): a contact whose object no longer exists at the
        // hand-over is not stated; ours makes nothing.
        if let Some(id) = object {
            let shared = self.simulation.borrow();
            let sim = shared.simulation.as_ref();
            if sim.is_some_and(|s| s.object(id).is_none()) {
                return;
            }
        }
        // 4.2: the object the level is controlled through, the player
        // (believed), makes no effects. Its game record's flag that shows
        // nothing (meaning unestablished) is believed never set in single
        // play.
        if object != Some(crate::core::simulation::ACTOR_ID) {
            let materials = self.collision.materials();
            let pair = match level.material(contact.bullet.made.material) {
                Some(m) => match level.pairs.table.pair(m, contact.material) {
                    Ok(pair) => pair,
                    // material-pairs.md 5: an index past the materials is
                    // fatal.
                    Err(e) => {
                        self.fatal.get_or_insert(e);
                        return;
                    }
                },
                None => None,
            };
            let pair = pair.and_then(|k| {
                let lists = level.pairs.lists.get(k)?;
                Some(impacts::Pair {
                    index: k,
                    lists: ContactPairLists {
                        marks: lists.marks.len(),
                        sounds: lists.collide.len(),
                        particles: lists.particles.len(),
                    },
                    particles: &lists.particles,
                })
            });
            let dynamic = (materials.get(contact.material as usize))
                .is_some_and(|m| m.has(volya_engine_formats::gamemtl::DYNAMIC));
            let random = &self.random;
            let effects = impacts::effects(contact, pair, dynamic, &level.settings, &mut || {
                random.next_k()
            });
            // TODO(#1509): the static surface mark on a level triangle;
            // TODO(#1845): the mark on an object's skeletal model.
            let _ = effects.mark;
            self.bullets.sounds.extend(effects.sound);
            (self.bullets.starting).extend(effects.particles.into_iter().chain(effects.explosion));
        }
        // 5.
        let Some(hit) = impacts::hit(contact) else {
            return;
        };
        if hit.target == crate::core::simulation::ACTOR_ID {
            // player-hits.md: its type, power, bone and armour piercing; the
            // player clears the aimed flag (bullet-flight.md 6). The hit
            // event's round trip is unestablished (`env` 2): it arrives at
            // once. TODO(#701): its direction, position and impulse act
            // through the physics.
            let Ok(kind) = HitType::new(u32::from(hit.hit_type)) else {
                return;
            };
            let _ = self.hit(Hit {
                kind,
                power: hit.power,
                bone: Some(hit.bone),
                armour_piercing: hit.armour_piercing,
            });
        }
        // The hit event (`env` 2) arriving at another creature is handed to
        // its hit handling (creature-hits.md 3) with the aimed flag
        // (bullet-flight.md 6). TODO(#1852): the position in the hit bone's
        // frame (5.2), which only the physics takes. TODO(#990): a hit's
        // impulse on a physics shell (PH-9).
        else if let Ok(kind) = HitType::new(u32::from(hit.hit_type)) {
            self.send_creature_hit(crate::core::creature_hits::HitEvent {
                target: hit.target,
                hitter: hit.hitter,
                weapon: hit.weapon,
                kind,
                power: hit.power,
                bone: Some(hit.bone),
                direction: hit.direction,
                position: hit.point,
                impulse: hit.impulse,
                armour_piercing: hit.armour_piercing,
                aimed: hit.aimed,
            });
        }
    }

    /// The player's weapons' shot effects (shot-effects.md): the steps
    /// their client updates queued this frame, then the draw step of the
    /// weapon in the hands, which the first-person step draws each frame
    /// while its first-person flag is set (hud-first-person-model.md 5.1,
    /// 5.2); the effects of weapons that left the inventory end as going
    /// offline (8). An effect name the library lacks is fatal.
    /// A weapon's first-person points use its model's transform *H* as its
    /// last placement left it (hud-first-person-model.md 4.1) and its fire
    /// bone as the model was last posed (its bind matrix before it plays a
    /// motion); our order: the bones of the previous frame's tracks update,
    /// the poses following the shot effects in the frame.
    // The weapons' own transforms (weapon-attachment.md 5.1: the update
    // runs before the points) are the player's model's at rest, as its body
    // is not drawn. TODO(#1892): a dropped weapon's effects end with it
    // here.
    fn shot_effects_frame(&mut self) {
        let transforms = self.player_weapon_transforms();
        let view = self.camera().view;
        let (frame, dt) = (self.frame, self.frame_time);
        let Some(c) = &mut self.character else {
            return;
        };
        let lights = &mut self.lights.lights;
        let random = &self.random;
        let in_hands = c.inventory.in_hands();
        for item in &mut c.inventory.items {
            let Some(w) = item.weapon.as_mut() else {
                continue;
            };
            let (Some(effects), Some((keys, (index, bind)))) = (
                self.effects.as_mut(),
                self.weapon_effects.get(&item.config.section),
            ) else {
                w.shot_effects.clear_steps();
                continue;
            };
            let instance =
                (w.hud.record.as_ref()).and_then(|r| self.first_person.instance(&r.section));
            let hud = instance.map(|k| {
                let posed = self.motions.bone_poses(k).and_then(|p| p.get(*index));
                (posed.copied().unwrap_or(*bind), w.hud.transform)
            });
            let mut draw = || random.next_k();
            let mut scene = ShotScene {
                effects,
                lights: &mut *lights,
                frame,
                mount: Mount {
                    hud,
                    transform: transforms.get(&item.id).copied(),
                    held: true,
                },
                camera: view.eye,
                dt,
                // shot-effects.md 5.1: a held weapon has no physics body
                // (believed).
                velocity: [0.0; 3],
                draw: &mut draw,
            };
            if let Err(e) = w.shot_effects.run(keys, &mut scene) {
                self.fatal.get_or_insert(e);
            }
            if in_hands == Some(item.id) && w.shot_effects.first_person {
                w.shot_effects.draw_step(keys, &mut scene);
            }
        }
        for mut released in c.inventory.released_effects.drain(..) {
            if let Some(effects) = self.effects.as_mut() {
                released.offline(effects, lights);
            }
        }
    }

    /// The player's weapons' transforms (weapon-attachment.md 5.2), by
    /// item: each updated once per frame, else as last updated; none for a
    /// weapon whose keys were not read with its motions.
    fn player_weapon_transforms(&mut self) -> HashMap<u16, Mat4> {
        let Some(c) = &self.character else {
            return HashMap::new();
        };
        let player = c.owner.id;
        let weapons: Vec<HeldWeapon> = (c.inventory.items.iter())
            .filter_map(|i| {
                let w = i.weapon.as_ref()?;
                Some(HeldWeapon {
                    holder: player,
                    holder_section: spawn::ACTOR_SECTION.to_owned(),
                    item: i.id,
                    section: i.config.section.clone(),
                    mount: self
                        .held_weapons
                        .mounts
                        .get(&i.id)
                        .copied()
                        .unwrap_or_default(),
                    reloading: w.state == crate::core::weapons::hand::RELOAD,
                    front_a: false,
                    fact_2: false,
                })
            })
            .collect();
        let health = self.holder_health(player, None);
        let own = self.held_weapons.cached_bones(spawn::ACTOR_SECTION);
        let mut transforms = HashMap::new();
        for w in &weapons {
            let (Some(keys), Some(own)) = (self.held_weapons.cached_keys(&w.section), &own) else {
                continue;
            };
            let kind = Some(record::Kind::Player);
            self.weapon_transform(w, (&keys, own), kind, (health, None), false);
            if let Some(x) = self.held_weapons.transforms.get(&w.item) {
                transforms.insert(w.item, *x);
            }
        }
        transforms
    }

    /// The impact particle effects (bullet-impacts.md 4.6, 4.7): those
    /// handed over at the previous frame start; those that no longer play
    /// are removed (believed). TODO(#1846): how they are updated is not
    /// stated; they start as the placed effects do and run on the effect
    /// objects' scheduler.
    fn impact_effects_frame(&mut self) {
        let bullets = &mut self.bullets;
        let Some(effects) = &mut self.effects else {
            bullets.starting.clear();
            return;
        };
        bullets.playing.retain(|&i| {
            let playing = effects.get(i).is_some_and(|p| p.instance.is_playing());
            if !playing {
                effects.remove(i);
            }
            playing
        });
        for p in bullets.starting.drain(..) {
            match effects.add(&p.name, Origin::Impact) {
                Ok(i) => {
                    effects.start(i, &p.placement, [0.0; 3]);
                    bullets.playing.push(i);
                }
                Err(e) => {
                    self.fatal.get_or_insert(e);
                }
            }
        }
    }

    /// The collide sounds the bullets' contacts played since last taken
    /// (bullet-impacts.md 4.5; the app plays them on the level's pair
    /// sounds).
    pub fn take_impact_sounds(&mut self) -> Vec<impacts::Sound> {
        std::mem::take(&mut self.bullets.sounds)
    }

    /// The bullet update (bullet-flight.md 2.1 step 2, 2.2) after the
    /// frame's update, in which the shots were made (believed, section 9),
    /// on the milliseconds the global timer advanced since the previous
    /// one.
    fn bullets_frame(&mut self) {
        let transform = self.player_transform();
        let Some(flight) = &mut self.bullets.flight else {
            return;
        };
        let last = self.bullets.clock.replace(self.global_ms);
        let advanced = self
            .global_ms
            .saturating_sub(last.unwrap_or(self.global_ms)) as u32;
        let shared = self.simulation.borrow();
        let sim = shared.simulation.as_ref();
        let record = |id: u16| sim.and_then(|s| s.object(id));
        let online = |id: u16| record(id).is_none_or(|o| o.online);
        // bullet-flight.md 4.2: a living stalker; another character passes
        // at once.
        let characters = (self.world.objects.instances.iter().enumerate())
            .filter(|(_, i)| is_character(i.kind) && online(i.id))
            .map(|(k, i)| {
                let health = (record(i.id).and_then(|o| o.record.object.creature()))
                    .map_or(1.0, |c| c.health);
                let stalker = i.kind == record::Kind::Stalker && health > 0.0;
                (k, stalker)
            })
            .collect();
        let physics = self.physics.borrow();
        // The player, by its model where its transform places it.
        let player = self.character.as_ref().and_then(|c| {
            let (model, _) = self.player_model.as_deref()?;
            Some(PlayerTarget {
                id: c.owner.id,
                model,
                transform,
                character: c,
            })
        });
        let mut world = BulletTargets {
            collision: &self.collision,
            world: &self.world,
            placements: &self.placements,
            motions: &self.motions,
            physics: &physics,
            online: &online,
            characters,
            player,
            factors: &self.bullets.factors,
            weapon_probabilities: &self.bullets.weapon_probabilities,
            impacts: self.bullets.impacts.as_ref().map(|i| &i.settings),
            random: &self.random,
            crt: &self.dispersion.crt,
        };
        flight.update(advanced, self.frame, &mut world, &self.random);
        // TODO(#143): the whines' sounds (S20).
        drop(flight.take_whines());
    }

    pub fn detectors(&self) -> &PlayerDetectors {
        &self.detectors
    }

    /// Adds the section of a detector item made after the level loaded
    /// (sound-detector.md 2.1).
    pub fn add_detector_section(&mut self, section: DetectorSection) {
        self.detectors.add_section(section);
    }

    /// The binoculars' frame sets' found sounds (hud-binocular-frames.md
    /// 2, 4.2): each set's binoculars and sound name, and the binoculars
    /// whose set found a new creature since last taken (played by the app,
    /// unless playing).
    pub fn take_found_sounds(&mut self) -> FoundSounds {
        let sets = self.character.as_ref().map_or_else(Vec::new, |c| {
            (c.inventory.items.iter())
                .filter_map(|i| Some((i.id, i.weapon.as_ref()?.frames.as_ref()?)))
                .map(|(id, set)| (id, set.keys.found_sound.clone()))
                .collect()
        });
        FoundSounds {
            sets,
            found: std::mem::take(&mut self.frames_found),
        }
    }

    /// The player's PDAs (sound-notifications.md 3) in the scripts' part of
    /// a frame, `world` the level's objects as the scripts hold them and
    /// `in_level` whether an object is in the level: they follow the
    /// player character's inventory, then, unless `paused`, run the
    /// scheduler's pass at `clock` (3.3), the camera at the view's eye. A
    /// PDA's missing contact radius is fatal (3.1).
    pub fn pdas_frame(
        &mut self,
        system: &crate::core::config::Config,
        world: &dyn crate::core::pda::ContactWorld,
        in_level: impl Fn(u16) -> bool,
        clock: u32,
        paused: bool,
    ) -> io::Result<()> {
        if let Some(c) = &self.character {
            (self.pdas).sync(system, c.owner.id, &c.inventory.items, in_level, world)?;
        }
        if !paused {
            let camera = self.camera().view.eye;
            self.pdas.scheduled(clock, camera, world);
        }
        Ok(())
    }

    /// The player's PDAs (sound-notifications.md 3).
    pub fn player_pdas(&self) -> &crate::player_pdas::PlayerPdas {
        &self.pdas
    }

    /// The PDAs' reports to the player's character since last taken
    /// (sound-notifications.md 4), handled by the app.
    pub fn take_contact_reports(&mut self) -> Vec<crate::core::pda::Report> {
        self.pdas.take_reports()
    }

    /// The detectors' sound commands of this frame, taken (played by the app
    /// on the level's sounds, sound-detector.md 6).
    pub fn take_detector_sounds(&mut self) -> Vec<DetectorSound> {
        self.detectors.take_sounds()
    }

    /// The player's footsteps.
    pub fn footsteps(&self) -> Option<&PlayerFootsteps> {
        self.footsteps.as_ref()
    }

    /// The player's footsteps on a frame of the level while the pause is
    /// off, after its update, at step clock `now` (S11 3.1; crate::footsteps): the
    /// leg cycle and the steps (S11 2, 3). Fatal as the pair lookup is.
    pub fn footsteps_frame(&mut self, now: u32) -> Result<(), Fatal> {
        let Some(f) = &mut self.footsteps else {
            return Ok(());
        };
        let alive = self.character.as_ref().is_none_or(|c| c.conditions.alive());
        f.frame(now, &self.player, alive)
    }

    /// The level's sound data, once (the app creates its sounds).
    pub fn take_sound_data(&mut self) -> Option<LevelSoundData> {
        self.sound_data.take()
    }

    /// The collision world, shared.
    pub fn shared_collision(&self) -> Arc<CollisionWorld> {
        self.collision.clone()
    }

    /// The environment's weathers (script-api-effects-and-weather.md 7).
    pub fn weathers(&self) -> &Weathers {
        &self.weathers
    }

    /// The environment's weathers, to switch (script API U 7.1, 7.2).
    pub fn weathers_mut(&mut self) -> &mut Weathers {
        &mut self.weathers
    }

    /// What script API U's environment reads of this frame's blend
    /// (script-api-effects-and-weather.md 7.5, 7.6): the rain density ρ =
    /// lerp(A, B, t) (sound-rain-thunder.md 2.3), the blended far plane and
    /// fog density.
    pub fn script_environment(&self) -> (f32, f32, f32) {
        let (a, b, t) = self.weathers.bracket();
        let rain = a.rain_density * (1.0 - t) + b.rain_density * t;
        (
            rain,
            self.environment.far_plane,
            self.environment.fog_density,
        )
    }

    /// The player's screen effects as combined in this camera update
    /// (frame-presentation.md 2.2 steps 1 – 4), handed over with the
    /// level's scene (step 5).
    pub fn set_screen_effects(&mut self, set: EffectValues) {
        self.screen_effects = set;
    }

    /// What this frame's sound rules read.
    pub fn sound_inputs(&mut self) -> SoundInputs<'_> {
        let sky_visibility = self.read_sky_visibility();
        let eye = self.camera().view.eye;
        let (a, b, t) = self.weathers.bracket();
        SoundInputs {
            tau: (self.clock.time() % crate::core::clock::DAY_MS) as u32,
            sections: [a, b],
            t,
            far_plane: self.environment.far_plane,
            sun_dir: self.environment.sun_dir,
            eye,
            sky_visibility,
        }
    }

    /// What this frame's sound rules read, with the level's side of the
    /// weather's ambient effect objects (weather-ambient-effects.md 3).
    pub fn sound_frame_parts(&mut self) -> (SoundInputs<'_>, WeatherParticles<'_>) {
        let sky_visibility = self.read_sky_visibility();
        let eye = self.camera().view.eye;
        let (a, b, t) = self.weathers.bracket();
        let inputs = SoundInputs {
            tau: (self.clock.time() % crate::core::clock::DAY_MS) as u32,
            sections: [a, b],
            t,
            far_plane: self.environment.far_plane,
            sun_dir: self.environment.sun_dir,
            eye,
            sky_visibility,
        };
        let particles = WeatherParticles {
            effects: &mut self.effects,
            object: &mut self.weather_effect,
        };
        (inputs, particles)
    }

    /// The weather's ambient effect object, while it exists.
    pub fn weather_effect(&self) -> Option<&PlacedEffect> {
        let effects = self.effects.as_ref()?;
        effects.get(self.weather_effect?)
    }

    /// The zone objects (zone-idle-effects.md).
    pub fn zones(&self) -> &Zones {
        &self.zones
    }

    /// The artefact objects (artefact-idle-effects.md).
    pub fn artefacts(&self) -> &Artefacts {
        &self.artefacts
    }

    /// The zones' idle sound starts and stops of this frame (S15 3).
    pub fn zone_sound_events(&self) -> &[SoundEvent] {
        self.zones.sound_events()
    }

    /// The zones' idle sounds playing now, as starts at the positions of
    /// their latest starts: for sounds created after the zones started.
    pub fn zone_sounds_playing(&self) -> Vec<SoundEvent> {
        (self.zones.zones().iter().enumerate())
            .filter(|(_, z)| z.sound_on)
            .map(|(zone, z)| SoundEvent::Play {
                zone,
                position: z.sound_position,
            })
            .collect()
    }

    /// Each zone's sound names (S15 2.1), by zone.
    pub fn zone_sound_names(&self) -> Vec<ZoneSoundNames> {
        (self.zones.zones().iter())
            .map(|z| z.section.sounds.clone())
            .collect()
    }

    /// The zones as the engine interface reports them.
    pub fn zones_report(&self) -> ZonesReport {
        let effects = self.effects.as_ref();
        let object = |o: Option<usize>| o.and_then(|o| effects?.get(o));
        let zones = (self.zones.zones().iter())
            .map(|z| {
                let effect = object(z.effect);
                ZoneReport {
                    id: z.id,
                    name: z.name.clone(),
                    section: z.section.name.clone(),
                    state: format!("{:?}", z.state).to_lowercase(),
                    fast: z.fast,
                    position: z.position(),
                    effect: z.section.idle_particles.clone(),
                    playing: effect.is_some_and(|p| p.instance.is_playing()),
                    particles: effect.map_or(0, |p| {
                        p.instance.effects().map(|e| e.particles().len()).sum()
                    }),
                    sound: z.section.sounds[crate::core::zones::IDLE].clone(),
                    sound_on: z.sound_on,
                    light: z.light.as_ref().is_some_and(|l| l.active),
                }
            })
            .collect();
        let weather = self.weather_effect().map(|p| WeatherEffectReport {
            name: p.name.clone(),
            playing: p.instance.is_playing(),
            stopping: p.instance.effects().any(|e| e.is_stopping()),
            sphere: {
                let s = p.instance.sphere();
                [s.centre[0], s.centre[1], s.centre[2], s.radius]
            },
            particles: p.instance.effects().map(|e| e.particles().len()).sum(),
        });
        ZonesReport { zones, weather }
    }

    /// One update of the offline simulation (offline-simulation.md 6.2)
    /// with the actor where the player stands, at the clock's game time,
    /// and the objects' visuals following what switched. Runs only in
    /// [`LevelScreen::update`], so it stands still while the game is paused
    /// or the page hidden. A simulation error is fatal (offline-simulation.md
    /// 6.2, 6.5.2): kept for [`LevelScreen::take_fatal`].
    fn simulate(&mut self) {
        let mut shared = self.simulation.borrow_mut();
        let Some(sim) = shared.simulation.as_mut() else {
            return;
        };
        sim.set_actor_position(self.player.state().position);
        let changes = sim.update(
            self.clock.time(),
            self.clock.game_time().normal_time_factor,
            hour(&self.clock),
        );
        drop(shared);
        match changes {
            Ok(changes) => self.place_objects(&changes),
            Err(e) => self.record_fatal(e.to_string()),
        }
    }

    /// The world clock the scheduler's pass runs on (autosave-timing.md 1,
    /// 2.3.2), ms: the placed effects'; `None` without them.
    pub fn world_clock(&self) -> Option<u32> {
        self.effects.as_ref().map(PlacedEffects::clock)
    }

    /// The periodic automatic save's schedule, once created.
    pub fn autosave(&self) -> Option<&Schedule> {
        self.autosave.as_ref()
    }

    /// Gives the level its schedule ([`read_autosave`]; tests: a short
    /// configured interval).
    pub fn set_autosave(&mut self, schedule: Schedule) {
        self.autosave = Some(schedule);
    }

    /// Whether the schedule asked for the periodic automatic save since
    /// last taken (autosave-timing.md 2.4 step 3).
    pub fn take_autosave_request(&mut self) -> bool {
        self.autosave.as_mut().is_some_and(Schedule::take_request)
    }

    /// The save of the running game (sav.md 11.3) at the clock's game
    /// time, with the spawn file's binding as chunk 1: the player's
    /// state, its feet, its camera and its movement collected into the
    /// records first (sav.md 8, 1.2 step 1, 7.4.2;
    /// [`Simulation::save_running`]); the holders' information portions
    /// as chunk 9 part 1 (info-portions.md 2), the player's news as part 5.
    pub fn save(&mut self) -> io::Result<volya_engine_formats::sav::Save> {
        let character = (self.character.as_ref()).ok_or_else(|| invalid("no player character"))?;
        let spawn_binding =
            (self.spawn_binding.as_ref()).ok_or_else(|| invalid("no spawn file"))?;
        let mut shared = self.simulation.borrow_mut();
        let sim = (shared.simulation.as_mut()).ok_or_else(|| invalid("no simulation"))?;
        let state = self.player.state();
        let player = crate::core::simulation::saving::OnlinePlayer {
            character,
            position: state.position,
            camera: self.player.angles(),
            movement: state.flags,
            acceleration: self.player.acceleration(),
            velocity: state.velocity,
        };
        let mut save = sim.save_running(self.clock.game_time(), spawn_binding.clone(), &player)?;
        if let Some(portions) = &self.info_portions {
            save.registries.info_portions = portions.borrow().saved();
        }
        // Chunk 9 part 5: the player's news in the list's order
        // (game-news.md 4). TODO(#1645): whether an empty list writes an
        // entry; none is written until the spec says.
        let news = self.news.borrow();
        if !news.is_empty() {
            save.registries.news = PerObject::from([(character.owner.id, news.saved())]);
        }
        Ok(save)
    }

    /// The holders' information portions (info-portions.md), shared with
    /// the scripts' story.
    pub fn info_portions(&self) -> Option<&SharedInfoPortions> {
        self.info_portions.as_ref()
    }

    /// The player's news (game-news.md), shared with the scripts' story.
    pub fn news(&self) -> &SharedNews {
        &self.news
    }

    /// News item `item` added to the player's news, handed on to the HUD
    /// for its news line (game-news.md 2.2 step 3, hud-game-log.md 3.1).
    pub fn add_news_line(&mut self, item: crate::core::news::NewsItem) {
        self.news_lines.push(item);
    }

    /// The news items added since the last call, in order.
    pub fn take_news_lines(&mut self) -> Vec<crate::core::news::NewsItem> {
        std::mem::take(&mut self.news_lines)
    }

    /// The story told the PDA its contents changed (script API P 4.1 step
    /// 6, 5.2 step 6): the PDA takes it ([`LevelScreen::take_pda_changed`]).
    pub fn pda_changed(&mut self) {
        self.pda_changed = true;
    }

    /// Whether the story told the PDA its contents changed since the last
    /// call.
    pub fn take_pda_changed(&mut self) -> bool {
        std::mem::take(&mut self.pda_changed)
    }

    /// The portions' events for the PDA: each article the player character
    /// received (info-portions.md 3.4 step 1, the callback `article_info`)
    /// by its `article_type` (pda-diary.md 6.1).
    pub fn pda_portion_events<'a>(
        &mut self,
        events: impl IntoIterator<Item = &'a crate::core::info_portions::Event>,
    ) {
        let Some(shared) = &self.info_portions else {
            return;
        };
        let portions = shared.borrow();
        for e in events {
            if let crate::core::info_portions::Event::ArticleInfo { article } = e {
                let t =
                    (portions.declarations().article(article)).and_then(|a| a.article_type.clone());
                self.articles_received.push(t);
            }
        }
    }

    /// The `article_type` of each article received since the last call,
    /// in order.
    pub fn take_articles_received(&mut self) -> Vec<Option<String>> {
        std::mem::take(&mut self.articles_received)
    }

    /// The scripts started sequence `name` (script API P 11.1): the app
    /// plays it (docs/behavior/hud-tutorials.md).
    pub fn start_sequence(&mut self, name: Vec<u8>) {
        self.sequences.push(name);
    }

    /// The sequences started since the last call, in order.
    pub fn take_sequences(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.sequences)
    }

    /// The talk window's records (game-news.md 3), appended to the
    /// player's news at the client game clock's reading (script API H
    /// 3.2): the level's clock, which the scripts' client game clock
    /// reads.
    pub fn add_talk_records(&mut self, records: Vec<crate::talk_window::NewsRecord>) {
        let now = self.clock.game_time().time;
        let mut news = self.news.borrow_mut();
        // A record without a picture, or a picture without a rectangle,
        // gives an empty texture and zeros (our choice).
        for r in records {
            let (texture, rect) = r.icon.map_or_else(Default::default, |i| {
                (cp1251_bytes(&i.texture), i.rect.unwrap_or_default())
            });
            news.add_talk_record(cp1251_bytes(&r.text), texture, rect, now);
        }
    }

    /// The simulation, shared with the scripts' `alife()` (script API K).
    pub fn shared_simulation(&self) -> &SharedSimulation {
        &self.simulation
    }

    /// The hit event `hit` handed to a creature other than the player
    /// (`env` 2; creature-hits.md 3), applied in the scripts' part of the
    /// frame.
    pub fn send_creature_hit(&mut self, hit: crate::core::creature_hits::HitEvent) {
        self.creature_hits.push(hit);
    }

    /// The hit events handed to creatures since the last call, in order.
    pub fn take_creature_hits(&mut self) -> Vec<crate::core::creature_hits::HitEvent> {
        std::mem::take(&mut self.creature_hits)
    }

    /// Creature `id`'s die event with killer id `killer` (creature-hits.md
    /// 6.1), applied in the scripts' part of the frame.
    pub fn send_die_event(&mut self, id: u16, killer: u16) {
        self.die_events.push((id, killer));
    }

    /// The die events since the last call, in order.
    pub fn take_die_events(&mut self) -> Vec<(u16, u16)> {
        std::mem::take(&mut self.die_events)
    }

    /// The server's records of creature `id`'s death by killer id `killer`
    /// (creature-hits.md 6.2, 6.6): its Creature block's killer id, its
    /// death time the game time now and its health −1. TODO(#1850): a
    /// stalker's release by its smart terrain (believed CH-28).
    pub fn record_death(&mut self, id: u16, killer: u16) {
        let now = self.clock().time();
        let mut shared = self.simulation.borrow_mut();
        let creature = (shared.simulation.as_mut())
            .and_then(|s| s.object_mut(id))
            .and_then(|o| o.record.object.creature_mut());
        if let Some(c) = creature {
            c.killer_id = killer;
            c.death_time = now;
            c.health = -1.0;
        }
    }

    /// Releases online object `id` from the simulation, as the destroy
    /// event of script API K's `release` asks (its 7.3, believed: the
    /// online object destroyed, it leaves the simulation as an offline one
    /// does, at once, our choice), with the objects it carries.
    pub fn release_object(&mut self, id: u16) {
        let removed = {
            let mut shared = self.simulation.borrow_mut();
            let Some(sim) = shared.simulation.as_mut() else {
                return;
            };
            if let Some(o) = sim.object_mut(id) {
                o.online = false;
            }
            sim.release(id)
        };
        self.place_objects(&Changes {
            removed,
            ..Changes::default()
        });
    }

    /// Stalker, trader or player `id`'s money as the server stores it, its
    /// record's Trader-like block (script API S 6: event 32, the money a
    /// saved game holds); nothing for another object.
    pub fn set_owner_money(&mut self, id: u16, money: u32) {
        let mut shared = self.simulation.borrow_mut();
        let record = (shared.simulation.as_mut())
            .and_then(|s| s.object_mut(id))
            .map(|o| &mut o.record);
        if let Some(t) = record.and_then(crate::core::character_identity::owner_trader_like_mut) {
            t.money = money;
        }
    }

    /// Item `item` left holder `holder` (script API S 5.1 step 5: event 3
    /// served; `use` 9.2) and lies in the world (item-physics.md 4.2):
    /// its record put where the holder's is and its parent cleared (4.5);
    /// unless it is `unusable` (an eatable no longer usable, 4.2:
    /// invisible, no shell), its transform updated (5.1, 5.2;
    /// [`Self::left_transform`], `hand` the hand flag of a stalker holder's
    /// first queued script animation, `fact_2` its object handler's fact 2,
    /// weapon-attachment.md 3), its shell made and activated (5.3)
    /// and its visual drawn where the shell holds it. `system` gives the
    /// owners' weapon bones and the items' offsets. An item the simulation
    /// doesn't hold (the player's own, TODO(#111)) or without a loaded
    /// visual lies nowhere here. A build's or the search's fatal error is
    /// fatal, and so is a failed bone lookup ([`Self::left_transform`]).
    pub fn item_left(
        &mut self,
        item: u16,
        holder: u16,
        unusable: bool,
        (hand, fact_2): (bool, bool),
        system: &Config,
    ) {
        let (record, holder_record) = {
            let mut shared = self.simulation.borrow_mut();
            let Some(sim) = shared.simulation.as_mut() else {
                return;
            };
            let record = |id| sim.object(id).map(|o| o.record.clone());
            let records = (record(item), record(holder));
            sim.leave_holder(item, holder);
            records
        };
        let (Some(record), Some(&k)) = (record, self.item_instances.get(&item)) else {
            return;
        };
        if unusable {
            return;
        }
        let x = self.left_transform(
            item,
            k,
            &record,
            holder,
            holder_record.as_ref(),
            (hand, fact_2),
            system,
        );
        let x = match x {
            Ok(x) => x,
            Err(e) => {
                self.fatal.get_or_insert(e);
                return;
            }
        };
        let build = ItemBuild::of(record.class_id.as_str());
        let made = self.physics.borrow_mut().drop_item(item, build, x);
        self.instances.insert(item, k);
        if self.placements[k] != Some(x) {
            Arc::make_mut(&mut self.placements)[k] = Some(x);
        }
        match made {
            Ok(true) => {
                if let Err(e) = self.spawn_shells(&[item]) {
                    self.fatal.get_or_insert(e.to_string());
                }
            }
            Ok(false) => {}
            Err(e) => {
                self.fatal.get_or_insert(e.to_string());
            }
        }
    }

    /// Item `item`'s transform as it leaves `holder` (item-physics.md 5.1,
    /// 5.1.1, 5.2), `k` its instance, `record` its record: its transform as
    /// it stands (as drawn while attached to its holder, else its
    /// record's), then by its holder. An owner's bones
    /// ([`Self::owner_bones`]) give the general items their position (5.1)
    /// and artefacts, grenades and the bolt their whole transform (5.1.1),
    /// but an item in the owner's list of attached objects (artefacts
    /// excepted) is left. A monster leaves it (5.1; 5.1.1's bones are
    /// undefined with one in the original: our choice, the same). Any
    /// other holder gives its whole transform to the items that take it
    /// (5.2, 5.4). A weapon runs its transform update
    /// (weapon-attachment.md 5.4, [`Self::weapon_transform`]) with its
    /// mount as last updated; in the frame of that update it stays where
    /// it was drawn. A missing required key is an error.
    #[allow(clippy::too_many_arguments)]
    fn left_transform(
        &mut self,
        item: u16,
        k: usize,
        record: &ObjectRecord,
        holder: u16,
        holder_record: Option<&ObjectRecord>,
        (hand, fact_2): (bool, bool),
        system: &Config,
    ) -> Result<Mat4, String> {
        use crate::dropped_items::{self as dropped, Held, Owner};
        let h = &record.header;
        let held = Held::of(record.class_id.as_str(), record.kind());
        let mut x = model_math::transform(h.position, h.angles);
        let attached = (self.attached_items.attached(holder).iter()).any(|a| a.item == item);
        if attached {
            x = self.placements[k].unwrap_or(x);
            if held.tests_attached() {
                return Ok(x);
            }
        }
        let kind = self.holder_kind(holder, holder_record);
        if held == Held::Weapon {
            // weapon-attachment.md 5.4: the update of section 5 with the
            // mark as it stands; in the frame of its last update it stays
            // where it was drawn.
            let mount = self.held_weapons.mounts.remove(&item).unwrap_or_default();
            let last = self.held_weapons.transforms.remove(&item);
            if mount.frame == Some(self.frame) {
                return Ok(last.or(self.placements[k]).unwrap_or(x));
            }
            let reloading = (self.character.as_ref())
                .filter(|c| c.owner.id == holder)
                .and_then(|c| c.inventory.item(item)?.weapon.as_ref())
                .is_some_and(|w| w.state == crate::core::weapons::hand::RELOAD);
            let section = holder_record.map_or("", |r| r.header.section.as_str());
            let w = HeldWeapon {
                holder,
                holder_section: section.to_owned(),
                item,
                section: h.section.as_str().to_owned(),
                mount,
                reloading,
                front_a: hand,
                fact_2,
            };
            let health = self.holder_health(holder, holder_record);
            let at =
                holder_record.map(|r| model_math::transform(r.header.position, r.header.angles));
            let keys = (self.held_weapons.keys(system, &w.section)).map_err(|e| e.to_string())?;
            let own = self.held_weapons.bones(system, &w.holder_section);
            let placed = self.weapon_transform(&w, (&keys, &own), kind, (health, at), attached);
            self.held_weapons.mounts.remove(&item);
            self.held_weapons.transforms.remove(&item);
            return Ok(placed.map_or(x, |(x, _)| x));
        }
        let owner = match kind {
            Some(record::Kind::Player) => Owner::Player,
            Some(record::Kind::Stalker) => Owner::Stalker { hand },
            Some(record::Kind::Trader) => Owner::Trader,
            Some(record::Kind::Monster) => return Ok(x),
            _ => {
                let parent = (self.instances.get(&holder)).and_then(|&p| self.placements[p]);
                let parent = parent.or_else(|| {
                    holder_record.map(|r| model_math::transform(r.header.position, r.header.angles))
                });
                return Ok(match parent {
                    Some(p) if held.takes_parent_transform() => p,
                    _ => x,
                });
            }
        };
        let section = holder_record.map_or("", |r| r.header.section.as_str());
        let Some(([p, d, t], owner_x)) = self.owner_bones(holder, kind, owner, section, system)?
        else {
            return Ok(x);
        };
        if !held.whole() {
            x[3][..3].copy_from_slice(&dropped::item_position(&p, &d, &owner_x));
            return Ok(x);
        }
        let offset = dropped::attach_item_offset(system, h.section.as_str());
        Ok(dropped::held_transform(&p, &t, &owner_x, &offset))
    }

    /// Holder `holder`'s kind: the player's when it is the level's
    /// character, else its record's.
    fn holder_kind(&self, holder: u16, record: Option<&ObjectRecord>) -> Option<record::Kind> {
        if holder == self.player_id() && self.character.is_some() {
            Some(record::Kind::Player)
        } else {
            record.map(ObjectRecord::kind)
        }
    }

    /// weapon-attachment.md 5.2: weapon `w`'s transform update with its
    /// keys and its holder section's weapon bones, its holder of `kind`
    /// with its health and its record's transform, `attached` whether it
    /// is in the
    /// holder's list of attached items: its new transform and mount, or
    /// `None` when it is left as it is. The holder's bones as last posed
    /// (at rest while it plays no motion; the player's own model at rest,
    /// drawn nowhere), its transform where it is drawn; a holder that is
    /// not a living being gives its own. The mount is kept for the
    /// weapon's leaving (5.4).
    // TODO(#1238): a stalker's corpse-model flag, taken as clear.
    fn weapon_transform(
        &mut self,
        w: &HeldWeapon,
        (keys, own): (&MountKeys, &WeaponBones),
        kind: Option<record::Kind>,
        (health, record_transform): (f32, Option<Mat4>),
        attached: bool,
    ) -> Option<(Mat4, WeaponMount)> {
        use crate::core::weapons::attachment::{self, Holder, UpdateInputs};
        let holder = match kind {
            Some(record::Kind::Player) => Holder::Player,
            Some(record::Kind::Stalker) => Holder::Stalker {
                fact_2: w.fact_2,
                front_a: w.front_a,
                corpse_model: false,
                strap_bones: [&keys.strap_bones[0], &keys.strap_bones[1]],
            },
            Some(record::Kind::Trader) => Holder::Trader,
            Some(record::Kind::Monster) => Holder::Monster,
            _ => Holder::Other,
        };
        let posed = self.posed(w.holder, kind);
        let holder_transform = match (&posed, holder) {
            (Some((.., x)), _) => *x,
            (None, Holder::Other) => {
                let parent = (self.instances.get(&w.holder)).and_then(|&p| self.placements[p]);
                parent.or(record_transform)?
            }
            (None, _) => return None,
        };
        let inputs = UpdateInputs {
            frame: self.frame,
            holder: Some(holder),
            // Single play.
            game_type: 1,
            holder_transform,
            attached,
            reloading: w.reloading,
            holder_health: health,
        };
        let bone = |name: &str| {
            let (model, names, poses, _) = posed.as_ref()?;
            let b = (0..model.bone_count())
                .find(|&b| names.get(model.bone_name(b)).eq_ignore_ascii_case(name))?;
            Some((poses.and_then(|p| p.get(b).copied())).unwrap_or_else(|| model.bind(b)))
        };
        let mut mount = w.mount;
        let x = attachment::update(&mut mount, keys, own, &inputs, &bone);
        self.held_weapons.mounts.insert(w.item, mount);
        if let Some(x) = x {
            self.held_weapons.transforms.insert(w.item, x);
        }
        x.map(|x| (x, mount))
    }

    /// Holder `holder`'s health (item-physics.md 5.1.1, step 1, believed a
    /// value of its conditions): the player's conditions', another's
    /// record's (1 without one: the trader's record has none).
    fn holder_health(&self, holder: u16, record: Option<&ObjectRecord>) -> f32 {
        match &self.character {
            Some(c) if c.owner.id == holder => c.conditions.health,
            _ => record
                .and_then(|r| r.object.creature())
                .map_or(1.0, |c| c.health),
        }
    }

    /// item-physics.md 5.1: owner `owner`'s (`kind`, its section `section`)
    /// position, direction and third bones (model-space matrices, its bones
    /// as last posed: at rest while it plays no motion; the player's own
    /// model at rest, drawn nowhere) and its transform. `None` without its
    /// model, where it is not drawn, or when a bone is missing from its
    /// model or its section (its bone number 65535 is used unchecked in the
    /// original, undefined: our choice, nothing changes; no shipped model
    /// lacks one). TODO(#1238): a stalker's corpse model, taken as never
    /// shown.
    fn owner_bones(
        &self,
        owner: u16,
        kind: Option<record::Kind>,
        answer: crate::dropped_items::Owner,
        section: &str,
        system: &Config,
    ) -> Result<Option<([Mat4; 3], Mat4)>, String> {
        let Some(bones) = crate::dropped_items::OwnerBones::of(answer, system, section) else {
            return Ok(None);
        };
        Ok(self.posed_bones(owner, kind, &bones))
    }

    /// [`Self::owner_bones`] for the names `bones`.
    fn posed_bones(
        &self,
        owner: u16,
        kind: Option<record::Kind>,
        bones: &crate::dropped_items::OwnerBones,
    ) -> Option<([Mat4; 3], Mat4)> {
        let (model, names, posed, x) = self.posed(owner, kind)?;
        let at = |name: &str| {
            let b = (0..model.bone_count())
                .find(|&b| names.get(model.bone_name(b)).eq_ignore_ascii_case(name))?;
            Some(
                posed
                    .and_then(|p| p.get(b).copied())
                    .unwrap_or_else(|| model.bind(b)),
            )
        };
        Some((
            [
                at(&bones.position)?,
                at(&bones.direction)?,
                at(&bones.third)?,
            ],
            x,
        ))
    }

    /// Owner `owner`'s (`kind`) model, its bone names, its bones as last
    /// posed (`None`: at rest) and its transform where it is drawn (the
    /// player's own model at rest, drawn nowhere); `None` without its model
    /// or where it is not drawn.
    fn posed(
        &self,
        owner: u16,
        kind: Option<record::Kind>,
    ) -> Option<(&LoadedModel, &Names, Option<&[Mat4]>, Mat4)> {
        let objects = &self.world.objects;
        match kind? {
            record::Kind::Player => {
                let (model, names) = self.player_model.as_deref()?;
                Some((model, names, None, self.player_transform()))
            }
            _ => {
                let &k = self.instances.get(&owner)?;
                let model = &objects.models[objects.instances[k].model];
                let x = (self.placements[k])
                    .or_else(|| self.character_placements.get(&owner).copied())?;
                Some((model, &objects.names, self.motions.bone_poses(k), x))
            }
        }
    }

    /// Item `item` taken by `taker` (`use` 9.2: event 1 granted and
    /// accepted; item-physics.md 4.3): its record's parent `taker`, its
    /// shell deleted and its visual no longer drawn. A deletion's fatal
    /// error is fatal.
    pub fn item_taken(&mut self, item: u16, taker: u16) {
        if let Some(sim) = self.simulation.borrow_mut().simulation.as_mut() {
            sim.set_parent(item, taker);
        }
        let deleted = self.physics.borrow_mut().destroy_shell(item);
        match deleted {
            Ok(true) => {
                if let Some(&k) = self.instances.get(&item) {
                    self.motions.destroyed(k);
                }
            }
            Ok(false) => {}
            Err(e) => {
                self.fatal.get_or_insert(e.to_string());
            }
        }
        if let Some(k) = self.instances.remove(&item)
            && self.placements[k].is_some()
        {
            Arc::make_mut(&mut self.placements)[k] = None;
        }
    }

    /// Event 29 (item-physics.md 5.5): item `item` put at `position`: its
    /// shell's first element moved there, its rotation, velocities and
    /// rest state kept ([`LevelPhysics::put_item`]); without a shell (an
    /// item a holder holds) nothing happens. Its record is left: no later
    /// message moves it (4.5).
    pub fn put_item_at(&mut self, item: u16, position: Vec3) {
        self.physics.borrow_mut().put_item(item, position);
    }

    /// The player character's object id (0 without one).
    pub(crate) fn player_id(&self) -> u16 {
        self.character.as_ref().map_or(0, |c| c.owner.id)
    }

    /// The stalkers and traders online with a model (talk.md conventions):
    /// the characters the crosshair can pick. Health is the record's; a
    /// trader's record has none (CH-5, alive and wounded, is not specified:
    /// our choice, alive).
    fn talk_candidates(&self) -> Vec<Candidate> {
        let shared = self.simulation.borrow();
        let (Some(sim), objects) = (shared.simulation.as_ref(), &self.world.objects) else {
            return Vec::new();
        };
        (objects.instances.iter().enumerate())
            .filter(|(k, i)| {
                matches!(i.kind, record::Kind::Stalker | record::Kind::Trader)
                    && self.placements.get(*k).is_some_and(Option::is_some)
            })
            .filter_map(|(_, i)| {
                let o = sim.object(i.id).filter(|o| o.online)?;
                Some(Candidate {
                    id: i.id,
                    sphere: i.sphere,
                    position: o.record.header.position,
                    health: o.record.object.creature().map_or(1.0, |c| c.health),
                })
            })
            .collect()
    }

    /// Character `id`'s health while it is online with a model.
    pub fn talk_health(&self, id: u16) -> Option<f32> {
        (self.talk_candidates().into_iter())
            .find(|c| c.id == id)
            .map(|c| c.health)
    }

    /// The characters' talks (talk.md): the scripts' talk calls reach them.
    pub fn talk(&self) -> &LevelTalk {
        &self.talk
    }

    pub fn talk_mut(&mut self) -> &mut LevelTalk {
        &mut self.talk
    }

    /// The talk's set-up with `partner` (talk.md 3 steps 1–2); `None` when
    /// the player character is not talking or `partner` is no stalker or
    /// trader.
    pub fn talk_set_up(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        partner: u16,
        sides: &dyn TalkSides,
        functions: &mut dyn level_talk::TalkFunctions,
    ) -> io::Result<Option<crate::talk_window::screen::TalkStart>> {
        let me = self.player_trader();
        let (Some(c), Some(shared), Some(me)) = (&self.character, &self.info_portions, &me) else {
            return Ok(None);
        };
        // The partner's record, copied: the scripts' functions the set-up
        // calls reach the simulation too (`alife()`).
        let (trader, section) = {
            let sim = self.simulation.borrow();
            let Some(o) = sim.simulation.as_ref().and_then(|s| s.object(partner)) else {
                return Ok(None);
            };
            let trader = match &o.record.object {
                record::Object::Stalker(s) => s.trader.clone(),
                record::Object::Trader(t) => t.trader.clone(),
                _ => return Ok(None),
            };
            (trader, o.record.header.section.to_string())
        };
        let trader = &trader;
        let portions = shared;
        let player = level_talk::Player {
            id: c.owner.id,
            trader: me,
        };
        let partner = level_talk::Partner {
            id: partner,
            trader,
            section: &section,
        };
        let mut story = level_talk::Story {
            portions,
            now: self.clock.time(),
            functions,
            random: &self.random,
        };
        (self.talk).set_up(tree, data, &player, &partner, sides, &mut story)
    }

    /// The speakers' trades readied at a talk start with `partner`
    /// (trade-window.md 8.1), at the clock's time: its kind is its
    /// record's (a trader or a stalker).
    pub fn talk_ready_trades(&mut self, partner: u16) {
        use crate::core::trade::TradeKind;
        let kind = {
            let sim = self.simulation.borrow();
            match sim.simulation.as_ref().and_then(|s| s.object(partner)) {
                Some(o) => match &o.record.object {
                    record::Object::Trader(_) => Some(TradeKind::Trader),
                    record::Object::Stalker(_) => Some(TradeKind::Stalker),
                    _ => None,
                },
                None => None,
            }
        };
        let (player, now) = (self.player_id(), self.clock.time());
        self.talk.ready_trades(player, partner, kind, now);
    }

    /// Trading's start or stop (trade-window.md 8.2, 8.3) applied to the
    /// trades: each trader's mark set or cleared, `trade_start` or
    /// `trade_stop` raised on it (script API O 4).
    pub fn talk_trading(&mut self, trading: crate::talk_window::screen::Trading) {
        use crate::talk_window::screen::Trading;
        let (traders, event) = match trading {
            Trading::Started(ids) => (self.talk.trades.start(ids), ObjectEvent::TradeStart),
            Trading::Stopped(ids) => (self.talk.trades.stop(ids), ObjectEvent::TradeStop),
        };
        for trader in traders {
            self.object_events.push((trader, event.clone()));
        }
    }

    /// The talk window's update of its dialog flow (talk.md 3.3,
    /// dialog-flow.md 5.1): when marked, the questions' text keys refilled,
    /// and the lines said on the way.
    #[allow(clippy::type_complexity)]
    pub fn talk_refill(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        functions: &mut dyn level_talk::TalkFunctions,
    ) -> io::Result<(Option<Vec<String>>, Vec<crate::talk_window::screen::Said>)> {
        let Some(shared) = &self.info_portions else {
            return Ok((None, Vec::new()));
        };
        let portions = shared;
        let mut story = level_talk::Story {
            portions,
            now: self.clock.time(),
            functions,
            random: &self.random,
        };
        self.talk.refill(tree, data, &mut story)
    }

    /// A click on question `index` (talk.md 3.5, dialog-flow.md 5.3); the
    /// lines said.
    pub fn talk_click(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        index: usize,
        functions: &mut dyn level_talk::TalkFunctions,
    ) -> io::Result<Vec<crate::talk_window::screen::Said>> {
        let Some(shared) = &self.info_portions else {
            return Ok(Vec::new());
        };
        let portions = shared;
        let mut story = level_talk::Story {
            portions,
            now: self.clock.time(),
            functions,
            random: &self.random,
        };
        self.talk.click(tree, data, index, &mut story)
    }

    /// Marks the talk window's questions for a refill (dialog-flow.md 5.1).
    pub fn talk_mark_refill(&mut self) {
        self.talk.mark_refill();
    }

    /// The information portions' `events` the scripts' story leaves to the
    /// engine: the talk window's part ([`LevelTalk::portion_events`]).
    pub fn talk_portion_events<'a>(
        &mut self,
        events: impl IntoIterator<Item = &'a crate::core::info_portions::Event>,
    ) {
        self.talk.portion_events(events);
    }

    /// The talk window hidden (talk.md 5.2).
    pub fn talk_hidden(&mut self, sides: &mut dyn TalkSides) {
        let player = self.player_id();
        self.talk.hidden(sides, player);
    }

    /// The talk sides synced for the report (talk.md 5.4).
    pub fn talk_sync(&mut self, sides: &dyn TalkSides) {
        let player = self.player_id();
        let mut ids: Vec<u16> = self.talk_candidates().iter().map(|c| c.id).collect();
        ids.insert(0, player);
        self.talk.sync(sides, &ids, player);
    }

    /// Whether the talk window's update closes it (talk.md 5.2) for the
    /// talk with `partner`, with or without the special mode.
    pub fn talk_window_closes(
        &self,
        sides: &dyn TalkSides,
        partner: u16,
        special_mode: bool,
    ) -> bool {
        // An online stalker or monster is where its engine object is
        // ([`Self::place_characters`]); its record keeps where it came
        // online.
        let at = |id: u16| {
            let sim = self.simulation.borrow();
            let o = sim.simulation.as_ref()?.object(id).filter(|o| o.online)?;
            let (record, placed) = (o.record.header.position, self.character_placements.get(&id));
            Some(LevelTalk::speaker_position(record, placed))
        };
        let player = self
            .character
            .as_ref()
            .map(|_| self.player.state().position);
        let talking = sides.is_talking(self.player_id());
        LevelTalk::speakers(talking, [player, at(partner)], special_mode).window_closes()
    }

    /// The player's view turned toward `partner` over `dt` seconds
    /// (talk.md 4): toward its model's bounding sphere.
    pub fn talk_turn_camera(&mut self, partner: u16, dt: f32) {
        let view_camera = self.camera();
        if view_camera.head_tracked {
            return;
        }
        let objects = &self.world.objects;
        let Some(&k) = self.instances.get(&partner) else {
            return;
        };
        let sphere = objects.instances[k].sphere;
        let LevelCamera {
            view, yaw, pitch, ..
        } = view_camera;
        let (yaw, pitch) = crate::core::talk::turn_view(view.eye, sphere, yaw, pitch, dt);
        self.player.turn_camera(yaw, pitch);
    }

    /// Gives the player character each of `ids` by a transfer
    /// (info-portions.md 3.1) at the clock's game time, as the engine gives
    /// the interface portions (7.3). An undeclared id is fatal, kept for
    /// [`LevelScreen::take_fatal`].
    pub fn give_player(&mut self, ids: &[&str]) {
        let now = self.clock.time();
        let Some(portions) = &self.info_portions else {
            return;
        };
        let mut portions = portions.borrow_mut();
        let player = portions.player();
        let given = ids.iter().try_for_each(|id| portions.give(player, id, now));
        drop(portions);
        if let Err(e) = given {
            self.record_fatal(e.to_string());
        }
    }

    /// The log lines the information portions wrote since the last call
    /// (info-portions.md 1.2: an undeclared id's listing of the index).
    pub fn take_portion_log(&mut self) -> Vec<String> {
        self.info_portions
            .as_ref()
            .map_or_else(Vec::new, |p| p.borrow_mut().take_log())
    }

    /// The messages sent to the server return (info-portions.md 3.1,
    /// believed: on a later update than the transfer). An error is fatal.
    /// The script part's events are the scripts' story's
    /// (`Scripts::info_portions_changed`); without scripts sharing the
    /// portions (unit tests) they are dropped.
    fn deliver_portions(&mut self) {
        let now = self.clock.time();
        let Some(shared) = &self.info_portions else {
            return;
        };
        let mut portions = shared.borrow_mut();
        let delivered = portions.deliver(now);
        if Rc::strong_count(shared) == 1 {
            portions.take_events();
        }
        drop(portions);
        if let Err(e) = delivered {
            self.record_fatal(e.to_string());
        }
    }

    /// Keeps the first fatal error met while the level runs.
    pub(crate) fn record_fatal(&mut self, error: String) {
        self.fatal.get_or_insert(error);
    }

    /// A fatal error met while the level ran, once.
    pub fn take_fatal(&mut self) -> Option<String> {
        self.fatal.take()
    }

    /// Shows the instances of objects that came online, at their records'
    /// placements (object-visual-and-transform.md 4), and hides those that went
    /// offline or were removed. An object online without a loaded visual
    /// (one that came onto the level by travel) stays undrawn (our
    /// limitation: visuals load with the level).
    fn place_objects(&mut self, changes: &Changes) {
        if changes.is_empty() {
            return;
        }
        let script = &mut self.script_changes;
        script.online.extend(&changes.online);
        script.offline.extend(&changes.offline);
        script.removed.extend(&changes.removed);
        for &id in &changes.online {
            self.lights.object_online(id);
            if let Some(&k) = self.instances.get(&id) {
                let class_id = &self.world.objects.instances[k].class_id;
                self.motion_channels.spawned(k, class_id);
                self.stalker_motions.spawned(k, class_id);
                self.monster_motions.spawned(k, class_id);
            }
        }
        for &id in changes.offline.iter().chain(&changes.removed) {
            // Its counterpart destroyed (offline-simulation.md 6.3), its
            // shell goes after the scripts' destroying.
            self.destroyed_shells.push(id);
            self.lights.object_offline(id);
            self.attached_items.holder_gone(id);
            self.character_placements.remove(&id);
            if let Some(&k) = self.instances.get(&id) {
                self.motion_channels.destroyed(k);
                self.stalker_motions.destroyed(k);
                self.monster_motions.destroyed(k);
            }
        }
        let shared = self.simulation.borrow();
        let Some(sim) = shared.simulation.as_ref() else {
            return;
        };
        // A zone record coming online for the first time creates its zone
        // object (zone-idle-effects.md 3.1); zones never go offline.
        if let Some(effects) = &mut self.effects {
            for &id in &changes.online {
                let Some(o) = sim.object(id).filter(|_| !self.zones.contains(id)) else {
                    continue;
                };
                let (Some(section), Some(record)) = (
                    self.zone_sections.get(o.record.header.section.as_str()),
                    ZoneRecord::of(id, &o.record),
                ) else {
                    continue;
                };
                let section = section.clone();
                if let Err(e) = self
                    .zones
                    .create(&record, section, effects.clock(), effects)
                {
                    self.fatal.get_or_insert(e);
                }
            }
        }
        // An artefact record coming online creates its artefact object;
        // going offline or removed destroys it (artefact-idle-effects.md
        // 3).
        if let Some(effects) = &mut self.effects {
            for &id in changes.offline.iter().chain(&changes.removed) {
                self.artefacts.destroy(id, effects);
            }
            for &id in &changes.online {
                let Some(o) = sim.object(id).filter(|_| !self.artefacts.contains(id)) else {
                    continue;
                };
                let Some(section) = self.artefact_sections.get(o.record.header.section.as_str())
                else {
                    continue;
                };
                if ArtefactBehaviour::of(o.record.class_id.as_str()).is_none() {
                    continue;
                }
                let objects = &self.world.objects;
                let model =
                    (self.instances.get(&id)).map(|&k| &objects.models[objects.instances[k].model]);
                let record = artefact_record(id, &o.record, model);
                if let Err(e) = self.artefacts.create(&record, section.clone(), effects) {
                    self.fatal.get_or_insert(e);
                }
            }
        }
        drop(shared);
        // object-visual-and-transform.md 4.1: each comes online with its
        // model's sphere; one without a loaded visual is left as stored.
        for &id in &changes.online {
            if let Some(&k) = self.instances.get(&id) {
                let objects = &self.world.objects;
                let centre = objects.models[objects.instances[k].model]
                    .header
                    .sphere_centre;
                if let Some(sim) = self.simulation.borrow_mut().simulation.as_mut() {
                    sim.come_online(id, centre);
                }
            }
        }
        let shared = self.simulation.borrow();
        let Some(sim) = shared.simulation.as_ref() else {
            return;
        };
        let mut placements = (*self.placements).clone();
        let mut changed = false;
        for &id in &changes.online {
            if let (Some(&k), Some(o)) = (self.instances.get(&id), sim.object(id)) {
                let h = &o.record.header;
                placements[k] = Some(model_math::transform(h.position, h.angles));
                changed = true;
            }
        }
        for &id in changes.offline.iter().chain(&changes.removed) {
            if let Some(&k) = self.instances.get(&id) {
                placements[k] = None;
                changed = true;
            }
        }
        if changed {
            self.placements = Arc::new(placements);
        }
        // physics-shells.md 1, 7: the objects coming online spawn with
        // their shells, built from their records as they stand
        // (offline-simulation.md 6.3); a build's fatal error is fatal.
        let mut built = Vec::new();
        {
            let mut physics = self.physics.borrow_mut();
            for &id in &changes.online {
                let Some(o) = sim.object(id) else {
                    continue;
                };
                // One destroyed and not yet deleted goes first.
                if let Some(i) = self.destroyed_shells.iter().position(|&d| d == id) {
                    self.destroyed_shells.remove(i);
                    match physics.destroy_shell(id) {
                        Ok(true) => {
                            if let Some(&k) = self.instances.get(&id) {
                                self.motions.destroyed(k);
                            }
                        }
                        Ok(false) => {}
                        Err(e) => {
                            self.fatal.get_or_insert(e.to_string());
                        }
                    }
                }
                match physics.spawn_shell(id, &o.record) {
                    Ok(true) => built.push(id),
                    Ok(false) => {}
                    Err(e) => {
                        self.fatal.get_or_insert(e.to_string());
                    }
                }
            }
        }
        drop(shared);
        if let Err(e) = self.spawn_shells(&built) {
            self.fatal.get_or_insert(e.to_string());
        }
    }

    /// physics-shells.md: the shells of the objects destroyed since the
    /// last call deleted ([`LevelPhysics::destroy_shell`]), their
    /// instances' playbacks and bone callbacks with them. The scripts call
    /// it after their destroying of the objects (script API L 6: a physics
    /// object's binder's `net_destroy` runs while its shell exists); the
    /// level's next update calls it before its physics.
    pub fn delete_destroyed_shells(&mut self) {
        if self.destroyed_shells.is_empty() {
            return;
        }
        let mut physics = self.physics.borrow_mut();
        for id in self.destroyed_shells.drain(..) {
            match physics.destroy_shell(id) {
                Ok(true) => {
                    if let Some(&k) = self.instances.get(&id) {
                        self.motions.destroyed(k);
                    }
                }
                Ok(false) => {}
                Err(e) => {
                    self.fatal.get_or_insert(e.to_string());
                }
            }
        }
    }

    /// The level's dynamic light records, for the sources that create and
    /// update their lights each frame (docs/architecture/simulation.md).
    /// The zones' idle lights given to their records among the level's
    /// dynamic lights (zone-idle-effects.md 4.4), each made the first time.
    /// The artefacts' lights too (artefact-idle-effects.md 5).
    fn sync_zone_lights(&mut self) {
        let mut zones = std::mem::take(&mut self.zones);
        zones.sync_lights(self.lights_mut());
        self.zones = zones;
        let mut artefacts = std::mem::take(&mut self.artefacts);
        artefacts.sync_lights(self.lights_mut());
        self.artefacts = artefacts;
    }

    pub fn lights_mut(&mut self) -> &mut Lights {
        &mut self.lights.lights
    }

    /// The level's dynamic light records.
    pub fn lights(&self) -> &Lights {
        &self.lights.lights
    }

    /// The level's lights, glows and lamps.
    pub fn level_lights(&self) -> &LevelLights {
        &self.lights
    }

    /// The level's lights, glows and lamps (tests: settings, hits).
    pub fn level_lights_mut(&mut self) -> &mut LevelLights {
        &mut self.lights
    }

    /// The lights with the camera pass and the shared generator they are
    /// listed with (tests and benches).
    pub fn lights_with_visibility(&mut self) -> (&mut LevelLights, &mut LevelVisibility, Shared) {
        (
            &mut self.lights,
            self.visibility.get_mut(),
            self.random.clone(),
        )
    }

    /// This frame's global clock (sound-weather-ambient.md 3.1), ms: the
    /// lamps' colour animations' time (hanging-lamps.md 4.3).
    pub fn set_global_clock(&mut self, ms: u64) {
        self.global_ms = ms;
    }

    /// Starts the cycle `cycle` of the object instance named `object` as a
    /// script's `PlayCycle` does (motion-playback.md 3.4: the definition's
    /// partition, mixing, no notification, channel 0), its model's motions
    /// read from `tree` the first time it plays one. Whether the object and
    /// the cycle were found; a playback limit's fatal error is an error.
    pub fn play_cycle(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        object: &str,
        cycle: &str,
    ) -> io::Result<bool> {
        use crate::core::motion_playback::{Clock, Start};
        let objects = &self.world.objects;
        let Some(k) = objects.instances.iter().position(|i| i.name == object) else {
            return Ok(false);
        };
        let model = objects.instances[k].model;
        let (loaded, names, dir) = (&objects.models[model], &objects.names, &self.world.dir);
        let animated = self.motions.animate(k, model, || {
            crate::level_motions::model_motions(tree, data, dir, loaded, names)
        })?;
        let Some(motion) = animated.motions().cycle(cycle) else {
            return Ok(false);
        };
        let clock = Clock {
            time_global: self.global_ms as u32,
            frame: self.frame as u32,
        };
        (animated.play_cycle(motion, Start::mixing(None), clock))
            .map_err(|e| invalid(e.to_string()))?;
        Ok(true)
    }

    /// physics-shells.md 7, 8.1: the spawn's part of the shells just built
    /// for objects `shells` (at the start, or as they come online): each
    /// startup animation played as a looping cycle (a name the model's
    /// motions lack plays nothing, TODO(#939)), the bones computed at once,
    /// the first call of the bone callbacks re-placing the bodies at the
    /// bones' poses, the object's transform read back from an active shell
    /// (7); the callbacks attached to the bones drawn (8.1). An instance
    /// whose shell has one element and whose model plays no motion is
    /// drawn unposed: its one bone with a callback, the root, keeps its
    /// pose, and the others are computed from it.
    fn spawn_shells(&mut self, shells: &[u16]) -> io::Result<()> {
        use crate::core::motion_playback::{Clock, Start};
        let clock = Clock {
            time_global: self.global_ms as u32,
            frame: self.frame as u32,
        };
        let mut animated = std::collections::HashSet::new();
        for id in shells {
            let Some(&k) = self.instances.get(id) else {
                continue;
            };
            let Some((model, motions, name)) = self.startup_animations.get(&k) else {
                continue;
            };
            let Some(cycle) = motions.cycle(name) else {
                continue;
            };
            let a = self.motions.animate_shared(k, *model, motions);
            (a.play_cycle(cycle, Start::mixing(None), clock))
                .map_err(|e| invalid(e.to_string()))?;
            animated.insert(k);
        }
        let objects = &self.world.objects;
        let mut physics = self.physics.borrow_mut();
        let mut pose = Vec::new();
        for &id in shells {
            let Some(&k) = self.instances.get(&id) else {
                continue;
            };
            let loaded = &objects.models[objects.instances[k].model];
            match self.motions.model(k).filter(|_| animated.contains(&k)) {
                Some(a) => a.pose(&mut pose),
                None => {
                    pose.clear();
                    pose.extend((0..loaded.bone_count()).map(|b| loaded.bind(b)));
                }
            }
            physics.first_callbacks(id, &pose);
            let elements = physics.drawn_of(id).map_or(0, |d| d.poses.len());
            if animated.contains(&k) || elements > 1 {
                let binds: Arc<[Mat4]> = (0..loaded.bone_count()).map(|b| loaded.bind(b)).collect();
                let parents: Arc<[Option<usize>]> = (0..loaded.bone_count())
                    .map(|b| loaded.bone_parent(b))
                    .collect();
                self.motions.attach_shell_callbacks(k, binds, parents);
            }
        }
        drop(physics);
        self.sync_drawn_shells();
        Ok(())
    }

    /// physics-shells.md 8.2: the objects' frame updates of the shells,
    /// before the frame's steps (physics-world.md 2.1).
    fn shells_frame_update(&mut self) {
        self.physics.borrow_mut().frame_update();
        self.sync_drawn_shells();
    }

    /// The instances of objects with a shell drawn where it holds them
    /// (physics-shells.md 8): at the object's transform, their bones with
    /// a callback at their poses. A hidden instance stays hidden.
    fn sync_drawn_shells(&mut self) {
        self.physics.borrow_mut().drain_changed_drawn(|d| {
            let Some(&k) = self.instances.get(&d.object) else {
                return;
            };
            if self.placements[k].is_some_and(|p| p != d.transform) {
                Arc::make_mut(&mut self.placements)[k] = Some(d.transform);
            }
            self.motions.set_shell_poses(k, d.poses);
        });
    }

    /// head-bone-turning.md 2: every object of the trader class attaches
    /// the head callback to its model's bone `bip01_head`, in follow mode,
    /// itself the subject. Attached for offline ones too (our choice: the
    /// callback only runs while the object plays motions, so it is as if
    /// attached when it comes online).
    fn attach_head_callbacks(&mut self) {
        use crate::core::head_bone_turning::HEAD_BONE;
        let objects = &self.world.objects;
        for (k, i) in objects.instances.iter().enumerate() {
            if i.class_id != "AI_TRD_S" {
                continue;
            }
            let model = &objects.models[i.model];
            let head = (0..model.bone_count())
                .find(|&b| objects.names.get(model.bone_name(b)) == HEAD_BONE);
            if let Some(bone) = head {
                let callback = crate::level_motions::HeadCallback {
                    bone,
                    transform: i.transform,
                };
                self.motions.attach_head_callback(k, callback);
            }
        }
    }

    /// The stalkers' items shown on them (character-items.md 8).
    pub fn attached_items(&self) -> &AttachedItems {
        &self.attached_items
    }

    /// The weapons the characters hold (weapon-attachment.md).
    pub fn held_weapons(&self) -> &crate::held_weapons::HeldWeapons {
        &self.held_weapons
    }

    /// What script API S asked of the attached items and what the
    /// inventories now hold (character-items.md 8.4): each
    /// `enable_attachable_item` of `enabled` (item, holder, whether
    /// enabled) in order, then the inventories followed; the items then
    /// placed.
    pub fn attach_items(&mut self, enabled: &[(u16, u16, bool)], holdings: &mut dyn Holdings) {
        let objects = &self.world.objects;
        let bone = |k: usize, name: &str| {
            let model = &objects.models[objects.instances[k].model];
            (0..model.bone_count()).find(|&b| objects.names.get(model.bone_name(b)) == name)
        };
        for &(item, holder, on) in enabled {
            (self.attached_items).enable(item, holder, on, holdings, &bone);
        }
        self.attached_items.follow(holdings, &bone);
        self.place_attached_items();
    }

    /// Places each attached item at *O* · *B* · *X* (character-items.md
    /// 8.5): *B* its holder's bone as last posed (at rest while the holder
    /// plays no motion), *X* where the holder is drawn; the others are not
    /// drawn.
    fn place_attached_items(&mut self) {
        let objects = &self.world.objects;
        let placements = &self.placements;
        let placed = &mut self.pass_lists.attached_placements;
        {
            let placement = |k: usize| placements.get(k).copied().flatten();
            let pose = |k: usize, b: usize| {
                let posed = self.motions.bone_poses(k).and_then(|p| p.get(b).copied());
                posed.unwrap_or_else(|| objects.models[objects.instances[k].model].bind(b))
            };
            self.attached_items
                .placements_into(&placement, &pose, placed);
        }
        // An item lying in the world is drawn where it lies
        // (item-physics.md 4.2).
        let instances = &self.instances;
        placed.retain(|&(k, _)| !instances.contains_key(&objects.instances[k].id));
        if placed.iter().any(|&(k, p)| self.placements[k] != p) {
            let all = Arc::make_mut(&mut self.placements);
            for &(k, p) in placed.iter() {
                all[k] = p;
            }
        }
    }

    /// The characters' weapons in their hands (character-items.md 8.5,
    /// weapon-attachment.md 5): each weapon of `held` (the item in a
    /// character's active slot) is drawn, while its holder is drawn, at
    /// the transform its update (5.2) gives after the holder's bones are
    /// posed, else where it last was; the weapons no longer held are no
    /// longer drawn. Each weapon's mount is given back with its mark as the
    /// update left it (3). The player's body is not drawn, so neither are
    /// its weapons here. A missing required key is fatal.
    pub fn place_held_weapons(&mut self, held: &mut [HeldWeapon], system: &Config) {
        let simulation = Rc::clone(&self.simulation);
        let mut drawn = HashSet::new();
        for w in held.iter_mut() {
            let Some(&k) = self.item_instances.get(&w.item) else {
                continue;
            };
            // An item lying in the world is drawn where it lies.
            if self.instances.contains_key(&w.item) {
                continue;
            }
            let holder_drawn =
                (self.instances.get(&w.holder)).is_some_and(|&h| self.placements[h].is_some());
            let kind = {
                let shared = simulation.borrow();
                let record = shared
                    .simulation
                    .as_ref()
                    .and_then(|s| s.object(w.holder))
                    .map(|o| &o.record);
                let kind = self.holder_kind(w.holder, record);
                let health = self.holder_health(w.holder, record);
                let at = record.map(|r| model_math::transform(r.header.position, r.header.angles));
                if let Some(r) = record {
                    w.holder_section = r.header.section.as_str().to_owned();
                }
                (kind, health, at)
            };
            if !holder_drawn || kind.0 == Some(record::Kind::Player) {
                continue;
            }
            let frame = self.held_weapons.mounts.get(&w.item).and_then(|m| m.frame);
            w.mount.frame = frame;
            let attached =
                (self.attached_items.attached(w.holder).iter()).any(|a| a.item == w.item);
            let keys = match self.held_weapons.keys(system, &w.section) {
                Ok(k) => k,
                Err(e) => {
                    self.fatal.get_or_insert(e.to_string());
                    continue;
                }
            };
            let own = self.held_weapons.bones(system, &w.holder_section);
            match self.weapon_transform(w, (&keys, &own), kind.0, (kind.1, kind.2), attached) {
                Some((x, mount)) => {
                    w.mount = mount;
                    if self.placements[k] != Some(x) {
                        Arc::make_mut(&mut self.placements)[k] = Some(x);
                    }
                }
                None => {
                    if let Some(m) = self.held_weapons.mounts.get(&w.item) {
                        w.mount = *m;
                    }
                }
            }
            if attached {
                continue;
            }
            // Never placed yet: drawn once it is.
            if self.placements[k].is_some() {
                drawn.insert(k);
            }
        }
        for k in std::mem::take(&mut self.held_weapons.drawn) {
            let id = self.world.objects.instances[k].id;
            if !drawn.contains(&k)
                && !self.instances.contains_key(&id)
                && !self.attached_items.holds(id)
            {
                Arc::make_mut(&mut self.placements)[k] = None;
            }
        }
        self.held_weapons.drawn = drawn;
    }

    /// The motions the object instances play.
    pub fn motions(&self) -> &crate::level_motions::LevelMotions {
        &self.motions
    }

    /// Object `id`'s instance, if its visual is loaded.
    pub fn instance_of(&self, id: u16) -> Option<usize> {
        self.instances.get(&id).copied()
    }

    /// Where instance `k` is drawn (`None`: not drawn).
    pub fn placement(&self, k: usize) -> Option<Mat4> {
        self.placements.get(k).copied().flatten()
    }

    /// The traders' motion channels (scripted-motion-channels.md).
    pub fn motion_channels(&self) -> &crate::level_motion_channels::LevelMotionChannels {
        &self.motion_channels
    }

    /// The parts a trader's call acts on.
    fn traders<'a>(
        &'a mut self,
        tree: &'a dyn Vfs,
        data: &'a GameData,
    ) -> (
        &'a mut crate::level_motion_channels::LevelMotionChannels,
        crate::level_motion_channels::LevelTraders<'a>,
    ) {
        let clock = crate::core::motion_playback::Clock {
            time_global: self.global_ms as u32,
            frame: self.frame as u32,
        };
        let traders = crate::level_motion_channels::LevelTraders {
            motions: &mut self.motions,
            objects: &self.world.objects,
            dir: &self.world.dir,
            tree,
            data,
            clock,
        };
        (&mut self.motion_channels, traders)
    }

    /// `f` on online stalker `object`'s motion parts
    /// (stalker-motions.md 3): its model's playbacks (made the first time),
    /// its model to give its motion state when it hasn't it yet, the ends
    /// reached since its last update, the clock and the generator. `None`
    /// for an object that isn't an online stalker with a loaded visual;
    /// reading its motions fails as the traders' do.
    pub fn with_stalker_motions<R>(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        object: u16,
        f: impl FnOnce(StalkerMotionParts<'_>) -> R,
    ) -> Option<io::Result<R>> {
        let &k = self.instances.get(&object)?;
        if !self.stalker_motions.is_online(k) {
            return None;
        }
        let objects = &self.world.objects;
        let model = objects.instances[k].model;
        let (loaded, names, dir) = (&objects.models[model], &objects.names, &self.world.dir);
        let read = || crate::level_motions::model_motions(tree, data, dir, loaded, names);
        let animated = match self.motions.animate(k, model, read) {
            Ok(a) => a,
            Err(e) => return Some(Err(e)),
        };
        let motions = std::sync::Arc::clone(animated.motions());
        let give = self.stalker_motions.model_to_give(k, model, &motions);
        let notified = self.stalker_motions.take_notified(k);
        let clock = crate::core::motion_playback::Clock {
            time_global: self.global_ms as u32,
            frame: self.frame as u32,
        };
        Some(Ok(f(StalkerMotionParts {
            model: animated,
            give,
            notified,
            clock,
            random: &mut self.stalker_motions.random,
        })))
    }

    /// `f` on online monster `object`'s motion parts (monster-movement.md
    /// 4.1, 5, 10): its model's playbacks (made the first time), the ends
    /// reached since its last frame, the clock and the generator. `None`
    /// for an object that isn't an online monster with a loaded visual;
    /// reading its motions fails as the stalkers' do.
    pub fn with_monster_motions<R>(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        object: u16,
        f: impl FnOnce(MonsterMotionParts<'_>) -> R,
    ) -> Option<io::Result<R>> {
        let &k = self.instances.get(&object)?;
        if !self.monster_motions.is_online(k) {
            return None;
        }
        let objects = &self.world.objects;
        let model = objects.instances[k].model;
        let (loaded, names, dir) = (&objects.models[model], &objects.names, &self.world.dir);
        let read = || crate::level_motions::model_motions(tree, data, dir, loaded, names);
        let animated = match self.motions.animate(k, model, read) {
            Ok(a) => a,
            Err(e) => return Some(Err(e)),
        };
        let notified = self.monster_motions.take_notified(k);
        let clock = crate::core::motion_playback::Clock {
            time_global: self.global_ms as u32,
            frame: self.frame as u32,
        };
        Some(Ok(f(MonsterMotionParts {
            model: animated,
            notified,
            clock,
            random: &mut self.stalker_motions.random,
        })))
    }

    /// Stalker `object`'s head and spine callbacks (stalker-movement.md
    /// 6.5: set up with its partition mask) attached to its model's bones
    /// named `names` (head, shoulder, spine); a name the model lacks, or
    /// none, gets no callback (TODO(#2038)). Whether it has an instance.
    pub fn attach_stalker_bones(&mut self, object: u16, names: &[Option<Vec<u8>>; 3]) -> bool {
        let Some(&k) = self.instances.get(&object) else {
            return false;
        };
        let objects = &self.world.objects;
        let model = &objects.models[objects.instances[k].model];
        let bones = names.each_ref().map(|name| {
            let name = name.as_deref()?;
            (0..model.bone_count())
                .find(|&b| objects.names.get(model.bone_name(b)).as_bytes() == name)
        });
        self.motions.attach_stalker_bones(k, bones);
        true
    }

    /// Stalker `object`'s bone turns (stalker-movement.md 6.5), applied
    /// whenever its bones are next computed.
    pub fn set_stalker_bone_turns(&mut self, object: u16, turns: [(f32, f32); 2]) {
        if let Some(&k) = self.instances.get(&object) {
            self.motions.set_stalker_turns(k, turns);
        }
    }

    /// Makes `call` on object `object` (scripted-motion-channels.md 2): on
    /// an online trader with a loaded visual; a call's fatal error ends the
    /// game.
    pub fn motion_channel_call(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        object: u16,
        call: &crate::core::scripted_motion_channels::ChannelCall,
        sounds: &mut dyn crate::core::scripted_motion_channels::ChannelSounds,
    ) {
        let Some(&k) = self.instances.get(&object) else {
            return;
        };
        let (channels, mut traders) = self.traders(tree, data);
        let Some(record) = channels.record_mut(k) else {
            return;
        };
        if let Err(e) = traders.call(k, record, call, sounds) {
            self.record_fatal(e.to_string());
        }
    }

    /// The traders' checks (scripted-motion-channels.md 4), once after
    /// each level update: `raise` raises an event on a trader (its object
    /// id) and gives the calls its function made on it. A call's fatal
    /// error ends the game; the scripts' error is returned.
    pub fn motion_channels_check<E>(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        sounds: &mut dyn crate::core::scripted_motion_channels::ChannelSounds,
        raise: &mut dyn FnMut(
            u16,
            crate::core::scripted_motion_channels::ChannelEvent,
        )
            -> Result<Vec<crate::core::scripted_motion_channels::ChannelCall>, E>,
    ) -> Result<(), E> {
        use crate::level_motion_channels::{Check, CheckError};
        if !self.motion_channels.take_due() {
            return Ok(());
        }
        let traders = self.motion_channels.traders();
        let ids: Vec<u16> = (traders.iter())
            .map(|&k| self.world.objects.instances[k].id)
            .collect();
        let (channels, mut level_traders) = self.traders(tree, data);
        let mut failed = None;
        for (&k, &id) in traders.iter().zip(&ids) {
            let Some(record) = channels.record_mut(k) else {
                continue;
            };
            let mut raise_on = |event| raise(id, event);
            let mut check = Check {
                k,
                traders: &mut level_traders,
                sounds: &mut *sounds,
                raise: &mut raise_on,
            };
            match record.check(&mut check) {
                Ok(()) => {}
                Err(CheckError::Script(e)) => return Err(e),
                Err(CheckError::Call(e)) => {
                    failed = Some(e.to_string());
                    break;
                }
            }
        }
        if let Some(e) = failed {
            self.record_fatal(e);
        }
        Ok(())
    }

    /// `r__detail_density` now (read when a cell is built,
    /// detail-objects.md 7; clamped to its range) and the wind strength *W*
    /// (weather-ambient-effects.md 4.3).
    pub fn set_detail_settings(&mut self, density: f32, wind: f32) {
        self.detail_density = density.clamp(level_details::DENSITY_MIN, level_details::DENSITY_MAX);
        self.wind = wind;
    }

    /// The wind strength *W* last given.
    pub fn wind(&self) -> f32 {
        self.wind
    }

    /// The detail objects' cache (tests and reports).
    pub fn details(&self) -> Option<std::cell::Ref<'_, LevelDetailObjects>> {
        self.details.as_ref().map(|d| d.borrow())
    }

    /// `r__geometry_lod`, `r1_ssa_lod_a` and `r1_ssa_lod_b`, taking effect
    /// at the next camera pass and frame (object-detail-level.md 1).
    pub fn set_geometry_lod(&mut self, geometry_lod: f32, ssa_lod_a: f32, ssa_lod_b: f32) {
        self.geometry_lod = [geometry_lod, ssa_lod_a, ssa_lod_b];
    }

    /// `rs_vis_distance`, taking effect at the next view update
    /// (r1-settings-scope.md 2.2).
    pub fn set_vis_distance(&mut self, vis_distance: f32) {
        self.vis_distance = vis_distance;
    }

    /// The size the level's frames are drawn at (the video mode), for the
    /// next update's camera pass: its view and size thresholds are those of
    /// the frame it is drawn into (#566).
    pub fn set_view_size(&self, resolution: Resolution) {
        self.view_size.set((resolution.width, resolution.height));
    }

    /// Sets or clears the WebXR stereo head pose and per-eye asymmetric inputs
    /// for the next update and scene (`docs/architecture/vr.md` §Stereo rendering).
    pub fn set_stereo_view(
        &self,
        stereo: Option<(
            crate::render::xr::Pose,
            [crate::render::xr::StereoEyeInput; 2],
        )>,
    ) {
        if stereo.is_none() {
            self.xr_stage.set(None);
        }
        self.stereo_view.set(stereo);
    }

    /// Enclosing head camera/frustum and per-eye [`crate::render::xr::EyeView`]s
    /// for the current near and far clip planes when stereo XR is active,
    /// anchored to [`Player::base_eye`] with unclamped 1:1 3D head translation
    /// and per-eye stereo baseline (`docs/architecture/vr.md` §Camera, movement
    /// and comfort).
    pub fn stereo_views(&self) -> Option<crate::render::xr::StereoViews> {
        let (head, eyes) = self.stereo_view.get()?;
        let stage = self.ensure_xr_stage(head);
        let world_head = self.xr_world_head(head);
        let eye_frame = crate::render::xr::Pose::from_feet_yaw(world_head.position, stage.yaw);
        let world_eyes = eyes.map(|mut e| {
            let rel = [
                e.pose.position[0] - head.position[0],
                e.pose.position[1] - head.position[1],
                e.pose.position[2] - head.position[2],
            ];
            e.pose = eye_frame.transform_pose(crate::render::xr::Pose {
                position: rel,
                orientation: e.pose.orientation,
            });
            e
        });
        let near = self.near.min(crate::render::xr::XR_WORLD_NEAR);
        crate::render::xr::StereoViews::new(
            world_head,
            world_eyes,
            near,
            self.environment.far_plane,
        )
    }

    /// The far plane in force (tests).
    pub fn far_plane(&self) -> f32 {
        self.environment.far_plane
    }

    /// `r__supersample` as the last video restart applied it.
    pub fn set_supersample(&mut self, supersample: u32) {
        self.supersample = supersample;
    }

    /// The settings of dynamic-lights.md 8 and `r1_glows_per_frame`.
    pub fn set_light_settings(&mut self, settings: LightSettings, glows_per_frame: u32) {
        self.lights.settings = settings;
        self.lights.glows_per_frame = glows_per_frame;
    }

    /// The frame's lights and glows from the latest frame's view, a frame
    /// of `dt` seconds (0 while paused), the detail pass ahead of the
    /// camera pass when `details` (a frame whose world is drawn).
    fn lights_frame(&mut self, dt: f32, details: bool) {
        // The frame's passes build their lists in the renderer's pool
        // (docs/architecture/memory.md, The allocator).
        crate::core::memory_manager::frame_lists(|| self.frame_passes(dt, details));
    }

    fn frame_passes(&mut self, dt: f32, details: bool) {
        let (w, h) = self.view_size.get();
        let FrameCamera {
            target,
            eye,
            fov_y_degrees: fov,
            view,
            projection,
            ..
        } = self.frame_camera(w, h);
        let e = &self.environment;
        let camera = LightCamera {
            eye,
            view,
            projection,
            far: e.far_plane,
        };
        let sun = (e.sun_dir, e.sun_color);
        tracing::trace_span!(target: "bench", "visibility.lights_prepare").in_scope(|| {
            (self.lights).prepare(&self.collision, eye, sun, self.visibility.get_mut())
        });
        if details {
            // The detail pass comes before the camera pass (detail-objects.md
            // 5.2); the frame's scene hands out its selection.
            tracing::info_span!("engine.details").in_scope(|| {
                self.details_pass(target, eye, fov, &view, &projection);
            });
        }
        tracing::info_span!("engine.visibility").in_scope(|| {
            tracing::trace_span!(target: "bench", "visibility.camera_pass")
                .in_scope(|| self.camera_pass(target, eye, fov, &view, &projection));
            let frustum = Frustum::view(&crate::render::world::multiply(&view, &projection));
            tracing::trace_span!(target: "bench", "visibility.dynamic_items")
                .in_scope(|| self.dynamic_items(dt, &frustum));
            tracing::trace_span!(target: "bench", "visibility.lights_finish").in_scope(|| {
                let (collision, visibility) = (&self.collision, self.visibility.get_mut());
                (self.lights).finish(collision, &camera, dt, visibility, &self.listed_lights);
                // The fade's entries from the eye of the frame's last traversal:
                // the last light pass's, else the camera's (portal-fade.md 2.1).
                // `dynamic_items` leaves the frame's lists unshared.
                if visibility.camera_sector().is_some()
                    && let Some(seen) = Arc::get_mut(&mut self.seen)
                {
                    let eye = self.lights.passes().last().map_or(eye, |p| p.eye);
                    let (ambient, entries) = (self.environment.ambient, &mut self.pass_lists.fade);
                    portal_fade_into(visibility, eye, ambient, &mut seen.fade, entries);
                }
            });
        });
    }

    /// The dynamic part of the camera pass (object-visibility.md 1, 3 –
    /// 6), with a camera sector: the light records, the object instances
    /// placed and the effect objects with a culling sphere, nearest first by
    /// their sphere centres (equal distances: lights, objects, effects, each
    /// in their order; unestablished), each handled once: its sector and
    /// frusta, then its cached occlusion test (lights: C ± R; objects:
    /// their model's box under their transform; effect objects: their
    /// instance's box), an effect object kept then advanced to the clock
    /// (particle-drawing.md 7.1 step 1). Keeps what the frame draws
    /// ([`Seen`]): these and the static draws of the pass's visuals (the
    /// portal fade follows the light passes). Keeps the light records
    /// listed, in their order. The entry of the frame's turn among those whose sphere is not outside
    /// `frustum`, the view frustum (object-visibility.md 2.4, 7), gets a
    /// full update of its approximate colour (object-projected-light.md
    /// 5.3) if it is an object drawn, `dt` the frame time in seconds.
    fn dynamic_items(&mut self, dt: f32, frustum: &Frustum) {
        use DynamicItem as Kind;
        let eye = self.camera().view.eye;
        let player = self.player_full_update(dt);
        let d2 = |c: Vec3| {
            let d = [c[0] - eye[0], c[1] - eye[1], c[2] - eye[2]];
            (d[0] * d[0] + d[1] * d[1]) + d[2] * d[2]
        };
        let objects = &self.world.objects;
        let visibility = self.visibility.get_mut();
        visibility
            .objects
            .resize(objects.instances.len(), Item::default());
        // The latest frame's lists, refilled in place where the frame drawn
        // with them has let them go.
        if Arc::get_mut(&mut self.seen).is_none() {
            self.seen = Arc::default();
        }
        let seen = Arc::get_mut(&mut self.seen).expect("the pass's lists held once");
        seen.pass = seen.pass.wrapping_add(1);
        let PassLists {
            receivers,
            taken,
            new,
            ..
        } = &mut self.pass_lists;
        tracing::trace_span!(target: "bench", "dynamic.static_draws").in_scope(|| {
            visibility.static_draws_into(self.world.draw_items.len(), &mut seen.items);
            visibility.billboards_into(&mut seen.billboards);
        });
        if seen.objects.len() == objects.instances.len() {
            seen.objects.fill(false);
        } else {
            seen.objects.clear();
            seen.objects.resize(objects.instances.len(), false);
        }
        seen.effects.clear();
        seen.fade.clear();
        seen.cells.clear();
        seen.receivers.clear();
        receivers.clear();
        let mut listed = std::mem::take(&mut self.listed_lights);
        listed.clear();
        if visibility.camera_sector().is_some() {
            let mut items = std::mem::take(&mut self.dynamic);
            // Spatial index query (object-visibility.md 2.3, 2.4): returns
            // entries whose sphere is not outside `frustum`, except root-held
            // entries outside ±1024 when the ±2048 root box is outside
            // `frustum`. Off-query entries are neither sorted nor refreshed
            // (section 4: an entry that moved but is not returned keeps its
            // mark).
            let root_in_view =
                (eye[0].abs() <= 2048.0 && eye[1].abs() <= 2048.0 && eye[2].abs() <= 2048.0)
                    || frustum
                        .sphere_box(
                            frustum.all(),
                            [0.0; 3],
                            3547.2412,
                            [-2048.0; 3],
                            [2048.0; 3],
                        )
                        .is_some();
            let in_query = |c: Vec3, r: f32| -> bool {
                if !root_in_view {
                    let limit = 1024.0 - r;
                    if !(c[0].abs() <= limit && c[1].abs() <= limit && c[2].abs() <= limit) {
                        return false;
                    }
                }
                frustum.meets(c, r)
            };
            tracing::trace_span!(target: "bench", "dynamic.gather_sort").in_scope(|| {
                items.clear();
                for (id, r) in self.lights.lights.iter() {
                    if r.active && in_query(r.centre, r.radius) {
                        items.push((d2(r.centre), items.len() as u32, Kind::Light(id)));
                    }
                }
                for (k, t) in self.placements.iter().enumerate() {
                    let (Some(t), Some(i)) = (t, objects.instances.get(k)) else {
                        continue;
                    };
                    let h = &objects.models[i.model].header;
                    let c = volya_engine_formats::model::transform_point(t, h.sphere_centre);
                    if in_query(c, h.sphere_radius) {
                        items.push((
                            d2(c),
                            items.len() as u32,
                            Kind::Object(k, [c[0], c[1], c[2], h.sphere_radius]),
                        ));
                    }
                }
                if let Some(effects) = &self.effects {
                    for (i, p) in effects.indexed() {
                        if let Some(s) = p.registered()
                            && in_query(s.centre, s.radius)
                        {
                            let [x, y, z] = s.centre;
                            items.push((
                                d2(s.centre),
                                items.len() as u32,
                                Kind::Effect(i, [x, y, z, s.radius]),
                            ));
                        }
                    }
                }
                for g in self.lights.glows.iter() {
                    if in_query(g.position, g.radius) {
                        items.push((d2(g.position), items.len() as u32, Kind::Glow));
                    }
                }
                // Equal distances in push order, as a stable sort keeps them,
                // without the stable sort's buffer.
                items.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            });
            // hud-first-person-model.md 5.4: the first-person step, ahead
            // of the objects (light-shadows-projection.md 3.2), puts the
            // player through the receiver test, the frame's one taking of
            // it (object-projected-light.md 3.1: receivers.len() < 100
            // holds, it being the first).
            if let Some(r) = player
                && let Some(sector) = visibility.sector_of(&self.collision, r.centre)
            {
                receivers.push((r, sector));
            }
            let turn = self.projected.estimates.turn(items.len());
            let e = &self.environment;
            let env = crate::projected_light::LightEnvironment {
                ambient: e.ambient,
                hemi: [e.hemi_color[0], e.hemi_color[1], e.hemi_color[2]],
                sun_color: e.sun_color,
            };
            let (collision, random) = (&self.collision, &self.random);
            let settings = self.lights.settings;
            let placements = &self.placements;
            tracing::trace_span!(target: "bench", "dynamic.items_loop").in_scope(|| {
                for (j, (_, _, kind)) in items.drain(..).enumerate() {
                    match kind {
                        Kind::Light(id) => {
                            let shown = self.lights.lights.handle(id, &settings, |t| {
                                visibility.reached(t.sector, t.centre, t.radius).is_some()
                                    && random.with(|g| {
                                        visibility.cached_visible(t.cache, t.min, t.max, g)
                                    })
                            });
                            if shown {
                                listed.push(id);
                            }
                        }
                        Kind::Object(k, sphere) => {
                            let Some(t) = placements[k].as_ref() else {
                                continue;
                            };
                            let h = &objects.models[objects.instances[k].model].header;
                            let mut item = visibility.objects[k];
                            let shown_box = random.with(|g| {
                                visibility.item_seen_box(
                                    &mut item,
                                    sphere,
                                    || object_box(t, h.box_min, h.box_max),
                                    collision,
                                    g,
                                )
                            });
                            visibility.objects[k] = item;
                            let Some((lo, hi)) = shown_box else {
                                continue;
                            };
                            seen.objects[k] = true;
                            let centre = [sphere[0], sphere[1], sphere[2]];
                            if turn == Some(j) {
                                // L_dynamic_props = (0.5 s, 0.5 s, 0.5 s, 0.5 h).
                                let props = (objects.draws.iter())
                                    .find(|d| d.instance == k)
                                    .map_or([0.0; 4], |d| d.dynamic_props);
                                let inputs = crate::projected_light::UpdateInputs {
                                    frame: self.frames,
                                    dt,
                                    env: &env,
                                    lights: &self.lights.lights,
                                    collision,
                                };
                                self.projected.estimates.full_update(
                                    k,
                                    (centre, sphere[3]),
                                    (2.0 * props[3], 2.0 * props[0]),
                                    crate::projected_light::receives_shadows(
                                        &objects.instances[k].class_id,
                                    ),
                                    &inputs,
                                );
                            }
                            // A receiver of the frame (object-projected-light.md
                            // 3.1), in the order the objects are taken.
                            if let Some(sector) = item.sector
                                && receivers.len() < crate::projected_light::SLOTS
                                && crate::projected_light::receives_shadows(
                                    &objects.instances[k].class_id,
                                )
                                && crate::projected_light::close_enough(eye, centre, sphere[3])
                            {
                                receivers.push((
                                    crate::projected_light::Receiver {
                                        instance: k,
                                        centre,
                                        radius: sphere[3],
                                        min: lo,
                                        max: hi,
                                    },
                                    sector,
                                ));
                            }
                        }
                        Kind::Effect(i, sphere) => {
                            let Some(effects) = &mut self.effects else {
                                continue;
                            };
                            let Some(p) = effects.get(i) else { continue };
                            // The object's box (occlusion-tests.md 6) of the
                            // instance's box (P2 5.1), the object's transform
                            // the identity (level-placed-effects.md 3). An
                            // empty box (particle-lifecycle.md 8.1) gives NaN
                            // and infinite values, tested as occlusion-tests.md
                            // 6 "An empty box" says.
                            if visibility.effects.len() <= i {
                                visibility.effects.resize(i + 1, Item::default());
                            }
                            let mut item = visibility.effects[i];
                            let shown = random
                                .with(|g| {
                                    visibility.item_seen_box(
                                        &mut item,
                                        sphere,
                                        || {
                                            let b = p.instance.bounds();
                                            object_box(
                                                &crate::core::particles::IDENTITY,
                                                b.min,
                                                b.max,
                                            )
                                        },
                                        collision,
                                        g,
                                    )
                                })
                                .is_some();
                            visibility.effects[i] = item;
                            // Drawn: advanced, then queued with the frame.
                            if shown {
                                effects.draw_update(i);
                                seen.effects.push(i);
                            }
                        }
                        Kind::Glow => {}
                    }
                }
            });
            self.dynamic = items;
            // The slots and the cells drawn (object-projected-light.md 3.2,
            // 3.3, 4, 5).
            tracing::trace_span!(target: "bench", "dynamic.projected").in_scope(|| {
                taken.clear();
                taken.extend(receivers.iter().map(|r| r.0));
                (self.projected).frame(
                    self.frames,
                    self.global_ms,
                    taken,
                    &mut seen.receivers,
                    new,
                );
                for &(k, slot) in new.iter() {
                    let (r, sector) = receivers[k];
                    let Some(d) = seen.receivers.iter().find(|d| d.slot == slot) else {
                        continue;
                    };
                    let (c, h) = (d.centre, d.h);
                    let mut draws = Vec::new();
                    visibility.cell_draws(
                        sector,
                        [c[0] - h, c[1] - h - 7.0, c[2] - h],
                        [c[0] + h, c[1], c[2] + h],
                        &mut draws,
                    );
                    // As of the receiver's last full update (4.2).
                    let a = self.projected.estimates.colour(r.instance);
                    self.projected.set_cell(crate::projected_light::CellDraw {
                        version: 0,
                        slot,
                        centre: c,
                        h,
                        clear: crate::projected_light::clear_bytes(a),
                        draws,
                    });
                }
            });
        }
        seen.cells.extend(self.projected.cells().cloned());
        let player = objects.instances.len();
        self.projected.player.slot = (seen.receivers.iter())
            .find(|r| r.instance == player)
            .copied();
        self.listed_lights = listed;
    }

    /// The player's full update of the frame (object-projected-light.md
    /// 5.2, 5.3: the view entity's, before the objects drawn,
    /// sound-weather-ambient.md 4.3), `dt` the frame time in seconds: its
    /// sun visibility, its approximate colour (its sky visibility is
    /// updated with the frame's sky rays, [`Self::objects_gathered`]) and
    /// its `L_dynamic_props` (model-shading.md 6). The player as a
    /// receiver candidate (3.1) when the first-person step acts
    /// (hud-first-person-model.md 5.1: `hud_weapon` on, the player the
    /// view entity in first-person view, always here, TODO(#1057)),
    /// receives shadows (3.1 rule 2) and is close enough (rule 4); its
    /// sector (rule 5) is the caller's.
    fn player_full_update(&mut self, dt: f32) -> Option<crate::projected_light::Receiver> {
        let transform = self.player_transform();
        let (c, radius) = self.player_sphere;
        let centre = volya_engine_formats::model::transform_point(&transform, c);
        let o = object_light::ray_origin(centre, radius);
        let d_b = crate::core::lights::sun_b_direction(self.environment.sun_dir);
        let collision = &self.collision;
        let frame = self.frames;
        (self.projected.player).sun_update(frame, dt, || {
            object_light::sun_visibility(collision, o, d_b) > 0.0
        });
        let h = self.sky_visibility.read(frame, self.frame_s);
        let s = self.projected.player.sun.read(frame, dt);
        self.projected.player.props = object_light::dynamic_props(h, s);
        let e = &self.environment;
        let env = crate::projected_light::LightEnvironment {
            ambient: e.ambient,
            hemi: [e.hemi_color[0], e.hemi_color[1], e.hemi_color[2]],
            sun_color: e.sun_color,
        };
        let inputs = crate::projected_light::UpdateInputs {
            frame,
            dt,
            env: &env,
            lights: &self.lights.lights,
            collision,
        };
        let instance = self.world.objects.instances.len();
        let shadows = crate::projected_light::receives_shadows("O_ACTOR");
        (self.projected.estimates).full_update(
            instance,
            (centre, radius),
            (h, s),
            shadows,
            &inputs,
        );
        let eye = self.camera().view.eye;
        let acts = self.hud_weapon && self.character.is_some();
        if !(acts && shadows && crate::projected_light::close_enough(eye, centre, radius)) {
            return None;
        }
        let (min, max) = object_box(&transform, self.player_box.0, self.player_box.1);
        Some(crate::projected_light::Receiver {
            instance,
            centre,
            radius,
            min,
            max,
        })
    }

    /// The camera pass (visibility-scope.md 1) of the latest frame's view
    /// at target `(tw, th)`.
    fn camera_pass(
        &mut self,
        (tw, th): (u32, u32),
        eye: Vec3,
        fov: f32,
        view: &Mat4,
        projection: &Mat4,
    ) {
        let [lod, a, b] = self.geometry_lod;
        let thresholds = Thresholds::new(tw, th, fov, lod, a, b);
        let view = View {
            frame: self.frame as u32,
            view_projection: crate::render::world::multiply(view, projection),
            eye,
            menu_shown: false,
        };
        let (collision, visibility) = (&self.collision, self.visibility.get_mut());
        (self.random).with(|g| visibility.camera_pass(view, &thresholds, collision, g));
    }

    /// The latest camera pass.
    pub fn visibility(&self) -> std::cell::Ref<'_, LevelVisibility> {
        self.visibility.borrow()
    }

    /// The level's placed effects (level-placed-effects.md).
    pub fn effects(&self) -> Option<&PlacedEffects> {
        self.effects.as_ref()
    }

    /// Leaves the effects out of the frames drawn, or draws them again
    /// (tests compare frames with and without them).
    pub fn set_effects_drawn(&mut self, drawn: bool) {
        self.effects_drawn = [drawn; 6];
    }

    /// Draws only the effect objects of `origins` (tests).
    pub fn set_effect_origins_drawn(&mut self, origins: &[Origin]) {
        self.effects_drawn = [
            Origin::Placed,
            Origin::Zone,
            Origin::Weather,
            Origin::Artefact,
            Origin::Impact,
            Origin::Weapon,
        ]
        .map(|o| origins.contains(&o));
    }

    /// The effect objects the latest camera pass kept, queued for a frame
    /// at `resolution` (particle-drawing.md 7.1, 7.2), into the scene's
    /// lists.
    fn particle_draws(&self, resolution: Resolution, frame: &FrameCamera, lists: &mut SceneLists) {
        if frame.stereo.is_none() {
            self.view_size.set((resolution.width, resolution.height));
        }
        let (out, vertices) = (
            refilled(&mut lists.particles),
            refilled(&mut lists.particle_vertices),
        );
        let Some(effects) = self.effects.as_ref() else {
            return;
        };
        let camera = crate::core::particles::sprite::Camera {
            eye: frame.eye,
            forward: frame.forward,
            up: frame.up,
        };
        let ((w, h), fov) = (frame.target, frame.fov_y_degrees);
        let ssa_min = crate::render::world::ssa_min(w, h, fov, self.geometry_lod[0]);
        let origin = |o: Origin| match o {
            Origin::Placed => 0,
            Origin::Zone => 1,
            Origin::Weather => 2,
            Origin::Artefact => 3,
            Origin::Impact => 4,
            Origin::Weapon => 5,
        };
        // Of the origins drawn (tests).
        let records = &mut lists.records;
        records.clear();
        records.extend((self.seen.effects.iter().copied()).filter(|&i| {
            effects
                .get(i)
                .is_some_and(|p| self.effects_drawn[origin(p.origin)])
        }));
        particle_drawing::queue(
            effects,
            records,
            &self.world.particle_shaders,
            &camera,
            ssa_min,
            (out, vertices),
        );
    }

    /// What the engine interface reports of the placed effects.
    pub fn effects_report(&self) -> EffectsReport {
        effects_report(self.effects.as_ref())
    }

    /// The offline simulation.
    pub fn simulation(&self) -> Option<Ref<'_, Simulation>> {
        Ref::filter_map(self.simulation.borrow(), |s| s.simulation.as_ref()).ok()
    }

    /// What switched online or offline, or was removed, since the last
    /// call: the scripts' objects follow it (script API M 2.1).
    pub fn take_script_changes(&mut self) -> Changes {
        std::mem::take(&mut self.script_changes)
    }

    /// The events on the level's objects for the scripts since the last
    /// call (script API O 4), in order, by receiver: the player's death
    /// (id 8), then the items used up on it (15), the items that entered
    /// its inventory (27) and those that left it (28), the last two by
    /// comparing its items with the previous call's (our choice: the first
    /// call raises none, the items it starts with being there before any
    /// callback is set).
    pub fn take_object_events(&mut self) -> Vec<(u16, ObjectEvent)> {
        let mut events = std::mem::take(&mut self.object_events);
        let Some(c) = &mut self.character else {
            return events;
        };
        let owner = c.owner.id;
        for item in c.take_used() {
            events.push((owner, ObjectEvent::UseItem { item: Some(item) }));
        }
        let items = &c.inventory.items;
        let Some(before) = &mut self.script_items else {
            self.script_items = Some(items.iter().map(|i| i.id).collect());
            return events;
        };
        let same = before.len() == items.len() && before.iter().zip(items).all(|(&b, i)| b == i.id);
        if !same {
            for i in items.iter().filter(|i| !before.contains(&i.id)) {
                events.push((owner, ObjectEvent::OnItemTake { item: Some(i.id) }));
            }
            for &id in before
                .iter()
                .filter(|&&id| items.iter().all(|i| i.id != id))
            {
                events.push((owner, ObjectEvent::OnItemDrop { item: Some(id) }));
            }
            before.clear();
            before.extend(items.iter().map(|i| i.id));
        }
        events
    }

    /// The object the player's use action targeted since the last call
    /// (script API M 6.3).
    pub fn take_used(&mut self) -> Option<u16> {
        self.used.take()
    }

    /// The player's part of a frame for the active slot
    /// (docs/behavior/active-slot.md): the climbing flag's blocking (6),
    /// the frame for the marked one (8), then the slot keys, cycling, quick
    /// use (4, 5.1, 9) and the wheel (5.2), which reach the player with no
    /// window open (`KB` 5) and are handled while it is alive (`use` 1.2;
    /// TODO(#1133): a monster's control of the player filters them). The
    /// inventory's update that switches the item in the hands is the
    /// player's scheduled update's ([`CharacterState::update`]).
    fn slot_frame(&mut self, input: &Input) {
        let fire = self.fire_frame();
        let climbing = self.player.state().flags.climbing;
        if climbing != self.climbing {
            self.climbing = climbing;
            self.block_player_slots(RIFLE_SLOT_MASK, climbing);
        }
        let frame = self.frame;
        let x = self.player_transform();
        let Some(c) = &mut self.character else {
            return;
        };
        c.inventory.set_frame(frame);
        // throwing-hands.md: what the throwables read of the player;
        // physics-throwing.md 2: its camera manager (weapon-firing.md 6.1)
        // and its transform's rows.
        c.inventory.set_throw_holder(ThrowHolder {
            now: self.global_ms as u32,
            time_delta: self.time_delta,
            dead: !c.conditions.alive(),
            id: c.owner.id,
            eye: fire.origin,
            look: fire.direction,
            rows: std::array::from_fn(|r| [x[r][0], x[r][1], x[r][2]]),
            offset: self.thrown.offset,
        });
        // TODO(#1533): nor while the player-input switch is on.
        if self.controls.keys_only.is_some() || !c.conditions.alive() {
            return;
        }
        // The item in the hands is offered each action first; no item kind
        // takes these (4.1).
        for action in self.controls.slot_actions(input) {
            let class = match action {
                SlotAction::Key(key) => {
                    c.inventory.slot_key(key);
                    continue;
                }
                SlotAction::Next | SlotAction::Prev => {
                    c.inventory.cycle(action == SlotAction::Next);
                    continue;
                }
                SlotAction::Bandage => BANDAGE_CLASS,
                SlotAction::Medkit => MEDKIT_CLASS,
            };
            match c.quick_use(class) {
                Ok(Some(item)) => self.quick_used.push(item),
                Ok(None) => {}
                Err(e) => {
                    self.fatal.get_or_insert(e.to_string());
                }
            }
        }
        // 5.2: one wheel event a frame with its total, offered to the item
        // in the hands first as a press of `wpn_zoom_dec` (positive) or
        // `wpn_zoom_inc`, which a zoomed weapon takes (weapon-zoom.md 2;
        // TODO(#1713): active-slot.md 5.2 has only a zoom that can change
        // take it).
        let total = self.controls.wheel_total(input);
        if total != 0 {
            let action = if total > 0 {
                WeaponAction::ZoomDec
            } else {
                WeaponAction::ZoomInc
            };
            let sprint = self.player.state().flags.sprint;
            let (now, random) = (self.global_ms as u32, &self.random);
            let crt = &self.dispersion.crt;
            let draw = &mut || random.next_k();
            let taken =
                (c.inventory).weapon_action(action, now, sprint, fire, draw, &mut || crt.next_k());
            if !taken {
                c.inventory.cycle(total > 0);
            }
        }
    }

    /// What the player gives its weapons' shots this frame
    /// (weapon-firing.md 6.1, 6.2): the frame time, its camera's position
    /// and direction (believed the first-person eye and look direction),
    /// `g_game_difficulty` and its id.
    fn fire_frame(&self) -> FireFrame {
        let view = self.camera().view;
        let difficulty = match self.difficulty.as_deref() {
            Some("gd_novice") => Some(0),
            Some("gd_stalker") => Some(1),
            Some("gd_veteran") => Some(2),
            Some("gd_master") => Some(3),
            _ => None,
        };
        FireFrame {
            dt: self.frame_time,
            origin: view.eye,
            direction: view.direction,
            difficulty,
            holder: self.character.as_ref().map_or(0, |c| c.owner.id),
            dispersion: (self.dispersion.player).map_or(0.0, |p| p.term(&self.player_aim())),
            player: true,
        }
    }

    /// The player's update's zoom part (weapon-zoom.md 5, after this
    /// frame's weapon actions; our order): the zoom inertia added or
    /// removed as the weapons' zooming asked (4, 7); the aiming flag
    /// cleared; the camera step (view-projection.md 3.1): the field of
    /// view, 67.5 or the zoomed weapon in the active slot's, which the
    /// player's camera manager smooths (1 step 2, over `f_time_delta`),
    /// then its effects, the zoom inertia (7) and the shot effect
    /// (weapon-recoil.md 5) turning the view's direction;
    /// then, with the item in the active slot a zoomed weapon, the zoom
    /// inertia's parameters from its dispersion and the flag set. The
    /// movement reads the flag from the next frame.
    fn aim_frame(&mut self) {
        let Some(c) = &mut self.character else {
            return;
        };
        for event in c.inventory.take_zoom_events() {
            match event {
                ZoomEvent::InertiaAdded(base, keys) => {
                    let effect = self.camera_effects.find_or_add(ZOOM_INERTIA, || {
                        let mut effect = ZoomInertia::new(base);
                        effect.keys = keys;
                        PlayerCameraEffect::ZoomInertia(effect)
                    });
                    if let Some(effect) = effect.zoom_inertia() {
                        effect.set_seed(self.zoom.seed);
                    }
                }
                ZoomEvent::InertiaRemoved => {
                    self.camera_effects.remove(ZOOM_INERTIA);
                }
            }
        }
        self.zoom.aiming = false;
        let zoomed = (c.inventory.weapon_in_hands_with_addons()).filter(|(w, _)| w.zoomed);
        let fov = zoomed.map_or(zoom::UNZOOMED, |(w, addons)| w.fov(addons));
        self.player.set_fov(fov, self.frame_time);
        // view-projection.md 1 step 3, script-api-effects-and-weather.md
        // 6.2: the effects from the last added to the first, each given
        // the direction the one before left; the direction renormalised
        // after them. The zoom inertia's time is the frame's elapsed
        // milliseconds, the shot effect's `f_time_delta`.
        let (elapsed, dt) = (self.time_delta, self.frame_time);
        let mut d = self.player.view().direction;
        let mut processed = false;
        self.camera_effects.update(|effect| {
            processed = true;
            d = match effect {
                PlayerCameraEffect::ZoomInertia(z) => z.process(d, elapsed),
                PlayerCameraEffect::Shot(s) => s.process(d, dt),
            };
            true
        });
        if processed {
            self.player.set_view_direction(d);
        }
        if zoomed.is_some() {
            let effect = self.camera_effects.find_mut(ZOOM_INERTIA);
            if let Some(effect) = effect.and_then(PlayerCameraEffect::zoom_inertia) {
                effect.parameters(self.dispersion.theta);
            }
            self.zoom.aiming = true;
        }
        self.player.aiming = self.zoom.aiming;
    }

    /// The player's aiming flag (weapon-zoom.md 5).
    pub fn aiming(&self) -> bool {
        self.zoom.aiming
    }

    /// The player's inputs to its dispersion term (weapon-dispersion.md
    /// 1.5): the aiming flag, set when the item in the active slot is a
    /// zoomed weapon (weapon-zoom.md 5).
    fn player_aim(&self) -> PlayerAim {
        let weapon = (self.character.as_ref()).and_then(|c| c.inventory.weapon_in_hands());
        let aiming = self.zoom.aiming;
        let state = self.player.state();
        let v = state.velocity;
        PlayerAim {
            aiming,
            weapon: weapon.map(|w| {
                let factors = (w.dispersion.as_ref()).map_or_else(Default::default, |c| c.factors);
                (factors, w.zoom_progress)
            }),
            crouched: state.flags.crouch,
            runs: dispersion::runs(self.player.settings.always_run, &state.flags, aiming),
            body_speed: (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(),
            camera_speed: self.dispersion.camera_speed.speed,
        }
    }

    /// The player's client update's part in the dispersion
    /// (weapon-dispersion.md 1.7, 3): the camera speed (its eye before
    /// camera effects, believed), then the crosshair's value.
    // TODO(#1057, #1762): not while the player is in a holder.
    fn dispersion_frame(&mut self) {
        let eye = self.player.base_eye();
        (self.dispersion.camera_speed).update(eye, self.player.frame_time());
        let fire = self.fire_frame();
        let theta = (self.character.as_mut()).and_then(|c| c.inventory.dispersion_in_hands(fire));
        self.dispersion.theta = theta.unwrap_or(0.0);
        self.dispersion.crosshair = match theta {
            None => 0.0,
            Some(theta) if self.dispersion.dynamic_crosshair => theta,
            Some(_) => dispersion::STATIC_CROSSHAIR,
        };
    }

    /// The crosshair's value *x* (weapon-dispersion.md 3), radians: the
    /// one its target radius follows
    /// ([`dispersion::crosshair_radius`]; drawn by HUD 6).
    pub fn crosshair_dispersion(&self) -> f32 {
        self.dispersion.crosshair
    }

    /// `cl_dynamiccrosshair` is `on` (weapon-dispersion.md 3).
    pub fn set_dynamic_crosshair(&mut self, on: bool) {
        self.dispersion.dynamic_crosshair = on;
    }

    /// The player's weapon actions of a frame (weapon-firing.md 2.2, 5.2),
    /// passed to the item in the hands while the player is alive; the
    /// controls let presses through only as `KB` 5 does.
    // TODO(#1533): nor while the player-input switch is on.
    fn weapon_frame(&mut self, actions: &[WeaponAction], fire: FireFrame) {
        let sprint = self.player.state().flags.sprint;
        let (now, random) = (self.global_ms as u32, &self.random);
        let crt = &self.dispersion.crt;
        let Some(c) = self.character.as_mut().filter(|c| c.conditions.alive()) else {
            return;
        };
        for &action in actions {
            // weapon-zoom.md 2: `wpn_zoom` reaching the inventory records
            // the zoom seed. TODO(#1875): the level's asynchronous
            // server time; the global clock stands in.
            if matches!(action, WeaponAction::ZoomPress | WeaponAction::ZoomRelease) {
                self.zoom.seed = now;
            }
            // weapon-recoil.md 9: `wpn_fire` likewise sets the shot seed,
            // from the same time (TODO(#1875)).
            if matches!(action, WeaponAction::FirePress | WeaponAction::FireRelease) {
                self.recoil.seed = now;
            }
            let draw = &mut || random.next_k();
            (c.inventory).weapon_action(action, now, sprint, fire, draw, &mut || crt.next_k());
            // throwing-hands.md 5.1, active-slot.md 7.
            c.inventory.throwable_action(action);
        }
    }

    /// The boxes the player's weapons' returned rounds asked for since the
    /// last call, made as items of the player (weapon-reloading.md 4.3,
    /// believed a short time later: here before the next frame) with ids
    /// from the level and placed by player-state.md 3.3, each holding its
    /// rounds. A section that is not an item's is an error, fatal as in the
    /// original.
    pub fn make_returned_boxes(&mut self, system: &Config) -> io::Result<()> {
        use crate::core::character::inventory::{ItemConfig, ItemState};
        for (section, rounds) in std::mem::take(&mut self.boxes_made) {
            let config = ItemConfig::read(system, &section)?;
            let id = self.take_item_id()?;
            let Some(c) = &mut self.character else {
                return Ok(());
            };
            let mut item = InventoryItem::create(config, id, None, c.owner.id, "");
            item.state = ItemState::Ammunition {
                rounds_left: rounds,
            };
            c.inventory.take(item);
        }
        Ok(())
    }

    /// `f_time_delta` (script API B 3.3), seconds, before a frame: the
    /// weapons' frame time.
    pub fn set_frame_time(&mut self, seconds: f32) {
        self.frame_time = seconds;
    }

    /// `time_delta` (script API B 3.3), milliseconds, before a frame: the
    /// throwables' (throwing-hands.md 4).
    pub fn set_time_delta(&mut self, ms: u32) {
        self.time_delta = ms;
    }

    /// The log lines the level wrote since the last call, oldest first.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The force indicator's progress while the player holds a throw
    /// (throwing-hands.md 9), `None` while it is not drawn.
    // TODO(#193): drawn by the HUD (HUD 23), shown only while the view is
    // the player's first-person camera.
    pub fn throw_indicator(&self) -> Option<f32> {
        let c = self.character.as_ref()?;
        c.inventory.throwable_in_hands()?.indicator()
    }

    /// Loads the motion lists of the player's weapons that have none yet
    /// ([`LevelScreen::load_weapon`]) and the grenades' and the bolt's
    /// keys and motions (throwing-hands.md 1). A missing key or model, or
    /// an empty list, is an error, fatal as in the original.
    pub fn load_weapon_motions(&mut self, tree: &dyn Vfs, data: &GameData) -> io::Result<()> {
        let Some(mut c) = self.character.take() else {
            return Ok(());
        };
        let mut loaded = Ok(());
        for item in &mut c.inventory.items {
            if item.weapon.as_ref().is_some_and(|w| w.motions.is_none()) {
                loaded = self.load_weapon(item, tree, data, true);
                if loaded.is_err() {
                    break;
                }
            }
        }
        self.character = Some(c);
        loaded?;
        let Some(c) = &mut self.character else {
            return Ok(());
        };
        // throwing-hands.md 1: the throwables' keys and motions, each
        // section's once.
        for item in &mut c.inventory.items {
            let Some(t) = item.throwable.as_mut().filter(|t| t.config.is_none()) else {
                continue;
            };
            let section = &item.config.section;
            if !self.throw_configs.contains_key(section) {
                let visual = weapons::hud_visual(&data.system, section)?;
                let path = crate::objects::locate_model(tree, data, &self.world.dir, &visual)?;
                let cycles =
                    crate::level_motions::model_cycles(tree, data, &self.world.dir, &path)?;
                let config = ThrowConfig::read(&data.system, section, &cycles)?;
                self.throw_configs.insert(section.clone(), Arc::new(config));
            }
            t.config = self.throw_configs.get(section).cloned();
        }
        // hud-first-person-model.md 1.1, 1.2: each hud item's record of its
        // hud section, made once per hud section; its model instance gets
        // its motions.
        for item in &mut c.inventory.items {
            let section = item.config.section.clone();
            let Some(hud) = item.hud_mut().filter(|h| h.record.is_none()) else {
                continue;
            };
            let Some(name) = first_person_model::hud_section(&data.system, &section) else {
                continue;
            };
            let record = self.first_person.record(&data.system, name)?;
            if let Some(k) = self.first_person.instance(name) {
                let objects = &self.world.objects;
                let m = objects.instances[k].model;
                let (loaded, names) = (&objects.models[m], &objects.names);
                let dir = &self.world.dir;
                (self.motions).animate(k, m, || {
                    crate::level_motions::model_motions(tree, data, dir, loaded, names)
                })?;
            }
            hud.record = Some(record);
        }
        Ok(())
    }

    /// Loads weapon `item`'s motion lists (weapon-states.md 3.1: built
    /// when the weapon is loaded), each weapon section's once: its hud
    /// section's first-person model's cycles read from `tree`; and its
    /// keys read when the weapon is loaded: hit probabilities, dispersion,
    /// shot effects, attachment, recoil, zoom, the knife's and the firing
    /// keys (weapon-firing.md 2.1, 5.1, 6.3); then it comes online with its
    /// magazine (weapon-dispersion.md 1.3). Its holder is the player when
    /// `player` (whose dispersion keys and weapon bones are read with its
    /// first weapon's, and whose queue the current fire mode becomes,
    /// weapon-firing.md 5.2), else a stalker (whose queue stays as set,
    /// and whose weapon's hit probability the bullets' flight reads by its
    /// id, bullet-flight.md 4.4 step 2). A missing key or model, or an
    /// empty list, is an error, fatal as in the original.
    pub fn load_weapon(
        &mut self,
        item: &mut InventoryItem,
        tree: &dyn Vfs,
        data: &GameData,
        player: bool,
    ) -> io::Result<()> {
        let Some(w) = item.weapon.as_mut() else {
            return Ok(());
        };
        // weapon-dispersion.md 1.5: the player's keys, read here with
        // its first weapon's.
        if player && self.dispersion.player.is_none() {
            let actor = spawn::ACTOR_SECTION;
            self.dispersion.player = Some(PlayerDispersion::read(&data.system, actor)?);
        }
        let section = &item.config.section;
        // bullet-flight.md 4.4: its hit probabilities.
        w.hit_probability = flight::weapon_hit_probabilities(&data.system, section)?;
        if !player {
            (self.bullets.weapon_probabilities).insert(item.id, w.hit_probability[0]);
        }
        // weapon-dispersion.md 1: every weapon's dispersion keys.
        if !self.dispersion.weapons.contains_key(section) {
            let config = Arc::new(DispersionConfig::read(&data.system, section)?);
            self.dispersion.weapons.insert(section.clone(), config);
        }
        w.dispersion = self.dispersion.weapons.get(section).cloned();
        // shot-effects.md 2: the effect keys and the hud section's
        // points, whose fire bone the first-person model must have
        // (2.4).
        if !self.weapon_effects.contains_key(section) {
            let keys = EffectKeys::read(&data.system, section, w.kind)?;
            let visual = weapons::hud_visual(&data.system, section)?;
            let path = crate::objects::locate_model(tree, data, &self.world.dir, &visual)?;
            let bone = fire_bone(tree, &path, &keys.hud.fire_bone, section)?;
            (self.weapon_effects).insert(section.clone(), (Arc::new(keys), bone));
        }
        w.effect_keys = self.weapon_effects.get(section).map(|(k, _)| k.clone());
        // weapon-attachment.md 1.1, 1.2: its keys, and the player's
        // weapon bones (4.1), for its transform update.
        self.held_weapons.keys(&data.system, section)?;
        if player {
            self.held_weapons.bones(&data.system, spawn::ACTOR_SECTION);
        }
        if !self.weapon_motions.contains_key(section) {
            let visual = weapons::hud_visual(&data.system, section)?;
            let path = crate::objects::locate_model(tree, data, &self.world.dir, &visual)?;
            let cycles = crate::level_motions::model_cycles(tree, data, &self.world.dir, &path)?;
            let motions = WeaponMotions::read(&data.system, section, w.kind, &cycles)?;
            self.weapon_motions
                .insert(section.clone(), Arc::new(motions));
        }
        w.motions = self.weapon_motions.get(section).cloned();
        // weapon-recoil.md 1.1: every weapon's recoil keys.
        if !self.recoil.keys.contains_key(section) {
            let keys = RecoilKeys::read(&data.system, section)?;
            self.recoil.keys.insert(section.clone(), Arc::new(keys));
        }
        w.recoil = self.recoil.keys.get(section).cloned();
        // weapon-zoom.md 1, 3.1, 6, 7: every weapon's zoom keys.
        if !self.zoom.configs.contains_key(section) {
            let config = ZoomConfig::read(&data.system, &item.config, w.kind)?;
            self.zoom.configs.insert(section.clone(), Arc::new(config));
        }
        if let Some(z) = self.zoom.configs.get(section) {
            w.set_zoom(Arc::clone(z), weapons::addons_of(&item.state));
        }
        // The binoculars' `wpn_fire` is their zoom (weapon-states.md 7,
        // weapon-zoom.md 2): they never fire.
        if w.kind == WeaponKind::Binoculars {
            return Ok(());
        }
        // knife.md 1: the knife's own keys.
        if w.kind == WeaponKind::Knife {
            if !self.weapon_knife.contains_key(section) {
                let config = Arc::new(KnifeConfig::read(&data.system, section)?);
                self.weapon_knife.insert(section.clone(), config);
            }
            if let Some(knife) = self.weapon_knife.get(section) {
                w.set_knife(Arc::clone(knife));
            }
        }
        if !self.weapon_fire.contains_key(section) {
            let fire = FireConfig::read(&data.system, section)?.map(Arc::new);
            self.weapon_fire.insert(section.clone(), fire);
        }
        if let Some(Some(fire)) = self.weapon_fire.get(section) {
            if player {
                w.set_fire(Arc::clone(fire));
            } else {
                w.set_fire_keys(Arc::clone(fire));
            }
        }
        weapons::came_online(item);
        Ok(())
    }

    /// The main thread's C runtime `rand` (original-determinism.md 4): a
    /// handle drawing from the same state, for the scripts' stalkers.
    pub fn crt(&self) -> Shared {
        self.dispersion.crt.clone()
    }

    /// The fire point and fire direction of weapon `item` of section
    /// `section` held by a character, on the transform its holder last
    /// placed it with (shot-effects.md 3.2, world; weapon-attachment.md 5);
    /// `None` for a weapon never placed or whose effect keys are not
    /// loaded.
    pub fn held_fire_point(&self, item: u16, section: &str) -> Option<([f32; 3], [f32; 3])> {
        let k = *self.item_instances.get(&item)?;
        let x = (*self.placements.get(k)?)?;
        let (keys, _) = self.weapon_effects.get(section)?;
        let mount = shot_effects::Mount {
            hud: None,
            transform: Some(x),
            held: true,
        };
        let points = shot_effects::points(keys, &mount, false)?;
        Some((points.fire, points.direction))
    }

    /// Bullets `bullets` made by the stalkers' weapons this frame
    /// (bullet-flight.md 1.2).
    pub fn fire_bullets(&mut self, bullets: Vec<Bullet>) {
        if let Some(flight) = &mut self.bullets.flight {
            for b in bullets {
                flight.fire(b, self.frame);
            }
        }
    }

    /// `hud_weapon` (hud-first-person-model.md 5.1).
    pub fn set_hud_weapon(&mut self, on: bool) {
        self.hud_weapon = on;
    }

    /// The first-person models' part of the items' client updates
    /// (hud-first-person-model.md 3, 4.1, 5.2), after them: the placement
    /// updates with the player's camera, the draw flag of the weapon in
    /// the hands, the motions started on the model instances and whether
    /// each instance's tracks advance (an active item has it).
    fn first_person_frame(&mut self) {
        let Some(c) = &mut self.character else {
            return;
        };
        let [r, u, d, e] = camera_matrix(&self.player.view()).map(|row| [row[0], row[1], row[2]]);
        let camera = first_person_model::CameraFrame {
            right: r,
            up: u,
            direction: d,
            position: e,
        };
        let dt_f = self.player.frame_time();
        // weapon-zoom.md 5: the weapons' aim steps within it, after the
        // player's update, which set the aiming flag (our order:
        // unestablished).
        let aiming = self.zoom.aiming;
        (c.inventory).place_first_person_models(
            camera,
            aiming,
            &mut self.first_person.inertia,
            dt_f,
        );
        // 5.2: the weapon sets its draw flag as it is drawn, clear while
        // its zoom picture is (weapon-zoom.md 5).
        if let Some(id) = c.inventory.in_hands()
            && let Some(item) = (c.inventory.items.iter_mut()).find(|i| i.id == id)
        {
            let addons = weapons::addons_of(&item.state);
            if let Some(w) = item.weapon.as_mut() {
                w.hud.draw = w.draw_flag(w.scope_picture(addons).is_some());
            }
        }
        let clock = crate::core::motion_playback::Clock {
            time_global: self.global_ms as u32,
            frame: self.frame as u32,
        };
        let mut active = HashSet::new();
        for item in &mut c.inventory.items {
            let Some(hud) = item.hud_mut() else { continue };
            let instance =
                (hud.record.as_ref()).and_then(|r| self.first_person.instance(&r.section));
            let started = hud.take_started();
            let Some(k) = instance else { continue };
            if hud.active {
                active.insert(k);
            }
            // weapon-states.md 3.2 step 2: a cycle on channel 0, without a
            // notification.
            for p in started {
                let Some(a) = self.motions.model_mut(k) else {
                    break;
                };
                let Some(m) = a.motions().cycle(&p.motion) else {
                    continue;
                };
                let start = crate::core::motion_playback::Start {
                    mixing: p.mixing,
                    ..crate::core::motion_playback::Start::mixing(None)
                };
                if let Err(e) = a.play_cycle(m, start, clock) {
                    self.fatal.get_or_insert(e.to_string());
                }
            }
        }
        for k in self.first_person.instances() {
            self.motions.set_advancing(k, active.contains(&k));
        }
    }

    /// The binoculars' frame sets' updates in their client updates
    /// (hud-binocular-frames.md 4.1), with `targets` from the scripts'
    /// objects, the view-projection of the frames drawn now (believed the
    /// device's, 7: the current or the previous frame's is unestablished)
    /// and the display frame time. An error of the relations is fatal.
    pub fn binocular_frames_frame(&mut self, targets: &mut dyn FrameTargets) {
        let (w, h) = self.view_size.get();
        let (view, projection) = self.view_projection(w, h);
        let vp = crate::render::world::multiply(&view, &projection);
        let dt_f = self.player.frame_time();
        let Some(c) = &mut self.character else { return };
        for item in &mut c.inventory.items {
            let Some(w) = item.weapon.as_mut() else {
                continue;
            };
            match w.update_frames(targets, &vp, dt_f) {
                Ok(true) => self.frames_found.push(item.id),
                Ok(false) => {}
                Err(e) => {
                    self.fatal.get_or_insert(e);
                }
            }
        }
    }

    /// What the interface of the item in the active slot draws of the zoom
    /// (hud-zoom.md 2; hud-binocular-frames.md 5): with an item in the
    /// active slot that has a hud part, the player in first-person view
    /// (always, here: no holder, TODO(#1057)), the binoculars' corner
    /// pictures, then the zoom picture over them; none when neither is
    /// drawn.
    // TODO(#169): whether the HUD switches or open screens hide them.
    pub fn zoom_hud(&self) -> Option<ZoomHud> {
        let inv = &self.character.as_ref()?.inventory;
        let item = inv.item(inv.in_hands()?)?;
        item.hud()?;
        let w = item.weapon.as_ref()?;
        let corners: Vec<_> = w
            .frames_drawn()
            .map_or_else(Vec::new, |f| f.corners().collect());
        let picture = w.picture_drawn(weapons::addons_of(&item.state));
        if corners.is_empty() && picture.is_none() {
            return None;
        }
        Some(ZoomHud {
            corners,
            picture: picture.map(str::to_owned),
        })
    }

    /// The hud state of the item whose first-person model is drawn
    /// ([`LevelScreen::first_person_scene`]) and its hud section.
    fn first_person_shown(&self) -> Option<(&first_person_model::HudState, &str)> {
        if !self.hud_weapon {
            return None;
        }
        let inv = &self.character.as_ref()?.inventory;
        let item = inv.item(inv.in_hands()?)?;
        let hud = item.hud()?;
        if !hud.shown(item.in_hidden_state()) {
            return None;
        }
        Some((hud, hud.record.as_ref()?.section.as_str()))
    }

    /// The first-person model the frame draws (hud-first-person-model.md
    /// 5.1, 5.2) for a target `width` × `height`: with `hud_weapon` on
    /// and the player in first-person view (always, here: no holder,
    /// TODO(#1057)), the model of the item in the active slot when shown
    /// with its transform *H*, and the first-person projection
    /// (view-projection.md 4), lit as the player (5.4,
    /// [`Self::player_full_update`]).
    fn first_person_scene(&self, width: u32, height: u32) -> Option<FirstPersonScene> {
        let (hud, section) = self.first_person_shown()?;
        let instance = self.first_person.instance(section)?;
        let v = self.player.view();
        Some(FirstPersonScene {
            instance,
            transform: hud.transform,
            projection: camera::first_person_projection(
                v.fov_y_degrees.to_radians(),
                camera::aspect_factor(width, height),
                self.environment.far_plane,
            ),
            dynamic_props: self.projected.player.props,
            slot: self.projected.player.slot,
        })
    }

    /// Event 40 through the player (docs/behavior/active-slot.md 6): the
    /// slots of `mask` blocked (`on`) or unblocked, sent only while the
    /// player is alive (and the level's controlled object, which it always
    /// is here, TODO(#1057)). The event comes back at once (our choice; the
    /// spec believes within the next frames). Its senders here: the
    /// inventory screen, `hide_weapon` and climbing; TODO(#1814): a drag;
    /// TODO(#1057, #1762): entering and leaving a holder; TODO(#1133): the
    /// bloodsucker's control and a controller's psy attack.
    pub fn block_player_slots(&mut self, mask: u32, on: bool) {
        if let Some(c) = &mut self.character
            && c.conditions.alive()
        {
            c.inventory.block_slots(mask, on);
        }
    }

    /// The items quick use used since the last call, oldest first
    /// (docs/behavior/active-slot.md 9: the app shows their message).
    pub fn take_quick_used(&mut self) -> Vec<InventoryItem> {
        std::mem::take(&mut self.quick_used)
    }

    /// What the touch slot, quick-use and weapon buttons show (our
    /// design): each slot key's, `None` while its slot is empty, else
    /// whether it is the active slot; whether a medkit and a bandage can be
    /// used (active-slot.md 9); whether the weapon in the hands fires (the
    /// knife attacks by `wpn_fire` and `wpn_zoom`, knife.md 2) and
    /// has fire modes (weapon-firing.md 1, 5.1), has a magazine to reload
    /// and more than one ammunition type (weapon-reloading.md 3.1, 5); a
    /// grenade or the bolt in the hands throws by `wpn_fire` and `wpn_zoom`
    /// (throwing-hands.md 5.1), a grenade switches its type by `wpn_next`
    /// when another is in the backpack (active-slot.md 7). All hidden while
    /// the player is dead.
    pub fn slot_buttons(&self) -> SlotButtons {
        let Some(c) = self.character.as_ref().filter(|c| c.conditions.alive()) else {
            return SlotButtons::default();
        };
        let inv = &c.inventory;
        SlotButtons {
            slots: std::array::from_fn(|s| inv.slots[s].map(|_| inv.active_slot == Some(s as u8))),
            medkit: inv.quick_use_item(MEDKIT_CLASS).is_some(),
            bandage: inv.quick_use_item(BANDAGE_CLASS).is_some(),
            fire: (inv.weapon_in_hands())
                .is_some_and(|w| w.fire.is_some() || w.kind == WeaponKind::Knife)
                || inv.throwable_in_hands().is_some(),
            fire_mode: inv.weapon_in_hands().is_some_and(|w| w.has_fire_modes()),
            aim: inv.weapon_in_hands().is_some_and(|w| w.zoom_enabled()),
            second_attack: (inv.weapon_in_hands()).is_some_and(|w| w.kind == WeaponKind::Knife),
            zoom_steps: (inv.weapon_in_hands())
                .is_some_and(|w| w.zoomed && w.kind == WeaponKind::Binoculars),
            reload: (inv.weapon_in_hands().and_then(|w| w.fire.as_ref()))
                .is_some_and(|f| f.magazine_size > 0),
            ammo_type: (inv.weapon_in_hands().and_then(|w| w.fire.as_ref()))
                .is_some_and(|f| f.rounds.len() > 1),
            throw: inv.throwable_in_hands().is_some(),
            grenade_type: inv.grenade_type_switches(),
        }
    }

    /// The weapon wheel's frame, before the controls' request: the slots
    /// holding an item are those it can choose.
    fn wheel_frame(&mut self, input: &Input) {
        let selectable = self.slot_buttons().slots.map(|s| s.is_some());
        self.controls.wheel_frame(input, selectable);
    }

    /// The open weapon wheel and what it shows of slot keys 1 … 6's slots
    /// ([`crate::weapon_wheel`]); `None` while it is closed.
    pub fn weapon_wheel(&self) -> Option<(WeaponWheel, [WheelSlot; 6])> {
        let wheel = self.controls.wheel;
        if !wheel.is_open() {
            return None;
        }
        let buttons = self.slot_buttons();
        let inv = self.character.as_ref().map(|c| &c.inventory);
        let slots = std::array::from_fn(|s| WheelSlot {
            held: buttons.slots[s].is_some(),
            active: buttons.slots[s] == Some(true),
            icon: inv
                .and_then(|inv| inv.slots[s])
                .and_then(|id| inv?.item(id))
                .and_then(|i| i.config.inv_grid),
        });
        Some((wheel, slots))
    }

    /// Queues what script API R's members, or the use action's accepted
    /// talk offer, asked of the talk ([`crate::scripts::apply_events`]; the
    /// trader members' are the motion channels').
    pub fn queue_dialog_events(&mut self, events: impl IntoIterator<Item = DialogEvent>) {
        self.dialog_events.extend(events);
    }

    /// What was queued since the last call, oldest first: the talk takes
    /// it. TODO(#1075): the talk window shown and the switch to trade are
    /// the talk's; nothing takes them yet.
    pub fn take_dialog_events(&mut self) -> Vec<DialogEvent> {
        std::mem::take(&mut self.dialog_events)
    }

    /// Object `id` as the scripts' spawning takes it: its record, its
    /// visual loaded with the level (the player's not drawn) and its
    /// shell's physics part and script view.
    pub fn client_object(&self, id: u16) -> Option<ClientObject<'_>> {
        let record = self
            .simulation()
            .and_then(|s| Some(s.object(id)?.record.clone()))?;
        let objects = &self.world.objects;
        let player = (self.character.as_ref()).map(|c| c.owner.id);
        let model = match self.player_model.as_deref() {
            Some((m, names)) if player == Some(id) => Some((m, names)),
            _ => (self.instances.get(&id))
                .map(|&k| (&objects.models[objects.instances[k].model], &objects.names)),
        };
        Some(ClientObject {
            id,
            record,
            model,
            physics: self.physics.borrow().script_physics(id),
            shell: self.physics.borrow().script_shell(id),
            door: self.doors.holds(id),
            bound_terrain: self.bound_terrain,
        })
    }

    /// Lamp `id`'s switching on or off by its script member (script API Y
    /// 9, hanging-lamps.md 5.1); nothing for an object that isn't a lamp
    /// online.
    pub fn switch_lamp(&mut self, id: u16, on: bool) {
        self.lights.switch_lamp(id, on);
    }

    /// The player's forced placement (script API M 4,
    /// `set_actor_position`): its feet at `position`, at rest, the camera
    /// keeping its angles.
    pub fn force_player_position(&mut self, position: Vec3) {
        let angles = self.player.angles();
        self.player.place(position, angles);
        self.xr_stage.set(None);
    }

    /// The player's camera given heading, pitch and roll `angles` (script
    /// API M 4, `set_actor_direction`), the feet where they are.
    pub fn set_camera_angles(&mut self, [yaw, pitch, roll]: [f32; 3]) {
        let position = self.player.state().position;
        self.player.place(position, Angles { yaw, pitch, roll });
        self.xr_stage.set(None);
    }

    /// Object `id`'s instance hidden or shown by the engine's visibility
    /// switch (script API M 6.5), while it is online.
    pub fn set_object_hidden(&mut self, id: u16, hidden: bool) {
        let shared = self.simulation.borrow();
        let (Some(&k), Some(o)) = (
            self.instances.get(&id),
            shared.simulation.as_ref().and_then(|s| s.object(id)),
        ) else {
            return;
        };
        let h = &o.record.header;
        // Where its shell holds it, if it has one (physics-shells.md 8.2),
        // else a character where its engine object is.
        let at = (self.physics.borrow().drawn_of(id)).map(|d| d.transform);
        let at = at.or_else(|| self.character_placements.get(&id).copied());
        let placement = (!hidden && o.online)
            .then(|| at.unwrap_or_else(|| model_math::transform(h.position, h.angles)));
        if self.placements[k] != placement {
            Arc::make_mut(&mut self.placements)[k] = placement;
        }
    }

    /// The online stalkers' and monsters' instances drawn where their
    /// engine objects are, `placed` (object id, the engine object's
    /// placement): it starts at the record's transform as the object comes
    /// online (object-visual-and-transform.md 4.1), and what moves it
    /// afterwards (their movement) is the engine object's, which the
    /// online object's update state carries (sav.md 7.4.1, Creature
    /// update: position and yaw). A hidden or undrawn instance stays so,
    /// and one its shell holds is drawn where the shell holds it
    /// (physics-shells.md 8.2). The items shown on them follow at their
    /// next placing.
    pub fn place_characters(&mut self, placed: impl IntoIterator<Item = (u16, Mat4)>) {
        let physics = self.physics.borrow();
        for (id, placement) in placed {
            let Some(&k) = self.instances.get(&id) else {
                continue;
            };
            if physics.drawn_of(id).is_some() {
                continue;
            }
            self.character_placements.insert(id, placement);
            if self.placements[k].is_some_and(|p| p != placement) {
                Arc::make_mut(&mut self.placements)[k] = Some(placement);
            }
        }
    }

    /// Whether the level's network step acts at engine time `now`, ms: its
    /// bandwidth test passes (weapon-state.md 3.3 step 1).
    pub fn network_step_due(&mut self, now: u32) -> bool {
        self.network.pass(now)
    }

    /// An id for an item created in the level: from the simulation's pool;
    /// without a simulation (unit tests), one above every id the player
    /// character holds.
    pub fn take_item_id(&mut self) -> io::Result<u16> {
        if let Some(s) = self.simulation.borrow_mut().simulation.as_mut() {
            return s.take_id();
        }
        match &self.character {
            Some(c) => free_id(&c.inventory, self.thrown.objects()),
            None => Ok(1),
        }
    }

    /// The game clock.
    pub fn clock(&self) -> &GameClock {
        &self.clock
    }

    /// Sets the game clock's time factor (script API H 4.2).
    pub fn set_time_factor(&mut self, factor: f32) {
        self.clock.set_time_factor(factor);
    }

    /// Whether the player asked for the menu since the last call
    /// ([`Controls::request`]).
    pub fn take_back_requested(&mut self) -> bool {
        std::mem::take(&mut self.back)
    }

    /// View and projection for a `width` × `height` target
    /// (world-coordinates.md 2, 3 and view-projection.md 1, 2, the smoothing
    /// of view-projection.md 2.2 replaced by its targets, which it allows),
    /// from the player's eye at the player's field of view
    /// (view-projection.md 3.1).
    pub fn view_projection(&self, width: u32, height: u32) -> (Mat4, Mat4) {
        let v = self.player.view();
        let view = camera::view_matrix(v.eye, v.direction, v.up);
        let projection = camera::projection(
            v.fov_y_degrees.to_radians(),
            camera::aspect_factor(width, height),
            self.near,
            self.environment.far_plane,
        );
        (view, projection)
    }

    /// The frame for `resolution`, its world hidden under an opaque picture
    /// (kept on the GPU, not drawn): the detail objects' pass does not run
    /// (detail-objects.md 5.1).
    pub fn covered_scene(&self, resolution: Resolution) -> Scene {
        self.compose(resolution, true)
    }

    /// The frame for `resolution`.
    pub fn scene(&self, resolution: Resolution) -> Scene {
        self.compose(resolution, false)
    }

    /// The detail objects' pass of this frame (detail-objects.md 5.1): the
    /// cache's update and selection for the frame's view at `w` × `h`, run
    /// once a frame (later calls hand out its selection).
    fn details_pass(
        &self,
        (w, h): (u32, u32),
        eye: Vec3,
        fov_y_degrees: f32,
        view: &Mat4,
        projection: &Mat4,
    ) -> Option<DetailsScene> {
        let details = self.details.as_ref()?;
        let mut d = details.borrow_mut();
        let view_projection = crate::render::world::multiply(view, projection);
        let pass = crate::core::details::Pass {
            frame: self.frame,
            eye,
            view_projection,
            ssa_min: crate::render::world::ssa_min(w, h, fov_y_degrees, self.geometry_lod[0]),
            density: self.detail_density,
        };
        // The entries' occlusion tests (detail-objects.md 5.2 step 3) at
        // this frame's view: made before the frame's camera pass, they
        // project with the previous drawing's matrix and the first scan
        // draws the grid early (occlusion-tests.md 2.1 step 3); occlusion
        // is on as the previous frame left it (4).
        let at = View {
            frame: self.frame as u32,
            view_projection,
            eye,
            menu_shown: false,
        };
        let mut visibility = self.visibility.borrow_mut();
        let frame = (self.random).with(|g| {
            (d.cache).pass(&pass, &self.collision, g, |c, a, b, g| {
                visibility.cached_visible_at(&at, c, a, b, g)
            })
        });
        let sway = crate::core::details::Sway::blend(&d.normal, &d.fast, self.wind);
        Some(DetailsScene {
            frame,
            sway,
            // The global time (6.5, believed: the clock of
            // weather-ambient-effects.md 4.3).
            time: self.global_ms as f64 / 1000.0,
        })
    }

    /// The frame's bullet tracers (bullet-tracers.md 3, 4) into `out`: of
    /// the copy taken at the hand-over, with the frame's camera as drawn
    /// and the camera pass's frustum of its view-projection.
    fn tracers_frame(&self, frame: &FrameCamera, out: &mut Vec<Tracer>) {
        let Some(t) = &self.bullets.tracers else {
            return;
        };
        if self.bullets.copy.is_empty() {
            return;
        }
        let v = &frame.view;
        let camera = TracerCamera {
            eye: frame.eye,
            forward: [v[0][2], v[1][2], v[2][2]],
            up: [v[0][1], v[1][1], v[2][1]],
            right: [v[0][0], v[1][0], v[2][0]],
        };
        let frustum = Frustum::view(&crate::render::world::multiply(
            &frame.view,
            &frame.projection,
        ));
        t.frame(&self.bullets.copy, &camera, &frustum, out);
    }

    fn compose(&self, resolution: Resolution, covered: bool) -> Scene {
        // The scene's lists are the renderer's pool's, as the passes'.
        crate::core::memory_manager::frame_lists(|| self.composed(resolution, covered))
    }

    fn composed(&self, resolution: Resolution, covered: bool) -> Scene {
        let frame = self.frame_camera(resolution.width, resolution.height);
        let FrameCamera {
            target,
            eye,
            forward: d,
            right,
            fov_y_degrees,
            view,
            projection,
            stereo,
            ..
        } = frame;
        let details = if covered {
            None
        } else {
            // The pass ran in the frame's update; a frame without one (the
            // menu closed in it, a camera placed) runs it here.
            self.details_pass(target, eye, fov_y_degrees, &view, &projection)
        };
        let (a, b, _) = self.weathers.bracket_indices();
        let sun = self.sun_fade.taken.and_then(|s| {
            let sun = self.world.flares.get(s)?.sun.as_ref()?;
            Some((s, sun))
        });
        let mut lists = self.scene_lists.borrow_mut();
        self.particle_draws(resolution, &frame, &mut lists);
        refilled(&mut lists.lights).extend_from_slice(self.lights.passes());
        refilled(&mut lists.glows).extend_from_slice(self.lights.sprites());
        self.tracers_frame(&frame, refilled(&mut lists.tracers));
        let mut scene = Scene::new(resolution);
        scene.world = Some(WorldScene {
            particles: lists.particles.clone(),
            particle_vertices: lists.particle_vertices.clone(),
            lights: lists.lights.clone(),
            glows: lists.glows.clone(),
            tracers: lists.tracers.clone(),
            covered,
            details,
            world: self.world.clone(),
            eye,
            forward: d,
            fov_y_degrees,
            view,
            projection,
            stereo: stereo.map(|s| s.eyes),
            head_fade: self.head_fade,
            screen_effects: self.screen_effects,
            first_person: self.first_person_scene(resolution.width, resolution.height),
            environment: self.environment.clone(),
            // The engine's global time in seconds, single precision: the
            // trees' sway (tree-sway.md 3.1) and the clouds' drift (sky.md).
            time: (self.global_ms as f64 / 1000.0) as f32,
            objects: self.placements.clone(),
            bones: self.motions.poses(),
            seen: Some(self.seen.clone()),
            sky: Some(sky::sky_frame(
                &self.environment,
                a,
                b,
                &SkyCamera {
                    eye,
                    forward: d,
                    right,
                },
                sun,
                self.sun_fade.fade,
            )),
        });
        scene
    }

    pub fn state(&self) -> LevelState {
        let p = self.player.state();
        let Flags {
            crouch,
            sprint,
            jump,
            falling,
            landing,
            climbing,
            ..
        } = p.flags;
        let LevelCamera {
            view: active,
            yaw,
            pitch,
            ..
        } = self.camera();
        let tau = self.clock.time_of_day();
        let (a, b, t) = self.weathers.bracket_indices();
        let section = |i: usize| self.weathers.sections[i].name.clone();
        LevelState {
            name: self.world.name.clone(),
            draws: self.world.draw_items.len(),
            eye: active.eye,
            yaw,
            pitch,
            fov: active.fov_y_degrees,
            far_plane: self.environment.far_plane,
            near_plane: self.near,
            game_time: self.clock.time(),
            time_of_day: tau,
            weather_t: t,
            weather_sections: [section(a), section(b)],
            player: PlayerReport {
                position: p.position,
                velocity: p.velocity,
                airborne: p.airborne,
                posture: p.posture,
                moving: p.flags.forward || p.flags.back || p.flags.left || p.flags.right,
                running: self.player.settings.always_run != p.flags.accel,
                crouch,
                sprint,
                jump,
                falling,
                landing,
                climbing,
                crouch_toggled: p.crouch_toggled,
                sprint_requested: p.sprint_requested,
                sprint_locked: self.controls.sprint_lock.locked(),
                hint: self.hint().map(|h| h.source().to_owned()),
            },
            character: (self.character.as_ref())
                .map(|c| CharacterReport::of(c, self.player_trader().as_ref())),
            objects: self.objects_report(),
            lights: self.lights.report(),
            torch: self.torches.report(&self.lights.lights, &self.lights.glows),
            detectors: self.detectors.report(&self.zones),
            doors: self.doors.report(&self.physics.borrow(), &self.tip_texts),
            physics: self.physics.borrow().report(),
            talk: self.talk.report(),
            portions: self.info_portions.as_ref().map_or_else(Vec::new, |p| {
                let p = p.borrow();
                (p.list(p.player()).iter()).map(|k| k.id.clone()).collect()
            }),
            first_person_model: self.first_person_shown().map(|(_, hud)| hud.to_owned()),
        }
    }

    /// Places the player's feet at `position`, its view's angles kept
    /// (tests).
    pub fn place_player(&mut self, position: Vec3) {
        let angles = self.player.angles();
        self.player.place(position, angles);
        self.update_view();
    }

    /// The objects' report with the current online objects and drawn
    /// instances.
    fn objects_report(&self) -> ObjectsReport {
        let mut report = self.world.objects.report();
        if let Some(sim) = self.simulation() {
            report.online = sim
                .level_list()
                .filter(|&id| sim.object(id).is_some_and(|o| o.online))
                .count();
        }
        report.with_model = self.placements.iter().filter(|p| p.is_some()).count();
        report
    }

    /// The player in the level.
    pub fn player(&self) -> &Player {
        &self.player
    }

    /// The player character's state (player-state.md).
    pub fn character(&self) -> Option<&CharacterState> {
        self.character.as_ref()
    }

    /// The player character's state, to change (the inventory screen).
    pub fn character_mut(&mut self) -> Option<&mut CharacterState> {
        self.character.as_mut()
    }

    /// The player's Trader-like block, its simulation object's: its money
    /// and identity (player-state.md 2.2, character-identity.md 7), held
    /// there only. `None` without the player character or its object.
    pub fn player_trader(&self) -> Option<record::TraderLike> {
        let id = self.character.as_ref()?.owner.id;
        match &self.simulation()?.object(id)?.record.object {
            record::Object::Player(p) => Some(p.trader.clone()),
            _ => None,
        }
    }

    /// Serves the PDA's statistics tab ([`PdaWindow::serve_statistics`])
    /// with the player (pda-statistics.md 3.2, 7): its panel filled from
    /// its simulation object's record (character-ratings.md 3.2), its
    /// statistics sections the simulation's. Nothing without the player.
    ///
    /// [`PdaWindow::serve_statistics`]: crate::pda_window::PdaWindow::serve_statistics
    pub fn serve_pda_statistics(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        pda: &mut crate::pda_window::PdaWindow,
    ) -> io::Result<()> {
        if !pda.statistics_pending() {
            return Ok(());
        }
        let (Some(c), Some(record)) = (&self.character, self.player_trader()) else {
            return Ok(());
        };
        let id = c.owner.id;
        let icon = match record.specific_character.as_str() {
            "" => String::new(),
            s => Characters::new(tree, data)
                .specific_character(s)?
                .icon
                .clone(),
        };
        let ratings = crate::character_ratings::Ratings::load(tree, &data.aliases, &data.system)?;
        let character = ratings.character(id, &record, &icon)?;
        let mut sim = self.simulation.borrow_mut();
        let sections = sim.relations.statistics.entry(id).or_default();
        let mut player = crate::pda_window::statistics::StatisticsPlayer {
            character,
            sections,
        };
        pda.serve_statistics(data, &mut player)
    }

    /// The player's controls.
    pub fn controls(&self) -> &Controls {
        &self.controls
    }

    /// The player's controls, to change (a screen over the level keeping
    /// the mouse, [`Controls::keys_only`]).
    pub fn controls_mut(&mut self) -> &mut Controls {
        &mut self.controls
    }

    /// Takes the bindings and movement settings of `controls` (the options
    /// screen changed them during the game).
    pub fn set_controls(&mut self, controls: &Controls) {
        self.controls.bindings = controls.bindings.clone();
        self.controls.settings = controls.settings;
        self.player.settings = controls.settings;
    }
}

/// Whether an object of kind `kind` is a character (use-action.md
/// conventions: it has an inventory of its own; the player aside).
/// The level's bullets (bullet-flight.md): read with the objects; none in
/// fixtures without a configuration.
#[derive(Default)]
struct LevelBullets {
    flight: Option<BulletFlight>,
    /// The tracers' settings and colours (bullet-tracers.md 1).
    tracers: Option<Tracers>,
    /// The bullets with a tracer of the copy taken at the latest
    /// hand-over (bullet-tracers.md 3).
    copy: Vec<TracerBullet>,
    /// The global clock at the previous bullet update, ms.
    clock: Option<u64>,
    impacts: Option<LevelImpacts>,
    /// The impact particle effects handed to the game at the latest
    /// hand-over, started at the next (bullet-impacts.md 4.6, believed).
    starting: Vec<impacts::Particles>,
    /// The impact particle effects started, removed once they no longer
    /// play (4.6, believed).
    playing: Vec<usize>,
    /// The collide sounds the hand-overs played (4.5), for the app.
    sounds: Vec<impacts::Sound>,
    /// Each stalker's `hit_probability_factor` (character-descriptions.md),
    /// read as it came online (bullet-flight.md 4.4 step 1).
    factors: HashMap<u16, f32>,
    /// The `hit_probability_gd_novice` of each weapon a stalker holds, by
    /// weapon id, read as it was loaded (bullet-flight.md 4.4 step 2).
    weapon_probabilities: HashMap<u16, f32>,
}

/// What the bullets' impacts read (bullet-impacts.md).
struct LevelImpacts {
    settings: ImpactSettings,
    pairs: Arc<MaterialPairs>,
    /// The bullet materials' indices in the game materials (1.2): a
    /// shot's and the knife's strike's (knife.md 1.1 step 4).
    // TODO(#1846): a library without `objects\bullet` (or `objects\knife`)
    // is not stated; ours finds no pair for it.
    materials: [(&'static str, Option<u32>); 2],
}

impl LevelImpacts {
    fn new(
        settings: ImpactSettings,
        pairs: Arc<MaterialPairs>,
        collision: &CollisionWorld,
    ) -> Self {
        let index = |name: &str| {
            (collision.materials().iter())
                .position(|m| m.name.eq_ignore_ascii_case(name))
                .map(|i| i as u32)
        };
        let materials = [impacts::BULLET_MATERIAL, weapons::knife::KNIFE_MATERIAL]
            .map(|name| (name, index(name)));
        Self {
            settings,
            pairs,
            materials,
        }
    }

    /// The index of bullet material `name`, if the library has it.
    fn material(&self, name: &str) -> Option<u32> {
        (self.materials.iter())
            .find(|(n, _)| *n == name)
            .and_then(|(_, i)| *i)
    }
}

/// The shells' keys in [`BulletTargets`] start here; the characters' are
/// their instance indices.
const SHELL_KEYS: usize = 1 << 31;

/// The player's key in [`BulletTargets`].
const PLAYER_KEY: usize = usize::MAX;

/// The player as a bullet's target (bullet-flight.md 3.2 step 2, 4.2 –
/// 4.4): its model (a skeleton form) where its transform places it, and
/// its character with the hit probability and the weapons.
struct PlayerTarget<'a> {
    id: u16,
    model: &'a LoadedModel,
    transform: Mat4,
    character: &'a CharacterState,
}

/// What a bullet's ray meets (bullet-flight.md 3.2): the level mesh and,
/// of the objects with a skeleton collision form (particle-collision.md
/// 3.3), the player and those the crosshair's pick tests ([`crosshair`]):
/// the online characters by their bones' shapes in their current poses and
/// the shells by their boxes where their bodies hold them.
struct BulletTargets<'a> {
    collision: &'a CollisionWorld,
    world: &'a LevelWorld,
    placements: &'a [Option<Mat4>],
    motions: &'a crate::level_motions::LevelMotions,
    physics: &'a LevelPhysics,
    online: &'a dyn Fn(u16) -> bool,
    /// The online characters' instance indices, and whether each is a
    /// living stalker.
    characters: Vec<(usize, bool)>,
    player: Option<PlayerTarget<'a>>,
    /// The stalkers' `hit_probability_factor`, by id.
    factors: &'a HashMap<u16, f32>,
    /// The stalkers' weapons' `hit_probability_gd_novice`, by id.
    weapon_probabilities: &'a HashMap<u16, f32>,
    impacts: Option<&'a ImpactSettings>,
    /// The shared generator and the C runtime `rand` the impact response
    /// draws from (bullet-impacts.md 2.9).
    random: &'a Shared,
    crt: &'a Shared,
}

impl BulletTargets<'_> {
    /// Bone `b`'s material index in the game materials (bone-physics.md
    /// 6); a name the library lacks is the game's fatal error as the bone
    /// data loads, never met here.
    fn bone_material(&self, model: &LoadedModel, b: usize) -> Option<u32> {
        let name = model.bone_material(b)?;
        let i = volya_engine_formats::bone_physics::material(name, self.collision.materials());
        i.ok().map(|i| i as u32)
    }
    /// The bone elements of `model` placed by `placement` in `poses` (at
    /// rest without) that the ray from `o` along `d` enters, to `push`.
    fn bone_elements(
        &self,
        model: &LoadedModel,
        placement: &Mat4,
        poses: Option<&[Mat4]>,
        o: Vec3,
        d: Vec3,
        mut push: impl FnMut(f32, usize, u32, Vec3),
    ) {
        for b in 0..model.bone_count() {
            let Some(shape) = model.bone_shape(b) else {
                continue;
            };
            let bone = poses.and_then(|p| p.get(b).copied());
            let bone = bone.unwrap_or_else(|| model.bind(b));
            // Entered from outside: a ray starting inside a shape does not
            // hit it (particle-collision.md 3.3).
            let shape = PickShape::of_bone(shape, &bone, placement);
            if let Some(at) = shape.ray(o, d).filter(|&at| at > 0.0)
                && let Some(material) = self.bone_material(model, b)
            {
                push(at, b, material, shape.centre());
            }
        }
    }
}

impl FlightWorld for BulletTargets<'_> {
    fn level(&self) -> Option<&CollisionWorld> {
        Some(self.collision)
    }

    fn targets(&self, o: Vec3, d: Vec3, s: f32, out: &mut Vec<BulletTarget>) {
        if let Some(p) = &self.player {
            let h = &p.model.header;
            let c = model_math::transform_point(&p.transform, h.sphere_centre);
            let sphere = [c[0], c[1], c[2], h.sphere_radius];
            if flight::sphere_distance(o, d, sphere, s).is_some() {
                // 4.2: the living player is tested further.
                let alive = p.character.conditions.alive();
                out.push(BulletTarget {
                    id: p.id,
                    key: PLAYER_KEY,
                    living: alive.then_some((Living::Player, sphere)),
                });
            }
        }
        let objects = &self.world.objects;
        for &(k, stalker) in &self.characters {
            let i = &objects.instances[k];
            let Some(placement) = self.placements[k] else {
                continue;
            };
            let h = &objects.models[i.model].header;
            let c = model_math::transform_point(&placement, h.sphere_centre);
            // The bounding sphere gates the bones' shapes (particle-collision.md
            // 3.3); the pre-test reads it for a living stalker (4.3).
            let ahead = flight::sphere_distance(o, d, [c[0], c[1], c[2], h.sphere_radius], s);
            if ahead.is_none() {
                continue;
            }
            out.push(BulletTarget {
                id: i.id,
                key: k,
                living: stalker.then_some((Living::Stalker, [c[0], c[1], c[2], h.sphere_radius])),
            });
        }
        self.physics.shells_along(o, d, s, self.online, |id, k| {
            out.push(BulletTarget {
                id,
                key: SHELL_KEYS + k,
                living: None,
            });
        });
    }

    fn elements(&self, target: &BulletTarget, o: Vec3, d: Vec3, s: f32, out: &mut Vec<ElementHit>) {
        let push = |distance: f32, bone: usize, material: u32, centre: Vec3| {
            if distance <= s {
                out.push(ElementHit {
                    distance,
                    bone: bone as u16,
                    centre,
                    material,
                });
            }
        };
        if target.key == PLAYER_KEY {
            // TODO(#1893): the player's model plays no motions; its bones
            // are at rest.
            if let Some(p) = &self.player {
                self.bone_elements(p.model, &p.transform, None, o, d, push);
            }
            return;
        }
        if target.key >= SHELL_KEYS {
            self.physics
                .shell_entries(target.key - SHELL_KEYS, o, d, push);
            return;
        }
        let k = target.key;
        let objects = &self.world.objects;
        let model = &objects.models[objects.instances[k].model];
        let Some(placement) = self.placements[k] else {
            return;
        };
        let poses = self.motions.bone_poses(k);
        self.bone_elements(model, &placement, poses, o, d, push);
    }

    /// 4.4 step 1: a stalker holder's `hit_probability_factor`, else 1.
    fn holder_factor(&self, holder: u16) -> f32 {
        self.factors.get(&holder).copied().unwrap_or(1.0)
    }

    /// 4.4 step 2: the weapon objects are the player's weapons, the knife
    /// among them, and the stalkers' weapons.
    fn weapon_hit_probability(&self, weapon: u16) -> Option<f32> {
        let player = self.player.as_ref().and_then(|p| {
            let item = p
                .character
                .inventory
                .items
                .iter()
                .find(|i| i.id == weapon)?;
            item.weapon.as_ref().map(|w| w.hit_probability[0])
        });
        player.or_else(|| self.weapon_probabilities.get(&weapon).copied())
    }

    /// 4.4, values: `[actor]`'s `hit_probability_<d>` for the difficulty
    /// set. TODO(#1913): its value where the key is absent; 1 stands in.
    fn player_hit_probability(&self) -> f32 {
        let p = self.player.as_ref();
        p.and_then(|p| p.character.hits.hit_probability)
            .unwrap_or(1.0)
    }

    /// bullet-impacts.md 2: the surface normal from the triangle's
    /// vertices or the element's centre, factor 0 of the contact's
    /// material.
    fn respond(&mut self, contact: &Contact, bullet: &mut FlyingBullet) -> Response {
        let Some(settings) = self.impacts else {
            return Response::default();
        };
        let normal = match contact.struck {
            Struck::Triangle(t) => impacts::triangle_normal(self.collision.corners(t)),
            Struck::Object { .. } => {
                impacts::element_normal(contact.point, contact.centre, bullet.direction)
            }
        };
        let materials = self.collision.materials();
        let factor = materials
            .get(contact.material as usize)
            .map_or(1.0, |m| m.factors[0]);
        let (random, crt) = (self.random, self.crt);
        // TODO(#1727): the C runtime state of the cone's sign draw; the
        // main thread's stands in.
        impacts::respond(
            bullet,
            contact.point,
            normal,
            factor,
            settings,
            &mut || random.next_k(),
            &mut || crt.next_k(),
        )
    }
}

fn is_character(kind: record::Kind) -> bool {
    matches!(
        kind,
        record::Kind::Stalker | record::Kind::Trader | record::Kind::Monster
    )
}

/// `text` in the scripts' Windows-1251; a character it lacks becomes `?`
/// (the talk window's texts come from the game's own, so have none).
fn cp1251_bytes(text: &str) -> Vec<u8> {
    let encode = volya_engine_formats::cp1251::encode_char;
    text.chars().map(|c| encode(c).unwrap_or(b'?')).collect()
}
#[cfg(test)]
impl LevelScreen {
    /// The level with `character` as its player character.
    pub(crate) fn with_character(mut self, character: CharacterState) -> Self {
        self.character = Some(character);
        self
    }

    /// The level with `declarations` declared and no portion held, its
    /// player character's id that of its character (0 without one).
    pub(crate) fn with_info_portions(
        mut self,
        declarations: crate::core::info_portions::Declarations,
    ) -> Self {
        let player = self.character.as_ref().map_or(0, |c| c.owner.id);
        self.info_portions = Some(Rc::new(RefCell::new(InfoPortions::new(
            Arc::new(declarations),
            player,
        ))));
        self
    }
}

impl LevelScreen {
    /// Replaces the level's collision world (headless XR and unit tests).
    #[doc(hidden)]
    pub fn with_collision(mut self, collision: Arc<CollisionWorld>) -> Self {
        self.collision = collision;
        self
    }

    /// A level with nothing in it, its player standing at the origin with
    /// `controls` (unit and headless XR tests of what runs a level; not drawn).
    #[doc(hidden)]
    pub fn empty(controls: Controls, now: u64) -> Self {
        use crate::core::collision::body::BodyConfig;
        use crate::core::movement::Bobbing;
        let alife = volya_engine_formats::ltx::parse(
            b"[alife]\ntime_factor = 10\nnormal_time_factor = 10\nstart_date = 01.05.2012\n\
              start_time = 05:30:00\n",
        )
        .expect("alife");
        let clock = GameClock::new_game(&alife).expect("clock");
        let weathers = Weathers::new(
            &volya_engine_formats::ltx::parse(
                b"[weathers]\ndefault = cycle\n[cycle]\n00:00:00 = w\n[w]\nfar_plane = 100\n\
                  ambient = 0\nhemi_color = 0\nsun_color = 0\nsun_dir = 0\nfog_color = 0\n\
                  fog_distance = 0\nfog_density = 0\nsky_texture = s\nsky_color = 0\n\
                  clouds_texture = c\nclouds_color = 0\nflares =\nrain_density = 0\nthunderbolt =\n",
            )
            .expect("weather"),
            "default",
            clock.time_of_day(),
            clock.time_factor(),
        )
        .expect("weather");
        let movement = MovementConfig {
            walk_accel: 17.0,
            run_coef: 2.1,
            run_back_coef: 1.8,
            walk_back_coef: 0.8,
            crouch_coef: 0.45,
            climb_coef: 0.7,
            sprint_koef: 2.6,
            walk_strafe_coef: 1.0,
            run_strafe_coef: 1.0,
            jump_speed: 6.0,
            air_control_param: 0.1,
            camera_height_factor: 0.85,
            crash_speed_min: 14.0,
            crash_speed_max: 30.0,
            body: BodyConfig {
                boxes: [[0.35, 0.9, 0.35], [0.35, 0.75, 0.35], [0.35, 0.6, 0.35]],
                mass: 80.0,
                restrictor_radii: [0.1; 3],
            },
            lim_pitch: [-1.5, 1.5],
            rot_speed: [3.0, 3.0, 0.0],
            bobbing: Bobbing {
                run_amplitude: 0.0075,
                run_speed: 10.0,
                walk_amplitude: 0.005,
                walk_speed: 7.0,
                limp_amplitude: 0.011,
                limp_speed: 6.0,
            },
        };
        let player = Player::new(
            movement,
            controls.settings,
            [0.0; 3],
            Angles::default(),
            now,
        );
        let (a, b, t) = weathers.bracket();
        let environment = Environment::blend(a, b, t, &[], player.view().eye, VIS_DISTANCE);
        LevelScreen {
            world: Arc::new(LevelWorld {
                name: "empty".into(),
                dir: String::new(),
                shaders: Vec::new(),
                draw_items: Vec::new(),
                tree_instances: Vec::new(),
                sectors: Arc::default(),
                detail_windows: Vec::new(),
                draw_windows: Vec::new(),
                surfaces: Vec::new(),
                draw_surfaces: Vec::new(),
                not_drawn: Vec::new(),
                sky: SkyTextures {
                    sections: Vec::new(),
                },
                flares: vec![Flares {
                    name: String::new(),
                    rise: 0.0,
                    down: 0.0,
                    sun: None,
                }],
                geometry: GeomFile::default(),
                objects: LevelObjects::default(),
                particle_shaders: Vec::new(),
                particle_capacity: 0,
                glow_shaders: Vec::new(),
                light_textures: None,
                presentation_noise: None,
                tracer_texture: None,
                details: None,
                billboards: None,
            }),
            collision: Arc::new(
                CollisionWorld::new(Default::default(), Vec::new()).expect("collision"),
            ),
            sound_data: None,
            fatal: None,
            creature_bodies: CreatureBodies::default(),
            script_changes: Changes::default(),
            startup_animations: HashMap::new(),
            destroyed_shells: Vec::new(),
            used: None,
            climbing: false,
            quick_used: Vec::new(),
            boxes_made: Vec::new(),
            weapon_motions: HashMap::new(),
            weapon_fire: HashMap::new(),
            weapon_knife: HashMap::new(),
            zoom: LevelZoom::default(),
            recoil: LevelRecoil::default(),
            camera_effects: CameraEffects::default(),
            weapon_effects: HashMap::new(),
            first_person: FirstPersonModels::default(),
            hud_weapon: true,
            dispersion: LevelDispersion::default(),
            bullets: LevelBullets::default(),
            frame_time: 0.0,
            throw_configs: HashMap::new(),
            thrown: thrown::ThrownObjects::default(),
            time_delta: 0,
            log: Vec::new(),
            crosshair: CrosshairRecord::default(),
            crosshair_pick: None,
            take_dist: 2.0,
            tip_texts: BTreeMap::new(),
            hint_config: HintConfig::default(),
            player_hint: None,
            autosave: None,
            dialog_events: Vec::new(),
            footsteps: None,
            sky_visibility: SkyVisibility::default(),
            player_sphere: ([0.0; 3], 0.0),
            player_box: ([0.0; 3], [0.0; 3]),
            player_model: None,
            frames: 0,
            frame_s: 0.0,
            player,
            character: None,
            spawn_binding: None,
            controls,
            near: camera::NEAR,
            head_fade: 0.0,
            screen_effects: EffectValues::IDENTITY,
            environment,
            weathers,
            clock,
            modifiers: Vec::new(),
            shown: now,
            last: now,
            back: false,
            sun_fade: SunFade::default(),
            simulation: SharedSimulation::default(),
            info_portions: None,
            news: SharedNews::default(),
            object_forms: crosshair::SharedForms::default(),
            news_lines: Vec::new(),
            pda_changed: false,
            articles_received: Vec::new(),
            sequences: Vec::new(),
            placements: Arc::new(Vec::new()),
            character_placements: HashMap::new(),
            network: Default::default(),
            motions: Default::default(),
            motion_channels: Default::default(),
            stalker_motions: Default::default(),
            monster_motions: Default::default(),
            instances: HashMap::new(),
            item_instances: HashMap::new(),
            attached_items: AttachedItems::default(),
            held_weapons: Default::default(),
            effects: None,
            view_size: std::cell::Cell::new((1024, 768)),
            frames_found: Vec::new(),
            stereo_view: std::cell::Cell::new(None),
            xr_stage: std::cell::Cell::new(None),
            xr_eye_height: None,
            xr_oversample: 1.0,
            supersample: 1,
            vis_distance: VIS_DISTANCE,
            geometry_lod: [GEOMETRY_LOD, SSA_LOD_A, SSA_LOD_B],
            zones: Zones::default(),
            zone_sections: HashMap::new(),
            artefacts: Artefacts::default(),
            artefact_sections: HashMap::new(),
            weather_effect: None,
            effects_drawn: [true; 6],
            lights: LevelLights::default(),
            torches: PlayerTorches::default(),
            details: None,
            random: Shared::default(),
            visibility: Default::default(),
            seen: Arc::default(),
            projected: Default::default(),
            dynamic: Vec::new(),
            listed_lights: Vec::new(),
            pass_lists: PassLists::default(),
            scene_lists: Default::default(),
            detail_density: level_details::DENSITY_DEFAULT,
            wind: 0.0,
            frame: 0,
            detectors: PlayerDetectors::default(),
            pdas: Default::default(),
            global_ms: 0,
            hit_sound_lists: [0; TYPE_COUNT],
            body_events: Vec::new(),
            object_events: Vec::new(),
            creature_hits: Vec::new(),
            die_events: Vec::new(),
            script_items: None,
            script_player: None,
            difficulty: None,
            doors: LevelDoors::default(),
            physics: Rc::new(RefCell::new(LevelPhysics::new(
                PhysicsSettings::default(),
                0.0,
            ))),
            talk: LevelTalk::default(),
            bound_terrain: None,
        }
    }
}

mod thrown;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::character::active_slot::ALL_SLOTS;
    use volya_engine_formats::shaders_xr::Definition;

    /// game-news.md 3: the talk window's records join the player's news,
    /// type 1 at the clock's game time, in Windows-1251; a record without
    /// a picture has an empty texture and zeros.
    #[test]
    fn talk_records_join_the_news() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::core::news::TALK_RECORD;
        use crate::talk_window::{Icon, NewsRecord};
        let controls = Controls::new(Bindings::default(), Settings::default());
        let mut level = LevelScreen::empty(controls, 0);
        let picture = Icon {
            texture: "ui\\p".into(),
            rect: Some([5.0, 6.0, 7.0, 8.0]),
        };
        level.add_talk_records(vec![
            NewsRecord {
                text: "\u{410} >> b".into(),
                icon: Some(picture),
            },
            NewsRecord {
                text: "c".into(),
                icon: None,
            },
        ]);
        let time = level.clock().time();
        let news = level.news().borrow();
        let [first, second] = news.items() else {
            panic!("{:?}", news.items());
        };
        assert_eq!(first.news_type, TALK_RECORD);
        assert_eq!((first.time, first.show_time), (time, 5_000));
        assert_eq!(first.text, b"\xc0 >> b");
        assert_eq!(first.texture, b"ui\\p");
        assert_eq!(first.rect, [5.0, 6.0, 7.0, 8.0]);
        assert_eq!((second.texture.len(), second.rect), (0, [0.0; 4]));
    }

    /// Script API O 4: the player's items used up (15), taken (27) and
    /// dropped (28), and its death (8), on the player's object; none at
    /// the first call.
    #[test]
    fn trading_raises_trade_start_and_stop_on_a_trader_partner() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::core::trade::TradeKind;
        use crate::talk_window::screen::Trading;
        let controls = Controls::new(Bindings::default(), Settings::default());
        let mut level = LevelScreen::empty(controls, 0);
        level
            .talk_mut()
            .ready_trades(0, 5, Some(TradeKind::Trader), 10);
        level
            .talk_mut()
            .ready_trades(0, 6, Some(TradeKind::Stalker), 11);
        let partner = level.talk().trades.get(0).unwrap().partner;
        assert_eq!(
            partner,
            Some((6, TradeKind::Stalker)),
            "trade-window.md 8.1"
        );
        assert_eq!(
            level.talk().trades.get(5).unwrap().partner,
            Some((0, TradeKind::Player))
        );
        level.talk_trading(Trading::Started([0, 5]));
        level.talk_trading(Trading::Stopped([0, 5]));
        level.talk_trading(Trading::Started([0, 6]));
        assert_eq!(
            level.take_object_events(),
            [(5, ObjectEvent::TradeStart), (5, ObjectEvent::TradeStop)]
        );
    }

    #[test]
    fn the_players_object_events_follow_its_character() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        let character = crate::inventory_screen::tests::character(&[("bread", 5, 3)]);
        let owner = character.owner.id;
        let controls = Controls::new(Bindings::default(), Settings::default());
        let mut level = LevelScreen::empty(controls, 0).with_character(character);
        assert_eq!(level.take_object_events(), []);
        let c = level.character_mut().unwrap();
        let bread = c.drop_item(5).unwrap();
        c.inventory.take(bread);
        assert_eq!(level.take_object_events(), [], "the same items");
        let c = level.character_mut().unwrap();
        let mut more = c.inventory.item(5).unwrap().clone();
        more.id = 6;
        c.inventory.take(more);
        c.eat(5).unwrap();
        let use_up = |item| (owner, ObjectEvent::UseItem { item: Some(item) });
        let took = |item| (owner, ObjectEvent::OnItemTake { item: Some(item) });
        let left = |item| (owner, ObjectEvent::OnItemDrop { item: Some(item) });
        assert_eq!(level.take_object_events(), [use_up(5), took(6), left(5)]);
        level
            .object_events
            .push((owner, ObjectEvent::Death { killer: None }));
        level.character_mut().unwrap().drop_item(6);
        assert_eq!(
            level.take_object_events(),
            [(owner, ObjectEvent::Death { killer: None }), left(6)]
        );
        assert_eq!(level.take_object_events(), []);
    }

    /// docs/behavior/weapon-states.md: the player's weapons run their
    /// client updates each frame on the global clock, a sprint started or
    /// stopped switches the idle at once (5.1), and the item in the hands
    /// sets the sprint check and the look's factor (8).
    #[test]
    fn the_player_s_weapon_follows_its_states() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis, GamepadButton};
        use crate::core::movement::Settings;
        use crate::core::weapons::{Cycle, WeaponMotions, hand};
        let mut level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        level.collision = solid_floor_and_wall_world(50.0);
        level.force_player_position([2.0, 0.0, 0.2]);
        level.set_camera_angles([std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
        let mut character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
        let cycle = |name: &str, stop_at_end, keys| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys,
        };
        let lists = [
            (("anim_idle", false), vec![cycle("idle", false, 30)]),
            (
                ("anim_idle_sprint", false),
                vec![cycle("idle_sprint", false, 30)],
            ),
            (("anim_draw", false), vec![cycle("draw", true, 3)]),
        ];
        let item = &mut character.inventory.items[0];
        item.config.control_inertion_factor = 1.5;
        item.weapon.as_mut().unwrap().motions =
            Some(Arc::new(WeaponMotions::new(lists.into_iter().collect())));
        let mut level = level.with_character(character);
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        let weapon = |level: &LevelScreen| {
            let inv = &level.character().unwrap().inventory;
            let w = inv.weapon_in_hands().unwrap();
            (w.state, w.played.as_ref().map(|p| p.motion.clone()))
        };
        // Taken out: showing for `draw`'s 100 ms, then idle.
        frames(&mut level, &mut input, 3);
        assert_eq!(weapon(&level), (hand::SHOWING, Some("draw".to_owned())));
        frames(&mut level, &mut input, 8);
        assert_eq!(weapon(&level), (hand::IDLE, Some("idle".to_owned())));
        assert_eq!(level.player().control_inertia, 1.5);
        // Running forward and sprinting: `idle_sprint` at once.
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        for pressed in [true, false] {
            let button = GamepadButton::LeftStick;
            input.handle(Event::GamepadButton { button, pressed });
        }
        frames(&mut level, &mut input, 10);
        assert!(level.player().state().flags.sprint);
        assert_eq!(weapon(&level).1.as_deref(), Some("idle_sprint"));
        // `sprint_allowed = false` in the hands: no sprint, back to idle.
        let item = &mut level.character_mut().unwrap().inventory.items[0];
        item.config.sprint_allowed = false;
        frames(&mut level, &mut input, 2);
        assert!(!level.player().state().flags.sprint);
        assert!(level.player().state().sprint_requested);
        assert_eq!(weapon(&level).1.as_deref(), Some("idle"));
    }

    /// weapon-firing.md: the gamepad's right trigger held fires the
    /// automatic weapon in the hands on the weapons' frame time, its
    /// rounds leaving the magazine; the touch buttons show for it.
    #[test]
    fn the_player_fires_the_weapon_in_its_hands() {
        use crate::controls::Bindings;
        use crate::core::character::inventory::ItemState;
        use crate::core::input::{Event, GamepadAxis};
        use crate::core::movement::Settings;
        use crate::core::weapons::{Cycle, FiringKind, Round, WeaponMotions, hand};
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
        let cycle = |name: &str, stop_at_end, keys| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys,
        };
        let lists = [
            (("anim_idle", false), vec![cycle("idle", false, 30)]),
            (("anim_draw", false), vec![cycle("draw", true, 3)]),
            (("anim_shoot", false), vec![cycle("shoot", true, 5)]),
        ];
        let round = Round {
            section: "ammo".into(),
            k_dist: 1.0,
            k_disp: 1.0,
            k_hit: 1.0,
            k_impulse: 1.0,
            k_pierce: 1.0,
            k_ap: 0.0,
            tracer_color: 0,
            air_resistance: 0.4,
            buck_shot: 1,
            impair: 1.0,
            wm_size: 0.05,
            tracer: false,
            explosive: false,
            box_size: 30,
        };
        let fire = FireConfig {
            kind: FiringKind::AutomaticCapable,
            addition: None,
            period: 0.1,
            fire_modes: vec![1, -1],
            preferred_fire_mode: -1,
            dispersion_start: 0,
            hit_power: [0.35; 4],
            hit_impulse: 50.0,
            fire_distance: 1000.0,
            bullet_speed: 400.0,
            use_aim_bullet: false,
            time_to_aim: 0.0,
            fire_dispersion_base: 0.5,
            tracers: true,
            tracers_color: 255,
            rounds: vec![round],
            magazine_size: 30,
            tri_state_reload: false,
        };
        let item = &mut character.inventory.items[0];
        let ItemState::Weapon(state) = &mut item.state else {
            panic!("a weapon");
        };
        state.ammo_in_magazine = 30;
        let w = item.weapon.as_mut().unwrap();
        w.motions = Some(Arc::new(WeaponMotions::new(lists.into_iter().collect())));
        w.set_fire(Arc::new(fire));
        w.dispersion = Some(Arc::new(DispersionConfig {
            base: 0.5 * dispersion::DEGREES,
            condition_factor: 5.0,
            silencer_k: 1.0,
            factors: Default::default(),
            min_radius: 30.0,
            max_radius: 100.0,
        }));
        let degrees = |x: f32| x * dispersion::DEGREES;
        w.recoil = Some(Arc::new(RecoilKeys {
            max_angle: degrees(10.0),
            relax_speed: degrees(5.0),
            relax_speed_ai: degrees(5.0),
            max_angle_horz: degrees(20.0),
            step_angle_horz: degrees(1.1),
            dispertion_frac: 0.9,
            kick: Some(recoil::KickKeys {
                dispersion: degrees(0.15),
                dispersion_inc: degrees(0.3),
            }),
            silencer_k: 1.0,
        }));
        let mut level = level.with_character(character);
        level.set_frame_time(1.0 / 60.0);
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        let rounds =
            |level: &LevelScreen| match &level.character().unwrap().inventory.items[0].state {
                ItemState::Weapon(w) => w.ammo_in_magazine,
                _ => 0,
            };
        assert_eq!(level.crosshair_dispersion(), 0.0);
        frames(&mut level, &mut input, 12);
        let buttons = level.slot_buttons();
        assert!(buttons.fire && buttons.fire_mode);
        // weapon-dispersion.md 3: the crosshair follows the weapon's θ
        // (without the player's keys, its part alone), else 0.02.
        let theta = level.crosshair_dispersion();
        assert!((theta - 0.5 * dispersion::DEGREES).abs() < 1e-7, "{theta}");
        level.set_dynamic_crosshair(false);
        frames(&mut level, &mut input, 1);
        assert_eq!(level.crosshair_dispersion(), dispersion::STATIC_CROSSHAIR);
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightTrigger,
            value: 1.0,
        });
        frames(&mut level, &mut input, 1);
        let inv = &level.character().unwrap().inventory;
        assert_eq!(inv.weapon_in_hands().unwrap().next, hand::FIRE);
        // About a shot every 0.1 s: 1 + 30 / 6 in 31 frames.
        frames(&mut level, &mut input, 31);
        assert_eq!(rounds(&level), 24);
        // weapon-recoil.md 3, 11: in automatic fire each kick turned the
        // first-person camera up at once (1 … 6: 0.36 × … 0.45 × each
        // angle); the effect is inactive, its offset the sum.
        let up = -level.player().angles().pitch;
        let angles: f32 = (1..=6).map(|n| degrees(0.15 + 0.3 * n as f32)).sum();
        assert!(up >= 0.8 * angles - 1e-5 && up <= angles + 1e-5, "{up}");
        let shot = |level: &LevelScreen| match level.camera_effects.find(recoil::SHOT_EFFECT) {
            Some(PlayerCameraEffect::Shot(s)) => s.clone(),
            other => panic!("{other:?}"),
        };
        let effect = shot(&level);
        assert!(!effect.active && (effect.v - up).abs() < 1e-5);
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightTrigger,
            value: 0.0,
        });
        frames(&mut level, &mut input, 10);
        assert_eq!(rounds(&level), 24);
        let inv = &level.character().unwrap().inventory;
        assert_eq!(inv.weapon_in_hands().unwrap().state, hand::IDLE);
        // 7: firing stopped reset the offsets; the camera keeps its turn.
        assert_eq!((shot(&level).v, shot(&level).h), (0.0, 0.0));
        assert_eq!(-level.player().angles().pitch, up);
    }

    /// knife.md 2, 3: the knife in the hands attacks on the gamepad's right
    /// trigger (`wpn_fire`) and left trigger (`wpn_zoom`), striking at the
    /// end of each start motion; the touch Fire and Second attack buttons
    /// show for it.
    #[test]
    fn the_player_attacks_with_the_knife() {
        use crate::controls::Bindings;
        use crate::core::character::inventory::ItemState;
        use crate::core::input::{Event, GamepadAxis};
        use crate::core::movement::Settings;
        use crate::core::weapons::knife::{Attack, KnifeConfig};
        use crate::core::weapons::{Cycle, Weapon, WeaponMotions, hand};
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
        let cycle = |name: &str, stop_at_end, keys| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys,
        };
        let lists = [
            (("anim_idle", false), vec![cycle("idle", false, 30)]),
            (("anim_draw", false), vec![cycle("draw", true, 3)]),
            (("anim_shoot1_start", false), vec![cycle("s1", true, 6)]),
            (("anim_shoot1_end", false), vec![cycle("e1", true, 6)]),
            (("anim_shoot2_start", false), vec![cycle("s2", true, 6)]),
            (("anim_shoot2_end", false), vec![cycle("e2", true, 6)]),
        ];
        let attack = |hit_type| Attack {
            powers: [2.0; 4],
            impulse: 120.0,
            hit_type,
        };
        let item = &mut character.inventory.items[0];
        let w = item.weapon.as_mut().unwrap();
        *w = Weapon::new(WeaponKind::Knife, hand::IDLE);
        w.motions = Some(Arc::new(WeaponMotions::new(lists.into_iter().collect())));
        w.set_knife(Arc::new(KnifeConfig {
            wm_size: 0.1,
            strike_sounds: vec!["knife".into()],
            fire_distance: 1.4,
            bullet_speed: 1000.0,
            attacks: [attack(3), attack(9)],
        }));
        let mut level = level.with_character(character);
        level.set_frame_time(1.0 / 60.0);
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        let knife = |level: &LevelScreen| {
            let w = level.character().unwrap().inventory.weapon_in_hands();
            let w = w.unwrap();
            let played = w.played.as_ref().map(|p| p.motion.clone());
            (w.state, played)
        };
        let rounds =
            |level: &LevelScreen| match &level.character().unwrap().inventory.items[0].state {
                ItemState::Weapon(w) => w.ammo_in_magazine,
                _ => 0,
            };
        frames(&mut level, &mut input, 12);
        let buttons = level.slot_buttons();
        assert!(buttons.fire && buttons.second_attack && !buttons.aim && !buttons.reload);
        let trigger = |input: &mut Input, axis, value| {
            input.handle(Event::GamepadAxis { axis, value });
        };
        trigger(&mut input, GamepadAxis::RightTrigger, 1.0);
        frames(&mut level, &mut input, 2);
        assert_eq!(knife(&level), (hand::FIRE, Some("s1".into())));
        // The start motion takes 200 ms; at its end the strike, which keeps
        // two rounds in the magazine.
        frames(&mut level, &mut input, 13);
        assert_eq!(knife(&level), (hand::FIRE, Some("e1".into())));
        assert_eq!(rounds(&level), 2);
        trigger(&mut input, GamepadAxis::RightTrigger, 0.0);
        frames(&mut level, &mut input, 16);
        assert_eq!(knife(&level), (hand::IDLE, Some("idle".into())));
        trigger(&mut input, GamepadAxis::LeftTrigger, 1.0);
        frames(&mut level, &mut input, 2);
        assert_eq!(knife(&level), (hand::SECOND_FIRE, Some("s2".into())));
        frames(&mut level, &mut input, 13);
        assert_eq!(knife(&level).1.as_deref(), Some("e2"));
        assert!(!level.aiming());
    }

    /// weapon-zoom.md: the gamepad's left trigger held zooms the weapon in
    /// the hands: the aiming flag is set, the field of view moves toward
    /// the zoom factor × 0.75, the zoom progress reaches 1 in 0.25 s and
    /// the wheel steps the zoom instead of the slots; released, all goes
    /// back. The touch Aim button shows for it.
    #[test]
    fn the_player_aims_the_weapon_in_its_hands() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis};
        use crate::core::movement::Settings;
        use crate::core::weapons::zoom::InertiaKeys;
        use crate::core::weapons::{Cycle, WeaponMotions};
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
        let cycle = |name: &str, stop_at_end, keys| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys,
        };
        let lists = [
            (("anim_idle", false), vec![cycle("idle", false, 30)]),
            (("anim_idle_aim", false), vec![cycle("idle_aim", false, 30)]),
            (("anim_draw", false), vec![cycle("draw", true, 3)]),
        ];
        let keys = InertiaKeys {
            epsilon: 0.03,
            disp_min: 0.0,
            speed_min: 0.0,
            disp_k: 0.0,
            speed_k: 0.0,
            delta_time: 2000,
        };
        let zoom = ZoomConfig {
            enabled: true,
            ironsight: zoom::SIGHT_FACTOR,
            own_scope: Some(50.0),
            scope_status: 0,
            attached_scope: None,
            launcher_status: 0,
            own_picture: None,
            attached_picture: None,
            frames: None,
            aim: None,
            aim_launcher: None,
            rotate_time: zoom::ROTATE_TIME,
            inertia: Some((keys, keys)),
        };
        let w = character.inventory.items[0].weapon.as_mut().unwrap();
        w.motions = Some(Arc::new(WeaponMotions::new(lists.into_iter().collect())));
        w.set_zoom(Arc::new(zoom), 0);
        let mut level = level.with_character(character);
        level.set_frame_time(1.0 / 60.0);
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        let weapon = |level: &LevelScreen| {
            let inv = &level.character().unwrap().inventory;
            inv.weapon_in_hands().cloned()
        };
        frames(&mut level, &mut input, 12);
        assert!(level.slot_buttons().aim && !level.slot_buttons().zoom_steps);
        assert_eq!(level.player().fov(), 67.5);
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftTrigger,
            value: 1.0,
        });
        frames(&mut level, &mut input, 1);
        let w = weapon(&level).unwrap();
        assert!(w.zoomed && level.aiming() && level.player().aiming);
        assert_eq!(w.played.unwrap().motion, "idle_aim");
        assert!(level.camera_effects.find(ZOOM_INERTIA).is_some());
        // view-projection.md 1: smoothed by 10 × 1/60 a frame.
        let fov = level.player().fov();
        assert!((fov - (67.5 - (67.5 - 37.5) / 6.0)).abs() < 1e-4, "{fov}");
        frames(&mut level, &mut input, 50);
        assert!((level.player().fov() - 37.5).abs() < 0.01);
        assert_eq!(weapon(&level).unwrap().zoom_progress, 1.0);
        // active-slot.md 5.2: the wheel is the zoom step's, taken.
        input.handle(Event::Wheel { steps: -1 });
        frames(&mut level, &mut input, 1);
        assert_eq!(level.character().unwrap().inventory.active_slot, Some(2));
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftTrigger,
            value: 0.0,
        });
        frames(&mut level, &mut input, 1);
        assert!(
            !weapon(&level).unwrap().zoomed && level.camera_effects.find(ZOOM_INERTIA).is_none()
        );
        frames(&mut level, &mut input, 60);
        assert!(!level.aiming());
        assert!((level.player().fov() - 67.5).abs() < 0.01);
        assert_eq!(weapon(&level).unwrap().zoom_progress, 0.0);
    }

    /// hud-zoom.md 2, 5; weapon-zoom.md 5; view-projection.md 3.1: with a
    /// permanent scope the field of view stays 67.5 while the zoom
    /// progress grows; at 1 it becomes the factor's, the zoom picture is
    /// drawn and the first-person model is not; zoomed out, the picture
    /// is gone in the same frame.
    #[test]
    fn a_scope_picture_shows_once_aimed() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis};
        use crate::core::movement::Settings;
        use crate::core::weapons::{Cycle, WeaponMotions};
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
        let cycle = |name: &str, stop_at_end, keys| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys,
        };
        let lists = [
            (("anim_idle", false), vec![cycle("idle", false, 30)]),
            (("anim_idle_aim", false), vec![cycle("idle_aim", false, 30)]),
            (("anim_draw", false), vec![cycle("draw", true, 3)]),
        ];
        let zoom = ZoomConfig {
            enabled: true,
            ironsight: zoom::SIGHT_FACTOR,
            own_scope: Some(20.0),
            scope_status: 1,
            attached_scope: None,
            launcher_status: 0,
            own_picture: Some("wpn\\scope".into()),
            attached_picture: None,
            frames: None,
            aim: None,
            aim_launcher: None,
            rotate_time: zoom::ROTATE_TIME,
            inertia: None,
        };
        let w = character.inventory.items[0].weapon.as_mut().unwrap();
        w.motions = Some(Arc::new(WeaponMotions::new(lists.into_iter().collect())));
        w.set_zoom(Arc::new(zoom), 0);
        let mut level = level.with_character(character);
        level.set_frame_time(1.0 / 60.0);
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        let drawn = |level: &LevelScreen| {
            let inv = &level.character().unwrap().inventory;
            inv.weapon_in_hands().unwrap().hud.draw
        };
        frames(&mut level, &mut input, 12);
        assert_eq!(level.zoom_hud(), None);
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftTrigger,
            value: 1.0,
        });
        frames(&mut level, &mut input, 5);
        let w = level
            .character()
            .unwrap()
            .inventory
            .weapon_in_hands()
            .unwrap();
        assert!(w.zoomed && w.zoom_progress > 0.0 && w.zoom_progress < 1.0);
        assert_eq!(level.player().fov(), 67.5);
        assert_eq!(level.zoom_hud(), None);
        assert!(drawn(&level));
        frames(&mut level, &mut input, 60);
        assert!((level.player().fov() - 15.0).abs() < 0.01);
        let hud = level.zoom_hud().unwrap();
        assert_eq!(hud.picture.as_deref(), Some("wpn\\scope"));
        assert!(hud.corners.is_empty());
        assert!(!drawn(&level));
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftTrigger,
            value: 0.0,
        });
        frames(&mut level, &mut input, 1);
        assert_eq!(level.zoom_hud(), None);
    }

    /// bullet-tracers.md 3: the frames draw the tracers of the copy taken
    /// at the hand-over, so a tracer bullet fired in frame F shows from
    /// frame F + 1, after its first step; one without the flag never does.
    #[test]
    fn a_tracer_bullet_shows_from_the_frame_after_its_shot() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::core::weapons::tracers::{TracerColours, TracerSettings};
        use crate::core::weapons::{Bullet, BulletFlight, FlightSettings};
        let mut level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        // A level box the bullets stay in, without triangles.
        let cform = volya_engine_formats::level_cform::Cform {
            bbox_min: [-1000.0; 3],
            bbox_max: [1000.0; 3],
            ..Default::default()
        };
        level.collision = Arc::new(CollisionWorld::new(cform, Vec::new()).unwrap());
        level.bullets.tracers = Some(Tracers {
            settings: TracerSettings {
                width: 0.08,
                length_max: 10.0,
                length_min: 2.0,
            },
            colours: TracerColours(vec![0xffff_8900]),
            time_step: 33,
        });
        let mut flight = BulletFlight::new(FlightSettings {
            time_step: 33,
            gravity: 0.0,
            air_resistance: 0.0,
            min_speed: 3.0,
            hit_probability_max_dist: 10.0,
        });
        let v = level.player.view();
        let ahead = |k: f32| std::array::from_fn(|i| v.eye[i] + v.direction[i] * k);
        let bullet = |tracer, origin| Bullet {
            origin,
            direction: v.direction,
            speed: 400.0,
            power: 0.5,
            impulse: 50.0,
            distance: 1000.0,
            hit_type: 8,
            k_pierce: 1.0,
            k_ap: 0.0,
            air_resistance: 0.0,
            wm_size: 0.05,
            tracer,
            tracer_color: 0,
            explosive: false,
            ricochets: true,
            hit: true,
            holder: 0,
            weapon: 20,
            aimed: false,
            material: impacts::BULLET_MATERIAL,
        };
        flight.fire(bullet(true, ahead(30.0)), level.frame + 1);
        flight.fire(bullet(false, ahead(40.0)), level.frame + 1);
        level.bullets.flight = Some(flight);
        let input = Input::new();
        let tracers = |level: &LevelScreen| {
            let scene = level.scene(Resolution::new(1024, 768));
            scene.world.map(|w| w.tracers.as_ref().clone())
        };
        level.set_global_clock(33);
        level.update(33, &input);
        assert_eq!(tracers(&level).map(|t| t.len()), Some(0));
        level.set_global_clock(66);
        level.update(66, &input);
        let shown = tracers(&level).unwrap();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].colour, 0xffff_8900);
        // The head at the bullet after one step of 13.2 m.
        let head: Vec3 = std::array::from_fn(|i| (shown[0].head[0][i] + shown[0].head[3][i]) / 2.0);
        let expected = ahead(43.2);
        assert!(
            (0..3).all(|i| (head[i] - expected[i]).abs() < 1e-3),
            "{head:?} {expected:?}"
        );
    }

    /// bullet-impacts.md 2, 3, 4.5: a bullet meeting a concrete wall head
    /// on stops there, and the hand-over at the next frame plays a collide
    /// sound of the pair of `objects\bullet` and the wall's material at
    /// the contact point.
    #[test]
    fn a_bullet_stopped_by_a_wall_plays_its_pairs_collide_sound() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::core::weapons::{Bullet, BulletFlight, FlightSettings};
        use crate::footsteps::PairLists;
        use volya_engine_formats::gamemtl::{GameMaterial, MaterialPair, NO_LINK, PairTable};
        use volya_engine_formats::level_cform::{Cform, CformTriangle};
        let material = |id: u32, name: &str| GameMaterial {
            id,
            name: name.into(),
            ..GameMaterial::default()
        };
        let materials = vec![
            material(0, "materials\\concrete"),
            material(1, "objects\\bullet"),
        ];
        let mut triangles = [[0, 1, 2], [0, 2, 3]].map(|v| CformTriangle {
            vertices: v,
            attributes: 0,
        });
        crate::core::collision::map_materials(&mut triangles, &materials).unwrap();
        let cform = Cform {
            bbox_min: [-20.0, -1.0, -20.0],
            bbox_max: [20.0, 5.0, 20.0],
            vertices: vec![
                [-5.0, 0.0, 10.0],
                [-5.0, 4.0, 10.0],
                [5.0, 4.0, 10.0],
                [5.0, 0.0, 10.0],
            ],
            triangles: triangles.to_vec(),
        };
        let collision = CollisionWorld::new(cform, materials.clone()).unwrap();
        let pair = MaterialPair {
            first: 1,
            second: 0,
            id: 72,
            link: NO_LINK,
            fifth_word: 0,
            breaking: String::new(),
            step: String::new(),
            collide: "a,b".into(),
            particles: String::new(),
            marks: String::new(),
        };
        let pairs = MaterialPairs {
            lists: vec![PairLists {
                collide: vec!["a".into(), "b".into()],
                ..PairLists::default()
            }],
            table: PairTable::build(&materials, &[pair]).unwrap(),
        };
        let settings = ImpactSettings {
            energy_factor: 0.8,
            energy_limit: 0.5,
            explode_particles: Vec::new(),
        };
        let mut level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        level.bullets.impacts = Some(LevelImpacts::new(settings, Arc::new(pairs), &collision));
        level.collision = Arc::new(collision);
        let mut flight = BulletFlight::new(FlightSettings {
            time_step: 33,
            gravity: 9.81,
            air_resistance: 0.4,
            min_speed: 3.0,
            hit_probability_max_dist: 10.0,
        });
        flight.fire(
            Bullet {
                origin: [0.0, 1.0, 0.0],
                direction: [0.0, 0.0, 1.0],
                speed: 400.0,
                power: 0.5,
                impulse: 50.0,
                distance: 1000.0,
                hit_type: 8,
                k_pierce: 1.0,
                k_ap: 0.0,
                air_resistance: 0.4,
                wm_size: 0.05,
                tracer: false,
                tracer_color: 0,
                explosive: false,
                ricochets: true,
                hit: true,
                holder: 0,
                weapon: 20,
                aimed: false,
                material: impacts::BULLET_MATERIAL,
            },
            level.frame + 1,
        );
        level.bullets.flight = Some(flight);
        let input = Input::new();
        let mut sounds = Vec::new();
        for t in [16, 32, 48] {
            level.set_global_clock(t);
            level.update(t, &input);
            sounds.extend(level.take_impact_sounds());
        }
        assert_eq!(sounds.len(), 1, "{sounds:?}");
        let s = sounds[0];
        assert_eq!((s.pair, s.holder), (0, 0));
        assert!(s.item < 2);
        assert!((s.point[2] - 10.0).abs() < 1e-4, "{s:?}");
        // Stopped: factor 0 of 0 gives no piercing, and head on no
        // ricochet.
        assert!(level.bullets.flight.as_ref().unwrap().bullets().is_empty());
    }

    /// bullet-flight.md 3.2 step 2, 4.2 – 4.4: a stalker's bullet whose
    /// ray crosses the player's bone element reaches it with the
    /// threshold the values give: the player's hit probability (no weapon
    /// object), the weapon's `hit_probability_gd_novice` (a weapon of the
    /// player's) and the holder's `hit_probability_factor`.
    #[test]
    fn a_stalker_s_bullet_reaches_the_player_by_the_hit_probability() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::core::weapons::{Bullet, BulletFlight, FlightSettings};
        use volya_engine_formats::bone_physics::{Sphere, UsedShape};
        use volya_engine_formats::gamemtl::{DYNAMIC, GameMaterial};
        const STALKER: u16 = 7;
        const RIFLE: u16 = 2;
        // (player's hit probability, the rifle's gd_novice, the stalker's
        // factor, the bullet's weapon id): whether the player is reached.
        let reached = |player: Option<f32>, rifle: f32, factor: Option<f32>, weapon: u16| {
            let materials = vec![GameMaterial {
                name: "materials\\flesh".into(),
                flags: DYNAMIC,
                ..GameMaterial::default()
            }];
            let cform = volya_engine_formats::level_cform::Cform {
                bbox_min: [-1000.0; 3],
                bbox_max: [1000.0; 3],
                ..Default::default()
            };
            let mut character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
            character.hits.hit_probability = player;
            let w = character.inventory.items[0].weapon.as_mut().unwrap();
            w.hit_probability[0] = rifle;
            let controls = Controls::new(Bindings::default(), Settings::default());
            let mut level = LevelScreen::empty(controls, 0).with_character(character);
            level.collision = Arc::new(CollisionWorld::new(cform, materials).unwrap());
            // The player's model: one bone, a sphere of 0.5 m 1 m above its
            // feet (at the origin).
            let mut names = Names::default();
            let bone = names.add("bip01");
            let identity: Mat4 =
                std::array::from_fn(|r| std::array::from_fn(|c| f32::from(r == c)));
            let header = volya_engine_formats::model::Header {
                kind: 10,
                shader: 0,
                box_min: [-1.0, 0.0, -1.0],
                box_max: [1.0, 2.0, 1.0],
                sphere_centre: [0.0, 1.0, 0.0],
                sphere_radius: 1.0,
            };
            let shape = UsedShape::Sphere(Sphere {
                centre: [0.0, 1.0, 0.0],
                radius: 0.5,
            });
            let model = LoadedModel::new(
                names.add("actor"),
                header,
                Box::default(),
                &[(bone, identity)],
            )
            .with_shapes(Box::new([Some(shape)]))
            .with_materials(Box::new(["materials\\flesh".into()]));
            level.player_model = Some(Rc::new((model, names)));
            if let Some(f) = factor {
                level.set_hit_probability_factor(STALKER, f);
            }
            let mut flight = BulletFlight::new(FlightSettings {
                time_step: 33,
                gravity: 0.0,
                air_resistance: 0.0,
                min_speed: 3.0,
                hit_probability_max_dist: 10.0,
            });
            flight.fire(
                Bullet {
                    origin: [0.0, 1.0, -20.0],
                    direction: [0.0, 0.0, 1.0],
                    speed: 600.0,
                    power: 0.5,
                    impulse: 50.0,
                    distance: 1000.0,
                    hit_type: 8,
                    k_pierce: 1.0,
                    k_ap: 0.0,
                    air_resistance: 0.0,
                    wm_size: 0.05,
                    tracer: false,
                    tracer_color: 0,
                    explosive: false,
                    ricochets: true,
                    hit: true,
                    holder: STALKER,
                    weapon,
                    aimed: false,
                    material: impacts::BULLET_MATERIAL,
                },
                level.frame + 1,
            );
            level.bullets.flight = Some(flight);
            level.set_global_clock(33);
            level.update(33, &Input::new());
            let contacts = level.bullets.flight.as_mut().unwrap().hand_over();
            let player = level.character().unwrap().owner.id;
            contacts.iter().any(|c| {
                c.struck
                    == Struck::Object {
                        id: player,
                        bone: 0,
                    }
                    && (c.point[2] + 0.5).abs() < 1e-3
            })
        };
        // The player's hit probability, unset: threshold 1.
        assert!(reached(None, 0.0, None, 20));
        // 0: passed through (the draw is above 0).
        assert!(!reached(Some(0.0), 1.0, None, 20));
        // A weapon object of the player's: its gd_novice at k = 1 (20 m
        // away), whatever the player's.
        assert!(!reached(None, 0.0, None, RIFLE));
        assert!(reached(Some(0.0), 1.0, None, RIFLE));
        // The stalker's factor.
        assert!(!reached(None, 1.0, Some(0.0), 20));
        assert!(reached(None, 1.0, Some(1.0), 20));
    }

    /// weapon-reloading.md 4.3: the boxes returned rounds ask for are made
    /// as the player's items holding their rounds, placed by
    /// player-state.md 3.3; a section of no item fails.
    #[test]
    fn returned_rounds_make_the_player_s_boxes() {
        use crate::controls::Bindings;
        use crate::core::character::inventory::ItemState;
        use crate::core::movement::Settings;
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let character = crate::inventory_screen::tests::character(&[("wpn_ak74", 2, 0)]);
        let mut level = level.with_character(character);
        let system = volya_engine_formats::ltx::parse(
            b"[fmj]\nclass = AMMO\ninv_weight = 0.3\nbox_size = 30\n",
        )
        .unwrap();
        level.boxes_made = vec![("fmj".into(), 30), ("fmj".into(), 12)];
        level.make_returned_boxes(&system).unwrap();
        assert!(level.boxes_made.is_empty());
        let inv = &level.character().unwrap().inventory;
        let boxes: Vec<_> = (inv.items.iter())
            .filter(|i| i.config.section == "fmj")
            .map(|i| (i.id, i.place, i.state.clone()))
            .collect();
        let made = |id, rounds_left| (id, Place::Backpack, ItemState::Ammunition { rounds_left });
        assert_eq!(boxes, [made(3, 30), made(4, 12)]);
        level.boxes_made = vec![("nothing".into(), 1)];
        assert!(level.make_returned_boxes(&system).is_err());
    }

    /// throwing-hands.md: a grenade in the hands thrown with the touch Fire
    /// button runs its throw, leaves the inventory and writes its log line
    /// (6.2); the touch buttons show for it.
    #[test]
    fn the_player_throws_the_grenade_in_its_hands() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, TouchButton};
        use crate::core::movement::Settings;
        use crate::core::weapons::Cycle;
        use crate::core::weapons::throwing::state;
        let level = LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut character = crate::inventory_screen::tests::character(&[("grenade_f1", 7, 1)]);
        let cycle = |name: &str, stop_at_end| Cycle {
            name: name.to_owned(),
            stop_at_end,
            speed: 655,
            keys: 3,
        };
        let motions = [
            state::SHOWING,
            state::HIDING,
            state::THROW_BEGIN,
            state::THROW_ACT,
            state::THROW_END,
        ];
        let mut motions: Vec<_> = (motions.iter())
            .map(|&s| (s, Some(cycle("m", true))))
            .collect();
        motions.push((state::IDLE, Some(cycle("idle", false))));
        let config = ThrowConfig::new([10.0, 25.0, 30.0, 15.0], 2500, motions);
        let item = &mut character.inventory.items[0];
        item.throwable.as_mut().unwrap().config = Some(Arc::new(config));
        let mut level = level.with_character(character);
        let mut input = Input::new();
        let mut t = 0;
        let mut frames = |level: &mut LevelScreen, input: &mut Input, n: usize| {
            for _ in 0..n {
                t += 16;
                level.set_global_clock(t);
                level.update(t, input);
                input.end_frame();
            }
        };
        frames(&mut level, &mut input, 10);
        let buttons = level.slot_buttons();
        assert!(buttons.fire && buttons.throw && !buttons.grenade_type);
        let in_hands = |level: &LevelScreen| {
            let inv = &level.character().unwrap().inventory;
            inv.throwable_in_hands().map(|t| t.state)
        };
        assert_eq!(in_hands(&level), Some(state::IDLE));
        for pressed in [true, false] {
            let button = TouchButton::Fire;
            input.handle(Event::TouchButton { button, pressed });
        }
        frames(&mut level, &mut input, 2);
        assert_eq!(in_hands(&level), Some(state::THROW_BEGIN));
        frames(&mut level, &mut input, 40);
        let inv = &level.character().unwrap().inventory;
        assert!(inv.item(7).is_none(), "thrown and destroyed");
        assert_eq!(inv.in_hands(), None);
        let log = level.take_log();
        assert_eq!(log.len(), 1);
        assert!(log[0].starts_with("Destroying local grenade[7]["));
        assert!(!level.slot_buttons().throw);
    }

    /// weapon-states.md 3.1: a player's weapon's lists are read from its
    /// hud section and its first-person model's motions, once per section;
    /// a list the model lacks fails.
    #[test]
    fn the_player_s_weapons_load_their_motion_lists() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        let chunk = |id: u32, data: &[u8]| {
            let mut b = id.to_le_bytes().to_vec();
            b.extend((data.len() as u32).to_le_bytes());
            b.extend(data);
            b
        };
        // A model with embedded motions: chunk 15's definitions (name,
        // flags, speed) and chunk 14's key counts.
        let model = |motions: &[(&str, u32, u32)]| {
            let mut params = 3u16.to_le_bytes().to_vec();
            params.extend(0u16.to_le_bytes());
            params.extend((motions.len() as u16).to_le_bytes());
            let mut keys = chunk(0, &(motions.len() as u32).to_le_bytes());
            for (k, &(name, flags, count)) in motions.iter().enumerate() {
                params.extend(name.as_bytes());
                params.push(0);
                params.extend(flags.to_le_bytes());
                params.extend(0xFFFFu16.to_le_bytes());
                params.extend((k as u16).to_le_bytes());
                for v in [1.0f32, 1.0, 2.0, 2.0] {
                    params.extend(v.to_le_bytes());
                }
                let mut m = name.as_bytes().to_vec();
                m.push(0);
                m.extend(count.to_le_bytes());
                keys.extend(chunk(k as u32 + 1, &m));
            }
            let mut file = chunk(14, &keys);
            file.extend(chunk(15, &params));
            // An animated skeleton (type 3) with one bone, `wpn_body`, the
            // hud section's fire bone (shot-effects.md 2.4).
            let mut header = vec![4u8, 3, 0, 0];
            header.extend([0u8; 40]);
            file.extend(chunk(1, &header));
            let mut names = 1u32.to_le_bytes().to_vec();
            names.extend(b"wpn_body\0\0");
            names.extend([0u8; 60]);
            file.extend(chunk(13, &names));
            let mut bone = 0u32.to_le_bytes().to_vec();
            bone.extend(b"default\0");
            bone.extend([0u8; 112 + 4 + 56 + 4 + 8 + 24]);
            bone.extend([0u8; 16]);
            file.extend(chunk(16, &bone));
            file
        };
        let mut tree = crate::fixture::tree();
        let mut data = crate::fixture::data(&tree);
        data.system = volya_engine_formats::ltx::parse(
            b"[wpn_ak74]\nclass = WP_AK74\nhud = wpn_ak74_hud\nrpm = 600\nfire_modes = 1, -1\n\
              ammo_class = ammo\nhit_power = 0.35\nhit_impulse = 50\nfire_distance = 1000\n\
              bullet_speed = 400\nuse_aim_bullet = false\nfire_dispersion_base = 0.5\n\
              fire_dispersion_condition_factor = 5\nmin_radius = 30\nmax_radius = 100\n\
              PDM_disp_base = 1.25\nzoom_enabled = false\n\
              cam_max_angle = 10\ncam_relax_speed = 5\ncam_max_angle_horz = 20\n\
              cam_step_angle_horz = 1.1\ncam_dispersion = 0.15\n\
              light_disabled = true\nshell_point = 0\nfire_point = 0\n\
              grenade_flame_particles = weapons\\generic_weapon01\n\
              hand_dependence = 1\nposition = 0, 0, 0\norientation = 0, 0, 0\n\
              [actor]\ndisp_base = 0.8\ndisp_aim = 0.04\ndisp_vel_factor = 2\n\
              disp_accel_factor = 2\ndisp_crouch_factor = -0.2\ndisp_crouch_no_acc_factor = -0.4\n\
              [ammo]\nk_dist = 1\nk_disp = 1.5\nk_hit = 1\nk_impulse = 1\nk_pierce = 1\nbuck_shot = 1\n\
              impair = 1\nwm_size = 0.05\ntracer = off\nexplosive = off\nbox_size = 30\n\
              [bullet_manager]\nair_resistance_k = 0.4\n\
              [wpn_ak74_hud]\nvisual = weapons\\ak74_hud\nanim_idle = idle\nanim_reload = reload\n\
              anim_draw = draw\nanim_holster = holster\nanim_shoot = shoot\n\
              fire_bone = wpn_body\nfire_point = 0\n\
              position = 0, 0, 0.1\norientation = 0, 0, 0\n",
        )
        .unwrap();
        let path = data
            .aliases
            .path("$game_meshes$", "weapons\\ak74_hud.ogf")
            .unwrap();
        let path = vfs::normalize(&path).unwrap();
        let motions = [
            ("idle", 0, 30),
            ("reload", 2, 60),
            ("draw", 2, 21),
            ("draw1", 2, 36),
            ("holster", 2, 10),
        ];
        tree.insert(&path, model(&motions));
        let character =
            crate::inventory_screen::tests::character(&[("wpn_ak74", 1, 0), ("wpn_ak74", 2, 0)]);
        let controls = Controls::new(Bindings::default(), Settings::default());
        let mut level = LevelScreen::empty(controls, 0).with_character(character);
        // Without `anim_shoot`'s motion: an assertion failure.
        let e = level.load_weapon_motions(&tree, &data).unwrap_err();
        assert!(e.to_string().contains("anim_shoot"), "{e}");
        let mut motions = motions.to_vec();
        motions.push(("shoot", 2, 3));
        tree.insert(&path, model(&motions));
        level.load_weapon_motions(&tree, &data).unwrap();
        let inv = &level.character().unwrap().inventory;
        let lists: Vec<_> = (inv.items.iter())
            .map(|i| i.weapon.as_ref().unwrap().motions.clone().unwrap())
            .collect();
        assert!(Arc::ptr_eq(&lists[0], &lists[1]), "once per section");
        // weapon-recoil.md 1.1: the recoil keys, once per section.
        let recoil: Vec<_> = (inv.items.iter())
            .map(|i| i.weapon.as_ref().unwrap().recoil.clone().unwrap())
            .collect();
        assert!(Arc::ptr_eq(&recoil[0], &recoil[1]));
        assert_eq!(recoil[0].max_angle, 10.0 * dispersion::DEGREES);
        // hud-first-person-model.md 1.2: one record per hud section.
        let record = |i: usize| inv.items[i].hud().unwrap().record.clone().unwrap();
        assert!(Arc::ptr_eq(&record(0), &record(1)));
        assert_eq!(record(0).offset[3], [0.0, 0.0, 0.1, 1.0]);
        let draw = lists[0].list(("anim_draw", false)).unwrap();
        let delays: Vec<_> = draw.iter().map(|c| (c.name.as_str(), c.delay())).collect();
        assert_eq!(delays, [("draw", 700), ("draw1", 1201)]);
        // weapon-firing.md: the firing keys, once per section too; the
        // queue the current fire mode, automatic.
        let w = inv.items[0].weapon.as_ref().unwrap();
        let fire = |i: usize| inv.items[i].weapon.as_ref().unwrap().fire.clone().unwrap();
        assert!(Arc::ptr_eq(&fire(0), &fire(1)));
        assert_eq!(
            (fire(0).fire_modes.clone(), w.trigger.queue),
            (vec![1, -1], -1)
        );
        // weapon-dispersion.md 1: the dispersion keys, once per section;
        // the remembered `k_disp` 1 with an empty magazine (1.3).
        let weapon = |i: usize| inv.items[i].weapon.as_ref().unwrap();
        let disp = |i: usize| weapon(i).dispersion.clone().unwrap();
        assert!(Arc::ptr_eq(&disp(0), &disp(1)));
        assert_eq!((disp(0).factors.base, w.k_disp), (1.25, 1.0));
        let p = level.dispersion.player.unwrap();
        assert_eq!((p.vel_factor, p.crouch_factor), (2.0, -0.2));
        // weapon-zoom.md 1: the zoom keys, once per section.
        let zoom = |i: usize| weapon(i).zoom.clone().unwrap();
        assert!(Arc::ptr_eq(&zoom(0), &zoom(1)) && !zoom(0).enabled);
    }

    /// docs/behavior/active-slot.md: the slot keys, cycling (by the
    /// wheel), the touch slot buttons, the gamepad's weapon wheel and quick
    /// use (by the gamepad's
    /// d-pad, gamepad-layout.md 2) reach
    /// the player's inventory with no window open while it is alive (4.1,
    /// 5, 9); the inventory screen and climbing block slots (6); the
    /// inventory's update switches the item in the hands (3).
    #[test]
    fn the_player_handles_the_slot_actions() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis, GamepadButton, Key, TouchButton};
        use crate::core::movement::Settings;
        let character = crate::inventory_screen::tests::character(&[
            ("wpn_pm", 1, 0),
            ("wpn_ak74", 2, 0),
            ("medkit", 3, 3),
        ]);
        let bindings = Bindings::read(&[b"bind wpn_2 k2\nbind wpn_3 k3\n"]);
        let controls = Controls::new(bindings, Settings::default());
        let mut level = LevelScreen::empty(controls, 0).with_character(character);
        let mut input = Input::new();
        // One frame: the actions, then the player's update.
        let frame = |level: &mut LevelScreen, input: &mut Input| {
            level.wheel_frame(input);
            level.slot_frame(input);
            level.character_mut().unwrap().inventory.update();
            input.end_frame();
            level.character().unwrap().inventory.active_slot
        };
        let key = |input: &mut Input, name: &str| {
            let key = Key::from_dik_name(name).unwrap();
            input.handle(Event::Key { key, pressed: true });
            input.handle(Event::Key {
                key,
                pressed: false,
            });
        };
        let pad = |input: &mut Input, button: GamepadButton, pressed: bool| {
            input.handle(Event::GamepadButton { button, pressed });
        };
        assert_eq!(
            frame(&mut level, &mut input),
            Some(1),
            "the first slot taken"
        );
        key(&mut input, "k3");
        assert_eq!(frame(&mut level, &mut input), Some(2));
        // The wheel turned down: prev_slot.
        input.handle(Event::Wheel { steps: 1 });
        assert_eq!(frame(&mut level, &mut input), Some(1));
        // Turned up: next_slot.
        input.handle(Event::Wheel { steps: -1 });
        assert_eq!(frame(&mut level, &mut input), Some(2), "next_slot");
        for pressed in [true, false] {
            let button = TouchButton::Slot(2);
            input.handle(Event::TouchButton { button, pressed });
        }
        assert_eq!(
            frame(&mut level, &mut input),
            Some(1),
            "the touch slot 2 button"
        );
        assert_eq!(
            level.slot_buttons().slots,
            [None, Some(true), Some(false), None, None, None]
        );
        // The active slot's key puts it away.
        key(&mut input, "k2");
        assert_eq!(frame(&mut level, &mut input), None);
        frame(&mut level, &mut input);
        // The gamepad's weapon wheel (#1834): LB held, the right stick
        // pointing right (slot key 2's sector, the pistol's), LB released.
        pad(&mut input, GamepadButton::LeftShoulder, true);
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightX,
            value: 1.0,
        });
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightY,
            value: -0.4,
        });
        assert_eq!(frame(&mut level, &mut input), None);
        let (wheel, slots) = level.weapon_wheel().expect("open");
        assert_eq!(wheel.highlighted(), Some(2));
        assert_eq!(
            slots.map(|s| (s.held, s.active)),
            [
                (false, false),
                (true, false),
                (true, false),
                (false, false),
                (false, false),
                (false, false)
            ]
        );
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightX,
            value: 0.0,
        });
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightY,
            value: 0.0,
        });
        pad(&mut input, GamepadButton::LeftShoulder, false);
        assert_eq!(frame(&mut level, &mut input), Some(1), "the wheel's slot 2");
        assert!(level.weapon_wheel().is_none());
        key(&mut input, "k2");
        assert_eq!(frame(&mut level, &mut input), None);
        // Quick use by the gamepad's d-pad right: the medkit used, its
        // message's item taken.
        assert!(level.slot_buttons().medkit);
        pad(&mut input, GamepadButton::DpadRight, true);
        frame(&mut level, &mut input);
        pad(&mut input, GamepadButton::DpadRight, false);
        let used = level.take_quick_used();
        assert_eq!(used.len(), 1);
        assert_eq!(used[0].config.section, "medkit");
        assert!(level.character().unwrap().inventory.item(3).is_none());
        assert!(!level.slot_buttons().medkit);
        // A window open: nothing reaches the player.
        level.controls_mut().keys_only = Some(Vec::new());
        key(&mut input, "k2");
        assert_eq!(frame(&mut level, &mut input), None);
        level.controls_mut().keys_only = None;
        key(&mut input, "k2");
        assert_eq!(frame(&mut level, &mut input), Some(1));
        // Dead: nothing reaches the player, nor is any slot blocked.
        level.character_mut().unwrap().conditions.health = 0.0;
        assert_eq!(level.slot_buttons(), SlotButtons::default());
        key(&mut input, "k3");
        level.block_player_slots(ALL_SLOTS, true);
        assert_eq!(frame(&mut level, &mut input), Some(1));
    }

    /// level.md 3: an entry no draw uses is still created, so one the
    /// library lacks (static-shading.md 3.4) or with too few textures (7.1)
    /// fails the load; a good one has its textures located.
    #[test]
    fn an_unused_shader_table_entry_fails_the_load() {
        let definitions: HashMap<String, Definition> = [(
            "default".to_owned(),
            Definition {
                tag: "LM      ".into(),
                name: "default".into(),
                version: 1,
                properties: Vec::new(),
            },
        )]
        .into();
        let associations = HashMap::new();
        let library = ShaderLibrary {
            definitions: &definitions,
            scripted: &|_| false,
            associations: &associations,
        };
        let create = |entries: &[&str]| {
            let shaders: Vec<String> = entries.iter().map(|&e| e.to_owned()).collect();
            let mut located = Vec::new();
            create_table(&library, &shaders, &mut |t| {
                located.push(t.clone());
                Ok(t)
            })
            .map(|()| located)
        };
        assert_eq!(
            create(&["", "default/a,lmap#1_1,lmap#1_2"]).unwrap(),
            ["a", "lmap#1_1", "lmap#1_2"]
        );
        let err = create(&["default/a,lmap#1_1,lmap#1_2", "nothing/x"]).unwrap_err();
        assert!(
            err.to_string().contains("nothing not found in library"),
            "{err}"
        );
        let err = create(&["default/a,lmap#1_1"]).unwrap_err();
        assert!(err.to_string().contains("Not enought textures"), "{err}");
    }

    #[test]
    fn stereo_scene_runs_single_visibility_pass_and_carries_both_eye_views() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::render::xr::{FovTangents, Pose, StereoEyeInput, XR_WORLD_NEAR};

        let mut mono_level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        let mut stereo_level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);

        // Give both levels an occlusion triangle so `Occlusion::draw` consumes RNG draws
        // once per camera pass (`random.next_k()`).
        let hom = crate::core::occlusion::OcclusionMesh::new(&[
            volya_engine_formats::level_hom::HomRecord {
                vertices: [[-2.0, -1.0, 5.0], [-2.0, 4.0, 5.0], [2.0, -1.0, 5.0]],
                two_sided: 1,
            },
        ]);
        let make_vis = || {
            LevelVisibility::new(
                &volya_engine_formats::level::Level {
                    header: (14, 0),
                    shaders: Vec::new(),
                    visuals: Vec::new(),
                    portals: Vec::new(),
                    lights: Vec::new(),
                    glows: Vec::new(),
                    sectors: Vec::new(),
                },
                Some(hom.clone()),
                std::iter::empty(),
                Vec::new(),
            )
            .unwrap()
        };
        *mono_level.visibility.get_mut() = make_vis();
        *stereo_level.visibility.get_mut() = make_vis();

        // Rolled 6DoF head pose (`roll = 0.45 rad`) in `local` space and asymmetric stereo eye inputs.
        let s = (0.45f32 * 0.5).sin();
        let c = (0.45f32 * 0.5).cos();
        let head = Pose {
            position: [0.0, 0.0, 0.0],
            orientation: [0.0, 0.0, s, c],
        };
        let rh = head.right();
        let ipd = 0.064f32;
        let eyes = [
            StereoEyeInput {
                pose: Pose {
                    position: [
                        head.position[0] - rh[0] * ipd * 0.5,
                        head.position[1] - rh[1] * ipd * 0.5,
                        head.position[2] - rh[2] * ipd * 0.5,
                    ],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -1.25,
                    right: 0.85,
                    up: 0.95,
                    down: -1.10,
                },
                viewport: [0, 0, 1680, 1760],
            },
            StereoEyeInput {
                pose: Pose {
                    position: [
                        head.position[0] + rh[0] * ipd * 0.5,
                        head.position[1] + rh[1] * ipd * 0.5,
                        head.position[2] + rh[2] * ipd * 0.5,
                    ],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -0.85,
                    right: 1.25,
                    up: 0.95,
                    down: -1.10,
                },
                viewport: [1680, 0, 1680, 1760],
            },
        ];

        stereo_level.set_stereo_view(Some((head, eyes)));
        mono_level.paused(16);
        stereo_level.paused(16);

        // Both levels drew from the shared RNG generator once for the single HOM
        // triangle in view (not 2× for two eyes).
        let mono_next = mono_level.random.with(|g| g.next_k());
        let stereo_next = stereo_level.random.with(|g| g.next_k());
        assert_eq!(stereo_next, mono_next, "stereo update must run 1× RNG pass");

        // `stereo_views` uses `XR_WORLD_NEAR` (`0.1 m`) even while paused, and
        // `update_view` sets `stereo_level.near` to `XR_WORLD_NEAR` in open space.
        let paused_scene = stereo_level.scene(Resolution::new(1024, 768));
        let want_eye0_proj = eyes[0]
            .fov
            .projection_matrix(XR_WORLD_NEAR, stereo_level.environment.far_plane);
        assert_eq!(
            paused_scene.world.unwrap().stereo.unwrap()[0].projection,
            want_eye0_proj
        );
        stereo_level.update_view();
        assert!((stereo_level.near - XR_WORLD_NEAR).abs() < 1e-6);
        let scene = stereo_level.scene(Resolution::new(1024, 768));
        let world = scene.world.expect("world scene");
        let stereo_eyes = world.stereo.expect("stereo eyes present");
        assert_eq!(stereo_eyes[0].viewport, [0, 0, 1680, 1760]);
        assert_eq!(stereo_eyes[1].viewport, [1680, 0, 1680, 1760]);
        assert_ne!(stereo_eyes[0].eye, stereo_eyes[1].eye);
        assert_ne!(stereo_eyes[0].projection, stereo_eyes[1].projection);
        let enclosing = stereo_level.stereo_views().unwrap();
        assert_eq!(world.view, enclosing.view);
        assert_eq!(world.projection, enclosing.projection);

        // Moving and turning the player transforms the `local` WebXR poses
        // onto Marked One's `base_eye` (`[-246, -24 + eye_height(0), -135]`, yaw `+pi/2`).
        stereo_level
            .player
            .body_mut()
            .set_position([-246.0, -24.0, -135.0]);
        stereo_level.set_camera_angles([std::f32::consts::FRAC_PI_2, 0.0, 0.0]);
        stereo_level.set_stereo_view(Some((head, eyes)));
        let standing_eye_h = stereo_level.player().config.eye_height(0);
        let moved = stereo_level.stereo_views().unwrap();
        assert!((moved.head.position[0] - -246.0).abs() < 1e-4);
        assert!((moved.head.position[1] - (-24.0 + standing_eye_h)).abs() < 1e-4);
        assert!((moved.head.position[2] - -135.0).abs() < 1e-4);
        assert!((moved.head.forward()[0] - 1.0).abs() < 1e-4);
        assert!((stereo_level.camera().view.eye[0] - -246.0).abs() < 1e-4);

        // Clearing stereo returns to mono `Scene`.
        stereo_level.set_stereo_view(None);
        assert!(
            stereo_level
                .scene(Resolution::new(1024, 768))
                .world
                .unwrap()
                .stereo
                .is_none()
        );
    }

    fn test_stereo_eyes(head: crate::render::xr::Pose) -> [crate::render::xr::StereoEyeInput; 2] {
        use crate::render::xr::{FovTangents, Pose, StereoEyeInput};
        let rh = head.right();
        let ipd = 0.064f32;
        [(-0.5f32, [0, 0, 800, 800]), (0.5f32, [800, 0, 800, 800])].map(|(side, viewport)| {
            StereoEyeInput {
                pose: Pose {
                    position: [
                        head.position[0] + rh[0] * ipd * side,
                        head.position[1] + rh[1] * ipd * side,
                        head.position[2] + rh[2] * ipd * side,
                    ],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -1.0,
                    right: 1.0,
                    up: 1.0,
                    down: -1.0,
                },
                viewport,
            }
        })
    }

    fn quat_axis_angle(axis: [f32; 3], rad: f32) -> [f32; 4] {
        let (s, c) = (rad * 0.5).sin_cos();
        [axis[0] * s, axis[1] * s, axis[2] * s, c]
    }

    fn mul_q([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
        [
            aw * bx + ax * bw + ay * bz - az * by,
            aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw,
            aw * bw - ax * bx - ay * by - az * bz,
        ]
    }

    fn solid_floor_and_wall_world(wall_z: f32) -> Arc<CollisionWorld> {
        use volya_engine_formats::gamemtl::GameMaterial;
        use volya_engine_formats::level_cform::{Cform, CformTriangle};
        let materials = vec![
            GameMaterial {
                id: 0,
                name: "default".into(),
                flags: 0,
                friction: 1.0,
                spring: 1.0,
                damping: 1.0,
                ..GameMaterial::default()
            },
            GameMaterial {
                id: 1,
                name: "materials\\concrete".into(),
                flags: 0,
                friction: 1.0,
                spring: 1.0,
                damping: 1.0,
                ..GameMaterial::default()
            },
        ];
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        let mut add_quad = |q: [Vec3; 4], mat: u32| {
            let b = vertices.len() as u32;
            vertices.extend(q);
            for idx in [[0, 1, 2], [0, 2, 3]] {
                triangles.push(CformTriangle {
                    vertices: idx.map(|i| b + i),
                    attributes: mat,
                });
            }
        };
        // Floor at y = 0 facing +y (`(v1 - v0) × (v2 - v1)` = `+y`).
        add_quad(
            [
                [-20.0, 0.0, -20.0],
                [-20.0, 0.0, 20.0],
                [20.0, 0.0, 20.0],
                [20.0, 0.0, -20.0],
            ],
            1,
        );
        // Solid wall at z = `wall_z` facing -z (`(v1 - v0) × (v2 - v1)` = `-z`).
        add_quad(
            [
                [-10.0, 0.0, wall_z],
                [-10.0, 4.0, wall_z],
                [10.0, 4.0, wall_z],
                [10.0, 0.0, wall_z],
            ],
            1,
        );
        crate::core::collision::map_materials(&mut triangles, &materials).unwrap();
        let cform = Cform {
            bbox_min: [-20.0, -1.0, -20.0],
            bbox_max: [20.0, 5.0, 20.0],
            vertices,
            triangles,
        };
        Arc::new(CollisionWorld::new(cform, materials).unwrap())
    }

    #[test]
    fn xr_6dof_camera_bypasses_desktop_clamp_bob_and_inert_and_aims_camera() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis};
        use crate::core::movement::Settings;
        use crate::render::xr::Pose;

        let settings = Settings {
            cam_inert: 0.85,
            ..Settings::default()
        };
        let mut level = LevelScreen::empty(Controls::new(Bindings::default(), settings), 0);
        level.collision = solid_floor_and_wall_world(50.0);

        // Pitch 89° straight up (`-89°` around `+x` in LH engine space -> `forward.y = +sin(89°)`,
        // exceeding desktop `lim_pitch = [-1.5, 1.5]` rad = `85.94°`) combined with 40° head roll!
        let pitch_up_89 = quat_axis_angle([1.0, 0.0, 0.0], -89f32.to_radians());
        let roll_40 = quat_axis_angle([0.0, 0.0, 1.0], 40f32.to_radians());
        let head = Pose {
            position: [0.0, 0.0, 0.0],
            orientation: mul_q(pitch_up_89, roll_40),
        };
        let eyes = test_stereo_eyes(head);
        level.set_stereo_view(Some((head, eyes)));

        // Step while holding left stick forward and injecting mouse/right-stick motion: in XR,
        // mouse/continuous look is ignored, walk-bob and `cam_inert` do not perturb `head` or
        // `camera().view`, pitch stays at 89° (unclamped), roll stays at 40°, and FoV stays `90°`!
        let mut input = Input::new();
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        input.handle(Event::PointerMotion {
            delta: [40.0, -30.0],
        });
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::RightY,
            value: 1.0,
        });
        for step in 1..=10 {
            level.update(step * 16, &input);
            input.end_frame();
        }
        let stereo = level.stereo_views().expect("stereo views");
        let active = level.camera().view;
        let feet = level.player().body().position();
        let standing_eye_h = level.player().config.eye_height(0);
        assert!((active.eye[0] - feet[0]).abs() < 1e-4);
        assert!(
            (active.eye[1] - (feet[1] + standing_eye_h)).abs() < 1e-4,
            "eye y {:?} vs feet {:?} (must have zero walk-bob)",
            active.eye,
            feet
        );
        assert!((active.eye[2] - feet[2]).abs() < 1e-4);
        assert!(
            active.direction[1] > 89f32.to_radians().sin() - 1e-4,
            "89° upward pitch preserved past [-1.5, 1.5] desktop clamp: {:?}",
            active.direction
        );
        assert!(
            stereo.head.up()[0].abs() > 0.01,
            "40° roll preserved: {:?}",
            stereo.head.up()
        );
        assert_eq!(active.direction, stereo.head.forward());
        assert_eq!(active.up, stereo.head.up());
        assert!(
            (active.fov_y_degrees - 90.0).abs() < 1e-3,
            "XR FoV ({}) bypasses desktop FoV ({})",
            active.fov_y_degrees,
            level.player().fov()
        );
    }

    #[test]
    fn xr_stationary_head_anchors_to_base_eye_tracks_unclamped_offset_preserves_ipd_and_keeps_body_controller_driven()
     {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis, GamepadButton};
        use crate::core::movement::Settings;
        use crate::render::xr::Pose;

        let mut level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        level.collision = solid_floor_and_wall_world(50.0);
        level.force_player_position([2.0, 0.0, 0.2]);
        level.set_camera_angles([std::f32::consts::FRAC_PI_2, 0.0, 0.0]);

        let standing_eye_h = level.player().config.eye_height(0);
        let crouch_eye_h = level.player().config.eye_height(1);

        // 1. Seated player (`head.position = [0.4, 0.0, -0.3]` in `local` space, or `< 1.30 m`)
        //    spawns at Marked One's standing `base_eye` (`[2.0, 1.53, 0.2]`) facing `+pi/2`,
        //    with `box_index() == 0` (crouch NOT forced!) and full `L3` sprint speed!
        let room_yaw = 0.4f32;
        let head0 = Pose {
            position: [0.4, 0.0, -0.3],
            orientation: quat_axis_angle([0.0, 1.0, 0.0], room_yaw),
        };
        level.set_stereo_view(Some((head0, test_stereo_eyes(head0))));
        let v0 = level.camera().view;
        assert!(
            (v0.eye[0] - 2.0).abs() < 1e-4
                && (v0.eye[1] - standing_eye_h).abs() < 1e-4
                && (v0.eye[2] - 0.2).abs() < 1e-4,
            "seated head anchored to standing base_eye: {v0:?}"
        );
        assert!((level.camera().yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert_eq!(level.player().body().box_index(), 0);
        assert!(!level.player().state().flags.crouch);

        // Push left stick forward (`LeftY = -1.0`) and click `L3` (`GamepadButton::LeftStick`):
        // sprints along `+x` (`+pi/2`) at full sprint speed (`> 7.0 m/s`, well above run `3.57 m/s`).
        let mut input = Input::new();
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        input.handle(Event::GamepadButton {
            button: GamepadButton::LeftStick,
            pressed: true,
        });
        let mut t = 0u64;
        for step in 0..40 {
            t += 16;
            level.update(t, &input);
            input.end_frame();
            if step == 0 {
                input.handle(Event::GamepadButton {
                    button: GamepadButton::LeftStick,
                    pressed: false,
                });
            }
        }
        assert_eq!(level.player().body().box_index(), 0);
        assert!(
            level.player().state().flags.sprint,
            "seated player sprints with L3"
        );
        let sprint_vel = level.player().body().velocity();
        let sprint_speed = sprint_vel[0].hypot(sprint_vel[2]);
        assert!(
            sprint_speed > 7.0,
            "seated L3 sprint reached full sprint speed: {sprint_speed:.2} m/s ({sprint_vel:?})"
        );

        // Release stick and settle to rest.
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: 0.0,
        });
        for _ in 0..60 {
            t += 16;
            level.update(t, &input);
            input.end_frame();
        }
        let rest_feet = level.player().body().position();
        assert_eq!(
            [
                level.player().body().velocity()[0],
                level.player().body().velocity()[2]
            ],
            [0.0, 0.0]
        );

        // 2. Controller `B` (`GamepadButton::East`) toggles crouch (`box_index() == 1`,
        //    `camera().view.eye[1]` drops to `crouch_eye_h`) and stands back up on a second press.
        input.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: true,
        });
        t += 16;
        level.update(t, &input);
        input.end_frame();
        input.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: false,
        });
        t += 16;
        level.update(t, &input);
        input.end_frame();
        assert_eq!(level.player().body().box_index(), 1, "B engages crouch");
        assert_eq!(level.camera().view.eye, level.player().base_eye());
        assert!(
            (level.camera().view.eye[1] - (level.player().body().position()[1] + crouch_eye_h))
                .abs()
                < 1e-3,
            "crouch base_eye y: {:?}",
            level.camera().view.eye
        );

        input.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: true,
        });
        t += 16;
        level.update(t, &input);
        input.end_frame();
        input.handle(Event::GamepadButton {
            button: GamepadButton::East,
            pressed: false,
        });
        t += 16;
        level.update(t, &input);
        input.end_frame();
        assert_eq!(level.player().body().box_index(), 0, "B stands back up");
        assert_eq!(level.camera().view.eye, level.player().base_eye());
        assert!(
            (level.camera().view.eye[1] - (level.player().body().position()[1] + standing_eye_h))
                .abs()
                < 1e-3,
            "standing base_eye y: {:?}",
            level.camera().view.eye
        );

        // 3. Small 3D neck/head offset moves `world_head` 1:1 without moving `PlayerBody`.
        let stage_yaw = std::f32::consts::FRAC_PI_2 - room_yaw;
        let small_local = [0.08f32, -0.05, 0.09];
        let head_small = Pose {
            position: [
                head0.position[0] + small_local[0],
                head0.position[1] + small_local[1],
                head0.position[2] + small_local[2],
            ],
            orientation: head0.orientation,
        };
        level.set_stereo_view(Some((head_small, test_stereo_eyes(head_small))));
        t += 16;
        level.update(t, &input);
        let small_feet = level.player().body().position();
        assert_eq!(
            [small_feet[0], small_feet[2]],
            [rest_feet[0], rest_feet[2]],
            "neck parallax never moves PlayerBody"
        );
        let want_small = rot_y(stage_yaw, small_local);
        let base_eye = level.player().base_eye();
        let eye_small = level.camera().view.eye;
        for i in 0..3 {
            assert!(
                (eye_small[i] - (base_eye[i] + want_small[i])).abs() < 1e-5,
                "1:1 neck parallax axis {i}: {eye_small:?} vs {base_eye:?} + {want_small:?}"
            );
        }

        // 4. Physical vertical drop (`head.y = -0.60`) and large room lean (`[0.45, -0.60, 0.80]`,
        //    norm ~ 1.097 m > 0.90 m, rolled `25°`) NEVER force crouch or move `PlayerBody`,
        //    apply `world_head = base_eye + rot_y(stage.yaw, delta)` 1:1 unclamped with zero
        //    world swim, and preserve exact `0.064 m` stereo IPD separation!
        let large_local = [0.45f32, -0.60, 0.80];
        let head_large = Pose {
            position: [
                head0.position[0] + large_local[0],
                head0.position[1] + large_local[1],
                head0.position[2] + large_local[2],
            ],
            orientation: mul_q(
                head0.orientation,
                quat_axis_angle([0.0, 0.0, 1.0], 25f32.to_radians()),
            ),
        };
        level.set_stereo_view(Some((head_large, test_stereo_eyes(head_large))));
        t += 16;
        level.update(t, &input);
        assert_eq!(
            level.player().body().box_index(),
            0,
            "physical head drop never forces crouch"
        );
        assert!(!level.player().state().flags.crouch);
        let large_feet = level.player().body().position();
        assert_eq!(
            [large_feet[0], large_feet[2]],
            [rest_feet[0], rest_feet[2]],
            "physical room walk never moves PlayerBody"
        );

        let base_eye = level.player().base_eye();
        let want_large = rot_y(stage_yaw, large_local);
        let stereo = level.stereo_views().expect("unclamped stereo views");
        for i in 0..3 {
            assert!(
                (stereo.head.position[i] - (base_eye[i] + want_large[i])).abs() < 1e-5,
                "unclamped 1:1 large head translation axis {i}: {:?} vs {base_eye:?} + {want_large:?}",
                stereo.head.position
            );
        }
        let head_off = [
            stereo.head.position[0] - base_eye[0],
            stereo.head.position[1] - base_eye[1],
            stereo.head.position[2] - base_eye[2],
        ];
        let head_off_len =
            (head_off[0] * head_off[0] + head_off[1] * head_off[1] + head_off[2] * head_off[2])
                .sqrt();
        let large_len = (large_local[0] * large_local[0]
            + large_local[1] * large_local[1]
            + large_local[2] * large_local[2])
            .sqrt();
        assert!(
            large_len > 0.90 && (head_off_len - large_len).abs() < 1e-5,
            "large head offset (> 0.90 m) applied 1:1 without clamping: got {head_off_len}, want {large_len}"
        );

        let [left_eye, right_eye] = stereo.eyes;
        let baseline = [
            right_eye.eye[0] - left_eye.eye[0],
            right_eye.eye[1] - left_eye.eye[1],
            right_eye.eye[2] - left_eye.eye[2],
        ];
        let ipd =
            (baseline[0] * baseline[0] + baseline[1] * baseline[1] + baseline[2] * baseline[2])
                .sqrt();
        assert!(
            (ipd - 0.064).abs() < 1e-5,
            "full 64 mm stereo IPD preserved on large head lean: {ipd}"
        );

        // Non-finite head coordinates fall back cleanly to zero offset (`base_eye`).
        let head_nan = Pose {
            position: [f32::NAN, head0.position[1], head0.position[2]],
            orientation: head0.orientation,
        };
        level.set_stereo_view(Some((head_nan, test_stereo_eyes(head0))));
        let nan_eye = level.camera().view.eye;
        for i in 0..3 {
            assert!(
                (nan_eye[i] - base_eye[i]).abs() < 1e-5,
                "non-finite head position falls back to base_eye: {nan_eye:?} vs {base_eye:?}"
            );
        }
    }

    #[test]
    fn xr_head_in_geometry_fades_the_view_and_flat_play_never_does() {
        use crate::controls::Bindings;
        use crate::core::movement::Settings;
        use crate::render::xr::Pose;

        let mut level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        level.collision = solid_floor_and_wall_world(0.5);
        let at = |z: f32| Pose {
            position: [0.0, 0.0, z],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let fade_at = |level: &mut LevelScreen, z: f32| {
            level.set_stereo_view(Some((at(z), test_stereo_eyes(at(z)))));
            level.update_view();
            let world = level.scene(Resolution::new(1024, 768)).world.unwrap();
            assert_eq!(world.head_fade, level.head_fade);
            (level.camera().view.eye[2], level.head_fade)
        };
        assert_eq!(fade_at(&mut level, 0.0), (0.0, 0.0));
        // The near sphere meets the wall.
        let (z, fade) = fade_at(&mut level, 0.47);
        assert!((z - 0.47).abs() < 1e-4, "{z}");
        assert_eq!(fade, 1.0);
        let (_, fade) = fade_at(&mut level, 0.425);
        assert!((fade - 0.5).abs() < 1e-2, "{fade}");
        // Through the wall: black though no triangle is near the eye.
        let (z, fade) = fade_at(&mut level, 1.0);
        assert!(z > 0.9);
        assert_eq!(fade, 1.0);
        // Flat play never fades, the body unmoved by the head.
        level.set_stereo_view(None);
        level.update_view();
        assert_eq!(level.head_fade, 0.0);
        assert_eq!(level.player().body().position()[2], 0.0);
    }

    #[test]
    fn xr_snap_turn_head_relative_locomotion_and_reanchor() {
        use crate::controls::Bindings;
        use crate::core::input::{Event, GamepadAxis};
        use crate::core::movement::Settings;
        use crate::render::xr::Pose;

        let mut level =
            LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0);
        level.collision = solid_floor_and_wall_world(50.0);

        let head0 = Pose {
            position: [0.7, 0.0, -0.4],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        level.set_stereo_view(Some((head0, test_stereo_eyes(head0))));
        let eye_before = level.camera().view.eye;
        assert!((eye_before[0]).abs() < 1e-4 && (eye_before[2]).abs() < 1e-4);

        // Lean `[0.10, -0.03, 0.06]` away from `anchor_pos` and snap-turn `30°` (`pi / 6`):
        // pivots around the current `world_head` with zero XYZ jump!
        let head_lean = Pose {
            position: [0.8, -0.03, -0.34],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        level.set_stereo_view(Some((head_lean, test_stereo_eyes(head_lean))));
        let lean_eye_before = level.camera().view.eye;
        let step_30 = std::f32::consts::PI / 6.0;
        level.xr_snap_turn(step_30);
        let lean_eye_after = level.camera().view.eye;
        for axis in 0..3 {
            assert!(
                (lean_eye_after[axis] - lean_eye_before[axis]).abs() < 1e-5,
                "snap turn must not jump world_head: {lean_eye_before:?} -> {lean_eye_after:?}"
            );
        }
        assert!((level.camera().yaw - step_30).abs() < 1e-5);

        // Turn physical head 90° right (`+pi/2` in engine LH space) so total world yaw is `120°`
        // (`2 * pi / 3`), then push left thumbstick forward (`LeftY = -1.0`): walks along `120°`!
        let head_turned = Pose {
            position: head_lean.position,
            orientation: quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::FRAC_PI_2),
        };
        level.set_stereo_view(Some((head_turned, test_stereo_eyes(head_turned))));
        let target_yaw = step_30 + std::f32::consts::FRAC_PI_2;
        assert!((level.camera().yaw - target_yaw).abs() < 1e-5);

        let mut input = Input::new();
        input.handle(Event::GamepadAxis {
            axis: GamepadAxis::LeftY,
            value: -1.0,
        });
        for frame in 1..=20 {
            level.update(frame * 16, &input);
            input.end_frame();
        }
        let walked = level.player().body().position();
        let moved_len = walked[0].hypot(walked[2]);
        assert!(moved_len > 0.2, "thumbstick walked: {walked:?}");
        let walked_yaw = walked[0].atan2(walked[2]);
        assert!(
            (walked_yaw - target_yaw).abs() < 0.02,
            "walked along 6DoF head yaw ({walked_yaw:.4} vs {target_yaw:.4}): {walked:?}"
        );

        // `xr_reanchor()` resets `anchor_pos` so a shifted physical `local` pose lands cleanly
        // on Marked One's current `base_eye` while keeping world facing `target_yaw`.
        level.xr_reanchor();
        let head_recentered = Pose {
            position: [-1.1, -0.25, 0.9],
            orientation: quat_axis_angle([0.0, 1.0, 0.0], -0.3),
        };
        level.set_stereo_view(Some((head_recentered, test_stereo_eyes(head_recentered))));
        let want_eye = level.player().base_eye();
        let reanchored_eye = level.camera().view.eye;
        for axis in 0..3 {
            assert!(
                (reanchored_eye[axis] - want_eye[axis]).abs() < 1e-4,
                "{reanchored_eye:?} vs {want_eye:?}"
            );
        }
        assert!((level.camera().yaw - target_yaw).abs() < 1e-4);
    }

    #[test]
    fn xr_eye_height_scales_postures_clamps_crouch_ceilings_and_leaves_body_and_flat_view_untouched()
     {
        use crate::controls::Bindings;
        use crate::core::input::{Event, Key};
        use crate::core::movement::Settings;
        use crate::render::xr::Pose;

        let bindings = Bindings::read(&[b"bind crouch kLCONTROL\nbind accel kLSHIFT\n"]);
        let mut level = LevelScreen::empty(Controls::new(bindings, Settings::default()), 0);
        level.collision = solid_floor_and_wall_world(50.0);

        let orig_boxes = level.player().config.body.boxes;
        assert_eq!(
            orig_boxes,
            [[0.35, 0.9, 0.35], [0.35, 0.75, 0.35], [0.35, 0.6, 0.35]]
        );

        let head0 = Pose {
            position: [0.3, -0.2, -0.5],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        level.set_stereo_view(Some((head0, test_stereo_eyes(head0))));

        // 1. Default (`None` and `Some(1.53)`): standing `1.53 m`.
        let standing_eye_h = level.player().config.eye_height(0);
        assert_eq!(level.xr_eye_height(), None);
        assert!((level.camera().view.eye[1] - standing_eye_h).abs() < 1e-5);
        assert!((level.player().view().eye[1] - standing_eye_h).abs() < 1e-5);

        level.set_xr_eye_height(Some(standing_eye_h));
        assert_eq!(level.xr_eye_height(), Some(standing_eye_h));
        assert!((level.camera().view.eye[1] - standing_eye_h).abs() < 1e-5);

        // Out-of-range clamping (`[1.38, 2.00]`, covering `150 ..= 210 cm` minus `12 cm` crown-to-eye)
        // and non-finite / non-positive clearing.
        level.set_xr_eye_height(Some(1.10));
        assert_eq!(level.xr_eye_height(), Some(XR_MIN_EYE_HEIGHT));
        assert!((level.camera().view.eye[1] - 1.38).abs() < 1e-5);

        level.set_xr_eye_height(Some(1.38));
        assert_eq!(level.xr_eye_height(), Some(1.38));
        assert!((level.camera().view.eye[1] - 1.38).abs() < 1e-5);

        level.set_xr_eye_height(Some(1.98));
        assert_eq!(level.xr_eye_height(), Some(1.98));
        assert!((level.camera().view.eye[1] - 1.98).abs() < 1e-5);

        level.set_xr_eye_height(Some(2.50));
        assert_eq!(level.xr_eye_height(), Some(XR_MAX_EYE_HEIGHT));
        assert!((level.camera().view.eye[1] - 2.00).abs() < 1e-5);

        level.set_xr_eye_height(Some(f32::NAN));
        assert_eq!(level.xr_eye_height(), None);
        level.set_xr_eye_height(Some(0.0));
        assert_eq!(level.xr_eye_height(), None);

        // 2. Taller `1.75 m` standing (`box 0`) -> `1.75 m`; flat `Player::view()` stays `1.53 m`.
        level.set_xr_eye_height(Some(1.75));
        assert_eq!(level.player().body().box_index(), 0);
        assert!((level.camera().view.eye[1] - 1.75).abs() < 1e-5);
        assert!((level.stereo_views().unwrap().head.position[1] - 1.75).abs() < 1e-5);
        assert!(
            (level.player().view().eye[1] - 1.53).abs() < 1e-5,
            "flat Player::view() untouched: {:?}",
            level.player().view()
        );
        assert_eq!(level.player().config.body.boxes, orig_boxes);
        let shapes_of = |idx: usize| crate::core::collision::body::Shapes::of(orig_boxes[idx]);
        assert_eq!(level.player().body().shapes(), shapes_of(0));

        // 3. Crouch (`box 1`, `1.50 m` collision box): `1.275 * (1.75 / 1.53) = 1.4583 m`
        //    clamps to `1.50 - 0.10 = 1.40 m`, while shorter `1.42 m` scales proportionally
        //    to `1.275 * (1.42 / 1.53) = 1.183333 m` without hitting the ceiling clamp.
        let mut input = Input::new();
        input.handle(Event::Key {
            key: Key::LeftControl,
            pressed: true,
        });
        let mut t = 0u64;
        t += 16;
        level.update(t, &input);
        input.end_frame();
        assert_eq!(level.player().body().box_index(), 1);
        assert_eq!(level.player().body().shapes(), shapes_of(1));
        let feet_y = level.player().body().position()[1];
        let flat_crouch_view = level.player().view();
        assert!(
            (level.camera().view.eye[1] - (feet_y + 1.40)).abs() < 1e-4,
            "crouch at 1.75 m clamped to 1.40 m: {}",
            level.camera().view.eye[1] - feet_y
        );
        assert!((level.player().base_eye()[1] - (feet_y + 1.275)).abs() < 1e-4);

        level.set_xr_eye_height(Some(1.42));
        assert_eq!(level.player().view(), flat_crouch_view);
        let want_short_crouch = 1.275 * (1.42 / 1.53);
        assert!(
            want_short_crouch < 1.40
                && (level.camera().view.eye[1] - (feet_y + want_short_crouch)).abs() < 1e-4,
            "shorter 1.42 m crouch scales proportionally ({want_short_crouch}): {}",
            level.camera().view.eye[1] - feet_y
        );

        // 4. Low crouch (`box 2`, `1.20 m` collision box, `crouch + accel`):
        //    at `1.75 m` (`1.02 * 1.75 / 1.53 = 1.1667 m`) clamps to `1.20 - 0.10 = 1.10 m`;
        //    at `1.42 m` scales proportionally to `1.02 * (1.42 / 1.53) = 0.946667 m`.
        level.set_xr_eye_height(Some(1.75));
        input.handle(Event::Key {
            key: Key::LeftShift,
            pressed: true,
        });
        t += 16;
        level.update(t, &input);
        input.end_frame();
        assert_eq!(level.player().body().box_index(), 2);
        assert_eq!(level.player().body().shapes(), shapes_of(2));
        let feet_y = level.player().body().position()[1];
        let flat_low_crouch_view = level.player().view();
        assert!(
            (level.camera().view.eye[1] - (feet_y + 1.10)).abs() < 1e-4,
            "low crouch at 1.75 m clamped to 1.10 m: {}",
            level.camera().view.eye[1] - feet_y
        );
        assert!((level.player().base_eye()[1] - (feet_y + 1.02)).abs() < 1e-4);

        level.set_xr_eye_height(Some(1.42));
        assert_eq!(level.player().view(), flat_low_crouch_view);
        assert!((level.xr_base_eye()[1] - (feet_y + 1.02 * (1.42 / 1.53))).abs() < 1e-4);

        // Stand back up (`box 0`) at `1.42 m` -> `1.42 m`.
        input.handle(Event::Key {
            key: Key::LeftShift,
            pressed: false,
        });
        input.handle(Event::Key {
            key: Key::LeftControl,
            pressed: false,
        });
        for _ in 0..30 {
            t += 16;
            level.update(t, &input);
            input.end_frame();
        }
        assert_eq!(level.player().body().box_index(), 0);
        assert_eq!(level.player().body().shapes(), shapes_of(0));
        let feet_y = level.player().body().position()[1];
        assert!((level.camera().view.eye[1] - (feet_y + 1.42)).abs() < 1e-4);
        assert!((level.player().base_eye()[1] - (feet_y + 1.53)).abs() < 1e-4);
        assert!((level.player().view().eye[1] - (feet_y + 1.53)).abs() < 1e-3);
    }
}
