// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The game from launch to the title menu (docs/behavior/startup.md): the
//! logo sequence, then the title menu, a New Game's level and the menu
//! during it (docs/behavior/save-load-screens.md section 2), driven by the
//! platform's clock and input, drawing [`Scene`]s and playing sounds through
//! [`AudioOut`].
//!
//! The platform shows the splash ([`splash`]) while it loads the data
//! ([`GameData::load`]), then creates an [`App`]; the sequence starts on the
//! first [`App::update`]. When the player quits, [`App::quit_requested`]
//! turns true and the platform returns to its own interface.

use std::cell::{Ref, RefCell};
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use serde::Serialize;

use crate::audio::AudioOut;
use crate::console_window::ConsoleWindow;
use crate::core::audio::Category;
use crate::core::console::{Console, FatalReport, MemoryStatistics};
use crate::core::diagnostics;
use crate::core::dialogs::conditions::DialogFunctions;
use crate::core::display::DisplayColour;
use crate::core::file_cache;
use crate::core::input::{Action, Control, Input, Key};
use crate::core::lights::LightSettings;
use crate::core::pause::GlobalClock;
use crate::core::sound::Fatal;
use crate::core::sound::system::Listener;
use crate::core::texture_quality::{SamplerStates, TextureQuality};
use crate::core::vfs::{self, Vfs};
use crate::custom_statics::{self, CustomStatics};
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::game_log::GameLog;
use crate::hud_crosshair::HudCrosshair;
use crate::hud_warning_icons::WarningIcons;
use crate::inventory_screen::{self, InventoryScreen, InventoryState};
use crate::level::{GeometryKeeper, LevelScreen, LevelState, LevelWorld};
use crate::level_physics::PhysicsSettings;
use crate::level_sound::{LevelSounds, SoundRun};
use crate::loading_screen::{
    GAME_TYPE, Loading, LoadingScreen, LoadingScreenState, OVERLAY_FRAMES, SERVER_NEW_GAME, Stage,
    intro_due,
};
use crate::menu_screens::{Frame, MenuFrame, MenuScreens, MenuState};
use crate::pda_window::{self, PdaState, PdaWindow};
use crate::quick_info::{HintLine, QuickInfo};
use crate::render::present::Presentation;
use crate::render::world::Filtering;
use crate::save_load::FieldFont;
use crate::saved_games::{SavedGames, WriteFailure, autosave_name, save_path};
use crate::scene::{Scene, Sprite, TextureId};
use crate::script::dialogs::Event as DialogEvent;
use crate::script::entry_points::{EngineCall, GameScripts};
use crate::script::hud::{Hud, HudEvent};
use crate::script::loader::Trees;
use crate::script::simulation_objects::Creation;
use crate::script::story::Story;
use crate::scripts::Services;
use crate::startup::{MoviePlayer, MovieSequenceState, Startup};
use crate::statistics_overlay::{FrameTimes, StatisticsOverlay};
use crate::talk_window::screen::{self as talk_screen, TalkScreen, TalkScreenState};
use crate::talk_window::{IconedLine, TalkWindow};
use crate::title_menu::{Opening, TitleMenu};
use crate::trade_window::TradeWindow;
use volya_engine_formats::pe::{self, Rgba};
use volya_engine_formats::ui::Resolution;
use volya_engine_formats::ui::picture::Quad;

mod console_actions;
mod picture;
mod sequences;

use picture::PictureRequest;

/// The executable holding the splash picture, relative to the game root,
/// and the picture's bitmap resource (startup.md section 3).
pub const SPLASH_EXE: &str = "bin/XR_3DA.exe";
pub const SPLASH_BITMAP: u32 = 116;

/// The splash picture from the game root, `None` when the executable or
/// the resource is absent (nothing is shown then).
pub fn splash(root: &dyn Vfs) -> io::Result<Option<Rgba>> {
    let Ok(exe) = vfs::read(root, SPLASH_EXE) else {
        return Ok(None);
    };
    pe::resource(&exe, pe::RT_BITMAP, SPLASH_BITMAP)?
        .map(pe::decode_dib)
        .transpose()
}

/// The splash window on a black screen: the picture 1:1 in output pixels,
/// centred (section 3).
pub fn splash_scene(resolution: Resolution, size: (u32, u32)) -> Scene {
    let mut scene = Scene::new(resolution);
    let left = (resolution.width.saturating_sub(size.0) / 2) as f32 - 0.5;
    let top = (resolution.height.saturating_sub(size.1) / 2) as f32 - 0.5;
    scene.sprites.push(Sprite::picture(
        "splash",
        TextureId::Splash,
        &Quad {
            min: (left, top),
            max: (left + size.0 as f32, top + size.1 as f32),
            uv_min: (0.0, 0.0),
            uv_max: (1.0, 1.0),
            color: volya_engine_formats::ui::Color::WHITE,
        },
    ));
    scene
}

enum Phase {
    Startup(Startup),
    Menu(TitleMenu),
    /// A New Game loading (docs/behavior/loading-screen.md section 2), or
    /// a save's (sav.md 11.2).
    Loading {
        difficulty: &'static str,
        stages: NewGame,
        /// The `.sav` file a load reads, until its stages begin.
        save: Option<Vec<u8>>,
    },
    /// The level; for its first frames with the loading image over it,
    /// then with the intro over it.
    Level {
        level: Box<LevelScreen>,
        overlay: Option<Overlay>,
        intro: Intro,
        /// The menu opened during the game: the level stays loaded, paused
        /// and not drawn (save-load-screens.md section 2).
        menu: Option<Box<TitleMenu>>,
        /// The level's inventory screen (docs/behavior/inventory-screen.md;
        /// `None` only in unit tests of other screens).
        inventory: Option<Box<InventoryScreen>>,
        /// The level's PDA window (docs/behavior/pda-window.md; `None`
        /// only in unit tests of other screens).
        pda: Option<Box<PdaWindow>>,
        /// The level's talk screen
        /// (docs/behavior/talk-window-input.md; `None` only in unit tests
        /// of other screens).
        talk: Option<Box<TalkScreen>>,
        /// Items the player dropped, released from the inventory: kept
        /// until the world can place them (inventory-screen.md 5.7).
        /// TODO(#111): placed into the level near the character.
        dropped: Vec<crate::core::character::inventory::InventoryItem>,
    },
}

enum NewGame {
    /// The frame the difficulty was chosen: the last menu frame stays on
    /// screen until the first caption begins (section 2, step 2).
    Closing(Box<TitleMenu>),
    Stages(Box<Loading>),
}

/// The loading image over the running level, sound muted (section 2,
/// step 4).
struct Overlay {
    screen: LoadingScreen,
    /// Overlay frames still to draw, this one included.
    frames_left: u32,
}

impl Overlay {
    /// The first overlay frame: sound muted (section 6).
    fn new(screen: LoadingScreen, audio: &mut dyn AudioOut) -> Self {
        audio.set_master_gain(0.0);
        Self {
            screen,
            frames_left: OVERLAY_FRAMES,
        }
    }

    /// The next frame's overlay; after the last, none: the image is gone
    /// and sound un-muted (section 2, step 6).
    fn next_frame(mut self, audio: &mut dyn AudioOut) -> Option<Self> {
        self.frames_left -= 1;
        if self.frames_left == 0 {
            self.end(audio);
            return None;
        }
        Some(self)
    }

    /// Ends the overlay early (leaving the level), un-muting sound.
    fn end(self, audio: &mut dyn AudioOut) {
        audio.set_master_gain(1.0);
    }
}

/// The New Game intro `intro_game` (loading-screen.md section 7): checked
/// once per started game during the overlay frames, then played over the
/// level.
#[derive(Default)]
struct Intro {
    checked: bool,
    player: Option<MoviePlayer>,
    /// Where its image items put the cursor, until the app takes it.
    cursor: Option<[f32; 2]>,
}

impl Intro {
    /// One frame at `now`: the intro starts when due ([`intro_due`]; the
    /// level is loaded whenever this runs), then plays, each of
    /// `quit_presses` skipping a stoppable item (startup.md section 6.5).
    /// Returns whether game time is paused: the current item's
    /// `pause_state` is on. Data without `intro_game` fails when the intro
    /// is due: the original starts the sequence then (loading-screen.md 7),
    /// and a missing element is fatal.
    fn frame(
        &mut self,
        data: &GameData,
        now: u64,
        overlay_frames_left: Option<u32>,
        quit_presses: u32,
        audio: &mut dyn AudioOut,
    ) -> io::Result<bool> {
        if !self.checked
            && let Some(left) = overlay_frames_left
            && intro_due(true, left, SERVER_NEW_GAME)
        {
            self.checked = true;
            if data.intro_game.is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "game_tutorials.xml: no intro_game",
                ));
            }
            // Unmeasured (data read without its media) there is none to
            // play.
            if data.intro_game().is_some() {
                self.player = Some(MoviePlayer::new(now));
            }
        }
        let (Some(player), Some(seq)) = (self.player.as_mut(), data.intro_game()) else {
            return Ok(false);
        };
        player.update(seq, data, now, quit_presses, audio);
        self.cursor = player.take_cursor().or(self.cursor);
        if player.finished(seq) {
            // Section 2.3, step 4: then the level is visible.
            self.player = None;
            return Ok(false);
        }
        Ok(player.pauses(seq))
    }

    fn stop(&mut self, audio: &mut dyn AudioOut) {
        if let Some(p) = self.player.as_mut() {
            p.stop(audio);
        }
    }

    fn draw(&self, ctx: &mut Ctx, scene: &mut Scene) -> io::Result<()> {
        match (&self.player, ctx.data.intro_game()) {
            (Some(p), Some(seq)) => p.draw(seq, ctx, scene),
            _ => Ok(()),
        }
    }

    fn state(&self, data: &GameData, now: u64) -> Option<MovieSequenceState> {
        Some(self.player.as_ref()?.state(data.intro_game()?, now))
    }

    /// See [`MoviePlayer::current`].
    fn current<'a>(&self, data: &'a GameData) -> Option<(usize, Option<&'a str>)> {
        self.player.as_ref()?.current(data.intro_game()?)
    }
}

/// The interface sequences that play (sound-weather-ambient.md section 3.1).
#[derive(Clone, Copy, Debug, PartialEq)]
enum SequenceId {
    /// `intro_logo`.
    Logo,
    /// `intro_game`.
    Intro,
}

/// A level frame: the level, then the intro, then the loading image
/// (the intro's first frames are under the image, loading-screen.md
/// section 7). The world is drawn under the opaque loading image (which
/// brings it to the GPU and warms it up, section 2 step 4) but not under
/// the intro, whose black background hides it (our choice, to save GPU
/// time).
fn compose(
    mut scene: Scene,
    intro: &Intro,
    overlay: Option<&Overlay>,
    ctx: &mut Ctx,
) -> io::Result<Scene> {
    if let Some(world) = &mut scene.world {
        world.covered = intro.player.is_some() && overlay.is_none();
    }
    intro.draw(ctx, &mut scene)?;
    if let Some(o) = overlay {
        o.screen.draw(ctx, &mut scene)?;
    }
    Ok(scene)
}

/// Presses that skip a movie item this frame (startup.md section 6.5):
/// each press of a key bound to quit (a gamepad's east button arrives as
/// Escape); a touch counts as one (our design for touch).
fn quit_presses(data: &GameData, input: &Input) -> u32 {
    input
        .actions()
        .iter()
        .filter(|a| {
            matches!(a, Action::Press { control: Control::Key(k), .. }
                if data.quit_keys.contains(k))
        })
        .count() as u32
        + input.touch_starts()
}

/// Whether the frame has a press of a keyboard key bound to `quit`
/// (save-load-screens.md section 2).
fn quit_key_pressed(data: &GameData, input: &Input) -> bool {
    input
        .device_changes()
        .iter()
        .any(|&(c, pressed)| pressed && matches!(c, Control::Key(k) if data.quit_keys.contains(&k)))
}

/// The actions handled before a key's console line, which they never
/// execute (console-key-bindings.md section 5, rules 2 and 4).
const BEFORE_CONSOLE_LINES: [&str; 6] = [
    "pause",
    "screenshot",
    "quit",
    "console",
    "quick_save",
    "quick_load",
];

/// The actions the single-player interface takes a press of, with no
/// in-game window open, while a living player character exists
/// (console-key-bindings.md section 5, rule 3): `inventory` opens the
/// inventory screen, the others the PDA window (pda-window.md 4.1).
const INTERFACE_TAKES: [&str; 4] = ["inventory", "active_jobs", "map", "contacts"];

/// The in-game interface's own key handling (console-key-bindings.md
/// section 5, rule 3; hud-visibility.md 3.1), by key code whatever the key
/// is bound to: with neither Shift key held, numpad minus turns the
/// indicators switch off and numpad plus turns it on; with one held, they
/// do nothing. Either way the press is taken (used up), so it reaches
/// neither a console-line binding nor the player character. Nothing is
/// taken while the in-game interface does not exist.
fn interface_keys(hud: &mut Hud, input: &mut Input) {
    let Some(li) = hud.level_interface.as_mut() else {
        return;
    };
    let presses: Vec<Key> = (input.device_changes().iter())
        .filter_map(|&(c, pressed)| match c {
            Control::Key(k @ (Key::NumpadSubtract | Key::NumpadAdd)) if pressed => Some(k),
            _ => None,
        })
        .collect();
    for key in presses {
        let shift = input.device_held(Control::Key(Key::LeftShift))
            || input.device_held(Control::Key(Key::RightShift));
        if !shift {
            li.indicators = key == Key::NumpadAdd;
        }
        input.use_up_press(Control::Key(key));
    }
}

/// The keyboard's and mouse's presses reaching the level this frame
/// (console-key-bindings.md section 5), the caller having checked rule 3
/// but for the interface's actions, which take a press while `alive` (a
/// living player character exists): each press of a key with a
/// console-line binding, unless the key's action is handled before it or
/// taken, executes its line and is used up, so the player character does
/// not get it. Mouse buttons press the keys `mouse1` … `mouse8`. Returns
/// whether a line was executed.
fn run_bound_lines(console: &mut Console, input: &mut Input, alive: bool) -> bool {
    use crate::core::console::{ACTIONS, KEYS, key_index};
    let presses: Vec<Control> = input
        .device_changes()
        .iter()
        .filter_map(|&(c, pressed)| pressed.then_some(c))
        .collect();
    let mut ran = false;
    for control in presses {
        let code = match control {
            Control::Key(k) => k.code(),
            Control::Mouse(b) => KEYS[key_index(b.key_name()).expect("mouse key")].1,
            Control::Pad(_) | Control::Touch(_) => continue,
        };
        let action = console.bound_action(code).map(|a| ACTIONS[a].0);
        if action.is_some_and(|a| {
            BEFORE_CONSOLE_LINES.contains(&a) || (alive && INTERFACE_TAKES.contains(&a))
        }) {
            continue;
        }
        let Some(line) = console.console_line(code).map(str::to_owned) else {
            continue;
        };
        // As a line the programs execute: not echoed (CC 2).
        console.exec(&line);
        input.use_up_press(control);
        ran = true;
    }
    ran
}

/// One frame of `menu` and its screens.
#[allow(clippy::too_many_arguments)]
fn menu_frame(
    screens: &mut MenuScreens,
    menu: &mut TitleMenu,
    tree: &dyn Vfs,
    data: &GameData,
    assets: &mut Assets,
    console: &mut Console,
    (native, video): (Resolution, Resolution),
    now: u64,
    input: &Input,
    audio: &mut dyn AudioOut,
) -> MenuFrame {
    // The name field measures its text in its font at the size drawn at;
    // a font that cannot be created is fatal (text-and-fonts.md 2.5, 2.6).
    let field = match screens.field_font() {
        Some(font) => match assets.fonts(tree, data, video.height) {
            Ok(fonts) => Some(FieldFont {
                font: fonts.get(font).clone(),
                scale_x: video.scale().0,
            }),
            Err(e) => {
                return MenuFrame {
                    fatal: Some(e.to_string()),
                    ..Default::default()
                };
            }
        },
        None => None,
    };
    screens.update(
        menu,
        Frame {
            tree,
            data,
            console,
            native,
            video,
            now,
            input,
            audio,
            field_font: field.as_ref(),
        },
    )
}

/// The keys and buttons bound to the actions whose held keys the level
/// receives again as presses when the console closes (console-window.md
/// 3.4; `llookout` and `rlookout` are not acted on here).
fn resumed_controls(controls: &crate::controls::Controls) -> Vec<Control> {
    use crate::controls::MoveAction as A;
    [
        A::Left,
        A::Right,
        A::Up,
        A::Down,
        A::Crouch,
        A::Accel,
        A::Forward,
        A::Back,
        A::LStrafe,
        A::RStrafe,
        A::WpnFire,
    ]
    .into_iter()
    .flat_map(|a| controls.bindings.controls(a))
    .collect()
}

/// The keys the inventory screen reads, from the effective bindings
/// (inventory-screen.md 6.1).
fn inventory_keys(data: &GameData, controls: &crate::controls::Controls) -> inventory_screen::Keys {
    use crate::controls::MoveAction;
    inventory_screen::Keys {
        inventory: controls.keys(MoveAction::Inventory),
        drop: controls.keys(MoveAction::Drop),
        quit: data.quit_keys.clone(),
    }
}

/// The tasks tab's view of the scripts' story (pda-tasks.md), given to
/// `f`: the player's tasks and known articles. An objective's map spot
/// needs its location's marks (TODO(#2030)) and an article's content is
/// PD-9's (TODO(#2031)): neither is given yet.
fn with_tasks_source<R>(
    scripts: Option<&GameScripts>,
    f: impl FnOnce(Option<&pda_window::tasks::TasksSource>) -> R,
) -> R {
    let Some(scripts) = scripts else {
        return f(None);
    };
    let story = scripts.story().borrow();
    let portions = story.info_portions.as_ref().map(|p| p.borrow());
    let articles = portions.as_ref().map_or(&[][..], |p| p.articles());
    let source = pda_window::tasks::TasksSource {
        tasks: Some(&story.tasks),
        spot: &|_| None,
        articles,
        article: &|_| None,
    };
    f(Some(&source))
}

/// The tasks tab's requests applied to the scripts' story (pda-tasks.md
/// 8): the player's active task and objective.
fn apply_tasks_requests(scripts: Option<&GameScripts>, requests: Vec<pda_window::tasks::Request>) {
    let Some(scripts) = scripts else { return };
    for r in requests {
        match r {
            pda_window::tasks::Request::SetActive(active) => {
                scripts.story().borrow_mut().tasks.active = active;
            }
        }
    }
}

/// The simulation's records and the level's objects as character panels
/// read them (character-ratings.md 3.2, 3.3): from the scripts' state;
/// without scripts (unit tests) there are none.
struct ScriptRecords<'a>(Option<&'a GameScripts>);

impl crate::character_ratings::Records for ScriptRecords<'_> {
    fn has_inventory(&self, id: u16) -> bool {
        self.0.is_some_and(|s| {
            let inventories = s.objects().borrow().inventories();
            inventories.borrow().owner(id).is_some()
        })
    }

    fn record(&self, id: u16) -> Option<(volya_engine_formats::object::TraderLike, Option<f32>)> {
        let alife = self.0?.simulation().borrow();
        let record = &alife.simulation.as_ref()?.object(id)?.record;
        let trader = crate::core::character_identity::owner_trader_like(record)?;
        let health = record.object.creature().map(|c| c.health);
        Some((trader.clone(), health))
    }

    fn attitude(&self, of: u16, towards: u16) -> io::Result<Option<i32>> {
        match self.0 {
            Some(s) => (s.scripts_ref().record_attitude(of, towards)).map_err(script_error),
            None => Ok(None),
        }
    }
}

/// The keys the PDA window reads, from the effective bindings
/// (pda-window.md 4.1, 5).
fn pda_keys(data: &GameData, controls: &crate::controls::Controls) -> pda_window::Keys {
    use crate::controls::MoveAction;
    pda_window::Keys {
        actions: [
            MoveAction::ActiveJobs,
            MoveAction::Map,
            MoveAction::Contacts,
        ]
        .map(|a| controls.keys(a)),
        quit: data.quit_keys.clone(),
    }
}

/// Hands the PDA window's work to the level after a part of the frame that
/// can switch its tabs or press in them: the information portions given
/// (pda-window.md 8), the statistics tab served (pda-statistics.md 3.1, 5).
fn pda_handoff(
    tree: &dyn crate::core::vfs::Vfs,
    data: &GameData,
    level: &mut LevelScreen,
    pda: &mut PdaWindow,
) -> io::Result<()> {
    level.give_player(&pda.take_portions());
    level.serve_pda_statistics(tree, data, pda)
}

/// The scripts' dialog functions (docs/behavior/dialog-conditions.md 3,
/// 4.2) and what the trade window reads of the characters
/// ([`TradeSides`](crate::trade_window::TradeSides)), `None` without
/// scripts (unit tests), where calling a dialog function fails and nobody
/// has items.
struct ScriptFunctions<'a>(Option<&'a mut GameScripts>);

fn script_error(e: crate::script::Error) -> io::Error {
    io::Error::other(e.message)
}

impl crate::trade_window::TradeSides for ScriptFunctions<'_> {
    fn inventory(&self, id: u16) -> Option<crate::core::character::inventory::Inventory> {
        let s = self.0.as_ref()?;
        let inventories = s.objects().borrow().inventories();
        let inventories = inventories.borrow();
        inventories.owner(id).map(|o| o.inventory.clone())
    }

    fn offered(&mut self, id: u16) -> io::Result<Vec<u16>> {
        match &mut self.0 {
            Some(s) => s.scripts().trade_offered(id).map_err(script_error),
            None => Ok(Vec::new()),
        }
    }

    fn buy_listed(&mut self, id: u16, section: &str) -> io::Result<bool> {
        match &mut self.0 {
            Some(s) => s
                .scripts()
                .trade_buy_listed(id, section)
                .map_err(script_error),
            None => Ok(false),
        }
    }

    fn max_weight(&mut self, id: u16) -> io::Result<f32> {
        match &mut self.0 {
            Some(s) => s.scripts().trade_max_weight(id).map_err(script_error),
            None => Ok(0.0),
        }
    }

    /// EP 2.5, the client game's type 1 (single player).
    fn weapon_parameters(&mut self, section: &str) -> io::Result<[f32; 4]> {
        match &mut self.0 {
            Some(s) => (s.weapon_parameters(section, true))
                .map(|v| v.map(|v| v as f32))
                .map_err(script_error),
            None => Ok([0.0; 4]),
        }
    }

    fn price(
        &mut self,
        partner: u16,
        player: u16,
        item: u16,
        partner_side: bool,
    ) -> io::Result<i32> {
        match &mut self.0 {
            Some(s) => (s.scripts())
                .trade_price(partner, player, item, partner_side)
                .map_err(script_error),
            None => Ok(0),
        }
    }

    fn money(&self, id: u16) -> (u32, bool) {
        let Some(s) = self.0.as_ref() else {
            return (0, false);
        };
        let inventories = s.objects().borrow().inventories();
        let inventories = inventories.borrow();
        inventories
            .owner(id)
            .map_or((0, false), |o| (o.money, o.infinite_money))
    }

    fn hand_over(&mut self, seller: u16, buyer: u16, item: u16, price: i32) -> io::Result<()> {
        match &mut self.0 {
            Some(s) => (s.scripts())
                .trade_hand_over(seller, buyer, item, price)
                .map_err(script_error),
            None => Ok(()),
        }
    }

    fn send_money(&mut self, id: u16) -> io::Result<()> {
        match &mut self.0 {
            Some(s) => s.scripts().trade_send_money(id).map_err(script_error),
            None => Ok(()),
        }
    }

    fn raise(
        &mut self,
        receiver: u16,
        event: &crate::script::game_object::callbacks::ObjectEvent,
    ) -> io::Result<()> {
        match &mut self.0 {
            Some(s) => s.scripts().raise(receiver, event).map_err(script_error),
            None => Ok(()),
        }
    }
}

impl DialogFunctions for ScriptFunctions<'_> {
    fn call_precondition(
        &mut self,
        function: &str,
        first: u16,
        second: u16,
        texts: [&str; 3],
    ) -> io::Result<bool> {
        let Some(s) = &mut self.0 else {
            return Err(io::Error::other(format!("no scripts for {function}")));
        };
        (s.scripts()
            .call_precondition(function, first, second, texts))
        .map_err(|e| io::Error::other(e.message))
    }

    fn call_action(
        &mut self,
        function: &str,
        speaker: u16,
        listener: u16,
        dialog: &str,
        phrase: &str,
    ) -> io::Result<()> {
        let Some(s) = &mut self.0 else {
            return Err(io::Error::other(format!("no scripts for {function}")));
        };
        (s.scripts()
            .call_action(function, speaker, listener, dialog, phrase))
        .map_err(|e| io::Error::other(e.message))
    }

    /// Run through the scripts' story (`Scripts::portion_events`); without
    /// scripts (unit tests) they are dropped, as the level drops them.
    fn portion_events(&mut self, events: Vec<crate::core::info_portions::Event>) -> io::Result<()> {
        let Some(s) = &mut self.0 else {
            return Ok(());
        };
        s.scripts()
            .portion_events(events)
            .map_err(|e| io::Error::other(e.message))
    }

    fn general_goodwill(&mut self, of: u16, towards: u16) -> io::Result<i32> {
        let Some(s) = &mut self.0 else {
            return Err(io::Error::other("no scripts for general_goodwill"));
        };
        (s.scripts().general_goodwill(of, towards)).map_err(|e| io::Error::other(e.message))
    }
}

impl crate::level_talk::TalkFunctions for ScriptFunctions<'_> {
    fn take_iconed_lines(&mut self) -> Vec<IconedLine> {
        self.0
            .as_ref()
            .map_or_else(Vec::new, |s| iconed_lines(s.story()))
    }
}

/// The lines `give_talk_message` gave since the last call (script API P
/// 7.2), for the talk window.
fn iconed_lines(story: &RefCell<Story>) -> Vec<IconedLine> {
    let given = story.borrow_mut().take_talk_messages();
    given
        .into_iter()
        .map(crate::level_talk::iconed_line)
        .collect()
}

/// The talk screen's state as the scripts test it: shown, trading or not
/// (script API R 5.1, `switch_to_trade`; P 7.2, `give_talk_message`); not
/// without a screen.
fn sync_talk_flags(story: &RefCell<Story>, screen: Option<&TalkScreen>) {
    let mut story = story.borrow_mut();
    story.talk_screen_shown = screen.is_some_and(TalkScreen::is_open);
}

/// The lines the scripts gave added to the talk window's answer log
/// (talk-window.md 6.2): the scripts gave them while the talk screen was
/// shown, so they are added whatever it shows now. Without a talk screen
/// they are dropped.
fn add_iconed_lines(
    data: &GameData,
    story: &RefCell<Story>,
    screen: Option<&mut TalkScreen>,
) -> io::Result<()> {
    let lines = iconed_lines(story);
    if let Some(screen) = screen {
        for line in &lines {
            screen.window.add_iconed_line(data, line)?;
        }
    }
    Ok(())
}

/// The characters' talk sides as script API R keeps them (CH-7), borrowed
/// only for each question: the scripts' functions borrow them too; and
/// the scripts' story, which tests the talk screen's state. Without
/// scripts (unit tests) nobody talks.
struct ScriptSides(
    Option<Rc<RefCell<crate::script::game_object::GameObjects>>>,
    Option<Rc<RefCell<Story>>>,
);

impl ScriptSides {
    fn of(scripts: Option<&GameScripts>) -> Self {
        Self(
            scripts.map(|s| Rc::clone(s.objects())),
            scripts.map(|s| Rc::clone(s.story())),
        )
    }

    /// The talk screen's state given to the scripts ([`sync_talk_flags`]).
    fn sync_talk(&self, screen: Option<&TalkScreen>) {
        if let Some(story) = &self.1 {
            sync_talk_flags(story, screen);
        }
    }

    fn talk<R>(
        &self,
        id: u16,
        f: impl FnOnce(&crate::script::dialogs::talk::Talk) -> R,
    ) -> Option<R> {
        let objects = self.0.as_ref()?.borrow();
        objects.get(id)?.owner.as_ref().map(|o| f(&o.talk))
    }

    /// The scheduled updates of the characters talking (talk.md 5.1), with
    /// their health; each frame (our choice: how often is not
    /// established).
    fn scheduled_updates(&mut self) {
        let Some(objects) = &self.0 else { return };
        let talking: Vec<(u16, f32)> = (objects.borrow().iter())
            .filter(|o| o.owner.as_ref().is_some_and(|w| w.talk.talking))
            .map(|o| (o.id, o.entity.as_ref().map_or(1.0, |e| e.health)))
            .collect();
        for (id, health) in talking {
            crate::core::talk::scheduled_update(self, id, health);
        }
    }
}

impl crate::core::talk::TalkSides for ScriptSides {
    fn is_talking(&self, id: u16) -> bool {
        self.talk(id, |t| t.talking).unwrap_or(false)
    }

    fn partner(&self, id: u16) -> Option<u16> {
        self.talk(id, |t| t.partner.filter(|_| t.talking)).flatten()
    }

    fn stop_talk(&mut self, id: u16) {
        let Some(objects) = &self.0 else { return };
        if let Some(owner) = objects
            .borrow_mut()
            .get_mut(id)
            .and_then(|o| o.owner.as_mut())
        {
            owner.talk.stop();
        }
    }

    fn start_dialog(&self, id: u16) -> String {
        self.talk(id, |t| {
            volya_engine_formats::cp1251::decode(&t.start_dialog)
        })
        .unwrap_or_default()
    }
}

impl ScriptSides {
    /// Character `id`'s trade-enabled flag (script API R 5.1).
    fn trade_enabled(&self, id: u16) -> bool {
        self.talk(id, |t| t.trade_enabled).unwrap_or(false)
    }
}

/// The keys the talk screen reads, from the effective bindings
/// (talk-window-input.md 3.1, 3.2).
fn talk_keys(data: &GameData, controls: &crate::controls::Controls) -> talk_screen::Keys {
    talk_screen::Keys {
        use_keys: controls.keys(crate::controls::MoveAction::Use),
        quit: data.quit_keys.clone(),
    }
}

/// The level's in-game windows.
struct Windows<'a> {
    inventory: &'a mut Option<Box<InventoryScreen>>,
    pda: &'a mut Option<Box<PdaWindow>>,
    talk: &'a mut Option<Box<TalkScreen>>,
}

/// A talk the level started (talk-window-input.md 1.1, 7.2, 7.3; talk.md
/// 2.2): the topmost in-game window, if one is open, toggled off with its
/// own closing, then the talk screen toggled on, shown with the talk's
/// set-up (1.3), and its update run at once. Returns whether one started.
#[allow(clippy::too_many_arguments)]
fn start_talk(
    tree: &dyn Vfs,
    data: &GameData,
    level: &mut LevelScreen,
    w: Windows,
    sides: &mut ScriptSides,
    functions: &mut ScriptFunctions,
    partner: u16,
    input: &Input,
    [now, world]: [u64; 2],
    audio: &mut dyn AudioOut,
) -> io::Result<bool> {
    if w.talk.is_none() {
        return Ok(false);
    }
    let w = close_topmost(data, level, w, sides, audio);
    let screen = w.talk.as_deref_mut().expect("tested above");
    let start = level.talk_set_up(tree, data, partner, sides, functions)?;
    // trade-window.md 8.1: both sides started, each readies its trade.
    if start.is_some() {
        level.talk_ready_trades(partner);
    }
    screen.show(data, start, partner, input.cursor_ui())?;
    talk_events(level, screen, sides);
    talk_update(tree, data, level, screen, sides, functions, [now, world], 0)?;
    talk_events(level, screen, sides);
    Ok(true)
}

/// What the talk screen gave since the last call: its information
/// portions given to the player character (talk-window-input.md 6), its
/// trading started or stopped on the trades (trade-window.md 8.2, 8.3);
/// and its state given to the scripts for what they run next.
fn talk_events(level: &mut LevelScreen, screen: &mut TalkScreen, sides: &ScriptSides) {
    level.give_player(&screen.take_portions());
    for t in screen.take_trading() {
        level.talk_trading(t);
    }
    sides.sync_talk(Some(screen));
}

/// The switch to trade (trade-window.md 7.1) on message 45 or
/// `switch_to_trade`: nothing unless both speakers have trade enabled
/// (script API R 5.1); the player character's trade, its recorded partner
/// and that partner's trade must exist (7.2 item 3, fatal); then the
/// screen's switch and, for a trader partner, its trader sound stopped
/// (step 6). Nothing tests whether the talk window or the trade window is
/// shown: while trading every step runs again (7.4).
fn switch_to_trade(
    tree: &dyn Vfs,
    data: &GameData,
    level: &mut LevelScreen,
    screen: &mut TalkScreen,
    sides: &ScriptSides,
    trade: &mut dyn crate::trade_window::TradeSides,
    sounds: &mut dyn crate::core::scripted_motion_channels::ChannelSounds,
) -> io::Result<()> {
    let Some(partner) = screen.partner() else {
        return Ok(());
    };
    let player = level.player_id();
    if !(sides.trade_enabled(player) && sides.trade_enabled(partner)) {
        return Ok(());
    }
    let trades = &level.talk().trades;
    let not_made = || io::Error::other("trade for object does not init yet");
    let own = trades.get(player).ok_or_else(not_made)?;
    let (recorded, _) = (own.partner)
        .ok_or_else(|| io::Error::other("the player character's trade records no partner"))?;
    trades.get(recorded).ok_or_else(not_made)?;
    screen.switch_to_trade(data, recorded, trade)?;
    talk_events(level, screen, sides);
    let stop = crate::core::scripted_motion_channels::ChannelCall::ExternalSoundStop;
    level.motion_channel_call(tree, data, partner, &stop, sounds);
    Ok(())
}

/// The topmost in-game window, if one is open, toggled off with its own
/// closing (talk-window-input.md 1.1; script-api-in-game-interface-hud.md
/// 6.1). The windows back.
fn close_topmost<'a>(
    data: &GameData,
    level: &mut LevelScreen,
    w: Windows<'a>,
    sides: &mut ScriptSides,
    audio: &mut dyn AudioOut,
) -> Windows<'a> {
    if let Some(i) = w.inventory.as_deref_mut().filter(|i| i.is_open()) {
        i.close(data, audio);
        level.controls_mut().keys_only = None;
    } else if let Some(p) = w.pda.as_deref_mut().filter(|p| p.is_open()) {
        p.close();
        level.give_player(&p.take_portions());
        level.controls_mut().keys_only = None;
    } else if let Some(screen) = w.talk.as_deref_mut().filter(|t| t.is_open()) {
        close_talk(level, screen, sides);
        talk_events(level, screen, sides);
    }
    w
}

/// Closing the talk screen (talk-window-input.md 5): the screen, then the
/// dialog forgotten and the player character's side stopped (talk.md 5.2).
fn close_talk(level: &mut LevelScreen, screen: &mut TalkScreen, sides: &mut ScriptSides) {
    screen.close();
    level.talk_hidden(sides);
}

/// One frame of the open talk screen after its input `asked`
/// (talk-window-input.md 3.4, 4): the choice taken, the switch to trade
/// (trade-window.md 7.1), the trade button's deal (trade-transfers.md 3)
/// at `world` ms of the world clock, the death rule (inventory-screen.md 1.2 item 4),
/// then the screen's update. The information portions' mark
/// (info-portions.md 3.4 step 4, 4.2) is the scripts' story frame's
/// ([`crate::scripts::level_frame`]).
#[allow(clippy::too_many_arguments)]
fn talk_frame(
    tree: &dyn Vfs,
    data: &GameData,
    level: &mut LevelScreen,
    screen: &mut TalkScreen,
    sides: &mut ScriptSides,
    functions: &mut ScriptFunctions,
    sounds: &mut dyn crate::core::scripted_motion_channels::ChannelSounds,
    asked: talk_screen::Asked,
    [now, world]: [u64; 2],
    frame: u64,
) -> io::Result<()> {
    if asked.closed {
        level.talk_hidden(sides);
        return Ok(());
    }
    if let Some(i) = asked.choice {
        let said = level.talk_click(tree, data, i, functions)?;
        screen.say(data, &said)?;
    }
    if asked.trade {
        switch_to_trade(tree, data, level, screen, sides, functions, sounds)?;
    }
    if asked.deal {
        // trade-transfers.md 5.2: a trader partner is one whose trade's own
        // kind is 1.
        let trades = &level.talk().trades;
        let trader = (screen.trade.trades())
            .and_then(|[_, partner]| trades.get(partner))
            .is_some_and(|t| t.kind == crate::core::trade::TradeKind::Trader);
        screen.trade.deal(functions, world, trader)?;
    }
    if !level.character().is_some_and(|c| c.conditions.alive()) {
        close_talk(level, screen, sides);
        return Ok(());
    }
    talk_update(
        tree,
        data,
        level,
        screen,
        sides,
        functions,
        [now, world],
        frame,
    )
}

/// The talk screen's update (talk-window-input.md 4): closing itself
/// (4.1), the refill (4.2), the panels' refresh (talk-window.md 5) on frame
/// number `frame`, the camera's turn toward the partner (talk.md 4).
#[allow(clippy::too_many_arguments)]
fn talk_update(
    tree: &dyn Vfs,
    data: &GameData,
    level: &mut LevelScreen,
    screen: &mut TalkScreen,
    sides: &mut ScriptSides,
    functions: &mut ScriptFunctions,
    [now, world]: [u64; 2],
    frame: u64,
) -> io::Result<()> {
    let Some(partner) = screen.partner() else {
        close_talk(level, screen, sides);
        return Ok(());
    };
    if level.talk_window_closes(sides, partner, screen.special_mode()) {
        close_talk(level, screen, sides);
        return Ok(());
    }
    if screen.take_refill() {
        level.talk_mark_refill();
    }
    let (texts, said) = level.talk_refill(tree, data, functions)?;
    screen.say(data, &said)?;
    if let Some(texts) = texts {
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        screen.window.set_choices(data, &texts)?;
    }
    let player = level.character().map(|c| (c.owner.id, c.conditions.health));
    // The talk partner and, while trading, the partner the trade window
    // was set up with (trade-window.md 7.2).
    let others: Vec<(u16, Option<f32>)> = std::iter::once(partner)
        .chain(screen.trade.trades().map(|[_, r]| r))
        .map(|id| (id, level.talk_health(id)))
        .collect();
    // TODO(#279): the relation's kind and name.
    let lookup = |id: u16| {
        let health = match player {
            Some((p, h)) if p == id => Some(h),
            _ => others.iter().find(|&&(o, _)| o == id).and_then(|&(_, h)| h),
        }?;
        Some(crate::talk_window::Standing {
            relation: 1,
            relation_name: String::new(),
            health: Some(health),
        })
    };
    // trade-window.md 10: the shown children updated; while trading the
    // trade window's update turns the camera too, before the screen's own
    // turn.
    let dt = screen.frame_time(now);
    if screen.trade.is_shown() {
        screen
            .trade
            .update(data, frame, dt, world, &lookup, functions)?;
        if let Some([_, recorded]) = screen.trade.trades() {
            level.talk_turn_camera(recorded, dt);
        }
    } else {
        screen.window.update(data, frame, &lookup);
    }
    level.talk_turn_camera(partner, dt);
    Ok(())
}

/// The inventory screen's menu font at the size drawn at (its width,
/// inventory-screen.md 5.6); one that cannot be created is fatal
/// (text-and-fonts.md 2.5, 2.6).
fn menu_font(
    tree: &dyn Vfs,
    data: &GameData,
    assets: &mut Assets,
    screen: &InventoryScreen,
    video: Resolution,
) -> io::Result<FieldFont> {
    let fonts = assets.fonts(tree, data, video.height)?;
    Ok(FieldFont {
        font: fonts.get(screen.layout().menu.font).clone(),
        scale_x: video.scale().0,
    })
}

/// See [`App::level_controls`].
/// The memory figures of the latest load (console-diagnostics.md 2.4),
/// bytes: `* phase cmem` as each caption began, by its string-table id, and
/// the figures at the load's end (`* phase cmem`, *h* and *t*), once it has
/// ended; compared with the original's (docs/architecture/memory.md).
/// Beside them the file cache's: under each caption that has ended, the
/// most it held and its budget then (`file_cache`, in the captions' order).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LoadMemory {
    pub captions: Vec<(&'static str, u64)>,
    pub file_cache: Vec<(u64, u64)>,
    pub end: Option<LoadEnd>,
}

/// The file cache's figure for the window [`file_cache::mark`] ends, in
/// which the original has `open` open: the most it held and its budget.
fn file_cache_figure(open: &[(String, u64)]) -> (u64, u64) {
    let window = file_cache::mark();
    (window.most, file_cache::budget(&window, open))
}

/// [`LoadMemory`]'s figures at the load's end, bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LoadEnd {
    pub cmem: u64,
    pub crt_heap: u64,
    pub textures: u64,
    /// The game scripts' pool in use (*g*).
    pub game_lua: u64,
    /// The renderer's pool in use (*r*).
    pub render: u64,
    /// The file cache: held at the load's end, its budget then (the files
    /// the original has open to the level's end, and any being read), and
    /// the most it held since the load began.
    pub file_cache: u64,
    pub file_cache_budget: u64,
    pub file_cache_most: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LevelControls {
    pub crouch: bool,
    /// The crouch toggle engaged in the low crouch's box.
    pub low_crouch: bool,
    pub sprint: bool,
    /// The touch stick's sprint lock holds it forward.
    pub sprint_lock: bool,
    /// The touch Torch button: `None` hidden, else whether the torch is on
    /// ([`crate::torch::PlayerTorches::buttons`]).
    pub torch: Option<bool>,
    /// The touch Night vision button: `None` hidden, else whether night
    /// vision is active.
    pub night_vision: Option<bool>,
    /// The touch Use button shows: an object under the crosshair has a
    /// hint (use-action.md 2.2).
    pub usable: bool,
    /// The touch slot, Medkit and Bandage buttons
    /// ([`crate::level::LevelScreen::slot_buttons`]).
    pub slot_buttons: crate::level::SlotButtons,
}

/// [`App::device_destroyed`], with the fields it takes.
fn device_destroyed(release: &mut Option<Box<dyn FnMut()>>, console: &mut Console) {
    if let Some(release) = release {
        release();
    }
    console.device_destroyed();
}

pub struct App {
    data: GameData,
    assets: Assets,
    /// Platform time of engine clock 0, set by the first update.
    origin: Option<f64>,
    /// The engine clock at the latest update, milliseconds.
    clock: u64,
    /// `None` until the first update.
    phase: Option<Phase>,
    /// New Game loads started, the latest one's number ([`App::load`]).
    loads: u64,
    /// Why the latest new game failed to load or ended.
    error: Option<String>,
    /// A fatal error met during this update, taken by [`App::fatal`] at
    /// its end.
    failed: Option<String>,
    /// The saves written whose writes the platform has not reported, in
    /// order: the file's path in the saved-games folder and the save's
    /// name (sav.md 1.4).
    saving: Vec<(String, String)>,
    /// The game type of the latest game started in this run
    /// (loading-screen.md section 5).
    game_type: Option<&'static str>,
    /// The server options of the latest game started
    /// (steering-the-original.md 3.2): `all/single/alife/new` for a New
    /// Game, `<name>/single/alife/load` for a save's (sav.md 11.2).
    server_options: String,
    /// The game type's prefetched models, made under its first New Game's
    /// `st_prefetching_objects` and kept while the game type stays
    /// (docs/architecture/memory.md, Lifetimes).
    prefetched: Option<Arc<crate::objects::Prefetched>>,
    /// Platform time of the update that began the first caption, while
    /// loading.
    load_started: Option<f64>,
    /// Platform time the phase timer last restarted (the load or its
    /// latest caption began, console-diagnostics.md 2.4), until the
    /// loading screen finishes.
    phase_started: Option<f64>,
    /// Set with the level: when its loading began, until the next update.
    loaded_since: Option<f64>,
    /// Platform milliseconds from the first caption to the update after
    /// the level was made: every stage (one frame each at least) and the
    /// first frame drawn (which uploads the world).
    load_ms: Option<f64>,
    /// The latest load's memory figures.
    load_memory: LoadMemory,
    /// The memory figures of the latest load's end (console-diagnostics.md
    /// 2.4), until its loading image's frames are over.
    load_end_memory: Option<MemoryStatistics>,
    /// The files the original has open under the load's last caption, to
    /// the level's end: the file cache's budget at the load's end.
    load_open: Vec<(String, u64)>,
    /// The settings and bindings (docs/behavior/options-screens.md), and
    /// the pause and caption (sound-weather-ambient.md section 3.1;
    /// [`App::sync_pause`]), shared with the scripts' engine services
    /// (script API B), which the app feeds: the device's frames, resets and
    /// camera, the loading phases and the game type.
    services: Services,
    /// The menu's sub-screens and boxes, and the saved games.
    screens: MenuScreens,
    /// The screen's own size in pixels, which the resolution list offers.
    native: Resolution,
    /// The resolution drawn at: `vid_mode` as the last video restart
    /// applied it (sections 5.4, 9).
    video: Resolution,
    /// `r__supersample` as the last video restart applied it (the target is
    /// built at device creation and every reset, frame-presentation.md 1.2).
    supersample: u32,
    /// The user configuration file to store, once something asked for it.
    save: Option<Vec<u8>>,
    /// The console's generation as last applied to the game data.
    applied: u64,
    /// The sound volumes as last set.
    volumes: Option<[f32; 2]>,
    /// The sound system's voices were set from `snd_targets`.
    sound_voices_set: bool,
    /// The last frame was in a level, for the sound system.
    sound_in_level: bool,
    /// The sound system is paused for the menu over the level.
    sound_paused: bool,
    /// The running level's sounds (crate::level_sound).
    level_sounds: Option<LevelSounds>,
    /// The new-contact sound's plays asked for since the last sound frame
    /// (sound-notifications.md 4.1).
    new_contact_plays: u32,
    /// The sound rules' state kept for the whole run.
    sound_run: SoundRun,
    /// The global clock (sound-weather-ambient.md section 3.1), stopped
    /// while the pause is on.
    global_clock: GlobalClock,
    /// The interface sequence item playing at the last [`App::sync_pause`].
    pause_item: Option<(SequenceId, usize)>,
    /// The engine clock's advance since the previous update, milliseconds.
    frame_ms: u64,
    /// The console may have changed this frame.
    console_touched: bool,
    /// Alt+F4 ended the game (console-input.md section 1).
    alt_f4: bool,
    /// A console line's `quit` ended the game (steering-the-original.md 7).
    quit: bool,
    /// Releases the platform's graphics resources at exit
    /// ([`App::set_device_release`]).
    device_release: Option<Box<dyn FnMut()>>,
    /// Updates so far: the frame counter of save-picture.md 2.
    frames: u64,
    /// A save's picture waiting for its frame (save-picture.md 1, 2).
    picture: Option<PictureRequest>,
    /// The image of the frame the picture waits for, as the platform drew
    /// it ([`App::picture_frame`]): width, height, RGBA.
    picture_image: Option<(u32, u32, Vec<u8>)>,
    /// The update in which a lost pointer lock opened the menu.
    unlock_opened: Option<u64>,
    /// Whether the platform prepares a level's textures while it loads
    /// ([`App::set_prepare_textures`]).
    prepare_textures: bool,
    /// Keeps the level's own models' geometry as it loads
    /// ([`App::set_geometry_keeper`]).
    geometry_keeper: Option<GeometryKeeper>,
    /// The menu was asked for (the `quit` key, a gamepad's east button,
    /// the touch Menu button, a lost pointer lock) while the loading image
    /// covered the level: it opens once the player's controls are live
    /// (our design, #96).
    menu_asked: bool,
    /// The page is hidden: nothing runs ([`App::set_hidden`]).
    hidden: bool,
    /// The page showed again: the next update takes the engine clock on
    /// from where it stopped.
    shown: bool,
    /// The inventory screen's menu font at the size drawn at.
    menu_font: Option<(Resolution, FieldFont)>,
    /// The display colour settings and their ramp as last computed.
    ramp: Option<(DisplayColour, Option<[u16; 256]>)>,
    /// `[reduce_lod_texture_list]` (texture-quality-filtering.md 1.4).
    texture_list: Arc<[String]>,
    /// The maximum anisotropy and mip bias in force (sections 5 – 7).
    samplers: SamplerStates,
    /// Whether the page is in the browser's full screen, as it last said;
    /// `None` where it can't be ([`App::set_full_screen`]).
    page_full_screen: Option<bool>,
    /// Full screen to enter (true) or leave, asked of the page by a video
    /// restart ([`App::take_full_screen_request`]).
    full_screen_request: Option<bool>,
    /// The statistics overlay of `rs_stats` (display-mode.md part B).
    stats: StatisticsOverlay,
    /// The console window (docs/behavior/console-window.md).
    window: ConsoleWindow,
    /// The main menu was active after the previous update.
    menu_was_active: bool,
    /// The HUD's hint line's element (hud-pickup-hint.md 2.1), read when
    /// first shown and again for another layout.
    quick_info: Option<QuickInfo>,
    /// The hint line's state (hud-pickup-hint.md 2.2), one for the whole
    /// run.
    hint_line: HintLine,
    /// The in-game interface (script-api-in-game-interface-hud.md), shared
    /// with the scripts: its game interface made with each level's HUD.
    hud: Rc<RefCell<Hud>>,
    /// The HUD's crosshair (hud-crosshair.md), made with the level's HUD
    /// on its first drawing, gone with it.
    hud_crosshair: Option<HudCrosshair>,
    /// The main window's warning column (hud-warning-icons.md), made with
    /// the main window on its first update, gone with the HUD.
    warning_icons: Option<WarningIcons>,
    /// The custom statics' layout as drawn (3.4).
    custom_statics: CustomStatics,
    /// The HUD's game log (hud-game-log.md), made empty with each level.
    game_log: GameLog,
    /// The sequences scripts start (hud-tutorials.md), played over the
    /// level.
    sequences: crate::sequences::Sequences,
    /// The game's scripts, once the platform started them
    /// ([`App::start_scripts`]).
    scripts: Option<GameScripts>,
    /// The character panels' tables (character-ratings.md 2), read on
    /// first use.
    ratings: std::cell::OnceCell<crate::character_ratings::Ratings>,
    /// Active WebXR stereo head pose and per-eye asymmetric inputs
    /// (`docs/architecture/vr.md` §Stereo rendering).
    stereo_view: Option<(
        crate::render::xr::Pose,
        [crate::render::xr::StereoEyeInput; 2],
    )>,
    /// Player-configured standing VR eye height in metres (`[1.38, 2.00]`);
    /// `None` uses Marked One's `1.53 m` default (`docs/architecture/vr.md`).
    xr_eye_height: Option<f32>,
    /// Stereo XR world oversample factor (`[1.0, 2.0]`, default `1.0`) for
    /// the offscreen eye target (`docs/architecture/vr.md`).
    xr_oversample: f32,
    /// Offscreen UI target resolution (`1600 × 1200` `4:3`) while a WebXR
    /// session owns the screen (`None` uses `self.video`; `docs/architecture/vr.md`).
    xr_ui_resolution: Option<Resolution>,
}

/// The layout surface of the main menu while it asks for the
/// post-process (text-and-fonts.md 4.4, frame-presentation.md 2.5, 5.1):
/// the title menu, its New Game list and its message boxes draw into the
/// off-screen target at every `r__supersample`, so they lay out on its
/// size (the screen's at 1, unless an axis exceeds 2048). Its other screens
/// lay out on the screen (5.2).
pub fn main_menu_surface(screen: Resolution, supersample: u32) -> crate::draw::Surface {
    let (width, height) =
        crate::render::present::target_size(screen.width, screen.height, supersample);
    crate::draw::Surface {
        size: Resolution::new(width, height),
        screen,
    }
}

/// `r__supersample`, 1 … 4.
pub fn supersample(console: &Console) -> u32 {
    (console.number("r__supersample") as u32).clamp(1, 4)
}

/// At a video restart, the full screen to ask of the page: `rs_fullscreen`
/// where the page, in full screen `page` (`None`: it can't be), differs
/// (display-mode.md A.9 step 1).
fn display_mode_request(console: &Console, page: Option<bool>) -> Option<bool> {
    let wanted = console.on("rs_fullscreen");
    page.is_some_and(|on| on != wanted).then_some(wanted)
}

/// `r__geometry_lod`, `r1_ssa_lod_a` and `r1_ssa_lod_b`
/// (object-detail-level.md 1).
fn geometry_lod(console: &Console) -> [f32; 3] {
    ["r__geometry_lod", "r1_ssa_lod_a", "r1_ssa_lod_b"].map(|name| console.number(name))
}

/// What a level takes from the console before each update: the renderer's
/// light settings (dynamic-lights.md 8, glows.md 5), the size its frames
/// are drawn at (`video`, the video mode) and the target's supersampling
/// (`supersample`, as the device was last made or reset with), the view
/// distance, the geometry detail level (object-detail-level.md 1) and the
/// grass density (detail-objects.md 7), with `wind` the wind's strength,
/// the physics values (physics-world.md 2.3, 2.4) and `hud_weapon`
/// (hud-first-person-model.md 5.1).
pub fn level_settings(
    level: &mut LevelScreen,
    console: &Console,
    (video, supersample): (Resolution, u32),
    wind: f32,
) {
    let status = |name| console.status(name);
    let settings = LightSettings::from_statuses(
        status("r1_dlights").as_deref(),
        status("r1_dlights_clip").as_deref(),
        status("r2_sun_lumscale").as_deref(),
    );
    let glows = console.number("r1_glows_per_frame") as u32;
    level.set_light_settings(settings, glows);
    level.set_view_size(video);
    level.set_supersample(supersample);
    level.set_vis_distance(console.number("rs_vis_distance"));
    let [lod, a, b] = geometry_lod(console);
    level.set_geometry_lod(lod, a, b);
    level.set_detail_settings(console.number("r__detail_density"), wind);
    level.set_physics_settings(PhysicsSettings::from_console(console));
    // hud-first-person-model.md 5.1: HUD flag 0x04.
    level.set_hud_weapon(console.on("hud_weapon"));
}

/// What a frame takes from the console besides the display colour's ramp
/// (display-gamma.md, [`DisplayColour`]): the presentation of the target
/// (`supersample`, frame-presentation.md), the samplers' values in force
/// (texture-quality-filtering.md 5), the texture quality `quality` and the
/// geometry detail level; `frame_ms` is the frame's time.
pub fn frame_settings(
    scene: &mut Scene,
    console: &Console,
    supersample: u32,
    samplers: &SamplerStates,
    quality: TextureQuality,
    frame_ms: u64,
) {
    scene.presentation = Presentation {
        supersample,
        pps: pps(console),
        frame_time: frame_ms as f32 / 1000.0,
        resets: samplers.resets(),
    };
    let s = samplers.in_force();
    scene.filtering = Filtering {
        anisotropy: s.anisotropy,
        mip_bias: s.bias,
    };
    scene.texture_quality = quality;
    scene.geometry_lod = console.number("r__geometry_lod");
    scene.lmodel_lerp = lmodel_lerp(console);
}

/// `r1_lmodel_lerp` (object-projected-light.md 6).
fn lmodel_lerp(console: &Console) -> f32 {
    console.number("r1_lmodel_lerp")
}

/// `r1_pps_u` and `r1_pps_v` (frame-presentation.md 3.2).
fn pps(console: &Console) -> [f32; 2] {
    ["r1_pps_u", "r1_pps_v"].map(|name| console.number(name))
}

/// The resolution of `vid_mode`.
fn video_mode(console: &Console) -> Resolution {
    let (w, h) = console.video_mode();
    Resolution::new(w, h)
}

/// What the engine interface reports.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum AppState {
    Loaded {
        clock: u64,
    },
    Startup {
        clock: u64,
        startup: MovieSequenceState,
    },
    Menu {
        clock: u64,
        #[serde(flatten)]
        menu: Box<MenuState>,
    },
    Loading {
        clock: u64,
        difficulty: &'static str,
        /// `None` while the last menu frame shows.
        #[serde(skip_serializing_if = "Option::is_none")]
        loading: Option<LoadingScreenState>,
    },
    Level {
        clock: u64,
        level: Box<LevelState>,
        load_ms: Option<f64>,
        /// Frames the loading image still covers, this one included.
        overlay_frames: u32,
        /// The menu was asked for under the loading image and opens once
        /// the controls are live (#96).
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        menu_asked: bool,
        /// The New Game intro while it plays.
        #[serde(skip_serializing_if = "Option::is_none")]
        intro: Option<MovieSequenceState>,
        /// The menu while it is open.
        #[serde(skip_serializing_if = "Option::is_none")]
        menu: Option<Box<MenuState>>,
        /// The inventory screen while it is open.
        #[serde(skip_serializing_if = "Option::is_none")]
        inventory: Option<Box<InventoryState>>,
        /// The PDA window while it is open.
        #[serde(skip_serializing_if = "Option::is_none")]
        pda: Option<Box<PdaState>>,
        /// The talk screen while it is open.
        #[serde(skip_serializing_if = "Option::is_none")]
        talk: Option<Box<TalkScreenState>>,
        /// The active sequence (hud-tutorials.md).
        #[serde(skip_serializing_if = "Option::is_none")]
        sequence: Option<Box<crate::sequences::SequenceState>>,
        /// The HUD's hint line's text while it is shown
        /// (hud-pickup-hint.md 2.2).
        #[serde(skip_serializing_if = "Option::is_none")]
        hint_line: Option<String>,
        /// The names of the game interface's custom statics, in list order
        /// (script-api-in-game-interface-hud.md 3).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        custom_statics: Vec<String>,
        /// The level interface's indicators switch (6.1).
        indicators: bool,
    },
}

/// Whether server options `options` load a save: their fourth parameter is
/// `load` (sav.md 11.2).
fn loads_save(options: &str) -> bool {
    options.split('/').nth(3) == Some("load")
}

/// Whole milliseconds since the phase timer last restarted, restarting it
/// at `time_ms` (console-diagnostics.md 2.4).
fn phase_ms(started: &mut Option<f64>, time_ms: f64) -> u64 {
    let since = started.replace(time_ms).unwrap_or(time_ms);
    (time_ms - since).max(0.0) as u64
}

impl App {
    pub fn new(data: GameData) -> io::Result<Self> {
        TitleMenu::check(&data)?;
        let mut console = data.console();
        // The original ends at startup (console-commands.md section 5).
        if let Some(why) = console.fatal() {
            return Err(io::Error::other(why.to_owned()));
        }
        // TODO(#654): the user configuration file's actions at startup.
        console.take_actions();
        let video = video_mode(&console);
        let supersample = supersample(&console);
        let texture_list = TextureQuality::read_list(&data.system);
        // Its `[evaluation]` lines are read at device creation (B.3).
        let stats = StatisticsOverlay::new(&data.system)?;
        // The device is made once the user configuration has run (7.2).
        let samplers = SamplerStates::at_creation(&console);
        let applied = console.generation();
        let services = Services::new(console, data.system.clone());
        // The size of the frames drawn (script API B 3.2).
        {
            let device = &mut services.borrow_mut().device;
            (device.width, device.height) = (video.width, video.height);
        }
        Ok(Self {
            texture_list,
            samplers,
            page_full_screen: None,
            full_screen_request: None,
            stats,
            window: ConsoleWindow::default(),
            menu_was_active: false,
            quick_info: None,
            hint_line: HintLine::default(),
            hud: Rc::default(),
            hud_crosshair: None,
            warning_icons: None,
            custom_statics: CustomStatics::default(),
            game_log: GameLog::default(),
            sequences: crate::sequences::Sequences::new(),
            scripts: None,
            ratings: std::cell::OnceCell::new(),
            stereo_view: None,
            xr_eye_height: None,
            xr_oversample: 1.0,
            xr_ui_resolution: None,
            applied,
            services,
            screens: MenuScreens::default(),
            native: video,
            video,
            supersample,
            save: None,
            volumes: None,
            sound_voices_set: false,
            sound_in_level: false,
            sound_paused: false,
            level_sounds: None,
            new_contact_plays: 0,
            sound_run: SoundRun::default(),
            global_clock: GlobalClock::default(),
            pause_item: None,
            frame_ms: 0,
            console_touched: false,
            alt_f4: false,
            quit: false,
            device_release: None,
            frames: 0,
            picture: None,
            picture_image: None,
            unlock_opened: None,
            prepare_textures: false,
            geometry_keeper: None,
            menu_asked: false,
            hidden: false,
            shown: false,
            menu_font: None,
            ramp: None,
            data,
            assets: Assets::default(),
            origin: None,
            clock: 0,
            phase: None,
            loads: 0,
            error: None,
            failed: None,
            saving: Vec::new(),
            game_type: None,
            server_options: crate::scripts::SERVER_OPTIONS.to_owned(),
            prefetched: None,
            load_started: None,
            phase_started: None,
            loaded_since: None,
            load_ms: None,
            load_memory: LoadMemory::default(),
            load_end_memory: None,
            load_open: Vec::new(),
        })
    }

    /// Program start's startup of the game's scripts over the game's
    /// `trees` (docs/behavior/script-api-engine-entry-points.md 3.1 step
    /// 2): from now on New Games make the engine's calls into scripts
    /// ([`crate::scripts`]). A script error is the original's fatal error
    /// at startup.
    pub fn start_scripts(&mut self, trees: Rc<dyn Trees>) -> io::Result<()> {
        let scripts =
            crate::scripts::start(&self.data, trees, self.video, &self.services, &self.hud)?;
        self.scripts = Some(scripts);
        Ok(())
    }

    /// The engine's calls into scripts so far, oldest first (none before
    /// [`App::start_scripts`]).
    pub fn script_calls(&self) -> &[EngineCall] {
        self.scripts.as_ref().map_or(&[], GameScripts::calls)
    }

    /// The game's scripts, once started.
    pub fn game_scripts(&mut self) -> Option<&mut GameScripts> {
        self.scripts.as_mut()
    }

    pub fn data(&self) -> &GameData {
        &self.data
    }

    /// Whether a New Game's loading waits under `st_loading_textures`
    /// while the platform prepares the level's textures
    /// ([`App::textures_to_prepare`]; our addition, #113: a platform whose
    /// GPU lacks the textures' format transcodes them there).
    pub fn set_prepare_textures(&mut self, on: bool) {
        self.prepare_textures = on;
    }

    /// Has `keep` (the platform's renderer) keep each chunk of a New
    /// Game's own models' geometry as `st_client_spawning` makes it, so
    /// the CPU holds one at a time (docs/architecture/memory.md, #788);
    /// without it the chunks wait with the level until its world is made.
    pub fn set_geometry_keeper(&mut self, keep: Option<GeometryKeeper>) {
        self.geometry_keeper = keep;
    }

    /// The level's texture files, while the loading waits for the platform
    /// to prepare them.
    pub fn textures_to_prepare(&self) -> Option<&[String]> {
        match &self.phase {
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) => loading.textures_to_prepare(),
            _ => None,
        }
    }

    /// Whether the loading waits under `st_prefetching_objects` for the
    /// platform to make the prefetched models ([`App::prefetch_models`];
    /// with [`App::set_prepare_textures`]).
    pub fn models_to_prefetch(&self) -> bool {
        matches!(
            &self.phase,
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) if loading.models_to_prefetch()
        )
    }

    /// Makes the next prefetched models from `tree`, handing each chunk of
    /// their geometry to `keep` (the platform's renderer keeps it) as it is
    /// made; returns whether the loading waits for more
    /// ([`Loading::prefetch_models`]).
    pub fn prefetch_models(
        &mut self,
        tree: &dyn Vfs,
        keep: &mut dyn FnMut(crate::objects::GeometryChunk),
    ) -> bool {
        match &mut self.phase {
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) => loading.prefetch_models(tree, &self.data, keep),
            _ => false,
        }
    }

    /// Whether [`App::textures_to_prepare`] are the prefetched models'
    /// (under `st_prefetching_objects`), kept while the game type stays,
    /// rather than the level's.
    pub fn prefetching_textures(&self) -> bool {
        matches!(
            &self.phase,
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) if loading.prefetching_textures()
        )
    }

    /// The number of the New Game load in progress, or of the one that
    /// made the level shown; `None` without either. What the platform
    /// prepares for a load belongs to it: once this changes the load was
    /// abandoned (#262).
    pub fn load(&self) -> Option<u64> {
        match &self.phase {
            Some(Phase::Loading { .. } | Phase::Level { .. }) => Some(self.loads),
            _ => None,
        }
    }

    /// The platform has prepared [`App::textures_to_prepare`]: the loading
    /// goes on at the next update.
    pub fn textures_prepared(&mut self) {
        if let Some(Phase::Loading {
            stages: NewGame::Stages(loading),
            ..
        }) = &mut self.phase
        {
            loading.textures_prepared();
        }
    }

    /// The level's world, while the loading waits for the platform to
    /// prepare it for the GPU (with [`App::set_prepare_textures`], #184).
    pub fn world_to_prepare(&self) -> Option<&Arc<LevelWorld>> {
        match &self.phase {
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) => loading.world_to_prepare(),
            _ => None,
        }
    }

    /// The level's start view at `resolution`, while the loading waits for
    /// the platform to prepare its world ([`App::world_to_prepare`]): the
    /// platform draws it once, unseen, so the GPU's first-draw work is done
    /// under the loading image (#355, #376).
    pub fn level_to_prepare_scene(&self, resolution: Resolution) -> Option<Scene> {
        match &self.phase {
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) => Some(loading.level_to_prepare()?.scene(resolution)),
            _ => None,
        }
    }

    /// The platform has prepared [`App::world_to_prepare`]: the level shows
    /// at the next update.
    pub fn world_prepared(&mut self) {
        if let Some(Phase::Loading {
            stages: NewGame::Stages(loading),
            ..
        }) = &mut self.phase
        {
            loading.world_prepared();
        }
    }

    /// The saved-games folder as the platform found it.
    pub fn set_saved_games(&mut self, saves: SavedGames) {
        self.screens.set_saves(saves);
    }

    /// Files of the saved-games folder the player deleted since the last
    /// call, relative to the folder, for the platform to remove.
    pub fn take_deleted_saves(&mut self) -> Vec<String> {
        self.screens.take_deleted()
    }

    /// Files of the saved-games folder the game wrote since the last call,
    /// relative to the folder, with their contents, for the platform to
    /// write (replacing a file of that path), before it removes
    /// [`App::take_deleted_saves`].
    pub fn take_written_saves(&mut self) -> Vec<(String, std::rc::Rc<Vec<u8>>)> {
        self.screens.take_written()
    }

    /// The platform's write of file `path` of the saved-games folder (the
    /// earliest of [`App::take_written_saves`] not yet reported) went as
    /// `outcome` (sav.md 1.4). A save's writer logs
    /// `* Game <name>.sav is successfully saved to file '<path>'` when the
    /// file was written, and also when it could not be opened (step 6),
    /// after `!Can't write file: '<path>'. Error: '<text>'.`
    /// (console-log.md 3.9), and the game goes on; a write that failed once
    /// the file was open is fatal (step 7): the game ends at the next
    /// update. `<path>` is the file's full path in lower case.
    pub fn save_written(&mut self, path: &str, outcome: Result<(), WriteFailure>) {
        self.screens.saves_mut().written(path, &outcome);
        let Some(i) = self.saving.iter().position(|(p, _)| p == path) else {
            return;
        };
        let (_, name) = self.saving.remove(i);
        let full = format!("{}{path}", self.screens.saves().folder()).to_lowercase();
        let mut console = self.services.console_mut();
        let log = console.log_mut();
        match outcome {
            Ok(()) => {}
            Err(WriteFailure::Open(text)) => log.cannot_write(&full, &text),
            Err(WriteFailure::Write(text)) => {
                // TODO(#1012): reported as a failed check with this
                // message and the error as its argument (console-log.md
                // 3.8, 3.9).
                self.failed.get_or_insert(format!(
                    "Can't write mem block to file. Disk maybe full. {text}"
                ));
                return;
            }
        }
        log.message(&format!(
            "* Game {name}.sav is successfully saved to file '{full}'"
        ));
    }

    /// The periodic automatic save of this frame (autosave-timing.md 2.4
    /// step 3): asked for by the schedule's check in the level's update,
    /// it is written as `<user>_autosave` by the writer of every save
    /// (sav.md 1.1, 1.4; [`App::write_game`]); then its picture is
    /// requested (save-picture.md 1, [`App::request_picture`]); then the
    /// Quick use's message (docs/behavior/active-slot.md 9 step 5): the
    /// game interface's single `item_used` static, its text `st_item_used`,
    /// `: ` and the item's name (its section's `inv_name`, translated;
    /// missing, it is fatal, ltx-config.md 11), shown until 3 global
    /// seconds from now.
    fn quick_use_messages(&mut self) {
        let Some(Phase::Level { level, .. }) = &mut self.phase else {
            return;
        };
        let used = level.take_quick_used();
        let seconds = self.global_clock.now() as f32 / 1000.0;
        for item in used {
            let name = match self.data.system.read(&item.config.section, "inv_name") {
                Ok(v) => crate::core::config::value::unquote(v).trim(),
                Err(e) => {
                    self.failed.get_or_insert(e.to_string());
                    return;
                }
            };
            let strings = &self.data.strings;
            let text = format!(
                "{}: {}",
                strings.get(custom_statics::ITEM_USED_TEXT),
                strings.get(name)
            );
            let end = seconds + custom_statics::ITEM_USED_SECONDS;
            let hud = &mut self.hud.borrow_mut();
            custom_statics::add(hud, custom_statics::ITEM_USED, true, text, end);
        }
    }

    /// HUD message `autosave`, "Автосохранение...", is added to show until
    /// 3.0 s of the world clock after the check (save-load-screens.md 10).
    /// Then the game
    /// interface's update of its custom statics at the frame's global
    /// seconds (script-api-in-game-interface-hud.md 3.4).
    fn autosave_frame(&mut self) {
        let Some(Phase::Level { level, .. }) = &mut self.phase else {
            return;
        };
        let seconds = self.global_clock.now() as f32 / 1000.0;
        if level.take_autosave_request() {
            let name = autosave_name();
            self.write_game(name.clone());
            self.request_picture(&name);
            let text = self
                .data
                .strings
                .get(custom_statics::AUTOSAVE_TEXT)
                .to_owned();
            let end = seconds + custom_statics::SAVE_MESSAGE_SECONDS;
            let hud = &mut self.hud.borrow_mut();
            custom_statics::add(hud, custom_statics::AUTOSAVE, false, text, end);
        }
        self.hud.borrow_mut().frame(seconds);
    }

    /// What the in-game interface asked of the engine this frame
    /// (script-api-in-game-interface-hud.md): `level.hide_indicators()`
    /// closes the single-player game's topmost window when it is the
    /// inventory, PDA or talk window (6.1).
    fn hud_events(&mut self, audio: &mut dyn AudioOut) {
        let events = self.hud.borrow_mut().take_events();
        for event in events {
            match event {
                HudEvent::CloseGameWindows => {
                    let Some(Phase::Level {
                        level,
                        inventory,
                        pda,
                        talk,
                        ..
                    }) = &mut self.phase
                    else {
                        continue;
                    };
                    let mut sides = ScriptSides::of(self.scripts.as_ref());
                    let windows = Windows {
                        inventory,
                        pda,
                        talk,
                    };
                    close_topmost(&self.data, level, windows, &mut sides, audio);
                }
                // TODO(#1530): a script window started over the level stops
                // the player and its fire and zoom (5.2 step 7).
                HudEvent::MenuStarted => {}
            }
        }
    }

    /// The saved-games folder as the game sees it.
    pub fn saved_games(&self) -> &SavedGames {
        self.screens.saves()
    }

    /// How the menu opens now (title-menu.md section 4.1).
    fn opening(&self, in_game: bool) -> Opening {
        let console = self.services.console();
        Opening {
            in_game,
            last_save: self.screens.saves().last_save_valid(console.last_save()),
        }
    }

    /// The engine clock, milliseconds.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// One frame at platform time `time_ms` with this frame's `input`,
    /// whose cursor the UI sequences' image items place (title-menu.md
    /// section 7). Loading a level reads from `tree`.
    pub fn update(
        &mut self,
        tree: &dyn Vfs,
        time_ms: f64,
        input: &mut Input,
        audio: &mut dyn AudioOut,
    ) {
        if self.hidden {
            return;
        }
        // The gamepad drives the game's cursor where it shows (#835), before
        // the screens read the frame.
        let targets = self.cursor_targets();
        input.pad_cursor_frame(time_ms, &targets, !self.pda_map_shown());
        self.update_phase(tree, time_ms, input, audio);
        self.quick_use_messages();
        self.autosave_frame();
        // The level's camera applies its values to the device scripts see,
        // once a frame (script API B 3.2), before the scripts' frame.
        if let Some(Phase::Level { level, .. }) = &self.phase {
            let (w, h) = (self.video.width, self.video.height);
            let camera = crate::scripts::device_camera(&level.camera().view, w, h);
            self.services.borrow_mut().device.apply_camera(camera);
        }
        self.follow_menu();
        self.alt_f4(input);
        // A line the console executed ended the program (an unknown key
        // name, console-key-bindings.md section 2).
        if let Some(why) = self.services.console_mut().take_fatal() {
            self.failed.get_or_insert(why);
        }
        self.run_console_actions(input, audio);
        // The level's own gives' log lines, before the scripts' story takes
        // what the portions left (script API P).
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            for line in level.take_portion_log() {
                self.services.console_mut().log_mut().message(&line);
            }
            // The level's own lines (throwing-hands.md 6.2).
            for line in level.take_log() {
                self.services.console_mut().log_mut().message(&line);
            }
        }
        // The scripts' objects and story follow the level's frame (script
        // APIs M, P); a script error ends the game.
        if matches!(self.phase, Some(Phase::Level { .. })) && self.scripts.is_some() {
            tracing::info_span!("engine.scripts").in_scope(|| {
                // The talk screen's state as the scripts test it.
                if let (Some(Phase::Level { talk, .. }), Some(scripts)) =
                    (&self.phase, &self.scripts)
                {
                    sync_talk_flags(scripts.story(), talk.as_deref());
                }
                if let (Some(Phase::Level { level, .. }), Some(scripts)) =
                    (&mut self.phase, &mut self.scripts)
                    && let Err(e) = crate::scripts::level_frame(
                        scripts,
                        level,
                        tree,
                        &self.data,
                        self.clock,
                        self.services.paused(),
                    )
                {
                    self.failed.get_or_insert(e.message);
                }
                // The stalkers' motions (stalker-motions.md 3.2).
                if let (Some(Phase::Level { level, .. }), Some(scripts)) =
                    (&mut self.phase, &mut self.scripts)
                    && let Err(e) = crate::scripts::stalker_motions_frame(
                        scripts,
                        level,
                        tree,
                        &self.data,
                        self.services.paused(),
                    )
                {
                    self.failed.get_or_insert(e.message);
                }
                // The monsters' movement and motions (monster-movement.md 5).
                if let (Some(Phase::Level { level, .. }), Some(scripts)) =
                    (&mut self.phase, &mut self.scripts)
                    && let Err(e) = crate::scripts::monsters_frame(
                        scripts,
                        level,
                        tree,
                        &self.data,
                        self.services.paused(),
                    )
                {
                    self.failed.get_or_insert(e.message);
                }
                // The traders' motion channels follow, their check after the level
                // update (scripted-motion-channels.md 4.1).
                if let (Some(Phase::Level { level, .. }), Some(scripts)) =
                    (&mut self.phase, &mut self.scripts)
                {
                    let mut sounds = crate::core::scripted_motion_channels::SystemSounds {
                        system: audio.sounds(),
                        tree,
                        aliases: &self.data.aliases,
                    };
                    let frame = crate::scripts::motion_channels_frame(
                        scripts,
                        level,
                        tree,
                        &self.data,
                        &mut sounds,
                    );
                    if let Err(e) = frame {
                        self.failed.get_or_insert(e.message);
                    }
                }
            });
        }
        self.sequences_frame(tree, input, audio);
        self.pda_tasks_frame();
        self.hud_events(audio);
        // The lines the scripts gave the talk window outside its talk's
        // dialogs, which add theirs in order (talk-window.md 6.2).
        if let (Some(Phase::Level { talk, .. }), Some(scripts)) = (&mut self.phase, &self.scripts)
            && let Err(e) = add_iconed_lines(&self.data, scripts.story(), talk.as_deref_mut())
        {
            self.failed.get_or_insert(e.to_string());
        }
        // The scripts' `show()` and `hide()` (script API B 2.4).
        self.services.apply_console_window(&mut self.window);
        // hud-game-log.md 3.1 step 3: the news delivered makes its line in
        // the HUD's log; game-news.md 2.2 step 4, pda-diary.md 6.1: it and
        // the articles received mark the PDA's tabs.
        if let Some(Phase::Level { level, pda, .. }) = &mut self.phase {
            for item in level.take_news_lines() {
                self.game_log.deliver(item);
                if let Some(p) = pda {
                    p.news_added();
                }
            }
            for article_type in level.take_articles_received() {
                if let Some(p) = pda {
                    p.article_received(article_type.as_deref());
                }
            }
        }
        // sound-notifications.md 4: the player's PDAs' reports to the
        // player's character, in a single-player game (the game type is
        // always `single`, loading_screen::GAME_TYPE). A new contact
        // notifies the HUD, which plays the new-contact sound when the
        // contact was alive (4.1); a contact gone plays nothing (4.2). Each
        // sets the contacts tab's reload mark (pda-contacts.md 4.1).
        // TODO(#179): the HUD's PDA indicators' time the notification sets.
        if let Some(Phase::Level { level, pda, .. }) = &mut self.phase {
            for report in level.take_contact_reports() {
                if let crate::core::pda::Report::New { alive: true, .. } = report {
                    self.new_contact_plays += 1;
                }
                if let Some(window) = pda {
                    window.contacts_changed();
                }
            }
        }
        // A fatal error the level met, or a placed effect's group
        // (particle-groups.md 2.3): the game ends with it.
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            let effects = level.effects().and_then(|e| e.fatal()).map(str::to_owned);
            if let Some(error) = level.take_fatal().or(effects) {
                self.failed.get_or_insert(error);
            }
        }
        self.sync_pause();
        let failed = match self.failed.take() {
            Some(error) => Some(error),
            None => self.sound_frame(tree, audio).err().map(|f| f.to_string()),
        };
        if let Some(error) = failed {
            self.fatal(tree, error, input, audio);
        }
        // The frame's end for the device scripts see (script API B 3.4):
        // its precache phase counts down; the app draws its own loading
        // image over the level's first frames.
        self.services.borrow_mut().device.end_frame();
        input.set_pad_cursor(self.cursor_shown() && !self.screens.typing());
    }

    /// The sequences' part of a frame (hud-tutorials.md 2.1, 2.2), after
    /// the level's and the scripts': those the scripts started since
    /// start, then the frame step. Leaving the level ends them (2.6, the
    /// in-game interface reset). An error is fatal.
    fn sequences_frame(&mut self, tree: &dyn Vfs, input: &mut Input, audio: &mut dyn AudioOut) {
        let now = self.clock;
        let Some(Phase::Level {
            level,
            inventory,
            pda,
            talk,
            ..
        }) = &mut self.phase
        else {
            self.sequences.reset(audio);
            return;
        };
        let starts = level.take_sequences();
        let mut host =
            sequences::AppHost::new(&self.services, self.scripts.as_mut(), input.cursor_ui());
        host.level = true;
        host.others_open = inventory.as_deref().is_some_and(|i| i.is_open())
            || talk.as_deref().is_some_and(|t| t.is_open());
        host.pda = pda.as_deref_mut();
        let mut result = Ok(());
        for name in starts {
            let started = self
                .sequences
                .start(&name, tree, &self.data, now, audio, &mut host);
            if let Err(e) = started {
                result = Err(e.to_string());
                break;
            }
        }
        if result.is_ok() {
            result = self.sequences.frame(&self.data, now, audio, &mut host);
        }
        let (cursor, pauses) = (host.cursor, std::mem::take(&mut host.sound_pauses));
        drop(host);
        if let Some(pda) = pda.as_deref_mut()
            && let Err(e) = pda_handoff(tree, &self.data, level, pda)
        {
            self.failed.get_or_insert(e.to_string());
        }
        sequences::apply(cursor, &pauses, input, audio);
        if let Err(e) = result {
            self.failed.get_or_insert(e);
        }
    }

    /// The PDA's part of a frame after the scripts' and the sequences':
    /// the story's changed mark (pda-window.md 2.4, pda-tasks.md 3.1 item
    /// 3), then the tasks tab's list filled again if this frame showed it
    /// (3.1 item 1), before the drawing.
    fn pda_tasks_frame(&mut self) {
        let Some(Phase::Level { level, pda, .. }) = &mut self.phase else {
            return;
        };
        let Some(pda) = pda.as_deref_mut() else {
            return;
        };
        if level.take_pda_changed() {
            pda.tasks_changed();
        }
        let data = &self.data;
        with_tasks_source(self.scripts.as_ref(), |tasks| pda.settle_tasks(data, tasks));
        if let Some(e) = pda.take_fatal() {
            self.failed.get_or_insert(e);
        }
    }

    /// The clickable elements of the screen showing the game's cursor, UI
    /// rectangles (x, y, width, height): the gamepad cursor slows over them
    /// (#835).
    fn cursor_targets(&self) -> Vec<[f32; 4]> {
        match &self.phase {
            Some(Phase::Menu(menu)) => self.screens.cursor_targets(menu, &self.data),
            Some(Phase::Level {
                menu: Some(menu), ..
            }) => self.screens.cursor_targets(menu, &self.data),
            Some(Phase::Level {
                inventory: Some(i), ..
            }) if i.is_open() => crate::dialog::cursor_targets(&i.cursor_targets()),
            Some(Phase::Level { pda: Some(p), .. }) if p.is_open() => {
                crate::dialog::cursor_targets(&p.cursor_targets())
            }
            Some(Phase::Level { talk: Some(t), .. }) if t.is_open() => {
                crate::dialog::cursor_targets(&t.cursor_targets())
            }
            _ => Vec::new(),
        }
    }

    /// Whether the PDA's map tab shows under nothing else: it takes the
    /// gamepad's right stick (pda-map.md, our design).
    fn pda_map_shown(&self) -> bool {
        matches!(&self.phase, Some(Phase::Level { pda: Some(p), menu: None, .. }) if p.map_shown())
    }

    /// The console as the main menu opens and closes (console-window.md
    /// sections 1, 2): the menu remembers it and closes it, and opens it
    /// again as it closes; a level starting closes it.
    fn follow_menu(&mut self) {
        let active = matches!(
            self.phase,
            Some(Phase::Menu(_)) | Some(Phase::Level { menu: Some(_), .. })
        );
        if matches!(self.phase, Some(Phase::Loading { .. })) {
            self.window.level_started();
        } else if active && !self.menu_was_active {
            self.window.menu_opened();
        } else if !active && self.menu_was_active {
            self.window.menu_closed(&mut self.services.console_mut());
        }
        self.menu_was_active = active;
    }

    /// The input system's own rule, whichever part has input
    /// (console-input.md section 1): with F4 and either Alt key down after
    /// the frame's events, the program quits as after `quit` (a normal
    /// exit: the log file and the configuration file are written), once.
    fn alt_f4(&mut self, input: &Input) {
        let down = |k| input.device_held(Control::Key(k));
        if self.alt_f4 || !down(Key::F4) || !(down(Key::LeftAlt) || down(Key::RightAlt)) {
            return;
        }
        self.alt_f4 = true;
        self.device_destroyed();
        self.services.console_mut().log_mut().save();
        self.save = Some(self.services.console().save());
    }

    /// A fatal error during play (as sound-ogg-params.md section 5 makes a
    /// sound file that cannot be opened, or inventory-screen.md 3.2 an item
    /// with no room in its list): the game ends, as when loading fails, and
    /// the title menu opens saying why. Never recovered from.
    fn fatal(&mut self, tree: &dyn Vfs, error: String, input: &Input, audio: &mut dyn AudioOut) {
        // The title menu that already says why fails again (drawing it):
        // it stays, not opened anew each frame.
        if matches!(self.phase, Some(Phase::Menu(_))) && self.error.as_ref() == Some(&error) {
            return;
        }
        // The game's log carries the report: the trace only says how the
        // game ended (docs/architecture/diagnostics.md).
        diagnostics::end("fatal", "");
        // The report, a fatal message's, is written to the log, then the
        // log file (console-log.md 3.3, 3.8); a browser has no stack trace
        // of the game to add (#646). The end through the unhandled
        // exception (3.10) adds no stack trace or system error after a
        // report, and writes the file once more.
        {
            let mut console = self.services.console_mut();
            let log = console.log_mut();
            let argument = [error.as_str()];
            log.fatal(&FatalReport::message(
                &argument,
                "App::fatal",
                file!(),
                line!() as i32,
            ));
            log.save();
        }
        self.error = Some(error);
        if let Some(Phase::Loading { .. }) = &self.phase {
            crate::scripts::load_ended(&self.services);
        }
        let now = self.clock;
        let title = self.opening(false);
        if let Some(Phase::Level {
            menu,
            intro,
            overlay,
            ..
        }) = &mut self.phase
        {
            if let Some(m) = menu {
                m.stop(audio);
            }
            intro.stop(audio);
            if let Some(o) = overlay.take() {
                o.end(audio);
            }
        }
        self.phase = Some(Phase::Menu(TitleMenu::open(
            &self.data, now, input, audio, title,
        )));
        // The original program ends here, and the HUD's game log with it
        // (hud-game-log.md 2.4).
        self.game_log = GameLog::default();
        self.screens.menu_opened();
        self.sync_pause();
        // The level's sounds go as when the level is left.
        let _ = self.sound_frame(tree, audio);
    }

    /// The events of the pause's table (sound-weather-ambient.md section
    /// 3.1) that this frame's state shows: an interface sequence's item
    /// ending or starting (the logo sequence, the New Game intro), then the
    /// main menu opening or closing (on the title screen, or over a level;
    /// it closes as a New Game starts, before the level is loaded). In this
    /// order, so the menu that opens as the logos end finds the pause off.
    /// Our logo player moves from one item to the next, and from the last
    /// to the menu, within one update, so no unpaused frame passes between
    /// them (TODO(#335): the spec leaves those frames open). The input
    /// focus is [`App::set_hidden`]'s; the table's other events are
    /// TODO(#334).
    fn sync_pause(&mut self) {
        let data = &self.data;
        let (item, menu) = match &self.phase {
            Some(Phase::Startup(s)) => (s.current(data).map(|c| (SequenceId::Logo, c)), false),
            Some(Phase::Menu(_)) => (None, true),
            Some(Phase::Level { intro, menu, .. }) => (
                intro.current(data).map(|c| (SequenceId::Intro, c)),
                menu.is_some(),
            ),
            Some(Phase::Loading { .. }) | None => (None, false),
        };
        let key = item.map(|(id, (i, _))| (id, i));
        if key != self.pause_item {
            if self.pause_item.is_some() {
                self.services.pause_mut().item_ended();
            }
            if let Some((_, (_, state))) = item {
                self.services.pause_mut().item_started(state);
            }
            self.pause_item = key;
        }
        self.services.pause_mut().main_menu(menu);
    }

    /// What the sound system takes from this frame
    /// (docs/behavior/sound-positional.md): its voices (`snd_targets`) once
    /// the settings are read; the listener, the level's camera; a pause
    /// while the menu is open over the level (section 4.5); every sound
    /// stopped when the level is left (section 4.4). The level's own sounds
    /// (crate::level_sound) are created once the level runs and the sound
    /// system exists, and their rules run on the level's frames while the
    /// pause is off, on the global clock (sound-weather-ambient.md section
    /// 3.1). The platform runs the sound system's update. A fatal error of
    /// theirs is returned.
    fn sound_frame(&mut self, tree: &dyn Vfs, audio: &mut dyn AudioOut) -> Result<(), Fatal> {
        let paused = self.services.paused();
        self.sound_run
            .frame_time(self.frame_ms as f32 / 1000.0, paused);
        // The player's body sound events of this frame (S17 3, 6), taken
        // with or without audio output.
        let body_events = match &mut self.phase {
            Some(Phase::Level { level, .. }) => level.take_body_events(),
            _ => Vec::new(),
        };
        let Some(sounds) = audio.sounds() else {
            self.new_contact_plays = 0;
            // No sound system: the scripts' sounds play nothing (script API
            // T, as with the sound system disabled).
            if let Some(scripts) = &self.scripts {
                scripts.sounds().borrow_mut().frame_without_system();
            }
            return Ok(());
        };
        if !self.sound_voices_set {
            self.sound_voices_set = true;
            if let Some(voices) = self
                .services
                .console()
                .status("snd_targets")
                .and_then(|v| v.trim().parse::<usize>().ok())
            {
                sounds.restart(voices);
            }
        }
        let mut fatal = None;
        let (in_level, menu_open) = match &mut self.phase {
            Some(Phase::Level {
                level,
                menu,
                overlay,
                ..
            }) => {
                let v = level.camera().view;
                sounds.set_listener(Listener {
                    position: v.eye,
                    direction: v.direction,
                    up: v.up,
                });
                let mut created_now = false;
                if let Some(data) = level.take_sound_data() {
                    match LevelSounds::create(sounds, tree, &self.data.aliases, &data) {
                        Ok(created) => {
                            sounds.occlusion_mut().level = Some(level.shared_collision());
                            self.level_sounds = Some(created);
                            created_now = true;
                        }
                        Err(e) => fatal = Some(e),
                    }
                }
                // The zones' idle sounds (S15 3): those of zones that came
                // online since are created; created this frame, the sounds
                // play as the zones stand, else as this frame changed them.
                if let Some(level_sounds) = &mut self.level_sounds {
                    let added = if level.zones().zones().len() > level_sounds.zones.len() {
                        let names = level.zone_sound_names();
                        let dir = level.world().dir.clone();
                        level_sounds.add_zones(sounds, tree, &self.data.aliases, &dir, &names)
                    } else {
                        Ok(())
                    };
                    if let Err(e) = added {
                        fatal = Some(e);
                    } else if created_now {
                        level_sounds.zone_events(sounds, &level.zone_sounds_playing());
                    } else {
                        level_sounds.zone_events(sounds, level.zone_sound_events());
                    }
                }
                if !paused {
                    let now = self.global_clock.now();
                    let (inputs, mut particles) = level.sound_frame_parts();
                    if let Some(level_sounds) = &mut self.level_sounds
                        && let Err(e) = self.sound_run.frame(
                            sounds,
                            level_sounds,
                            &inputs,
                            now,
                            overlay.is_some(),
                            &mut particles,
                        )
                    {
                        fatal = Some(e);
                    }
                    // The player's steps of this frame (S11) on the global
                    // clock, which is the step clock (S11 3.1), played
                    // independently (4.3).
                    if let Err(e) = level.footsteps_frame(now as u32) {
                        fatal = Some(e);
                    } else if let (Some(level_sounds), Some(f)) =
                        (&self.level_sounds, level.footsteps())
                    {
                        for step in f.sounds() {
                            level_sounds.pairs.play(sounds, step);
                        }
                    }
                }
                // The collide sounds the contacts of this frame's steps
                // started (collision-damage.md 2.3).
                let contact_sounds = level.take_contact_sounds();
                if let Some(level_sounds) = &self.level_sounds {
                    for sound in &contact_sounds {
                        level_sounds.pairs.play_collide(sounds, sound);
                    }
                }
                // The collide sounds of the bullets' contacts handed over
                // this frame (bullet-impacts.md 4.5).
                let impact_sounds = level.take_impact_sounds();
                if let Some(level_sounds) = &self.level_sounds {
                    for sound in &impact_sounds {
                        level_sounds.pairs.play_impact(sounds, sound);
                    }
                }
                // The torches' night-vision sounds of this frame (torch.md
                // 14), made by its update.
                for sound in level.take_torch_sounds() {
                    if let Some(level_sounds) = &mut self.level_sounds
                        && let Err(e) = level_sounds.torch(
                            sounds,
                            tree,
                            &self.data.aliases,
                            sound,
                            level.torches().night_vision(sound.torch),
                        )
                    {
                        fatal = Some(e);
                    }
                }
                // The detectors' ticks and stops of this frame
                // (sound-detector.md 3, 6), made by its update.
                for sound in level.take_detector_sounds() {
                    if let Some(level_sounds) = &mut self.level_sounds
                        && let Err(e) = level_sounds.detector(
                            sounds,
                            tree,
                            &self.data.aliases,
                            sound,
                            level.detectors().section(sound.detector),
                        )
                    {
                        fatal = Some(e);
                    }
                }
                // The binoculars' found sounds (hud-binocular-frames.md 2,
                // 4.2): made and discarded with their frame sets.
                // The new-contact sound (sound-notifications.md 4.1), each
                // play cutting off the one before.
                let plays = std::mem::take(&mut self.new_contact_plays);
                if let Some(level_sounds) = &self.level_sounds {
                    for _ in 0..plays {
                        level_sounds.new_contact(sounds);
                    }
                }
                let found = level.take_found_sounds();
                if let Some(level_sounds) = &mut self.level_sounds
                    && let Err(e) =
                        level_sounds.found_sounds(sounds, tree, &self.data.aliases, &found)
                {
                    fatal = Some(e);
                }
                // What the scripts' sounds asked this frame (script API T),
                // `$level$` at the level's directory; their emitters that
                // ended are forgotten.
                if let Some(scripts) = &self.scripts {
                    let mut script_sounds = scripts.sounds().borrow_mut();
                    let dir = &level.world().dir;
                    if script_sounds.level_dir.as_ref() != Some(dir) {
                        script_sounds.level_dir = Some(dir.clone());
                    }
                    if let Err(e) = script_sounds.frame(sounds, tree, &self.data.aliases) {
                        fatal = Some(e);
                    }
                }
                // The player's body sounds (S17) on the global clock: the
                // hits' and death's sounds as they came; the per-update
                // sounds and the shock's per-frame update while the pause
                // is off; the shock's camera effects every frame.
                if let Some(body) = (self.level_sounds.as_mut()).and_then(|l| l.body.as_mut()) {
                    let now = self.global_clock.now();
                    let seconds = now as f32 / 1000.0;
                    for event in body_events {
                        body.event(sounds, event, seconds);
                    }
                    if !paused {
                        let state = level.body_state();
                        body.update(sounds, state);
                        body.frame_at(sounds, now, state.alive);
                    }
                    body.camera_effects(seconds, self.sound_run.thunder.frame_time);
                }
                (true, menu.is_some())
            }
            _ => (false, false),
        };
        if self.sound_in_level && !in_level {
            sounds.stop_all();
            if let Some(level_sounds) = self.level_sounds.take() {
                level_sounds.discard(sounds);
            }
            self.sound_run.level_left();
            if let Some(scripts) = &self.scripts {
                scripts.sounds().borrow_mut().level_left(sounds);
            }
        }
        self.sound_in_level = in_level;
        if menu_open != self.sound_paused {
            if menu_open {
                sounds.pause();
            } else {
                sounds.resume();
            }
            self.sound_paused = menu_open;
        }
        fatal.map_or(Ok(()), Err)
    }

    fn update_phase(
        &mut self,
        tree: &dyn Vfs,
        time_ms: f64,
        input: &mut Input,
        audio: &mut dyn AudioOut,
    ) {
        if self.hidden {
            return;
        }
        self.frames += 1;
        // A save's picture, before the frame is drawn (save-picture.md 2).
        self.capture_picture();
        // The filtering variables executed since (6.1).
        self.samplers.follow(&self.services.console());
        if let Some(at) = self.loaded_since.take() {
            self.load_ms = Some(time_ms - at);
            let level = match &self.phase {
                Some(Phase::Level { level, .. }) => level.world().name.as_str(),
                _ => "",
            };
            tracing::info!(level, load_ms = time_ms - at, "level made");
        }
        if std::mem::take(&mut self.shown) {
            // The hidden time never reaches the engine clock: this frame's
            // delta is zero (our design, #93).
            self.origin = Some(time_ms - self.clock as f64);
        }
        let origin = *self.origin.get_or_insert(time_ms);
        let previous = self.clock;
        self.clock = self.clock.max((time_ms - origin).max(0.0) as u64);
        self.frame_ms = self.clock - previous;
        // The global clock at the frame's start, the pause as the previous
        // frame left it (sound-weather-ambient.md section 3.1). The engine
        // clock starts at the first update and leaves out the hidden page's
        // time, during which the pause is on anyway (focus loss).
        self.global_clock.frame(self.clock, self.services.paused());
        // The render device as scripts see it moves on with every frame
        // (script API B 3.3; TODO(#934): gap 2's simplest reading).
        let (elapsed, paused) = (self.frame_ms as f32 / 1000.0, self.services.paused());
        (self.services.borrow_mut().device).frame(self.global_clock.now(), elapsed, paused);
        let effective_supersample = self.effective_supersample();
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            // The lamps' clock (hanging-lamps.md 4.3).
            level.set_global_clock(self.global_clock.now());
            // weapon-firing.md: the weapons' frame time, `f_time_delta`.
            level.set_frame_time(self.services.borrow().device.f_time_delta());
            // throwing-hands.md 4: the throwables' `time_delta`.
            level.set_time_delta(self.services.borrow().device.time_delta());
            // weapon-states.md 3.1: the motion lists of the player's
            // weapons taken since the last frame; an error is fatal.
            if let Err(e) = level.load_weapon_motions(tree, &self.data) {
                self.failed.get_or_insert(e.to_string());
            }
            // weapon-reloading.md 4.3: the boxes returned rounds made in the
            // last frame; an error is fatal.
            if let Err(e) = level.make_returned_boxes(&self.data.system) {
                self.failed.get_or_insert(e.to_string());
            }
            // weather-ambient-effects.md 4.3: the wind as the sound rules
            // last updated it (without audio output they do not run, #352).
            level_settings(
                level,
                &self.services.console(),
                (self.video, effective_supersample),
                self.sound_run.wind.strength,
            );
            level.set_xr_eye_height(self.xr_eye_height);
            level.set_xr_oversample(self.xr_oversample);
            level.set_stereo_view(self.stereo_view);
            // The previous frame's physics timers (physics-world.md 6).
            self.stats.physics_measured(level.take_physics_timers());
            // player-hits.md 3: the immunities follow `g_game_difficulty`.
            if let Some(difficulty) = self.services.console().status("g_game_difficulty") {
                level.set_difficulty(&difficulty);
            }
            // weapon-dispersion.md 3: the crosshair's value follows
            // `cl_dynamiccrosshair`.
            if let Some(on) = self.services.console().status("cl_dynamiccrosshair") {
                level.set_dynamic_crosshair(on == "on");
            }
        }
        let now = self.clock;
        let title = self.opening(false);
        let in_game = self.opening(true);
        let ui_video = self.ui_video();
        let game_view = self.game_view_for_picture();
        let data = &self.data;
        let phase = self
            .phase
            .get_or_insert_with(|| Phase::Startup(Startup::new(now)));
        let resolutions = (self.native, ui_video);
        match phase {
            Phase::Startup(startup) => {
                startup.update(data, now, quit_presses(data, input), audio);
                if let Some(at) = startup.take_cursor() {
                    input.place_cursor(at);
                }
                if startup.finished(data) {
                    // Shown within one frame of the sequence's end.
                    let mut menu = TitleMenu::open(data, now, input, audio, title);
                    menu.resized(data, ui_video);
                    *phase = Phase::Menu(menu);
                    self.screens.menu_opened();
                }
            }
            Phase::Menu(menu) => {
                let below = (self.window).receiver_frame(
                    &mut self.services.console_mut(),
                    input,
                    now,
                    true,
                    &[],
                );
                let input: &Input = below.as_ref().unwrap_or(input);
                let out = menu_frame(
                    &mut self.screens,
                    menu,
                    tree,
                    data,
                    &mut self.assets,
                    &mut self.services.console_mut(),
                    resolutions,
                    now,
                    input,
                    audio,
                );
                self.console_touched = true;
                if let Some(error) = &out.fatal {
                    self.failed.get_or_insert(error.clone());
                }
                if out.video_restart {
                    // `vid_restart` (options-screens.md section 5.4).
                    self.video = video_mode(&self.services.console());
                    if let Some(scripts) = &self.scripts {
                        crate::scripts::set_resolution(scripts, self.video);
                    }
                    self.supersample = supersample(&self.services.console());
                    if self.screens.xr_video_mode().is_none() {
                        self.full_screen_request =
                            display_mode_request(&self.services.console(), self.page_full_screen);
                    }
                    // A device reset (texture-quality-filtering.md 7.3).
                    self.samplers.reset(&self.services.console());
                    self.services.device_reset(self.video);
                    menu.resized(data, self.xr_ui_resolution.unwrap_or(self.video));
                }
                if out.sound_restart {
                    // `snd_restart`, after `vid_restart` (options-screens.md
                    // 5.4): the next sound frame restarts the sound system.
                    self.sound_voices_set = false;
                }
                if menu.quit_requested() {
                    // The program's normal end (console-log.md 3.3), the
                    // graphics device destroyed (console-diagnostics.md
                    // 2.5).
                    device_destroyed(&mut self.device_release, &mut self.services.console_mut());
                    self.services.console_mut().log_mut().save();
                }
                if out.store_config || menu.quit_requested() {
                    // Stored when the options screen closes, not only at exit
                    // (our choice: a browser tab is usually closed without
                    // the game's shutdown).
                    self.save = Some(self.services.console().save());
                }
                if let Some(difficulty) = out.new_game {
                    // level-loading.md section 2.1.
                    self.services
                        .console_mut()
                        .exec(&format!("g_game_difficulty {difficulty}"));
                    // What the menu music does while loading is not
                    // established (loading-screen.md section 6); it stops.
                    menu.stop(audio);
                    let Phase::Menu(menu) =
                        std::mem::replace(phase, Phase::Startup(Startup::new(now)))
                    else {
                        unreachable!()
                    };
                    *phase = Phase::Loading {
                        difficulty,
                        stages: NewGame::Closing(Box::new(menu)),
                        save: None,
                    };
                    self.server_options = crate::scripts::SERVER_OPTIONS.to_owned();
                    // The device is reset as the menu goes, before the
                    // level is made (texture-quality-filtering.md 8.1).
                    self.samplers.reset(&self.services.console());
                    self.services.device_reset(self.video);
                    self.loads += 1;
                    if let Some(scripts) = &mut self.scripts
                        && let Err(e) = crate::scripts::level_ended(scripts)
                    {
                        self.failed.get_or_insert(e.message);
                        return;
                    }
                    // The level's HUD goes with it
                    // (script-api-in-game-interface-hud.md 2).
                    self.hud.borrow_mut().unload();
                    self.hud_crosshair = None;
                    self.warning_icons = None;
                    crate::scripts::new_game(&self.services, &self.server_options);
                }
            }
            Phase::Loading { stages, save, .. } => {
                let loads_save = loads_save(&self.server_options);
                let step = match stages {
                    NewGame::Closing(_) => {
                        // Section 5: the first caption only when the game
                        // type changes. It is remembered from now on, before
                        // the first caption's work (our choice; the spec sets
                        // it after).
                        let changed = self.game_type != Some(GAME_TYPE);
                        self.game_type = Some(GAME_TYPE);
                        self.load_started = Some(time_ms);
                        // A new game type's models replace the old's: those
                        // go before the new are made.
                        if changed {
                            self.prefetched = None;
                        }
                        let mut loading = Loading::start(data, changed, self.prefetched.clone());
                        if let Some(file) = save.take() {
                            loading.load_save(file);
                        }
                        loading.keep_geometry_with(self.geometry_keeper.clone());
                        // The first caption begins as the load does.
                        self.phase_started = Some(time_ms);
                        let memory = self
                            .services
                            .console_mut()
                            .phase_caption(0, &loading.screen().state().caption);
                        file_cache::begin_load();
                        self.load_memory = LoadMemory {
                            captions: vec![(loading.stage().caption_id(), memory.cmem)],
                            file_cache: Vec::new(),
                            end: None,
                        };
                        if self.prepare_textures {
                            loading.prepare_textures();
                        }
                        // The periodic automatic save's schedule is created
                        // with the client level as the level is entered,
                        // before any of its loading: its last-save time is
                        // this frame's clock (autosave-timing.md 2.2). Its
                        // settings fatal (2.1) end the game here.
                        match crate::level::read_autosave(tree, data, now) {
                            Ok(schedule) => {
                                loading.set_autosave(schedule);
                                *stages = NewGame::Stages(Box::new(loading));
                                Ok(None)
                            }
                            Err(e) => Err(e),
                        }
                    }
                    NewGame::Stages(loading) => {
                        // The engine's calls into scripts of the caption,
                        // before its own work; a script error ends the
                        // game.
                        if loading.runs_work()
                            && let Some(scripts) = self.scripts.as_mut()
                            && let Err(e) = crate::scripts::stage(
                                scripts,
                                loading.stage(),
                                data,
                                &self.server_options,
                            )
                        {
                            self.failed.get_or_insert(e.message);
                            return;
                        }
                        let captions = loading.screen().state().captions;
                        loading.set_physics_settings(PhysicsSettings::from_console(
                            &self.services.console(),
                        ));
                        let ran = loading.runs_work().then(|| loading.stage());
                        let step = loading.step(tree, data, now);
                        // Reading a save fails as the original's does: the
                        // game ends (sav.md 3, 4, 6, 7.1).
                        if let Err(e) = &step
                            && loads_save
                            && ran == Some(Stage::CreatingNewGame)
                        {
                            self.failed.get_or_insert(e.to_string());
                            return;
                        }
                        // The simulation's server objects in the scripts,
                        // after the New Game caption's own work (a load's
                        // from its records, offline-simulation.md 8.2).
                        let creation = if loads_save {
                            Creation::Load
                        } else {
                            Creation::NewGame
                        };
                        if step.is_ok()
                            && ran == Some(Stage::CreatingNewGame)
                            && let Some(scripts) = self.scripts.as_mut()
                            && let Err(e) =
                                crate::scripts::creating_new_game(scripts, loading, data, creation)
                        {
                            self.failed.get_or_insert(e.message);
                            return;
                        }
                        // Sav.md 1.1: the new simulation saved under the
                        // game name, the first server parameter, as soon as
                        // it is made (our reading: with its server objects
                        // registered in the scripts), with no picture and no
                        // message (save-load-screens.md 10), and remembered
                        // as the last save (sav.md 1.3) before anything
                        // else (1.4 step 3); its write is logged as the
                        // platform reports it ([`App::save_written`]).
                        if step.is_ok() && ran == Some(Stage::CreatingNewGame) && !loads_save {
                            let name = (self.server_options.split('/').next()).unwrap_or_default();
                            self.services.console_mut().set_last_save(name);
                            // Its server objects write their spawn packets
                            // first (script API J 5.1).
                            let built =
                                match self.scripts.as_mut().map(crate::scripts::writing_save) {
                                    Some(Err(e)) if e.kind != crate::script::ErrorKind::Api => {
                                        self.failed.get_or_insert(e.message);
                                        return;
                                    }
                                    Some(Err(e)) => Err(std::io::Error::other(e.message)),
                                    _ => loading.new_game_save(),
                                };
                            match built.and_then(|s| s.write()) {
                                Ok(bytes) => {
                                    let path = save_path(name);
                                    self.screens.write_save(&path, bytes);
                                    self.saving.push((path, name.to_owned()));
                                }
                                // A save the engine cannot build ends the
                                // game, as `save`'s ([`App::write_game`]).
                                Err(e) => {
                                    let why = console_actions::cannot_build(name, &e);
                                    self.failed.get_or_insert(why);
                                    return;
                                }
                            }
                        }
                        // The level's HUD loads: its level interface and a
                        // new game interface, with no custom statics,
                        // which `get_hud()` returns
                        // (script-api-in-game-interface-hud.md 2), before
                        // the client objects spawn: the player's binder
                        // switches its indicators as it spawns (our order,
                        // TODO(#1904)).
                        if step.is_ok() && ran == Some(Stage::ClientSpawning) {
                            self.hud.borrow_mut().load();
                            self.hud_crosshair = None;
                            self.warning_icons = None;
                            if let Some(scripts) = &mut self.scripts
                                && let Err(e) = scripts.scripts().start_hud()
                            {
                                self.failed.get_or_insert(e.message);
                                return;
                            }
                        }
                        // The level's client objects in the scripts, after
                        // the spawning caption's own work.
                        if step.is_ok()
                            && ran == Some(Stage::ClientSpawning)
                            && let Some(scripts) = self.scripts.as_mut()
                            && let Err(e) =
                                crate::scripts::client_spawning(scripts, loading, tree, data, now)
                        {
                            self.failed.get_or_insert(e.message);
                            return;
                        }
                        // Kept for the game type once made, whatever
                        // becomes of this load.
                        if self.prefetched.is_none() {
                            self.prefetched = loading.prefetched().cloned();
                        }
                        let screen = loading.screen().state();
                        if screen.captions != captions {
                            // The phase timer restarts whenever the global
                            // timer runs; here it always does (#619).
                            let ms = phase_ms(&mut self.phase_started, time_ms);
                            let memory = self
                                .services
                                .console_mut()
                                .phase_caption(ms, &screen.caption);
                            (self.load_memory.captions)
                                .push((loading.stage().caption_id(), memory.cmem));
                            (self.load_memory.file_cache)
                                .push(file_cache_figure(loading.original_open()));
                        }
                        if matches!(step, Ok(Some(_))) {
                            self.load_open = loading.original_open().to_vec();
                        }
                        step.map(|level| level.map(|l| (l, loading.screen().clone())))
                    }
                };
                if let Ok(Some(_)) | Err(_) = &step {
                    // The load ends (console-diagnostics.md 2.4): the phase
                    // pair, then the last loading phase closes, which runs
                    // `stat_memory` (script API B 4.1).
                    let ms = phase_ms(&mut self.phase_started, time_ms);
                    self.phase_started = None;
                    let memory = self.services.console_mut().phase_ended(ms);
                    self.load_end_memory = Some(memory);
                    crate::scripts::load_ended(&self.services);
                }
                match step {
                    Ok(None) => {}
                    Ok(Some((mut level, screen))) => {
                        level.set_xr_eye_height(self.xr_eye_height);
                        level.set_xr_oversample(self.xr_oversample);
                        level.set_stereo_view(self.stereo_view);
                        // The level's in-game interface: the inventory
                        // screen's layout at the `_16` rule of now
                        // (inventory-screen.md section 2), then the PDA
                        // window, its tab bar laid out in the fonts of now
                        // (pda-window.md 1, 3.2).
                        let video = ui_video;
                        // The talk window with them (talk-window.md 1).
                        // The game log outlives the level (hud-game-log.md
                        // 2.4): its lines survive loading a saved game, a
                        // level change and leaving for the title menu, and
                        // fade on the interface clock meanwhile.
                        let hud = Rc::clone(&self.hud);
                        let interface = InventoryScreen::load(tree, data, video).and_then(|i| {
                            let fonts = self.assets.fonts(tree, data, video.height)?;
                            let mut pda = PdaWindow::load(tree, data, video, fonts)?;
                            // pda-diary.md 4.1, 5.1: the player's articles
                            // and news.
                            pda.attach_diary(
                                pda_window::diary::Sources {
                                    news: Rc::clone(level.news()),
                                    portions: level.info_portions().cloned(),
                                },
                                &data.system,
                            );
                            let talk = TalkWindow::load(tree, data, video, fonts)?;
                            // trade-window.md 1: made with the talk screen.
                            let mut trade = TradeWindow::load(tree, data, video)?;
                            trade.set_hud(Rc::clone(&hud));
                            Ok((i, pda, TalkScreen::new(talk, trade)))
                        });
                        match interface {
                            Ok((inventory, pda, talk)) => {
                                self.error = None;
                                self.loaded_since = self.load_started.take();
                                self.menu_asked = false;
                                *phase = Phase::Level {
                                    level: Box::new(level),
                                    overlay: Some(Overlay::new(screen, audio)),
                                    // A load's fourth server parameter is
                                    // `load`, not `new`: no intro
                                    // (loading-screen.md 7).
                                    intro: Intro {
                                        checked: loads_save,
                                        ..Intro::default()
                                    },
                                    menu: None,
                                    inventory: Some(Box::new(inventory)),
                                    pda: Some(Box::new(pda)),
                                    talk: Some(Box::new(talk)),
                                    dropped: Vec::new(),
                                };
                            }
                            Err(e) => {
                                diagnostics::end("load_failed", &e.to_string());
                                self.error = Some(e.to_string());
                                *phase =
                                    Phase::Menu(TitleMenu::open(data, now, input, audio, title));
                                self.screens.menu_opened();
                            }
                        }
                    }
                    Err(e) => {
                        // Back to the menu, saying why (our choice).
                        diagnostics::end("load_failed", &e.to_string());
                        self.error = Some(e.to_string());
                        *phase = Phase::Menu(TitleMenu::open(data, now, input, audio, title));
                        self.screens.menu_opened();
                    }
                }
            }
            Phase::Level {
                level,
                overlay,
                intro,
                menu: Some(menu),
                ..
            } => {
                // The menu pauses the game for its whole duration, its
                // screens and boxes included (save-load-screens.md section 2),
                // and covers the world; until a save's picture is captured,
                // the paused level's update and drawing run again
                // (save-picture.md 3).
                if game_view {
                    level.paused(now);
                } else {
                    level.covered_paused(now);
                }
                let below = (self.window).receiver_frame(
                    &mut self.services.console_mut(),
                    input,
                    now,
                    true,
                    &[],
                );
                let input: &Input = below.as_ref().unwrap_or(input);
                let out = menu_frame(
                    &mut self.screens,
                    menu,
                    tree,
                    data,
                    &mut self.assets,
                    &mut self.services.console_mut(),
                    resolutions,
                    now,
                    input,
                    audio,
                );
                self.console_touched = true;
                if let Some(error) = &out.fatal {
                    self.failed.get_or_insert(error.clone());
                }
                if out.video_restart {
                    self.video = video_mode(&self.services.console());
                    if let Some(scripts) = &self.scripts {
                        crate::scripts::set_resolution(scripts, self.video);
                    }
                    self.supersample = supersample(&self.services.console());
                    if self.screens.xr_video_mode().is_none() {
                        self.full_screen_request =
                            display_mode_request(&self.services.console(), self.page_full_screen);
                    }
                    // A device reset (texture-quality-filtering.md 7.3).
                    self.samplers.reset(&self.services.console());
                    self.services.device_reset(self.video);
                    menu.resized(data, self.xr_ui_resolution.unwrap_or(self.video));
                }
                if out.sound_restart {
                    // `snd_restart`, after `vid_restart` (options-screens.md
                    // 5.4): the next sound frame restarts the sound system.
                    self.sound_voices_set = false;
                }
                if menu.quit_requested() {
                    device_destroyed(&mut self.device_release, &mut self.services.console_mut());
                    self.services.console_mut().log_mut().save();
                }
                if out.store_config || menu.quit_requested() {
                    self.save = Some(self.services.console().save());
                }
                // An Escape that follows a lost pointer lock in the same
                // frame or the next is the one the browser used to leave the
                // lock (when it lets the press through as well): it does not
                // close the menu the unlock opened (our choice).
                // Nor does it close while a save's picture is pending
                // (save-load-screens.md 8.4).
                let guarded = self.unlock_opened.is_some_and(|at| self.frames <= at + 1)
                    || self.picture.is_some();
                if out.return_to_game && !guarded {
                    // `main_menu off`: the menu screen is discarded, which
                    // stops its music; the pause is released.
                    menu.stop(audio);
                    let Phase::Level { menu, .. } = phase else {
                        unreachable!()
                    };
                    *menu = None;
                } else if out.disconnect {
                    // `disconnect`: the game ends; with no level the title
                    // screen's menu opens.
                    diagnostics::end("quit", "quit to the title menu");
                    if let Some(scripts) = &mut self.scripts
                        && let Err(e) = crate::scripts::level_ended(scripts)
                    {
                        self.failed.get_or_insert(e.message);
                    }
                    self.hud.borrow_mut().unload();
                    self.hud_crosshair = None;
                    self.warning_icons = None;
                    menu.stop(audio);
                    intro.stop(audio);
                    if let Some(o) = overlay.take() {
                        o.end(audio);
                    }
                    *phase = Phase::Menu(TitleMenu::open(data, now, input, audio, title));
                    self.screens.menu_opened();
                }
            }
            Phase::Level {
                level,
                overlay,
                intro,
                menu,
                inventory,
                pda,
                talk,
                dropped,
            } => {
                if let Some(o) = overlay.take() {
                    *overlay = o.next_frame(audio);
                    if overlay.is_none() {
                        // The loading image's frames are over: the load's
                        // figures, its memory those of its end
                        // (console-diagnostics.md 2.4).
                        let memory = self.load_end_memory.take().unwrap_or_default();
                        let open = std::mem::take(&mut self.load_open);
                        (self.load_memory.file_cache).push(file_cache_figure(&open));
                        let held = file_cache::Window {
                            most: file_cache::bytes(),
                            files: file_cache::held(),
                        };
                        self.load_memory.end = Some(LoadEnd {
                            cmem: memory.cmem,
                            crt_heap: memory.crt_heap,
                            textures: memory.textures,
                            game_lua: memory.game_lua,
                            render: memory.render,
                            file_cache: held.most,
                            file_cache_budget: file_cache::budget(&held, &open),
                            file_cache_most: file_cache::most(),
                        });
                    }
                }
                let left = overlay.as_ref().map(|o| o.frames_left);
                // While the intro plays, including the frame that ends it,
                // input goes to it alone (our choice; the level is paused
                // under it anyway).
                let playing = intro.player.is_some();
                let frame = intro.frame(data, now, left, quit_presses(data, input), audio);
                if let Some(at) = intro.cursor.take() {
                    input.place_cursor(at);
                }
                match frame {
                    Ok(true) => {
                        level.paused(now);
                        return;
                    }
                    Ok(false) => {}
                    Err(e) => {
                        self.failed.get_or_insert(e.to_string());
                        return;
                    }
                }
                if playing || intro.player.is_some() {
                    // An item without `pause_state`, or the intro's end: the
                    // level runs without this frame's input.
                    level.update(now, &Input::new());
                    // The intro's end makes the controls live: a menu asked
                    // for under the loading image opens now (#96).
                    if intro.player.is_none() && overlay.is_none() && self.menu_asked {
                        self.menu_asked = false;
                        *menu = Some(Box::new(TitleMenu::open(data, now, input, audio, in_game)));
                        self.screens.menu_opened();
                        self.unlock_opened = None;
                    }
                    return;
                }
                // docs/behavior/active-slot.md 6: in single play the
                // inventory screen blocks no slot; the item in the hands
                // stays there while it is open.
                // The console opens over the level whose controls are live
                // (our choice: not under the loading image), the inventory
                // screen included (console-window.md section 1).
                let resume = resumed_controls(level.controls());
                let mut below = (self.window).receiver_frame(
                    &mut self.services.console_mut(),
                    input,
                    now,
                    overlay.is_none(),
                    &resume,
                );
                if self.window.is_open() || below.is_some() {
                    self.console_touched = true;
                }
                let input: &mut Input = match below.as_mut() {
                    Some(below) => below,
                    None => input,
                };
                // hud-tutorials.md 5: an active sequence takes the frame's
                // presses before the windows and the level; while its item
                // grabs input, nothing else reaches them.
                let mut kept = None;
                if self.sequences.active() {
                    let presses = sequences::presses(input, &self.services.console());
                    let scripts = self.scripts.as_mut();
                    let mut host =
                        sequences::AppHost::new(&self.services, scripts, input.cursor_ui());
                    host.level = true;
                    host.others_open = inventory.as_deref().is_some_and(|i| i.is_open())
                        || talk.as_deref().is_some_and(|t| t.is_open());
                    host.pda = pda.as_deref_mut();
                    for (press, source) in presses {
                        match self.sequences.press(press, data, now, audio, &mut host) {
                            Ok(crate::sequences::Taken::Kept) => sequences::use_up(input, source),
                            Ok(crate::sequences::Taken::Passed) => {}
                            Err(e) => {
                                self.failed.get_or_insert(e);
                            }
                        }
                    }
                    let (cursor, pauses) = (host.cursor, std::mem::take(&mut host.sound_pauses));
                    drop(host);
                    if let Some(pda) = pda.as_deref_mut()
                        && let Err(e) = pda_handoff(tree, data, level, pda)
                    {
                        self.failed.get_or_insert(e.to_string());
                    }
                    sequences::apply(cursor, &pauses, input, audio);
                    if self.sequences.grabs() {
                        let mut empty = Input::new();
                        empty.set_screen(input.screen());
                        empty.place_cursor(input.cursor());
                        kept = Some(empty);
                    }
                }
                let input: &mut Input = match kept.as_mut() {
                    Some(kept) => kept,
                    None => input,
                };
                // talk.md 5.1: the characters' scheduled updates; the talk
                // sides as the report shows them.
                let mut sides = ScriptSides::of(self.scripts.as_ref());
                sides.sync_talk(talk.as_deref());
                sides.scheduled_updates();
                level.talk_sync(&sides);
                // talk-window-input.md 1.1: a talk the use action or
                // `run_talk_dialog` started (script API R 4.2), from the
                // previous frame's scripts.
                // trade-window.md 7.1: `switch_to_trade` (script API R 5.1)
                // while the talk screen is shown. The other events are the
                // motion channels' and sound's.
                for event in level.take_dialog_events() {
                    if let DialogEvent::SwitchedToTrade = event
                        && let Some(screen) = talk.as_deref_mut().filter(|s| s.is_open())
                    {
                        let mut sounds = crate::core::scripted_motion_channels::SystemSounds {
                            system: audio.sounds(),
                            tree,
                            aliases: &data.aliases,
                        };
                        let trade = &mut ScriptFunctions(self.scripts.as_mut());
                        let switched =
                            switch_to_trade(tree, data, level, screen, &sides, trade, &mut sounds);
                        if let Err(e) = switched {
                            self.failed.get_or_insert(e.to_string());
                        }
                    }
                    if let DialogEvent::TalkWindowShown { partner } = event {
                        let functions = &mut ScriptFunctions(self.scripts.as_mut());
                        let windows = Windows {
                            inventory: &mut *inventory,
                            pda: &mut *pda,
                            talk: &mut *talk,
                        };
                        let started = start_talk(
                            tree,
                            data,
                            level,
                            windows,
                            &mut sides,
                            functions,
                            partner,
                            input,
                            [now, self.global_clock.now()],
                            audio,
                        );
                        if let Err(e) = started {
                            self.failed.get_or_insert(e.to_string());
                        }
                    }
                }
                // The phrases' records (game-news.md 3) join the news.
                if let Some(screen) = talk.as_deref_mut() {
                    level.add_talk_records(screen.window.take_news());
                }
                if let Some(screen) = talk.as_deref_mut().filter(|s| s.is_open()) {
                    // talk-window-input.md 2: the game runs on; nothing
                    // reaches the character's controls (1.2 item 4, 3.1
                    // item 5, 3.3, 3.5).
                    let keys = talk_keys(data, level.controls());
                    let use_pressed = (input.device_changes().iter()).any(|&(c, pressed)| {
                        pressed && matches!(c, Control::Key(k) if keys.use_keys.contains(&k))
                    });
                    let paused = self.services.paused();
                    let functions = &mut ScriptFunctions(self.scripts.as_mut());
                    let asked =
                        match screen.input(data, input, &keys, use_pressed, paused, now, functions)
                        {
                            Ok(asked) => asked,
                            Err(e) => {
                                // An error is fatal, as in the original.
                                self.failed.get_or_insert(e.to_string());
                                talk_screen::Asked::default()
                            }
                        };
                    // The input may have closed the screen or returned
                    // from trade (message 52) before the talk's scripts run.
                    sides.sync_talk(Some(screen));
                    let frame = self.frames;
                    let mut sounds = crate::core::scripted_motion_channels::SystemSounds {
                        system: audio.sounds(),
                        tree,
                        aliases: &data.aliases,
                    };
                    let run = talk_frame(
                        tree,
                        data,
                        level,
                        screen,
                        &mut sides,
                        functions,
                        &mut sounds,
                        asked,
                        [now, self.global_clock.now()],
                        frame,
                    );
                    if let Err(e) = run {
                        // An error is fatal, as in the original.
                        self.failed.get_or_insert(e.to_string());
                    }
                    talk_events(level, screen, &sides);
                    level.add_talk_records(screen.window.take_news());
                    level.update(now, &Input::new());
                    // The screen has the quit key (3.2), and the page holds
                    // no pointer lock while it shows: a back request or an
                    // unlock opens no menu.
                    level.take_back_requested();
                    self.after_update(audio);
                    return;
                }
                if let Some(screen) = inventory.as_deref_mut().filter(|s| s.is_open()) {
                    // inventory-screen.md 1.3: the game runs on; keys the
                    // screen does not use reach the character.
                    let keys = inventory_keys(data, level.controls());
                    level.controls_mut().keys_only = Some(keys.used());
                    // Measured with once per size drawn at.
                    if self.menu_font.as_ref().map(|(r, _)| *r) != Some(ui_video) {
                        match menu_font(tree, data, &mut self.assets, screen, ui_video) {
                            Ok(f) => self.menu_font = Some((ui_video, f)),
                            Err(e) => {
                                self.failed.get_or_insert(e.to_string());
                                return;
                            }
                        }
                    }
                    let font = self.menu_font.as_ref().map(|(_, f)| f);
                    let time_of_day = level.clock().time_of_day();
                    let money = level.player_trader().map_or(0, |t| t.money);
                    let out = match level.character_mut() {
                        // An error is fatal, as in the original.
                        Some(character) => screen.update(inventory_screen::Frame {
                            data,
                            character,
                            money,
                            keys: &keys,
                            time_of_day,
                            now,
                            input,
                            audio,
                            menu_font: font,
                        }),
                        None => {
                            screen.close(data, audio);
                            Ok(Default::default())
                        }
                    };
                    match out {
                        Ok(out) => dropped.extend(out.dropped),
                        Err(e) => {
                            self.failed.get_or_insert(e.to_string());
                            return;
                        }
                    }
                    level.update(now, input);
                    // The screen has the quit key (1.2), and the page holds
                    // no pointer lock while it shows: a back request or an
                    // unlock opens no menu.
                    level.take_back_requested();
                    if !screen.is_open() {
                        level.controls_mut().keys_only = None;
                    }
                    self.after_update(audio);
                    return;
                }
                if let Some(window) = pda.as_deref_mut().filter(|p| p.is_open()) {
                    // pda-window.md 6: the game runs on; keys the window
                    // does not use reach the character.
                    let keys = pda_keys(data, level.controls());
                    level.controls_mut().keys_only = Some(window.kept(&keys));
                    let p = level.player();
                    let [x, _, z] = p.state().position;
                    let player = pda_window::map::MapPlayer {
                        level: &level.world().name,
                        position: [x, z],
                        yaw: level.camera().yaw,
                    };
                    let info = level.info_portions().cloned();
                    let (paused, global_ms) = (self.services.paused(), self.global_clock.now());
                    let alive = level.character().is_some_and(|c| c.conditions.alive());
                    let game_time = level.clock().time();
                    with_tasks_source(self.scripts.as_ref(), |tasks| {
                        window.update(pda_window::Frame {
                            data,
                            tree,
                            info: info.as_deref(),
                            keys: &keys,
                            game_time,
                            now,
                            global_ms,
                            input,
                            paused,
                            alive,
                            player: Some(player),
                            tasks,
                        })
                    });
                    apply_tasks_requests(self.scripts.as_ref(), window.take_requests());
                    if let Some(e) = window.take_fatal() {
                        self.failed.get_or_insert(e);
                    }
                    // pda-contacts.md 4.2: the player's PDA is the item in
                    // slot 7, its living-contact list's entries' slot-7
                    // items' original owners the rows (sound-notifications.md
                    // 3.4), their characters from the simulation's records
                    // (character-ratings.md 3.2, 3.3).
                    let character = level.character();
                    let slot_item =
                        character.and_then(|c| c.inventory.slots[pda_window::contacts::PDA_SLOT]);
                    let owners = match (slot_item, &self.scripts) {
                        (Some(item), Some(scripts)) => {
                            let living = (level.player_pdas().pda(item))
                                .map_or(&[][..], |p| p.living.as_slice());
                            crate::scripts::slot_seven_owners(scripts, level, living)
                        }
                        _ => Vec::new(),
                    };
                    let player = character.map(|c| c.owner.id);
                    let records = ScriptRecords(self.scripts.as_ref());
                    let world = crate::character_ratings::RecordPanels::new(
                        tree,
                        data,
                        &self.ratings,
                        &records,
                        player,
                    );
                    let contacts = window.update_contacts(pda_window::contacts::ContactsFrame {
                        data,
                        now,
                        frame: level.frame_number(),
                        player,
                        pda: slot_item.map(|_| owners.as_slice()),
                        world: &world,
                    });
                    if let Err(e) = contacts {
                        // An error is fatal, as in the original.
                        self.failed.get_or_insert(e.to_string());
                    }
                    for line in window.take_log() {
                        self.services.console_mut().log_mut().message(&line);
                    }
                    // pda-encyclopedia.md 1, 3.2: an error report.
                    if let Some(e) = window.take_error() {
                        self.failed.get_or_insert(e);
                    }
                    level.controls_mut().keys_only = Some(window.kept(&keys));
                    if let Err(e) = pda_handoff(tree, data, level, window) {
                        self.failed.get_or_insert(e.to_string());
                    }
                    level.update(now, input);
                    // The window has the quit key (5), and the page holds
                    // no pointer lock while it shows: a back request or an
                    // unlock opens no menu.
                    level.take_back_requested();
                    if !window.is_open() {
                        level.controls_mut().keys_only = None;
                    }
                    self.after_update(audio);
                    return;
                }
                // The in-game interface's own key handling, before the
                // level tests the pause (console-key-bindings.md section 5,
                // rule 3). TODO(#1993): also under an in-game window.
                if overlay.is_none() {
                    interface_keys(&mut self.hud.borrow_mut(), input);
                }
                // The level takes key presses while it runs with the
                // player's controls live, the pause off and no window open
                // (console-key-bindings.md section 5, rule 3; under the
                // loading image the game is not running yet, our reading).
                if overlay.is_none() && !self.services.paused() {
                    let alive = level.character().is_some_and(|c| c.conditions.alive());
                    self.console_touched |=
                        run_bound_lines(&mut self.services.console_mut(), input, alive);
                }
                level.update(now, input);
                // Pointer lock lost while the controls are live opens the menu
                // too (our choice). The browser takes Escape to leave pointer
                // lock: documented by the Pointer Lock specification (the
                // user agent's exit gesture), believed for Chrome, so the key
                // need not reach the game.
                let unlocked = input.pointer_unlocked();
                let asked =
                    level.take_back_requested() || quit_key_pressed(data, input) || unlocked;
                // The menu cannot open while a save's picture is pending
                // (save-load-screens.md 8.4): the press does nothing; a lost
                // pointer lock opens it once the capture is made (our
                // design).
                let asked = if self.picture.is_some() {
                    self.menu_asked |= unlocked;
                    false
                } else {
                    asked
                };
                // The menu opens while the player's controls are live, not
                // under the loading image (our choice). Asked for under the
                // image, it is not dropped: it opens at the first frame the
                // controls are live, after the intro if one plays (our
                // design, #96; presses during the intro skip it instead).
                if overlay.is_some() {
                    self.menu_asked |= asked;
                } else if asked || (self.picture.is_none() && std::mem::take(&mut self.menu_asked))
                {
                    *menu = Some(Box::new(TitleMenu::open(data, now, input, audio, in_game)));
                    self.screens.menu_opened();
                    self.unlock_opened = unlocked.then_some(self.frames);
                } else if let Some(screen) = inventory.as_deref_mut()
                    && level.controls().inventory_pressed(input)
                    && let Some(character) = level.character()
                    && character.conditions.alive()
                {
                    // inventory-screen.md 1.1: the level runs, the game is
                    // not paused, the character is alive, no other window
                    // is open.
                    let time_of_day = level.clock().time_of_day();
                    let money = level.player_trader().map_or(0, |t| t.money);
                    let cursor = input.cursor_ui();
                    match screen.open(data, character, money, time_of_day, now, cursor, audio) {
                        Ok(()) => {
                            let keys = inventory_keys(data, level.controls());
                            level.controls_mut().keys_only = Some(keys.used());
                        }
                        // An error is fatal, as in the original.
                        Err(e) => {
                            self.failed.get_or_insert(e.to_string());
                        }
                    }
                } else if let Some(pda) = pda.as_deref_mut()
                    && !self.services.paused()
                    && level.character().is_some_and(|c| c.conditions.alive())
                    && let Some(tab) = level.controls().pda_pressed(input)
                {
                    // pda-window.md 4.1: not paused, the character alive,
                    // no other window open: switch to the action's tab,
                    // then open.
                    pda.act(tab, input.cursor_ui());
                    let keys = pda_keys(data, level.controls());
                    level.controls_mut().keys_only = Some(pda.kept(&keys));
                    if let Err(e) = pda_handoff(tree, data, level, pda) {
                        self.failed.get_or_insert(e.to_string());
                    }
                }
            }
        }
        self.after_update(audio);
    }

    /// The page was hidden (`hidden`) or shown again. Our design (#93),
    /// not the original's: hidden pages are throttled or suspended by every
    /// browser, so while hidden the engine stops. No update runs, the
    /// engine clock (and with it game time, movement and movies) stands
    /// still, and on return it takes on from where it stopped. Hiding opens
    /// the menu in a level whose controls are live, as a lost pointer lock
    /// does, with the same guard against an Escape closing it at once; the
    /// menu or a screen of it already open stays as it is, and nothing opens
    /// during the loading or the intro. The platform suspends its audio
    /// output and idles its frame loop meanwhile.
    /// Sets or clears the WebXR stereo head pose and per-eye asymmetric inputs
    /// for stereo world rendering (`docs/architecture/vr.md` §Stereo rendering).
    pub fn set_stereo_view(
        &mut self,
        stereo: Option<(
            crate::render::xr::Pose,
            [crate::render::xr::StereoEyeInput; 2],
        )>,
    ) {
        self.stereo_view = stereo;
        if let Some(Phase::Level { level, .. }) = &self.phase {
            level.set_stereo_view(stereo);
        }
    }

    /// Sets or clears the player-configured VR standing eye height in metres
    /// (`[1.38, 2.00]`; `None` uses Marked One's `1.53 m` default), forwarding
    /// immediately to any running level and preserving it across level loads
    /// and save restores (`docs/architecture/vr.md`).
    pub fn set_xr_eye_height(&mut self, height: Option<f32>) {
        let clamped = height.filter(|h| h.is_finite() && *h > 0.0).map(|h| {
            h.clamp(
                crate::level::XR_MIN_EYE_HEIGHT,
                crate::level::XR_MAX_EYE_HEIGHT,
            )
        });
        self.xr_eye_height = clamped;
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            level.set_xr_eye_height(clamped);
        }
    }

    /// Configured VR standing eye height override, if any.
    pub fn xr_eye_height(&self) -> Option<f32> {
        self.xr_eye_height
    }

    /// Sets the stereo XR world oversample factor (`[1.0, 2.0]`; values `< 1.0`
    /// or non-finite clamp/fall back to `1.0`), forwarding immediately to any
    /// running level and preserving it across level loads (`docs/architecture/vr.md`).
    pub fn set_xr_oversample(&mut self, scale: f32) {
        let clamped = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        self.xr_oversample = clamped;
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            level.set_xr_oversample(clamped);
        }
    }

    /// Configured stereo XR world oversample factor (`[1.0, 2.0]`).
    pub fn xr_oversample(&self) -> f32 {
        self.xr_oversample
    }

    /// Rotates the active level's WebXR stage yaw by `delta_yaw` radians
    /// (`docs/architecture/vr.md` §Camera, movement and comfort).
    pub fn xr_snap_turn(&mut self, delta_yaw: f32) {
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            level.xr_snap_turn(delta_yaw);
        }
    }

    /// Resets the active level's WebXR stage anchor (`XRReferenceSpace` `reset`).
    pub fn xr_reanchor(&self) {
        if let Some(Phase::Level { level, .. }) = &self.phase {
            level.xr_reanchor();
        }
    }

    /// Enables or disables automatic [`crate::on_screen_keyboard::OnScreenKeyboard`]
    /// activation on the save screen (`docs/architecture/vr.md` §World-space UI).
    pub fn set_on_screen_keyboard(&mut self, on: bool) {
        self.screens.set_on_screen_keyboard(on);
    }

    pub(crate) fn ui_video(&self) -> Resolution {
        self.xr_ui_resolution.unwrap_or(self.video)
    }

    /// Sets or clears the offscreen UI target resolution (`1600 × 1200` `4:3`)
    /// while a WebXR session owns the screen, keeping [`App::video_mode`] (`vid_mode`)
    /// untouched (`docs/architecture/vr.md` §World-space UI).
    pub fn set_xr_ui_resolution(&mut self, resolution: Option<Resolution>) {
        let was_wide = self.ui_video().is_wide();
        self.xr_ui_resolution = resolution;
        let ui_video = self.ui_video();
        if ui_video.is_wide() != was_wide {
            self.screens.clear_layout_cache();
        }
        match &mut self.phase {
            Some(Phase::Menu(menu)) => menu.resized(&self.data, ui_video),
            Some(Phase::Level {
                menu: Some(menu), ..
            }) => menu.resized(&self.data, ui_video),
            _ => {}
        }
    }

    /// Configured WebXR UI target resolution override, if any.
    pub fn xr_ui_resolution(&self) -> Option<Resolution> {
        self.xr_ui_resolution
    }

    /// Sets or clears the live WebXR per-eye swapchain resolution for the
    /// options screen (`docs/architecture/screens.md`, #1333), disabling
    /// flat-only display controls and forcing `Scene` presentation
    /// supersampling to `1` while `Some` without mutating `Console` / `user.ltx`.
    pub fn set_xr_video_mode(&mut self, eye_resolution: Option<Resolution>) {
        self.screens.set_xr_video_mode(eye_resolution);
        if eye_resolution.is_none() {
            self.supersample = supersample(&self.services.console());
            self.screens.sync_flat_video_controls(
                &self.data,
                &self.services.console(),
                self.native,
            );
        }
        let effective = self.effective_supersample();
        if let Some(Phase::Level { level, .. }) = &mut self.phase {
            level.set_supersample(effective);
        }
    }

    /// Configured live WebXR per-eye swapchain resolution, if any.
    pub fn xr_video_mode(&self) -> Option<Resolution> {
        self.screens.xr_video_mode()
    }

    fn effective_supersample(&self) -> u32 {
        if self.screens.xr_video_mode().is_some() {
            1
        } else {
            self.supersample
        }
    }

    pub fn set_hidden(&mut self, hidden: bool, input: &Input, audio: &mut dyn AudioOut) {
        if hidden == self.hidden {
            return;
        }
        self.hidden = hidden;
        if !hidden {
            self.shown = true;
            // Regaining the input focus (sound-weather-ambient.md section
            // 3.1): off unless it was on when the focus was lost.
            self.services.pause_mut().focus(true);
            return;
        }
        let in_game = self.opening(true);
        if let Some(Phase::Level {
            overlay: None,
            intro,
            menu: menu @ None,
            ..
        }) = &mut self.phase
            && intro.player.is_none()
        {
            *menu = Some(Box::new(TitleMenu::open(
                &self.data, self.clock, input, audio, in_game,
            )));
            self.screens.menu_opened();
            // The first two updates after the return, like the update a
            // lost pointer lock opened the menu in and the next.
            self.unlock_opened = Some(self.frames + 1);
        }
        // Hiding is our platform's loss of the input focus, which turns the
        // pause on (sound-weather-ambient.md section 3.1); after the menu
        // it opens, so the menu remembers the pause off and the return
        // leaves it on until the menu closes.
        self.sync_pause();
        self.services.pause_mut().focus(false);
    }

    /// Whether the page is hidden ([`App::set_hidden`]).
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// What the settings changed this frame do: the bindings and movement
    /// settings the next level uses, and the sound volumes at once.
    fn after_update(&mut self, audio: &mut dyn AudioOut) {
        if std::mem::take(&mut self.console_touched) {
            let generation = self.services.console().generation();
            if generation != self.applied {
                self.data.apply(&self.services.console());
                self.applied = generation;
                // Settings changed in the menu during a game reach the
                // running level: mouse_sens, mouse_invert, g_always_run and
                // the bindings.
                if let Some(Phase::Level { level, .. }) = &mut self.phase {
                    level.set_controls(&self.data.controls);
                }
            }
        }
        let volumes = [
            self.services.console().number("snd_volume_eff"),
            self.services.console().number("snd_volume_music"),
        ];
        if self.volumes != Some(volumes) {
            audio.set_volume(Category::Effects, volumes[0]);
            audio.set_volume(Category::Music, volumes[1]);
            self.volumes = Some(volumes);
        }
    }

    /// The screen's own size in pixels changed (the resolution list offers
    /// it, section 9).
    pub fn resized(&mut self, native: Resolution) {
        self.native = native;
    }

    /// The resolution to draw at: the video mode the last video restart
    /// applied (#49: shown scaled to fit the screen, aspect kept).
    pub fn video_mode(&self) -> Resolution {
        self.video
    }

    /// Sets `r__supersample` to `value` and applies it, as a video restart
    /// would (tests).
    pub fn set_supersample(&mut self, value: u32) {
        self.services
            .console_mut()
            .exec(&format!("r__supersample {value}"));
        self.supersample = supersample(&self.services.console());
    }

    /// Sets `vid_mode` to `mode` and applies it as the options screen's
    /// `vid_restart` does (options-screens.md 5.4, display-mode.md A.9):
    /// for tests and measurements (the frame's cost at a given size).
    pub fn set_video_mode(&mut self, mode: Resolution) {
        self.services
            .console_mut()
            .exec(&format!("vid_mode {}x{}", mode.width, mode.height));
        self.video = video_mode(&self.services.console());
        if let Some(scripts) = &self.scripts {
            crate::scripts::set_resolution(scripts, self.video);
        }
        self.supersample = supersample(&self.services.console());
        if self.xr_video_mode().is_none() {
            self.full_screen_request =
                display_mode_request(&self.services.console(), self.page_full_screen);
        }
        // A device reset (texture-quality-filtering.md 7.3).
        self.samplers.reset(&self.services.console());
        self.services.device_reset(self.video);
        let ui_video = self.ui_video();
        match &mut self.phase {
            Some(Phase::Menu(menu)) => menu.resized(&self.data, ui_video),
            Some(Phase::Level {
                menu: Some(menu), ..
            }) => menu.resized(&self.data, ui_video),
            _ => {}
        }
    }

    /// Gives the platform's release of its graphics resources (the
    /// renderer's), which a normal exit runs before the shutdown's lines
    /// (console-diagnostics.md 2.5): the original destroys its graphics
    /// device first, so the lines count what was left after it.
    pub fn set_device_release(&mut self, release: Box<dyn FnMut()>) {
        self.device_release = Some(release);
    }

    /// At a normal exit: the graphics resources released, then the
    /// resource manager's lines (console-diagnostics.md 2.5).
    pub(crate) fn device_destroyed(&mut self) {
        device_destroyed(&mut self.device_release, &mut self.services.console_mut());
    }

    /// The user configuration file to store (section 12.3), once asked for:
    /// when the options screen closes and when the player quits.
    pub fn take_save(&mut self) -> Option<Vec<u8>> {
        self.save.take()
    }

    /// The log file's contents (console-log.md 3.2), once written: as the
    /// console is set up, by `flush` and `clear_log`, when the player quits
    /// and at a fatal error (3.3), for the platform to store.
    pub fn take_log_file(&mut self) -> Option<Vec<u8>> {
        self.services.console_mut().log_mut().take_file()
    }

    /// Incremental `xray_player.log` bytes (and any `clear_log` reset) appended
    /// since the last call, for the platform's chunked session bundle (`#1311`).
    pub fn take_session_log_delta(
        &mut self,
    ) -> Option<volya_engine_core::console::SessionLogDelta> {
        self.services.console_mut().log_mut().take_session_delta()
    }

    /// A write of the log file at `path` (its full path in lower case)
    /// could not open it, for `error` (console-log.md 3.9): the log says
    /// so, and the game goes on.
    pub fn log_file_not_written(&mut self, path: &str, error: &str) {
        self.services
            .console_mut()
            .log_mut()
            .cannot_write(path, error);
    }

    /// The page is in the browser's full screen (`on`) or not, or can't be
    /// (`supported` false). `rs_fullscreen` is the page's full screen
    /// (a deviation, docs/architecture/web-platform.md):
    /// it follows the page, and a video restart asks the page for it
    /// ([`App::take_full_screen_request`]). Where the page can't be, the
    /// options screen's check box is disabled and the value kept.
    pub fn set_full_screen(&mut self, on: bool, supported: bool) {
        self.screens.set_full_screen_supported(supported);
        self.page_full_screen = supported.then_some(on);
        if supported
            && self.xr_video_mode().is_none()
            && self.services.console().on("rs_fullscreen") != on
        {
            let value = if on { "on" } else { "off" };
            self.services
                .console_mut()
                .exec(&format!("rs_fullscreen {value}"));
        }
    }

    /// Full screen to enter (true) or leave, once asked by a video restart.
    pub fn take_full_screen_request(&mut self) -> Option<bool> {
        self.full_screen_request.take()
    }

    /// `texture_lod` and its list as a texture loaded now uses them
    /// (texture-quality-filtering.md 1).
    pub fn texture_quality(&self) -> TextureQuality {
        let lod = self.services.console().number("texture_lod").max(0.0) as u32;
        TextureQuality::new(lod, self.texture_list.clone())
    }

    /// Executes a console command, as a program's line (tests); an action
    /// runs at the next update.
    pub fn exec(&mut self, line: &str) {
        self.services.console_mut().exec(line);
    }

    /// The latest load's memory figures.
    pub fn load_memory(&self) -> &LoadMemory {
        &self.load_memory
    }

    /// The console's settings.
    pub fn console(&self) -> Ref<'_, Console> {
        self.services.console()
    }

    /// The engine state shared with the scripts' engine services.
    pub fn services(&self) -> &Services {
        &self.services
    }

    /// The frame at the current clock for `resolution`. An error is fatal
    /// (as ui-layout.md 6.3 makes a missing texture): the next update ends
    /// the game ([`App::fatal`]); except what this engine does not support
    /// (`ErrorKind::Unsupported`: AVI, a DDS or Theora layout our decoders
    /// lack), which the original plays, so it is returned, not fatal.
    // TODO(#339): a storage read failing while drawing (a platform failure,
    // not a missing file) is fatal too; no spec covers it.
    pub fn scene(&mut self, tree: &dyn Vfs, resolution: Resolution) -> io::Result<Scene> {
        let mut scene = self.compose_scene(tree, resolution);
        // display-gamma.md: the ramp of the display colour settings acts
        // on everything presented.
        let colour = DisplayColour::of(&self.services.console());
        if self.ramp.is_none_or(|(c, _)| c != colour) {
            self.ramp = Some((colour, colour.ramp()));
        }
        if let Ok(scene) = &mut scene {
            frame_settings(
                scene,
                &self.services.console(),
                self.effective_supersample(),
                &self.samplers,
                self.texture_quality(),
                self.frame_ms,
            );
            scene.ramp = self.ramp.and_then(|(_, r)| r);
            scene.picture = self.picture_frame_now();
        }
        // console-window.md 4.7: after everything else, before the
        // statistics; at half height over a level or the main menu (4.1).
        if let Ok(scene) = &mut scene {
            let half = matches!(self.phase, Some(Phase::Level { .. }) | Some(Phase::Menu(_)));
            let drawn = (self.window).draw(
                tree,
                &self.data,
                &mut self.assets,
                &self.services.console(),
                scene,
                half,
            );
            if let Err(e) = drawn {
                self.failed.get_or_insert(e.to_string());
            }
        }
        // display-mode.md B.1: over everything of the frame, measured only
        // while on.
        if self.services.console().on("rs_stats")
            && let Ok(scene) = &mut scene
        {
            let camera = match &self.phase {
                Some(Phase::Level { level, .. }) => level.state().eye,
                _ => [0.0; 3],
            };
            self.stats.frame(self.frame_ms as f64 / 1000.0);
            if let Err(e) = (self.stats).draw(tree, &self.data, &mut self.assets, scene, camera) {
                self.failed.get_or_insert(e.to_string());
            }
        }
        if let Err(e) = &scene
            && e.kind() != io::ErrorKind::Unsupported
        {
            self.failed.get_or_insert(e.to_string());
        }
        scene
    }

    /// The platform's measurements of the frame just drawn, for the
    /// statistics overlay (display-mode.md B.4.1).
    pub fn set_frame_times(&mut self, times: FrameTimes) {
        self.stats.measured(times);
    }

    fn compose_scene(&mut self, tree: &dyn Vfs, resolution: Resolution) -> io::Result<Scene> {
        let effective_supersample = self.effective_supersample();
        let game_view = self.game_view_for_picture();
        let wheel_shown = self.level_controls().is_some();
        let mut ctx = Ctx {
            tree,
            data: &self.data,
            assets: &mut self.assets,
            resolution,
            surface: crate::draw::Surface::screen(resolution),
            clock_ms: self.clock,
        };
        let menu_surface = main_menu_surface(resolution, effective_supersample);
        match &self.phase {
            None => Ok(Scene::new(resolution)),
            Some(Phase::Startup(s)) => s.scene(&mut ctx),
            Some(Phase::Menu(m)) => {
                if self.screens.sub().is_none() {
                    ctx.surface = menu_surface;
                }
                self.screens.scene(m, &mut ctx)
            }
            Some(Phase::Loading {
                stages: NewGame::Closing(menu),
                ..
            }) => {
                ctx.surface = menu_surface;
                menu.scene(&mut ctx)
            }
            Some(Phase::Loading {
                stages: NewGame::Stages(loading),
                ..
            }) => {
                let mut scene = Scene::new(resolution);
                loading.screen().draw(&mut ctx, &mut scene)?;
                Ok(scene)
            }
            Some(Phase::Level {
                level,
                menu: Some(menu),
                ..
            }) if !game_view => {
                // Nothing of the game is drawn behind the menu; the world
                // stays in the scene, covered, so it stays on the GPU.
                let mut scene = level.covered_scene(resolution);
                if self.screens.sub().is_none() {
                    ctx.surface = menu_surface;
                }
                let menu = self.screens.scene(menu, &mut ctx)?;
                let under = scene.sprites.len();
                scene.lens = menu.lens.map(|mut lens| {
                    lens.drawn += under;
                    lens
                });
                scene.sprites.extend(menu.sprites);
                // hud-tutorials.md 2.2: a sequence is drawn over the main
                // menu, under its cursor.
                ctx.surface = crate::draw::Surface::screen(resolution);
                let animations = level.level_lights().animations();
                self.sequences.draw(&mut ctx, &mut scene, animations)?;
                let (cursor, other): (Vec<_>, Vec<_>) = std::mem::take(&mut scene.sprites)
                    .into_iter()
                    .partition(|s| s.layer == "cursor");
                scene.sprites = other;
                scene.sprites.extend(cursor);
                Ok(scene)
            }
            Some(Phase::Level {
                level,
                overlay,
                intro,
                menu,
                inventory,
                pda,
                talk,
                ..
            }) => {
                // Without the menu, or with it while a save's picture
                // waits: the level as drawn without it, the menu drawing
                // nothing (save-picture.md 3).
                let mut scene = level.scene(resolution);
                // hud-zoom.md 2: the item's interface first, under the
                // HUD's other parts (TODO(#169): their full order and
                // whether its switches or open screens hide it).
                if let Some(hud) = level.zoom_hud() {
                    crate::hud_zoom::draw(&mut ctx, &mut scene, &hud)?;
                }
                // hud-pickup-hint.md 2: the HUD's hint line, under the
                // intro and the loading image. Not while the inventory or
                // the PDA shows (our choice: whether the HUD hides it then
                // is unestablished; #740). talk-window-input.md 1.2 item
                // 1: hidden with the talk screen.
                let windows = inventory.as_ref().is_some_and(|i| i.is_open())
                    || pda.as_ref().is_some_and(|p| p.is_open())
                    || talk.as_ref().is_some_and(|t| t.is_open());
                if !windows {
                    // 2.2: drawn as it stands, then updated from the
                    // player's hint (a change shows from the next frame).
                    if self.hint_line.shown {
                        if !self.quick_info.as_ref().is_some_and(|q| q.fits(resolution)) {
                            let animations = level.level_lights().animations();
                            self.quick_info = Some(QuickInfo::load(&ctx, resolution, animations)?);
                        }
                        let text = crate::data::encode(&self.hint_line.text);
                        let start = self.hint_line.start_ms.unwrap_or(ctx.clock_ms);
                        if let Some(q) = &self.quick_info {
                            q.draw(&mut ctx, &mut scene, &text, start)?;
                        }
                    }
                    let strings = &ctx.data.strings;
                    let hint = level.hint().map(|h| h.resolve(|t| strings.get(t)));
                    let object = level.crosshair().id();
                    (self.hint_line).update(hint, object, ctx.clock_ms, |k| strings.get(k));
                }
                // script-api-in-game-interface-hud.md 3.4: the game
                // interface's custom statics, with the HUD.
                let hud = &mut self.hud.borrow_mut();
                self.custom_statics
                    .draw(&mut ctx, &mut scene, resolution, hud)?;
                // hud-visibility.md 2.3–2.5: the main window, updated then
                // drawn while the indicators switch is on and the player is
                // the current entity, after the game interface and before
                // the messages window; of its parts the warning column
                // (hud-warning-icons.md 3, 5), updated with the drawing at
                // the level's frame number (our order). The no-scope-picture
                // flag always holds until the scope picture exists
                // (TODO(#182)). TODO(#1531): the screens over the level
                // clear the indicators switch once on the menu stack; until
                // then not while one shows, as the crosshair.
                if !windows
                    && hud.indicators()
                    && let Some(character) = level.character()
                {
                    if !(self.warning_icons.as_ref()).is_some_and(|w| w.fits(resolution)) {
                        self.warning_icons = Some(WarningIcons::new(&ctx, resolution)?);
                    }
                    if let Some(w) = &mut self.warning_icons {
                        // 4.3: off in single play once the client game holds
                        // the server's game state, as ours always does.
                        let values = crate::hud_warning_icons::values(character);
                        w.column.update(level.frame_number(), values, false)?;
                        w.layout.draw(&mut ctx, &mut scene, &w.column)?;
                    }
                }
                // hud-game-log.md 2.2, 2.3: the game log over the HUD,
                // updated whatever shows; not drawn while the PDA shows.
                let pda_shown = pda.as_ref().is_some_and(|p| p.is_open());
                let animations = level.level_lights().animations();
                (self.game_log).frame(&mut ctx, &mut scene, animations, !pda_shown)?;
                // hud-crosshair.md 3: the crosshair, after the game
                // interface (TODO(#169): the order of the HUD's parts).
                // TODO(#1531): the inventory, PDA and talk windows save and
                // may clear the crosshair switch once on the menu stack;
                // until then not drawn while one shows, as the hint line.
                if !windows {
                    let switches = {
                        let console = self.services.console();
                        crate::hud_crosshair::Switches {
                            game_interface: (hud.level_interface.as_ref())
                                .is_some_and(|li| li.game_interface.is_some()),
                            hud_crosshair: console.on("hud_crosshair"),
                            crosshair: hud.crosshair(),
                            hud_info: console.on("hud_info"),
                        }
                    };
                    if self.hud_crosshair.is_none() {
                        self.hud_crosshair = Some(HudCrosshair::new(&ctx.data.system)?);
                    }
                    // No calls into scripts before they start
                    // (`App::start_scripts`): no attitude.
                    let scripts = &mut self.scripts;
                    let goodwill = |of: u16, towards: u16| {
                        (scripts.as_mut())
                            .map(|s| s.scripts().general_goodwill(of, towards))
                            .transpose()
                            .map_err(|e| io::Error::other(e.message))
                    };
                    if let Some(c) = &mut self.hud_crosshair {
                        c.frame(&mut ctx, &mut scene, level, switches, goodwill)?;
                    }
                }
                // The gamepad's weapon wheel (#1834), while the level's
                // controls are live.
                if wheel_shown && let Some((wheel, slots)) = level.weapon_wheel() {
                    crate::weapon_wheel::draw(&mut ctx, &mut scene, &wheel, &slots)?;
                }
                let mut scene = compose(scene, intro, overlay.as_ref(), &mut ctx)?;
                // inventory-screen.md 3.1: over the rendered level.
                if let (Some(screen), Some(character)) = (inventory, level.character()) {
                    screen.draw(&mut ctx, &mut scene, character)?;
                }
                // pda-window.md 2.2: over the rendered level.
                if let Some(pda) = pda {
                    pda.draw(&mut ctx, &mut scene)?;
                }
                // talk-window.md 2: over the rendered level.
                if let Some(talk) = talk {
                    talk.draw(&mut ctx, &mut scene)?;
                }
                // hud-tutorials.md 2.2: the sequence over the level, the
                // HUD and the windows, under the cursor.
                let animations = level.level_lights().animations();
                self.sequences.draw(&mut ctx, &mut scene, animations)?;
                // Save-picture.md 3: the menu's cursor is drawn by its own
                // step, after the level, and stays.
                if let Some(menu) = menu {
                    crate::draw::cursor(&mut ctx, &mut scene, menu.cursor())?;
                }
                Ok(scene)
            }
        }
    }

    /// The texture files of the level shown, if any (tests: transcoding
    /// cost).
    pub fn level_texture_paths(&self) -> Option<Vec<String>> {
        match &self.phase {
            Some(Phase::Level { level, .. }) => Some(level.world().texture_paths()),
            _ => None,
        }
    }

    /// While the player's controls are live (the level shows with no
    /// loading image or intro over it): whether the crouch toggle is engaged
    /// (and in the low crouch), a sprint is requested and the sprint lock
    /// holds, and the touch buttons' toggles, which the touch controls
    /// show.
    pub fn level_controls(&self) -> Option<LevelControls> {
        match &self.phase {
            Some(Phase::Level {
                level,
                overlay: None,
                intro,
                menu: None,
                inventory,
                ..
            }) if intro.player.is_none()
                && !inventory.as_ref().is_some_and(|i| i.is_open())
                && !self.pda_open()
                && !self.talk_open()
                && !self.window.is_open() =>
            {
                let p = level.player().state();
                let (torch, night_vision) = level.torch_buttons();
                Some(LevelControls {
                    crouch: p.crouch_toggled,
                    low_crouch: p.crouch_toggled && p.posture == 2,
                    sprint: p.sprint_requested,
                    sprint_lock: level.controls().sprint_lock.locked(),
                    torch,
                    night_vision,
                    // The touch Use button shows for a character under
                    // the crosshair too (our design, #874).
                    usable: level.usable(),
                    slot_buttons: level.slot_buttons(),
                })
            }
            _ => None,
        }
    }

    /// Whether the frame shows the game's mouse cursor: the title menu and
    /// its screens, before a game and during one, the inventory screen and
    /// the PDA window (their scenes draw it). Platforms' touch controls
    /// drive the cursor then (the user's design, #856, #1359).
    pub fn cursor_shown(&self) -> bool {
        matches!(
            &self.phase,
            Some(Phase::Menu(_))
                | Some(Phase::Loading {
                    stages: NewGame::Closing(_),
                    ..
                })
                | Some(Phase::Level { menu: Some(_), .. })
        ) || self.inventory_open()
            || self.pda_open()
            || self.talk_open()
    }

    /// The save screen's name field (UI units) and whether it has focus,
    /// while it shows: a platform puts its text entry over it (the
    /// device's keyboard on touch screens; our design, #94).
    pub fn text_field(&self) -> Option<(volya_engine_formats::ui::layout::Rect, bool)> {
        match &self.phase {
            Some(Phase::Menu(_)) | Some(Phase::Level { menu: Some(_), .. }) => {
                self.screens.text_field()
            }
            _ => None,
        }
    }

    /// Whether the player character takes keyboard keys: its controls are
    /// live, or the inventory screen or the PDA window over the running
    /// level passes on the keys it doesn't use (inventory-screen.md 1.3,
    /// pda-window.md 6). Platforms forward
    /// keys pressed with Control then (it crouches).
    pub fn character_takes_keys(&self) -> bool {
        self.level_controls().is_some()
            || !self.window.is_open()
                && (matches!(&self.phase, Some(Phase::Level { inventory: Some(i), menu: None, .. }) if i.is_open())
                    || self.pda_over_level())
    }

    /// Whether the console is open (docs/behavior/console-window.md): it
    /// takes every key, and the platform reads the clipboard for an Insert
    /// press ([`Input::clipboard_read`]).
    pub fn console_open(&self) -> bool {
        self.window.is_open()
    }

    /// Whether a key bound to `console` would open the console over the
    /// main menu now: the menu has input (after the logo sequence, or over
    /// a level) and the console is closed (console-window.md section 1).
    /// The touch screen's Console button shows over the menu then (#642);
    /// in a level it shows with the level's controls.
    pub fn console_opens_over_menu(&self) -> bool {
        !self.window.is_open()
            && matches!(
                &self.phase,
                Some(Phase::Menu(_) | Phase::Level { menu: Some(_), .. })
            )
    }

    /// Whether the PDA window is open (pda-window.md).
    pub fn pda_open(&self) -> bool {
        matches!(&self.phase, Some(Phase::Level { pda: Some(p), .. }) if p.is_open())
    }

    /// Whether the PDA window is open over the running level with nothing
    /// over it (no menu, no console): the touch PDA button shows over it to
    /// close it (our design, #730).
    pub fn pda_over_level(&self) -> bool {
        !self.window.is_open()
            && matches!(&self.phase, Some(Phase::Level { pda: Some(p), menu: None, .. }) if p.is_open())
    }

    /// Whether the talk screen is open (talk-window-input.md).
    pub fn talk_open(&self) -> bool {
        matches!(&self.phase, Some(Phase::Level { talk: Some(t), .. }) if t.is_open())
    }

    /// Whether the inventory screen is open.
    pub fn inventory_open(&self) -> bool {
        matches!(&self.phase, Some(Phase::Level { inventory: Some(i), .. }) if i.is_open())
    }

    /// Test interface: puts an item of section `section` into the player's
    /// inventory, taken by the rules of player-state.md 3.3, with an id
    /// from the level (the simulation's pool), held by the character only:
    /// the game takes items from the world, which does not exist yet; this
    /// op is not a game action. Returns its id.
    pub fn give_item(&mut self, section: &str) -> io::Result<u16> {
        use crate::core::character::inventory::{InventoryItem, ItemConfig};
        let Some(Phase::Level { level, .. }) = &mut self.phase else {
            return Err(io::Error::other("no level"));
        };
        let config = ItemConfig::read(&self.data.system, section)?;
        // A detector reads its section as it is made (sound-detector.md 2.1).
        if crate::detector::is_detector(config.class_id.as_str()) {
            let detector =
                crate::core::detector::DetectorSection::read(&self.data.system, section)?;
            level.add_detector_section(detector);
        }
        // The specific character a PDA keeps (none without the simulation:
        // the unit tests' levels).
        let me = level.player_trader().map(|t| t.specific_character);
        let id = level.take_item_id()?;
        let character = level
            .character_mut()
            .ok_or_else(|| io::Error::other("no player character"))?;
        let item = InventoryItem::create(
            config,
            id,
            None,
            character.owner.id,
            me.as_ref().map_or("", |t| t.as_str()),
        );
        character.inventory.take(item);
        Ok(id)
    }

    /// Test interface: a hit on the player character (player-hits.md 2) of
    /// the type named `kind` with power `power`, on the player's model's bone
    /// `bone` (no bone without one), with armour piercing `armour_piercing`.
    /// Nothing in the game hits the player yet: zones' contact is #350,
    /// falls and radiation zones PS-2 (#246).
    pub fn hit_player(
        &mut self,
        kind: &str,
        power: f32,
        bone: Option<&str>,
        armour_piercing: f32,
    ) -> io::Result<()> {
        use crate::core::character::hits::{Hit, HitType};
        let Some(Phase::Level { level, .. }) = &mut self.phase else {
            return Err(io::Error::other("no level"));
        };
        let character = level
            .character()
            .ok_or_else(|| io::Error::other("no player character"))?;
        let bone = match bone {
            Some(name) => Some(
                character
                    .bone(name)
                    .ok_or_else(|| io::Error::other(format!("the model has no bone {name}")))?,
            ),
            None => None,
        };
        level.hit(Hit {
            kind: HitType::named(kind)?,
            power,
            bone,
            armour_piercing,
        })
    }

    /// Test interface: `wear` puts on an outfit with night vision (the
    /// first section of the configuration that is an outfit with a
    /// `nightvision_sect`, torch.md 15.1), given as [`App::give_item`] and
    /// moved to its slot; otherwise the worn outfit, if it has night
    /// vision, leaves the inventory. Returns the outfit's section.
    pub fn nightvision_outfit(&mut self, wear: bool) -> io::Result<Option<String>> {
        use crate::core::character::inventory::ItemConfig;
        use volya_engine_formats::object::Kind;
        if wear {
            let section = (self.data.system.sections())
                .filter_map(|s| ItemConfig::read(&self.data.system, s.name()).ok())
                .find(|c| c.class_id.kind() == Kind::Outfit && c.nightvision_sect.is_some())
                .map(|c| c.section)
                .ok_or_else(|| io::Error::other("no outfit with night vision"))?;
            let id = self.give_item(&section)?;
            let character = self.character_mut()?;
            if !character.inventory.move_to_slot_with_swap(id).succeeded() {
                return Err(io::Error::other(format!("{section} not worn")));
            }
            return Ok(Some(section));
        }
        let character = self.character_mut()?;
        let worn = (character.inventory.worn_outfit())
            .filter(|i| i.config.nightvision_sect.is_some())
            .map(|i| (i.id, i.config.section.clone()));
        Ok(worn.map(|(id, section)| {
            character.drop_item(id);
            section
        }))
    }

    fn character_mut(&mut self) -> io::Result<&mut crate::core::character::CharacterState> {
        match &mut self.phase {
            Some(Phase::Level { level, .. }) => level.character_mut(),
            _ => None,
        }
        .ok_or_else(|| io::Error::other("no player character"))
    }

    /// The level while one runs.
    pub fn level(&self) -> Option<&LevelScreen> {
        match &self.phase {
            Some(Phase::Level { level, .. }) => Some(level),
            _ => None,
        }
    }

    /// The level while one runs, to drive (tests).
    pub fn level_mut(&mut self) -> Option<&mut LevelScreen> {
        match &mut self.phase {
            Some(Phase::Level { level, .. }) => Some(level),
            _ => None,
        }
    }

    /// The game ends with this app (it is dropped next): the level's
    /// sounds leave `sounds`, which outlives it, as when the level is left,
    /// and with them what they share (the collision world the occlusion
    /// reads, #451: a game left from its level kept its 28 MB, and the next
    /// game's collision world couldn't reuse its arrays).
    pub fn end_sounds(&mut self, sounds: &mut crate::core::sound::system::SoundSystem) {
        if let Some(level_sounds) = self.level_sounds.take() {
            sounds.stop_all();
            level_sounds.discard(sounds);
        }
        if let Some(scripts) = &self.scripts {
            scripts.sounds().borrow_mut().discard_all(sounds);
        }
        sounds.occlusion_mut().level = None;
        self.sound_in_level = false;
    }

    pub fn quit_requested(&self) -> bool {
        if self.alt_f4 || self.quit {
            return true;
        }
        match &self.phase {
            Some(Phase::Menu(m)) => m.quit_requested(),
            Some(Phase::Level { menu: Some(m), .. }) => m.quit_requested(),
            _ => false,
        }
    }

    /// Stops every sound the app started.
    pub fn stop(&mut self, audio: &mut dyn AudioOut) {
        match &mut self.phase {
            Some(Phase::Startup(s)) => s.stop(audio),
            Some(Phase::Menu(m)) => m.stop(audio),
            Some(Phase::Level {
                overlay,
                intro,
                menu,
                ..
            }) => {
                if let Some(m) = menu {
                    m.stop(audio);
                }
                intro.stop(audio);
                if let Some(o) = overlay.take() {
                    o.end(audio);
                }
            }
            Some(Phase::Loading { .. }) | None => {}
        }
    }

    pub fn state(&self) -> AppState {
        let clock = self.clock;
        match &self.phase {
            None => AppState::Loaded { clock },
            Some(Phase::Startup(s)) => AppState::Startup {
                clock,
                startup: s.state(&self.data, clock),
            },
            Some(Phase::Menu(m)) => {
                let mut menu = self.screens.state(m, &self.data, clock);
                menu.error = self.error.clone().or(menu.error);
                AppState::Menu {
                    clock,
                    menu: Box::new(menu),
                }
            }
            Some(Phase::Loading {
                difficulty, stages, ..
            }) => AppState::Loading {
                clock,
                difficulty,
                loading: match stages {
                    NewGame::Closing(_) => None,
                    NewGame::Stages(l) => Some(l.screen().state()),
                },
            },
            Some(Phase::Level {
                level,
                overlay,
                intro,
                menu,
                inventory,
                pda,
                talk,
                ..
            }) => AppState::Level {
                clock,
                level: Box::new(level.state()),
                load_ms: self.load_ms,
                overlay_frames: overlay.as_ref().map_or(0, |o| o.frames_left),
                menu_asked: self.menu_asked,
                intro: intro.state(&self.data, clock),
                menu: menu
                    .as_ref()
                    .map(|m| Box::new(self.screens.state(m, &self.data, clock))),
                inventory: inventory
                    .as_ref()
                    .filter(|i| i.is_open())
                    .zip(level.character())
                    .map(|(i, c)| Box::new(i.state(c))),
                pda: (pda.as_ref())
                    .filter(|p| p.is_open())
                    .map(|p| Box::new(p.state())),
                talk: (talk.as_ref())
                    .filter(|t| t.is_open())
                    .map(|t| Box::new(t.state())),
                hint_line: (self.hint_line.shown).then(|| self.hint_line.text.clone()),
                sequence: self.sequences.state(clock).map(Box::new),
                indicators: {
                    let hud = self.hud.borrow();
                    hud.indicators()
                },
                custom_statics: (custom_statics::entries(&mut self.hud.borrow_mut()).into_iter())
                    .map(|e| e.name)
                    .collect(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::input::{Event, TouchPhase};
    use crate::fixture::{self, FakeAudio};

    fn press(input: &mut Input, key: Key) {
        input.handle(Event::Key { key, pressed: true });
        input.handle(Event::Key {
            key,
            pressed: false,
        });
    }

    #[test]
    fn alt_f4_quits_whatever_has_input() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 5000.0, &mut input, &mut audio);
        // A press and release within one frame does not count.
        input.handle(Event::Key {
            key: Key::LeftAlt,
            pressed: true,
        });
        press(&mut input, Key::F4);
        app.update(&tree, 5100.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.quit_requested());
        app.take_log_file();
        // Both down after the frame's events: a normal exit, during the
        // logos too.
        input.handle(Event::Key {
            key: Key::F4,
            pressed: true,
        });
        app.update(&tree, 5200.0, &mut input, &mut audio);
        assert!(app.quit_requested());
        assert!(matches!(app.state(), AppState::Startup { .. }));
        assert!(app.take_log_file().is_some());
        assert!(app.take_save().is_some());
    }

    #[test]
    fn startup_then_menu_then_quit() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        assert!(matches!(app.state(), AppState::Loaded { .. }));
        // The clock starts at the first update.
        app.update(&tree, 5000.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Startup { clock: 0, .. }));
        // Keys other than quit do nothing; a tap counts as quit.
        press(&mut input, Key::Enter);
        app.update(&tree, 5100.0, &mut input, &mut audio);
        input.end_frame();
        let AppState::Startup { startup, .. } = app.state() else {
            panic!()
        };
        assert_eq!(startup.item, 0);
        input.handle(Event::Touch {
            at: [1.0, 1.0],
            phase: TouchPhase::Start,
            time: 0.0,
        });
        app.update(&tree, 5200.0, &mut input, &mut audio);
        input.end_frame();
        let AppState::Startup { startup, .. } = app.state() else {
            panic!()
        };
        assert_eq!((startup.item, startup.skipped), (1, 1));
        // No cursor during the logos: touch stays direct (#108).
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(!app.cursor_shown() && scene.first("cursor").is_none());
        // Escape ends the last item: the menu shows in the same frame.
        press(&mut input, Key::Escape);
        app.update(&tree, 5300.0, &mut input, &mut audio);
        input.end_frame();
        let AppState::Menu { clock, menu, .. } = app.state() else {
            panic!()
        };
        assert_eq!(
            (clock, menu.menu.list, menu.menu.music.starts),
            (300, "menu_main", 1)
        );
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(scene.first("background").is_some());
        // The menu draws its cursor: trackpad emulation drives it (#1359).
        assert!(app.cursor_shown() && scene.first("cursor").is_some());
        app.take_log_file();
        press(&mut input, Key::Q);
        app.update(&tree, 5400.0, &mut input, &mut audio);
        assert!(app.quit_requested());
        assert!(audio.playing.is_empty());
        // The log file is written at the end (console-log.md 3.3).
        assert!(app.take_log_file().is_some());
    }

    #[test]
    fn the_display_colour_settings_give_every_frame_its_ramp() {
        // display-gamma.md 3.1, 3.2: the stored values from the first frame;
        // a variable executed later at once.
        let tree = fixture::tree();
        let mut data = fixture::data(&tree);
        data.set_user_config(b"rs_c_brightness 1.5\r\n".to_vec());
        let mut app = App::new(data).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 5000.0, &mut input, &mut audio);
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert_eq!(scene.ramp.map(|r| [r[0], r[128]]), Some([8192, 41088]));
        app.services.console_mut().exec("rs_c_brightness 1");
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert_eq!(scene.ramp, None);
        app.services.console_mut().exec("rs_c_gamma 0.5");
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert_eq!(scene.ramp.map(|r| r[64]), Some(4128));
    }

    #[test]
    fn settings_apply_volumes_and_options_open_from_the_menu() {
        let tree = fixture::tree();
        let mut data = fixture::data(&tree);
        data.set_user_config(
            b"snd_volume_music 0.5\r\nvid_mode 800x600\r\nbind forward kT\r\n".to_vec(),
        );
        assert_eq!(
            data.controls
                .bindings
                .controls(crate::controls::MoveAction::Forward)
                .collect::<Vec<_>>(),
            [Control::Key(Key::T)]
        );
        let mut app = App::new(data).unwrap();
        app.assets = fixture::assets();
        assert_eq!(app.video_mode(), Resolution::new(800, 600));
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        // Section 6.4: the volumes at once (built-in effects volume 1).
        assert_eq!(
            audio.volumes,
            [(Category::Effects, 1.0), (Category::Music, 0.5)]
        );
        for _ in 0..5 {
            press(&mut input, Key::Escape);
            app.update(&tree, 10.0, &mut input, &mut audio);
            input.end_frame();
        }
        // Options (item 3): the fixture has no options layout, so the menu
        // stays, saying why.
        for _ in 0..3 {
            press(&mut input, Key::Down);
            app.update(&tree, 20.0, &mut input, &mut audio);
            input.end_frame();
        }
        press(&mut input, Key::Enter);
        app.update(&tree, 30.0, &mut input, &mut audio);
        input.end_frame();
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("not in the menu")
        };
        assert!(menu.options.is_none());
        assert!(menu.error.unwrap().contains("ui_mm_opt.xml"));
        // Quitting stores the settings.
        press(&mut input, Key::Q);
        app.update(&tree, 40.0, &mut input, &mut audio);
        let saved = String::from_utf8(app.take_save().unwrap()).unwrap();
        assert!(
            saved.contains("snd_volume_music 0.5\r\n") && saved.contains("bind forward kT\r\n")
        );
    }

    #[test]
    fn a_difficulty_loads_the_new_game_or_returns_saying_why() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        for _ in 0..5 {
            press(&mut input, Key::Escape);
            app.update(&tree, 10.0, &mut input, &mut audio);
            input.end_frame();
        }
        assert!(matches!(app.state(), AppState::Menu { .. }));
        // New game, then the first difficulty.
        for t in [20.0, 30.0] {
            press(&mut input, Key::Enter);
            app.update(&tree, t, &mut input, &mut audio);
            input.end_frame();
        }
        let AppState::Loading {
            difficulty,
            loading: None,
            ..
        } = app.state()
        else {
            panic!("not closing the menu: {:?}", app.state())
        };
        assert_eq!(difficulty, "gd_novice");
        assert!(audio.playing.is_empty(), "the menu music stopped");
        // The last menu frame stays until the first caption begins.
        let res = Resolution::new(1024, 768);
        assert!(app.scene(&tree, res).unwrap().first("background").is_some());

        // One caption per frame: a first New Game starts with prefetching.
        let caption = |app: &App| match app.state() {
            AppState::Loading {
                loading: Some(l), ..
            } => (l.captions, l.caption),
            s => panic!("not loading: {s:?}"),
        };
        // Script API B 4.1, 4.5: the level start's loading phase is open,
        // and the game type the New Game's option gives.
        {
            let services = app.services().borrow();
            assert!(!services.app_ready());
            assert_eq!(
                services.game_type,
                crate::script::services::GameType::Single
            );
        }
        app.update(&tree, 40.0, &mut input, &mut audio);
        assert_eq!(caption(&app), (1, "Кэширование объектов...".into()));
        // console-diagnostics.md 2.4: each caption's phase lines.
        let last = |app: &App| {
            app.console()
                .log()
                .iter()
                .rev()
                .take(3)
                .rev()
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            last(&app),
            [
                "* phase time: 0 ms",
                "* phase cmem: 0 K",
                "Кэширование объектов..."
            ]
        );
        let scene = app.scene(&tree, res).unwrap();
        assert!(scene.first("background").is_none(), "menu gone");
        assert_eq!(scene.layer("loading strip").count(), 40);
        app.update(&tree, 50.0, &mut input, &mut audio);
        assert_eq!(caption(&app), (2, "Сервер: Старт...".into()));
        assert_eq!(
            last(&app),
            [
                "* phase time: 10 ms",
                "* phase cmem: 0 K",
                "Сервер: Старт..."
            ]
        );
        // Each caption's figure kept by its id, for the suites' comparison
        // with the original's (docs/architecture/memory.md).
        assert_eq!(
            app.load_memory().captions,
            [("st_prefetching_objects", 0), ("st_server_starting", 0)]
        );
        app.update(&tree, 60.0, &mut input, &mut audio);
        app.update(&tree, 70.0, &mut input, &mut audio);
        assert_eq!(caption(&app), (4, "st_creating_new_game...".into()));
        // The fixture has no spawn file: back to the menu, saying why.
        app.update(&tree, 80.0, &mut input, &mut audio);
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("not in the menu: {:?}", app.state())
        };
        assert!(menu.error.clone().unwrap().contains("spawn"), "error");
        assert_eq!(menu.menu.list, "menu_main");
        // The load ended: its phase pair, then the level start's loading
        // phase, the last, closes, running `stat_memory` once
        // (console-diagnostics.md 2.4, script API B 4.1).
        let log = app.console().log().to_vec();
        let pair = log
            .iter()
            .rposition(|l| l.starts_with("* phase time: "))
            .unwrap();
        assert_eq!(log[pair - 1], "st_creating_new_game...");
        assert_eq!(log[pair + 1], "* phase cmem: 0 K");
        assert!(
            log[pair + 2].starts_with("* [win32]: "),
            "{:?}",
            &log[pair..]
        );
        let runs = log[pair..].iter().filter(|l| l.starts_with("* [win32]: "));
        assert_eq!(runs.count(), 1);
        assert!(app.services().borrow().app_ready());
        assert!(audio.master_gains.is_empty(), "never muted");

        // A later New Game of the same type skips prefetching.
        for t in [90.0, 100.0, 110.0] {
            press(&mut input, Key::Enter);
            app.update(&tree, t, &mut input, &mut audio);
            input.end_frame();
        }
        assert_eq!(caption(&app), (1, "Сервер: Старт...".into()));
    }

    #[test]
    fn the_intro_starts_under_the_last_two_overlay_frames_once() {
        let tree = fixture::tree();
        let data = fixture::data(&tree);
        let mut audio = FakeAudio::default();
        let mut intro = Intro::default();
        let mut started = None;
        for (frame, left) in (1..OVERLAY_FRAMES).rev().enumerate() {
            let paused = intro
                .frame(&data, frame as u64 * 16, Some(left), 0, &mut audio)
                .unwrap();
            if started.is_none() && intro.player.is_some() {
                started = Some(left);
            }
            // `pause_state on`: game time paused from its first frame.
            assert_eq!(paused, intro.player.is_some(), "{left} left");
        }
        assert_eq!(started, Some(2));
        // Its sound pair starts with the video (no delay), under the
        // muting the overlay set.
        let files: Vec<&str> = audio.started.iter().map(|(_, f, _)| f.as_str()).collect();
        assert_eq!(
            files,
            [
                "gamedata\\sounds\\v\\intro_l.ogg",
                "gamedata\\sounds\\v\\intro_r.ogg"
            ]
        );
        // After the overlay: plays its 3 s, then the level resumes; it is
        // not started again.
        let start = u64::from(OVERLAY_FRAMES - 3) * 16;
        assert!(
            intro
                .frame(&data, start + 2999, None, 0, &mut audio)
                .unwrap()
        );
        assert!(
            !intro
                .frame(&data, start + 3000, None, 0, &mut audio)
                .unwrap()
        );
        assert!(intro.player.is_none());
        assert!(audio.playing.is_empty(), "its sounds ended");
        assert!(!intro.frame(&data, 4000, Some(1), 0, &mut audio).unwrap());
        assert!(intro.player.is_none());
    }

    #[test]
    fn a_level_frame_is_level_then_intro_then_loading_image() {
        let tree = fixture::tree();
        let data = fixture::data(&tree);
        let mut audio = FakeAudio::default();
        let mut intro = Intro::default();
        let overlay = Overlay::new(LoadingScreen::default(), &mut audio);
        let mut assets = fixture::assets();
        let resolution = Resolution::new(1024, 768);
        let mut ctx = Ctx {
            tree: &tree,
            data: &data,
            assets: &mut assets,
            resolution,
            surface: crate::draw::Surface::screen(resolution),
            clock_ms: 16,
        };
        let level = || {
            let mut s = Scene::new(resolution);
            s.sprites
                .push(splash_scene(resolution, (1, 1)).sprites[0].clone());
            s.sprites[0].layer = "level".into();
            s
        };
        let layers = |s: &Scene| {
            let mut l: Vec<String> = s.sprites.iter().map(|s| s.layer.clone()).collect();
            l.dedup();
            l
        };
        let s = compose(level(), &intro, Some(&overlay), &mut ctx).unwrap();
        assert_eq!(layers(&s)[..2], ["level", "loading background"]);
        // The intro starts under the last two overlay frames.
        intro.frame(&data, 0, Some(2), 0, &mut audio).unwrap();
        let s = compose(level(), &intro, Some(&overlay), &mut ctx).unwrap();
        assert_eq!(
            layers(&s)[..5],
            [
                "level",
                "background",
                "video",
                "loading background",
                "loading strip"
            ]
        );
        let s = compose(level(), &intro, None, &mut ctx).unwrap();
        assert_eq!(layers(&s), ["level", "background", "video"]);
    }

    #[test]
    fn the_intro_draws_over_the_level_and_a_quit_press_skips_it() {
        let tree = fixture::tree();
        let data = fixture::data(&tree);
        let mut audio = FakeAudio::default();
        let mut intro = Intro::default();
        assert!(intro.frame(&data, 0, Some(2), 0, &mut audio).unwrap());
        let mut assets = fixture::assets();
        let mut ctx = Ctx {
            tree: &tree,
            data: &data,
            assets: &mut assets,
            resolution: Resolution::new(1024, 768),
            surface: crate::draw::Surface::screen(Resolution::new(1024, 768)),
            clock_ms: 16,
        };
        let mut scene = Scene::new(ctx.resolution);
        intro.draw(&mut ctx, &mut scene).unwrap();
        let layers: Vec<&str> = scene.sprites.iter().map(|s| s.layer.as_str()).collect();
        assert_eq!(layers, ["background", "video"]);
        assert_eq!(
            scene.first("video").unwrap().texture,
            TextureId::Video {
                path: "gamedata\\textures\\intro\\intro_stalker.ogm".into(),
                start_ms: 0,
                looping: false
            }
        );
        assert_eq!(intro.state(&data, 16).unwrap().items, 1);
        // Escape (a gamepad's east or Menu button too) or a touch: one press
        // ends the only item, its sounds stop and game time runs again.
        for button in [
            crate::core::input::GamepadButton::East,
            crate::core::input::GamepadButton::Menu,
        ] {
            let mut input = Input::new();
            input.handle(Event::GamepadButton {
                button,
                pressed: true,
            });
            assert_eq!(quit_presses(&data, &input), 1, "{button:?}");
        }
        assert!(!intro.frame(&data, 32, Some(1), 1, &mut audio).unwrap());
        assert!(intro.player.is_none());
        assert!(audio.playing.is_empty());
        let mut input = Input::new();
        press(&mut input, Key::Escape);
        assert_eq!(quit_presses(&data, &input), 1);
        let mut input = Input::new();
        input.handle(Event::Touch {
            at: [1.0, 1.0],
            phase: TouchPhase::Start,
            time: 0.0,
        });
        assert_eq!(quit_presses(&data, &input), 1);
        let mut input = Input::new();
        press(&mut input, Key::Enter);
        assert_eq!(quit_presses(&data, &input), 0, "other keys do nothing");
    }

    #[test]
    fn the_overlay_mutes_for_thirty_frames_or_until_left() {
        let mut audio = FakeAudio::default();
        let mut overlay = Some(Overlay::new(LoadingScreen::default(), &mut audio));
        let mut frames = 0;
        while let Some(o) = overlay {
            frames += 1;
            assert_eq!(audio.master_gains, [0.0], "muted on frame {frames}");
            overlay = o.next_frame(&mut audio);
        }
        assert_eq!(frames, 30);
        assert_eq!(audio.master_gains, [0.0, 1.0]);
        // Leaving the level during the overlay un-mutes at once.
        let mut audio = FakeAudio::default();
        let o = Overlay::new(LoadingScreen::default(), &mut audio);
        o.next_frame(&mut audio).unwrap().end(&mut audio);
        assert_eq!(audio.master_gains, [0.0, 1.0]);
    }

    /// An app in an empty level whose controls are live.
    fn in_level() -> (fixture::MemVfs, App, Input, FakeAudio) {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        let controls = app.data.controls.clone();
        app.phase = Some(Phase::Level {
            level: Box::new(LevelScreen::empty(controls, 0)),
            overlay: None,
            intro: Intro::default(),
            menu: None,
            inventory: None,
            pda: None,
            talk: None,
            dropped: Vec::new(),
        });
        app.update(&tree, 16.0, &mut input, &mut audio);
        assert!(app.level_controls().is_some(), "the controls are live");
        assert!(!app.cursor_shown(), "no cursor in the level");
        (tree, app, input, audio)
    }

    /// r1-settings-scope.md 2.2: `rs_vis_distance` scales the far plane
    /// from the next frame (view-projection.md 2.1; the empty level's
    /// weather has 100 m).
    #[test]
    fn the_view_distance_scales_the_far_plane() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let far = |app: &App| match &app.phase {
            Some(Phase::Level { level, .. }) => level.far_plane(),
            _ => panic!("not in a level"),
        };
        assert_eq!(far(&app), 100.0);
        app.services.console_mut().exec("rs_vis_distance 0.5");
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(far(&app), 50.0);
    }

    /// #566: the camera pass before a level's frame is drawn takes the
    /// frame's size, the video mode, not a size of its own: its size
    /// thresholds (object-detail-level.md 1) are the 1920 × 1080 frame's
    /// from the first update after a video restart to it.
    #[test]
    fn the_camera_pass_takes_the_video_mode() {
        let (tree, mut app, mut input, mut audio) = in_level();
        app.set_supersample(1);
        app.set_video_mode(Resolution::new(1920, 1080));
        app.update(&tree, 32.0, &mut input, &mut audio);
        let Some(Phase::Level { level, .. }) = &app.phase else {
            panic!("not in a level");
        };
        let [lod, a, b] = geometry_lod(&app.services.console());
        let fov = crate::core::camera::FOV_Y_DEGREES;
        let expected = volya_engine_formats::level::Thresholds::new(1920, 1080, fov, lod, a, b);
        assert_eq!(level.visibility().thresholds(), Some(&expected));
    }

    /// `r1_lmodel_lerp`: 0.1 built in, the stored value; one out of
    /// 0 … 0.333 is rejected.
    #[test]
    fn r1_lmodel_lerp_is_read() {
        let tree = fixture::tree();
        let app = App::new(fixture::data(&tree)).unwrap();
        assert_eq!(lmodel_lerp(&app.services.console()), 0.1);
        app.services.console_mut().exec("r1_lmodel_lerp 0.25");
        assert_eq!(lmodel_lerp(&app.services.console()), 0.25);
        app.services.console_mut().exec("r1_lmodel_lerp 1");
        assert_eq!(lmodel_lerp(&app.services.console()), 0.25);
    }

    /// `rs_fullscreen` is the page's full screen (our deviation): it
    /// follows the page, a video restart asks for it where it differs, and
    /// where the page can't be in full screen it is kept and nothing asked.
    #[test]
    fn rs_fullscreen_is_the_pages_full_screen() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.set_full_screen(false, true);
        assert!(!app.services.console().on("rs_fullscreen"));
        app.services.console_mut().exec("rs_fullscreen on");
        let request =
            |app: &App| display_mode_request(&app.services.console(), app.page_full_screen);
        assert_eq!(request(&app), Some(true));
        app.set_full_screen(true, true);
        assert_eq!(request(&app), None);
        app.set_full_screen(false, false);
        assert!(app.services.console().on("rs_fullscreen"), "kept");
        assert_eq!(request(&app), None);
    }

    fn menu_open(app: &App) -> bool {
        matches!(app.state(), AppState::Level { menu: Some(_), .. })
    }

    /// An app in an empty level with a player character holding bread and
    /// an inventory screen, its controls bound as the game's defaults are
    /// (`inventory` I, `forward` W, `wpn_fire` the left button).
    fn in_level_with_inventory() -> (fixture::MemVfs, App, Input, FakeAudio) {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        let mut controls = app.data.controls.clone();
        controls.bindings = crate::controls::Bindings::read(&[
            b"bind inventory kI\nbind forward kW\nbind wpn_fire mouse1\nbind drop kG\n\
              bind active_jobs kP\nbind map kM\nbind contacts kH\nbind use kF\n",
        ]);
        let character = crate::inventory_screen::tests::character(&[("bread", 5, 3)]);
        let xga = Resolution::new(1024, 768);
        let inventory = InventoryScreen::load(&tree, &app.data, xga).unwrap();
        let fonts = app.assets.fonts(&tree, &app.data, xga.height).unwrap();
        let pda = PdaWindow::load(&tree, &app.data, xga, fonts).unwrap();
        let talk = TalkWindow::load(&tree, &app.data, xga, fonts).unwrap();
        let trade = TradeWindow::load(&tree, &app.data, xga).unwrap();
        app.phase = Some(Phase::Level {
            level: Box::new(LevelScreen::empty(controls, 0).with_character(character)),
            overlay: None,
            intro: Intro::default(),
            menu: None,
            inventory: Some(Box::new(inventory)),
            pda: Some(Box::new(pda)),
            talk: Some(Box::new(TalkScreen::new(talk, trade))),
            dropped: Vec::new(),
        });
        // The level's HUD, as a load's end loads it.
        app.hud.borrow_mut().load();
        app.update(&tree, 16.0, &mut input, &mut audio);
        (tree, app, input, audio)
    }

    /// How many log lines are `line`.
    fn logged(app: &App, line: &str) -> usize {
        app.console().log().iter().filter(|l| *l == line).count()
    }

    /// sav.md 1.4 steps 3 and 4: the writer remembers the name as the
    /// last save before anything else, so a save that is then not written
    /// leaves it named; a name of `L` bytes with `L` ≥ 258, or `L` + 4 >
    /// 519 − 2·`P` for a folder path of `P` bytes, ends the game with
    /// nothing written. A save the engine cannot build ends the game with
    /// the reason, nothing written (docs/architecture/screens.md, Fatal
    /// errors).
    #[test]
    fn save_remembers_the_name_first_and_a_name_too_long_is_fatal() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        // The unit tests' empty level, without a spawn file, has no save
        // to build: nothing is written, the game ends, yet the name is
        // remembered, lower-cased by the console (save-load-screens.md
        // 8.1).
        app.exec("save Probe");
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(app.console().last_save(), Some("probe"));
        assert!(app.take_written_saves().is_empty());
        assert!(matches!(app.state(), AppState::Menu { .. }));
        assert_eq!(
            logged(
                &app,
                "[error]Arguments     : Cannot build the saved game 'probe': no spawn file"
            ),
            1
        );

        for (folder, longest) in [("", 257), (&*"p".repeat(200), 115)] {
            // The longest name passes the check: its save is built, which
            // the empty level can't do.
            let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
            app.set_saved_games(SavedGames::default().with_folder(folder));
            let name = "a".repeat(longest);
            app.exec(&format!("save {name}"));
            app.update(&tree, 32.0, &mut input, &mut audio);
            let why = format!(
                "[error]Arguments     : Cannot build the saved game '{name}': no spawn file"
            );
            assert_eq!(logged(&app, &why), 1, "{longest}");
            assert_eq!(
                logged(&app, "[error]Arguments     : error handler is invoked!"),
                0
            );

            let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
            app.set_saved_games(SavedGames::default().with_folder(folder));
            let name = "я".repeat(longest + 1);
            app.exec(&format!("save {name}"));
            app.update(&tree, 48.0, &mut input, &mut audio);
            assert!(matches!(app.state(), AppState::Menu { .. }), "{longest}");
            assert!(logged(&app, "[error]Arguments     : error handler is invoked!") == 1);
            assert_eq!(app.console().last_save(), Some(&*name));
            assert!(app.take_written_saves().is_empty());
        }
    }

    /// sav.md 1.4 steps 6 and 7: the writer's success line follows a write
    /// done and one that could not open the file (after console-log.md
    /// 3.9's line, the file not listed); a write failing once the file is
    /// open ends the game.
    #[test]
    fn save_writes_are_logged_as_the_platform_reports_them() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.set_saved_games(SavedGames::default().with_folder("root\\savedgames\\"));
        let write = |app: &mut App, name: &str| {
            let path = crate::saved_games::save_path(name);
            app.screens
                .write_save(&path, crate::saved_games::tests::VALID.to_vec());
            app.saving.push((path, name.to_owned()));
        };
        write(&mut app, "a");
        write(&mut app, "b");
        app.save_written("a.sav", Ok(()));
        let denied = WriteFailure::Open("Permission denied".into());
        app.save_written("b.sav", Err(denied));
        let log = app.console().log().to_vec();
        assert_eq!(
            log.iter().rev().take(3).rev().collect::<Vec<_>>(),
            [
                "* Game a.sav is successfully saved to file 'root\\savedgames\\a.sav'",
                "!Can't write file: 'root\\savedgames\\b.sav'. Error: 'Permission denied'.",
                "* Game b.sav is successfully saved to file 'root\\savedgames\\b.sav'",
            ]
        );
        let rows = app.saved_games().rows(false);
        assert_eq!(rows.iter().map(|r| &*r.name).collect::<Vec<_>>(), ["a"]);

        write(&mut app, "c");
        app.save_written("c.sav", Err(WriteFailure::Write("Quota exceeded".into())));
        assert_eq!(
            logged(
                &app,
                "* Game c.sav is successfully saved to file 'root\\savedgames\\c.sav'"
            ),
            0
        );
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Menu { .. }));
        assert_eq!(
            logged(
                &app,
                "[error]Arguments     : Can't write mem block to file. Disk maybe full. Quota exceeded"
            ),
            1
        );
    }

    /// save-load-screens.md 8.1: `save` refused with only its log line
    /// without a game, for a name holding a forbidden character, and with
    /// the player character dead; nothing written.
    #[test]
    fn save_is_refused_without_a_game_a_valid_name_or_a_live_player() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        app.exec("save x");
        app.update(&tree, 10.0, &mut input, &mut audio);
        assert_eq!(logged(&app, "for single-mode only"), 1);

        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        for name in [
            "a/b", "a\\b", "a:b", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b",
        ] {
            app.exec(&format!("save {name}"));
        }
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(logged(&app, "invalid file name"), 9);
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!("not in a level")
        };
        level.character_mut().unwrap().conditions.health = 0.0;
        app.exec("save x");
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert_eq!(
            logged(&app, "cannot make saved game because actor is dead :("),
            1
        );
        assert!(app.take_written_saves().is_empty());
        assert!(app.saved_games().files().is_empty());
        assert_eq!(app.console().last_save(), None);
    }

    /// hud-crosshair.md 2, 3, 6: with bread in the hands the crosshair is
    /// the aim-point picture `ui\cursor`, white, centred on the screen;
    /// `hud_crosshair off`, the crosshair switch off or an inventory screen
    /// hide it.
    #[test]
    fn the_crosshair_shows_the_aim_point_picture_unless_hidden() {
        use crate::hud_crosshair::{AIM_POINT_LAYER, CROSS_LAYER, WHITE};
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let xga = Resolution::new(1024, 768);
        let aim = |app: &mut App| {
            let scene = app.scene(&tree, xga).unwrap();
            assert_eq!(scene.layer(CROSS_LAYER).count(), 0);
            scene.first(AIM_POINT_LAYER).cloned()
        };
        let sprite = aim(&mut app).expect("the aim-point picture");
        assert_eq!(
            sprite.texture,
            TextureId::Image {
                path: "gamedata\\textures\\ui\\cursor.dds".into()
            }
        );
        assert_eq!(sprite.color, WHITE);
        let b = sprite.bounds();
        let centre = [(b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5];
        assert!((centre[0] - 512.0).abs() < 0.01 && (centre[1] - 384.0).abs() < 0.01);
        app.exec("hud_crosshair off");
        assert_eq!(aim(&mut app), None);
        app.exec("hud_crosshair on");
        assert!(aim(&mut app).is_some());
        app.hud
            .borrow_mut()
            .level_interface
            .as_mut()
            .unwrap()
            .crosshair = false;
        assert_eq!(aim(&mut app), None);
        app.hud
            .borrow_mut()
            .level_interface
            .as_mut()
            .unwrap()
            .crosshair = true;
        assert!(aim(&mut app).is_some());
        press(&mut input, Key::I);
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(app.inventory_open());
        assert_eq!(aim(&mut app), None);
    }

    /// hud-warning-icons.md 3, 4.2, 5: radiation 0.3 shows the radiation
    /// icon at the next frame number that is a multiple of 5, in (127, 255,
    /// 0), at the column's bottom place; hidden indicators or an inventory
    /// screen hide the column, which keeps its state.
    #[test]
    fn the_warning_column_shows_the_radiation_icon() {
        use crate::hud_warning_icons::LAYER;
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let xga = Resolution::new(1024, 768);
        let icons = |app: &mut App| {
            let scene = app.scene(&tree, xga).unwrap();
            scene.layer(LAYER).cloned().collect::<Vec<_>>()
        };
        let level = app.level_mut().unwrap();
        let conditions = &mut level.character_mut().unwrap().conditions;
        conditions.satiety = 1.0;
        conditions.radiation = 0.3;
        while !app.level_mut().unwrap().frame_number().is_multiple_of(5) {
            assert!(icons(&mut app).is_empty());
            app.update(&tree, 16.0, &mut input, &mut audio);
        }
        let shown = icons(&mut app);
        assert_eq!(shown.len(), 1);
        assert_eq!(
            shown[0].color,
            volya_engine_formats::ui::Color::rgba(127, 255, 0, 255)
        );
        let b = shown[0].bounds();
        assert_eq!([b[0], b[1]], [956.5, 490.5]);
        let li = |app: &mut App, on: bool| {
            app.hud
                .borrow_mut()
                .level_interface
                .as_mut()
                .unwrap()
                .indicators = on;
        };
        li(&mut app, false);
        assert!(icons(&mut app).is_empty());
        li(&mut app, true);
        assert_eq!(icons(&mut app).len(), 1);
        press(&mut input, Key::I);
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(app.inventory_open());
        assert!(icons(&mut app).is_empty());
    }

    /// The text of the save's HUD message while it shows.
    fn game_saved(app: &App) -> Option<String> {
        (custom_statics::entries(&mut app.hud.borrow_mut()).into_iter())
            .find(|e| e.name == crate::custom_statics::GAME_SAVED)
            .map(|e| e.text)
    }

    /// save-load-screens.md 8.3: after `save N` the HUD shows
    /// "<st_game_saved>: N", `N` lower-cased by the console (8.1), in the
    /// static `game_saved`, drawn in its
    /// rectangle, colour and alignment, for 3 s of the world clock, which
    /// stands still under the menu; a new save's message replaces it and
    /// restarts the 3 s. A refused save shows none (sav.md 1.4 step 1).
    /// The unit tests' empty level can't build a save, which ends the game
    /// (docs/architecture/screens.md, Fatal errors): the message after a
    /// save is shown by `save`'s own step ([`App::game_saved_message`]).
    #[test]
    fn save_shows_the_game_saved_message_for_three_seconds_of_play() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("save a:b");
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(game_saved(&app), None, "refused");
        app.game_saved_message("probe");
        app.update(&tree, 48.0, &mut input, &mut audio);
        let start = app.global_clock.now();
        assert_eq!(game_saved(&app).as_deref(), Some("игра сохранена: probe"));
        let AppState::Level { custom_statics, .. } = app.state() else {
            panic!("not in the level")
        };
        assert_eq!(custom_statics, ["game_saved"]);
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        let glyphs: Vec<_> = (scene.sprites.iter())
            .filter(|s| s.layer == crate::custom_statics::LAYER)
            .collect();
        // A glyph for each of "игра сохранена: probe"'s characters.
        assert_eq!(glyphs.len(), "игра сохранена: probe".chars().count());
        let colour = volya_engine_formats::ui::Color::rgba(240, 217, 182, 255);
        let first = glyphs[0].color;
        assert!(glyphs.iter().all(|g| g.color == colour), "{first:?}");
        let xs = glyphs.iter().flat_map(|g| g.corners.iter().map(|c| c[0]));
        let (left, right) = xs.fold((f32::MAX, f32::MIN), |(l, r), x| (l.min(x), r.max(x)));
        assert!(left > 100.0 && right < 900.0, "{left}..{right}");
        // Centred in (100, 730, 800, 30): equal margins either side.
        let (margin_left, margin_right) = (left - 100.0, 900.0 - right);
        assert!((margin_left - margin_right).abs() < 1.0, "{left}..{right}");
        let ys = glyphs.iter().flat_map(|g| g.corners.iter().map(|c| c[1]));
        let top = ys.fold(f32::MAX, f32::min);
        assert!((730.0..760.0).contains(&top), "{top}");

        // Under the menu the world clock stands still: still shown after
        // returning to the game.
        app.update(&tree, 64.0, &mut input, &mut audio);
        app.update(&tree, 80.0, &mut input, &mut audio);
        app.exec("main_menu on");
        app.update(&tree, 1048.0, &mut input, &mut audio);
        assert!(menu_open(&app));
        app.update(&tree, 20_000.0, &mut input, &mut audio);
        app.exec("main_menu off");
        app.update(&tree, 20_016.0, &mut input, &mut audio);
        assert!(!menu_open(&app));
        assert!(app.global_clock.now() < start + 3000);
        assert!(game_saved(&app).is_some(), "the paused time is not counted");
        // A new save replaces the message and restarts its 3 s.
        app.game_saved_message("second");
        app.update(&tree, 20_032.0, &mut input, &mut audio);
        let restart = app.global_clock.now();
        let mut t = 20_032.0;
        while app.global_clock.now() < start + 3100 {
            t += 16.0;
            app.update(&tree, t, &mut input, &mut audio);
        }
        assert_eq!(game_saved(&app).as_deref(), Some("игра сохранена: second"));
        let entries = custom_statics::entries(&mut app.hud.borrow_mut());
        assert_eq!(entries.len(), 1, "replaced");
        while app.global_clock.now() < restart + 2900 {
            assert!(game_saved(&app).is_some());
            t += 16.0;
            app.update(&tree, t, &mut input, &mut audio);
        }
        for _ in 0..20 {
            t += 16.0;
            app.update(&tree, t, &mut input, &mut audio);
        }
        assert_eq!(game_saved(&app), None, "gone 3 s after the save");
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(!(scene.sprites.iter()).any(|s| s.layer == crate::custom_statics::LAYER));
    }

    /// hud-game-log.md 3 and 4: a news item added to the player's news
    /// makes its line in the log: its icon and text at the list's bottom
    /// (7), the next line stacked under it; drawn over the inventory, not
    /// while the PDA shows.
    #[test]
    fn news_shows_in_the_hud_game_log() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let news = |text: &str| {
            let mut item = crate::core::news::NewsItem::news(
                crate::data::encode(text),
                b"ui\\ui_iconsTotal".to_vec(),
                [0.0, 94.0, 83.0, 47.0],
                3000,
            );
            item.time = 63_471_533_400_000;
            item
        };
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!("not in the level")
        };
        level.add_news_line(news("a\\nb"));
        app.update(&tree, 32.0, &mut input, &mut audio);
        let xga = Resolution::new(1024, 768);
        let layer = |scene: &Scene| -> Vec<Sprite> {
            (scene.sprites.iter())
                .filter(|s| s.layer == crate::game_log::LAYER)
                .cloned()
                .collect()
        };
        let sprites = layer(&app.scene(&tree, xga).unwrap());
        // The icon, then the glyphs of "05:30 a" and "b" on two text lines
        // of the fixture font's 22: the line 44 high, at y = 635 - 44.
        assert_eq!(sprites.len(), 1 + "05:30 ab".len(), "{sprites:?}");
        let icon = &sprites[0];
        assert_eq!(icon.corners[0], [15.0 - 0.5, 594.0 - 0.5], "{icon:?}");
        assert_eq!(icon.corners[2], [64.0 - 0.5, 623.0 - 0.5], "{icon:?}");
        let white = volya_engine_formats::ui::Color::WHITE;
        assert!(sprites.iter().all(|s| s.color == white));
        let left = |s: &Sprite| s.corners.iter().map(|c| c[0]).fold(f32::MAX, f32::min);
        let top = |s: &Sprite| s.corners.iter().map(|c| c[1]).fold(f32::MAX, f32::min);
        assert!((left(&sprites[1]) - 74.0).abs() <= 1.0, "{:?}", sprites[1]);
        assert!((top(&sprites[1]) - 591.0).abs() <= 1.0, "{:?}", sprites[1]);
        assert!((top(&sprites[8]) - 613.0).abs() <= 1.0, "{:?}", sprites[8]);

        // A second line: the first moves up by its height + 3.
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!("not in the level")
        };
        level.add_news_line(news("c"));
        app.update(&tree, 48.0, &mut input, &mut audio);
        let sprites = layer(&app.scene(&tree, xga).unwrap());
        assert_eq!(sprites.len(), 2 + "05:30 ab05:30 c".len());
        assert_eq!(sprites[0].corners[0][1], 594.0 - 32.0 - 0.5);

        // Over the inventory; not while the PDA shows.
        press(&mut input, Key::I);
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        assert!(!layer(&app.scene(&tree, xga).unwrap()).is_empty());
        press(&mut input, Key::I);
        app.update(&tree, 80.0, &mut input, &mut audio);
        input.end_frame();
        press(&mut input, Key::M);
        app.update(&tree, 96.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.pda_open());
        assert!(layer(&app.scene(&tree, xga).unwrap()).is_empty());
    }

    /// hud-game-log.md 2.2, 4.3, 4.4: lines taller than the list (seven of
    /// 29 and one of 44 in the fixture's font: 7 × 32 + 47 = 271) show the
    /// list's scroll bar at its right edge, over them; fewer show none.
    #[test]
    fn the_game_log_shows_its_scroll_bar_while_its_lines_overflow() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let news = |text: &str| {
            crate::core::news::NewsItem::news(
                crate::data::encode(text),
                b"ui\\ui_iconsTotal".to_vec(),
                [0.0, 94.0, 83.0, 47.0],
                3000,
            )
        };
        let xga = Resolution::new(1024, 768);
        let bar = |app: &mut App| -> usize {
            let scene = app.scene(&tree, xga).unwrap();
            (scene.sprites.iter())
                .filter(|s| s.layer == crate::game_log::LAYER)
                .filter(|s| s.corners.iter().all(|c| c[0] >= 799.0 - 0.5))
                .count()
        };
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!("not in the level")
        };
        level.add_news_line(news("a\\nb"));
        for _ in 0..6 {
            level.add_news_line(news("x"));
        }
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(bar(&mut app), 0, "224 high");
        assert_eq!(app.game_log.lines.len(), 7);
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!("not in the level")
        };
        level.add_news_line(news("x"));
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert_eq!(bar(&mut app), 4, "the track, the box and the arrows");
        assert_eq!(app.game_log.lines.len(), 8);
    }

    /// A frame's image as the platform hands it: one colour, 320 × 240.
    fn give_frame(app: &mut App) {
        app.picture_frame(320, 240, [90, 60, 30, 255].repeat(320 * 240));
    }

    /// The pictures written since the last call.
    fn pictures(app: &mut App) -> Vec<(String, Vec<u8>)> {
        (app.take_written_saves().into_iter())
            .filter(|(p, _)| p.ends_with(".dds"))
            .map(|(p, b)| (p, b.to_vec()))
            .collect()
    }

    /// Save-picture.md 1–4: a picture request in frame F hides the console;
    /// frame F + 1's image is asked for; at the start of frame F + 2 the
    /// console shows again and `<name>.dds`, lower-cased, is written from
    /// that image: 128 × 128 DXT1, one level, listed at once. Once only.
    #[test]
    fn a_save_picture_is_the_next_frames_image() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("bind console kGRAVE");
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        assert!(app.console_open());
        let xga = Resolution::new(1024, 768);
        app.request_picture("Moy_Sejv");
        assert!(!app.console_open(), "hidden by the request");
        assert!(!app.scene(&tree, xga).unwrap().picture, "frame F");
        frame(&mut app, &mut input);
        assert!(!app.console_open());
        assert!(app.scene(&tree, xga).unwrap().picture, "frame F + 1");
        give_frame(&mut app);
        assert!(pictures(&mut app).is_empty(), "not before F + 2");
        frame(&mut app, &mut input);
        assert!(app.console_open(), "shown again");
        assert!(!app.scene(&tree, xga).unwrap().picture);
        let written = pictures(&mut app);
        assert_eq!(written.len(), 1);
        let (path, file) = &written[0];
        assert_eq!(path, "moy_sejv.dds");
        let dds = volya_engine_formats::dds::Dds::parse(file).unwrap();
        assert_eq!((dds.width, dds.height, dds.mip_levels), (128, 128, 1));
        assert_eq!(dds.format, volya_engine_formats::dds::Format::Bc1);
        assert_eq!(file.len(), 8320);
        assert!(
            app.saved_games()
                .files()
                .iter()
                .any(|f| f.path == "moy_sejv.dds")
        );
        // Made once per request.
        give_frame(&mut app);
        frame(&mut app, &mut input);
        assert!(pictures(&mut app).is_empty());
    }

    /// Save-picture.md 1, 2: a request replaces a pending one, whose save
    /// gets no picture; a frame not drawn gives no file; outside full screen
    /// (`rs_fullscreen off`) the picture is written all the same, nothing
    /// logged (our deviation from section 2, docs/architecture/screens.md).
    #[test]
    fn a_save_picture_is_written_outside_full_screen_and_the_last_request_wins() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        app.request_picture("first");
        app.request_picture("second");
        frame(&mut app, &mut input);
        give_frame(&mut app);
        frame(&mut app, &mut input);
        let written = pictures(&mut app);
        let paths: Vec<&str> = written.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["second.dds"]);

        app.request_picture("undrawn");
        frame(&mut app, &mut input);
        frame(&mut app, &mut input);
        assert!(pictures(&mut app).is_empty());

        app.exec("rs_fullscreen off");
        app.request_picture("windowed");
        frame(&mut app, &mut input);
        give_frame(&mut app);
        frame(&mut app, &mut input);
        let written = pictures(&mut app);
        let paths: Vec<&str> = written.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["windowed.dds"]);
        let line = "~ Can't capture screen while in windowed mode...";
        assert_eq!(logged(&app, line), 0);
    }

    /// Save-picture.md 3 (save-load-screens.md 8.4): with the menu shown at
    /// the request, the game view is drawn instead of it until the capture,
    /// the menu's cursor over it; then the menu again.
    #[test]
    fn a_save_picture_from_the_menu_shows_the_game() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(menu_open(&app));
        let xga = Resolution::new(1024, 768);
        let menu = app.scene(&tree, xga).unwrap();
        app.request_picture("from_menu");
        frame(&mut app, &mut input);
        assert!(menu_open(&app));
        let shown = app.scene(&tree, xga).unwrap();
        assert!(shown.picture && shown.lens.is_none());
        let level = app.level().unwrap().scene(xga);
        let layers = |s: &Scene| {
            s.sprites
                .iter()
                .map(|s| s.layer.clone())
                .collect::<Vec<_>>()
        };
        let mut want = layers(&level);
        // The HUD as drawn (save-picture.md 3): the crosshair
        // (hud-crosshair.md), then the menu's cursor.
        want.push(crate::hud_crosshair::AIM_POINT_LAYER.into());
        want.push("cursor".into());
        assert_eq!(layers(&shown), want);
        give_frame(&mut app);
        frame(&mut app, &mut input);
        assert_eq!(pictures(&mut app).len(), 1);
        assert!(menu_open(&app));
        assert_eq!(layers(&app.scene(&tree, xga).unwrap()), layers(&menu));
    }

    /// Save-load-screens.md 8.4: the menu neither opens nor closes while a
    /// save's picture is pending, by the quit key or `main_menu`; it does
    /// once the picture is taken.
    #[test]
    fn the_menu_stays_as_it_is_while_a_save_picture_is_pending() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        frame(&mut app, &mut input);
        // Frame F's request; the capture at the start of F + 2.
        app.request_picture("closed");
        press(&mut input, Key::Escape);
        app.exec("main_menu on");
        frame(&mut app, &mut input);
        assert!(!menu_open(&app), "not opened while pending");
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(menu_open(&app), "opened after the capture");
        app.request_picture("open");
        press(&mut input, Key::Escape);
        app.exec("main_menu off");
        frame(&mut app, &mut input);
        assert!(menu_open(&app), "not closed while pending");
        app.exec("main_menu off");
        frame(&mut app, &mut input);
        assert!(!menu_open(&app), "closed after the capture");
    }

    /// Console actions (console_actions.rs): a bound key's `main_menu`
    /// opens the in-game menu, `main_menu off` closes it, `disconnect`
    /// leaves the game for the title menu.
    #[test]
    fn a_bound_line_opens_the_menu_and_disconnect_leaves_the_game() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("bind_console main_menu kK");
        press(&mut input, Key::K);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app));
        app.exec("main_menu off");
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert!(!menu_open(&app));
        app.exec("main_menu 1");
        app.update(&tree, 64.0, &mut input, &mut audio);
        assert!(menu_open(&app));
        app.exec("disconnect");
        app.update(&tree, 80.0, &mut input, &mut audio);
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("{:?}", app.state())
        };
        assert_eq!(menu.menu.list, "menu_main");
        // Nothing to leave on the title screen.
        app.exec("disconnect");
        app.update(&tree, 96.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Menu { .. }));
        assert!(!app.quit_requested());
    }

    /// Steering-the-original.md section 7: a normal exit.
    #[test]
    fn a_bound_quit_line_ends_the_game() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("bind_console quit kK");
        app.take_log_file();
        app.take_save();
        press(&mut input, Key::K);
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(app.quit_requested());
        assert!(app.take_log_file().is_some());
        assert!(app.take_save().is_some());
    }

    /// `snd_restart` restarts the sound system with `snd_targets`
    /// (sound-positional.md section 2), and only then.
    #[test]
    fn snd_restart_takes_snd_targets() {
        use crate::core::sound::system::SoundSystem;
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        audio.sounds = Some(SoundSystem::new(4));
        let voices = |audio: &FakeAudio| audio.sounds.as_ref().unwrap().voice_count();
        // The first frame with sound takes it.
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(voices(&audio), 16);
        app.exec("snd_targets 8");
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert_eq!(voices(&audio), 16);
        app.exec("snd_restart");
        app.update(&tree, 64.0, &mut input, &mut audio);
        assert_eq!(voices(&audio), 8);
    }

    /// Steering-the-original.md 3.2: `start` of the New Game loads it at
    /// the difficulty set; without a client it says so.
    #[test]
    fn start_begins_the_new_game() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        for _ in 0..5 {
            press(&mut input, Key::Escape);
            app.update(&tree, 10.0, &mut input, &mut audio);
            input.end_frame();
        }
        assert!(matches!(app.state(), AppState::Menu { .. }));
        app.exec("start server(all/alife/new)");
        app.update(&tree, 20.0, &mut input, &mut audio);
        assert_eq!(
            logged(
                &app,
                "! Can't start game without client. Arguments: 'server(all/alife/new)'."
            ),
            1
        );
        app.exec("g_game_difficulty gd_veteran");
        app.exec("start server(all/single/alife/new) client(localhost)");
        app.update(&tree, 30.0, &mut input, &mut audio);
        let AppState::Loading { difficulty, .. } = app.state() else {
            panic!("{:?}", app.state())
        };
        assert_eq!(difficulty, "gd_veteran");
        assert!(audio.playing.is_empty(), "the menu music stopped");
    }

    /// Sav.md 11.2 and 1.3, save-load-screens.md 9.3: `start` of a save
    /// without its file ends the game, as does a file that isn't a valid
    /// save (sav.md 2); `load` needs a running game; `load_last_save` with
    /// no game starts the remembered save, which becomes the last save, and
    /// a save that fails to read (no spawn file here) ends the game.
    #[test]
    fn start_of_a_save_loads_it_or_ends_the_game() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        for _ in 0..5 {
            press(&mut input, Key::Escape);
            app.update(&tree, 10.0, &mut input, &mut audio);
            input.end_frame();
        }
        let error = |app: &App| match app.state() {
            AppState::Menu { menu, .. } => menu.error.clone(),
            s => panic!("{s:?}"),
        };
        app.exec("start server(gone/single/alife/load) client(localhost)");
        app.update(&tree, 20.0, &mut input, &mut audio);
        assert_eq!(
            error(&app).as_deref(),
            Some("Cannot find the specified saved game")
        );

        use volya_engine_formats::sav;
        let valid = sav::Save {
            simulation_version: sav::SIMULATION_VERSION,
            game_time: sav::GameTime {
                time: 0,
                time_factor: 10.0,
                normal_time_factor: 10.0,
            },
            spawn_binding: sav::SpawnBinding::new("all", [0; 16], 0),
            objects: Vec::new(),
            registries: sav::empty_registries(),
        }
        .write()
        .unwrap();
        let files = std::collections::HashMap::from([
            (
                "Broken.sav".to_owned(),
                vec![0xff, 0xff, 0xff, 0xff, 1, 0, 0, 0],
            ),
            ("Mine.sav".to_owned(), valid.clone()),
        ]);
        let listed = vec![
            crate::saved_games::tests::file("Broken.sav", 1.0, &files["Broken.sav"]),
            crate::saved_games::tests::file("Mine.sav", 2.0, &valid),
        ];
        let source = Rc::new(crate::saved_games::tests::MemFiles(files));
        app.set_saved_games(SavedGames::new(listed, Some(source)));
        app.exec("start server(broken/single/alife/load) client(localhost)");
        app.update(&tree, 30.0, &mut input, &mut audio);
        assert_eq!(
            error(&app).as_deref(),
            Some("Saved game version mismatch or saved game is corrupted")
        );

        // No game runs: `load` does nothing.
        app.exec("load mine");
        app.update(&tree, 40.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Menu { .. }));
        assert_eq!(app.console().last_save(), None);

        app.exec("load_last_save mine");
        app.exec("load_last_save");
        app.update(&tree, 50.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Loading { .. }));
        assert_eq!(app.server_options, "mine/single/alife/load");
        // The folder emptied, so the menu that opens has no last-save item
        // (the fixture's menus lack it).
        app.set_saved_games(SavedGames::default());
        for t in 0..10 {
            app.update(&tree, 60.0 + f64::from(t), &mut input, &mut audio);
        }
        // The fixture has no spawn file: reading the save ends the game.
        let why = error(&app).unwrap();
        assert!(why.starts_with("Can't find spawn file:"), "{why}");
        assert_eq!(app.console().last_save(), Some("mine"));
    }

    /// Console-misc-settings.md 8: `check_for_updates` prints the
    /// original's failure to send the query, whatever its argument.
    #[test]
    fn check_for_updates_cannot_send_the_query() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 0.0, &mut input, &mut audio);
        app.exec("check_for_updates");
        app.exec("check_for_updates 1");
        app.update(&tree, 10.0, &mut input, &mut audio);
        assert_eq!(logged(&app, "! Unable to send query for patch!"), 2);
    }

    /// console-key-bindings.md section 5.
    #[test]
    fn a_press_reaching_the_level_executes_its_bound_line() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let start = "- --- Action list start ---";
        app.exec("bind_console list_actions kK");
        app.exec("bind_console list_actions mouse1");
        app.exec("bind wpn_fire mouse1");
        // An executed line applies the console's bindings to the level.
        app.exec("bind inventory kI");
        press(&mut input, Key::K);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert_eq!(logged(&app, start), 1);
        assert!(!app.console().log().iter().any(|l| l.starts_with("~ ")));
        // The mouse's left button presses mouse1; the press is used up,
        // its release kept.
        let left = Control::Mouse(crate::core::input::MouseButton::Left);
        for pressed in [true, false] {
            input.handle(Event::PointerButton {
                at: None,
                button: crate::core::input::MouseButton::Left,
                pressed,
                time: 40.0,
            });
        }
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert_eq!(logged(&app, start), 2);
        assert_eq!(input.device_changes(), [(left, false)]);
        input.end_frame();
        // Not while a window is open.
        press(&mut input, Key::I);
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        press(&mut input, Key::K);
        app.update(&tree, 80.0, &mut input, &mut audio);
        input.end_frame();
        assert_eq!(logged(&app, start), 2);
    }

    /// console-key-bindings.md section 5: mouse buttons 4 to 8 press the
    /// keys `mouse4` … `mouse8`.
    #[test]
    fn mouse_buttons_four_to_eight_execute_their_lines() {
        use crate::core::input::MouseButton;
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let start = "- --- Action list start ---";
        let further = &MouseButton::ALL[3..];
        for b in further {
            app.exec(&format!("bind_console list_actions {}", b.key_name()));
        }
        for (i, &button) in further.iter().enumerate() {
            for pressed in [true, false] {
                input.handle(Event::PointerButton {
                    at: None,
                    button,
                    pressed,
                    time: 40.0 + i as f64,
                });
            }
            app.update(&tree, 48.0 + 16.0 * i as f64, &mut input, &mut audio);
            input.end_frame();
            assert_eq!(logged(&app, start), i + 1, "{button:?}");
        }
    }

    /// console-key-bindings.md section 5, rule 3: the interface takes a
    /// press of the inventory key or a PDA key while the character lives,
    /// so its line is not executed; dead, the line is.
    #[test]
    fn the_inventory_key_opens_the_screen_instead_of_executing_its_line() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let start = "- --- Action list start ---";
        app.exec("bind inventory kI");
        app.exec("bind_console list_actions kI");
        app.exec("bind map kM");
        app.exec("bind_console list_actions kM");
        press(&mut input, Key::M);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.pda_open(), "the map key opens the PDA");
        assert_eq!(logged(&app, start), 0);
        press(&mut input, Key::M);
        app.update(&tree, 40.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.pda_open(), "and closes it");
        assert_eq!(logged(&app, start), 0);
        press(&mut input, Key::I);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        assert_eq!(logged(&app, start), 0);
        // The press closing it goes to the open window.
        press(&mut input, Key::I);
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.inventory_open());
        assert_eq!(logged(&app, start), 0);
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!()
        };
        level.character_mut().unwrap().conditions.health = 0.0;
        press(&mut input, Key::I);
        app.update(&tree, 80.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.inventory_open());
        assert_eq!(logged(&app, start), 1);
    }

    /// console-key-bindings.md section 5, rule 3; hud-visibility.md 3.1:
    /// numpad minus and plus switch the indicators off and on whatever is
    /// bound to them, also while paused, and with a Shift key held do
    /// nothing; either way the press is taken, so a line bound to them is
    /// never executed.
    #[test]
    fn numpad_minus_and_plus_switch_the_indicators() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let start = "- --- Action list start ---";
        app.exec("bind_console list_actions kSUBTRACT");
        app.exec("bind_console list_actions kADD");
        let indicators = |app: &App| app.hud.borrow().indicators();
        let mut frame = |app: &mut App, input: &mut Input, keys: &[Key], now: f64| {
            for &k in keys {
                input.handle(Event::Key {
                    key: k,
                    pressed: true,
                });
            }
            for &k in keys.iter().rev() {
                input.handle(Event::Key {
                    key: k,
                    pressed: false,
                });
            }
            app.update(&tree, now, input, &mut audio);
            input.end_frame();
        };
        assert!(indicators(&app));
        frame(&mut app, &mut input, &[Key::NumpadSubtract], 32.0);
        assert!(!indicators(&app));
        frame(&mut app, &mut input, &[Key::NumpadAdd], 48.0);
        assert!(indicators(&app));
        for shift in [Key::LeftShift, Key::RightShift] {
            input.handle(Event::Key {
                key: shift,
                pressed: true,
            });
            frame(&mut app, &mut input, &[Key::NumpadSubtract], 64.0);
            assert!(indicators(&app), "{shift:?}");
            input.handle(Event::Key {
                key: shift,
                pressed: false,
            });
        }
        app.services.pause_mut().device(true);
        frame(&mut app, &mut input, &[Key::NumpadSubtract], 80.0);
        assert!(app.services.paused());
        assert!(!indicators(&app), "while paused");
        assert_eq!(logged(&app, start), 0);
    }

    /// pda-window.md 8, info-portions.md 7.3: the window's portions reach
    /// the player character by transfers; `ui_pda` and `ui_pda_hide`
    /// disable each other.
    #[test]
    fn the_pda_window_gives_its_portions_to_the_character() {
        use crate::core::info_portions::Declarations;
        use volya_engine_formats::xml;
        let portions = xml::parse(
            br#"<game_information_portions>
                <info_portion id="ui_pda"><disable>ui_pda_hide</disable></info_portion>
                <info_portion id="ui_pda_hide"><disable>ui_pda</disable></info_portion>
                <info_portion id="ui_pda_contacts"/>
                <info_portion id="ui_pda_map_local"/>
            </game_information_portions>"#,
        )
        .unwrap();
        let declarations = Declarations::from_documents(
            &[("info_portions".into(), portions)],
            &[],
            &[],
            &Default::default(),
        )
        .unwrap();
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        if let Some(Phase::Level { level, .. }) = &mut app.phase {
            let empty = LevelScreen::empty(app.data.controls.clone(), 0);
            let old = std::mem::replace(&mut **level, empty);
            **level = old.with_info_portions(declarations);
        }
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        let held = |app: &App| -> Vec<String> {
            let Some(Phase::Level { level, .. }) = &app.phase else {
                panic!("no level")
            };
            let portions = level.info_portions().unwrap().borrow();
            let list = portions.list(portions.player());
            list.iter().map(|k| k.id.clone()).collect()
        };
        press(&mut input, Key::P);
        frame(&mut app, &mut input);
        assert!(app.pda_open());
        // The tasks tab's map pane shown (pda-tasks.md 12), then `ui_pda`.
        assert_eq!(held(&app), ["ui_pda_map_local", "ui_pda"]);
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.pda_open());
        assert_eq!(held(&app), ["ui_pda_map_local", "ui_pda_hide"]);
        // The contacts key opens it on tab 3: its portion, then `ui_pda`.
        press(&mut input, Key::H);
        frame(&mut app, &mut input);
        let opened = ["ui_pda_map_local", "ui_pda_contacts", "ui_pda"];
        assert_eq!(held(&app), opened);
        frame(&mut app, &mut input);
        assert_eq!(held(&app), opened, "no fatal error");
    }

    /// pda-window.md 4–6: P opens the PDA on the tasks tab over the
    /// running level, the cursor shown and keys passed on; the inventory
    /// key does nothing under it; Escape closes it without the menu. The
    /// touch PDA button and a gamepad's View open it, east closes it
    /// (our design).
    #[test]
    fn the_pda_keys_open_and_close_the_window() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        press(&mut input, Key::P);
        frame(&mut app, &mut input);
        assert!(app.pda_open());
        assert!(app.cursor_shown() && app.character_takes_keys());
        assert!(app.level_controls().is_none() && app.pda_over_level());
        let AppState::Level { pda: Some(pda), .. } = app.state() else {
            panic!("no PDA state")
        };
        assert_eq!(pda.tab, Some(0));
        // A click on the diary's caption switches to it (3.3).
        let [x, y, w, h] = pda.tabs[2].rect;
        input.handle(Event::PointerMoved {
            at: [x + w / 2.0, y + h / 2.0],
        });
        for pressed in [true, false] {
            input.handle(Event::PointerButton {
                at: None,
                button: crate::core::input::MouseButton::Left,
                pressed,
                time: 5000.0,
            });
        }
        frame(&mut app, &mut input);
        let AppState::Level { pda: Some(pda), .. } = app.state() else {
            panic!("no PDA state")
        };
        assert_eq!(pda.tab, Some(2), "the click switched tabs");
        press(&mut input, Key::I);
        frame(&mut app, &mut input);
        assert!(app.pda_open() && !app.inventory_open());
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.pda_open());
        assert!(
            matches!(app.phase, Some(Phase::Level { menu: None, .. })),
            "no menu"
        );
        assert!(app.level_controls().is_some());
        for pressed in [true, false] {
            input.handle(Event::TouchButton {
                button: crate::core::input::TouchButton::Pda,
                pressed,
            });
        }
        frame(&mut app, &mut input);
        assert!(app.pda_open(), "the touch button opens it");
        for pressed in [true, false] {
            input.handle(Event::TouchButton {
                button: crate::core::input::TouchButton::Pda,
                pressed,
            });
        }
        frame(&mut app, &mut input);
        assert!(!app.pda_open(), "and closes it");
        for (button, open) in [
            (crate::core::input::GamepadButton::View, true),
            (crate::core::input::GamepadButton::View, false),
            (crate::core::input::GamepadButton::View, true),
            (crate::core::input::GamepadButton::East, false),
            (crate::core::input::GamepadButton::View, true),
            (crate::core::input::GamepadButton::Menu, false),
        ] {
            for pressed in [true, false] {
                input.handle(Event::GamepadButton { button, pressed });
            }
            frame(&mut app, &mut input);
            assert_eq!(app.pda_open(), open, "{button:?}");
        }
        assert!(
            matches!(app.phase, Some(Phase::Level { menu: None, .. })),
            "east and Menu closed the PDA only"
        );
    }

    #[test]
    fn the_quit_key_opens_the_menu_and_never_executes_its_line() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("bind quit kESCAPE");
        app.exec("bind_console list_actions kESCAPE");
        press(&mut input, Key::Escape);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(matches!(app.state(), AppState::Level { menu: Some(_), .. }));
        assert_eq!(logged(&app, "- --- Action list start ---"), 0);
        // Nor with the menu open.
        app.exec("bind_console list_actions kK");
        press(&mut input, Key::K);
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert_eq!(logged(&app, "- --- Action list start ---"), 0);
    }

    #[test]
    fn an_unknown_key_name_ends_the_game() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("bind_console flush kNOSUCH");
        app.update(&tree, 32.0, &mut input, &mut audio);
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("{:?}", app.state())
        };
        assert!(menu.error.unwrap().contains("knosuch"));
        assert_eq!(
            logged(
                &app,
                "! cant find corresponding [_keyboard*] for keyname knosuch"
            ),
            1
        );
    }

    /// A synthetic `game_tutorials.xml` for the app's sequences, and the
    /// scripts' start of `name` (script API P 11.1).
    fn start_sequence(app: &mut App, file: &str, name: &str) {
        let doc = volya_engine_formats::xml::parse(file.as_bytes()).unwrap();
        app.data.tutorials = Arc::new(doc);
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!("no level");
        };
        level.start_sequence(name.as_bytes().to_vec());
    }

    fn sequence(app: &App) -> Option<Box<crate::sequences::SequenceState>> {
        match app.state() {
            AppState::Level { sequence, .. } => sequence,
            _ => None,
        }
    }

    const SEQUENCES: &str = r#"<w>
<hint><item><length_sec>10</length_sec><grab_input>0</grab_input><disabled_key>inventory</disabled_key>
  <main_wnd><auto_static start_time="0" length_sec="10" x="0" y="0" width="100" height="100"><texture>ui_asus_01</texture></auto_static></main_wnd></item></hint>
<grab><item><length_sec>10</length_sec></item></grab>
<pda><item><length_sec>1</length_sec><pda_section>PDA_MAP</pda_section></item></pda>
</w>"#;

    /// hud-tutorials.md 5.2, keyboard: a started sequence's item without
    /// `grab_input` drops its disabled actions' keys and passes the rest
    /// on; the quit key ends the sequence instead of opening the menu; it
    /// is drawn over the level (2.2).
    #[test]
    fn a_sequence_takes_the_quit_key_and_its_disabled_keys() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        app.exec("bind inventory kI");
        app.exec("bind quit kESCAPE");
        start_sequence(&mut app, SEQUENCES, "hint");
        app.update(&tree, 32.0, &mut input, &mut audio);
        let s = sequence(&app).expect("the sequence plays");
        assert_eq!((s.name.as_str(), s.grabs), ("hint", false));
        press(&mut input, Key::I);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.inventory_open(), "inventory is disabled");
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(scene.first("sequence picture 0").is_some(), "drawn");
        press(&mut input, Key::Escape);
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(sequence(&app).is_none(), "the quit key ends it");
        assert!(
            matches!(app.state(), AppState::Level { menu: None, .. }),
            "no menu"
        );
        press(&mut input, Key::I);
        app.update(&tree, 80.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open(), "keys reach the game again");
    }

    /// hud-tutorials.md 5.2 step 3: a lost pointer lock is the quit key's
    /// press (the browser takes Escape to leave it): it ends a sequence
    /// whose item passes input on, and goes no further, so no menu opens.
    #[test]
    fn a_lost_pointer_lock_ends_a_sequence_instead_of_opening_the_menu() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        start_sequence(&mut app, SEQUENCES, "hint");
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(sequence(&app).is_some_and(|s| !s.grabs));
        input.handle(Event::PointerUnlocked);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        assert!(sequence(&app).is_none(), "the lost lock ends it");
        assert!(
            matches!(app.state(), AppState::Level { menu: None, .. }),
            "no menu"
        );
        input.handle(Event::PointerUnlocked);
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(
            matches!(app.state(), AppState::Level { menu: Some(_), .. }),
            "without a sequence it opens the menu"
        );
    }

    /// hud-tutorials.md 5: an item that grabs input keeps every press from
    /// the game, the gamepad's and the touch controls' too; the gamepad's
    /// and the touch controls' Menu end the sequence as the quit key does,
    /// and so does a lost pointer lock (the browser takes Escape to leave
    /// it).
    #[test]
    fn a_grabbing_sequence_keeps_gamepad_and_touch_presses() {
        use crate::core::input::{GamepadButton, TouchButton};
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        for (i, menu) in [
            Event::GamepadButton {
                button: GamepadButton::Menu,
                pressed: true,
            },
            Event::TouchButton {
                button: TouchButton::Menu,
                pressed: true,
            },
            Event::PointerUnlocked,
        ]
        .into_iter()
        .enumerate()
        {
            let t = 100.0 * i as f64;
            start_sequence(&mut app, SEQUENCES, "grab");
            app.update(&tree, t + 32.0, &mut input, &mut audio);
            assert!(sequence(&app).is_some_and(|s| s.grabs));
            for pressed in [true, false] {
                input.handle(Event::GamepadButton {
                    button: GamepadButton::North,
                    pressed,
                });
                input.handle(Event::TouchButton {
                    button: TouchButton::Pda,
                    pressed,
                });
            }
            app.update(&tree, t + 48.0, &mut input, &mut audio);
            input.end_frame();
            assert!(!app.inventory_open() && !app.pda_open(), "kept");
            input.handle(menu);
            app.update(&tree, t + 64.0, &mut input, &mut audio);
            input.end_frame();
            assert!(sequence(&app).is_none(), "{menu:?} ends it");
            assert!(
                matches!(app.state(), AppState::Level { menu: None, .. }),
                "no menu"
            );
            let release = match menu {
                Event::GamepadButton { button, .. } => Some(Event::GamepadButton {
                    button,
                    pressed: false,
                }),
                Event::TouchButton { button, .. } => Some(Event::TouchButton {
                    button,
                    pressed: false,
                }),
                _ => None,
            };
            if let Some(release) = release {
                input.handle(release);
            }
            app.update(&tree, t + 80.0, &mut input, &mut audio);
            input.end_frame();
        }
    }

    /// pda-window.md 7, hud-tutorials.md 3.2, 3.5: an item's `pda_section`
    /// switches the PDA to its tab and opens it; its stop closes it.
    #[test]
    fn a_sequence_item_opens_its_pda_section() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        start_sequence(&mut app, SEQUENCES, "pda");
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(app.pda_open());
        let tab = match app.state() {
            AppState::Level { pda: Some(p), .. } => p.tab,
            _ => None,
        };
        assert_eq!(tab, Some(crate::pda_window::MAP_TAB));
        app.update(&tree, 1032.0, &mut input, &mut audio);
        assert!(!app.pda_open(), "closed at its stop");
        assert!(sequence(&app).is_none());
    }

    #[test]
    fn the_inventory_key_opens_the_screen_over_the_running_level() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let game_time = |app: &App| match app.state() {
            AppState::Level { level, .. } => level.game_time,
            _ => panic!(),
        };
        press(&mut input, Key::I);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        // inventory-screen.md 1.3: the cursor shows, the page's touch
        // controls and pointer lock go (our design), the game runs on.
        assert!(app.level_controls().is_none());
        // Trackpad emulation drives its cursor (#1359).
        assert!(app.cursor_shown());
        // Keys still reach the character: the page forwards Control.
        assert!(app.character_takes_keys());
        assert!(audio.started.last().unwrap().1.ends_with("inv_open.ogg"));
        let t = game_time(&app);
        // A key the screen does not use reaches the character: W walks.
        input.handle(Event::Key {
            key: Key::W,
            pressed: true,
        });
        app.update(&tree, 132.0, &mut input, &mut audio);
        input.end_frame();
        let AppState::Level {
            level, inventory, ..
        } = app.state()
        else {
            panic!()
        };
        assert!(level.game_time > t, "not paused");
        assert!(level.player.moving, "W walks under the screen");
        assert!(inventory.is_some());
        input.handle(Event::Key {
            key: Key::W,
            pressed: false,
        });
        // Mouse buttons are the screen's: no fire, and a press on the bread
        // selects it.
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(scene.first("cursor").is_some());
        assert!(
            scene.world.as_ref().is_some_and(|w| !w.covered),
            "the level shows"
        );
        // Escape closes the screen, not opening the menu (1.2 item 2).
        press(&mut input, Key::Escape);
        app.update(&tree, 148.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.inventory_open() && !menu_open(&app) && !app.cursor_shown());
        assert!(app.level_controls().is_some());
        assert!(audio.started.last().unwrap().1.ends_with("inv_close.ogg"));
        // Escape again opens the menu as usual.
        press(&mut input, Key::Escape);
        app.update(&tree, 164.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app));
    }

    /// inventory-screen.md 4.2: an item without its grid keys is a fatal
    /// error, opening the screen or while it is open: the game ends and
    /// the title menu says why.
    #[test]
    fn the_inventory_screen_errors_are_fatal() {
        let without_grid = |app: &mut App| {
            let Some(Phase::Level { level, .. }) = &mut app.phase else {
                panic!()
            };
            let inv = &mut level.character_mut().unwrap().inventory;
            for item in &mut inv.items {
                item.config.inv_grid = None;
            }
        };
        let ends_saying_why = |app: &App| {
            let AppState::Menu { menu, .. } = app.state() else {
                panic!("{:?}", app.state())
            };
            assert!(menu.error.unwrap().contains("[bread] lacks"));
        };
        // Opening.
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        without_grid(&mut app);
        press(&mut input, Key::I);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        ends_saying_why(&app);
        // While open: an item without them enters the inventory, which
        // rebuilds the screen (4.3).
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        press(&mut input, Key::I);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!()
        };
        let inv = &mut level.character_mut().unwrap().inventory;
        let mut item = inv.item(5).unwrap().clone();
        item.id = 6;
        item.config.inv_grid = None;
        inv.take(item);
        app.update(&tree, 48.0, &mut input, &mut audio);
        ends_saying_why(&app);
    }

    /// docs/behavior/active-slot.md 9: `use_medkit` uses the first medkit
    /// and shows `item_used`, "<st_item_used>: <name>", for 3 global
    /// seconds; a second use restarts the same entry.
    #[test]
    fn quick_use_shows_the_item_used_message() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!()
        };
        level.controls_mut().bindings =
            crate::controls::Bindings::read(&[b"bind use_medkit kLBRACKET
"]);
        let c = level.character_mut().unwrap();
        let system = crate::inventory_screen::tests::items();
        for id in [7, 8] {
            let config =
                crate::core::character::inventory::ItemConfig::read(&system, "medkit").unwrap();
            c.take(crate::core::character::inventory::InventoryItem::create(
                config, id, None, 0, "",
            ));
        }
        let item_used = |app: &App| {
            (custom_statics::entries(&mut app.hud.borrow_mut()).into_iter())
                .filter(|e| e.name == crate::custom_statics::ITEM_USED)
                .map(|e| (e.text, e.end))
                .collect::<Vec<_>>()
        };
        press(&mut input, Key::LeftBracket);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        let start = app.global_clock.now() as f32 / 1000.0;
        assert_eq!(
            item_used(&app),
            [("Использовано: medkit".to_owned(), start + 3.0)]
        );
        let Some(Phase::Level { level, .. }) = &app.phase else {
            panic!()
        };
        let inv = &level.character().unwrap().inventory;
        assert!(
            inv.item(7).is_none() && inv.item(8).is_some(),
            "the first taken"
        );
        press(&mut input, Key::LeftBracket);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        let again = app.global_clock.now() as f32 / 1000.0;
        assert_eq!(
            item_used(&app),
            [("Использовано: medkit".to_owned(), again + 3.0)]
        );
    }

    #[test]
    fn touch_and_gamepad_open_the_inventory_and_it_eats() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        // The touch Inventory button (our design).
        for pressed in [true, false] {
            input.handle(Event::TouchButton {
                button: crate::core::input::TouchButton::Inventory,
                pressed,
            });
        }
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        // The inventory key closes it.
        press(&mut input, Key::I);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!app.inventory_open());
        // A gamepad's north button opens it (our design).
        for pressed in [true, false] {
            input.handle(Event::GamepadButton {
                button: crate::core::input::GamepadButton::North,
                pressed,
            });
        }
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(app.inventory_open());
        // A double click on the bread eats it.
        let AppState::Level {
            inventory: Some(inv),
            ..
        } = app.state()
        else {
            panic!()
        };
        let [x, y, w, h] = inv.lists[0].cells[0].rect;
        let at = [x + w / 2.0, y + h / 2.0];
        input.handle(Event::PointerMoved { at });
        for time in [1000.0, 1100.0] {
            for pressed in [true, false] {
                input.handle(Event::PointerButton {
                    at: None,
                    button: crate::core::input::MouseButton::Left,
                    pressed,
                    time,
                });
            }
        }
        app.update(&tree, 80.0, &mut input, &mut audio);
        input.end_frame();
        let AppState::Level { level, .. } = app.state() else {
            panic!()
        };
        let c = level.character.unwrap();
        assert!(c.items.is_empty(), "the bread was eaten");
        assert!((c.satiety - 0.7).abs() < 1e-6);
        // Death closes it (1.2 item 4).
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!()
        };
        level.character_mut().unwrap().conditions.health = 0.0;
        app.update(&tree, 96.0, &mut input, &mut audio);
        assert!(!app.inventory_open());
        // Dead, the key opens nothing.
        press(&mut input, Key::I);
        app.update(&tree, 112.0, &mut input, &mut audio);
        assert!(!app.inventory_open());
    }

    #[test]
    fn the_test_interface_gives_items() {
        let (_tree, mut app, _input, _audio) = in_level_with_inventory();
        app.data.system = crate::inventory_screen::tests::items();
        let id = app.give_item("medkit").unwrap();
        assert_eq!(id, 6);
        let AppState::Level { level, .. } = app.state() else {
            panic!()
        };
        let c = level.character.unwrap();
        assert_eq!(
            c.items.last().map(|i| (i.id, i.place)),
            Some((6, "backpack"))
        );
        assert!(app.give_item("no_such_section").is_err());
    }

    fn hold(input: &mut Input, key: Key, pressed: bool) {
        input.handle(Event::Key { key, pressed });
    }

    /// console-window.md sections 1 – 4 over a level: the console key
    /// opens it, the level loses its held keys and the mouse, keys type,
    /// Esc closes it without opening the menu, held movement resumes and
    /// a held Shift is released (3.4).
    #[test]
    fn the_console_opens_over_the_level_takes_the_keys_and_closes() {
        let (tree, mut app, mut input, mut audio) = in_level_with_inventory();
        // The console's bindings are the level's once applied.
        app.exec("bind console kGRAVE");
        app.exec("bind forward kW");
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        let forward = |app: &App| app.level().unwrap().player().state().flags.forward;
        hold(&mut input, Key::W, true);
        frame(&mut app, &mut input);
        frame(&mut app, &mut input);
        assert!(forward(&app));
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        assert!(app.console_open() && app.level_controls().is_none());
        assert!(!app.character_takes_keys());
        frame(&mut app, &mut input);
        assert!(!forward(&app), "the level lost the held W");
        // Keys type; Shift held is the console's from its press.
        hold(&mut input, Key::LeftShift, true);
        press(&mut input, Key::Digit1);
        frame(&mut app, &mut input);
        press(&mut input, Key::Q);
        frame(&mut app, &mut input);
        assert_eq!(app.console().line(), "!q");
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        let area = scene.first(crate::console_window::LAYER).unwrap();
        assert_eq!(area.bounds(), [-0.5, -0.5, 1023.5, 383.5], "half height");
        assert!(scene.layer(crate::console_window::LAYER).count() > 3);
        // The quit key (Esc) closes the console and opens no menu; W still
        // held moves again; Shift is off for the next opening.
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.console_open() && !menu_open(&app));
        assert!(forward(&app), "the held W resumes");
        assert!(app.level_controls().is_some());
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(scene.first(crate::console_window::LAYER).is_none());
        // Opened again: the line is emptied, and Shift (still held from
        // before) types nothing shifted until a repeat comes due.
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        assert_eq!(app.console().line(), "");
        press(&mut input, Key::Digit1);
        frame(&mut app, &mut input);
        assert_eq!(app.console().line(), "1");
        // Key 41 without Shift closes it too.
        hold(&mut input, Key::LeftShift, false);
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        assert!(!app.console_open());
    }

    /// console-window.md sections 1, 2: the console over the main menu,
    /// the menu's keys and mouse lost to it; the menu remembers it as it
    /// opens over the level and opens it again as it closes.
    #[test]
    fn the_console_over_the_menu_and_the_menu_remembering_it() {
        let (tree, mut app, mut input, mut audio) = in_level();
        app.exec("bind console kGRAVE");
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(menu_open(&app));
        let cursor = input.cursor();
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        assert!(app.console_open());
        // The mouse is lost: the cursor stays; Esc closes the console, not
        // the menu.
        input.handle(Event::PointerMotion {
            delta: [50.0, 50.0],
        });
        frame(&mut app, &mut input);
        assert_eq!(input.cursor(), cursor);
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.console_open() && menu_open(&app));
        // Open over the menu, then the menu closes: it opens again over the
        // level. Typed `main_menu off` is an action (#647), so the menu
        // closes here as the console reopens through the menu's own close.
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        let Some(Phase::Level { menu, .. }) = &mut app.phase else {
            panic!()
        };
        *menu = None;
        frame(&mut app, &mut input);
        assert!(app.console_open(), "the menu's close opened it again");
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.console_open() && !menu_open(&app));
        // The menu opening closes it, remembered.
        press(&mut input, Key::Grave);
        frame(&mut app, &mut input);
        let in_game = app.opening(true);
        let Some(Phase::Level { menu, .. }) = &mut app.phase else {
            panic!()
        };
        *menu = Some(Box::new(TitleMenu::open(
            &app.data,
            0,
            &input,
            &mut FakeAudio::default(),
            in_game,
        )));
        frame(&mut app, &mut input);
        assert!(!app.console_open() && menu_open(&app));
    }

    /// The touch screen's Console button (#642) opens the console as the
    /// key bound to `console` does, over the level and over the menu, and
    /// does nothing while it is open; the page shows it over the menu
    /// while the console is closed.
    #[test]
    fn the_touch_console_button_opens_the_console_as_its_key_does() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let mut t = 32.0;
        let mut frame = |app: &mut App, input: &mut Input| {
            app.update(&tree, t, input, &mut audio);
            input.end_frame();
            t += 16.0;
        };
        let tap = |input: &mut Input| {
            for pressed in [true, false] {
                input.handle(Event::TouchButton {
                    button: crate::core::input::TouchButton::Console,
                    pressed,
                });
            }
        };
        assert!(app.level_controls().is_some() && !app.console_opens_over_menu());
        tap(&mut input);
        frame(&mut app, &mut input);
        assert!(app.console_open() && app.level_controls().is_none());
        // Open, it types nothing and stays open.
        tap(&mut input);
        frame(&mut app, &mut input);
        assert!(app.console_open() && app.console().line().is_empty());
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.console_open() && !menu_open(&app));
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(menu_open(&app) && app.console_opens_over_menu());
        tap(&mut input);
        frame(&mut app, &mut input);
        assert!(app.console_open() && !app.console_opens_over_menu());
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input);
        assert!(!app.console_open() && menu_open(&app));
    }

    #[test]
    fn a_lost_pointer_lock_opens_the_menu_and_its_escape_does_not_close_it() {
        let (tree, mut app, mut input, mut audio) = in_level();
        input.handle(Event::PointerUnlocked);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app), "the unlock opened the menu");
        assert!(app.level_controls().is_none());
        let scene = app.scene(&tree, Resolution::new(1024, 768)).unwrap();
        assert!(app.cursor_shown() && scene.first("cursor").is_some());
        // The Escape the browser used to leave the lock, arriving a frame
        // later, leaves it open.
        press(&mut input, Key::Escape);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app), "the following Escape is ignored");
        // A later Escape closes it.
        app.update(&tree, 64.0, &mut input, &mut audio);
        press(&mut input, Key::Escape);
        app.update(&tree, 80.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!menu_open(&app), "a later Escape returns to the game");
        // Escape opens it too, and closes it the next frame (no unlock).
        press(&mut input, Key::Escape);
        app.update(&tree, 96.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app));
        press(&mut input, Key::Escape);
        app.update(&tree, 112.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!menu_open(&app));
    }

    fn game_time(app: &App) -> u64 {
        match app.state() {
            AppState::Level { level, .. } => level.game_time,
            s => panic!("not in the level: {s:?}"),
        }
    }

    #[test]
    fn hiding_in_a_level_opens_the_menu_and_hidden_time_never_runs() {
        let (tree, mut app, mut input, mut audio) = in_level();
        app.update(&tree, 1016.0, &mut input, &mut audio);
        let (clock, time) = (app.clock(), game_time(&app));
        assert!(time > 0, "the game clock runs");
        app.set_hidden(true, &input, &mut audio);
        assert!(menu_open(&app), "hiding opened the menu");
        assert!(app.level_controls().is_none());
        // Updates while hidden (a platform still calling) do nothing.
        app.update(&tree, 30_000.0, &mut input, &mut audio);
        assert_eq!((app.clock(), game_time(&app)), (clock, time));
        // The first frame back has a zero delta, then the clock runs on;
        // the menu's pause holds the game clock. An Escape in the first two
        // frames back (one the browser used to leave pointer lock) leaves
        // the menu open.
        app.set_hidden(false, &input, &mut audio);
        press(&mut input, Key::Escape);
        app.update(&tree, 600_000.0, &mut input, &mut audio);
        input.end_frame();
        assert_eq!(app.clock(), clock, "the hidden time is not counted");
        assert!(menu_open(&app), "the guarded Escape is ignored");
        app.update(&tree, 600_016.0, &mut input, &mut audio);
        assert_eq!(app.clock(), clock + 16);
        assert_eq!(game_time(&app), time, "paused under the menu");
        press(&mut input, Key::Escape);
        app.update(&tree, 600_032.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!menu_open(&app), "a later Escape returns to the game");
        app.update(&tree, 601_064.0, &mut input, &mut audio);
        // About a second shown ran, at the game's time factor; the ~10
        // minutes hidden did not.
        let ran = game_time(&app) - time;
        assert!(ran < 60_000, "only shown time ran: {ran} ms of game time");
    }

    #[test]
    fn the_global_clock_stands_still_under_the_title_menu() {
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        let (mut input, mut audio) = (Input::new(), FakeAudio::default());
        app.update(&tree, 1000.0, &mut input, &mut audio);
        // The fixture's logo items have no `pause_state`: the clock runs.
        app.update(&tree, 1100.0, &mut input, &mut audio);
        assert_eq!(app.global_clock.now(), 100);
        assert!(!app.services.paused());
        for at in [1200.0, 1300.0] {
            press(&mut input, Key::Escape);
            app.update(&tree, at, &mut input, &mut audio);
            input.end_frame();
        }
        assert!(matches!(app.state(), AppState::Menu { .. }));
        assert!(app.services.paused(), "the main menu");
        app.update(&tree, 9300.0, &mut input, &mut audio);
        assert_eq!(app.global_clock.now(), 300);
    }

    #[test]
    fn the_pause_in_a_level_the_menu_the_intro_and_the_hidden_page() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let (mut at, start) = (16.0, app.global_clock.now());
        let mut frame = |app: &mut App, input: &mut Input, ms: f64| {
            at += ms;
            app.update(&tree, at, input, &mut audio);
            input.end_frame();
            app.global_clock.now()
        };
        assert_eq!(frame(&mut app, &mut input, 1000.0), start + 1000);
        // The menu: on from its opening to its closing.
        press(&mut input, Key::Escape);
        assert_eq!(frame(&mut app, &mut input, 16.0), start + 1016);
        assert!(menu_open(&app) && app.services.paused());
        assert_eq!(frame(&mut app, &mut input, 5000.0), start + 1016);
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input, 16.0);
        assert!(!menu_open(&app) && !app.services.paused());
        assert_eq!(frame(&mut app, &mut input, 16.0), start + 1032);
        // Hidden (focus lost): the menu opens and the pause is on; shown
        // again (focus back), the menu holds it until it closes.
        app.set_hidden(true, &input, &mut FakeAudio::default());
        assert!(app.services.paused());
        app.set_hidden(false, &input, &mut FakeAudio::default());
        assert!(app.services.paused());
        for _ in 0..3 {
            frame(&mut app, &mut input, 16.0);
        }
        assert_eq!(app.global_clock.now(), start + 1032);
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input, 16.0);
        assert!(!app.services.paused());
        let now = frame(&mut app, &mut input, 16.0);
        // The intro's `pause_state` on item: on while it plays.
        if let Some(Phase::Level { intro, .. }) = &mut app.phase {
            intro.checked = true;
            intro.player = Some(MoviePlayer::new(app.clock));
        }
        assert_eq!(frame(&mut app, &mut input, 16.0), now + 16);
        assert!(app.services.paused());
        assert_eq!(frame(&mut app, &mut input, 1000.0), now + 16);
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input, 16.0);
        assert!(!app.services.paused(), "the intro skipped");
        assert_eq!(frame(&mut app, &mut input, 16.0), now + 32);
    }

    #[test]
    fn hiding_leaves_an_open_menu_and_opens_nothing_outside_the_level() {
        // The menu already open, its selection moved: left as it is.
        let (tree, mut app, mut input, mut audio) = in_level();
        press(&mut input, Key::Escape);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        press(&mut input, Key::Down);
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        let menu = |app: &App| match app.state() {
            AppState::Level { menu: Some(m), .. } => (m.menu.list, m.menu.selected),
            s => panic!("no menu: {s:?}"),
        };
        let before = menu(&app);
        app.set_hidden(true, &input, &mut audio);
        assert_eq!(menu(&app), before);

        // The logo sequence: nothing opens and its clock stands still.
        let tree = fixture::tree();
        let mut app = App::new(fixture::data(&tree)).unwrap();
        app.assets = fixture::assets();
        app.update(&tree, 0.0, &mut input, &mut audio);
        app.update(&tree, 100.0, &mut input, &mut audio);
        app.set_hidden(true, &input, &mut audio);
        app.update(&tree, 5000.0, &mut input, &mut audio);
        app.set_hidden(false, &input, &mut audio);
        app.update(&tree, 9000.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Startup { clock: 100, .. }));

        // Under the loading image and during the intro: nothing opens.
        let (tree, mut app, input, mut audio) = in_level();
        let Some(Phase::Level { overlay, .. }) = &mut app.phase else {
            panic!()
        };
        *overlay = Some(Overlay::new(LoadingScreen::default(), &mut audio));
        app.set_hidden(true, &input, &mut audio);
        assert!(!menu_open(&app), "not under the loading image");
        let (tree2, mut app, mut input, mut audio) = in_level();
        let Some(Phase::Level { intro, .. }) = &mut app.phase else {
            panic!()
        };
        intro.checked = true;
        intro.player = Some(MoviePlayer::new(16));
        app.set_hidden(true, &input, &mut audio);
        assert!(!menu_open(&app), "not during the intro");
        app.set_hidden(false, &input, &mut audio);
        app.update(&tree2, 50_000.0, &mut input, &mut audio);
        // The intro takes on where it stopped.
        let AppState::Level {
            intro: Some(intro), ..
        } = app.state()
        else {
            panic!("the intro plays: {:?}", app.state())
        };
        assert_eq!(intro.elapsed_ms, 0);
        drop(tree);
    }

    #[test]
    fn the_menu_asked_for_under_the_loading_image_opens_once_the_controls_are_live() {
        for gamepad in [false, true] {
            let (tree, mut app, mut input, mut audio) = in_level();
            let Some(Phase::Level { overlay, .. }) = &mut app.phase else {
                panic!()
            };
            let mut o = Overlay::new(LoadingScreen::default(), &mut audio);
            o.frames_left = 4;
            *overlay = Some(o);
            let mut t = 32.0;
            let mut step = |app: &mut App, input: &mut Input| {
                app.update(&tree, t, input, &mut audio);
                input.end_frame();
                t += 16.0;
            };
            if gamepad {
                // A gamepad's Menu button.
                for pressed in [true, false] {
                    input.handle(Event::GamepadButton {
                        button: crate::core::input::GamepadButton::Menu,
                        pressed,
                    });
                }
            } else {
                press(&mut input, Key::Escape);
            }
            step(&mut app, &mut input);
            assert!(!menu_open(&app), "not under the loading image");
            let asked = |app: &App| {
                matches!(
                    app.state(),
                    AppState::Level {
                        menu_asked: true,
                        ..
                    }
                )
            };
            assert!(asked(&app));
            // The image's last frames, with the intro under the last two,
            // then the intro: still nothing.
            for _ in 0..4 {
                step(&mut app, &mut input);
            }
            assert!(!menu_open(&app));
            assert!(app.level_controls().is_none());
            assert!(matches!(
                app.state(),
                AppState::Level {
                    intro: Some(_),
                    overlay_frames: 0,
                    ..
                }
            ));
            // An Escape during the intro skips it; the controls go live
            // and the menu opens in that frame.
            press(&mut input, Key::Escape);
            step(&mut app, &mut input);
            assert!(
                menu_open(&app),
                "the menu opens once the controls are live: {:?}",
                app.state()
            );
            assert!(!asked(&app));
            // Escape on it returns to the game, which then runs as usual.
            press(&mut input, Key::Escape);
            step(&mut app, &mut input);
            assert!(!menu_open(&app));
            step(&mut app, &mut input);
            assert!(!menu_open(&app), "asked for once");
            assert!(app.level_controls().is_some());
        }
    }

    #[test]
    fn without_an_intro_the_menu_asked_for_opens_as_the_loading_image_goes() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let Some(Phase::Level { overlay, intro, .. }) = &mut app.phase else {
            panic!()
        };
        // The intro checked already (none plays).
        intro.checked = true;
        let mut o = Overlay::new(LoadingScreen::default(), &mut audio);
        o.frames_left = 3;
        *overlay = Some(o);
        press(&mut input, Key::Escape);
        let mut t = 32.0;
        for _ in 0..2 {
            app.update(&tree, t, &mut input, &mut audio);
            input.end_frame();
            t += 16.0;
            assert!(!menu_open(&app), "not under the loading image");
        }
        // The image's last frame ends: the controls are live, the menu opens.
        app.update(&tree, t, &mut input, &mut audio);
        assert!(matches!(
            app.state(),
            AppState::Level {
                intro: None,
                overlay_frames: 0,
                ..
            }
        ));
        assert!(menu_open(&app), "the menu opens in the first live frame");
    }

    /// A fatal error the level met while running (the simulation's switch
    /// pass, offline-simulation.md 6.2) ends the game at the end of the
    /// update: the title menu opens saying why.
    #[test]
    fn a_fatal_error_of_the_running_level_ends_the_game() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let Some(Phase::Level { level, .. }) = &mut app.phase else {
            panic!()
        };
        level.record_fatal("lamp: no renderer type set for hanging-lamp".into());
        app.update(&tree, 32.0, &mut input, &mut audio);
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("{:?}", app.state())
        };
        assert!(menu.error.unwrap().contains("hanging-lamp"));
    }

    /// `App::fatal`: the title menu that already says why, failing again
    /// with the same error, stays as it is; another error opens it anew.
    #[test]
    fn the_menu_saying_why_is_not_opened_again_for_the_same_error() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let error = "x: fatal".to_owned();
        app.take_log_file();
        app.failed = Some(error.clone());
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Menu { .. }));
        // The report, then the log file (console-log.md 3.3, 3.8).
        let log = app.console().log().to_vec();
        assert_eq!(log[log.len() - 3], "[error]Arguments     : x: fatal");
        assert!(
            app.take_log_file()
                .unwrap()
                .ends_with(b"[error]Arguments     : x: fatal\r\n \r\n\r\n")
        );
        let opened = audio.started.len();
        assert!(opened > 0, "the menu's music started");
        for t in [48.0, 64.0] {
            app.failed = Some(error.clone());
            app.update(&tree, t, &mut input, &mut audio);
        }
        assert_eq!(audio.started.len(), opened, "not opened again");
        app.failed = Some("y: fatal".into());
        app.update(&tree, 80.0, &mut input, &mut audio);
        assert!(audio.started.len() > opened, "opened anew");
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("{:?}", app.state())
        };
        assert!(menu.error.unwrap().contains("y: fatal"));
    }

    /// loading-screen.md 7: data without `intro_game` loads; the New Game
    /// fails when it reaches the intro, under the last overlay frames.
    #[test]
    fn a_new_game_without_its_intro_ends_when_the_intro_is_due() {
        let (tree, mut app, mut input, mut audio) = in_level();
        app.data.intro_game = None;
        let Some(Phase::Level { overlay, .. }) = &mut app.phase else {
            panic!()
        };
        let mut o = Overlay::new(LoadingScreen::default(), &mut audio);
        o.frames_left = 4;
        *overlay = Some(o);
        // Three and two frames left after this one: not yet due.
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(matches!(app.state(), AppState::Level { .. }));
        app.update(&tree, 48.0, &mut input, &mut audio);
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("{:?}", app.state())
        };
        assert!(menu.error.unwrap().contains("intro_game"));
    }

    #[test]
    fn a_setting_changed_in_the_menu_reaches_the_running_level() {
        let (tree, mut app, mut input, mut audio) = in_level();
        press(&mut input, Key::Escape);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app));
        // What the options screen's controls set (options-screens.md 5.3).
        for line in [
            "mouse_sens 0.5",
            "mouse_invert on",
            "g_always_run off",
            "bind forward kT",
        ] {
            app.services.console_mut().exec(line);
        }
        app.update(&tree, 48.0, &mut input, &mut audio);
        let Some(Phase::Level { level, .. }) = &app.phase else {
            panic!("not in the level")
        };
        let settings = level.controls().settings;
        assert_eq!(
            (
                settings.mouse_sens,
                settings.mouse_invert,
                settings.always_run
            ),
            (0.5, true, false)
        );
        assert_eq!(level.player().settings.mouse_sens, 0.5);
        assert_eq!(
            level
                .controls()
                .bindings
                .controls(crate::controls::MoveAction::Forward)
                .collect::<Vec<_>>(),
            [Control::Key(Key::T)]
        );
    }

    #[test]
    fn splash_is_centred_one_to_one() {
        let s = splash_scene(Resolution::new(1920, 1080), (500, 268));
        assert_eq!(s.sprites[0].bounds(), [709.5, 405.5, 1209.5, 673.5]);
        assert_eq!(s.sprites[0].texture, TextureId::Splash);
    }

    #[test]
    fn set_xr_eye_height_and_oversample_clamp_and_forward_to_running_and_subsequent_levels() {
        let (tree, mut app, mut input, mut audio) = in_level();
        assert_eq!(app.xr_eye_height(), None);
        assert_eq!(app.level().unwrap().xr_eye_height(), None);
        assert_eq!(app.xr_oversample(), 1.0);
        assert_eq!(app.level().unwrap().xr_oversample(), 1.0);

        app.set_xr_eye_height(Some(1.10));
        assert_eq!(app.xr_eye_height(), Some(1.38));
        assert_eq!(app.level().unwrap().xr_eye_height(), Some(1.38));

        app.set_xr_eye_height(Some(1.75));
        assert_eq!(app.xr_eye_height(), Some(1.75));
        assert_eq!(app.level().unwrap().xr_eye_height(), Some(1.75));

        app.set_xr_eye_height(Some(2.50));
        assert_eq!(app.xr_eye_height(), Some(2.00));
        assert_eq!(app.level().unwrap().xr_eye_height(), Some(2.00));

        // Oversample clamps to `[1.0, 2.0]` (sub-1.0 is handled on XRWebGLLayer)
        // while keeping `StereoViews::target_size` at the `1.0×` base eye viewport
        // and `EyeView::viewport` in XRWebGLLayer pixels (#1321).
        let head = crate::render::xr::Pose {
            position: [0.0, 1.53, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let fov = crate::render::xr::FovTangents {
            up: 0.75,
            down: -0.75,
            left: -0.75,
            right: 0.75,
        };
        let eyes = [
            crate::render::xr::StereoEyeInput {
                pose: head,
                fov,
                viewport: [0, 0, 500, 520],
            },
            crate::render::xr::StereoEyeInput {
                pose: head,
                fov,
                viewport: [500, 0, 512, 520],
            },
        ];
        app.set_stereo_view(Some((head, eyes)));
        assert_eq!(
            app.level().unwrap().stereo_views().unwrap().target_size,
            (512, 520)
        );

        app.set_xr_oversample(0.5);
        assert_eq!(app.xr_oversample(), 1.0);
        app.set_xr_oversample(f32::NAN);
        assert_eq!(app.xr_oversample(), 1.0);

        app.set_xr_oversample(1.5);
        assert_eq!(app.xr_oversample(), 1.5);
        assert_eq!(app.level().unwrap().xr_oversample(), 1.5);
        let scaled = app.level().unwrap().stereo_views().unwrap();
        assert_eq!(scaled.target_size, (512, 520));
        assert_eq!(scaled.eyes[0].viewport, [0, 0, 500, 520]);
        assert_eq!(scaled.eyes[1].viewport, [500, 0, 512, 520]);

        app.set_xr_oversample(3.0);
        assert_eq!(app.xr_oversample(), 2.0);
        assert_eq!(
            app.level().unwrap().stereo_views().unwrap().target_size,
            (512, 520)
        );

        // A newly attached level picks up `App::xr_eye_height` and
        // `App::xr_oversample` on the next update too.
        let controls = app.data.controls.clone();
        if let Some(Phase::Level { level, .. }) = &mut app.phase {
            **level = LevelScreen::empty(controls, 0);
            assert_eq!(level.xr_eye_height(), None);
            assert_eq!(level.xr_oversample(), 1.0);
        }
        app.update(&tree, 16.0, &mut input, &mut audio);
        assert_eq!(app.level().unwrap().xr_eye_height(), Some(2.00));
        assert_eq!(app.level().unwrap().xr_oversample(), 2.0);

        app.set_xr_eye_height(None);
        app.set_xr_oversample(1.0);
        assert_eq!(app.xr_eye_height(), None);
        assert_eq!(app.level().unwrap().xr_eye_height(), None);
        assert_eq!(app.xr_oversample(), 1.0);
        assert_eq!(app.level().unwrap().xr_oversample(), 1.0);
    }

    #[test]
    fn set_xr_ui_resolution_uses_4_by_3_1600x1200_ui_without_altering_video_mode() {
        let (_tree, mut app, _input, _audio) = in_level();
        app.set_video_mode(Resolution::new(1920, 1080));
        assert_eq!(app.video_mode(), Resolution::new(1920, 1080));
        assert_eq!(app.xr_ui_resolution(), None);
        assert!(app.ui_video().is_wide());

        let xr_res = Resolution::new(
            crate::render::xr::XR_UI_TARGET_WIDTH,
            crate::render::xr::XR_UI_TARGET_HEIGHT,
        );
        app.set_xr_ui_resolution(Some(xr_res));
        assert_eq!(app.xr_ui_resolution(), Some(xr_res));
        assert_eq!(app.ui_video(), Resolution::new(1600, 1200));
        assert!(!app.ui_video().is_wide());
        assert_eq!(app.video_mode(), Resolution::new(1920, 1080));

        app.set_xr_ui_resolution(None);
        assert_eq!(app.xr_ui_resolution(), None);
        assert_eq!(app.ui_video(), Resolution::new(1920, 1080));
        assert!(app.ui_video().is_wide());
    }

    #[test]
    fn xr_video_mode_forces_scene_supersample_to_one_and_resumes_flat_on_exit() {
        let (tree, mut app, mut input, mut audio) = in_level();
        app.set_supersample(4);
        app.set_full_screen(false, true);
        app.exec("rs_fullscreen on");
        let flat = Resolution::new(1024, 768);
        let xr_ui = Resolution::new(1600, 1200);
        assert_eq!(app.scene(&tree, flat).unwrap().presentation.supersample, 4);

        let eye_res = Resolution::new(2064, 2208);
        app.set_xr_video_mode(Some(eye_res));
        assert_eq!(app.xr_video_mode(), Some(eye_res));
        assert_eq!(app.scene(&tree, xr_ui).unwrap().presentation.supersample, 1);

        // Open the in-game menu and verify menu scenes (feeding MenuLens) also
        // present with supersample == 1 and ignore fullscreen requests in VR.
        press(&mut input, Key::Escape);
        app.update(&tree, 32.0, &mut input, &mut audio);
        input.end_frame();
        assert!(menu_open(&app));
        assert_eq!(app.scene(&tree, xr_ui).unwrap().presentation.supersample, 1);
        app.exec("vid_restart");
        app.update(&tree, 48.0, &mut input, &mut audio);
        input.end_frame();
        assert_eq!(app.take_full_screen_request(), None);
        assert!(app.console().on("rs_fullscreen"));

        // Browser fullscreen events during VR do not overwrite rs_fullscreen.
        app.set_full_screen(false, true);
        assert!(app.console().on("rs_fullscreen"));

        // Leaving VR restores Console's r__supersample on both menu and level scenes.
        app.exec("r__supersample 2");
        app.set_xr_video_mode(None);
        assert_eq!(app.xr_video_mode(), None);
        assert_eq!(app.scene(&tree, flat).unwrap().presentation.supersample, 2);
        press(&mut input, Key::Escape);
        app.update(&tree, 64.0, &mut input, &mut audio);
        input.end_frame();
        assert!(!menu_open(&app));
        assert_eq!(app.scene(&tree, flat).unwrap().presentation.supersample, 2);
    }

    /// A game script state with the engine services over the app's (script
    /// API B), on the fixture's files.
    fn services_state(app: &App) -> crate::script::loader::Scripts {
        use crate::script::loader::{Prefix, Scripts};
        struct Files(fixture::MemVfs);
        impl Trees for Files {
            fn with_trees(&self, f: &mut dyn FnMut(&dyn Vfs, &dyn Vfs)) -> io::Result<()> {
                f(&self.0, &self.0);
                Ok(())
            }
        }
        let trees = Rc::new(Files(fixture::tree()));
        let mut s = Scripts::new(trees, &app.data.aliases, Prefix::Default).unwrap();
        (s.register_engine_services(Rc::clone(app.services.shared()))).unwrap();
        s
    }

    fn numbers(s: &mut crate::script::loader::Scripts, code: &[u8]) -> Vec<f64> {
        let values = s.exec("=test", code).unwrap();
        (values.iter())
            .map(|v| match v {
                crate::script::Value::Number(n) => *n,
                v => panic!("not a number: {v:?}"),
            })
            .collect()
    }

    /// Script API B 2.1, 2.2, 2.5: the scripts' console is the app's: a line
    /// they execute sets the app's setting, without the echo, an action
    /// reaches the app (here `main_menu on`), and the getters read the app's
    /// values.
    #[test]
    fn the_scripts_console_is_the_apps() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let mut s = services_state(&app);
        (s.exec("=test", b"get_console():execute('r1_lmodel_lerp 0.25')")).unwrap();
        assert_eq!(app.console().number("r1_lmodel_lerp"), 0.25);
        assert!(!app.console().log().iter().any(|l| l.starts_with("~ ")));
        app.services.console_mut().exec("rs_vis_distance 0.5");
        let read = b"return get_console():get_float('rs_vis_distance')";
        assert_eq!(numbers(&mut s, read), [0.5]);
        (s.exec("=test", b"get_console():execute('main_menu on')")).unwrap();
        assert!(!menu_open(&app));
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(menu_open(&app), "the action reached the app");
    }

    /// Script API B 2.4: `show()` opens the console window (console-window.md
    /// 1), `hide()` closes it (2), in order, applied by the app's next
    /// update; closing a closed one does nothing.
    #[test]
    fn the_scripts_show_and_hide_the_console_window() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let mut s = services_state(&app);
        (s.exec("=test", b"get_console():show()")).unwrap();
        assert!(!app.console_open(), "applied by the update");
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert!(app.console_open());
        (s.exec("=test", b"local c = get_console() c:show() c:hide()")).unwrap();
        app.update(&tree, 48.0, &mut input, &mut audio);
        assert!(!app.console_open(), "open, then closed");
        (s.exec("=test", b"get_console():hide()")).unwrap();
        app.update(&tree, 64.0, &mut input, &mut audio);
        assert!(!app.console_open());
        (s.exec("=test", b"get_console():hide() get_console():show()")).unwrap();
        app.update(&tree, 80.0, &mut input, &mut audio);
        assert!(app.console_open());
    }

    /// Script API B 3.5: the device pause is the app's pause: the global
    /// clock stands still under `pause(true)`, which sets the caption's flag
    /// (the pause was off), until `pause(false)`; `is_paused()` reads the
    /// main menu's pause too.
    #[test]
    fn the_device_pause_is_the_apps_pause() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let mut s = services_state(&app);
        let mut at = 16.0;
        let mut frame = |app: &mut App, input: &mut Input, ms: f64| {
            at += ms;
            app.update(&tree, at, input, &mut audio);
            input.end_frame();
            app.global_clock.now()
        };
        let paused = |s: &mut crate::script::loader::Scripts| {
            s.exec("=test", b"return device():is_paused()").unwrap()
        };
        assert_eq!(paused(&mut s), [false.into()]);
        assert!(!app.services.pause_caption());
        (s.exec("=test", b"device():pause(true)")).unwrap();
        assert!(app.services.paused() && app.services.pause_caption());
        let now = frame(&mut app, &mut input, 16.0);
        assert_eq!(frame(&mut app, &mut input, 1000.0), now, "the clock stands");
        assert_eq!(paused(&mut s), [true.into()]);
        (s.exec("=test", b"device():pause(false)")).unwrap();
        assert!(!app.services.paused() && !app.services.pause_caption());
        assert_eq!(frame(&mut app, &mut input, 16.0), now + 16);
        press(&mut input, Key::Escape);
        frame(&mut app, &mut input, 16.0);
        assert!(menu_open(&app));
        assert_eq!(paused(&mut s), [true.into()], "the menu's pause");
    }

    /// Script API B 3.2 to 3.4: `width` and `height` are the frames' size; a
    /// video-device reset sets them from `vid_mode` (display-mode.md A.5)
    /// and asks for a precache phase of 20 frames, which counts down at
    /// every frame's end; `frame` counts the frames.
    #[test]
    fn a_video_device_reset_reaches_the_device() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let mut s = services_state(&app);
        let device = b"local d = device() return d.width, d.height, d.precache_frame, d.frame";
        let video = app.video_mode();
        let first = numbers(&mut s, device);
        let size = [video.width as f64, video.height as f64];
        assert_eq!(first[..3], [size[0], size[1], 0.0]);
        app.set_video_mode(Resolution::new(800, 600));
        assert_eq!(app.video_mode(), Resolution::new(800, 600));
        assert_eq!(numbers(&mut s, device)[..3], [800.0, 600.0, 20.0]);
        app.update(&tree, 32.0, &mut input, &mut audio);
        assert_eq!(numbers(&mut s, device)[2..], [19.0, first[3] + 1.0]);
    }

    /// Script API B 3.2: the level's camera reaches the device every frame:
    /// its eye, directions, field of view and projection aspect factor.
    #[test]
    fn the_level_camera_reaches_the_device() {
        let (tree, mut app, mut input, mut audio) = in_level();
        let mut s = services_state(&app);
        let angles = crate::core::camera::Angles {
            yaw: 0.5,
            pitch: 0.25,
            roll: 0.0,
        };
        (app.level_mut().unwrap()).set_camera([3.0, 4.0, 5.0], angles);
        app.update(&tree, 32.0, &mut input, &mut audio);
        let view = app.level().unwrap().camera().view;
        let read = b"local d = device() local p, f, t, r = d.cam_pos, d.cam_dir, d.cam_top, \
            d.cam_right return p.x, p.y, p.z, f.x, f.y, f.z, t.x, t.y, t.z, r.x, r.y, r.z, d.fov, \
            d.aspect_ratio";
        let n = numbers(&mut s, read);
        let f = |v: [f32; 3]| v.map(f64::from);
        assert_eq!(n[0..3], f(view.eye));
        assert_eq!(n[3..6], f(view.direction));
        assert_eq!(n[6..9], f(view.up));
        let video = app.video_mode();
        let aspect = crate::core::camera::aspect_factor(video.width, video.height);
        assert_eq!(n[12..], [f64::from(view.fov_y_degrees), f64::from(aspect)]);
        // The right direction: a unit vector across the forward and up ones.
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        assert!(dot(&n[9..12], &n[3..6]).abs() < 1e-5);
        assert!(dot(&n[9..12], &n[6..9]).abs() < 1e-5);
        assert!((dot(&n[9..12], &n[9..12]) - 1.0).abs() < 1e-5);
    }

    /// Script API R 5.1, P 7.2; talk-window.md 6.2; talk-trade-switch.md
    /// 4.3, 5.2: the scripts see the talk screen shown while talking and
    /// while trading, and not once it closes; a line given while trading is
    /// in the answer log on
    /// the return to the talk (message 52), one given with the screen
    /// closed is not.
    #[test]
    fn the_scripts_see_the_talk_screen_and_their_lines_reach_its_log() {
        use crate::core::input::MouseButton;
        use crate::script::story::TalkMessage;
        use crate::talk_window::screen::{Keys, Said, TalkStart};
        use crate::talk_window::tests as talk;
        use crate::trade_window::tests as trade;
        let tree = fixture::tree();
        let data = fixture::data(&tree);
        let mut level = LevelScreen::empty(data.controls.clone(), 0);
        let mut screen =
            TalkScreen::new(talk::window_of(talk::TALK), trade::window_of(trade::TRADE));
        let story = Rc::new(RefCell::new(Story::new()));
        let sides = ScriptSides(None, Some(Rc::clone(&story)));
        let flags = || story.borrow().talk_screen_shown;
        let give = |text: &str, template: &str| {
            story.borrow_mut().give_talk_message(TalkMessage {
                text: text.as_bytes().to_vec(),
                texture: b"ui\\ui_iconstotal".to_vec(),
                rect: [0.0, 0.0, 83.0, 47.0],
                template: template.as_bytes().to_vec(),
            });
        };
        let log = |screen: &TalkScreen| -> Vec<(String, String)> {
            (screen.state().window.answers.iter())
                .map(|e| (e.template.clone(), e.text.clone()))
                .collect()
        };
        let entry = |template: &str, text: &str| (template.to_owned(), text.to_owned());
        sides.sync_talk(Some(&screen));
        assert!(!flags(), "not shown yet");
        give("before", "iconed_answer_item");
        let start = TalkStart {
            player: talk::hero(),
            partner: talk::wolf(),
            special_mode: false,
            said: vec![Said::Phrase {
                speaker: "Wolf".into(),
                text: "Hello".into(),
            }],
        };
        screen.show(&data, Some(start), 7, [0.0, 0.0]).unwrap();
        talk_events(&mut level, &mut screen, &sides);
        assert!(flags(), "talking");
        give("talking", "iconed_answer_item");
        add_iconed_lines(&data, &story, Some(&mut screen)).unwrap();
        assert_eq!(
            log(&screen),
            [
                entry("other_answer_item", "Hello"),
                entry("iconed_answer_item", "talking")
            ],
            "the line given before the screen showed is not given"
        );
        (screen.switch_to_trade(&data, 7, &mut crate::trade_window::NoSides)).unwrap();
        talk_events(&mut level, &mut screen, &sides);
        assert!(flags(), "trading");
        give("trading", "iconed_trade_info");
        add_iconed_lines(&data, &story, Some(&mut screen)).unwrap();
        // The trade window's leave button: message 52.
        let b = (screen.trade)
            .button_rect(crate::trade_window::LEAVE_BUTTON)
            .unwrap();
        let at = [b.x + 10.0, b.y + 10.0];
        let mut input = Input::new();
        for (now, pressed) in [(16, true), (32, false)] {
            input.handle(Event::PointerMoved { at });
            input.handle(Event::PointerButton {
                at: Some(at),
                button: MouseButton::Left,
                pressed,
                time: now as f64,
            });
            let sides = &mut crate::trade_window::NoSides;
            let keys = Keys::default();
            (screen.input(&data, &input, &keys, false, false, now, sides)).unwrap();
            input.end_frame();
        }
        sides.sync_talk(Some(&screen));
        assert!(flags(), "back to the talk");
        let s = screen.state();
        assert!(s.window.shown && !s.trade.shown);
        assert_eq!(
            log(&screen),
            [
                entry("other_answer_item", "Hello"),
                entry("iconed_answer_item", "talking"),
                entry("iconed_trade_info", "trading")
            ]
        );
        screen.close();
        talk_events(&mut level, &mut screen, &sides);
        assert!(!flags(), "closed");
        give("closed", "iconed_answer_item");
        add_iconed_lines(&data, &story, Some(&mut screen)).unwrap();
        assert_eq!(log(&screen).len(), 3, "not given while closed");
    }
}
