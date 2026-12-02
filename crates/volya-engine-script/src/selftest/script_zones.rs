// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/script-api-script-and-smart-zones.md on every target, one
//! check per section, over zones and binders of a script of our own.

use volya_engine_formats::model::transform;

use super::ensure;
use super::object_binder::{State, client, data, state};
use super::services::run;
use crate::ErrorKind;
use crate::game_object::script_zones::in_contact;
use crate::game_object::{EngineState, ObjectClass, Plane, Restrictor, SpawnData, Visual};

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("2 spawning", spawning),
    ("3, 4 scheduling and update", scheduling),
    ("5.3, 5.4 the contact update and test", contacts),
    ("5.5, 6 release notices and destroying", release),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("script zones {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The face planes of the axis-aligned box `centre` ± `half`, positive
/// outside.
fn box_planes(centre: [f32; 3], half: [f32; 3]) -> [Plane; 6] {
    let mut planes = [([0.0; 3], 0.0); 6];
    for k in 0..3 {
        let mut n = [0.0; 3];
        n[k] = 1.0;
        planes[2 * k] = (n, -(centre[k] + half[k]));
        planes[2 * k + 1] = (n.map(|v| -v), centre[k] - half[k]);
    }
    planes
}

/// A restrictor of `restrictor_type`: the box 0 ± (2, 1, 2) (its bounding
/// sphere about it, radius 3).
fn restrictor(restrictor_type: u8) -> Restrictor {
    Restrictor {
        bound: ([0.0; 3], 3.0),
        boxes: vec![box_planes([0.0; 3], [2.0, 1.0, 2.0])],
        restrictor_type,
        ..Restrictor::default()
    }
}

/// Spawns zone `id` of `class` named `name` with `restrictor` (none: its
/// simulation object isn't a restrictor), its binder `bound`'s: the
/// spawning's result.
fn spawn_zone(
    t: &mut State,
    class: &str,
    id: u16,
    name: &str,
    restrictor: Option<Restrictor>,
) -> Result<bool, String> {
    let zone = client(t, class)?;
    t.objects.borrow_mut().prepare(
        id,
        EngineState {
            restrictor,
            ..EngineState::default()
        },
    );
    let spawned = t.s.spawn(
        zone,
        SpawnData {
            name: name.as_bytes().to_vec(),
            server: Some(zone),
            ..data(id, "bound")
        },
    );
    spawned.map_err(|e| e.to_string())
}

/// A state with the level graph loaded.
fn level_state() -> Result<State, String> {
    let t = state()?;
    t.objects.borrow_mut().level_graph = Some(super::level::grid());
    Ok(t)
}

/// Section 2.
pub fn spawning() -> Result<(), String> {
    let mut t = level_state()?;
    let smart = spawn_zone(&mut t, "ce_smart_zone", 1, "smart", Some(restrictor(1)))?;
    let script = spawn_zone(&mut t, "ce_script_zone", 2, "script", Some(restrictor(3)))?;
    ensure(smart && script, || format!("spawns {smart} {script}"))?;
    {
        let o = t.objects.borrow();
        for id in [1, 2] {
            let zone = o.get(id).ok_or("spawned")?;
            ensure(!zone.enabled && !zone.visible, || {
                format!("2.1 step 7: zone {id} disabled and invisible")
            })?;
        }
        let out = o.restrictors.default_out();
        ensure(out == b"smart" && o.restrictors.len() == 1, || {
            format!(
                "2.1 step 8: type 1 registered, type 3 not: {:?}",
                String::from_utf8_lossy(&out)
            )
        })?;
    }
    // Without the level graph, none registers (2.1 step 8).
    let mut t = state()?;
    let spawned = spawn_zone(&mut t, "ce_smart_zone", 1, "smart", Some(restrictor(0)))?;
    ensure(spawned && t.objects.borrow().restrictors.is_empty(), || {
        "2.1 step 8: no level graph, not registered".into()
    })?;
    // A false `net_spawn` fails the spawning: no step after the general
    // spawning, the level's failed-spawn handling (2.3).
    let mut t = level_state()?;
    run(&mut t.s, "2.3", "binders.spawn_result = false")?;
    let spawned = spawn_zone(&mut t, "ce_smart_zone", 1, "smart", Some(restrictor(0)))?;
    ensure(!spawned, || "2.3: the binder's false fails it".into())?;
    ensure(
        t.objects.borrow().get(1).is_none() && t.objects.borrow().restrictors.is_empty(),
        || "2.3: destroyed, never registered".into(),
    )?;
    let log = t.services.borrow().console.log().join("\n");
    ensure(log.contains("! Failed to spawn entity 'bound'"), || {
        format!("2.3: the failed spawning in the log:\n{log}")
    })?;
    // A simulation object not of the space-restrictor kind, or none: an
    // assertion failure, fatal (2.1 step 2).
    for class in ["ce_smart_zone", "ce_script_zone"] {
        let mut t = state()?;
        let spawned = spawn_zone(&mut t, class, 1, "zone", None);
        ensure(
            matches!(&spawned, Err(e) if e.contains("not a space restrictor")),
            || format!("2.1 step 2, {class}: {spawned:?}"),
        )?;
        let mut t = state()?;
        let zone = client(&mut t, class)?;
        t.objects.borrow_mut().prepare(
            1,
            EngineState {
                restrictor: Some(restrictor(0)),
                ..EngineState::default()
            },
        );
        let spawned = t.s.spawn(zone, data(1, "bound"));
        ensure(
            matches!(&spawned, Err(f) if f.error.kind == ErrorKind::Fatal),
            || format!("2.1 step 2, {class} without a simulation object: {spawned:?}"),
        )?;
    }
    Ok(())
}

/// Sections 3, 4.
pub fn scheduling() -> Result<(), String> {
    let scheduled = |c: &'static str| ObjectClass::Named(c).scheduled();
    ensure(
        !scheduled("CSpaceRestrictor") && scheduled("ce_smart_zone") && scheduled("ce_script_zone"),
        || "3: a plain restrictor isn't scheduled, the zones are".into(),
    )?;
    let mut t = state()?;
    spawn_zone(&mut t, "ce_smart_zone", 1, "smart", Some(restrictor(3)))?;
    spawn_zone(&mut t, "ce_script_zone", 2, "script", Some(restrictor(3)))?;
    add_object(&mut t, 3, [0.0; 3])?;
    run(
        &mut t.s,
        "4",
        r#"
binders.taken()
obj(2):set_callback(callback.zone_enter, function(z, o) binders.note("enter", z:id(), o:id()) end)
"#,
    )?;
    t.s.scheduled_update(1, 40).map_err(|e| e.to_string())?;
    t.s.scheduled_update(2, 50).map_err(|e| e.to_string())?;
    run(
        &mut t.s,
        "4",
        r#"eq(binders.taken(), "update 40, update 50, enter 2 3",
  "4.1 the general update; 4.2 the binder's update, then the contact update")"#,
    )
}

/// Adds object `id` at `at` (enabled, a model and a collision shape whose
/// spheres have radius 0.5 about its origin).
fn add_object(t: &mut State, id: u16, at: [f32; 3]) -> Result<(), String> {
    t.objects.borrow_mut().prepare(
        id,
        EngineState {
            visual: Some(Visual {
                radius: 0.5,
                ..Visual::default()
            }),
            collision: Some(([0.0; 3], 0.5)),
            ..EngineState::default()
        },
    );
    let class = ObjectClass::Named("CPhysicObject");
    let spawned = t.s.spawn_engine_object(
        class,
        SpawnData {
            placement: transform(at, [0.0; 3]),
            ..data(id, "unbound")
        },
    );
    spawned.map(drop).map_err(|e| e.to_string())
}

fn move_object(t: &State, id: u16, at: [f32; 3]) {
    if let Some(o) = t.objects.borrow_mut().get_mut(id) {
        o.placement = transform(at, [0.0; 3]);
    }
}

/// Sections 5.3, 5.4.
pub fn contacts() -> Result<(), String> {
    // 5.4: a sphere meets a sphere shape when the centres are nearer than
    // the radii summed; a box when no face plane has the centre farther
    // outside than the radius.
    let mut shape = restrictor(0);
    shape.spheres.push(([10.0, 0.0, 0.0], 1.0));
    let cases = [
        ([11.4, 0.0, 0.0], 0.5, true),
        ([11.6, 0.0, 0.0], 0.5, false),
        ([2.4, 0.0, 0.0], 0.5, true),
        ([2.6, 0.0, 0.0], 0.5, false),
        ([0.0, 1.5, 0.0], 0.5, true),
        ([2.4, 1.4, 2.4], 0.5, true),
    ];
    for (centre, radius, expected) in cases {
        ensure(in_contact(&shape, centre, radius) == expected, || {
            format!("5.4: {centre:?} r {radius}: {}", !expected)
        })?;
    }
    let mut t = state()?;
    spawn_zone(&mut t, "ce_script_zone", 1, "script", Some(restrictor(3)))?;
    add_object(&mut t, 2, [0.0; 3])?;
    add_object(&mut t, 3, [2.4, 0.0, 0.0])?;
    add_object(&mut t, 4, [0.0, 0.0, 1.0])?;
    add_object(&mut t, 5, [20.0, 0.0, 0.0])?;
    // Object 4 has a model: its model's sphere, not its collision shape's.
    if let Some(o) = t.objects.borrow_mut().get_mut(4) {
        o.visual = Some(Visual {
            centre: [0.0, 0.0, 2.0],
            radius: 0.5,
            ..Visual::default()
        });
    }
    // Object 6 is disabled: no candidate.
    add_object(&mut t, 6, [0.0; 3])?;
    if let Some(o) = t.objects.borrow_mut().get_mut(6) {
        o.enabled = false;
    }
    run(
        &mut t.s,
        "5.3",
        r#"
binders.taken()
local function note(what) return function(z, o) binders.note(what, z:id(), o:id()) end end
obj(1):set_callback(callback.zone_enter, note("enter"))
obj(1):set_callback(callback.zone_exit, note("exit"))
"#,
    )?;
    let update = |t: &mut State| t.s.scheduled_update(1, 10).map_err(|e| e.to_string());
    update(&mut t)?;
    move_object(&t, 3, [2.6, 0.0, 0.0]);
    move_object(&t, 4, [0.0, 0.0, 0.0]);
    update(&mut t)?;
    update(&mut t)?;
    // Marked for destruction: it leaves without a callback.
    if let Some(o) = t.objects.borrow_mut().get_mut(2) {
        o.destroying = true;
    }
    update(&mut t)?;
    run(
        &mut t.s,
        "5.3",
        r#"
eq(binders.taken(), "update 10, enter 1 2, enter 1 3, update 10, enter 1 4, exit 1 3, "
  .. "update 10, update 10", "entering in candidate order, leaving in list order")
eq(obj(1):active_zone_contact(4), true, "listed")
eq(obj(1):active_zone_contact(2), false, "a marked object left")
eq(obj(1):active_zone_contact(6), false, "a disabled object is no candidate")
"#,
    )?;
    let listed = t.objects.borrow().get(1).and_then(|z| z.contacts.clone());
    ensure(listed == Some(vec![4]), || {
        format!("5.3: the list {listed:?}")
    })
}

/// Sections 5.5, 6.
pub fn release() -> Result<(), String> {
    let mut t = level_state()?;
    spawn_zone(&mut t, "ce_script_zone", 1, "script", Some(restrictor(3)))?;
    spawn_zone(&mut t, "ce_smart_zone", 2, "smart", Some(restrictor(0)))?;
    add_object(&mut t, 3, [0.0; 3])?;
    run(
        &mut t.s,
        "5.5",
        r#"
obj(1):set_callback(callback.zone_exit, function(z, o) binders.note("exit", z:id(), o:id()) end)
"#,
    )?;
    t.s.scheduled_update(1, 10).map_err(|e| e.to_string())?;
    run(&mut t.s, "5.5", "binders.taken()")?;
    if let Some(o) = t.objects.borrow_mut().get_mut(3) {
        o.destroying = true;
    }
    t.s.release_destroyed(&[3]).map_err(|e| e.to_string())?;
    run(
        &mut t.s,
        "5.5",
        r#"eq(binders.taken(), "exit 1 3, net_Relcase 2 3",
  "the script zone's own notice, the smart zone's binder's net_Relcase")"#,
    )?;
    let listed = t.objects.borrow().get(1).and_then(|z| z.contacts.clone());
    ensure(listed == Some(Vec::new()), || {
        format!("5.5: the release routine empties the list: {listed:?}")
    })?;
    ensure(t.objects.borrow().restrictors.len() == 1, || {
        "6: the smart zone registered".into()
    })?;
    t.s.release_destroyed(&[2]).map_err(|e| e.to_string())?;
    run(
        &mut t.s,
        "6",
        r#"eq(binders.taken(), "net_Relcase 2 2, net_destroy 2", "the general destroying")"#,
    )?;
    ensure(t.objects.borrow().restrictors.is_empty(), || {
        "6: unregistered as it is destroyed".into()
    })
}
