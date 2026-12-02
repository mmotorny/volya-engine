// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/script-api-script-and-smart-zones.md on every target, one
//! check per section, over zones and binders of a script of our own.

use volya_engine_formats::model::transform;

use super::ensure;
use super::object_binder::{State, client, data, state};
use super::services::run;
use crate::ErrorKind;
use crate::game_object::movement::OpenGround;
use crate::game_object::script_zones::{in_contact, weapon_radius};
use crate::game_object::{
    EngineState, GameObject, GameObjects, ObjectClass, Plane, Restrictor, SpawnData, Visual,
};
use crate::object_factory::{class_id, id_text};

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("2 spawning", spawning),
    ("3, 4 scheduling and update", scheduling),
    ("5.2 candidates", candidates),
    ("5.2 an absent model", absent_model),
    ("5.2 place updates", place_updates),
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

/// The engine's state of a physic object: a model and a collision shape
/// whose spheres have radius 0.5 about its origin, enabled by its
/// spawning.
fn physic_object() -> EngineState {
    EngineState {
        visual: Some(Visual {
            radius: 0.5,
            ..Visual::default()
        }),
        collision: Some(([0.0; 3], 0.5)),
        enabled_at_spawning: Some(true),
        ..EngineState::default()
    }
}

/// Adds a physic object `id` at `at` ([`physic_object`]).
fn add_object(t: &mut State, id: u16, at: [f32; 3]) -> Result<(), String> {
    add(t, id, at, physic_object())
}

/// Adds a physic object `id` at `at` with the engine's `state`.
fn add(t: &mut State, id: u16, at: [f32; 3], state: EngineState) -> Result<(), String> {
    t.objects.borrow_mut().prepare(id, state);
    let class = ObjectClass::Named("CPhysicObject");
    let spawned = t.s.spawn_engine_object(
        class,
        SpawnData {
            placement: transform(at, [0.0; 3]),
            class_id: class_id(b"O_PHYSIC"),
            ..data(id, "unbound")
        },
    );
    spawned.map(drop).map_err(|e| e.to_string())
}

/// An object of class id `id_text` at `at`, of no class scripts name,
/// with model `visual` and collision shape `collision`.
fn object(
    id_text: &[u8],
    at: [f32; 3],
    visual: Option<Visual>,
    collision: Option<([f32; 3], f32)>,
) -> GameObject {
    let mut o = GameObject::new(
        ObjectClass::Unnamed(class_id(id_text)),
        &SpawnData {
            placement: transform(at, [0.0; 3]),
            class_id: class_id(id_text),
            ..data(7, "unbound")
        },
        0,
    );
    o.visual = visual;
    o.collision = collision;
    o
}

fn model(centre: [f32; 3], radius: f32) -> Option<Visual> {
    Some(Visual {
        centre,
        radius,
        ..Visual::default()
    })
}

/// Section 5.2.
pub fn candidates() -> Result<(), String> {
    // Kind value 4: set by an enabling with a collision shape, cleared by
    // a disabling; a new object's is empty.
    let mut o = object(b"O_PHYSIC", [0.0; 3], None, None);
    ensure(o.enabled && !o.kind_value_4, || {
        "new: empty kind word".into()
    })?;
    o.set_enabled(true);
    ensure(!o.kind_value_4, || {
        "enabled without a collision shape".into()
    })?;
    o.collision = Some(([0.0; 3], 0.5));
    ensure(!o.kind_value_4, || {
        "a collision shape alone sets nothing".into()
    })?;
    o.set_enabled(true);
    ensure(o.kind_value_4, || "enabled with a collision shape".into())?;
    o.set_enabled(false);
    ensure(!o.kind_value_4, || "disabled".into())?;

    // The answered spheres (5.4; object-visibility.md 2.2).
    let objects = GameObjects::new();
    let cases = [
        // By default the model's sphere, its centre mapped.
        (
            object(
                b"O_PHYSIC",
                [1.0, 0.0, 0.0],
                model([0.0, 1.0, 0.0], 0.5),
                None,
            ),
            Some(([1.0, 1.0, 0.0], 0.5)),
        ),
        (
            object(b"O_PHYSIC", [1.0, 0.0, 0.0], None, Some(([0.0; 3], 0.5))),
            None,
        ),
        // A human character without a weapon: its model's.
        (
            object(b"AI_STL", [0.0; 3], model([0.0; 3], 1.0), None),
            Some(([0.0; 3], 1.0)),
        ),
        // A restrictor kind: its shape's sphere, with or without a model.
        (
            object(
                b"LVL_CHNG",
                [0.0, 0.0, 5.0],
                model([0.0; 3], 9.0),
                Some(([1.0, 0.0, 0.0], 2.0)),
            ),
            Some(([1.0, 0.0, 5.0], 2.0)),
        ),
        // The further anomaly kind: its position, with its shape's radius.
        (
            object(
                b"ZS_MINCE",
                [0.0, 0.0, 5.0],
                model([0.0; 3], 9.0),
                Some(([1.0, 0.0, 0.0], 2.0)),
            ),
            Some(([0.0, 0.0, 5.0], 2.0)),
        ),
        // A hanging lamp without a model: its position, radius 10⁻⁵.
        (
            object(b"O_HLAMP", [0.0, 3.0, 0.0], None, None),
            Some(([0.0, 3.0, 0.0], 1e-5)),
        ),
        (
            object(b"O_HLAMP", [0.0, 3.0, 0.0], model([0.0; 3], 0.2), None),
            Some(([0.0, 3.0, 0.0], 0.2)),
        ),
    ];
    for (o, expected) in cases {
        let answered = objects.answered_sphere(&o);
        ensure(answered == expected, || {
            format!(
                "5.4: {:?}: {answered:?}",
                String::from_utf8_lossy(&id_text(o.class_id))
            )
        })?;
    }
    // The contact test's sphere without a model: its collision shape's.
    let o = object(
        b"O_PHYSIC",
        [1.0, 0.0, 0.0],
        None,
        Some(([0.0, 0.0, 1.0], 0.5)),
    );
    let sphere = objects.contact_sphere(&o);
    ensure(sphere == Some(([1.0, 0.0, 1.0], 0.5)), || {
        format!("5.4: without a model {sphere:?}")
    })?;
    // A held weapon's model radius: the 38 weapons, not a scope.
    for (id_text, expected) in [
        (&b"W_AK74"[..], 0.7),
        (b"WP_KNIFE", 0.7),
        (b"W_SCOPE", 0.0),
        (b"G_F1", 0.0),
    ] {
        let radius = weapon_radius(&object(id_text, [0.0; 3], model([0.0; 3], 0.7), None));
        ensure(radius == expected, || {
            format!("5.4: {:?} adds {radius}", String::from_utf8_lossy(id_text))
        })?;
    }

    // The candidates in the query's order (5.2.2): object 2 (+x) spawns
    // before object 3 (−x), whose child of the index's root comes first.
    // Object 4 isn't enabled by its spawning, object 5 has no collision
    // shape: no candidates until object 4 is enabled.
    let mut t = state()?;
    spawn_zone(&mut t, "ce_script_zone", 1, "script", Some(restrictor(3)))?;
    add_object(&mut t, 2, [1.0, 0.0, 0.0])?;
    add_object(&mut t, 3, [-1.0, 0.0, 0.0])?;
    let state = EngineState {
        enabled_at_spawning: None,
        ..physic_object()
    };
    add(&mut t, 4, [0.0, 0.0, -1.0], state)?;
    let state = EngineState {
        collision: None,
        ..physic_object()
    };
    add(&mut t, 5, [0.0, 0.0, 1.0], state)?;
    run(
        &mut t.s,
        "5.2",
        r#"
binders.taken()
obj(1):set_callback(callback.zone_enter, function(z, o) binders.note("enter", z:id(), o:id()) end)
"#,
    )?;
    t.s.scheduled_update(1, 10).map_err(|e| e.to_string())?;
    if let Some(o) = t.objects.borrow_mut().get_mut(4) {
        o.set_enabled(true);
    }
    t.s.scheduled_update(1, 10).map_err(|e| e.to_string())?;
    run(
        &mut t.s,
        "5.2",
        r#"eq(binders.taken(), "update 10, enter 1 3, enter 1 2, update 10, enter 1 4",
  "the query's order; kind value 4 only once enabled with a collision shape")"#,
    )
}

/// Section 5.2: an object of a kind that reads its model, without one, is
/// an access violation as it is placed at its spawning; a kind that
/// answers without a model spawns.
pub fn absent_model() -> Result<(), String> {
    let model_less = EngineState {
        visual: None,
        model_less: true,
        ..physic_object()
    };
    let mut t = state()?;
    let spawned = add(&mut t, 2, [0.0; 3], model_less.clone());
    ensure(
        matches!(&spawned, Err(e) if e.contains("access violation")),
        || format!("a physic object without a model: {spawned:?}"),
    )?;
    ensure(t.objects.borrow().get(2).is_none(), || "not spawned".into())?;
    // A model the engine didn't load: not in the index.
    let mut t = state()?;
    let unloaded = EngineState {
        visual: None,
        ..physic_object()
    };
    add(&mut t, 2, [0.0; 3], unloaded)?;
    ensure(t.objects.borrow().index_sphere(2).is_none(), || {
        "an unloaded model: no index entry".into()
    })?;
    // A hanging lamp: its position, radius 10⁻⁵.
    let mut t = state()?;
    t.objects.borrow_mut().prepare(3, model_less);
    let spawned = t.s.spawn_engine_object(
        ObjectClass::Unnamed(class_id(b"O_HLAMP")),
        SpawnData {
            placement: transform([0.0, 3.0, 0.0], [0.0; 3]),
            class_id: class_id(b"O_HLAMP"),
            ..data(3, "unbound")
        },
    );
    spawned.map_err(|e| e.to_string())?;
    let sphere = t.objects.borrow().index_sphere(3);
    ensure(sphere == Some(([0.0, 3.0, 0.0], 1e-5)), || {
        format!("a hanging lamp without a model: {sphere:?}")
    })
}

/// Section 5.2 (object-visibility.md 2.3): places are updated only by the
/// objects' place updates, with their thresholds.
pub fn place_updates() -> Result<(), String> {
    let mut t = state()?;
    add_object(&mut t, 2, [0.0; 3])?;
    let sphere = |t: &State| t.objects.borrow().index_sphere(2);
    let records = |t: &State| {
        (t.objects.borrow().get(2))
            .map(|o| o.recorded_positions.clone())
            .unwrap_or_default()
    };
    // Placed at spawning; moving it changes nothing until an update.
    move_object(&t, 2, [5.0, 0.0, 0.0]);
    ensure(sphere(&t) == Some(([0.0; 3], 0.5)), || {
        format!("only an update moves it: {:?}", sphere(&t))
    })?;
    // Step 1: the first update records the position and updates the place.
    t.objects.borrow_mut().server_time = 100;
    t.objects.borrow_mut().client_updates(0, &mut OpenGround)?;
    ensure(
        sphere(&t) == Some(([5.0, 0.0, 0.0], 0.5)) && records(&t) == [([5.0, 0.0, 0.0], 100)],
        || format!("step 1: {:?} {:?}", sphere(&t), records(&t)),
    )?;
    // Step 3: under the client threshold (0.25), the time only.
    move_object(&t, 2, [5.2, 0.0, 0.0]);
    t.objects.borrow_mut().server_time = 120;
    t.objects.borrow_mut().client_updates(0, &mut OpenGround)?;
    ensure(
        sphere(&t) == Some(([5.0, 0.0, 0.0], 0.5)) && records(&t) == [([5.0, 0.0, 0.0], 120)],
        || format!("step 3: {:?} {:?}", sphere(&t), records(&t)),
    )?;
    // Step 2: over the scheduled update's (0.05).
    t.objects
        .borrow_mut()
        .place_update(2, crate::game_object::script_zones::SCHEDULED_TOLERANCE);
    ensure(
        sphere(&t) == Some(([5.2, 0.0, 0.0], 0.5)) && records(&t).len() == 2,
        || format!("step 2: {:?} {:?}", sphere(&t), records(&t)),
    )?;
    // Step 3: a radius answer at least the threshold from the entry's.
    if let Some(v) = t
        .objects
        .borrow_mut()
        .get_mut(2)
        .and_then(|o| o.visual.as_mut())
    {
        v.radius = 0.75;
    }
    t.objects.borrow_mut().client_updates(0, &mut OpenGround)?;
    ensure(
        sphere(&t) == Some(([5.2, 0.0, 0.0], 0.75)) && records(&t).len() == 2,
        || format!("step 3, the radius: {:?} {:?}", sphere(&t), records(&t)),
    )?;
    // At most 4 positions, the oldest dropped.
    for x in [6.0, 7.0, 8.0, 9.0] {
        move_object(&t, 2, [x, 0.0, 0.0]);
        t.objects.borrow_mut().client_updates(0, &mut OpenGround)?;
    }
    let xs: Vec<f32> = records(&t).iter().map(|(p, _)| p[0]).collect();
    ensure(xs == [6.0, 7.0, 8.0, 9.0], || format!("records {xs:?}"))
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
        o.set_enabled(false);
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
    // A frame: the objects' client updates, then the zone's scheduled
    // update.
    let update = |t: &mut State| {
        t.objects.borrow_mut().client_updates(0, &mut OpenGround)?;
        t.s.scheduled_update(1, 10).map_err(|e| e.to_string())
    };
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
