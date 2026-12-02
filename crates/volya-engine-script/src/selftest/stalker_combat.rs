// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! docs/behavior/stalker-combat.md on every target, one check per section,
//! over the stalker of script API W's checks
//! ([`super::action_planner::state`]): no inventory, so it has no best
//! weapon, and its enemy is whatever object a check names.

use super::action_planner::{STALKER, State, state};
use super::ensure;
use crate::ErrorKind;
use crate::action_planner::WorldState;
use crate::classes::EnginePart;
use crate::game_object::GameObject;
use crate::game_object::senses::Group;
use crate::stalker_planner::combat::rating::members_win;
use crate::stalker_planner::combat::*;
use crate::stalker_planner::{ACTION_COMBAT_PLANNER, ANOMALY};
use volya_engine_core::creature_memory::{Danger, Place, Record, SeenRecord, danger_type};

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The sections' checks, by section.
pub const SECTIONS: &[(&str, Check)] = &[
    ("1.2 panic_threshold", panic_threshold),
    ("2.1 parts", parts),
    ("2.3 start and finish", start_and_finish),
    ("2.5 get_enemy", get_enemy),
    ("3 evaluators", evaluators),
    ("4.1 the comparison", comparison),
    ("4.1 the first renewal", first_renewal),
    ("4.2 panic and the anomaly rule", panic),
    ("5.3 the combat cover", combat_cover),
    ("6.1 make item killing's looks", looks),
    (
        "6.1 make item killing without a chosen enemy",
        item_killing_without_an_enemy,
    ),
    ("6.4 can fire", can_fire),
    ("6.5 the view ray", view_ray_check),
    ("6.11 sudden attack", sudden_attack),
    ("6.13 post-combat wait", post_combat_wait),
    ("6.14 critically wounded", critically_wounded),
    ("7 killing wounded enemies", killing_wounded),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("stalker combat {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The rifle of W's state, which serves as an enemy that sees nothing.
const RIFLE: u16 = 20;
/// The player, spawned by the checks that need it.
const PLAYER: u16 = 0;
/// The group the checks put the stalker in.
const GROUP: (u8, u8, u8) = (1, 2, 3);

/// W's state with the clock at `ms` and the stalker alone in a group.
fn at(ms: u64) -> Result<State, String> {
    let t = state()?;
    t.services.borrow_mut().device.frame(ms, 0.0, false);
    let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
    let mut o = objects.borrow_mut();
    o.senses.groups.insert(
        GROUP,
        Group {
            members: vec![STALKER],
            coordinator: vec![STALKER],
            ..Group::default()
        },
    );
    let c = o.senses.creatures.get_mut(&STALKER).ok_or("no senses")?;
    c.group = Some(GROUP);
    drop(o);
    Ok(t)
}

fn with_objects<R>(
    t: &State,
    f: impl FnOnce(&mut crate::game_object::GameObjects) -> R,
) -> Result<R, String> {
    let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
    let mut o = objects.borrow_mut();
    Ok(f(&mut o))
}

fn with_stalker(t: &State, f: impl FnOnce(&mut GameObject)) -> Result<(), String> {
    with_objects(t, |o| o.get_mut(STALKER).map(f))?.ok_or_else(|| "no stalker".into())
}

/// The stalker's chosen enemy, as its memory update leaves it.
fn choose(t: &State, enemy: Option<u16>, at: u32) -> Result<(), String> {
    with_objects(t, |o| {
        if let Some(c) = o.senses.creatures.get_mut(&STALKER) {
            c.memory.enemy.enemy = enemy;
            if enemy.is_some() {
                c.memory.enemy.last_enemy = enemy;
                c.memory.enemy.last_enemy_time = at;
            }
        }
    })?;
    with_stalker(t, |o| {
        let c = &mut o.stalker.as_mut().unwrap().choices;
        c.enemy = enemy;
        if enemy.is_some() {
            c.enemy_chosen_at = at;
        }
    })
}

/// A seen record of `object` at `position`, not seen now.
fn remember(t: &State, object: u16, position: [f32; 3], time: u32) -> Result<(), String> {
    let record = Record {
        object: Some(object),
        level_time: time,
        last_level_time: time,
        enabled: true,
        object_place: Place {
            vertex: 7,
            position,
        },
        own_place: Place::NONE,
        squad: u32::MAX,
    };
    with_objects(t, |o| {
        let g = o.senses.groups.get_mut(&GROUP).unwrap();
        g.memory.seen.push(SeenRecord { record, visible: 0 });
    })
}

fn root_of(t: &State) -> Result<EnginePart, String> {
    t.s.motivation_manager(STALKER)
        .ok_or_else(|| "no root".into())
}

/// The root's inner planner of action `id`.
fn inner(t: &State, planner: EnginePart, id: u32) -> Result<EnginePart, String> {
    t.s.with_planner(planner, |p| {
        p.actions.iter().find(|a| a.id == id).map(|a| a.object)
    })
    .flatten()
    .ok_or_else(|| format!("no action {id}"))
}

fn combat(t: &State) -> Result<EnginePart, String> {
    inner(t, root_of(t)?, ACTION_COMBAT_PLANNER)
}

/// A planner's current action, plan and stored set.
type Seen = (Option<u32>, Vec<u32>, Vec<(u32, bool)>);

fn seen(t: &State, planner: EnginePart) -> Result<Seen, String> {
    t.s.with_planner(planner, |p| {
        (p.current_action_id(), p.plan.clone(), p.storage.pairs())
    })
    .ok_or_else(|| "not a planner".into())
}

fn update(t: &mut State) -> Result<(), crate::Error> {
    t.s.update_motivation_manager(STALKER)
}

fn evaluate(t: &mut State, id: u32) -> Result<Result<bool, String>, String> {
    let code = format!(
        "return obj(10):motivation_action_manager():action({ACTION_COMBAT_PLANNER}):evaluator({id}):evaluate()"
    );
    match t.s.exec("=evaluate", code.as_bytes()) {
        Ok(v) => Ok(Ok(matches!(v.first(), Some(crate::Value::Boolean(true))))),
        Err(e) if e.kind == ErrorKind::Runtime => Ok(Err(e.message)),
        Err(e) => Err(e.message),
    }
}

/// 1.2: the section's key, replaced by the character's value of at least
/// 10⁻⁷ in size; a section without the key fails to load.
fn panic_threshold() -> Result<(), String> {
    let t = at(10_000)?;
    let system = volya_engine_formats::ltx::parse(
        "[stalker]\r\npanic_threshold = 0.25\r\n[other]\r\n".as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    let read = |character: f32, section: &[u8]| -> Result<Result<f32, String>, String> {
        let mut out = None;
        with_stalker(&t, |o| {
            o.section = Some(section.to_vec());
            o.movement.stalker = None;
            o.stalker.as_mut().unwrap().character_panic_threshold = character;
            out = Some(
                crate::game_object::movement::load(o, Some(&system))
                    .map(|()| o.stalker.as_ref().unwrap().panic_threshold),
            );
        })?;
        out.ok_or_else(|| "not read".into())
    };
    ensure(read(0.0, b"stalker")? == Ok(0.25), || {
        "the section's".into()
    })?;
    ensure(read(1e-8, b"stalker")? == Ok(0.25), || {
        "a tiny character's".into()
    })?;
    ensure(read(0.1, b"stalker")? == Ok(0.1), || {
        "the character's".into()
    })?;
    let missing = read(0.1, b"other")?;
    ensure(
        matches!(&missing, Err(e) if e.contains("panic_threshold")),
        || format!("missing: {missing:?}"),
    )
}

/// 2.1: the evaluators, actions, weights, stored set and the inner planner.
fn parts() -> Result<(), String> {
    let t = at(10_000)?;
    let c = combat(&t)?;
    let (evaluators, actions, weights) =
        t.s.with_planner(c, |p| {
            (
                p.evaluators.iter().map(|e| e.0).collect::<Vec<_>>(),
                p.actions.iter().map(|a| a.id).collect::<Vec<_>>(),
                (p.actions.iter())
                    .map(|a| (a.id, a.action.borrow().weight))
                    .filter(|w| w.1 != 1)
                    .collect::<Vec<_>>(),
            )
        })
        .ok_or("not a planner")?;
    let want = [
        7, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 25, 28, 29, 30, 33, 36,
    ];
    ensure(evaluators == want, || format!("evaluators {evaluators:?}"))?;
    let want = [
        12, 14, 17, 18, 19, 20, 21, 22, 23, 25, 26, 27, 28, 29, 33, 34, 35, 36, 37,
    ];
    ensure(actions == want, || format!("actions {actions:?}"))?;
    ensure(weights == [(20, 100)], || format!("weights {weights:?}"))?;
    let (_, _, stored) = seen(&t, c)?;
    let want = [
        (18, false),
        (19, false),
        (20, false),
        (21, false),
        (22, true),
        (24, true),
        (33, false),
        (29, false),
    ];
    ensure(stored == want, || format!("stored {stored:?}"))?;
    let goal = t.s.with_planner(c, |p| p.goal.clone()).ok_or("goal")?;
    let want = WorldState::of(&[crate::action_planner::WorldProperty::new(7, false)]);
    ensure(goal.same(&want), || "goal".into())?;
    // 7.1.
    let k = inner(&t, c, KILL_WOUNDED_ENEMY)?;
    let (evaluators, actions, stored) =
        t.s.with_planner(k, |p| {
            (
                p.evaluators.iter().map(|e| e.0).collect::<Vec<_>>(),
                p.actions.iter().map(|a| a.id).collect::<Vec<_>>(),
                p.storage.pairs(),
            )
        })
        .ok_or("not a planner")?;
    ensure(evaluators == [7, 26, 27, 31, 32], || {
        format!("7.1 evaluators {evaluators:?}")
    })?;
    ensure(actions == [30, 31, 32, 33, 38], || {
        format!("7.1 actions {actions:?}")
    })?;
    ensure(stored == [(27, false)], || format!("7.1 stored {stored:?}"))
}

/// 2.3: the start stores the defaults and the suddenness, sets the combat
/// mark and joins the combat set; the finish, when the root leaves the
/// combat planner, pauses the danger choice, leaves the set and clears the
/// mark.
fn start_and_finish() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    update(&mut t).map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.0 == Some(ACTION_COMBAT_PLANNER), || {
        format!("root {root:?}")
    })?;
    let c = combat(&t)?;
    let (current, plan, stored) = seen(&t, c)?;
    // The rifle doesn't see the stalker: a sudden attack.
    ensure(
        current == Some(SUDDEN_ATTACK) && plan == [SUDDEN_ATTACK],
        || format!("plan {plan:?}, runs {current:?}"),
    )?;
    ensure(stored.contains(&(USE_SUDDENNESS, true)), || {
        format!("stored {stored:?}")
    })?;
    let (mark, set) = with_objects(&t, |o| {
        (
            o.get(STALKER)
                .and_then(|x| x.stalker.as_ref())
                .is_some_and(|s| s.combat_mark),
            o.senses.groups[&GROUP].combat.clone(),
        )
    })?;
    ensure(mark && set == [STALKER], || {
        format!("mark {mark}, set {set:?}")
    })?;
    // Another combat member: suddenness off at the next start.
    // The enemy gone for 3 s: the root's life planner.
    choose(&t, None, 0)?;
    t.services.borrow_mut().device.frame(13_000, 0.0, false);
    update(&mut t).map_err(|e| e.message)?;
    let root = seen(&t, root_of(&t)?)?;
    ensure(root.0 == Some(57), || format!("then root {root:?}"))?;
    let (mark, set, line) = with_objects(&t, |o| {
        (
            o.get(STALKER)
                .and_then(|x| x.stalker.as_ref())
                .is_some_and(|s| s.combat_mark),
            o.senses.groups[&GROUP].combat.clone(),
            o.senses.creatures[&STALKER].memory.danger.time_line,
        )
    })?;
    ensure(!mark && set.is_empty() && line == 16_000, || {
        format!("finished: mark {mark}, set {set:?}, time line {line}")
    })?;
    // A later start with another member in the combat set: no suddenness.
    with_objects(&t, |o| {
        o.senses.groups.get_mut(&GROUP).unwrap().combat.push(99)
    })?;
    // The retreat's search (6.9) over the level's 3 × 3 grid, whose
    // vertex 0 at (0, 0, 0) is a cover point: from (1.4, 0, 1.4), away
    // from the rifle's record at (3, 0, 3).
    with_objects(&t, |o| o.level_graph = Some(super::level::grid()))?;
    with_stalker(&t, |o| o.placement[3] = [1.4, 0.0, 1.4, 1.0])?;
    remember(&t, RIFLE, [3.0, 0.0, 3.0], 12_000)?;
    choose(&t, Some(RIFLE), 13_000)?;
    update(&mut t).map_err(|e| e.message)?;
    let (_, plan, stored) = seen(&t, c)?;
    ensure(stored.contains(&(USE_SUDDENNESS, false)), || {
        format!("second start stored {stored:?}")
    })?;
    // Without a weapon or anything to take, only the retreat reaches no
    // enemy; the post-combat wait follows.
    ensure(plan == [RETREAT_FROM_ENEMY, POST_COMBAT_WAIT], || {
        format!("second plan {plan:?}")
    })?;
    let (to, cover) = with_objects(&t, |o| {
        let x = o.get(STALKER).unwrap();
        let to = (x.movement.stalker.as_ref()).and_then(|p| p.request.dest_level_vertex);
        let cover = x.stalker.as_ref().and_then(|s| s.coordinator_cover);
        (to, cover.map(|c| c.level_vertex))
    })?;
    ensure(to == Some(0) && cover == Some(0), || {
        format!("the retreat goes to {to:?}, holding {cover:?}")
    })
}

/// 3: the evaluators' rules.
fn evaluators() -> Result<(), String> {
    let mut t = at(10_000)?;
    // 3.1: 7 keeps 3 s after the last enemy, 23 doesn't.
    choose(&t, None, 8_000)?;
    with_stalker(&t, |o| {
        o.stalker.as_mut().unwrap().choices.enemy_chosen_at = 8_000
    })?;
    for (id, want) in [(ENEMY, true), (PURE_ENEMY, false), (SEE_ENEMY, false)] {
        let got = evaluate(&mut t, id)?;
        ensure(got == Ok(want), || format!("3.1 evaluator {id}: {got:?}"))?;
    }
    // 3.3: no inventory, no weapon; 13 and 14 false.
    choose(&t, Some(RIFLE), 10_000)?;
    for id in [
        ITEM_TO_KILL,
        ITEM_CAN_KILL,
        FOUND_ITEM_TO_KILL,
        FOUND_AMMO,
        READY_TO_KILL,
        READY_TO_DETOUR,
    ] {
        let got = evaluate(&mut t, id)?;
        ensure(got == Ok(false), || format!("3.3 evaluator {id}: {got:?}"))?;
    }
    // 3.2: a rifle sees nothing.
    let got = evaluate(&mut t, ENEMY_SEES_ME)?;
    ensure(got == Ok(false), || format!("16: {got:?}"))?;
    // 3.2: the player sees the stalker by its sight watcher's records.
    t.s.spawn_engine_object(
        crate::game_object::ObjectClass::Player,
        super::game_object::data(PLAYER, "actor", "actor", "O_ACTOR"),
    )
    .map_err(|e| e.to_string())?;
    choose(&t, Some(PLAYER), 10_000)?;
    let got = evaluate(&mut t, ENEMY_SEES_ME)?;
    ensure(got == Ok(false), || {
        format!("16, the player not seeing: {got:?}")
    })?;
    with_objects(&t, |o| {
        let w = o.senses.watchers.get_mut(&PLAYER).unwrap();
        let bit = crate::game_object::senses::WATCHER_BIT;
        w.seen
            .record_seen(STALKER, bit, 32, 10_000, Place::NONE, Place::NONE);
    })?;
    let got = evaluate(&mut t, ENEMY_SEES_ME)?;
    ensure(got == Ok(true), || {
        format!("16, the player seeing: {got:?}")
    })?;
    choose(&t, Some(RIFLE), 10_000)?;
    // 3.4: a grenade danger whose explosive exists.
    let grenade = Danger {
        object: Some(RIFLE),
        dependent: Some(RIFLE),
        position: [0.0; 3],
        time: 9_000,
        danger_type: danger_type::GRENADE,
        perceive_type: 0,
    };
    for (dependent, want) in [(Some(RIFLE), true), (Some(999), false)] {
        with_objects(&t, |o| {
            let c = o.senses.creatures.get_mut(&STALKER).unwrap();
            c.memory.danger.chosen = Some(Danger {
                dependent,
                ..grenade
            });
        })?;
        let got = evaluate(&mut t, GRENADE_TO_EXPLODE)?;
        ensure(got == Ok(want), || {
            format!("36 with {dependent:?}: {got:?}")
        })?;
    }
    // 3.4: a wounded stalker (the stalker itself serves) is accessible
    // without a level graph.
    choose(&t, Some(STALKER), 10_000)?;
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().wounded = true)?;
    let got = evaluate(&mut t, ENEMY_WOUNDED)?;
    ensure(got == Ok(true), || format!("25: {got:?}"))?;
    // 3.4: the critical-wound mark without the root's 29 is cleared.
    with_stalker(&t, |o| {
        o.fighter.as_mut().unwrap().critically_wounded = true
    })?;
    let got = evaluate(&mut t, ENEMY_CRITICALLY_WOUNDED)?;
    let mark = with_objects(&t, |o| {
        o.get(STALKER)
            .unwrap()
            .fighter
            .as_ref()
            .unwrap()
            .critically_wounded
    })?;
    ensure(got == Ok(false) && !mark, || {
        format!("30 unstored: {got:?}, mark {mark}")
    })?;
    let root = (t.s.with_planner(root_of(&t)?, |p| p.storage.clone())).ok_or("root")?;
    root.set(CRITICALLY_WOUNDED, true);
    with_stalker(&t, |o| {
        o.fighter.as_mut().unwrap().critically_wounded = true
    })?;
    let got = evaluate(&mut t, ENEMY_CRITICALLY_WOUNDED)?;
    ensure(got == Ok(true), || format!("30: {got:?}"))?;
    // 3.5: 29 and 33 read from the root's set.
    let got = evaluate(&mut t, CRITICALLY_WOUNDED)?;
    ensure(got == Ok(true), || format!("29: {got:?}"))
}

/// 4.1: the comparison as written.
fn comparison() -> Result<(), String> {
    let living = |x: Option<u16>| x.is_some_and(|x| x != 0);
    let run = |members: &[u16], enemies: &[u16], t: f32, values: &[(u16, u16, f32)]| {
        let members: Vec<Option<u16>> = members.iter().copied().map(Some).collect();
        let enemies: Vec<Option<u16>> = enemies.iter().copied().map(Some).collect();
        let mut v = |a: u16, b: u16| {
            Ok((values.iter())
                .find(|x| x.0 == a && x.1 == b)
                .map_or(0.0, |x| x.2))
        };
        members_win(&members, &enemies, t, &mut v, &living)
    };
    type Case<'a> = (&'a [u16], &'a [u16], f32, &'a [(u16, u16, f32)], bool);
    let cases: [Case; 6] = [
        // No members: they win only without enemies.
        (&[], &[], 0.0, &[], true),
        (&[], &[5], 0.0, &[], false),
        // T = 0: one member scoring above 0 wins.
        (&[1], &[5], 0.0, &[(1, 5, 0.3)], true),
        // Every member scores 0: they lose.
        (&[1, 2], &[5], 0.0, &[], false),
        // A dead enemy is beaten.
        (&[1], &[0], 0.0, &[], true),
        // T = 0.5: 0.6 × 0.6 < 0.5 against two enemies: the next member,
        // none, so they lose.
        (&[1], &[5, 6], 0.5, &[(1, 5, 0.6), (1, 6, 0.6)], false),
    ];
    for (members, enemies, t, values, want) in cases {
        let got = run(members, enemies, t, values)?;
        ensure(got == want, || {
            format!("{members:?} against {enemies:?} at {t}: {got}")
        })?;
    }
    Ok(())
}

/// 4.2: panic is a rating other than 0; with no enemies the members win,
/// so no panic, and the root's anomaly rule holds in an anomaly with an
/// enemy; the rating is kept 2 s.
fn panic() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    let got = evaluate(&mut t, PANIC)?;
    ensure(got == Ok(false), || format!("17: {got:?}"))?;
    let kept = with_objects(&t, |o| o.senses.groups[&GROUP].rating)?;
    ensure(kept == (10_000, 0), || format!("kept {kept:?}"))?;
    with_objects(&t, |o| {
        o.senses.groups.get_mut(&GROUP).unwrap().rating = (9_000, 4)
    })?;
    let got = evaluate(&mut t, PANIC)?;
    ensure(got == Ok(true), || format!("kept 4: {got:?}"))?;
    let storage = (t.s.with_planner(root_of(&t)?, |p| p.storage.clone())).ok_or("root")?;
    storage.set(ANOMALY, true);
    let code = b"return obj(10):motivation_action_manager():evaluator(42):evaluate()";
    let got = t.s.exec("=anomaly", code).map_err(|e| e.message)?;
    ensure(
        matches!(got.first(), Some(crate::Value::Boolean(false))),
        || format!("anomaly with a rating of 4: {got:?}"),
    )
}

/// 4.1: a group's kept time and rating are 0 when its entry is made, so
/// before 2,000 ms the rating is 0 without a renewal; the first ask at
/// 2,000 ms renews it.
fn first_renewal() -> Result<(), String> {
    let mut t = at(1_000)?;
    choose(&t, Some(RIFLE), 1_000)?;
    let got = evaluate(&mut t, PANIC)?;
    let kept = with_objects(&t, |o| o.senses.groups[&GROUP].rating)?;
    ensure(got == Ok(false) && kept == (0, 0), || {
        format!("at 1,000 ms: {got:?}, kept {kept:?}")
    })?;
    t.services.borrow_mut().device.frame(2_000, 0.0, false);
    let got = evaluate(&mut t, PANIC)?;
    let kept = with_objects(&t, |o| o.senses.groups[&GROUP].rating)?;
    ensure(got == Ok(false) && kept == (2_000, 0), || {
        format!("at 2,000 ms: {got:?}, kept {kept:?}")
    })
}

/// 2.5: `get_enemy()` on a stalker is nil, also with a chosen enemy.
fn get_enemy() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    let got =
        t.s.exec(
            "=get_enemy",
            b"return obj(10):get_enemy(), obj(10):best_enemy() ~= nil",
        )
        .map_err(|e| e.message)?;
    ensure(
        matches!(
            got.as_slice(),
            [crate::Value::Nil, crate::Value::Boolean(true)]
        ),
        || format!("{got:?}"),
    )
}

/// 5.3: hiding from a grenade refreshes the combat cover against the
/// danger; without a level graph there is no cover point, so it crouches
/// where it is.
fn combat_cover() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    with_objects(&t, |o| {
        let c = o.senses.creatures.get_mut(&STALKER).unwrap();
        c.memory.danger.chosen = Some(Danger {
            object: Some(RIFLE),
            dependent: Some(RIFLE),
            position: [3.0, 0.0, 4.0],
            time: 9_000,
            danger_type: danger_type::GRENADE,
            perceive_type: 0,
        });
    })?;
    update(&mut t).map_err(|e| e.message)?;
    let cover = with_objects(&t, |o| {
        let s = o.get(STALKER).and_then(|x| x.stalker.as_ref()).unwrap();
        s.combat_cover.clone()
    })?;
    ensure(cover.valid && cover.cover.is_none(), || {
        format!("{cover:?}")
    })?;
    let (current, _, stored) = seen(&t, combat(&t)?)?;
    ensure(
        current == Some(HIDE_FROM_GRENADE) && stored.contains(&(USE_SUDDENNESS, false)),
        || format!("runs {current:?}, stored {stored:?}"),
    )
}

/// 6.1: the current look of two of weight 1 changes at every choice but
/// one with the draw 32,767; one look is always current; the list empty
/// gives nothing.
fn looks() -> Result<(), String> {
    use crate::game_object::movement::{Look, Looks, SightRequest};
    let look = |sight_type: i32| Look {
        request: SightRequest {
            sight_type,
            ..SightRequest::default()
        },
        weight: 1.0,
        kept_ms: 3_000,
    };
    let mut looks = Looks::default();
    ensure(looks.choose(|| 0).is_none(), || "an empty list".into())?;
    looks.fill(vec![look(1), look(3)]);
    let mut got = Vec::new();
    for r in [0, 16_000, 32_767, 32_766] {
        got.push(looks.choose(|| r).map(|q| q.sight_type));
    }
    ensure(got == [Some(3), Some(1), Some(1), Some(3)], || {
        format!("two looks: {got:?}")
    })?;
    looks.fill(vec![look(4)]);
    let mut drawn = false;
    let one = looks.choose(|| {
        drawn = true;
        0
    });
    ensure(
        one.as_ref().map(|q| q.sight_type) == Some(4) && !drawn,
        || format!("one look: {one:?}, drawn {drawn}"),
    )
}

/// Runs `method` of the combat planner's action `id` through the scripts.
fn run_action(t: &mut State, id: u32, method: &str) -> Result<(), crate::Error> {
    let code = format!(
        "obj(10):motivation_action_manager():action({ACTION_COMBAT_PLANNER}):action({id}):{method}()"
    );
    t.s.exec("=action", code.as_bytes()).map(|_| ())
}

/// 6.1: without a chosen enemy (the enemy rule still counting the last
/// one), make item killing's start reads the enemy's position through a
/// null reference: an access violation, fatal.
fn item_killing_without_an_enemy() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, None, 8_000)?;
    let got = run_action(&mut t, MAKE_ITEM_KILLING, "initialize");
    ensure(matches!(&got, Err(e) if e.kind == ErrorKind::Fatal), || {
        format!("{got:?}")
    })?;
    let log = t.services.borrow().console.log().join("\n");
    ensure(log.contains("access violation"), || {
        format!("no access violation in the log:\n{log}")
    })?;
    // The state is stopped.
    let after = t.s.exec("=after", b"return 1");
    ensure(after.is_err(), || format!("after: {after:?}"))
}

/// 6.4: an enemy not seen now, seen within 10,000 ms, with no best weapon
/// (the stalker has no inventory): can fire fails, so take cover aims by
/// distance (action 11) rather than firing.
fn can_fire() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    let here = with_objects(&t, |o| {
        let p = o.get(STALKER).unwrap().placement[3];
        [p[0], p[1], p[2]]
    })?;
    with_objects(&t, |o| {
        let r = o.get_mut(RIFLE).unwrap();
        r.placement[3] = [here[0] + 5.0, here[1], here[2], 1.0];
    })?;
    remember(&t, RIFLE, [here[0] + 5.0, here[1], here[2]], 9_000)?;
    run_action(&mut t, TAKE_COVER, "execute").map_err(|e| e.message)?;
    let item = with_objects(&t, |o| {
        let x = o.get(STALKER).unwrap();
        x.movement.stalker.as_ref().unwrap().object_target.clone()
    })?;
    ensure(item.is_some_and(|i| i.action == 11), || {
        "no aim by distance".into()
    })
}

/// A ray: its start, direction and length.
type Ray = ([f32; 3], [f32; 3], f32);

/// A level whose static mesh is hit at `hit` m, recording the rays.
struct RayLevel {
    hit: Option<f32>,
    rays: std::cell::RefCell<Vec<Ray>>,
}

impl crate::game_object::physics::LevelQueries for RayLevel {
    fn explosion_normal(&self, _: [f32; 3]) -> Option<[f32; 3]> {
        None
    }
    fn ray_blocked(&self, _: [f32; 3], _: [f32; 3]) -> bool {
        false
    }
    fn distance_below(&self, _: [f32; 3], _: f32) -> Option<f32> {
        None
    }
    fn level_box_top(&self) -> f32 {
        0.0
    }
    fn patrol_point(&self, _: &[u8], _: u32) -> Option<[f32; 3]> {
        None
    }
    fn static_ray(&self, from: [f32; 3], dir: [f32; 3], length: f32) -> Option<f32> {
        self.rays.borrow_mut().push((from, dir, length));
        self.hit
    }
}

/// 6.5: the view ray is the static mesh's ray query from the sight eye
/// along the head's direction over 10 m: the hit's distance, 100 without
/// one or without a level.
fn view_ray_check() -> Result<(), String> {
    let t = at(10_000)?;
    with_stalker(&t, |o| {
        let head = &mut o.movement.stalker.as_mut().unwrap().movement.head;
        head.heading = std::f32::consts::FRAC_PI_2;
        head.pitch = 0.0;
    })?;
    for hit in [Some(2.5), None] {
        let level = RayLevel {
            hit,
            rays: Default::default(),
        };
        let got = with_objects(&t, |o| view_ray(o, Some(&level), STALKER))??;
        ensure(got == hit.unwrap_or(100.0), || {
            format!("hit {hit:?}: {got}")
        })?;
        let rays = level.rays.borrow();
        let ok = matches!(rays.as_slice(), [(_, d, l)]
            if *l == 10.0 && (d[0] - 1.0).abs() < 1e-6 && d[1].abs() < 1e-6 && d[2].abs() < 1e-6);
        ensure(ok, || format!("rays {rays:?}"))?;
    }
    let got = with_objects(&t, |o| view_ray(o, None, STALKER))??;
    ensure(got == 100.0, || format!("no level: {got}"))
}

/// 6.11: the body and movement by the distance to the record, the sight
/// at the record's position while the enemy isn't seen, the destination
/// the record's vertex, aim by distance at the start (5.2: the stalker's
/// section's keys for no best weapon).
fn sudden_attack() -> Result<(), String> {
    for (x, want) in [(20.0, (1, 1)), (10.0, (1, 0)), (6.0, (0, 1)), (2.0, (0, 1))] {
        let mut t = at(10_000)?;
        with_objects(&t, |o| {
            o.get_mut(RIFLE).unwrap().placement[3] = [x, 0.0, 0.0, 1.0]
        })?;
        remember(&t, RIFLE, [x, 0.0, 0.0], 9_000)?;
        choose(&t, Some(RIFLE), 10_000)?;
        update(&mut t).map_err(|e| e.message)?;
        let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
        let o = objects.borrow();
        let s = o
            .get(STALKER)
            .and_then(|o| o.movement.stalker.as_ref())
            .ok_or("no movement")?;
        let r = &s.request;
        let got = (r.target.body_state, r.target.movement_type);
        ensure(got == want, || {
            format!("at {x} m: body and movement {got:?}")
        })?;
        ensure(
            s.sight.sight_type == 3 && s.sight.vector == Some([x, 0.0, 0.0]),
            || format!("at {x} m: sight {:?}", s.sight),
        )?;
        ensure(
            r.dest_level_vertex == Some(7) && r.target.path_type == 1,
            || format!("at {x} m: destination {:?}", r.dest_level_vertex),
        )?;
        let target = s.object_target.clone().ok_or("no item request")?;
        let want = if x > 15.0 {
            ((4, 6), (500, 750))
        } else {
            ((4, 10), (300, 500))
        };
        ensure(
            target.action == 11
                && target.object.is_none()
                && (target.queue, target.intervals) == want,
            || format!("at {x} m: item {target:?}"),
        )?;
    }
    Ok(())
}

/// 6.13: for 3 s after the enemy is lost (without the suddenness, whose
/// attack would come first) the post-combat wait stands.
fn post_combat_wait() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    update(&mut t).map_err(|e| e.message)?;
    let own = (t.s.with_planner(combat(&t)?, |p| p.storage.clone())).ok_or("combat")?;
    own.set(USE_SUDDENNESS, false);
    choose(&t, None, 0)?;
    with_stalker(&t, |o| {
        o.movement
            .stalker
            .as_mut()
            .unwrap()
            .request
            .target
            .movement_type = 1
    })?;
    t.services.borrow_mut().device.frame(11_000, 0.0, false);
    update(&mut t).map_err(|e| e.message)?;
    let (current, _, _) = seen(&t, combat(&t)?)?;
    let moving = with_objects(&t, |o| {
        o.get(STALKER)
            .unwrap()
            .movement
            .stalker
            .as_ref()
            .unwrap()
            .request
            .target
            .movement_type
    })?;
    ensure(current == Some(POST_COMBAT_WAIT) && moving == 2, || {
        format!("runs {current:?}, movement {moving}")
    })
}

/// 6.14: a critical wound stored at the root.
fn critically_wounded() -> Result<(), String> {
    let mut t = at(10_000)?;
    choose(&t, Some(RIFLE), 10_000)?;
    let root = (t.s.with_planner(root_of(&t)?, |p| p.storage.clone())).ok_or("root")?;
    root.set(CRITICALLY_WOUNDED, true);
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().in_cover = true)?;
    update(&mut t).map_err(|e| e.message)?;
    let (current, _, _) = seen(&t, combat(&t)?)?;
    let (sight, item, in_cover) = with_objects(&t, |o| {
        let x = o.get(STALKER).unwrap();
        let s = x.movement.stalker.as_ref().unwrap();
        (
            s.sight.clone(),
            s.object_target.clone(),
            x.stalker.as_ref().unwrap().in_cover,
        )
    })?;
    ensure(current == Some(CRITICALLY_WOUNDED_ACTION), || {
        format!("runs {current:?}")
    })?;
    ensure(
        sight.sight_type == 0 && sight.a && sight.b && !in_cover,
        || format!("sight {sight:?}, in cover {in_cover}"),
    )?;
    ensure(
        item.is_some_and(|i| i.action == 8 && i.object.is_none()),
        || "the idle request".into(),
    )
}

/// 7: the inner planner reads the coordinator's wounded list.
fn killing_wounded() -> Result<(), String> {
    let mut t = at(10_000)?;
    // The stalker itself serves as a wounded stalker enemy.
    choose(&t, Some(STALKER), 10_000)?;
    with_stalker(&t, |o| o.stalker.as_mut().unwrap().wounded = true)?;
    let got = update(&mut t);
    ensure(
        matches!(&got, Err(e) if e.message.contains("#1856")),
        || format!("{got:?}"),
    )?;
    let (current, _, stored) = seen(&t, combat(&t)?)?;
    ensure(
        current == Some(KILL_WOUNDED_ENEMY) && stored.contains(&(KILLING_WOUNDED, true)),
        || format!("runs {current:?}, stored {stored:?}"),
    )
}
