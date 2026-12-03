// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The menu with what it opens, on the title screen and during a game
//! (docs/behavior/title-menu.md sections 2 and 4.5,
//! docs/behavior/save-load-screens.md sections 1, 2 and 12): the item list,
//! its sub-screens (options, save, load; one shows at a time, the list is
//! hidden meanwhile) and its own message boxes (the quit boxes, the last
//! save's confirmation).
//!
//! Each sub-screen is made on its first opening after the menu opened and
//! kept until the menu closes ([`MenuScreens::menu_opened`]).

use std::io;
use std::rc::Rc;

use serde::Serialize;

use crate::audio::AudioOut;
use crate::core::console::Console;
use crate::core::input::{Control, Input};
use crate::core::vfs::Vfs;
use crate::data::GameData;
use crate::dialog::{self, Answer, Ev, MessageBox, MessageBoxState};
use crate::draw::Ctx;
use crate::options::{OptionsData, OptionsScreen, OptionsState};
use crate::save_load::{
    CONFIRM_LOAD_SAVE, FieldFont, LoadScreen, LoadScreenState, QUIT_GAME, QUIT_GAME_TEXT,
    QUIT_WINDOWS, SaveLoadData, SaveScreen, SaveScreenState,
};
use crate::saved_games::SavedGames;
use crate::scene::Scene;
use crate::title_menu::{Request, TitleMenu, TitleMenuState};
use volya_engine_formats::ui::Resolution;

/// The sub-screen shown instead of the item list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sub {
    Options,
    Save,
    Load,
}

/// What a box over the item list is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuBox {
    QuitWindows,
    QuitGame,
    LastSave,
}

/// What the menu's frame asks of the app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuFrame {
    /// A new game of this difficulty (title-menu.md section 4.5).
    pub new_game: Option<&'static str>,
    /// `main_menu off`: back to the game.
    pub return_to_game: bool,
    /// `disconnect`: the game ends, the title screen's menu opens.
    pub disconnect: bool,
    /// The options screen closed with a video restart marked.
    pub video_restart: bool,
    /// The options screen closed with a sound restart marked.
    pub sound_restart: bool,
    /// The options screen closed: the settings are to be stored.
    pub store_config: bool,
    /// A screen failed to open: fatal, as in the original (ui-layout.md
    /// 1.2 – 1.4, 7.2; text-and-fonts.md 2.5, 2.6).
    // TODO(#339): 1.2 (a missing include) and 1.4 (a missing required
    // element) say "error", not fatal; no spec says what follows.
    pub fatal: Option<String>,
}

/// What a frame needs besides the menu.
pub struct Frame<'a> {
    pub tree: &'a dyn Vfs,
    pub data: &'a GameData,
    pub console: &'a mut Console,
    /// The screen's own size (the resolution list).
    pub native: Resolution,
    /// The resolution drawn at (layouts' `_16` rule).
    pub video: Resolution,
    pub now: u64,
    pub input: &'a Input,
    pub audio: &'a mut dyn AudioOut,
    /// The save screen's name-field font, while it shows.
    pub field_font: Option<&'a FieldFont>,
}

/// The last-save item's commands (title-menu.md 4.5).
const LAST_SAVE: &[&str] = &["main_menu off", "load_last_save"];

/// Executes the console lines `commands`, in order; their actions run as
/// the frame's console actions do.
fn execute(console: &mut Console, commands: &[impl AsRef<str>]) {
    for line in commands {
        console.exec(line.as_ref());
    }
}

#[derive(Default)]
pub struct MenuScreens {
    options_data: Option<OptionsData>,
    options: Option<OptionsScreen>,
    data: Option<SaveLoadData>,
    save: Option<SaveScreen>,
    load: Option<LoadScreen>,
    sub: Option<Sub>,
    message: Option<(MessageBox, MenuBox)>,
    saves: SavedGames,
    /// Files deleted from the saved-games folder, for the platform.
    deleted: Vec<String>,
    /// Files written to the saved-games folder, for the platform.
    written: Vec<(String, Rc<Vec<u8>>)>,
    /// The time of the last hold step of any scroll bar, 0 at program
    /// start (save-load-screens.md section 3.5).
    last_hold: u64,
    /// The page can't take the browser's full screen
    /// ([`OptionsScreen::set_full_screen_supported`]).
    no_full_screen: bool,
    /// Live WebXR per-eye swapchain resolution for the options screen
    /// ([`OptionsScreen::set_xr_video_mode`], #1333).
    xr_video_mode: Option<Resolution>,
    /// Forces the in-engine [`crate::on_screen_keyboard::OnScreenKeyboard`] on
    /// the save screen (`docs/architecture/vr.md` §World-space UI, #1265).
    on_screen_keyboard: bool,
}

impl MenuScreens {
    pub fn saves(&self) -> &SavedGames {
        &self.saves
    }

    pub fn saves_mut(&mut self) -> &mut SavedGames {
        &mut self.saves
    }

    pub fn set_saves(&mut self, saves: SavedGames) {
        self.saves = saves;
    }

    /// The files deleted since the last call.
    pub fn take_deleted(&mut self) -> Vec<String> {
        std::mem::take(&mut self.deleted)
    }

    /// File `path` of the saved-games folder written with `bytes`
    /// ([`SavedGames::write`]), for the platform too. A deletion of it not
    /// yet handed over is dropped: the platform writes after deleting.
    pub fn write_save(&mut self, path: &str, bytes: Vec<u8>) {
        let bytes = Rc::new(bytes);
        self.saves.write(path, Rc::clone(&bytes));
        self.deleted.retain(|d| d != path);
        self.written.push((path.to_owned(), bytes));
    }

    /// The files written since the last call, with their contents.
    pub fn take_written(&mut self) -> Vec<(String, Rc<Vec<u8>>)> {
        std::mem::take(&mut self.written)
    }

    /// Whether the page can take the browser's full screen.
    pub fn set_full_screen_supported(&mut self, supported: bool) {
        self.no_full_screen = !supported;
        if let Some(o) = &mut self.options {
            o.set_full_screen_supported(supported);
        }
    }

    /// Sets or clears the live WebXR per-eye swapchain resolution for the
    /// options screen ([`OptionsScreen::set_xr_video_mode`], #1333).
    pub fn set_xr_video_mode(&mut self, eye_resolution: Option<Resolution>) {
        self.xr_video_mode = eye_resolution;
        if let Some(o) = &mut self.options {
            o.set_xr_video_mode(eye_resolution);
        }
    }

    /// Live WebXR per-eye swapchain resolution, if in VR.
    pub fn xr_video_mode(&self) -> Option<Resolution> {
        self.xr_video_mode
    }

    pub(crate) fn sync_flat_video_controls(
        &mut self,
        data: &GameData,
        console: &Console,
        native: Resolution,
    ) {
        if let Some(o) = &mut self.options {
            o.sync_flat_video_controls(data, console, native);
        }
    }

    /// Enables or disables automatic [`crate::on_screen_keyboard::OnScreenKeyboard`]
    /// activation when clicking the save-name field (used during WebXR sessions).
    pub fn set_on_screen_keyboard(&mut self, on: bool) {
        self.on_screen_keyboard = on;
        if let Some(s) = &mut self.save {
            s.set_on_screen_keyboard(on);
        }
    }

    /// The menu (re)opened: its screens are made afresh when next opened
    /// (save-load-screens.md section 12).
    pub fn menu_opened(&mut self) {
        self.options = None;
        self.save = None;
        self.load = None;
        self.sub = None;
        self.message = None;
    }

    /// Drops cached `_16`-dependent layout data when the UI layout aspect changes
    /// (such as entering or leaving the `4:3` WebXR UI quad).
    pub fn clear_layout_cache(&mut self) {
        self.options_data = None;
        self.data = None;
        self.menu_opened();
    }

    pub fn sub(&self) -> Option<Sub> {
        self.sub
    }

    /// The save screen's name field (UI units) and whether it has focus,
    /// while it shows with no box over it (#94).
    pub fn text_field(&self) -> Option<(volya_engine_formats::ui::layout::Rect, bool)> {
        match self.sub {
            Some(Sub::Save) => self.save.as_ref()?.text_field(),
            _ => None,
        }
    }

    /// The gamepad cursor's targets ([`Input::pad_cursor_frame`]): the
    /// clickable elements of what shows, `menu`'s rows under no box.
    pub fn cursor_targets(&self, menu: &TitleMenu, data: &GameData) -> Vec<[f32; 4]> {
        let rects = match self.sub {
            Some(Sub::Options) => self.options.as_ref().map(OptionsScreen::cursor_targets),
            Some(Sub::Save) => self.save.as_ref().map(SaveScreen::cursor_targets),
            Some(Sub::Load) => self.load.as_ref().map(LoadScreen::cursor_targets),
            None => Some(match &self.message {
                Some((m, _)) => m.targets(),
                None => menu.cursor_targets(data),
            }),
        };
        dialog::cursor_targets(&rects.unwrap_or_default())
    }

    /// Whether the save screen's on-screen keyboard takes the gamepad
    /// (#94).
    pub fn typing(&self) -> bool {
        self.sub == Some(Sub::Save) && self.save.as_ref().is_some_and(SaveScreen::typing)
    }

    /// The save screen's name-field font, while it shows.
    pub fn field_font(&self) -> Option<volya_engine_formats::text::font::UiFont> {
        match self.sub {
            Some(Sub::Save) => self.save.as_ref().map(SaveScreen::field_font),
            _ => None,
        }
    }

    fn save_load(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        video: Resolution,
    ) -> io::Result<&SaveLoadData> {
        if self.data.is_none() {
            self.data = Some(SaveLoadData::load(tree, data, video)?);
        }
        Ok(self.data.as_ref().expect("loaded"))
    }

    /// One frame of `menu` and what shows over or instead of it.
    pub fn update(&mut self, menu: &mut TitleMenu, f: Frame) -> MenuFrame {
        let mut out = MenuFrame::default();
        let Frame {
            tree,
            data,
            console,
            native,
            video,
            now,
            input,
            audio,
            field_font,
        } = f;
        let none = Input::new();
        match self.sub {
            Some(Sub::Options) => {
                // The menu is hidden meanwhile (title-menu.md 4.5); its music
                // plays on, not restarted (section 6).
                let screen = self.options.as_mut().expect("open options");
                screen.update(data, console, native, now, input);
                menu.update_hidden(data, now);
                if let Some(closed) = screen.take_closed() {
                    self.sub = None;
                    menu.set_cursor(data, input.cursor_ui());
                    out.video_restart = closed.video_restart;
                    out.sound_restart = closed.sound_restart;
                    out.store_config = true;
                }
                return out;
            }
            Some(Sub::Save) => {
                let (Some(sl), Some(screen)) = (self.data.as_ref(), self.save.as_mut()) else {
                    self.sub = None;
                    return out;
                };
                let o = screen.update(
                    data,
                    sl,
                    &mut self.saves,
                    field_font,
                    now,
                    input,
                    &mut self.last_hold,
                );
                self.deleted.extend(o.deleted);
                execute(console, &o.commands);
                out.fatal = screen.take_fatal();
                menu.update_hidden(data, now);
                if o.closed {
                    self.sub = None;
                    menu.set_cursor(data, screen.cursor());
                }
                return out;
            }
            Some(Sub::Load) => {
                let (Some(sl), Some(screen)) = (self.data.as_ref(), self.load.as_mut()) else {
                    self.sub = None;
                    return out;
                };
                let o = screen.update(
                    tree,
                    data,
                    sl,
                    &mut self.saves,
                    now,
                    input,
                    &mut self.last_hold,
                );
                self.deleted.extend(o.deleted);
                execute(console, &o.commands);
                out.fatal = screen.take_fatal();
                menu.update_hidden(data, now);
                if o.closed {
                    self.sub = None;
                    menu.set_cursor(data, screen.cursor());
                }
                return out;
            }
            None => {}
        }
        if let Some((m, purpose)) = &mut self.message {
            // The box takes the input; the menu behind it animates.
            let mut cursor = menu.cursor();
            let mut answer = None;
            for e in dialog::events(data, input) {
                if let Ev::Move(p) = e {
                    cursor = p;
                }
                if let Some(a) = m.event(e, cursor) {
                    answer = Some(a);
                    break;
                }
            }
            m.frame(cursor);
            let purpose = *purpose;
            menu.set_cursor(data, cursor);
            menu.update(data, now, &none, audio);
            if let Some(a) = answer {
                self.message = None;
                if a == Answer::Yes {
                    match purpose {
                        // `quit`: the game exits.
                        MenuBox::QuitWindows => menu.quit(audio),
                        MenuBox::QuitGame => out.disconnect = true,
                        MenuBox::LastSave => execute(console, LAST_SAVE),
                    }
                }
            }
            return out;
        }
        // During a game the key bound to `quit` toggles the menu
        // (save-load-screens.md section 2): on its main page it closes it.
        let quit_key = input.device_changes().iter().any(|&(c, pressed)| {
            pressed && matches!(c, Control::Key(k) if data.quit_keys.contains(&k))
        });
        if menu.in_game() && quit_key {
            out.return_to_game = true;
            return out;
        }
        menu.update(data, now, input, audio);
        out.new_game = menu.take_new_game();
        let Some(request) = menu.take_request() else {
            return out;
        };
        let cursor = menu.cursor();
        let opened = match request {
            Request::Return => {
                out.return_to_game = true;
                Ok(())
            }
            Request::Options => self.open_options(tree, data, console, native, video, now, cursor),
            Request::Save | Request::Load => self.open_save_load(
                tree,
                data,
                video,
                now,
                cursor,
                request == Request::Save,
                menu.in_game(),
            ),
            Request::QuitWindows => self.show_box(
                (tree, data, video),
                QUIT_WINDOWS,
                None,
                MenuBox::QuitWindows,
                cursor,
            ),
            // Title-menu 4.5: the single-player text.
            Request::QuitGame => self.show_box(
                (tree, data, video),
                QUIT_GAME,
                Some(QUIT_GAME_TEXT),
                MenuBox::QuitGame,
                cursor,
            ),
            Request::LastSave if menu.in_game() => self.show_box(
                (tree, data, video),
                CONFIRM_LOAD_SAVE,
                None,
                MenuBox::LastSave,
                cursor,
            ),
            Request::LastSave => {
                execute(console, LAST_SAVE);
                Ok(())
            }
        };
        if let Err(e) = opened {
            out.fatal = Some(e.to_string());
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn open_options(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        console: &mut Console,
        native: Resolution,
        video: Resolution,
        now: u64,
        cursor: [f32; 2],
    ) -> io::Result<()> {
        let context = |e: io::Error| io::Error::new(e.kind(), format!("options: {e}"));
        if self.options_data.is_none() {
            self.options_data = Some(OptionsData::load(tree, data, video).map_err(context)?);
        }
        if self.options.is_none() {
            let opt = self.options_data.as_ref().expect("loaded");
            self.options = Some(OptionsScreen::new(data, opt).map_err(context)?);
        }
        let screen = self.options.as_mut().expect("made");
        screen.set_full_screen_supported(!self.no_full_screen);
        screen.set_xr_video_mode(self.xr_video_mode);
        screen.open(data, console, native, now, cursor);
        self.sub = Some(Sub::Options);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn open_save_load(
        &mut self,
        tree: &dyn Vfs,
        data: &GameData,
        video: Resolution,
        now: u64,
        cursor: [f32; 2],
        save: bool,
        in_game: bool,
    ) -> io::Result<()> {
        let context = |e: io::Error| {
            let what = if save { "save" } else { "load" };
            io::Error::new(e.kind(), format!("{what}: {e}"))
        };
        self.save_load(tree, data, video).map_err(context)?;
        let sl = self.data.as_ref().expect("loaded");
        if save {
            let saves = &self.saves;
            let on_screen = self.on_screen_keyboard;
            let s = self.save.get_or_insert_with(|| SaveScreen::new(sl, saves));
            s.set_on_screen_keyboard(on_screen);
            s.open(now, cursor);
            self.sub = Some(Sub::Save);
        } else {
            let saves = &self.saves;
            let s = self
                .load
                .get_or_insert_with(|| LoadScreen::new(sl, saves, in_game));
            s.open(now, cursor);
            self.sub = Some(Sub::Load);
        }
        Ok(())
    }

    /// Shows box `name`, with text key `text` in place of the data's. A box
    /// the data lacks fails (ui-layout.md 1.4).
    // TODO(#339): 1.4 says "error", not fatal.
    fn show_box(
        &mut self,
        (tree, data, video): (&dyn Vfs, &GameData, Resolution),
        name: &str,
        text: Option<&str>,
        purpose: MenuBox,
        cursor: [f32; 2],
    ) -> io::Result<()> {
        let mut desc = self.save_load(tree, data, video)?.message_box(data, name)?;
        if let Some(key) = text {
            desc = desc.with_text(key);
        }
        self.message = Some((MessageBox::new(desc, cursor), purpose));
        Ok(())
    }

    /// The frame: the shown sub-screen, or the menu with its box over it.
    pub fn scene(&self, menu: &TitleMenu, ctx: &mut Ctx) -> io::Result<Scene> {
        match self.sub {
            Some(Sub::Options) => self.options.as_ref().expect("open options").scene(ctx),
            Some(Sub::Save) => self.save.as_ref().expect("open save").scene(ctx),
            Some(Sub::Load) => self.load.as_ref().expect("open load").scene(ctx),
            None => {
                let mut scene = menu.scene(ctx)?;
                if let Some((m, _)) = &self.message {
                    // The cursor stays on top.
                    let cursor = scene.sprites.iter().rposition(|s| s.layer == "cursor");
                    let tail = cursor.map(|i| scene.sprites.split_off(i));
                    m.draw(ctx, &mut scene)?;
                    // The lens stays while a box shows (title-menu.md 4.6).
                    if let Some(lens) = &mut scene.lens {
                        lens.drawn = scene.sprites.len();
                    }
                    scene.sprites.extend(tail.into_iter().flatten());
                }
                Ok(scene)
            }
        }
    }

    pub fn state(&self, menu: &TitleMenu, data: &GameData, now: u64) -> MenuState {
        MenuState {
            menu: menu.state(data, now),
            options: self
                .options
                .as_ref()
                .filter(|_| self.sub == Some(Sub::Options))
                .map(|o| Box::new(o.state(data))),
            save_screen: self
                .save
                .as_ref()
                .filter(|_| self.sub == Some(Sub::Save))
                .map(|s| Box::new(s.state())),
            load_screen: self
                .load
                .as_ref()
                .filter(|_| self.sub == Some(Sub::Load))
                .map(|s| Box::new(s.state())),
            message: self.message.as_ref().map(|(m, _)| m.state()),
            error: None,
        }
    }
}

/// The menu as the engine interface reports it.
#[derive(Clone, Debug, Serialize)]
pub struct MenuState {
    /// The item list.
    pub menu: TitleMenuState,
    /// The options screen while it shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Box<OptionsState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_screen: Option<Box<SaveScreenState>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_screen: Option<Box<LoadScreenState>>,
    /// The box over the item list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<MessageBoxState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::input::{CursorButton, Event, GamepadAxis, GamepadButton, Key, MouseButton};
    use crate::fixture::{self, FakeAudio};
    use crate::saved_games::{LocalTime, SavedFile};
    use crate::title_menu::Opening;

    const XGA: Resolution = Resolution::new(1024, 768);

    struct Run {
        tree: fixture::MemVfs,
        data: GameData,
        console: Console,
        screens: MenuScreens,
        menu: TitleMenu,
        input: Input,
        audio: FakeAudio,
        now: u64,
    }

    impl Run {
        fn new(in_game: bool) -> Self {
            let tree = fixture::tree();
            let data = fixture::data(&tree);
            let mut audio = FakeAudio::default();
            let opening = Opening {
                in_game,
                last_save: false,
            };
            let menu = TitleMenu::open(&data, 0, &Input::new(), &mut audio, opening);
            Self {
                console: data.console(),
                tree,
                data,
                screens: MenuScreens::default(),
                menu,
                input: Input::new(),
                audio,
                now: 0,
            }
        }

        fn frame(&mut self) -> MenuFrame {
            self.now += 16;
            // The gamepad drives the cursor, as the app has it (#835).
            let targets = self.screens.cursor_targets(&self.menu, &self.data);
            self.input.set_pad_cursor(true);
            (self.input).pad_cursor_frame(self.now as f64 * 100.0, &targets, true);
            let out = self.screens.update(
                &mut self.menu,
                Frame {
                    tree: &self.tree,
                    data: &self.data,
                    console: &mut self.console,
                    native: XGA,
                    video: XGA,
                    now: self.now,
                    input: &self.input,
                    audio: &mut self.audio,
                    field_font: None,
                },
            );
            self.input.end_frame();
            out
        }

        fn key(&mut self, key: Key) -> MenuFrame {
            for pressed in [true, false] {
                self.input.handle(Event::Key { key, pressed });
            }
            self.frame()
        }

        fn item(&mut self, i: usize) -> MenuFrame {
            for _ in 0..i {
                self.key(Key::Down);
            }
            self.key(Key::Enter)
        }

        /// Trackpad emulation (#1359): a slide bringing the cursor to UI
        /// point `at`, then a tap.
        fn tap(&mut self, at: [f32; 2]) -> MenuFrame {
            let [x, y] = self.input.cursor_ui();
            self.input.handle(Event::CursorMotion {
                delta: [at[0] - x, at[1] - y],
            });
            self.frame();
            for pressed in [true, false] {
                self.input.handle(Event::CursorButton {
                    button: CursorButton::Click,
                    pressed,
                });
            }
            self.frame()
        }

        /// Steers the cursor to `to` with the gamepad's left stick, at a
        /// third of full tilt, then lets it go.
        fn stick_to(&mut self, to: [f32; 2]) {
            self.steer(to, |input, [x, y]| {
                for (axis, value) in [(GamepadAxis::LeftX, x), (GamepadAxis::LeftY, y)] {
                    input.handle(Event::GamepadAxis { axis, value });
                }
            });
        }

        /// Steers the cursor to `to` with a stick `push`ed by its value,
        /// half way out, then lets it go.
        fn steer(&mut self, to: [f32; 2], push: impl Fn(&mut Input, [f32; 2])) {
            for _ in 0..400 {
                let [x, y] = self.input.cursor_ui();
                let (dx, dy) = (to[0] - x, to[1] - y);
                let d = dx.hypot(dy);
                if d < 3.0 {
                    break;
                }
                push(&mut self.input, [dx / d * 0.5, dy / d * 0.5]);
                self.frame();
            }
            push(&mut self.input, [0.0, 0.0]);
            self.frame();
        }

        fn pad(&mut self, button: GamepadButton) {
            for pressed in [true, false] {
                self.input.handle(Event::GamepadButton { button, pressed });
                self.frame();
            }
        }

        fn state(&self) -> MenuState {
            self.screens.state(&self.menu, &self.data, self.now)
        }

        /// The console lines executed since the last call, as `name
        /// argument`.
        fn commands(&mut self) -> Vec<String> {
            let line = |l: crate::core::console::ActionLine| {
                format!("{} {}", l.name, l.argument).trim_end().to_owned()
            };
            self.console.take_actions().into_iter().map(line).collect()
        }

        /// The saves `rows` ((path, modified ms, contents)) in the folder.
        /// (What the load screen's information area reads of them fails
        /// on the fixture's data, which lacks the game graph; that is not
        /// looked at.)
        fn set_saves(&mut self, rows: &[(&str, f64, Vec<u8>)]) {
            use crate::saved_games::tests::{MemFiles, file};
            let listed = rows.iter().map(|(p, ms, b)| file(p, *ms, b)).collect();
            let files = rows.iter().map(|(p, _, b)| ((*p).to_owned(), b.clone()));
            let source = Rc::new(MemFiles(files.collect()));
            self.screens
                .set_saves(SavedGames::new(listed, Some(source)));
        }

        fn scene(&self) -> Scene {
            let mut assets = fixture::assets();
            let mut ctx = Ctx {
                tree: &self.tree,
                data: &self.data,
                assets: &mut assets,
                resolution: XGA,
                surface: crate::draw::Surface::screen(XGA),
                clock_ms: self.now,
            };
            self.screens.scene(&self.menu, &mut ctx).unwrap()
        }
    }

    fn centre([x, y, w, h]: [f32; 4]) -> [f32; 2] {
        [x + w / 2.0, y + h / 2.0]
    }

    #[test]
    fn return_and_escape_close_the_in_game_menu() {
        let mut r = Run::new(true);
        assert!(r.item(0).return_to_game, "Возврат к игре");
        let mut r = Run::new(true);
        assert!(r.key(Key::Escape).return_to_game, "Escape on the main page");
    }

    #[test]
    fn quitting_the_game_asks_first() {
        let mut r = Run::new(true);
        assert_eq!(r.item(6), MenuFrame::default());
        let message = r.state().message.expect("the box");
        assert_eq!(message.name, "message_box_quit_game");
        assert_eq!(message.text, "ui_mm_quit_game_message");
        assert_eq!(message.buttons[0].rect, [450.0, 404.0, 117.0, 29.0]);
        assert_eq!(message.buttons[1].rect, [570.0, 404.0, 117.0, 29.0]);
        let scene = r.scene();
        let layers: Vec<&str> = scene.sprites.iter().map(|s| s.layer.as_str()).collect();
        assert!(layers.contains(&"message") && layers.contains(&"message yes"));
        assert_eq!(layers.last(), Some(&"cursor"), "the cursor on top");
        // Keys do nothing to a box; the menu behind gets none.
        r.key(Key::Enter);
        r.key(Key::Escape);
        assert!(r.state().message.is_some());
        assert_eq!(r.state().menu.selected, 6);
        // "Нет" closes it; the menu stays.
        assert_eq!(r.tap(centre(message.buttons[1].rect)), MenuFrame::default());
        assert!(r.state().message.is_none());
        // "Да" disconnects.
        r.key(Key::Enter);
        let yes = centre(r.state().message.unwrap().buttons[0].rect);
        assert!(r.tap(yes).disconnect);
    }

    #[test]
    fn quitting_to_windows_asks_first_on_the_title_screen_too() {
        let mut r = Run::new(false);
        r.item(5);
        let message = r.state().message.expect("the box");
        assert_eq!(message.name, "message_box_quit_windows");
        assert!(!r.menu.quit_requested());
        // A gamepad reaches the buttons: its left stick moves the cursor,
        // south clicks.
        r.stick_to(centre(message.buttons[0].rect));
        r.pad(GamepadButton::South);
        assert!(r.menu.quit_requested(), "{:?}", r.state().message);
    }

    #[test]
    fn the_load_screen_lists_no_saves_and_escape_returns() {
        let mut r = Run::new(true);
        r.item(2);
        let load = r.state().load_screen.expect("the load screen");
        assert!(load.screen.list.rows.is_empty());
        assert!(!load.screen.list.scroll_bar);
        assert_eq!(load.screen.list.rect, [490.0, 399.0, 429.0, 180.0]);
        assert_eq!(load.screen.list.visible, 10);
        let scene = r.scene();
        for layer in [
            "back_video",
            "background",
            "newspaper_video",
            "form",
            "picture",
            "file_info",
            "caption",
            "btn action",
            "cursor",
        ] {
            assert!(scene.first(layer).is_some(), "{layer}");
        }
        assert!(scene.first("bar").is_none(), "the menu is hidden");
        // Load and Delete do nothing without a selection.
        r.tap(centre(load.screen.buttons[0].rect));
        r.tap(centre(load.screen.buttons[1].rect));
        let s = r.state().load_screen.unwrap();
        assert!(s.screen.message.is_none() && r.commands().is_empty());
        // Esc returns to the menu, which kept its selection.
        r.key(Key::Escape);
        let s = r.state();
        assert!(s.load_screen.is_none());
        assert_eq!(s.menu.selected, 2);
        // Cancel too.
        r.key(Key::Enter);
        let cancel = centre(r.state().load_screen.unwrap().screen.buttons[2].rect);
        r.tap(cancel);
        assert!(r.state().load_screen.is_none());
    }

    #[test]
    fn the_save_screen_asks_for_a_name_and_saves() {
        let mut r = Run::new(true);
        r.item(3);
        let s = r.state().save_screen.expect("the save screen");
        assert_eq!(s.screen.list.rect, [490.0, 274.0, 429.0, 287.0]);
        assert_eq!(s.screen.list.visible, 15);
        let save = centre(s.screen.buttons[0].rect);
        // An empty name: "Имя файла пустое" (OK).
        r.tap(save);
        let message = r.state().save_screen.unwrap().screen.message.unwrap();
        assert_eq!(message.name, "message_box_empty_file_name");
        r.tap(centre(message.buttons[0].rect));
        assert!(r.state().save_screen.unwrap().screen.message.is_none());
        // Typing needs the field's focus.
        r.key(Key::A);
        assert_eq!(r.state().save_screen.unwrap().name, "");
        r.tap([500.0, 234.0]);
        let shift = |pressed| Event::Key {
            key: Key::LeftShift,
            pressed,
        };
        r.input.handle(shift(true));
        r.key(Key::M);
        r.input.handle(shift(false));
        for k in [Key::Y, Key::Digit1] {
            r.key(k);
        }
        let s = r.state().save_screen.unwrap();
        assert!(s.focused);
        assert_eq!(s.name, "My1");
        assert!(r.commands().is_empty());
        // Section 4.3: the console line `save My1`, which the console
        // lower-cases (8.1), then back to the menu.
        r.tap(save);
        assert_eq!(r.commands(), ["save my1"]);
        let s = r.state();
        assert!(s.save_screen.is_none());
        assert_eq!(s.menu.selected, 3);
        // The screen is kept within one menu opening (section 12): the
        // field keeps its text.
        r.key(Key::Enter);
        assert_eq!(r.state().save_screen.unwrap().name, "My1");
        r.key(Key::Escape);
        r.screens.menu_opened();
        r.key(Key::Enter);
        assert_eq!(r.state().save_screen.unwrap().name, "", "made anew");
    }

    #[test]
    fn the_save_screen_saves_over_a_save_once_confirmed() {
        let mut r = Run::new(true);
        r.set_saves(&[("Alpha.sav", 2.0, Vec::new())]);
        r.item(3);
        r.tap([600.0, 274.0 + 9.0]);
        let s = r.state().save_screen.unwrap();
        assert_eq!(s.name, "alpha");
        r.tap(centre(s.screen.buttons[0].rect));
        let m = r.state().save_screen.unwrap().screen.message.unwrap();
        assert_eq!(m.name, "message_box_file_already_exist");
        assert!(r.commands().is_empty());
        // "Да" saves under the name and returns to the menu.
        r.tap(centre(m.buttons[0].rect));
        assert_eq!(r.commands(), ["save alpha"]);
        assert!(r.state().save_screen.is_none());
    }

    #[test]
    fn a_name_with_a_forbidden_character_returns_without_saving() {
        let mut r = Run::new(true);
        r.item(3);
        r.tap([500.0, 234.0]);
        for (key, pressed) in [
            (Key::LeftShift, true),
            (Key::Slash, true),
            (Key::Slash, false),
            (Key::LeftShift, false),
        ] {
            r.input.handle(Event::Key { key, pressed });
        }
        r.frame();
        assert_eq!(r.state().save_screen.unwrap().name, "?");
        let save = centre(r.state().save_screen.unwrap().screen.buttons[0].rect);
        r.tap(save);
        // `save ?` refuses it (section 8.1).
        assert_eq!(r.commands(), ["save ?"]);
        assert!(r.state().save_screen.is_none(), "back to the menu");
    }

    #[test]
    fn deleting_and_overwriting_ask_first() {
        let mut r = Run::new(true);
        let file = |path: &str, head: Vec<u8>| SavedFile {
            path: path.into(),
            modified_ms: 2.0,
            modified: LocalTime::default(),
            head,
        };
        r.screens.set_saves(SavedGames::new(
            vec![
                file("Alpha.sav", vec![0xff, 0xff, 0xff, 0xff, 3, 0, 0, 0]),
                file("alpha.dds", Vec::new()),
            ],
            None,
        ));
        r.item(3);
        // A row click (the mouse over it first) puts its name in the field.
        r.input.handle(Event::PointerMoved {
            at: [600.0, 274.0 + 9.0],
        });
        r.frame();
        for pressed in [true, false] {
            r.input.handle(Event::PointerButton {
                at: None,
                button: MouseButton::Left,
                pressed,
                time: 0.0,
            });
        }
        r.frame();
        let s = r.state().save_screen.unwrap();
        assert_eq!(s.screen.list.rows[0].time, "[00:00:0000 00:00]");
        assert_eq!(
            (s.name.as_str(), s.screen.list.selected),
            ("alpha", Some(0))
        );
        // Saving under an existing name asks to overwrite; "Нет" closes.
        r.tap(centre(s.screen.buttons[0].rect));
        let m = r.state().save_screen.unwrap().screen.message.unwrap();
        assert_eq!(m.name, "message_box_file_already_exist");
        r.tap(centre(m.buttons[1].rect));
        // Delete asks; "Да" deletes the save and its picture.
        r.tap(centre(s.screen.buttons[1].rect));
        let m = r.state().save_screen.unwrap().screen.message.unwrap();
        assert_eq!(m.name, "message_box_delete_file_name");
        r.tap(centre(m.buttons[0].rect));
        let s = r.state().save_screen.unwrap();
        assert!(s.screen.list.rows.is_empty() && s.screen.list.selected.is_none());
        assert_eq!(r.screens.take_deleted(), ["Alpha.sav", "alpha.dds"]);
        assert!(r.screens.saves().files().is_empty());
    }

    #[test]
    fn a_tapped_row_puts_its_name_in_the_field() {
        let mut r = Run::new(true);
        let file = |path: &str, ms: f64| SavedFile {
            path: path.into(),
            modified_ms: ms,
            modified: LocalTime::default(),
            head: Vec::new(),
        };
        r.screens.set_saves(SavedGames::new(
            vec![file("first.sav", 2.0), file("second.sav", 1.0)],
            None,
        ));
        r.item(3);
        // No hover before: the tap moves, presses and releases at once.
        r.tap([600.0, 274.0 + 18.0 + 9.0]);
        let s = r.state().save_screen.unwrap();
        assert_eq!(
            (s.name.as_str(), s.screen.list.selected),
            ("second", Some(1))
        );
        assert_eq!(s.screen.list.focused, Some(1));
    }

    #[test]
    fn the_quit_key_closes_the_in_game_menu_even_rebound() {
        let mut r = Run::new(true);
        r.data.quit_keys = vec![Key::F10];
        assert!(r.key(Key::F10).return_to_game);
        // On the title screen it does nothing.
        let mut r = Run::new(false);
        r.data.quit_keys = vec![Key::F10];
        assert_eq!(r.key(Key::F10), MenuFrame::default());
    }

    #[test]
    fn the_in_game_last_save_item_asks_then_loads_it() {
        let mut r = Run::new(true);
        r.console.set_last_save("mine");
        assert_eq!(r.state().menu.items[1].name, "btn_lastsave");
        r.item(1);
        let m = r.state().message.expect("the box");
        assert_eq!(m.name, "message_box_confirm_load_save");
        // "Нет" closes the box.
        r.tap(centre(m.buttons[1].rect));
        assert!(r.state().message.is_none() && r.commands().is_empty());
        // "Да": title-menu.md 4.5's two commands.
        r.key(Key::Enter);
        r.tap(centre(m.buttons[0].rect));
        assert!(r.state().message.is_none());
        assert_eq!(r.commands(), ["main_menu off", "load_last_save"]);
    }

    #[test]
    fn the_title_last_save_item_loads_it_at_once() {
        let mut r = Run::new(false);
        r.console.set_last_save("mine");
        let opening = Opening {
            in_game: false,
            last_save: true,
        };
        r.menu = TitleMenu::open(&r.data, 0, &Input::new(), &mut r.audio, opening);
        assert_eq!(r.state().menu.items[2].name, "btn_lastsave");
        r.item(2);
        assert!(r.state().message.is_none());
        assert_eq!(r.commands(), ["main_menu off", "load_last_save"]);
    }

    /// Section 5.3: a valid save loads at once on the title screen, after
    /// a confirmation in a running game; a save that isn't valid only
    /// says so.
    #[test]
    fn the_load_screen_loads_the_selected_save() {
        let valid = vec![0xff, 0xff, 0xff, 0xff, 3, 0, 0, 0];
        let rows = [
            ("mine.sav", 2.0, valid.clone()),
            ("broken.sav", 1.0, vec![0; 8]),
        ];
        let row = |i: f32| [600.0, 399.0 + 18.0 * i + 9.0];
        let mut r = Run::new(false);
        r.set_saves(&rows);
        r.item(1);
        let load = centre(r.state().load_screen.unwrap().screen.buttons[0].rect);
        r.tap(row(1.0));
        r.tap(load);
        let m = r.state().load_screen.unwrap().screen.message.unwrap();
        assert_eq!(m.name, "message_box_invalid_saved_game");
        r.tap(centre(m.buttons[0].rect));
        assert!(r.commands().is_empty());
        r.tap(row(0.0));
        r.tap(load);
        assert_eq!(
            r.commands(),
            [
                "disconnect",
                "start server(mine/single/alife/load) client(localhost)"
            ]
        );
        // A double click loads too, the mouse's path.
        let mut r = Run::new(false);
        r.set_saves(&rows);
        r.item(1);
        r.input.handle(Event::PointerMoved { at: row(0.0) });
        r.frame();
        for _ in 0..2 {
            for pressed in [true, false] {
                r.input.handle(Event::PointerButton {
                    at: None,
                    button: MouseButton::Left,
                    pressed,
                    time: r.now as f64,
                });
            }
            r.frame();
        }
        assert_eq!(r.commands()[0], "disconnect");

        let mut r = Run::new(true);
        r.set_saves(&rows);
        r.item(2);
        r.tap(row(0.0));
        r.tap(load);
        let m = r.state().load_screen.unwrap().screen.message.unwrap();
        assert_eq!(m.name, "message_box_confirm_load_save");
        r.tap(centre(m.buttons[1].rect));
        assert!(r.commands().is_empty());
        r.tap(load);
        r.tap(centre(m.buttons[0].rect));
        assert_eq!(r.commands(), ["load mine"]);
    }

    /// title-menu.md 6: the menu pauses the game, so its music is not
    /// restarted under a sub-screen or back on the menu.
    #[test]
    fn title_music_does_not_restart_under_a_sub_screen() {
        let mut r = Run::new(false);
        r.item(1);
        assert!(r.state().load_screen.is_some());
        let voices = r.state().menu.music.voices.unwrap();
        r.audio.end(voices[0]);
        r.frame();
        assert_eq!(r.state().menu.music.starts, 1, "not under the load screen");
        r.key(Key::Escape);
        r.frame();
        assert_eq!(r.state().menu.music.starts, 1, "nor back on the menu");
    }

    #[test]
    fn options_open_from_the_in_game_menu() {
        // The fixture has no options layout: fatal, saying why.
        let mut r = Run::new(true);
        let out = r.item(4);
        assert!(r.state().options.is_none());
        assert!(out.fatal.unwrap().contains("ui_mm_opt.xml"));
    }

    #[test]
    fn xr_on_screen_keyboard_opens_on_pointer_click_and_types_with_pointer() {
        let mut r = Run::new(true);
        r.screens.set_on_screen_keyboard(true);
        r.item(3);
        // DOM text entry is suppressed while XR `on_screen_keyboard` holds.
        assert!(r.screens.text_field().is_none());

        let click = |r: &mut Run, at: [f32; 2]| {
            r.input.handle(Event::PointerMoved { at });
            for pressed in [true, false] {
                r.input.handle(Event::PointerButton {
                    at: Some(at),
                    button: MouseButton::Left,
                    pressed,
                    time: r.now as f64,
                });
            }
            r.frame();
        };

        // Clicking the save-name field with a pointer (as a WebXR controller ray
        // trigger does) focuses the field and opens the on-screen keyboard.
        let field = r.state().save_screen.unwrap().field;
        click(&mut r, centre(field));
        let s = r.state().save_screen.unwrap();
        assert!(s.focused && s.keyboard.is_some());

        let mut kb = crate::on_screen_keyboard::OnScreenKeyboard::default();
        let shift = kb.key_centre("Shift").unwrap();
        click(&mut r, shift);
        kb.click(shift);
        assert!(r.state().save_screen.unwrap().keyboard.unwrap().shift);

        let v = kb.key_centre("V").unwrap();
        click(&mut r, v);
        click(&mut r, shift);
        kb.click(shift);
        let rk = kb.key_centre("r").unwrap();
        click(&mut r, rk);
        assert_eq!(r.state().save_screen.unwrap().name, "Vr");

        let done = kb.key_centre("Done").unwrap();
        click(&mut r, done);
        let s = r.state().save_screen.unwrap();
        assert!(!s.focused && s.keyboard.is_none());
        assert_eq!(s.name, "Vr");
    }
}
