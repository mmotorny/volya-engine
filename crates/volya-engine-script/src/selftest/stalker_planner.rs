// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/stalker-planner.md on every target, one check per
//! section, over the stalker of script API W's checks
//! ([`super::action_planner::state`]): no simulation, so its alife
//! planner runs `action_no_alife`.

use super::action_planner::{STALKER, State, state};
use super::ensure;
use crate::ErrorKind;
use crate::action_planner::{NONE, WorldState};
use crate::classes::EnginePart;
use crate::game_object::GameObject;
use crate::game_object::movement::MovementRequest;
use crate::stalker_planner::*;
use volya_engine_core::character::inventory::Place;

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("1 the root", root),
    ("1.2 evaluators", evaluators),
    ("1.3 combat and danger", combat_and_danger),
    ("2.1 death", death),
    ("3.2 the dying drop", dying_drops),
    ("2.2 life without a fight", life),
    ("2.3 anomalies", anomalies),
    ("3.5 get out of anomaly", get_out_of_anomaly),
    ("3.3 gather items", gather_items),
    ("5.2 the think step", think_step),
    ("6 saving", saving),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("stalker planner {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// W's state with the clock at `ms`.
fn at(ms: u64) -> Result<State, String> {
    let t = state()?;
    t.services.borrow_mut().device.frame(ms, 0.0, false);
    Ok(t)
}

fn root_of(t: &State) -> Result<EnginePart, String> {
    t.s.motivation_manager(STALKER)
        .ok_or_else(|| "no root".into())
}

type Conditions = Vec<(u32, Vec<(u32, bool)>, Vec<(u32, bool)>)>;

fn pairs(w: &WorldState) -> Vec<(u32, bool)> {
    w.properties()
        .iter()
        .map(|p| (p.condition, p.value))
        .collect()
}

/// A planner's evaluator ids, its actions' (id, preconditions, effects),
/// its stored set and its current action and plan.
struct Seen {
    evaluators: Vec<u32>,
    actions: Conditions,
    parts: Vec<EnginePart>,
    stored: Vec<(u32, bool)>,
    current: Option<u32>,
    plan: Vec<u32>,
}

fn seen(t: &State, planner: EnginePart) -> Result<Seen, String> {
    t.s.with_planner(planner, |p| Seen {
        evaluators: p.evaluators.iter().map(|e| e.0).collect(),
        actions: (p.actions.iter())
            .map(|a| {
                let a2 = a.action.borrow();
                (a.id, pairs(&a2.preconditions), pairs(&a2.effects))
            })
            .collect(),
        parts: p.actions.iter().map(|a| a.object).collect(),
        stored: p.storage.pairs(),
        current: p.current_action_id(),
        plan: p.plan.clone(),
    })
    .ok_or_else(|| "not a planner".into())
}

/// The inner planner of the root's action `id`.
fn inner(t: &State, id: u32) -> Result<EnginePart, String> {
    let root = seen(t, root_of(t)?)?;
    let at = (root.actions.iter().position(|a| a.0 == id)).ok_or("no such action")?;
    Ok(root.parts[at])
}

fn with_stalker(t: &State, f: impl FnOnce(&mut GameObject)) -> Result<(), String> {
    let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
    let mut o = objects.borrow_mut();
    f(o.get_mut(STALKER).ok_or("no stalker")?);
    Ok(())
}

fn request(t: &State) -> Result<MovementRequest, String> {
    let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
    let o = objects.borrow();
    let o = o.get(STALKER).ok_or("no stalker")?;
    (o.movement.stalker.as_ref())
        .map(|p| p.request.clone())
        .ok_or_else(|| "no movement".into())
}

fn evaluate(t: &mut State, planner: &str, id: u32) -> Result<Result<bool, String>, String> {
    let code = format!("return {planner}:evaluator({id}):evaluate()");
    match t.s.exec("=evaluate", code.as_bytes()) {
        Ok(v) => Ok(Ok(matches!(v.first(), Some(crate::Value::Boolean(true))))),
        Err(e) if e.kind == ErrorKind::Runtime => Ok(Err(e.message)),
        Err(e) => Err(e.message),
    }
}

const ROOT: &str = "obj(10):motivation_action_manager()";

/// 1.1 – 1.3, 2: the root's parts and the inner planners'.
fn root() -> Result<(), String> {
    let t = at(10_000)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.evaluators == [0, 2, 4, 6, 7, 8, 42], || {
        format!("root evaluators {:?}", root.evaluators)
    })?;
    let ids: Vec<u32> = root.actions.iter().map(|a| a.0).collect();
    ensure(ids == [2, 56, 57, 58, 59, 60], || {
        format!("root actions {ids:?}")
    })?;
    let want: Conditions = vec![
        (
            2,
            vec![(0, true), (6, true), (7, false), (8, false), (42, false)],
            vec![(6, false)],
        ),
        (56, vec![(0, false), (2, false)], vec![(2, true)]),
        (
            57,
            vec![
                (0, true),
                (4, false),
                (6, false),
                (7, false),
                (8, false),
                (42, false),
            ],
            vec![(4, true)],
        ),
        (
            58,
            vec![(0, true), (7, true), (42, false)],
            vec![(7, false)],
        ),
        (59, vec![(0, true), (42, true)], vec![(42, false)]),
        (
            60,
            vec![(0, true), (7, false), (8, true), (42, false)],
            vec![(8, false)],
        ),
    ];
    ensure(root.actions == want, || {
        format!("root conditions {:?}", root.actions)
    })?;
    ensure(root.stored == [(42, false)], || {
        format!("root set {:?}", root.stored)
    })?;
    let death = seen(&t, inner(&t, ACTION_DEATH_PLANNER)?)?;
    ensure(death.evaluators == [1, 2], || {
        format!("death evaluators {:?}", death.evaluators)
    })?;
    let want: Conditions = vec![
        (0, vec![(1, true)], vec![(2, true)]),
        (1, vec![(1, false)], vec![(1, true)]),
    ];
    ensure(death.actions == want, || {
        format!("death actions {:?}", death.actions)
    })?;
    ensure(death.stored == [(1, false)], || {
        format!("death set {:?}", death.stored)
    })?;
    let alife = seen(&t, inner(&t, ACTION_ALIFE_PLANNER)?)?;
    ensure(alife.evaluators == [3, 4, 5], || {
        format!("alife evaluators {:?}", alife.evaluators)
    })?;
    let want: Conditions = vec![
        (3, vec![(3, false), (4, false)], vec![(4, true)]),
        (4, vec![(3, true), (5, true)], vec![(5, false)]),
        (5, vec![(3, true), (4, false), (5, false)], vec![(4, true)]),
    ];
    ensure(alife.actions == want, || {
        format!("alife actions {:?}", alife.actions)
    })?;
    let anomaly = seen(&t, inner(&t, ACTION_ANOMALY_PLANNER)?)?;
    ensure(anomaly.evaluators == [42, 43], || {
        format!("anomaly evaluators {:?}", anomaly.evaluators)
    })?;
    let want: Conditions = vec![
        (10, vec![(43, true)], vec![(43, false)]),
        (11, vec![(42, true), (43, false)], vec![(42, false)]),
    ];
    ensure(anomaly.actions == want, || {
        format!("anomaly actions {:?}", anomaly.actions)
    })?;
    ensure(anomaly.stored == [(42, false)], || {
        format!("anomaly set {:?}", anomaly.stored)
    })?;
    for (id, goal) in [(56, (2, true)), (57, (4, true)), (59, (42, false))] {
        let planner = inner(&t, id)?;
        let got = t.s.with_planner(planner, |p| pairs(&p.goal));
        ensure(got == Some(vec![goal]), || {
            format!("planner {id}'s goal {got:?}")
        })?;
    }
    Ok(())
}

/// 1.2: the root's evaluators.
fn evaluators() -> Result<(), String> {
    // Recorded 0 until the choice first has an enemy: true below 3 s.
    for (ms, want) in [(2_999, true), (3_000, false)] {
        let mut t = at(ms)?;
        let got = evaluate(&mut t, ROOT, ENEMY)?;
        ensure(got == Ok(want), || {
            format!("enemy at {ms} ms with no record: {got:?}")
        })?;
    }
    let mut t = at(10_000)?;
    for (id, want) in [
        (0, true),
        (2, false),
        (4, false),
        (6, false),
        (7, false),
        (8, false),
        (42, false),
    ] {
        let got = evaluate(&mut t, ROOT, id)?;
        ensure(got == Ok(want), || format!("evaluator {id}: {got:?}"))?;
    }
    with_stalker(&t, |o| {
        let c = &mut o.stalker.as_mut().unwrap().choices;
        c.enemy_chosen_at = 7_500;
        c.danger = true;
        c.item = Some(20);
    })?;
    for (id, want) in [(7, true), (8, true), (6, true)] {
        let got = evaluate(&mut t, ROOT, id)?;
        ensure(got == Ok(want), || {
            format!("chosen, evaluator {id}: {got:?}")
        })?;
    }
    with_stalker(&t, |o| {
        o.stalker.as_mut().unwrap().choices.enemy_chosen_at = 7_000;
        o.entity.as_mut().unwrap().health = 0.0;
    })?;
    for (id, want) in [(7, false), (0, false)] {
        let got = evaluate(&mut t, ROOT, id)?;
        ensure(got == Ok(want), || {
            format!("3 s on, evaluator {id}: {got:?}")
        })?;
    }
    // The anomaly rule: a stored anomaly without an enemy, then with one.
    let storage = (t.s.with_planner(root_of(&t)?, |p| p.storage.clone())).ok_or("root")?;
    storage.set(ANOMALY, true);
    let got = evaluate(&mut t, ROOT, ANOMALY)?;
    ensure(got == Ok(true), || format!("stored anomaly: {got:?}"))?;
    // With an enemy, the group rating (stalker-combat.md 4.2): no group
    // and no candidates, so the members win and it is 0.
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().choices.enemy = Some(20))?;
    let got = evaluate(&mut t, ROOT, ANOMALY)?;
    ensure(got == Ok(true), || {
        format!("anomaly with an enemy: {got:?}")
    })
}

/// 1.3: the combat planner (stalker-combat.md) runs with an enemy; the
/// danger planner is CH-19's.
fn combat_and_danger() -> Result<(), String> {
    let mut t = at(10_000)?;
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().choices.enemy = Some(20))?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.plan == [58, 57] && root.current == Some(58), || {
        format!("combat: {:?} {:?}", root.plan, root.current)
    })?;
    let mut t = at(10_000)?;
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().choices.danger = true)?;
    let got = t.s.update_motivation_manager(STALKER);
    ensure(
        matches!(&got, Err(e) if e.kind == ErrorKind::Fatal && e.message.contains("#1228")),
        || format!("#1228: {got:?}"),
    )?;
    let plan = seen(&t, root_of(&t)?)?.plan;
    ensure(plan == [60, 57], || format!("#1228's plan {plan:?}"))
}

/// 2.1, 3.2: a dead stalker runs `action_dying`, then `action_dead`.
fn death() -> Result<(), String> {
    let mut t = at(10_000)?;
    with_stalker(&t, |o| o.entity.as_mut().unwrap().health = 0.0)?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.current == Some(56), || {
        format!("root runs {:?}", root.current)
    })?;
    let death = inner(&t, ACTION_DEATH_PLANNER)?;
    let d = seen(&t, death)?;
    ensure(
        d.current == Some(ACTION_DYING) && d.stored == [(1, true)],
        || format!("dying: {:?} {:?}", d.current, d.stored),
    )?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let d = seen(&t, death)?;
    ensure(d.current == Some(ACTION_DEAD), || {
        format!("then {:?}", d.current)
    })?;
    // Each run of `action_dying` disables the movement.
    let enabled = {
        let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
        let o = objects.borrow();
        let o = o.get(STALKER).ok_or("no stalker")?;
        o.movement.fighter.as_ref().and_then(|f| f.movement_enabled)
    };
    ensure(enabled == Some(false), || format!("movement {enabled:?}"))?;
    // With the dying-fire flag set, the firing condition is #1507's.
    let mut t = at(10_000)?;
    with_stalker(&t, |o| {
        o.entity.as_mut().unwrap().health = 0.0;
        o.stalker.as_mut().unwrap().dying_fire = true;
    })?;
    let got = t.s.update_motivation_manager(STALKER);
    ensure(
        matches!(&got, Err(e) if e.message.contains("#1507")),
        || format!("firing: {got:?}"),
    )
}

/// Item sections for [`dying_drops`]: a rifle (the state's, 20) for slot
/// 2, a pistol for slot 1, a bolt for slot 5.
const ITEM_SECTIONS: &str = "[inventory]\r\nmax_weight = 50\r\nmax_belt = 5\r\n\
slot_persistent_1 = true\r\nslot_persistent_2 = false\r\nslot_persistent_3 = false\r\n\
slot_persistent_4 = true\r\nslot_persistent_5 = true\r\nslot_persistent_6 = true\r\n\
slot_persistent_7 = false\r\nslot_persistent_8 = true\r\nslot_persistent_9 = true\r\n\
slot_persistent_10 = true\r\n\
[weapon]\r\ninv_weight = 3\r\nscope_status = 0\r\ngrenade_launcher_status = 0\r\n\
cam_max_angle = 10\r\ncam_relax_speed = 5\r\ncam_max_angle_horz = 20\r\ncam_step_angle_horz = 1\r\ncam_dispersion = 0.15\r\n\
silencer_status = 0\r\n\
[wpn_ak74]:weapon\r\nclass = WP_AK74\r\nslot = 2\r\nammo_mag_size = 30\r\nef_weapon_type = 6\r\n\
[wpn_pm]:weapon\r\nclass = WP_PM\r\nslot = 1\r\nammo_mag_size = 8\r\nef_weapon_type = 5\r\n\
[bolt]\r\nclass = II_BOLT\r\ninv_weight = 0.1\r\nslot = 5\r\n";

const PISTOL: u16 = 21;
const BOLT: u16 = 22;

/// 3.2: when the firing condition doesn't hold, `action_dying` moves every
/// slot item but the active one to the backpack (no event: they stay
/// held), gives the active one the dropped mark, which the inventories'
/// update turns into event 3 the server serves, never touches a bolt, and
/// stores dead = true.
fn dying_drops() -> Result<(), String> {
    use crate::inventory::Event;
    let (mut t, inventories) = dying_with_active(2)?;
    let events = inventories.borrow().events().to_vec();
    ensure(events.is_empty(), || format!("events {events:?}"))?;
    let places = places_of(&inventories)?;
    ensure(
        places
            == [
                Some(Place::Slot(2)),
                Some(Place::Backpack),
                Some(Place::Slot(5)),
            ],
        || format!("places {places:?}"),
    )?;
    let marked = [20, PISTOL, BOLT].map(|i| inventories.borrow().marks(i).dropped);
    ensure(marked == [true, false, false], || {
        format!("marked {marked:?}")
    })?;
    t.s.update_inventories(None).map_err(|e| e.message)?;
    let events = inventories.borrow().events().to_vec();
    let want = [Event::Drop {
        holder: STALKER,
        item: 20,
    }];
    ensure(events == want, || {
        format!("events after the update {events:?}")
    })?;
    let served = t.s.serve_inventory_events().map_err(|e| e.message)?;
    ensure(
        matches!(
            served.as_slice(),
            [Event::Dropped {
                holder: STALKER,
                item: 20,
                ..
            }]
        ),
        || format!("served {served:?}"),
    )?;
    let held = [20, PISTOL, BOLT].map(|i| inventories.borrow().holder(i));
    ensure(held == [None, Some(STALKER), Some(STALKER)], || {
        format!("held {held:?}")
    })?;
    // A bolt in the active slot is neither moved nor marked.
    let (_t, inventories) = dying_with_active(5)?;
    let places = places_of(&inventories)?;
    ensure(
        places
            == [
                Some(Place::Backpack),
                Some(Place::Backpack),
                Some(Place::Slot(5)),
            ],
        || format!("bolt active: places {places:?}"),
    )?;
    let marked = [20, PISTOL, BOLT].map(|i| inventories.borrow().marks(i).dropped);
    let events = inventories.borrow().events().to_vec();
    ensure(marked == [false; 3] && events.is_empty(), || {
        format!("bolt active: marked {marked:?}, events {events:?}")
    })
}

/// The places of the rifle, the pistol and the bolt.
fn places_of(inventories: &Shared) -> Result<[Option<Place>; 3], String> {
    let i = inventories.borrow();
    let o = i.owner(STALKER).ok_or("no inventory")?;
    Ok([20, PISTOL, BOLT].map(|id| o.inventory.item(id).map(|i| i.place)))
}

type Shared = std::rc::Rc<std::cell::RefCell<crate::inventory::Inventories>>;

/// W's state with the rifle, the pistol and the bolt in the stalker's
/// slots 2, 1 and 5 and `active` its active slot, after one update of the
/// dead stalker (`action_dying`'s first run, dead = true stored).
fn dying_with_active(active: u8) -> Result<(State, Shared), String> {
    use super::game_object::data;
    use crate::game_object::ObjectClass;
    use crate::object_factory::class_id;
    let mut t = super::action_planner::state_with(ITEM_SECTIONS)?;
    t.services.borrow_mut().device.frame(10_000, 0.0, false);
    t.s.register_inventory().map_err(|e| e.message)?;
    let spawned = [
        (
            ObjectClass::Named("CWeaponPM"),
            data(PISTOL, "", "wpn_pm", "WP_PM"),
        ),
        (
            ObjectClass::Unnamed(class_id(b"II_BOLT")),
            data(BOLT, "", "bolt", "II_BOLT"),
        ),
    ];
    for (class, d) in spawned {
        t.s.spawn_engine_object(class, d)
            .map_err(|e| e.to_string())?;
    }
    for item in [20, PISTOL, BOLT] {
        t.s.take_item(STALKER, item).map_err(|e| e.message)?;
    }
    let inventories = t.s.inventories().map_err(|e| e.message)?;
    {
        let mut i = inventories.borrow_mut();
        let o = i.owner_mut(STALKER).ok_or("no inventory")?;
        let slots = o.inventory.slots;
        ensure(
            slots[1] == Some(PISTOL) && slots[2] == Some(20) && slots[5] == Some(BOLT),
            || format!("slots {slots:?}"),
        )?;
        o.inventory.active_slot = Some(active);
        i.take_events();
    }
    with_stalker(&t, |o| o.entity.as_mut().unwrap().health = 0.0)?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let d = seen(&t, inner(&t, ACTION_DEATH_PLANNER)?)?;
    ensure(
        d.current == Some(ACTION_DYING) && d.stored == [(DEAD, true)],
        || format!("dying: {:?} {:?}", d.current, d.stored),
    )?;
    Ok((t, inventories))
}

/// 2.2, 3.4: no simulation, so `action_no_alife` runs.
fn life() -> Result<(), String> {
    let mut t = at(10_000)?;
    with_stalker(&t, |o| {
        let r = &mut o.movement.stalker.as_mut().unwrap().request;
        r.desired_position_set = true;
        r.desired_direction_set = true;
    })?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.plan == [57] && root.current == Some(57), || {
        format!("root {:?} {:?}", root.plan, root.current)
    })?;
    let alife = seen(&t, inner(&t, ACTION_ALIFE_PLANNER)?)?;
    ensure(alife.current == Some(ACTION_NO_ALIFE), || {
        format!("alife runs {:?}", alife.current)
    })?;
    let r = request(&t)?;
    let want = (false, false, 0, 0, 1, 0, 1);
    let got = (
        r.desired_position_set,
        r.desired_direction_set,
        r.target.path_type,
        r.detail_path_type,
        r.target.body_state,
        r.target.movement_type,
        r.target.mental_state,
    );
    ensure(got == want, || format!("no_alife's targets {got:?}"))?;
    // It keeps running; the death planner is not set up yet.
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let death = seen(&t, inner(&t, ACTION_DEATH_PLANNER)?)?;
    ensure(death.current == Some(NONE), || {
        format!("death {:?}", death.current)
    })
}

/// 2.3, 3.6: anomaly = true stored in both sets (as `get_out_of_anomaly`
/// leaves them) leads the plan with the anomaly planner, whose `anomaly`
/// reads the root's set; `detect_anomaly` runs for 15,000 ms plus a
/// random part (3.4.1: the first draw from 0 gives 0), then stores
/// anomaly = false, which the planner copies into the root's set.
fn anomalies() -> Result<(), String> {
    let mut t = at(10_000)?;
    let root = root_of(&t)?;
    let storage = (t.s.with_planner(root, |p| p.storage.clone())).ok_or("root")?;
    storage.set(ANOMALY, true);
    let planner = inner(&t, ACTION_ANOMALY_PLANNER)?;
    let own = (t.s.with_planner(planner, |p| p.storage.clone())).ok_or("anomaly planner")?;
    own.set(ANOMALY, true);
    for ms in [10_000, 24_999] {
        t.services.borrow_mut().device.frame(ms, 0.0, false);
        t.s.update_motivation_manager(STALKER)
            .map_err(|e| e.message)?;
        let r = seen(&t, root)?;
        let a = seen(&t, planner)?;
        ensure(
            r.current == Some(59) && a.current == Some(DETECT_ANOMALY),
            || format!("at {ms}: {:?} {:?}", r.current, a.current),
        )?;
        ensure(storage.get(ANOMALY) == Some(true), || {
            format!("at {ms}: the root's anomaly")
        })?;
    }
    let drawn = t.services.borrow().random_parts;
    ensure(drawn.0 == 1, || format!("the sequence {drawn:?}"))?;
    t.services.borrow_mut().device.frame(25_000, 0.0, false);
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    ensure(storage.get(ANOMALY) == Some(false), || {
        "the root's anomaly at 25,000 ms".into()
    })?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let r = seen(&t, root)?;
    ensure(r.current == Some(57), || format!("then {:?}", r.current))
}

/// The object id of the zone of 3.5's check.
const ZONE: u16 = 30;

/// 3.5: touching a zone, the stalker runs `get_out_of_anomaly`, which adds
/// the zone to its in-restrictions by id and requests its destination from
/// its own position and vertex (CH-9 2.3, 4.1) on the level's 3 × 3 grid.
fn get_out_of_anomaly() -> Result<(), String> {
    let mut t = at(10_000)?;
    let zone = super::game_object::data(ZONE, "fire", "zone_mosquito_bald", "ZS_MBALD");
    t.s.spawn_engine_object(
        crate::game_object::ObjectClass::Named("CMosquitoBald"),
        zone,
    )
    .map_err(|e| e.to_string())?;
    let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
    objects.borrow_mut().level_graph = Some(super::level::grid());
    with_stalker(&t, |o| {
        o.placement[3] = [0.3, 0.0, 0.2, 1.0];
        o.level_vertex = 0;
        o.stalker.as_mut().unwrap().touching = vec![ZONE];
    })?;
    let fighter = || -> Result<(Vec<u8>, bool), String> {
        let o = objects.borrow();
        let f = (o.get(STALKER).and_then(|x| x.movement.fighter.as_ref())).ok_or("no fighter")?;
        Ok((f.own_in_restrictions.clone(), f.path_outdated))
    };
    // "fire" is not registered: nothing is restricted, so the destination
    // is its vertex and its position.
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let planner = inner(&t, ACTION_ANOMALY_PLANNER)?;
    let a = seen(&t, planner)?;
    ensure(a.current == Some(GET_OUT_OF_ANOMALY), || {
        format!("runs {:?}", a.current)
    })?;
    let (own, outdated) = fighter()?;
    ensure(own == b"fire" && outdated, || {
        format!("in-restrictions {own:?}, path outdated {outdated}")
    })?;
    let r = request(&t)?;
    let p = r.desired_position;
    ensure(
        r.dest_level_vertex == Some(0) && r.desired_position_set && (p[0], p[2]) == (0.3, 0.2),
        || format!("destination {:?} at {p:?}", r.dest_level_vertex),
    )?;
    // Registered over vertex 0's centre: the position is not accessible,
    // the nearest accessible place is.
    {
        let mut o = objects.borrow_mut();
        let shape = super::movement_sight_and_memory::boxed(-0.25, 0.25, -0.25, 0.25);
        o.restrictors.register(ZONE, b"fire".to_vec(), 0, shape);
        let f = (o.get_mut(STALKER).and_then(|x| x.movement.fighter.as_mut())).unwrap();
        f.path_outdated = false;
    }
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let (own, outdated) = fighter()?;
    ensure(own == b"fire" && !outdated, || {
        format!("again: in-restrictions {own:?}, path outdated {outdated}")
    })?;
    let r = request(&t)?;
    let to = r.dest_level_vertex.ok_or("no destination")?;
    let accessible =
        (objects.borrow_mut()).with_restrictions(STALKER, |g, r, _| r.accessible_vertex(g, to));
    ensure(to != 0 && accessible == Some(true), || {
        format!("then destination {to} at {:?}", r.desired_position)
    })
}

/// 3.3: a chosen item leads the plan with gather items.
fn gather_items() -> Result<(), String> {
    let mut t = at(10_000)?;
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().choices.item = Some(20))?;
    let item = {
        let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
        let o = objects.borrow();
        let i = o.get(20).ok_or("no rifle")?;
        (
            i.level_vertex,
            [i.placement[3][0], i.placement[3][1], i.placement[3][2]],
        )
    };
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.plan == [2, 57], || format!("plan {:?}", root.plan))?;
    let r = request(&t)?;
    let got = (
        r.target.path_type,
        r.target.mental_state,
        r.dest_level_vertex,
        r.desired_position,
        r.desired_position_set,
    );
    let want = (1, 0, Some(item.0), item.1, true);
    ensure(got == want, || format!("gather's targets {got:?}"))?;
    // The item gone: the alife planner, the desired position dropped.
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().choices.item = None)?;
    t.s.update_motivation_manager(STALKER)
        .map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.current == Some(57), || {
        format!("then {:?}", root.current)
    })?;
    ensure(!request(&t)?.desired_position_set, || {
        "position dropped".into()
    })
}

/// 5.1 step 3, 5.2: the think step updates the root, unless scripts have
/// taken the stalker over.
fn think_step() -> Result<(), String> {
    let mut t = at(10_000)?;
    with_stalker(&t, |o| o.scripted.as_mut().unwrap().controlled = true)?;
    t.s.think_step(STALKER).map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.current == Some(NONE), || {
        format!("scripted: {:?}", root.current)
    })?;
    with_stalker(&t, |o| o.scripted.as_mut().unwrap().controlled = false)?;
    t.s.think_step(STALKER).map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.current == Some(57), || {
        format!("thinking: {:?}", root.current)
    })
}

/// 6: the root's saved state, its inner planners' in action order, then
/// its stored set.
fn saving() -> Result<(), String> {
    let t = at(10_000)?;
    let saved =
        t.s.save_motivation_manager(STALKER)
            .map_err(|e| e.message)?;
    let pair = |id: u8, v: u8| [1, 0, 0, 0, id, 0, 0, 0, v];
    let empty = [0u8, 0, 0, 0];
    let mut want = Vec::new();
    want.extend(pair(1, 0)); // 56, death
    want.extend(empty); // 57, alife
    // 58, combat (stalker-combat.md 10): its kill-wounded planner's set,
    // then its own.
    want.extend(pair(27, 0));
    want.extend([8, 0, 0, 0]);
    for (id, v) in [
        (18, 0),
        (19, 0),
        (20, 0),
        (21, 0),
        (22, 1),
        (24, 1),
        (33, 0),
        (29, 0),
    ] {
        want.extend([id, 0, 0, 0, v]);
    }
    want.extend(pair(42, 0)); // 59, anomaly
    want.extend(empty); // 60, danger
    want.extend(pair(42, 0)); // the root's
    ensure(saved == want, || format!("saved {saved:?}"))?;
    let mut changed = saved.clone();
    changed[8] = 1;
    let read =
        t.s.load_motivation_manager(STALKER, &changed)
            .map_err(|e| e.message)?;
    ensure(read == changed.len(), || format!("read {read}"))?;
    let death = seen(&t, inner(&t, ACTION_DEATH_PLANNER)?)?;
    ensure(death.stored == [(1, true)], || {
        format!("loaded {:?}", death.stored)
    })?;
    let short = t.s.load_motivation_manager(STALKER, &saved[..10]);
    ensure(short.is_err(), || "a short save".into())
}
