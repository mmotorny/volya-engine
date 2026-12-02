// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The periodic automatic save in a New Game on the Russian edition
//! (BYOA; docs/behavior/autosave-timing.md 1–4): the schedule created with
//! the level from the shipped `[alife]` settings; on a short configured
//! interval, a game left running past it writes `player_autosave.sav`
//! with the HUD message `autosave` for 3.0 s of the world clock, and a
//! paused period (the menu open) counts towards neither the interval nor
//! the message. Skips when `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use volya_engine::app::{App, AppState};
use volya_engine::audio::Silent;
use volya_engine::core::autosave::Schedule;
use volya_engine::core::input::{Event, Input, Key};
use volya_engine::core::vfs::StdVfs;
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::data::GameData;
use volya_engine_formats::ltx;
use volya_engine_formats::sav::Save;
use volya_engine_formats::ui::Resolution;

fn press(input: &mut Input, key: Key) {
    input.handle(Event::Key { key, pressed: true });
    input.handle(Event::Key {
        key,
        pressed: false,
    });
}

/// The custom statics' names the HUD shows.
fn statics(app: &App) -> Vec<String> {
    match app.state() {
        AppState::Level { custom_statics, .. } => custom_statics,
        _ => panic!("not in a level"),
    }
}

/// The world clock the schedule runs on (autosave-timing.md 1), ms.
fn global_ms(app: &App) -> u64 {
    u64::from(app.level().unwrap().world_clock().unwrap())
}

/// The names of the saves handed to the platform since last taken.
fn written(app: &mut App) -> Vec<(String, std::rc::Rc<Vec<u8>>)> {
    app.take_written_saves()
}

#[test]
fn a_game_left_running_saves_itself_and_a_pause_postpones_it() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root = StdVfs::new(archives[0].file.parent().unwrap());
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let mut data = GameData::read(&tree, None, Resolution::new(1024, 768)).unwrap();
    data.intro_lengths = vec![0.0; data.intro.items.len()];
    let message = data.strings.get("st_autosave").to_owned();
    let mut app = App::new(data).unwrap();
    let (mut input, mut audio) = (Input::new(), Silent);
    let mut t = 0.0;
    let mut step = |app: &mut App, input: &mut Input, ms: f64| {
        t += ms;
        app.update(&tree, t, input, &mut audio);
        input.end_frame();
    };
    for _ in 0..20 {
        if matches!(app.state(), AppState::Menu { .. }) {
            break;
        }
        press(&mut input, Key::Escape);
        step(&mut app, &mut input, 16.0);
    }
    // The engine clock of the last frame under the menu, before the level
    // is entered.
    let mut menu_clock = app.clock();
    for _ in 0..2 {
        if matches!(app.state(), AppState::Menu { .. }) {
            menu_clock = app.clock();
        }
        press(&mut input, Key::Enter);
        step(&mut app, &mut input, 16.0);
    }
    for _ in 0..400 {
        if matches!(app.state(), AppState::Level { .. }) {
            break;
        }
        if matches!(app.state(), AppState::Menu { .. }) {
            menu_clock = app.clock();
        }
        step(&mut app, &mut input, 16.0);
    }
    assert!(matches!(app.state(), AppState::Level { .. }));
    // 2.2: the schedule was created as the level was entered, before any
    // of its loading, so its last-save time is that frame's clock and the
    // loading time counts towards the first interval.
    let shown = global_ms(&app);
    let entered = u64::from(app.level().unwrap().autosave().unwrap().last_save());
    assert!(entered > menu_clock, "{entered} {menu_clock}");
    assert!(
        shown >= entered + 10 * 16,
        "loading counted: {shown} {entered}"
    );
    // Until the loading image and the intro are gone.
    for _ in 0..100 {
        step(&mut app, &mut input, 16.0);
    }
    written(&mut app);
    assert_eq!(message, "Автосохранение...");

    // 2.1, 2.2: the shipped settings, read when the level was entered.
    let schedule = app.level().unwrap().autosave().unwrap();
    assert_eq!(schedule.settings(), (3_900_000, 30_000));

    // A short configured interval, the schedule made at now.
    let alife =
        ltx::parse(b"[alife]\nautosave_interval = 00:00:05\ndelay_autosave_interval = 00:00:01\n")
            .unwrap();
    let created = global_ms(&app);
    let schedule = Schedule::read(&alife, created as u32).unwrap();
    app.level_mut().unwrap().set_autosave(schedule);

    // 2.4: not before the interval has passed; at a check (every 3000 ms,
    // 2.3) after it, the save `player_autosave` (sav.md 1.1) with its
    // message.
    let mut saved_at = None;
    for _ in 0..(9000 / 16) {
        step(&mut app, &mut input, 16.0);
        let saves = written(&mut app);
        if !saves.is_empty() {
            let paths: Vec<&str> = saves.iter().map(|(p, _)| p.as_str()).collect();
            assert_eq!(paths, ["player_autosave.sav"]);
            Save::read(&saves[0].1).unwrap();
            saved_at = Some(global_ms(&app));
            break;
        }
    }
    let saved_at = saved_at.expect("saved within 9 s");
    assert!(saved_at > created + 5000, "{saved_at} {created}");
    assert!(
        saved_at <= created + 5000 + 3000 + 100,
        "{saved_at} {created}"
    );
    assert_eq!(app.console().last_save(), Some("player_autosave"));
    assert_eq!(statics(&app), ["autosave"]);
    let schedule = app.level().unwrap().autosave().unwrap();
    assert_eq!(u64::from(schedule.last_save()), saved_at);

    // The menu pauses the game for 10 s: the world clock stands still, so
    // neither the message's 3.0 s nor the interval's 5 s run out (4).
    step(&mut app, &mut input, 16.0);
    app.exec("main_menu 1");
    step(&mut app, &mut input, 16.0);
    let paused_at = global_ms(&app);
    for _ in 0..(10_000 / 16) {
        step(&mut app, &mut input, 16.0);
    }
    assert_eq!(global_ms(&app), paused_at);
    assert!(written(&mut app).is_empty(), "no save while paused");
    app.exec("main_menu off");
    step(&mut app, &mut input, 16.0);
    assert_eq!(
        statics(&app),
        ["autosave"],
        "the message outlasts the pause"
    );
    // The message ends 3.0 s of world clock after the check.
    while global_ms(&app) < saved_at + 2900 {
        step(&mut app, &mut input, 16.0);
    }
    assert_eq!(statics(&app), ["autosave"]);
    for _ in 0..10 {
        step(&mut app, &mut input, 16.0);
    }
    assert!(statics(&app).is_empty());
    // The next save comes after 5 s of unpaused play.
    let mut next = None;
    for _ in 0..(9000 / 16) {
        step(&mut app, &mut input, 16.0);
        if !written(&mut app).is_empty() {
            next = Some(global_ms(&app));
            break;
        }
    }
    let next = next.expect("saved again");
    assert!(next > saved_at + 5000, "{next} {saved_at}");
}
