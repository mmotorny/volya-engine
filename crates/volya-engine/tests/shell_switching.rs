// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The shells of `l01_escape`'s physics objects that go offline, come
//! online or are destroyed during play, at a New Game on the Russian
//! edition's data (BYOA): an object going offline or destroyed has its
//! counterpart destroyed (offline-simulation.md 6.3), and with it its shell
//! (docs/behavior/physics-shells.md 1.1: alike for physics objects,
//! skeleton objects and hanging lamps, active or resting), and nothing of
//! the shell is written back into its record; one coming online spawns
//! with its shell built from its record (physics-shells.md 1, 7), as one
//! online at the start is.
//! Skips when `VOLYA_GOG_INSTALLER` is unset.

#![cfg(not(target_arch = "wasm32"))]

#[path = "../../volya-engine-formats/tests/support/gog_archives.rs"]
mod gog_archives;

use volya_engine::core::input::Input;
use volya_engine::core::switching::STATE_SWITCH_OFFLINE;
use volya_engine::core::vfs::StdVfs;
use volya_engine::core::vfs::db::DbVfs;
use volya_engine::data::GameData;
use volya_engine::level::LevelScreen;
use volya_engine::level_physics::{LevelPhysics, PhysicsSettings};
use volya_engine::objects::level_objects;
use volya_engine_formats::object::Object;
use volya_engine_formats::ui::Resolution;

const SIZE: Resolution = Resolution::new(1024, 768);

/// Every body of object `id`'s shell: position, mass, switched on.
fn bodies(physics: &LevelPhysics, id: u16) -> Vec<([f32; 3], f32, bool)> {
    let (shell, _) = physics.shell_of(id).unwrap();
    let solver = physics.world().solver();
    (0..shell.elements())
        .filter_map(|e| shell.body(solver, e))
        .map(|b| (b.position, b.mass, b.enabled))
        .collect()
}

fn online(level: &LevelScreen, id: u16) -> bool {
    level.simulation().unwrap().object(id).unwrap().online
}

#[test]
fn shells_of_physics_objects_switching_and_destroyed() {
    let Some(archives) = gog_archives::archives() else {
        return;
    };
    let root = StdVfs::new(archives[0].file.parent().unwrap());
    let tree = DbVfs::open_game(&root, Some("mods")).unwrap();
    let data = GameData::read(&tree, None, SIZE).unwrap();
    let mut level = LevelScreen::load(&tree, &data, 0).unwrap();
    let objects = level_objects(&level.simulation().unwrap());

    // In the data no object of the level with a shell switches by distance
    // (offline-simulation.md 6.5.2: state flags 0x04 clear, so online
    // whatever the distance). A script may set the flag (script API K 6.2):
    // here on a type-3 physics object built switched off (skeleton flag
    // 0x01 clear, physics-resting.md 1), so its bodies stay where they
    // were built, and without logic (no door).
    let physics = level.physics();
    for o in &objects {
        let flags = o.record.object.object_block().state_flags;
        assert!(
            !physics.builds_shell(o.id) || (o.online && flags & STATE_SWITCH_OFFLINE == 0),
            "{}",
            o.record.header.name.as_str()
        );
    }
    let object = (objects.iter())
        .filter(|o| physics.shell_of(o.id).is_some_and(|(_, active)| !active))
        .find(|o| match &o.record.object {
            Object::PhysicsObject(p) => {
                p.physics_type == 3
                    && p.skeleton.flags & 0x01 == 0
                    && !p.object.custom_data.as_str().contains("[logic]")
            }
            _ => false,
        })
        .expect("a resting physics object of type 3");
    let (id, at) = (object.id, object.record.header.position);
    let name = object.record.header.name.as_str();
    let start = physics.report();
    let first = bodies(&physics, id);
    drop(physics);
    eprintln!("{name}: bodies {first:?}");

    // The same record built in a world of its own, as at the start.
    let mut own = LevelPhysics::new(PhysicsSettings::default(), level.collision().bbox_min[1]);
    let dir = data.aliases.path("$game_levels$", "l01_escape").unwrap();
    let materials = level.collision().materials();
    own.load_shells(&tree, &data, &dir, std::slice::from_ref(object), materials)
        .unwrap();
    let want = bodies(&own, id);
    let same = |got: &[([f32; 3], f32, bool)]| {
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            assert!(
                (0..3).all(|k| (g.0[k] - w.0[k]).abs() < 1e-4),
                "{got:?} {want:?}"
            );
            assert_eq!((g.1, g.2), (w.1, w.2));
        }
    };
    same(&first);

    {
        let shared = level.shared_simulation();
        let mut shared = shared.borrow_mut();
        let sim = shared.simulation.as_mut().unwrap();
        let record = &mut sim.object_mut(id).unwrap().record;
        record.object.object_block_mut().state_flags |= STATE_SWITCH_OFFLINE;
    }
    let mut input = Input::new();
    let mut now = 0;
    let mut frame = |level: &mut LevelScreen| {
        now += 16;
        level.set_global_clock(now);
        level.update(now, &input);
        input.end_frame();
    };

    // offline-simulation.md 6.5.3: beyond 165 m it goes offline; its shell
    // goes before the next frame's physics.
    level.set_camera([at[0] + 200.0, at[1] + 1.6, at[2]], Default::default());
    for _ in 0..100 {
        if !online(&level, id) {
            break;
        }
        frame(&mut level);
    }
    assert!(!online(&level, id));
    // physics-shells.md 1.1: its record keeps its transform and bone state.
    {
        let sim = level.simulation().unwrap();
        let now = &sim.object(id).unwrap().record;
        assert_eq!(now.header.position, object.record.header.position);
        assert_eq!(now.header.angles, object.record.header.angles);
        match (&now.object, &object.record.object) {
            (Object::PhysicsObject(a), Object::PhysicsObject(b)) => {
                assert_eq!(a.skeleton, b.skeleton);
            }
            _ => unreachable!(),
        }
    }
    frame(&mut level);
    {
        let physics = level.physics();
        assert!(physics.shell_of(id).is_none() && physics.drawn_of(id).is_none());
        assert_eq!(physics.report().shells, start.shells - 1);
    }

    // Within 135 m it comes online again and spawns with its shell, built
    // from its record as at the start.
    level.set_camera([at[0] + 2.0, at[1] + 1.6, at[2]], Default::default());
    for _ in 0..100 {
        if online(&level, id) {
            break;
        }
        frame(&mut level);
    }
    assert!(online(&level, id));
    {
        let physics = level.physics();
        let (_, active) = physics
            .shell_of(id)
            .expect("its shell, built as it came online");
        assert!(!active);
        same(&bodies(&physics, id));
        assert_eq!(physics.report().shells, start.shells);
        assert_eq!(physics.drawn_of(id).unwrap().object, id);
    }

    // Destroyed (script API K's `release`): its shell goes too.
    level.release_object(id);
    frame(&mut level);
    {
        let physics = level.physics();
        assert!(physics.shell_of(id).is_none());
        assert_eq!(physics.report().shells, start.shells - 1);
    }

    // physics-shells.md 1.1: alike for an active shell (taken out of the
    // simulation first), and for the other kinds with a shell.
    type Kind = fn(&Object, bool) -> bool;
    let kinds: [(&str, Kind); 3] = [
        ("an active shell", |_, active| active),
        ("a hanging lamp", |o, _| matches!(o, Object::HangingLamp(_))),
        ("a skeleton object", |o, _| {
            matches!(o, Object::SkeletonObject(_))
        }),
    ];
    for (what, kind) in kinds {
        let physics = level.physics();
        let found = objects.iter().find(|o| {
            (physics.shell_of(o.id)).is_some_and(|(_, active)| kind(&o.record.object, active))
        });
        let Some(o) = found else {
            eprintln!("{what}: none on the level");
            continue;
        };
        let other = o.id;
        let active = physics.shell_of(other).unwrap().1;
        let before = physics.report();
        drop(physics);
        eprintln!(
            "{what}: {} (active {active})",
            o.record.header.name.as_str()
        );
        level.release_object(other);
        frame(&mut level);
        let physics = level.physics();
        assert!(physics.shell_of(other).is_none(), "{what}");
        assert!(physics.drawn_of(other).is_none(), "{what}");
        let after = physics.report();
        assert_eq!(after.shells, before.shells - 1, "{what}");
        drop(physics);
        assert_eq!(level.take_fatal(), None, "{what}");
    }
}
