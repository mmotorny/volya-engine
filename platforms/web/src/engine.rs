// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The game on the engine's screen: launch (splash, loading), then
//! [`volya_engine::app::App`] on the frame loop with the page's input and the
//! mixer, until the player quits.
//!
//! While the game runs the engine owns the screen: input capture is on, so
//! the page hides its own interface and forwards input. Quitting (the Q key
//! or the menu's quit item) ends the game and gives the screen back to the
//! page's import/browser interface.

use std::cell::RefCell;
use std::sync::Arc;

use serde_json::json;
use volya_engine::app::{self, App};
use volya_engine::audio::{MixerOut, Silent};
use volya_engine::core::audio::VoiceId;
use volya_engine::data::GameData;
use volya_engine::formats::ui::Resolution;
use volya_engine::level::LevelWorld;
use volya_engine::present::Presenter;
use volya_engine::render::{DrawList, Renderer};
use volya_engine::saved_games::WriteFailure;
use volya_engine::scene::Scene;
use wasm_bindgen::JsValue;

struct Running {
    app: App,
    /// Voices the app started, for the mixer adapter.
    voices: Vec<VoiceId>,
    /// The console's generations (all, untyped) the `settings` event last
    /// looked at, and the values then.
    settings: (u64, u64, Vec<String>),
}

/// The console's settings the diagnostic log's `settings` event records:
/// those that change the picture or a frame's cost
/// (docs/architecture/diagnostics.md).
const SETTINGS: &[&str] = &[
    "renderer",
    "vid_mode",
    "r__supersample",
    "_preset",
    "r__detail_density",
    "r__geometry_lod",
    "texture_lod",
    "r__tf_aniso",
    "r1_tf_mipbias",
    "r1_dlights",
    "r1_dlights_clip",
    "r1_glows_per_frame",
    "r2_sun_lumscale",
    "r1_pps_u",
    "r1_pps_v",
    "rs_c_gamma",
    "rs_c_contrast",
    "rs_c_brightness",
    "rs_vis_distance",
    "r1_ssa_lod_a",
    "r1_ssa_lod_b",
    "r1_lmodel_lerp",
    "rs_stats",
];

/// The [`SETTINGS`] as the console holds them, empty where a name holds no
/// value (its built-in default applies).
fn settings(app: &App) -> Vec<String> {
    let console = app.console();
    SETTINGS
        .iter()
        .map(|name| console.status(name).unwrap_or_default())
        .collect()
}

/// Writes the `settings` event: `values` (of [`SETTINGS`]).
fn log_settings(values: &[String]) {
    use volya_engine::core::diagnostics::Value;
    let args: Vec<(String, Value)> = SETTINGS
        .iter()
        .zip(values)
        .map(|(name, v)| ((*name).to_owned(), Value::Text(v.clone())))
        .collect();
    crate::diagnostics::instant("settings", 1, &args);
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
    /// The splash picture's size while it shows (loading).
    static SPLASH: RefCell<Option<(u32, u32)>> = const { RefCell::new(None) };
    /// Why writes of the game's log file failed, for the log to say
    /// (console-log.md 3.9) before its next update.
    static LOG_FILE_FAILED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// How the saved-games folder's writes went, in the order the I/O
    /// worker took them, for the game before its next update (sav.md 1.4).
    static SAVES_WRITTEN: RefCell<Vec<(String, Result<(), WriteFailure>)>> =
        const { RefCell::new(Vec::new()) };
    /// The output size in pixels, as the canvas was last sized.
    static RESOLUTION: RefCell<Resolution> = const { RefCell::new(Resolution::new(1024, 768)) };
    /// Whether an `immersive-vr` WebXR session is active (`xr_set_active`).
    static XR_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Latest WebXR viewer head pose and per-eye asymmetric inputs (`xr_frame`).
    static XR_STEREO: std::cell::Cell<
        Option<(
            volya_engine::render::xr::Pose,
            [volya_engine::render::xr::StereoEyeInput; 2],
        )>,
    > = const { std::cell::Cell::new(None) };
    /// Player-configured standing VR eye height in metres (`xr_set_eye_height`).
    static XR_EYE_HEIGHT: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    /// Stereo XR world oversample factor in `[1.0, 2.0]` (`xr_set_render_scale`).
    static XR_OVERSAMPLE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
    /// Live WebXR per-eye swapchain resolution (`set_xr_video_mode`).
    static XR_EYE_RESOLUTION: std::cell::Cell<Option<Resolution>> =
        const { std::cell::Cell::new(None) };
    /// Overrides [`cursor_shown`] when no game is running (`debug_cursor_shown`, tests).
    #[cfg(feature = "test-ops")]
    static DEBUG_CURSOR_SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Overrides touch-control engine flags when no game is running
    /// (`debug_touch_state`, tests).
    #[cfg(feature = "test-ops")]
    static DEBUG_TOUCH_STATE: std::cell::Cell<DebugTouchState> =
        const { std::cell::Cell::new(DebugTouchState::new()) };
    /// Synthetic save-name field + [`OnScreenKeyboard`] harness when no game is
    /// running (`debug_save_keyboard`, tests).
    #[cfg(feature = "test-ops")]
    static DEBUG_SAVE_KEYBOARD: RefCell<Option<DebugSaveKeyboard>> = const { RefCell::new(None) };
    /// Empty [`volya_engine::level::LevelScreen`] harness when no game is running
    /// (`debug_xr_level`, tests).
    #[cfg(feature = "test-ops")]
    static DEBUG_XR_LEVEL: RefCell<Option<volya_engine::level::LevelScreen>> =
        const { RefCell::new(None) };
    /// Minimal [`App`] with `OptionsScreen` open when no game is running
    /// (`debug_xr_options`, tests).
    #[cfg(feature = "test-ops")]
    static DEBUG_XR_OPTIONS: RefCell<Option<(DebugMemVfs, App)>> = const { RefCell::new(None) };
}

#[cfg(feature = "test-ops")]
#[derive(Clone, Copy, Default)]
struct DebugTouchState {
    level: bool,
    pda: bool,
    console_open: bool,
    console_opens_over_menu: bool,
}

#[cfg(feature = "test-ops")]
impl DebugTouchState {
    const fn new() -> Self {
        Self {
            level: false,
            pda: false,
            console_open: false,
            console_opens_over_menu: false,
        }
    }
}

pub fn is_running() -> bool {
    RUNNING.with(|r| r.borrow().is_some())
}

pub fn build_touch_art(renderer: &Renderer) -> Option<volya_engine::touch_art::TouchArt> {
    RUNNING.with(|r| {
        let r = r.borrow();
        let running = r.as_ref()?;
        crate::game::with_trees(|tree, _| {
            volya_engine::touch_art::TouchArt::from_game(renderer, tree, running.app.data())
        })
        .ok()
    })
}

pub fn control_state(
    capture: bool,
    xr: bool,
    console_focused: bool,
) -> volya_engine::touch_controls::EngineControlState {
    let over_text = text_field().is_some_and(|(_, _, over)| over);
    if let Some(state) = RUNNING.with(|r| {
        r.borrow().as_ref().map(|running| {
            volya_engine::touch_controls::EngineControlState::from_app(
                &running.app,
                capture,
                xr,
                console_focused,
                over_text,
            )
        })
    }) {
        return state;
    }
    let lc = level_controls();
    volya_engine::touch_controls::EngineControlState {
        capture,
        xr,
        level: lc.is_some(),
        crouch: lc.is_some_and(|c| c.crouch),
        low: lc.is_some_and(|c| c.low_crouch),
        sprint: lc.is_some_and(|c| c.sprint),
        lock: lc.is_some_and(|c| c.sprint_lock),
        torch: lc.and_then(|c| c.torch),
        night_vision: lc.and_then(|c| c.night_vision),
        pda: pda_over_level(),
        usable: lc.is_some_and(|c| c.usable),
        slots: lc.map_or([None; 6], |c| c.slot_buttons.slots),
        medkit: lc.is_some_and(|c| c.slot_buttons.medkit),
        bandage: lc.is_some_and(|c| c.slot_buttons.bandage),
        fire: lc.is_some_and(|c| c.slot_buttons.fire),
        fire_mode: lc.is_some_and(|c| c.slot_buttons.fire_mode),
        reload: lc.is_some_and(|c| c.slot_buttons.reload),
        ammo_type: lc.is_some_and(|c| c.slot_buttons.ammo_type),
        throw: lc.is_some_and(|c| c.slot_buttons.throw),
        grenade_type: lc.is_some_and(|c| c.slot_buttons.grenade_type),
        aim: lc.is_some_and(|c| c.slot_buttons.aim),
        second_attack: lc.is_some_and(|c| c.slot_buttons.second_attack),
        zoom_steps: lc.is_some_and(|c| c.slot_buttons.zoom_steps),
        cursor_shown: cursor_shown(),
        console_open: console_open(),
        console_opens_over_menu: console_opens_over_menu(),
        console_focused,
        over_text_field: over_text,
    }
}

fn error(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

pub fn active() -> bool {
    RUNNING.with(|r| r.borrow().is_some()) || SPLASH.with(|s| s.borrow().is_some())
}

pub fn has_draw_list() -> bool {
    #[cfg(feature = "test-ops")]
    if DEBUG_SAVE_KEYBOARD.with(|k| k.borrow().is_some()) {
        return true;
    }
    active()
}

/// Launches the game: the splash shows while the data loads (startup.md
/// sections 3–5), then the logo sequence starts on the next frame. Fails,
/// giving the screen back, when the game is not imported or its data is
/// incomplete.
pub async fn launch() -> Result<serde_json::Value, JsValue> {
    if active() {
        return Err(error("the game is already running"));
    }
    let status = serde_json::to_value(crate::game::status().await?).unwrap_or_default();
    let flag = |name: &str| status.get(name).and_then(|v| v.as_bool()).unwrap_or(false);
    if !flag("imported") {
        return Err(error("game files not imported"));
    }
    // The browser's own error if the files can't be opened here.
    crate::game::ensure_mounted().await?;
    // Each launched game starts a fresh diagnostic session and log file (#1298).
    let _ = crate::game::clear_log_file().await;
    crate::diagnostics::begin_game_session().await;
    // The user configuration file stored before; without one the
    // installer's copy in the game root applies (startup.md section 4).
    let user = crate::game::read_user_config().await?;
    // The saved games the menu's screens list; a folder that can't be read
    // lists none (our choice), saying why on the console.
    let saves = crate::game::saved_games().await.unwrap_or_else(|e| {
        web_sys::console::error_1(&e);
        Default::default()
    });
    let saves = saves.with_folder(crate::game::SAVED_GAMES_PATH);
    crate::game::io_idle().await;
    // The renderer released at the last game's exit, made again.
    crate::gpu::restore();
    let splash = crate::game::with_trees(|_, root| app::splash(root))?.map_err(error)?;
    let size = splash.as_ref().map_or((0, 0), |s| (s.width, s.height));
    if let Some(image) = &splash {
        crate::gpu::set_splash(image);
    }
    SPLASH.with(|s| *s.borrow_mut() = Some(size));
    crate::input::set_capture(true);
    // Let the frame loop show the splash before loading blocks the thread.
    crate::opfs::sleep(100).await?;
    crate::game::io_idle().await;
    let native = RESOLUTION.with(|r| *r.borrow());
    let started = js_sys::Date::now();
    let loaded = crate::game::with_trees(|tree, root| GameData::load(tree, Some(root), native))
        .and_then(|r| r.map_err(error))
        .and_then(|mut data| {
            if let Some(user) = user {
                data.set_user_config(user);
            }
            let mut app = App::new(data).map_err(error)?;
            // Program start's startup of the game's scripts
            // (script-api-engine-entry-points.md 3.1).
            app.start_scripts(std::rc::Rc::new(crate::game::GameTrees))
                .map_err(error)?;
            // Its normal exit releases what the renderer holds
            // (docs/behavior/console-diagnostics.md 2.5).
            app.set_device_release(Box::new(crate::gpu::release));
            // The level's textures (transcoded on a GPU without BC) and
            // geometry are uploaded while it loads, a piece at a time
            // (#113, #184, #355).
            app.set_prepare_textures(crate::textures::wanted());
            // The objects' own geometry is kept by the renderer as it is
            // made, a chunk at a time (#788).
            app.set_geometry_keeper(Some(std::sync::Arc::new(|c| {
                crate::gpu::with_renderer(|r| {
                    r.keep_geometry(c.set, c.index, &c.vertices, &c.indices)
                })
                .is_none()
                .then_some(c)
            })));
            app.resized(native);
            app.set_saved_games(saves);
            // The page's full screen as it last said (`rs_fullscreen`).
            if let Some((on, supported)) = PAGE_FULL_SCREEN.get() {
                app.set_full_screen(on, supported);
            }
            app.set_on_screen_keyboard(XR_ACTIVE.get());
            app.set_xr_ui_resolution(XR_ACTIVE.get().then(crate::gpu::xr_ui_resolution));
            app.set_xr_video_mode(XR_ACTIVE.get().then(|| XR_EYE_RESOLUTION.get()).flatten());
            app.set_xr_eye_height(XR_EYE_HEIGHT.get());
            app.set_xr_oversample(XR_OVERSAMPLE.get());
            app.set_stereo_view(XR_STEREO.get());
            Ok(app)
        });
    SPLASH.with(|s| *s.borrow_mut() = None);
    let mut app = match loaded {
        Ok(app) => app,
        Err(e) => {
            crate::input::set_capture(false);
            let message = e.as_string().unwrap_or_default();
            volya_engine::core::diagnostics::end("load_failed", &message);
            crate::diagnostics::store_if_ended();
            return Err(e);
        }
    };
    if let Some(bytes) = app.take_log_file() {
        store_log_file(bytes);
    }
    if let Some(delta) = app.take_session_log_delta() {
        crate::diagnostics::record_game_log_delta(delta);
    }
    tracing::info!(loading_ms = js_sys::Date::now() - started, "game started");
    let values = settings(&app);
    log_settings(&values);
    crate::input::set_render(Some(app.video_mode()));
    let generations = {
        let console = app.console();
        (console.generation(), console.untyped_generation())
    };
    RUNNING.with(|r| {
        *r.borrow_mut() = Some(Running {
            settings: (generations.0, generations.1, values),
            app,
            voices: Vec::new(),
        })
    });
    crate::input::sync_touch_controls();
    Ok(json!({ "loading_ms": js_sys::Date::now() - started, "splash": splash.is_some() }))
}

/// Ends the game, stopping its sounds and giving the screen back; the
/// diagnostic log records why (`reason`, `message`). The app's master gain
/// ends with it (it is 0 while the loading image covers the level,
/// docs/behavior/loading-screen.md section 6).
pub fn stop(reason: &str, message: &str) {
    let running = RUNNING.with(|r| r.borrow_mut().take());
    if let Some(Running {
        mut app, voices, ..
    }) = running
    {
        // The sound system outlives the app: the level's sounds leave it.
        crate::audio::with_sounds(|host| app.end_sounds(&mut host.system));
        if let Some(bytes) = app.take_log_file() {
            store_log_file(bytes);
        }
        if let Some(delta) = app.take_session_log_delta() {
            crate::diagnostics::record_game_log_delta(delta);
        }
        drop(app);
        crate::gpu::clear_touch_art();
        crate::audio::with_mixer_opt(|mixer| {
            if let Some(mixer) = mixer {
                for voice in voices {
                    mixer.stop(voice);
                }
                mixer.set_master_gain(1.0);
            }
        });
        crate::input::set_capture(false);
        crate::input::set_render(None);
        crate::game::close_saved_games();
        volya_engine::core::diagnostics::end(reason, message);
        crate::diagnostics::store_if_ended();
    }
}

/// Stores the user configuration file synchronously into `io-worker.js` and
/// schedules an async OPFS flush.
fn store_user_config(bytes: Vec<u8>) {
    crate::game::write_user_config_sync(&bytes);
}

/// Drains any incremental `xray_player.log` lines written on the running
/// [`App`] since the last poll (`None` when no game runs or while `RUNNING` is
/// already borrowed).
pub fn drain_log_delta() -> Option<volya_engine::core::console::SessionLogDelta> {
    RUNNING
        .try_with(|r| {
            r.try_borrow_mut()
                .ok()?
                .as_mut()?
                .app
                .take_session_log_delta()
        })
        .ok()
        .flatten()
}

/// Stores the game's log file (console-log.md 3.3). A write that fails
/// leaves its line in the log while the game runs (3.9).
/// TODO(#650): a write that fails once the file is open is fatal (3.9).
fn store_log_file(bytes: Vec<u8>) {
    if let Err(text) = crate::game::write_log_file_sync(&bytes) {
        web_sys::console::error_1(&text.as_str().into());
        if active() {
            LOG_FILE_FAILED.with(|f| f.borrow_mut().push(text));
        }
    }
}

/// Records an asynchronous OPFS flush failure for the game's log file.
pub(crate) fn note_io_flush_error(e: &JsValue) {
    if !active() {
        return;
    }
    let text = js_sys::Reflect::get(e, &"message".into())
        .ok()
        .and_then(|m| m.as_string())
        .or_else(|| e.as_string())
        .unwrap_or_default();
    LOG_FILE_FAILED.with(|f| f.borrow_mut().push(text));
}

/// The size the game draws at while it runs (its video mode, #49), `None`
/// otherwise (the splash and the page draw at the canvas's size).
pub fn render_size() -> Option<Resolution> {
    RUNNING.with(|r| r.borrow().as_ref().map(|running| running.app.video_mode()))
}

/// Sets `r__supersample` as a video restart applies it (tests).
#[cfg(feature = "test-ops")]
pub fn set_supersample(value: u32) -> Result<(), JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        running.app.set_supersample(value);
        Ok(())
    })
}

/// The `debug_video_mode` op (tests): draws at `mode` from now on
/// ([`App::set_video_mode`]).
#[cfg(feature = "test-ops")]
pub fn set_video_mode(mode: Resolution) -> Result<(), JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        running.app.set_video_mode(mode);
        Ok(())
    })
}

/// The texture files of the level shown, if any.
pub fn level_texture_paths() -> Option<Vec<String>> {
    RUNNING.with(|r| r.borrow().as_ref()?.app.level_texture_paths())
}

/// The level's texture files, while its loading waits for them to be
/// prepared ([`App::textures_to_prepare`]).
pub fn textures_to_prepare() -> Option<Vec<String>> {
    RUNNING.with(|r| Some(r.borrow().as_ref()?.app.textures_to_prepare()?.to_vec()))
}

/// `texture_lod` and its list as a texture loaded now uses them
/// ([`App::texture_quality`]).
pub fn texture_quality() -> Option<volya_engine::core::texture_quality::TextureQuality> {
    RUNNING.with(|r| Some(r.borrow().as_ref()?.app.texture_quality()))
}

/// The New Game load in progress or that made the level shown
/// ([`App::load`]).
pub fn load() -> Option<u64> {
    RUNNING.with(|r| r.borrow().as_ref()?.app.load())
}

/// Whether the loading waits for the prefetched models to be made
/// ([`App::models_to_prefetch`]).
pub fn models_to_prefetch() -> bool {
    RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|r| r.app.models_to_prefetch())
    })
}

/// Makes the next prefetched models, each chunk of their geometry kept by
/// the renderer as it is made ([`App::prefetch_models`]); whether the
/// loading waits for more.
pub fn prefetch_models() -> Result<bool, JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let Some(running) = r.as_mut() else {
            return Ok(false);
        };
        crate::game::with_trees(|tree, _| {
            running.app.prefetch_models(tree, &mut |c| {
                crate::gpu::with_renderer(|r| {
                    r.keep_geometry(c.set, c.index, &c.vertices, &c.indices)
                });
            })
        })
    })
}

/// Whether the textures to prepare are the prefetched models', kept while
/// the game type stays ([`App::prefetching_textures`]).
pub fn prefetching_textures() -> bool {
    RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|r| r.app.prefetching_textures())
    })
}

/// Whether a level's loading waits for its textures.
pub fn preparing_textures() -> bool {
    RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|r| r.app.textures_to_prepare().is_some())
    })
}

/// The level's world, while its loading waits for it to be prepared for
/// the GPU ([`App::world_to_prepare`]).
pub fn world_to_prepare() -> Option<Arc<LevelWorld>> {
    RUNNING.with(|r| Some(r.borrow().as_ref()?.app.world_to_prepare()?.clone()))
}

/// The level's start view while its world is prepared
/// ([`App::level_to_prepare_scene`]).
pub fn level_to_prepare_scene(resolution: Resolution) -> Option<Scene> {
    RUNNING.with(|r| r.borrow().as_ref()?.app.level_to_prepare_scene(resolution))
}

/// The level's world is prepared: the level shows.
pub fn world_prepared() {
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.world_prepared();
        }
    });
}

/// The level's textures are prepared: its loading goes on.
pub fn textures_prepared() {
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.textures_prepared();
        }
    });
}

/// The output was resized to `resolution` pixels.
pub fn resized(resolution: Resolution) {
    RESOLUTION.with(|r| *r.borrow_mut() = resolution);
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.resized(resolution);
        }
    });
}

/// One frame at page time `time` (ms): the app takes this frame's input and
/// plays its sounds; quitting ends the game.
pub fn frame(time: f64) {
    #[cfg(feature = "test-ops")]
    if !active() {
        if cursor_shown() && !console_open() && !debug_keyboard_open() {
            crate::input::pad_cursor_frame_recent(time);
        }
        step_debug_save_keyboard();
        step_debug_xr_level(time);
        step_debug_writes();
    }
    let quit = RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut()?;
        let Running {
            app,
            voices,
            settings: logged,
        } = running;
        // The writes the last update handed over finished while the frame
        // loop held the game ([`writes_pending`]): their outcomes before
        // this update, as the original's synchronous writer reports them
        // before the game goes on (sav.md 1.4, console-log.md 3.9).
        deliver_writes(app);
        let updated = crate::game::with_trees(|tree, _| {
            crate::input::with_input_mut(|input| {
                crate::audio::with_sounds(|host| {
                    crate::audio::with_mixer_opt(|mixer| match mixer {
                        Some(mixer) => app.update(
                            tree,
                            time,
                            input,
                            &mut MixerOut {
                                mixer,
                                tree,
                                voices,
                                sounds: Some(&mut host.system),
                            },
                        ),
                        None => app.update(tree, time, input, &mut Silent),
                    })
                })
            })
        });
        #[cfg(feature = "test-ops")]
        UPDATES.with(|n| n.set(n.get() + 1));
        if let Some(bytes) = app.take_save() {
            store_user_config(bytes);
        }
        if let Some(bytes) = app.take_log_file() {
            store_log_file(bytes);
        }
        if let Some(delta) = app.take_session_log_delta() {
            crate::diagnostics::record_game_log_delta(delta);
        }
        for path in app.take_deleted_saves() {
            if let Some(ring) = crate::io_ring() {
                ring.forget_saved_snapshot(&path);
            }
            spawn_game_write(async move {
                if let Err(e) = crate::game::delete_saved_file(&path).await {
                    web_sys::console::error_1(&e);
                }
            });
        }
        // After the deletions: the I/O worker takes its requests in order.
        for (path, bytes) in app.take_written_saves() {
            hand_save_write(path, bytes);
        }
        // A command took effect: the settings again where they changed,
        // unless only typed commands changed them, which the game's log
        // records (`~ <line>`, docs/architecture/diagnostics.md).
        let (generation, untyped) = {
            let console = app.console();
            (console.generation(), console.untyped_generation())
        };
        if logged.0 != generation {
            let values = settings(app);
            if values != logged.2 && logged.1 != untyped {
                log_settings(&values);
            }
            *logged = (generation, untyped, values);
        }
        crate::input::set_render(Some(app.video_mode()));
        // The game was unmounted under the app.
        match updated {
            Err(e) => Some(("unmounted", e.as_string().unwrap_or_default())),
            Ok(()) if app.quit_requested() => Some(("quit", "left the game".to_owned())),
            Ok(()) => None,
        }
    });
    if let Some((reason, message)) = quit {
        stop(reason, &message);
    } else {
        crate::input::sync_touch_controls_after_update();
    }
}

thread_local! {
    /// The game's file writes handed to the I/O worker and not finished
    /// ([`spawn_game_write`]).
    static WRITES_PENDING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The game's updates run so far (tests: `debug_game_writes`).
    #[cfg(feature = "test-ops")]
    static UPDATES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The game's save writes handed over and delivered, and the frames held
    /// meanwhile (tests: `debug_game_writes`).
    #[cfg(feature = "test-ops")]
    static WRITE_TRACE: RefCell<Vec<serde_json::Value>> = const { RefCell::new(Vec::new()) };
    /// Whether `debug_game_write` stands in for the game (tests).
    #[cfg(feature = "test-ops")]
    static DEBUG_WRITES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `write`, a write of the game's files handed to the I/O worker (a
/// save, its picture, a deletion, a flush of `user.ltx` or the game's log),
/// holding the game's updates until it finishes: the original writes its
/// files synchronously, the game going on only once a write and its log
/// lines are done (sav.md 1.4, console-log.md 3.9), and in WebKit the page
/// thread can't wait for OPFS writes by spinning (#1475, #1527).
pub(crate) fn spawn_game_write(write: impl std::future::Future<Output = ()> + 'static) {
    WRITES_PENDING.with(|n| n.set(n.get() + 1));
    wasm_bindgen_futures::spawn_local(async move {
        write.await;
        WRITES_PENDING.with(|n| n.set(n.get() - 1));
    });
}

/// Whether a write of the game's files is outstanding: the frame loop runs
/// no game frame meanwhile, the last one staying on screen (#1527).
pub fn writes_pending() -> bool {
    WRITES_PENDING.with(|n| n.get() > 0)
}

/// A frame the frame loop held for [`writes_pending`] (tests).
#[cfg(feature = "test-ops")]
pub fn write_held_frame() {
    WRITE_TRACE.with(|t| {
        let mut t = t.borrow_mut();
        match t.last_mut() {
            Some(last) if last["event"] == "held" => {
                last["frames"] = (last["frames"].as_u64().unwrap_or(0) + 1).into();
            }
            _ => t.push(json!({
                "event": "held",
                "frames": 1,
                "update": UPDATES.with(std::cell::Cell::get),
            })),
        }
    });
}

/// Records `event` with the game's updates run so far (tests).
#[cfg(feature = "test-ops")]
fn trace_write(mut event: serde_json::Value) {
    event["update"] = UPDATES.with(std::cell::Cell::get).into();
    WRITE_TRACE.with(|t| t.borrow_mut().push(event));
}

/// The `debug_game_writes` op (tests): the save writes handed over
/// (`handed`), their outcomes delivered to the game with the log lines they
/// added (`delivered`), and the frames held between (`held`), each with the
/// game's updates run by then; cleared as read.
/// `end` ends `debug_game_write`'s stand-in.
#[cfg(feature = "test-ops")]
pub fn take_write_trace(end: bool) -> Vec<serde_json::Value> {
    if end {
        DEBUG_WRITES.set(false);
    }
    WRITE_TRACE.with(|t| std::mem::take(&mut *t.borrow_mut()))
}

/// Hands file `path` of the saved-games folder, with `bytes`, to the I/O
/// worker to write ([`spawn_game_write`]); its outcome is kept for the game
/// (`SAVES_WRITTEN`).
fn hand_save_write(path: String, bytes: std::rc::Rc<Vec<u8>>) {
    if let Some(ring) = crate::io_ring() {
        ring.forget_saved_snapshot(&path);
    }
    #[cfg(feature = "test-ops")]
    trace_write(json!({ "event": "handed", "path": path }));
    spawn_game_write(async move {
        let outcome = crate::game::write_saved_file(&path, &bytes).await;
        #[cfg(feature = "test-ops")]
        let debug = DEBUG_WRITES.get();
        #[cfg(not(feature = "test-ops"))]
        let debug = false;
        if active() || debug {
            SAVES_WRITTEN.with(|w| w.borrow_mut().push((path, outcome)));
        }
    });
}

/// The `debug_game_write` op (tests): file `path` of the saved-games folder
/// written as a save is while no game runs, each frame of the frame loop
/// then standing for a game update that takes the outcomes first
/// ([`step_debug_writes`]), until `debug_game_writes` ends it.
#[cfg(feature = "test-ops")]
pub fn debug_game_write(path: &str) -> Result<(), JsValue> {
    if active() {
        return Err(error("a game is running"));
    }
    DEBUG_WRITES.set(true);
    hand_save_write(path.to_owned(), std::rc::Rc::new(b"debug".to_vec()));
    Ok(())
}

/// A frame of the frame loop while no game runs and `debug_game_write` is
/// on: the outcomes delivered, then an update counted, as for the game.
#[cfg(feature = "test-ops")]
fn step_debug_writes() {
    if !DEBUG_WRITES.get() {
        return;
    }
    for (path, outcome) in SAVES_WRITTEN.with(|w| std::mem::take(&mut *w.borrow_mut())) {
        trace_write(json!({
            "event": "delivered",
            "path": path,
            "ok": outcome.is_ok(),
            "error": outcome.err().map(|e| format!("{e:?}")),
        }));
    }
    UPDATES.with(|n| n.set(n.get() + 1));
}

/// Gives `app` the outcomes of the writes finished since its last update:
/// the game's log's failed writes (console-log.md 3.9), then the saved-games
/// folder's writes in the order the I/O worker took them (sav.md 1.4).
fn deliver_writes(app: &mut App) {
    for error in LOG_FILE_FAILED.with(|f| std::mem::take(&mut *f.borrow_mut())) {
        app.log_file_not_written(crate::game::LOG_FILE_PATH, &error);
    }
    for (path, outcome) in SAVES_WRITTEN.with(|w| std::mem::take(&mut *w.borrow_mut())) {
        #[cfg(feature = "test-ops")]
        let (before, ok) = (app.console().log().len(), outcome.is_ok());
        app.save_written(&path, outcome);
        #[cfg(feature = "test-ops")]
        trace_write(json!({
            "event": "delivered",
            "path": path,
            "ok": ok,
            "log": app.console().log()[before..].to_vec(),
        }));
    }
}

thread_local! {
    /// Whether the page is hidden (#93), for work outside the frame loop.
    static PAGE_HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the page is in full screen and can be, as it last said,
    /// for the games started later.
    static PAGE_FULL_SCREEN: std::cell::Cell<Option<(bool, bool)>> =
        const { std::cell::Cell::new(None) };
}

/// Whether the page is hidden: work outside the frame loop waits meanwhile
/// (#93).
pub fn page_hidden() -> bool {
    PAGE_HIDDEN.with(|h| h.get())
}

/// The page was hidden or shown again ([`App::set_hidden`]; our design,
/// #93): in a level the menu opens; the frame loop idles meanwhile.
pub fn set_hidden(hidden: bool) {
    PAGE_HIDDEN.with(|h| h.set(hidden));
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let Some(Running { app, voices, .. }) = r.as_mut() else {
            return;
        };
        let _ = crate::game::with_trees(|tree, _| {
            crate::input::with_input(|input| {
                crate::audio::with_mixer_opt(|mixer| match mixer {
                    Some(mixer) => app.set_hidden(
                        hidden,
                        input,
                        &mut MixerOut {
                            mixer,
                            tree,
                            voices,
                            sounds: None,
                        },
                    ),
                    None => app.set_hidden(hidden, input, &mut Silent),
                })
            })
        });
    });
    crate::input::sync_touch_controls();
}

/// The draw list of the engine's screen at `resolution`, `None` when the
/// game does not run.
pub fn draw_list(
    renderer: &mut Renderer,
    presenter: &mut Presenter,
    resolution: Resolution,
) -> Option<DrawList> {
    if let Some(size) = SPLASH.with(|s| *s.borrow()) {
        let scene = app::splash_scene(resolution, size);
        let empty = volya_engine::core::vfs::db::DbVfs::<std::io::Empty>::new();
        return Some(presenter.draw_list(renderer, &empty, &scene, 0));
    }
    #[cfg(feature = "test-ops")]
    if !active()
        && let Some(scene) = debug_save_keyboard_scene(resolution)
    {
        let empty = volya_engine::core::vfs::db::DbVfs::<std::io::Empty>::new();
        return Some(presenter.draw_list(renderer, &empty, &scene, 0));
    }
    let list = RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut()?;
        let list = crate::game::with_trees(|tree, _| {
            let scene: Scene = tracing::info_span!("render.app_scene")
                .in_scope(|| running.app.scene(tree, resolution))
                .map_err(error)?;
            Ok::<_, JsValue>(
                tracing::info_span!("render.draw_list")
                    .in_scope(|| presenter.draw_list(renderer, tree, &scene, running.app.clock())),
            )
        });
        Some(list.and_then(|l| l))
    })?;
    for e in presenter.take_errors() {
        web_sys::console::error_1(&format!("drawing: {e}").into());
    }
    match list {
        Ok(list) => Some(list),
        Err(e) => {
            web_sys::console::error_1(&e);
            Some(DrawList::default())
        }
    }
}

/// The image of the frame just presented that a save's picture waits for
/// ([`App::picture_frame`]).
pub fn picture_frame(width: u32, height: u32, rgba: Vec<u8>) {
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.picture_frame(width, height, rgba);
        }
    });
}

/// The level's controls for the page while they are live
/// ([`App::level_controls`]): the page shows its touch controls and takes
/// pointer lock only then.
pub fn level_controls() -> Option<app::LevelControls> {
    #[cfg(feature = "test-ops")]
    if !active() && (DEBUG_XR_LEVEL.with(|l| l.borrow().is_some()) || DEBUG_TOUCH_STATE.get().level)
    {
        return Some(app::LevelControls {
            crouch: false,
            sprint: false,
            low_crouch: false,
            sprint_lock: false,
            torch: None,
            night_vision: None,
            usable: false,
            slot_buttons: Default::default(),
        });
    }
    RUNNING.with(|r| r.borrow().as_ref()?.app.level_controls())
}

/// Whether the character takes keyboard keys ([`App::character_takes_keys`]).
pub fn character_takes_keys() -> bool {
    RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|r| r.app.character_takes_keys())
    })
}

/// Whether the PDA window is open over the running level with nothing over
/// it ([`App::pda_over_level`]).
pub fn pda_over_level() -> bool {
    #[cfg(feature = "test-ops")]
    if !active() && DEBUG_TOUCH_STATE.get().pda {
        return true;
    }
    RUNNING.with(|r| r.borrow().as_ref().is_some_and(|r| r.app.pda_over_level()))
}

/// The page is in the browser's full screen or not, or can't be
/// ([`App::set_full_screen`]).
pub fn set_full_screen(on: bool, supported: bool) {
    PAGE_FULL_SCREEN.set(Some((on, supported)));
    RUNNING.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.app.set_full_screen(on, supported);
        }
    });
}

/// The platform's measurements of the frame just drawn
/// ([`App::set_frame_times`]).
pub fn set_frame_times(times: volya_engine::statistics_overlay::FrameTimes) {
    RUNNING.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.app.set_frame_times(times);
        }
    });
}

/// Full screen to enter or leave, once a video restart asked for it
/// ([`App::take_full_screen_request`]).
pub fn take_full_screen_request() -> Option<bool> {
    RUNNING.with(|r| r.borrow_mut().as_mut()?.app.take_full_screen_request())
}

/// Whether the console is open ([`App::console_open`]).
pub fn console_open() -> bool {
    #[cfg(feature = "test-ops")]
    if !active() && DEBUG_TOUCH_STATE.get().console_open {
        return true;
    }
    RUNNING.with(|r| r.borrow().as_ref().is_some_and(|r| r.app.console_open()))
}

/// Whether the console would open over the main menu now
/// ([`App::console_opens_over_menu`]).
pub fn console_opens_over_menu() -> bool {
    #[cfg(feature = "test-ops")]
    if !active() && DEBUG_TOUCH_STATE.get().console_opens_over_menu {
        return true;
    }
    RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|r| r.app.console_opens_over_menu())
    })
}

/// Updates synthetic touch-control state flags when no game is running (tests).
#[cfg(feature = "test-ops")]
pub fn set_debug_touch_state(args: &serde_json::Value) {
    if args.get("reset").and_then(|v| v.as_bool()) == Some(true) {
        DEBUG_TOUCH_STATE.set(DebugTouchState::new());
        DEBUG_CURSOR_SHOWN.set(false);
        if let Some(touched) = args.get("touched").and_then(|v| v.as_bool()) {
            crate::input::set_debug_touched(touched);
        }
        crate::input::sync_touch_controls();
        return;
    }
    let mut cur = DEBUG_TOUCH_STATE.get();
    if let Some(v) = args.get("level").and_then(|v| v.as_bool()) {
        cur.level = v;
    }
    if let Some(v) = args.get("pda").and_then(|v| v.as_bool()) {
        cur.pda = v;
    }
    if let Some(v) = args.get("console_open").and_then(|v| v.as_bool()) {
        cur.console_open = v;
    }
    if let Some(v) = args
        .get("console_opens_over_menu")
        .and_then(|v| v.as_bool())
    {
        cur.console_opens_over_menu = v;
    }
    DEBUG_TOUCH_STATE.set(cur);
    if let Some(v) = args.get("cursor_shown").and_then(|v| v.as_bool()) {
        DEBUG_CURSOR_SHOWN.set(v);
    }
    if let Some(v) = args.get("touched").and_then(|v| v.as_bool()) {
        crate::input::set_debug_touched(v);
    }
    crate::input::sync_touch_controls();
}

/// Enables or disables XR mode on the running [`App`] (`on_screen_keyboard`,
/// `xr_ui_resolution`, `xr_video_mode`, and clearing stereo views when leaving XR).
pub fn set_xr_active(on: bool) {
    XR_ACTIVE.set(on);
    if !on {
        XR_STEREO.set(None);
        XR_EYE_RESOLUTION.set(None);
        #[cfg(feature = "test-ops")]
        DEBUG_XR_LEVEL.with(|slot| {
            if let Some(level) = slot.borrow().as_ref() {
                level.set_stereo_view(None);
            }
        });
    }
    let xr_ui = on.then(crate::gpu::xr_ui_resolution);
    let xr_eye = if on { XR_EYE_RESOLUTION.get() } else { None };
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_OPTIONS.with(|slot| {
            if let Some((_, app)) = slot.borrow_mut().as_mut() {
                app.set_on_screen_keyboard(on);
                app.set_xr_ui_resolution(xr_ui);
                app.set_xr_video_mode(xr_eye);
                if !on {
                    app.set_stereo_view(None);
                }
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.set_on_screen_keyboard(on);
            running.app.set_xr_ui_resolution(xr_ui);
            running.app.set_xr_video_mode(xr_eye);
            if !on {
                running.app.set_stereo_view(None);
            }
        }
    });
}

/// Updates the live WebXR per-eye swapchain resolution (`Some((w, h))` with
/// `w > 0 && h > 0`, else `None`), forwarding to the running [`App`] only when
/// changed so steady-state XR frames stay O(1).
pub fn set_xr_video_mode(size: Option<(u32, u32)>) {
    let next = size
        .filter(|&(w, h)| w > 0 && h > 0)
        .map(|(w, h)| Resolution::new(w, h));
    XR_EYE_RESOLUTION.set(next);
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_OPTIONS.with(|slot| {
            if let Some((_, app)) = slot.borrow_mut().as_mut()
                && app.xr_video_mode() != next
            {
                app.set_xr_video_mode(next);
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut()
            && running.app.xr_video_mode() != next
        {
            running.app.set_xr_video_mode(next);
        }
    });
}

/// Steps the active level's XR stage yaw by `delta_yaw` radians (`±π / 6` snap turn).
pub fn xr_snap_turn(delta_yaw: f32) {
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_LEVEL.with(|slot| {
            if let Some(level) = slot.borrow_mut().as_mut() {
                level.xr_snap_turn(delta_yaw);
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.xr_snap_turn(delta_yaw);
        }
    });
}

/// Resets the active level's XR stage anchor (`XRReferenceSpace` `reset`).
pub fn xr_reanchor() {
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_LEVEL.with(|slot| {
            if let Some(level) = slot.borrow().as_ref() {
                level.xr_reanchor();
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow().as_ref() {
            running.app.xr_reanchor();
        }
    });
}

/// Sets or clears the standing VR eye height in metres (`[1.38, 2.00]`;
/// non-finite or non-positive resets to `None`, i.e. Marked One's `1.53 m`
/// default) on the running [`App`] and any synthetic `debug_xr_level`.
pub fn set_xr_eye_height(meters: f32) {
    use volya_engine::level::{XR_MAX_EYE_HEIGHT, XR_MIN_EYE_HEIGHT};
    let height = (meters.is_finite() && meters > 0.0)
        .then(|| meters.clamp(XR_MIN_EYE_HEIGHT, XR_MAX_EYE_HEIGHT));
    XR_EYE_HEIGHT.set(height);
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_LEVEL.with(|slot| {
            if let Some(level) = slot.borrow_mut().as_mut() {
                level.set_xr_eye_height(height);
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.set_xr_eye_height(height);
        }
    });
}

/// Sets the stereo XR world oversample factor (`[1.0, 2.0]`; values `< 1.0` or
/// non-finite clamp/fall back to `1.0`) on the running [`App`] and any
/// synthetic `debug_xr_level`.
pub fn set_xr_oversample(scale: f32) {
    let clamped = if scale.is_finite() {
        scale.clamp(1.0, 2.0)
    } else {
        1.0
    };
    XR_OVERSAMPLE.set(clamped);
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_LEVEL.with(|slot| {
            if let Some(level) = slot.borrow_mut().as_mut() {
                level.set_xr_oversample(clamped);
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.set_xr_oversample(clamped);
        }
    });
}

/// Latest WebXR stereo viewer head pose and per-eye asymmetric inputs (tests).
#[cfg(feature = "test-ops")]
pub fn xr_stereo() -> Option<(
    volya_engine::render::xr::Pose,
    [volya_engine::render::xr::StereoEyeInput; 2],
)> {
    XR_STEREO.get()
}

/// Sets or clears the WebXR stereo viewer head pose and per-eye asymmetric
/// inputs on the running [`App`].
pub fn set_stereo_view(
    stereo: Option<(
        volya_engine::render::xr::Pose,
        [volya_engine::render::xr::StereoEyeInput; 2],
    )>,
) {
    XR_STEREO.set(stereo);
    #[cfg(feature = "test-ops")]
    if !active() {
        DEBUG_XR_LEVEL.with(|slot| {
            if let Some(level) = slot.borrow().as_ref() {
                level.set_stereo_view(stereo);
            }
        });
    }
    RUNNING.with(|r| {
        if let Some(running) = r.borrow_mut().as_mut() {
            running.app.set_stereo_view(stereo);
        }
    });
}

/// Whether the game shows its mouse cursor ([`App::cursor_shown`]): the
/// page's touch drives the cursor then (trackpad emulation, #1359).
pub fn cursor_shown() -> bool {
    let app_cursor = RUNNING.with(|r| r.borrow().as_ref().is_some_and(|r| r.app.cursor_shown()));
    #[cfg(feature = "test-ops")]
    if !active() {
        if DEBUG_SAVE_KEYBOARD.with(|k| k.borrow().is_some()) {
            return true;
        }
        return DEBUG_CURSOR_SHOWN.get();
    }
    app_cursor
}

/// Forces [`cursor_shown`] when no game is running (`debug_cursor_shown` op, tests).
#[cfg(feature = "test-ops")]
pub fn set_debug_cursor_shown(on: bool) {
    DEBUG_CURSOR_SHOWN.set(on);
    crate::input::sync_touch_controls();
}

/// Whether the synthetic `debug_save_keyboard` on-screen keyboard is open.
#[cfg(feature = "test-ops")]
pub fn debug_keyboard_open() -> bool {
    DEBUG_SAVE_KEYBOARD.with(|k| k.borrow().as_ref().is_some_and(|d| d.keyboard.is_some()))
}

/// The save screen's name field while it shows ([`App::text_field`]), in
/// canvas CSS pixels, whether it has focus, and whether the cursor is over
/// it (a click now would focus it: the page raises the device's keyboard
/// in the tap, #108).
pub fn text_field() -> Option<([f32; 4], bool, bool)> {
    if XR_ACTIVE.get() {
        return None;
    }
    #[cfg(feature = "test-ops")]
    if !active()
        && let Some((rect, focused)) = DEBUG_SAVE_KEYBOARD.with(|k| {
            let k = k.borrow();
            let d = k.as_ref()?;
            if d.keyboard.is_some() {
                return None;
            }
            Some((d.field_rect, d.field.is_focused()))
        })
    {
        let [x, y] = crate::input::with_input(|i| i.cursor_ui());
        let over = (rect.x..rect.x + rect.width).contains(&x)
            && (rect.y..rect.y + rect.height).contains(&y);
        return Some((crate::input::css_from_ui(rect), focused, over));
    }
    let (rect, focused) = RUNNING.with(|r| r.borrow().as_ref()?.app.text_field())?;
    let [x, y] = crate::input::with_input(|i| i.cursor_ui());
    let over =
        (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y);
    Some((crate::input::css_from_ui(rect), focused, over))
}

/// The `bound_keys` op: the names of the keys bound to any action, which
/// the page's full screen locks (#85); empty while the game is not running.
pub fn bound_keys() -> Vec<&'static str> {
    RUNNING.with(|r| {
        let r = r.borrow();
        let Some(running) = r.as_ref() else {
            return Vec::new();
        };
        let console = running.app.console();
        let mut keys: Vec<&'static str> = (0..volya_engine::core::console::ACTIONS.len())
            .flat_map(|a| console.keys(a))
            .flatten()
            .filter_map(volya_engine::core::input::Key::from_dik_name)
            .map(|k| k.name())
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    })
}

/// The `load_memory` op: the latest load's memory figures
/// ([`volya_engine::app::LoadMemory`]), or null while no game runs.
pub fn load_memory() -> serde_json::Value {
    RUNNING.with(|r| match r.borrow().as_ref() {
        Some(running) => serde_json::to_value(running.app.load_memory()).unwrap_or_default(),
        None => serde_json::Value::Null,
    })
}

/// The `menu_state` op: the app's state, or `{"phase": "none"}` (or
/// `"loading"` during the splash).
pub fn state() -> serde_json::Value {
    if SPLASH.with(|s| s.borrow().is_some()) {
        return json!({ "phase": "loading" });
    }
    RUNNING.with(|r| match r.borrow().as_ref() {
        Some(running) => {
            let mut state = serde_json::to_value(running.app.state()).unwrap_or_default();
            // The console window and its input line (console-window.md).
            let console = running.app.console();
            state["console"] = json!({
                "open": running.app.console_open(),
                "line": console.line(),
                "log": console.log().last(),
            });
            state
        }
        None => json!({ "phase": "none" }),
    })
}

/// The `debug_nightvision_outfit` op (tests): an outfit with night vision
/// worn, or taken off and away ([`App::nightvision_outfit`]); its section.
#[cfg(feature = "test-ops")]
pub fn nightvision_outfit(wear: bool) -> Result<Option<String>, JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        running.app.nightvision_outfit(wear).map_err(error)
    })
}

/// The `debug_place_player` op (tests): the player's feet placed at
/// `position` in the running level, its view's angles kept.
#[cfg(feature = "test-ops")]
pub fn place_player(position: [f32; 3]) -> Result<(), JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        let level = running.app.level_mut().ok_or_else(|| error("no level"))?;
        level.place_player(position);
        Ok(())
    })
}

/// The `debug_give_item` op (tests): an item of `section` put into the
/// player's inventory ([`App::give_item`]); its id.
#[cfg(feature = "test-ops")]
pub fn give_item(section: &str) -> Result<u16, JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        running.app.give_item(section).map_err(error)
    })
}

/// The `debug_saved_file` op's view of the running game (tests): the
/// saved-games folder's rows and whether file `path` is a valid save in
/// it, the remembered last save, and the file's contents as the game
/// reads them.
#[cfg(feature = "test-ops")]
pub fn saved_file(path: &str) -> Result<(serde_json::Value, Option<Vec<u8>>), JsValue> {
    RUNNING.with(|r| {
        let r = r.borrow();
        let running = r.as_ref().ok_or_else(|| error("the game is not running"))?;
        let saves = running.app.saved_games();
        let rows: Vec<String> = saves.rows(false).into_iter().map(|r| r.name).collect();
        let view = json!({
            "rows": rows,
            "valid": saves.is_valid(path),
            "last_save": running.app.console().last_save(),
        });
        Ok((view, saves.read(path).and_then(Result::ok)))
    })
}

/// The `debug_hit` op (tests): a hit on the player character
/// ([`App::hit_player`]).
#[cfg(feature = "test-ops")]
pub fn hit(kind: &str, power: f32, bone: Option<&str>, ap: f32) -> Result<(), JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        running.app.hit_player(kind, power, bone, ap).map_err(error)
    })
}

/// The `particles_state` op (tests): the level's placed effects and their
/// particles (docs/behavior/level-placed-effects.md).
#[cfg(feature = "test-ops")]
pub fn particles_state() -> Result<serde_json::Value, JsValue> {
    RUNNING.with(|r| {
        let r = r.borrow();
        let running = r.as_ref().ok_or_else(|| error("the game is not running"))?;
        let level = running.app.level().ok_or_else(|| error("no level"))?;
        serde_json::to_value(level.effects_report()).map_err(error)
    })
}

/// The `stalkers_state` op (tests): the stalkers spawned in the scripts,
/// each with its name, its active scheme section (`db.storage[id]`'s
/// `active_section`, none when unset) and its script animation queue
/// (docs/behavior/stalker-motions.md 8.1), by motion name.
#[cfg(feature = "test-ops")]
pub fn stalkers_state() -> Result<serde_json::Value, JsValue> {
    use volya_engine::script::Value;
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        let scripts = (running.app.game_scripts()).ok_or_else(|| error("no game scripts"))?;
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let stalkers: Vec<(u16, String, Vec<String>)> = {
            let objects = scripts.objects().borrow();
            (objects.iter())
                .filter_map(|o| {
                    let s = o.movement.stalker.as_ref()?;
                    let queue = s.motions.queue().iter().map(|a| text(&a.name)).collect();
                    Some((o.id, text(o.name.as_deref().unwrap_or_default()), queue))
                })
                .collect()
        };
        let mut rows = Vec::new();
        for (id, name, queue) in stalkers {
            let code = format!(
                "local st = db.storage[{id}] return st ~= nil and st.active_section or nil"
            );
            let got = (scripts.scripts().exec("=stalkers_state", code.as_bytes()))
                .map_err(|e| error(e.message))?;
            let section = match got.as_slice() {
                [Value::String(s)] => Some(text(s)),
                _ => None,
            };
            rows.push(json!({ "id": id, "name": name, "section": section, "queue": queue }));
        }
        Ok(json!({ "stalkers": rows }))
    })
}

/// The `zones_state` op (tests): the level's zones and the weather's
/// ambient effect (docs/behavior/zone-idle-effects.md,
/// weather-ambient-effects.md).
#[cfg(feature = "test-ops")]
pub fn zones_state() -> Result<serde_json::Value, JsValue> {
    RUNNING.with(|r| {
        let r = r.borrow();
        let running = r.as_ref().ok_or_else(|| error("the game is not running"))?;
        let level = running.app.level().ok_or_else(|| error("no level"))?;
        serde_json::to_value(level.zones_report()).map_err(error)
    })
}

/// The `debug_particles_bench` op (tests): a copy of the level's placed
/// effects runs `frames` frames of 16 ms with the camera at the first
/// record; the CPU time of a frame's update by `performance.now()`
/// (microseconds: mean and max), and the particles at the end.
#[cfg(feature = "test-ops")]
pub fn particles_bench(frames: u32) -> Result<serde_json::Value, JsValue> {
    RUNNING.with(|r| {
        let r = r.borrow();
        let running = r.as_ref().ok_or_else(|| error("the game is not running"))?;
        let level = running.app.level().ok_or_else(|| error("no level"))?;
        let mut effects = level
            .effects()
            .ok_or_else(|| error("no placed effects"))?
            .copy_of(volya_engine::core::particles::placed::Origin::Placed);
        let camera = effects
            .effects()
            .next()
            .ok_or_else(|| error("no placed effects"))?
            .instance
            .sphere()
            .centre;
        // The timer's resolution (coarsened without cross-origin
        // isolation) is far above a frame's update: the mean is the whole
        // run's time over its frames, the max a single frame's.
        let mut max = 0.0f64;
        let begin = crate::now();
        for _ in 0..frames {
            let start = crate::now();
            effects.frame(16, camera);
            max = max.max(crate::now() - start);
        }
        let total = crate::now() - begin;
        Ok(serde_json::json!({
            "frames": frames,
            "mean_us": total * 1000.0 / f64::from(frames.max(1)),
            "max_us": max * 1000.0,
            "particles": effects.particle_count(),
        }))
    })
}

/// The `debug_rays_bench` op (tests, #396): `count` pseudo-random rays
/// from within 1 m of the player's sky-ray origin against the level's
/// collision world, short (a particle's step, 1 mm to 0.5 m) and long
/// (5 to 100 m), each cast 5 times: the mean CPU time of a ray
/// (microseconds) by `ray_nearest` under the particles' test and by
/// `ray_any` under the sound occlusion's, and how many hit.
#[cfg(feature = "test-ops")]
pub fn rays_bench(count: u32) -> Result<serde_json::Value, JsValue> {
    use volya_engine::core::particles::collision::front_hit;
    use volya_engine::core::sound::occlusion::crosses;
    RUNNING.with(|r| {
        let r = r.borrow();
        let running = r.as_ref().ok_or_else(|| error("the game is not running"))?;
        let level = running.app.level().ok_or_else(|| error("no level"))?;
        let world = level.collision();
        let p = level.sky_ray_origin();
        let mut state = 396u64;
        let mut unit = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        let mut rays = |short: bool| {
            (0..count)
                .map(|_| {
                    let o = [
                        p[0] + unit() * 2.0 - 1.0,
                        p[1] + unit() * 2.0 - 1.0,
                        p[2] + unit() * 2.0 - 1.0,
                    ];
                    let d = loop {
                        let v = [unit() * 2.0 - 1.0, unit() * 2.0 - 1.0, unit() * 2.0 - 1.0];
                        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                        if l > 0.1 && l <= 1.0 {
                            break v.map(|x| x / l);
                        }
                    };
                    let length = if short {
                        1e-3 * 500f32.powf(unit())
                    } else {
                        5.0 + 95.0 * unit()
                    };
                    (o, d, length)
                })
                .collect::<Vec<_>>()
        };
        let mut result = serde_json::Map::new();
        for (name, rays) in [("short", rays(true)), ("long", rays(false))] {
            let time = |f: &dyn Fn(([f32; 3], [f32; 3], f32)) -> bool| {
                let begin = crate::now();
                let mut hits = 0;
                for _ in 0..5 {
                    hits = rays.iter().filter(|&&r| f(r)).count();
                }
                let us = (crate::now() - begin) * 1000.0 / (5.0 * f64::from(count.max(1)));
                (us, hits)
            };
            let (nearest_us, nearest_hits) = time(&|(o, d, l)| {
                world
                    .ray_nearest(o, d, l, |i| {
                        front_hit(o, d, &world.corners(i)).filter(|&t| t < l)
                    })
                    .is_some()
            });
            let (any_us, any_hits) =
                time(&|(o, d, l)| world.ray_any(o, d, l, |t| crosses(o, d, l, t, true)));
            result.insert(
                name.into(),
                json!({
                    "nearest_us": nearest_us,
                    "nearest_hits": nearest_hits,
                    "any_us": any_us,
                    "any_hits": any_hits,
                }),
            );
        }
        result.insert("rays".into(), json!(count));
        result.insert("index_bytes".into(), json!(world.memory_bytes()));
        Ok(serde_json::Value::Object(result))
    })
}

/// The `menu_scene` op: the sprites of the current frame at `resolution`.
pub fn scene(resolution: Resolution) -> Result<serde_json::Value, JsValue> {
    RUNNING.with(|r| {
        let mut r = r.borrow_mut();
        let running = r.as_mut().ok_or_else(|| error("the game is not running"))?;
        let scene = crate::game::with_trees(|tree, _| running.app.scene(tree, resolution))?
            .map_err(error)?;
        serde_json::to_value(scene).map_err(error)
    })
}

#[cfg(feature = "test-ops")]
struct DebugSaveKeyboard {
    field_rect: volya_engine::formats::ui::layout::Rect,
    field: volya_engine::save_load::NameField,
    keyboard: Option<volya_engine::on_screen_keyboard::OnScreenKeyboard>,
    cursor: [f32; 2],
}

#[cfg(feature = "test-ops")]
fn step_debug_save_keyboard() {
    use volya_engine::core::input::{Action, Control, GamepadButton, MouseButton};
    DEBUG_SAVE_KEYBOARD.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(d) = slot.as_mut() else {
            return;
        };
        crate::input::with_input(|input| {
            let typing = d.keyboard.is_some();
            if let Some(k) = &mut d.keyboard {
                for &(b, pressed) in input.pad_changes() {
                    if pressed && let Some(p) = k.press(b) {
                        d.field.keyboard(p, None);
                    }
                }
            }
            let mut field_clicked = false;
            for action in input.actions() {
                match *action {
                    Action::Cursor { to } => {
                        let ui = [(to[0] + 1.0) * 512.0, (to[1] + 1.0) * 384.0];
                        d.cursor = ui;
                        if let Some(k) = &mut d.keyboard {
                            k.hover(ui);
                        }
                    }
                    Action::Press {
                        control: Control::Mouse(MouseButton::Left),
                        ..
                    } => {
                        if typing {
                            let c = d.cursor;
                            if let Some(k) = &mut d.keyboard
                                && let Some(p) = k.click(c)
                            {
                                d.field.keyboard(p, None);
                            }
                        } else if volya_engine::dialog::contains(d.field_rect, d.cursor) {
                            d.field.focus();
                            field_clicked = true;
                        }
                    }
                    _ => {}
                }
            }
            let south = input.pad_changes().contains(&(GamepadButton::South, true));
            let open_kb = south || (XR_ACTIVE.get() && field_clicked);
            if !typing
                && open_kb
                && d.field.is_focused()
                && volya_engine::dialog::contains(d.field_rect, d.cursor)
            {
                d.keyboard = Some(volya_engine::on_screen_keyboard::OnScreenKeyboard::default());
            }
            if !d.field.is_focused() {
                d.keyboard = None;
            }
        });
    });
}

#[cfg(feature = "test-ops")]
fn debug_save_keyboard_scene(resolution: Resolution) -> Option<Scene> {
    use volya_engine::formats::ui::Color;
    use volya_engine::formats::ui::picture::Quad;
    use volya_engine::scene::{Sprite, TextureId};

    DEBUG_SAVE_KEYBOARD.with(|slot| {
        let slot = slot.borrow();
        let d = slot.as_ref()?;
        let (sx, sy) = (
            resolution.width as f32 / 1024.0,
            resolution.height as f32 / 768.0,
        );
        let mut scene = Scene::new(resolution);
        let push = |scene: &mut Scene,
                    layer: &str,
                    r: volya_engine::formats::ui::layout::Rect,
                    c: Color| {
            scene.sprites.push(Sprite::picture(
                layer,
                TextureId::White,
                &Quad {
                    min: (r.x * sx, r.y * sy),
                    max: ((r.x + r.width) * sx, (r.y + r.height) * sy),
                    uv_min: (0.0, 0.0),
                    uv_max: (1.0, 1.0),
                    color: c,
                },
            ));
        };
        let field_col = if d.field.is_focused() {
            Color::rgba(60, 120, 180, 255)
        } else {
            Color::rgba(40, 45, 55, 255)
        };
        push(&mut scene, "edit", d.field_rect, field_col);
        if let Some(k) = &d.keyboard {
            let (panel, keys) = k.layout_rects();
            push(&mut scene, "keyboard", panel, Color::rgba(0, 0, 0, 240));
            for (r, selected, shift_lit) in keys {
                let col = if selected {
                    Color::rgba(240, 217, 182, 255)
                } else if shift_lit {
                    Color::rgba(255, 255, 255, 90)
                } else {
                    Color::rgba(255, 255, 255, 36)
                };
                push(&mut scene, "keyboard key", r, col);
            }
        }
        Some(scene)
    })
}

/// The `debug_save_keyboard` op (tests): enables (`{"on": true}`), disables
/// (`{"on": false}`), or queries (`{}`) a synthetic save-name field +
/// [`volya_engine::on_screen_keyboard::OnScreenKeyboard`] driven by engine
/// input without game data.
#[cfg(feature = "test-ops")]
pub fn debug_save_keyboard(on: Option<bool>) -> serde_json::Value {
    use volya_engine::formats::ui::layout::Rect;
    DEBUG_SAVE_KEYBOARD.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(enable) = on {
            *slot = enable.then(|| DebugSaveKeyboard {
                field_rect: Rect::new(490.0, 224.0, 265.0, 23.0),
                field: Default::default(),
                keyboard: None,
                cursor: [512.0, 384.0],
            });
        }
        let Some(d) = slot.as_ref() else {
            return json!({ "active": false });
        };
        let kb_ref = volya_engine::on_screen_keyboard::OnScreenKeyboard::default();
        let mut shifted_ref = kb_ref.clone();
        if let Some(s) = kb_ref.key_centre("Shift") {
            shifted_ref.click(s);
        }
        let f = d.field_rect;
        json!({
            "active": true,
            "field": [f.x, f.y, f.width, f.height],
            "focused": d.field.is_focused(),
            "name": d.field.text(),
            "cursor": d.cursor,
            "keyboard": d.keyboard.as_ref().map(|k| k.state()),
            "keys": {
                "Shift": kb_ref.key_centre("Shift"),
                "V": shifted_ref.key_centre("V"),
                "r": kb_ref.key_centre("r"),
                "Backspace": kb_ref.key_centre("Backspace"),
                "Done": kb_ref.key_centre("Done"),
            },
        })
    })
}

#[cfg(feature = "test-ops")]
fn step_debug_xr_level(time: f64) {
    DEBUG_XR_LEVEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(level) = slot.as_mut() else {
            return;
        };
        crate::input::with_input(|input| {
            level.update(time.max(0.0) as u64, input);
        });
    });
}

/// The `debug_xr_level` op (tests): enables (`{"on": true}`), disables
/// (`{"on": false}`), or queries (`{}`) a minimal [`volya_engine::level::LevelScreen`]
/// without game data so headless XR tests can exercise `xr_snap_turn`, `right_y`
/// pitch lock, thumbstick locomotion and `XRReferenceSpace` `reset` re-anchoring.
#[cfg(feature = "test-ops")]
pub fn debug_xr_level(on: Option<bool>) -> serde_json::Value {
    use std::sync::Arc;
    use volya_engine::controls::{Bindings, Controls};
    use volya_engine::core::collision::{CollisionWorld, map_materials};
    use volya_engine::core::movement::Settings;
    use volya_engine::formats::gamemtl::GameMaterial;
    use volya_engine::formats::level_cform::{Cform, CformTriangle};
    use volya_engine::level::LevelScreen;
    DEBUG_XR_LEVEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(enable) = on {
            *slot = enable.then(|| {
                let materials = vec![GameMaterial {
                    id: 0,
                    name: "default".into(),
                    flags: 0,
                    friction: 1.0,
                    spring: 1.0,
                    damping: 1.0,
                    ..GameMaterial::default()
                }];
                let mut triangles = vec![
                    CformTriangle {
                        vertices: [0, 1, 2],
                        attributes: 0,
                    },
                    CformTriangle {
                        vertices: [0, 2, 3],
                        attributes: 0,
                    },
                ];
                map_materials(&mut triangles, &materials).expect("materials");
                let cform = Cform {
                    bbox_min: [-50.0, -1.0, -50.0],
                    bbox_max: [50.0, 5.0, 50.0],
                    vertices: vec![
                        [-50.0, 0.0, -50.0],
                        [-50.0, 0.0, 50.0],
                        [50.0, 0.0, 50.0],
                        [50.0, 0.0, -50.0],
                    ],
                    triangles,
                };
                let world = Arc::new(CollisionWorld::new(cform, materials).expect("floor"));
                let mut level =
                    LevelScreen::empty(Controls::new(Bindings::default(), Settings::default()), 0)
                        .with_collision(world);
                level.set_xr_eye_height(XR_EYE_HEIGHT.get());
                level.set_xr_oversample(XR_OVERSAMPLE.get());
                level.set_stereo_view(XR_STEREO.get());
                level
            });
        }
        let Some(level) = slot.as_ref() else {
            return json!({ "active": false });
        };
        let v = level.camera().view;
        let target_size = level
            .stereo_views()
            .map(|s| [s.target_size.0, s.target_size.1]);
        json!({
            "active": true,
            "eye": v.eye,
            "direction": v.direction,
            "up": v.up,
            "yaw": level.camera().yaw,
            "position": level.player().body().position(),
            "posture": level.player().body().box_index(),
            "sprint": level.player().state().flags.sprint,
            "oversample": level.xr_oversample(),
            "target_size": target_size,
        })
    })
}

#[cfg(feature = "test-ops")]
struct DebugMemVfs(std::collections::HashMap<String, Vec<u8>>);

#[cfg(feature = "test-ops")]
struct DebugMemFile(std::io::Cursor<Vec<u8>>);

#[cfg(feature = "test-ops")]
impl std::io::Read for DebugMemFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

#[cfg(feature = "test-ops")]
impl std::io::Seek for DebugMemFile {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

#[cfg(feature = "test-ops")]
impl volya_engine::core::vfs::VfsFile for DebugMemFile {
    fn size(&self) -> u64 {
        self.0.get_ref().len() as u64
    }
}

#[cfg(feature = "test-ops")]
impl volya_engine::core::vfs::Vfs for DebugMemVfs {
    fn open(&self, path: &str) -> std::io::Result<Box<dyn volya_engine::core::vfs::VfsFile + '_>> {
        let key = volya_engine::core::vfs::normalize(path)?.to_ascii_lowercase();
        match self.0.get(&key) {
            Some(bytes) => Ok(Box::new(DebugMemFile(std::io::Cursor::new(bytes.clone())))),
            None => Err(std::io::Error::new(std::io::ErrorKind::NotFound, key)),
        }
    }

    fn read_dir(&self, _: &str) -> std::io::Result<Vec<volya_engine::core::vfs::DirEntry>> {
        Err(std::io::Error::other("not listed"))
    }
}

#[cfg(feature = "test-ops")]
fn build_debug_xr_options_app() -> Result<(DebugMemVfs, App), JsValue> {
    use volya_engine::core::input::{Event, Input, Key};
    use volya_engine::formats::dds::build::{PixelFormat, file as dds_file};

    let mut files = std::collections::HashMap::new();
    let mut add = |path: &str, bytes: Vec<u8>| {
        files.insert(path.to_ascii_lowercase(), bytes);
    };
    let blank_dds = |w: u32, h: u32| {
        dds_file(
            w,
            h,
            0,
            false,
            PixelFormat::FourCc(b"DXT5"),
            &vec![0; (w * h) as usize],
        )
    };

    let c = "gamedata/config/";
    add(
        &format!("{c}system.ltx"),
        String::from("[texture_desc]\nfiles = ui_common\n[evaluation]\nline1 = \"\"\nline2 = \"\"\nline3 = \"\"\n").into_bytes(),
    );
    add(&format!("{c}game.ltx"), b"[levels]\nx = 1\n".into());
    add(
        &format!("{c}default_controls.ltx"),
        b"bind quit kESCAPE\r\n".into(),
    );
    add(
        &format!("{c}localization.ltx"),
        b"[string_table]\nlanguage = rus\nfiles = ui_st_mm\n".into(),
    );
    add(
        &format!("{c}text/rus/ui_st_mm.xml"),
        b"<string_table/>".into(),
    );
    add(&format!("{c}ui/color_defs.xml"), b"<colors/>".into());
    let mut ui_common = String::from("<ui_texture><file_name>ui\\ui_common</file_name>");
    for id in ["u", "d", "b", "x"] {
        ui_common.push_str(&format!(
            "<texture id=\"{id}\" x=\"0\" y=\"0\" width=\"8\" height=\"8\"/>"
        ));
    }
    for (base, suffixes) in [
        ("ui_checker", &["e", "d", "t", "h"][..]),
        ("ui_slider_button", &["e", "d", "t", "h"][..]),
        ("ui_slider_e", &["b", "back", "e"][..]),
        ("ui_slider_d", &["b", "back", "e"][..]),
        ("ui_cb_linetext_e", &["b", "back", "e"][..]),
        ("ui_cb_linetext_h", &["b", "back", "e"][..]),
        ("ui_cb_listline", &["b", "back", "e"][..]),
        ("ui_options_string", &["b", "back", "e"][..]),
        (
            "ui_cb_listbox",
            &["lt", "t", "rt", "l", "back", "r", "lb", "b", "rb"][..],
        ),
    ] {
        for s in suffixes {
            ui_common.push_str(&format!(
                "<texture id=\"{base}_{s}\" x=\"0\" y=\"0\" width=\"8\" height=\"8\"/>"
            ));
        }
    }
    ui_common.push_str("</ui_texture>");
    add(&format!("{c}ui/ui_common.xml"), ui_common.into_bytes());
    add("gamedata/textures/ui/ui_common.dds", blank_dds(64, 64));
    let fonts: String = volya_engine::formats::text::font::UiFont::ALL
        .iter()
        .map(|f| format!("[{}]\nshader = font\ntexture = ui\\font\n", f.section()))
        .collect();
    add(&format!("{c}fonts.ltx"), fonts.into());
    let mut font_ini = "[symbol_coords]\nheight = 16\n".to_owned();
    for i in 0..256u32 {
        let (x, y) = ((i % 16) * 16, (i / 16) * 16);
        let w = if i < 32 { 0 } else { 8 };
        font_ini.push_str(&format!("{i:03} = {x}, {y}, {}, {}\n", x + w, y + 16));
    }
    add("gamedata/textures/ui/font.ini", font_ini.into());
    add("gamedata/textures/ui/font.dds", blank_dds(256, 256));
    add(
        &format!("{c}ui/ui_mm_main.xml"),
        br#"<window>
<back_movie x="148" y="0" width="876" height="400"/>
<background x="0" y="0" width="1024" height="768"/>
<fire_movie x="525" y="459" width="128" height="256"/>
<shniaga_wnd x="590" y="419" width="392" height="280">
  <buttons_region x="110" y="0" width="164" height="280" always_show_scroll="false"/>
  <shniaga x="9" y="0" width="392" height="73">
    <magnifire x="76" y="22" width="232" height="36" stretch="1"><y_offset>0</y_offset></magnifire>
    <left_grating x="0" y="4" width="55" height="67"/>
    <right_grating x="337" y="4" width="55" height="67"/>
    <left_anim x="43" y="37" width="55" height="55" alignment="c" stretch="1" heading="1"/>
    <right_anim x="340" y="37" width="55" height="55" alignment="c" stretch="1" heading="1"/>
  </shniaga>
</shniaga_wnd>
<static_version x="15" y="740" width="100" height="30"><text align="l" font="graffiti19"/></static_version>
<menu_main btn_height="30" font="graffiti22" a="255" r="0" g="0" b="0">
  <btn name="btn_new_game" caption="ui_mm_newgame"/><btn name="btn_load" caption="ui_mm_load_game"/>
  <btn name="btn_multiplayer" caption="ui_mm_multiplayer_n"/><btn name="btn_options" caption="ui_mm_options_n"/>
  <btn name="btn_credits" caption="ui_mm_credits"/><btn name="btn_quit" caption="ui_mm_quit2windows"/>
</menu_main>
<menu_new_game btn_height="30" font="graffiti22" a="255" r="0" g="0" b="0">
  <btn name="btn_novice" caption="ui_mm_novice"/><btn name="btn_new_back" caption="ui_mm_back"/>
</menu_new_game>
<menu_main_single btn_height="30" font="graffiti22" a="255" r="0" g="0" b="0">
  <btn name="btn_ret" caption="ui_mm_return_game"/><btn name="btn_options" caption="ui_mm_options_n"/>
  <btn name="btn_quit" caption="ui_mm_quit2windows"/>
</menu_main_single>
<menu_sound random="0"><menu_music>music\wasteland2</menu_music></menu_sound>
</window>"#
            .into(),
    );
    add(
        &format!("{c}ui/game_tutorials.xml"),
        br#"<window><intro_logo><global_wnd x="0" y="0" width="1024" height="768"/><play_each_item>1</play_each_item></intro_logo></window>"#
            .into(),
    );
    add(
        "gamedata/textures/ui/ui_ani_cursor.seq",
        b"19\r\nui\\ui_ani_cursor_01\r\n".into(),
    );
    add(
        "gamedata/textures/ui/ui_ani_cursor_01.dds",
        blank_dds(64, 64),
    );
    add(
        &format!("{c}ui/message_box.xml"),
        br#"<window><message_box_restart_game x="0" y="0" width="100" height="100">
<picture x="0" y="0" width="10" height="10"/>
<message_text x="0" y="0" width="10" height="10"/>
<button_ok x="0" y="0" width="10" height="10"/>
</message_box_restart_game></window>"#
            .into(),
    );
    add(
        &format!("{c}ui/scroll_bar.xml"),
        br#"<window><default height="16"><up_arrow><texture_e>u</texture_e></up_arrow>
<down_arrow><texture_e>d</texture_e></down_arrow><back_v><texture>b</texture></back_v>
<box_v><texture>x</texture></box_v></default></window>"#
            .into(),
    );
    add(
        &format!("{c}ui/ui_keybinding.xml"),
        br#"<keybingidg><group name="kb_grp"><command id="kb_fwd" exe="forward"/></group></keybingidg>"#
            .into(),
    );

    let mut opt = String::from(
        r#"<w>
<back_video x="0" y="0" width="10" height="10"/>
<background x="0" y="0" width="10" height="10"/>
<rug_video x="0" y="0" width="10" height="10"/>
<frame x="0" y="0" width="10" height="10"/>
<frame_videoadv x="0" y="0" width="10" height="10"/>
<frame_gameplay x="0" y="0" width="10" height="10"/>
<main_dialog><dialog x="0" y="0" width="560" height="460"/>
<cap_options x="0" y="0" width="10" height="10"/>
<btn_accept x="0" y="0" width="80" height="24"/>
<btn_cancel x="90" y="0" width="80" height="24"/>
<tab x="0" y="30" width="400" height="24">
<button x="0" y="0" width="80" height="24"/>
<button x="80" y="0" width="80" height="24"/>
<button x="160" y="0" width="80" height="24"/>
<button x="240" y="0" width="80" height="24"/>
</tab></main_dialog>
<tab_video>
<cap_fullscreen x="0" y="0" width="10" height="10"/>
<check_fullscreen x="0" y="20" width="32" height="23"><options_item entry="rs_fullscreen" group="mm_opt_video"/></check_fullscreen>
<cap_brightness x="0" y="0" width="10" height="10"/><track_brightness x="0" y="0" width="100" height="21"/>
<cap_contrast x="0" y="0" width="10" height="10"/><track_contrast x="0" y="0" width="100" height="21"/>
<cap_gamma x="0" y="0" width="10" height="10"/><track_gamma x="0" y="0" width="100" height="21"/>
<cap_resolution x="0" y="0" width="10" height="10"/>
<list_resolution x="0" y="50" width="160" height="23" list_length="4"><options_item entry="vid_mode" group="mm_opt_video"/></list_resolution>
<cap_preset x="0" y="0" width="10" height="10"/><list_presets x="0" y="0" width="100" height="23"/>
<cap_renderer x="0" y="0" width="10" height="10"/><list_renderer x="0" y="0" width="100" height="23"/>
<btn_advanced x="0" y="90" width="100" height="24"/>
</tab_video>
<video_adv><scroll_v x="0" y="0" width="400" height="300"/>
<btn_to_simply x="0" y="310" width="100" height="24"/>"#,
    );
    for (row, prefix, item) in [
        ("vis_dist", "track", None),
        ("geometry_lod", "track", None),
        ("detail_density", "track", None),
        ("texture_lod", "track", None),
        ("aniso", "track", None),
        (
            "ssample",
            "track",
            Some(("r__supersample", " is_integer=\"1\" step=\"1\"")),
        ),
        ("r2_sun", "check", None),
        ("r2_sun_details", "check", None),
        ("light_distance", "track", None),
        ("npc_torch", "check", None),
        ("particles_distance", "track", None),
        ("vsync", "check", Some(("rs_v_sync", ""))),
        ("60hz", "check", Some(("rs_refresh_60hz", ""))),
    ] {
        opt.push_str(&format!(
            "<cap_{row} x=\"0\" y=\"0\" width=\"10\" height=\"10\"/>"
        ));
        match item {
            Some((entry, attrs)) => opt.push_str(&format!(
                "<{prefix}_{row} x=\"0\" y=\"0\" width=\"120\" height=\"21\"{attrs}><options_item entry=\"{entry}\" group=\"mm_opt_video_adv\"/></{prefix}_{row}>"
            )),
            None => opt.push_str(&format!(
                "<{prefix}_{row} x=\"0\" y=\"0\" width=\"120\" height=\"21\"/>"
            )),
        }
    }
    opt.push_str(
        r#"</video_adv>
<tab_sound>
<cap_mastervolume x="0" y="0" width="10" height="10"/>
<cap_musicvolume x="0" y="0" width="10" height="10"/>
<check_eax x="0" y="0" width="32" height="23"/>
<track_musicvolume x="0" y="0" width="100" height="21"/>
<track_mastervolume x="0" y="0" width="100" height="21"/>
</tab_sound>
<tab_gameplay>
<cap_difficulty x="0" y="0" width="10" height="10"/>
<check_tips x="0" y="0" width="32" height="23"/>
<check_crosshair x="0" y="0" width="32" height="23"/>
<check_dyn_crosshair x="0" y="0" width="32" height="23"/>
<check_show_weapon x="0" y="0" width="32" height="23"/>
<check_dist x="0" y="0" width="32" height="23"/>
<list_difficulty x="0" y="0" width="100" height="23"/>
<btn_check_updates x="0" y="0" width="100" height="24"/>
</tab_gameplay>
<tab_controls>
<cap_mousesens x="0" y="0" width="10" height="10"/>
<cap_keyboardsetup x="0" y="0" width="10" height="10"/>
<track_mousesens x="0" y="0" width="100" height="21"/>
<check_mouseinvert x="0" y="0" width="32" height="23"/>
<key_binding x="0" y="0" width="430" height="200">
<header_1 x="0" y="0" width="100" height="20"/>
<header_2 x="229" y="0" width="100" height="20"/>
<header_3 x="330" y="0" width="100" height="20"/>
<frame x="0" y="20" width="430" height="180"/>
<scroll_view x="0" y="20" width="430" height="180" vert_interval="2">
<item_group x="0" y="0" width="200" height="18"/>
<item_key x="0" y="0" width="200" height="18"/>
</scroll_view></key_binding>
<btn_default x="0" y="210" width="100" height="24"/>
</tab_controls></w>"#,
    );
    add(&format!("{c}ui/ui_mm_opt.xml"), opt.into_bytes());

    let tree = DebugMemVfs(files);
    let xga = Resolution::new(1024, 768);
    let data = GameData::read(&tree, None, xga).map_err(error)?;
    let mut app = App::new(data).map_err(error)?;
    app.resized(xga);
    app.set_full_screen(false, true);
    app.exec("vid_mode 1024x768");
    app.exec("r__supersample 2");
    app.set_supersample(2);
    app.set_on_screen_keyboard(XR_ACTIVE.get());
    app.set_xr_ui_resolution(XR_ACTIVE.get().then(crate::gpu::xr_ui_resolution));
    app.set_xr_video_mode(XR_ACTIVE.get().then(|| XR_EYE_RESOLUTION.get()).flatten());

    let mut input = Input::new();
    let mut t = 0.0;
    let mut step_key = |k: Option<Key>| {
        if let Some(key) = k {
            input.handle(Event::Key { key, pressed: true });
            t += 16.0;
            app.update(&tree, t, &mut input, &mut Silent);
            input.end_frame();
            input.handle(Event::Key {
                key,
                pressed: false,
            });
        }
        t += 16.0;
        app.update(&tree, t, &mut input, &mut Silent);
        input.end_frame();
    };
    step_key(None);
    step_key(None);
    for _ in 0..3 {
        step_key(Some(Key::Down));
    }
    step_key(Some(Key::Enter));
    Ok((tree, app))
}

/// The `debug_xr_options` op (tests): enables (`{"on": true}`), disables
/// (`{"on": false}`), or queries (`{}`) a minimal [`App`] with `OptionsScreen`
/// open without game data, verifying `App::xr_video_mode`, `Scene` presentation
/// supersampling, and `OptionsScreen` flat display control locking across live
/// `xr_frame` / `xr_frame_multiview` frames and XR exit.
#[cfg(feature = "test-ops")]
pub fn debug_xr_options(on: Option<bool>) -> Result<serde_json::Value, JsValue> {
    DEBUG_XR_OPTIONS.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(enable) = on {
            *slot = if enable {
                Some(build_debug_xr_options_app()?)
            } else {
                None
            };
        }
        let Some((tree, app)) = slot.as_mut() else {
            return Ok(json!({ "active": false }));
        };
        let scene_res = app.xr_ui_resolution().unwrap_or_else(|| app.video_mode());
        let scene = app.scene(tree, scene_res).map_err(error)?;
        let app_state = serde_json::to_value(app.state()).unwrap_or_default();
        Ok(json!({
            "active": true,
            "xr_video_mode": app.xr_video_mode().map(|r| [r.width, r.height]),
            "scene_supersample": scene.presentation.supersample,
            "options": app_state.get("options").cloned(),
        }))
    })
}
