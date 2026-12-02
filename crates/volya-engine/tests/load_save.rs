// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Loading a save on the Russian edition (BYOA), docs/formats/sav.md 11.2,
//! through the app and the shipped scripts: a New Game's level saved, the
//! player hurt and turned in the save, then `load <name>` in the running
//! game loads the same level at the saved time, with the saved objects and
//! the player's saved state, without the New Game's intro, the name
//! remembered as the last save (1.3), the player's and a character's
//! information portions with their times kept (sav.md 9 part 1,
//! info-portions.md 2); `load_last_save` loads it again, and
//! so does `load` what the `save` command wrote; a
//! save of another spawn file and a missing one end the game with the
//! original's texts. A game saved from the save screen loads from the load
//! screen, the title menu's last-save item and a double click on the title
//! screen's load screen (save-load-screens.md 4.3, 5.3). Skips when
//! `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::collections::{BTreeSet, HashMap};
use std::io;
use std::rc::Rc;

use volya_engine::app::{App, AppState};
use volya_engine::audio::Silent;
use volya_engine::core::camera::Angles;
use volya_engine::core::character::PLAYER_ID;
use volya_engine::core::info_portions::Known;
use volya_engine::core::input::{Event, Input, Key, MouseButton};
use volya_engine::core::simulation::class_of;
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::core::vfs::{StdVfs, Vfs, VfsFile};
use volya_engine::data::GameData;
use volya_engine::saved_games::{LocalTime, SaveFiles, SavedFile, SavedGames};
use volya_engine::script::loader::Trees;
use volya_engine_formats::object::{Kind, Object, ObjectRecord, section};
use volya_engine_formats::sav::{RawRecord, Save};
use volya_engine_formats::ui::Resolution;

const SIZE: Resolution = Resolution::new(1024, 768);

/// The game's trees, owned for the test's lifetime.
struct GameTrees {
    tree: DbVfs<Box<dyn VfsFile + 'static>>,
    root: &'static StdVfs,
}

impl Trees for GameTrees {
    fn with_trees(&self, f: &mut dyn FnMut(&dyn Vfs, &dyn Vfs)) -> io::Result<()> {
        f(&self.tree, self.root);
        Ok(())
    }
}

/// Saved-game files held in memory.
struct MemFiles(HashMap<String, Vec<u8>>);

impl SaveFiles for MemFiles {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        (self.0.get(path).cloned()).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
}

/// The saved-games folder holding `files` (name, `.sav` contents).
fn folder(files: &[(&str, &[u8])]) -> SavedGames {
    let listed = (files.iter())
        .map(|(name, file)| SavedFile {
            path: format!("{name}.sav"),
            modified_ms: 0.0,
            modified: LocalTime::default(),
            head: file[..8.min(file.len())].to_vec(),
        })
        .collect();
    let contents = (files.iter())
        .map(|(name, file)| (format!("{name}.sav"), file.to_vec()))
        .collect();
    SavedGames::new(listed, Some(Rc::new(MemFiles(contents))))
}

struct Run {
    trees: Rc<GameTrees>,
    app: App,
    input: Input,
    t: f64,
}

impl Run {
    fn frames(&mut self, n: u32) {
        for _ in 0..n {
            // A load's frames half a second apart, as a level's load takes
            // seconds of real time, counted on the engine's clock: past
            // 3,000 ms at the stalkers' first think steps, below which their
            // enemy rule holds (stalker-planner.md 1.2).
            let loading = matches!(self.app.state(), AppState::Loading { .. });
            self.t += if loading { 500.0 } else { 16.0 };
            self.app
                .update(&self.trees.tree, self.t, &mut self.input, &mut Silent);
            self.input.end_frame();
        }
    }

    fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.input.handle(Event::Key { key, pressed });
        }
        self.frames(1);
    }

    /// Frames until a level runs, at most `n`; whether one does.
    fn until_level(&mut self, n: u32) -> bool {
        for _ in 0..n {
            if matches!(self.app.state(), AppState::Level { .. }) {
                return true;
            }
            self.frames(1);
        }
        false
    }

    /// Frames until a level other than the one running loads: the load
    /// begins, then its level runs.
    fn until_loaded(&mut self) {
        for _ in 0..20 {
            if !matches!(self.app.state(), AppState::Level { .. }) {
                break;
            }
            self.frames(1);
        }
        assert!(self.until_level(600), "{:?}", self.app.state());
    }
}

/// The app with the shipped scripts, a New Game's level running.
fn new_game() -> Option<Run> {
    let archives = gog_archives::archives()?;
    let root: &'static StdVfs =
        Box::leak(Box::new(StdVfs::new(archives[0].file.parent().unwrap())));
    let tree = DbVfs::open_game(root, Some("mods")).unwrap();
    let trees = Rc::new(GameTrees { tree, root });
    let mut data = GameData::read(&trees.tree, None, SIZE).unwrap();
    data.measure_intro(&trees.tree).unwrap();
    data.intro_lengths = vec![0.0; data.intro.items.len()];
    let mut app = App::new(data).unwrap();
    app.start_scripts(trees.clone()).unwrap();
    let mut run = Run {
        trees,
        app,
        input: Input::new(),
        t: 0.0,
    };
    for _ in 0..20 {
        if matches!(run.app.state(), AppState::Menu { .. }) {
            break;
        }
        run.press(Key::Escape);
    }
    run.press(Key::Enter);
    run.press(Key::Enter);
    assert!(run.until_level(600), "{:?}", run.app.state());
    run.frames(5);
    Some(run)
}

/// What the test changes in the player's record before saving.
const HEALTH: f32 = 0.5;
const MONEY: u32 = 4321;
const YAW_ANGLE: f32 = 0.75;

/// The running game's save (sav.md 11.3, the player's state collected),
/// the player then hurt, paid and turned in it; with the player's feet.
fn save_of(run: &mut Run) -> (Save, [f32; 3]) {
    let mut save = run.app.running_save().unwrap().unwrap();
    let data = run.app.data();
    let raw = &save.objects[0];
    let class = class_of(&data.system, &section(&raw.spawn).unwrap()).unwrap();
    let mut player = ObjectRecord::parse(&raw.spawn, &raw.update, class, true).unwrap();
    let Object::Player(p) = &mut player.object else {
        panic!("the first record is not the player's");
    };
    p.creature.health = HEALTH;
    p.update.creature.health = HEALTH;
    p.trader.money = MONEY;
    // The update's yaw is the one the player takes (sav.md 7.4.1); the
    // spawn angles are not.
    p.update.creature.yaw = YAW_ANGLE;
    player.header.angles[1] = -2.0;
    let (spawn, update) = player.write().unwrap();
    save.objects[0] = RawRecord { spawn, update };
    (save, player.header.position)
}

/// Gives the player and a character each a declared portion they don't
/// hold, at distinct game times, as entries of their lists
/// (info-portions.md 2); the registry then held, by holder.
fn hold_portions(run: &mut Run) -> Vec<(u16, Vec<Known>)> {
    let screen = run.app.level().unwrap();
    let character = {
        let sim = screen.simulation().unwrap();
        (sim.objects())
            .find(|o| o.record.kind() == Kind::Stalker)
            .expect("a character")
            .id
    };
    let shared = screen.info_portions().unwrap();
    let mut portions = shared.borrow_mut();
    let mut registry = portions.registry().clone();
    let declared: Vec<String> = (portions.declarations().each_portion())
        .map(|(id, _)| id.to_string())
        .filter(|id| !portions.holds(PLAYER_ID, id) && !portions.holds(character, id))
        .take(3)
        .collect();
    assert_eq!(declared.len(), 3);
    let entry = |k: usize, received| Known {
        id: declared[k].clone(),
        received,
    };
    let player = registry.entry(PLAYER_ID).or_default();
    player.extend([entry(0, 123_456_789), entry(1, 5)]);
    registry
        .entry(character)
        .or_default()
        .push(entry(2, 987_654_321));
    portions.restore(registry);
    portions
        .registry()
        .iter()
        .map(|(h, l)| (*h, l.clone()))
        .collect()
}

/// Whether `health` is the saved one, restored for at most a few frames.
fn saved_health(health: f32) -> bool {
    (HEALTH..HEALTH + 0.01).contains(&health)
}

fn error(app: &App) -> Option<String> {
    match app.state() {
        AppState::Menu { menu, .. } => menu.error.clone(),
        _ => None,
    }
}

#[test]
fn a_saved_game_loads_into_its_level_time_objects_and_player() {
    let Some(mut run) = new_game() else {
        return;
    };
    let portions = hold_portions(&mut run);
    let (save, feet) = save_of(&mut run);
    // Chunk 9 part 1 is the holders' lists (info-portions.md 2).
    let part: Vec<(u16, Vec<(String, u64)>)> = (save.registries.info_portions.iter())
        .map(|(h, l)| (*h, l.iter().map(|p| (p.id.clone(), p.received)).collect()))
        .collect();
    let expected: Vec<(u16, Vec<(String, u64)>)> = (portions.iter())
        .map(|(h, l)| (*h, l.iter().map(|k| (k.id.clone(), k.received)).collect()))
        .collect();
    assert_eq!(part, expected);
    let file = save.write().unwrap();
    let player_items: Vec<String> = (run.app.level().unwrap().character().unwrap())
        .inventory
        .items
        .iter()
        .map(|i| i.config.section.to_string())
        .collect();
    let mut other = save.clone();
    other.spawn_binding.identifier[0] ^= 1;
    let other = other.write().unwrap();
    run.app
        .set_saved_games(folder(&[("Moy_Sejv", &file), ("other", &other)]));

    // `load <name>` in the running game (save-load-screens.md 9.3), names
    // compared case-insensitively.
    run.app.exec("load moy_sejv");
    run.until_loaded();
    assert_eq!(run.app.console().last_save(), Some("moy_sejv"));
    let AppState::Level { level, intro, .. } = run.app.state() else {
        unreachable!()
    };
    assert_eq!(level.name, "l01_escape");
    // At its saved feet (sav.md 7.2), the eye above them.
    let (dx, dz) = (level.eye[0] - feet[0], level.eye[2] - feet[2]);
    assert!(dx.hypot(dz) < 0.05, "eye {:?}, feet {feet:?}", level.eye);
    assert!(level.eye[1] > feet[1], "eye {:?}, feet {feet:?}", level.eye);
    assert!(
        intro.is_none(),
        "no intro after a load (loading-screen.md 7)"
    );
    let screen = run.app.level().unwrap();
    // The game clock from chunk 5, run on since by the frames shown.
    let time = screen.clock().time();
    assert!(
        (save.game_time.time..save.game_time.time + 60_000).contains(&time),
        "{time} against {}",
        save.game_time.time
    );
    // The saved objects, the player's items held by its character.
    let sim = screen.simulation().unwrap();
    let character = screen.character().unwrap();
    let held: BTreeSet<u16> = character.inventory.items.iter().map(|i| i.id).collect();
    let mut ids: BTreeSet<u16> = sim.objects().map(|o| o.id).collect();
    assert!(ids.is_disjoint(&held));
    ids.extend(&held);
    let saved: BTreeSet<u16> = (save.objects.iter())
        .map(|r| {
            let class = class_of(&run.app.data().system, &section(&r.spawn).unwrap()).unwrap();
            ObjectRecord::parse_allowing_trailing(&r.spawn, &r.update, class, true)
                .unwrap()
                .header
                .id
        })
        .collect();
    // The bolt the online player receives is never saved (player-state.md
    // 3.2): it takes a fresh id.
    let bolt: Vec<u16> = ids.difference(&saved).copied().collect();
    assert_eq!(bolt.len(), 1, "{bolt:?}");
    assert!(bolt[0] > *saved.last().unwrap());
    assert!(saved.is_subset(&ids));
    // The player's state of the save (health restoring from the first
    // frame shown on).
    assert!(saved_health(character.conditions.health));
    let Object::Player(p) = &sim.object(PLAYER_ID).unwrap().record.object else {
        panic!("no player");
    };
    assert_eq!(p.trader.money, MONEY);
    let sections: Vec<String> = (character.inventory.items.iter())
        .map(|i| i.config.section.to_string())
        .collect();
    assert_eq!(sections, player_items);
    // At its update's yaw (sav.md 7.4.1, world-coordinates.md 2).
    let yaw = Angles::from_spawn([0.0, YAW_ANGLE, 0.0]).yaw;
    assert!(
        (screen.camera().yaw - yaw).abs() < 1e-3,
        "{}",
        screen.camera().yaw
    );
    drop(sim);
    // Each holder's saved portions and times, in their order (sav.md 9
    // part 1, info-portions.md 2); the scripts may have given more since.
    let loaded = screen.info_portions().unwrap().borrow();
    for (holder, list) in &portions {
        let now = loaded.list(*holder);
        assert!(now.starts_with(list), "{holder}: {now:?} against {list:?}");
    }
    drop(loaded);

    // `load_last_save` loads it again.
    run.app.exec("load_last_save");
    run.until_loaded();
    let health = run
        .app
        .level()
        .unwrap()
        .character()
        .unwrap()
        .conditions
        .health;
    assert!(saved_health(health), "{health}");

    // What the `save` command writes loads by its name (sav.md 1.1, 11.2).
    run.app.exec("save round_trip");
    run.frames(1);
    run.app.exec("load round_trip");
    run.until_loaded();
    assert_eq!(run.app.console().last_save(), Some("round_trip"));
    let health = run
        .app
        .level()
        .unwrap()
        .character()
        .unwrap()
        .conditions
        .health;
    assert!(health >= HEALTH, "{health}");

    // Another spawn file's save, then a missing one, end the game.
    run.app
        .exec("start server(other/single/alife/load) client(localhost)");
    for _ in 0..40 {
        if error(&run.app).is_some() {
            break;
        }
        run.frames(1);
    }
    assert_eq!(
        error(&run.app).as_deref(),
        Some("Saved game doesn't correspond to the spawn : DELETE SAVED GAME!")
    );
    run.app
        .exec("start server(gone/single/alife/load) client(localhost)");
    run.frames(1);
    assert_eq!(
        error(&run.app).as_deref(),
        Some("Cannot find the specified saved game")
    );
}

/// The menu while it shows, over the title screen or a level.
fn menu(app: &App) -> Option<volya_engine::menu_screens::MenuState> {
    match app.state() {
        AppState::Menu { menu, .. } => Some(*menu),
        AppState::Level { menu, .. } => menu.map(|m| *m),
        _ => None,
    }
}

fn centre([x, y, w, h]: [f32; 4]) -> [f32; 2] {
    [x + w / 2.0, y + h / 2.0]
}

impl Run {
    /// A left click (or `clicks` of them, a double click) at UI point `at`.
    fn click(&mut self, at: [f32; 2], clicks: u32) {
        self.input.handle(Event::PointerMoved { at });
        self.frames(1);
        for _ in 0..clicks {
            for pressed in [true, false] {
                self.input.handle(Event::PointerButton {
                    at: None,
                    button: MouseButton::Left,
                    pressed,
                    time: self.t,
                });
            }
        }
        self.frames(1);
    }

    /// Item `i` of the menu's list, chosen with the keyboard.
    fn item(&mut self, i: usize) {
        let selected = menu(&self.app).unwrap().menu.selected;
        let key = if i < selected { Key::Up } else { Key::Down };
        for _ in 0..i.abs_diff(selected) {
            self.press(key);
        }
        self.press(Key::Enter);
    }
}

/// Save-load-screens.md 4.3 and 5.3, title-menu.md 4.5: a game saved from
/// the save screen loads from the load screen in the running game after
/// its confirmation, from the title menu's last-save item, and from the
/// title screen's load screen with a double click.
#[test]
fn saving_and_loading_through_the_menus() {
    let Some(mut run) = new_game() else {
        return;
    };
    run.app.set_saved_games(folder(&[]));
    // Escape skips the intro, then opens the menu.
    for _ in 0..60 {
        if menu(&run.app).is_some() {
            break;
        }
        run.press(Key::Escape);
        run.frames(10);
    }
    let shown = menu(&run.app).unwrap_or_else(|| panic!("{:?}", run.app.state()));
    assert_eq!(shown.menu.items[3].name, "btn_save");
    run.item(3);
    let save = menu(&run.app)
        .unwrap()
        .save_screen
        .expect("the save screen");
    run.click(centre(save.field), 1);
    for key in [Key::M, Key::Y, Key::Digit1] {
        run.press(key);
    }
    assert_eq!(menu(&run.app).unwrap().save_screen.unwrap().name, "my1");
    run.click(centre(save.screen.buttons[0].rect), 1);
    // Saved, back to the menu, which stays open.
    let shown = menu(&run.app).unwrap_or_else(|| panic!("{:?}", run.app.state()));
    assert!(shown.save_screen.is_none());
    assert!(run.app.saved_games().exists("my1"));
    assert_eq!(run.app.console().last_save(), Some("my1"));

    // The load screen, made after the save, lists it; Load asks first.
    run.item(2);
    let load = menu(&run.app)
        .unwrap()
        .load_screen
        .expect("the load screen");
    assert_eq!(load.screen.list.rows[0].name, "my1");
    let [x, y, w, _] = load.screen.list.rect;
    run.click([x + w / 2.0, y + 9.0], 1);
    run.click(centre(load.screen.buttons[0].rect), 1);
    let m =
        (menu(&run.app).unwrap().load_screen.unwrap().screen.message).expect("the confirmation");
    assert_eq!(m.name, "message_box_confirm_load_save");
    run.click(centre(m.buttons[0].rect), 1);
    run.until_loaded();
    assert!(menu(&run.app).is_none(), "the menu closed");

    // On the title screen the last-save item loads at once.
    run.app.exec("disconnect");
    run.frames(2);
    let items = menu(&run.app).expect("the title menu").menu.items;
    assert_eq!(items[2].name, "btn_lastsave");
    run.item(2);
    assert!(run.until_level(600), "{:?}", run.app.state());

    // So does a double click in the title screen's load screen.
    run.app.exec("disconnect");
    run.frames(2);
    run.item(1);
    let load = menu(&run.app)
        .unwrap()
        .load_screen
        .expect("the load screen");
    let [x, y, w, _] = load.screen.list.rect;
    run.click([x + w / 2.0, y + 9.0], 2);
    assert!(run.until_level(600), "{:?}", run.app.state());
    assert_eq!(run.app.console().last_save(), Some("my1"));
}
