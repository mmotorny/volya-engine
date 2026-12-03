// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The stalkers' weapons as the engine runs them
//! (docs/behavior/stalker-weapons.md 2.5, 4.2, 4.5; weapon-states.md 3.2;
//! weapon-firing.md 5.2, 6.2) on every target, over the stalker of script
//! API W's checks ([`super::action_planner::state`]) holding a synthetic
//! rifle: its item handler's fire goal reaching the weapon, the weapon's
//! client updates with the stalker as holder, its shots from the
//! stalker's origin and direction, and its shot effect.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use super::action_planner::{STALKER, State};
use super::ensure;
use crate::game_object::GameObjects;
use crate::game_object::item_handler::WeaponLoading;
use crate::game_object::movement::{ObjectTarget, OpenGround};
use volya_engine_core::character::inventory::{InventoryItem, ItemState};
use volya_engine_core::config::Config;
use volya_engine_core::stalker_movement::{STANDING, WALK};
use volya_engine_core::weapons::{Bullet, Cycle, FireConfig, RecoilKeys, WeaponMotions, hand};

/// The rifle of W's state.
const RIFLE: u16 = 20;

/// A section's check: `Err` lists its failures.
pub type Check = fn() -> Result<(), String>;

/// The checks, by what they check.
pub const SECTIONS: &[(&str, Check)] = &[
    ("2.5, 4.2 a fire goal shoots", fire_goal_shoots),
    ("4.5 the shot effect", shot_effect),
];

/// Runs every check; `Err` lists the failures.
pub fn check() -> Result<(), String> {
    let failures: Vec<String> = SECTIONS
        .iter()
        .filter_map(|(what, f)| f().err().map(|e| format!("stalker weapons {what}: {e}")))
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// The rifle and its rounds: an automatic rifle at 600 rounds a minute
/// with the recoil keys every weapon has.
const SECTIONS_LTX: &str = "[inventory]\r\nmax_weight = 50\r\nmax_belt = 5\r\n\
slot_persistent_1 = true\r\nslot_persistent_2 = false\r\nslot_persistent_3 = false\r\n\
slot_persistent_4 = true\r\nslot_persistent_5 = true\r\nslot_persistent_6 = true\r\n\
slot_persistent_7 = false\r\nslot_persistent_8 = true\r\nslot_persistent_9 = true\r\n\
slot_persistent_10 = true\r\n\
[wpn_ak74]\r\nclass = WP_AK74\r\nslot = 2\r\ninv_weight = 3\r\nscope_status = 0\r\n\
grenade_launcher_status = 0\r\nsilencer_status = 0\r\nammo_mag_size = 30\r\n\
ef_weapon_type = 6\r\nrpm = 600\r\nfire_modes = 1, -1\r\nammo_class = ammo_a\r\n\
hit_power = 0.35, 0.39, 0.42, 0.45\r\nhit_impulse = 50\r\nfire_distance = 1000\r\n\
bullet_speed = 400\r\nuse_aim_bullet = false\r\nfire_dispersion_base = 0.2\r\n\
cam_max_angle = 10\r\ncam_relax_speed = 5\r\ncam_max_angle_horz = 20\r\n\
cam_step_angle_horz = 1.1\r\ncam_dispersion = 0.15\r\ncam_dispersion_inc = 0.3\r\n\
cam_dispertion_frac = 0.9\r\n\
[bullet_manager]\r\nair_resistance_k = 0.4\r\n\
[ammo_a]\r\nk_dist = 1\r\nk_disp = 1\r\nk_hit = 1\r\nk_impulse = 1\r\nk_pierce = 1\r\n\
buck_shot = 1\r\nimpair = 1\r\nwm_size = 0.05\r\ntracer = on\r\nbox_size = 30\r\n";

/// The engine's loading of a weapon's keys and motions, on the synthetic
/// sections: the motion lists of one cycle each (idle looping, the rest
/// 5 keys, 167 ms), the firing and recoil keys.
struct Loading {
    system: Rc<Config>,
    loaded: Vec<u16>,
}

impl WeaponLoading for Loading {
    fn load(&mut self, item: &mut InventoryItem) -> Result<(), String> {
        let section = item.config.section.clone();
        let Some(w) = item.weapon.as_mut() else {
            return Ok(());
        };
        let cycle = |name: &str, keys: u32| Cycle {
            name: name.to_owned(),
            stop_at_end: keys > 0,
            speed: 655,
            keys,
        };
        let lists: BTreeMap<_, _> = [
            (("anim_idle", false), cycle("idle", 0)),
            (("anim_draw", false), cycle("draw", 5)),
            (("anim_holster", false), cycle("holster", 5)),
            (("anim_shoot", false), cycle("shoot", 5)),
            (("anim_reload", false), cycle("reload", 5)),
        ]
        .into_iter()
        .map(|(k, c)| (k, vec![c]))
        .collect();
        w.motions = Some(Arc::new(WeaponMotions::new(lists)));
        let fire = FireConfig::read(&self.system, &section).map_err(|e| e.to_string())?;
        if let Some(fire) = fire {
            w.set_fire_keys(Arc::new(fire));
        }
        let recoil = RecoilKeys::read(&self.system, &section).map_err(|e| e.to_string())?;
        w.recoil = Some(Arc::new(recoil));
        self.loaded.push(item.id);
        Ok(())
    }
}

/// W's state with the rifle taken by the stalker, its magazine full,
/// the stalker walking upright (stalker-weapons.md 4.2 case 6) with its
/// head ahead, the clock at 10 s.
fn armed() -> Result<(State, Rc<RefCell<GameObjects>>, Loading), String> {
    let mut t = super::action_planner::state_with(SECTIONS_LTX)?;
    t.services.borrow_mut().device.frame(10_000, 0.02, false);
    t.s.register_inventory().map_err(|e| e.message)?;
    t.s.take_item(STALKER, RIFLE).map_err(|e| e.message)?;
    let inventories = t.s.inventories().map_err(|e| e.message)?;
    {
        let mut i = inventories.borrow_mut();
        let o = i.owner_mut(STALKER).ok_or("no inventory")?;
        let rifle = (o.inventory.items.iter_mut())
            .find(|i| i.id == RIFLE)
            .ok_or("no rifle")?;
        if let ItemState::Weapon(w) = &mut rifle.state {
            w.ammo_in_magazine = 30;
            w.ammo_type = 0;
        }
        // 5.2: taken by a holder that is not the player.
        let w = rifle.weapon.as_ref().ok_or("not a weapon")?;
        ensure(w.trigger.queue == -1, || {
            format!("the queue as taken: {}", w.trigger.queue)
        })?;
        ensure(!rifle.hud().is_some_and(|h| h.active), || {
            "the rifle's first-person model is active".to_owned()
        })?;
    }
    let (objects, _) = t.s.planner_shared().map_err(|e| e.message)?;
    {
        let mut o = objects.borrow_mut();
        let s = (o.get_mut(STALKER))
            .and_then(|x| x.movement.stalker.as_mut())
            .ok_or("no stalker parts")?;
        s.current.movement_type = WALK;
        s.current.body_state = STANDING;
        s.movement.head.heading = 0.0;
        s.movement.head.pitch = 0.0;
    }
    let system = t.s.physics_state().map_err(|e| e.message)?;
    let system = system.borrow().system.clone().ok_or("no system")?;
    let loading = Loading {
        system,
        loaded: Vec::new(),
    };
    Ok((t, objects, loading))
}

/// One frame of `ms` at clock `now`: the inventories' update, the item
/// handler's update and the weapons' client updates; the bullets made.
fn frame(t: &mut State, loading: &mut Loading, now: u64, ms: u32) -> Result<Vec<Bullet>, String> {
    t.services
        .borrow_mut()
        .device
        .frame(now, ms as f32 / 1000.0, false);
    t.s.update_inventories(None).map_err(|e| e.message)?;
    let ctx = t.s.handler_context().ok_or("no handler context")?;
    ctx.update(STALKER, false)?;
    t.s.stalker_weapons_update(loading).map_err(|e| e.message)
}

/// The rifle's hand state and rounds.
fn rifle(t: &State) -> Result<(u8, u16), String> {
    let inventories = t.s.inventories().map_err(|e| e.message)?;
    let i = inventories.borrow();
    let o = i.owner(STALKER).ok_or("no inventory")?;
    let r = o.inventory.item(RIFLE).ok_or("no rifle")?;
    let rounds = match &r.state {
        ItemState::Weapon(w) => w.ammo_in_magazine,
        _ => 0,
    };
    Ok((r.weapon.as_ref().ok_or("not a weapon")?.state, rounds))
}

/// Stalker-weapons.md 2.5 and 4.2 case 6: a fire goal (`set_item(fire1,
/// rifle, 3, 1000)`) on the rifle in the stalker's hands shows it (its
/// draw motion timing the showing state, weapon-states.md 3.2), aims for
/// 500 ms, then fires a queue of 3; every bullet starts at the
/// stalker's centre + 0.5 *d* + (0, 0.5, 0) and holds the stalker and
/// the rifle as holder and weapon.
fn fire_goal_shoots() -> Result<(), String> {
    let (mut t, objects, mut loading) = armed()?;
    let ctx = t.s.handler_context().ok_or("no handler context")?;
    let target = ObjectTarget {
        action: 6,
        object: Some(RIFLE),
        queue: (3, 3),
        intervals: (1000, 1000),
    };
    ctx.set_goal(STALKER, target)?;
    let mut bullets = Vec::new();
    let mut states = Vec::new();
    let mut now = 10_000;
    for _ in 0..60 {
        now += 20;
        bullets.extend(frame(&mut t, &mut loading, now, 20)?);
        states.push(rifle(&t)?.0);
    }
    ensure(loading.loaded == [RIFLE], || {
        format!("loaded {:?}", loading.loaded)
    })?;
    ensure(states.contains(&hand::SHOWING), || {
        format!("never showing: {states:?}")
    })?;
    ensure(states.contains(&hand::FIRE), || {
        format!("never firing: {states:?}")
    })?;
    ensure(bullets.len() == 3, || format!("{} bullets", bullets.len()))?;
    let (_, rounds) = rifle(&t)?;
    ensure(rounds == 27, || format!("{rounds} rounds left"))?;
    let b = &bullets[0];
    // The stalker stands at the origin, without a visual (its centre its
    // position); head heading and pitch 0: d = (0, 0, 1).
    let want = [0.0, 0.5, 0.5];
    let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
    ensure(near(b.origin, want), || {
        format!("the first bullet's origin {:?}", b.origin)
    })?;
    ensure(b.holder == STALKER && b.weapon == RIFLE, || {
        format!("holder {} weapon {}", b.holder, b.weapon)
    })?;
    // weapon-firing.md 6.2: another holder's power is the first value.
    ensure(b.power == 0.35 && !b.aimed, || {
        format!("power {} aimed {}", b.power, b.aimed)
    })?;
    // 4.5: the shots kicked the stalker's shot effect.
    let o = objects.borrow();
    let s = (o.get(STALKER))
        .and_then(|x| x.movement.stalker.as_ref())
        .ok_or("no stalker parts")?;
    ensure(s.shot_effect.offsets().is_some(), || {
        "the shot effect is not active".to_owned()
    })
}

/// Stalker-weapons.md 4.5: the shot effect is set up from the rifle as it
/// is taken (`cam_relax_speed_ai` absent: `cam_relax_speed`), turns the
/// shot direction while active (4.2) and the bone turning, and relaxes at
/// the end of each client update of the living stalker.
fn shot_effect() -> Result<(), String> {
    let (mut t, objects, _) = armed()?;
    // The rifle in the hands.
    t.s.update_inventories(None).map_err(|e| e.message)?;
    {
        let o = objects.borrow();
        let s = (o.get(STALKER))
            .and_then(|x| x.movement.stalker.as_ref())
            .ok_or("no stalker parts")?;
        let r = s.shot_effect.values.relax_speed;
        let want = 5.0 * volya_engine_core::stalker_weapons::DEGREE;
        ensure((r - want).abs() < 1e-6, || format!("relax speed {r}"))?;
        ensure(s.shot_effect.offsets().is_none(), || {
            "active before a shot".to_owned()
        })?;
    }
    {
        let mut o = objects.borrow_mut();
        let s = (o.get_mut(STALKER))
            .and_then(|x| x.movement.stalker.as_mut())
            .ok_or("no stalker parts")?;
        s.shot_effect.stalker_shot(0.05, 0);
    }
    let (v, h, turns) = {
        let o = objects.borrow();
        let x = o.get(STALKER).ok_or("no stalker")?;
        let s = x.movement.stalker.as_ref().ok_or("no stalker parts")?;
        let off = s.shot_effect.offsets().ok_or("not active after a kick")?;
        let inventories = t.s.inventories().map_err(|e| e.message)?;
        let i = inventories.borrow();
        let inventory = &i.owner(STALKER).ok_or("no inventory")?.inventory;
        let (_, d) = o.shot_aim(STALKER, inventory).ok_or("no aim")?;
        let want = volya_engine_core::stalker_weapons::dir(off.h, off.v);
        let near = (0..3).all(|k| (d[k] - want[k]).abs() < 1e-5);
        ensure(near, || format!("direction {d:?}, want {want:?}"))?;
        (off.v, off.h, s.bone_turns())
    };
    ensure(turns[1].0 == 0.5 * (-h), || format!("bone turns {turns:?}"))?;
    // The walk's client update relaxes it.
    t.services.borrow_mut().device.frame(10_100, 0.1, false);
    (t.s.client_updates_with(10_100, false, &mut OpenGround))?;
    t.services.borrow_mut().device.frame(10_200, 0.1, false);
    (t.s.client_updates_with(10_200, false, &mut OpenGround))?;
    let o = objects.borrow();
    let s = (o.get(STALKER))
        .and_then(|x| x.movement.stalker.as_ref())
        .ok_or("no stalker parts")?;
    let relaxed = s.shot_effect.offsets().is_none_or(|x| x.v.abs() < v.abs());
    ensure(relaxed, || {
        format!("not relaxed: {:?} from v {v}", s.shot_effect.offsets())
    })
}
