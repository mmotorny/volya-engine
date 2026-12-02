// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The save and load screens and the quit box reached through the menu
//! during a game (once `tests/save_load.rs`'s drawing;
//! docs/behavior/save-load-screens.md, title-menu.md 4.5), each drawn
//! without errors: the save screen, the save screen with the on-screen
//! keyboard (#94), the load screen, the load screen showing a save's
//! picture (save-picture.md 6) and the quit box over the menu. Frames
//! `save`, `keyboard`, `load`, `load picture` and `quit`.

use std::collections::HashMap;
use std::io;
use std::rc::Rc;

use super::{Context, Outcome, Problem, Run, capture, ensure};
use crate::audio::Silent;
use crate::core::console::Console;
use crate::core::input::{Event, GamepadButton, Input, Key, MouseButton};
use crate::data::{Assets, GameData};
use crate::draw::Ctx;
use crate::menu_screens::{Frame, MenuScreens, MenuState};
use crate::present::Presenter;
use crate::saved_games::{LocalTime, SaveFiles, SavedFile, SavedGames};
use crate::scene::{Scene, TextureId};
use crate::title_menu::{Opening, TitleMenu};
use volya_engine_formats::dds::build::{PixelFormat, file};
use volya_engine_formats::ui::Resolution;

pub const CHECKS: &[(&str, Run)] = &[
    ("save screen draws", |c| Box::pin(draws(c, Stage::Save))),
    ("on-screen keyboard draws", |c| {
        Box::pin(draws(c, Stage::Keyboard))
    }),
    ("load screen draws", |c| Box::pin(draws(c, Stage::Load))),
    ("load screen shows a save's picture", |c| {
        Box::pin(shows_picture(c))
    }),
    ("quit box draws", |c| Box::pin(draws(c, Stage::Quit))),
];

const XGA: Resolution = Resolution::new(1024, 768);

/// The states drawn, in the order the walk reaches them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Save,
    Keyboard,
    Load,
    Quit,
}

/// The menu during a game with its screens, frame by frame.
struct Walk<'a> {
    cx: &'a Context<'a>,
    data: &'a GameData,
    console: Console,
    screens: MenuScreens,
    input: Input,
    menu: TitleMenu,
    now: u64,
}

impl Walk<'_> {
    fn frame(&mut self, keys: &[Key]) -> MenuState {
        for &key in keys {
            for pressed in [true, false] {
                self.input.handle(Event::Key { key, pressed });
            }
        }
        self.now += 16;
        // The gamepad drives the cursor, as the app has it (#835).
        let targets = self.screens.cursor_targets(&self.menu, self.data);
        self.input.pad_cursor_frame(self.now as f64, &targets, true);
        self.screens.update(
            &mut self.menu,
            Frame {
                tree: self.cx.tree,
                data: self.data,
                console: &mut self.console,
                native: XGA,
                video: XGA,
                now: self.now,
                input: &self.input,
                audio: &mut Silent,
                field_font: None,
            },
        );
        self.input.end_frame();
        self.input.set_pad_cursor(!self.screens.typing());
        self.screens.state(&self.menu, self.data, self.now)
    }

    fn pad(&mut self, button: GamepadButton) {
        for pressed in [true, false] {
            self.input.handle(Event::GamepadButton { button, pressed });
        }
    }

    /// The screens' scene drawn without errors, kept as frame `name`.
    async fn draw(&self, name: &str) -> Outcome {
        self.pixels(name).await.map(|_| String::new())
    }

    /// As [`Walk::draw`], returning the scene and the frame's RGBA pixels.
    async fn pixels(&self, name: &str) -> Result<(Scene, Vec<u8>), Problem> {
        let mut assets = Assets::default();
        let mut ctx = Ctx {
            tree: self.cx.tree,
            data: self.data,
            assets: &mut assets,
            resolution: XGA,
            surface: crate::draw::Surface::screen(XGA),
            clock_ms: 1000,
        };
        let scene = self
            .screens
            .scene(&self.menu, &mut ctx)
            .map_err(|e| format!("scene: {e}"))?;
        let mut r = self.cx.renderer();
        let mut presenter = Presenter::new();
        let list = presenter.draw_list(&mut r, self.cx.tree, &scene, 1000);
        let errors = presenter.take_errors();
        ensure!(errors.is_empty(), "{errors:?}");
        let pixels = capture(&mut r, &list, XGA.width, XGA.height).await?;
        self.cx.dump(name, XGA.width, XGA.height, &pixels);
        Ok((scene, pixels))
    }

    /// Clicks UI point `at`, the cursor moved there first.
    fn click(&mut self, at: [f32; 2]) -> MenuState {
        self.input.handle(Event::PointerMoved { at });
        self.frame(&[]);
        for pressed in [true, false] {
            self.input.handle(Event::PointerButton {
                at: Some(at),
                button: MouseButton::Left,
                pressed,
                time: self.now as f64 * 1000.0,
            });
        }
        self.frame(&[])
    }
}

/// Files of a saved-games folder held in memory.
struct MemFiles(HashMap<String, Vec<u8>>);

impl SaveFiles for MemFiles {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        self.0
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, path.to_owned()))
    }
}

/// The test picture's colour, RGB.
const PICTURE: [u8; 3] = [40, 200, 90];

/// The menu during a game.
fn walk<'a>(cx: &'a Context<'a>, data: &'a GameData) -> Walk<'a> {
    let input = Input::new();
    let opening = Opening {
        in_game: true,
        last_save: false,
    };
    let menu = TitleMenu::open(data, 0, &input, &mut Silent, opening);
    Walk {
        cx,
        data,
        console: data.console(),
        screens: MenuScreens::default(),
        input,
        menu,
        now: 0,
    }
}

/// Save-picture.md 6, save-load-screens.md 5.2: a row whose `<N>.dds`
/// exists in the saved-games folder shows that picture, 128 × 128 at pixel
/// size filling the element (520, 239); a row without one shows
/// `ui\ui_noise`. The saves are not valid ones (their information area
/// shows the defaults); the picture is a test one, one colour.
async fn shows_picture(cx: &Context<'_>) -> Outcome {
    let data = GameData::read(cx.tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut walk = walk(cx, &data);
    let [r, g, b] = PICTURE;
    let texels: Vec<u8> = [b, g, r, 255].repeat(128 * 128);
    let picture = file(128, 128, 0, false, PixelFormat::BGRA8, &texels);
    let saved = |path: &str, ms: f64| SavedFile {
        path: path.into(),
        modified_ms: ms,
        modified: LocalTime::default(),
        head: Vec::new(),
    };
    let files = HashMap::from([
        ("Pic.sav".to_owned(), b"not a save".to_vec()),
        ("Pic.dds".to_owned(), picture),
        ("plain.sav".to_owned(), b"not a save".to_vec()),
    ]);
    walk.screens.set_saves(SavedGames::new(
        vec![
            saved("Pic.sav", 2.0),
            saved("Pic.dds", 2.0),
            saved("plain.sav", 1.0),
        ],
        Some(Rc::new(MemFiles(files))),
    ));
    walk.frame(&[Key::Down, Key::Down]);
    let s = walk.frame(&[Key::Enter]);
    let load = s.load_screen.ok_or("the load screen")?;
    let [x, y, w, _] = load.screen.list.rect;
    let row = |i: f32| [x + w / 2.0, y + 18.0 * i + 9.0];
    let s = walk.click(row(0.0));
    let load = s.load_screen.ok_or("the load screen")?;
    ensure!(load.screen.message.is_none(), "{:?}", load.screen.message);
    ensure!(
        load.file_caption == "pic" && load.picture.as_deref() == Some("pic"),
        "{} {:?}",
        load.file_caption,
        load.picture
    );
    let (scene, pixels) = walk.pixels("load picture").await?;
    let sprite = scene.first("picture").ok_or("the picture")?;
    ensure!(
        matches!(sprite.texture, TextureId::SavePicture { .. }),
        "{:?}",
        sprite.texture
    );
    let at = |x: usize, y: usize| -> [u8; 3] {
        let p = &pixels[(y * 1024 + x) * 4..][..3];
        [p[0], p[1], p[2]]
    };
    // 128 × 128 pixels from the element's top-left (pixel centres at whole
    // numbers). `file_info`'s frame is drawn over it, its window
    // transparent (table 5.1): the picture shows there, around the centre,
    // and nowhere outside the element.
    let [x0, y0] = sprite.corners[0].map(|c| (c + 0.5) as usize);
    ensure!(
        sprite.corners[2] == [x0 as f32 + 127.5, y0 as f32 + 127.5],
        "corners {:?}",
        sprite.corners
    );
    let c = at(x0 + 64, y0 + 64);
    ensure!(c == PICTURE, "the element's centre: {c:?}");
    let inside = |x: usize, y: usize| (x0..x0 + 128).contains(&x) && (y0..y0 + 128).contains(&y);
    let (mut shown, mut outside) = (0, 0);
    for y in y0 - 32..y0 + 160 {
        for x in x0 - 32..x0 + 160 {
            if at(x, y) == PICTURE {
                if inside(x, y) {
                    shown += 1;
                } else {
                    outside += 1;
                }
            }
        }
    }
    ensure!(
        shown >= 64 * 64 && outside == 0,
        "{shown} pixels of the picture shown, {outside} outside"
    );
    // The row without a picture shows the noise again.
    let s = walk.click(row(1.0));
    let load = s.load_screen.ok_or("the load screen")?;
    ensure!(
        load.file_caption == "plain" && load.picture.is_none(),
        "{} {:?}",
        load.file_caption,
        load.picture
    );
    let (scene, pixels) = walk.pixels("load noise").await?;
    let sprite = scene.first("picture").ok_or("the picture")?;
    ensure!(
        matches!(sprite.texture, TextureId::Image { .. }),
        "{:?}",
        sprite.texture
    );
    let c = &pixels[((y0 + 64) * 1024 + x0 + 64) * 4..][..3];
    ensure!(c != PICTURE, "noise at the centre: {c:?}");
    Ok(format!("{shown} pixels of the picture shown"))
}

/// The screens through the menu during a game: Save (item 3), its
/// keyboard, then Load (item 2), then the quit box; `stage` drawn.
async fn draws(cx: &Context<'_>, stage: Stage) -> Outcome {
    let data = GameData::read(cx.tree, None, XGA).map_err(|e| format!("game data: {e}"))?;
    let mut walk = walk(cx, &data);
    walk.frame(&[Key::Down, Key::Down, Key::Down]);
    let s = walk.frame(&[Key::Enter]);
    let save = s.save_screen.ok_or("the save screen")?;
    if stage == Stage::Save {
        return walk.draw("save").await;
    }
    // A gamepad's south on the name field opens the keyboard; a click on
    // Cancel while it shows doesn't reach the screen.
    let [x, y, w, h] = save.field;
    walk.input.handle(Event::PointerMoved {
        at: [x + w / 2.0, y + h / 2.0],
    });
    walk.pad(GamepadButton::South);
    let s = walk.frame(&[]);
    ensure!(
        s.save_screen
            .is_some_and(|s| s.focused && s.keyboard.is_some()),
        "the keyboard opens"
    );
    walk.pad(GamepadButton::South);
    walk.frame(&[]);
    let cancel = [792.0 + 140.0, 595.0 + 24.0];
    walk.input.handle(Event::PointerMoved { at: cancel });
    for pressed in [true, false] {
        walk.input.handle(Event::PointerButton {
            at: Some(cancel),
            button: MouseButton::Left,
            pressed,
            time: 0.0,
        });
    }
    let s = walk.frame(&[]);
    ensure!(
        s.save_screen.is_some_and(|s| s.keyboard.is_some()),
        "the click is swallowed"
    );
    if stage == Stage::Keyboard {
        return walk.draw("keyboard").await;
    }
    walk.pad(GamepadButton::East);
    walk.frame(&[]);
    walk.frame(&[Key::Escape]);
    let s = walk.frame(&[Key::Up, Key::Enter]);
    ensure!(s.load_screen.is_some(), "the load screen");
    if stage == Stage::Load {
        return walk.draw("load").await;
    }
    walk.frame(&[Key::Escape]);
    for _ in 0..4 {
        walk.frame(&[Key::Down]);
    }
    let s = walk.frame(&[Key::Enter]);
    let message = s.message.ok_or("the quit box")?;
    ensure!(message.name == "message_box_quit_game", "{}", message.name);
    walk.draw("quit").await
}
