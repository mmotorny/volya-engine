// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The combat planner's actions (docs/behavior/stalker-combat.md 2.1, 6).
//! Every one begins its start with the engine start (stalker-planner.md
//! 3.1, [`super::step`]) and the stalker's sounds stopped, and finishes
//! with stalker-danger.md's common finish (5.1): the sounds stopped and
//! reset and the motion request have no receiver yet (TODO(#1910),
//! TODO(#1129)).

use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::game_object::senses::DangerLocation;

/// How long look out keeps its draw, ms (6.5).
const DRAW_EVERY_MS: u32 = 5_000;

/// What an action measures from its start (SD conventions: the duration).
#[derive(Default)]
struct Timing {
    start: Cell<u32>,
    duration: Cell<u32>,
}

impl Timing {
    fn begin(&self, c: &Combat, duration: u32) {
        self.start.set(c.now());
        self.duration.set(duration);
    }

    fn passed(&self, c: &Combat) -> bool {
        c.now().wrapping_sub(self.start.get()) >= self.duration.get()
    }
}

/// 6.1, get item to kill.
fn get_item_to_kill(c: &Combat, phase: Phase) -> Result<(), String> {
    let to_take = || -> Option<u16> {
        let ctx = c.st.inventory.as_ref()?;
        inventory::weapon_choice(ctx, c.id()).to_take
    };
    match phase {
        Phase::Initialize => {
            c.sight(SIGHT_OBJECT, None, to_take(), (true, false), Some(false))?;
            c.mental(MENTAL_DANGER)
        }
        Phase::Execute => {
            let Some(weapon) = to_take() else {
                return Ok(());
            };
            let place = c.objects(|o| o.get(weapon).map(|x| (x.level_vertex, position(x))));
            if let Some((vertex, at)) = place {
                c.go_to_cover(CoverPoint {
                    position: at,
                    level_vertex: vertex,
                })?;
            }
            c.level_path()?;
            c.keep_body()?;
            c.movement(WALK)?;
            c.idle_with_nothing()
        }
        Phase::Finalize => finish_item(c),
    }
}

/// 6.1's finish of both actions: the sight along the path, flags (0, 0),
/// and the sight's own list of looks emptied.
fn finish_item(c: &Combat) -> Result<(), String> {
    c.sight(SIGHT_PATH, None, None, (false, false), None)?;
    c.parts(|p| p.looks.fill(Vec::new()))
}

/// How long make item killing's looks are kept, ms (6.1).
const LOOK_KEPT_MS: u32 = 3_000;

/// The chosen enemy's own position (not its record's) for look 1 of make
/// item killing (6.1); without a chosen enemy the read goes through a null
/// reference, a fault believed fatal.
fn enemy_position(c: &Combat) -> Result<[f32; 3], String> {
    let Some(enemy) = c.enemy()? else {
        return Err(c
            .st
            .access_violation("make item killing: the chosen enemy's position"));
    };
    c.position_of(enemy)
        .ok_or_else(|| format!("the stalker's combat: the chosen enemy {enemy} is gone"))
}

/// 6.1, make item killing.
fn make_item_killing(c: &Combat, phase: Phase) -> Result<(), String> {
    let ammo = || -> Option<u16> {
        let ctx = c.st.inventory.as_ref()?;
        inventory::weapon_choice(ctx, c.id()).ammo_to_take
    };
    let look = |sight_type: i32, vector: Option<[f32; 3]>| Look {
        request: SightRequest {
            sight_type,
            vector,
            object: None,
            a: false,
            b: false,
            c: None,
        },
        weight: 1.0,
        kept_ms: LOOK_KEPT_MS,
    };
    match phase {
        Phase::Initialize => {
            let at = enemy_position(c)?;
            c.parts(|p| {
                p.looks
                    .fill(vec![look(SIGHT_PATH, None), look(SIGHT_POSITION, Some(at))]);
            })?;
            c.mental(MENTAL_DANGER)
        }
        Phase::Execute => {
            let Some(ammo) = ammo() else {
                return Ok(());
            };
            let place = c.objects(|o| o.get(ammo).map(|x| (x.level_vertex, position(x))));
            if let Some((vertex, at)) = place {
                c.go_to_cover(CoverPoint {
                    position: at,
                    level_vertex: vertex,
                })?;
            }
            c.body(STANDING)?;
            c.movement(WALK)?;
            let at = enemy_position(c)?;
            c.parts(|p| {
                if let Some(l) = p.looks.list.get_mut(1) {
                    l.request.vector = Some(at);
                }
            })?;
            c.idle_with_nothing()
        }
        Phase::Finalize => finish_item(c),
    }
}

/// 6.2, get ready to kill (`detour` false) or to detour; `see_check`
/// keeps the enemy choice's see check while the kill variant runs.
fn get_ready(c: &Combat, phase: Phase, detour: bool, see_check: &Cell<bool>) -> Result<(), String> {
    let id = c.id();
    match phase {
        Phase::Initialize => {
            c.keep_body()?;
            c.level_path()?;
            c.stay()?;
            c.mental(MENTAL_DANGER)?;
            if !detour {
                c.store(&[
                    (IN_COVER, false),
                    (LOOKED_OUT, false),
                    (POSITION_HOLDED, false),
                    (ENEMY_DETOURED, false),
                ]);
                c.objects_mut(|o| {
                    if let Some(s) = o.senses.creatures.get_mut(&id) {
                        see_check.set(s.memory.enemy.see_check);
                        s.memory.enemy.see_check = false;
                    }
                });
            }
            Ok(())
        }
        Phase::Execute => {
            if c.best_weapon()?.is_none() {
                return Ok(());
            }
            let Some(enemy) = c.enemy()? else {
                return Ok(());
            };
            // Step 1.
            let running = c.remaining_at_least(2.0)?;
            c.movement(if running { RUN } else { WALK })?;
            let sight = if running { SIGHT_PATH } else { SIGHT_CURRENT };
            c.sight(sight, None, None, (false, false), None)?;
            c.body(STANDING)?;
            // Step 2.
            let threat = c
                .record(enemy)
                .ok_or("the stalker's combat: the enemy has no record")?;
            match c.refresh_cover(threat.position)? {
                None => {
                    c.st.set_in_cover(true)?;
                    c.movement(STAND)?;
                    c.stay()?;
                }
                Some(cover) => {
                    c.go_to_cover(cover)?;
                    let near = distance(c.my_position()?, cover.position) < 1.0;
                    c.st.set_in_cover(c.path_completed() || near)?;
                }
            }
            // Step 3.
            if detour {
                c.reload_by_distance()?;
            } else {
                c.aim_by_distance()?;
            }
            // Step 4.
            c.request_change()
        }
        Phase::Finalize => {
            if !detour {
                c.objects_mut(|o| {
                    if let Some(s) = o.senses.creatures.get_mut(&id) {
                        s.memory.enemy.see_check = see_check.get();
                    }
                });
            }
            Ok(())
        }
    }
}

/// 6.3, kill enemy, kill if not visible, kill if critically wounded.
fn kill_enemy(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.level_path()?;
            c.stay()?;
            c.mental(MENTAL_DANGER)?;
            c.movement(STAND)?;
            c.store(&[
                (LOOKED_OUT, false),
                (POSITION_HOLDED, false),
                (ENEMY_DETOURED, false),
            ]);
            c.attack_sound()?;
            c.st.set_in_cover(true)
        }
        Phase::Execute => {
            let Some(enemy) = c.enemy()? else {
                return Ok(());
            };
            c.look_at_object(SIGHT_FIRE_OBJECT, enemy)?;
            c.fire_when_facing()?;
            if let Some(record) = c.record(enemy) {
                c.refresh_cover(record.position)?;
            }
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.4, take cover.
fn take_cover(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.keep_body()?;
            c.movement(WALK)?;
            c.level_path()?;
            c.mental(MENTAL_DANGER)?;
            c.store(&[
                (LOOKED_OUT, false),
                (POSITION_HOLDED, false),
                (ENEMY_DETOURED, false),
            ]);
            if let Some(enemy) = c.enemy()?
                && c.human(enemy)
                && c.no_combat_member_talking()
                && (c.position_of(enemy))
                    .is_some_and(|p| c.my_position().is_ok_and(|me| distance2(me, p) < 100.0))
                && c.sees(enemy)
                && c.coordinator_members() > 1
            {
                c.play(Sound::Backup)?;
            }
            Ok(())
        }
        Phase::Execute => {
            let Some((enemy, record)) = c.enemy_record()? else {
                return Ok(());
            };
            c.body(STANDING)?;
            match c.refresh_cover(record.position)? {
                None => {
                    c.stay()?;
                    c.st.set_in_cover(true)?;
                }
                Some(cover) => {
                    c.go_to_cover(cover)?;
                    let near = distance(c.my_position()?, cover.position) < 1.0;
                    c.st.set_in_cover(c.path_completed() && near)?;
                }
            }
            if c.can_fire()? {
                c.fire_when_facing()?;
            } else {
                c.aim_by_distance()?;
            }
            if c.path_completed() {
                c.request_change()?;
                c.own.set(IN_COVER, true);
            }
            if c.sees(enemy) {
                c.look_at_object(SIGHT_FIRE_OBJECT, enemy)
            } else {
                c.look_at(record.position)
            }
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.5, look out.
fn look_out(c: &Combat, phase: Phase, timing: &Timing) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            let now = c.now();
            let (u, drawn) = c.look_out.get();
            if now.wrapping_sub(drawn) >= DRAW_EVERY_MS {
                let u = u.wrapping_mul(134_775_813).wrapping_add(1);
                c.own.set(USE_CROUCH_TO_LOOK_OUT, u >= 1 << 31);
                c.look_out.set((u, now));
            }
            c.level_path()?;
            c.mental(MENTAL_DANGER)?;
            c.body(if c.stored(USE_CROUCH_TO_LOOK_OUT) {
                CROUCH
            } else {
                STANDING
            })?;
            c.movement(WALK)?;
            c.stay()?;
            if c.ready(true)? {
                c.aim_by_distance()?;
            } else {
                c.reload_by_distance()?;
                c.movement(STAND)?;
            }
            timing.begin(c, 1_000);
            c.st.set_in_cover(true)
        }
        Phase::Execute => {
            let Some((_, record)) = c.enemy_record()? else {
                return Ok(());
            };
            c.look_at(record.position)?;
            if c.view_ray()? >= 3.0 {
                c.stay()?;
                c.own.set(LOOKED_OUT, true);
                return Ok(());
            }
            // A plain search (6.5), then again with radius 30 m unless the
            // first result is away from the stalker or the path is not
            // completed.
            let me = c.my_position()?;
            let away = |p: [f32; 3]| (0..3).any(|i| (p[i] - me[i]).abs() > 0.001);
            let plain = CoverSearch {
                enemy_test: false,
                reserve: false,
                plain: true,
                ..CoverSearch::new(Kind::Far, record.position, (0.0, 170.0, 10.0), 10.0)
            };
            let cover = match c.search(plain)? {
                Some(cover) if away(cover.position) || !c.path_completed() => Some(cover),
                _ => c.search(plain.radius(30.0))?,
            };
            match cover {
                Some(cover) => c.go_to_cover(cover)?,
                None => c.stay()?,
            }
            c.refresh_cover(record.position).map(drop)
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.6, hold position.
fn hold_position(c: &Combat, phase: Phase, timing: &Timing) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.level_path()?;
            c.stay()?;
            c.mental(MENTAL_DANGER)?;
            c.body(if c.stored(USE_CROUCH_TO_LOOK_OUT) {
                CROUCH
            } else {
                STANDING
            })?;
            c.movement(STAND)?;
            c.aim_by_distance()?;
            timing.begin(c, 1_000 + c.st.draw(2_000));
            c.st.set_in_cover(true)
        }
        Phase::Execute => {
            let Some((_, record)) = c.enemy_record()? else {
                return Ok(());
            };
            // Step 1.
            if c.view_ray()? < 3.0 {
                c.own.set(LOOKED_OUT, false);
            }
            // Step 2.
            c.look_at(record.position)?;
            // Step 3.
            if timing.passed(c) && !(c.mostly_detouring() && c.can_fire()?) {
                c.own.set(POSITION_HOLDED, true);
                c.own.set(IN_COVER, false);
            }
            // Step 4.
            if c.detour_marks() > 0 {
                if c.can_fire()? {
                    c.play(Sound::NeedBackup)?;
                    c.fire_when_facing()?;
                } else {
                    c.aim_by_distance()?;
                }
            } else {
                c.aim_by_distance()?;
            }
            // Step 5.
            c.refresh_cover(record.position).map(drop)
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.7, detour.
fn detour(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.me(|s| s.detour = true)?;
            c.level_path()?;
            c.mental(MENTAL_DANGER)?;
            c.body(STANDING)?;
            c.movement(RUN)?;
            c.aim_by_distance()?;
            let cover = c.me(|s| s.coordinator_cover)?;
            if let Some(cover) = cover {
                let (now, bit) = (c.now(), c.objects(|o| o.senses.bit(c.id())));
                c.group_mut(|g| {
                    g.add_danger_location(DangerLocation {
                        cover: Some(cover),
                        position: cover.position,
                        start: now,
                        interval: 120_000,
                        radius: 5.0,
                        mask: bit,
                    })
                });
                c.me(|s| s.coordinator_cover = None)?;
            }
            if c.enemy()?.is_some_and(|e| c.human(e)) && c.coordinator_members() > 1 {
                c.play(Sound::Detour)?;
            }
            Ok(())
        }
        Phase::Execute => {
            let Some((_, record)) = c.enemy_record()? else {
                return Ok(());
            };
            if c.path_completed() {
                // A record without a vertex (−1) is not tested for: the
                // safe evaluator reads "vertex −1" (5.6).
                let eye_range = c.eye_range()?;
                let safe = CoverSearch {
                    vertex: Some(record.vertex),
                    ..CoverSearch::new(Kind::Safe, record.position, (10.0, eye_range, 0.0), 10.0)
                };
                let found = match c.search(safe)? {
                    Some(found) => Some(found),
                    None => c.search(safe.radius(30.0))?,
                };
                match found {
                    Some(cover) => c.go_to_cover(cover)?,
                    None => c.stay()?,
                }
                if c.path_completed() {
                    c.own.set(ENEMY_DETOURED, true);
                }
            }
            c.look_at(record.position)
        }
        Phase::Finalize => {
            if c.st.alive()? {
                c.me(|s| s.detour = false)?;
            }
            Ok(())
        }
    }
}

/// 6.8, search.
fn search_enemy(c: &Combat, phase: Phase, timing: &Timing) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.level_path()?;
            c.mental(MENTAL_DANGER)?;
            c.body(STANDING)?;
            c.movement(WALK)?;
            c.aim_by_distance()?;
            c.me(|s| s.coordinator_cover = None)?;
            timing.begin(c, 120_000);
            Ok(())
        }
        Phase::Execute => {
            let Some((enemy, record)) = c.enemy_record()? else {
                return Ok(());
            };
            if !c.path_completed() {
                return c.look_at(record.position);
            }
            c.destination(record)?;
            if c.path_completed() {
                if c.no_combat_member_talking() {
                    c.play(Sound::Search)?;
                }
                if timing.passed(c) {
                    c.group_mut(|g| g.memory.enable(enemy, false));
                }
            }
            c.sight(SIGHT_CURRENT, None, None, (true, false), None)
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.9, retreat.
fn retreat(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Execute => {
            if c.enemy()?.is_none() {
                return Ok(());
            }
            c.movement(RUN)?;
            c.request(|r| {
                r.target.path_type = LEVEL_PATH;
                r.detail_path_type = DETAIL_LINE;
            })?;
            c.mental(MENTAL_PANIC)?;
            c.body(STANDING)?;
            // The retreat search: the best evaluator.
            let threat = match c.enemy_record()? {
                Some((_, record)) => record.position,
                None => return Err("the stalker's combat: the enemy has no record".into()),
            };
            let best = CoverSearch::new(Kind::Best, threat, (0.0, 300.0, 0.0), 30.0);
            let found = match c.search(best)? {
                Some(found) => Some(found),
                None => c.search(best.radius(50.0))?,
            };
            match found {
                Some(cover) => {
                    c.go_to_cover(cover)?;
                    c.idle_with_nothing()?;
                    c.sight(SIGHT_PATH, None, None, (false, false), None)?;
                }
                None => match c.enemy()?.filter(|&e| c.sees(e)) {
                    Some(enemy) => {
                        c.mental(MENTAL_DANGER)?;
                        c.fire_when_facing()?;
                        c.look_at_object(SIGHT_FIRE_OBJECT, enemy)?;
                    }
                    None => {
                        c.idle_with_nothing()?;
                        c.sight(SIGHT_COVER, None, None, (true, false), None)?;
                    }
                },
            }
            c.play(Sound::Panic)?;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// 6.10, hide from grenade.
fn hide_from_grenade(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.own.set(USE_SUDDENNESS, false);
            c.level_path()?;
            c.mental(MENTAL_DANGER)?;
            c.body(STANDING)?;
            c.movement(RUN)?;
            c.forget_danger_cover()?;
            c.store(&[
                (IN_COVER, false),
                (LOOKED_OUT, false),
                (POSITION_HOLDED, false),
                (ENEMY_DETOURED, false),
            ]);
            Ok(())
        }
        Phase::Execute => {
            let danger = c.objects(|o| {
                (o.senses.creatures.get(&c.id())).and_then(|s| s.memory.danger.chosen)
            });
            let Some(danger) = danger else {
                return Ok(());
            };
            match c.refresh_cover(danger.position)? {
                None => {
                    c.movement(STAND)?;
                    c.body(CROUCH)?;
                }
                Some(cover) => {
                    c.go_to_cover(cover)?;
                    c.movement(RUN)?;
                }
            }
            match c.enemy()? {
                None => c.sight(SIGHT_PATH, None, None, (true, true), None)?,
                Some(enemy) if c.record(enemy).is_some() => {
                    if c.sees(enemy) {
                        c.look_at_object(SIGHT_FIRE_OBJECT, enemy)?;
                        c.fire_when_facing()?;
                    } else {
                        c.sight(SIGHT_PATH, None, None, (true, true), None)?;
                        c.aim_by_distance()?;
                    }
                }
                Some(_) => {}
            }
            if c.path_completed() {
                c.body(CROUCH)?;
            }
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.11, sudden attack.
fn sudden_attack(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.level_path()?;
            c.mental(MENTAL_DANGER)?;
            if c.enemy()?.is_some() {
                c.aim_by_distance()?;
            }
            Ok(())
        }
        Phase::Execute => {
            if c.combat_members().len() > 1 {
                c.own.set(USE_SUDDENNESS, false);
            }
            let Some(enemy) = c.enemy()? else {
                return Ok(());
            };
            if let Some(record) = c.record(enemy) {
                let seen = c.sees(enemy);
                if seen {
                    c.look_at_object(SIGHT_OBJECT, enemy)?;
                } else {
                    c.look_at(record.position)?;
                }
                c.destination(record)?;
                let d = distance(c.my_position()?, record.position);
                if d >= 15.0 {
                    c.body(STANDING)?;
                    c.movement(RUN)?;
                } else if d >= 8.0 {
                    c.body(STANDING)?;
                    c.movement(WALK)?;
                } else if d >= 4.0 || !seen {
                    c.body(CROUCH)?;
                    c.movement(RUN)?;
                } else {
                    c.body(CROUCH)?;
                    c.movement(STAND)?;
                    c.fire_when_facing()?;
                }
            }
            if c.seen_by(enemy)? {
                c.own.set(USE_SUDDENNESS, false);
            }
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

/// 6.12, kill if player on the path.
fn kill_if_player_on_the_path(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.mental(MENTAL_DANGER)?;
            c.movement(STAND)?;
            c.parts(|p| p.movement.stand_path = true)?;
            c.store(&[
                (IN_COVER, false),
                (LOOKED_OUT, false),
                (POSITION_HOLDED, false),
                (ENEMY_DETOURED, false),
            ]);
            c.attack_sound()?;
            c.st.set_in_cover(true)
        }
        Phase::Execute => {
            let Some(enemy) = c.enemy()? else {
                return Ok(());
            };
            c.look_at_object(SIGHT_FIRE_OBJECT, enemy)?;
            c.fire_when_facing()?;
            if let Some(record) = c.record(enemy)
                && let Some(cover) = c.refresh_cover(record.position)?
            {
                c.go_to_cover(cover)?;
            }
            Ok(())
        }
        Phase::Finalize => c.parts(|p| p.movement.stand_path = false),
    }
}

/// 6.13, post-combat wait.
fn post_combat_wait(c: &Combat, phase: Phase) -> Result<(), String> {
    if phase != Phase::Initialize {
        return Ok(());
    }
    c.movement(STAND)?;
    let killing = c.stored(KILLING_WOUNDED);
    let action = if killing { IDLE } else { AIM };
    let active = c.active_item();
    let best = c.best_weapon()?;
    if active.is_some() && active == best {
        c.item(action, active, NO_QUEUE)?;
    } else if let Some(pistol) = c.slot_weapon(1)
        && Some(pistol) == active
    {
        c.item(action, active, NO_QUEUE)?;
    }
    let last =
        c.objects(|o| (o.senses.creatures.get(&c.id())).and_then(|s| s.memory.enemy.last_enemy));
    if !killing
        && let Some(last) = last
        && c.sees(last)
    {
        c.look_at_object(SIGHT_FIRE_OBJECT, last)?;
    }
    Ok(())
}

/// 6.14, critically wounded.
fn critically_wounded(c: &Combat, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            c.st.set_in_cover(false)?;
            c.movement(STAND)?;
            let rule = if c.enemy()?.is_some() {
                c.distance_rule()?
            } else {
                NO_QUEUE
            };
            c.item(IDLE, c.best_weapon()?, rule)?;
            c.sight(SIGHT_CURRENT, None, None, (true, true), None)?;
            c.play(Sound::Injuring)?;
            Ok(())
        }
        Phase::Execute => Ok(()),
        Phase::Finalize => {
            c.own.set(CRITICALLY_WOUNDED, false);
            Ok(())
        }
    }
}

impl Combat {
    /// The coordinator's members with their detour mark set.
    fn detour_marks(&self) -> usize {
        let members = self.group(|g| g.coordinator.clone()).unwrap_or_default();
        self.objects(|o| {
            (members.iter())
                .filter(|&&m| (o.get(m).and_then(|x| x.stalker.as_ref())).is_some_and(|s| s.detour))
                .count()
        })
    }

    /// The group is mostly detouring (stalker-danger.md 4.5): at least one
    /// member has its detour mark set and their number is at least half
    /// the members.
    fn mostly_detouring(&self) -> bool {
        let n = self.detour_marks();
        n > 0 && n >= self.coordinator_members() / 2
    }

    /// The stalker's `eye_range` (6.7): its section's key as its vision
    /// parameters read it (creature-vision.md 2.2).
    fn eye_range(&self) -> Result<f32, String> {
        let params =
            self.objects(|o| (o.senses.creatures.get(&self.id())).map(|s| s.params.clone()));
        match params {
            Some(Ok(p)) => Ok(p.eye_range),
            Some(Err(e)) => Err(e),
            None => Err(format!(
                "the stalker's combat: object {} has no senses",
                self.id()
            )),
        }
    }

    /// The weapon in slot `slot` (believed: slot 1 the pistol's,
    /// player-state.md 3.3), when it holds one.
    pub(super) fn slot_weapon(&self, slot: usize) -> Option<u16> {
        let item = {
            let inventories = self.st.inventories.borrow();
            let owner = inventories.owner(self.id())?;
            owner.inventory.slots.get(slot).copied().flatten()?
        };
        let ctx = self.st.inventory.as_ref()?;
        inventory::weapon_parts(ctx, item).map(|_| item)
    }
}

/// 2.1: the combat planner's actions, in order.
pub(super) fn build(b: &mut Builder, part: EnginePart, c: &Rc<Combat>) -> Result<(), Error> {
    const F: bool = false;
    const T: bool = true;
    let reset = [
        (IN_COVER, F),
        (LOOKED_OUT, F),
        (POSITION_HOLDED, F),
        (ENEMY_DETOURED, F),
    ];
    let not_inner = false;
    b.add(
        part,
        GET_ITEM_TO_KILL,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (FOUND_ITEM_TO_KILL, T),
                (ITEM_TO_KILL, F),
            ],
            &[(ITEM_TO_KILL, T), (ITEM_CAN_KILL, T)],
        ),
        1,
        step(c, get_item_to_kill),
        not_inner,
    )?;
    b.add(
        part,
        MAKE_ITEM_KILLING,
        (
            &[(CRITICALLY_WOUNDED, F), (FOUND_AMMO, T), (ITEM_CAN_KILL, F)],
            &[(ITEM_CAN_KILL, T)],
        ),
        1,
        step(c, make_item_killing),
        not_inner,
    )?;
    b.add(
        part,
        RETREAT_FROM_ENEMY,
        (&[], &[(PURE_ENEMY, F)]),
        100,
        step(c, retreat),
        not_inner,
    )?;
    let see_check = Rc::new(Cell::new(true));
    b.add(
        part,
        GET_READY_TO_KILL,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (ITEM_TO_KILL, T),
                (ITEM_CAN_KILL, T),
                (READY_TO_KILL, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[
                (READY_TO_KILL, T),
                (IN_COVER, F),
                (LOOKED_OUT, F),
                (POSITION_HOLDED, F),
                (ENEMY_DETOURED, F),
            ],
        ),
        1,
        step(c, move |c, phase| get_ready(c, phase, false, &see_check)),
        not_inner,
    )?;
    let unused = Rc::new(Cell::new(true));
    b.add(
        part,
        GET_READY_TO_DETOUR,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (ITEM_TO_KILL, T),
                (ITEM_CAN_KILL, T),
                (READY_TO_DETOUR, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[(READY_TO_DETOUR, T)],
        ),
        1,
        step(c, move |c, phase| get_ready(c, phase, true, &unused)),
        not_inner,
    )?;
    b.add(
        part,
        KILL_ENEMY,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (READY_TO_KILL, T),
                (SEE_ENEMY, T),
                (IN_COVER, T),
                (PANIC, F),
                (ENEMY_WOUNDED, F),
            ],
            &[
                (PURE_ENEMY, F),
                (LOOKED_OUT, F),
                (POSITION_HOLDED, F),
                (ENEMY_DETOURED, F),
            ],
        ),
        1,
        step(c, kill_enemy),
        not_inner,
    )?;
    b.add(
        part,
        TAKE_COVER,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (ITEM_TO_KILL, T),
                (ITEM_CAN_KILL, T),
                (READY_TO_KILL, T),
                (IN_COVER, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[
                (IN_COVER, T),
                (LOOKED_OUT, F),
                (POSITION_HOLDED, F),
                (ENEMY_DETOURED, F),
            ],
        ),
        1,
        step(c, take_cover),
        not_inner,
    )?;
    let timing = Rc::new(Timing::default());
    b.add(
        part,
        LOOK_OUT,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (READY_TO_KILL, T),
                (IN_COVER, T),
                (LOOKED_OUT, F),
                (SEE_ENEMY, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[(LOOKED_OUT, T)],
        ),
        1,
        step(c, move |c, phase| look_out(c, phase, &timing)),
        not_inner,
    )?;
    let timing = Rc::new(Timing::default());
    b.add(
        part,
        HOLD_POSITION,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (READY_TO_KILL, T),
                (IN_COVER, T),
                (LOOKED_OUT, T),
                (SEE_ENEMY, F),
                (POSITION_HOLDED, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[(IN_COVER, F), (POSITION_HOLDED, T)],
        ),
        1,
        step(c, move |c, phase| hold_position(c, phase, &timing)),
        not_inner,
    )?;
    b.add(
        part,
        DETOUR_ENEMY,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (READY_TO_KILL, T),
                (READY_TO_DETOUR, T),
                (IN_COVER, F),
                (ENEMY_DETOURED, F),
                (SEE_ENEMY, F),
                (LOOKED_OUT, T),
                (POSITION_HOLDED, T),
                (PANIC, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[(ENEMY_DETOURED, T)],
        ),
        1,
        step(c, detour),
        not_inner,
    )?;
    let timing = Rc::new(Timing::default());
    b.add(
        part,
        SEARCH_ENEMY,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, F),
                (READY_TO_KILL, T),
                (SEE_ENEMY, F),
                (IN_COVER, F),
                (LOOKED_OUT, T),
                (POSITION_HOLDED, T),
                (ENEMY_DETOURED, T),
                (PANIC, F),
                (ENEMY_WOUNDED, F),
                (PLAYER_ON_THE_PATH, F),
            ],
            &[(PURE_ENEMY, F)],
        ),
        1,
        step(c, move |c, phase| search_enemy(c, phase, &timing)),
        not_inner,
    )?;
    for (id, condition) in [
        (KILL_ENEMY_IF_NOT_VISIBLE, (ENEMY_SEES_ME, F)),
        (
            KILL_IF_ENEMY_CRITICALLY_WOUNDED,
            (ENEMY_CRITICALLY_WOUNDED, T),
        ),
    ] {
        b.add(
            part,
            id,
            (
                &[
                    (CRITICALLY_WOUNDED, F),
                    (GRENADE_TO_EXPLODE, F),
                    (USE_SUDDENNESS, F),
                    (READY_TO_KILL, T),
                    (SEE_ENEMY, T),
                    condition,
                    (PANIC, F),
                    (ENEMY_WOUNDED, F),
                ],
                &[(PURE_ENEMY, F)],
            ),
            1,
            step(c, kill_enemy),
            not_inner,
        )?;
    }
    b.add(
        part,
        POST_COMBAT_WAIT,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (PURE_ENEMY, F),
                (ENEMY, T),
            ],
            &[(ENEMY, F)],
        ),
        1,
        step(c, post_combat_wait),
        not_inner,
    )?;
    let mut hide = vec![(ENEMY, F)];
    hide.extend_from_slice(&reset);
    b.add(
        part,
        HIDE_FROM_GRENADE,
        (&[(CRITICALLY_WOUNDED, F), (GRENADE_TO_EXPLODE, T)], &hide),
        1,
        step(c, hide_from_grenade),
        not_inner,
    )?;
    b.add(
        part,
        SUDDEN_ATTACK,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (USE_SUDDENNESS, T),
                (ENEMY_WOUNDED, F),
            ],
            &[(ENEMY, F)],
        ),
        1,
        step(c, sudden_attack),
        not_inner,
    )?;
    b.add(
        part,
        KILL_IF_PLAYER_ON_THE_PATH,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (USE_SUDDENNESS, F),
                (SEE_ENEMY, T),
                (PANIC, F),
                (PLAYER_ON_THE_PATH, T),
                (ENEMY_WOUNDED, F),
            ],
            &hide,
        ),
        1,
        step(c, kill_if_player_on_the_path),
        not_inner,
    )?;
    b.add(
        part,
        CRITICALLY_WOUNDED_ACTION,
        (
            &[(CRITICALLY_WOUNDED, T), (PANIC, F)],
            &[(CRITICALLY_WOUNDED, F)],
        ),
        1,
        step(c, critically_wounded),
        not_inner,
    )?;
    Ok(())
}
