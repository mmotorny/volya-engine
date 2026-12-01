// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The options screen built from the Russian edition (BYOA), checked
//! against docs/behavior/options-screens.md: its layout, strings and
//! textures resolve, the controls sit where the spec puts them, the
//! shipped user configuration file round-trips through the console, and a
//! few controls work on the real data. Its drawing is the render-screens
//! suite's (`selftest::options`). Skips when `VOLYA_GOG_INSTALLER` is
//! unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::fs::File;
use std::io::BufReader;

use volya_engine::core::console::{Console, action_index};
use volya_engine::core::input::{
    CursorButton, Event, GamepadAxis, GamepadButton, Input, Key, MouseButton,
};
use volya_engine::core::ui;
use volya_engine::core::vfs::StdVfs;
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::data::{Assets, DEFAULT_USER_LTX, GameData};
use volya_engine::draw::Ctx;
use volya_engine::options::{OptionsData, OptionsScreen, OptionsState, Page};
use volya_engine_formats::ui::Resolution;
use volya_engine_installer::{Installer, extract};

const XGA: Resolution = Resolution::new(1024, 768);

/// The installer's `__support/userdocs/user.ltx`.
fn shipped_user_ltx() -> Vec<u8> {
    let exe = std::fs::read_dir(std::env::var_os("VOLYA_GOG_INSTALLER").unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.contains("(russian)") && n.ends_with(".exe")
        })
        .unwrap();
    let bin = exe.with_file_name(format!(
        "{}-1.bin",
        exe.file_stem().unwrap().to_string_lossy()
    ));
    let installer = Installer::parse(BufReader::new(File::open(&exe).unwrap())).unwrap();
    let file = installer
        .game_files("ru-RU")
        .find(|f| f.path == DEFAULT_USER_LTX)
        .unwrap();
    let mut data = Vec::new();
    extract(
        file,
        &mut BufReader::new(File::open(&bin).unwrap()),
        &mut data,
    )
    .unwrap();
    data
}

struct Run<'a> {
    data: &'a GameData,
    screen: OptionsScreen,
    console: Console,
    input: Input,
    now: u64,
}

impl Run<'_> {
    fn frame(&mut self) {
        self.now += 16;
        // The gamepad drives the cursor, as the app has it (#835).
        let targets: Vec<[f32; 4]> = (self.screen.cursor_targets().iter())
            .map(|r| [r.x, r.y, r.width, r.height])
            .collect();
        self.input.set_pad_cursor(true);
        (self.input).pad_cursor_frame(self.now as f64, &targets, true);
        self.screen
            .update(self.data, &mut self.console, XGA, self.now, &self.input);
        self.input.end_frame();
    }

    fn click(&mut self, [x, y]: [f32; 2]) {
        self.input.handle(Event::PointerMoved { at: [x, y] });
        for pressed in [true, false] {
            self.input.handle(Event::PointerButton {
                at: None,
                button: MouseButton::Left,
                pressed,
                time: self.now as f64 * 10.0,
            });
            self.frame();
        }
    }

    fn state(&self) -> OptionsState {
        self.screen.state(self.data)
    }

    fn control(&self, name: &str) -> volya_engine::options::ControlState {
        self.state()
            .controls
            .into_iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    fn button(&self, name: &str) -> [f32; 2] {
        let b = self
            .state()
            .buttons
            .into_iter()
            .find(|b| b.name == name)
            .unwrap();
        [b.rect[0] + b.rect[2] / 2.0, b.rect[1] + b.rect[3] / 2.0]
    }
}

fn centre(r: [f32; 4]) -> [f32; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

/// Steers the cursor to `to` with the gamepad's left stick at half tilt
/// (#835), then lets it go.
fn stick_to(run: &mut Run, to: [f32; 2]) {
    steer(run, to, |input, [x, y]| {
        for (axis, value) in [(GamepadAxis::LeftX, x), (GamepadAxis::LeftY, y)] {
            input.handle(Event::GamepadAxis { axis, value });
        }
    });
}

/// Slides the cursor to `to` by trackpad emulation's relative motion
/// (#1359), at most 40 UI units a frame.
fn slide(run: &mut Run, to: [f32; 2]) {
    for _ in 0..600 {
        let [x, y] = run.state().cursor;
        let (dx, dy) = (to[0] - x, to[1] - y);
        let d = dx.hypot(dy);
        if d < 0.5 {
            break;
        }
        let k = (40.0 / d).min(1.0);
        run.input.handle(Event::CursorMotion {
            delta: [dx * k, dy * k],
        });
        run.frame();
    }
}

/// Steers the cursor to `to` with a stick `push`ed by its value, half way
/// out, then lets it go.
fn steer(run: &mut Run, to: [f32; 2], push: impl Fn(&mut Input, [f32; 2])) {
    for _ in 0..600 {
        let [x, y] = run.state().cursor;
        let (dx, dy) = (to[0] - x, to[1] - y);
        let d = dx.hypot(dy);
        if d < 3.0 {
            break;
        }
        push(&mut run.input, [dx / d * 0.5, dy / d * 0.5]);
        run.frame();
    }
    push(&mut run.input, [0.0, 0.0]);
    run.frame();
}

#[test]
fn options_screen_from_game_data() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let cache = archives[0].file.parent().unwrap();
    let root = StdVfs::new(cache);
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let mut data = GameData::read(&tree, None, XGA).unwrap();
    let shipped = shipped_user_ltx();

    // Section 12.4: the shipped file, read at startup and saved again, is
    // written as shipped: the same lines in the same order.
    data.set_user_config(shipped.clone());
    let console = data.console();
    let saved = console.save();
    let text = String::from_utf8_lossy(&saved);
    if let Some(out) = std::env::var_os("VOLYA_DUMP_USER") {
        std::fs::write(&out, &saved).unwrap();
        std::fs::write(
            std::path::Path::new(&out).with_extension("shipped"),
            &shipped,
        )
        .unwrap();
    }
    assert_eq!(text.lines().count(), 239, "lines");
    assert_eq!(
        String::from_utf8_lossy(&saved),
        String::from_utf8_lossy(&shipped),
        "saved like the shipped file"
    );
    assert_eq!(console.video_mode(), (1024, 768));
    assert_eq!(console.status("_preset").unwrap(), "Extreme");
    // The bindings are the defaults (section 11.6: 58 `bind` lines).
    assert_eq!(text.lines().filter(|l| l.starts_with("bind ")).count(), 58);

    // The layout, strings and textures resolve.
    let opt = OptionsData::load(&tree, &data, XGA).unwrap();
    let screen = OptionsScreen::new(&data, &opt).unwrap();
    let (textures, strings) = screen.references();
    for id in &textures {
        let file = match data.descriptions.get(id) {
            Some(d) => d.file.clone(),
            // A texture path (the backgrounds and videos).
            None => id.clone(),
        };
        ui::texture_source(&tree, &data.aliases, &file)
            .unwrap_or_else(|e| panic!("texture {id}: {e}"));
    }
    let missing: Vec<&String> = strings
        .iter()
        .filter(|k| !data.strings.contains(k))
        .collect();
    // Sections 6.1 and 16: the entries without a string are the list
    // values with texts of their own; every caption key resolves.
    assert!(
        missing.iter().all(|k| k.starts_with("gd_")
            || k.starts_with("renderer_")
            || ["Minimum", "Low", "Default", "High", "Extreme"].contains(&k.as_str())),
        "missing strings {missing:?}"
    );
    eprintln!(
        "{} textures, {} strings; without a string: {missing:?}",
        textures.len(),
        strings.len()
    );

    let mut run = Run {
        data: &data,
        screen,
        console,
        input: Input::new(),
        now: 1000,
    };
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    let s = run.state();
    assert_eq!(s.page, Page::Video);
    assert_eq!(s.controls.len(), 31, "option controls (section 16)");
    assert_eq!(s.cells.len(), 118, "key cells");
    // Section 16's absolute rectangles.
    assert_eq!(
        run.control("list_renderer").rect,
        [664.0, 262.0, 261.0, 23.0]
    );
    assert_eq!(run.control("track_gamma").rect, [664.0, 352.0, 261.0, 21.0]);
    let b = |name: &str| {
        run.state()
            .buttons
            .into_iter()
            .find(|b| b.name == name)
            .unwrap()
            .rect
    };
    assert_eq!(b("btn_accept"), [634.0, 597.0, 157.0, 48.0]);
    assert_eq!(b("btn_cancel"), [790.0, 597.0, 157.0, 48.0]);
    assert_eq!(b("tab 3")[..2], [818.0, 216.0]);
    assert_eq!(b("btn_advanced"), [812.0, 567.0, 111.0, 29.0]);
    let forward = s
        .cells
        .iter()
        .find(|c| c.action == "left" && c.slot == 0)
        .unwrap();
    assert_eq!(forward.rect[..2], [709.0, 413.0]);
    assert_eq!(forward.key, Some("kLEFT"));
    let last = s.cells.last().unwrap();
    assert_eq!(last.action, "speech_menu_1");
    assert_eq!(last.rect[1], 1771.0);
    assert_eq!(run.control("list_presets").value, "максимальные");
    assert_eq!(run.control("list_renderer").value, "Статичное освещение");
    assert_eq!(run.control("list_resolution").entries[1], "1024x768");
    assert!(
        !run.control("check_r2_sun").enabled,
        "only with the full renderer"
    );
    // Opening refreshed texture_lod's bar: a video restart is marked
    // (section 5.4).
    assert!(s.video_restart);

    // The screen's scenes.
    let mut assets = Assets::default();
    let scene = |run: &Run, assets: &mut Assets| {
        let mut ctx = Ctx {
            tree: &tree,
            data: run.data,
            assets,
            resolution: XGA,
            surface: volya_engine::draw::Surface::screen(XGA),
            clock_ms: run.now,
        };
        run.screen.scene(&mut ctx).unwrap()
    };
    let sc = scene(&run, &mut assets);
    assert!(sc.first("dialog").is_some() && sc.first("cursor").is_some());

    // The preset list: choosing "низкие" runs rspec_low.ltx at once
    // (section 8) and the advanced bars show it.
    run.click(centre(run.control("list_presets").rect));
    assert_eq!(run.state().open_list.as_deref(), Some("list_presets"));
    let r = run.control("list_presets").rect;
    run.click([r[0] + 20.0, r[1] + 23.0 + 18.0 + 9.0]);
    assert_eq!(run.console.status("_preset").unwrap(), "Low");
    assert_eq!(run.console.status("r__tf_aniso").unwrap(), "2");
    assert_eq!(run.control("list_presets").value, "низкие");
    run.click(run.button("btn_advanced"));
    assert_eq!(run.state().page, Page::Advanced);
    assert_eq!(run.control("track_aniso").value, "2");
    // Section 6.2 and 16: rows at y = 252 + 30 j, controls at x 664.
    assert_eq!(
        run.control("track_vis_dist").rect,
        [664.0, 252.0, 245.0, 21.0]
    );
    assert_eq!(run.control("check_r2_sun").rect[..2], [664.0, 432.0]);
    assert_eq!(run.control("check_60hz").rect[..2], [664.0, 612.0]);
    // Scrolled to the bottom (78 units, section 4.8), row 12 shows at 534.
    for _ in 0..3 {
        run.input.handle(Event::PointerMoved { at: [700.0, 400.0] });
        run.input.handle(Event::Wheel { steps: 1 });
        run.frame();
    }
    assert_eq!(run.state().scroll[0], 78);
    assert_eq!(run.control("check_60hz").rect[1], 534.0);
    scene(&run, &mut assets);
    // Escape returns to the basic page; Cancel undoes the preset.
    run.input.handle(Event::Key {
        key: Key::Escape,
        pressed: true,
    });
    run.frame();
    assert_eq!(run.state().page, Page::Video);
    run.click(run.button("btn_cancel"));
    assert_eq!(run.console.status("_preset").unwrap(), "Extreme");
    assert_eq!(run.console.status("r__tf_aniso").unwrap(), "16");
    let closed = run.screen.take_closed().unwrap();
    assert!(closed.video_restart);

    // The controls tab: a key captured into kb_forward, applied.
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    run.click(run.button("tab 3"));
    scene(&run, &mut assets);
    let cell = run
        .state()
        .cells
        .into_iter()
        .find(|c| c.action == "forward" && c.slot == 0)
        .unwrap();
    run.click(centre(cell.rect));
    assert_eq!(run.state().waiting.as_deref(), Some("forward:0"));
    run.input.handle(Event::Key {
        key: Key::T,
        pressed: true,
    });
    run.frame();
    run.click(run.button("btn_accept"));
    let forward = action_index("forward").unwrap();
    assert_eq!(run.console.keys(forward), [Some("kT"), None]);
    assert!(
        String::from_utf8(run.console.save())
            .unwrap()
            .contains("bind forward kT\r\n")
    );
    // Section 8.8's cost of the controls tab's frames is the
    // render-screens suite's.
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    run.click(run.button("tab 3"));
    run.input.handle(Event::Key {
        key: Key::Escape,
        pressed: true,
    });
    run.frame();
    run.screen.take_closed();

    // A drag in an open list scrolls it (our design); a press and release
    // without moving chooses.
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    run.click(run.button("tab 0"));
    let small = Resolution::new(2868, 1320);
    run.screen
        .open(run.data, &mut run.console, small, run.now, [512.0, 384.0]);
    let r = run.control("list_resolution").rect;
    run.click(centre(r));
    assert_eq!(run.state().open_list.as_deref(), Some("list_resolution"));
    let rows = [r[0] + 40.0, r[1] + 23.0 + 60.0];
    run.input.handle(Event::PointerMoved { at: rows });
    run.input.handle(Event::PointerButton {
        at: None,
        button: MouseButton::Left,
        pressed: true,
        time: 0.0,
    });
    run.frame();
    run.input.handle(Event::PointerMoved {
        at: [rows[0], rows[1] - 40.0],
    });
    run.frame();
    run.input.handle(Event::PointerButton {
        at: None,
        button: MouseButton::Left,
        pressed: false,
        time: 0.0,
    });
    run.frame();
    let s = run.state();
    assert_eq!(
        s.open_list.as_deref(),
        Some("list_resolution"),
        "still open"
    );
    assert_eq!(run.console.video_mode(), (1024, 768), "nothing chosen");
    run.input.handle(Event::Key {
        key: Key::Escape,
        pressed: true,
    });
    run.frame();
    run.screen.take_closed();

    // Cancel undoes a list whose backed-up entry does not exist: one
    // resolution offered (a 700 × 500 screen), vid_mode 1024x768 not in it.
    let tiny = Resolution::new(700, 500);
    run.screen
        .open(run.data, &mut run.console, tiny, run.now, [512.0, 384.0]);
    assert_eq!(run.control("list_resolution").entries, ["700x500"]);
    let r = run.control("list_resolution").rect;
    run.screen
        .update(run.data, &mut run.console, tiny, run.now, &run.input);
    for at in [centre(r), [r[0] + 20.0, r[1] + 23.0 + 9.0]] {
        run.input.handle(Event::PointerMoved { at });
        for pressed in [true, false] {
            run.input.handle(Event::PointerButton {
                at: None,
                button: MouseButton::Left,
                pressed,
                time: 0.0,
            });
            run.now += 16;
            run.screen
                .update(run.data, &mut run.console, tiny, run.now, &run.input);
            run.input.end_frame();
        }
    }
    assert_eq!(run.console.video_mode(), (700, 500), "chosen at once");
    let cancel = run.button("btn_cancel");
    run.input.handle(Event::PointerMoved { at: cancel });
    for pressed in [true, false] {
        run.input.handle(Event::PointerButton {
            at: None,
            button: MouseButton::Left,
            pressed,
            time: 0.0,
        });
        run.now += 16;
        run.screen
            .update(run.data, &mut run.console, tiny, run.now, &run.input);
        run.input.end_frame();
    }
    assert_eq!(run.console.video_mode(), (1024, 768), "Cancel undid it");
    assert!(run.screen.take_closed().unwrap().video_restart);

    // Touch and gamepad (our design): trackpad emulation's slides move the
    // cursor and its taps click at it (#1359); the gamepad's left
    // stick moves it (#835), south clicks, east is Escape.
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    let tap = |run: &mut Run, at: [f32; 2]| {
        slide(run, at);
        // Past the double-click time of an earlier click.
        for _ in 0..20 {
            run.frame();
        }
        for pressed in [true, false] {
            run.input.handle(Event::CursorButton {
                button: CursorButton::Click,
                pressed,
            });
            run.frame();
        }
    };
    let tab1 = run.button("tab 1");
    tap(&mut run, tab1);
    assert_eq!(run.state().page, Page::Sound);
    assert_eq!(run.control("check_eax").value, "on");
    let eax = centre(run.control("check_eax").rect);
    tap(&mut run, eax);
    assert_eq!(run.control("check_eax").value, "off");
    let pad = |run: &mut Run, button: GamepadButton| {
        for pressed in [true, false] {
            run.input.handle(Event::GamepadButton { button, pressed });
            run.frame();
        }
    };
    tap(&mut run, tab1);
    // The left stick moves the cursor (#835), slower over the controls.
    let eax = run.control("check_eax").rect;
    let to = [eax[0] + 10.0, eax[1] + eax[3] / 2.0];
    stick_to(&mut run, to);
    let c = run.state().cursor;
    assert!(
        c[0] >= eax[0] && c[0] < eax[0] + eax[2] && c[1] >= eax[1] && c[1] < eax[1] + eax[3],
        "the stick reached the check box: {c:?}"
    );
    pad(&mut run, GamepadButton::South);
    assert_eq!(run.control("check_eax").value, "on");
    // East while a key cell waits ends the waiting, binding nothing (our
    // design).
    let tab3 = run.button("tab 3");
    tap(&mut run, tab3);
    let cell = run
        .state()
        .cells
        .into_iter()
        .find(|c| c.action == "forward" && c.slot == 1)
        .unwrap();
    tap(&mut run, centre(cell.rect));
    assert_eq!(run.state().waiting.as_deref(), Some("forward:1"));
    pad(&mut run, GamepadButton::East);
    let s = run.state();
    assert_eq!(s.waiting, None);
    let key = |s: &OptionsState| {
        s.cells
            .iter()
            .find(|c| c.action == "forward" && c.slot == 1)
            .unwrap()
            .key
    };
    assert_eq!(key(&s), None);
    assert_eq!(run.screen.take_closed(), None, "still open");
    pad(&mut run, GamepadButton::Menu);
    assert_eq!(
        run.screen.take_closed(),
        Some(Default::default()),
        "Menu is Escape"
    );

    // The renderer list's dynamic entries are disabled (#364, a deviation
    // decided by the user): no input chooses them, so the restart message
    // (section 10) never opens.
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    run.click(run.button("tab 0"));
    let r = run.control("list_renderer").rect;
    let entry = |k: f32| [r[0] + 20.0, r[1] + 23.0 + k * 18.0 + 9.0];
    run.click(centre(r));
    assert_eq!(run.state().open_list.as_deref(), Some("list_renderer"));
    let sc = scene(&run, &mut assets);
    let alpha = |k: usize| {
        sc.first(&format!("list_renderer entry {k}"))
            .unwrap()
            .color
            .a
    };
    assert_eq!(
        (alpha(1), alpha(2)),
        (128, 128),
        "section 4.6's disabled rows"
    );
    assert_eq!(alpha(0), 255);
    run.click(entry(2.0));
    tap(&mut run, entry(1.0));
    assert_eq!(run.state().open_list.as_deref(), Some("list_renderer"));
    // The gamepad's south on a disabled entry chooses nothing; on the
    // enabled one it does.
    stick_to(&mut run, entry(1.0));
    pad(&mut run, GamepadButton::South);
    assert_eq!(run.state().open_list.as_deref(), Some("list_renderer"));
    stick_to(&mut run, entry(0.0));
    pad(&mut run, GamepadButton::South);
    assert_eq!(run.state().open_list, None);
    assert_eq!(run.console.status("renderer").unwrap(), "renderer_r1");
    assert_eq!(run.control("list_renderer").value, "Статичное освещение");
    assert!(!run.state().message);
    assert!(!run.control("check_r2_sun").enabled);
    run.click(run.button("btn_cancel"));

    // A dynamic renderer stored by the original's user.ltx: kept as
    // written, shown as the static renderer it is drawn with.
    run.console.exec("renderer renderer_r2");
    run.screen
        .open(run.data, &mut run.console, XGA, run.now, [512.0, 384.0]);
    let c = run.control("list_renderer");
    assert_eq!(
        (c.value.as_str(), c.changed),
        ("Статичное освещение", false)
    );
    for name in [
        "check_r2_sun",
        "check_r2_sun_details",
        "track_light_distance",
        "track_particles_distance",
    ] {
        assert!(!run.control(name).enabled, "{name}");
    }
    run.click(run.button("btn_accept"));
    assert_eq!(run.console.status("renderer").unwrap(), "renderer_r2");
}

/// The app opens the screen from the title menu's options item.
#[test]
fn the_title_menu_opens_the_options_screen() {
    use volya_engine::app::{App, AppState};
    use volya_engine::audio::Silent;
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let cache = archives[0].file.parent().unwrap();
    let root = StdVfs::new(cache);
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let mut data = GameData::load(&tree, None, XGA).unwrap();
    data.set_user_config(shipped_user_ltx());
    let mut app = App::new(data).unwrap();
    let mut input = Input::new();
    let mut t = 0.0;
    let mut step = |app: &mut App, input: &mut Input, keys: &[Key]| {
        for &key in keys {
            input.handle(Event::Key { key, pressed: true });
            input.handle(Event::Key {
                key,
                pressed: false,
            });
        }
        t += 100.0;
        app.update(&tree, t, input, &mut Silent);
        input.end_frame();
    };
    step(&mut app, &mut input, &[]);
    for _ in 0..5 {
        step(&mut app, &mut input, &[Key::Escape]);
    }
    for _ in 0..3 {
        step(&mut app, &mut input, &[Key::Down]);
    }
    step(&mut app, &mut input, &[Key::Enter]);
    step(&mut app, &mut input, &[]);
    let AppState::Menu { menu, .. } = app.state() else {
        panic!("not in the menu: {:?}", app.state())
    };
    assert_eq!(menu.error, None);
    let options = menu.options.expect("the options screen");
    assert_eq!(options.page, Page::Video);
    // A key captured and applied: the next level's controls have it.
    let click = |app: &mut App, input: &mut Input, at: [f32; 2], t: f64| {
        input.handle(Event::PointerMoved { at });
        for pressed in [true, false] {
            input.handle(Event::PointerButton {
                at: None,
                button: MouseButton::Left,
                pressed,
                time: t,
            });
        }
        app.update(&tree, t, input, &mut Silent);
        input.end_frame();
    };
    // 800 × 600 from the resolution list (the screen is 1024 × 768 here).
    click(&mut app, &mut input, [794.0, 333.0], 1500.0);
    click(&mut app, &mut input, [684.0, 354.0], 1600.0);
    assert_eq!(app.video_mode(), XGA, "applied by the video restart only");
    click(&mut app, &mut input, [876.0, 229.0], 2000.0);
    click(&mut app, &mut input, [758.0, 534.0], 3000.0);
    input.handle(Event::Key {
        key: Key::T,
        pressed: true,
    });
    app.update(&tree, 3100.0, &mut input, &mut Silent);
    input.end_frame();
    click(&mut app, &mut input, [712.0, 621.0], 4000.0);
    let AppState::Menu { menu, .. } = app.state() else {
        panic!()
    };
    assert!(menu.options.is_none(), "Apply closed the screen");
    assert_eq!(
        app.video_mode(),
        Resolution::new(800, 600),
        "the video restart"
    );
    let forward = app
        .data()
        .controls
        .bindings
        .controls(volya_engine::controls::MoveAction::Forward)
        .collect::<Vec<_>>();
    assert_eq!(forward, [volya_engine::core::input::Control::Key(Key::T)]);
    assert!(
        String::from_utf8(app.take_save().unwrap())
            .unwrap()
            .contains("bind forward kT\r\n")
    );
}

#[test]
fn xr_video_mode_locks_flat_display_options_and_shows_eye_resolution() {
    use volya_engine::app::{App, AppState};
    use volya_engine::audio::Silent;

    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let cache = archives[0].file.parent().unwrap();
    let root = StdVfs::new(cache);
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let mut data = GameData::load(&tree, None, XGA).unwrap();
    data.set_user_config(shipped_user_ltx());

    let opt = OptionsData::load(&tree, &data, XGA).unwrap();
    let screen = OptionsScreen::new(&data, &opt).unwrap();
    let mut console = data.console();
    console.exec("vid_mode 1280x720");
    console.exec("r__supersample 3");
    console.exec("rs_fullscreen on");
    console.exec("rs_v_sync off");
    console.exec("rs_refresh_60hz on");

    let mut run = Run {
        data: &data,
        screen,
        console,
        input: Input::new(),
        now: 1000,
    };
    let wide = Resolution::new(1920, 1080);
    run.screen
        .open(run.data, &mut run.console, wide, run.now, [512.0, 384.0]);
    run.screen.set_full_screen_supported(true);
    assert_eq!(run.control("list_resolution").value, "1280x720");
    assert_eq!(run.control("track_ssample").value, "3");

    // Open `list_resolution` in flat mode, then enter VR: the open resolution
    // dropdown closes at once, all five flat-only controls disable, and
    // `list_resolution` / `track_ssample` show live VR values without mutating Console.
    run.click(centre(run.control("list_resolution").rect));
    assert_eq!(run.state().open_list.as_deref(), Some("list_resolution"));

    let quest3_eye = Resolution::new(2064, 2208);
    run.screen.set_xr_video_mode(Some(quest3_eye));
    assert_eq!(run.screen.xr_video_mode(), Some(quest3_eye));
    assert_eq!(run.state().open_list, None);

    const LOCKED: [&str; 5] = [
        "check_fullscreen",
        "list_resolution",
        "track_ssample",
        "check_vsync",
        "check_60hz",
    ];
    for name in LOCKED {
        let c = run.control(name);
        assert!(!c.enabled, "{name} should be disabled in VR");
        assert!(!c.changed, "{name} should not count as changed in VR");
    }
    assert_eq!(run.control("list_resolution").value, "2064x2208");
    assert_eq!(run.control("track_ssample").value, "1");
    assert_eq!(run.console.video_mode(), (1280, 720));
    assert_eq!(run.console.status("r__supersample").as_deref(), Some("3"));

    // All other Video / Advanced Video controls remain enabled as usual.
    for name in [
        "list_presets",
        "list_renderer",
        "track_brightness",
        "track_contrast",
        "track_gamma",
        "track_vis_dist",
        "track_geometry_lod",
        "track_detail_density",
        "track_texture_lod",
        "track_aniso",
        "check_npc_torch",
    ] {
        assert!(
            run.control(name).enabled,
            "{name} should stay enabled in VR"
        );
    }

    // Live eye-resolution change while Options is open updates `list_resolution`.
    let boosted_eye = Resolution::new(2580, 2760);
    run.screen.set_xr_video_mode(Some(boosted_eye));
    assert_eq!(run.control("list_resolution").value, "2580x2760");
    run.screen.set_xr_video_mode(Some(quest3_eye));
    assert_eq!(run.control("list_resolution").value, "2064x2208");

    // Clicks on `check_fullscreen` and `list_resolution` are ignored.
    run.click(centre(run.control("check_fullscreen").rect));
    assert_eq!(run.control("check_fullscreen").value, "on");
    run.click(centre(run.control("list_resolution").rect));
    assert_eq!(run.state().open_list, None);

    // Switch to Advanced Video: verify `track_ssample` thumb is drawn at minimum
    // (`r.x`, value 1.0) and ignores clicks/drags, and `check_vsync` / `check_60hz`
    // ignore clicks even when scrolled into view.
    run.click(run.button("btn_advanced"));
    assert_eq!(run.state().page, Page::Advanced);
    let mut assets = Assets::default();
    {
        let mut ctx = Ctx {
            tree: &tree,
            data: run.data,
            assets: &mut assets,
            resolution: XGA,
            surface: volya_engine::draw::Surface::screen(XGA),
            clock_ms: run.now,
        };
        let sc = run.screen.scene(&mut ctx).unwrap();
        let thumb = sc.first("track_ssample thumb").expect("ssample thumb");
        let bar_x = run.control("track_ssample").rect[0];
        assert!((thumb.corners[0][0] - (bar_x - 0.5)).abs() < 1.0);
    }
    let ss_rect = run.control("track_ssample").rect;
    let right_end = [ss_rect[0] + ss_rect[2] - 4.0, ss_rect[1] + 10.0];
    run.input.handle(Event::PointerMoved {
        at: [ss_rect[0] + 12.0, ss_rect[1] + 10.0],
    });
    run.input.handle(Event::PointerButton {
        at: None,
        button: MouseButton::Left,
        pressed: true,
        time: 0.0,
    });
    run.frame();
    run.input.handle(Event::PointerMoved { at: right_end });
    run.frame();
    run.input.handle(Event::PointerButton {
        at: None,
        button: MouseButton::Left,
        pressed: false,
        time: 0.0,
    });
    run.frame();
    assert_eq!(run.control("track_ssample").value, "1");
    assert_eq!(run.console.status("r__supersample").as_deref(), Some("3"));

    for _ in 0..3 {
        run.input.handle(Event::PointerMoved { at: [700.0, 400.0] });
        run.input.handle(Event::Wheel { steps: 1 });
        run.frame();
    }
    assert_eq!(run.state().scroll[0], 78);
    run.click(centre(run.control("check_vsync").rect));
    run.click(centre(run.control("check_60hz").rect));
    assert_eq!(run.control("check_vsync").value, "off");
    assert_eq!(run.control("check_60hz").value, "on");

    // Toggle an unrelated checkbox (`check_npc_torch`), then leave VR while
    // Options is open: flat controls re-enable (respecting `full_screen_supported`),
    // `list_resolution` and `track_ssample` restore Console's values, and the
    // unsaved edit on `check_npc_torch` is preserved.
    assert_eq!(run.control("check_npc_torch").value, "on");
    run.click(centre(run.control("check_npc_torch").rect));
    assert_eq!(run.control("check_npc_torch").value, "off");

    run.screen.set_full_screen_supported(false);
    run.screen.set_xr_video_mode(None);
    assert_eq!(run.screen.xr_video_mode(), None);
    assert!(!run.control("check_fullscreen").enabled);
    for name in [
        "list_resolution",
        "track_ssample",
        "check_vsync",
        "check_60hz",
    ] {
        assert!(
            run.control(name).enabled,
            "{name} should re-enable outside VR"
        );
    }
    run.screen.set_full_screen_supported(true);
    assert!(run.control("check_fullscreen").enabled);
    assert_eq!(run.control("list_resolution").value, "1280x720");
    assert_eq!(run.control("track_ssample").value, "3");
    assert_eq!(run.control("check_npc_torch").value, "off");

    // End-to-end through `App`: enter VR, open Options, switch preset from Low
    // to Extreme and click Apply — Extreme applies in Console while flat
    // `vid_mode` / `rs_fullscreen` / `rs_v_sync` / `rs_refresh_60hz` stay intact,
    // `App::scene` forces `presentation.supersample == 1`, and leaving VR resumes
    // Console's `r__supersample == 2`.
    let mut app_data = GameData::load(&tree, None, XGA).unwrap();
    app_data.set_user_config(shipped_user_ltx());
    let mut app = App::new(app_data).unwrap();
    app.resized(wide);
    app.set_video_mode(Resolution::new(1280, 720));
    app.exec("_preset Low");
    app.exec("rs_fullscreen off");
    app.exec("rs_v_sync on");
    app.exec("rs_refresh_60hz off");
    app.set_full_screen(false, true);
    app.set_xr_ui_resolution(Some(Resolution::new(1600, 1200)));
    app.set_xr_video_mode(Some(quest3_eye));

    let mut input = Input::new();
    let mut t = 0.0;
    let step_keys = |app: &mut App, input: &mut Input, t: &mut f64, keys: &[Key]| {
        for &key in keys {
            input.handle(Event::Key { key, pressed: true });
            input.handle(Event::Key {
                key,
                pressed: false,
            });
        }
        *t += 100.0;
        app.update(&tree, *t, input, &mut Silent);
        input.end_frame();
    };
    let app_click = |app: &mut App, input: &mut Input, t: &mut f64, at: [f32; 2]| {
        input.handle(Event::PointerMoved { at });
        for pressed in [true, false] {
            input.handle(Event::PointerButton {
                at: None,
                button: MouseButton::Left,
                pressed,
                time: *t,
            });
            *t += 16.0;
            app.update(&tree, *t, input, &mut Silent);
            input.end_frame();
        }
    };

    step_keys(&mut app, &mut input, &mut t, &[]);
    for _ in 0..5 {
        step_keys(&mut app, &mut input, &mut t, &[Key::Escape]);
    }
    // Open Options from the title menu.
    for _ in 0..3 {
        step_keys(&mut app, &mut input, &mut t, &[Key::Down]);
    }
    step_keys(&mut app, &mut input, &mut t, &[Key::Enter]);

    let options_state = |app: &App| -> OptionsState {
        let AppState::Menu { menu, .. } = app.state() else {
            panic!("expected menu");
        };
        *menu.options.expect("expected open options")
    };
    let find_ctrl = |s: &OptionsState, name: &str| {
        s.controls
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .clone()
    };
    let find_btn = |s: &OptionsState, name: &str| {
        let b = s.buttons.iter().find(|b| b.name == name).unwrap();
        centre(b.rect)
    };

    let s = options_state(&app);
    assert_eq!(find_ctrl(&s, "list_resolution").value, "2064x2208");
    assert_eq!(find_ctrl(&s, "track_ssample").value, "1");
    assert!(!find_ctrl(&s, "track_ssample").enabled);

    // Choose `_preset Extreme` (entry 4) and click Apply.
    let preset_rect = find_ctrl(&s, "list_presets").rect;
    app_click(&mut app, &mut input, &mut t, centre(preset_rect));
    app_click(
        &mut app,
        &mut input,
        &mut t,
        [
            preset_rect[0] + 20.0,
            preset_rect[1] + 23.0 + 4.0 * 18.0 + 9.0,
        ],
    );
    let s = options_state(&app);
    assert_eq!(find_ctrl(&s, "list_presets").value, "максимальные");
    assert_eq!(find_ctrl(&s, "list_resolution").value, "2064x2208");
    assert_eq!(find_ctrl(&s, "track_ssample").value, "1");
    assert!(!find_ctrl(&s, "track_ssample").enabled);
    assert_eq!(find_ctrl(&s, "track_aniso").value, "16");

    app_click(&mut app, &mut input, &mut t, find_btn(&s, "btn_accept"));
    let AppState::Menu { menu, .. } = app.state() else {
        panic!("expected menu after Apply");
    };
    assert!(menu.options.is_none());

    // Extreme applied in Console, flat display settings preserved, and App's
    // Scene runs with presentation.supersample == 1 while in VR.
    assert_eq!(app.console().status("_preset").as_deref(), Some("Extreme"));
    assert_eq!(app.console().status("r__tf_aniso").as_deref(), Some("16"));
    assert_eq!(
        app.console().status("r__detail_density").as_deref(),
        Some("0.2")
    );
    assert_eq!(app.console().status("r__supersample").as_deref(), Some("2"));
    assert_eq!(app.console().video_mode(), (1280, 720));
    assert!(!app.console().on("rs_fullscreen"));
    assert!(app.console().on("rs_v_sync"));
    assert!(!app.console().on("rs_refresh_60hz"));
    let saved = String::from_utf8(app.take_save().unwrap()).unwrap();
    assert!(saved.contains("vid_mode 1280x720\r\n"));
    assert!(saved.contains("r__supersample 2\r\n"));
    assert!(saved.contains("rs_fullscreen off\r\n"));
    assert!(saved.contains("rs_v_sync on\r\n"));
    assert!(saved.contains("rs_refresh_60hz off\r\n"));

    let xr_scene = app.scene(&tree, Resolution::new(1600, 1200)).unwrap();
    assert_eq!(xr_scene.presentation.supersample, 1);

    // Reopen Options in VR, then leave VR while Options is open (with identical
    // 4:3 UI aspect so the screen stays open): flat values restore from Console
    // and App resumes Console's r__supersample == 2.
    app.set_video_mode(XGA);
    step_keys(&mut app, &mut input, &mut t, &[Key::Enter]);
    let s = options_state(&app);
    assert_eq!(find_ctrl(&s, "list_resolution").value, "2064x2208");
    assert_eq!(find_ctrl(&s, "track_ssample").value, "1");

    app.set_xr_ui_resolution(None);
    app.set_xr_video_mode(None);
    let s = options_state(&app);
    for name in LOCKED {
        assert!(
            find_ctrl(&s, name).enabled,
            "{name} enabled after leaving VR"
        );
    }
    assert_eq!(find_ctrl(&s, "list_resolution").value, "1024x768");
    assert_eq!(find_ctrl(&s, "track_ssample").value, "2");
    let flat_scene = app.scene(&tree, XGA).unwrap();
    assert_eq!(flat_scene.presentation.supersample, 2);
    eprintln!(
        "xr_video_mode_locks_flat_display_options_and_shows_eye_resolution: ran with game data"
    );
}
