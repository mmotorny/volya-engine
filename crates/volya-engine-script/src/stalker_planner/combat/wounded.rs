// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Killing wounded enemies (docs/behavior/stalker-combat.md 7): the inner
//! planner `kill_wounded_enemy` (33) of the combat planner. What it reads
//! of the coordinator's wounded list (8.5) is TODO(#1856): a script error.

use std::cell::Cell;
use std::rc::Rc;

use super::*;

/// The inner planner's shared parts.
struct Wounded {
    c: Rc<Combat>,
    /// Its own stored set.
    own: PropertyStorage,
}

/// The coordinator's wounded-list entry of the enemy (7.1, 8.5).
fn wounded_list(_w: &Wounded) -> Result<bool, String> {
    Err(unavailable("the coordinator's wounded list", "#1856"))
}

impl Wounded {
    /// The finishing weapon (7.1): the weapon in slot 1 when usable, else
    /// the best weapon while alive.
    fn finishing_weapon(&self) -> Result<Option<u16>, String> {
        let c = &self.c;
        if let (Some(pistol), Some(ctx)) = (c.slot_weapon(1), &c.st.inventory)
            && inventory::item_usable(ctx, pistol)?
        {
            return Ok(Some(pistol));
        }
        c.best_weapon()
    }

    /// The common start of 7.2: no desired direction, level path, detail
    /// line, mental state `mental`, body standing.
    fn start(&self, mental: i32) -> Result<(), String> {
        self.c.level_path()?;
        self.c.body(STANDING)?;
        self.c.mental(mental)
    }

    fn finishing(&self, action: i32) -> Result<(), String> {
        let weapon = self.finishing_weapon()?;
        self.c.item(action, weapon, ((0, 1), (1_000, 1_500)))
    }
}

fn reach(w: &Wounded, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            w.own.set(PREPARED, false);
            w.own.set(AIMED, false);
            w.start(MENTAL_FREE)?;
            w.c.sight(SIGHT_PATH, None, None, (false, false), None)?;
            w.c.movement(WALK)?;
            w.finishing(IDLE)
        }
        Phase::Execute => {
            if w.c.enemy()?.is_none() {
                return Ok(());
            }
            wounded_list(w).map(drop)
        }
        Phase::Finalize => Ok(()),
    }
}

fn aim(w: &Wounded, phase: Phase, timing: &Cell<u32>) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            timing.set(w.c.now());
            w.start(MENTAL_DANGER)?;
            w.c.movement(STAND)?;
            w.finishing(AIM)?;
            if let Some(enemy) = w.c.enemy()? {
                w.c.look_at_object(SIGHT_OBJECT, enemy)?;
            }
            // The entry's aimed mark is set.
            wounded_list(w).map(drop)
        }
        Phase::Execute => {
            if w.c.now().wrapping_sub(timing.get()) >= 1_000 {
                wounded_list(w)?;
            }
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

fn prepare(w: &Wounded, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            w.start(MENTAL_DANGER)?;
            w.c.movement(STAND)?;
            w.c.play(Sound::KillWounded)?;
            w.finishing(AIM)
        }
        Phase::Execute => {
            if w.c.enemy()?.is_none() {
                return Ok(());
            }
            wounded_list(w).map(drop)
        }
        // TODO(#1910): the sound mask cleared.
        Phase::Finalize => Ok(()),
    }
}

fn kill(w: &Wounded, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            w.own.set(PAUSE_AFTER_KILL, true);
            w.start(MENTAL_DANGER)?;
            w.c.movement(STAND)
        }
        Phase::Execute => {
            let Some(enemy) = w.c.enemy()? else {
                return Ok(());
            };
            w.c.look_at_object(SIGHT_OBJECT, enemy)?;
            w.finishing(FIRE1)?;
            if w.c.sees(enemy) {
                return Ok(());
            }
            let lof = w.c.st.line_of_fire()?;
            let scripted = w.c.objects(|o| {
                (o.get(w.c.id()).and_then(|x| x.movement.stalker.as_ref()))
                    .is_some_and(|s| !s.motions.queue().is_empty())
            });
            if !(lof.enemy && (scripted || !lof.non_enemy)) {
                return Ok(());
            }
            // The kill hit (EH 2), handed to the level as the scripts' hits
            // are; the bone the enemy's root bone (believed), the first.
            let weapon = w.finishing_weapon()?.unwrap_or(u16::MAX);
            let hitter = w.c.id();
            w.c.objects_mut(|o| {
                let time = o.server_time;
                o.push(crate::game_object::Event::Hit(
                    crate::game_object::HitEvent {
                        time,
                        target: enemy,
                        power: 1.0,
                        direction: [0.0, 0.0, 1.0],
                        hitter,
                        weapon,
                        bone: 0,
                        position: [0.0; 3],
                        impulse: 1.0,
                        hit_type: 3,
                        armour_piercing: None,
                        aimed_bullet: false,
                    },
                ));
            });
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

fn pause(w: &Wounded, phase: Phase, timing: &Cell<u32>) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            timing.set(w.c.now());
            w.start(MENTAL_DANGER)?;
            w.c.movement(STAND)?;
            w.finishing(AIM)?;
            w.c.sight(SIGHT_CURRENT, None, None, (true, false), None)
        }
        Phase::Execute => {
            if w.c.now().wrapping_sub(timing.get()) >= 1_000 {
                w.own.set(PAUSE_AFTER_KILL, false);
            }
            Ok(())
        }
        Phase::Finalize => Ok(()),
    }
}

/// An engine action's step over the inner planner.
fn wstep(
    w: &Rc<Wounded>,
    f: impl Fn(&Wounded, Phase) -> Result<(), String> + 'static,
) -> Option<EngineStep> {
    let w2 = Rc::clone(w);
    engine_action(&w.c.st, move |phase| f(&w2, phase))
}

/// 7.1: adds the inner planner to the combat planner `part` and builds it.
pub(super) fn build(b: &mut Builder, part: EnginePart, c: &Rc<Combat>) -> Result<(), Error> {
    const F: bool = false;
    const T: bool = true;
    let cell: Rc<std::cell::RefCell<Option<Rc<Wounded>>>> = Rc::default();
    let at_phase = Rc::clone(&cell);
    let inner = b.add(
        part,
        KILL_WOUNDED_ENEMY,
        (
            &[
                (CRITICALLY_WOUNDED, F),
                (GRENADE_TO_EXPLODE, F),
                (ENEMY_WOUNDED, T),
                (ENEMY, T),
            ],
            &[(ENEMY, F)],
        ),
        1,
        planner_step(move |phase| match &*at_phase.borrow() {
            Some(w) => phase_of(w, phase),
            None => Ok(()),
        }),
        true,
    )?;
    let own = b.storage(inner)?;
    own.set(PREPARED, false);
    let w = Rc::new(Wounded {
        c: Rc::clone(c),
        own: own.clone(),
    });
    *cell.borrow_mut() = Some(Rc::clone(&w));
    b.evaluator(inner, ENEMY, evaluate(c, |c| c.enemy_rule(0)))?;
    let w2 = Rc::clone(&w);
    b.evaluator(inner, ENEMY_REACHED, engine(move || wounded_list(&w2)))?;
    for p in [PREPARED, AIMED, PAUSE_AFTER_KILL] {
        let stored = own.clone();
        b.evaluator(inner, p, engine(move || Ok(stored.get(p) == Some(true))))?;
    }
    b.add(
        inner,
        REACH_WOUNDED_ENEMY,
        (
            &[(PAUSE_AFTER_KILL, F), (ENEMY, T), (ENEMY_REACHED, F)],
            &[(ENEMY_REACHED, T)],
        ),
        1,
        wstep(&w, reach),
        false,
    )?;
    let timing = Rc::new(Cell::new(0));
    b.add(
        inner,
        AIM_AT_WOUNDED,
        (
            &[(PAUSE_AFTER_KILL, F), (ENEMY_REACHED, T), (AIMED, F)],
            &[(AIMED, T)],
        ),
        1,
        wstep(&w, move |w, phase| aim(w, phase, &timing)),
        false,
    )?;
    b.add(
        inner,
        PREPARE_WOUNDED_ENEMY,
        (
            &[
                (PAUSE_AFTER_KILL, F),
                (ENEMY_REACHED, T),
                (AIMED, T),
                (PREPARED, F),
            ],
            &[(PREPARED, T)],
        ),
        1,
        wstep(&w, prepare),
        false,
    )?;
    b.add(
        inner,
        KILL_WOUNDED_ENEMY,
        (
            &[(ENEMY_REACHED, T), (PREPARED, T), (AIMED, T)],
            &[(ENEMY, F)],
        ),
        1,
        wstep(&w, kill),
        false,
    )?;
    let timing = Rc::new(Cell::new(0));
    b.add(
        inner,
        PAUSE_AFTER_KILL_ACTION,
        (&[(PAUSE_AFTER_KILL, T)], &[(PAUSE_AFTER_KILL, F)]),
        1,
        wstep(&w, move |w, phase| pause(w, phase, &timing)),
        false,
    )?;
    Ok(())
}

/// 7.1: the inner planner's start and finish (its update is the general
/// update).
fn phase_of(w: &Wounded, phase: Phase) -> Result<(), String> {
    match phase {
        Phase::Initialize => {
            for p in [PREPARED, AIMED, PAUSE_AFTER_KILL] {
                w.own.set(p, false);
            }
            w.c.own.set(KILLING_WOUNDED, true);
            Ok(())
        }
        Phase::Execute => Ok(()),
        Phase::Finalize => {
            if w.c.enemy()?.is_some() {
                w.c.own.set(KILLING_WOUNDED, false);
                w.c.mental(MENTAL_DANGER)?;
            }
            Ok(())
        }
    }
}
