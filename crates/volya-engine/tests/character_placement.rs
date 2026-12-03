// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The online stalkers and monsters of a New Game of the Russian edition
//! (BYOA) drawn where their engine objects are (sav.md 7.4.1, Creature
//! update; script API M 4): a stalker spawned in the scripts, which send
//! him to a vertex ten links from his (stalker-movement.md 7; he walks
//! there), is drawn there, the items shown on him with him, while the
//! traders stay drawn at their records' transforms with their online
//! heights (object-visual-and-transform.md 4.1). Skips when
//! `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use std::collections::HashSet;
use std::io;
use std::rc::Rc;

use volya_engine::app::{App, AppState};
use volya_engine::audio::Silent;
use volya_engine::core::input::{Event, Input, Key};
use volya_engine::core::simulation::level_graph::{Accessibility, LevelGraph};
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::core::vfs::{StdVfs, Vfs, VfsFile};
use volya_engine::data::GameData;
use volya_engine::script::Value;
use volya_engine::script::game_object::{Kinds, ObjectClass, SpawnData};
use volya_engine::script::loader::Trees;
use volya_engine_formats::model::{Mat4, transform};
use volya_engine_formats::object::Kind;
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

#[test]
fn a_stalker_the_scripts_move_is_drawn_where_his_engine_object_is() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root: &'static StdVfs =
        Box::leak(Box::new(StdVfs::new(archives[0].file.parent().unwrap())));
    let tree = DbVfs::open_game(root, Some("mods")).unwrap();
    let trees = Rc::new(GameTrees { tree, root });
    let mut data = GameData::read(&trees.tree, None, SIZE).unwrap();
    let system = data.system.clone();
    data.measure_intro(&trees.tree).unwrap();
    data.intro_lengths = vec![0.0; data.intro.items.len()];
    let mut app = App::new(data).unwrap();
    app.start_scripts(trees.clone()).unwrap();
    let (mut input, mut audio, mut t) = (Input::new(), Silent, 0.0);
    let mut frames = |app: &mut App, input: &mut Input, n: u32| {
        for _ in 0..n {
            // A load's frames half a second apart, as a level's load takes
            // seconds of real time, counted on the engine's clock: past
            // 3,000 ms at the stalkers' first think steps, below which their
            // enemy rule holds (stalker-planner.md 1.2).
            t += if matches!(app.state(), AppState::Loading { .. }) {
                500.0
            } else {
                16.0
            };
            app.update(&trees.tree, t, input, &mut audio);
            input.end_frame();
        }
    };
    let press = |input: &mut Input, key: Key| {
        for pressed in [true, false] {
            input.handle(Event::Key { key, pressed });
        }
    };
    for _ in 0..20 {
        if matches!(app.state(), AppState::Menu { .. }) {
            break;
        }
        press(&mut input, Key::Escape);
        frames(&mut app, &mut input, 1);
    }
    for _ in 0..2 {
        press(&mut input, Key::Enter);
        frames(&mut app, &mut input, 1);
    }
    for _ in 0..400 {
        if matches!(app.state(), AppState::Level { .. }) {
            break;
        }
        frames(&mut app, &mut input, 1);
    }
    assert!(matches!(app.state(), AppState::Level { .. }));
    frames(&mut app, &mut input, 5);

    // A stalker online with a model, drawn where he spawned.
    let level = app.level().unwrap();
    let sim = level.simulation().unwrap();
    let record_transform = |id: u16| {
        let h = &sim.object(id).unwrap().record.header;
        transform(h.position, h.angles)
    };
    let (stalker, k) = (sim.objects())
        .filter(|o| o.online && o.record.kind() == Kind::Stalker)
        .find_map(|o| {
            let k = level.instance_of(o.id)?;
            level.placement(k).is_some().then_some((o.id, k))
        })
        .expect("a stalker drawn");
    let spawned = record_transform(stalker);
    let record = sim.object(stalker).unwrap().record.clone();
    let traders: Vec<(u16, Mat4)> = (sim.objects())
        .filter(|o| o.online && o.record.kind() == Kind::Trader)
        .map(|o| (o.id, record_transform(o.id)))
        .collect();
    drop(sim);

    // Spawned in the scripts unbound, so his root holds no scheme's actions
    // and its own would steer him: the app binds some stalkers (#1220,
    // TODO(#1077)), so the test releases him from the scripts first. The
    // scripts send him to a vertex ten links away under script control
    // (stalker-movement.md 7), and he walks there.
    // A frame after his release drops his body (character-bodies.md 2.2).
    let scripts = app.game_scripts().unwrap();
    scripts.scripts().release_destroyed(&[stalker]).unwrap();
    frames(&mut app, &mut input, 1);
    let drawn = app.level().unwrap().placement(k).unwrap();
    let scripts = app.game_scripts().unwrap();
    let spawned_already = scripts.objects().borrow().get(stalker).is_some();
    assert!(!spawned_already, "spawned in the scripts already");
    let s = scripts.scripts();
    let mut data = SpawnData::from_record(stalker, &record, &system).unwrap();
    data.server = Some(s.server_object_for(&system, &record).unwrap());
    let class = ObjectClass::Named("CAI_Stalker");
    s.spawn_engine_object_with_binding(class, data, Some(b""))
        .unwrap();
    let shared = std::rc::Rc::clone(app.game_scripts().unwrap().objects());
    // The vertices ten links from his, breadth first.
    let far = {
        let objects = shared.borrow();
        let start = objects.get(stalker).unwrap().level_vertex;
        let vertices = objects.level_graph.clone().unwrap();
        let accessibility = Accessibility::default();
        let g = LevelGraph {
            ai: &vertices.ai,
            links: &vertices.links,
            accessibility: &accessibility,
        };
        let mut seen = HashSet::from([start]);
        let mut ring = vec![start];
        for _ in 0..10 {
            ring = (ring.iter())
                .flat_map(|&k| g.neighbours(k).collect::<Vec<_>>())
                .filter(|&n| seen.insert(n))
                .collect();
        }
        ring
    };
    let s = app.game_scripts().unwrap().scripts();
    let accessible = |s: &mut volya_engine::script::loader::Scripts, k: u32| {
        let code = format!("return level.object_by_id({stalker}):accessible({k})");
        s.exec("=accessible", code.as_bytes()).unwrap() == [Value::Boolean(true)]
    };
    let target = (far.iter().copied())
        .find(|&k| accessible(s, k))
        .expect("an accessible vertex ten links away");
    let code = format!(
        "local s = level.object_by_id({stalker})\n\
         s:set_dest_level_vertex_id({target})\n\
         s:set_path_type(game_object.level_path)\n\
         s:set_movement_type(move.walk)\n\
         s:set_mental_state(anim.free)\n\
         s:set_body_state(move.standing)"
    );
    s.exec("=go", code.as_bytes()).unwrap();
    // Under script control (script API V 2.2) with an empty queue, his
    // scheduled updates leave him be.
    let code = format!(
        "local s = level.object_by_id({stalker})\n\
         s:script(true, 'volya_test')\n\
         return s:get_script()"
    );
    let got = s.exec("=control", code.as_bytes()).unwrap();
    assert_eq!(got, [Value::Boolean(true)], "under script control");
    // His movement's two updates (under script control his think step
    // doesn't run it): the level path, then the detail path.
    s.stalker_movement_update(stalker).unwrap();
    s.stalker_movement_update(stalker).unwrap();
    // Drawn where his first engine object left him until the frame.
    assert_eq!(app.level().unwrap().placement(k), Some(drawn));
    let finished = || {
        let objects = shared.borrow();
        let s = objects
            .get(stalker)
            .and_then(|o| o.movement.stalker.as_ref());
        s.and_then(|s| s.movement.detail.as_ref())
            .is_some_and(|d| d.finished())
    };
    let mut walked = 0;
    // The level's frames here run paused, so its movement's frames are
    // made here, 16 ms apart from the last, with an update every 6.
    let mut now = shared.borrow().movement_frame_at.unwrap_or(0);
    let s = app.game_scripts().unwrap().scripts();
    while !finished() && walked < 1_000 {
        if walked % 6 == 0 {
            s.stalker_movement_update(stalker).unwrap();
        }
        now += 16;
        // Its scheduled update each frame asks for its client update
        // (object-visibility.md 2.3), wherever the camera is.
        s.ask_client_update(stalker);
        s.client_updates(now, false);
        walked += 1;
    }
    assert_eq!(
        shared.borrow().get(stalker).unwrap().level_vertex,
        target,
        "on the vertex he was sent to"
    );
    frames(&mut app, &mut input, 2);
    if let AppState::Menu { menu, .. } = app.state() {
        panic!("left the level: {:?}", menu.error);
    }

    // Every online stalker and monster with a drawn instance is drawn
    // where its engine object is.
    let scripts = app.game_scripts().unwrap();
    let engine: Vec<(u16, Mat4)> = (scripts.objects().borrow().iter())
        .filter(|o| o.parent.is_none())
        .filter(|o| o.kinds.has(Kinds::STALKER) || o.kinds.has(Kinds::MONSTER))
        .map(|o| (o.id, o.placement))
        .collect();
    let level = app.level().unwrap();
    let mut drawn = 0;
    for &(id, at) in &engine {
        if let Some(p) = level.instance_of(id).and_then(|k| level.placement(k)) {
            assert_eq!(p, at, "object {id}");
            drawn += 1;
        }
    }
    eprintln!("{drawn} stalkers and monsters drawn");
    let at = engine.iter().find(|(id, _)| *id == stalker).unwrap().1;
    // He was moved away from where he spawned, and is drawn there.
    assert_ne!(at, spawned, "the stalker never moved");
    assert_eq!(level.placement(k), Some(at));
    let [x, _, z, _] = at[3];
    // The items shown on him are with him.
    let items = level.attached_items().items();
    for a in level.attached_items().attached(stalker) {
        let p = level.placement(items[&a.item].instance);
        let [ix, _, iz, _] = p.expect("an item shown")[3];
        assert!((ix - x).hypot(iz - z) < 2.0, "item at {ix}, {iz}");
    }
    // A trader, no stalker, stays at his record's transform, his height
    // corrected as he came online (object-visual-and-transform.md 4.5).
    for (trader, at) in traders {
        if let Some(k) = level.instance_of(trader) {
            assert_eq!(level.placement(k), Some(at), "trader {trader}");
        }
    }
}
