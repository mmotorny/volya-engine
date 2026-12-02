// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Saves of a New Game on the Russian edition (BYOA): the New Game's own
//! save `all.sav`, written as the simulation is made, with no picture, and
//! `all` remembered as the last save (docs/formats/sav.md 1.1, 1.3, 8;
//! docs/behavior/save-load-screens.md 10); then the console's `save`: the
//! running game's save written to the saved-games folder as `<N>.sav`,
//! lower-cased, listed at once and handed to the platform, and read back
//! as the game's state; an empty name the quick save's; the name
//! remembered as the last save (save-load-screens.md 8.1, 8.2, 9.1;
//! sav.md 1.1, 1.3, 11.3). Skips when `VOLYA_GOG_INSTALLER` is unset.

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
    let spawn_file = read(&tree, "gamedata/spawns/all.spawn").unwrap();
    let identifier = spawn::identifier(&spawn_file).unwrap();

    // Sav.md 1.1: the New Game saved as `all`, the first server parameter,
    // with no picture (13); remembered as the last save (1.3).
    let written = app.take_written_saves();
    let paths: Vec<&str> = written.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["all.sav"]);
    assert_eq!(app.console().last_save(), Some("all"));
    // Stored in the user configuration file (1.3).
    let config = String::from_utf8_lossy(&app.console().save()).into_owned();
    assert!(config.contains("\r\nload_last_save all\r\n"), "{config}");
    let saves = app.saved_games();
    assert!(saves.is_valid("all.sav"));
    assert!(saves.last_save_valid(Some("all")));
    // The writer's line once the platform reports the file written (1.4).
    app.save_written("all.sav", Ok(()));
    let line = "* Game all.sav is successfully saved to file 'all.sav'";
    assert_eq!(app.console().log().iter().last().map(|l| &**l), Some(line));
    let save = Save::read(&written[0].1).unwrap();
    // Made at the New Game start, 01.05.2012 05:30:00 (sav.md 12).
    assert_eq!(save.game_time.time, 63_471_533_400_000);
    assert_eq!(save.spawn_binding.spawn_name, "all");
    let loaded = read_save(&save, identifier, &system).unwrap();
    assert_eq!(loaded.records.len(), save.objects.len());
    // The player's record first, its supplies right after it, its
    // children (7.1); nothing has been online, so no client data (8).
    let player = &loaded.records[0];
    assert!(matches!(player.object, Object::Player(_)));
    let items: Vec<&str> = (loaded.records[1..].iter())
        .take_while(|r| r.header.parent_id == player.header.id)
        .map(|r| r.header.section.as_str())
        .collect();
    assert_eq!(
        items,
        [
            "detector_simple",
            "device_torch",
            "novice_outfit",
            "wpn_binoc",
            "device_pda"
        ]
    );
    assert!(
        loaded
            .records
            .iter()
            .all(|r| r.header.client_data.is_empty())
    );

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
    assert!(saves.rows(false).iter().any(|r| r.name == "probe"));
    assert_eq!(&saves.read("probe.sav").unwrap().unwrap(), &**bytes);
    // The writer's line once the platform reports the file written
    // (sav.md 1.4; no folder path given here).
    app.save_written("probe.sav", Ok(()));
    let line = "* Game probe.sav is successfully saved to file 'probe.sav'";
    assert_eq!(app.console().log().iter().last().map(|l| &**l), Some(line));

    // Read back as the game's state: the spawn file's binding, the
    // player's record first (sav.md 7.1) where the player stands.
    let save = Save::read(bytes).unwrap();
    assert_eq!(save.spawn_binding.spawn_name, "all");
    let loaded = read_save(&save, identifier, &system).unwrap();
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
    assert_eq!(app.saved_games().rows(false).len(), 3);
    // The same name again replaces the file.
    app.exec("save probe");
    step(&mut app, &mut input);
    assert_eq!(app.take_written_saves()[0].0, "probe.sav");
    assert_eq!(app.saved_games().rows(false).len(), 3);
}
