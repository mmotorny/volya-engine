// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The console's `save` in a New Game on the Russian edition (BYOA): the
//! running game's save written to the saved-games folder as `<N>.sav`,
//! lower-cased, listed at once and handed to the platform, and read back
//! as the game's state; an empty name the quick save's; the name
//! remembered as the last save (docs/behavior/save-load-screens.md 8.1,
//! 8.2, 9.1; docs/formats/sav.md 1.1, 1.3, 11.3). Skips when
//! `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use volya_engine::app::{App, AppState};
use volya_engine::audio::Silent;
use volya_engine::core::input::{Event, Input, Key};
use volya_engine::core::simulation::saving::read_save;
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::core::vfs::{StdVfs, read};
use volya_engine::data::GameData;
use volya_engine_formats::object::Object;
use volya_engine_formats::sav::Save;
use volya_engine_formats::spawn;
use volya_engine_formats::ui::Resolution;

fn press(input: &mut Input, key: Key) {
    input.handle(Event::Key { key, pressed: true });
    input.handle(Event::Key {
        key,
        pressed: false,
    });
}

#[test]
fn save_writes_the_running_game_to_the_saved_games_folder() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root = StdVfs::new(archives[0].file.parent().unwrap());
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let mut data = GameData::read(&tree, None, Resolution::new(1024, 768)).unwrap();
    data.intro_lengths = vec![0.0; data.intro.items.len()];
    let system = data.system.clone();
    let mut app = App::new(data).unwrap();
    let (mut input, mut audio) = (Input::new(), Silent);
    let mut t = 0.0;
    let mut step = |app: &mut App, input: &mut Input| {
        t += 16.0;
        app.update(&tree, t, input, &mut audio);
        input.end_frame();
    };
    for _ in 0..20 {
        if matches!(app.state(), AppState::Menu { .. }) {
            break;
        }
        press(&mut input, Key::Escape);
        step(&mut app, &mut input);
    }
    for _ in 0..2 {
        press(&mut input, Key::Enter);
        step(&mut app, &mut input);
    }
    for _ in 0..400 {
        if matches!(app.state(), AppState::Level { .. }) {
            break;
        }
        step(&mut app, &mut input);
    }
    assert!(matches!(app.state(), AppState::Level { .. }));
    step(&mut app, &mut input);

    app.exec("save Probe");
    step(&mut app, &mut input);
    let written = app.take_written_saves();
    assert_eq!(written.len(), 1);
    let (path, bytes) = &written[0];
    // The console lower-cases the argument; the file name is lower case.
    assert_eq!(path, "probe.sav");
    assert_eq!(app.console().last_save(), Some("probe"));
    let saves = app.saved_games();
    assert!(saves.is_valid("probe.sav"));
    assert_eq!(saves.rows(false)[0].name, "probe");
    assert_eq!(&saves.read("probe.sav").unwrap().unwrap(), &**bytes);

    // Read back as the game's state: the spawn file's binding, the
    // player's record first (sav.md 7.1) where the player stands.
    let save = Save::read(bytes).unwrap();
    let spawn_file = read(&tree, "gamedata/spawns/all.spawn").unwrap();
    assert_eq!(save.spawn_binding.spawn_name, "all");
    let loaded = read_save(&save, spawn::identifier(&spawn_file).unwrap(), &system).unwrap();
    let player = &loaded.records[0];
    assert!(
        matches!(player.object, Object::Player(_)),
        "{}",
        player.header.name
    );
    let level = app.level().unwrap();
    assert_eq!(player.header.position, level.player().state().position);
    assert_eq!(
        loaded.records.len(),
        save.objects.len(),
        "every record typed"
    );

    // An empty name: the quick save, replacing nothing else.
    app.exec("save");
    step(&mut app, &mut input);
    let written = app.take_written_saves();
    assert_eq!(written[0].0, "player_quicksave.sav");
    assert_eq!(app.console().last_save(), Some("player_quicksave"));
    assert_eq!(app.saved_games().rows(false).len(), 2);
    // The same name again replaces the file.
    app.exec("save probe");
    step(&mut app, &mut input);
    assert_eq!(app.take_written_saves()[0].0, "probe.sav");
    assert_eq!(app.saved_games().rows(false).len(), 2);
}
