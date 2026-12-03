// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The game's scripts from program start to a New Game's first frame
//! (docs/behavior/script-api-engine-entry-points.md section 3; section
//! numbers are its): startup at program start, then the engine's calls
//! into scripts placed in the New Game's loading captions
//! (docs/behavior/loading-screen.md section 5) whose work they belong to.
//! See docs/architecture/scripts.md, Entry points.

use std::cell::{Ref, RefCell, RefMut};
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use crate::attached_items::Holdings;
use crate::characters::{CharacterData, CharacterFiles, Characters, ReadEntries, communities_in};
use crate::console_window::ConsoleWindow;
use crate::core::camera;
use crate::core::character::CharacterState;
use crate::core::character::active_slot::ALL_SLOTS;
use crate::core::character::hits::{Hit, HitType};
use crate::core::character::inventory::{Inventory, InventoryItem, ItemState, Place};
use crate::core::character_identity::{Identities, owner_trader_like};
use crate::core::collision::CollisionWorld;
use crate::core::collision::geometry::{self, Vec3};
use crate::core::config::{self, Config, PathAliases};
use crate::core::console::Console;
use crate::core::dialogs::Dialogs;
use crate::core::movement::View;
use crate::core::particles::collision::{Hit as RayHit, MASK_STATIC, front_hit, ray};
use crate::core::pause::Pause;
use crate::core::scripted_motion_channels::{ChannelCall, ChannelEvent, ChannelSounds};
use crate::core::simulation::restrictions::RestrictorShape;
use crate::core::simulation::{ACTOR_ID, NO_ID, Simulation};
use crate::core::vfs::Vfs;
use crate::core::zones;
use crate::data::GameData;
use crate::level::LevelScreen;
use crate::level_physics::{LevelPhysics, ScriptWorld};
use crate::loading_screen::{GAME_TYPE, Loading, Stage};
use crate::objects::{LoadedModel, Names};
use crate::render::present::EffectValues;
use crate::script::classes::OverrideFailure;
use crate::script::dialogs::{Event as DialogEvent, SharedDialog, TraderMotion, offer_talk};
use crate::script::effects_and_weather::{EffectorParams, WeatherChange};
use crate::script::entry_points::{GameScripts, Startup};
use crate::script::files::FileSystem;
use crate::script::game_object::callbacks::ObjectEvent;
use crate::script::game_object::object_binder::update_delta;
use crate::script::game_object::physics::{LevelQueries, PhysicsEvent, PhysicsShell, SightHit};
use crate::script::game_object::{
    EngineState, Event, GameObjects, Kinds, ObjectClass, Physics, Restrictor, SpawnData, Visual,
};
use crate::script::hud::Hud;
use crate::script::inventory::{Event as InventoryEvent, Inventories};
use crate::script::level::{Level, LevelEvent, LevelVertices};
use crate::script::loader::{Prefix, Trees};
use crate::script::object_factory::{CreatedObject, GameTypeKind, Sides};
use crate::script::services::{Camera as DeviceCamera, EngineServices};
use crate::script::simulation::Event as SimulationEvent;
use crate::script::simulation::{GameServerObjects, IdentitySource};
use crate::script::simulation_objects::Creation;
use crate::script::sound::creatures;
use crate::script::story::{Event as StoryEvent, Icon, SharedInfoPortions, SharedNews, Story};
use crate::script::values::Color;
use crate::script::window_files::WindowFiles;
use crate::script::{Error, ErrorKind};
use volya_engine_formats::cp1251;
use volya_engine_formats::dialog_files::Dialog;
use volya_engine_formats::model;
use volya_engine_formats::object::{ClassId, Kind, Object, ObjectRecord, Shape, SpawnHeader};
use volya_engine_formats::patrol_path::PatrolPaths;
use volya_engine_formats::ui::Resolution;

/// The server options of a New Game from the menu, `start
/// server(all/single/alife/new)` (level-loading.md section 2.1).
pub const SERVER_OPTIONS: &str = "all/single/alife/new";

/// The precache phase the client's synchronising asks for (3.3 step
/// 11.6; loading-screen.md's 30 frames).
pub const PRECACHE_FRAMES: u32 = 30;

/// The engine state the app shares with the scripts' engine services
/// (script API B, docs/behavior/script-api-engine-services.md): the app's
/// console (2) and pause (3.5), and the device, loading phases and game type
/// the app feeds. One for the whole run, made before the scripts start.
#[derive(Clone)]
pub struct Services(Rc<RefCell<EngineServices>>);

impl Services {
    /// The services over the app's `console`, with the settings `system`
    /// (`config\system.ltx`).
    pub fn new(console: Console, system: Config) -> Self {
        Services(Rc::new(RefCell::new(EngineServices::new(console, system))))
    }

    pub fn shared(&self) -> &Rc<RefCell<EngineServices>> {
        &self.0
    }

    pub fn borrow(&self) -> Ref<'_, EngineServices> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, EngineServices> {
        self.0.borrow_mut()
    }

    /// The engine's console (2.1).
    pub fn console(&self) -> Ref<'_, Console> {
        Ref::map(self.0.borrow(), |s| &s.console)
    }

    pub fn console_mut(&self) -> RefMut<'_, Console> {
        RefMut::map(self.0.borrow_mut(), |s| &mut s.console)
    }

    /// The game pause (3.5).
    pub fn paused(&self) -> bool {
        self.0.borrow().pause.is_on()
    }

    pub fn pause_mut(&self) -> RefMut<'_, Pause> {
        RefMut::map(self.0.borrow_mut(), |s| &mut s.pause)
    }

    /// Whether the HUD draws the pause caption now: its flag set by
    /// `pause(true)` and the game pause on (3.5). TODO(#1448): nothing draws
    /// it; how it looks is unestablished (#1447).
    pub fn pause_caption(&self) -> bool {
        let s = self.0.borrow();
        s.pause_caption && s.pause.is_on()
    }

    /// The scripts' `show()` and `hide()` calls applied to the console
    /// window (2.4), in order: it opens or closes as console-window.md 1
    /// and 2 describe.
    pub fn apply_console_window(&self, window: &mut ConsoleWindow) {
        let requests = self.0.borrow_mut().take_console_window();
        for show in requests {
            if show {
                window.open(&mut self.console_mut());
            } else {
                window.close();
            }
        }
    }

    /// A video-device reset to a back buffer of `video` (3.2, 3.4; its
    /// size is `vid_mode`'s, display-mode.md A.5).
    pub fn device_reset(&self, video: Resolution) {
        (self.0.borrow_mut().device).reset(video.width, video.height);
    }
}

/// The camera as the level applies it to the device scripts see (3.2):
/// its eye and directions, its vertical field of view, and the aspect
/// factor of its projection for a `width` x `height` frame (the
/// projection's horizontal scale over the vertical's,
/// [`crate::core::camera::projection`]).
pub fn device_camera(view: &View, width: u32, height: u32) -> DeviceCamera {
    let m = camera::view_matrix(view.eye, view.direction, view.up);
    DeviceCamera {
        pos: view.eye,
        dir: view.direction,
        top: view.up,
        right: [m[0][0], m[1][0], m[2][0]],
        fov: view.fov_y_degrees,
        aspect_ratio: camera::aspect_factor(width, height),
    }
}

/// Program start (3.1 step 2): the engine state the script interface
/// reads, and startup on the first game state, over the game's trees.
/// `services` are the app's ([`Services`]), and so is the in-game interface
/// `hud`.
pub fn start(
    data: &GameData,
    trees: Rc<dyn Trees>,
    resolution: Resolution,
    services: &Services,
    hud: &Rc<RefCell<Hud>>,
) -> io::Result<GameScripts> {
    let mut game = Err(io::Error::other("the game's files are unavailable"));
    trees.with_trees(&mut |tree, _| {
        game = config::load_aliased(tree, &data.aliases, "$game_config$", "game.ltx");
    })?;
    let system = Rc::new(data.system.clone());
    // TODO(#1003): the loose folders, the local time zone and the disk
    // changes from the platform.
    let files = FileSystem::new(
        Rc::clone(&trees),
        data.aliases.clone(),
        system,
        Rc::new(game?),
    );
    // Volya Engine has no command line: the default prefix, and the
    // rebuild is never kept (`-keep_lua`).
    let prefix = Prefix::from_command_line(&files.command_line);
    GameScripts::start(Startup {
        trees,
        aliases: data.aliases.clone(),
        prefix,
        services: Rc::clone(services.shared()),
        files: Rc::new(RefCell::new(files)),
        // The level's objects as scripts see them, fed by the level
        // ([`client_spawning`], [`level_frame`]).
        objects: Rc::new(RefCell::new(GameObjects::new())),
        // The story's information portions are the level's, shared at
        // spawning ([`client_spawning`]).
        story: Rc::new(RefCell::new(story(data))),
        dialogs: Rc::default(),
        // The game's clocks as scripts read them, fed by the level
        // ([`client_spawning`], [`level_frame`]).
        times: Rc::default(),
        sounds: Rc::default(),
        simulation: Rc::default(),
        window_files: Rc::new(RefCell::new(window_files(data, resolution))),
        level: Rc::default(),
        effects_and_weather: Rc::default(),
        hud: Rc::clone(hud),
    })
    .map_err(fatal)
}

/// What script API G3's names read: the texture registry the main menu
/// filled (5.3), the named colours, the string table, the UI fonts (created
/// with the title menu's, before scripts start) and the resolution of the
/// `_16` rule, which [`set_resolution`] keeps current.
fn window_files(data: &GameData, resolution: Resolution) -> WindowFiles {
    WindowFiles {
        resolution,
        colors: data.colors.clone(),
        textures: data.descriptions.clone(),
        strings: Some(Arc::clone(&data.strings)),
        fonts_created: true,
        ..WindowFiles::default()
    }
}

/// The output resolution changed: the `_16` rule of script API G3's
/// readers follows it (ui-layout.md 1.1).
pub fn set_resolution(scripts: &GameScripts, resolution: Resolution) {
    scripts.window_files().borrow_mut().resolution = resolution;
}

/// The story state before a game: the interface's texture descriptions
/// for `set_icon_name` (script API P 3.3).
fn story(data: &GameData) -> Story {
    let descriptions = data.descriptions.clone();
    let mut story = Story::new();
    story.textures = Some(Rc::new(move |id: &[u8]| {
        let d = descriptions.get(&cp1251::decode(id))?;
        Some(Icon {
            texture: cp1251::encode(&d.file).unwrap_or_else(|| d.file.as_bytes().to_vec()),
            rect: [d.rect.x, d.rect.y, d.rect.width, d.rect.height],
        })
    }));
    story
}

/// A script error's report: the original's fatal error, the game's end.
pub fn fatal(e: Error) -> io::Error {
    io::Error::other(e.message)
}

/// The engine's calls into scripts in the work of New Game caption
/// `stage`, made before the caption's own work (3.3):
///
/// - `st_server_starting` (steps 8 and 9.1 to 9.3): the server's game
///   object, the game-type function asked on the server side in the
///   state of the latest startup;
/// - `st_loading_alife_simulator` (9.4): the simulation created, with the
///   rebuild and the start callback;
/// - `st_client_connecting_to` (11.2): the client's game object, the
///   game-type function asked on the client side in the new state;
/// - `st_client_spawning` (11.4): none before the caption's work; the
///   level's client objects come after it ([`client_spawning`]);
/// - `st_client_synchronising` (11.6): the precache phase.
///
/// Which caption each step shows under is our placement: the specs give
/// the stages' order, not the captions' boundaries within them. `options`
/// are the game's server options ([`SERVER_OPTIONS`] for a New Game,
/// `<name>/single/alife/load` for a save's, sav.md 11.2).
pub fn stage(
    scripts: &mut GameScripts,
    stage: Stage,
    data: &GameData,
    options: &str,
) -> Result<(), Error> {
    match stage {
        Stage::ServerStarting => {
            scripts.create_game_object(GAME_TYPE, true)?;
            // The game-type script list is made here (9.3, script-usage.md
            // 5.5), from `script.ltx [single] script`, empty in this
            // edition. TODO(#2000): its entries.
        }
        Stage::LoadingAlifeSimulator => scripts.create_simulation(options, &data.system)?,
        // The New Game's records (offline 8.1) are the simulation's, their
        // server objects made after the caption's work
        // ([`creating_new_game`]).
        Stage::ClientConnectingTo => {
            scripts.create_game_object(GAME_TYPE, false)?;
        }
        Stage::ClientSynchronising => scripts
            .services()
            .borrow_mut()
            .device
            .request_precache(PRECACHE_FRAMES),
        _ => {}
    }
    Ok(())
}

/// A New Game starts (3.2 step 7), or a save's load, with server options
/// `options`: the game type the services report, and the level start's
/// loading phase opened (spec B 4.1, 4.5).
pub fn new_game(services: &Services, options: &str) {
    let mut services = services.borrow_mut();
    services.game_started(options);
    services.open_loading_phase();
}

/// The level ends (the game is left for the menu, or a New Game starts
/// over it): every object the scripts still see is destroyed, its binder
/// getting `net_destroy()` (spec L 5.6; TODO(#1019): gap 2, the simplest
/// reading), the game's story forgotten, then the level's call list
/// emptied, none of it called (spec O 6.5), the simulation's server
/// objects unregistered and released (script API J 5.5), the default trade
/// parameters dropped (script API R 5.2), the game clock gone (script
/// API H), the creatures' sound state forgotten (script API T), the
/// player's screen effects (script API U) and the HUD's game interface
/// object released (script API G4 2; the app unloads the HUD). A script
/// error is fatal.
pub fn level_ended(scripts: &mut GameScripts) -> Result<(), Error> {
    let ids: Vec<u16> = scripts.objects().borrow().iter().map(|o| o.id).collect();
    for id in ids {
        let destroyed = scripts.scripts().destroy_object(id);
        destroyed.map_err(|f| override_fatal(scripts, f))?;
    }
    // Script API Y's world and level go with it: no physics world until
    // the next level's (2.2).
    {
        let physics = scripts.scripts().physics_state()?;
        let mut p = physics.borrow_mut();
        p.world = None;
        p.level = None;
        p.shells.clear();
        p.current_holder = None;
        p.exploding.clear();
        p.take_events();
    }
    scripts.story().borrow_mut().new_game();
    // Script API H: no game clock until the next level's.
    scripts.times().borrow_mut().level_ended();
    // The creatures' sound state goes with them (script API T 6, 7).
    scripts.sounds().borrow_mut().creatures = Default::default();
    // The player's manager and its screen effects go with the player
    // (script API U 2.4).
    scripts.effects_and_weather().borrow_mut().level_ended();
    scripts.scripts().clear_level_calls()?;
    // Script API J 5.5: the simulation's objects unregistered and their
    // server objects released while it still holds them; then script API
    // K's `alife()` is nil until the next level's simulation, script API
    // Q's relations registry, ranking and statistics going with it.
    let released = scripts.scripts().release_server_objects();
    released.map_err(|f| override_fatal(scripts, f))?;
    scripts.simulation().borrow_mut().end();
    // Script API N 6.5: the spawn manager's table emptied and the level
    // gone, with the game's patrol paths.
    scripts.scripts().end_level()?;
    scripts.level().borrow_mut().patrol_paths = None;
    scripts.level().borrow_mut().take_events();
    scripts.scripts().end_hud()?;
    scripts.scripts().destroy_default_trade()
}

/// A save is about to be written (sav.md 7.1, 11.3): the server objects of
/// the objects it writes write their spawn packets (script API J 5.1,
/// [`crate::script::loader::Scripts::write_states`]), so the records hold
/// the scripts' state additions (sav.md 7.5). A script error is fatal; an
/// error of kind [`ErrorKind::Api`] is a state no record layout describes,
/// for which the save is not built.
pub fn writing_save(scripts: &mut GameScripts) -> Result<(), Error> {
    let written = scripts.scripts().write_states();
    written.map_err(|f| override_fatal(scripts, f))
}

/// The New Game's load ended, with its level or not (3.3 step 12): the
/// level start's loading phase closed, the last one, so the console runs
/// `stat_memory` (spec B 4.1, console-diagnostics.md 2.4).
pub fn load_ended(services: &Services) {
    services.borrow_mut().close_loading_phase();
}

/// An object of the level as the scripts' spawning takes it (script API M
/// 3, 4, 5.4, 6.2): its record, its visual loaded with the level (with its
/// owner's names), its shell's physics part and the shell as script API
/// Y's members see it; whether it is a door under the door scheme
/// ([`crate::level_doors`]).
pub struct ClientObject<'a> {
    pub id: u16,
    pub record: ObjectRecord,
    pub model: Option<(&'a LoadedModel, &'a Names)>,
    pub physics: Option<Physics>,
    pub shell: Option<Rc<PhysicsShell>>,
    pub door: bool,
    /// The smart terrain whose stalkers' binders run ([`bound_terrain`],
    /// TODO(#1077)).
    pub bound_terrain: Option<u16>,
}

/// What the level's spawning gives the scripts (3.3 step 11.4): the
/// objects online at the start, byte 11 of each level vertex (M 4), the
/// game time and its factor, the level's physics world, collision and
/// patrol paths (script API Y) and the game's information portions
/// (script API P).
pub struct ClientSpawning<'a> {
    pub objects: Vec<ClientObject<'a>>,
    pub vertex_lights: Vec<u8>,
    /// The level vertices' positions, links and cover values (script API
    /// N 3).
    pub vertices: Option<LevelVertices>,
    /// The level's directory name (script API N 2.2).
    pub level_name: Option<String>,
    pub game_time: u64,
    pub time_factor: f32,
    pub physics: Rc<RefCell<LevelPhysics>>,
    pub collision: Arc<CollisionWorld>,
    pub paths: PatrolPaths,
    pub info_portions: Option<SharedInfoPortions>,
    /// The player's news (game-news.md), shared with the story.
    pub news: SharedNews,
    /// The characters' skeleton forms the level keeps for the scripts'
    /// level queries.
    pub object_forms: crate::crosshair::SharedForms,
}

/// `st_creating_new_game` (3.3 step 9.4), after the caption's own work,
/// which made the New Game's simulation (offline-simulation.md 8.1): the
/// simulation shared with the scripts' `alife()` from here on (script API
/// K), and every object's server object created through the object
/// factory with script API J's calls: each reads its packet, is
/// registered and spawned, then each gets `on_register` (spec C 6.1,
/// script API J 2.2, 5.1, 5.3, 5.4; our placement: the original makes each
/// as it creates the object from its record, the simulation here creates
/// them all first). A load's (`creation`) are its saved records'
/// (offline-simulation.md 8.2). A script error is fatal.
pub fn creating_new_game(
    scripts: &mut GameScripts,
    loading: &mut Loading,
    data: &GameData,
    creation: Creation,
) -> Result<(), Error> {
    loading.share_simulation(Rc::clone(scripts.simulation()));
    // Script API K 7.1, 7.2: `create`'s server objects, a section's with
    // its custom data from the game's files and draws from the engine's
    // shared generator, a spawn record's from this game's spawn file.
    scripts.simulation().borrow_mut().server_objects = Some(Box::new(GameServerObjects {
        trees: Rc::clone(scripts.trees()),
        aliases: data.aliases.clone(),
        random: loading.random(),
        spawn_path: loading.spawn_path().to_owned(),
    }));
    // character-identity.md 4.1: the choices the server objects' calls
    // make (a stalker's registration), with the engine's shared generator.
    scripts.simulation().borrow_mut().identities = Some(Box::new(GameIdentities {
        trees: Rc::clone(scripts.trees()),
        aliases: data.aliases.clone(),
        files: data.characters.clone(),
        strings: Arc::clone(&data.strings),
        random: loading.random(),
        communities: None,
        read: ReadEntries::default(),
    }));
    // character-paths.md 6.5: the patrol point choice draws from the
    // engine's shared generator.
    scripts.objects().borrow_mut().random = Some(loading.random());
    // Script API N: the game's patrol paths, the simulation's from the
    // spawn file, which the registration calls read (`patrol`; our
    // placement, as at the level's spawning).
    let paths = {
        let mut shared = scripts.simulation().borrow_mut();
        let sim = shared.simulation.as_mut();
        // Script API J 5.7: the scheduled updates are the server objects'
        // `update()` from now on ([`simulation_scheduled_updates`]).
        sim.map(|s| {
            s.schedule_by_scripts();
            Rc::new(s.paths.clone())
        })
    };
    scripts.level().borrow_mut().patrol_paths = paths;
    // offline-simulation.md 8.3: the post-registration step's brain
    // updates read the simulation clock (script API H 3.1), set before any
    // object is made, and the level object exists, its data not loaded
    // yet (TODO(#1705): what the level functions give then; its data are
    // `st_client_spawning`'s, [`client_spawning`]).
    if let Some(time) = loading.game_time() {
        scripts.objects().borrow_mut().game_time = time;
        scripts.times().borrow_mut().simulation_clock = Some(time);
    }
    scripts.scripts().start_level(Level {
        name: None,
        bounding_volume: ([0.0; 3], [0.0; 3]),
        vertices: None,
    })?;
    let created = (scripts.scripts()).create_simulation_objects(&data.system, creation);
    created.map_err(|f| override_fatal(scripts, f))?;
    // smart-terrains.md 9, 10.3: the stalkers that joined and began a job
    // during the post-registration step switch by its job-online value at
    // the first switch pass (`st_loading_ai_objects`).
    scripted_switching(scripts)
}

/// The engine's character identities as the scripts' simulation reaches
/// them (character-identity.md, [`IdentitySource`]): the descriptions
/// (CH-1) read from the game's trees, each entry once for the game's length
/// (as the original reads each once per run), the string table, the
/// communities (1.3) and the engine's shared generator.
struct GameIdentities {
    trees: Rc<dyn Trees>,
    aliases: PathAliases,
    files: CharacterFiles,
    strings: Arc<crate::core::text::StringTable>,
    random: crate::core::particles::random::Shared,
    communities: Option<Vec<(String, i32)>>,
    read: ReadEntries,
}

impl IdentitySource for GameIdentities {
    fn with(
        &mut self,
        system: &Config,
        f: &mut dyn FnMut(&mut Identities) -> io::Result<()>,
    ) -> io::Result<()> {
        let trees = Rc::clone(&self.trees);
        let mut result = Err(io::Error::other("the game's files are unavailable"));
        trees.with_trees(&mut |tree, _| {
            result = (|| {
                if self.communities.is_none() {
                    self.communities = Some(communities_in(tree, &self.aliases, system)?);
                }
                let data = CharacterData {
                    aliases: &self.aliases,
                    system,
                    strings: &self.strings,
                    files: &self.files,
                };
                let mut descriptions =
                    Characters::resume(tree, data, std::mem::take(&mut self.read));
                let mut identities = Identities {
                    descriptions: &mut descriptions,
                    system,
                    strings: &self.strings,
                    communities: self.communities.as_deref().unwrap_or_default(),
                    random: &self.random,
                };
                let chosen = f(&mut identities);
                self.read = descriptions.into_read();
                chosen
            })();
        })?;
        result
    }
}

/// The scripted classes' switch predicates for the simulation's next
/// switch pass (offline-simulation.md 6.5.4, smart-terrains.md 9;
/// `Scripts::scripted_switching`): our placement, after the scripts' part
/// of a frame, as the level's update runs the pass before it. A script
/// error is fatal.
fn scripted_switching(scripts: &mut GameScripts) -> Result<(), Error> {
    let asked = scripts.scripts().scripted_switching();
    asked.map_err(|f| override_fatal(scripts, f))
}

/// `st_client_spawning` (3.3 step 11.4), after the caption's own work
/// (our placement: the objects' visuals and shells are made by it): the
/// level vertices' light bytes, the game's information portions and the
/// player's news shared with the story (script API P, game-news.md), and
/// the objects online at the start, each created through the factory and
/// spawned (spec C 6, spec M 3, spec L 5.1); the server time the engine
/// clock `now` (ms).
pub fn client_spawning(
    scripts: &mut GameScripts,
    loading: &mut Loading,
    tree: &dyn Vfs,
    data: &GameData,
    now: u64,
) -> Result<(), Error> {
    let mut characters = Characters::new(tree, data);
    // Script API K: `alife()` is the level's simulation (shared since
    // `st_creating_new_game`), its binders' calls among the first here.
    loading.share_simulation(Rc::clone(scripts.simulation()));
    let spawning = loading.client_objects().map_err(io_fatal)?;
    let paths = Rc::new(spawning.paths);
    {
        let mut o = scripts.objects().borrow_mut();
        o.level_vertex_lights = spawning.vertex_lights;
        o.server_time = now as u32;
        o.game_time = spawning.game_time;
    }
    // Script API H's clocks, before the objects spawn.
    (scripts.times().borrow_mut()).level_frame(spawning.game_time, spawning.time_factor);
    {
        // Script API Y's engine side: the level's physics world and its
        // queries, before the objects spawn. The player is in no vehicle
        // (TODO(#1057): the vehicles' driving), so it keeps no holder.
        let physics = scripts.scripts().physics_state()?;
        let mut p = physics.borrow_mut();
        p.world = Some(Box::new(ScriptWorld(spawning.physics)));
        p.level = Some(Box::new(ScriptLevel {
            collision: Arc::clone(&spawning.collision),
            paths: Rc::clone(&paths),
            forms: Rc::clone(&spawning.object_forms),
        }));
        p.current_holder = None;
    }
    // Script API N: the level created, with its name, its `level.cform`
    // header's box and its level vertices, and the game's patrol paths
    // (our placement: the specs have them from the level's creation and
    // the simulation's spawn data, before any object's binder reads them).
    scripts.level().borrow_mut().patrol_paths = Some(paths);
    // Script API U 7.4: the current name is the start weather's, the
    // cycle the level's weathers start in; `effects_frame` keeps it.
    if let Some(name) = &spawning.level_name {
        let weather = crate::level::start_weather(tree, data, name).map_err(io_fatal)?;
        scripts.effects_and_weather().borrow_mut().environment.name = Some(weather.into_bytes());
    }
    let name = spawning.level_name.map(|n| n.into_bytes());
    let bounding_volume = (spawning.collision.bbox_min, spawning.collision.bbox_max);
    scripts.scripts().load_level(Level {
        name,
        bounding_volume,
        vertices: spawning.vertices,
    })?;
    scripts.story().borrow_mut().info_portions = spawning.info_portions;
    scripts.story().borrow_mut().news = spawning.news;
    let mut factors = Vec::new();
    for object in spawning.objects {
        factors.extend(hit_probability_factor(
            &mut characters,
            &object.record,
            object.id,
        )?);
        spawn_client_object(scripts, &data.system, &mut characters, object)?;
    }
    for (id, factor) in factors {
        loading.set_hit_probability_factor(id, factor);
    }
    Ok(())
}

/// A stalker's `hit_probability_factor` as it comes online, for the
/// bullets' pre-test (bullet-flight.md 4.4 step 1); `None` for another
/// object. A specific character no list registers is fatal (CH-1 3.2).
fn hit_probability_factor(
    characters: &mut Characters,
    record: &ObjectRecord,
    id: u16,
) -> Result<Option<(u16, f32)>, Error> {
    if record.kind() != Kind::Stalker {
        return Ok(None);
    }
    let factor = characters
        .hit_probability_factor(record)
        .map_err(io_fatal)?;
    Ok(Some((id, factor)))
}

/// The scripts' part of a level frame, after the level's update: the
/// server and game times and the game clock (script API H); the player's placement, its feet and its body's
/// heading (our reading of M 4); the player's inventory and money between
/// the scripts and the character state ([`sync_player`]); the offline
/// simulation's scheduled updates ([`simulation_scheduled_updates`]);
/// unless the game is `paused`, the objects' scheduled updates
/// ([`scheduled_updates`]), then the object list's walk: the client updates
/// of the objects that asked for one, each its place update and, for a
/// stalker, its walking and turning (object-visibility.md 2.3;
/// character-bodies.md 3.2; stalker-movement.md 6.1, 6.4), the camera
/// the listener's position; the objects that
/// went offline or were removed released and destroyed (L 5.5), the
/// removed ones' server objects released (script API J), those
/// that came online spawned (M 2.1); the player's use action on the object
/// it targeted (M 6.3), which raises its `use_object` (spec O 4, id 15),
/// and its talk offer ([`offer_used_talk`]);
/// the events the level's systems raised on its objects (spec O 4: the
/// player's death, the items used up on it, taken and dropped), then the
/// objects of the items that left the player destroyed; the
/// level's call list updated, after the physics steps and the objects'
/// updates (O 6.1: the door scheme's fast call); the story's frame
/// ([`story_frame`]); then what the members asked of the engine
/// ([`apply_events`]; `level.set_time_factor`'s factors set on the game
/// clock, H 4.2; the online stalkers and monsters drawn where their engine
/// objects are, [`place_characters`]; unless `paused`, the binoculars'
/// frame sets' updates, [`binocular_frames_frame`]; the inventories' update and events,
/// [`inventory_frame`]; the player's inventory and money between the
/// scripts and the character state again, [`sync_player`]);
/// last, the effects and weather's part ([`effects_frame`]). No system of
/// the app perceives sounds yet, so none
/// is queued (O 4, id 17).
pub fn level_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
    now: u64,
    paused: bool,
) -> Result<(), Error> {
    {
        let mut o = scripts.objects().borrow_mut();
        o.server_time = now as u32;
        o.game_time = level.clock().time();
        o.camera = level.camera().view.eye;
        // The stalkers' weapons draw from the level's C runtime `rand`.
        o.crt = Some(level.crt());
        if let Some(player) = o.get_mut(ACTOR_ID) {
            let p = level.player();
            player.placement = model::transform(p.state().position, [0.0, -p.heading(), 0.0]);
        }
    }
    let clock = level.clock();
    (scripts.times().borrow_mut()).level_frame(clock.time(), clock.time_factor());
    // Script API K's brains move offline characters by the game-time
    // chunk's factor.
    scripts.simulation().borrow_mut().normal_time_factor = clock.game_time().normal_time_factor;
    let gone = sync_player(scripts, level, tree, data)?;
    // The characters' forms the stalkers' line-of-fire tests meet this
    // frame (stalker-weapons.md 4.3).
    level.update_object_forms();
    simulation_scheduled_updates(scripts)?;
    // Object-visibility.md 2.3: the scheduled updates come before the
    // object list's walk.
    if !paused {
        scheduled_updates(scripts, now as u32)?;
    }
    // sound-notifications.md 3.3: the player's PDAs' scheduled updates in
    // the same pass, the player's inventory as the scripts were given it.
    pdas_frame(scripts, level, &data.system, now as u32, paused)?;
    // The next switch pass takes the scripted classes' predicates, the
    // job-online values the smart terrains set meanwhile among them
    // (smart-terrains.md 9; [`scripted_switching`]).
    scripted_switching(scripts)?;
    let mut bodies = level.stalker_bodies(&data.system);
    let walked = (scripts.scripts()).client_updates_with(now as u32, paused, &mut bodies);
    walked.map_err(|message| Error {
        kind: ErrorKind::Fatal,
        message,
    })?;
    let changes = level.take_script_changes();
    // The scripts' objects among them (one left out of the scripts' spawning
    // has none).
    let queue: Vec<u16> = {
        let o = scripts.objects().borrow();
        let queued = changes.offline.iter().chain(&changes.removed);
        queued.copied().filter(|&id| o.get(id).is_some()).collect()
    };
    if !queue.is_empty() {
        // Script API N 6.5: the creatures among them (not the player)
        // drop the spawn manager's entries they requested.
        let creatures: Vec<u16> = {
            let o = scripts.objects().borrow();
            let creature = |id: &&u16| {
                o.get(**id)
                    .is_some_and(|o| o.kinds.has(Kinds::LIVING) && !o.kinds.has(Kinds::PLAYER))
            };
            queue.iter().filter(creature).copied().collect()
        };
        let released = scripts.scripts().release_destroyed(&queue);
        released.map_err(|f| override_fatal(scripts, f))?;
        for id in creatures {
            scripts.scripts().spawn_requester_gone(id)?;
        }
        let physics = scripts.scripts().physics_state()?;
        for id in &queue {
            physics.borrow_mut().shells.remove(id);
        }
    }
    // Script API L 6: a physics object's shell is deleted after its
    // binder's `net_destroy`.
    level.delete_destroyed_shells();
    // Script API J: then the server objects of the objects that left the
    // simulation, and of those script API K's `release` took from it.
    scripts
        .scripts()
        .release_simulation_objects(&changes.removed)?;
    for &id in &changes.online {
        if let Some(object) = level.client_object(id) {
            let mut characters = Characters::new(tree, data);
            let factor = hit_probability_factor(&mut characters, &object.record, id)?;
            spawn_client_object(scripts, &data.system, &mut characters, object)?;
            if let Some((id, factor)) = factor {
                level.set_hit_probability_factor(id, factor);
            }
        }
    }
    if let Some(target) = level.take_used()
        && scripts.objects().borrow().get(target).is_some()
    {
        // The engine's own handling that follows a usable object's (taking
        // hold of it, 6.3) is not made here; the door's use is the level's.
        let used = scripts.scripts().player_use(target, ACTOR_ID);
        used.map_err(|f| override_fatal(scripts, f))?;
        if offer_used_talk(&mut scripts.objects().borrow_mut(), target) {
            let shown = DialogEvent::TalkWindowShown { partner: target };
            level.queue_dialog_events([shown]);
        }
    }
    for (receiver, event) in level.take_object_events() {
        scripts.scripts().raise(receiver, &event)?;
    }
    if !gone.is_empty() {
        let destroyed = scripts.scripts().release_destroyed(&gone);
        destroyed.map_err(|f| override_fatal(scripts, f))?;
    }
    scripts.scripts().update_level_calls()?;
    story_frame(scripts, level)?;
    apply_events(scripts, level);
    crate::creature_hits::creature_hits_frame(scripts, level)?;
    apply_physics_events(scripts, level)?;
    apply_simulation_events(scripts, level, tree, data)?;
    place_characters(scripts, level);
    network_step(scripts, level, now as u32)?;
    if !paused {
        binocular_frames_frame(scripts, level);
    }
    inventory_frame(scripts, level, &data.system)?;
    if !paused {
        stalker_weapons_frame(scripts, level, tree, data)?;
    }
    let gone = sync_player(scripts, level, tree, data)?;
    if !gone.is_empty() {
        let destroyed = scripts.scripts().release_destroyed(&gone);
        destroyed.map_err(|f| override_fatal(scripts, f))?;
    }
    for factor in scripts.times().borrow_mut().take_time_factors() {
        level.set_time_factor(factor);
    }
    apply_level_events(scripts);
    effects_frame(scripts, level)
}

/// The client updates of the stalkers' weapons, after the inventories'
/// frame (weapon-states.md 3.2; our order): their keys and motions loaded
/// by the level as the player's are, the bullets they make flying from
/// this frame (bullet-flight.md 1.2).
fn stalker_weapons_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
) -> Result<(), Error> {
    struct Loading<'a> {
        level: &'a mut LevelScreen,
        tree: &'a dyn Vfs,
        data: &'a GameData,
    }
    impl crate::script::game_object::item_handler::WeaponLoading for Loading<'_> {
        fn load(&mut self, item: &mut InventoryItem) -> Result<(), String> {
            let loaded = self.level.load_weapon(item, self.tree, self.data, false);
            loaded.map_err(|e| e.to_string())
        }
    }
    let mut loading = Loading {
        level: &mut *level,
        tree,
        data,
    };
    let bullets = scripts.scripts().stalker_weapons_update(&mut loading)?;
    level.fire_bullets(bullets);
    Ok(())
}

/// The level's network step (weapon-state.md 3.3; believed once per
/// frame, here after the objects' updates and placing, our placement):
/// when its bandwidth test passes at engine time `now` (ms), every online
/// creature but the player, unless being destroyed, hands the simulation
/// its update (sav.md 7.3, 7.4.1: its engine object's position, its health
/// and a stalker's start dialog,
/// [`crate::core::simulation::network::creature_update`]), which the
/// simulation reads into its record (`Simulation::read_update`). Every
/// online object is exported in single play (3.3 step 3, believed), so
/// the spawn data's local bit is not tested. The player's record is
/// collected by a save ([`LevelScreen::save`]). An update the record
/// can't read is fatal.
pub fn network_step(scripts: &GameScripts, level: &mut LevelScreen, now: u32) -> Result<(), Error> {
    use crate::core::simulation::network::{OnlineCreature, creature_update};
    if !level.network_step_due(now) {
        return Ok(());
    }
    let objects = scripts.objects().borrow();
    let mut shared = scripts.simulation().borrow_mut();
    let Some(sim) = shared.simulation.as_mut() else {
        return Ok(());
    };
    let fatal = |e: io::Error| Error {
        kind: ErrorKind::Fatal,
        message: e.to_string(),
    };
    for o in objects.iter().filter(|o| !o.destroying) {
        let (Some(entity), Some(record)) = (&o.entity, sim.object(o.id).filter(|s| s.online))
        else {
            continue;
        };
        let p = o.placement[3];
        let online = OnlineCreature {
            position: [p[0], p[1], p[2]],
            health: entity.health,
            start_dialog: (o.owner.as_ref()).map(|w| w.talk.start_dialog.clone()),
        };
        if let Some(data) = creature_update(&record.record, &online).map_err(fatal)? {
            sim.read_update(o.id, &data).map_err(fatal)?;
        }
    }
    Ok(())
}

/// The online stalkers' and monsters' instances drawn where their engine
/// objects are (script API M 4: their position and direction), before the
/// items shown on them are placed ([`LevelScreen::place_characters`]).
fn place_characters(scripts: &GameScripts, level: &mut LevelScreen) {
    let objects = scripts.objects().borrow();
    let characters = (objects.iter())
        .filter(|o| o.parent.is_none() && !o.destroying)
        .filter(|o| o.kinds.has(Kinds::STALKER) || o.kinds.has(Kinds::MONSTER))
        .map(|o| (o.id, o.placement));
    level.place_characters(characters);
}

/// The level's objects as the scripts hold them, for the player's PDAs
/// (sound-notifications.md 3.3, 3.4); the player's character's health is
/// the level's.
struct ContactView<'a> {
    objects: &'a GameObjects,
    inventories: &'a Inventories,
    /// The player's character and its health.
    player: Option<(u16, f32)>,
}

impl crate::core::pda::ContactWorld for ContactView<'_> {
    /// The level's controlled object: the player's character (believed,
    /// 3.3).
    fn controlled(&self) -> Option<u16> {
        self.player.map(|(id, _)| id)
    }

    fn position(&self, id: u16) -> Option<[f32; 3]> {
        let o = self.objects.get(id)?;
        Some(model::transform_point(&o.placement, [0.0; 3]))
    }

    fn health(&self, id: u16) -> Option<f32> {
        if let Some((player, health)) = self.player
            && player == id
        {
            return Some(health);
        }
        let o = self
            .objects
            .get(id)
            .filter(|o| o.kinds.has(Kinds::LIVING))?;
        Some(o.entity.as_ref().map_or(0.0, |e| e.health))
    }

    fn found(&self, q: [f32; 3], rho: f32) -> Vec<u16> {
        self.objects.found_in_range(q, rho)
    }

    fn passes(&self, id: u16, pda: u16) -> bool {
        let Some(o) = self.objects.get(id) else {
            return false;
        };
        let slot = (self.inventories.owner(id))
            .and_then(|owner| owner.inventory.slots[crate::pda_window::contacts::PDA_SLOT]);
        contact_test(o.kinds, slot, pda)
    }
}

/// The contact test (sound-notifications.md 3.4) of an object of `kinds`
/// with the slot-7 item `slot_seven`, for the PDA `pda`: a kind that can
/// own an inventory (1), whose slot-7 item is not `pda` (2), a living
/// object (3), and not a monster (4: the kind test excludes the first
/// level's monsters, boars, dogs, fleshes and pseudodogs; that it excludes
/// every monster kind is believed).
fn contact_test(kinds: Kinds, slot_seven: Option<u16>, pda: u16) -> bool {
    kinds.has(Kinds::INVENTORY_OWNER)
        && slot_seven != Some(pda)
        && kinds.has(Kinds::LIVING)
        && !kinds.has(Kinds::MONSTER)
}

/// The player's PDAs' part of a level frame (sound-notifications.md 3):
/// they follow the player character's inventory, an object of the
/// scripts' being in the level, then run their scheduled updates unless
/// `paused`. A PDA's missing contact radius is fatal.
fn pdas_frame(
    scripts: &GameScripts,
    level: &mut LevelScreen,
    system: &Config,
    clock: u32,
    paused: bool,
) -> Result<(), Error> {
    let objects = scripts.objects().borrow();
    let inventories = objects.inventories();
    let inventories = inventories.borrow();
    let player = (level.character()).map(|c| (c.owner.id, c.conditions.health));
    let view = ContactView {
        objects: &objects,
        inventories: &inventories,
        player,
    };
    let in_level = |id: u16| objects.get(id).is_some();
    (level.pdas_frame(system, &view, in_level, clock, paused)).map_err(io_fatal)
}

/// The original owner of the slot-7 item of each of `entries` (a PDA's
/// living-contact list), `None` for an entry without one
/// (pda-contacts.md 4.2 step 3; sound-notifications.md 3.2): the player's
/// character's from the level, the others' from the scripts'
/// inventories. Only PDAs are believed to go to slot 7; another item has
/// no original owner and gives `None`.
pub fn slot_seven_owners(
    scripts: &GameScripts,
    level: &LevelScreen,
    entries: &[u16],
) -> Vec<Option<u16>> {
    let slot = crate::pda_window::contacts::PDA_SLOT;
    let objects = scripts.objects().borrow();
    let inventories = objects.inventories();
    let inventories = inventories.borrow();
    let owner_of = |item: Option<&InventoryItem>| match item.map(|i| &i.state) {
        Some(ItemState::Pda {
            original_owner_id, ..
        }) => Some(*original_owner_id),
        _ => None,
    };
    (entries.iter())
        .map(|&id| match level.character().filter(|c| c.owner.id == id) {
            Some(c) => owner_of(c.inventory.slots[slot].and_then(|i| c.inventory.item(i))),
            None => {
                let inventory = &inventories.owner(id)?.inventory;
                owner_of(inventory.slots[slot].and_then(|i| inventory.item(i)))
            }
        })
        .collect()
}

/// The player's sight watcher and the creatures, as the scripts' objects
/// hold them, for the binoculars' frame sets (hud-binocular-frames.md 4).
struct FrameView<'a> {
    scripts: &'a mut GameScripts,
}

impl crate::level::FrameTargets for FrameView<'_> {
    /// 4.2 step 2: the watcher's seen records in order, those it sees now
    /// of a living kind and alive (health above 0).
    fn seen(&mut self) -> Vec<u16> {
        let o = self.scripts.objects().borrow();
        let Some(watcher) = o.senses.watchers.get(&ACTOR_ID) else {
            return Vec::new();
        };
        let living = |id: u16| {
            o.get(id).is_some_and(|x| {
                x.kinds.has(Kinds::LIVING) && x.entity.as_ref().is_some_and(|e| e.health > 0.0)
            })
        };
        (watcher.seen.seen.iter())
            .filter_map(|r| r.record.object)
            .filter(|&id| o.senses.watcher_sees(ACTOR_ID, id) && living(id))
            .collect()
    }

    /// 4.3 step 2: its transform and model box.
    fn body(&mut self, id: u16) -> Option<crate::core::weapons::binocular_frames::Body> {
        let o = self.scripts.objects().borrow();
        let x = o.get(id)?;
        let (min, max) = x.model_box?;
        Some(crate::core::weapons::binocular_frames::Body {
            transform: x.placement,
            min,
            max,
        })
    }

    /// 4.4: a character's (a living kind that is not a monster) relation
    /// to the player by its attitude towards the player.
    fn relation(
        &mut self,
        id: u16,
    ) -> Result<Option<crate::core::weapons::binocular_frames::Relation>, String> {
        use crate::core::weapons::binocular_frames::Relation;
        use crate::script::relations::{ENEMY, FRIEND};
        let character = (self.scripts.objects().borrow().get(id))
            .is_some_and(|x| x.kinds.has(Kinds::LIVING) && !x.kinds.has(Kinds::MONSTER));
        if !character {
            return Ok(None);
        }
        let r = (self.scripts.scripts().attitude_relation(id, ACTOR_ID)).map_err(|e| e.message)?;
        Ok(Some(match r {
            FRIEND => Relation::Friend,
            ENEMY => Relation::Enemy,
            _ => Relation::Neutral,
        }))
    }
}

/// The binoculars' frame sets' updates (hud-binocular-frames.md 4.1),
/// after the creatures are placed: in the client updates, which the pause
/// stops (our order within the frame: unestablished, 7).
fn binocular_frames_frame(scripts: &mut GameScripts, level: &mut LevelScreen) {
    level.binocular_frames_frame(&mut FrameView { scripts });
}

/// Script API U's part of a level frame: the environment's values as the
/// level blended them this frame (7.5, 7.6), `$level$` at the level's
/// folder (4.1, 6.1), then the player's manager's camera update of its
/// screen effects (2.4), whose set the level hands over to the renderer
/// (frame-presentation.md 2.2 step 5). A failing override is fatal.
fn effects_frame(scripts: &mut GameScripts, level: &mut LevelScreen) -> Result<(), Error> {
    {
        let mut state = scripts.effects_and_weather().borrow_mut();
        // U 7.1, 7.2: the switches the scripts asked for, in order, before
        // the level's next frame; the current name and whether an effect
        // plays as the weathers now stand (an effect ends in a frame, 7.3).
        let weathers = level.weathers_mut();
        for change in state.take_weather_changes() {
            match change {
                WeatherChange::Weather { name, now } => {
                    weathers.set_weather(&name, now);
                }
                WeatherChange::Effect(name) => {
                    // The scripts checked the name and that none plays.
                    let _ = weathers.set_weather_fx(&name);
                }
            }
        }
        state.environment.name = cp1251::encode(weathers.name());
        state.environment.effect_playing = weathers.playing();
        let (rain, far_plane, fog_density) = level.script_environment();
        state.environment.rain_density = rain;
        state.environment.far_plane = far_plane;
        state.environment.fog_density = fog_density;
        let dir = &level.world().dir;
        if state.level_dir.as_ref() != Some(dir) {
            state.level_dir = Some(dir.clone());
        }
    }
    let processed = scripts.scripts().process_screen_effects();
    processed.map_err(|f| override_fatal(scripts, f))?;
    let set = scripts.effects_and_weather().borrow().screen_effect_set();
    level.set_screen_effects(effect_values(&set));
    Ok(())
}

/// Script API U's set as the renderer takes it.
fn effect_values(set: &EffectorParams) -> EffectValues {
    let c = |c: &Color| [c.r, c.g, c.b];
    EffectValues {
        blur: set.blur,
        gray: set.gray,
        dual: [set.dual.h, set.dual.v],
        noise_intensity: set.noise.intensity,
        noise_grain: set.noise.grain,
        noise_fps: set.noise.fps,
        color_base: c(&set.color_base),
        color_gray: c(&set.color_gray),
        color_add: c(&set.color_add),
    }
}

/// What script API K's members asked of the engine: `release` of an
/// online object destroys it, which then leaves the simulation (7.3,
/// believed; at once, our choice: its client object goes with the next
/// frame's changes); an object `create` made in an online parent, already
/// registered online in it, comes online there (7.1, believed: at once, as
/// the server does for a spawn message): an item made in the player's
/// character is taken into its character state (player-state.md 3.3, as
/// the bolt it requests, 3.2; active-slot.md 8), which [`sync_player`]
/// then gives the scripts; any other object spawns in the scripts with its
/// parent as carrier ([`spawn_client_object`]), so a stalker or the trader
/// takes it into its inventory (character-items.md 5 step 2, placed by
/// player-state.md 3.3). TODO(#1909): whether such a take can be refused
/// (character-items.md 4) and runs the single-item rule (5 step 3).
fn apply_simulation_events(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
) -> Result<(), Error> {
    let events = scripts.simulation().borrow_mut().take_events();
    for event in events {
        match event {
            SimulationEvent::Destroy { id, .. } => level.release_object(id),
            SimulationEvent::SpawnedOnline { id, parent } => {
                spawned_online(scripts, level, tree, data, id, parent)?;
            }
        }
    }
    Ok(())
}

/// Object `id`, made by `create` in online parent `parent`, comes online
/// in it ([`apply_simulation_events`]). A section missing an item's keys
/// is fatal.
fn spawned_online(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
    id: u16,
    parent: u16,
) -> Result<(), Error> {
    let player = level.character().map(|c| c.owner.id);
    if player == Some(parent) {
        let record = (level.simulation()).and_then(|s| Some(s.object(id)?.record.clone()));
        if let Some(record) = record {
            let character = level.character_mut().expect("the player's character");
            let taken = player_takes_created(character, &record, &data.system);
            if taken.map_err(io_fatal)?.is_some() {
                return Ok(());
            }
        }
    }
    if let Some(object) = level.client_object(id) {
        let mut characters = Characters::new(tree, data);
        spawn_client_object(scripts, &data.system, &mut characters, object)?;
    }
    Ok(())
}

/// The player's character takes the item of `record`, made by `create`
/// with the online player as parent (player-state.md 3.3, active-slot.md
/// 8; [`CharacterState::take`]), with the condition and state its record
/// holds: the place it went to, or none for a record of no item. A
/// section missing an item's keys is an error.
fn player_takes_created(
    character: &mut CharacterState,
    record: &ObjectRecord,
    system: &Config,
) -> io::Result<Option<Place>> {
    if record.object.item().is_none() {
        return Ok(None);
    }
    let item = InventoryItem::of_record(record, system)?;
    Ok(Some(character.take(item)))
}

/// The player's inventory and money as script API S sees them are its
/// character state's (player-state.md 3; S 6: the money its simulation
/// record's Trader-like block holds), both ways. At each call, what the
/// scripts changed of the inventory since the last reaches the character
/// state ([`merged`] with what they were given then); then they are given
/// the character's inventory as it stands, each of its items with no
/// object in the scripts yet spawned there first, as an item the player
/// carries ([`spawn_client_object`], from the record a save writes of it;
/// an item kind with none, `InventoryItem::record`, gets no object). The
/// money they set reaches the record by event 32 ([`inventory_frame`]); they
/// are given the record's when it changed otherwise. Returns the items gone
/// from the inventory since the scripts last had it, whose objects the
/// caller destroys; nothing without the player's character or its object
/// in the scripts.
fn sync_player(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
) -> Result<Vec<u16>, Error> {
    let Some(owner) = level.character().map(|c| c.owner) else {
        return Ok(Vec::new());
    };
    if scripts.objects().borrow().get(owner.id).is_none() {
        return Ok(Vec::new());
    }
    let given = level.script_player.take();
    if let Some((given, _)) = &given {
        let inventories = scripts.objects().borrow().inventories();
        let inventories = inventories.borrow();
        let character = level.character_mut().expect("the player's character");
        let scripted = inventories.owner(owner.id).map(|o| &o.inventory);
        if let Some(m) = scripted.and_then(|s| merged(given, s, &character.inventory)) {
            character.inventory = m;
        }
    }
    let inventory = level
        .character()
        .expect("the player's character")
        .inventory
        .clone();
    let missing: Vec<ObjectRecord> = {
        let objects = scripts.objects().borrow();
        (inventory.items.iter())
            .filter(|i| objects.get(i.id).is_none())
            .filter_map(|i| i.record(&owner).ok())
            .collect()
    };
    if !missing.is_empty() {
        let mut characters = Characters::new(tree, data);
        for record in missing {
            let object = ClientObject {
                id: record.header.id,
                record,
                model: None,
                physics: None,
                shell: None,
                door: false,
                bound_terrain: None,
            };
            spawn_client_object(scripts, &data.system, &mut characters, object)?;
        }
    }
    let gone = scripts
        .scripts()
        .set_owner_inventory(owner.id, &inventory)?;
    let money = level.player_trader().map_or(0, |t| t.money);
    if given.is_none_or(|(_, m)| m != money) {
        scripts.scripts().set_owner_money(owner.id, money)?;
    }
    level.script_player = Some((inventory, money));
    Ok(gone)
}

/// The player's inventory once the scripts' changes since `given` (what
/// they were given) reach it as the character holds it `now`: `None` when
/// the scripts left it as given; otherwise theirs, `scripted`, but without
/// the items the level removed meanwhile, with each item the scripts left
/// as given as the character holds it now, in the scripts' place (a hit
/// wore the worn outfit), the active slot and the rest of the slot state
/// (docs/behavior/active-slot.md 2) likewise, and the items the
/// level added meanwhile taken by player-state.md 3.3's rules (our
/// choice).
fn merged(given: &Inventory, scripted: &Inventory, now: &Inventory) -> Option<Inventory> {
    if scripted == given {
        return None;
    }
    let mut m = scripted.clone();
    for i in &given.items {
        if now.item(i.id).is_none() {
            m.remove(i.id);
        }
    }
    for item in &mut m.items {
        if given.item(item.id) == Some(&*item)
            && let Some(n) = now.item(item.id)
        {
            let place = item.place;
            *item = n.clone();
            item.place = place;
        }
    }
    if scripted.active_slot == given.active_slot && scripted.slot_state == given.slot_state {
        m.active_slot = now.active_slot;
        m.slot_state = now.slot_state.clone();
    }
    for i in &now.items {
        if given.item(i.id).is_none() && m.item(i.id).is_none() {
            m.take(i.clone());
        }
    }
    Some(m)
}

/// Script API S's engine side in a level frame: the inventories' update
/// (4.1, 5.4: each pending slot active, the marked items dropped, believed
/// each frame), then the take and drop events served as the single-player
/// server (5.1, `use` 9.2) and the rest acted on, in order: a drop served
/// drops the item into the level's world and a take served takes it from
/// there (their records' parents with them, [`LevelScreen::item_left`],
/// [`LevelScreen::item_taken`]; `system` gives the owners' weapon bones),
/// event 29 puts an item lying there at its position
/// ([`LevelScreen::put_item_at`]), event 8
/// destroys the object (released at once, as K's `release`; one the
/// simulation doesn't hold, an item of the player's, destroyed in the
/// scripts at once), event 32 stores an owner's money in its record's
/// Trader-like block (6: a stalker's, the trader's or the player's), the
/// player's eating acts on its character state's conditions (5.5 step 2,
/// player-state.md 5 items 1–7; the scripts keep the portions, item 8),
/// and the player's `use_object` callback is raised (5.5 step 3, spec O 4,
/// id 15);
/// then the attachments asked for and the inventories as they stand reach
/// the items shown on their holders (character-items.md 8.4). A script
/// error is fatal.
fn inventory_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    system: &Config,
) -> Result<(), Error> {
    let player = level.character().map(|c| c.owner.id);
    scripts.scripts().update_inventories(player)?;
    let mut enabled = Vec::new();
    let mut destroyed = Vec::new();
    for event in scripts.scripts().serve_inventory_events()? {
        match event {
            InventoryEvent::Destroy { object } => {
                let simulated = level
                    .simulation()
                    .is_some_and(|s| s.object(object).is_some());
                if simulated {
                    level.release_object(object);
                } else {
                    destroyed.push(object);
                }
            }
            InventoryEvent::Money { owner, money } => level.set_owner_money(owner, money),
            InventoryEvent::Eat { eater, eatable, .. }
                if level.character().is_some_and(|c| c.owner.id == eater) =>
            {
                let c = level.character_mut().expect("the player's character");
                c.conditions.eat(&c.condition_config, &eatable);
            }
            InventoryEvent::UseObject { player, item } => {
                let event = ObjectEvent::UseItem { item: Some(item) };
                scripts.scripts().raise(player, &event)?;
            }
            // TODO(#1537): `buy_supplies`' items are the simulation's to
            // create, through the server objects.
            InventoryEvent::Create { .. } => {}
            // TODO(#1191): another character's eating on its conditions.
            InventoryEvent::Eat { .. } => {}
            InventoryEvent::Attachment {
                item,
                holder,
                attached,
            } => enabled.push((item, holder, attached)),
            InventoryEvent::Dropped {
                holder,
                item,
                unusable,
            } => {
                // item-physics.md 5.1: the hand flag of a stalker holder's
                // first queued script animation.
                // Weapon-attachment.md 3: its object handler's fact 2.
                let (hand, fact_2) = (scripts.objects().borrow().get(holder))
                    .and_then(|o| o.movement.stalker.as_ref())
                    .map_or((false, false), |s| {
                        let front = s.motions.queue().first().is_some_and(|a| a.a);
                        (front, s.handler.strapped())
                    });
                level.item_left(item, holder, unusable, (hand, fact_2), system);
            }
            InventoryEvent::Taken { taker, item } => level.item_taken(item, taker),
            InventoryEvent::PutAt { item, position } => level.put_item_at(item, position),
            // Served by the scripts' server.
            InventoryEvent::Take { .. } | InventoryEvent::Drop { .. } => {}
        }
    }
    if !destroyed.is_empty() {
        let r = scripts.scripts().release_destroyed(&destroyed);
        r.map_err(|f| override_fatal(scripts, f))?;
    }
    // character-items.md 8.4: the attachments asked for, then the items
    // shown as the inventories now hold them.
    let inventories = scripts.objects().borrow().inventories();
    level.attach_items(&enabled, &mut ScriptHoldings(&mut inventories.borrow_mut()));
    place_held_weapons(scripts, level, &inventories, system);
    Ok(())
}

/// The weapons in the characters' active slots drawn in their hands
/// ([`LevelScreen::place_held_weapons`], weapon-attachment.md 5), each
/// with its mount, hand state and its stalker holder's front script
/// animation's flag *a* (4.1); the mounts given back to the inventories.
fn place_held_weapons(
    scripts: &GameScripts,
    level: &mut LevelScreen,
    inventories: &RefCell<Inventories>,
    system: &Config,
) {
    use crate::held_weapons::HeldWeapon;
    let player = level.player_id();
    let objects = scripts.objects().borrow();
    let front_a = |holder: u16| {
        (objects.get(holder))
            .and_then(|o| o.movement.stalker.as_ref())
            .and_then(|s| s.motions.queue().first().map(|a| a.a))
            .unwrap_or(false)
    };
    // Weapon-attachment.md 3: the stalker's object handler's fact 2.
    let fact_2 = |holder: u16| {
        (objects.get(holder))
            .and_then(|o| o.movement.stalker.as_ref())
            .is_some_and(|s| s.handler.strapped())
    };
    let mut held: Vec<HeldWeapon> = (inventories.borrow().owners())
        .filter(|&(id, _)| id != player)
        .filter_map(|(holder, o)| {
            let item = o.inventory.in_hands()?;
            let i = o.inventory.item(item)?;
            let w = i.weapon.as_ref()?;
            Some(HeldWeapon {
                holder,
                holder_section: String::new(),
                item,
                section: i.config.section.clone(),
                mount: w.mount,
                reloading: w.state == crate::core::weapons::hand::RELOAD,
                front_a: front_a(holder),
                fact_2: fact_2(holder),
            })
        })
        .collect();
    drop(objects);
    level.place_held_weapons(&mut held, system);
    // Stalker-weapons.md 4.2 case 4: the weapons' fire points as placed.
    let points = (held.iter())
        .filter_map(|w| Some((w.item, level.held_fire_point(w.item, &w.section)?)))
        .collect();
    scripts.objects().borrow_mut().weapon_fire_points = points;
    let mut inventories = inventories.borrow_mut();
    for w in held {
        let owner = inventories.owner_mut(w.holder);
        let item = owner.and_then(|o| o.inventory.items.iter_mut().find(|i| i.id == w.item));
        if let Some(weapon) = item.and_then(|i| i.weapon.as_mut()) {
            weapon.mount = w.mount;
        }
    }
}

/// The inventories as the attached items read them (script API S 2.2,
/// 5.4, 8.1).
struct ScriptHoldings<'a>(&'a mut Inventories);

impl Holdings for ScriptHoldings<'_> {
    fn held(&self, item: u16) -> Option<(u16, Place)> {
        let holder = self.0.holder(item)?;
        Some((holder, self.0.item(item)?.place))
    }
    fn enabled(&self, item: u16) -> bool {
        self.0.marks(item).enabled
    }
    fn dropped(&self, item: u16) -> bool {
        self.0.marks(item).dropped
    }
    fn disable(&mut self, item: u16) {
        self.0.disable_attachable(item);
    }
}

/// Applies what script API N's functions asked of the engine: a phantom's
/// spawn request (2.6) has no path to the game server's spawning yet
/// (TODO(#1117)), so it is dropped.
fn apply_level_events(scripts: &mut GameScripts) {
    for event in scripts.level().borrow_mut().take_events() {
        match event {
            LevelEvent::SpawnPhantom { .. } => {}
        }
    }
}

/// The scheduled updates of a level frame at server time `now` (spec L
/// 5.2): every object not marked for destruction (talk.md 5.1 for the
/// characters; our reading for the others) whose class is scheduled
/// (script-api-script-and-smart-zones.md 3: not a plain restrictor), in id
/// order, gets its binder's `update(delta)` (a stalker then its think
/// step, stalker-planner.md 5.1), `delta` the time since its
/// previous update ([`update_delta`]). The scheduler's own rules are
/// unestablished (L 5.2): our choice, every object every frame, the
/// maximum scheduling interval taken as 0 (so at most 1000 ms), and none
/// while the game is paused. The engine's own updates are the level's. A
/// script error is fatal.
/// The offline simulation's scheduled updates due in its updates since the
/// last frame (offline-simulation.md 7.1; the level's simulation update ran
/// its switch pass, [`Simulation::schedule_by_scripts`]), each its server
/// object's `update()` and its brain's update (script API J 5.7, K 12.1),
/// in which the smart terrains answer (7.2, 7.3). Our placement: after the
/// level's update, with the scripts' clocks of this frame. A script error
/// is fatal.
///
/// [`Simulation::schedule_by_scripts`]: crate::core::simulation::Simulation::schedule_by_scripts
fn simulation_scheduled_updates(scripts: &mut GameScripts) -> Result<(), Error> {
    let due = {
        let mut shared = scripts.simulation().borrow_mut();
        (shared.simulation.as_mut()).map_or_else(Vec::new, |s| s.take_scheduled())
    };
    for id in due {
        let updated = scripts.scripts().simulation_scheduled_update(id);
        updated.map_err(|f| override_fatal(scripts, f))?;
    }
    Ok(())
}

fn scheduled_updates(scripts: &mut GameScripts, now: u32) -> Result<(), Error> {
    let due: Vec<(u16, u32)> = {
        let mut o = scripts.objects().borrow_mut();
        let ids: Vec<u16> = (o.iter())
            .filter(|o| !o.destroying && o.class.scheduled())
            .map(|o| o.id)
            .collect();
        ids.into_iter()
            .filter_map(|id| {
                let object = o.get_mut(id)?;
                let elapsed = now.wrapping_sub(object.updated_at);
                object.updated_at = now;
                Some((id, update_delta(elapsed, 0)))
            })
            .collect()
    };
    for (id, delta) in due {
        // An object an earlier update destroyed gets none.
        let gone = scripts
            .objects()
            .borrow()
            .get(id)
            .is_none_or(|o| o.destroying);
        if gone {
            continue;
        }
        // A stalker's own update (stalker-planner.md 5.1): its senses
        // (step 1; a monster's believed the same, CH-13 4.1, CH-15 4), its
        // binder's update, then its think step, or its action queue under
        // script control. TODO(#1821): its touch sense (step 3).
        let stalker = scripts.scripts().motivation_manager(id).is_some();
        let (far_plane, fog_density) = {
            let w = scripts.effects_and_weather().borrow();
            (w.environment.far_plane, w.environment.fog_density)
        };
        let sensed = scripts
            .scripts()
            .sense_update(id, delta, far_plane, fog_density);
        sensed?;
        // Another object's engine part first: under script control it runs
        // its action queue (script API V 2.4, believed its scheduled
        // update).
        if !stalker {
            scripts.scripts().run_action_queue(id)?;
        }
        let updated = scripts.scripts().scheduled_update(id, delta);
        updated.map_err(|f| override_fatal(scripts, f))?;
        // A monster's movement after its binder's update (monster-
        // movement.md 3; its behaviour, CH-22, TODO(#2037), runs before).
        let monster = (scripts.objects().borrow().get(id)).is_some_and(|o| {
            o.movement
                .monster
                .as_ref()
                .is_some_and(|m| m.config.is_some())
        });
        if monster {
            scripts.scripts().monster_movement_update(id)?;
        }
        if stalker {
            scripts.scripts().think_step(id)?;
            // Stalker-weapons.md 2.1: its item handler, until it has run.
            scripts.scripts().item_handler_scheduled_update(id)?;
        }
        // Its sound player's update, right after the object's own
        // (creature-sounds.md 2.1).
        scripts.scripts().update_sound_player(id);
    }
    Ok(())
}

/// The story's part of a level frame (script API P): the simulation's
/// story registry; what the engine's own gives and the returning messages
/// ask of the scripts (`IP` 3.3, 3.4); the player's task update (5.1:
/// every level frame, our choice where its rate is unestablished); the
/// story's frame (queued news, sequences); then its callbacks raised on
/// the player's object (spec O); the talk window's refill mark for each
/// portion the player character was given or lost (`IP` 3.4 step 4, 4.2);
/// and the use tips the scripts set, for the HUD's hint (P 8,
/// use-action.md 2.2).
fn story_frame(scripts: &mut GameScripts, level: &mut LevelScreen) -> Result<(), Error> {
    {
        let mut story = scripts.story().borrow_mut();
        let shared = level.shared_simulation().borrow();
        let registry = shared.simulation.as_ref().map(|s| s.story_registry());
        if story.story_registry.as_ref() != registry {
            story.story_registry = registry.cloned();
        }
    }
    let changed = scripts.story().borrow().portions_changed();
    let s = scripts.scripts();
    if changed {
        s.info_portions_changed()?;
    }
    s.update_player_tasks()?;
    s.story_frame()?;
    // What else the story asks of the engine's other parts, which have no
    // receiver yet: the HUD's PDA flashing icon (TODO(#740)); the difficulty
    // applied to the player (TODO(#652)); `article_info`, whose group and
    // name are the articles' (TODO(#1088)). The news added goes to the
    // HUD's news lines and the PDA's diary flags (game-news.md 2.2 steps 3
    // and 4, through the level); the sequences started to the app, which
    // plays them (hud-tutorials.md); the PDA's changed mark to the PDA
    // window (pda-window.md 2.4, pda-tasks.md 3.1). The talk window's lines
    // are the app's to take (`Story::take_talk_messages`).
    let events = s.raise_story_callbacks()?;
    let portion_events = || {
        events.iter().filter_map(|e| match e {
            StoryEvent::InfoPortion(e) => Some(e),
            _ => None,
        })
    };
    level.talk_portion_events(portion_events());
    // pda-diary.md 6.1: the articles received mark the PDA's tabs.
    level.pda_portion_events(portion_events());
    for event in events {
        match event {
            StoryEvent::NewsAdded(item) => level.add_news_line(item),
            StoryEvent::SequenceStarted { name } => level.start_sequence(name),
            StoryEvent::PdaChanged => level.pda_changed(),
            _ => {}
        }
    }
    level.set_tip_texts(&scripts.story().borrow().tip_texts);
    Ok(())
}

/// The use action's talk with the living on `target` (use-action.md 3
/// steps 6 and 7, 6.2; script API R 4.2): when its usable flag is set, it
/// is a character with health above 0 and the player isn't talking, it is
/// offered the talk ([`offer_talk`]). Whether it accepted: showing the
/// talk window is then the talk's. The search window of the dead (6.1) is
/// not made here.
pub fn offer_used_talk(objects: &mut GameObjects, target: u16) -> bool {
    let Some(t) = objects.get(target) else {
        return false;
    };
    let alive = t.entity.as_ref().is_some_and(|e| e.health > 0.0);
    if !t.usable || t.owner.is_none() || !alive {
        return false;
    }
    let player = objects.get(ACTOR_ID).and_then(|o| o.owner.as_ref());
    if player.is_some_and(|o| o.talk.talking) {
        return false;
    }
    offer_talk(objects, ACTOR_ID, target) == Some(true)
}

/// The dialogs as the talk takes them (`dialog-files` 3.2; script API R
/// 2.1, 3.5): each read by id the first time ([`Dialogs`]), then built
/// once with [`init_dialog`](crate::script::loader::Scripts::init_dialog)
/// (a dialog without a phrase list gets its phrases from its
/// `init_func`), then shared. The built dialogs live as long as their
/// owner keeps them. TODO(#1075): the talk loads its dialogs here.
/// TODO(#907): DG-9 states when generated dialogs are built.
#[derive(Default)]
pub struct ScriptDialogs {
    built: HashMap<String, SharedDialog>,
}

impl ScriptDialogs {
    pub fn new() -> Self {
        Self::default()
    }

    /// The dialog `id`, read from `tree` through `dialogs` and built the
    /// first time. A read failure or a script error is fatal.
    pub fn load(
        &mut self,
        scripts: &mut GameScripts,
        dialogs: &mut Dialogs,
        tree: &dyn Vfs,
        aliases: &PathAliases,
        id: &str,
    ) -> Result<SharedDialog, Error> {
        self.load_with(
            id,
            || dialogs.load(tree, aliases, id).map_err(io_fatal),
            |d| scripts.scripts().init_dialog(d),
        )
    }

    fn load_with(
        &mut self,
        id: &str,
        read: impl FnOnce() -> Result<Arc<Dialog>, Error>,
        build: impl FnOnce(Dialog) -> Result<SharedDialog, Error>,
    ) -> Result<SharedDialog, Error> {
        if let Some(dialog) = self.built.get(id) {
            return Ok(Rc::clone(dialog));
        }
        let dialog = build(Dialog::clone(&*read()?))?;
        self.built.insert(id.to_owned(), Rc::clone(&dialog));
        Ok(dialog)
    }
}

/// The traders' motion channels after the scripts' part of a level frame
/// (docs/behavior/scripted-motion-channels.md): the calls the trader
/// members made since (script API R 6, T 6.6), then each trader's check, its
/// events raised on the trader (spec O 4, ids 30 to 32) and the calls
/// their functions made made at once (4.2). A script error is fatal.
pub fn motion_channels_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
    sounds: &mut dyn ChannelSounds,
) -> Result<(), Error> {
    let events = scripts.dialogs().borrow_mut().take_trader_events(None);
    for (trader, call) in events.into_iter().filter_map(channel_call) {
        level.motion_channel_call(tree, data, trader, &call, sounds);
    }
    let mut raise = |trader: u16, event: ChannelEvent| {
        let event = match event {
            ChannelEvent::GlobalAnimRequest => ObjectEvent::TraderGlobalAnimRequest,
            ChannelEvent::HeadAnimRequest => ObjectEvent::TraderHeadAnimRequest,
            ChannelEvent::SoundEnd => ObjectEvent::TraderSoundEnd,
        };
        let raised = scripts.scripts().raise(trader, &event);
        raised?;
        let events = scripts
            .dialogs()
            .borrow_mut()
            .take_trader_events(Some(trader));
        Ok(events
            .into_iter()
            .filter_map(channel_call)
            .map(|(_, c)| c)
            .collect())
    };
    level.motion_channels_check(tree, data, sounds, &mut raise)
}

/// The call of a trader member's event (script API R 6, T 6.6), with its
/// trader.
fn channel_call(event: DialogEvent) -> Option<(u16, ChannelCall)> {
    match event {
        DialogEvent::TraderMotion {
            trader,
            motion,
            name,
        } => Some((
            trader,
            match motion {
                TraderMotion::Body => ChannelCall::SetGlobalAnim(name),
                TraderMotion::Head => ChannelCall::SetHeadAnim(name),
            },
        )),
        DialogEvent::TraderSound {
            trader,
            sound,
            head_motion,
        } => Some((
            trader,
            ChannelCall::SetSound {
                sound,
                head_anim: head_motion,
            },
        )),
        // Script API T 6.6.
        DialogEvent::ExternalSoundStart { trader, sound } => {
            Some((trader, ChannelCall::ExternalSoundStart(sound)))
        }
        DialogEvent::ExternalSoundStop { trader } => Some((trader, ChannelCall::ExternalSoundStop)),
        _ => None,
    }
}

/// Spawns `object` in the scripts (spec C 6.1, 6.2; spec M 3, 10.2; spec
/// L 5.1): its client object created through the factory for its
/// section's class id; a script entry's object spawns through its
/// `net_Spawn`, an engine entry's as the engine's own kind (the player's
/// for `O_ACTOR` in the single-player game type). Its visual, physics part
/// and restrictor shape, and a character's start dialog (CH-7 6.1), are
/// given as it is made ([`engine_state`]). An item carried by an object
/// spawns after it, and only when that object is in the scripts; once
/// spawned, a carrier that is an inventory owner takes it (script API S
/// 2.2, a child spawned into an inventory). A spawning that fails is the
/// scripts' to report (L 5.1); a script error is fatal.
pub fn spawn_client_object(
    scripts: &mut GameScripts,
    system: &Config,
    characters: &mut Characters,
    object: ClientObject,
) -> Result<(), Error> {
    // hud-pickup-hint.md 1.4: an object made starts with no hint text; an
    // inventory box sets `inventory_box_use` as it comes online (our
    // order: before its binder's spawn).
    {
        let mut story = scripts.story().borrow_mut();
        story.tip_texts.remove(&object.id);
        if object.record.class_id.as_str() == "O_INVBOX" {
            let key = crate::player_hint::INVENTORY_BOX_USE.as_bytes().to_vec();
            story.tip_texts.insert(object.id, key);
        }
    }
    let parent = object.record.header.parent_id;
    let carrier = (parent != NO_ID).then_some(parent);
    if let Some(c) = carrier
        && scripts.objects().borrow().get(c).is_none()
    {
        return Ok(());
    }
    // character-paths.md 2.1: a restrictor of type 0, 1 or 2 registers as
    // it comes online, whether or not it spawns in the scripts; a script or
    // smart zone spawning in the scripts registers at the end of its
    // spawning instead (script-api-script-and-smart-zones.md 2.1 step 8).
    let zone = SCRIPT_AND_SMART_ZONE_CLASS_IDS.contains(&object.record.class_id.as_str());
    if !(zone && binding_runs(system, &object))
        && let Some((shapes, restrictor_type)) = restrictor_type_of(&object.record)
    {
        let h = &object.record.header;
        let shape = RestrictorShape::placed(shapes, h.position, h.angles);
        let name = cp1251::encode(&h.name).unwrap_or_else(|| h.name.as_bytes().to_vec());
        (scripts.objects().borrow_mut().restrictors).register(
            object.id,
            name,
            restrictor_type,
            shape,
        );
    }
    if !binding_runs(system, &object) {
        return Ok(());
    }
    let mut data = SpawnData::from_record(object.id, &object.record, system).map_err(io_fatal)?;
    // Script API J: the simulation object it spawns from, `net_Spawn`'s
    // and the binder's `data`.
    let server = scripts.scripts().server_object_for(system, &object.record);
    data.server = Some(server.map_err(|f| override_fatal(scripts, f))?);
    let cform =
        (system.section(&object.record.header.section)).is_some_and(|s| s.contains("cform"));
    let game_type = scripts.services().borrow().game_type as u32;
    let mut state = engine_state(characters, &object, cform, game_type).map_err(io_fatal)?;
    // creature-hits.md 2.2, 3.3, 4.1: a creature's hit state; 6.5: its
    // Creature block's killer (its own id none) and death time.
    let game_time = scripts.objects().borrow().game_time;
    let model = object.model.map(|(m, names)| names.get(m.path).to_owned());
    state.hits = crate::creature_hits::hit_state(
        characters.tree(),
        characters.data(),
        &object.record,
        state.visual.as_ref(),
        model.as_deref(),
        object.id,
        game_time,
    )
    .map_err(io_fatal)?;
    if let Some(c) = object.record.object.creature() {
        state.killer = (c.killer_id != object.id && c.killer_id != NO_ID).then_some(c.killer_id);
        state.death_game_time = c.death_time;
    }
    scripts.objects().borrow_mut().prepare(object.id, state);
    // The character's voice prefix (script API T 6.5). Its sound player
    // as the engine's reload of its section leaves it, cleared
    // (creature-sounds.md 1.2 step 1), then a monster's own collections
    // registered (5.1); a stalker's sound prefix then its voice prefix,
    // the empty text without one, and its own collections registered with
    // it (step 2, 4).
    let voice = characters.voice_prefix(&object.record).map_err(io_fatal)?;
    {
        let mut sounds = scripts.sounds().borrow_mut();
        sounds.forget_creature(object.id);
        let voice = cp1251::encode(&voice).unwrap_or_else(|| voice.into_bytes());
        let name = object.record.header.section.as_str();
        let section = system.section(name);
        let registered = match object.record.kind() {
            Kind::Monster => {
                let class_id = object.record.class_id.as_str();
                // Its old-corpse flag as its model choice set it, before
                // the reload (5.1); the interval read only for a creature
                // spawned dead with a death time (TODO(#1798): when it is
                // read is unestablished).
                let old_corpse = match object.record.object.creature() {
                    Some(c) if c.health <= 0.0 && c.death_time != 0 => {
                        creatures::corpse_remove_interval(system).map(|interval| {
                            creatures::old_corpse(
                                c.health,
                                c.death_time,
                                object.record.object.object_block().story_id,
                                scripts.objects().borrow().game_time,
                                interval,
                            )
                        })
                    }
                    _ => Ok(false),
                };
                old_corpse.and_then(|old| {
                    sounds.register_monster_collections(object.id, class_id, old, section)
                })
            }
            Kind::Stalker => {
                let player = sounds.creatures.players.entry(object.id).or_default();
                player.prefix = Some(voice.clone());
                match section {
                    Some(s) => sounds.register_stalker_collections(object.id, s),
                    None => Err(format!("no section [{name}]")),
                }
            }
            _ => Ok(()),
        };
        registered.map_err(|message| Error {
            kind: ErrorKind::Fatal,
            message,
        })?;
        if !voice.is_empty() {
            sounds.creatures.voice_prefixes.insert(object.id, voice);
        }
    }
    // Its shell as script API Y sees it, before its binder asks for it.
    if let Some(shell) = object.shell {
        let physics = scripts.scripts().physics_state()?;
        (physics.borrow_mut().shells).insert(object.id, PhysicsShell::clone(&shell));
    }
    let id = object.id;
    // Script API S 6.1 step 1: its specific character, whose `money`
    // element's `infinitive` the money settings follow.
    if owner_trader_like(&object.record).is_some() {
        let infinitive = characters
            .money_infinitive(&object.record)
            .map_err(io_fatal)?;
        scripts.scripts().set_owner_infinitive(id, infinitive)?;
    }
    let created = scripts.scripts().create_client_object(data.class_id)?;
    let spawned = match created.object {
        CreatedObject::Script(client) => scripts.scripts().spawn(client, data),
        CreatedObject::Engine { entry_id, sides } => {
            let game_type = scripts.services().borrow().game_type as u32;
            let class = match sides {
                Sides::ByGameType if GameTypeKind::of(game_type) == GameTypeKind::ZeroOrOne => {
                    ObjectClass::Player
                }
                _ => ObjectClass::Unnamed(entry_id),
            };
            (scripts.scripts())
                .spawn_engine_object(class, data)
                .map(|_| true)
        }
    };
    let spawned = spawned.map_err(|f| override_fatal(scripts, f))?;
    // Script API N 6.4, 6.5: the spawn manager's entries awaiting it are
    // called once its spawn routine succeeds; a failed spawn drops those
    // it requested.
    if spawned {
        // Script API S 6.1 step 3: a stalker, the trader or the player,
        // come online, gets its record's money by the `infinitive` rule.
        // Step 2, the client data's money, is TODO(#1516) for a stalker
        // and the trader, TODO(#1412) for the player.
        let owner = (scripts.objects().borrow().get(id))
            .is_some_and(|o| o.kinds.has(Kinds::INVENTORY_OWNER));
        if let Some(t) = owner_trader_like(&object.record)
            && owner
        {
            scripts.scripts().set_money_coming_online(id, t.money)?;
        }
        // An ammunition item's rounds are its spawn data's (script API S
        // 7.5).
        if let volya_engine_formats::object::Object::Ammunition(a) = &object.record.object {
            scripts.scripts().spawn_ammunition(id, a.rounds_left)?;
        }
        let owner = carrier.filter(|&c| {
            let o = scripts.objects().borrow();
            o.get(c)
                .is_some_and(|o| o.kinds.has(Kinds::INVENTORY_OWNER))
        });
        if let Some(owner) = owner {
            scripts.scripts().take_item(owner, id)?;
            // Its state as its record holds it (a supplied PDA's original
            // owner, new-game-supplies.md 1), which `buy_supplies` keeps.
            if let Some(state) = ItemState::of_record(&object.record.object) {
                scripts.scripts().set_item_state(id, state)?;
            }
        }
        scripts.scripts().client_spawned(id)
    } else {
        scripts.scripts().spawn_requester_gone(id)
    }
}

/// What the engine gives `object` as it spawns in the scripts (spec M 3):
/// its visual, physics part and restrictor shape, and its character
/// information's start dialog (docs/behavior/character-talk-state.md 6.2),
/// which a stalker or trader takes as its start dialog and default start
/// dialog (6.1); its collision shape and its enabled state as its spawning
/// leaves it (script-api-script-and-smart-zones.md 5.2.1), `cform` whether
/// its configuration section has that key, `game_type` the game's.
pub fn engine_state(
    characters: &mut Characters,
    object: &ClientObject,
    cform: bool,
    game_type: u32,
) -> io::Result<EngineState> {
    let start_dialog = characters.start_dialog(&object.record)?;
    // stalker-motions.md 3.1: its model's motions are given at its first
    // motion update ([`stalker_motions_frame`]).
    let (crouch_type, panic_threshold) = if object.record.kind() == Kind::Stalker {
        (
            characters.crouch_type(&object.record)?,
            characters.panic_threshold(&object.record)?,
        )
    } else {
        (0, 0.0)
    };
    // character-paths.md 2.3: a character's own restriction texts as it
    // comes online.
    let (out_restrictions, in_restrictions) = match object.record.object.monster_like() {
        Some(m) => (
            game_text(&m.out_restrictions),
            game_text(&m.in_restrictions),
        ),
        None => Default::default(),
    };
    let visual = object.model.map(|(m, names)| visual_of(m, names));
    let collision = collision_of(&object.record, visual.as_ref(), cform);
    // SZ 5.2: an empty visual name makes no model (object-visual-and-
    // transform.md 2, 3: the kinds without a Visual block answer without
    // one; the player's model is the level's).
    let model_less = object.record.kind() != Kind::Player
        && (object.record.object.visual()).is_some_and(|v| v.model.is_empty());
    Ok(EngineState {
        model_less,
        local: object.record.header.flags & 0x01 != 0,
        seen_by_creatures: object.record.object.object_block().state_flags & 0x10 != 0,
        state_flags: object.record.object.object_block().state_flags,
        model_box: object
            .model
            .map(|(m, _)| (m.header.box_min, m.header.box_max)),
        out_restrictions,
        in_restrictions,
        enabled_at_spawning: enabled_at_spawning(&object.record, collision.is_some(), game_type),
        ladder_radius: ladder_radius(&object.record),
        visual,
        physics: object.physics,
        restrictor: restrictor_of(&object.record),
        collision,
        start_dialog: cp1251::encode(&start_dialog).unwrap_or_else(|| start_dialog.into_bytes()),
        crouch_type,
        panic_threshold,
        ..EngineState::default()
    })
}

/// The stalkers' motion updates of a level frame (stalker-motions.md
/// 3.2), unless the game is `paused`: each online stalker in the scripts
/// given its model's motions the first time (a living one then gets its
/// head and spine callbacks, stalker-movement.md 6.5), then its update on
/// its model, callback 29 raised on it when a script animation ended; its
/// bones' turns follow its movement (6.5). A script error, a fatal error
/// of the playback or the motions unread is fatal.
// TODO(#1129): the update's further conditions (3.2: the scripted-action
// step) and what the movement takes of its outcome (the body's target
// heading is the scripts', the speed CH-10's) follow the movement.
// TODO(#1247): the steps its step slots start (9).
pub fn stalker_motions_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
    paused: bool,
) -> Result<(), Error> {
    if paused {
        return Ok(());
    }
    let stalkers: Vec<u16> = {
        let o = scripts.objects().borrow();
        (o.iter())
            .filter(|o| o.movement.stalker.is_some())
            .map(|o| o.id)
            .collect()
    };
    for id in stalkers {
        let updated = level.with_stalker_motions(tree, data, id, |p| {
            let s = scripts.scripts();
            let mut turned = None;
            if let Some(model) = p.give {
                s.set_stalker_model(id, model)?;
                turned = s.stalker_turned_bones(id);
            }
            let random = p.random;
            let mut draw = || random.draw();
            s.update_stalker_motions(id, p.model, &p.notified, p.clock, &mut draw)
                .map(|_| turned)
        });
        match updated {
            None => {}
            Some(Ok(result)) => {
                if let Some(names) = result? {
                    level.attach_stalker_bones(id, &names);
                }
            }
            Some(Err(e)) => return Err(io_fatal(e)),
        }
        if let Some(turns) = scripts.scripts().stalker_bone_angles(id) {
            level.set_stalker_bone_turns(id, turns);
        }
    }
    Ok(())
}

/// The monsters' frames of a level frame (monster-movement.md 5 – 7, 10),
/// unless the game is `paused`: each online monster in the scripts on its
/// model. A script's or the motions' fatal error, or the motions unread, is
/// fatal.
pub fn monsters_frame(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
    tree: &dyn Vfs,
    data: &GameData,
    paused: bool,
) -> Result<(), Error> {
    if paused {
        return Ok(());
    }
    let monsters: Vec<u16> = {
        let o = scripts.objects().borrow();
        (o.iter())
            .filter(|o| {
                o.movement
                    .monster
                    .as_ref()
                    .is_some_and(|m| m.config.is_some())
            })
            .map(|o| o.id)
            .collect()
    };
    for id in monsters {
        let framed = level.with_monster_motions(tree, data, id, |p| {
            let random = p.random;
            let mut draw = || random.draw();
            (scripts.scripts()).monster_frame(id, p.model, &p.notified, p.clock, &mut draw)
        });
        match framed {
            None => {}
            Some(Ok(result)) => result?,
            Some(Err(e)) => return Err(io_fatal(e)),
        }
    }
    Ok(())
}

/// Whether `object` spawns in the scripts: one without a binding function
/// (spec L 3.1; an empty value finds none), a door under the door scheme,
/// whose binder (`bind_physic_object.init`, L 8) runs on the script
/// interface implemented so far, the trader, whose binder
/// (`bind_monster.bind`) runs his scheme `mob_trader`, the smart terrains
/// and respawners ([`SMART_ZONE_CLASS_IDS`]), the player (its binder
/// `bind_stalker.actor_init`), and, under #1220's fake (TODO(#1077)), a
/// stalker held by the object's [`bound_terrain`] and the space
/// restrictors ([`SPACE_RESTRICTOR_CLASS_IDS`]). TODO(#1077): every object,
/// once the interface the other binders call is implemented.
fn binding_runs(system: &Config, object: &ClientObject) -> bool {
    let section = object.record.header.section.as_str();
    match system.get(section, "script_binding") {
        None | Some(None) => true,
        Some(Some(name)) => {
            name.trim().is_empty()
                || object.door
                || bound_by_class(
                    object.id,
                    object.record.class_id.as_str(),
                    object.record.kind(),
                )
                || held_by_bound_terrain(object)
        }
    }
}

/// Whether [`binding_runs`] binds the object `id` of class id `class_id`
/// and kind `kind` for what it is: the player, the trader, a smart terrain
/// or respawner, or a space restrictor (#1220's fake, TODO(#1077)).
fn bound_by_class(id: u16, class_id: &str, kind: Kind) -> bool {
    id == ACTOR_ID
        || kind == Kind::Trader
        || SMART_ZONE_CLASS_IDS.contains(&class_id)
        || SPACE_RESTRICTOR_CLASS_IDS.contains(&class_id)
}

/// Whether `object` is a stalker its [`ClientObject::bound_terrain`]
/// holds (its smart-terrain id, smart-terrains.md 8).
fn held_by_bound_terrain(object: &ClientObject) -> bool {
    let record = &object.record;
    record.kind() == Kind::Stalker
        && (object.bound_terrain).is_some_and(|t| {
            (record.object.monster_like()).is_some_and(|m| m.smart_terrain_id == t)
        })
}

/// The fake of #1220, until every object's binder runs (TODO(#1077)): the
/// binders of one smart terrain's stalkers run, so that camp lives while
/// the level's other characters, whose binders call names of specs not
/// implemented yet, stay unbound. It is, of the smart terrains of the
/// player's level holding a stalker (its smart-terrain id,
/// smart-terrains.md 8), the one nearest the player (the first in id of
/// equals) as the level's objects spawn; `None` without a player or such a
/// smart terrain. Chosen once per level, so the camp stays the same as the
/// player moves.
pub fn bound_terrain(sim: &Simulation) -> Option<u16> {
    let player = sim.object(ACTOR_ID)?.record.header.position;
    let held = (sim.level_list())
        .filter_map(|id| sim.object(id))
        .filter(|o| o.record.kind() == Kind::Stalker)
        .filter_map(|o| o.record.object.monster_like())
        .map(|m| m.smart_terrain_id);
    nearest_terrain(player, held, |t| {
        sim.object(t).map(|o| o.record.header.position)
    })
}

/// Of the smart-terrain ids `held` (`NO_ID` none), the one whose object,
/// at `position`, is nearest `player`; the first in id of equals.
fn nearest_terrain(
    player: Vec3,
    held: impl IntoIterator<Item = u16>,
    position: impl Fn(u16) -> Option<Vec3>,
) -> Option<u16> {
    let held: BTreeSet<u16> = held.into_iter().filter(|&t| t != NO_ID).collect();
    let mut nearest: Option<(u16, f32)> = None;
    for t in held {
        if let Some(p) = position(t) {
            let d = geometry::length(geometry::sub(p, player));
            if nearest.is_none_or(|(_, n)| d < n) {
                nearest = Some((t, d));
            }
        }
    }
    nearest.map(|(t, _)| t)
}

/// The class ids whose client side is `ce_smart_zone` (script API C, class
/// id table rows 90 and 95): respawners and smart terrains, whose binders
/// (`bind_respawn.bind`, `bind_smart_terrain.bind`) run on the interface
/// implemented so far.
pub const SMART_ZONE_CLASS_IDS: [&str; 2] = ["RE_SPAWN", "SMRTTRRN"];

/// The class ids of the space restrictors (script API C, class id table
/// rows 114 and 115: `space_restrictor`, `script_restr`), whose binders run
/// under #1220's fake (TODO(#1077)): the player's binder updates them, and
/// their schemes put the player's weapon away (hud-first-person-model.md
/// 6).
pub const SPACE_RESTRICTOR_CLASS_IDS: [&str; 2] = ["SPACE_RS", "SPC_RS_S"];

/// The class ids whose client class is `ce_script_zone` or `ce_smart_zone`
/// (script-api-script-and-smart-zones.md 1).
const SCRIPT_AND_SMART_ZONE_CLASS_IDS: [&str; 4] = ["SCRIPTZN", "SMRTZONE", "SMRTTRRN", "RE_SPAWN"];

/// Applies the events the scripts' members raised (spec M): the player's
/// forced placement and camera angles (4), hits on the player (5.6,
/// player-hits.md), hits and death events on other creatures queued for
/// [`crate::creature_hits::creature_hits_frame`] (creature-hits.md) and
/// the visibility switch (6.5). The player's death event's handling (5.2)
/// is the death's (#248); a stalker's wounded flag has no
/// behaviour to update, and an explosion is spec Y's
/// ([`apply_physics_events`]). The dialogs and trade's events (script API
/// R) are queued for the talk ([`LevelScreen::take_dialog_events`]), but
/// the trader members', which are [`motion_channels_frame`]'s.
pub fn apply_events(scripts: &mut GameScripts, level: &mut LevelScreen) {
    // The trader members' events are the motion channels'
    // ([`motion_channels_frame`]).
    level.queue_dialog_events(scripts.dialogs().borrow_mut().take_other_events());
    let events = scripts.objects().borrow_mut().take_events();
    for event in events {
        match event {
            Event::ForcePlacement { object, placement } if object == ACTOR_ID => {
                let [x, y, z, _] = placement[3];
                level.force_player_position([x, y, z]);
            }
            Event::CameraAngles { object, angles } if object == ACTOR_ID => {
                level.set_camera_angles(angles);
            }
            Event::Hit(hit) if hit.target == ACTOR_ID => {
                // An unknown hit type, and a bone the player's model lacks,
                // are the hit handling's fatal errors (player-hits.md 2, 4).
                let kind = u32::try_from(hit.hit_type)
                    .map_err(|_| io::Error::other("hit type"))
                    .and_then(HitType::new);
                match kind {
                    Ok(kind) => {
                        let _ = level.hit(Hit {
                            kind,
                            power: hit.power,
                            bone: Some(hit.bone),
                            armour_piercing: hit.armour_piercing.unwrap_or(0.0),
                        });
                    }
                    Err(_) => level
                        .record_fatal(format!("Unknown/unregistered hit type {}", hit.hit_type)),
                }
            }
            // Another creature's hit and die events (creature-hits.md 3,
            // 6.1), applied by [`crate::creature_hits::creature_hits_frame`].
            Event::Hit(hit) => {
                if let Err(e) = crate::creature_hits::queue_script_hit(level, &hit) {
                    level.record_fatal(e.message);
                }
            }
            Event::Death { object, killer } if object != ACTOR_ID => {
                level.send_die_event(object, killer);
            }
            Event::Visibility { object, hidden } => level.set_object_hidden(object, hidden),
            // Script API X 10.4: event 40 for every slot
            // (docs/behavior/active-slot.md 6).
            Event::HideWeapon { player, hide, .. } if player == ACTOR_ID => {
                level.block_player_slots(ALL_SLOTS, hide);
            }
            _ => {}
        }
    }
}

/// Applies what script API Y's members asked of the engine
/// ([`PhysicsState::take_events`](crate::script::game_object::physics::PhysicsState::take_events)),
/// in order: a lamp's switching (9, hanging-lamps.md 5.1). What the
/// explode event does is unestablished (2.1, TODO(#1084)); the car's and
/// helicopter's effects are the vehicles' (TODO(#1057)).
pub fn apply_physics_events(
    scripts: &mut GameScripts,
    level: &mut LevelScreen,
) -> Result<(), Error> {
    let events = scripts
        .scripts()
        .physics_state()?
        .borrow_mut()
        .take_events();
    for event in events {
        if let PhysicsEvent::LampSwitched { object, on } = event {
            level.switch_lamp(object, on);
        }
    }
    Ok(())
}

/// The level's queries script API Y's members make, over its collision
/// mesh (believed the level's static geometry) and the game's patrol paths
/// (spec N).
struct ScriptLevel {
    collision: Arc<CollisionWorld>,
    paths: Rc<PatrolPaths>,
    /// The characters' skeleton forms as the level last gave them.
    forms: crate::crosshair::SharedForms,
}

/// The explosive's ray down (2.1, believed below it): its length is
/// unestablished, ours that of `GetRealAltitude` (8.2).
const EXPLOSION_RAY: f32 = 1000.0;

const DOWN: Vec3 = [0.0, -1.0, 0.0];

impl ScriptLevel {
    /// The nearest triangle the segment from `from` along the unit `dir`
    /// for `length` meets, at its distance.
    fn nearest(&self, from: Vec3, dir: Vec3, length: f32) -> Option<(f32, u32)> {
        let c = &self.collision;
        c.ray_nearest(from, dir, length, |t| {
            geometry::ray_triangle_distance(from, dir, &c.corners(t))
                .filter(|d| (0.0..=length).contains(d))
        })
    }
}

impl LevelQueries for ScriptLevel {
    /// The normal of the level's triangle below `position`, turned to face
    /// it (our choice).
    fn explosion_normal(&self, position: Vec3) -> Option<Vec3> {
        let (_, t) = self.nearest(position, DOWN, EXPLOSION_RAY)?;
        let [a, b, c] = self.collision.corners(t);
        let n = geometry::normalize(geometry::cross(geometry::sub(b, a), geometry::sub(c, a)))?;
        Some(if geometry::dot(n, DOWN) > 0.0 {
            n.map(|v| -v)
        } else {
            n
        })
    }

    /// The characters' skeleton forms (glows.md 5.1). TODO(#1902): the
    /// other objects' forms (physics shells), whose pass-through factor
    /// the line-of-fire test lacks.
    fn object_hits(&self, from: Vec3, dir: Vec3, length: f32) -> Vec<(u16, f32)> {
        (self.forms.borrow().iter())
            .filter_map(|f| f.ray(from, dir, length).map(|d| (f.id, d)))
            .collect()
    }

    fn ray_blocked(&self, from: Vec3, to: Vec3) -> bool {
        let d = geometry::sub(to, from);
        let length = geometry::dot(d, d).sqrt();
        match geometry::normalize(d) {
            Some(dir) => self.collision.ray_hits(from, dir, length),
            None => false,
        }
    }

    fn distance_below(&self, from: Vec3, range: f32) -> Option<f32> {
        self.nearest(from, DOWN, range).map(|(d, _)| d)
    }

    fn level_box_top(&self) -> f32 {
        self.collision.bbox_max[1]
    }

    fn patrol_point(&self, path: &[u8], point: u32) -> Option<Vec3> {
        let path = self.paths.get(&cp1251::decode(path))?;
        path.points.get(point as usize).map(|p| p.position)
    }

    /// Every triangle of the level's collision mesh the segment meets from
    /// its front side (particle-collision.md 3.2's culling test), with its
    /// material's factor 2 (creature-vision.md 4.7).
    fn sight_hits(&self, from: Vec3, dir: Vec3, length: f32) -> Vec<SightHit> {
        let c = &self.collision;
        let mut hits = Vec::new();
        c.ray_nearest(from, dir, length, |t| {
            let corners = c.corners(t);
            if let Some(d) = front_hit(from, dir, &corners).filter(|&d| d <= length) {
                hits.push(SightHit {
                    distance: d,
                    transparency: c.material(t).factors[2],
                    triangle: corners,
                });
            }
            None
        });
        hits
    }

    fn static_ray(&self, from: Vec3, dir: Vec3, length: f32) -> Option<f32> {
        match ray(&self.collision, from, dir, length, MASK_STATIC)? {
            RayHit::Triangle { t, .. } | RayHit::Object { t } => Some(t),
        }
    }
}

/// The visual of `model` as the place members read it (M 4): its header
/// sphere's centre and its bones at their bind matrices, the root first.
/// It has no `IRender_Visual` for `CGameObject:Visual()`: no script class
/// the shipped game instantiates reads it (M 10.2).
fn visual_of(model: &LoadedModel, names: &Names) -> Visual {
    Visual {
        part: None,
        centre: model.header.sphere_centre,
        radius: model.header.sphere_radius,
        bones: (0..model.bone_count())
            .map(|i| {
                let name = names.get(model.bone_name(i));
                let bytes = cp1251::encode(name).unwrap_or_else(|| name.as_bytes().to_vec());
                (bytes, model.bind(i))
            })
            .collect(),
        root: 0,
    }
}

/// The bounding sphere, in its own space, of the collision shape the
/// spawning of the object of `record` gives it, with model `visual`
/// (script-api-script-and-smart-zones.md 5.2.1, cited as SZ): a restrictor
/// kind's is its shape's (SZ 5.1); a skeleton shape, made for a `cform`
/// key in its section, by its own spawning for physic, destroyable,
/// physics skeleton and breakable objects and torches, and for hanging
/// lamps with a model, is built on its model, and only its presence is
/// read (the contact test takes an object with a model as its model's
/// sphere, SZ 5.4), so it is given as the model's sphere. Without a model
/// none is made (our reading: the skeleton is the model's).
fn collision_of(
    record: &ObjectRecord,
    visual: Option<&Visual>,
    cform: bool,
) -> Option<([f32; 3], f32)> {
    let shapes = restrictor_type_of(record).map(|(shapes, _)| shapes);
    collision_of_kind(record.kind(), shapes, visual, cform)
}

/// [`collision_of`] for an object of `kind` with the restrictor shapes
/// `shapes`.
fn collision_of_kind(
    kind: Kind,
    shapes: Option<&[Shape]>,
    visual: Option<&Visual>,
    cform: bool,
) -> Option<([f32; 3], f32)> {
    if let Some(shapes) = shapes {
        return Some(zones::shape_sphere(shapes));
    }
    let skeleton = matches!(
        kind,
        Kind::PhysicsObject
            | Kind::SkeletonObject
            | Kind::Breakable
            | Kind::Torch
            | Kind::HangingLamp
    );
    (skeleton || cform)
        .then(|| visual.map(|v| (v.centre, v.radius)))
        .flatten()
}

/// A ladder's radius (character-bodies.md 3.2): the largest of its first
/// shape's first axis's x, second axis's y and third axis's z, the shape
/// read as a box whatever its kind. None for any other record, and (our
/// choice) for a ladder whose first shape is a sphere, whose radius the
/// spec has unestablished (no shipped ladder has one).
fn ladder_radius(record: &ObjectRecord) -> Option<f32> {
    match &record.object {
        Object::Climbable(o) => ladder_shape_radius(&o.shapes),
        _ => None,
    }
}

/// [`ladder_radius`] for a ladder's `shapes`.
fn ladder_shape_radius(shapes: &[Shape]) -> Option<f32> {
    match shapes.first()? {
        Shape::Box([a, b, c, _]) => Some(a[0].max(b[1]).max(c[2])),
        Shape::Sphere { .. } => None,
    }
}

/// The enabled state the spawning of the object of `record` leaves it in
/// (SZ 5.2.1), `collision` whether it has a collision shape, `game_type`
/// the game's: `None` for the kinds it neither enables nor disables,
/// `Some(false)` for those it leaves disabled. An item spawned
/// with a parent is disabled as it is attached (believed: the attaching
/// follows the spawning).
fn enabled_at_spawning(record: &ObjectRecord, collision: bool, game_type: u32) -> Option<bool> {
    enabled_by_kind(&record.class_id, &record.header, collision, game_type)
}

/// [`enabled_at_spawning`] for an object of class id `class` with spawn
/// header `header`.
fn enabled_by_kind(
    class: &ClassId,
    header: &SpawnHeader,
    collision: bool,
    game_type: u32,
) -> Option<bool> {
    let enabled = match class.kind() {
        Kind::Player => header.flags & 0x01 != 0 || !matches!(game_type, 0 | 1),
        // Psy-dog phantoms are disabled again, enabled when they appear
        // (TODO(#1770): their decision step and appearing).
        Kind::Monster if class.as_str() == "AI_DOG_F" => return Some(false),
        Kind::Stalker | Kind::Monster | Kind::Trader | Kind::CrowOrPhantom => true,
        // Script objects, projectors, inventory boxes, mounted and
        // stationary guns, cars and helicopters.
        Kind::PlainVisual | Kind::StationaryGun | Kind::Vehicle | Kind::Helicopter => true,
        Kind::Item
        | Kind::Torch
        | Kind::Pda
        | Kind::Document
        | Kind::Outfit
        | Kind::Ammunition
        | Kind::Knife
        | Kind::MagazineWeapon
        | Kind::WeaponWithGrenadeLauncher
        | Kind::Shotgun => {
            return Some(header.parent_id == NO_ID);
        }
        Kind::Zone | Kind::Anomaly | Kind::VisualAnomaly | Kind::TorridZone => true,
        Kind::LevelChanger => true,
        Kind::PhysicsObject | Kind::Breakable | Kind::SkeletonObject => true,
        // Disabled without a collision shape (character-bodies.md 3.2).
        Kind::HangingLamp => return Some(collision),
        // Plain, smart and script zones are disabled (SZ 2.1 step 7;
        // character-bodies.md 3.2).
        Kind::Restrictor | Kind::SmartZone => return Some(false),
        Kind::TeamBase | Kind::Climbable | Kind::OnOffGroup | Kind::MonsterGroup => false,
    };
    enabled.then_some(true)
}

/// The shapes and restrictor type of a record that has both (sav.md
/// 7.4.2; character-paths.md 1.1).
fn restrictor_type_of(record: &ObjectRecord) -> Option<(&[Shape], u8)> {
    Some(match &record.object {
        Object::Zone(o) => (&o.shapes, o.restrictor_type),
        Object::Anomaly(o) => (&o.anomaly.zone.shapes, o.anomaly.zone.restrictor_type),
        Object::VisualAnomaly(o) => (&o.anomaly.zone.shapes, o.anomaly.zone.restrictor_type),
        Object::TorridZone(o) => (&o.zone.shapes, o.zone.restrictor_type),
        Object::LevelChanger(o) => (&o.shapes, o.restrictor_type),
        Object::Restrictor(o) => (&o.shapes, o.restrictor_type),
        Object::SmartZone(o) => (&o.restrictor.shapes, o.restrictor.restrictor_type),
        Object::TeamBase(o) => (&o.restrictor.shapes, o.restrictor.restrictor_type),
        _ => return None,
    })
}

/// The game's bytes of a record's text.
fn game_text(text: &str) -> Vec<u8> {
    cp1251::encode(text).unwrap_or_else(|| text.as_bytes().to_vec())
}

/// A restrictor of a record with a restrictor type (its simulation object
/// of the space-restrictor kind, script-api-script-and-smart-zones.md 2.1
/// step 2): its type, its shape as the registered restrictors read it
/// (character-paths.md 2.1) and in level space (M 6.2; SZ 2.1 steps 1, 4,
/// 5.1): each of the record's shapes placed by its placement, a box as its
/// 6 face planes (its axes span it about its centre), the bounding sphere
/// the zones' shape sphere placed.
fn restrictor_of(record: &ObjectRecord) -> Option<Restrictor> {
    let h = &record.header;
    let (shapes, restrictor_type) = restrictor_type_of(record)?;
    Some(Restrictor {
        restrictor_type,
        shape: RestrictorShape::placed(shapes, h.position, h.angles),
        ..placed(shapes, &model::transform(h.position, h.angles))
    })
}

/// The cross product `a` × `b`.
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `v` scaled by the square root of 1 / (its squared length), the
/// quotient in single precision (SZ 5.4): for the zero vector the quotient
/// is +∞ and the components are not numbers.
fn unit(v: [f32; 3]) -> [f32; 3] {
    let scale = (1.0 / (v[0] * v[0] + v[1] * v[1] + v[2] * v[2])).sqrt();
    v.map(|c| c * scale)
}

/// `shapes` placed by `x` as [`restrictor_of`] places them. A box's face
/// planes are as the engine forms them (SZ 5.4): each face's direction is
/// the unit cross product of two of its edges, taken so that the six point
/// out of a right-handed box (positive triple product of its mapped axes)
/// and into a mirrored one; a face of a flat box whose edges' cross
/// product is zero has a direction that is not a number.
fn placed(shapes: &[Shape], x: &model::Mat4) -> Restrictor {
    let point = |p: [f32; 3]| model::transform_point(x, p);
    let direction = |d: [f32; 3]| -> [f32; 3] {
        std::array::from_fn(|c| d[0] * x[0][c] + d[1] * x[1][c] + d[2] * x[2][c])
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (centre, radius) = zones::shape_sphere(shapes);
    let mut r = Restrictor {
        bound: (point(centre), radius),
        ..Default::default()
    };
    for shape in shapes {
        match *shape {
            Shape::Sphere { centre, radius } => r.spheres.push((point(centre), radius)),
            Shape::Box([a, b, c, o]) => {
                let o = point(o);
                let axes = [a, b, c].map(direction);
                let mut planes = [([0.0; 3], 0.0); 6];
                for e in 0..3 {
                    let (u, v, w) = (axes[e], axes[(e + 1) % 3], axes[(e + 2) % 3]);
                    // The face at +½ u spans v and w, the face at −½ u
                    // spans them the other way round.
                    for (f, side, cross) in
                        [(2 * e, 0.5, cross(v, w)), (2 * e + 1, -0.5, cross(w, v))]
                    {
                        let n = unit(cross);
                        let corner = std::array::from_fn(|k| o[k] + side * u[k]);
                        planes[f] = (n, -dot(n, corner));
                    }
                }
                r.boxes.push(planes);
            }
        }
    }
    r
}

/// A load's error, fatal as the original's.
fn io_fatal(e: io::Error) -> Error {
    Error {
        kind: ErrorKind::Fatal,
        message: e.to_string(),
    }
}

/// An override's failure (spec A 5.3): its log line written, then the
/// game's end.
fn override_fatal(scripts: &GameScripts, failure: OverrideFailure) -> Error {
    if let Some(line) = &failure.log {
        scripts
            .services()
            .borrow_mut()
            .console
            .log_mut()
            .message(line);
    }
    failure.error
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::game_object::GameObject;

    /// Whether the sphere (`p`, `radius`) is inside `r` (M 6.2).
    fn inside(r: &Restrictor, p: [f32; 3], radius: f32) -> bool {
        let d =
            |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
        if d(p, r.bound.0) >= r.bound.1 + radius {
            return false;
        }
        r.spheres.iter().any(|&(c, s)| d(p, c) < s + radius)
            || (r.boxes.iter()).any(|b| {
                b.iter()
                    .all(|(n, o)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] + o <= radius)
            })
    }

    /// #1220's fake (TODO(#1077)): the smart terrain nearest the player of
    /// those the stalkers hold, the first in id of equals; none held, or
    /// none with an object, gives none.
    #[test]
    fn the_bound_terrain_is_the_held_one_nearest_the_player() {
        let at = |t: u16| match t {
            5 => Some([10.0, 0.0, 0.0]),
            7 => Some([0.0, 0.0, 4.0]),
            9 => Some([0.0, 4.0, 0.0]),
            _ => None,
        };
        let player = [0.0; 3];
        assert_eq!(nearest_terrain(player, [5, NO_ID, 7, 5], at), Some(7));
        assert_eq!(nearest_terrain(player, [9, 7], at), Some(7), "equals");
        assert_eq!(nearest_terrain(player, [5, 3], at), Some(5));
        assert_eq!(nearest_terrain([10.0, 0.0, 1.0], [5, 7, 9], at), Some(5));
        assert_eq!(nearest_terrain(player, [NO_ID], at), None);
        assert_eq!(nearest_terrain(player, [3], at), None);
    }

    /// The objects with a binding function bound for what they are: the
    /// player, the trader, the smart terrains and respawners, and the
    /// space restrictors of either class (#1220's fake); not a stalker or
    /// another object.
    #[test]
    fn the_player_and_the_space_restrictors_are_bound() {
        assert!(bound_by_class(ACTOR_ID, "O_ACTOR", Kind::Player));
        assert!(bound_by_class(7, "SPC_RS_S", Kind::Restrictor));
        assert!(bound_by_class(7, "SPACE_RS", Kind::Restrictor));
        assert!(bound_by_class(7, "SMRTTRRN", Kind::SmartZone));
        assert!(bound_by_class(7, "AI_TRADE", Kind::Trader));
        assert!(!bound_by_class(7, "AI_STL_S", Kind::Stalker));
        assert!(!bound_by_class(7, "SCRIPTZN", Kind::Zone));
        assert!(!bound_by_class(7, "O_PHYS_S", Kind::PhysicsObject));
    }

    #[test]
    fn the_level_queries_read_the_collision_mesh_and_patrol_paths() {
        use crate::core::collision::{Cform, CformTriangle};
        use volya_engine_formats::gamemtl::GameMaterial;
        use volya_engine_formats::patrol_path::{PathPoint, PatrolPath};

        // A floor at y = 0 of two triangles, one of them wound downward,
        // and a wall at x = 5.
        let cform = Cform {
            bbox_min: [-10.0, -1.0, -10.0],
            bbox_max: [10.0, 7.0, 10.0],
            vertices: vec![
                [-10.0, 0.0, -10.0],
                [-10.0, 0.0, 10.0],
                [10.0, 0.0, 10.0],
                [10.0, 0.0, -10.0],
                [5.0, 0.0, -10.0],
                [5.0, 0.0, 10.0],
                [5.0, 5.0, 0.0],
            ],
            triangles: [[0, 1, 2], [0, 3, 2], [4, 5, 6]]
                .map(|vertices| CformTriangle {
                    vertices,
                    attributes: 0,
                })
                .to_vec(),
        };
        let collision = CollisionWorld::new(
            cform,
            vec![GameMaterial {
                id: 0,
                ..GameMaterial::default()
            }],
        )
        .unwrap();
        let point = |name: &str, position| PathPoint {
            name: name.into(),
            position,
            flags: 0,
            level_vertex: 0,
            game_vertex: 0,
        };
        let paths = PatrolPaths::from_paths(vec![PatrolPath {
            name: "heli_path".into(),
            points: vec![point("p0", [1.0, 30.0, 2.0]), point("p1", [3.0, 30.0, 4.0])],
            links: Vec::new(),
        }]);
        let level = ScriptLevel {
            collision: Arc::new(collision),
            paths: Rc::new(paths),
            forms: Default::default(),
        };
        let near = |a: Option<f32>, b: f32| a.is_some_and(|a| (a - b).abs() < 1e-4);
        assert!(near(level.distance_below([-5.0, 3.0, 5.0], 10.0), 3.0));
        assert!(near(level.distance_below([0.0, 3.0, -5.0], 10.0), 3.0));
        assert_eq!(level.distance_below([0.0, 3.0, 0.0], 2.0), None);
        assert_eq!(level.distance_below([0.0, 3.0, 50.0], 10.0), None);
        // Both floor triangles' normals face up, toward the ray's origin.
        for at in [[-5.0, 3.0, 5.0], [0.0, 3.0, -5.0]] {
            let n = level.explosion_normal(at).unwrap();
            assert!((n[1] - 1.0).abs() < 1e-6, "{n:?}");
        }
        assert_eq!(level.explosion_normal([0.0, 3.0, 50.0]), None);
        assert!(level.ray_blocked([0.0, 1.0, 0.0], [8.0, 1.0, 0.0]));
        assert!(!level.ray_blocked([0.0, 1.0, 0.0], [4.0, 1.0, 0.0]));
        assert!(!level.ray_blocked([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]));
        assert_eq!(level.level_box_top(), 7.0);
        assert_eq!(level.patrol_point(b"heli_path", 1), Some([3.0, 30.0, 4.0]));
        assert_eq!(level.patrol_point(b"heli_path", 2), None);
        assert_eq!(level.patrol_point(b"other", 0), None);
    }

    #[test]
    fn a_restrictors_shapes_are_placed_in_level_space() {
        // A 2 × 4 × 6 box about (1, 0, 0) and a sphere of radius 1 at
        // (0, 0, 5), turned a quarter about y and moved to (10, 0, 0).
        let shapes = [
            Shape::Box([
                [2.0, 0.0, 0.0],
                [0.0, 4.0, 0.0],
                [0.0, 0.0, 6.0],
                [1.0, 0.0, 0.0],
            ]),
            Shape::Sphere {
                centre: [0.0, 0.0, 5.0],
                radius: 1.0,
            },
        ];
        let x = model::transform([10.0, 0.0, 0.0], [0.0, std::f32::consts::FRAC_PI_2, 0.0]);
        let r = placed(&shapes, &x);
        let box_centre = model::transform_point(&x, [1.0, 0.0, 0.0]);
        let sphere_centre = model::transform_point(&x, [0.0, 0.0, 5.0]);
        assert_eq!(r.boxes.len(), 1);
        assert_eq!(r.spheres, [(sphere_centre, 1.0)]);
        assert!(inside(&r, box_centre, 0.001));
        assert!(inside(&r, sphere_centre, 0.001));
        // The box's x half-extent, 1 m, now lies along the turned axis.
        let along = |t: f32| model::transform_point(&x, [1.0 + t, 0.0, 0.0]);
        assert!(inside(&r, along(0.9), 0.001));
        assert!(!inside(&r, along(1.2), 0.001));
        assert!(inside(&r, along(1.2), 0.3));
        assert!(!inside(&r, [10.0, 50.0, 0.0], 0.001));
    }

    #[test]
    fn a_mirrored_box_s_planes_face_into_it() {
        use crate::script::game_object::script_zones::in_contact;
        // A cube of half-length 1 about the origin, its third axis turned
        // round: a mirrored box (script-api-script-and-smart-zones.md 5.4).
        let cube = |k: f32| {
            let shapes = [Shape::Box([
                [2.0, 0.0, 0.0],
                [0.0, 2.0, 0.0],
                [0.0, 0.0, k],
                [0.0; 3],
            ])];
            placed(&shapes, &model::transform([0.0; 3], [0.0; 3]))
        };
        let (right, mirrored) = (cube(2.0), cube(-2.0));
        assert!(in_contact(&right, [0.0; 3], 0.1));
        assert!(in_contact(&right, [1.4, 0.0, 0.0], 0.5));
        // |xᵢ| ≤ r − hᵢ on every axis: never a small sphere inside it.
        assert!(!in_contact(&mirrored, [0.0; 3], 0.1));
        assert!(in_contact(&mirrored, [0.0; 3], 1.5));
        assert!(in_contact(&mirrored, [0.5, -0.5, 0.5], 1.5));
        assert!(!in_contact(&mirrored, [0.6, 0.0, 0.0], 1.5));
        assert!(!in_contact(&mirrored, [1.4, 0.0, 0.0], 0.5));
    }

    #[test]
    fn a_flat_box_passes_its_faces_without_a_direction() {
        use crate::script::game_object::script_zones::in_contact;
        let flat = |i: [f32; 3], j: [f32; 3], k: [f32; 3]| {
            let shapes = [Shape::Box([i, j, k, [0.0; 3]])];
            placed(&shapes, &model::transform([0.0; 3], [0.0; 3]))
        };
        // SZ 5.4: all three axes zero: every face passed, every object in
        // contact.
        let point = flat([0.0; 3], [0.0; 3], [0.0; 3]);
        assert!(in_contact(&point, [0.0; 3], 0.1));
        assert!(in_contact(&point, [500.0, -20.0, 3.0], 0.1));
        // The third axis zero: the faces along the first two span it and
        // have no direction; the two along the third (spanning the first
        // two) coincide at z = 0 and are tested.
        let square = flat([2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0; 3]);
        assert!(
            square.boxes[0][..4]
                .iter()
                .all(|(n, d)| n[0].is_nan() && d.is_nan())
        );
        assert!(in_contact(&square, [50.0, 50.0, 0.4], 0.5));
        assert!(!in_contact(&square, [0.0, 0.0, 0.6], 0.5));
        assert!(!in_contact(&square, [0.0, 0.0, -0.6], 0.5));
    }

    #[test]
    fn collision_shapes_and_the_enabling_at_spawning() {
        let model = Visual {
            centre: [0.0, 1.0, 0.0],
            radius: 0.8,
            ..Visual::default()
        };
        let shapes = [Shape::Sphere {
            centre: [1.0, 0.0, 0.0],
            radius: 2.0,
        }];
        let collision =
            |kind, shapes, visual, cform| collision_of_kind(kind, shapes, visual, cform);
        // script-api-script-and-smart-zones.md 5.2.1: a restrictor kind's
        // shape; the skeleton kinds' and a `cform` key's only with a model.
        assert_eq!(
            collision(Kind::LevelChanger, Some(&shapes[..]), None, false),
            Some(([1.0, 0.0, 0.0], 2.0))
        );
        assert_eq!(
            collision(Kind::PhysicsObject, None, Some(&model), false),
            Some(([0.0, 1.0, 0.0], 0.8))
        );
        assert_eq!(collision(Kind::HangingLamp, None, None, false), None);
        assert_eq!(collision(Kind::Stalker, None, Some(&model), false), None);
        assert_eq!(
            collision(Kind::Stalker, None, Some(&model), true),
            Some(([0.0, 1.0, 0.0], 0.8))
        );

        let header = |flags: u16, parent_id: u16| SpawnHeader {
            section: "section".into(),
            name: "name".into(),
            game_type: 0,
            after_game_type: 0,
            position: [0.0; 3],
            angles: [0.0; 3],
            respawn_time: 0,
            id: 0,
            parent_id,
            phantom_id: 0,
            flags,
            version: 0,
            script_version: 0,
            client_data: Vec::new(),
            spawn_id: 0,
        };
        let enabled = |id: &str, flags, parent, collision, game_type| {
            enabled_by_kind(
                &ClassId::new(id).unwrap(),
                &header(flags, parent),
                collision,
                game_type,
            )
        };
        assert_eq!(enabled("AI_STL_S", 0, NO_ID, true, 1), Some(true));
        assert_eq!(enabled("SM_BLOOD", 0, NO_ID, true, 1), Some(true));
        assert_eq!(enabled("AI_DOG_F", 0, NO_ID, true, 1), Some(false));
        assert_eq!(enabled("O_ACTOR", 0x29, NO_ID, true, 1), Some(true));
        assert_eq!(enabled("O_ACTOR", 0x28, NO_ID, true, 1), None);
        assert_eq!(enabled("O_ACTOR", 0x28, NO_ID, true, 2), Some(true));
        assert_eq!(enabled("W_AK74", 0, NO_ID, true, 1), Some(true));
        // An item spawned with a parent is attached, so disabled.
        assert_eq!(enabled("W_AK74", 0, 5, true, 1), Some(false));
        assert_eq!(enabled("Z_MINCER", 0, NO_ID, true, 1), Some(true));
        assert_eq!(enabled("O_HLAMP", 0, NO_ID, false, 1), Some(false));
        assert_eq!(enabled("O_HLAMP", 0, NO_ID, true, 1), Some(true));
        assert_eq!(enabled("SCRIPTZN", 0, NO_ID, true, 1), Some(false));
        assert_eq!(enabled("SPACE_RS", 0, NO_ID, true, 1), Some(false));
        assert_eq!(enabled("SMRTZONE", 0, NO_ID, true, 1), Some(false));
        assert_eq!(enabled("Z_TEAMBS", 0, NO_ID, true, 1), None);
        assert_eq!(enabled("O_CLMBL", 0, NO_ID, true, 1), None);
    }

    #[test]
    fn a_ladder_s_radius_is_its_box_s_largest_diagonal_entry() {
        let shape = Shape::Box([
            [0.4, 9.0, 9.0],
            [9.0, 3.5, 9.0],
            [9.0, 9.0, 0.1],
            [0.0, 1.75, 0.0],
        ]);
        assert_eq!(ladder_shape_radius(std::slice::from_ref(&shape)), Some(3.5));
        let sphere = Shape::Sphere {
            centre: [0.0; 3],
            radius: 1.0,
        };
        assert_eq!(ladder_shape_radius(&[sphere, shape]), None);
        assert_eq!(ladder_shape_radius(&[]), None);
    }

    fn object(id: u16, class: ObjectClass) -> GameObject {
        let data = SpawnData {
            id,
            name: Vec::new(),
            section: b"section".to_vec(),
            class_id: 0,
            story_id: -1,
            custom_data: Vec::new(),
            parent: None,
            placement: model::transform([0.0; 3], [0.0; 3]),
            level_vertex: 0,
            game_vertex: 0,
            health: None,
            server: None,
        };
        GameObject::new(class, &data, 0)
    }

    const TRADER: u16 = 7;

    fn talkers(enabled: bool) -> GameObjects {
        let mut objects = GameObjects::new();
        objects.insert(object(ACTOR_ID, ObjectClass::Player));
        let mut trader = object(TRADER, ObjectClass::Named("CAI_Trader"));
        trader.owner.as_mut().unwrap().talk.talk_enabled = enabled;
        objects.insert(trader);
        objects.insert(object(8, ObjectClass::Named("CAI_Dog")));
        objects
    }

    fn talking(objects: &GameObjects, id: u16) -> (bool, Option<u16>) {
        let talk = &objects.get(id).unwrap().owner.as_ref().unwrap().talk;
        (talk.talking, talk.partner)
    }

    #[test]
    fn the_use_action_offers_a_talk_to_the_living() {
        let mut objects = talkers(true);
        assert!(offer_used_talk(&mut objects, TRADER));
        assert_eq!(talking(&objects, TRADER), (true, Some(ACTOR_ID)));
        assert_eq!(talking(&objects, ACTOR_ID), (true, Some(TRADER)));
        // While the player talks, nothing happens.
        assert!(!offer_used_talk(&mut objects, TRADER));
        // A disabled talk, a monster, a missing object.
        let mut objects = talkers(false);
        assert!(!offer_used_talk(&mut objects, TRADER));
        assert!(!offer_used_talk(&mut objects, 8));
        assert!(!offer_used_talk(&mut objects, 9));
        assert_eq!(talking(&objects, ACTOR_ID), (false, None));
    }

    #[test]
    fn the_use_action_offers_no_talk_to_the_dead_or_unusable() {
        let mut objects = talkers(true);
        objects.get_mut(TRADER).unwrap().usable = false;
        assert!(!offer_used_talk(&mut objects, TRADER));
        let mut objects = talkers(true);
        let entity = objects.get_mut(TRADER).and_then(|o| o.entity.as_mut());
        entity.unwrap().health = 0.0;
        assert!(!offer_used_talk(&mut objects, TRADER));
        assert_eq!(talking(&objects, TRADER), (false, None));
    }

    #[test]
    fn a_dialog_is_read_and_built_once() {
        let dialog = Dialog {
            id: "generated".into(),
            priority: 0,
            caption: None,
            lists: Default::default(),
            body: volya_engine_formats::dialog_files::Body::InitFunc("m.init".into()),
        };
        let mut dialogs = ScriptDialogs::new();
        let (reads, builds) = (RefCell::new(0), RefCell::new(0));
        let load = |dialogs: &mut ScriptDialogs| {
            dialogs.load_with(
                "generated",
                || {
                    *reads.borrow_mut() += 1;
                    Ok(Arc::new(dialog.clone()))
                },
                |d| {
                    *builds.borrow_mut() += 1;
                    Ok(Rc::new(RefCell::new(d)))
                },
            )
        };
        let first = load(&mut dialogs).unwrap();
        let again = load(&mut dialogs).unwrap();
        assert!(Rc::ptr_eq(&first, &again));
        assert_eq!((*reads.borrow(), *builds.borrow()), (1, 1));
        assert_eq!(first.borrow().id, "generated");
    }

    /// An item `create` makes in the online player is taken into the
    /// character state as player-state.md 3.3 places it, with the state
    /// its record holds; an object of no item is not taken.
    #[test]
    fn an_item_created_in_the_player_is_taken_by_3_3() {
        use crate::core::character::inventory::{ItemConfig, Owner};
        use crate::inventory_screen::tests::{character, items};
        use volya_engine_formats::object::Climbable;
        let system = items();
        let mut c = character(&[("wpn_pm", 4, 0)]);
        let owner = Owner {
            id: 0,
            position: [0.0; 3],
            game_graph_vertex: 0,
            level_graph_node: 0,
        };
        let created = |section: &str, id: u16, state: Option<ItemState>| {
            let config = ItemConfig::read(&system, section).unwrap();
            let mut item = InventoryItem::create(config, id, None, 0, "");
            if let Some(state) = state {
                item.state = state;
            }
            item.record(&owner).unwrap()
        };
        let mut take = |r: &ObjectRecord| player_takes_created(&mut c, r, &system).unwrap();
        // Slot 2 empty: there; slot 1 held: the backpack (no `belt`).
        assert_eq!(take(&created("wpn_ak74", 9, None)), Some(Place::Slot(2)));
        assert_eq!(take(&created("wpn_pm", 10, None)), Some(Place::Backpack));
        // No `slot`, no `belt`: the backpack, its record's state kept.
        let portion = ItemState::Document {
            info_portion: "found".into(),
        };
        let doc = created("quest_doc", 11, Some(portion.clone()));
        assert_eq!(take(&doc), Some(Place::Backpack));
        let mut not_item = doc.clone();
        not_item.header.id = 12;
        not_item.object = Object::Climbable(Climbable {
            object: doc.object.item().unwrap().object.clone(),
            shapes: Vec::new(),
        });
        assert_eq!(take(&not_item), None, "no item");
        let ids: Vec<u16> = c.inventory.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, [4, 9, 10, 11]);
        assert_eq!(c.inventory.item(11).unwrap().state, portion);
    }

    /// What the scripts change of the player's inventory reaches the
    /// character; what the level changed meanwhile of the items they left
    /// as given stays.
    #[test]
    fn the_scripts_changes_merge_with_the_levels() {
        use crate::inventory_screen::tests::character;
        let given = character(&[("bread", 1, 3), ("novice_outfit", 2, 3), ("medkit", 3, 3)]);
        let given = given.inventory;
        assert_eq!(merged(&given, &given, &given), None, "the scripts left it");
        // The level wore the outfit; the scripts ate the bread's portion
        // and gave the medkit away.
        let mut now = given.clone();
        now.items[1].condition = 0.5;
        let mut scripted = given.clone();
        scripted.items[0].portions = Some(0);
        scripted.remove(3);
        let m = merged(&given, &scripted, &now).expect("changed");
        let ids: Vec<u16> = m.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, [1, 2]);
        assert_eq!(m.items[0].portions, Some(0), "the scripts' change");
        assert_eq!(m.items[1].condition, 0.5, "the level's change");
        assert_eq!(merged(&given, &given, &now), None, "only the level's");
        // The level dropped the outfit and got a pistol meanwhile.
        let more = character(&[("wpn_pm", 4, 3)]).inventory.items[0].clone();
        now.remove(2);
        now.take(more);
        let m = merged(&given, &scripted, &now).expect("changed");
        let ids: Vec<u16> = m.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, [1, 4], "both sides' items");
    }

    #[test]
    fn the_players_undrawn_model_is_its_game_objects_visual() {
        use volya_engine_formats::bone_physics::{
            AxisLimits, BonePhysics, BoxShape, Cylinder, JointType, Shape, ShapeType, Sphere,
        };
        const AXES: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let physics = BonePhysics {
            version: 1,
            material: "".into(),
            shape: Shape {
                kind: ShapeType::None,
                flags: 0,
                cuboid: BoxShape {
                    axes: AXES,
                    centre: [0.0; 3],
                    half_size: [0.0; 3],
                },
                sphere: Sphere {
                    centre: [0.0; 3],
                    radius: 0.0,
                },
                cylinder: Cylinder {
                    centre: [0.0; 3],
                    direction: [0.0, 0.0, 1.0],
                    height: 0.0,
                    radius: 0.0,
                },
            },
            joint: JointType::Rigid,
            limits: [AxisLimits {
                low: 0.0,
                high: 0.0,
                spring_factor: 1.0,
                damping_factor: 1.0,
            }; 3],
            spring: 1.0,
            damping: 1.0,
            joint_flags: 0,
            break_force: 0.0,
            break_torque: 0.0,
            friction: None,
            mass: 0.0,
            centre_of_mass: [0.0; 3],
        };
        let bone = |name: &str, parent, rotation, position| model::Bone {
            name: name.into(),
            parent,
            box_rotation: AXES,
            box_centre: [0.0; 3],
            box_half_size: [0.0; 3],
            bind_rotation: rotation,
            bind_position: position,
            physics: physics.clone(),
        };
        // A root at the feet, a head 1.6 m above it turned a quarter about
        // y, a tip 0.25 m along the head's own z axis.
        let quarter = std::f32::consts::FRAC_PI_2;
        let bones = [
            bone("root", None, [0.0; 3], [0.0; 3]),
            bone("head", Some(0), [0.0, quarter, 0.0], [0.0, 1.6, 0.0]),
            bone("tip", Some(1), [0.0; 3], [0.0, 0.0, 0.25]),
        ];
        let header = model::Header {
            kind: 10,
            shader: 0,
            box_min: [-0.5, 0.0, -0.5],
            box_max: [0.5, 1.8, 0.5],
            sphere_centre: [0.0, 0.9, 0.05],
            sphere_radius: 1.0,
        };
        let path = "meshes\\actors\\hero\\stalker_novice.ogf";
        let (loaded, names) = crate::objects::undrawn_model(path, header, &bones).unwrap();
        // Nothing to draw: no meshes are loaded.
        assert!(loaded.meshes.is_empty());
        assert_eq!(names.get(loaded.path), path);
        assert_eq!(loaded.bone_parent(2), Some(1));

        // Its visual as the place members read it (M 4): the header
        // sphere's centre and the bones at their bind matrices, the root
        // first; the same bind pose the drawn models take.
        let pose = model::bind_pose(&bones).unwrap();
        let visual = visual_of(&loaded, &names);
        assert_eq!(visual.centre, [0.0, 0.9, 0.05]);
        assert_eq!(visual.root, 0);
        for (i, name) in [&b"root"[..], b"head", b"tip"].into_iter().enumerate() {
            assert_eq!(visual.bone(name), Some(i));
            assert_eq!(visual.bones[i].1, pose[i]);
        }
        assert_eq!(visual.bone(b"hand"), None);
        // The tip's offset turns with the head: off the z axis.
        let tip = visual.bones[2].1[3];
        assert!((tip[1] - 1.6).abs() < 1e-5, "{tip:?}");
        assert!(
            (tip[0].abs() - 0.25).abs() < 1e-5 && tip[2].abs() < 1e-5,
            "{tip:?}"
        );

        // The player's game object carries it (M 4: `center` and
        // `bone_position` read the visual, which the script crate's own
        // checks cover).
        let mut player = object(ACTOR_ID, ObjectClass::Player);
        player.visual = Some(visual.clone());
        let mut objects = GameObjects::new();
        objects.insert(player);
        assert_eq!(objects.get(ACTOR_ID).unwrap().visual, Some(visual));
    }

    #[test]
    fn the_contact_test_passes_characters_without_this_pda() {
        // sound-notifications.md 3.4.
        let kinds = |name: &'static str| ObjectClass::Named(name).kinds();
        let pda = 100;
        for name in ["CAI_Stalker", "CAI_Trader"] {
            assert!(contact_test(kinds(name), None, pda), "{name}");
            assert!(contact_test(kinds(name), Some(101), pda), "{name}");
            assert!(!contact_test(kinds(name), Some(pda), pda), "{name}");
        }
        // The player passes but for its own PDA (test 2).
        assert!(contact_test(ObjectClass::Player.kinds(), Some(101), pda));
        assert!(!contact_test(ObjectClass::Player.kinds(), Some(pda), pda));
        // Monsters own an inventory but the kind test excludes them; the
        // helicopter has no inventory.
        for name in [
            "CAI_Boar",
            "CAI_Dog",
            "CAI_Flesh",
            "CAI_PseudoDog",
            "CHelicopter",
        ] {
            assert!(!contact_test(kinds(name), None, pda), "{name}");
        }
    }
}
